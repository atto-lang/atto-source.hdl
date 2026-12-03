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

Hosted run 47225212599 reached capacity-8 SAT at depth 20 and hit the external
120-second timeout, after all 12 RTL and synthesized-netlist simulations and
four smaller SAT checks. The new gate retains every depth and both mutants,
logs each completed profile, executes the mutant controls before capacity 8,
and gives that largest solver obligation 570 seconds (600-second external
limit). A timeout is still a hard failure; no proof or simulation is skipped.
Local exact updated replay passes syntax and the 12,756-cycle vector checks.

The explicit-pointer SMT model separately proves that tail=(head+count) mod
capacity and the bounds invariant are maintained by the abstract transition,
including synchronous reset, with integer payloads and six representative
capacities. It also proves retained sequence and append position, and stalled
output stability. The reset invariant is established independently of memory
contents; reset does not physically erase memory. The proof is inductive for
this abstract model, not an unbounded proof of the SystemVerilog. Local libz3
replay on the exact model blob: 36 UNSAT, 6 SAT controls. The full bounded RTL
equivalence gate remains mandatory.
