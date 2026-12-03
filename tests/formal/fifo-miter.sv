// Independent shift-queue specification. No circular indexing.
module fifo_miter #(
    parameter integer CAPACITY = 4,
    parameter integer DATA_WIDTH = 2
)(
    input wire clk, rst, in_valid, out_ready,
    input wire [DATA_WIDTH-1:0] in_data,
    output wire ok
);
    wire dut_ready, dut_valid;
    wire [DATA_WIDTH-1:0] dut_data;
    atto_fifo #(.CAPACITY(CAPACITY), .DATA_WIDTH(DATA_WIDTH)) dut (
        .clk(clk), .rst(rst), .in_valid(in_valid), .in_data(in_data),
        .in_ready(dut_ready), .out_valid(dut_valid), .out_data(dut_data),
        .out_ready(out_ready)
    );
    localparam integer N_W = $clog2(CAPACITY+1);
    reg [N_W-1:0] n;
    reg [DATA_WIDTH-1:0] queue [0:CAPACITY-1];
    wire spec_valid = !rst && n != 0;
    wire spec_pop = spec_valid && out_ready;
    wire spec_ready = !rst && (n < CAPACITY || spec_pop);
    wire spec_put = spec_ready && in_valid;
    wire [DATA_WIDTH-1:0] spec_data = spec_valid ? queue[0] : {DATA_WIDTH{1'b0}};
    assign ok = (dut_ready == spec_ready) && (dut_valid == spec_valid) && (dut_data == spec_data);
    integer i;
    always @(posedge clk) begin
        if (rst) n <= 0;
        else begin
            if (spec_pop)
                for (i=0; i<CAPACITY-1; i=i+1) queue[i] <= queue[i+1];
            if (spec_put) queue[spec_pop ? n-1'b1 : n] <= in_data;
            case ({spec_put, spec_pop})
                2'b10: n <= n + 1'b1;
                2'b01: n <= n - 1'b1;
                default: n <= n;
            endcase
        end
    end
endmodule
