# atto-hdl (experimental)

Rust implementation of the AttoLang hardware compiler. It is replacing the
JavaScript compiler in [`src/compiler.mjs`](../../src/compiler.mjs), which
stays in the repository as the reference until the Rust compiler covers
every profile.

```text
.atto source ──> frontend (admission, fail closed) ──> hir::Module (typed, explicit widths)
                                                         ├─> backend::sv    SystemVerilog
                                                         └─> backend::mlir  CIRCT hw/comb MLIR
```

## Usage

```bash
cargo run --manifest-path crates/atto-hdl/Cargo.toml -- tests/fixtures/add8.atto
cargo run --manifest-path crates/atto-hdl/Cargo.toml -- --emit=mlir tests/fixtures/add8.atto
```

`atto-hdl [--emit=sv|--emit=mlir] INPUT.atto [OUTPUT]` writes to OUTPUT
(which must not already exist) or to stdout.

## What is supported

| | Rust | JS reference |
|---|---|---|
| Scalar combinational profile (`u1..u64`, `+ - & \| ^^`, `Integer.bitXor`, literals, all header spellings, namespace/export metadata) | yes | yes |
| Fail-closed admission diagnostics for that profile | yes, same codes and offsets | yes |
| SystemVerilog output | byte-identical | yes |
| CIRCT `hw`/`comb` MLIR output | yes | no |
| Closed checked-quantity profile (`fnc main(): int`, units, dimensions) | `HDL_PROFILE_NOT_PORTED` | yes |
| Checked signed namespace providers, boolean reduction, index declarations, typed recovery | not yet | yes |

## Evidence

* `tests/js_parity.rs` replays `tests/data/js-corpus.jsonl`, recorded from the
  JS reference: every source compiled by the repository's `*.test.mjs` suite,
  the source fixtures and a generated width/operator/header matrix. Admitted
  cases must produce byte-identical SystemVerilog; rejected cases must give the
  same code at the same UTF-16 offset. The checked-in file keeps all rejected
  cases and a deterministic sample of admitted ones. Regenerate it with
  `npm run parity:record` after changing `src/compiler.mjs`. CI also records
  and replays the full set (about 18,800 cases).
* `tests/mlir.rs` checks golden MLIR and runs every admitted corpus case
  through an interpreter for the emitted `hw.constant`/`comb.*` subset,
  comparing against the IR's reference semantics on boundary and
  pseudo-random vectors.

* `tests/circt.rs` runs in the `circt` CI job, against the CIRCT release pinned
  in `.github/workflows/atto-hdl-rust.yml`. `circt-opt` must accept and export
  every admitted case in the checked-in corpus. For a matrix of operators,
  widths and boundary constants, Yosys SAT must prove the exported Verilog
  equal to this compiler's SystemVerilog, and must refute a deliberately wrong
  design. Locally, with `circt-opt` and `yosys` on PATH, run
  `cargo test --test circt -- --ignored`.

These checks cover combinational logic only. They say nothing about timing,
placement or a physical device.

## Toward the canonical front end

`docs/hardware-lowering-admission-v1.md` requires the canonical AttoLang
lexer and parser rather than a second grammar. `frontend` is a faithful port of
the standalone JS parser, kept behind `atto_hdl::parse` so it can be replaced.
The canonical Rust front end (`atto-source.rs`) cannot express fixed-width
unsigned types yet. Once it can, it lowers into `hir::Module` and this
`frontend` module is deleted.
