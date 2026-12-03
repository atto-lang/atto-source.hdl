# Experimental synthesizable FIFO candidate

Single synchronous clock and active-high synchronous reset, with handshake outputs
masked during reset. No empty bypass; simultaneous full dequeue/enqueue is
accepted, and the old head is sampled before the edge. Invalid data is zero.
Only positive capacity/data width are supported. Storage is not erased on reset;
validity, not physical erasure, guards subsequent reads.

The independent shift queue miter deliberately uses no circular indexing.
The hosted replay is intended to simulate RTL and synthesized generic netlists
for capacities 1,2,3,4,8,16 and widths 8,32, using the same 12,756 vectors
checked against both reference models (1,066 full exchanges, 5,258 stalls).
It requires five bounded sequential SAT proofs at capacities 1,2,3,4,8,
two-bit payloads, 2*C+4 time steps from reset, plus two failing RTL mutants.
These are bounded proofs, not unbounded induction or target timing.

Local execution: Node --check and --vectors-only passed. No local Icarus/Yosys.
No compiler-generated RTL, CDC, liveness, multi-producer, fairness, RAM inference,
device timing, or private export claim. Do not count RTL, synthesis, or SAT
as passed before actual hosted execution.
