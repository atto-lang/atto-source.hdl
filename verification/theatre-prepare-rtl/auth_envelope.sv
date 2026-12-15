// Host-authentication response must refer to the precise pending request.
// Reset discards the pending request; a trusted host supplies a fresh session
// generation after reset. No cryptography or durable high-water in this RTL.
module theatre_auth_envelope(
 input wire clk, rst,
 input wire start,
 input wire [63:0] generation, request_id,
 input wire [2:0] count, receipt_count,
 input wire [255:0] plan,
 input wire [2239:0] expected,
 input wire [3519:0] receipts,
 input wire reply,
 input wire [63:0] reply_generation, reply_id,
 input wire [255:0] reply_plan,
 input wire [2:0] reply_receipt_count,
 input wire [3519:0] reply_receipts,
 input wire [4:0] reply_trusted,
 output reg busy, done, admitted
);
 reg [63:0] g, id, high;
 reg [2:0] n, rn;
 reg [255:0] h;
 reg [2239:0] p;
 reg [3519:0] r;
 wire structural;
 theatre_prepare_gate gate(.count(n),.receipt_count(rn),.plan(h),.expected(p),.receipts(r),.trusted(reply_trusted),.admitted(structural));
 always @(posedge clk) begin
   if(rst) begin
     busy<=0;done<=0;admitted<=0;g<=generation;id<=0;high<=0;n<=0;rn<=0;h<=0;p<=0;r<=0;
   end else begin
     done<=0;admitted<=0;
     if(busy) begin
       if(generation!=g) begin busy<=0;done<=1;end
       else if(reply) begin
         busy<=0;done<=1;
         if(reply_generation==g && reply_id==id && reply_plan==h && reply_receipts==r && reply_receipt_count==rn && structural) admitted<=1;
       end
     end else if(start && generation==g && generation!=0 && request_id>high) begin
       busy<=1;id<=request_id;high<=request_id;n<=count;rn<=receipt_count;h<=plan;p<=expected;r<=receipts;
     end
   end
 end
endmodule
