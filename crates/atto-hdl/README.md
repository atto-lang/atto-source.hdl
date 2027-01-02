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

`atto-hdl [--profile=int] [--emit=sv|--emit=mlir] INPUT.atto [OUTPUT]` writes to OUTPUT
(which must not already exist) or to stdout.

## What is supported

| | Rust | JS reference |
|---|---|---|
| Scalar combinational profile (`u1..u64`, checked `+ -`, `wrapping_add`/`wrapping_sub`, `& \| ^^`, equality conditionals, `Integer.bit_xor`, literals, all header spellings, namespace/export metadata) | yes | yes |
| Fail-closed admission diagnostics for that profile | yes, same codes and offsets | yes |
| SystemVerilog output | byte-identical | yes |
| CIRCT `hw`/`comb` MLIR output | yes | no |
| `int` profile (`--profile=int`, below) | yes | no |
| Closed checked-quantity profile (`fnc main(): int`, units, dimensions) | `HDL_PROFILE_NOT_PORTED` | yes |
| Checked signed namespace providers, boolean reduction, index declarations, typed recovery | not yet | yes |

### The `int` profile

`--profile=int` compiles a file of one or more functions over `int` (signed
64-bit; `i64` and `int64` are the same type), `i8`, `i16`, `i32`, `u8`, `u16`,
`u32`, `u64` (also `uint`) and `bool` (one bit), such as
[`core/types.atto`](../../core/types.atto). Each `fnc` becomes one module.

* `+`, `-`, `*` and unary `-` are checked. A module that can overflow gets an
  `out_fault` port; on a fault `out_result` is 0. Constants are computed at
  compile time, so a constant overflow is a compile error.
* `*` works everywhere on the 8- and 16-bit types. On wider types, including
  `int`, it is too slow for one clock cycle, so unless both sides are constants it
  needs an actor with `turn_cycles` (below). A function that multiplies them must
  be called by such an actor, and has no module of its own; otherwise it is the
  error `HDL_MULTIPLY_WIDTH`.
* `Integer.div_trunc(a, b)` divides two values of the same integer type and rounds
  toward zero. `Integer.rem(a, b)` is the remainder, with the sign of `a`, and takes
  only `int`, as in atto-spec `decisions/2026-12-31-sized-integer-division.md`. A
  zero divisor is a fault, and so is the smallest value of a signed type divided
  by -1; its remainder is 0. With two constants, these are compile errors.
  * Division always takes several clock cycles, so the rules for wide `*` apply to
    every type. The error for a function that no actor calls is `HDL_DIVIDE_CYCLES`.
  * `/` is rejected: on two integers it gives a `double`. `Integer.mod` is not
    supported yet.
* The longer spellings `int8` to `int64`, `uint8` to `uint64` and `boolean` name
  the same types.
* Each integer type has its own range, and a result outside it is a fault.
  Types do not mix: both operands must have the same type. A literal takes the type its context needs and must fit it,
  as must every step of arithmetic on literals: `300 - 100` is not a `u8`.
  Without such a context, as in `val x = 1`, a literal is an `int`.
* `a as i32` converts between two integer types, and is always written, as atto-spec
  `decisions/2027-01-01-integer-conversions.md` rules. A value that does not fit is a
  fault, and for a constant a compile error. Widening can never fail and adds no
  fault output. `as` binds like a comparison: `a + b as int` converts the sum, and
  `(a as int) + b` only `a`. `as?` is rejected, because there is no `Option` yet.
* `&&`/`and` and `||`/`or` short-circuit: a fault on the right counts only if
  the right side is reached.
* `==` and `!=` compare two values of the same type; `<`, `<=`, `>` and `>=`
  compare integers. There is no truthiness and comparisons do not chain. `^^` and
  `xor` are boolean exclusive or, and bind tighter than `&&`.
* Conditional values are `if c then a elif d then b else e fi` (also `ifnot`
  and `unless`) and `c ? a : b`. Early returns may be written `if c do return
  a; fi`, `do if c then return a; fi` or `if c { return a; }`. Every path must
  return. Only the selected arm can fault.
* A function may call others in the same file, before or after they are
  declared, with positional and then labelled arguments (`x: 1` or `x = 1`).
  Each call is one module instance. All arguments are evaluated, so a fault in
  an argument counts even if the callee ignores it. Recursion is an error, and
  a hierarchy is limited to 64 levels and 4,096 instances.
* `val int x = e;`, `val x: int = e;` and `val x = e;` bind an immutable
  variable to a runtime value, which is evaluated once, even if unused.
  `const` (or a bare `int x = e;`) needs a compile-time value; calls do not
  count as one yet. Shadowing is an error, and variables end with their block
  or arm. Statements and arms nest or follow each other at most 64 deep.
* Not supported yet: mutable variables, imports and division.

### Clocked actors

A file in the `int` profile may also define serial actors. Each becomes one
clocked module, following atto-spec `proposals/clocked-hardware-actors-v1.md`:

```atto
define class Add implements UnaryRequest<int> as
  val int amount;
end

#[mailbox_capacity(2)]
define serial actor Accumulator as
  state {
    let int total: 0
  }

  receive(ActorMail<Add> mail): void ::
    val total = self.handle_state(critical-write |s| -> {
      s.total = s.total + mail.value.amount;
      return s.total
    });
    mail.respond_with(total).or_throw();
  end
end
```

* `ores_Accumulator` has one clock, a synchronous active-high reset, and
  ready/valid ports for messages (`in_*`) and replies (`out_*`). It completes
  at most one turn per cycle, unless it declares longer turns.
  `ores_Accumulator_turn` is the logic of one turn.
* A turn that overflows changes no state, replies with `out_error`, and raises
  `fault`. The actor then waits for `restart` with its queued mail intact.
* `mailbox_capacity` is required, from 1 to 64. The mailbox is made of
  registers, so a large one is expensive.
* `#[mailbox_capacity(2), turn_cycles(4)]` makes every turn take exactly four clock
  cycles, from 1 (the default) to 1,024, so that it can do more work at the same
  clock speed. This is section 9 of the proposal, which the owner has accepted.
  * The compiler divides the work over the cycles. It may leave some unused if
    more steps would not help.
  * All effects of a turn happen at the end of its last cycle, and until then its
    message keeps its place in the mailbox. A turn that fails is no shorter.
  * A turn with too few cycles for its work is the error `HDL_TURN_CYCLES`, which
    says how many it needs. A 32-bit product needs 2 and a 64-bit one 4. Products
    that use each other's results add up; others can share the same cycles.
  * A division needs 4 cycles for 8 bits, 9 for 16, 17 for 32 and 66 for 64. This
    also counts when nothing uses the result. `Integer.div_trunc(a, b)` and `Integer.rem(a, b)` of
    the same values share one divider.
* `receive` returns `void` and answers with
  `mail.respond_with(...).or_throw()`, as atto-spec
  `decisions/2026-12-31-open-surface-forms.md` (Q9) rules.
  * State is reachable only in a `handle_state` callback, `critical-write` or
    `critical-read`. Its result is the answer, passed directly or through a
    `val`; it cannot be used in a larger expression yet. Inside a statement
    conditional, every arm must return; an assignment cannot fall through past
    `fi`.
  * An answer that does not need the state needs no `handle_state`. `receive` then
    has ordinary statements, and every path ends with one
    `mail.respond_with(...).or_throw()`, as in
    [`percent.atto`](../../tests/fixtures/clocked-actor-v1/percent.atto). Nothing
    may follow an answer, so a conditional that answers needs an `else`.
* `define serial unary actor` and a `receives Add` clause are accepted.
* Messages are classes that implement `UnaryRequest<T>`, or `OneWayMessage` in a
  pipeline (below). `T` and the fields are
  any of the types above.
* Not supported yet: `send` to a given actor.

### Actor pipelines

Actors can pass messages along a fixed pipeline, following section 8 of the same
proposal. [`level-alarm.atto`](../../tests/fixtures/actor-pipeline-v1/level-alarm.atto)
is a complete example with three stages.

```atto
#[mailbox_capacity(2)]
define serial actor Calibrate receives Reading emits Level as
  receive(ActorMail<Reading> mail): void ::
    emit(Level(mail.value.level - 3));
  end
end

define const level_alarm = Actor.pipe(Calibrate(), Smooth(), Threshold());
```

* The constant becomes the module `ores_level_alarm`, with the ready/valid ports
  of the first stage's mailbox and the last stage's output. Stage `n` has its own
  `fault_n` and `restart_n`.
* A turn emits at most one message, as its last statement, on the same edge as
  its state change. A failed turn does neither.
* A stage starts a turn only when its output slot is free, so a full receiver
  makes it wait and nothing is dropped. A pipeline has no loops, so its stages
  cannot wait for each other in a circle.
* `handle_state`, if used, comes first, as `val x = self.handle_state(...)`.
* A pipeline has 2 to 16 stages, all from the same file, and every stage
  declares `receives` and `emits`. Branches, merges, nested pipelines, constructor
  arguments and replies between stages are rejected.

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

* `tests/int_profile.rs` checks the `int` profile's semantics and rejections.
  `tests/circt.rs` proves `core/types.atto` and every operator, for all
  inputs and through both back ends, against Verilog written by hand. For `*`
  that covers the overflow check and the result's width, and trusts Yosys for
  the product itself.

* `tests/multiply.rs` runs in the `multiply` CI job and checks products and
  quotients. It compiles the generated Verilog of both back ends with Verilator and
  compares it with exact arithmetic. Products are checked on every pair of 8- and
  16-bit values, and on about 16 million pairs for each 32- and 64-bit design.
  Quotients and remainders are checked on every pair of 8-bit values, and on fewer
  pairs for the wider types, whose turns are long. Every sample includes all pairs
  of values near a power of two.

* `tests/clocked_actor.rs` and `tests/actor_pipeline.rs` check what one turn does
  and what is rejected. `tests/circt.rs` proves actors and two-stage pipelines on
  every input sequence of a fixed number of cycles, which is not a proof for all
  time. `tests/clocked-actor-rtl.mjs` and `tests/actor-pipeline-rtl.mjs` simulate
  longer random runs.

* `tests/turn_cycles.rs` checks which turns of several cycles are accepted, and
  that dividing a turn does not change its result. `src/steps.rs` checks the methods
  used for wide products and for division on every pair of 8-bit values. `tests/circt.rs` proves
  when a longer turn begins and ends, and that a divided turn equals an undivided
  one for all inputs.

* `tests/ecp5.rs` runs in the `ecp5` CI job. It places actors on a real FPGA
  family and checks their clock speed; see below. It also runs the two
  simulations above on the synthesized FPGA cells of both back ends.

No check has run on a physical device.

## Size and speed on an FPGA

Without `turn_cycles`, an actor does a whole turn in one clock cycle, so more work
in a turn means a slower clock for everything on that clock. These are the results for a Lattice ECP5
LFE5U-25F (24,288 LUTs) in its slowest speed grade, placed with three seeds by
the Yosys and nextpnr versions pinned in `.github/workflows/atto-hdl-rust.yml`.
Speeds are the tool's estimates for paths between registers.

| Design | LUTs | Flip-flops | MHz |
| --- | ---: | ---: | ---: |
| `level-alarm.atto`, three stages of `u8` and `u16` | 230 | 124 | 205 to 210 |
| The same, through CIRCT | 186 | 124 | 204 to 205 |
| `accumulator.atto`, one `int` addition per turn | 212 | 261 | 144 to 146 |
| The same, through CIRCT | 212 | 261 | 139 to 143 |
| No addition | 589 | 195 | 228 to 246 |
| Two `int` additions | 405 | 389 | 108 to 110 |
| Four `int` additions | 664 | 645 | 74 to 76 |
| Eight `int` additions | 1186 | 1157 | 44 to 45 |
| One `int` addition, mailbox of 16 | 1164 | 1160 | 118 to 127 |
| One `int` addition, mailbox of 64 | 4371 | 4234 | 100 to 109 |
| One `u8` multiplication | 95 | 45 | 107 to 111 |
| One `i8` multiplication | 48 | 45 | 92 to 105 |
| One `u16` multiplication | 67 | 85 | 89 to 105 |
| One `i16` multiplication | 87 | 85 | 90 to 93 |
| One `i16` multiplication and one addition | 152 | 101 | 88 to 90 |

These designs take several cycles for each turn:

| Design | Cycles | LUTs | Flip-flops | Multiplier blocks | MHz |
| --- | ---: | ---: | ---: | ---: | ---: |
| Eight `int` additions | 2 | 1124 | 1416 | 0 | 74 to 76 |
| Eight `int` additions | 4 | 1188 | 1611 | 0 | 101 to 104 |
| Eight `int` additions | 8 | 1126 | 1808 | 0 | 129 to 132 |
| One `i16` multiplication | 2 | 81 | 118 | 1 | 133 to 140 |
| One `u32` multiplication | 2 | 338 | 263 | 4 | 91 to 96 |
| One `i32` multiplication | 2 | 345 | 264 | 4 | 90 to 94 |
| One `i32` multiplication | 3 | 249 | 351 | 4 | 127 to 132 |
| One `i32` multiplication and one addition | 4 | 437 | 415 | 4 | 110 to 111 |
| One `u64` multiplication | 4 | 773 | 1124 | 16 | 101 to 107 |
| One `i64` multiplication | 4 | 898 | 1134 | 16 | 99 to 106 |
| One `i64` multiplication | 6 | 1164 | 1169 | 16 | 105 to 118 |
| One `i64` multiplication and one addition | 6 | 975 | 1362 | 16 | 102 to 104 |
| One `i8` division | 4 | 216 | 113 | 0 | 100 to 103 |
| One `i16` division | 9 | 690 | 272 | 0 | 112 to 114 |
| One `i32` division | 17 | 2390 | 793 | 0 | 94 to 96 |
| One `i64` division | 66 | 8818 | 4686 | 0 | 110 to 117 |

* Each further checked 64-bit addition in a turn adds a little over 2 ns.
* Each addition after the first also adds a 64-bit message field here, and so
  two more 64-bit mailbox registers.
* A large mailbox is the limit in both size and speed: from 16 messages up, its
  slowest path has less logic than one addition and is mostly wiring.
* Each 8- or 16-bit multiplication uses one of the chip's 28 multiplier blocks. The
  block takes about the same time whatever the width, so 8 bits are not much
  faster than 16.
* The fewest cycles for a product follow from these speeds. A 32-bit one in one
  cycle reached only 56 to 64 MHz, and an `i64` one in three only 62 to 66.
* A 64-bit product takes 16 blocks, so this chip has room for one. Steps do not
  share a multiplier yet.
* More cycles stop helping once the multiplier block is the longest step. One
  product then uses 3 (32 bits) or 5 (64 bits) of its cycles.
* A division gives one bit of the quotient after another, so its time grows with
  the square of the width. The fewest cycles again follow from the speeds: with one
  cycle less, `i8` reached only 76 to 83 MHz, `i16` 85 to 88, `i32` 66 to 73 and
  `i64` 77 to 84.
* A 64-bit division takes more than a third of this chip. Steps do not share a
  subtractor yet.
* CI fails if a design falls below about 80% of these speeds.

## Toward the canonical front end

`docs/hardware-lowering-admission-v1.md` requires the canonical AttoLang
lexer and parser rather than a second grammar. `frontend` is a faithful port of
the standalone JS parser, kept behind `atto_hdl::parse` so it can be replaced.
The canonical Rust front end (`atto-source.rs`) cannot express fixed-width
unsigned types yet. Once it can, it lowers into `hir::Module` and this
`frontend` module is deleted.
