// Exhaustive symbolic four-bit instance with representable fallback values.
// Independent widened integer reference; not a full-width SAT claim.
module nested_recovery_miter(
    input wire signed [3:0] a,b,c,d,prior,
    output wire ok
);
    wire signed [3:0] actual;
    wire [1:0] status;
    atto_nested_recovery_ref #(.W(4),.INNER_FALLBACK(4'sd3),.OUTER_FALLBACK(-4'sd5))
      dut(a,b,c,d,prior,actual,status);
    reg signed [31:0] product, inner_value, total, quotient;
    reg signed [3:0] expected;
    reg [1:0] want_status;
    always @* begin
        product = $signed(a) * $signed(b);
        inner_value = (product < -8 || product > 7) ? 3 : product;
        total = inner_value + $signed(c);
        quotient = 0;
        expected = prior;
        want_status = 0;
        if (total < -8 || total > 7) expected = -5;
        else if (d == 0) want_status = 2;
        else begin
            quotient = total / $signed(d);
            expected = (quotient < -8 || quotient > 7) ? -5 : quotient;
        end
    end
    assign ok = (actual == expected) && (status == want_status);
endmodule
