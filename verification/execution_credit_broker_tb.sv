// Independent finite-state oracle, same nine operations/depth as native
// host census. All four lane admission combinations tested separately.
module credit_broker_case #(parameter integer CAP=1)(output reg done=0);
  reg clk=0,rst=0;
  reg [2:0] op=0;
  reg [1:0] lane=0;
  reg [1:0] receipt_epoch=0;
  reg owner_match=0,physically_quiescent=0,pending_value=0;
  wire accepted,control_pending;
  wire [1:0] acquired_epoch;
  wire [2:0] used;
  atto_execution_credit_broker #(.CAPACITY(CAP),.EPOCH_BITS(2),.MAX_EPOCH(2)) dut(
    .clk(clk),.rst(rst),.op(op),.lane(lane),.receipt_epoch(receipt_epoch),
    .owner_match(owner_match),.physically_quiescent(physically_quiescent),
    .pending_value(pending_value),.accepted(accepted),.acquired_epoch(acquired_epoch),
    .used(used),.control_pending(control_pending));
  integer phase[0:1],generation[0:1],saved[0:1];
  integer code,step,digits,action,idx,expected_used,traces,transitions;
  integer mask,pending,i,j,occupied,admission_cases;
  integer stale_lane,stale_epoch;
  reg stale,expected,p;
  task tick;
    begin #1;clk=1;#1;clk=0;end
  endtask
  task initialize;
    begin rst=1;op=0;tick();rst=0;
      if(used!==0 || control_pending!==0 || accepted!==0)$fatal(1,"reset invariant");
    end
  endtask
  task issue(input [2:0] cmd,input [1:0] target,input [1:0] receipt,
             input own,input quiet,input pend,input want);
    begin
      op=cmd;lane=target;receipt_epoch=receipt;owner_match=own;
      physically_quiescent=quiet;pending_value=pend;tick();
      if(accepted!==want)$fatal(1,"credit transition cap=%0d trace=%0d step=%0d op=%0d got=%0d want=%0d",CAP,code,step,action,accepted,want);
      if((cmd!=1 || !want) && acquired_epoch!==0)$fatal(1,"unexpected acquisition receipt");
    end
  endtask
  initial begin
    traces=0;transitions=0;admission_cases=0;code=0;step=0;action=0;
    // Four-lane admission table (376 cases summed over capacities).
    for(mask=0;mask<16;mask=mask+1)begin
      occupied=0;
      for(j=0;j<4;j=j+1)occupied=occupied+((mask>>j)&1);
      if(occupied<=CAP)for(pending=0;pending<2;pending=pending+1)
        for(i=0;i<4;i=i+1)begin
          initialize();
          for(j=0;j<4;j=j+1)if((mask>>j)&1)issue(1,j,0,0,0,0,1);
          issue(4,0,0,0,0,pending,1);
          expected=(((mask>>i)&1)==0)&&occupied<CAP&&(!pending||i==3||occupied+1<CAP);
          issue(1,i,0,0,0,0,expected);
          if(used!==occupied+expected)$fatal(1,"four lane admission census");
          admission_cases=admission_cases+1;
        end
    end
    if(CAP<=2)for(code=0;code<59049;code=code+1)begin
      initialize();
      phase[0]=0;phase[1]=0;generation[0]=0;generation[1]=0;
      saved[0]=0;saved[1]=0;stale=0;stale_lane=0;stale_epoch=0;
      p=0;digits=code;
      for(step=0;step<5;step=step+1)begin
        action=digits%9;digits=digits/9;
        expected_used=(phase[0]!=0)+(phase[1]!=0);
        if(action<2)begin
          idx=action;
          expected=phase[idx]==0&&generation[idx]<2&&expected_used<CAP&&
                   !(idx==0&&p&&expected_used+1==CAP);
          issue(1,idx==0?0:3,0,0,0,0,expected);
          if(expected)begin
            generation[idx]=generation[idx]+1;
            if(acquired_epoch!==generation[idx])$fatal(1,"epoch mismatch");
            saved[idx]=generation[idx];phase[idx]=1;
          end
        end else if(action==2)begin
          expected=phase[0]==1;
          issue(2,0,saved[0],saved[0]!=0,0,0,expected);
          if(expected)phase[0]=2;
        end else if(action==3)begin
          issue(3,0,saved[0],saved[0]!=0,0,0,0);
        end else if(action==4||action==5)begin
          idx=action-4;expected=phase[idx]!=0;
          issue(3,idx==0?0:3,saved[idx],saved[idx]!=0,1,0,expected);
          if(expected)begin
            if(!stale)begin stale=1;stale_lane=idx==0?0:3;stale_epoch=saved[idx];end
            phase[idx]=0;
          end
        end else if(action==6||action==7)begin
          p=action==6;issue(4,0,0,0,0,p,1);
        end else begin
          issue(2,stale_lane,stale_epoch,stale,0,0,0);
          issue(3,stale_lane,stale_epoch,stale,1,0,0);
        end
        expected_used=(phase[0]!=0)+(phase[1]!=0);
        if(used!==expected_used||control_pending!==p)$fatal(1,"mixed lane snapshot cap=%0d trace=%0d step=%0d",CAP,code,step);
        transitions=transitions+1;
      end
      traces=traces+1;
    end
    if(CAP<=2&&(traces!=59049||transitions!=295245))$fatal(1,"trace coverage");
    $display("HDL_CREDIT_PASS cap=%0d admission=%0d traces=%0d transitions=%0d",CAP,admission_cases,traces,transitions);
    done=1;
  end
endmodule
module execution_credit_broker_tb;
  wire [3:0] done;
  credit_broker_case #(1) c1(done[0]);
  credit_broker_case #(2) c2(done[1]);
  credit_broker_case #(3) c3(done[2]);
  credit_broker_case #(4) c4(done[3]);
  initial begin wait(&done);$finish;end
endmodule
