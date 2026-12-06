// Trusted single-clock command bus; one accepted command per cycle.
// No CPU memory ordering, CDC, actor authority or guest lowering claim.
// Reset is initialization only. The consumer must sample each valid response.
module atto_checked_atomic_step (
 input wire [63:0] value, a, b,
 input wire [3:0] op,
 input wire [2:0] order_code, failure_code,
 output reg [63:0] next_value, observed,
 output reg [1:0] status,
 output reg observed_valid
);
 localparam [1:0] OK=0, OVERFLOW=1, INVALID=2, MISMATCH=3;
 wire [63:0] sum=value+a, diff=value-a;
 wire add_over=(value[63]==a[63])&&(sum[63]!=value[63]);
 wire sub_over=(value[63]!=a[63])&&(diff[63]!=value[63]);
 wire cas_ok=order_code<=4 && (failure_code==0 ||
  (failure_code==1 && (order_code==1||order_code==3||order_code==4)) ||
  (failure_code==4 && order_code==4));
 reg valid_order;
 always @* begin
  case(op)
   0: valid_order=order_code==0||order_code==1||order_code==4;
   1: valid_order=order_code==0||order_code==2||order_code==4;
   3: valid_order=cas_ok;
   default: valid_order=op<=8 && order_code<=4;
  endcase
  next_value=value;observed=0;observed_valid=0;status=INVALID;
  if(valid_order) begin
   status=OK; observed=value; observed_valid=1;
   case(op)
    0: begin end
    1: begin next_value=a;observed=0;observed_valid=0;end
    2: next_value=a;
    3: if(value==a)next_value=b;else status=MISMATCH;
    4: if(add_over)begin status=OVERFLOW;observed=0;observed_valid=0;end
       else next_value=sum;
    5: if(sub_over)begin status=OVERFLOW;observed=0;observed_valid=0;end
       else next_value=diff;
    6: next_value=value&a;
    7: next_value=value|a;
    8: next_value=value^a;
    default: begin end
   endcase
  end
 end
endmodule

module atto_checked_atomic_i64 (
 input wire clk,rst,request_valid,
 input wire [3:0] op,
 input wire [2:0] order_code,failure_code,
 input wire [63:0] a,b,
 output wire request_ready,
 output reg response_valid,
 output reg [1:0] status,
 output reg observed_valid,
 output reg [63:0] observed,
 output reg [63:0] value
);
 wire [63:0] next_value,step_observed;
 wire [1:0] step_status;
 wire step_valid;
 assign request_ready=!rst;
 atto_checked_atomic_step step(value,a,b,op,order_code,failure_code,
  next_value,step_observed,step_status,step_valid);
 always @(posedge clk) begin
  if(rst) begin value<=0;response_valid<=0;status<=0;observed<=0;observed_valid<=0;end
  else begin
   response_valid<=request_valid;
   if(request_valid)begin value<=next_value;status<=step_status;observed<=step_observed;observed_valid<=step_valid;end
   else begin status<=0;observed<=0;observed_valid<=0;end
  end
 end
endmodule
