#!/usr/bin/env python3
"""Mutation replay of the reference RTL, not compiler-generated hardware."""
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent
DESIGN = ROOT / "scalar_wire_v1.sv"
PROOF = ROOT / "scalar_wire_v1_formal.sv"

def blob(path):
    data = path.read_bytes()
    return hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()

def require(condition, message):
    if not condition:
        raise RuntimeError(message)

def main():
    require(blob(DESIGN) == "1baffbedb78cbb95f1308580a440aea47f6b389b", "design blob drift")
    require(blob(PROOF) == "14897226076922233b8ebf8c7c8d00e3bb4cb561", "proof blob drift")
    original = DESIGN.read_text(encoding="utf-8")
    mutations = [
        ("preserve_nan_payload", "(&bits[62:52] && |bits[51:0]) ? 64'h7ff8000000000000 : bits", "bits"),
        ("erase_non_nan_sign", " : bits;", " : {1'b0,bits[62:0]};"),
        ("normalize_infinity", "(&bits[62:52] && |bits[51:0])", "(&bits[62:52])"),
        ("reverse_wire_order", "{normalized[7:0],normalized[15:8],normalized[23:16],normalized[31:24],\n                     normalized[39:32],normalized[47:40],normalized[55:48],normalized[63:56]}", "normalized"),
        ("accept_noncanonical_boolean", "(boolean_byte <= 8'd1)", "(boolean_byte <= 8'd2)"),
        ("wrong_boolean_value", "(boolean_byte == 8'd1)", "(boolean_byte != 8'd1)"),
        ("accept_noncanonical_nan", "(bits == normalized)", "1'b1"),
    ]
    with tempfile.TemporaryDirectory(prefix="atto-wire-rtl-proof-") as work:
        work = Path(work)
        shutil.copyfile(PROOF, work / "proof.sv")
        def solve(source, should_pass, label):
            (work / "design.sv").write_text(source, encoding="utf-8")
            p = subprocess.run(
                ["yosys", "-Q", "-p", "read_verilog -formal -sv design.sv proof.sv; prep -top scalar_wire_v1_formal -flatten; sat -prove-asserts -show-inputs"],
                cwd=work, capture_output=True, text=True, timeout=60,
            )
            require(p.returncode == 0, f"{label}: solver/tool failure: {p.stderr}")
            good = "SAT proof finished - no model found: SUCCESS!"
            bad = "SAT proof finished - model found: FAIL!"
            require((good in p.stdout) == should_pass and (bad in p.stdout) != should_pass,
                    f"{label}: unexpected solver result\n{p.stdout[-3000:]}")
            if not should_pass:
                print(f"RTL_MUTATION_DETECTED {label}", flush=True)
        solve(original, True, "baseline")
        for name, old, replacement in mutations:
            require(original.count(old) == 1, f"{name}: mutation anchor")
            solve(original.replace(old, replacement), False, name)
    print(f"RTL_WIRE_MUTATIONS_PASS baseline=1 mutants={len(mutations)}")

if __name__ == "__main__":
    main()
