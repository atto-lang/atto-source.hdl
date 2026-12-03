import test from 'node:test';
import assert from 'node:assert/strict';
import {parseHardwareSource,compileSource,compileStrictSource,compileIndexDeclarationSource} from '../src/compiler.mjs';

const rejectsAsDomain = source => assert.throws(
  () => parseHardwareSource(source),
  error => error.code === 'HDL_EXECUTION_DOMAIN',
  source);

for (const word of ['cpu', 'gpu', 'quantum']) {
  test(`${word} is reserved in every source position`, () => {
    rejectsAsDomain(`pub fnc ${word}(u8 a, u8 b): u8 { return a + b; }`);
    rejectsAsDomain(`pub fnc add8(u8 ${word}, u8 b): u8 { return ${word} + b; }`);
    rejectsAsDomain(`pub fnc add8(u8 a, u8 b): u8 { return ${word} { a + b }; }`);
    rejectsAsDomain(`pub ${word} fnc add8(u8 a, u8 b): u8 { return a + b; }`);
    rejectsAsDomain(`pub fnc add8(u8 a, u8 b): u8 { return ${word} task { a + b }; }`);
  });
}

test('task and nb blocks are rejected as execution tasks', () => {
  rejectsAsDomain('pub fnc add8(u8 a, u8 b): u8 { return task { a + b }; }');
  rejectsAsDomain('pub fnc add8(u8 a, u8 b): u8 { return nb { a + b }; }');
});

test('comments and longer names containing domain words stay ordinary', () => {
  assert.doesNotThrow(() => parseHardwareSource(
    '// gpu { cpu { quantum } } task { }\n'
    + 'pub fnc add_gpu(u8 cpu_count, u8 b): u8 { /* nb { } */ return cpu_count + b; }'));
});

test('unsafe is rejected before scalar or strict RTL emission, across trivia boundaries',()=>{
  const sources=[
    'pub unsafe fnc main(u8 n): u8 { return n; }',
    'pub fnc main(u8 n): u8 { unsafe { } return n; }',
    'pub fnc unsafe(u8 n): u8 { return n; }',
    'pub fnc main(u8 unsafe): u8 { return unsafe; }',
    'pub fnc main(u8 n): u8 { return n; } // inert\runsafe',
    'pub fnc main(u8 n): u8 { return n; } /* nested /* unsafe */ */ unsafe',
    'pub fnc main(): int { let int n = 1; unsafe { } return n; }',
  ];
  for(const source of sources)for(const compile of [parseHardwareSource,compileSource,compileStrictSource,compileIndexDeclarationSource])
    assert.throws(()=>compile(source),error=>error.code==='E_UNSAFE_UNSUPPORTED'&&source.slice(error.offset,error.offset+6)==='unsafe',source);
  assert.doesNotThrow(()=>parseHardwareSource('pub fnc unsafe_tools(u8 n): u8 { /* unsafe */ return n; }'));
  assert.doesNotThrow(()=>parseHardwareSource('pub fnc f(u8 n): u8 { return n; } // unsafe'));
});
