import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {execFileSync} from 'node:child_process';
import {compileTypedRecoverySource} from '../src/compiler.mjs';
const fixture=process.argv[2];
const work=mkdtempSync(join(tmpdir(),'hdl-recovery-netlist-'));
try{
  const generated=join(work,'generated.sv'),netlist=join(work,'netlist.v'),json=join(work,'netlist.json');
  const source=readFileSync(join(fixture,'nested.atto'),'utf8');
  writeFileSync(generated,compileTypedRecoverySource(source));
  execFileSync('yosys',['-Q','-p',
    'read_verilog -sv '+generated+'; hierarchy -check -top atto_nested_recovery_ref; proc; opt; check -assert; write_json '+json+'; write_verilog -noattr '+netlist
  ],{stdio:'inherit',timeout:120000});
  const modules=JSON.parse(readFileSync(json,'utf8')).modules;
  assert.deepEqual(Object.keys(modules),['atto_nested_recovery_ref']);
  const cells=Object.values(modules.atto_nested_recovery_ref.cells);
  assert(cells.length>0);
  // This is a generic-cell optimized combinational netlist; no FF/latch/memory.
  const allowed=new Set(['$add','$sub','$mul','$div','$eq','$ne','$logic_and','$logic_or','$logic_not','$mux','$pmux','$reduce_bool','$reduce_or','$not','$and','$or','$xor','$xnor','$lt','$le','$gt','$ge']);
  for(const cell of cells)assert(allowed.has(cell.type),'unexpected cell '+cell.type);
  assert(cells.some(c=>c.type==='$mul'));assert(cells.some(c=>c.type==='$div'));
  const vectors=join(work,'vectors');
  execFileSync('python3',['tests/formal/nested-recovery-oracle.py',vectors],{stdio:'inherit'});
  for(const [name,file] of [['source',generated],['netlist',netlist]]){
    const exe=join(work,name);
    execFileSync('iverilog',['-g2012','-s','nested_recovery_tb','-o',exe,file,'tests/formal/nested-recovery-tb.sv'],{stdio:'inherit'});
    const log=execFileSync('vvp',[exe,'+vectors='+vectors],{encoding:'utf8',timeout:30000});
    assert.match(log,/HDL_NESTED_RECOVERY_RTL_PASS cases=85683/);
    console.log('HDL_GENERATED_NETLIST_PASS '+name+' cases=85683');
  }
  // Ensure the independent testbench detects a changed output contract.
  const mutated=join(work,'mutant.sv');
  const original=readFileSync(generated,'utf8');
  const altered=original.replace(/assign result = status == 0 \? ([^;]+) : prior;/,'assign result = status == 0 ? $1 : 64\'d0;');
  assert.notEqual(altered,original);
  writeFileSync(mutated,altered);
  const exe=join(work,'mutant');
  execFileSync('iverilog',['-g2012','-s','nested_recovery_tb','-o',exe,mutated,'tests/formal/nested-recovery-tb.sv'],{stdio:'inherit'});
  assert.throws(()=>execFileSync('vvp',[exe,'+vectors='+vectors],{encoding:'utf8',timeout:30000}),e=>e.status===1&&String(e.stdout).includes('mismatch at vector'));
  console.log('HDL_GENERATED_NETLIST_MUTANT_DETECTED');
  console.log('HDL_GENERATED_NETLIST_QUALIFIED observations=171366 mutation=1 scope=generic_cells');
}finally{rmSync(work,{recursive:true,force:true});}
