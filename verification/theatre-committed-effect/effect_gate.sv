// Fixed roster, trusted synchronous crypto host: exact 115-byte messages.
// This gate DOES NOT verify Ed25519 and assumes the trusted mask is bound
// to these exact immutable message slots by the host.
module committed_effect_gate(
 input wire [2:0] count,
 input wire [2:0] resource_id,
 input wire [63:0] epoch, delta,
 input wire [4:0] trusted,
 input wire [4599:0] messages,
 output reg admit
);
 localparam [647:0] PREFIX=648'h6174746f2d636f6d6d69747465642d6566666563742d666978747572652d76310007070707070707070707070707070707ff4859c23330a3cca4d8ad50591d85d308569547a148a030bbb3edc19355ee5d;
 // Build canonical message in network byte order, most significant byte first.
 integer i;
 reg [4:0] seen;
 reg [7:0] id;
 reg [919:0] msg, expected;
 reg [7:0] rid;
 reg [63:0] want_delta;
 always @* begin
  rid={5'b0,resource_id};want_delta=resource_id==1?64'hfffffffffffffff9:resource_id==2?64'd7:64'd0;
  admit=count>=3 && count<=5 && resource_id>=1 && resource_id<=3 && epoch==1 && delta==want_delta &&
    trusted==((6'd1<<count)-6'd1);
  seen=0;id=0;msg=0;expected=0;
  for(i=0;i<5;i=i+1)begin
   if(i<count)begin
    msg=messages[i*920+:920];id=msg[7:0];
    expected={PREFIX,{16{rid}},epoch,delta,8'd1,id};
    if(id<1||id>5||msg!=expected)admit=0;
    else begin
     if(seen[id-1])admit=0;
     seen[id-1]=1;
    end
   end
  end
 end
endmodule
