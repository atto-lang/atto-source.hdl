// Actual RTL bounded SAT check: single valid receipt, symbolic response fields.
// No cryptographic verifier; fresh reset generation and trusted reply source
// remain environmental obligations. This is a bounded six-step proof.
module auth_formal(input wire clk,
 input wire [63:0] response_generation,response_id,
 input wire [255:0] response_plan,
 input wire [3519:0] response_receipts,
 input wire [4:0] response_trusted,
 input wire [2:0] input_receipt_count, response_receipt_count);
 reg [2:0] step=0;
 reg should_accept=0;
 reg [2:0] captured_count=0;
 wire rst=(step==0);
 wire start=(step==1);
 wire reply=(step==2||step==3);
 wire [447:0] participant={256'd11,64'd1,128'd1};
 wire [2239:0] expected={1792'd0,participant};
 wire [3519:0] receipts={2816'd0,256'd1,participant};
 wire busy,done,admitted;
 theatre_auth_envelope dut(.clk(clk),.rst(rst),.start(start),
   .generation(64'd1),.request_id(64'd1),.count(3'd1),.receipt_count(input_receipt_count),.plan(256'd1),
   .expected(expected),.receipts(receipts),.reply(reply),
   .reply_generation(response_generation),.reply_id(response_id),
   .reply_plan(response_plan),.reply_receipt_count(response_receipt_count),.reply_receipts(response_receipts),
   .reply_trusted(response_trusted),.busy(busy),.done(done),.admitted(admitted));
 always @(posedge clk) begin
   if(step<5)step<=step+1;
   if(step==1)captured_count<=input_receipt_count;
   if(step==2)should_accept<=response_generation==1&&response_id==1&&
        captured_count==1&&response_receipt_count==captured_count&&response_plan==1&&response_receipts==receipts&&response_trusted[0];
 end
 always @* begin
   if(step==2)begin assert(busy);assert(!done);assert(!admitted);end
   if(step==3)begin assert(!busy);assert(done);assert(admitted==should_accept);end
   // Reply stays asserted one extra cycle. Must never admit twice.
   if(step>=4)begin assert(!busy);assert(!done);assert(!admitted);end
 end
endmodule
