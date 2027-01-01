//! Checked multiplication against the host's exact arithmetic, with the
//! generated hardware compiled by Verilator. Ignored by default because it
//! needs `circt-opt`, `verilator` and a C++ compiler on PATH; CI runs it:
//!
//! ```text
//! cargo test --test multiply -- --ignored --nocapture
//! ```
//!
//! Every pair of values is checked for the 8- and 16-bit types. The 32- and
//! 64-bit types, which need turns of several cycles, have too many pairs: they
//! get every pair of values near a power of two, and millions of random ones.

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
#include "Vdesign.h"
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <limits>
TYPES
using Limits = std::numeric_limits<T>;
static Vdesign top;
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

/// The same for the logic of a turn that lasts `CYCLES` cycles. Its registers
/// still hold the previous product when the next one begins.
const CHECK_TURN: &str = r#"
#include "Vdesign.h"
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <limits>
#include <random>
#include <vector>
TYPES
using Limits = std::numeric_limits<T>;
static Vdesign top;
static uint64_t pairs = 0, faults = 0;
static void check(T a, T b) {
    top.in_mail_a = (U)a;
    top.in_mail_b = (U)b;
    top.clk = 0;
    top.eval();
    for (int cycle = 1; cycle < CYCLES; cycle++) {
        top.clk = 1;
        top.eval();
        top.clk = 0;
        top.eval();
    }
    T exact;
    const bool fault = __builtin_mul_overflow(a, b, &exact);
    const bool right = fault ? (U)top.out_result == 0
                             : (U)top.out_result == (U)exact && (U)top.out_state_last == (U)exact;
    if ((bool)top.out_fault != fault || !right) {
        printf("WRONG %llx * %llx\n", (unsigned long long)(U)a, (unsigned long long)(U)b);
        exit(0);
    }
    pairs++;
    faults += fault;
}
int main(int, char **argv) {
    const uint64_t part = atoi(argv[1]), parts = atoi(argv[2]);
    const int bits = 8 * sizeof(T);
    std::vector<T> near;
    for (int k = 0; k < bits; k++)
        for (int d = -2; d <= 2; d++) {
            const U v = ((U)1 << k) + (U)d;
            near.push_back((T)v);
            near.push_back((T)-v);
        }
    std::sort(near.begin(), near.end());
    near.erase(std::unique(near.begin(), near.end()), near.end());
    for (size_t k = part; k < near.size(); k += parts)
        for (T b : near) check(near[k], b);
    std::mt19937_64 random(part + 1);
    auto value = [&] {
        const int unused = random() % bits;
        return (T)((T)random() >> unused);
    };
    for (uint64_t k = 0; k < 4000000 / parts; k++) {
        const T a = value();
        check(a, value());
        if (a == 0 || a == (T)-1) continue;
        // The factor at which the product stops to fit, and its neighbours.
        const T limit = (k & 1 ? Limits::max() : Limits::min()) / a;
        for (int d = -1; d <= 1; d++) check(a, (T)((U)limit + (U)d));
    }
    if (faults < pairs / 20 || faults > pairs / 20 * 19) printf("ONE-SIDED ");
    printf("CHECKED %llu\n", (unsigned long long)pairs);
}
"#;

/// Simulate `a * b` in `module` of `rtl`. Returns the number of pairs checked, or
/// `None` if one was wrong.
fn check(
    rtl: &str,
    module: &str,
    program: &str,
    signed: bool,
    bits: u32,
    dir: &Path,
) -> Option<u64> {
    std::fs::create_dir(dir).unwrap();
    std::fs::write(dir.join("design.sv"), rtl).unwrap();
    let host = format!("uint{bits}_t");
    let value = if signed { &host[1..] } else { &host };
    let types = format!("using T = {value};\nusing U = {host};");
    std::fs::write(dir.join("check.cpp"), program.replace("TYPES", &types)).unwrap();
    let args = [
        "--cc",
        "--exe",
        "--build",
        "-O3",
        "-Wno-fatal",
        "--top-module",
        module,
        "--prefix",
        "Vdesign",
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
                let checked = check(
                    rtl,
                    "ores_f",
                    CHECK,
                    signed,
                    bits,
                    &root.0.join(format!("{ty}-{via}")),
                );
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
            let found = check(
                &wrong,
                "ores_f",
                CHECK,
                signed,
                bits,
                &root.0.join(format!("{ty}-wrong")),
            );
            assert_eq!(found, None, "{ty}: a wrong overflow check passed");
            refuted += 1;
        }
    }
    println!("MULTIPLY_PASS: {designs} designs; {refuted} mutants refuted");
}

#[test]
#[ignore = "needs circt-opt, verilator and a C++ compiler"]
fn wide_products_match_exact_arithmetic() {
    let root = std::env::temp_dir().join(format!("atto-hdl-wide-{}", std::process::id()));
    std::fs::create_dir(&root).expect("fresh temporary directory");
    let root = TempDir(root);
    let (mut designs, mut refuted) = (0, 0);
    for (ty, signed, bits, fewest) in [
        ("i32", true, 32, 2),
        ("u32", false, 32, 2),
        ("i64", true, 64, 4),
        ("u64", false, 64, 4),
    ] {
        let simulate = |rtl: &str, cycles: u32, name: &str| {
            let program = CHECK_TURN.replace("CYCLES", &cycles.to_string());
            let dir = root.0.join(format!("{ty}-{cycles}-{name}"));
            check(rtl, "ores_Scaler_turn", &program, signed, bits, &dir)
        };
        for cycles in [fewest, fewest + 2] {
            let source = format!(
                "define class Scale implements UnaryRequest<{ty}> as val {ty} a; val {ty} b; end
                 #[mailbox_capacity(1), turn_cycles({cycles})]
                 define serial actor Scaler as
                   state {{ let {ty} last: 0 }}
                   receive(ActorMail<Scale> mail): void ::
                     mail.respond_with(self.handle_state(critical-write |s| -> {{
                       s.last = mail.value.a * mail.value.b;
                       return s.last;
                     }})).or_throw();
                   end
                 end"
            );
            let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
            let mlir = compile_int(&source, Emit::Mlir).unwrap();
            std::fs::write(root.0.join("design.mlir"), mlir).unwrap();
            let args = [
                "design.mlir",
                "--lower-seq-to-sv",
                "--export-verilog",
                "-o",
                "/dev/null",
            ];
            let circt = run("circt-opt", &args, &root.0);
            assert!(circt.status.success(), "{circt:?}");
            let circt = String::from_utf8(circt.stdout).unwrap();
            for (via, rtl) in [("sv", &ours), ("circt", &circt)] {
                let start = std::time::Instant::now();
                let checked = simulate(rtl, cycles, via);
                let checked = checked.unwrap_or_else(|| panic!("{ty} is wrong:\n{rtl}"));
                println!(
                    "{ty} in {cycles} cycles through {via}: {checked} pairs, {:.1}s",
                    start.elapsed().as_secs_f32()
                );
                designs += 1;
            }
            if cycles != fewest {
                continue;
            }
            // Negative controls.
            for (name, from, to) in [
                ("no-carry", " + ", " ^ "),
                ("no-overflow", " == ", " >= "),
                ("wrong-sign", "* $signed(", "* $unsigned("),
            ] {
                if name == "wrong-sign" && !signed {
                    continue;
                }
                // Change every place. The lowest digits have no sign, and in the
                // first addition of an unsigned product a carry needs factors so
                // large that the product does not fit anyway.
                let count = if name == "no-overflow" { 1 } else { usize::MAX };
                let wrong = ours.replacen(from, to, count);
                assert_ne!(ours, wrong, "{name}");
                assert_eq!(simulate(&wrong, cycles, name), None, "{ty}: {name} passed");
                refuted += 1;
            }
            let early = simulate(&ours, cycles - 1, "early");
            assert_eq!(early, None, "{ty}: a cycle too early passed");
            refuted += 1;
        }
    }
    println!("WIDE_MULTIPLY_PASS: {designs} designs; {refuted} mutants refuted");
}
