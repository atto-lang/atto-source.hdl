//! Pipelines of actors in the `int` profile: what stages emit, admission and
//! ports. `tests/circt.rs` proves the clocked behavior.

use atto_hdl::int_hir::{EvalError, IntTy, Value};
use atto_hdl::{compile_int, parse_int, Emit};

const LEVEL_ALARM: &str =
    include_str!("../../../tests/fixtures/actor-pipeline-v1/level-alarm.atto");

const ITEM: &str = "
    define class Item implements OneWayMessage as val u8 x; val bool keep; end
    define class Other implements OneWayMessage as val u8 x; end
    define class Ask implements UnaryRequest<u8> as val u8 x; end
    fnc next(u8 x): u8 { return x + 1; } ";

/// An actor with state `u8 last` and these statements in `receive`.
fn stage(body: &str) -> String {
    format!(
        "{ITEM}#[mailbox_capacity(1)] define serial actor A receives Item emits Other as
         state {{ let u8 last: 7; }}
         receive(ActorMail<Item> mail): void {{ {body} }}
         end "
    )
}

fn code(source: &str) -> &'static str {
    parse_int(source).expect_err(source).code
}

fn u8(v: i128) -> Value {
    Value::Int(IntTy::unsigned(8), v)
}

#[test]
fn a_turn_emits_at_most_one_message_with_its_state_change() {
    const SWAP: &str = "val old = self.handle_state(critical-write |s| -> {
        val old = s.last; s.last = mail.value.x; return old; });";
    for (body, x, keep, expected) in [
        ("emit(Other(mail.value.x));", 5, true, Ok((Some(5), 7))),
        (
            "emit(Other(x: mail.value.x + 1));",
            5,
            true,
            Ok((Some(6), 7)),
        ),
        ("self.emit(Other(9));", 5, true, Ok((Some(9), 7))),
        (
            "emit(Other(next(mail.value.x)));",
            5,
            true,
            Ok((Some(6), 7)),
        ),
        ("", 5, true, Ok((None, 7))),
        ("SWAP emit(Other(old));", 5, true, Ok((Some(7), 5))),
        ("SWAP", 5, true, Ok((None, 5))),
        (
            "SWAP if mail.value.keep { emit(Other(old)); }",
            5,
            true,
            Ok((Some(7), 5)),
        ),
        (
            "SWAP if mail.value.keep { emit(Other(old)); }",
            5,
            false,
            Ok((None, 5)),
        ),
        (
            "SWAP if old > 9 { emit(Other(1)); } else { emit(Other(2)); }",
            5,
            true,
            Ok((Some(2), 5)),
        ),
        (
            "SWAP if old > 9 do emit(Other(1)); elif mail.value.keep do emit(Other(3)); fi",
            5,
            true,
            Ok((Some(3), 5)),
        ),
        (
            "SWAP do if old > 9 then emit(Other(1)); else emit(Other(2)); fi",
            5,
            true,
            Ok((Some(2), 5)),
        ),
        (
            "SWAP val sum = old + mail.value.x; emit(Other(sum));",
            5,
            true,
            Ok((Some(12), 5)),
        ),
        // A failure after the callback undoes its state change too.
        (
            "SWAP emit(Other(old + mail.value.x));",
            250,
            true,
            Err(EvalError::Fault),
        ),
        (
            "SWAP emit(Other(next(mail.value.x)));",
            255,
            true,
            Err(EvalError::Fault),
        ),
        (
            "SWAP val unused = mail.value.x + 1;",
            255,
            true,
            Err(EvalError::Fault),
        ),
        (
            "SWAP if mail.value.keep { emit(Other(mail.value.x + 1)); }",
            255,
            false,
            Ok((None, 255)),
        ),
        // A literal result is an `int` unless its type is declared.
        (
            "val u8 n = self.handle_state(critical-read |s| -> 4); emit(Other(n));",
            5,
            true,
            Ok((Some(4), 7)),
        ),
        (
            "val n = self.handle_state(critical-read |s| -> 4); if n == 4 { emit(Other(1)); }",
            5,
            true,
            Ok((Some(1), 7)),
        ),
        (
            "val seen = handle_state(critical-read |s| -> s.last > 6); if seen { emit(Other(1)); }",
            5,
            true,
            Ok((Some(1), 7)),
        ),
    ] {
        let source = stage(&body.replace("SWAP", SWAP));
        let library = parse_int(&source).unwrap_or_else(|e| panic!("{body}: {e}"));
        let got = library.evaluate_emission("A", &[u8(7)], &[u8(x), Value::Bool(keep)]);
        let expected = expected
            .map(|(out, last): (Option<i128>, i128)| (out.map(|v| vec![u8(v)]), vec![u8(last)]));
        assert_eq!(got, Some(expected), "{body}");
        let asked = library.evaluate_turn("A", &[u8(7)], &[u8(x), Value::Bool(keep)]);
        assert_eq!(asked, None, "it has no reply");
        for emit in [Emit::SystemVerilog, Emit::Mlir] {
            compile_int(&source, emit).unwrap();
        }
    }
}

#[test]
fn both_receive_bodies_and_all_pipe_spellings_agree() {
    let compiled = |source: &str| {
        [Emit::SystemVerilog, Emit::Mlir].map(|emit| compile_int(source, emit).unwrap())
    };
    let expected = compiled(LEVEL_ALARM);
    let call = "Actor.pipe(Calibrate(), Smooth(), Threshold())";
    for (from, to) in [
        (call, "Actor.pipe(Calibrate, Smooth, Threshold)"),
        (call, "Actor.pipe(Calibrate(), Smooth, Threshold(),)"),
        ("define const", "const"),
        ("define const", "pub const"),
        ("define const", "define pub const"),
        (
            "void ::\n    emit(Level(mail.value.level - 3));\n  end",
            "void {\n    emit(Level(mail.value.level - 3));\n  }",
        ),
    ] {
        let source = LEVEL_ALARM.replace(from, to);
        assert_ne!(source, LEVEL_ALARM, "{from}");
        assert!(compiled(&source) == expected, "{to}");
    }
}

#[test]
fn a_pipeline_connects_each_output_to_the_next_mailbox() {
    let library = parse_int(LEVEL_ALARM).unwrap();
    let [pipeline] = library.pipelines() else {
        panic!("one pipeline");
    };
    assert_eq!(pipeline.stages, ["Calibrate", "Smooth", "Threshold"]);
    let sv = compile_int(LEVEL_ALARM, Emit::SystemVerilog).unwrap();
    let (_, top) = sv.split_once("module ores_level_alarm(").unwrap();
    for line in [
        "    input logic [7:0] in_level,",
        "    output logic [7:0] out_level,",
        "    output logic [15:0] out_number,",
        "    output logic fault_2,",
        "    input logic restart_2",
        "    ores_Smooth stage_1(.clk(clk), .rst(rst), .in_valid(link_1_valid), \
         .in_level(link_1_level), .in_ready(link_1_ready), .out_valid(link_2_valid), \
         .out_level(link_2_level), .out_ready(link_2_ready), .fault(fault_1), \
         .restart(restart_1));",
    ] {
        assert!(top.lines().any(|l| l == line), "{line}\n{top}");
    }
    // One actor may appear at several positions.
    let twice = format!("{LEVEL_ALARM}\nconst smoother = Actor.pipe(Smooth(), Smooth());");
    let sv = compile_int(&twice, Emit::SystemVerilog).unwrap();
    assert!(sv.contains("ores_Smooth stage_0(") && sv.contains("ores_Smooth stage_1("));
    assert_eq!(sv.matches("module ores_Smooth(").count(), 1);
}

/// Names that the generated registers could have clashed with.
#[test]
fn field_names_cannot_clash_with_generated_names() {
    for name in [
        "full", "emits", "pending", "error", "reply", "fault", "count", "amount",
    ] {
        let source = stage("emit(Other(mail.value.x));").replace("u8 x;", &format!("u8 {name};"));
        let source = source.replace("value.x", &format!("value.{name}"));
        let sv = compile_int(&source, Emit::SystemVerilog).unwrap();
        let (_, actor) = sv.split_once("module ores_A(").unwrap();
        let mut declared: Vec<&str> = actor
            .lines()
            .filter(|l| l.contains("logic") || l.contains("wire"))
            .map(|l| l.split('=').next().unwrap())
            .map(|l| {
                l.trim_end_matches([',', ';', ' '])
                    .rsplit(' ')
                    .next()
                    .unwrap()
            })
            .collect();
        let count = declared.len();
        declared.sort();
        declared.dedup();
        assert_eq!(declared.len(), count, "{name}\n{actor}");
    }
}

#[test]
fn unsupported_or_ill_typed_stages_are_rejected() {
    for (expected, body) in [
        ("HDL_EMIT_LIMIT", "emit(Other(1)); emit(Other(2));"),
        ("HDL_EMIT_LIMIT", "emit(Other(1)); val y = 1;"),
        (
            "HDL_EMIT_LIMIT",
            "if mail.value.keep { emit(Other(1)); } emit(Other(2));",
        ),
        (
            "HDL_EMIT_LIMIT",
            "if mail.value.keep do emit(Other(1)); fi emit(Other(2));",
        ),
        ("HDL_MISMATCH", "emit(Item(1, true));"),
        ("HDL_MISMATCH", "emit(mail.value.x);"),
        ("HDL_MISMATCH", "emit(Other(mail.value.keep));"),
        (
            "HDL_MISMATCH",
            "val n = self.handle_state(critical-read |s| -> 4); emit(Other(n));",
        ),
        ("HDL_MISMATCH", "if mail.value.x { emit(Other(1)); }"),
        (
            "HDL_RETURN_TYPE",
            "val u16 n = self.handle_state(critical-read |s| -> s.last);",
        ),
        ("HDL_LITERAL_RANGE", "emit(Other(256));"),
        ("HDL_ARGUMENTS", "emit(Other());"),
        ("HDL_ARGUMENTS", "emit(Other(1, 2));"),
        ("HDL_ARGUMENTS", "emit(Other(y: 1));"),
        ("HDL_CALL_UNSUPPORTED", "emit(Other(s.last));"),
        ("HDL_UNBOUND", "emit(Other(mail.value.y));"),
        (
            "HDL_DUPLICATE",
            "val mail = self.handle_state(critical-read |s| -> s.last);",
        ),
        (
            "HDL_DUPLICATE",
            "val n = self.handle_state(critical-read |s| -> s.last); val n = 1;",
        ),
        (
            "HDL_DUPLICATE",
            "val next = self.handle_state(critical-read |s| -> s.last);",
        ),
        (
            "HDL_ACTOR_UNSUPPORTED",
            "self.handle_state(critical-read |s| -> s.last);",
        ),
        ("HDL_SYNTAX", "mail.respond_with(1).or_throw();"),
        ("HDL_SYNTAX", "return;"),
        (
            "HDL_SYNTAX",
            "val n = self.handle_state(critical-read |s| -> { emit(Other(1)); });",
        ),
    ] {
        assert_eq!(code(&stage(body)), expected, "{body}");
    }
    let source = stage("emit(Other(1));");
    for (expected, from, to) in [
        (
            "HDL_MESSAGE_MODE",
            "receives Item emits Other",
            "receives Item",
        ),
        ("HDL_MESSAGE_MODE", "emits Other", "emits Ask"),
        (
            "HDL_MESSAGE_MODE",
            "Item implements OneWayMessage",
            "Item implements UnaryRequest<u8>",
        ),
        ("HDL_MESSAGE_MODE", "serial actor", "serial unary actor"),
        (
            "HDL_MESSAGE_MODE",
            "Item implements OneWayMessage",
            "Item implements StreamRequest<u8>",
        ),
        ("HDL_PIPE_STAGE", "receives Item emits Other", "emits Other"),
        ("HDL_UNBOUND", "emits Other", "emits Missing"),
        ("HDL_MISMATCH", "receives Item", "receives Other"),
    ] {
        let wrong = source.replace(from, to);
        assert_ne!(wrong, source, "{from}");
        // The reply of an actor without `emits` is checked first.
        let wrong = if to == "receives Item" {
            wrong.replace(
                "emit(Other(1));",
                "mail.respond_with(handle_state(critical-read |s| -> s.last)).or_throw();",
            )
        } else {
            wrong
        };
        assert_eq!(code(&wrong), expected, "{to}");
    }
}

#[test]
fn ill_formed_pipelines_are_rejected() {
    let back = "#[mailbox_capacity(1)] define serial actor B receives Other emits Other as
        receive(ActorMail<Other> mail): void { emit(Other(mail.value.x)); } end
        #[mailbox_capacity(1)] define serial actor C receives Ask as state { let u8 n: 0 }
        receive(ActorMail<Ask> mail): void {
          mail.respond_with(handle_state(critical-read |s| -> s.n)).or_throw(); } end ";
    let source = format!("{}{back}", stage("emit(Other(mail.value.x));"));
    let with = |pipe: &str| format!("{source}{pipe}");
    parse_int(&with("const p = Actor.pipe(A(), B(), B());")).unwrap();
    let many = |n: usize| format!("const p = Actor.pipe({});", vec!["B()"; n].join(", "));
    parse_int(&with(&many(16))).unwrap();
    for (expected, pipe) in [
        ("HDL_PIPE_STAGE", "const p = Actor.pipe();".to_string()),
        ("HDL_PIPE_STAGE", many(1)),
        ("HDL_PIPE_STAGE", many(17)),
        ("HDL_PIPE_STAGE", "const p = Actor.pipe(A(1), B());".into()),
        ("HDL_PIPE_STAGE", "const p = Actor.pipe(A(), C());".into()),
        (
            "HDL_PIPE_STAGE",
            "const p = Actor.pipe(A(), Actor.pipe(B(), B()));".into(),
        ),
        // `B` emits `Other`, and `A` receives `Item`.
        ("HDL_MISMATCH", "const p = Actor.pipe(B(), A());".into()),
        ("HDL_UNBOUND", "const p = Actor.pipe(A(), D());".into()),
        ("HDL_UNBOUND", "const p = Actor.pipe(A(), next());".into()),
        ("HDL_DUPLICATE", "const B = Actor.pipe(B(), B());".into()),
        (
            "HDL_DUPLICATE",
            "const A_turn = Actor.pipe(B(), B());".into(),
        ),
        (
            "HDL_RESERVED",
            "const module = Actor.pipe(B(), B());".into(),
        ),
        ("HDL_SYNTAX", "const p = 7;".into()),
        ("HDL_SYNTAX", "const p = Actor.connect(A(), B());".into()),
        (
            "HDL_SYNTAX",
            "const p = Actor.pipe(A(), B()).start();".into(),
        ),
    ] {
        assert_eq!(code(&with(&pipe)), expected, "{pipe}");
    }
}
