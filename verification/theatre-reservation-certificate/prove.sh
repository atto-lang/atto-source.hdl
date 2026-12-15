#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
iverilog -g2012 -s tb -o "$tmp/sim" envelope.sv tb.sv
vvp "$tmp/sim"
prove(){ yosys -Q -p "read_verilog -formal -sv $1 formal.sv; prep -top formal_top -flatten; opt; sat -seq 6 -set-init-zero -verify -prove-asserts"; }
prove envelope.sv >"$tmp/good" 2>&1 || { cat "$tmp/good";exit 1; }
grep -F 'SUCCESS!' "$tmp/good"
for field in 'reply_generation==g' 'reply_id==id' 'reply_context==saved_context' 'reply_voters==saved_voters' 'reply_signatures==saved_signatures' 'authenticated==saved_voters' 'majority(voters)';do
 sed "s/$field/1'b1/" envelope.sv >"$tmp/m.sv"
 if cmp -s envelope.sv "$tmp/m.sv";then exit 1;fi
 if prove "$tmp/m.sv" >"$tmp/bad" 2>&1;then echo "undetected $field";exit 1;fi
 grep -F 'proof did fail' "$tmp/bad" || { cat "$tmp/bad";exit 1; }
done
echo 'HDL_RESERVATION_CERTIFICATE_SAT_PASS mutants=7 guest_atto=0'
