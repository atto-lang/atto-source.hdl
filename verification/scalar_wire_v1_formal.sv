// Combinational refinement to an independent field decomposition.
module scalar_wire_v1_formal(input wire [63:0] bits,input wire [7:0] boolean_byte);
 wire [63:0] normalized,wire_bytes;
 wire admitted,bool_admitted,bool_value;
 scalar_wire_v1 dut(.*);
 wire is_nan = ((bits >> 52) & 64'h7ff)==2047 && (bits & 64'h000fffffffffffff)!=0;
 wire [63:0] expected = is_nan ? 64'h7ff8000000000000 : bits;
 always @* begin
   assert(normalized==expected);
   assert(admitted==(bits==expected));
   assert(bool_admitted==((boolean_byte==0)||(boolean_byte==1)));
   assert(bool_value==(boolean_byte==1));
 end
 genvar i;
 generate for(i=0;i<8;i=i+1) begin: byte_proof
   always @* assert(wire_bytes[63-i*8-:8]==expected[i*8+:8]);
 end endgenerate
endmodule
