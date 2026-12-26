// Recording stand-in for src/compiler.mjs (see js-recorder-hooks.mjs).
// Behaviour is unchanged: calls go to the real compiler and results or
// errors are passed through after being appended to $ATTO_HDL_PARITY_LOG.
import {appendFileSync} from 'node:fs';
import * as real from '../../../src/compiler.mjs';

export * from '../../../src/compiler.mjs';

const log = process.env.ATTO_HDL_PARITY_LOG;

function record(source) {
  if (typeof source !== 'string') return;
  let entry;
  try {
    const program = real.parseHardwareSource(source);
    const systemVerilog = real.emitSystemVerilog(program);
    entry = {source, ok: true, profile: program.signed ? 'closed-quantity' : 'scalar', systemVerilog};
  } catch (e) {
    if (!(e instanceof real.HardwareSourceError)) return;
    entry = {source, ok: false, code: e.code, offset: e.offset};
  }
  if (log) appendFileSync(log, JSON.stringify(entry) + '\n');
}

export function compileSource(source) {
  record(source);
  return real.compileSource(source);
}

export function parseHardwareSource(source) {
  record(source);
  return real.parseHardwareSource(source);
}
