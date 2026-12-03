# Interval extrema proof (mathematical model only)

Run `z3 -smt2 tests/formal/interval-extrema.smt2` with a trusted Z3 toolchain.
Require exactly twelve UNSAT then two SAT results, clean completion, no stderr.
The obligations cover add/sub bounds, eight exhaustive sign partitions of
four-corner multiplication bounds, and attainment of both product extrema.
The sign split is a complete case decomposition: each upper/lower case
bounds the product by a specific corner. Selection of the minimum/maximum
of four arbitrary real values establishes corner attainment. The two SAT controls catch
incorrect subtraction and an unsound two-corner multiplication shortcut.
The real-domain inequalities imply the corresponding integer inequalities;
integer endpoint attainment follows because the endpoints are integers.
This is not a proof of JavaScript implementation correctness, finite-width
RTL equivalence, scheduling, timing, or hardware support. The separate
exhaustive host differential tests bind the implementation for small widths.
Do not count this model as an executed CI gate until an actual trusted
exact-head solver run is available.
