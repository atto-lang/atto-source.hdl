module tb;
 reg clk=0;always #5 clk=~clk;
 reg rst=0,start=0,reply=0;
 reg [63:0] generation=1,request_id=0,reply_generation=1,reply_id=0;
 reg [2:0] count=3,receipt_count=3,reply_receipt_count=3;
 reg [255:0] plan=1,reply_plan=1;
 reg [2239:0] expected=0;
 reg [3519:0] receipts=0,reply_receipts=0;
 reg [4:0] reply_trusted=7;
 wire busy,done,admitted;
 theatre_auth_envelope dut(.*);
 integer checks=0;
 task tick; begin @(posedge clk);#1;end endtask
 task check(input bit b,input bit d,input bit a);
 begin if(busy!==b||done!==d||admitted!==a)$fatal(1,"envelope mismatch check %0d",checks);checks++;end endtask
 task issue(input [63:0] q);
 begin request_id=q;start=1;tick;start=0;check(1,0,0);reply_id=q;reply_generation=generation;reply_plan=plan;reply_receipts=receipts;reply_trusted=7;reply_receipt_count=receipt_count;end endtask
 task respond(input bit a);
 begin reply=1;tick;reply=0;check(0,1,a);tick;check(0,0,0);end endtask
 initial begin
   for(integer i=0;i<3;i++)begin
    expected[i*448 +:128]=i+1;expected[i*448+128 +:64]=i+1;expected[i*448+192 +:256]=i+11;
    receipts[i*704 +:448]=expected[i*448 +:448];receipts[i*704+448 +:256]=plan;
   end
   rst=1;tick;rst=0;check(0,0,0);
   issue(1);respond(1);
   reply=1;tick;reply=0;check(0,0,0);
   request_id=1;start=1;tick;start=0;check(0,0,0);
   issue(2);reply_id=1;respond(0);
   issue(3);reply_generation=0;respond(0);
   issue(4);reply_plan=2;respond(0);
   issue(5);reply_receipts[192]=~reply_receipts[192];respond(0);
   issue(6);reply_trusted=3;respond(0);
   receipt_count=2;issue(7);respond(0);
   receipt_count=4;issue(8);respond(0);
   receipt_count=3;issue(9);reply_receipt_count=2;respond(0);
   issue(10);receipt_count=1;plan=2;expected=0;receipts=0;respond(1); // retained exact snapshot
   receipt_count=3;issue(11);generation=2;tick;check(0,1,0);
   rst=1;tick;rst=0;check(0,0,0);
   issue(1);reply_generation=1;respond(0);
   $display("HDL_AUTH_ENVELOPE_PASS checks=%0d guest_atto=0",checks);$finish;
 end
endmodule
