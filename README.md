> **AI agent instructions (organization-wide):** Before working on code, issues, or pull requests, read and follow the [organization `AGENTS.md`](https://github.com/atto-lang/.github/blob/main/AGENTS.md), including its **merge-first stealth-development policy**. Honor any repository-local `AGENTS.md`, explicit holds, and GitHub-enforced rules.

# atto-source.hdl

## Guest execution requirements

[Atto execution policy](https://github.com/atto-lang/atto-spec/pull/951) requires **full guest AOT** even during development and debugging. OresVM dispatches compiled entries. No Atto interpreter, first-use compilation or fallback is permitted. Reject unsupported paths before emitting executable code.

JIT may only optimize existing compiled paths or instrument authorized side effects such as logs and traces. Sealed images forbid both forms of JIT. Test the same artifact with JIT disabled first. Compare results, errors, application effects and cleanup after enabling and removing optional probes. Qualify guest and process zero-GC separately.

**Dependency linkage and call dispatch are independent.** Static linkage includes a dependency in the image. Dynamic linkage binds an authenticated, ABI-compatible precompiled module before its initializers run. Either can use a fixed call target or select among admitted compiled targets at runtime. For example, a shared library can export one fixed function, and a static executable can use a vtable. Mixed linkage chooses per dependency. Sealed builds require static guest linkage but still permit closed dynamic dispatch. Neither choice authorizes runtime compilation or live rebinding. Only actors may upgrade under the separate generation protocol. See [package linkage](https://github.com/atto-lang/atto-spec/blob/main/language/package-linkage-profiles-v1.md). This target requires static elaboration. Only bounded synthesized selection is eligible.

For synthesis, require static elaboration and bounded RTL. Reject unsupported constructs before RTL output. Simulation cannot stand in for hardware execution. Hosted actor services are outside this subset.


Experimental hardware-description compilation backend for AttoLang.

## Naming and specification migration

This is the canonical [AttoLang backend repository](https://github.com/atto-lang/atto-source.hdl). Use `.atto` for portable AttoLang source and update local remotes to `https://github.com/atto-lang/atto-source.hdl.git`; do not use historical repository links or naming in new examples.

- **Normative grammar and semantics:** [atto-spec](https://github.com/atto-lang/atto-spec). Check the current versioned contracts for ownership operations (`borrow!`, `take!`, `share!`, `copy!`, `copy!!`), implicit argument borrowing, `lt!` binders, `eq`/`neq` value equality, `susp` effects and file/module `define const`. These are *specification targets*, not claims of executable support in this backend.
- **Positive and negative guest execution evidence:** [atto-platform-conformance](https://github.com/atto-lang/atto-platform-conformance) and [atto-compilers-parity-testing](https://github.com/atto-lang/atto-compilers-parity-testing). Report `passed`, `failed`, `unsupported` or `not executed`, and pin exact compiler, source tree, target and toolchain.
- **Portable shared sources and target constraints:** [atto-common-source](https://github.com/atto-lang/atto-common-source) and [atto-target-profiles](https://github.com/atto-lang/atto-target-profiles). Keep backend-specific gaps explicit, and do not infer guest parity from host tests or zero-step CI runs.

## Scope

This repository is the AttoLang ecosystem home for:

- Hardware-target exploration, synthesizable subset definition, and capability-gated compilation.
- Compatibility with the [canonical language specification](https://github.com/atto-lang/atto-spec) where applicable.
- Evidence-based tests, benchmark results, and cross-backend conformance reporting.

## Architecture and compatibility

AttoLang is designed around actors, explicit ownership, and portable concurrency semantics. Backend-specific optimizations must not silently change the shared language contract. Runtime capabilities, target restrictions, and unsupported features should be documented explicitly.

**Canonical runtime terminology:** [TenantVM](docs/TENANT_VM_NAMING_V1.md) is the per-tenant execution boundary in AttoLang generally. This HDL compiler does not implement TenantVM or actor execution; unsupported runtime constructs must continue to fail closed.

The experimental scalar frontend bounds the constructed expression AST to 64 levels, including long left-associated chains with shallow parenthesis depth. Over-depth source is refused before recursive rendering, reference evaluation or SystemVerilog emission.

The scalar subset admits unsigned `u1..u64` with equal-width operands, checked `+`/`-`, explicit `wrapping_add(a, b)`/`wrapping_sub(a, b)`, grouping and bitwise `&`, `|`, `^^`. A module that uses `+` or `-` has an extra `out_fault` output: on overflow it is 1 and `out_result` is 0. Only the selected arm of a conditional can fault, and checked arithmetic in a discarded arm prefix is rejected. Statement-leading `^` aliases `return`; a single infix caret is rejected. The explicitly admitted `Integer.bit_xor(a,b)` spelling remains a restricted hardware-profile compatibility alias, not a claim of portable signed-int or general library support. Modulo, unary complement, shifts, Boolean effects and dynamic constructs remain unsupported. See [hardware lowering admission](docs/hardware-lowering-admission-v1.md).

## Building and testing

Run `npm test` for host tests; generate RTL with `node bin/oreslang-hdl.mjs tests/fixtures/add8.atto /tmp/add8.sv`. The canonical fixture preserves the historical source bytes. With Icarus and Yosys installed, `node tests/rtl-matrix.mjs` and `node tests/rtl-formal-equivalence.mjs` execute 40 designs / 2,760 vectors and 40 complete-width SAT proofs plus two deliberately corrupted designs. Consult the checked-in CI workflows for exact-head evidence. Add target-specific build instructions and exact-head execution results as they become available; do not treat a passing host-unit test as proof of guest-language conformance.

### Virtual device simulator

Run the memory-mapped [timer example](examples/virtual-timer.atto) with Node 22 or newer.

```sh
node examples/run-virtual-timer.mjs
```

[`compileVirtualDevice(source)`](src/virtual-device.mjs) returns a JavaScript class with private per-instance state. Use booleans for `bool` ports and `BigInt` for unsigned data ports. Unsupplied data inputs start at `false` or zero. `VirtualClock.attach(device)` places the instance on a clock, `connect` links matching ports on that clock, and `step()` advances one rising edge.

`setInput(name, value)` sets a steady level and `readOutput(name)` reads the settled value. `pulseInput(name, levels)` accepts a boolean strobe and an optional record of steady input levels as one operation. The strobe remains active through the next successful edge, then returns to the underlying level. `cancelPulse(name)` clears the strobe and leaves the steady levels in place. After a rejected edge, the host can change inputs or cancel the strobe and retry at the same cycle.

The [timer adapter](examples/virtual-timer.mjs) uses aligned 32-bit word transfers at base `0x1000`. `LOAD` (`0x00`) contains the reload count. Write `1` to `CONTROL` (`0x04`) to capture `LOAD` and arm, or `2` to acknowledge. Read `STATUS` (`0x08`) for the level interrupt and `COUNT` (`0x0c`) for the remaining count. The arm edge loads the count and clears the interrupt. Later edges decrement a positive count, with the transition from `1` to `0` asserting the interrupt. Reset takes priority over arm, and expiry takes priority over acknowledgment on the same edge.

Successive arm writes before an edge use the last captured `LOAD`. Multiple acknowledgments before an edge act as one strobe. The reset input clears the device's internal count and interrupt. The bus adapter retains its `LOAD` value.

`MmioBus.map` accepts an own-property record of trusted, synchronous callbacks. Each callback receives a region-relative byte offset, and a write also receives a `u32` word. Reads return `u32` words and writes return `undefined`. The bus rejects nested access or remapping on the same bus during a transfer. Device state atomicity applies to simulated edges. Each adapter is responsible for keeping its own host-side state consistent when a callback fails.

## Project status

This README describes the repository's intended responsibilities. Feature support and release readiness must be established from implementation, tests, and CI evidence rather than this description alone.

## Related repositories

- [AttoLang organization](https://github.com/atto-lang)
- [Language specification](https://github.com/atto-lang/atto-spec)
- [Platform conformance](https://github.com/atto-lang/atto-platform-conformance)
- [Commercial infrastructure](https://github.com/atto-co)

## Repository ownership and contribution routing

**Belongs here:** HDL-target language subset, high-level-to-RTL lowering, hardware ABI, synthesis constraints and negative compile fixtures.

**Belongs elsewhere:** FPGA board deployment belongs in atto-platform.fpga; ASIC implementation constraints in atto-platform.asic; portable language rules in atto-spec.

**Security and portability boundary:** Do not silently reinterpret dynamic/actor semantics as synthesizable; reject unsupported allocations, host I/O and unschedulable concurrency.

AttoLang is the canonical project identity. Use `.atto` source and `atto-*` naming for all new documentation and portable library code. This README defines scope, not feature readiness.

**Acceptance:** name exact source SHA/tree, runtime/toolchain, positive and negative checks and execution receipt before claiming support. Host-only tests and empty CI steps do not prove guest execution.

### Legacy migration and transfer receipts

The historical repository `ores-truffle-oreslang/oreslang-source.hdl` is archived; this canonical repository is a separate AttoLang home. The presence of a similarly named repository, imported source snapshot or migrated PR is not proof of a GitHub ownership transfer, preserved repository ID or executable parity. Retain legacy `.ores` fixtures and command/package spellings only where compatibility requires them until tested replacements are available.

The language/compiler/runtime/tooling and portable ecosystem are governed by [atto-lang](https://github.com/atto-lang); commercial cloud deployments, billing, identity and hosted services belong to [atto-co](https://github.com/atto-co). No repository transfer or commercial carve-out is authorized by this document.

For any future transfer, record exact source commit/tree, stable repository ID, destination rules and visibility, independently approved security and source/target administrative authority, outstanding PRs, Actions, app credentials, packages, releases, webhooks, Pages, dependents and rollback ownership. Do not overwrite an existing repository or mirror private source without explicit authorization. Verify repository identity, tree, controls and executed CI after an actual transfer; an empty or absent job-step list is **NOT_EXECUTED**. Keep transfers independent of syntax renames or full-language AOT/zero-GC claims.

<!-- shared-stdlib:begin -->
## Shared core, alloc and std source

Portable library code for this compiler is maintained once in
[atto-lang/atto-common-source/stdlib](https://github.com/atto-lang/atto-common-source/tree/main/stdlib)
and shared by every `atto-source.*` compiler. The target is that 50–80% of this
repository's `core`, `alloc` and `std` code comes from there
([plan](https://github.com/atto-lang/atto-common-source/blob/main/docs/STDLIB_SHARING_PLAN_V1.md)).

* **Write new portable library code in atto-common-source, not here.** That covers
  algorithms, data structures, policies, codecs and checked arithmetic written in Atto.
  This repository keeps only compiler-specific code: compiler primitive bindings,
  runtime adapters, backend-only exports (an `extension`) and workarounds for a
  language feature this compiler lacks (a `variant_reason` naming the feature).
* **Files listed in [`vendor/atto-stdlib/lock.json`](vendor/atto-stdlib/lock.json) are
  pinned copies.** Fix them in atto-common-source, then update the pin. CI rejects
  local edits to them.
* Before adding a library file, check whether atto-common-source already has it.
  Never copy a library file from another compiler. Move it to atto-common-source instead.

```sh
T=../atto-common-source/tools/atto-stdlib/Cargo.toml
cargo run -q --manifest-path "$T" -- --compiler . sync --upstream ../atto-common-source --revision <common-commit>
cargo run -q --manifest-path "$T" -- --compiler . check --upstream ../atto-common-source
cargo run -q --manifest-path "$T" -- --compiler . ratio --list 20   # shared fraction and largest local files
```

Pinned at atto-common-source `34d0d9dc`: 13 shared units, 14.9% of library code lines.
For extensions, variants and the lock format, see
[shared core, alloc and std source](https://github.com/atto-lang/atto-common-source/blob/main/docs/SHARED_STDLIB.md).
<!-- shared-stdlib:end -->
