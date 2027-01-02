//! Turns of several clock cycles: what is accepted, how many cycles a turn
//! needs, and that dividing a turn does not change what it does.
//! `tests/circt.rs` proves the clocked behavior.

use atto_hdl::int_hir::{Emitted, EvalError, Library, Ty, Value};
use atto_hdl::steps::{Node, Op};
use atto_hdl::{compile_int, parse_int, Emit};

fn code(source: &str) -> &'static str {
    parse_int(source).expect_err(source).code
}

/// An actor that answers `expr`, over the fields `a` and `b` and its last answer.
fn scaler(attributes: &str, ty: &str, expr: &str) -> String {
    format!(
        "define class Scale implements UnaryRequest<{ty}> as val {ty} a; val {ty} b; end
         {attributes}
         define serial actor Scaler as
           state {{ let {ty} last: 0 }}
           receive(ActorMail<Scale> mail): void ::
             mail.respond_with(self.handle_state(critical-write |s| -> {{
               val {ty} a = mail.value.a;
               val {ty} b = mail.value.b;
               s.last = {expr};
               return s.last;
             }})).or_throw();
           end
         end"
    )
}

fn cycles(n: u32) -> String {
    format!("#[mailbox_capacity(2), turn_cycles({n})]")
}

#[test]
fn turn_cycles_is_an_actor_attribute() {
    let declared = |attributes: &str| {
        let library = parse_int(&scaler(attributes, "int", "a + b"));
        library
            .unwrap_or_else(|e| panic!("{attributes}: {e}"))
            .actors()[0]
            .cycles
    };
    for (attributes, expected) in [
        ("#[mailbox_capacity(2)]", 1),
        ("#[mailbox_capacity(2), turn_cycles(1)]", 1),
        ("#[mailbox_capacity(2), turn_cycles(80)]", 80),
        ("#[turn_cycles(1024), mailbox_capacity(2)]", 1024),
        ("#[mailbox_capacity(2)] #[turn_cycles(3)]", 3),
    ] {
        assert_eq!(declared(attributes), expected, "{attributes}");
    }
    for (expected, attributes) in [
        ("HDL_TURN_CYCLES", "#[mailbox_capacity(2), turn_cycles(0)]"),
        (
            "HDL_TURN_CYCLES",
            "#[mailbox_capacity(2), turn_cycles(1025)]",
        ),
        ("HDL_TURN_CYCLES", "#[mailbox_capacity(2), turn_cycles(n)]"),
        (
            "HDL_ATTRIBUTE",
            "#[mailbox_capacity(2), turn_cycles(2), turn_cycles(2)]",
        ),
        ("HDL_ATTRIBUTE", "#[mailbox_capacity(2), cycles(2)]"),
        ("HDL_ATTRIBUTE", "#[mailbox_capacity(2),]"),
        ("HDL_MAILBOX_CAPACITY", "#[turn_cycles(2)]"),
        (
            "HDL_MAILBOX_CAPACITY",
            "#[mailbox_capacity(0), turn_cycles(2)]",
        ),
    ] {
        assert_eq!(
            code(&scaler(attributes, "int", "a + b")),
            expected,
            "{attributes}"
        );
    }
    let class = "#[turn_cycles(2)] define class A implements UnaryRequest<int> as val int a; end";
    assert_eq!(code(class), "HDL_ACTOR_UNSUPPORTED");
}

#[test]
fn one_cycle_is_the_default() {
    for emit in [Emit::SystemVerilog, Emit::Mlir] {
        let compile = |attributes| compile_int(&scaler(attributes, "int", "a + b"), emit).unwrap();
        let default = compile("#[mailbox_capacity(2)]");
        assert_eq!(default, compile("#[mailbox_capacity(2), turn_cycles(1)]"));
        assert!(!default.contains("step"), "{default}");
        assert_ne!(default, compile("#[mailbox_capacity(2), turn_cycles(2)]"));
    }
}

#[test]
fn a_turn_says_how_many_cycles_it_needs() {
    for (ty, expr, needs) in [
        ("u16", "a * b", 1),
        ("int", "a + b", 1),
        ("int", "1000 * 1000 + a", 1),
        ("i32", "a * b", 2),
        ("u32", "a * b + s.last", 2),
        ("u32", "a * 10", 2),
        ("i64", "a * b", 4),
        ("u64", "a * b", 4),
        // Side by side, and one after the other.
        ("i32", "a * a + b * b", 2),
        ("i32", "a * b * s.last", 4),
        ("i64", "if a * b > 9 then a * 3 else b fi", 4),
        ("i64", "(a * b + 1) * b", 8),
        ("int", "Integer.div_trunc(1000, 7) + a", 1),
        ("i8", "Integer.div_trunc(a, b)", 4),
        ("u16", "Integer.div_trunc(a, b) + b", 9),
        ("i32", "Integer.div_trunc(a, 10)", 17),
        ("u8", "Integer.div_trunc(Integer.div_trunc(a, b), 3)", 8),
        ("u8", "Integer.div_trunc(a, Integer.div_trunc(b, 3))", 8),
        ("int", "Integer.div_trunc(10, true ? 2 : 1) + a", 1),
        ("int", "(true ? 1000 : 1) * 3 + a", 1),
        ("int", "Integer.div_trunc(a, b) + Integer.rem(a, b)", 66),
        ("int", "Integer.div_trunc(a, b) * b + Integer.rem(a, b)", 70),
    ] {
        let source = |n| scaler(&cycles(n), ty, expr);
        for n in [needs, needs + 1, 100] {
            parse_int(&source(n)).unwrap_or_else(|e| panic!("{ty} {expr} in {n}: {e}"));
        }
        if needs > 1 {
            let error = parse_int(&source(needs - 1)).expect_err(expr);
            assert_eq!(error.code, "HDL_TURN_CYCLES", "{ty} {expr}");
            let wanted = format!("at least turn_cycles({needs})");
            assert!(error.to_string().contains(&wanted), "{ty} {expr}: {error}");
        }
    }
}

/// The advice must be possible to follow.
#[test]
fn a_turn_can_need_more_than_the_maximum() {
    // `n` products of 64 bits, each of which uses the one before.
    let error = |n: usize| {
        let calls: String = (1..n / 10)
            .map(|k| format!("fnc f{k}(int x): int {{ return f{}(x)TEN; }} ", k - 1))
            .collect();
        let first = "fnc f0(int x): int { return xTEN; } ";
        let functions = (first.to_string() + &calls).replace("TEN", &" * x".repeat(10));
        let actor = scaler(&cycles(1), "int", &format!("f{}(a)", n / 10 - 1));
        parse_int(&(functions + &actor))
            .expect_err("too slow")
            .to_string()
    };
    let possible = error(250);
    assert!(
        possible.contains("at least turn_cycles(1000)"),
        "{possible}"
    );
    let impossible = error(260);
    for part in ["HDL_TURN_CYCLES", "needs 1040 cycles", "1024", "pipeline"] {
        assert!(impossible.contains(part), "{impossible}");
    }
}

/// A function that needs several cycles has no clock, so it has no module of
/// its own: it becomes part of every turn that calls it.
#[test]
fn slow_functions_belong_to_turns() {
    let functions = "fnc square(i32 x): i32 { return x * x; }
                     fnc sum(i32 x, i32 y): i32 { return square(x) + square(y); }
                     fnc next(i32 x): i32 { return x + 1; } ";
    assert_eq!(code(functions), "HDL_MULTIPLY_WIDTH");
    let actor = |n, expr: &str| format!("{functions}{}", scaler(&cycles(n), "i32", expr));
    // `square` has a caller, but no turn reaches it.
    assert_eq!(code(&actor(2, "next(a)")), "HDL_MULTIPLY_WIDTH");
    assert_eq!(code(&actor(1, "sum(a, b)")), "HDL_TURN_CYCLES");
    assert_eq!(code(&actor(4, "square(square(a))")), "HDL_MULTIPLY_WIDTH");
    for emit in [Emit::SystemVerilog, Emit::Mlir] {
        let out = compile_int(&actor(3, "sum(a, next(b))"), emit).unwrap();
        for (module, expected) in [("square", false), ("sum", false), ("next", true)] {
            assert_eq!(
                out.contains(&format!("ores_{module}(")),
                expected,
                "{module}\n{out}"
            );
        }
    }
}

/// What the two division functions accept.
#[test]
fn whole_number_division() {
    let accepted = [
        ("i8", "Integer.div_trunc(a, b)"),
        ("u64", "Integer.div_trunc(a, 10)"),
        ("u8", "Integer.div_trunc(200, b)"),
        ("u8", "a + Integer.div_trunc(200, 3)"),
        ("int", "Integer.rem(a, b,)"),
        ("int", "Integer.rem(-7, 2) + a"),
        // Faults when it runs, like any other zero divisor.
        ("int", "Integer.div_trunc(a, 0)"),
    ];
    for (ty, expr) in accepted {
        let source = scaler(&cycles(1024), ty, expr);
        parse_int(&source).unwrap_or_else(|e| panic!("{ty} {expr}: {e}"));
    }
    for (ty, expr, wanted) in [
        ("int", "a / b", "HDL_TOKEN"),
        ("int", "Integer.mod(a, b)", "HDL_CALL_UNSUPPORTED"),
        ("int", "Integer.div_trunc(a)", "HDL_SYNTAX"),
        ("int", "Integer.div_trunc(a, b, a)", "HDL_SYNTAX"),
        ("int", "Integer.div_trunc(a, a == b)", "HDL_MISMATCH"),
        // `rem` is only for `int`.
        ("i32", "Integer.rem(a, b)", "HDL_MISMATCH"),
        ("u8", "Integer.rem(7, 2)", "HDL_MISMATCH"),
        ("u8", "Integer.div_trunc(a, 256)", "HDL_LITERAL_RANGE"),
        ("int", "Integer.div_trunc(1, 0)", "HDL_DIVIDE_BY_ZERO"),
        ("int", "Integer.rem(1, 0)", "HDL_DIVIDE_BY_ZERO"),
        ("int", "Integer.rem(1, 2 > 1 ? 0 : 1)", "HDL_DIVIDE_BY_ZERO"),
        ("i8", "Integer.div_trunc(-128, -1)", "HDL_CONSTANT_OVERFLOW"),
    ] {
        let source = scaler(&cycles(1024), ty, expr);
        assert_eq!(code(&source), wanted, "{ty} {expr}");
    }
    let function = "fnc half(u8 x): u8 { return Integer.div_trunc(x, 2); } ";
    assert_eq!(code(function), "HDL_DIVIDE_CYCLES");
    // Constants need no circuit, in a conditional either.
    let constant = "fnc f(int a): int {
        const int k = Integer.div_trunc(10, true ? 2 : 1);
        const int m = (true ? 1000 : 1) * 3;
        return a + k + m;
    }";
    let plain = "fnc f(int a): int { return a + 5 + 3000; }";
    let [constant, plain] = [constant, plain].map(|s| compile_int(s, Emit::SystemVerilog).unwrap());
    assert_eq!(constant, plain);
    let zero = "fnc f(int a): int { const k = Integer.div_trunc(10, true ? 0 : 1); return a + k; }";
    assert_eq!(code(zero), "HDL_DIVIDE_BY_ZERO");
    // A quotient that nothing uses takes its time too.
    let unused = scaler(&cycles(1), "u8", "a").replace(
        "s.last = a;",
        "val u8 q = Integer.div_trunc(a, b); s.last = a;",
    );
    assert_eq!(code(&unused), "HDL_TURN_CYCLES");
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Half of the values are near a limit or zero; the others have any length.
    fn value(&mut self, ty: Ty) -> Value {
        let Ty::Int(ty) = ty else {
            return Value::Bool(self.next() % 2 == 1);
        };
        let near = [ty.min(), 0, ty.max()][(self.next() % 3) as usize];
        let v = near + i128::from(self.next() % 7) - 3;
        if self.next().is_multiple_of(2) && ty.contains(v) {
            return Value::Int(ty, v);
        }
        let v = self.next() >> (self.next() % 64);
        let v = if ty.signed {
            i128::from(v as i64 >> (64 - ty.bits))
        } else {
            i128::from(v) & ty.max()
        };
        Value::Int(ty, v)
    }
}

fn bits(v: Value) -> u128 {
    match v {
        Value::Int(ty, v) => v as u128 & (u128::MAX >> (128 - ty.bits)),
        Value::Bool(v) => v.into(),
    }
}

/// What leaves the actor and its new state, from the reference evaluator.
fn expected(library: &Library, state: &[Value], message: &[Value]) -> Result<Vec<u128>, EvalError> {
    let actor = &library.actors()[0];
    let values: Vec<Value> = match &actor.emission {
        None => {
            let turn = library.evaluate_turn(&actor.name, state, message);
            let (reply, state) = turn.unwrap()?;
            std::iter::once(reply).chain(state).collect()
        }
        Some(e) => {
            let turn = library.evaluate_emission(&actor.name, state, message);
            let (fields, state): Emitted = turn.unwrap()?;
            let emits = Value::Bool(fields.is_some());
            let none = || e.message.iter().map(|p| p.ty.zero()).collect();
            let fields = fields.unwrap_or_else(none);
            std::iter::once(emits).chain(fields).chain(state).collect()
        }
    };
    Ok(values.into_iter().map(bits).collect())
}

/// Dividing a turn changes nothing but its length, whatever its registers hold
/// when it begins.
#[test]
fn divided_turns_match_the_evaluator() {
    let calls = "fnc area(i32 w, i32 h): i32 { return w * h; }
                 fnc clamp(i32 x, i32 top): i32 { if x > top { return top; } return x; } ";
    let emitting =
        "define class In implements OneWayMessage as val u32 a; val i8 b; val bool c; end
         define class Out implements OneWayMessage as val u32 x; val bool odd; end
         #[mailbox_capacity(1), turn_cycles(N)]
         define serial actor Filter receives In emits Out as
           state { let u32 sum: 5; let i8 low: 0; }
           receive(ActorMail<In> mail): void ::
             val sum = self.handle_state(critical-write |s| -> {
               val u32 none = 7;
               s.sum = s.sum * mail.value.a;
               if mail.value.b < s.low { s.low = mail.value.b - 1; return none; }
               return s.sum - 1;
             });
             if mail.value.c and sum != 7 { emit(Out(sum * 2, odd: mail.value.b == 1)); }
           end
         end";
    let mut sources = vec![emitting.to_string()];
    for (ty, expr) in [
        ("int", "s.last + a - b"),
        ("i64", "a * b - s.last"),
        ("u64", "a * b + s.last"),
        ("u64", "if a > b or a * b == 0 then a - b else b - a fi"),
        ("i32", "a * b"),
        ("u32", "a * (b + 1) - s.last * 3"),
        ("i32", "clamp(area(a, b), top: 1000) + area(a, h: 2)"),
        ("i8", "if a >= b and a * b <= 100 then -a else a + b * 2 fi"),
        ("u16", "(a != b ? a * b : 3) * (b - 1)"),
        ("i32", "((a as int) * (b as int) - (s.last as int)) as i32"),
        ("u8", "((a as i16) - (b as i16)) as u8"),
        ("int", "((a as i32) as u16) as int"),
        ("u64", "((a as int) - (b as int)) as u64"),
        ("i8", "Integer.div_trunc(a, b) - s.last"),
        (
            "u8",
            "Integer.div_trunc(a, b) + Integer.div_trunc(s.last, 3)",
        ),
        (
            "i32",
            "if b == 0 then a else Integer.div_trunc(a, b) fi * 3",
        ),
        ("u64", "Integer.div_trunc(a, b)"),
        ("int", "Integer.rem(a, b)"),
        (
            "int",
            "Integer.div_trunc(a, b) * b + Integer.rem(a, b) - s.last",
        ),
    ] {
        let calls = if expr.contains("area") { calls } else { "" };
        let actor = scaler("#[mailbox_capacity(1), turn_cycles(N)]", ty, expr);
        // The same with values that nothing uses, which take longer than the reply.
        let unused = actor.replace(
            "return s.last;",
            "val bool x0 = s.last < a;
             val bool x1 = (if x0 then s.last else b fi) < a;
             val bool x2 = (if x1 then s.last else b fi) < a;
             return s.last;",
        );
        assert_ne!(actor, unused);
        sources.push(format!("{calls}{actor}"));
        sources.push(format!("{calls}{unused}"));
    }
    std::thread::scope(|scope| {
        for source in &sources {
            scope.spawn(move || check_divisions(source));
        }
    });
}

fn check_divisions(source: &str) {
    let mut random = Random(1);
    let (mut faults, mut turns, mut divided) = (0, 0, 0);
    for n in [2, 3, 4, 5, 6, 7, 9, 12, 18, 40, 66, 70, 100, 150, 1024] {
        let source = source.replace("turn_cycles(N)", &format!("turn_cycles({n})"));
        let library = match parse_int(&source) {
            Ok(library) => library,
            Err(e) => {
                let message = e.to_string();
                let needs = message.split_once("at least turn_cycles(");
                let needs = needs.and_then(|(_, rest)| rest.split_once(')')?.0.parse().ok());
                assert!(
                    needs.is_some_and(|needs: u32| n < needs),
                    "{n}: {e}\n{source}"
                );
                continue;
            }
        };
        let actor = &library.actors()[0];
        let steps = actor.steps.as_ref().expect("more than one cycle");
        assert!(steps.last() <= n, "{} steps in {n} cycles", steps.last());
        divided += usize::from(steps.last() > 1);
        // Every value is used, and none before it is there.
        for (id, node) in steps.nodes.iter().enumerate() {
            let used = |n: &Node| n.op.operands().contains(&id);
            let shown = steps.outputs.iter().any(|&(_, output)| output == id);
            assert!(shown || steps.nodes.iter().any(used), "{node:?}");
            for id in node.op.operands() {
                assert!(steps.nodes[id].step <= node.step, "{node:?}");
            }
        }
        let turns_here = match n {
            0..=18 => 400,
            19..=150 => 100,
            _ => 20,
        };
        for k in 0..turns_here {
            let mut message: Vec<Value> =
                actor.message.iter().map(|p| random.value(p.ty)).collect();
            // Random values are rarely zero, the divisor that faults.
            if let (0, Some(Value::Int(_, last))) = (k % 10, message.last_mut()) {
                *last = 0;
            }
            let state = actor.state.iter().map(|s| s.initial.ty());
            let state: Vec<Value> = state.map(|ty| random.value(ty)).collect();
            let want = expected(&library, &state, &message);
            let junk = || u128::from(random.next()) << 64 | u128::from(random.next());
            let got = steps.turn(actor, &state, &message, junk);
            assert_eq!(got, want, "{n} cycles, {state:?} {message:?}\n{source}");
            faults += usize::from(want.is_err());
            turns += 1;
        }
    }
    assert!(divided > 3, "{divided} divisions\n{source}");
    assert!(
        faults > turns / 50 && faults < turns * 49 / 50,
        "{faults} of {turns}\n{source}"
    );
}

/// A longer turn is divided more finely, and the same source always gives the
/// same hardware.
#[test]
fn more_cycles_make_shorter_steps() {
    let fields: String = (0..8).map(|k| format!("val int a{k}; ")).collect();
    let sum: Vec<String> = (0..8).map(|k| format!("mail.value.a{k}")).collect();
    let source = |n| {
        let body = format!("s.last + {}", sum.join(" + "));
        let source = scaler(&cycles(n), "int", &body);
        source.replace(
            "val int a; val int b;",
            &format!("val int a; val int b; {fields}"),
        )
    };
    // The most additions that follow one another in any step.
    let longest = |n| {
        let library = parse_int(&source(n)).unwrap();
        let nodes = &library.actors()[0].steps.as_ref().unwrap().nodes;
        let adds = |step| {
            nodes
                .iter()
                .filter(move |n| n.step == step && n.width == 65)
        };
        let adds = (1..=n).map(|step| adds(step).filter(|n| matches!(n.op, Op::Add(..))).count());
        adds.max().unwrap()
    };
    let found = [2, 4, 8].map(longest);
    assert!(found.is_sorted_by(|a, b| a > b), "{found:?}");
    for emit in [Emit::SystemVerilog, Emit::Mlir] {
        let compile = || compile_int(&source(4), emit).unwrap();
        assert_eq!(compile(), compile());
    }
}
