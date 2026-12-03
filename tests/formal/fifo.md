# Synchronous FIFO reference and refinement obligations

Single clock, single producer and consumer transfer per cycle, no empty bypass.
A full queue permits enqueue only with simultaneous dequeue. Output denotes the
pre-edge head. A valid stalled output must remain stable. Reset starts empty;
this model does not specify asynchronous resets, CDC, RAM inference, or liveness
under a consumer that never asserts ready.

Z3 replay: `z3 -smt2 tests/formal/fifo.smt2`. Six UNSAT obligations then one
SAT overflow control for each of capacities 1, 2, 3, 4, 8, 16.
Proofs cover occupancy/cursor bounds, retained element order, appended element
placement, output stability under backpressure, full/empty admission and
no-transfer preservation. The state invariant is assumed at each transition;
the empty initial state satisfies it. Payloads are unconstrained integers.

Native Node replay: `node --test tests/formal/fifo.test.mjs`. Exhaustive reachable
ring-state search with binary payloads at capacities 1 through 4, independently
refined against an array queue. Fixed inventory: 444 states, 3552 transitions,
196 full exchanges, 1384 stalls. This is executable reference evidence, not
production actor or RTL verification. No claim about arbitrary capacities,
throughput, physical timing, deadlock freedom, or actual RAM semantics.
