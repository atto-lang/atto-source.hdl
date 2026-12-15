module tb;
 reg clk=0;always #5 clk=~clk;
 reg rst=0,start=0,reply=0;
 reg [63:0] generation=1,request_id=0,reply_generation=1,reply_id=0;
 localparam [259:0] C={256'hf5a5c89b9dc480de4742fc69e22dbebd441ffe8548da5c73d8cff2af2ce03a61,4'b0110};
 reg [259:0] context_bits=C,reply_context;
 reg [4:0] voters=7,reply_voters,authenticated;
 reg [2559:0] signatures={80{32'h12345678}},reply_signatures;
 wire busy,done,admitted;
 reservation_cert_envelope dut(.*);
 integer i,j,n,checks=0;
 task tick;begin @(posedge clk);#1;end endtask
 task check(input bit b,input bit d,input bit a);begin if(busy!==b||done!==d||admitted!==a)$fatal(1,"check %0d",checks);checks=checks+1;end endtask
 task issue;begin request_id=request_id+1;start=1;tick;start=0;check(1,0,0);reply_id=request_id;reply_generation=generation;reply_context=context_bits;reply_voters=voters;authenticated=voters;reply_signatures=signatures;end endtask
 task respond(input bit a);begin reply=1;tick;reply=0;check(0,1,a);tick;check(0,0,0);end endtask
 initial begin
  rst=1;tick;rst=0;check(0,0,0);
  for(i=0;i<32;i=i+1)begin voters=i;n=0;for(j=0;j<5;j=j+1)n=n+((i>>j)&1);
   if(n>=3)begin issue;respond(1);end
   else begin request_id=request_id+1;start=1;tick;start=0;check(0,1,0);tick;check(0,0,0);end
  end
  voters=7;
  for(i=0;i<2560;i=i+1)begin issue;reply_signatures[i]=~reply_signatures[i];respond(0);end
  for(i=0;i<260;i=i+1)begin issue;reply_context[i]=~reply_context[i];respond(0);end
  for(i=0;i<32;i=i+1)begin issue;authenticated=i;respond(i==7);end
  for(i=0;i<5;i=i+1)begin issue;reply_voters[i]=~reply_voters[i];respond(0);end
  issue;reply_id=reply_id-1;respond(0);issue;reply_generation=0;respond(0);
  context_bits=C^1;issue;respond(1);context_bits=C;
  issue;generation=2;tick;check(0,1,0);
  rst=1;tick;rst=0;request_id=0;issue;reply_generation=1;respond(0);issue;respond(1);
  $display("HDL_RESERVATION_CERTIFICATE_PASS checks=%0d subsets=32 proof_bits=2560 context_bits=260 trust_masks=32 host_crypto=1 guest_atto=0",checks);$finish;
 end
endmodule
