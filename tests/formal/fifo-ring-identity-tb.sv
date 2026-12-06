// Actual RTL single-clock ready/valid wrap and reset; no actor close API.
module ring_identity_case #(parameter integer CAP=1)(output reg done=0);
  reg clk=0,rst=1,in_valid=0,out_ready=0;
  reg [31:0] in_data=0;
  wire in_ready,out_valid;
  wire [31:0] out_data;
  atto_fifo #(.CAPACITY(CAP),.DATA_WIDTH(32)) dut(clk,rst,in_valid,in_data,in_ready,out_valid,out_data,out_ready);
  reg [31:0] oracle[0:CAP-1];
  integer count=0,histories=0,exchanges=0,stalls=0,discards=0;
  task step(input reg reset,input reg send,input reg take,input reg [31:0] value);
    reg ev,er,pop,put;
    integer j;
    begin
      rst=reset;in_valid=send;out_ready=take;in_data=value;
      ev=!reset&&count>0;pop=ev&&take;er=!reset&&(count<CAP||pop);put=send&&er;
      #1;
      if(in_ready!==er || out_valid!==ev || out_data!==(ev?oracle[0]:32'b0))
        $fatal(1,"RING_IDENTITY_MISMATCH cap=%0d history=%0d count=%0d",CAP,histories,count);
      if(reset)begin if(count>0)discards=discards+1; count=0;end
      else begin
        if(count==CAP&&put&&pop)exchanges=exchanges+1;
        if(ev&&!take)stalls=stalls+1;
        if(pop)begin for(j=0;j<CAP-1;j=j+1)oracle[j]=oracle[j+1];count=count-1;end
        if(put)begin oracle[count]=value;count=count+1;end
      end
      if(count<0||count>CAP)$fatal(1,"oracle count");
      clk=1;#1;clk=0;#1;
    end
  endtask
  integer i,j,k,mode,serial;
  initial begin
    serial=1;
    for(mode=0;mode<2;mode=mode+1)
      for(i=0;i<=3*CAP;i=i+1)begin
        step(1,1,1,32'hffffffff);
        for(j=0;j<CAP;j=j+1)begin step(0,1,0,serial);serial=serial+1;end
        for(j=0;j<i;j=j+1)begin
          step(0,1,0,32'hdeadbeef); // full and stalled: reject
          step(0,1,1,serial);serial=serial+1; // exchange oldest for newest
        end
        if(mode==0)begin for(k=0;k<CAP;k=k+1)step(0,0,1,0);end
        else step(1,1,1,32'hffffffff); // reset, not a close/drain claim
        step(0,0,1,0);step(0,0,1,0);
        step(0,1,0,serial);serial=serial+1;
        step(0,0,1,0);step(0,0,1,0);
        histories=histories+1;
      end
    if(histories!=2*(3*CAP+1)||exchanges==0||stalls==0||discards==0)$fatal(1,"coverage");
    $display("HDL_RING_IDENTITY_PASS capacity=%0d histories=%0d",CAP,histories);done=1;
  end
endmodule
module fifo_ring_identity_tb;
  wire a,b,c,d,e,f;
  ring_identity_case #(.CAP(1)) one(a);
  ring_identity_case #(.CAP(2)) two(b);
  ring_identity_case #(.CAP(3)) three(c);
  ring_identity_case #(.CAP(4)) four(d);
  ring_identity_case #(.CAP(8)) eight(e);
  ring_identity_case #(.CAP(16)) sixteen(f);
  initial begin wait(a&&b&&c&&d&&e&&f);$display("HDL_RING_ALL_PASS histories=216 capacities=6");$finish;end
endmodule
