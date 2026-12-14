// Actual RTL differential scoreboard, long deterministic traffic and reset.
// Single clock; no CDC, synthesis timing, or actor compiler claim.
module fifo_long_wrap_case #(parameter integer CAP=5, WIDTH=32, SEED=1)(output reg done=0);
  reg clk=0,rst=1,in_valid=0,out_ready=0;
  reg [WIDTH-1:0] in_data=0;
  wire in_ready,out_valid;
  wire [WIDTH-1:0] out_data;
  atto_fifo #(.CAPACITY(CAP),.DATA_WIDTH(WIDTH)) dut(clk,rst,in_valid,in_data,in_ready,out_valid,out_data,out_ready);
  reg [WIDTH-1:0] queue[0:CAP-1];
  integer count=0,cycles=0,puts=0,pops=0,exchanges=0,stalls=0,flushes=0,discarded=0;
  reg [31:0] rng=SEED;
  function automatic [31:0] advance(input [31:0] x);
    reg [31:0] y;
    begin y=x^(x<<13); y=y^(y>>17); advance=y^(y<<5); end
  endfunction
  task tick(input reg reset,valid,ready,input reg [WIDTH-1:0] value);
    reg ov,ir,pop,put;
    integer j;
    begin
      rst=reset;in_valid=valid;out_ready=ready;in_data=value;
      ov=!reset && count>0;pop=ov&&ready;
      ir=!reset&&(count<CAP||pop);put=ir&&valid;
      #1;
      if(in_ready!==ir || out_valid!==ov || out_data!==(ov?queue[0]:{WIDTH{1'b0}}))
        $fatal(1,"FIFO_LONG_WRAP_MISMATCH cap=%0d width=%0d cycle=%0d count=%0d expected=%h actual=%h",CAP,WIDTH,cycles,count,ov?queue[0]:{WIDTH{1'b0}},out_data);
      if(reset)begin
        if(count>0)begin flushes=flushes+1;discarded=discarded+count;end
        count=0;
      end else begin
        if(count==CAP&&pop&&put)exchanges=exchanges+1;
        if(ov&&!ready)stalls=stalls+1;
        if(pop)begin
          for(j=0;j<CAP-1;j=j+1)queue[j]=queue[j+1];
          count=count-1;pops=pops+1;
        end
        if(put)begin queue[count]=value;count=count+1;puts=puts+1;end
      end
      if(count<0||count>CAP||puts-pops-discarded!=count)$fatal(1,"conservation");
      clk=1;#1;clk=0;#1;cycles=cycles+1;
    end
  endtask
  integer i,block_id;
  initial begin
    tick(1,1,1,0);
    // Repeatedly fill, stall with changing input, exchange at full occupancy
    // through multiple wraps, then reset with pending payloads.
    for(block_id=0;block_id<8;block_id=block_id+1)begin
      for(i=0;i<CAP;i=i+1)begin rng=advance(rng);tick(0,1,0,rng);end
      for(i=0;i<CAP+3;i=i+1)begin rng=advance(rng);tick(0,1,0,rng);end
      for(i=0;i<3*CAP+1;i=i+1)begin rng=advance(rng);tick(0,1,1,rng);end
      tick(1,1,1,rng);
    end
    for(i=0;i<20000;i=i+1)begin
      rng=advance(rng);
      tick((i%257)==256,rng[0],rng[7],rng);
    end
    for(i=0;i<CAP+1;i=i+1)tick(0,0,1,0);
    if(count!=0||exchanges<8*(3*CAP+1)||stalls<8*(CAP+3)||flushes<8||puts<1000||pops<1000)
      $fatal(1,"coverage");
    $display("FIFO_LONG_WRAP_PASS capacity=%0d width=%0d cycles=%0d puts=%0d pops=%0d exchanges=%0d stalls=%0d flushes=%0d discarded=%0d",CAP,WIDTH,cycles,puts,pops,exchanges,stalls,flushes,discarded);
    done=1;
  end
endmodule
module fifo_long_wrap_tb;
  wire a,b,c,d,e;
  fifo_long_wrap_case #(.CAP(5),.WIDTH(8),.SEED(12345)) p5(a);
  fifo_long_wrap_case #(.CAP(7),.WIDTH(32),.SEED(23456)) p7(b);
  fifo_long_wrap_case #(.CAP(17),.WIDTH(32),.SEED(34567)) p17(c);
  fifo_long_wrap_case #(.CAP(63),.WIDTH(32),.SEED(45678)) p63(d);
  fifo_long_wrap_case #(.CAP(64),.WIDTH(32),.SEED(56789)) p64(e);
  initial begin wait(a&&b&&c&&d&&e);$display("FIFO_LONG_WRAP_ALL_PASS profiles=5 random_cycles=100000");$finish;end
endmodule
