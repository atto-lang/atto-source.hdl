// Unbounded conditional progress using a reset base and inductive rank bound.
// Continuous requester valid, bounded response stalls, no reset after initialization.
// The peer valid, both data/addresses and operation inputs remain symbolic.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const rtl=readFileSync(new URL('../rtl/atto_msi_two_address.sv',import.meta.url),'utf8');
function once(s,a,b){if(s.split(a).length!==2)throw Error('anchor '+a);return s.replace(a,b);}
function observe(s){
 s=once(s,' output wire [WIDTH-1:0] dirty_value\n',' output wire [WIDTH-1:0] dirty_value,\n output wire [2:0] f_phase,\n output wire f_prefer,f_core\n');
 return once(s,' assign dirty_pending=dirty; assign dirty_value=saved;',' assign dirty_pending=dirty; assign dirty_value=saved;\n assign f_phase=phase; assign f_prefer=prefer1; assign f_core=core;');
}
function harness(w,who,k){return `module formal_top(input clk,rst,other,w0,w1,a0,a1,rr,input [${w-1}:0] d0,d1,output inv,ok,legal);
 wire r0,r1,rv,rc,ra,prefer,core;
 wire [2:0] phase;
 wire [${w-1}:0] out;
 atto_msi_two_address #(.WIDTH(${w})) dut(.clk(clk),.rst(rst),.valid0(${who===0?"1'b1":"other"}),.valid1(${who===1?"1'b1":"other"}),.write0(w0),.write1(w1),.addr0(a0),.addr1(a1),.data0(d0),.data1(d1),.ready0(r0),.ready1(r1),.rsp_valid(rv),.rsp_core(rc),.rsp_addr(ra),.rsp_data(out),.rsp_ready(rr),.f_phase(phase),.f_prefer(prefer),.f_core(core));
 wire grant=${who===0?'r0':'r1'};
 wire reply=rv&&rr&&(rc==1'b${who});
 reg [5:0] age,response_age;
 reg [3:0] stall;
 reg pending;
 // Rank is worst-case remaining edges to the next grant: busy phase
 // completion plus at most one competing transaction. No wrap.
 // legal permits at most k consecutive held-response cycles.
 assign legal=phase!=5 || rr || stall<4'd${k};
 wire [6:0] busy=phase==0 ? 7'd0 : 7'd${6+k}-{4'b0,phase}-{3'b0,stall};
 wire [6:0] rank=busy+(prefer==1'b${who} ? 7'd0 : 7'd${6+k});
 wire [7:0] total={2'b0,age}+{1'b0,rank};
 always @(posedge clk)begin
  if(rst)begin age<=0;response_age<=0;pending<=0;stall<=0;end
  else begin
   if(phase==5&&!rr)begin if(stall!=15)stall<=stall+1'b1;end else stall<=0;
   if(grant)age<=0;else if(age!=63)age<=age+1'b1;
   if(grant)begin pending<=1;response_age<=0;end
   else if(reply)begin pending<=0;response_age<=0;end
   else if(pending&&response_age!=63)response_age<=response_age+1'b1;
  end
 end
 assign inv=phase<=5 && stall<=4'd${k} && (phase==5||stall==0) && total<=8'd${11+2*k} && pending==(phase!=0&&core==1'b${who}) &&
   (!pending||response_age=={3'b0,phase}-6'd1+{2'b0,stall});
 assign ok=rst||(age<=6'd${11+2*k} && (!pending||response_age<=6'd${4+k}) && !(grant&&pending) && (!reply||pending));
 endmodule`;}
const dir=mkdtempSync(join(tmpdir(),'atto-msi-progress-induct-'));
function prove(w,who,k,kind,mutation=null){
 let source=rtl;
 if(mutation==='fixed-priority')source=once(source,'prefer1<=ready0;','prefer1<=0;');
 if(mutation==='stuck-snoop')source=once(source,'phase<=WRITEBACK;','phase<=SNOOP;');
 if(mutation==='ignore-ready')source=once(source,'RESPONSE:if(rsp_ready)phase<=IDLE;','RESPONSE:phase<=IDLE;');
 writeFileSync(join(dir,'dut.sv'),observe(source));writeFileSync(join(dir,'formal.sv'),harness(w,who,k));
 const prefix='read_verilog -sv dut.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; opt; dffunmap; check -assert; ';
 const assumptions=kind==='base'?'-set-at 1 rst 1 -set-at 2 rst 0':'-set-at 1 rst 0 -set-at 2 rst 0 -set-at 1 inv 1 -set-at 1 legal 1';
 const cmd=prefix+'sat -seq 2 '+assumptions+' -prove-skip 1 -prove inv 1 -prove ok 1 '+(mutation?'-falsify':'-verify');
 const r=spawnSync('yosys',['-Q','-T','-p',cmd],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
 const log=(r.stdout??'')+(r.stderr??'');
 if(r.error||r.status!==0||!log.includes(mutation?'model found: FAIL':'no model found: SUCCESS'))throw Error('progress induction '+JSON.stringify({w,who,k,kind,mutation})+' '+(r.error?.message??log));
 console.log('MSI_BACKPRESSURE_INDUCT_'+(mutation?'COUNTEREXAMPLE':'PASS')+' '+JSON.stringify({w,who,k,kind,mutation}));
}
try{
 for(const w of [1,8,32])for(const who of [0,1])for(const k of [1,3,7])for(const kind of ['base','step'])prove(w,who,k,kind);
 prove(8,1,3,'step','fixed-priority');prove(8,0,3,'step','stuck-snoop');prove(8,0,3,'step','ignore-ready');
}finally{rmSync(dir,{recursive:true,force:true});}
