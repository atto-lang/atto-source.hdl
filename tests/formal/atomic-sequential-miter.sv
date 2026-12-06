// Sequential refinement of the already independently miter-qualified step.
// Single clock, always-consumed responses, synchronous reset, no CDC.
module atomic_sequential_miter(
 input wire clk,rst,request_valid,
 input wire [3:0] op,
 input wire [2:0] order_code,failure_code,
 input wire [63:0] a,b,
 output wire ok
);
 wire request_ready,response_valid,observed_valid;
 wire [1:0] status;
 wire [63:0] observed,value;
 atto_checked_atomic_i64 dut(.*);
 reg [63:0] ref_value,ref_observed;
 reg [1:0] ref_status;
 reg ref_valid,ref_observed_valid;
 wire [63:0] n,o;
 wire [1:0] s;
 wire ov;
 atto_checked_atomic_step reference_step(ref_value,a,b,op,order_code,failure_code,n,o,s,ov);
 always @(posedge clk) begin
   if(rst)begin
      ref_value<=0;ref_status<=0;ref_observed<=0;ref_valid<=0;ref_observed_valid<=0;
   end else begin
      ref_valid<=request_valid;
      ref_value<=request_valid?n:ref_value;
      ref_status<=request_valid?s:0;
      ref_observed<=request_valid?o:0;
      ref_observed_valid<=request_valid&&ov;
   end
 end
 assign ok=(request_ready==!rst)&&(value==ref_value)&&(status==ref_status)&&
           (observed==ref_observed)&&(response_valid==ref_valid)&&(observed_valid==ref_observed_valid);
endmodule
