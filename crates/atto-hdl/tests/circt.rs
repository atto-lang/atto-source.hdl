//! Checks against real CIRCT and Yosys. Ignored by default because they need
//! `circt-opt` and `yosys` on PATH; CI runs them with a pinned CIRCT:
//!
//! ```text
//! cargo test --test circt -- --ignored
//! ```

use atto_hdl::{backend::mlir, backend::sv, compile, parse, Emit};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("atto-hdl-{}-{}", tag, std::process::id()));
        std::fs::create_dir(&dir).expect("fresh temporary directory");
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run a tool, returning (success, stdout, stderr). A missing tool panics:
/// an explicitly requested check must not pass by being skipped.
fn run(tool: &str, args: &[&str], dir: &Path) -> (bool, String, String) {
    let out = Command::new(tool)
        .args(args)
        .current_dir(dir)
        .env("LC_ALL", "C")
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {}", tool, e));
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Export MLIR to Verilog with CIRCT.
fn export_verilog(mlir_text: &str, dir: &Path) -> String {
    std::fs::write(dir.join("design.mlir"), mlir_text).unwrap();
    let args = ["design.mlir", "--export-verilog", "-o", "/dev/null"];
    let (ok, stdout, stderr) = run("circt-opt", &args, dir);
    assert!(ok, "circt-opt failed:\n{}\n{}", stderr, mlir_text);
    assert!(
        stdout.contains("endmodule"),
        "no Verilog exported:\n{}",
        mlir_text
    );
    stdout
}

const PROVED: &str = "SAT proof finished - no model found: SUCCESS!";
const REFUTED: &str = "SAT proof finished - model found: FAIL!";

/// Compare two designs, both named `ores_f`, with a Yosys SAT miter.
fn check_equivalence(ours: &str, circt: &str, expect_equal: bool, dir: &Path) {
    std::fs::write(dir.join("ours.sv"), ours).unwrap();
    std::fs::write(dir.join("circt.sv"), circt).unwrap();
    let script = format!(
        "read_verilog -sv ours.sv; rename ores_f gold; read_verilog -sv circt.sv; \
         proc; opt; miter -equiv -make_assert gold ores_f miter; flatten miter; \
         sat {} -prove-asserts -show-inputs -show-outputs miter",
        if expect_equal { "-verify" } else { "-falsify" }
    );
    let (ok, stdout, stderr) = run("yosys", &["-Q", "-T", "-p", &script], dir);
    let count = |s: &str| stdout.lines().filter(|l| l.trim() == s).count();
    let expected = if expect_equal { (1, 0) } else { (0, 1) };
    assert!(
        ok && (count(PROVED), count(REFUTED)) == expected,
        "expected equal={}\n--- ours\n{}--- circt\n{}--- yosys\n{}{}",
        expect_equal,
        ours,
        circt,
        stdout,
        stderr
    );
}

/// CIRCT parses, verifies and exports every admitted corpus case.
#[test]
#[ignore = "needs circt-opt"]
fn circt_accepts_every_admitted_corpus_case() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/js-corpus.jsonl");
    let modules: Vec<String> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .skip(1)
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|c| c["ok"] == true && c["profile"] == "scalar")
        .map(|c| mlir::emit(&parse(c["source"].as_str().unwrap()).unwrap()))
        .collect();
    assert!(modules.len() > 1000, "only {} cases", modules.len());
    let dir = TempDir::new("corpus");
    std::fs::write(dir.0.join("all.mlir"), modules.join("\n// -----\n\n")).unwrap();
    let args = [
        "all.mlir",
        "--split-input-file",
        "--export-verilog",
        "-o",
        "/dev/null",
    ];
    let (ok, stdout, stderr) = run("circt-opt", &args, &dir.0);
    let head: String = stderr.chars().take(4000).collect();
    assert!(ok, "circt-opt rejected the corpus:\n{}", head);
    let exported = stdout
        .lines()
        .filter(|l| l.starts_with("endmodule"))
        .count();
    assert_eq!(exported, modules.len(), "exported module count");
    println!("CIRCT_CORPUS_PASS: {} modules", exported);
}

/// CIRCT's Verilog and our SystemVerilog are equal for all inputs.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn circt_verilog_is_equivalent_to_ours() {
    let mut sources = Vec::new();
    for w in [1, 8, 16, 32, 64] {
        for e in ["a + b", "a - b", "a & b", "a | b", "a ^^ b"] {
            sources.push(format!("fnc f(u{w} a, u{w} b): u{w} {{ return {e}; }}"));
        }
        // Boundary constants, including the sign bit, as operands.
        let max = u64::MAX >> (64 - w);
        for c in [0, 1, max >> 1, (max >> 1) + 1, max] {
            sources.push(format!("fnc f(u{w} a): u{w} {{ return {c} - a; }}"));
        }
    }
    sources.push("fnc f(u8 a, u8 b): u8 { return a - 9 | b ^^ a & 200 + b; }".into());
    sources.push("fnc f(u8 a, u8 b, u8 c): u8 { return a - (b - c) - (a + c); }".into());

    let dir = TempDir::new("equivalence");
    for source in &sources {
        let module = parse(source).unwrap();
        let circt = export_verilog(&mlir::emit(&module), &dir.0);
        check_equivalence(&sv::emit(&module), &circt, true, &dir.0);
    }

    // Negative control: a wrong MLIR operation must be refuted.
    let source = "fnc f(u8 a, u8 b): u8 { return a - b; }";
    let good = compile(source, Emit::Mlir).unwrap();
    let wrong = good.replace("comb.sub", "comb.add");
    assert_ne!(good, wrong);
    let circt = export_verilog(&wrong, &dir.0);
    let ours = compile(source, Emit::SystemVerilog).unwrap();
    check_equivalence(&ours, &circt, false, &dir.0);
    println!(
        "CIRCT_EQUIVALENCE_PASS: {} proofs; 1 mutant refuted",
        sources.len()
    );
}
