//! The `int` profile: signed 64-bit `int`, `bool`, and several functions per
//! file. Proofs over all inputs, against real tools, are in `circt.rs`.

use atto_hdl::int_hir::{EvalError, IntTy, Value, MAX_MULTIPLY_BITS};
use atto_hdl::{compile, compile_int, parse_int, Emit};

const CORE_TYPES: &str = include_str!("../../../core/types.atto");
const EDGES: [i128; 9] = [
    i64::MIN as i128,
    i64::MIN as i128 + 1,
    -4294967296,
    -1,
    0,
    1,
    4294967296,
    i64::MAX as i128 - 1,
    i64::MAX as i128,
];

fn code(source: &str) -> &'static str {
    let error = parse_int(source).expect_err(source);
    for emit in [Emit::SystemVerilog, Emit::Mlir] {
        assert!(compile_int(source, emit).is_err());
    }
    error.code
}

fn eval(source: &str, args: &[Value]) -> Result<Value, EvalError> {
    parse_int(source)
        .expect(source)
        .evaluate("f", args)
        .unwrap()
}

#[test]
fn core_types_matches_exact_integer_ranges() {
    let library = parse_int(CORE_TYPES).unwrap();
    assert_eq!(library.functions().len(), 13);
    let call = |name: &str, args: &[Value]| library.evaluate(name, args).unwrap();
    for (name, value) in [
        ("int_value_bits", 64),
        ("bool_value_bits", 1),
        ("byte_value_bits", 8),
        ("int_min_value", i64::MIN),
        ("int_max_value", i64::MAX),
    ] {
        assert_eq!(call(name, &[]), Ok(Value::int(value)), "{name}");
    }
    let two = |bits: u32| 1i128 << bits;
    for (name, low, high) in [
        ("fits_i8", -two(7), two(7) - 1),
        ("fits_i16", -two(15), two(15) - 1),
        ("fits_i32", -two(31), two(31) - 1),
        ("fits_i64", -two(63), two(63) - 1),
        ("fits_u8", 0, two(8) - 1),
        ("fits_u16", 0, two(16) - 1),
        ("fits_u32", 0, two(32) - 1),
        ("fits_u64", 0, two(64) - 1),
    ] {
        let near = [low - 1, low, low + 1, high - 1, high, high + 1];
        for v in near.into_iter().chain(EDGES) {
            let Ok(input) = i64::try_from(v) else {
                continue;
            };
            let expected = Value::Bool(low <= v && v <= high);
            assert_eq!(
                call(name, &[Value::int(input)]),
                Ok(expected),
                "{name}({v})"
            );
        }
    }
}

#[test]
fn arithmetic_faults_exactly_when_the_result_leaves_i64() {
    for (op, exact) in [
        ("+", (|a, b| a + b) as fn(i128, i128) -> i128),
        ("-", |a, b| a - b),
    ] {
        let source = format!("fnc f(int a, int b): int {{ return a {op} b; }}");
        for a in EDGES {
            for b in EDGES {
                let args = [Value::int(a as i64), Value::int(b as i64)];
                let expected = i64::try_from(exact(a, b))
                    .map(Value::int)
                    .map_err(|_| EvalError::Fault);
                assert_eq!(eval(&source, &args), expected, "{a} {op} {b}");
            }
        }
    }
    let negate = "fnc f(int a): int { return -a; }";
    assert_eq!(eval(negate, &[Value::int(7)]), Ok(Value::int(-7)));
    let min = [Value::int(i64::MIN)];
    assert_eq!(eval(negate, &min), Err(EvalError::Fault));
}

const SIZED: [(&str, IntTy); 8] = [
    ("i8", IntTy::signed(8)),
    ("i16", IntTy::signed(16)),
    ("i32", IntTy::signed(32)),
    ("int", IntTy::INT),
    ("u8", IntTy::unsigned(8)),
    ("u16", IntTy::unsigned(16)),
    ("u32", IntTy::unsigned(32)),
    ("u64", IntTy::unsigned(64)),
];

/// Every pair of values for the 8-bit types, and the edges of the others.
#[test]
fn sized_arithmetic_faults_exactly_when_the_result_leaves_the_type() {
    for (name, ty) in SIZED {
        let (low, high) = (ty.min(), ty.max());
        let values: Vec<i128> = if ty.bits == 8 {
            (low..=high).collect()
        } else {
            let middle = (low + high) / 2;
            let near = |v: i128| v - 1..=v + 1;
            let all = near(low)
                .chain(near(0))
                .chain(near(middle))
                .chain(near(high));
            all.filter(|v| (low..=high).contains(v)).collect()
        };
        for (op, exact) in [
            ("+", (|a, b| a + b) as fn(i128, i128) -> i128),
            ("-", |a, b| a - b),
            ("*", |a, b| a * b),
        ] {
            let source = format!("fnc f({name} a, {name} b): {name} {{ return a {op} b; }}");
            if op == "*" && ty.bits > MAX_MULTIPLY_BITS {
                assert_eq!(code(&source), "HDL_MULTIPLY_WIDTH", "{name}");
                continue;
            }
            let library = parse_int(&source).unwrap();
            for &a in &values {
                for &b in &values {
                    let args = [Value::Int(ty, a), Value::Int(ty, b)];
                    let result = exact(a, b);
                    let expected = if (low..=high).contains(&result) {
                        Ok(Value::Int(ty, result))
                    } else {
                        Err(EvalError::Fault)
                    };
                    let got = library.evaluate("f", &args).unwrap();
                    assert_eq!(got, expected, "{name}: {a} {op} {b}");
                }
            }
        }
        let library = parse_int(&format!("fnc f({name} a): bool {{ return a > 0; }}")).unwrap();
        for outside in [low - 1, high + 1] {
            let got = library.evaluate("f", &[Value::Int(ty, outside)]);
            assert!(
                matches!(got, Some(Err(EvalError::BadInput))),
                "{name} cannot hold {outside}"
            );
        }
    }
}

#[test]
fn every_spelling_of_a_type_gives_the_same_hardware() {
    for (name, aliases) in [
        ("bool", &["boolean"][..]),
        ("i8", &["int8"]),
        ("i16", &["int16"]),
        ("i32", &["int32"]),
        ("i64", &["int64", "int"]),
        ("u8", &["uint8"]),
        ("u16", &["uint16"]),
        ("u32", &["uint32"]),
        ("u64", &["uint64", "uint"]),
    ] {
        for emit in [Emit::SystemVerilog, Emit::Mlir] {
            let output = |ty: &str| {
                let next = if name == "bool" { "!x" } else { "x + 1" };
                let source =
                    format!("fnc f({ty} a, b: {ty}): {ty} {{ val {ty} x = a; return {next}; }}");
                compile_int(&source, emit).unwrap_or_else(|e| panic!("{source}: {e}"))
            };
            for alias in aliases {
                assert_eq!(output(alias), output(name), "{alias}");
            }
        }
    }
    // Both spellings are one type, so they mix.
    parse_int("fnc f(uint a, u64 b): uint64 { return a + b; }").unwrap();
}

#[test]
fn a_literal_takes_the_type_its_context_needs() {
    let u8 = |v| Value::Int(IntTy::unsigned(8), v);
    for (body, expected) in [
        ("return 200;", 200),
        ("return 255 - 1 + 1;", 255),
        ("return a + 1;", 11),
        ("return 1 + a;", 11),
        ("return 200 - (100 + a);", 90),
        ("return a * 25;", 250),
        ("return 25 * a;", 250),
        ("return 5 * 5 * a;", 250),
        ("return a * (a > 9 ? 2 : 3);", 20),
        ("return (a > 9 ? 2 : 3) * 4;", 8),
        ("val u8 x = 200; return x + a;", 210),
        ("val x: u8 = 200; return x + a;", 210),
        ("const u8 x = 200; return x + a;", 210),
        ("return twice(100);", 200),
        ("return twice(x: 100);", 200),
        ("return a > 9 ? 200 : a;", 200),
        ("return a > 9 ? a : 200;", 10),
        ("return if a > 99 then 1 elif 9 < a then 2 else 3 fi;", 2),
        ("return 1 + if a == 10 then 4 else 5 fi;", 5),
        ("return a + if a == 10 then 4 else 5 fi;", 14),
        ("return (if a == 10 then val b = 1; 4 else 5 fi) + a;", 14),
        ("if a > 9 { return 1; } return 2;", 1),
        ("if 1 < 2 { return 1; } return 2;", 1),
    ] {
        let source =
            format!("fnc twice(u8 x): u8 {{ return x + x; }} fnc f(u8 a): u8 {{ {body} }}");
        assert_eq!(eval(&source, &[u8(10)]), Ok(u8(expected)), "{body}");
    }
    for (name, ty) in SIZED {
        for (v, fits) in [
            (ty.min() - 1, false),
            (ty.min(), true),
            (ty.max(), true),
            (ty.max() + 1, false),
        ] {
            let source = format!("fnc f(): {name} {{ return {v}; }}");
            if fits {
                assert_eq!(eval(&source, &[]), Ok(Value::Int(ty, v)), "{source}");
            } else {
                assert_eq!(code(&source), "HDL_LITERAL_RANGE", "{source}");
            }
        }
    }
}

#[test]
fn integer_types_do_not_mix() {
    for (expected, body) in [
        ("HDL_MISMATCH", "return a + b;"),
        ("HDL_MISMATCH", "return c ? a : b;"),
        ("HDL_MISMATCH", "return a < b ? a : a;"),
        ("HDL_MISMATCH", "return a == b ? a : a;"),
        ("HDL_MISMATCH", "return id(a);"),
        ("HDL_MISMATCH", "val u16 x = a; return a;"),
        // Without a declared type, a variable set to a literal is an `int`.
        ("HDL_MISMATCH", "val x = 1; return a + x;"),
        ("HDL_MISMATCH", "const x = 1; return a + x;"),
        ("HDL_MISMATCH", "return a + true;"),
        ("HDL_MISMATCH", "return 1 + c;"),
        ("HDL_MISMATCH", "return c == 1 ? a : a;"),
        ("HDL_RETURN_TYPE", "return b;"),
        ("HDL_RETURN_TYPE", "return 1 < 2;"),
        ("HDL_LITERAL_RANGE", "return a + 256;"),
        ("HDL_LITERAL_RANGE", "return a > 256 ? a : a;"),
        ("HDL_LITERAL_RANGE", "return -1;"),
        ("HDL_LITERAL_RANGE", "return c ? a : 256;"),
        ("HDL_LITERAL_RANGE", "return 300 - 100;"),
        ("HDL_LITERAL_RANGE", "val u8 x = 256; return a;"),
        (
            "HDL_LITERAL_RANGE",
            "val x = 9223372036854775808; return a;",
        ),
        ("HDL_LITERAL_RANGE", "return 18446744073709551616;"),
        ("HDL_CONSTANT_OVERFLOW", "return 200 + 100;"),
        ("HDL_CONSTANT_OVERFLOW", "return 1 - 2;"),
        ("HDL_CONSTANT_OVERFLOW", "return 16 * 16;"),
        // The steps of a literal must fit too, as with `+`.
        ("HDL_CONSTANT_OVERFLOW", "return 16 * 16 * 0;"),
        ("HDL_LITERAL_RANGE", "return a * 256;"),
        ("HDL_LITERAL_RANGE", "return a * -1;"),
        ("HDL_MISMATCH", "return a * b;"),
        ("HDL_MISMATCH", "return a * c;"),
        ("HDL_CONSTANT_OVERFLOW", "const u8 x = 200; return x + 56;"),
        ("HDL_IDENT", "val u16 u8 = 1; return a;"),
    ] {
        let source = format!(
            "fnc id(u16 x): u16 {{ return x; }} fnc f(u8 a, i8 b, bool c): u8 {{ {body} }}"
        );
        assert_eq!(code(&source), expected, "{body}");
    }
}

/// Every pair of types, at every edge of both ranges.
#[test]
fn a_conversion_faults_exactly_when_the_value_does_not_fit() {
    let types: Vec<IntTy> = [8, 16, 32, 64]
        .into_iter()
        .flat_map(|bits| [IntTy::signed(bits), IntTy::unsigned(bits)])
        .collect();
    let name = |ty: IntTy| format!("{}{}", if ty.signed { "i" } else { "u" }, ty.bits);
    let edges: Vec<i128> = types
        .iter()
        .flat_map(|ty| [ty.min() - 1, ty.min(), -1, 0, 1, ty.max(), ty.max() + 1])
        .collect();
    let (mut fits, mut faults) = (0, 0);
    for &from in &types {
        for &to in &types {
            let body = format!("return a as {};", name(to));
            let source = format!("fnc f({} a): {} {{ {body} }}", name(from), name(to));
            let hardware = compile_int(&source, Emit::SystemVerilog).unwrap();
            // Only a conversion that can fail needs the port.
            let always = from.min() >= to.min() && from.max() <= to.max();
            assert_eq!(
                hardware.contains("output logic out_fault"),
                !always,
                "{source}"
            );
            for &v in edges
                .iter()
                .filter(|&&v| v >= from.min() && v <= from.max())
            {
                let expected = if v >= to.min() && v <= to.max() {
                    fits += 1;
                    Ok(Value::Int(to, v))
                } else {
                    faults += 1;
                    Err(EvalError::Fault)
                };
                assert_eq!(
                    eval(&source, &[Value::Int(from, v)]),
                    expected,
                    "{source} {v}"
                );
            }
        }
    }
    assert!(fits > 500 && faults > 300, "{fits} {faults}");
}

/// atto-spec `decisions/2027-01-01-integer-conversions.md`.
#[test]
fn conversions_are_written() {
    let source = |body: &str| {
        format!(
            "fnc id(u16 x): u16 {{ return x; }} \
             fnc f(u8 a, i32 b, int n, bool c): int {{ {body} }}"
        )
    };
    let args = [
        Value::Int(IntTy::unsigned(8), 200),
        Value::Int(IntTy::signed(32), -7),
        Value::int(1000),
        Value::Bool(true),
    ];
    for (body, expected) in [
        ("return b as int;", Some(-7)),
        ("return (a as int) + n;", Some(1200)),
        // `as` binds like a comparison: this converts the sum.
        ("return a + 55 as int;", Some(255)),
        ("return a + 56 as int;", None),
        ("return (a as int) + 56;", Some(256)),
        ("return a as int < n ? 1 : 2;", Some(1)),
        ("return (b < (n as i32)) ? 1 : 2;", Some(1)),
        ("return a as i16 as int;", Some(200)),
        ("return a as i8 as int;", None),
        ("return id(a as u16) as int;", Some(200)),
        ("return b as u8 as int;", None),
        ("return -b as u8 as int;", Some(7)),
        // Only the arm that is chosen can fail.
        ("return (c ? 5 : n as u8 as int);", Some(5)),
        ("return (c ? n as u8 as int : 5);", None),
        // The same type, and literals, which take the type.
        ("return n as int64;", Some(1000)),
        ("return 7 as u8 as int;", Some(7)),
        ("return -128 as i8 as int;", Some(-128)),
        ("return (c ? 1 : 2) as u8 as int;", Some(1)),
        (
            "const int k = 9; val u8 x = k as u8; return x as int;",
            Some(9),
        ),
        (
            "const u8 k = (true ? 9 as int : 300) as u8; return k as int;",
            Some(9),
        ),
    ] {
        let expected = expected.map(Value::int).ok_or(EvalError::Fault);
        assert_eq!(eval(&source(body), &args), expected, "{body}");
    }
    for (expected, body) in [
        // Without `as`, whether or not the value fits.
        ("HDL_MISMATCH", "return a + n;"),
        ("HDL_MISMATCH", "return n == b ? 1 : 2;"),
        ("HDL_MISMATCH", "val i32 x = n; return 1;"),
        ("HDL_MISMATCH", "const int k = 9; val u8 x = k; return 1;"),
        ("HDL_MISMATCH", "return id(a) as int;"),
        ("HDL_RETURN_TYPE", "return b;"),
        ("HDL_LITERAL_RANGE", "return 256 as u8 as int;"),
        ("HDL_LITERAL_RANGE", "return -1 as u8 as int;"),
        ("HDL_LITERAL_RANGE", "return 3000000000 as i32 as int;"),
        (
            "HDL_CONSTANT_OVERFLOW",
            "const int k = 300; return k as u8 as int;",
        ),
        ("HDL_CONVERSION_UNSUPPORTED", "return n as? i32;"),
        ("HDL_CONVERSION_UNSUPPORTED", "return n as bool ? 1 : 2;"),
        ("HDL_MISMATCH", "return c as int;"),
        ("HDL_MISMATCH", "return n < b as int ? 1 : 2;"),
        ("HDL_SYNTAX", "return a as int + n;"),
        ("HDL_TYPE", "return n as double;"),
        ("HDL_TYPE", "return n as;"),
    ] {
        assert_eq!(code(&source(body)), expected, "{body}");
    }
}

/// The width limit is on hardware, not on arithmetic the compiler does itself.
#[test]
fn wide_multiplication_needs_constants() {
    let int = |v| Ok(Value::int(v));
    for (body, expected) in [
        ("return 1000 * 60 * 60;", int(3_600_000)),
        ("return a + 2 * 3;", int(7)),
        ("const k = 1024 * 1024; return k * k;", int(1 << 40)),
        (
            "return -3037000499 * 3037000499;",
            int(-9223372030926249001),
        ),
    ] {
        let source = format!("fnc f(int a): int {{ {body} }}");
        assert_eq!(eval(&source, &[Value::int(1)]), expected, "{body}");
    }
    for (expected, body) in [
        ("HDL_MULTIPLY_WIDTH", "return a * 2;"),
        ("HDL_MULTIPLY_WIDTH", "return 2 * a;"),
        ("HDL_MULTIPLY_WIDTH", "val x = 3; return x * 2;"),
        ("HDL_MULTIPLY_WIDTH", "return (a > 0 ? 2 : 3) * 4;"),
        ("HDL_MULTIPLY_WIDTH", "if a * a > 9 { return 1; } return 2;"),
        ("HDL_CONSTANT_OVERFLOW", "return 3037000500 * 3037000500;"),
    ] {
        let source = format!("fnc f(int a): int {{ {body} }}");
        assert_eq!(code(&source), expected, "{body}");
    }
    // This product does not even fit the compiler's own 128-bit integers.
    let max = u64::MAX;
    let source = format!("fnc f(): u64 {{ return {max} * {max}; }}");
    assert_eq!(code(&source), "HDL_CONSTANT_OVERFLOW");
}

#[test]
fn logic_short_circuits_past_a_fault() {
    let max = [Value::int(i64::MAX)];
    for (source, expected) in [
        ("a < 9 && a + 1 > 0", Ok(Value::Bool(false))),
        ("a > 9 && a + 1 > 0", Err(EvalError::Fault)),
        ("a > 9 || a + 1 > 0", Ok(Value::Bool(true))),
        ("a < 9 or a + 1 > 0", Err(EvalError::Fault)),
        ("a + 1 > 0 and false", Err(EvalError::Fault)),
    ] {
        let source = format!("fnc f(int a): bool {{ return {source}; }}");
        assert_eq!(eval(&source, &max), expected, "{source}");
    }
}

#[test]
fn precedence_and_spellings() {
    let b = Value::Bool;
    for (expr, expected) in [
        ("true || false && false", true),
        ("(true || false) && false", false),
        ("!false && false", false),
        ("!(false && false)", true),
        ("1 + 2 == 3 && 5 - 2 - 1 == 2", true),
        ("1 + 2 * 3 == 7 && 2 * 3 + 1 == 7 && 9 - 2 * 3 == 3", true),
        ("(1 + 2) * 3 == 9 && -2 * 3 == -6 && 2 * -3 == -6", true),
        ("- 3 < -2", true),
        ("-9223372036854775808 == -9223372036854775807 - 1", true),
        ("true != false == true", false),
    ] {
        let source = format!("fnc f(): bool {{ return {expr}; }}");
        if expr == "true != false == true" {
            assert_eq!(code(&source), "HDL_SYNTAX", "comparisons do not chain");
            continue;
        }
        assert_eq!(eval(&source, &[]), Ok(b(expected)), "{expr}");
    }
    let canonical = compile_int(
        "fnc f(int a, bool b) -> bool { return a > 1 && !b; }",
        Emit::SystemVerilog,
    );
    for source in [
        "pub fnc f(a: int, b: bool): bool { ^ a > 1 and !b; }",
        "fnc f(i64 a, bool b): bool { return (a > 1) && (!b); }",
        "fnc f(int64 a, b: bool) -> bool { return a > 1 && !b; }",
    ] {
        assert_eq!(compile_int(source, Emit::SystemVerilog), canonical);
    }
}

#[test]
fn unsupported_or_ill_typed_source_is_rejected() {
    for (expected, source) in [
        ("HDL_SYNTAX", ""),
        ("HDL_SYNTAX", "use namespace n;"),
        (
            "HDL_NAMESPACE_DUPLICATE",
            "use namespace a; use namespace b; fnc f(): int { return 1; }",
        ),
        (
            "HDL_NAMESPACE_DUPLICATE",
            "use namespace a; fnc f(): int { return 1; } use namespace b;",
        ),
        (
            "HDL_NAMESPACE_HEADER_ORDER",
            "fnc f(): int { return 1; } use namespace b;",
        ),
        (
            "HDL_DUPLICATE",
            "fnc f(): int { return 1; } fnc f(): int { return 2; }",
        ),
        ("HDL_DUPLICATE", "fnc f(int a, bool a): int { return 1; }"),
        ("HDL_TYPE", "fnc f(): void { return 7; }"),
        ("HDL_TYPE", "fnc f(u7 a): int { return 1; }"),
        ("HDL_RETURN_TYPE", "fnc f(): bool { return 1; }"),
        ("HDL_RETURN_TYPE", "fnc f(bool a): int { return a; }"),
        ("HDL_MISMATCH", "fnc f(int a): bool { return !a; }"),
        ("HDL_MISMATCH", "fnc f(int a): bool { return a && true; }"),
        ("HDL_MISMATCH", "fnc f(int a): bool { return true || a; }"),
        ("HDL_MISMATCH", "fnc f(bool a): int { return a + 1; }"),
        ("HDL_MISMATCH", "fnc f(bool a): int { return -a; }"),
        ("HDL_MISMATCH", "fnc f(bool a): bool { return a < true; }"),
        (
            "HDL_MISMATCH",
            "fnc f(bool a, int b): bool { return a == b; }",
        ),
        (
            "HDL_LITERAL_RANGE",
            "fnc f(): int { return 9223372036854775808; }",
        ),
        (
            "HDL_LITERAL_RANGE",
            "fnc f(): int { return -9223372036854775809; }",
        ),
        ("HDL_LITERAL_RANGE", "fnc f(): int { return 007; }"),
        (
            "HDL_CONSTANT_OVERFLOW",
            "fnc f(): int { return 9223372036854775807 + 1; }",
        ),
        (
            "HDL_CONSTANT_OVERFLOW",
            "fnc f(): int { return -(-9223372036854775808); }",
        ),
        ("HDL_UNBOUND", "fnc f(): int { return a; }"),
        ("HDL_CALL_UNSUPPORTED", "fnc f(): int { return types.g(); }"),
        ("HDL_RESERVED", "fnc module(): int { return 1; }"),
        ("HDL_IDENT", "fnc f(int true): int { return 1; }"),
        ("HDL_TOKEN", "fnc f(int a): int { return a / 2; }"),
        ("HDL_SYNTAX", "fnc f(int a): bool { return a <-1; }"),
        ("HDL_SYNTAX", "fnc f(int a): int { return a & 1; }"),
        ("HDL_SYNTAX", "fnc f(int a): int { return a; return a; }"),
        ("HDL_EXECUTION_DOMAIN", "fnc f(int gpu): int { return 1; }"),
        ("HDL_SYNTAX", "fnc f(): int { return 1;"),
    ] {
        assert_eq!(code(source), expected, "{source}");
    }
}

#[test]
fn hostile_nesting_is_bounded() {
    let f = |body: String| format!("fnc f(int a): int {{ return {body}; }}");
    assert_eq!(code(&f("(".repeat(4000))), "HDL_DEPTH");
    assert_eq!(code(&f(format!("{}a", "- ".repeat(4000)))), "HDL_DEPTH");
    assert_eq!(code(&f(format!("a{}", " + a".repeat(400)))), "HDL_DEPTH");
    assert_eq!(
        code(&f(format!("a{}", " + a".repeat(1500)))),
        "HDL_EXPR_LIMIT"
    );
    parse_int(&f(format!("a{}", " + a".repeat(60)))).unwrap();
}

#[test]
fn a_fault_port_appears_only_where_arithmetic_can_overflow() {
    let core = compile_int(CORE_TYPES, Emit::SystemVerilog).unwrap();
    assert_eq!(core.matches("endmodule").count(), 13);
    assert!(!core.contains("    output logic out_fault"));
    let source = "fnc f(int a): int { return a + 1; }";
    assert_eq!(
        compile_int(source, Emit::SystemVerilog).unwrap(),
        "// Generated from EXPERIMENTAL AttoLang hardware subset (int profile)\n\
         // int is signed 64-bit and bool is one bit\n\
         // Checked arithmetic: on overflow out_fault is 1 and out_result is 0\n\
         \n\
         module ores_f(\n\
         \x20   input logic signed [63:0] in_a,\n\
         \x20   output logic signed [63:0] out_result,\n\
         \x20   output logic out_fault\n\
         );\n\
         \x20   wire signed [64:0] t_0 = in_a + 64'sh0000000000000001;\n\
         \x20   wire signed [63:0] v_0 = t_0[63:0];\n\
         \x20   assign out_fault = (t_0[64] ^ t_0[63]);\n\
         \x20   assign out_result = out_fault ? 64'sd0 : v_0;\n\
         endmodule\n"
    );
    for (ty, expected) in [
        (
            "i8",
            "    wire signed [15:0] t_0 = in_a * in_b;\n\
             \x20   wire signed [7:0] v_0 = t_0[7:0];\n\
             \x20   assign out_fault = (t_0[15:8] != {8{t_0[7]}});\n\
             \x20   assign out_result = out_fault ? 8'sd0 : v_0;\n",
        ),
        (
            "u16",
            "    wire [31:0] t_0 = in_a * in_b;\n\
             \x20   wire [15:0] v_0 = t_0[15:0];\n\
             \x20   assign out_fault = (|t_0[31:16]);\n\
             \x20   assign out_result = out_fault ? 16'd0 : v_0;\n",
        ),
    ] {
        let source = format!("fnc f({ty} a, {ty} b): {ty} {{ return a * b; }}");
        let output = compile_int(&source, Emit::SystemVerilog).unwrap();
        assert!(output.contains(expected), "{output}");
    }
}

/// The profiles stay separate: neither one accepts all of the other's source.
#[test]
fn profiles_do_not_overlap() {
    let scalar = "fnc f(u8 a, u8 b): u8 { return a + b; }";
    compile(scalar, Emit::SystemVerilog).unwrap();
    parse_int(scalar).unwrap();
    assert_eq!(code("fnc f(u7 a): u7 { return a; }"), "HDL_TYPE");
    assert_eq!(code("fnc f(u8 a): u8 { return a & 1; }"), "HDL_SYNTAX");
    let error = compile(CORE_TYPES, Emit::SystemVerilog).unwrap_err();
    assert_eq!(error.code, "HDL_TOKEN");
    let product = "fnc f(u8 a, u8 b): u8 { return a * b; }";
    parse_int(product).unwrap();
    let error = compile(product, Emit::SystemVerilog).unwrap_err();
    assert_eq!(error.code, "HDL_TOKEN");
}

#[test]
fn conditional_forms_mean_the_same_thing() {
    let forms = [
        "return a > 9 ? 1 : a > 5 ? 2 : 3;",
        "return if a > 9 then 1 elif a > 5 then 2 else 3 fi;",
        "return if a > 9 then 1; elif a > 5 then 2; else 3; fi;",
        "^ unless a > 9 then if a > 5 then 2 else 3 fi else 1 fi;",
        "if a > 9 do return 1; elif a > 5 do return 2; else return 3; fi",
        "if a > 9 do return 1; elif a > 5 do return 2; else do return 3; fi",
        "if a > 9; do return 1; fi if a > 5; do return 2; fi return 3;",
        "do if a > 9 then ^ 1; elif a > 5 then ^ 2; else ^ 3; fi",
        "if a > 9 do return 1; else do if a > 5 then return 2; fi return 3; fi",
        "if a > 9 { return 1; } else { if a > 5 { return 2; } return 3; }",
        "if a > 9 { return 1; } ifnot a > 5 { return 3; } return 2;",
    ];
    for form in forms {
        let source = format!("fnc f(int a): int {{ {form} }}");
        for (a, expected) in [(10, 1), (9, 2), (6, 2), (5, 3), (-1, 3)] {
            let got = eval(&source, &[Value::int(a)]);
            assert_eq!(got, Ok(Value::int(expected)), "{form} at {a}");
        }
    }
}

#[test]
fn only_the_selected_arm_can_fault() {
    let max = Value::int(i64::MAX);
    for source in [
        "return c ? a + 1 : 0;",
        "return if c then a + 1 else 0 fi;",
        "if c do return a + 1; fi return 0;",
    ] {
        let source = format!("fnc f(int a, bool c): int {{ {source} }}");
        let taken = eval(&source, &[max, Value::Bool(true)]);
        assert_eq!(taken, Err(EvalError::Fault), "{source}");
        let skipped = eval(&source, &[max, Value::Bool(false)]);
        assert_eq!(skipped, Ok(Value::int(0)), "{source}");
    }
}

#[test]
fn calls_bind_arguments_and_propagate_faults() {
    const HELPERS: &str = "
        fnc sub(int x, int y): int { return x - y; }
        fnc first(int x, int y): int { return x; }
        fnc seven(): int { return 7; }";
    for (expr, expected) in [
        ("sub(9, 2)", Ok(7)),
        ("sub(9, y: 2)", Ok(7)),
        ("sub(y: 2, x = 9)", Ok(7)),
        ("sub(sub(9, 1), seven())", Ok(1)),
        ("sub(c ? 3 : 4, y = 1)", Ok(2)),
        // Arguments are evaluated even when the callee ignores them.
        ("first(1, a + 1)", Err(EvalError::Fault)),
        ("c ? 1 : sub(a, -1)", Ok(1)),
        ("c ? sub(a, -1) : 1", Err(EvalError::Fault)),
    ] {
        // Callees may be declared after their callers.
        let f = format!("fnc f(int a, bool c): int {{ return {expr}; }}");
        for source in [format!("{HELPERS}{f}"), format!("{f}{HELPERS}")] {
            let args = [Value::int(i64::MAX), Value::Bool(true)];
            assert_eq!(eval(&source, &args), expected.map(Value::int), "{expr}");
        }
    }
}

#[test]
fn a_call_has_a_fault_port_only_if_its_callee_can_fault() {
    let source = "fnc top(int a): int { return mid(a); }
        fnc mid(int a): int { return low(a); }
        fnc low(int a): int { return a + 1; }
        fnc safe(int a): bool { return is_neg(a); }
        fnc is_neg(int a): bool { return a < 0; }";
    let sv = compile_int(source, Emit::SystemVerilog).unwrap();
    assert_eq!(sv.matches("    output logic out_fault").count(), 3);
    assert_eq!(sv.matches(".out_fault(").count(), 2);
    let mlir = compile_int(source, Emit::Mlir).unwrap();
    assert_eq!(mlir.matches("out out_fault : i1").count(), 3);
    assert_eq!(mlir.matches("out_fault: i1)").count(), 2);
}

#[test]
fn ill_formed_conditionals_and_calls_are_rejected() {
    let g = "fnc g(int x, bool y): int { return x; }";
    for (expected, body) in [
        ("HDL_MISMATCH", "return if a then 1 else 2 fi;"),
        (
            "HDL_MISMATCH",
            "return if true then 1 elif a then 2 else 3 fi;",
        ),
        ("HDL_MISMATCH", "return ifnot a then 1 else 2 fi;"),
        ("HDL_MISMATCH", "return a > 0 ? 1 : false;"),
        ("HDL_MISMATCH", "if a > 0 do return true; fi return 1;"),
        ("HDL_MISMATCH", "return true ^^ a;"),
        ("HDL_SYNTAX", "return if a > 0 then 1 fi;"),
        ("HDL_SYNTAX", "return if a > 0 then return 1; else 2 fi;"),
        ("HDL_SYNTAX", "if a > 0 then return 1; fi return 2;"),
        ("HDL_SYNTAX", "if a > 0 do return 1; fi"),
        (
            "HDL_SYNTAX",
            "if a > 0 do return 1; else return 2; fi return 3;",
        ),
        ("HDL_SYNTAX", "if a > 0 { return 1; } fi return 3;"),
        ("HDL_ARGUMENTS", "return g(1);"),
        ("HDL_ARGUMENTS", "return g(1, true, 2);"),
        ("HDL_ARGUMENTS", "return g(1, x: 2);"),
        ("HDL_ARGUMENTS", "return g(y: true, 1);"),
        ("HDL_ARGUMENTS", "return g(1, z: true);"),
        ("HDL_MISMATCH", "return g(true, 1);"),
        ("HDL_MISMATCH", "return g(y: 1, x: 1);"),
        ("HDL_UNBOUND", "return h(1);"),
        ("HDL_UNBOUND", "return a(1);"),
        ("HDL_RECURSION", "return f(a);"),
    ] {
        let source = format!("{g} fnc f(int a): int {{ {body} }}");
        assert_eq!(code(&source), expected, "{body}");
    }
    let mutual = "fnc f(int a): int { return g(a); } fnc g(int a): int { return f(a); }";
    assert_eq!(code(mutual), "HDL_RECURSION");
}

#[test]
fn call_hierarchies_are_bounded() {
    let chain = |n: usize, body: &dyn Fn(usize) -> String| {
        let mut source = String::from("fnc f0(int a): int { return a; }");
        for k in 1..n {
            source += &format!("fnc f{k}(int a): int {{ return {}; }}", body(k - 1));
        }
        source
    };
    let line = |k: usize| format!("f{k}(a)");
    let twice = |k: usize| format!("f{k}(f{k}(a))");
    parse_int(&chain(60, &line)).unwrap();
    assert_eq!(code(&chain(70, &line)), "HDL_CALL_LIMIT");
    parse_int(&chain(12, &twice)).unwrap();
    assert_eq!(code(&chain(40, &twice)), "HDL_CALL_LIMIT");
    let nested = "if a > 0 do ".repeat(300);
    let source = format!("fnc f(int a): int {{ {nested} return 1; }}");
    assert_eq!(code(&source), "HDL_DEPTH");
}

#[test]
fn local_variables_bind_values_once_in_scope() {
    for (body, expected) in [
        ("val int x = a + 1; return x + x;", 12),
        ("val x: int = a + 1; return x + x;", 12),
        ("val x = a + 1; val y = x + x; return y - x;", 6),
        ("const int k = 2 + 1; return a + k;", 8),
        ("int k = 2 + 1; return a + k;", 8),
        ("const k: i64 = 4; const m = k + k; return a + m;", 13),
        ("val bool big = a > 3; if big { return 1; } return 0;", 1),
        // Sibling scopes may reuse a name, and so may later statements.
        ("if a > 9 { val t = 1; return t; } val t = 2; return t;", 2),
        (
            "return if a > 9 then val t = 1; t else val t = 2, t + a fi;",
            7,
        ),
        ("return (if a > 3 then val t = a; t else 0 fi) + a;", 10),
    ] {
        let source = format!("fnc f(int a): int {{ {body} }}");
        assert_eq!(
            eval(&source, &[Value::int(5)]),
            Ok(Value::int(expected)),
            "{body}"
        );
    }
}

#[test]
fn a_variable_is_evaluated_even_if_unused() {
    let source = "fnc f(int a, bool c): int { if c { val int x = a + 1; return 0; } return 1; }";
    let run = |c| eval(source, &[Value::int(i64::MAX), Value::Bool(c)]);
    assert_eq!(run(true), Err(EvalError::Fault));
    assert_eq!(run(false), Ok(Value::int(1)));
}

#[test]
fn ill_formed_local_variables_are_rejected() {
    for (expected, body) in [
        ("HDL_DUPLICATE", "val a = 1; return a;"),
        ("HDL_DUPLICATE", "val x = 1; val x = 2; return x;"),
        (
            "HDL_DUPLICATE",
            "val x = 1; if a > 0 { val x = 2; return x; } return x;",
        ),
        ("HDL_DUPLICATE", "val f = 1; return f;"),
        ("HDL_UNBOUND", "val x = x; return x;"),
        ("HDL_UNBOUND", "if a > 0 { val x = 1; return x; } return x;"),
        (
            "HDL_UNBOUND",
            "return if a > 0 then val x = 1; x else x fi;",
        ),
        ("HDL_MISMATCH", "val bool x = a; return a;"),
        ("HDL_MISMATCH", "val x: int = a > 0; return a;"),
        ("HDL_CONSTANT_REQUIRED", "const int x = a; return x;"),
        ("HDL_CONSTANT_REQUIRED", "int x = a + 1; return x;"),
        (
            "HDL_CONSTANT_REQUIRED",
            "val y = 1; const int x = y; return x;",
        ),
        (
            "HDL_CONSTANT_OVERFLOW",
            "const int x = 9223372036854775807 + 1; return x;",
        ),
        ("HDL_MUTABLE_UNSUPPORTED", "let x = 1; return x;"),
        ("HDL_MUTABLE_UNSUPPORTED", "const mut x = 1; return x;"),
        ("HDL_SYNTAX", "val int x; return x;"),
        ("HDL_SYNTAX", "val x = 1;"),
        ("HDL_IDENT", "val then = 1; return 1;"),
    ] {
        let source = format!("fnc f(int a): int {{ {body} }}");
        assert_eq!(code(&source), expected, "{body}");
    }
    let many: String = (0..100).map(|k| format!("val x{k} = a; ")).collect();
    let source = format!("fnc f(int a): int {{ {many} return a; }}");
    assert_eq!(code(&source), "HDL_DEPTH");
}
