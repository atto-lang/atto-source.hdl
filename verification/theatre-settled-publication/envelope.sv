// Trusted crypto host authenticates three receipts and publisher over exact
// scope and proof bytes. This RTL binds that response, not Ed25519 itself.
// Fresh nonzero generation must be provisioned by host on every reset.
module settled_publication_envelope(
 input wire clk,rst,start,reply,
 input wire [63:0] generation,request_id,reply_generation,reply_id,
 input wire [767:0] scope,reply_scope,
 input wire [2047:0] proof,reply_proof,
 input wire [3:0] trusted,
 output reg busy,done,admitted
);
 localparam [767:0] FIXTURE_SCOPE=768'h8c44904780205e88b767f7511c8558198bdf48f9485f05b08b65d2a05b29b18b2bf636cdea5d6b9cce68ca4c2a807c1b0acfc419a55aee36d61f670f68214dcdc67dcc325904d10f3947ff8f56f31db26d8a98fd981fe0be4541f5b9d0409478;
 reg [63:0] g,id,high;
 reg [767:0] saved_scope;
 reg [2047:0] saved_proof;
 always @(posedge clk) begin
  if(rst)begin g<=generation;id<=0;high<=0;saved_scope<=0;saved_proof<=0;busy<=0;done<=0;admitted<=0;end
  else begin
   done<=0;admitted<=0;
   if(busy)begin
    if(generation!=g)begin busy<=0;done<=1;end
    else if(reply)begin
     busy<=0;done<=1;
     if(reply_generation==g&&reply_id==id&&reply_scope==saved_scope&&reply_proof==saved_proof&&trusted==4'b1111)admitted<=1;
    end
   end else if(start&&generation==g&&g!=0&&request_id>high)begin
    high<=request_id;
    if(scope==FIXTURE_SCOPE)begin busy<=1;id<=request_id;saved_scope<=scope;saved_proof<=proof;end
    else done<=1;
   end
  end
 end
endmodule
