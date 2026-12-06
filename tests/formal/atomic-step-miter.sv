// Independent widened reference, every possible state and request, 64-bit.
module atomic_step_miter(
 input wire [63:0] value,a,b,
 input wire [3:0] op,
 input wire [2:0] order_code,failure_code,
 output wire ok
);
 wire [63:0] next_value,observed;
 wire [1:0] status;wire observed_valid;
 atto_checked_atomic_step dut(value,a,b,op,order_code,failure_code,next_value,observed,status,observed_valid);
 wire signed [64:0] av={a[63],a}, vv={value[63],value};
 wire signed [64:0] wide=(op==5)?vv-av:vv+av;
 wire overflow=(wide>65'sd9223372036854775807)||(wide< -65'sd9223372036854775808);
 reg [63:0] n,r;reg [1:0] s;reg rv;reg valid;
 always @* begin
  valid=0;
  case(op)
   0: valid=(8'b00010011>>order_code)&1;
   1: valid=(8'b00010101>>order_code)&1;
   2,4,5,6,7,8: valid=(8'b00011111>>order_code)&1;
   3: case(order_code)
       0,2: valid=failure_code==0;
       1,3: valid=failure_code<=1;
       4: valid=(8'b00010011>>failure_code)&1;
       default: valid=0;
      endcase
   default: valid=0;
  endcase
  n=value;r=0;s=2;rv=0;
  if(valid)begin
   s=0;rv=1;r=value;
   case(op)
    0: n=value;
    1: begin n=a;r=0;rv=0;end
    2: n=a;
    3: if(a==value)n=b;else s=3;
    4,5: if(overflow)begin s=1;r=0;rv=0;end else n=wide[63:0];
    6: n=value&a;
    7: n=value|a;
    8: n=value^a;
    default: begin end
   endcase
  end
 end
 assign ok=(next_value==n)&&(observed==r)&&(status==s)&&(observed_valid==rv);
endmodule
