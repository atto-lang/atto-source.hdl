// Experimental one-address, two-participant, serialized MSI controller.
// Internal snoop/writeback, not an asynchronous bus. Reset destroys all data.
// One accepted transaction at a time; response holds until consumed.
module atto_msi_pair #(parameter integer WIDTH=8)(
 input wire clk,rst,
 input wire valid0,valid1,write0,write1,
 input wire [WIDTH-1:0] data0,data1,
 output wire ready0,ready1,
 output wire rsp_valid,rsp_core,
 output wire [WIDTH-1:0] rsp_data,
 input wire rsp_ready,
 output wire [1:0] state0,state1,
 output wire [WIDTH-1:0] line0,line1,backing,
 output wire dirty_pending,
 output wire [WIDTH-1:0] dirty_value
);
 localparam [1:0] I=0,S=1,M=2;
 localparam [2:0] IDLE=0,SNOOP=1,WRITEBACK=2,COMMIT=3,RESPONSE=4;
 reg [2:0] phase;
 reg prefer1,core,wr;
 reg [WIDTH-1:0] data,result,mem,cache0,cache1,saved;
 reg [1:0] c0,c1;
 reg dirty;
 assign ready0=!rst && phase==IDLE && valid0 && (!valid1||!prefer1);
 assign ready1=!rst && phase==IDLE && valid1 && (!valid0||prefer1);
 assign rsp_valid=!rst && phase==RESPONSE;
 assign rsp_core=rsp_valid?core:1'b0;
 assign rsp_data=rsp_valid?result:{WIDTH{1'b0}};
 assign state0=c0; assign state1=c1;
 assign line0=cache0; assign line1=cache1; assign backing=mem;
 assign dirty_pending=dirty; assign dirty_value=saved;
 always @(posedge clk) begin
  if(rst) begin
   phase<=IDLE; prefer1<=0; core<=0; wr<=0; data<=0; result<=0;
   mem<=0; cache0<=0; cache1<=0; saved<=0; dirty<=0; c0<=I; c1<=I;
  end else case(phase)
   IDLE: if(ready0||ready1) begin
    core<=ready1; prefer1<=ready0; wr<=ready1?write1:write0;
    data<=ready1?data1:data0; phase<=SNOOP;
   end
   SNOOP: begin
    if(core) begin
     dirty<=c0==M; saved<=cache0;
     if(wr)c0<=I; else if(c0==M)c0<=S;
    end else begin
     dirty<=c1==M; saved<=cache1;
     if(wr)c1<=I; else if(c1==M)c1<=S;
    end
    phase<=WRITEBACK;
   end
   WRITEBACK: begin
    if(dirty)mem<=saved;
    dirty<=0; phase<=COMMIT;
   end
   COMMIT: begin
    if(wr)begin
     if(core)begin c1<=M; cache1<=data; end
     else begin c0<=M; cache0<=data; end
     result<=data;
    end else if(core)begin
     result<=c1==I?mem:cache1;
     if(c1==I)begin c1<=S; cache1<=mem; end
    end else begin
     result<=c0==I?mem:cache0;
     if(c0==I)begin c0<=S; cache0<=mem; end
    end
    phase<=RESPONSE;
   end
   RESPONSE: if(rsp_ready)phase<=IDLE;
   default: phase<=IDLE;
  endcase
 end
endmodule
