// Research-only clocked reference. Reset is initialization, not a live retirement API.
module continuation_pin_reference #(parameter integer MUTANT=0)(
 input wire clk, reset,
 input wire [2:0] op,
 input wire [1:0] token_generation, token_id,
 output reg [1:0] phase,generation,issued,active,
 output reg closed
);
 // phase 0 vacant, 1 live, 2 retired, 3 exhausted.
 always @(posedge clk) begin
  if(reset) begin phase<=0;generation<=0;issued<=0;active<=0;closed<=0;end
  else case(op)
   0: if(phase==0 && !closed && generation<3) begin phase<=1;generation<=generation+1'b1;issued<=0;active<=0;end
   1: if(phase==1 && !closed && issued<2) begin active[issued[0]]<=1'b1;issued<=issued+1'b1;end
   2: if(phase==1) phase<=2;
   3: if((phase==1||phase==2) && (token_generation==generation||MUTANT==2)
        && token_id<2 && active[token_id[0]]) active[token_id[0]]<=0;
   4: if(phase==2 && (active==0||MUTANT==1)) begin phase<=generation==3?3:0;active<=0;end
   5: closed<=1;
   default: begin end
  endcase
 end
endmodule
