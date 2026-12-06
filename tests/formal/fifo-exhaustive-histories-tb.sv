// Exhaustive finite ready/valid histories on the actual experimental RTL.
// Synchronous single-clock domain only. Reset discards queued values; no close API.
module fifo_history_case #(parameter integer CAP=1)(output reg done=0);
  reg clk=0,rst=1,in_valid=0,out_ready=0;
  reg [7:0] in_data=0;
  wire in_ready,out_valid;
  wire [7:0] out_data;
  atto_fifo #(.CAPACITY(CAP),.DATA_WIDTH(8)) dut(clk,rst,in_valid,in_data,in_ready,out_valid,out_data,out_ready);
  reg [7:0] model[0:CAP-1];
  integer count=0, cycles=0, histories=0, resets=0, exchanges=0, stalls=0;
  task step(input integer op,input reg [7:0] value);
    reg expect_in,expect_out,pop,put;
    integer j;
    begin
      rst=(op==6); in_valid=(op==2||op==3||op==4||op==5);
      out_ready=(op==1||op==4||op==5); in_data=value;
      expect_out=!rst && count>0;
      pop=expect_out && out_ready;
      expect_in=!rst && (count<CAP || pop);
      put=in_valid && expect_in;
      #1;
      if(in_ready!==expect_in || out_valid!==expect_out ||
         out_data!==(expect_out?model[0]:8'h00))
        $fatal(1,"capacity=%0d history=%0d cycle=%0d op=%0d count=%0d",CAP,histories,cycles,op,count);
      if(rst)begin if(count>0)resets=resets+1; count=0; end
      else begin
        if(count==CAP && pop && put)exchanges=exchanges+1;
        if(expect_out && !out_ready)stalls=stalls+1;
        if(pop)begin for(j=0;j<CAP-1;j=j+1)model[j]=model[j+1]; count=count-1; end
        if(put)begin model[count]=value; count=count+1; end
      end
      if(count<0 || count>CAP)$fatal(1,"oracle count");
      clk=1; #1; clk=0; #1; cycles=cycles+1;
    end
  endtask
  integer seed,code,encoded,k,op,fill;
  initial begin
    for(seed=0;seed<3;seed=seed+1)begin
      for(code=0;code<16807;code=code+1)begin
        step(6,0);
        fill=seed==0?0:seed==1?1:CAP;
        for(k=0;k<fill;k=k+1)step(2,8'd10+k);
        encoded=code;
        for(k=0;k<5;k=k+1)begin
          op=encoded%7; encoded=encoded/7;
          step(op,(op==3||op==5)?8'd1:8'd0);
        end
        for(k=0;k<CAP+1;k=k+1)step(1,0);
        histories=histories+1;
      end
    end
    if(histories!=50421 || resets==0 || exchanges==0 || stalls==0)$fatal(1,"coverage");
    $display("FIFO_EXHAUSTIVE_PASS capacity=%0d histories=%0d cycles=%0d resets=%0d exchanges=%0d stalls=%0d",CAP,histories,cycles,resets,exchanges,stalls);
    done=1;
  end
endmodule
module fifo_exhaustive_histories_tb;
  wire a,b,c;
  fifo_history_case #(.CAP(1)) one(a);
  fifo_history_case #(.CAP(2)) two(b);
  fifo_history_case #(.CAP(3)) three(c);
  initial begin wait(a&&b&&c); $display("FIFO_EXHAUSTIVE_ALL_PASS histories=151263"); $finish; end
endmodule
