// Exact public conformance corpus: atto-platform-conformance #2240.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {lex,parseHardwareSource,compileSource,compileStrictSource} from '../src/compiler.mjs';
const cases=[
  [
    "plain",
    "afa5db6ef442bc326d11c171c3f08f6d589a312d"
  ],
  [
    "tab",
    "8d3917c73f7b9bac6b259001525d5dae221425f9"
  ],
  [
    "newline",
    "a6a4953196b188b66b2033fe7bb6773cfacbdd8f"
  ],
  [
    "block-trivia",
    "aaace0cafe42dd26b868edb5c3526e7723070785"
  ],
  [
    "line-trivia",
    "1e1beb99ba5a3b253dbe5160119f348e67abbf54"
  ],
  [
    "unreachable",
    "d5b262732080d1cb4c800d9b8eb6421f6c3d8812"
  ],
  [
    "comment-control",
    "c1e7995bdc505f1e7d371d6a31798c0f1d7d90b3"
  ],
  [
    "line-comment-control",
    "122a9ec6c752210efdca40213bcd9100678c7395"
  ]
];
const read=(id,sha)=>{
  const b=readFileSync(new URL('./fixtures/removed-rt-fail-v1/'+id+'.atto',import.meta.url));
  assert.equal(createHash('sha1').update('blob '+b.length+'\0').update(b).digest('hex'),sha);
  return b.toString('utf8');
};
for(const [id,sha] of cases) {
  test(id,()=>{
    const source=read(id,sha);
    if(!id.endsWith('control')){
      for(const entry of [lex,parseHardwareSource,compileSource,compileStrictSource])
        assert.throws(()=>entry(source),e=>e.code==='E_REMOVED_RT_FAIL',entry.name);
    }else{
      for(const entry of [compileSource,compileStrictSource]){
        // Strict mode intentionally requires a verified declaration.
        const output=entry(entry===compileStrictSource?'define dimension Length;\n'+source:source);
        assert.equal(output.program.expression.decimal,'42');
        assert.ok(output.systemVerilog.includes("64'sh000000000000002a"));
      }
    }
  });
}
test('unrelated names and quote contents do not impersonate a removed operation',()=>{
  for(const source of [
    'fnc fail(u8 a):u8{return a;}',
    'fnc rt_failure(u8 a):u8{return a;}',
    'fnc f(u8 a):u8{return a;} // rt fail'
  ]) assert.ok(compileSource(source).systemVerilog);
  for(const source of ['fnc f(u8 a):u8{return "rt fail";}','fnc f(u8 a):u8{return rt.fail();}'])
    assert.throws(()=>compileSource(source),e=>e.code!=='E_REMOVED_RT_FAIL');
});
