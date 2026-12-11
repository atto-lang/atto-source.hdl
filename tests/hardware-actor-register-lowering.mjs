import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdtempSync,rmSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {compileActorRegister} from '../src/actor-register-lowering.mjs';
const fixture=readFileSync(new URL('./fixtures/actor-register.atto',import.meta.url),'utf8');
const cli=new URL('../bin/oreslang-hdl.mjs',import.meta.url);
const root=mkdtempSync(join(tmpdir(),'atto-actor-source-'));
function run(exe,args,negative=false){const r=spawnSync(exe,args,{encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});const log=(r.stdout??'')+(r.stderr??'');if(r.error||r.signal||(negative?r.status===0:r.status!==0))throw Error(log);return log;}
try{
 const input=join(root,'guest.atto'),output=join(root,'guest.sv');
 writeFileSync(input,fixture);
 run(process.execPath,[cli.pathname,'--verify=actor-register',input,output]);
 const rtl=readFileSync(output,'utf8');assert.equal(rtl,compileActorRegister(fixture).systemVerilog);
 const negatives=[
 fixture.replace('s.total);','s);'),
 fixture.replace('critical-read','critical-write'),
 fixture.replace('s.total = value;','self.total = value;'),
 fixture.replace('s.total = value;','s.total = value; await work();'),
 fixture.replace('int total: 0','int total: 1'),
 fixture.replace('int total: 0','int total: 0; let int extra: 0'),
 fixture.replace('critical-write','critical - write'),
 fixture.replace('s.total = value;','s.total = s.total + value;'),
 fixture.replace('set(int value)','set(int s)').replace('s.total = value;','s.total = s;'),
 fixture+'\nunsafe',
 fixture.replace('Counter;','Counter implements Other;'),
 fixture.replace('int total','Any total'),
 ];
 for(const [i,bad] of negatives.entries()){
  const src=join(root,'bad'+i+'.atto'),out=join(root,'bad'+i+'.sv');writeFileSync(src,bad);
  assert.match(run(process.execPath,[cli.pathname,'--verify=actor-register',src,out],true),/HDL_ACTOR_REGISTER_PROFILE/);assert.ok(!existsSync(out));
 }
 // Independent queue/state scoreboard, symbolic full-width payload and
 // arbitrary resets, stalls, requests. Void write reply is zero.
 const harness=`module formal_top(input clk,rst,v,wr,rr,input [63:0] data,output ok);
 wire ready,rv;wire [63:0] out;
 atto_actor_register_guest dut(clk,rst,v,wr,data,ready,rv,out,rr);
 reg pending;reg [63:0] state_value,reply;
 wire pop=!rst&&pending&&rr;
 wire er=!rst&&(!pending||pop);
 wire put=v&&er;
 assign ok=ready==er&&rv==(!rst&&pending)&&out==((!rst&&pending)?reply:64'd0);
 always @(posedge clk)begin
  if(rst)begin pending<=0;state_value<=0;reply<=0;end
  else begin
   if(put)begin pending<=1;reply<=wr?64'd0:state_value;if(wr)state_value<=data;end
   else if(pop)pending<=0;
  end
 end
 endmodule`;
 const fifo=new URL('../rtl/atto_fifo.sv',import.meta.url).pathname,reg=new URL('../rtl/atto_actor_register.sv',import.meta.url).pathname;
 const top=join(root,'formal.sv');writeFileSync(top,harness);
 const prefix='read_verilog -sv '+fifo+' '+reg+' '+output+' '+top+'; hierarchy -check -top formal_top; proc; flatten; memory_map; opt; dffunmap; check -assert; ';
 const goal='sat -seq 12 -set-at 1 rst 1 -prove-skip 1 -prove ok 1 ';
 assert.match(run('yosys',['-Q','-T','-p',prefix+goal+'-verify']),/no model found: SUCCESS/);
 const mutant=rtl.replace('reply_valid&&!reply_write?prior','reply_valid?prior');assert.notEqual(mutant,rtl);writeFileSync(output,mutant);
 assert.match(run('yosys',['-Q','-T','-p',prefix+goal+'-falsify']),/model found: FAIL/);
 console.log('ACTOR_REGISTER_SOURCE_RTL_PASS width=64 depth=12 source_denials='+negatives.length+' rtl_mutants=1');
}finally{rmSync(root,{recursive:true,force:true});}
