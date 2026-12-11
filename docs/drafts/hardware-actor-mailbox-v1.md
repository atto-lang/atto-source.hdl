# Hardware actor mailbox and backpressure

Status: proposal only; implementation and verification pending.

Extend existing rtl/atto_fifo.sv rather than duplicate it. Define ready/valid acceptance at clock edges, stable payload during stalls, full/empty and simultaneous enqueue/dequeue semantics. Specify reset flush and bounded capacity; no implicit delivery on rejected send. Acceptance: randomized scoreboard, wraparound, depth one, sustained backpressure and formal FIFO ordering/conservation.

## Admission

Preserve existing language semantics and explicit unsupported-feature diagnostics. No new syntax is approved by this proposal. Require exact-head simulation and synthesis evidence before claiming support. Use existing verification infrastructure and do not export source without applicable authorization.
