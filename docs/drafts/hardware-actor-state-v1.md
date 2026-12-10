# Hardware actor state lowering

Status: narrow experimental sealed signed-i64 register lowering candidate; general actor state lowering remains a proposal.

Map sealed state to registers or bounded SRAM; enforce exclusive writer and explicit read arbitration. Reject escaping mutable aliases, unknown widths and unsupported dynamic allocation. Define reset and commit semantics; suspension cannot retain an unvalidated borrow. Reuse src/actor-isolation-access-v1.mjs and existing hardware width proofs. Acceptance: positive scalar and banked state fixtures, negative alias and capacity fixtures, reset and concurrent read/write simulation.

## Admission

Preserve existing language semantics and explicit unsupported-feature diagnostics. No new syntax is approved by this proposal. Require exact-head simulation and synthesis evidence before claiming support. Use existing verification infrastructure and do not export source without applicable authorization.

## Closed source profile

Explicit `--verify=actor-register` admits exactly the attached single zero-initialized signed int field with get and set methods using lexical critical-read/write. Fixed one-instance hardware ABI; write has no guest value and returns zero as the hardware completion word. No arbitrary method bodies, allocation, suspension, banked state or hosted actor behavior. Generated module instantiates the existing bounded register and FIFO; both library modules must be linked. No new syntax or general actor support is claimed. Exact source-to-RTL bounded proof and rejection controls required.
