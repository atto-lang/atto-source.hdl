#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
prove(){ yosys -Q -p "read_verilog -formal -sv $1 effect_formal.sv; prep -top effect_formal -flatten; opt; sat -verify -prove-asserts"; }
prove effect_gate.sv >"$tmp/good" 2>&1 || { cat "$tmp/good";exit 1; }
grep -F 'SUCCESS!' "$tmp/good"
for pattern in 'msg!=expected' 'seen\[id-1\]' 'trusted==((6.d1<<count)-6.d1)';do
 # Mutate specific predicates, never the model oracle.
 case "$pattern" in
 'msg!=expected') sed 's/msg!=expected/1\x27b0/' effect_gate.sv >"$tmp/m.sv";;
 'seen\[id-1\]') sed 's/if(seen\[id-1\])/if(1\x27b0)/' effect_gate.sv >"$tmp/m.sv";;
 *) sed "s/trusted==((6'd1<<count)-6'd1)/1'b1/" effect_gate.sv >"$tmp/m.sv";;
 esac
 if cmp -s effect_gate.sv "$tmp/m.sv";then exit 1;fi
 if prove "$tmp/m.sv" >"$tmp/bad" 2>&1;then echo "undetected $pattern";exit 1;fi
 grep -F 'proof did fail' "$tmp/bad" || { cat "$tmp/bad";exit 1; }
done
echo 'HDL_COMMITTED_EFFECT_SAT_PASS mutants=3 guest_atto=0'
