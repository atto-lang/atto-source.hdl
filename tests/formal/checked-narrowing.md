# Checked narrowing bit-vector proof

Five representative width pairs: 8→1, 16→8, 32→16, 64→32, 128→64.
Each pair proves signed and unsigned value reconstruction using explicit bounds,
plus checked addition and subtraction when operands and widened result fit the
narrow representation. Widening by one bit prevents mathematical overflow of
the reference sum/difference; unsigned underflow cannot fit the zero-extended
result. Each pair includes two satisfiable controls: zero-extending a negative
signed minimum and unchecked unsigned narrow addition overflow.

Replay: `z3 -smt2 tests/formal/checked-narrowing.smt2`.
Expected ordered transcript: six UNSAT, two SAT, repeated five times.
Local libz3 replay passed all 40 checks on the exact model blob.
This is abstract bit-vector evidence, not a proof of arbitrary widths,
multiplication, the compiler implementation, RTL equivalence or device timing.
