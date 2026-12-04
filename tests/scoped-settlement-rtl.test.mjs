import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {compileSource,evaluateReference} from '../src/compiler.mjs';

test('settlement RTL source matches independent oracle for all u2 input patterns',()=>{
  const source=readFileSync(new URL('./fixtures/scoped-settlement-rtl.atto',import.meta.url),'utf8');
  const {program,systemVerilog}=compileSource(source);
  assert.match(systemVerilog,/module ores_settlement\(/);
  for(let i=0;i<1024;i++){
    const [lo,hi,scope_ok,result_ok,dead_ok]=Array.from({length:5},(_,n)=>BigInt((i>>(2*n))&3));
    const request=Number(lo&1n)+2*Number(hi&1n);
    const expected=(scope_ok&1n)===0n?0n:request===1?result_ok&1n:request===2?2n*(dead_ok&1n):0n;
    assert.equal(evaluateReference(program,{lo,hi,scope_ok,result_ok,dead_ok}),expected,'vector '+i);
  }
});
