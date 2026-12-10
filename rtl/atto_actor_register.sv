// Single-clock fixed-width transactional register prototype, not guest actor lowering.
// Each accepted read or write returns the pre-edge value exactly once unless reset flushes it.
// A write commits only at the accepted request edge. The reply FIFO is bounded to one.
module atto_actor_register #(
    parameter integer WIDTH = 8
)(
    input wire clk, rst,
    input wire request_valid, request_write,
    input wire [WIDTH-1:0] request_data,
    output wire request_ready,
    output wire reply_valid,
    output wire [WIDTH-1:0] reply_data,
    input wire reply_ready
);
    reg [WIDTH-1:0] value;
    wire accepted = request_valid && request_ready;
    atto_fifo #(.CAPACITY(1), .DATA_WIDTH(WIDTH)) replies (
        .clk(clk), .rst(rst),
        .in_valid(request_valid), .in_data(value), .in_ready(request_ready),
        .out_valid(reply_valid), .out_data(reply_data), .out_ready(reply_ready)
    );
    always @(posedge clk) begin
        if (rst) value <= {WIDTH{1'b0}};
        else if (accepted && request_write) value <= request_data;
    end
endmodule
