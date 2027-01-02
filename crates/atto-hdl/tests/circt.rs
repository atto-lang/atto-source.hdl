//! Checks against real CIRCT and Yosys. Ignored by default because they need
//! `circt-opt` and `yosys` on PATH; CI runs them with a pinned CIRCT:
//!
//! ```text
//! cargo test --test circt -- --ignored
//! ```

use atto_hdl::int_hir::MAX_MULTIPLY_BITS;
use atto_hdl::{backend::mlir, backend::sv, compile, compile_int, parse, Emit};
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
    let args = [
        "design.mlir",
        "--lower-seq-to-sv",
        "--export-verilog",
        "-o",
        "/dev/null",
    ];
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
    let gold = ours.replace("module ores_f(", "module gold(");
    check_against_gold(&gold, circt, "f", expect_equal, dir);
}

/// Compare module `gold` with module `ores_<name>` of a design, for all inputs.
fn check_against_gold(ours: &str, circt: &str, name: &str, expect_equal: bool, dir: &Path) {
    std::fs::write(dir.join("ours.sv"), ours).unwrap();
    std::fs::write(dir.join("circt.sv"), circt).unwrap();
    let script = format!(
        "read_verilog -sv ours.sv; read_verilog -sv circt.sv; \
         proc; opt; miter -equiv -make_assert gold ores_{name} miter; flatten miter; \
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

/// Prove or refute the assertions of module `check`, which instantiates a
/// design, on every input sequence of `steps` cycles.
fn check_sequences(check: &str, design: &str, steps: usize, holds: bool, what: &str, dir: &Path) {
    std::fs::write(dir.join("gold.sv"), check).unwrap();
    std::fs::write(dir.join("design.sv"), design).unwrap();
    let script = format!(
        "read_verilog -sv gold.sv; read_verilog -sv design.sv; hierarchy -check -top check; \
         proc; flatten; opt; memory; opt; dffunmap; \
         sat {} -prove-asserts -seq {steps} -show-inputs check",
        if holds { "-verify" } else { "-falsify" }
    );
    let start = std::time::Instant::now();
    let (ok, stdout, stderr) = run("yosys", &["-Q", "-T", "-p", &script], dir);
    println!("{what}: {:.1}s", start.elapsed().as_secs_f32());
    let wanted = if holds { PROVED } else { REFUTED };
    let found = stdout.lines().filter(|l| l.trim() == wanted).count();
    assert!(
        ok && found == 1,
        "{what}, expected equal={holds}\n{design}\n{stdout}{stderr}"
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
        for e in [
            "a + b",
            "a - b",
            "a & b",
            "a | b",
            "a ^^ b",
            "wrapping_add(a, b)",
            "wrapping_sub(a, b)",
            "if a - b eq 1 then a + b else wrapping_sub(b, a) fi",
        ] {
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

    // Negative controls: a wrong MLIR operation and a dropped overflow fault
    // must both be refuted.
    let source = "fnc f(u8 a, u8 b): u8 { return a - b; }";
    let good = compile(source, Emit::Mlir).unwrap();
    let ours = compile(source, Emit::SystemVerilog).unwrap();
    for (from, to) in [("comb.sub", "comb.add"), ("from 8", "from 7")] {
        let wrong = good.replace(from, to);
        assert_ne!(good, wrong);
        let circt = export_verilog(&wrong, &dir.0);
        check_equivalence(&ours, &circt, false, &dir.0);
    }
    println!(
        "CIRCT_EQUIVALENCE_PASS: {} proofs; 2 mutants refuted",
        sources.len()
    );
}

/// `core/types.atto` against bit-pattern definitions written by hand, for
/// every 64-bit input, through both back ends.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn core_types_rtl_is_proved_against_bit_patterns() {
    let source = include_str!("../../../core/types.atto");
    let ours = compile_int(source, Emit::SystemVerilog).unwrap();
    let dir = TempDir::new("core-types");
    let circt = export_verilog(&compile_int(source, Emit::Mlir).unwrap(), &dir.0);
    // A signed value fits N bits when its top 65-N bits are all equal.
    let constants = [
        ("int_value_bits", "64'h40"),
        ("bool_value_bits", "64'h1"),
        ("byte_value_bits", "64'h8"),
        ("int_min_value", "{1'b1, 63'b0}"),
        ("int_max_value", "{1'b0, {63{1'b1}}}"),
    ];
    let predicates = [
        ("fits_i8", "&in_value[63:7] | ~|in_value[63:7]"),
        ("fits_i16", "&in_value[63:15] | ~|in_value[63:15]"),
        ("fits_i32", "&in_value[63:31] | ~|in_value[63:31]"),
        ("fits_i64", "1'b1"),
        ("fits_u8", "~|in_value[63:8]"),
        ("fits_u16", "~|in_value[63:16]"),
        ("fits_u32", "~|in_value[63:32]"),
        ("fits_u64", "~in_value[63]"),
    ];
    let constants = constants.map(|(n, e)| {
        (
            n,
            format!("module gold(output [63:0] out_result); assign out_result = {e}; endmodule\n"),
        )
    });
    let predicates = predicates
        .map(|(n, e)| (n, format!("module gold(input [63:0] in_value, output out_result); assign out_result = {e}; endmodule\n")));
    let mut proofs = 0;
    for (name, gold) in constants.iter().chain(&predicates) {
        for design in [&ours, &circt] {
            check_against_gold(gold, design, name, true, &dir.0);
            proofs += 1;
        }
    }
    assert_eq!(proofs, 2 * ours.matches("endmodule").count());
    // Negative controls: an off-by-one bound and an unsigned comparison.
    let i8_gold = &predicates[0].1;
    for (from, to) in [
        ("<= 64'sh000000000000007f", "< 64'sh000000000000007f"),
        ("64'sh", "64'h"),
    ] {
        let wrong = ours.replace(from, to);
        assert_ne!(ours, wrong);
        check_against_gold(i8_gold, &wrong, "fits_i8", false, &dir.0);
    }
    println!("CORE_TYPES_RTL_PASS: {proofs} proofs; 2 mutants refuted");
}

/// Every `int` profile operator against independent definitions of its value
/// and fault, for all inputs, through both back ends.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn int_profile_operators_are_proved_for_all_inputs() {
    // Overflow by sign rules; signed order by flipping the sign bit.
    const DEFS: &str = "
        wire [63:0] add = in_a + in_b, sub = in_a - in_b, inc = in_a + 64'd1;
        wire add_f = (in_a[63] == in_b[63]) & (add[63] != in_a[63]);
        wire sub_f = (in_a[63] != in_b[63]) & (sub[63] != in_a[63]);
        wire inc_f = in_a == {1'b0, {63{1'b1}}};
        wire lt = {~in_a[63], in_a[62:0]} < {~in_b[63], in_b[62:0]};
        wire eq = ~|(in_a ^ in_b);
    ";
    // (type, source, value when there is no fault, fault)
    let cases = [
        ("int", "a + b", "add", Some("add_f")),
        ("int", "a - b", "sub", Some("sub_f")),
        ("int", "-a", "~in_a + 64'd1", Some("in_a == {1'b1, 63'b0}")),
        ("int", "a + b - b", "in_a", Some("add_f")),
        ("bool", "a < b", "lt", None),
        ("bool", "a <= b", "lt | eq", None),
        ("bool", "a > b", "~(lt | eq)", None),
        ("bool", "a >= b", "~lt", None),
        ("bool", "a == b", "eq", None),
        ("bool", "a != b", "~eq", None),
        ("bool", "c && !d", "c_only", None),
        ("bool", "c || d", "in_c | in_d", None),
        ("bool", "c == d", "~(in_c ^ in_d)", None),
        ("bool", "c != d", "in_c ^ in_d", None),
        ("bool", "c && a + 1 > b", "in_c & gt1", Some("in_c & inc_f")),
        (
            "bool",
            "c || a + 1 > b",
            "in_c | gt1",
            Some("~in_c & inc_f"),
        ),
        ("bool", "a + 1 > b && c", "in_c & gt1", Some("inc_f")),
        ("bool", "!(a + 1 > b)", "~gt1", Some("inc_f")),
        ("bool", "c ^^ d && c", "c_only", None),
        (
            "int",
            "c ? a + b : a - b",
            "in_c ? add : sub",
            Some("in_c ? add_f : sub_f"),
        ),
        (
            "int",
            "if a < b then a elif c then b else 0 fi",
            "lt ? in_a : in_c ? in_b : 64'd0",
            None,
        ),
        ("int", "inc(a)", "inc", Some("inc_f")),
        (
            "int",
            "c ? inc(a) : b",
            "in_c ? inc : in_b",
            Some("in_c & inc_f"),
        ),
        ("int", "first(b, inc(a))", "in_b", Some("inc_f")),
        (
            "bool",
            "c && inc(a) > b",
            "in_c & gt1",
            Some("in_c & inc_f"),
        ),
        (
            "int",
            "clamp(a, hi: b, lo = 0)",
            "in_a[63] ? 64'd0 : (lt | eq) ? in_a : in_b",
            None,
        ),
        // Sibling arms reuse a name for different variables.
        (
            "int",
            "if c then val t = a + b; t else val t = a - b, t fi",
            "in_c ? add : sub",
            Some("in_c ? add_f : sub_f"),
        ),
        // An unused variable is still evaluated, but only in a selected arm.
        (
            "int",
            "if c then val int unused = a + 1; b else a fi",
            "in_c ? in_b : in_a",
            Some("in_c & inc_f"),
        ),
    ];
    // Unused by most cases, and present in all of them.
    let helpers = "
        fnc inc(int x): int { return x + 1; }
        fnc first(int x, int y): int { return x; }
        fnc clamp(int x, int lo, int hi): int {
          if x < lo do return lo; fi
          return if x > hi then hi else x fi;
        }";
    let dir = TempDir::new("int-operators");
    let ports = "input [63:0] in_a, input [63:0] in_b, input in_c, input in_d";
    let (mut proofs, mut refuted) = (0, 0);
    for (ty, expr, value, fault) in cases {
        let source =
            format!("{helpers} fnc f(int a, int b, bool c, bool d): {ty} {{ return {expr}; }}");
        let range = if ty == "int" { "[63:0] " } else { "" };
        let (fault_port, fault_body) = match fault {
            Some(f) => (", output out_fault", format!("assign out_fault = {f};")),
            None => ("", "wire out_fault = 1'b0;".into()),
        };
        let gold = format!(
            "module gold({ports}, output {range}out_result{fault_port});{DEFS}
             wire c_only = in_c & ~in_d;
             wire gt1 = {{~in_b[63], in_b[62:0]}} < {{~inc[63], inc[62:0]}};
             {fault_body}
             assign out_result = out_fault ? 0 : ({value});
             endmodule\n"
        );
        let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
        let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
        for design in [&ours, &circt] {
            check_against_gold(&gold, design, "f", true, &dir.0);
            proofs += 1;
        }
        // Negative controls: a missing overflow check, a lost short circuit, a
        // fault from an unselected arm, a misconnected argument, a confused
        // variable and a dropped fault of an unused one.
        let mutation = match expr {
            "a + b" => Some(("t_0[64] ^ t_0[63]", "1'b0")),
            "c && a + 1 > b" => Some(("(in_c & (t_0", "(1'b1 & (t_0")),
            "c ? inc(a) : b" => Some(("(in_c ? e_", "(1'b1 ? e_")),
            "clamp(a, hi: b, lo = 0)" => Some((".in_hi(in_b)", ".in_hi(in_a)")),
            "if c then val t = a + b; t else val t = a - b, t fi" => {
                Some(("(in_c ? l_1 : l_3)", "(in_c ? l_1 : l_1)"))
            }
            "if c then val int unused = a + 1; b else a fi" => {
                Some(("(in_c ? (t_0[64] ^ t_0[63])", "(in_c ? 1'b0"))
            }
            _ => None,
        };
        if let Some((from, to)) = mutation {
            refuted += 1;
            let wrong = ours.replace(from, to);
            assert_ne!(ours, wrong, "{ours}");
            check_against_gold(&gold, &wrong, "f", false, &dir.0);
        }
    }
    assert_eq!(refuted, 6);
    println!("INT_PROFILE_PASS: {proofs} proofs; {refuted} mutants refuted");
}

/// `as` between every two integer types, against the range of the target.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn conversions_are_proved_for_all_inputs() {
    let dir = TempDir::new("conversions");
    let (mut proofs, mut refuted) = (0, 0);
    let types: Vec<(bool, u32)> = [8, 16, 32, 64]
        .into_iter()
        .flat_map(|bits| [(true, bits), (false, bits)])
        .collect();
    let name = |(signed, bits): (bool, u32)| format!("{}{bits}", if signed { "i" } else { "u" });
    for &from in &types {
        for &to in types.iter().filter(|&&to| to != from) {
            let (top, high) = (from.1 - 1, to.1 - 1);
            let limits = |(signed, bits): (bool, u32)| {
                let max = (1i128 << (bits - u32::from(signed))) - 1;
                (if signed { max + 1 } else { 0 }, max)
            };
            // The lowest value is written as its distance below zero.
            let ((below, max), (from_below, from_max)) = (limits(to), limits(from));
            let fails = from_below > below || from_max > max;
            let port = if fails { ", output out_fault" } else { "" };
            let fault = if fails { "assign" } else { "wire" };
            let sign = if from.0 {
                format!("in_a[{top}]")
            } else {
                "1'b0".into()
            };
            // Wide enough for every value of every type.
            let gold = format!(
                "module gold(input [{top}:0] in_a, output [{high}:0] out_result{port});
                 wire signed [65:0] exact = {{{{{}{{{sign}}}}}, in_a}};
                 {fault} out_fault = exact > 66'sd{max} || exact < -66'sd{below};
                 assign out_result = out_fault ? 0 : exact[{high}:0];
                 endmodule\n",
                66 - from.1,
            );
            let source = format!(
                "fnc f({} a): {1} {{ return a as {1}; }}",
                name(from),
                name(to)
            );
            let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
            let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
            for design in [&ours, &circt] {
                check_against_gold(&gold, design, "f", true, &dir.0);
                proofs += 1;
            }
            // Negative controls.
            let wrong = if !fails {
                // Widen as if the source had the other sign.
                let (signed, unsigned) = (
                    format!("wire signed [{top}:0] t_0"),
                    format!("wire [{top}:0] t_0"),
                );
                match from.0 {
                    true => ours.replace(&signed, &unsigned),
                    false => ours.replace(&unsigned, &signed),
                }
            } else if from.0 && to.0 {
                // Every negative number would fail.
                ours.replace(&format!("{{t_0[{top}]}}"), "{1'b0}")
            } else {
                // The lowest bit that matters is not checked.
                let low = if from.0 {
                    to.1.min(top)
                } else {
                    to.1 - u32::from(to.0)
                };
                if low == top {
                    ours.replace(&format!("= t_0[{top}];"), "= 1'b0;")
                } else {
                    ours.replace(&format!("[{top}:{low}])"), &format!("[{top}:{}])", low + 1))
                }
            };
            assert_ne!(ours, wrong, "{ours}");
            check_against_gold(&gold, &wrong, "f", false, &dir.0);
            refuted += 1;
        }
    }
    assert_eq!((proofs, refuted), (112, 56));
    println!("CONVERSION_PASS: {proofs} proofs; {refuted} mutants refuted");
}

/// The operators again, for every other width and sign.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn sized_integer_operators_are_proved_for_all_inputs() {
    let dir = TempDir::new("sized-integers");
    let (mut proofs, mut refuted) = (0, 0);
    for bits in [8, 16, 32, 64] {
        for sign in ["u", "i"] {
            if (sign, bits) == ("i", 64) {
                continue; // `int`, proved above
            }
            let signed = sign == "i";
            let (top, low) = (bits - 1, bits - 2);
            // Carry and borrow, or overflow by sign rules.
            let defs = format!(
                "wire [{top}:0] add = in_a + in_b, sub = in_a - in_b;
                 wire add_f = {};
                 wire sub_f = {};
                 wire lt = {};",
                if signed {
                    format!("(in_a[{top}] == in_b[{top}]) & (add[{top}] != in_a[{top}])")
                } else {
                    "add < in_a".into()
                },
                if signed {
                    format!("(in_a[{top}] != in_b[{top}]) & (sub[{top}] != in_a[{top}])")
                } else {
                    "in_a < in_b".into()
                },
                if signed {
                    format!("{{~in_a[{top}], in_a[{low}:0]}} < {{~in_b[{top}], in_b[{low}:0]}}")
                } else {
                    "in_a < in_b".into()
                },
            );
            let max = if signed {
                format!("{{1'b0, {{{top}{{1'b1}}}}}}")
            } else {
                format!("{{{bits}{{1'b1}}}}")
            };
            // The product is exact at twice the width, and fits if it is between
            // the type's limits. This trusts Yosys to multiply; `multiply.rs`
            // checks the products themselves.
            let wide = 2 * bits - 1;
            let extend = |x: &str| match signed {
                true => format!("{{{{{bits}{{{x}[{top}]}}}}, {x}}}"),
                false => format!("{{{bits}'d0, {x}}}"),
            };
            let multiply = format!(
                "wire {}[{wide}:0] full = {} * {};
                 wire mul_f = {};",
                if signed { "signed " } else { "" },
                extend("in_a"),
                extend("in_b"),
                if signed {
                    format!(
                        "full > $signed({{1'b0, {max}}}) || full < -$signed({{1'b0, {max}}}) - 1"
                    )
                } else {
                    format!("full > {max}")
                },
            );
            let literal = (1u128 << (bits - signed as u32)) - 1;
            let (is_max, at_max) = (format!("a == {literal}"), format!("in_a == {max}"));
            let ty = format!("{sign}{bits}");
            let cases = [
                (ty.as_str(), "a + b", "add", Some("add_f")),
                (&ty, "a - b", "sub", Some("sub_f")),
                ("bool", "a < b", "lt", None),
                ("bool", "a >= b", "~lt", None),
                ("bool", &is_max, &at_max, None),
                (&ty, "a * b", &format!("full[{top}:0]"), Some("mul_f")),
                // A product in the arm not chosen cannot fault.
                (
                    &ty,
                    "a < b ? a * b + 1 : b",
                    &format!("lt ? full[{top}:0] + 1 : in_b"),
                    Some(&format!("lt & (mul_f | full[{top}:0] == {max})")),
                ),
            ];
            for (returns, expr, value, fault) in cases {
                let multiplies = expr.contains('*');
                if multiplies && bits > MAX_MULTIPLY_BITS {
                    continue;
                }
                let start = std::time::Instant::now();
                let multiply = if multiplies { &multiply } else { "" };
                let source = format!("fnc f({ty} a, {ty} b): {returns} {{ return {expr}; }}");
                let range = if returns == "bool" {
                    String::new()
                } else {
                    format!("[{top}:0] ")
                };
                let (port, body) = match fault {
                    Some(f) => (", output out_fault", format!("assign out_fault = {f};")),
                    None => ("", "wire out_fault = 1'b0;".into()),
                };
                let gold = format!(
                    "module gold(input [{top}:0] in_a, input [{top}:0] in_b,
                                 output {range}out_result{port});
                     {defs}
                     {multiply}
                     {body}
                     assign out_result = out_fault ? 0 : ({value});
                     endmodule\n"
                );
                let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
                let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
                for design in [&ours, &circt] {
                    check_against_gold(&gold, design, "f", true, &dir.0);
                    proofs += 1;
                }
                println!("{ty} {expr}: {:.1}s", start.elapsed().as_secs_f32());
                // Negative controls: the overflow check, and the order, of
                // the other sign, and a fault from the arm not chosen.
                let wrong = match (expr, signed) {
                    ("a + b", true) => ours.replace(
                        &format!("(t_0[{bits}] ^ t_0[{top}])"),
                        &format!("t_0[{bits}]"),
                    ),
                    ("a + b", false) => ours.replace(
                        &format!("t_0[{bits}];"),
                        &format!("t_0[{bits}] ^ t_0[{top}];"),
                    ),
                    ("a * b", true) => ours.replace(&format!("{{t_0[{top}]}}"), "{1'b0}"),
                    ("a * b", false) => ours.replace(
                        &format!("[{wide}:{bits}])"),
                        &format!("[{}:{bits}])", wide - 1),
                    ),
                    ("a < b ? a * b + 1 : b", _) => {
                        ours.replace("out_fault = ((in_a < in_b) ?", "out_fault = (1'b1 ?")
                    }
                    ("a < b", true) => ours.replace("logic signed", "logic"),
                    ("a < b", false) => ours.replace("logic [", "logic signed ["),
                    _ => continue,
                };
                assert_ne!(ours, wrong, "{ours}");
                check_against_gold(&gold, &wrong, "f", false, &dir.0);
                refuted += 1;
            }
        }
    }
    assert_eq!((proofs, refuted), (86, 22));
    println!("SIZED_INTEGER_PASS: {proofs} proofs; {refuted} mutants refuted");
}

/// An actor whose turn fails on the largest value. CAP and CYCLES vary.
const CELL: &str = "
    define class Put implements UnaryRequest<int> as
      val int value_in;
      val bool keep;
    end
    #[mailbox_capacity(CAP), turn_cycles(CYCLES)]
    define serial actor Cell as
      state { let int held: 7; }
      receive(ActorMail<Put> mail): void ::
        mail.respond_with(self.handle_state(critical-write |s| -> {
          val old = s.held;
          if mail.value.keep { return old; }
          s.held = mail.value.value_in;
          val int checked = s.held + 1;
          return old;
        })).or_throw();
      end
    end";
/// What the proposal says that actor does, and a check that a design agrees.
const CELL_GOLD: &str = "
    module gold(input clk, input rst, input in_valid, input [63:0] in_value_in,
                input in_keep, output in_ready, output out_valid, output out_error,
                output [63:0] out_reply, input out_ready, output fault, input restart);
      reg [64:0] log [0:15];
      reg [3:0] accepted, turns;
      // Cycles that the current turn has used.
      reg [3:0] age;
      reg [63:0] held, reply;
      reg waiting, error, stopped;
      wire [3:0] queued = accepted - turns;
      wire [64:0] mail = log[turns];
      wire busy = age != 0 | (queued != 0 & ~stopped & (~waiting | out_ready));
      wire turn = busy & age == CYCLES - 1;
      wire fails = ~mail[64] & mail[63:0] == {1'b0, {63{1'b1}}};
      assign in_ready = ~rst & queued < CAP;
      assign out_valid = ~rst & waiting;
      assign out_error = error;
      assign out_reply = reply;
      assign fault = ~rst & stopped;
      always @(posedge clk) begin
        if (in_valid & in_ready) begin
          log[accepted] <= {in_keep, in_value_in};
          accepted <= accepted + 4'd1;
        end
        if (out_ready) begin waiting <= 0; error <= 0; reply <= 0; end
        if (restart) stopped <= 0;
        age <= turn ? 4'd0 : age + busy;
        if (turn) begin
          turns <= turns + 4'd1;
          waiting <= 1;
          error <= fails;
          reply <= fails ? 64'd0 : held;
          if (fails) stopped <= 1;
          else if (~mail[64]) held <= mail[63:0];
        end
        if (rst) begin
          accepted <= 0; turns <= 0; age <= 0; held <= 7;
          reply <= 0; waiting <= 0; error <= 0; stopped <= 0;
        end
      end
    endmodule
    // Starts with a reset; more resets may follow at any time.
    module check(input clk, input again, input in_valid, input [63:0] in_value_in,
                 input in_keep, input out_ready, input restart);
      reg started = 0;
      always @(posedge clk) started <= 1;
      wire rst = again | ~started;
      wire [67:0] a, b;
      gold g(clk, rst, in_valid, in_value_in, in_keep,
             a[0], a[1], a[2], a[66:3], out_ready, a[67], restart);
      ores_Cell d(.clk(clk), .rst(rst), .in_valid(in_valid), .in_value_in(in_value_in),
                  .in_keep(in_keep), .in_ready(b[0]), .out_valid(b[1]), .out_error(b[2]),
                  .out_reply(b[66:3]), .out_ready(out_ready), .fault(b[67]),
                  .restart(restart));
      always @* if (started) assert(a == b);
    endmodule";

/// [`CELL`] and [`CELL_GOLD`] over `u8`, whose largest value is all ones.
fn cell_over_u8(capacity: usize, cycles: u32) -> (String, String) {
    let mut gold = CELL_GOLD.to_string();
    for (from, to) in [
        ("{1'b0, {63{1'b1}}}", "8'hff"),
        ("[63:0]", "[7:0]"),
        ("[64:0]", "[8:0]"),
        ("mail[64]", "mail[8]"),
        ("64'd0", "8'd0"),
        ("[67:0]", "[11:0]"),
        ("[66:3]", "[10:3]"),
        ("[67]", "[11]"),
    ] {
        assert!(gold.contains(from), "{from}");
        gold = gold.replace(from, to);
    }
    let fill = |text: &str| {
        let text = text.replace("CAP", &capacity.to_string());
        text.replace("CYCLES", &cycles.to_string())
    };
    let source = CELL.replace("int ", "u8 ").replace("<int>", "<u8>");
    (fill(&source), fill(&gold))
}

/// Actors behave as specified on every input sequence of `STEPS` cycles.
///
/// The reference never reuses a mailbox slot: it logs every accepted message
/// and counts accepted messages and turns. The actor's arithmetic is kept
/// simple here, since the proofs above cover the operators.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn clocked_actors_match_the_specified_protocol() {
    const STEPS: usize = 9;
    // What each deliberately wrong design does.
    const MUTANTS: &[(&str, &str, &str)] = &[
        ("commits a failed turn", "if (run && !failed)", "if (run)"),
        ("runs while failed", "&& !faulted &&", "&&"),
        (
            "overwrites a waiting reply",
            "(!reply_full || out_ready)",
            "1'b1",
        ),
        ("accepts when full", "count != 2'd2", "1'b1"),
        ("never recovers", "faulted && !restart", "faulted"),
        ("keeps mail on reset", "count <= 0;", "count <= count;"),
        (
            "resets to the wrong state",
            "state_held <= 64'sh0000000000000007",
            "state_held <= 0",
        ),
        (
            "loses mail sent during a turn",
            "push ? left + 2'd1 : left",
            "run ? left : push ? left + 2'd1 : left",
        ),
        (
            "hides a failure",
            "reply_error <= failed",
            "reply_error <= 0",
        ),
    ];
    let dir = TempDir::new("clocked-actors");
    let check = |gold: &str, design: &str, capacity: usize, expect_equal: bool| {
        let gold = gold
            .replace("CAP", &capacity.to_string())
            .replace("CYCLES", "1");
        let what = format!("capacity {capacity}");
        check_sequences(&gold, design, STEPS, expect_equal, &what, &dir.0);
    };
    let mut proofs = 0;
    for capacity in 1..=3 {
        let source = CELL
            .replace("CAP", &capacity.to_string())
            .replace("CYCLES", "1");
        let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
        let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
        for design in [&ours, &circt] {
            check(CELL_GOLD, design, capacity, true);
            proofs += 1;
        }
        if capacity == 2 {
            for (what, from, to) in MUTANTS {
                let wrong = ours.replace(from, to);
                assert_ne!(ours, wrong, "{what}");
                check(CELL_GOLD, &wrong, capacity, false);
            }
        }
    }
    // The same actor over `u8`, whose largest value is all ones.
    let (source, gold) = cell_over_u8(2, 1);
    let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
    let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
    for design in [&ours, &circt] {
        check(&gold, design, 2, true);
        proofs += 1;
    }
    // An actor that answers without `handle_state`.
    const DIRECT: &str = "
          if mail.value.keep { mail.respond_with(7).or_throw(); }
          else { mail.respond_with(mail.value.value_in + 1).or_throw(); }
        end
      end";
    let mut wrong_answers = 0;
    for cycles in [1, 3] {
        let (source, gold) = cell_over_u8(2, cycles);
        let start = source.find("mail.respond_with(").unwrap();
        let source = source[..start].to_string() + DIRECT;
        let held = "reply <= fails ? 8'd0 : held;";
        assert!(gold.contains(held));
        let answer = "reply <= fails ? 8'd0 : mail[8] ? 8'd7 : mail[7:0] + 8'd1;";
        let gold = gold.replace(held, answer);
        let what = format!("a direct answer in {cycles} cycles");
        let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
        let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
        for design in [&ours, &circt] {
            check_sequences(&gold, design, STEPS, true, &what, &dir.0);
            proofs += 1;
        }
        for (from, to) in [
            ("respond_with(7)", "respond_with(6)"),
            ("if mail.value.keep", "if !mail.value.keep"),
        ] {
            let wrong = source.replace(from, to);
            assert_ne!(source, wrong, "{from}");
            let wrong = compile_int(&wrong, Emit::SystemVerilog).unwrap();
            check_sequences(&gold, &wrong, STEPS, false, &what, &dir.0);
            wrong_answers += 1;
        }
    }
    println!(
        "CLOCKED_ACTOR_PASS: {proofs} proofs of {STEPS} cycles; {} mutants refuted",
        MUTANTS.len() + wrong_answers
    );
}

/// Turns of several cycles follow section 9 of the proposal: they last exactly
/// as long as declared, and change nothing that can be seen before they end.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn turns_take_the_declared_cycles() {
    const STEPS: usize = 14;
    // What each deliberately wrong design does, with a mailbox of 2 and 3 cycles.
    const MUTANTS: &[(&str, &str, &str)] = &[
        (
            "ends a cycle early",
            "run = step == 2'd2",
            "run = step == 2'd1",
        ),
        (
            "ends a failed turn early",
            "run = step == 2'd2",
            "run = step == 2'd2 || (step == 2'd1 && failed)",
        ),
        (
            "waits for a free slot only at the end",
            "wire busy = count != 2'd0 && !faulted && (!reply_full || out_ready);",
            "wire busy = count != 2'd0 && !faulted && (step != 2'd2 || !reply_full || out_ready);",
        ),
        (
            "overwrites a waiting reply",
            "(!reply_full || out_ready)",
            "1'b1",
        ),
        (
            "starts while failed",
            "&& !faulted && (!reply_full",
            "&& (!reply_full",
        ),
        (
            "keeps a turn on reset",
            "step <= 0;\n            mail",
            "mail",
        ),
        (
            "begins again on restart",
            "if (run) step",
            "if (run || restart) step",
        ),
        (
            "frees the mailbox when a turn begins",
            "assign in_ready = !rst && count != 2'd2",
            "assign in_ready = !rst && (count != 2'd2 || step != 2'd0)",
        ),
        (
            "shows a failure early",
            "assign fault = !rst && faulted",
            "assign fault = !rst && (faulted || (step == 2'd2 && failed))",
        ),
        (
            "commits a cycle early",
            "if (run && !failed)",
            "if (step == 2'd1 && !failed)",
        ),
        ("commits a failed turn", "if (run && !failed)", "if (run)"),
    ];
    let dir = TempDir::new("turn-cycles");
    let mut proofs = 0;
    for (capacity, cycles) in [(1, 2), (2, 3), (1, 4)] {
        let (source, gold) = cell_over_u8(capacity, cycles);
        let what = format!("capacity {capacity}, {cycles} cycles");
        let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
        let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
        for design in [&ours, &circt] {
            check_sequences(&gold, design, STEPS, true, &what, &dir.0);
            proofs += 1;
        }
        if cycles == 3 {
            for (what, from, to) in MUTANTS {
                let wrong = ours.replacen(from, to, 1);
                assert_ne!(ours, wrong, "{what}");
                check_sequences(&gold, &wrong, STEPS, false, what, &dir.0);
            }
        }
    }
    println!(
        "TURN_CYCLES_PASS: {proofs} proofs of {STEPS} cycles; {} mutants refuted",
        MUTANTS.len()
    );
}

/// The divided logic of a turn gives what the same logic in one cycle gives, for
/// every message and state, whatever its registers hold when it begins.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn divided_turns_equal_undivided_ones() {
    const SOURCE: &str = "
        define class In implements OneWayMessage as val i8 a; val u8 b; val bool c; end
        define class Out implements OneWayMessage as val i8 x; val bool y; end
        fnc pick(i8 x, i8 y): i8 { if x < y { return x - 1; } return y * 3; }
        #[mailbox_capacity(1), turn_cycles(CYCLES)]
        define serial actor Mix receives In emits Out as
          state { let i8 low: 0; let u8 sum: 1; }
          receive(ActorMail<In> mail): void ::
            val r = self.handle_state(critical-write |s| -> {
              s.sum = s.sum * mail.value.b + 1;
              // Nothing uses these, and they take longer than the rest.
              val z0 = s.sum < mail.value.b;
              val z1 = (if z0 then s.sum else mail.value.b fi) < s.sum;
              val z2 = (if z1 then s.sum else mail.value.b fi) < s.sum;
              val z3 = (if z2 then s.sum else mail.value.b fi) < s.sum;
              val z4 = (if z3 then s.sum else mail.value.b fi) < s.sum;
              val z5 = (if z4 then s.sum else mail.value.b fi) < s.sum;
              if mail.value.c or s.sum >= 9 {
                s.low = pick(s.low, y: mail.value.a);
                return -s.low;
              }
              return s.low + mail.value.a;
            });
            if !mail.value.c and r != 0 { emit(Out(r - 1, y: r > mail.value.a)); }
          end
        end";
    // The inputs are stored on the first edge and then stay the same.
    const CHECK: &str = "
        module check(input clk, input [33:0] any);
          reg [3:0] cycle = 0;
          reg [33:0] x;
          always @(posedge clk) begin
            if (cycle == 0) x <= any;
            if (cycle != 15) cycle <= cycle + 4'd1;
          end
          wire [27:0] a, b;
          gold_Mix_turn g(.in_mail_a(x[7:0]), .in_mail_b(x[15:8]), .in_mail_c(x[16]),
            .in_state_low(x[24:17]), .in_state_sum(x[32:25]), .out_emit(a[0]), .out_mail_x(a[8:1]),
            .out_mail_y(a[9]), .out_state_low(a[17:10]), .out_state_sum(a[25:18]), .out_fault(a[26]));
          ores_Mix_turn d(.clk(clk),
            .in_mail_a(x[7:0]), .in_mail_b(x[15:8]), .in_mail_c(x[16]),
            .in_state_low(x[24:17]), .in_state_sum(x[32:25]), .out_emit(b[0]), .out_mail_x(b[8:1]),
            .out_mail_y(b[9]), .out_state_low(b[17:10]), .out_state_sum(b[25:18]), .out_fault(b[26]));
          // The new state means nothing if the turn fails.
          always @* if (cycle == READY)
            assert(a[26] == b[26] && a[9:0] == b[9:0] && (a[26] || a[25:10] == b[25:10]));
        endmodule
        ";
    let dir = TempDir::new("divided-turns");
    // Products limit how finely a turn can be divided, so sums replace them for
    // more steps.
    let sums = SOURCE
        .replace("s.sum * mail.value.b", "s.sum + mail.value.b")
        .replace("y * 3", "y + 3");
    assert!(!sums.contains('*'));
    let mut proofs = 0;
    for (source, cycles, last) in [(SOURCE, 2, 2), (SOURCE, 3, 3), (&sums, 4, 4), (&sums, 8, 6)] {
        let compile = |cycles: u32, emit| {
            compile_int(&source.replace("CYCLES", &cycles.to_string()), emit).unwrap()
        };
        let gold = compile(1, Emit::SystemVerilog).replace("ores_", "gold_");
        let ours = compile(cycles, Emit::SystemVerilog);
        let circt = export_verilog(&compile(cycles, Emit::Mlir), &dir.0);
        let steps = ours.matches("// From cycle ").count();
        assert_eq!(steps, last, "steps in {cycles} cycles");
        let check = |ready: usize| CHECK.replace("READY", &ready.to_string()) + &gold;
        for design in [&ours, &circt] {
            let what = format!("divided over {cycles} cycles");
            let ready = cycles as usize;
            check_sequences(&check(ready), design, ready + 1, true, &what, &dir.0);
            proofs += 1;
        }
        // Every step is needed.
        check_sequences(&check(last - 1), &ours, last, false, "too early", &dir.0);
    }
    println!("DIVIDED_TURN_PASS: {proofs} proofs");
}

/// A pipeline puts out what its stages would if run one message at a time.
///
/// The reference handles each message at the moment it is accepted, so it has
/// no mailboxes, slots or timing. It checks that outputs are never lost,
/// repeated, reordered or changed while waiting, that every failed turn raises
/// `fault` once, and that the pipeline empties once input stops.
#[test]
#[ignore = "needs circt-opt and yosys"]
fn pipelines_deliver_every_message_in_order() {
    // One-bit data keeps the proof small: order and loss do not depend on the
    // width, and other proofs cover arithmetic. `bad` makes an addition overflow,
    // in the second stage only after it has changed its state.
    const SOURCE: &str = "
        define class Item implements OneWayMessage as
          val bool a; val bool bad_0; val bool bad_1; val bool keep;
        end
        define class Pair implements OneWayMessage as val bool a; val bool bad; val bool keep; end
        define class Out implements OneWayMessage as val bool old; val bool a; end
        fnc check(bool bad): u8 { return (if bad then 255 else 0 fi) + 1; }
        #[mailbox_capacity(CAP), turn_cycles(ONE)]
        define serial actor First receives Item emits Pair as
          receive(ActorMail<Item> mail): void ::
            val checked = check(mail.value.bad_0);
            emit(Pair(!mail.value.a, keep: mail.value.keep, bad: mail.value.bad_1));
          end
        end
        #[mailbox_capacity(CAP), turn_cycles(TWO)]
        define serial actor Second receives Pair emits Out as
          state { let bool last: true }
          receive(ActorMail<Pair> mail): void ::
            val old = self.handle_state(critical-write |s| -> {
              val old = s.last;
              s.last = mail.value.a;
              return old;
            });
            val checked = check(mail.value.bad);
            if mail.value.keep { emit(Out(old, mail.value.a)); }
          end
        end
        const both = Actor.pipe(First(), Second());";
    const CHECK: &str = "
        // Starts with a reset; more resets may follow at any time.
        module check(input clk, input again, input in_valid, input in_a, input in_bad_0,
                     input in_bad_1, input in_keep,
                     input out_ready, input restart_0, input restart_1);
          reg started = 0;
          always @(posedge clk) started <= 1;
          wire rst = again | ~started;
          wire in_ready, out_valid, fault_0, fault_1;
          wire [1:0] out_x;
          ores_both d(.clk(clk), .rst(rst), .in_valid(in_valid), .in_a(in_a), .in_bad_0(in_bad_0),
                      .in_bad_1(in_bad_1), .in_keep(in_keep), .in_ready(in_ready),
                      .out_valid(out_valid), .out_old(out_x[1]), .out_a(out_x[0]),
                      .out_ready(out_ready), .fault_0(fault_0), .restart_0(restart_0),
                      .fault_1(fault_1), .restart_1(restart_1));
          // Expected messages. At most 6 are inside the pipeline at once.
          reg [1:0] log [0:7];
          reg [2:0] expected, taken;
          reg last;
          // Failures that must happen, and those seen.
          reg [2:0] must_0, must_1, seen_0, seen_1;
          reg was_0, was_1;
          // One message through both stages.
          wire accept = in_valid & in_ready;
          wire [2:0] now_0 = seen_0 + (fault_0 & ~was_0);
          wire [2:0] now_1 = seen_1 + (fault_1 & ~was_1);
          // Cycles in a row with nothing in the way.
          reg [4:0] idle;
          reg waiting;
          reg [1:0] waiting_x;
          always @(posedge clk) begin
            was_0 <= fault_0; was_1 <= fault_1; seen_0 <= now_0; seen_1 <= now_1;
            waiting <= out_valid & ~out_ready; waiting_x <= out_x;
            if (in_valid | ~out_ready | ~restart_0 | ~restart_1) idle <= 0;
            else if (idle != DRAIN) idle <= idle + 5'd1;
            if (out_valid & out_ready) taken <= taken + 3'd1;
            if (accept) begin
              if (in_bad_0) must_0 <= must_0 + 3'd1;
              else if (in_bad_1) must_1 <= must_1 + 3'd1;
              else begin
                last <= ~in_a;
                if (in_keep) begin
                  log[expected] <= {last, ~in_a};
                  expected <= expected + 3'd1;
                end
              end
            end
            if (rst) begin
              expected <= 0; taken <= 0; last <= 1; idle <= 0; waiting <= 0; waiting_x <= 0;
              must_0 <= 0; must_1 <= 0; seen_0 <= 0; seen_1 <= 0; was_0 <= 0; was_1 <= 0;
            end
          end
          always @* if (started) begin
            if (rst) assert(~in_ready & ~out_valid & ~fault_0 & ~fault_1);
            else begin
              if (out_valid) assert(taken != expected && out_x == log[taken]);
              else assert(out_x == 0);
              if (waiting) assert(out_valid && out_x == waiting_x);
              if (idle == DRAIN)
                assert(taken == expected && now_0 == must_0 && now_1 == must_1 && ~fault_0 && ~fault_1);
            end
          end
        endmodule";
    // (capacity, cycles of each stage's turn, cycles to check). Capacity 1 leaves
    // room to fail twice and then drain. Capacity 2 fills every mailbox and slot,
    // but longer runs take too long to prove.
    const SIZES: [(usize, [usize; 2], usize); 4] = [
        (1, [1, 1], 16),
        (2, [1, 1], 14),
        (1, [1, 2], 18),
        (1, [2, 1], 18),
    ];
    // What each deliberately wrong design does, and the capacity that shows it.
    const MUTANTS: &[(usize, &str, &str, &str)] = &[
        (
            1,
            "emits from a failed turn",
            "assign out_emit = out_fault ? 1'b0 : ",
            "assign out_emit = ",
        ),
        (
            1,
            "commits a failed turn",
            "if (run && !failed)",
            "if (run)",
        ),
        (1, "runs while failed", "&& !faulted &&", "&&"),
        (
            1,
            "overwrites a waiting message",
            "(!pending || out_ready)",
            "1'b1",
        ),
        (
            1,
            "ignores a full receiver",
            ".out_ready(link_1_ready)",
            ".out_ready(1'b1)",
        ),
        (
            1,
            "repeats a message",
            "end else if (out_ready) begin",
            "end else if (1'b0) begin",
        ),
        (
            2,
            "loses its place in the queue",
            "else if (run) mail_0_a <= mail_1_a;",
            "",
        ),
        (2, "accepts when full", "count != 2'd2", "1'b1"),
        (
            1,
            "connects the wrong field",
            ".in_keep(link_1_keep)",
            ".in_keep(1'b1)",
        ),
        (
            1,
            "never restarts a stage",
            ".restart(restart_1)",
            ".restart(1'b0)",
        ),
    ];
    // The same for a longer turn in the second stage, with capacity 1.
    const LONGER: &[(&str, &str, &str)] = &[
        (
            "begins a turn without a message",
            "wire busy = count != 2'd0 && ",
            "wire busy = ",
        ),
        (
            "overwrites a waiting message",
            "(!pending || out_ready)",
            "1'b1",
        ),
        (
            "never ends a longer turn",
            "else if (busy) step <= step + 1'd1;",
            "",
        ),
    ];
    let mut refuted = 0;
    let dir = TempDir::new("pipelines");
    let mut proofs = 0;
    for (capacity, cycles, steps) in SIZES {
        // The limit in the proposal, with the longer of the two turns.
        let longest = cycles[0].max(cycles[1]);
        let drain = (2 * capacity + 1) * longest + 2 * capacity + 2;
        let source = SOURCE.replace("CAP", &capacity.to_string());
        let source = source.replace("ONE", &cycles[0].to_string());
        let source = source.replace("TWO", &cycles[1].to_string());
        let check = CHECK.replace("DRAIN", &format!("5'd{drain}"));
        let ours = compile_int(&source, Emit::SystemVerilog).unwrap();
        let circt = export_verilog(&compile_int(&source, Emit::Mlir).unwrap(), &dir.0);
        for design in [&ours, &circt] {
            let what = format!("capacity {capacity}, cycles {cycles:?}");
            check_sequences(&check, design, steps, true, &what, &dir.0);
            proofs += 1;
        }
        let mutants: Vec<_> = match cycles {
            [1, 1] => {
                let fitting = MUTANTS.iter().filter(|m| m.0 == capacity);
                fitting.map(|m| (m.1, m.2, m.3)).collect()
            }
            [1, 2] => LONGER.to_vec(),
            _ => vec![],
        };
        for (what, from, to) in mutants {
            let wrong = ours.replace(from, to);
            assert_ne!(ours, wrong, "{what}");
            check_sequences(&check, &wrong, steps, false, what, &dir.0);
            refuted += 1;
        }
    }
    println!("ACTOR_PIPELINE_PASS: {proofs} proofs of 14 to 18 cycles; {refuted} mutants refuted");
}
