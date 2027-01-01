//! CIRCT hw/comb back end tests.
//!
//! CIRCT is not required to run these. Besides golden output, every admitted
//! corpus case is lowered to MLIR and executed by a small interpreter for the
//! emitted subset (`hw.constant`, `comb.*`, `hw.output`),
//! then compared with the typed IR's reference semantics on boundary and
//! pseudo-random vectors. Acceptance by a pinned CIRCT is checked separately.

use atto_hdl::{backend::mlir, compile, hir::EvalError, parse, Emit};
use serde_json::Value;
use std::collections::HashMap;

#[test]
fn add8_golden() {
    let out = compile(
        "pub fnc add8(u8 a, u8 b): u8 {\n    return a + b;\n}\n",
        Emit::Mlir,
    )
    .unwrap();
    assert_eq!(
        out,
        "// Generated from EXPERIMENTAL AttoLang hardware subset (CIRCT hw/comb dialects)\n\
         // Checked unsigned arithmetic: on overflow out_fault is 1 and out_result is 0\n\
         hw.module @ores_add8(in %in_a : i8, in %in_b : i8, out out_result : i8, out out_fault : i1) {\n\
         \x20 %0 = hw.constant false\n\
         \x20 %1 = comb.concat %0, %in_a : i1, i8\n\
         \x20 %2 = comb.concat %0, %in_b : i1, i8\n\
         \x20 %3 = comb.add %1, %2 : i9\n\
         \x20 %4 = comb.extract %3 from 0 : (i9) -> i8\n\
         \x20 %5 = comb.extract %3 from 8 : (i9) -> i1\n\
         \x20 %6 = hw.constant 0 : i8\n\
         \x20 %7 = comb.mux %5, %6, %4 : i8\n\
         \x20 hw.output %7, %5 : i8, i1\n\
         }\n"
    );
}

#[test]
fn operators_constants_and_precedence() {
    let out = compile(
        "fnc f(u4 a, u4 b): u4 { return wrapping_sub(a, 9) | b ^^ a & 15; }",
        Emit::Mlir,
    )
    .unwrap();
    // `|` binds loosest, then `^^`, then `&`, then `+ -`.
    let body: Vec<&str> = out.lines().skip(3).collect();
    assert_eq!(
        body,
        [
            "  %0 = hw.constant -7 : i4",
            "  %1 = comb.sub %in_a, %0 : i4",
            "  %2 = hw.constant -1 : i4",
            "  %3 = comb.and %in_a, %2 : i4",
            "  %4 = comb.xor %in_b, %3 : i4",
            "  %5 = comb.or %1, %4 : i4",
            "  hw.output %5 : i4",
            "}",
        ]
    );
    let one_bit = compile("fnc k(): u1 { return 1; }", Emit::Mlir).unwrap();
    assert!(one_bit.contains("%0 = hw.constant true\n  hw.output %0 : i1"));
}

#[test]
fn header_spellings_lower_identically() {
    let forms = [
        "fnc f(u16 x, u16 y): u16 { return x ^^ y; }",
        "fnc f(u16 x, u16 y) -> u16 { return Integer.bit_xor(x, y); }",
        "fnc f(u16 x, u16 y): infer { ^ x ^^ y; }",
        "u16 <- f(u16 x, u16 y) { return x ^^ y; }",
        "u16 \u{2022} f(u16 x, u16 y) begin return x ^^ y; end.",
    ];
    let first = compile(forms[0], Emit::Mlir).unwrap();
    for form in &forms[1..] {
        assert_eq!(compile(form, Emit::Mlir).unwrap(), first, "{}", form);
    }
}

#[test]
fn rejected_source_emits_nothing() {
    let err = compile("fnc f(u8 a): u8 { return a % 2; }", Emit::Mlir).unwrap_err();
    assert_eq!(err.code, "HDL_REMOVED_OPERATOR");
    assert_eq!(err.to_string(), "HDL_REMOVED_OPERATOR at offset 27: use an explicit typed remainder/modulus operation; no RTL lowering");
}

/// Interpret emitted MLIR for the given input values (in port order) and
/// return the outputs. Values are `u128` because a checked u64 needs 65 bits.
fn interpret(text: &str, inputs: &[u64]) -> Vec<u128> {
    let mut values: HashMap<String, (u128, u32)> = HashMap::new();
    let mut ports = 0;
    let mask = |w: u32| (1u128 << w) - 1;
    let width_of = |ty: &str| -> u32 {
        ty.trim()
            .strip_prefix('i')
            .expect("iN type")
            .parse()
            .unwrap()
    };
    for line in text.lines().map(str::trim) {
        if line.starts_with("//") || line == "}" {
            continue;
        }
        if let Some(sig) = line.strip_prefix("hw.module @") {
            let inner = &sig[sig.find('(').unwrap() + 1..sig.rfind(')').unwrap()];
            for port in inner.split(", ") {
                if let Some(p) = port.strip_prefix("in ") {
                    let (name, ty) = p.split_once(" : ").unwrap();
                    let w = width_of(ty);
                    let value = u128::from(inputs[ports]);
                    assert!(value <= mask(w));
                    values.insert(name.to_string(), (value, w));
                    ports += 1;
                }
            }
            assert_eq!(ports, inputs.len());
            continue;
        }
        if let Some(out) = line.strip_prefix("hw.output ") {
            let (names, types) = out.split_once(" : ").unwrap();
            let types: Vec<&str> = types.split(", ").collect();
            let names: Vec<&str> = names.split(", ").collect();
            assert_eq!(names.len(), types.len(), "output count");
            return names
                .iter()
                .zip(types)
                .map(|(name, ty)| {
                    let (v, w) = values[*name];
                    assert_eq!(w, width_of(ty), "output type");
                    v
                })
                .collect();
        }
        let (dest, rhs) = line.split_once(" = ").expect("assignment");
        assert!(!values.contains_key(dest), "SSA value {} redefined", dest);
        let result = if let Some(c) = rhs.strip_prefix("hw.constant ") {
            match c {
                "true" => (1, 1),
                "false" => (0, 1),
                _ => {
                    let (v, ty) = c.split_once(" : ").unwrap();
                    let w = width_of(ty);
                    let v: i128 = v.parse().unwrap();
                    assert!(
                        w > 1 && v >= -(1i128 << (w - 1)) && v < (1i128 << (w - 1)),
                        "canonical signed constant"
                    );
                    ((v as u128) & mask(w), w)
                }
            }
        } else {
            let rest = rhs.strip_prefix("comb.").expect("comb op");
            let (op, rest) = rest.split_once(' ').unwrap();
            let (operands, ty) = rest.split_once(" : ").unwrap();
            let get = |n: &str, w: u32| {
                let (v, vw) = *values
                    .get(n)
                    .unwrap_or_else(|| panic!("{} used before definition", n));
                assert_eq!(vw, w, "operand width of {}", line);
                v
            };
            if op == "extract" {
                let (source, low) = operands.split_once(" from ").unwrap();
                let (from, to) = ty.split_once(" -> ").unwrap();
                let from = width_of(from.trim_matches(['(', ')']));
                let (low, w): (u32, u32) = (low.parse().unwrap(), width_of(to));
                assert!(low + w <= from, "extract range");
                ((get(source, from) >> low) & mask(w), w)
            } else if op == "concat" {
                let (a, b) = operands.split_once(", ").unwrap();
                let (wa, wb) = ty.split_once(", ").unwrap();
                let (wa, wb) = (width_of(wa), width_of(wb));
                ((get(a, wa) << wb) | get(b, wb), wa + wb)
            } else if op == "mux" {
                let w = width_of(ty);
                let names: Vec<&str> = operands.split(", ").collect();
                let (yes, no) = (get(names[1], w), get(names[2], w));
                (if get(names[0], 1) == 1 { yes } else { no }, w)
            } else {
                let w = width_of(ty);
                let (a, b) = operands
                    .strip_prefix("eq ")
                    .unwrap_or(operands)
                    .split_once(", ")
                    .unwrap();
                let (a, b) = (get(a, w), get(b, w));
                match op {
                    "add" => ((a + b) & mask(w), w),
                    "sub" => (a.wrapping_sub(b) & mask(w), w),
                    "and" => (a & b, w),
                    "or" => (a | b, w),
                    "xor" => (a ^ b, w),
                    "icmp" => (u128::from(a == b), 1),
                    other => panic!("unexpected op {}", other),
                }
            }
        };
        values.insert(dest.to_string(), result);
    }
    panic!("no hw.output");
}

#[test]
fn mlir_semantics_match_ir_on_corpus() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/js-corpus.jsonl");
    let text = std::fs::read_to_string(path).unwrap();
    let (mut checked, mut faults) = (0, 0);
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for line in text.lines().skip(1) {
        let case: Value = serde_json::from_str(line).unwrap();
        if case["ok"] != true || case["profile"] != "scalar" {
            continue;
        }
        let module = parse(case["source"].as_str().unwrap()).unwrap();
        let ir = mlir::emit(&module);
        let masks: Vec<u64> = module
            .inputs()
            .iter()
            .map(|p| {
                if p.width >= 64 {
                    u64::MAX
                } else {
                    (1u64 << p.width) - 1
                }
            })
            .collect();
        let mut vectors: Vec<Vec<u64>> = vec![
            masks.iter().map(|_| 0).collect(),
            masks.clone(),
            masks.iter().map(|m| m >> 1).collect(),
            masks.iter().map(|m| ((m >> 1) + 1) & m).collect(),
        ];
        for _ in 0..8 {
            vectors.push(
                masks
                    .iter()
                    .map(|m| {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        seed & m
                    })
                    .collect(),
            );
        }
        for v in &vectors {
            let expected = match module.evaluate(v) {
                Ok(value) if module.body().may_fault() => vec![u128::from(value), 0],
                Ok(value) => vec![u128::from(value)],
                Err(EvalError::Fault) => {
                    faults += 1;
                    vec![0, 1]
                }
                Err(EvalError::BadInput) => panic!("bad vector {:?}", v),
            };
            assert_eq!(interpret(&ir, v), expected, "inputs {:?}\n{}", v, ir);
        }
        checked += 1;
    }
    assert!(checked > 1000, "only {} admitted cases checked", checked);
    assert!(faults > 100, "only {} overflowing vectors", faults);
}
