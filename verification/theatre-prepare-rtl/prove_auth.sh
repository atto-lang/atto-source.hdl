#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
prove() {
  yosys -Q -p "read_verilog -formal -sv prepare_gate.sv $1 auth_formal.sv; prep -top auth_formal -flatten; opt; sat -verify -prove-asserts -seq 6 -set-init-zero"
}
prove auth_envelope.sv >"$tmp/proof.log" 2>&1 || { cat "$tmp/proof.log"; exit 1; }
grep -F 'SUCCESS!' "$tmp/proof.log"
for field in 'reply_id==id' 'reply_generation==g' 'reply_plan==h' 'reply_receipts==r' 'reply_receipt_count==rn'; do
  sed "s/$field/1'b1/" auth_envelope.sv > "$tmp/mutant.sv"
  if cmp -s auth_envelope.sv "$tmp/mutant.sv"; then echo "mutation not applied: $field";exit 1;fi
  if prove "$tmp/mutant.sv" >"$tmp/mutant.log" 2>&1; then echo "undetected: $field";exit 1;fi
  grep -F 'proof did fail' "$tmp/mutant.log" || { cat "$tmp/mutant.log";exit 1; }
done
sed 's/\.receipt_count(rn)/.receipt_count(n)/' auth_envelope.sv > "$tmp/mutant.sv"
if cmp -s auth_envelope.sv "$tmp/mutant.sv"; then exit 1; fi
if prove "$tmp/mutant.sv" >"$tmp/mutant.log" 2>&1; then echo 'undetected count alias';exit 1;fi
grep -F 'proof did fail' "$tmp/mutant.log" || { cat "$tmp/mutant.log";exit 1; }
echo 'HDL_AUTH_SAT_PASS depth=6 mutants=6 guest_atto=0'
