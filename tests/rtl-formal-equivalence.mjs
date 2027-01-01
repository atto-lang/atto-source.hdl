// Real Yosys SAT equivalence between compiler-generated combinational RTL and
// a separate, independently-authored arithmetic reference circuit.
// A passing host JS reference oracle alone is NOT this proof.
import {mkdtempSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {compileSource} from '../src/compiler.mjs';
import {requireYosysSatResult} from '../src/formal-proof-result.mjs';

const widths=[1,8,16,32,64];
const operations=[
  // The carry and borrow are specified by comparison, not by a wider sum.
  {name:'add',source:'a + b',rtl:'+',fault:'sum < in_a'},
  {name:'sub',source:'a - b',rtl:'-',fault:'in_a < in_b'},
  {name:'wrapping-add',source:'wrapping_add(a, b)',rtl:'+'},
  {name:'wrapping-sub',source:'wrapping_sub(a, b)',rtl:'-'},
  {name:'and',source:'a & b',rtl:'&'},
  {name:'or',source:'a | b',rtl:'|'},
  {name:'infix-bitxor',source:'a ^^ b',rtl:'^'},
  {name:'named-bitxor',source:'Integer.bit_xor(a,b)',rtl:'^'}
];
const dir=mkdtempSync(join(tmpdir(),'atto-hdl-formal-'));
const design=join(dir,'design.sv'),spec=join(dir,'spec.sv');
const script=(expectEquivalent)=>[
  'read_verilog -sv design.sv spec.sv',
  'proc',
  'opt',
  'miter -equiv -make_assert gold ores_f miter',
  'flatten miter',
  'sat '+(expectEquivalent?'-verify':'-falsify')+
    ' -prove-asserts -show-inputs -show-outputs miter'
].join('; ');
function prove(expectEquivalent,context){
  const run=spawnSync('yosys',['-Q','-T','-p',script(expectEquivalent)],{
    cwd:dir,encoding:'utf8',timeout:90000,maxBuffer:16*1024*1024,
    env:{...process.env,LC_ALL:'C'}
  });
  requireYosysSatResult(run,expectEquivalent,context);
}
let proven=0,mutantsKilled=0;
try{
  for(const width of widths)for(const op of operations){
    const s='fnc f(u'+width+' a,u'+width+' b):u'+width+' { return '+op.source+'; }';
    const {systemVerilog}=compileSource(s);
    const gold='module gold(\n'+
      '  input logic ['+(width-1)+':0] in_a,\n'+
      '  input logic ['+(width-1)+':0] in_b,\n'+
      '  output logic ['+(width-1)+':0] out_result'+(op.fault?',\n  output logic out_fault':'')+'\n);\n'+
      '  wire ['+(width-1)+':0] sum = in_a '+op.rtl+' in_b;\n'+
      (op.fault?'  assign out_fault = '+op.fault+';\n  assign out_result = ('+op.fault+') ? 0 : sum;\n'
        :'  assign out_result = sum;\n')+'endmodule\n';
    writeFileSync(design,systemVerilog,{flag:'w',mode:0o600});
    writeFileSync(spec,gold,{flag:'w',mode:0o600});
    prove(true,op.name+' u'+width);
    proven++;
    if(width===8 && op.name==='named-bitxor'){
      const wrong=systemVerilog.replace('assign out_result = (in_a ^ in_b);',
        'assign out_result = (in_a & in_b);');
      if(wrong===systemVerilog)throw Error('mutation control failed to alter source RTL');
      writeFileSync(design,wrong,{flag:'w',mode:0o600});
      prove(false,'negative mutated XOR u8');
      mutantsKilled++;
    }
    if(width===8 && op.name==='add'){
      const wrong=systemVerilog.replace('assign out_fault = t_0[8];',"assign out_fault = 1'b0;");
      if(wrong===systemVerilog)throw Error('mutation control failed to drop the fault');
      writeFileSync(design,wrong,{flag:'w',mode:0o600});
      prove(false,'negative dropped overflow fault u8');
      mutantsKilled++;
    }
  }
  if(proven!==40||mutantsKilled!==2)
    throw Error('formal test count truncated');
  console.log('HDL_SAT_EQUIVALENCE_PASS: '+proven+' complete-width proofs; '+mutantsKilled+' mutated RTL counterexamples');
}finally{
  rmSync(dir,{recursive:true,force:true});
}
