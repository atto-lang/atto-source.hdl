#!/usr/bin/env node
// Regenerate crates/atto-hdl/tests/data/js-corpus.jsonl from the JavaScript
// reference compiler. Run from the repository root:
//
//   node crates/atto-hdl/parity/record-js-corpus.mjs [--full FILE]
//
// The checked-in corpus keeps every rejected case, every case from (2) and
// (3), and a deterministic sample of the remaining admitted cases (the
// property tests generate tens of thousands). `--full FILE` also writes every
// case; replay it with `ATTO_HDL_PARITY_CORPUS=FILE cargo test`.
//
// Sources come from (1) every compileSource/parseHardwareSource call made by
// the repository's `*.test.mjs` suite, (2) source fixtures, and (3) a
// generated width/operator/header matrix. Each case records the reference
// SystemVerilog or diagnostic code and offset; `cargo test` replays them.
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, relative} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const hooks = fileURLToPath(new URL('js-recorder-hooks.mjs', import.meta.url));
const out = fileURLToPath(new URL('../tests/data/js-corpus.jsonl', import.meta.url));
const dir = mkdtempSync(join(tmpdir(), 'atto-hdl-parity-'));
const log = join(dir, 'records.jsonl');
const ADMITTED_SAMPLE = 1500;

try {
  // (1) The existing JS test suite, with compiler calls recorded.
  // Same discovery as `npm test` (`node --test` from the repository root).
  const run = spawnSync(process.execPath, ['--import', hooks, '--test', '--test-reporter=tap'], {
    cwd: root, env: {...process.env, ATTO_HDL_PARITY_LOG: log}, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  const summary = (run.stdout.match(/^# (tests|pass|fail) \d+$/gm) ?? []).join(', ');
  console.error('JS suite under recorder: ' + (summary || 'no TAP summary') + ' (exit ' + run.status + ')');

  // (2) Fixtures and (3) a generated matrix, recorded in-process.
  process.env.ATTO_HDL_PARITY_LOG = log; // read when the wrapper loads
  const wrapped = await import('./js-recorder-compiler.mjs');
  const record = source => {
    try { wrapped.parseHardwareSource(source); } catch { /* recorded */ }
  };
  const extra = [];
  const fixtures = join(root, 'tests', 'fixtures');
  for (const entry of readdirSync(fixtures, {recursive: true})) {
    if (/\.(atto|ores)$/.test(entry)) extra.push(readFileSync(join(fixtures, entry), 'utf8'));
  }
  const ops = ['+', '-', '&', '|', '^^'];
  for (const w of [1, 2, 7, 8, 16, 31, 32, 63, 64]) {
    for (const op of ops) extra.push(`fnc f(u${w} a,u${w} b):u${w} { return a ${op} b; }`);
    extra.push(`fnc f(u${w} a,u${w} b):u${w} { return Integer.bit_xor(a,b); }`);
    for (const op of ['add', 'sub']) extra.push(`fnc f(u${w} a,u${w} b):u${w} { return wrapping_${op}(a, b); }`);
    extra.push(`fnc f(u${w} a,u${w} b):u${w} { return if a - b eq 1 then a + b else wrapping_sub(b, a) fi; }`);
    extra.push(`fnc f(u${w} a,u${w} b):u${w} { return if a eq b then a & b else if b eq 1 then b else a - b fi fi | b + 1; }`);
    const max = (1n << BigInt(w)) - 1n;
    extra.push(`fnc k(): u${w} { return ${max}; }`, `fnc k(): u${w} { return ${max + 1n}; }`);
    extra.push(`u${w} <- g(u${w} x) { ^ x + ${max >> 1n}; }`, `u${w} • g(u${w} x) begin return x; end.`);
    extra.push(`pub fnc h(u${w} p, u${w} q) -> infer { return (p | q) ^^ (p & q); }`);
  }
  extra.push(
    'fnc f(u8 a): u8 { return if a eq 0 then a + 1, a else a fi; }',
    'fnc f(u8 a): u8 { return if a eq 0 then wrapping_add(a, 1), a else a fi; }',
    'fnc f(u8 wrapping_add): u8 { return wrapping_add; }', 'fnc f(u8 a): u8 { return wrapping_add; }',
    'fnc f(u8 wrapping_add): u8 { return wrapping_add(wrapping_add, 1); }',
    'fnc wrapping_sub(u8 a): u8 { return wrapping_sub(a, 1); }',
    'fnc f(u8 a, u16 b): u8 { return wrapping_add(a, b); }', 'fnc f(u8 a): u8 { return wrapping_sub(a); }',
    'use namespace hw;\nexport pub fnc add;\npub fnc add(u8 a, u8 b): u8 { return a + b; }\nexport pub add;',
    'fnc f(u8 a, u16 b): u8 { return a + b; }', 'fnc f(u8 a): u8 { return a ^ a; }',
    'fnc f(u8 module): u8 { return module; }', 'fnc f(u65 a): u65 { return a; }',
    'fnc f(u8 a): u8 { return 007; }', 'infer <- f(u8 a) { return a + 1; }',
    'fnc f(u8 a): u8 { return ' + '('.repeat(70) + 'a' + ')'.repeat(70) + '; }',
    'fnc f(u8 a): u8 { return ' + Array(80).fill('a').join(' + ') + '; }',
    'fnc f(u8 a): u8 { return a; } // trailing\n/* nested /* block */ comment */',
    'fnc f(u8 a): u8 { return "a"; }', 'fnc f(u8 a): u8 { return a; } ‮',
    'fnc é(u8 a): u8 { return a; }', 'fnc f(u8 a): u8 { return a; }\n\u{1F600}',
    'define actor A end', 'fnc f(u8 a): u8 { return copy! a; }', 'fnc f(u8 a): u8 { return gpu; }',
  );
  const pinned = new Set(extra);
  for (const s of extra) record(s);

  // Deduplicate by source, keep a stable order, and pin the reference.
  // Sources with lone UTF-16 surrogates cannot exist as UTF-8 files (the
  // Rust CLI rejects them while decoding), so they are counted, not replayed.
  const seen = new Map();
  const malformed = new Set();
  for (const line of readFileSync(log, 'utf8').split('\n')) {
    if (!line) continue;
    const entry = JSON.parse(line);
    if (!entry.source.isWellFormed()) malformed.add(entry.source);
    else if (!seen.has(entry.source)) seen.set(entry.source, entry);
  }
  const order = (a, b) => (a.source < b.source ? -1 : a.source > b.source ? 1 : 0);
  const all = [...seen.values()].sort(order);
  const digest = text => createHash('sha256').update(text).digest('hex');
  const sampled = all.filter(c => !c.ok || pinned.has(c.source));
  const rest = all.filter(c => c.ok && !pinned.has(c.source))
    .map(c => [digest(c.source), c]).sort((a, b) => (a[0] < b[0] ? -1 : 1)).map(([, c]) => c);
  const cases = [...sampled, ...rest.slice(0, ADMITTED_SAMPLE)].sort(order);
  const meta = n => ({
    meta: {
      reference: 'src/compiler.mjs',
      reference_sha256: digest(readFileSync(join(root, 'src/compiler.mjs'))),
      closed_quantity_sha256: digest(readFileSync(join(root, 'src/closed_quantity.mjs'))),
      node: process.version,
      js_suite: summary || 'unknown',
      recorded: all.length,
      excluded_lone_surrogate_sources: malformed.size,
      cases: n,
    },
  });
  const write = (file, list) => writeFileSync(file, [meta(list.length), ...list].map(e => JSON.stringify(e)).join('\n') + '\n');
  write(out, cases);
  const full = process.argv.indexOf('--full');
  if (full > 0 && process.argv[full + 1]) write(process.argv[full + 1], all);
  const ok = cases.filter(c => c.ok).length;
  console.error(`Recorded ${all.length} cases; wrote ${cases.length} (${ok} admitted, ${cases.length - ok} rejected) to ${relative(root, out)}`);
} finally {
  rmSync(dir, {recursive: true, force: true});
}
