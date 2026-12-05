// Actual RTL test: two independent FIFOs share a clock, not queue credit.
// No claim of compiler lowering, CDC, or hardware timing.
module fifo_independent_lanes_tb;
  reg clk=0, rst=1;
  reg av=0, ar=0, bv=0, br=0;
  reg [7:0] ad=0, bd=0;
  wire ai, ao, bi, bo;
  wire [7:0] aq,bq;
  atto_fifo #(.CAPACITY(1),.DATA_WIDTH(8)) a(clk,rst,av,ad,ai,ao,aq,ar);
  atto_fifo #(.CAPACITY(3),.DATA_WIDTH(8)) b(clk,rst,bv,bd,bi,bo,bq,br);
  task tick;
    begin #1; clk=1; #1; clk=0; #1; end
  endtask
  integer i;
  initial begin
    tick();
    rst=0; av=1; ad=8'hA5; bv=1; bd=0;
    tick();
    // A remains full and stalled while B accepts and drains 64 items.
    ad=8'hFF;
    for(i=0;i<64;i=i+1) begin
      bv=0; br=1; #1;
      if(ai!==1'b0 || ao!==1'b1 || aq!==8'hA5)
        $fatal(1,"stalled A changed at cycle %0d",i);
      if(bo!==1'b1 || bq!==i[7:0])
        $fatal(1,"B ordering mismatch at cycle %0d",i);
      tick();
      if(bo!==1'b0) $fatal(1,"B failed to drain");
      if(i<63) begin
        bv=1; br=0; bd=i+1; #1;
        if(bi!==1'b1) $fatal(1,"B admission blocked by A");
        tick();
      end
    end
    // Full A can exchange its head only when downstream accepts it.
    ar=1; #1;
    if(ai!==1'b1 || aq!==8'hA5) $fatal(1,"full A exchange");
    tick(); av=0; #1;
    if(ao!==1'b1 || aq!==8'hFF) $fatal(1,"replacement lost");
    tick(); #1;
    if(ao!==1'b0 || bo!==1'b0) $fatal(1,"nonempty after drain");
    $display("FIFO_INDEPENDENT_LANES_PASS peer_records=64");
    $finish;
  end
endmodule
