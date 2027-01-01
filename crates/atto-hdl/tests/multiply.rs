//! Checked multiplication against the host's exact arithmetic, with the
//! generated hardware compiled by Verilator. Ignored by default because it
//! needs `circt-opt`, `verilator` and a C++ compiler on PATH; CI runs it:
//!
//! ```text
//! cargo test --test multiply -- --ignored --nocapture
//! ```
//!
//! Every pair of values is checked, for every type that can be multiplied.

use atto_hdl::{compile_int, Emit};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(tool: &str, args: &[&str], dir: &Path) -> Output {
    Command::new(tool)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("cannot run {tool}: {e}"))
}

/// Checks the share `PART` of `PARTS` of the work, and prints how many pairs it
/// checked, or the first wrong one.
const CHECK: &str = r#"
#include "Vores_f.h"
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <limits>
TYPES
using Limits = std::numeric_limits<T>;
static Vores_f top;
static uint64_t pairs = 0;
static void check(T a, T b) {
    top.in_a = (U)a;
    top.in_b = (U)b;
    top.eval();
    const int64_t exact = (int64_t)a * b;
    const bool fault = exact < Limits::min() || exact > Limits::max();
    const U expected = fault ? 0 : (U)exact;
    if ((bool)top.out_fault != fault || (U)top.out_result != expected) {
        printf("WRONG %lld * %lld\n", (long long)a, (long long)b);
        exit(0);
    }
    pairs++;
}
int main(int, char **argv) {
    const int64_t part = atoi(argv[1]), parts = atoi(argv[2]);
    for (int64_t a = (int64_t)Limits::min() + part; a <= Limits::max(); a += parts)
        for (int64_t b = Limits::min(); b <= Limits::max(); b++) check((T)a, (T)b);
    printf("CHECKED %llu\n", (unsigned long long)pairs);
}
"#;

/// Simulate `a * b` in module `ores_f` of `rtl`. Returns the number of pairs
/// checked, or `None` if one was wrong.
fn check(rtl: &str, signed: bool, bits: u32, dir: &Path) -> Option<u64> {
    std::fs::create_dir(dir).unwrap();
    std::fs::write(dir.join("design.sv"), rtl).unwrap();
    let host = format!("uint{bits}_t");
    let value = if signed { &host[1..] } else { &host };
    let types = format!("using T = {value};\nusing U = {host};");
    std::fs::write(dir.join("check.cpp"), CHECK.replace("TYPES", &types)).unwrap();
    let args = [
        "--cc",
        "--exe",
        "--build",
        "-O3",
        "-Wno-fatal",
        "--top-module",
        "ores_f",
        "--Mdir",
        "built",
        "-o",
        "check",
        "-CFLAGS",
        "-O3",
        "design.sv",
        "check.cpp",
    ];
    let built = run("verilator", &args, dir);
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "verilator failed:\n{errors}\n{rtl}");
    let parts = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let outputs: Vec<String> = std::thread::scope(|scope| {
        let part = |k: usize| {
            let args = [k.to_string(), parts.to_string()];
            let out = run("./built/check", &[&args[0], &args[1]], dir);
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        let workers: Vec<_> = (0..parts).map(|k| scope.spawn(move || part(k))).collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    let counts = outputs.iter().map(|o| {
        let count = o.trim().strip_prefix("CHECKED ");
        assert!(count.is_some() || o.starts_with("WRONG "), "{o}");
        count.map(|n| n.parse::<u64>().unwrap())
    });
    counts.sum()
}

#[test]
#[ignore = "needs circt-opt, verilator and a C++ compiler"]
fn products_match_exact_arithmetic() {
    let root = std::env::temp_dir().join(format!("atto-hdl-multiply-{}", std::process::id()));
    std::fs::create_dir(&root).expect("fresh temporary directory");
    let root = TempDir(root);
    let (mut designs, mut refuted) = (0, 0);
    for bits in [8, 16] {
        for signed in [false, true] {
            let ty = format!("{}{bits}", if signed { "i" } else { "u" });
            let source = format!("fnc f({ty} a, {ty} b): {ty} {{ return a * b; }}");
            let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
            let mlir = compile_int(&source, Emit::Mlir).unwrap();
            std::fs::write(root.0.join("design.mlir"), mlir).unwrap();
            let args = ["design.mlir", "--export-verilog", "-o", "/dev/null"];
            let circt = run("circt-opt", &args, &root.0);
            assert!(circt.status.success(), "{circt:?}");
            let circt = String::from_utf8(circt.stdout).unwrap();
            for (via, rtl) in [("sv", &ours), ("circt", &circt)] {
                let start = std::time::Instant::now();
                let checked = check(rtl, signed, bits, &root.0.join(format!("{ty}-{via}")));
                let checked = checked.unwrap_or_else(|| panic!("{ty} is wrong:\n{rtl}"));
                assert_eq!(checked, 1 << (2 * bits), "every pair once");
                println!(
                    "{ty} through {via}: {checked} pairs, {:.1}s",
                    start.elapsed().as_secs_f32()
                );
                designs += 1;
            }
            // Negative controls: the overflow check without its top bit, or
            // for the other sign.
            let (top, high) = (2 * bits - 1, bits - 1);
            let wrong = if signed {
                ours.replace(&format!("{{t_0[{high}]}}"), "{1'b0}")
            } else {
                ours.replace(
                    &format!("[{top}:{bits}])"),
                    &format!("[{}:{bits}])", top - 1),
                )
            };
            assert_ne!(ours, wrong, "{ours}");
            let found = check(&wrong, signed, bits, &root.0.join(format!("{ty}-wrong")));
            assert_eq!(found, None, "{ty}: a wrong overflow check passed");
            refuted += 1;
        }
    }
    println!("MULTIPLY_PASS: {designs} designs; {refuted} mutants refuted");
}
