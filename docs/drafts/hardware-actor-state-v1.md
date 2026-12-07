# Hardware actor state lowering

Status: proposal only; implementation and verification pending.

Map sealed state to registers or bounded SRAM; enforce exclusive writer and explicit read arbitration. Reject escaping mutable aliases, unknown widths and unsupported dynamic allocation. Define reset and commit semantics; suspension cannot retain an unvalidated borrow. Reuse src/actor-isolation-access-v1.mjs and existing hardware width proofs. Acceptance: positive scalar and banked state fixtures, negative alias and capacity fixtures, reset and concurrent read/write simulation.

## Admission

Preserve existing language semantics and explicit unsupported-feature diagnostics. No new syntax is approved by this proposal. Require exact-head simulation and synthesis evidence before claiming support. Use existing verification infrastructure and do not export source without applicable authorization.
