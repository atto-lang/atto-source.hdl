module effect_formal(input wire [919:0] candidate,input wire [4:0] trust);
 wire admit;
 wire [7:0] id=candidate[7:0];
 localparam [647:0] PREFIX=648'h6174746f2d636f6d6d69747465642d6566666563742d666978747572652d76310007070707070707070707070707070707ff4859c23330a3cca4d8ad50591d85d308569547a148a030bbb3edc19355ee5d;
 localparam [919:0] ONE={PREFIX,{16{8'd1}},64'd1,64'hfffffffffffffff9,8'd1,8'd1};
 localparam [919:0] TWO={PREFIX,{16{8'd1}},64'd1,64'hfffffffffffffff9,8'd1,8'd2};
 wire [919:0] expected={PREFIX,{16{8'd1}},64'd1,64'hfffffffffffffff9,8'd1,id};
 committed_effect_gate dut(.count(3'd3),.resource_id(3'd1),.epoch(64'd1),.delta(64'hfffffffffffffff9),.trusted(trust),.messages({1840'd0,candidate,TWO,ONE}),.admit(admit));
 always @* assert(admit==(trust==7&&id>=3&&id<=5&&candidate==expected));
endmodule
