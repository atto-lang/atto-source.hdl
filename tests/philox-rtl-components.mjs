// Actual Atto-emitted combinational RTL, not full Philox or actor runtime.
import {mkdtempSync,writeFileSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {compileSource} from '../src/compiler.mjs';
import {requireYosysSatResult} from '../src/formal-proof-result.mjs';
const specs=[
 ['philox-key0','philox_key0',['k'],"in_k + 32'h9e3779b9","in_k + 32'h9e3779b8"],
 ['philox-key1','philox_key1',['k'],"in_k + 32'hbb67ae85","in_k + 32'hbb67ae84"],
 ['philox-mix','philox_mix',['h','c','k'],'in_h ^ in_c ^ in_k','in_h & in_c ^ in_k']
];
const dir=mkdtempSync(join(tmpdir(),'atto-philox-rtl-'));
const run=(script)=>spawnSync('yosys',['-Q','-T','-p',script],{cwd:dir,encoding:'utf8',timeout:90000,maxBuffer:16*1024*1024,env:{...process.env,LC_ALL:'C'}});
const prove=(name,yes)=>requireYosysSatResult(run('read_verilog -sv design.sv gold.sv; proc; opt; miter -equiv -make_assert gold ores_'+name+' miter; flatten miter; sat '+(yes?'-verify':'-falsify')+' -prove-asserts -show-inputs -show-outputs miter'),yes,name);
let proofs=0,mutants=0,syntheses=0;
try {
 for(const [file,name,params,expr,wrong] of specs){
  const source=readFileSync(new URL('fixtures/'+file+'.atto',import.meta.url),'utf8');
  const {systemVerilog}=compileSource(source);
  assert.equal(compileSource(source).systemVerilog,systemVerilog);
  writeFileSync(join(dir,'design.sv'),systemVerilog,{mode:0o600});
  const gold=e=>'module gold('+params.map(p=>'input [31:0] in_'+p).join(',')+',output [31:0] out_result); assign out_result='+e+'; endmodule\n';
  writeFileSync(join(dir,'gold.sv'),gold(expr),{mode:0o600});
  prove(name,true);proofs++;
  writeFileSync(join(dir,'gold.sv'),gold(wrong),{mode:0o600});
  prove(name,false);mutants++;
  const synth=run('read_verilog -sv design.sv; hierarchy -check -top ores_'+name+'; proc; opt; check -assert; synth -top ores_'+name+'; check -assert; stat');
  assert.equal(synth.error,undefined);assert.equal(synth.signal,null);assert.equal(synth.status,0,synth.stderr);syntheses++;
  console.log('HDL_COMPONENT_RTL_SHA256 '+name+' '+createHash('sha256').update(systemVerilog).digest('hex'));
 }
 assert.throws(()=>compileSource('pub fnc philox_product(u32 a,u32 b):u32 { return a*b; }'));
 assert.throws(()=>compileSource('pub fnc philox_shift(u32 a):u32 { return a >>> 16; }'));
 assert.deepEqual([proofs,mutants,syntheses],[3,3,3]);
 console.log('PHILOX_RTL_COMPONENT_PASS proofs=3 mutants=3 syntheses=3 full_rng=unsupported');
} finally {rmSync(dir,{recursive:true,force:true});}
