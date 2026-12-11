// Bounded scalar recovery reference, not Atto source-to-RTL lowering.
// The prior value models a caller-owned result slot. No write on divide zero.
module atto_nested_recovery_ref #(
    parameter integer W = 64,
    parameter signed [W-1:0] INNER_FALLBACK = 73,
    parameter signed [W-1:0] OUTER_FALLBACK = -91
)(
    input wire signed [W-1:0] a, b, c, d, prior,
    output reg signed [W-1:0] result,
    output reg [1:0] status
);
    localparam signed [W-1:0] MINIMUM = {1'b1,{(W-1){1'b0}}};
    localparam signed [W-1:0] NEG_ONE = {W{1'b1}};
    reg signed [2*W-1:0] product;
    reg signed [W-1:0] inner_value;
    reg signed [W:0] total;
    reg signed [W-1:0] numerator;
    always @* begin
        product = a * b;
        if (product != $signed({{W{product[W-1]}},product[W-1:0]}))
            inner_value = INNER_FALLBACK;
        else
            inner_value = product[W-1:0];
        total = $signed({inner_value[W-1],inner_value}) + $signed({c[W-1],c});
        numerator = total[W-1:0];
        status = 0;
        result = prior;
        if (total[W] != total[W-1])
            result = OUTER_FALLBACK;
        else if (d == 0)
            status = 2;
        else if (numerator == MINIMUM && d == NEG_ONE)
            result = OUTER_FALLBACK;
        else
            result = numerator / d;
    end
endmodule
