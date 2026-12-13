// HOST_ONLY combinational bit-pattern reference, not Atto HDL lowering.
module scalar_wire_v1(input wire [63:0] bits, input wire [7:0] boolean_byte,
 output wire [63:0] normalized, output wire [63:0] wire_bytes,
 output wire admitted, output wire bool_admitted, output wire bool_value);
 assign normalized = (&bits[62:52] && |bits[51:0]) ? 64'h7ff8000000000000 : bits;
 assign wire_bytes = {normalized[7:0],normalized[15:8],normalized[23:16],normalized[31:24],
                     normalized[39:32],normalized[47:40],normalized[55:48],normalized[63:56]};
 assign admitted = (bits == normalized);
 assign bool_admitted = (boolean_byte <= 8'd1);
 assign bool_value = (boolean_byte == 8'd1);
endmodule
