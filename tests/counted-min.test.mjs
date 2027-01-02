import test from 'node:test';
import assert from 'node:assert/strict';
import {emitCountedSingle} from '../src/counted-static-single.mjs';

const program = `pub suspends fnc main(): int {
  val Channel<int> ch = Channel.new<int>(1);
  writech ch, -9223372036854775808;
  val Array<int> arr = await select<int>(1) first {
    when readch ch: int x -> { return x; }
  };
  return arr[0];
}`;
const minimum = '-9223372036854775808';

test('signed minimum survives counted projection in C and RTL', () => {
  assert.match(emitCountedSingle(program, 'c'), /v0 = INT64_MIN;/);
  assert.match(emitCountedSingle(program, 'sv'), /v0 = 64'sh8000000000000000;/);
  for (const input of ['9223372036854775808', '-9223372036854775809', '-(9223372036854775808)']) {
    assert.throws(() => emitCountedSingle(program.replace(minimum, input), 'c'), /i64 literal/);
  }
  const negated = program.replace(minimum, '-(' + minimum + ')');
  assert.match(emitCountedSingle(negated, 'c'), /__builtin_sub_overflow/);
});
