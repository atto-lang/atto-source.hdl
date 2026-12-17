# Actor-local memory banking and placement

Status: proposal only; implementation and verification pending.

Reuse src/hardware-bank-proof.mjs. Propose static hot/cold state partition, local SRAM banking and explicit port conflict arbitration. Distinguish FPGA scratchpads from coherent CPU caches; do not promise residency. Preserve observable state semantics and reject unsupported bank mappings. Acceptance: equivalent traces across layouts, synthesis resource reports, bank conflict and throughput measurements.

## Admission

Preserve existing language semantics and explicit unsupported-feature diagnostics. No new syntax is approved by this proposal. Require exact-head simulation and synthesis evidence before claiming support. Use existing verification infrastructure and do not export source without applicable authorization.
