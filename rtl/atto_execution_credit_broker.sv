// Experimental single-clock execution-credit broker.
// Command bus, owner_match and physical quiescence MUST be trusted host inputs.
// Reset is initialization only: system must drain/invalidate old receipts
// before reset. No guest authorization, CDC, scheduler, or timing claim.
module atto_execution_credit_broker #(
  parameter integer CAPACITY=4,
  parameter integer EPOCH_BITS=64,
  parameter [EPOCH_BITS-1:0] MAX_EPOCH={EPOCH_BITS{1'b1}}
)(
  input wire clk, rst,
  input wire [2:0] op,
  input wire [1:0] lane,
  input wire [EPOCH_BITS-1:0] receipt_epoch,
  input wire owner_match, physically_quiescent, pending_value,
  output reg accepted,
  output reg [EPOCH_BITS-1:0] acquired_epoch,
  output reg [2:0] used,
  output reg control_pending
);
  localparam [2:0] ACQUIRE=1, CANCEL=2, RETIRE=3, PENDING=4;
  localparam [1:0] IDLE=0, RUNNING=1, CANCELLING=2, CONTROL=3;
  reg [1:0] phase[0:3];
  reg [EPOCH_BITS-1:0] epoch[0:3];
  wire authentic = owner_match && phase[lane]!=IDLE && epoch[lane]==receipt_epoch;
  wire reserve_control = control_pending && lane!=CONTROL && used==CAPACITY-1;
  integer i;
  always @(posedge clk) begin
    accepted<=0; acquired_epoch<=0;
    if(rst) begin
      used<=0; control_pending<=0;
      for(i=0;i<4;i=i+1)begin phase[i]<=IDLE;epoch[i]<=0;end
    end else begin
      case(op)
        ACQUIRE: if(phase[lane]==IDLE && epoch[lane]<MAX_EPOCH &&
                    used<CAPACITY && !reserve_control) begin
          phase[lane]<=RUNNING;
          epoch[lane]<=epoch[lane]+1'b1;
          acquired_epoch<=epoch[lane]+1'b1;
          used<=used+1'b1; accepted<=1;
        end
        CANCEL: if(authentic && phase[lane]==RUNNING) begin
          phase[lane]<=CANCELLING; accepted<=1;
        end
        RETIRE: if(authentic && physically_quiescent && used!=0) begin
          phase[lane]<=IDLE;used<=used-1'b1;accepted<=1;
        end
        PENDING: begin control_pending<=pending_value;accepted<=1;end
        default: begin end
      endcase
    end
  end

`ifdef FORMAL
  // Bounded checking harness: at least the first sampled cycle is reset.
  // No claim about stale receipt validity across a system reset.
  reg f_valid=0;
  always @(posedge clk) begin
    f_valid<=1;
    if(f_valid) begin
      assert(used<=CAPACITY);
      assert(used==((phase[0]!=IDLE)?3'd1:3'd0)+
                   ((phase[1]!=IDLE)?3'd1:3'd0)+
                   ((phase[2]!=IDLE)?3'd1:3'd0)+
                   ((phase[3]!=IDLE)?3'd1:3'd0));
      if($past(rst)) begin
        assert(used==0 && !control_pending && !accepted);
      end else begin
        if(!accepted) assert(used==$past(used));
        if($past(op)==CANCEL) assert(used==$past(used));
        if($past(op)==RETIRE && (!$past(owner_match)||!$past(physically_quiescent)))
          assert(!accepted);
        if($past(op)==ACQUIRE && $past(reserve_control)) assert(!accepted);
        if($past(op)!=PENDING) assert(control_pending==$past(control_pending));
      end
    end
  end
  genvar j;
  generate for(j=0;j<4;j=j+1)begin: proof_lane
    always @(posedge clk) if(f_valid) begin
      assert(phase[j]<=CANCELLING);
      assert(epoch[j]<=MAX_EPOCH);
      if(phase[j]!=IDLE) assert(epoch[j]!=0);
      if(!$past(rst)) begin
        assert(epoch[j]>=$past(epoch[j]));
        if($past(lane)!=j || $past(op)!=ACQUIRE || !accepted)
          assert(epoch[j]==$past(epoch[j]));
      end
    end
  end endgenerate
`endif
endmodule
