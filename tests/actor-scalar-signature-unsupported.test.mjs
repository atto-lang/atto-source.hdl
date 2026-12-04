import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {createHash} from 'node:crypto';
import {compileSource,compileStrictSource,evaluateReference} from '../src/compiler.mjs';

test('explicit actor signatures deny RTL while ordinary scalar compilation survives',()=>{
  const a='declare pub actor Worker implements Api;';
  const c='define pub contract Api for actor as mtd ping(int x): int; end';
  for(const compile of [compileSource,compileStrictSource]){
    for(const source of [a,c,'declare /* trivia */ pub actor Worker implements Api;','define pub contract Api for /* trivia */ actor as mtd ping(): void; end'])
      assert.throws(()=>compile(source),e=>e?.code==='HDL_ACTOR_SIGNATURE_UNSUPPORTED');

  }
  const strict='define dimension Time; define unit Second: Time; type Bounded = int where self >= 1 and self <= 42; pub fnc main() -> int { return 42; }';
  assert.equal(evaluateReference(compileStrictSource(strict).program,{}),42n);
  assert.match(compileSource('fnc plus(u8 a, u8 b): u8 { return a + b; }').systemVerilog,/module ores_plus\(/);
  assert.match(compileSource('/* declare pub actor Worker; */ fnc plus(u8 a, u8 b): u8 { return a + b; }').systemVerilog,/module ores_plus\(/);
});
test('same corpus: explicitly reject hosted declarations, no RTL parity claim',{skip:!process.env.ATTO_ACTOR_SIGNATURE_CORPUS},()=>{
  const bytes=fs.readFileSync(process.env.ATTO_ACTOR_SIGNATURE_CORPUS);
  assert.ok(bytes.length<=16*1024*1024);
  const digest=createHash('sha256').update(bytes).digest('hex');
  assert.equal(digest,process.env.ATTO_ACTOR_SIGNATURE_SHA256);
  const text=new TextDecoder('utf-8',{fatal:true}).decode(bytes);
  assert.ok(text.endsWith('\n'));
  const rows=text.slice(0,-1).split('\n').map(JSON.parse);
  assert.equal(rows.length,3969);
  let denials=0;
  for(const [i,row] of rows.entries()){
    assert.equal(row.id,'scalar-signature-'+String(Math.floor(i/63)).padStart(2,'0')+'-'+String(i%63).padStart(2,'0'));
    assert.equal(row.stage,'static_signature');assert.equal(row.runtimeAuthority,false);
    const units=row.sourceUnits;
    assert.deepEqual(Object.keys(units).sort(),['src/actor.atto','src/contract.atto','src/method.atto']);
    for(const compile of [compileSource,compileStrictSource]){
      for(const path of ['src/actor.atto','src/contract.atto']){
        assert.throws(()=>compile(units[path]),e=>e?.code==='HDL_ACTOR_SIGNATURE_UNSUPPORTED',row.id+' '+path);
        denials++;
      }
    }
  }
  assert.equal(denials,15876);
  console.log('HDL_ACTOR_UNSUPPORTED_CORPUS sha256='+digest+' cases=3969 denials=15876 scope=explicit_rtl_rejection');
});
