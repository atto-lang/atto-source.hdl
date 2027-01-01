# core/types v1 — HDL backend

Independent backend-owned `core/types.atto` source, with no imports from any other compiler backend or shared canonical library tree.

The public `types` module supplies `int_value_bits=64`, `bool_value_bits=1`, `byte_value_bits=8`, signed i64 minimum/maximum, and `fits_i8/i16/i32/i64/u8/u16/u32/u64(int)` range predicates. These check representability of **signed int inputs**. They are not conversions and do not establish sized integer compiler support, ABI storage widths or memory layout. Do not use host Number/BigInt reflection as a silent replacement for Atto nominal identities.

`void` is valueless, not `Unit`. First-class `Unit`, opaque compiler-minted `TypeId`, `TypeInfo<T>` static metadata and checked scalar lowering require independently audited compiler work and are not claimed by this library slice.

Guest acceptance target: link `tests/fixtures/core-types-v1/edge-positive.atto` against this actual module and execute exit 0; reject `void-value-negative.atto` before emission. Record toolchain/target and exact head with nonzero CI steps. **NOT_EXECUTED:** no guest or AOT proof for this PR; unsupported targets must report unsupported explicitly.

## Namespace-only core source

Canonical `use namespace types;` file header plus public top-level functions; no `define module` wrapper. Consumers still explicitly import the symbols. Compiler parse, namespace source identity, static imports, and executed linked guests require separate proofs. Until the current PR compiles and runs, namespace guest parity remains NOT_EXECUTED.

## Compiler-backed core/types admission gate

An additional exact-head Actions job now invokes the **real hdl compiler** directly on the unchanged backend-owned `core/types.atto`. It fails closed when namespace, type or multi-function lowering is unsupported; there is no source-only/fake-guest fallback. The Rust compiler (`crates/atto-hdl`, `--profile=int`) compiles the file: each `fnc` becomes one combinational module, `int` is a signed 64-bit port and `bool` is one bit. The job simulates every range boundary, and the `circt` job of `atto-hdl-rust.yml` proves each module equal to a hand-written bit pattern for all inputs. Calls work only within one file, so linked guests and the negative guests still require separate evidence. No claim of compiler guest success is made without executed runner steps and independently verified output. Keep the PR draft until semantic positive/negative checks and target-appropriate runtime execution are proven.

## HDL source namespace metadata admission

The restricted combinational SystemVerilog compiler now permits a single `use namespace types;` header before the one currently supported unsigned function, and explicitly rejects duplicates/late headers using `HDL_NAMESPACE_DUPLICATE` or `HDL_NAMESPACE_HEADER_ORDER`. Three `.atto` compiler fixtures exercise positive HDL emission plus both negative outcomes through the real CLI. Namespace metadata is not a Verilog package or external import. The JavaScript compiler still rejects the full signed-i64 `core/types.atto`; only the Rust compiler's `int` profile lowers it.
