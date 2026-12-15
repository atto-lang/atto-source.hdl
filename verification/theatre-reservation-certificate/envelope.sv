// Trusted host verifies the exact v2 certificate and returns valid-voter bits.
// Fixed five-voter fixture: hardware binds scope, transaction, observation,
// decision, voter mask, signatures, generation and request. No RTL Ed25519.
module reservation_cert_envelope(
 input wire clk,rst,start,reply,
 input wire [63:0] generation,request_id,reply_generation,reply_id,
 input wire [259:0] context_bits,reply_context,
 input wire [4:0] voters,reply_voters,authenticated,
 input wire [2559:0] signatures,reply_signatures,
 output reg busy,done,admitted
);
 localparam [255:0] SCOPE=256'hf5a5c89b9dc480de4742fc69e22dbebd441ffe8548da5c73d8cff2af2ce03a61;
 reg [63:0] g,id,high;
 reg [259:0] saved_context;
 reg [4:0] saved_voters;
 reg [2559:0] saved_signatures;
 function majority(input [4:0] mask);
 reg [2:0] n;integer i;
 begin n=0;for(i=0;i<5;i=i+1)n=n+{2'b0,mask[i]};majority=n>=3;end
 endfunction
 always @(posedge clk)begin
  if(rst)begin g<=generation;id<=0;high<=0;busy<=0;done<=0;admitted<=0;saved_context<=0;saved_voters<=0;saved_signatures<=0;end
  else begin
   done<=0;admitted<=0;
   if(busy)begin
    if(generation!=g)begin busy<=0;done<=1;end
    else if(reply)begin busy<=0;done<=1;
     if(reply_generation==g&&reply_id==id&&reply_context==saved_context&&reply_voters==saved_voters&&reply_signatures==saved_signatures&&authenticated==saved_voters&&majority(saved_voters))admitted<=1;
    end
   end else if(start&&generation==g&&g!=0&&request_id>high)begin
    high<=request_id;
    if(context_bits[259:4]==SCOPE&&context_bits[2:1]!=0&&majority(voters))begin busy<=1;id<=request_id;saved_context<=context_bits;saved_voters<=voters;saved_signatures<=signatures;end
    else done<=1;
   end
  end
 end
endmodule
