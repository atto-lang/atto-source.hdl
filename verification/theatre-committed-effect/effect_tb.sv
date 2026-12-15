module tb;
 reg [2:0] count,resource_id;
 reg [63:0] epoch,delta;
 reg [4:0] trusted;
 reg [4599:0] messages;
 wire admit;
 committed_effect_gate dut(.*);
 localparam [647:0] PREFIX=648'h6174746f2d636f6d6d69747465642d6566666563742d666978747572652d76310007070707070707070707070707070707ff4859c23330a3cca4d8ad50591d85d308569547a148a030bbb3edc19355ee5d;
 integer m,i,n,checks;
 task check(input expected);begin #1;if(admit!==expected)$fatal(1,"gate mismatch");checks=checks+1;end endtask
 function [919:0] frame(input [7:0] id);begin frame={PREFIX,{16{8'd1}},64'd1,64'hfffffffffffffff9,8'd1,id};end endfunction
 initial begin
 checks=0;resource_id=1;epoch=1;delta=64'hfffffffffffffff9;
 for(m=0;m<32;m=m+1)begin
  messages=0;n=0;
  for(i=0;i<5;i=i+1)if(m&(1<<i))begin messages[n*920+:920]=frame(i+1);n=n+1;end
  count=n;trusted=(1<<n)-1;check(n>=3);
 end
 count=3;trusted=7;messages=0;messages[0+:920]=frame(1);messages[920+:920]=frame(2);messages[1840+:920]=frame(3);check(1);
 for(i=8;i<920;i=i+1)begin messages[i]=~messages[i];check(0);messages[i]=~messages[i];end
 trusted=3;check(0);trusted=15;check(0);trusted=7;
 messages[1840+:920]=frame(1);check(0);messages[1840+:920]=frame(3);check(1);
 epoch=2;check(0);epoch=1;delta=7;check(0);delta=64'hfffffffffffffff9;resource_id=2;check(0);
 $display("HDL_COMMITTED_EFFECT_PROOF_PASS checks=%0d guest_atto=0 host_crypto=1",checks);$finish;
 end
endmodule
