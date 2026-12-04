import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {compileSource} from '../src/compiler.mjs';
import {requireYosysSatResult} from '../src/formal-proof-result.mjs';

const source=readFileSync(new URL('./fixtures/scoped-settlement-rtl.atto',import.meta.url),'utf8');
const {systemVerilog}=compileSource(source);
const dir=mkdtempSync(join(tmpdir(),'atto-settlement-rtl-'));
const gold=`module gold(
input logic [1:0] in_lo,in_hi,in_scope_ok,in_result_ok,in_dead_ok,
output logic [1:0] out_result);
always_comb begin
  out_result=0;
  if(in_scope_ok[0]) begin
    case ({in_hi[0],in_lo[0]})
      2'b01: if(in_result_ok[0]) out_result=1;
      2'b10: if(in_dead_ok[0]) out_result=2;
      default: out_result=0;
    endcase
  end
end
endmodule
`;
const tb=`module tb;
logic [1:0] lo,hi,scope_ok,result_ok,dead_ok,actual,expected;
ores_settlement dut(lo,hi,scope_ok,result_ok,dead_ok,actual);
gold ref_dut(lo,hi,scope_ok,result_ok,dead_ok,expected);
initial begin
  for(integer i=0;i<1024;i=i+1) begin
    {lo,hi,scope_ok,result_ok,dead_ok}=i[9:0];
    #1;
    if(actual !== expected) $fatal(1,"mismatch vector %0d",i);
  end
  $display("HDL_SETTLEMENT_SIM_PASS vectors=1024");
  $finish;
end
endmodule
`;
function run(cmd,args){
  const p=spawnSync(cmd,args,{cwd:dir,encoding:'utf8',timeout:90000,maxBuffer:16*1024*1024,env:{...process.env,LC_ALL:'C'}});
  assert.equal(p.status,0,cmd+' '+p.error+' '+p.stderr+' '+p.stdout);
  return p.stdout;
}
function prove(equivalent){
  const script='read_verilog -sv design.sv spec.sv; proc; opt; miter -equiv -make_assert gold ores_settlement miter; flatten miter; sat '+(equivalent?'-verify':'-falsify')+' -prove-asserts -show-inputs -show-outputs miter';
  const p=spawnSync('yosys',['-Q','-T','-p',script],{cwd:dir,encoding:'utf8',timeout:90000,maxBuffer:16*1024*1024,env:{...process.env,LC_ALL:'C'}});
  requireYosysSatResult(p,equivalent,'settlement RTL '+(equivalent?'equivalence':'scope mutation'));
}
try{
  writeFileSync(join(dir,'design.sv'),systemVerilog);
  writeFileSync(join(dir,'spec.sv'),gold);
  writeFileSync(join(dir,'tb.sv'),tb);
  run('iverilog',['-g2012','-s','tb','-o','sim','design.sv','spec.sv','tb.sv']);
  assert.match(run('vvp',['sim']),/HDL_SETTLEMENT_SIM_PASS vectors=1024/);
  run('yosys',['-Q','-T','-p','read_verilog -sv design.sv; hierarchy -check -top ores_settlement; synth -top ores_settlement; check -assert']);
  prove(true);
  const wrong=systemVerilog.replaceAll(' & in_scope_ok','');
  assert.notEqual(wrong,systemVerilog);
  writeFileSync(join(dir,'design.sv'),wrong);
  prove(false);
  console.log('HDL_SETTLEMENT_RTL_PASS vectors=1024 sat=1 mutant=1');
}finally{rmSync(dir,{recursive:true,force:true});}
