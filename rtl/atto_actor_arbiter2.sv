// Two-producer, single-clock round robin admission into a bounded response path.
// Fairness is in accepted transfers, not elapsed clocks. No clock-domain crossing.
module atto_actor_arbiter2 #(parameter integer WIDTH=8)(
    input wire clk,rst,
    input wire valid0,valid1,
    input wire [WIDTH-1:0] data0,data1,
    output wire ready0,ready1,
    output wire out_valid,
    output wire out_source,
    output wire [WIDTH-1:0] out_data,
    input wire out_ready
);
    reg prefer1;
    wire choose1 = valid1 && (!valid0 || prefer1);
    wire choose0 = valid0 && !choose1;
    wire fifo_ready;
    assign ready0 = choose0 && fifo_ready;
    assign ready1 = choose1 && fifo_ready;
    always @(posedge clk) begin
        if (rst) prefer1 <= 1'b0;
        else if (ready0) prefer1 <= 1'b1;
        else if (ready1) prefer1 <= 1'b0;
    end
    atto_fifo #(.CAPACITY(1), .DATA_WIDTH(WIDTH+1)) output_queue (
        .clk(clk), .rst(rst), .in_valid(choose0 || choose1),
        .in_data({choose1, choose1 ? data1 : data0}), .in_ready(fifo_ready),
        .out_valid(out_valid), .out_data({out_source,out_data}), .out_ready(out_ready)
    );
endmodule
