"""Independent exact integer oracle for the shared nested arithmetic profile."""
import itertools
import sys

lo, hi = -(1 << 63), (1 << 63) - 1
edge = [lo, lo+1, -3037000500, -3037000499, -2, -1, 0, 1, 2,
        3037000499, 3037000500, hi-1, hi]
counts = [[0]*4 for _ in range(2)]
def hex64(x):
    return f"{x & ((1 << 64)-1):016x}"
with open(sys.argv[1], "w", encoding="ascii") as stream:
    for a,b,c,d,prior in itertools.product(edge,edge,edge,edge,[lo,73,hi]):
        p = a*b
        inner = int(not lo <= p <= hi)
        s = (73 if inner else p)+c
        status, result, route = 0, prior, 0
        if not lo <= s <= hi:
            result, route = -91, 1
        elif d == 0:
            status, route = 2, 2
        else:
            q = abs(s)//abs(d)
            if (s < 0) != (d < 0):
                q = -q
            if not lo <= q <= hi:
                result, route = -91, 3
            else:
                result = q
        counts[inner][route] += 1
        stream.write(" ".join(map(hex64,[a,b,c,d,prior,result]))+f" {status}\n")
assert counts == [[38811,8034,3243,105],[27720,5460,2310,0]], counts
print("HDL_RECOVERY_ORACLE_PASS vectors=85683")
