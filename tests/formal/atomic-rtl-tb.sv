module atomic_rtl_tb;
 reg clk=0,rst=1,request_valid=0;
 reg [3:0] op=0;reg [2:0] order_code=4,failure_code=4;
 reg [63:0] a=0,b=0;
 wire request_ready,response_valid,observed_valid;
 wire [1:0] status;wire [63:0] observed,value;
 atto_checked_atomic_i64 dut(.*);
 reg [63:0] vals[0:10];integer i,j,o,k,cases=0;
 reg signed [64:0] w;
 reg [1:0] expect_status;
 task tick;begin #1;clk=1;#1;clk=0;#1;end endtask
 task command(input [3:0] code,input [2:0] ord,input [2:0] fail,input [63:0] x,y);
 begin request_valid=1;op=code;order_code=ord;failure_code=fail;a=x;b=y;tick;
 if(!response_valid||!request_ready)$fatal(1,"response handshake");end endtask
 task check(input [1:0] s,input ov,input [63:0] obs,final_v);
 begin if(status!==s||observed_valid!==ov||observed!==obs||value!==final_v)
 $fatal(1,"mismatch case=%0d status=%0d receipt=%h value=%h",cases,status,observed,value);end endtask
 initial begin
 vals[0]=64'h8000000000000000;vals[1]=vals[0]+1;vals[2]=64'hc000000000000000;
 vals[3]=-2;vals[4]=-1;vals[5]=0;vals[6]=1;vals[7]=2;
 vals[8]=64'h3fffffffffffffff;vals[9]=64'h7ffffffffffffffe;vals[10]=64'h7fffffffffffffff;
 tick;if(response_valid||request_ready||value!==0)$fatal(1,"reset");
 rst=0;
 for(i=0;i<11;i=i+1)for(j=0;j<11;j=j+1)for(o=-1;o<=5;o=o+1)for(k=0;k<2;k=k+1)begin
  command(1,4,4,vals[i],0);check(0,0,0,vals[i]);
  w=k?$signed({vals[i][63],vals[i]})-$signed({vals[j][63],vals[j]}):$signed({vals[i][63],vals[i]})+$signed({vals[j][63],vals[j]});
  expect_status=(o<0||o>4)?2:(w>65'sd9223372036854775807||w< -65'sd9223372036854775808)?1:0;
  command(k?5:4,o,4,vals[j],0);
  check(expect_status,expect_status==0,expect_status==0?vals[i]:64'd0,expect_status==0?w[63:0]:vals[i]);cases=cases+1;
 end
 command(1,4,4,6,0);check(0,0,0,6);
 command(6,4,4,3,0);check(0,1,6,2);
 command(7,4,4,4,0);check(0,1,2,6);
 command(8,4,4,3,0);check(0,1,6,5);
 command(2,4,4,42,0);check(0,1,5,42);
 command(3,4,4,41,7);check(3,1,42,42);
 command(3,4,4,42,7);check(0,1,42,7);
 command(0,4,4,0,0);check(0,1,7,7);
 command(3,0,4,7,8);check(2,0,0,7);
 request_valid=0;tick;if(response_valid||observed_valid||value!==7)$fatal(1,"idle");
 if(cases!=1694)$fatal(1,"census");
 $display("HDL_ATOMIC_RTL_PASS cases=%0d",cases);$finish;
 end
endmodule
