# Interval extrema proof (mathematical model only)

Run `z3 -smt2 tests/formal/interval-extrema.smt2` with a trusted Z3 toolchain.
Require exactly five UNSAT then two SAT results, clean completion, no stderr.
The first five obligations cover add/sub bounds, four-corner multiplication
bounds, and attainment of both product extrema. The two SAT controls catch
incorrect subtraction and an unsound two-corner multiplication shortcut.
The real-domain inequalities imply the corresponding integer inequalities;
integer endpoint attainment follows because the endpoints are integers.
This is not a proof of JavaScript implementation correctness, finite-width
RTL equivalence, scheduling, timing, or hardware support. The separate
exhaustive host differential tests bind the implementation for small widths.
Do not count this model as an executed CI gate until an actual trusted
exact-head solver run is available.
