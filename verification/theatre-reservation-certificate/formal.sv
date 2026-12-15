module formal_top(input wire clk,input wire [4:0] mask,reply_mask,trust,input wire [259:0] response_context,input wire [2559:0] response_signatures,input wire [63:0] response_generation,response_id);
 localparam [259:0] C={256'hf5a5c89b9dc480de4742fc69e22dbebd441ffe8548da5c73d8cff2af2ce03a61,4'b0110};
 localparam [2559:0] P={80{32'h12345678}};
 reg [2:0] step=0;
 reg expected=0,issued=0;
 wire busy,done,admitted;
 wire [2:0] count={2'b0,mask[0]}+{2'b0,mask[1]}+{2'b0,mask[2]}+{2'b0,mask[3]}+{2'b0,mask[4]};
 reg [4:0] saved_mask;
 reservation_cert_envelope dut(.clk(clk),.rst(step==0),.start(step==1),.reply(step==2||step==3),
 .generation(64'd1),.request_id(64'd1),.reply_generation(response_generation),.reply_id(response_id),
 .context_bits(C),.reply_context(response_context),.voters(mask),.reply_voters(reply_mask),.authenticated(trust),
 .signatures(P),.reply_signatures(response_signatures),.busy(busy),.done(done),.admitted(admitted));
 always @(posedge clk)begin
  if(step<5)step<=step+1;
  if(step==1)begin issued<=count>=3;saved_mask<=mask;end
  if(step==2)expected<=issued&&response_generation==1&&response_id==1&&response_context==C&&response_signatures==P&&reply_mask==saved_mask&&trust==saved_mask;
 end
 always @* begin
  if(step==2)begin assert(busy==issued);assert(done==!issued);assert(!admitted);end
  if(step==3)begin assert(done==issued);assert(!busy);assert(admitted==expected);end
  if(step==4)begin assert(!admitted);assert(!done);end
 end
endmodule
