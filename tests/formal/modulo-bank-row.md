# Modulo banking proof and pairwise admission differential

The abstract model uses integer division and remainder to establish bounded bank
indices, bounded rows, and injectivity of the (bank,row) mapping for bank counts
1, 2, 3, 4, 5, 7, 8, 16, 32, 64, 128, and 256, for every legal depth up to
65536. Two satisfiable controls expose bank-only aliasing and a wrong
power-of-two shortcut for three banks. Expected Z3 transcript is 36 UNSAT,
then 2 SAT. This is not a proof for all possible bank counts or emitted RTL.
The production helper currently reports bank and original address; the row is
a proposed abstract mapping, not a claim of physical RAM generation.

The native Node regression separately enumerates 82944 ordered two-access plans
at depths 1 through 8. Its independent pairwise oracle checks collisions,
read/write and total port limits; expected 36180 admitted and 46764 rejected.
This supplements the existing randomized multi-cycle tests. It does not certify
arbitrary multi-access schedules or target-specific RAM collision behavior.
