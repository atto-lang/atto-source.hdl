// Unbounded safety by reset base + universal one-clock inductive preservation.
// Proof-only observation ports are generated from the actual committed RTL;
// no functional assignments are changed in the positive DUT.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const rtl=readFileSync(new URL('../rtl/atto_msi_two_address.sv',import.meta.url),'utf8');
const formal=readFileSync(new URL('./hardware-msi-two-address-formal.mjs',import.meta.url),'utf8');
function once(s,a,b){if(s.split(a).length!==2)throw Error('expected unique instrumentation anchor: '+a);return s.replace(a,b);}
function observe(s){
 s=once(s,' output wire [WIDTH-1:0] dirty_value\n',' output wire [WIDTH-1:0] dirty_value,\n output wire [2:0] f_phase,\n output wire f_prefer,f_core,f_wr,f_addr,\n output wire [WIDTH-1:0] f_data,f_result\n');
 return once(s,' assign dirty_pending=dirty; assign dirty_value=saved;',' assign dirty_pending=dirty; assign dirty_value=saved;\n assign f_phase=phase; assign f_prefer=prefer1; assign f_core=core; assign f_wr=wr; assign f_addr=addr; assign f_data=data; assign f_result=result;');
}
// Reuse the independently clocked bounded scoreboard template, not its solver.
const start=formal.indexOf('function harness(w){');
const end=formal.indexOf('const mutations=',start);
if(start<0||end<0)throw Error('scoreboard missing');
const harness=Function(formal.slice(start,end)+';return harness;')();
function strengthened(w){
 let s=harness(w);
 s=once(s,'output ok);','output ok,output inv);');
 s=once(s,' wire r0,r1,rv,rc,ra,t0,t1,dirty;',' wire r0,r1,rv,rc,ra,t0,t1,dirty;\n wire [2:0] f_phase;wire f_prefer,f_core,f_wr,f_addr;\n wire ['+(w-1)+':0] f_data,f_result;');
 s=once(s,'.dirty_value(saved));','.dirty_value(saved),.f_phase(f_phase),.f_prefer(f_prefer),.f_core(f_core),.f_wr(f_wr),.f_addr(f_addr),.f_data(f_data),.f_result(f_result));');
 const invariant=`
 wire [1:0] req_state=owner?c1:c0;
 wire req_tag=owner?t1:t0;
 wire [1:0] peer_state=owner?c0:c1;
 wire peer_tag=owner?t0:t1;
 // These phase-local strengthening facts make the architectural scoreboard
 // inductive even from unreachable but invariant-satisfying states.
 assign inv=count<=5 && f_phase==count && f_prefer==pref &&
   (count==0 || (f_core==owner && f_addr==addr && f_wr==wr && f_data==captured)) &&
   (count!=5 || f_result==selected) &&
   (count<2 || count>4 || req_state==0 || req_tag==addr) &&
   (count<3 || count>4 || peer_state==0 || peer_tag!=addr ||
       (!wr && peer_state!=2)) &&
   coherence;
 `;
 return once(s,' assign ok=',invariant+' assign ok=');
}
const dir=mkdtempSync(join(tmpdir(),'atto-msi-induction-'));
function run(w,source,kind,negative=false){
 writeFileSync(join(dir,'dut.sv'),observe(source));writeFileSync(join(dir,'formal.sv'),strengthened(w));
 const prefix='read_verilog -sv dut.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; opt; dffunmap; check -assert; ';
 const goal=kind==='base'?'sat -seq 2 -set-at 1 rst 1 -prove-skip 1 -prove inv 1 -prove ok 1 -verify':
 'sat -seq 2 -set-at 1 inv 1 -prove-skip 1 -prove inv 1 -prove ok 1 '+(negative?'-falsify':'-verify');
 const r=spawnSync('yosys',['-Q','-T','-p',prefix+goal],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
 const log=(r.stdout??'')+(r.stderr??'');
 if(r.error||r.status!==0||!log.includes(negative?'model found: FAIL':'no model found: SUCCESS'))throw Error('induction '+kind+' width '+w+' '+(r.error?.message??log));
 console.log('MSI_INDUCTION_'+(negative?'COUNTEREXAMPLE':'PASS')+' '+JSON.stringify({w,kind}));
}
try{
 for(const w of [1,8,32]){run(w,rtl,'base');run(w,rtl,'step');}
 for(const [name,a,b] of [
 ['drop-eviction','if(c0==M)begin if(t0)mem1<=cache0;else mem0<=cache0;end','if(c0==M)begin end'],
 ['wrong-address','if(dirty)begin if(addr)mem1<=saved;else mem0<=saved;end','if(dirty)begin if(addr)mem0<=saved;else mem1<=saved;end'],
 ['ignore-tag','if(core && c0!=I && t0==addr)begin','if(core && c0!=I)begin'],
 ['drop-stall','RESPONSE:if(rsp_ready)phase<=IDLE;','RESPONSE:phase<=IDLE;']
 ]){run(8,once(rtl,a,b),'step',true);console.log('MSI_INDUCTION_MUTANT '+name);}
}finally{rmSync(dir,{recursive:true,force:true});}
