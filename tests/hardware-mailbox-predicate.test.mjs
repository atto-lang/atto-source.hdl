import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {compileSource,evaluateReference} from '../src/compiler.mjs';
const bytes=readFileSync(new URL('./fixtures/hardware-mailbox-predicate-v1.json',import.meta.url));
test('HDL scalar compiler matches canonical ready-valid truth table',()=>{
  assert.equal(createHash('sha1').update('blob '+bytes.length+'\0').update(bytes).digest('hex'),'97b232054b6c68675c1fe49a293754ff46f0a0b5');
  const corpus=JSON.parse(bytes);let cases=0;
  for(const [key,expr] of Object.entries(corpus.formulas)){
    const source='fnc decision('+corpus.inputs.map(k=>'u1 '+k).join(',')+'): u1 { return '+expr+'; }';
    const {program,systemVerilog}=compileSource(source);
    assert.match(systemVerilog,/assign out_result/);
    for(const row of corpus.rows){
      const input=Object.fromEntries(corpus.inputs.map(k=>[k,BigInt(row.inputs[k])]));
      assert.equal(evaluateReference(program,input),BigInt(row.expected[key]));
      cases++;
    }
  }
  assert.equal(cases,96);
});
