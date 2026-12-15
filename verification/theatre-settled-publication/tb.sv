module tb;
 reg clk=0;always #5 clk=~clk;
 reg rst=0,start=0,reply=0;
 reg [63:0] generation=1,request_id=0,reply_generation=1,reply_id=0;
 localparam [767:0] S=768'h8c44904780205e88b767f7511c8558198bdf48f9485f05b08b65d2a05b29b18b2bf636cdea5d6b9cce68ca4c2a807c1b0acfc419a55aee36d61f670f68214dcdc67dcc325904d10f3947ff8f56f31db26d8a98fd981fe0be4541f5b9d0409478;
 reg [767:0] scope=S,reply_scope=S;
 reg [2047:0] proof={64{32'h12345678}},reply_proof;
 reg [3:0] trusted=15;
 wire busy,done,admitted;
 settled_publication_envelope dut(.*);
 integer i,checks=0;
 task tick;begin @(posedge clk);#1;end endtask
 task check(input bit b,input bit d,input bit a);begin if(busy!==b||done!==d||admitted!==a)$fatal(1,"check %0d",checks);checks=checks+1;end endtask
 task issue;begin request_id=request_id+1;start=1;tick;start=0;check(1,0,0);reply_id=request_id;reply_generation=generation;reply_scope=scope;reply_proof=proof;trusted=15;end endtask
 task respond(input bit a);begin reply=1;tick;reply=0;check(0,1,a);tick;check(0,0,0);end endtask
 initial begin
  rst=1;tick;rst=0;check(0,0,0);
  for(i=0;i<2048;i=i+1)begin issue;reply_proof[i]=~reply_proof[i];respond(0);end
  for(i=0;i<768;i=i+1)begin issue;reply_scope[i]=~reply_scope[i];respond(0);end
  for(i=0;i<15;i=i+1)begin issue;trusted=i;respond(0);end
  for(i=0;i<768;i=i+1)begin scope[i]=~scope[i];request_id=request_id+1;start=1;tick;start=0;check(0,1,0);scope[i]=~scope[i];tick;check(0,0,0);end
  issue;reply_id=reply_id-1;respond(0);issue;reply_generation=0;respond(0);
  issue;proof=~proof;scope=0;respond(1);scope=S;
  start=1;tick;start=0;check(0,0,0);
  issue;generation=2;tick;check(0,1,0);
  rst=1;tick;rst=0;request_id=0;issue;reply_generation=1;respond(0);
  issue;respond(1);
  $display("HDL_SETTLED_PUBLICATION_PASS checks=%0d proof_bits=2048 reply_scope_bits=768 input_scope_bits=768 host_crypto=1 guest_atto=0",checks);$finish;
 end
endmodule
