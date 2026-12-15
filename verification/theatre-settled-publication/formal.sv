module formal_top(input wire clk,input wire [2047:0] candidate,input wire [767:0] response_scope,input wire [63:0] response_generation,response_id,input wire [3:0] trust);
 localparam [767:0] S=768'h8c44904780205e88b767f7511c8558198bdf48f9485f05b08b65d2a05b29b18b2bf636cdea5d6b9cce68ca4c2a807c1b0acfc419a55aee36d61f670f68214dcdc67dcc325904d10f3947ff8f56f31db26d8a98fd981fe0be4541f5b9d0409478;
 localparam [2047:0] P={64{32'h12345678}};
 reg [2:0] step=0;
 reg expected=0;
 wire busy,done,admitted;
 settled_publication_envelope dut(.clk(clk),.rst(step==0),.start(step==1),.reply(step==2||step==3),
 .generation(64'd1),.request_id(64'd1),.reply_generation(response_generation),.reply_id(response_id),
 .scope(S),.reply_scope(response_scope),.proof(P),.reply_proof(candidate),.trusted(trust),.busy(busy),.done(done),.admitted(admitted));
 always @(posedge clk)begin
  if(step<5)step<=step+1;
  if(step==2)expected<=response_generation==1&&response_id==1&&response_scope==S&&candidate==P&&trust==15;
 end
 always @* begin
  if(step==2)begin assert(busy);assert(!admitted);end
  if(step==3)begin assert(done);assert(!busy);assert(admitted==expected);end
  if(step==4)begin assert(!admitted);assert(!done);end
 end
endmodule
