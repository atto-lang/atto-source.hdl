// Compile actual source via CLI, then compare RTL and synthesis to a separate
// architectural state/one-reply scoreboard. Induction uses observation-only ports.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const dir=mkdtempSync(join(tmpdir(),'atto-register-refinement-'));
const file=p=>new URL('../'+p,import.meta.url).pathname;
const fifo=readFileSync(file('rtl/atto_fifo.sv'),'utf8');
const reg=readFileSync(file('rtl/atto_actor_register.sv'),'utf8');
function run(exe,args,negative=false){
 const r=spawnSync(exe,args,{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
 const log=(r.stdout??'')+(r.stderr??'');
 if(r.error||r.signal||(negative?r.status===0:r.status!==0))throw Error(exe+' '+(r.error?.message??log));
 return log;
}
function once(s,a,b){assert.equal(s.split(a).length,2,a);return s.replace(a,b);}
const write=(p,s)=>writeFileSync(join(dir,p),s);
try{
 run(process.execPath,[file('bin/oreslang-hdl.mjs'),'--verify=actor-register',file('tests/fixtures/actor-register.atto'),join(dir,'guest.sv')]);
 const guest=readFileSync(join(dir,'guest.sv'),'utf8');
 write('fifo.sv',fifo);write('reg.sv',reg);
 let seed=0x129bf335;const rand=()=>seed=(Math.imul(seed,1664525)+1013904223)>>>0;
 const bits=()=>((BigInt(rand())<<32n)|BigInt(rand()));
 const lit=n=>"64'h"+n.toString(16).padStart(16,'0');
 let value=0n,reply=null,admissions=0,reads=0,writes=0,stalls=0,replacements=0,resets=0;
 const lines=[];
 for(let i=0;i<4096;i++){
  const q=rand()>>>16,rst=i===0||i>20&&q%101===0,v=i<20||!!(q&1),wr=i<20?i%3!==0:!!(q&2),rr=i<20||!!(q&4);
  const data=i<20?[0n,1n,0x8000000000000000n,0xffffffffffffffffn][i%4]:bits();
  const rv=!rst&&reply!==null,pop=rv&&rr,ready=!rst&&(reply===null||pop),put=v&&ready;
  lines.push(`rst=${+rst};v=${+v};wr=${+wr};rr=${+rr};data=${lit(data)};#2;
  if ({ready,rv,out} !== {1'b${+ready},1'b${+rv},${lit(rv?reply:0n)}}) $fatal(1,"REGISTER_SCOREBOARD cycle ${i}");
  #2;clk=1;#2;clk=0;`);
  if(rst){value=0n;reply=null;resets++;}
  else if(put){admissions++;if(pop)replacements++;reply=wr?0n:value;if(wr){writes++;value=data;}else reads++;}
  else if(pop)reply=null;
  else if(rv)stalls++;
 }
 for(const n of [admissions,reads,writes,stalls,replacements,resets])assert.ok(n>0);
 write('tb.sv',`module tb; reg clk=0,rst,v,wr,rr;reg [63:0] data;wire ready,rv;wire [63:0] out;
 atto_actor_register_guest dut(clk,rst,v,wr,data,ready,rv,out,rr);
 initial begin
 ${lines.join('\n')}
 $display("REGISTER_SIM_PASS");$finish;end endmodule`);
 run('yosys',['-Q','-T','-p','read_verilog -sv fifo.sv reg.sv guest.sv; synth -top atto_actor_register_guest -flatten; check -assert; write_verilog -noattr net.v']);
 for(const [name,files] of [['rtl',['fifo.sv','reg.sv','guest.sv']],['netlist',['net.v']]]){
  run('iverilog',['-g2012','-s','tb','-o','sim',...files,'tb.sv']);
  assert.match(run('vvp',['sim']),/REGISTER_SIM_PASS/);
  console.log('ACTOR_REGISTER_SIM_PASS '+JSON.stringify({name,cycles:4096,admissions,reads,writes,stalls,replacements,resets}));
 }
 const mutant=once(guest,'reply_valid&&!reply_write?prior','reply_valid?prior');
 write('mutant.sv',mutant);run('iverilog',['-g2012','-s','tb','-o','sim','fifo.sv','reg.sv','mutant.sv','tb.sv']);
 assert.match(run('vvp',['sim'],true),/REGISTER_SCOREBOARD/);
 console.log('ACTOR_REGISTER_SIM_MUTANT_PASS');
 // Capacity one: observe real state, queue count/pointers/payload and reply tag.
 // No change to the functional assignments or public module in the source tree.
 let f=once(fifo,'input wire out_ready\n','input wire out_ready,\n output wire [DATA_WIDTH-1:0] f_payload, output wire f_count,f_head,f_tail\n');
 f=once(f,'    assign out_valid =','    assign f_payload=storage[0];assign f_count=count;assign f_head=head;assign f_tail=tail;\n    assign out_valid =');
 let g=once(reg,'input wire reply_ready\n','input wire reply_ready,\n output wire [WIDTH-1:0] f_state,f_payload,output wire f_count,f_head,f_tail\n');
 g=once(g,'    wire accepted =','    assign f_state=value;\n    wire accepted =');
 g=once(g,'.out_ready(reply_ready)','.out_ready(reply_ready),.f_payload(f_payload),.f_count(f_count),.f_head(f_head),.f_tail(f_tail)');
 function observed(s){
  s=once(s,'input wire reply_ready\n','input wire reply_ready,\n output wire [63:0] f_state,f_payload,output wire f_count,f_head,f_tail,f_write\n');
  s=once(s,' reg reply_write;',' reg reply_write;assign f_write=reply_write;');
  return once(s,'.reply_data(prior),.reply_ready(reply_ready)','.reply_data(prior),.reply_ready(reply_ready),.f_state(f_state),.f_payload(f_payload),.f_count(f_count),.f_head(f_head),.f_tail(f_tail)');
 }
 write('fifo.sv',f);write('reg.sv',g);
 write('formal.sv',`module formal_top(input clk,rst,v,wr,rr,input [63:0] data,output ok,inv);
 wire ready,rv,fc,fh,ft,fw;wire [63:0] out,fs,fp;
 atto_actor_register_guest dut(clk,rst,v,wr,data,ready,rv,out,rr,fs,fp,fc,fh,ft,fw);
 reg pending;reg [63:0] state_value,reply;
 wire pop=!rst&&pending&&rr;
 wire er=!rst&&(!pending||pop);
 wire put=v&&er;
 assign ok=ready==er&&rv==(!rst&&pending)&&out==((!rst&&pending)?reply:64'd0);
 assign inv=fs==state_value&&fc==pending&&!fh&&!ft&&(!pending||(fw?64'd0:fp)==reply);
 always @(posedge clk)begin
  if(rst)begin pending<=0;state_value<=0;reply<=0;end
  else begin
   if(put)begin pending<=1;reply<=wr?64'd0:state_value;if(wr)state_value<=data;end
   else if(pop)pending<=0;
  end
 end endmodule`);
 const prefix='read_verilog -sv fifo.sv reg.sv guest.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; memory_map; opt; dffunmap; check -assert; ';
 function prove(s,kind,negative=false){
  write('guest.sv',observed(s));
  const assumption=kind==='base'?'-set-at 1 rst 1':'-set-at 1 inv 1';
  const log=run('yosys',['-Q','-T','-p',prefix+'sat -seq 2 '+assumption+' -prove-skip 1 -prove inv 1 -prove ok 1 '+(negative?'-falsify':'-verify')]);
  assert.match(log,negative?/model found: FAIL/:/no model found: SUCCESS/);
  console.log('ACTOR_REGISTER_INDUCTION_'+(negative?'COUNTEREXAMPLE':'PASS')+' '+kind);
 }
 prove(guest,'base');prove(guest,'step');prove(mutant,'step',true);
 const badReg=once(g,'else if (accepted && request_write)','else if (request_write)');
 write('reg.sv',badReg);prove(guest,'step',true);
}finally{rmSync(dir,{recursive:true,force:true});}
