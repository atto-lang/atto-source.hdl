// Serialized two-address MSI controller, one tagged line per participant.
// No independent hits, asynchronous acknowledgments, or reset persistence.
module atto_msi_two_address #(parameter integer WIDTH=8)(
 input wire clk,rst,
 input wire valid0,valid1,write0,write1,addr0,addr1,
 input wire [WIDTH-1:0] data0,data1,
 output wire ready0,ready1,rsp_valid,rsp_core,rsp_addr,
 output wire [WIDTH-1:0] rsp_data,
 input wire rsp_ready,
 output wire [1:0] state0,state1,
 output wire tag0,tag1,
 output wire [WIDTH-1:0] line0,line1,backing0,backing1,
 output wire dirty_pending,
 output wire [WIDTH-1:0] dirty_value
);
 localparam [1:0] I=0,S=1,M=2;
 localparam [2:0] IDLE=0,EVICT=1,SNOOP=2,WRITEBACK=3,COMMIT=4,RESPONSE=5;
 reg [2:0] phase;
 reg prefer1,core,wr,addr,t0,t1,dirty;
 reg [1:0] c0,c1;
 reg [WIDTH-1:0] data,result,mem0,mem1,cache0,cache1,saved;
 wire [WIDTH-1:0] addressed_mem=addr?mem1:mem0;
 assign ready0=!rst&&phase==IDLE&&valid0&&(!valid1||!prefer1);
 assign ready1=!rst&&phase==IDLE&&valid1&&(!valid0||prefer1);
 assign rsp_valid=!rst&&phase==RESPONSE;
 assign rsp_core=rsp_valid?core:0;
 assign rsp_addr=rsp_valid?addr:0;
 assign rsp_data=rsp_valid?result:0;
 assign state0=c0; assign state1=c1; assign tag0=t0; assign tag1=t1;
 assign line0=cache0; assign line1=cache1; assign backing0=mem0; assign backing1=mem1;
 assign dirty_pending=dirty; assign dirty_value=saved;
 always @(posedge clk) begin
  if(rst)begin
   phase<=IDLE;prefer1<=0;core<=0;wr<=0;addr<=0;t0<=0;t1<=0;dirty<=0;
   c0<=I;c1<=I;data<=0;result<=0;mem0<=0;mem1<=0;cache0<=0;cache1<=0;saved<=0;
  end else case(phase)
   IDLE: if(ready0||ready1)begin
    core<=ready1;prefer1<=ready0;wr<=ready1?write1:write0;
    addr<=ready1?addr1:addr0;data<=ready1?data1:data0;phase<=EVICT;
   end
   EVICT: begin
    if(core && c1!=I && t1!=addr)begin
     if(c1==M)begin if(t1)mem1<=cache1;else mem0<=cache1;end
     c1<=I;
    end
    if(!core && c0!=I && t0!=addr)begin
     if(c0==M)begin if(t0)mem1<=cache0;else mem0<=cache0;end
     c0<=I;
    end
    phase<=SNOOP;
   end
   SNOOP: begin
    dirty<=0;saved<=0;
    if(core && c0!=I && t0==addr)begin
     dirty<=c0==M;saved<=cache0;
     if(wr)c0<=I;else if(c0==M)c0<=S;
    end
    if(!core && c1!=I && t1==addr)begin
     dirty<=c1==M;saved<=cache1;
     if(wr)c1<=I;else if(c1==M)c1<=S;
    end
    phase<=WRITEBACK;
   end
   WRITEBACK: begin
    if(dirty)begin if(addr)mem1<=saved;else mem0<=saved;end
    dirty<=0;phase<=COMMIT;
   end
   COMMIT: begin
    if(wr)begin
     if(core)begin c1<=M;t1<=addr;cache1<=data;end
     else begin c0<=M;t0<=addr;cache0<=data;end
     result<=data;
    end else if(core)begin
     result<=c1==I?addressed_mem:cache1;
     if(c1==I)begin c1<=S;t1<=addr;cache1<=addressed_mem;end
    end else begin
     result<=c0==I?addressed_mem:cache0;
     if(c0==I)begin c0<=S;t0<=addr;cache0<=addressed_mem;end
    end
    phase<=RESPONSE;
   end
   RESPONSE:if(rsp_ready)phase<=IDLE;
   default:phase<=IDLE;
  endcase
 end
endmodule
