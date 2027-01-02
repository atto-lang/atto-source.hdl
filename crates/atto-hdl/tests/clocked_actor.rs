//! Serial actors in the `int` profile: turn semantics, admission and ports.
//! `tests/circt.rs` proves the clocked behavior.

use atto_hdl::int_hir::{EvalError, IntTy, Value};
use atto_hdl::{compile_int, parse_int, Emit};

const ACCUMULATOR: &str = include_str!("../../../tests/fixtures/clocked-actor-v1/accumulator.atto");

/// The division example of section 9 of the same proposal.
const PERCENT: &str = include_str!("../../../tests/fixtures/clocked-actor-v1/percent.atto");

const ADD: &str = "define class Add implements UnaryRequest<int> as val int amount; end ";

/// An actor with state `int total` and `bool seen`, and this callback.
fn actor(callback: &str) -> String {
    format!(
        "{ADD}#[mailbox_capacity(1)] define serial actor A as
         state {{ let int total: 0; let bool seen: false; }}
         receive(ActorMail<Add> mail): void {{ mail.respond_with(self.handle_state({callback})).or_throw(); }}
         end"
    )
}

fn code(source: &str) -> &'static str {
    parse_int(source).expect_err(source).code
}

/// The worked example of atto-spec `proposals/clocked-hardware-actors-v1.md`.
#[test]
fn a_u8_accumulator_fails_past_255() {
    let source = ACCUMULATOR.replace("int", "u8");
    let library = parse_int(&source).unwrap();
    let u8 = |v| Value::Int(IntTy::unsigned(8), v);
    let turn = |total, amount| {
        let turn = library.evaluate_turn("Accumulator", &[u8(total)], &[u8(amount)]);
        turn.unwrap()
    };
    assert_eq!(turn(0, 200), Ok((u8(200), vec![u8(200)])));
    assert_eq!(turn(200, 100), Err(EvalError::Fault));
    assert_eq!(turn(200, 5), Ok((u8(205), vec![u8(205)])));
    let too_big = source.replace("total: 0", "total: 256");
    assert_eq!(code(&too_big), "HDL_LITERAL_RANGE");
}

#[test]
fn turns_update_state_and_reply() {
    let run = |body: &str, total: i64, amount: i64| {
        let source = actor(&format!("critical-write |s| -> {{ {body} }}"));
        let library = parse_int(&source).unwrap_or_else(|e| panic!("{body}: {e}"));
        let state = [Value::int(total), Value::Bool(false)];
        let turn = library.evaluate_turn("A", &state, &[Value::int(amount)]);
        turn.unwrap().map(|(reply, state)| {
            let int = |v: &Value| match v {
                Value::Int(_, v) => *v as i64,
                Value::Bool(v) => *v as i64,
            };
            (int(&reply), int(&state[0]), int(&state[1]))
        })
    };
    for (body, total, amount, expected) in [
        ("return s.total;", 5, 2, (5, 5, 0)),
        (
            "s.total = s.total + mail.value.amount; return s.total;",
            5,
            2,
            (7, 7, 0),
        ),
        (
            "val old = s.total; s.total = mail.value.amount; return old;",
            5,
            2,
            (5, 2, 0),
        ),
        // Later assignments see earlier ones.
        (
            "s.total = s.total + 1; s.total = s.total + s.total; return 0;",
            5,
            2,
            (0, 12, 0),
        ),
        (
            "s.seen = true; return if s.seen then 1 else 2 fi;",
            5,
            2,
            (1, 5, 1),
        ),
        // An assignment in one arm does not leak into what follows another.
        (
            "if mail.value.amount > 9 { s.total = 1; return 1; } return s.total;",
            5,
            2,
            (5, 5, 0),
        ),
        (
            "if mail.value.amount > 9 { s.total = 1; return 1; } return s.total;",
            5,
            10,
            (1, 1, 0),
        ),
        (
            "s.total = 8; if s.seen do return 1; else s.seen = true; return 2; fi",
            5,
            2,
            (2, 8, 1),
        ),
    ] {
        assert_eq!(run(body, total, amount), Ok(expected), "{body}");
    }
    for body in [
        "s.total = s.total + mail.value.amount; return 0;",
        // A failed write counts even if it is overwritten.
        "s.total = s.total + mail.value.amount; s.total = 0; return 0;",
        "s.seen = true; return s.total + mail.value.amount;",
    ] {
        assert_eq!(run(body, i64::MAX, 1), Err(EvalError::Fault), "{body}");
    }
}

#[test]
fn equivalent_spellings_give_the_same_hardware() {
    let expected = compile_int(ACCUMULATOR, Emit::SystemVerilog).unwrap();
    for (from, to) in [
        ("val int amount", "int amount"),
        ("val int amount", "amount: int"),
        ("let int total: 0", "let int total = 0;"),
        ("let int total: 0", "let total: int = 0"),
        ("ActorMail<Add> mail", "mail: ActorMail<Add>"),
        ("): void ::", ") -> void ::"),
        ("val total = self", "val int total = self"),
        ("val total = self", "val total: int = self"),
        ("self.handle_state", "handle_state"),
        ("serial actor", "serial unary actor"),
        ("serial actor", "unary serial actor"),
        ("Accumulator as", "Accumulator receives Add as"),
        ("return s.total\n", "^ s.total;\n"),
        ("define serial", "define pub serial"),
    ] {
        assert!(ACCUMULATOR.contains(from), "{from}");
        let source = ACCUMULATOR.replace(from, to);
        assert_eq!(
            compile_int(&source, Emit::SystemVerilog).as_ref(),
            Ok(&expected),
            "{to}"
        );
    }
    let read = actor("critical-read |s| -> s.total");
    let block = actor("critical-read |s| -> { return s.total; }");
    let emit = |source: &str| compile_int(source, Emit::Mlir).unwrap();
    assert_eq!(emit(&read), emit(&block));
}

#[test]
fn actors_call_functions_and_share_a_file() {
    let source = format!(
        "{} fnc twice(int x): int {{ return x + x; }}",
        actor("critical-write |s| -> { s.total = twice(mail.value.amount); return 0; }")
    );
    let library = parse_int(&source).unwrap();
    let state = [Value::int(0), Value::Bool(false)];
    let turn = |amount| {
        library
            .evaluate_turn("A", &state, &[Value::int(amount)])
            .unwrap()
    };
    assert_eq!(turn(4).unwrap().1[0], Value::int(8));
    assert_eq!(turn(i64::MAX), Err(EvalError::Fault));
    let sv = compile_int(&source, Emit::SystemVerilog).unwrap();
    for module in ["ores_twice", "ores_A_turn", "ores_A"] {
        assert_eq!(
            sv.matches(&format!("module {module}(")).count(),
            1,
            "{module}"
        );
    }
}

#[test]
fn a_message_may_have_no_fields_or_several() {
    for (fields, ports) in [("", 0), ("int a; bool b;", 2)] {
        let source = format!(
            "define class M implements UnaryRequest<bool> as {fields} end
             #[mailbox_capacity(3)] define serial actor A as
             receive(ActorMail<M> mail): void ::
               mail.respond_with(self.handle_state(critical-read |s| -> true)).or_throw(); end end"
        );
        let sv = compile_int(&source, Emit::SystemVerilog).unwrap();
        let shell = &sv[sv.find("module ores_A(").unwrap()..];
        assert_eq!(shell.matches("    input logic ").count(), 5 + ports);
        assert_eq!(shell.matches(" mail_2_").count(), 4 * ports);
        compile_int(&source, Emit::Mlir).unwrap();
    }
}

#[test]
fn everything_else_is_rejected() {
    for (expected, from, to) in [
        ("HDL_MAILBOX_CAPACITY", "#[mailbox_capacity(2)]", ""),
        ("HDL_MAILBOX_CAPACITY", "capacity(2)", "capacity(0)"),
        ("HDL_MAILBOX_CAPACITY", "capacity(2)", "capacity(65)"),
        ("HDL_ATTRIBUTE", "mailbox_capacity(2)", "inline"),
        ("HDL_ACTOR_SERIAL", "serial actor", "actor"),
        ("HDL_ACTOR_SERIAL", "serial actor", "unary actor"),
        ("HDL_ACTOR_UNSUPPORTED", "serial actor", "http actor"),
        (
            "HDL_DURABLE_ACTOR_UNSUPPORTED",
            "serial actor",
            "durable actor",
        ),
        ("HDL_ACTOR_SUSPENDS", "receive(", "susp receive("),
        (
            "HDL_CONSTANT_OVERFLOW",
            "total: 0",
            "total: 9223372036854775807 + 1",
        ),
        ("HDL_MISMATCH", "total: 0", "total: false"),
        ("HDL_UNBOUND", "total: 0", "total: other"),
        ("HDL_SYNTAX", "let int total: 0", "let int total"),
        (
            "HDL_DUPLICATE",
            "let int total: 0",
            "let int total: 0; let int total: 1",
        ),
        ("HDL_MESSAGE_MODE", " implements UnaryRequest<int>", ""),
        ("HDL_MESSAGE_MODE", "UnaryRequest<int>", "OneWayMessage"),
        ("HDL_RETURN_TYPE", "UnaryRequest<int>", "UnaryRequest<bool>"),
        ("HDL_RESULT_IGNORED", ".or_throw()", ""),
        ("HDL_MESSAGE_FIELD", "val int amount", "const int amount"),
        ("HDL_ACTOR_REPLY", "): void", "): int"),
        ("HDL_MISMATCH", "val total =", "val bool total ="),
        (
            "HDL_MISMATCH",
            "Accumulator as",
            "Accumulator receives Sub as",
        ),
        ("HDL_DUPLICATE", "val total =", "val mail ="),
        ("HDL_SYNTAX", "respond_with(total)", "respond_with(other)"),
        (
            "HDL_SYNTAX",
            "respond_with(total)",
            "respond_with(total + 1)",
        ),
        (
            "HDL_SYNTAX",
            "mail.respond_with(total).or_throw();",
            "return total;",
        ),
        ("HDL_SYNTAX", "mail.respond_with(total).or_throw();", ""),
        (
            "HDL_SYNTAX",
            ".or_throw();",
            ".or_throw(); mail.respond_with(total);",
        ),
        ("HDL_RETURN_TYPE", "return s.total\n", "return true\n"),
        ("HDL_RESERVED_NAME", "int amount", "int ready"),
        ("HDL_UNBOUND", "ActorMail<Add>", "ActorMail<Sub>"),
        ("HDL_UNBOUND", "mail.value.amount", "mail.value.other"),
        ("HDL_UNBOUND", "return s.total\n", "return s.other\n"),
        ("HDL_UNBOUND", "s.total = s", "s.other = s"),
        ("HDL_MISMATCH", "s.total = s.total", "s.total = true"),
        ("HDL_STATE_READONLY", "critical-write", "critical-read"),
        ("HDL_SYNTAX", "critical-write", "critical - write"),
        (
            "HDL_SYNTAX",
            "amount;\n      return",
            "amount\n      return",
        ),
        (
            "HDL_CALL_UNSUPPORTED",
            "self.handle_state",
            "other.handle_state",
        ),
        (
            "HDL_CALL_UNSUPPORTED",
            "return s.total\n",
            "return other.send(1)\n",
        ),
        ("HDL_SYNTAX", "return s.total\n", "return mail\n"),
        ("HDL_DUPLICATE", "return s.total\n", "val s = 1; return s\n"),
        (
            "HDL_DUPLICATE",
            "define class",
            "fnc Accumulator_turn(): int { return 1; } define class",
        ),
    ] {
        assert!(ACCUMULATOR.contains(from), "{from}");
        // Only the last match, so the declaration and its use can differ.
        let at = ACCUMULATOR.rfind(from).unwrap();
        let (head, tail) = ACCUMULATOR.split_at(at);
        let source = format!("{head}{to}{}", &tail[from.len()..]);
        assert_eq!(code(&source), expected, "{from} -> {to}");
    }
}

/// An actor with the same state as [`actor`], whose `receive` has these statements.
fn direct(statements: &str) -> String {
    format!(
        "{ADD}#[mailbox_capacity(1)] define serial actor A as
         state {{ let int total: 0; let bool seen: false; }}
         receive(ActorMail<Add> mail): void {{ {statements} }}
         end"
    )
}

/// An answer that does not need the state needs no `handle_state`, and is the
/// same hardware as one that reads the state and ignores it.
#[test]
fn an_actor_may_answer_without_handle_state() {
    const ANSWER: &str = "mail.respond_with(";
    const THROW: &str = ").or_throw();";
    for body in [
        "return mail.value.amount;",
        "return mail.value.amount - 2 + 1;",
        "return -7;",
        "val x = mail.value.amount + 1; val int y = x - 3; return if x < y then x else y fi;",
        "const k = 5; return mail.value.amount + k;",
        // Evaluated although nothing uses it, so it can fail.
        "val unused = mail.value.amount + 1; return 0;",
        "if mail.value.amount > 9 { return 1; } else { return 2; }",
        "do if mail.value.amount > 9 then return 1; else return 2; fi",
        "if mail.value.amount > 9 do return 1; elif mail.value.amount > 5 do return 2; else return 3; fi",
        "val x = mail.value.amount;
         if x > 9 { val y = x + 1; return y; } else { if x > 5 { return x; } else { return 0; } }",
    ] {
        // Every `return e;` becomes `mail.respond_with(e).or_throw();`.
        let statements: String = body
            .split_inclusive(';')
            .map(|part| match part.split_once("return ") {
                Some((before, e)) => format!("{before}{ANSWER}{}{THROW}", e.trim_end_matches(';')),
                None => part.to_string(),
            })
            .collect();
        let without = direct(&statements);
        let with = actor(&format!("critical-read |s| -> {{ {body} }}"));
        for emit in [Emit::SystemVerilog, Emit::Mlir] {
            let ours = compile_int(&without, emit).unwrap_or_else(|e| panic!("{statements}: {e}"));
            assert_eq!(ours, compile_int(&with, emit).unwrap(), "{statements}");
        }
    }
    let library = parse_int(&direct(
        "mail.respond_with(mail.value.amount + 1).or_throw();",
    ));
    let library = library.unwrap();
    let state = [Value::int(41), Value::Bool(true)];
    let turn = |amount| library.evaluate_turn("A", &state, &[Value::int(amount)]);
    let same = state.to_vec();
    assert_eq!(turn(6).unwrap(), Ok((Value::int(7), same)));
    assert_eq!(turn(i64::MAX).unwrap(), Err(EvalError::Fault));
}

#[test]
fn the_division_example_of_the_proposal_compiles() {
    let library = parse_int(PERCENT).unwrap();
    let turn = |part, whole| {
        let message = [Value::int(part), Value::int(whole)];
        let turn = library.evaluate_turn("Percent", &[], &message).unwrap();
        turn.map(|(reply, _)| reply)
    };
    assert_eq!(turn(1, 3), Ok(Value::int(33)));
    assert_eq!(turn(-1, 3), Ok(Value::int(-33)));
    assert_eq!(turn(1, 0), Err(EvalError::Fault));
    assert_eq!(turn(i64::MAX, 3), Err(EvalError::Fault));
    let head = PERCENT.find("    val percent").unwrap();
    let with = PERCENT[..head].to_string()
        + "mail.respond_with(self.handle_state(critical-read |s| -> {
             val percent = Integer.div_trunc(mail.value.part * 100, mail.value.whole);
             return percent;
           })).or_throw(); end end";
    for emit in [Emit::SystemVerilog, Emit::Mlir] {
        let ours = compile_int(PERCENT, emit).unwrap();
        assert_eq!(ours, compile_int(&with, emit).unwrap());
    }
    for (cycles, fits) in [(69, false), (70, true)] {
        let source = PERCENT.replace("turn_cycles(80)", &format!("turn_cycles({cycles})"));
        assert_eq!(parse_int(&source).is_ok(), fits, "{cycles}");
    }
}

#[test]
fn an_answer_is_given_once_and_state_stays_closed() {
    const OK: &str = "mail.respond_with(1).or_throw();";
    assert!(parse_int(&direct(OK)).is_ok());
    for (expected, statements) in [
        // Every path answers, exactly once, as its last statement.
        ("HDL_ACTOR_REPLY", ""),
        ("HDL_ACTOR_REPLY", "val x = 1;"),
        ("HDL_ACTOR_REPLY", "return 1;"),
        ("HDL_ACTOR_REPLY", "^ 1;"),
        ("HDL_ACTOR_REPLY", "OK OK"),
        ("HDL_ACTOR_REPLY", "OK val x = 1;"),
        ("HDL_ACTOR_REPLY", "if mail.value.amount > 1 { OK }"),
        ("HDL_ACTOR_REPLY", "if mail.value.amount > 1 { OK } OK"),
        (
            "HDL_ACTOR_REPLY",
            "if mail.value.amount > 1 { OK } else { }",
        ),
        ("HDL_RESULT_IGNORED", "mail.respond_with(1);"),
        ("HDL_MISMATCH", "mail.respond_with(true).or_throw();"),
        ("HDL_MISMATCH", "val bool x = mail.value.amount; OK"),
        ("HDL_DUPLICATE", "val mail = 1; OK"),
        // State is reachable only inside handle_state, which comes first.
        ("HDL_UNBOUND", "mail.respond_with(total).or_throw();"),
        (
            "HDL_CALL_UNSUPPORTED",
            "mail.respond_with(s.total).or_throw();",
        ),
        (
            "HDL_ACTOR_UNSUPPORTED",
            "mail.respond_with(self.total).or_throw();",
        ),
        ("HDL_ACTOR_UNSUPPORTED", "self.total = 1; OK"),
        (
            "HDL_ACTOR_UNSUPPORTED",
            "handle_state(critical-write |s| -> 1); OK",
        ),
        (
            "HDL_ACTOR_UNSUPPORTED",
            "val x = 1; val y = self.handle_state(critical-read |s| -> s.total); OK",
        ),
        (
            "HDL_ACTOR_UNSUPPORTED",
            "mail.respond_with(1 + self.handle_state(critical-read |s| -> 1)).or_throw();",
        ),
        (
            "HDL_ACTOR_UNSUPPORTED",
            "if mail.value.amount > 1 { OK } else {
             mail.respond_with(self.handle_state(critical-read |s| -> s.total)).or_throw(); }",
        ),
    ] {
        assert_eq!(
            code(&direct(&statements.replace("OK", OK))),
            expected,
            "{statements}"
        );
    }
}
