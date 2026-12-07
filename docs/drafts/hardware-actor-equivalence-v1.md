# Hardware actor simulation and formal equivalence

Status: proposal only; implementation and verification pending.

Define a bounded reference transition system and compare accepted message/state/output traces with RTL under stalls and reset. Use Verilator or Icarus, Yosys and SymbiYosys where available; record exact tool versions and source SHA. Prove capacity, ordering, exclusive mutation and conservation under stated assumptions; liveness requires fairness. Include mutation tests and fail closed on skipped tools. No claim of full-language equivalence.

## Admission

Preserve existing language semantics and explicit unsupported-feature diagnostics. No new syntax is approved by this proposal. Require exact-head simulation and synthesis evidence before claiming support. Use existing verification infrastructure and do not export source without applicable authorization.
