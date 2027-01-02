//! Parser for the `int` profile: functions and serial actors over integers
//! and `bool`, each returning on every path. The JavaScript reference has no
//! such profile, so nothing here affects parity.

use super::lexer::{Token, EOF};
use super::parser::{is_ident, rtl_ident};
use crate::error::{fail, Fail};
use crate::hir::MAX_EXPR_DEPTH;
use crate::int_hir::{
    Actor, ArithOp, CmpOp, Emission, Expr, Function, IntTy, Library, LogicOp, Param, Pipeline,
    StateField, Turn, Ty, Value, MAX_MULTIPLY_BITS,
};
use crate::steps::{self, Refused};
use std::cell::Cell;

const MAX_PARAMS: usize = 16;
const MAX_EXPR_NODES: usize = 1024;
/// Words that are part of the expression or type grammar, never names.
/// Type names are never variable names either.
const KEYWORDS: &[&str] = &[
    "true",
    "false",
    "and",
    "or",
    "xor",
    "if",
    "ifnot",
    "unless",
    "then",
    "elif",
    "else",
    "fi",
    "do",
    "val",
    "const",
    "let",
    "var",
    "mut",
    "final",
    "void",
    "return",
    "fnc",
    "pub",
    "use",
    "namespace",
];

/// Every spelling in atto-spec `contracts/primitive-type-naming-v1.json` of the
/// types supported here.
fn type_named(name: &str) -> Option<Ty> {
    Some(Ty::Int(match name {
        "bool" | "boolean" => return Some(Ty::Bool),
        "int" | "i64" | "int64" => IntTy::INT,
        "i8" | "int8" => IntTy::signed(8),
        "i16" | "int16" => IntTy::signed(16),
        "i32" | "int32" => IntTy::signed(32),
        "u8" | "uint8" => IntTy::unsigned(8),
        "u16" | "uint16" => IntTy::unsigned(16),
        "u32" | "uint32" => IntTy::unsigned(32),
        "u64" | "uint64" | "uint" => IntTy::unsigned(64),
        _ => return None,
    }))
}

/// Bounds on the hardware that calls can multiply into.
const MAX_CALL_DEPTH: usize = 64;
const MAX_INSTANCES: usize = 4096;
/// Every queued message is held in registers.
const MAX_MAILBOX: usize = 64;
const MAX_STAGES: usize = 16;
const MAX_TURN_CYCLES: u32 = 1024;

/// Where an operation is that takes several cycles, and which one it is.
type Slow = (usize, ArithOp);

/// `define class Add implements UnaryRequest<int> as val int amount; end`
struct Message {
    name: String,
    fields: Vec<Param>,
    /// `None` for a `OneWayMessage`, which has no reply.
    reply: Option<Ty>,
}

/// `define const totals = Actor.pipe(Doubler(), Totals());`
struct Pipe {
    name: String,
    /// Position and name of each actor.
    stages: Vec<(usize, String)>,
}

/// An actor whose `handle_state` callback is not parsed yet.
struct ActorHeader {
    name: String,
    at: usize,
    capacity: usize,
    cycles: u32,
    state: Vec<StateField>,
    /// Name of the `receive` parameter, and its message class.
    mail: String,
    message: (usize, String),
    /// Declared `unary`.
    unary: bool,
    /// Position and name of the message class it emits, if it does.
    emits: Option<(usize, String)>,
    /// `val` that holds the result of `handle_state`, if there is one.
    answer: Option<Answer>,
    /// First token of the argument of `handle_state`, if it is used.
    body: Option<usize>,
    /// First token of the statements that emit, or that answer without
    /// `handle_state`.
    statements: usize,
}

struct Answer {
    at: usize,
    name: String,
    ty: Option<Ty>,
}

/// A declared header. Bodies are parsed once every header is known, so
/// functions may be called before they are declared.
struct Signature {
    name: String,
    params: Vec<Param>,
    returns: Ty,
    /// First token after the opening brace.
    body: usize,
}

struct Parser<'a> {
    ts: &'a [Token],
    i: usize,
    signatures: &'a [Signature],
    params: &'a [Param],
    /// What `return` gives back.
    returns: Ty,
    nodes: usize,
    /// Variables in scope, innermost last.
    locals: Vec<(String, Binding)>,
    /// Set inside `receive`.
    actor: Option<Scope<'a>>,
    /// What the last statement on every path does.
    ending: Ending<'a>,
    /// The first operation that is too slow for one cycle.
    slow: Cell<Option<Slow>>,
}

#[derive(Clone, Copy)]
enum Ending<'a> {
    Return,
    /// Emit a message of this class, or nothing.
    Emit(&'a Message),
    /// Answer a message of this class.
    Answer(&'a Message),
}

struct Scope<'a> {
    mail: &'a str,
    message: &'a Message,
    /// The callback parameter; empty outside `handle_state`.
    alias: String,
    writable: bool,
    /// The current value of each field.
    state: Vec<(String, Expr)>,
    /// Assignments so far, which name the variables holding new values.
    writes: usize,
}

/// Whether `self.handle_state` or `handle_state` comes next.
fn calls_state<'a>(mut words: impl Iterator<Item = &'a str>) -> bool {
    match words.next() {
        Some("self") => words.next() == Some(".") && words.next() == Some("handle_state"),
        first => first == Some("handle_state"),
    }
}

/// What both conditionals in expressions and in statements are built from.
trait Branch {
    fn ty(&self) -> Ty;
    fn bind(name: String, value: Expr, body: Self) -> Self;
    fn choose(cond: Expr, yes: Self, no: Self) -> Self;
}

impl Branch for Expr {
    fn ty(&self) -> Ty {
        Expr::ty(self)
    }
    fn bind(name: String, value: Expr, body: Self) -> Self {
        Expr::Let {
            name,
            value: Box::new(value),
            body: Box::new(body),
        }
    }
    fn choose(cond: Expr, yes: Self, no: Self) -> Self {
        Expr::If {
            cond: Box::new(cond),
            yes: Box::new(yes),
            no: Box::new(no),
        }
    }
}

impl Branch for Turn {
    fn ty(&self) -> Ty {
        Turn::ty(self)
    }
    fn bind(name: String, value: Expr, body: Self) -> Self {
        Turn::Let {
            name,
            value,
            body: Box::new(body),
        }
    }
    fn choose(cond: Expr, yes: Self, no: Self) -> Self {
        Turn::If {
            cond,
            yes: Box::new(yes),
            no: Box::new(no),
        }
    }
}

enum Binding {
    /// Known at compile time, so uses are replaced by the value.
    Constant(Value),
    Runtime(Ty),
}

impl<'a> Parser<'a> {
    fn at(ts: &'a [Token], i: usize) -> Self {
        Parser {
            ts,
            i,
            signatures: &[],
            params: &[],
            returns: Ty::Bool,
            nodes: 0,
            locals: Vec::new(),
            actor: None,
            ending: Ending::Return,
            slow: Cell::new(None),
        }
    }
}

pub(crate) fn parse_library(ts: &[Token]) -> Result<Library, Fail> {
    let mut p = Parser::at(ts, 0);
    let has_namespace = p.is("use");
    if has_namespace {
        p.take();
        p.expect("namespace")?;
        p.ident()?;
        p.expect(";")?;
    }
    let mut signatures: Vec<Signature> = Vec::new();
    let mut messages: Vec<Message> = Vec::new();
    let mut headers: Vec<ActorHeader> = Vec::new();
    let mut pipes: Vec<Pipe> = Vec::new();
    // Names of generated modules, and of message classes.
    let mut names: Vec<String> = Vec::new();
    loop {
        if p.is("use") || p.is("namespace") {
            return fail(
                if has_namespace {
                    "HDL_NAMESPACE_DUPLICATE"
                } else {
                    "HDL_NAMESPACE_HEADER_ORDER"
                },
                p.peek().at,
                "namespace header must occur once before all declarations",
            );
        }
        if p.is(EOF) && !(signatures.is_empty() && headers.is_empty()) {
            break;
        }
        let at = p.peek().at;
        let first = names.len();
        let public = p.is("pub") && (p.next_is("define") || p.next_is("const"));
        if p.is("#") || p.is("define") || p.is("const") || public {
            match p.definition()? {
                Definition::Message(m) => {
                    names.push(m.name.clone());
                    messages.push(m);
                }
                Definition::Actor(a) => {
                    names.push(a.name.clone());
                    names.push(format!("{}_turn", a.name));
                    headers.push(a);
                }
                Definition::Pipe(pipe) => {
                    names.push(pipe.name.clone());
                    pipes.push(pipe);
                }
            }
        } else {
            let f = p.signature()?;
            names.push(f.name.clone());
            signatures.push(f);
            p.skip("{", "}")?;
        }
        for k in first..names.len() {
            if names[..k].contains(&names[k]) {
                return fail("HDL_DUPLICATE", at, format!("duplicate name {}", names[k]));
            }
        }
    }
    let mut functions = Vec::new();
    // Where each function first needs several cycles, by itself.
    let mut slow_parts = Vec::new();
    for f in &signatures {
        let mut p = Parser::at(ts, f.body);
        (p.signatures, p.params, p.returns) = (&signatures, &f.params, f.returns);
        let at = p.peek().at;
        let body = p.block(0)?.into_expr();
        p.expect("}")?;
        if body.ty() != f.returns {
            let detail = format!("fnc {} returns {}", f.name, spell(f.returns));
            return fail("HDL_RETURN_TYPE", at, detail);
        }
        if body.depth() > MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", at, "constructed expression AST depth limit");
        }
        slow_parts.push(p.slow.get());
        functions.push(Function {
            needs_cycles: false, // set by `link`
            name: f.name.clone(),
            params: f.params.clone(),
            body,
        });
    }
    let sizes = link(&mut functions, &mut slow_parts, |k| {
        ts[signatures[k].body].at
    })?;
    let pipelines = connect(pipes, &headers)?;
    let mut actors = Vec::new();
    let mut called = vec![false; functions.len()];
    for h in headers {
        let (message, emits) = roles(&h, &messages)?;
        let parser = |i| {
            let mut p = Parser::at(ts, i);
            p.signatures = &signatures;
            p
        };
        let mut slow = false;
        let (mut turn, nodes) = match h.body {
            Some(body) => {
                let mut p = parser(body);
                let turn = p.handler(&h, message)?;
                slow |= p.slow.get().is_some();
                (turn, p.nodes)
            }
            None if emits.is_none() => {
                let mut p = parser(h.statements);
                let turn = p.direct_answer(&h, message)?;
                slow |= p.slow.get().is_some();
                (turn, p.nodes)
            }
            None => {
                // No result to use, and the state stays as it is.
                let nothing = Expr::Const(Value::Bool(false));
                let state = h.state.iter().map(current);
                (
                    Turn::Done(std::iter::once(nothing).chain(state).collect()),
                    0,
                )
            }
        };
        let mut emission = None;
        if let Some(emits) = emits {
            let mut p = parser(h.statements);
            p.nodes = nodes;
            emission = Some(Emission {
                result: h.answer.as_ref().map(|a| a.name.clone()),
                message: emits.fields.clone(),
                body: p.emission(&h, message, emits, turn.ty())?,
            });
            slow |= p.slow.get().is_some();
        }
        let bodies = || [Some(&turn), emission.as_ref().map(|e| &e.body)];
        if bodies()
            .into_iter()
            .flatten()
            .any(|t| t.depth() > MAX_EXPR_DEPTH)
        {
            return fail("HDL_DEPTH", h.at, "constructed expression AST depth limit");
        }
        let mut instances = 0;
        for t in [Some(&mut turn), emission.as_mut().map(|e| &mut e.body)] {
            let Some(t) = t else { continue };
            t.for_each_call(&mut |name, flag| {
                let k = functions.iter().position(|f| f.name == name);
                let k = k.expect("bound call");
                *flag = functions[k].body.may_fault();
                slow |= slow_parts[k].is_some();
                called[k] = true;
                instances += sizes[k] + 1;
            });
        }
        if instances > MAX_INSTANCES {
            return fail("HDL_CALL_LIMIT", h.at, "too many nested call instances");
        }
        let mut actor = Actor {
            name: h.name,
            capacity: h.capacity,
            cycles: h.cycles,
            steps: None,
            message: message.fields.clone(),
            state: h.state,
            turn,
            emission,
        };
        // A turn of one cycle needs no steps, and everything fits in it except
        // wide multiplication and division.
        if slow || actor.cycles > 1 {
            actor.steps = match steps::divide(&actor, &functions, actor.cycles) {
                Ok(steps) => Some(steps),
                Err(Refused::TooLarge) => {
                    return fail("HDL_CALL_LIMIT", h.at, "the turn is too large to divide");
                }
                Err(Refused::Needs(n)) => {
                    let detail = if n > MAX_TURN_CYCLES {
                        format!(
                            "this turn needs {n} cycles, but the most is {MAX_TURN_CYCLES}; \
                             divide its work over the actors of a pipeline"
                        )
                    } else {
                        format!("this turn needs at least turn_cycles({n})")
                    };
                    return fail("HDL_TURN_CYCLES", h.at, detail);
                }
            };
        }
        actors.push(actor);
    }
    // What a called function calls is called too.
    let mut found: Vec<usize> = (0..called.len()).filter(|&k| called[k]).collect();
    while let Some(k) = found.pop() {
        functions[k].body.for_each_call(&mut |name, _| {
            let callee = signatures.iter().position(|f| f.name == name);
            let callee = callee.expect("bound call");
            if !called[callee] {
                called[callee] = true;
                found.push(callee);
            }
        });
    }
    let mut uncalled = (0..functions.len()).filter(|&k| !called[k]);
    if let Some((at, op)) = uncalled.find_map(|k| slow_parts[k]) {
        let (code, what, instead) = match op {
            ArithOp::Div | ArithOp::Rem => {
                ("HDL_DIVIDE_CYCLES", "a division".to_string(), "divide")
            }
            _ => (
                "HDL_MULTIPLY_WIDTH",
                format!("a multiplication of more than {MAX_MULTIPLY_BITS} bits"),
                "multiply",
            ),
        };
        let detail = format!(
            "{what} takes several clock cycles; call this function from an actor with \
             turn_cycles(n), or {instead} constants"
        );
        return fail(code, at, detail);
    }
    Ok(Library {
        functions,
        actors,
        pipelines,
    })
}

/// The class an actor receives and the class it emits. It either answers
/// requests or emits: a message without a reply has no other way out.
fn roles<'a>(
    h: &ActorHeader,
    messages: &'a [Message],
) -> Result<(&'a Message, Option<&'a Message>), Fail> {
    let find = |(at, name): &(usize, String)| match messages.iter().find(|m| m.name == *name) {
        Some(m) => Ok(m),
        None => fail(
            "HDL_UNBOUND",
            *at,
            format!("undeclared message class {name}"),
        ),
    };
    let message = find(&h.message)?;
    let Some(emits) = &h.emits else {
        if message.reply.is_none() {
            let detail = "a OneWayMessage has no reply; the actor must declare what it emits";
            return fail("HDL_MESSAGE_MODE", h.message.0, detail);
        }
        return Ok((message, None));
    };
    if h.unary || message.reply.is_some() {
        let detail = "an actor that emits must receive a OneWayMessage, which needs no reply";
        return fail("HDL_MESSAGE_MODE", h.message.0, detail);
    }
    let emitted = find(emits)?;
    if emitted.reply.is_some() {
        let detail = "an emitted message must be a OneWayMessage: nothing waits for a reply";
        return fail("HDL_MESSAGE_MODE", emits.0, detail);
    }
    Ok((message, Some(emitted)))
}

/// Check that every stage exists and emits what the next one receives. Stages
/// are in order, so a pipeline has no loops, and each mailbox has one sender.
fn connect(pipes: Vec<Pipe>, headers: &[ActorHeader]) -> Result<Vec<Pipeline>, Fail> {
    let mut pipelines = Vec::new();
    for pipe in pipes {
        let mut previous: Option<&(usize, String)> = None;
        for (at, name) in &pipe.stages {
            let Some(h) = headers.iter().find(|h| h.name == *name) else {
                return fail("HDL_UNBOUND", *at, format!("undeclared actor {name}"));
            };
            let Some(emits) = &h.emits else {
                let detail = format!("{name} answers requests; a pipeline stage must emit");
                return fail("HDL_PIPE_STAGE", *at, detail);
            };
            if let Some((_, sent)) = previous.filter(|(_, sent)| *sent != h.message.1) {
                let detail = format!("{name} receives {}, not {sent}", h.message.1);
                return fail("HDL_MISMATCH", *at, detail);
            }
            previous = Some(emits);
        }
        pipelines.push(Pipeline {
            name: pipe.name,
            stages: pipe.stages.into_iter().map(|(_, name)| name).collect(),
        });
    }
    Ok(pipelines)
}

/// The value of a state field when a turn starts.
fn current(s: &StateField) -> Expr {
    Expr::Input {
        name: format!("state_{}", s.name),
        ty: s.initial.ty(),
    }
}

/// Reject recursion, bound the instance hierarchy, and record which calls can
/// fault and which functions need several cycles, with the operation that is
/// to blame in `slow`. Callees are finished before their callers. Returns the number of
/// instances below each function.
fn link(
    functions: &mut [Function],
    slow: &mut [Option<Slow>],
    at: impl Fn(usize) -> usize,
) -> Result<Vec<usize>, Fail> {
    let names: Vec<String> = functions.iter().map(|f| f.name.clone()).collect();
    let index = |name: &str| names.iter().position(|n| n == name).expect("bound call");
    let callees: Vec<Vec<usize>> = functions
        .iter_mut()
        .map(|f| {
            let mut list = Vec::new();
            f.body.for_each_call(&mut |name, _| list.push(index(name)));
            list
        })
        .collect();
    // (call depth, instances below) of each finished function.
    let mut done: Vec<Option<(usize, usize)>> = vec![None; functions.len()];
    for _ in 0..functions.len() {
        let ready = (0..functions.len())
            .find(|&k| done[k].is_none() && callees[k].iter().all(|&c| done[c].is_some()));
        let Some(k) = ready else {
            let k = done.iter().position(Option::is_none).expect("unfinished");
            return fail(
                "HDL_RECURSION",
                at(k),
                "recursive calls have no finite combinational hardware",
            );
        };
        let below = callees[k]
            .iter()
            .map(|&c| done[c].expect("finished callee"));
        let (depth, instances) = below.fold((0, 0), |(depth, total): (usize, usize), (d, n)| {
            (depth.max(d + 1), total + n + 1)
        });
        if depth > MAX_CALL_DEPTH || instances > MAX_INSTANCES {
            return fail("HDL_CALL_LIMIT", at(k), "too many nested call instances");
        }
        done[k] = Some((depth, instances));
        let faults: Vec<bool> = functions.iter().map(|f| f.body.may_fault()).collect();
        functions[k]
            .body
            .for_each_call(&mut |name, flag| *flag = faults[index(name)]);
        slow[k] = callees[k].iter().fold(slow[k], |s, &c| s.or(slow[c]));
        functions[k].needs_cycles = slow[k].is_some();
    }
    Ok(done.into_iter().flatten().map(|(_, n)| n).collect())
}

enum Definition {
    Message(Message),
    Actor(ActorHeader),
    Pipe(Pipe),
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &'a Token {
        &self.ts[self.i]
    }
    fn is(&self, v: &str) -> bool {
        self.peek().value == v
    }
    fn take(&mut self) -> &'a Token {
        let t = &self.ts[self.i];
        // `<eof>` is never consumed past the end.
        if self.i + 1 < self.ts.len() {
            self.i += 1;
        }
        t
    }
    fn eat(&mut self, v: &str) -> bool {
        let hit = self.is(v);
        if hit {
            self.take();
        }
        hit
    }
    fn expect(&mut self, want: &str) -> Result<(), Fail> {
        let t = self.take();
        if t.value != want {
            let detail = format!("expected {}, got {}", want, t.value);
            return fail("HDL_SYNTAX", t.at, detail);
        }
        Ok(())
    }
    fn ident(&mut self) -> Result<String, Fail> {
        let t = self.take();
        if !is_ident(&t.value)
            || KEYWORDS.contains(&t.value.as_str())
            || type_named(&t.value).is_some()
        {
            return fail("HDL_IDENT", t.at, "expected identifier");
        }
        if !rtl_ident(&t.value) {
            return fail("HDL_RESERVED", t.at, "identifier reserved by RTL backend");
        }
        Ok(t.value.clone())
    }
    fn ty(&mut self) -> Result<Ty, Fail> {
        let t = self.take();
        match type_named(&t.value) {
            Some(ty) => Ok(ty),
            None => {
                let detail = format!(
                    "the int profile supports bool, int, i8 to i32 and u8 to u64, got {}",
                    t.value
                );
                fail("HDL_TYPE", t.at, detail)
            }
        }
    }

    /// Everything up to and including the opening brace.
    fn signature(&mut self) -> Result<Signature, Fail> {
        self.eat("pub");
        self.expect("fnc")?;
        let name = self.ident()?;
        let mut params = Vec::new();
        self.expect("(")?;
        if !self.is(")") {
            loop {
                self.param(&mut params)?;
                if !self.eat(",") {
                    break;
                }
            }
        }
        self.expect(")")?;
        if !self.eat("->") {
            self.expect(":")?;
        }
        let returns = self.ty()?;
        self.expect("{")?;
        Ok(Signature {
            name,
            params,
            returns,
            body: self.i,
        })
    }

    /// Skip to just after the closer of an already opened pair.
    fn skip(&mut self, open: &str, close: &str) -> Result<(), Fail> {
        let mut depth = 1;
        while depth > 0 {
            if self.is(EOF) {
                return self.expect(close);
            }
            let v = &self.take().value;
            if v == open {
                depth += 1;
            } else if v == close {
                depth -= 1;
            }
        }
        Ok(())
    }

    fn next_is(&self, v: &str) -> bool {
        self.ts.get(self.i + 1).is_some_and(|t| t.value == v)
    }

    /// `;`, which may be left out just before a closer (chapter 16).
    fn end_statement(&mut self) -> Result<(), Fail> {
        if self.is("}") || self.is("fi") || self.is("end") {
            return Ok(());
        }
        self.expect(";")
    }

    /// A message class, or a serial actor with its attribute.
    fn definition(&mut self) -> Result<Definition, Fail> {
        let (mut capacity, mut cycles) = (None, None);
        while self.is("#") {
            let at = self.take().at;
            self.expect("[")?;
            loop {
                let name = self.take();
                let known = match name.value.as_str() {
                    "mailbox_capacity" => capacity.is_none(),
                    "turn_cycles" => cycles.is_none(),
                    _ => false,
                };
                if !known {
                    let detail = "only mailbox_capacity and turn_cycles are supported, once each";
                    return fail("HDL_ATTRIBUTE", name.at, detail);
                }
                self.expect("(")?;
                let n = self.take().value.parse().unwrap_or(0);
                if name.value == "turn_cycles" {
                    if !(1..=MAX_TURN_CYCLES).contains(&n) {
                        let detail = format!("turn_cycles must be 1 to {MAX_TURN_CYCLES}");
                        return fail("HDL_TURN_CYCLES", at, detail);
                    }
                    cycles = Some(n);
                } else {
                    if !(1..=MAX_MAILBOX).contains(&(n as usize)) {
                        let detail = format!("mailbox_capacity must be 1 to {MAX_MAILBOX}");
                        return fail("HDL_MAILBOX_CAPACITY", at, detail);
                    }
                    capacity = Some(n as usize);
                }
                self.expect(")")?;
                if !self.eat(",") {
                    break;
                }
            }
            self.expect("]")?;
        }
        let attributes = capacity.is_some() || cycles.is_some();
        let public = self.eat("pub");
        if !self.is("const") {
            self.expect("define")?;
            if !public {
                self.eat("pub");
            }
        }
        if !attributes && self.eat("const") {
            return self.pipe().map(Definition::Pipe);
        }
        // `unary` says what the message class already requires.
        let mut unary = self.eat("unary");
        let kind = self.take();
        if kind.value == "class" && !attributes && !unary {
            return self.message().map(Definition::Message);
        }
        if kind.value == "actor" {
            let detail = "a hardware actor handles one message at a time: declare it serial";
            return fail("HDL_ACTOR_SERIAL", kind.at, detail);
        }
        if kind.value == "serial" && !unary {
            unary = self.eat("unary");
        }
        if kind.value != "serial" || !self.is("actor") {
            let detail = "only message classes and serial actors can be defined";
            return fail("HDL_ACTOR_UNSUPPORTED", kind.at, detail);
        }
        self.take();
        let Some(capacity) = capacity else {
            let detail = "a hardware actor needs #[mailbox_capacity(n)]";
            return fail("HDL_MAILBOX_CAPACITY", kind.at, detail);
        };
        self.actor_header(capacity, cycles.unwrap_or(1), unary)
            .map(Definition::Actor)
    }

    /// `totals = Actor.pipe(Doubler(), Totals());`, where `Totals` alone is
    /// the same as `Totals()`.
    fn pipe(&mut self) -> Result<Pipe, Fail> {
        let name = self.ident()?;
        self.expect("=")?;
        for word in ["Actor", ".", "pipe"] {
            let t = self.take();
            if t.value != word {
                let detail = "a top-level constant can only be an Actor.pipe(...)";
                return fail("HDL_SYNTAX", t.at, detail);
            }
        }
        let at = self.peek().at;
        self.expect("(")?;
        let mut stages = Vec::new();
        while !self.is(")") {
            let at = self.peek().at;
            let stage = self.ident()?;
            let plain = !self.eat("(") || self.eat(")");
            if !plain || !(self.is(",") || self.is(")")) {
                let detail = "a stage is an actor of this file, without arguments: Name()";
                return fail("HDL_PIPE_STAGE", at, detail);
            }
            stages.push((at, stage));
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        self.end_statement()?;
        if !(2..=MAX_STAGES).contains(&stages.len()) {
            let detail = format!("a pipeline has 2 to {MAX_STAGES} stages");
            return fail("HDL_PIPE_STAGE", at, detail);
        }
        Ok(Pipe { name, stages })
    }

    fn message(&mut self) -> Result<Message, Fail> {
        let name = self.ident()?;
        let mode = self.peek().at;
        let implements = self.eat("implements");
        let reply = if implements && self.eat("OneWayMessage") {
            None
        } else if implements && self.eat("UnaryRequest") && self.eat("<") {
            let reply = self.ty()?;
            self.expect(">")?;
            Some(reply)
        } else {
            let detail = "a message class must implement UnaryRequest<T>, for an integer or \
                          bool, or OneWayMessage";
            return fail("HDL_MESSAGE_MODE", mode, detail);
        };
        self.expect("as")?;
        let mut fields = Vec::new();
        while !self.eat("end") {
            let at = self.peek().at;
            if self.is("const") {
                let detail = "a const field is fixed at compile time; a message field is val";
                return fail("HDL_MESSAGE_FIELD", at, detail);
            }
            self.eat("val");
            self.param(&mut fields)?;
            // `in_valid`, `out_ready` and so on are ports of every actor.
            if fields
                .last()
                .is_some_and(|f| f.name == "valid" || f.name == "ready")
            {
                let detail = "a message field cannot be called valid or ready";
                return fail("HDL_RESERVED_NAME", at, detail);
            }
            self.end_statement()?;
        }
        Ok(Message {
            name,
            fields,
            reply,
        })
    }

    fn actor_header(
        &mut self,
        capacity: usize,
        cycles: u32,
        unary: bool,
    ) -> Result<ActorHeader, Fail> {
        let at = self.peek().at;
        let name = self.ident()?;
        let receives = match self.eat("receives") {
            true => Some(self.ident()?),
            false => None,
        };
        let mut emits = None;
        let clause = self.peek().at;
        if self.eat("emits") {
            if receives.is_none() {
                let detail = "an actor that emits must also declare what it receives";
                return fail("HDL_PIPE_STAGE", clause, detail);
            }
            emits = Some((self.peek().at, self.ident()?));
        }
        self.expect("as")?;
        let mut state = Vec::new();
        if self.eat("state") {
            self.expect("{")?;
            while !self.eat("}") {
                self.state_field(&mut state)?;
            }
        }
        if matches!(self.peek().value.as_str(), "susp" | "suspends") {
            let detail = "a hardware turn cannot suspend";
            return fail("HDL_ACTOR_SUSPENDS", self.peek().at, detail);
        }
        self.expect("receive")?;
        self.expect("(")?;
        // `ActorMail<Add> mail` or `mail: ActorMail<Add>`.
        let labelled = if self.next_is(":") {
            let mail = self.ident()?;
            self.expect(":")?;
            Some(mail)
        } else {
            None
        };
        self.expect("ActorMail")?;
        self.expect("<")?;
        let message = (self.peek().at, self.ident()?);
        if receives.is_some_and(|r| r != message.1) {
            let detail = "receive must take the message class the actor receives";
            return fail("HDL_MISMATCH", message.0, detail);
        }
        self.expect(">")?;
        let mail = match labelled {
            Some(mail) => mail,
            None => self.ident()?,
        };
        self.expect(")")?;
        if !self.eat("->") {
            self.expect(":")?;
        }
        if !self.eat("void") {
            let detail = "receive returns void and answers with mail.respond_with(...)";
            return fail("HDL_ACTOR_REPLY", self.peek().at, detail);
        }
        let close = if self.eat("{") {
            "}"
        } else {
            self.expect(":")?;
            self.expect(":")?;
            "end"
        };
        // `val x = handle_state(...); mail.respond_with(x);`, or the same
        // with the call as the argument. An actor that emits has statements
        // that may use `x` instead. Without `handle_state` there are only
        // statements.
        let mut answer = None;
        let mut body = None;
        if self.is("val") && self.binds_state() {
            self.take();
            let mut declared = None;
            if !self.next_is("=") && !self.next_is(":") {
                declared = Some(self.ty()?);
            }
            let at = self.peek().at;
            let name = self.ident()?;
            if declared.is_none() && self.eat(":") {
                declared = Some(self.ty()?);
            }
            if name == mail {
                let detail = format!("{name} is already declared; shadowing is not allowed");
                return fail("HDL_DUPLICATE", at, detail);
            }
            self.expect("=")?;
            body = Some(self.state_callback()?);
            self.expect(";")?;
            answer = Some(Answer {
                at,
                name,
                ty: declared,
            });
        }
        let statements = self.i;
        if emits.is_some() || (answer.is_none() && !self.answers_from_state(&mail)) {
            while !self.is(EOF) && !self.is("end") {
                self.take();
            }
            // Statements inside braces end with one before the actor's `end`.
            self.expect("end")?;
            if close == "end" {
                self.expect("end")?;
            }
            return Ok(ActorHeader {
                cycles,
                name,
                at,
                capacity,
                state,
                mail,
                message,
                unary,
                emits,
                answer,
                body,
                statements,
            });
        }
        for word in [mail.as_str(), ".", "respond_with", "("] {
            self.expect(word)?;
        }
        match &answer {
            Some(answer) => self.expect(&answer.name)?,
            None => body = Some(self.state_callback()?),
        }
        self.answered()?;
        self.expect(close)?;
        self.expect("end")?;
        Ok(ActorHeader {
            name,
            at,
            capacity,
            cycles,
            state,
            mail,
            message,
            unary,
            emits: None,
            answer,
            body,
            statements,
        })
    }

    /// `).or_throw();`, after the answer.
    fn answered(&mut self) -> Result<(), Fail> {
        self.expect(")")?;
        // The reply slot is reserved before the turn, so staging cannot fail,
        // but source may not ignore the `Result`.
        let after = self.peek().at;
        if !self.eat(".") {
            let detail = "respond_with returns a Result; add .or_throw()";
            return fail("HDL_RESULT_IGNORED", after, detail);
        }
        for word in ["or_throw", "(", ")"] {
            self.expect(word)?;
        }
        self.end_statement()
    }

    /// Whether `mail.respond_with(self.handle_state(...))` comes next.
    fn answers_from_state(&self, mail: &str) -> bool {
        let mut words = self.ts[self.i..].iter().map(|t| t.value.as_str());
        let call = [mail, ".", "respond_with", "("];
        call.iter().all(|w| words.next() == Some(w)) && calls_state(words)
    }

    /// Whether the `val` that comes next holds the result of `handle_state`.
    fn binds_state(&self) -> bool {
        let words = self.ts[self.i..].iter().map(|t| t.value.as_str());
        let value = words
            .take_while(|w| *w != ";" && *w != EOF)
            .skip_while(|w| *w != "=")
            .skip(1);
        calls_state(value)
    }

    /// Skip `self.handle_state(...)`; returns where its argument starts.
    fn state_callback(&mut self) -> Result<usize, Fail> {
        if self.eat("self") {
            self.expect(".")?;
        }
        self.expect("handle_state")?;
        self.expect("(")?;
        let body = self.i;
        self.skip("(", ")")?;
        Ok(body)
    }

    /// `let int total: 0`, `let int total = 0` or `let total: int = 0`.
    fn state_field(&mut self, state: &mut Vec<StateField>) -> Result<(), Fail> {
        self.expect("let")?;
        let mut fields = Vec::new();
        let at = self.peek().at;
        self.param(&mut fields)?;
        let field = fields.remove(0);
        if state.iter().any(|s| s.name == field.name) {
            return fail(
                "HDL_DUPLICATE",
                at,
                format!("duplicate field {}", field.name),
            );
        }
        if state.len() >= MAX_PARAMS {
            return fail("HDL_ARITY", at, "too many state fields");
        }
        if !self.eat(":") {
            self.expect("=")?;
        }
        let mut value = self.expression(0)?;
        self.coerce(&mut value, field.ty, at)?;
        self.end_statement()?;
        match value.constant() {
            Some(Ok(initial)) => state.push(StateField {
                name: field.name,
                initial,
            }),
            Some(Err(_)) => return fail("HDL_CONSTANT_OVERFLOW", at, OVERFLOW),
            None => {
                let detail = "a state field needs a compile-time initial value";
                return fail("HDL_CONSTANT_REQUIRED", at, detail);
            }
        }
        Ok(())
    }

    /// `critical-write |s| -> { ... }` or `critical-read |s| -> s.total`, and
    /// the closing parenthesis.
    fn handler(&mut self, h: &'a ActorHeader, message: &'a Message) -> Result<Turn, Fail> {
        let mut want = message.reply;
        let describe = |ty| match message.reply {
            Some(ty) => format!("{} is answered with {}", message.name, spell(ty)),
            None => format!("the result is declared as {}", spell(ty)),
        };
        if let Some(answer) = &h.answer {
            if self.signatures.iter().any(|f| f.name == answer.name) {
                let detail = format!(
                    "{} is already declared; shadowing is not allowed",
                    answer.name
                );
                return fail("HDL_DUPLICATE", answer.at, detail);
            }
            if let (Some(want), Some(ty)) = (want, answer.ty) {
                if ty != want {
                    return fail("HDL_MISMATCH", answer.at, describe(want));
                }
            }
            want = want.or(answer.ty);
        }
        let start = self.peek().at;
        self.expect("critical")?;
        let dash = self.peek().at;
        self.expect("-")?;
        let mode = self.take();
        if !matches!(mode.value.as_str(), "read" | "write")
            || dash != start + "critical".len()
            || mode.at != dash + 1
        {
            let detail = "expected critical-read or critical-write";
            return fail("HDL_SYNTAX", start, detail);
        }
        self.expect("|")?;
        let alias = self.ident()?;
        if alias == h.mail {
            return fail("HDL_DUPLICATE", start, format!("duplicate name {alias}"));
        }
        self.expect("|")?;
        self.expect("->")?;
        self.actor = Some(Scope {
            mail: &h.mail,
            message,
            alias,
            writable: mode.value == "write",
            state: h
                .state
                .iter()
                .map(|s| (s.name.clone(), current(s)))
                .collect(),
            writes: 0,
        });
        // Without a declared type, a literal result is an `int`.
        self.returns = want.unwrap_or(Ty::INT);
        let turn = if self.eat("{") {
            let turn = self.block(0)?;
            self.expect("}")?;
            turn
        } else {
            let mut reply = self.expression(0)?;
            self.adapt(&mut reply, self.returns, start)?;
            self.done(reply)
        };
        self.expect(")")?;
        if let Some(want) = want.filter(|want| *want != turn.ty()) {
            return fail("HDL_RETURN_TYPE", start, describe(want));
        }
        Ok(turn)
    }

    fn done(&self, reply: Expr) -> Turn {
        let state = self.actor.iter().flat_map(|a| &a.state);
        let values = state.map(|(_, e)| e.clone());
        Turn::Done(std::iter::once(reply).chain(values).collect())
    }

    /// The statements of a `receive` that answers without `handle_state`. They
    /// cannot reach the state, which stays as it is.
    fn direct_answer(&mut self, h: &'a ActorHeader, message: &'a Message) -> Result<Turn, Fail> {
        self.ending = Ending::Answer(message);
        let state = h.state.iter().map(|s| (s.name.clone(), current(s)));
        self.statements(h, message, state.collect())
    }

    /// The statements of `receive` after `handle_state`, whose result has the
    /// type `result`.
    fn emission(
        &mut self,
        h: &'a ActorHeader,
        message: &'a Message,
        emits: &'a Message,
        result: Ty,
    ) -> Result<Turn, Fail> {
        self.ending = Ending::Emit(emits);
        if let Some(answer) = &h.answer {
            self.locals
                .push((answer.name.clone(), Binding::Runtime(result)));
        }
        self.statements(h, message, Vec::new())
    }

    /// Statements outside `handle_state`, and the end of the actor.
    fn statements(
        &mut self,
        h: &'a ActorHeader,
        message: &'a Message,
        state: Vec<(String, Expr)>,
    ) -> Result<Turn, Fail> {
        self.actor = Some(Scope {
            mail: &h.mail,
            message,
            alias: String::new(),
            writable: false,
            state,
            writes: 0,
        });
        let body = self.block(0)?;
        if !self.eat("}") {
            self.expect("end")?;
        }
        self.expect("end")?;
        Ok(body)
    }

    /// `emit(Scaled(1));`, or nothing at the end of a block.
    fn emit(&mut self, message: &'a Message, d: usize) -> Result<Turn, Fail> {
        let silent = message.fields.iter().map(|f| Expr::Const(f.ty.zero()));
        if self.ends_block() {
            let no = Expr::Const(Value::Bool(false));
            return Ok(Turn::Done(std::iter::once(no).chain(silent).collect()));
        }
        if self.is("self") && self.next_is(".") {
            self.take();
            self.take();
        }
        if self.is("handle_state") {
            return fail("HDL_ACTOR_UNSUPPORTED", self.peek().at, STATE_FIRST);
        }
        self.expect("emit")?;
        self.expect("(")?;
        let name = self.take();
        if name.value != message.name || !self.is("(") {
            let detail = format!("this actor emits {0}: write emit({0}(...))", message.name);
            return fail("HDL_MISMATCH", name.at, detail);
        }
        let fields = self.arguments(name, &message.fields, d)?;
        self.expect(")")?;
        self.end_statement()?;
        if !self.ends_block() {
            let detail = "emit must be the last statement: a turn emits at most one message";
            return fail("HDL_EMIT_LIMIT", self.peek().at, detail);
        }
        let yes = Expr::Const(Value::Bool(true));
        Ok(Turn::Done(std::iter::once(yes).chain(fields).collect()))
    }

    /// `mail.respond_with(e).or_throw();`, the last statement of its path.
    fn respond(&mut self, message: &'a Message, d: usize) -> Result<Turn, Fail> {
        let at = self.peek().at;
        if self.ends_block() {
            let detail = "every path must answer with mail.respond_with(...)";
            return fail("HDL_ACTOR_REPLY", at, detail);
        }
        if self.is("return") || self.is("^") {
            let detail = "receive returns void and answers with mail.respond_with(...)";
            return fail("HDL_ACTOR_REPLY", at, detail);
        }
        if self.is("self") || self.is("handle_state") {
            return fail("HDL_ACTOR_UNSUPPORTED", at, STATE_FIRST);
        }
        let mail = self.actor.as_ref().expect("inside receive").mail;
        for word in [mail, ".", "respond_with", "("] {
            self.expect(word)?;
        }
        let want = message.reply.expect("only requests are answered");
        let at = self.peek().at;
        let mut reply = self.expression(d)?;
        self.adapt(&mut reply, want, at)?;
        if reply.ty() != want {
            let detail = format!("{} is answered with {}", message.name, spell(want));
            return fail("HDL_MISMATCH", at, detail);
        }
        self.answered()?;
        if !self.ends_block() {
            let detail = "the answer must be the last statement: a turn answers once";
            return fail("HDL_ACTOR_REPLY", self.peek().at, detail);
        }
        Ok(self.done(reply))
    }

    fn ends_block(&self) -> bool {
        matches!(
            self.peek().value.as_str(),
            "}" | "end" | "fi" | "elif" | "else"
        )
    }

    /// `s.total = e;`, if that is what comes next: the variable holding the
    /// new value.
    fn assignment(&mut self, d: usize) -> Result<Option<(String, Expr)>, Fail> {
        let is_assignment = self.actor.as_ref().is_some_and(|a| self.is(&a.alias))
            && self.next_is(".")
            && self.ts.get(self.i + 3).is_some_and(|t| t.value == "=");
        if !is_assignment {
            return Ok(None);
        }
        self.take();
        self.take();
        let field = self.take();
        self.take();
        let mut value = self.expression(d + 1)?;
        self.end_statement()?;
        self.count_node(field.at)?;
        let (k, ty) = self.field(field)?;
        self.coerce(&mut value, ty, field.at)?;
        let scope = self.actor.as_mut().expect("inside handle_state");
        if !scope.writable {
            let detail = "state is read-only inside critical-read";
            return fail("HDL_STATE_READONLY", field.at, detail);
        }
        scope.writes += 1;
        // Not a source name, so it cannot clash with one.
        let name = format!("{}.{}", field.value, scope.writes);
        scope.state[k].1 = Expr::Local {
            name: name.clone(),
            ty,
        };
        Ok(Some((name, value)))
    }

    /// Position and type of a state field.
    fn field(&self, t: &Token) -> Result<(usize, Ty), Fail> {
        let scope = self.actor.as_ref().expect("inside handle_state");
        match scope.state.iter().position(|(n, _)| *n == t.value) {
            Some(k) => Ok((k, scope.state[k].1.ty())),
            None => fail("HDL_UNBOUND", t.at, format!("no state field {}", t.value)),
        }
    }

    /// `s.total` or `mail.value.amount`, after the first name.
    fn member(&mut self, name: &str) -> Result<Option<Expr>, Fail> {
        let Some(scope) = &self.actor else {
            return Ok(None);
        };
        let (mail, message) = (scope.mail, scope.message);
        if name == scope.alias && !name.is_empty() {
            self.expect(".")?;
            let t = self.take();
            let (k, _) = self.field(t)?;
            let scope = self.actor.as_ref().expect("inside handle_state");
            return Ok(Some(scope.state[k].1.clone()));
        }
        let outside = scope.alias.is_empty();
        if outside && (name == "handle_state" || name == "self" && self.is(".")) {
            return fail("HDL_ACTOR_UNSUPPORTED", self.ts[self.i - 1].at, STATE_FIRST);
        }
        if name != mail {
            return Ok(None);
        }
        for word in [".", "value", "."] {
            self.expect(word)?;
        }
        let t = self.take();
        match message.fields.iter().find(|f| f.name == t.value) {
            Some(f) => Ok(Some(Expr::Input {
                name: format!("mail_{}", f.name),
                ty: f.ty,
            })),
            None => fail("HDL_UNBOUND", t.at, format!("no message field {}", t.value)),
        }
    }

    /// Statements that return on every path: early returns inside
    /// conditionals, then a final return.
    fn block(&mut self, d: usize) -> Result<Turn, Fail> {
        let t = self.peek();
        if d >= MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", t.at, "statement nesting limit");
        }
        if self.is_declaration() {
            let bound = self.declaration(d)?;
            self.end_statement()?;
            let body = self.block(d + 1)?;
            return Ok(bind(bound, body));
        }
        if let Some(bound) = self.assignment(d)? {
            let body = self.block(d + 1)?;
            return Ok(bind(Some(bound), body));
        }
        let prefixed = self.eat("do");
        if !prefixed && !self.is_conditional() {
            match self.ending {
                Ending::Return => {}
                Ending::Emit(message) => return self.emit(message, d),
                Ending::Answer(message) => return self.respond(message, d),
            }
            if !self.eat("^") {
                self.expect("return")?;
            }
            let at = self.peek().at;
            let mut e = self.expression(d)?;
            self.adapt(&mut e, self.returns, at)?;
            self.end_statement()?;
            return Ok(self.done(e));
        }
        // `do if c then .. fi`, `if c do .. fi` or `if c { .. } else { .. }`.
        let mut arms = Vec::new();
        let cond = self.head(d)?;
        if !prefixed && self.eat("{") {
            arms.push((t.at, cond, self.scoped(d + 1, Self::block)?));
            self.expect("}")?;
            let last = if self.eat("else") {
                self.expect("{")?;
                let e = self.scoped(d + 1, Self::block)?;
                self.expect("}")?;
                e
            } else {
                self.otherwise(d)?
            };
            return self.choose(arms, last);
        }
        let open = |p: &mut Self| {
            if prefixed {
                return p.expect("then");
            }
            p.eat(";");
            p.expect("do")
        };
        open(self)?;
        arms.push((t.at, cond, self.scoped(d + 1, Self::block)?));
        while self.is("elif") {
            let at = self.take().at;
            let cond = self.expression(d + 1)?;
            open(self)?;
            arms.push((at, cond, self.scoped(d + 1, Self::block)?));
        }
        let has_else = self.eat("else");
        let last = if has_else {
            // `else do if` is a nested prefixed conditional, not `else do`.
            let nested = self.ts.get(self.i + 1).is_some_and(|t| is_head(&t.value));
            if !prefixed && !nested {
                self.eat("do");
            }
            let e = self.scoped(d + 1, Self::block)?;
            self.expect("fi")?;
            e
        } else {
            self.expect("fi")?;
            self.otherwise(d)?
        };
        self.choose(arms, last)
    }

    /// What follows a conditional without `else`. Arms that return never get
    /// here, but arms that emit or answer would, so nothing may follow those.
    fn otherwise(&mut self, d: usize) -> Result<Turn, Fail> {
        let (code, detail) = match self.ending {
            _ if self.ends_block() => return self.block(d + 1),
            Ending::Return => return self.block(d + 1),
            Ending::Emit(_) => (
                "HDL_EMIT_LIMIT",
                "nothing may follow a conditional that emits; use else",
            ),
            Ending::Answer(_) => (
                "HDL_ACTOR_REPLY",
                "nothing may follow a conditional that answers; use else",
            ),
        };
        fail(code, self.peek().at, detail)
    }

    /// Parse a block or arm whose variables end with it.
    /// Assignments in one arm do not affect what follows another.
    fn scoped<T>(
        &mut self,
        d: usize,
        parse: fn(&mut Self, usize) -> Result<T, Fail>,
    ) -> Result<T, Fail> {
        let outer = self.locals.len();
        let state = self.actor.as_ref().map(|a| a.state.clone());
        let e = parse(self, d);
        self.locals.truncate(outer);
        if let (Some(a), Some(state)) = (&mut self.actor, state) {
            a.state = state;
        }
        e
    }

    fn is_declaration(&self) -> bool {
        let next = self.ts.get(self.i + 1).map_or("", |t| t.value.as_str());
        match self.peek().value.as_str() {
            "val" | "const" | "let" | "var" | "mut" | "final" => true,
            v => type_named(v).is_some() && is_ident(next),
        }
    }

    /// `val int x = e`, `val x: int = e` or `val x = e`, and the same with
    /// `const`. A bare `int x = e` is a constant. Returns the runtime
    /// variable to bind; a constant needs no hardware.
    fn declaration(&mut self, d: usize) -> Result<Option<(String, Expr)>, Fail> {
        let t = self.peek();
        let constant = !self.is("val");
        if self.eat("val") || self.eat("const") {
            if self.is("mut") {
                return self.mutable(self.peek().at);
            }
        } else if matches!(t.value.as_str(), "let" | "var" | "mut" | "final") {
            return self.mutable(t.at);
        }
        let mut declared = None;
        if type_named(&self.peek().value).is_some() {
            declared = Some(self.ty()?);
        }
        let at = self.peek().at;
        let name = self.ident()?;
        if declared.is_none() && self.eat(":") {
            declared = Some(self.ty()?);
        }
        let taken = self.params.iter().any(|p| p.name == name)
            || self.locals.iter().any(|(n, _)| *n == name)
            || self.signatures.iter().any(|f| f.name == name)
            || self.actor.iter().any(|a| name == a.mail || name == a.alias);
        if taken {
            let detail = format!("{} is already declared; shadowing is not allowed", name);
            return fail("HDL_DUPLICATE", at, detail);
        }
        self.expect("=")?;
        let mut value = self.expression(d + 1)?;
        match declared {
            Some(ty) => self.coerce(&mut value, ty, at)?,
            None => self.adapt(&mut value, Ty::INT, at)?,
        }
        self.count_node(at)?;
        if !constant {
            let ty = value.ty();
            self.locals.push((name.clone(), Binding::Runtime(ty)));
            return Ok(Some((name, value)));
        }
        match value.constant() {
            Some(Ok(v)) => {
                self.locals.push((name, Binding::Constant(v)));
                Ok(None)
            }
            Some(Err(_)) => fail("HDL_CONSTANT_OVERFLOW", at, OVERFLOW),
            None => {
                let detail = "a constant needs a compile-time value; use val for a runtime one";
                fail("HDL_CONSTANT_REQUIRED", at, detail)
            }
        }
    }

    fn mutable<T>(&self, at: usize) -> Result<T, Fail> {
        let detail = "only immutable val and const variables are supported";
        fail("HDL_MUTABLE_UNSUPPORTED", at, detail)
    }

    fn is_conditional(&self) -> bool {
        is_head(&self.peek().value)
    }

    /// `if c`, or `ifnot c`/`unless c`, which negate `c` as a whole.
    fn head(&mut self, d: usize) -> Result<Expr, Fail> {
        let t = self.take();
        if !is_head(&t.value) {
            let detail = format!("expected if, got {}", t.value);
            return fail("HDL_SYNTAX", t.at, detail);
        }
        let cond = self.expression(d + 1)?;
        if t.value == "if" {
            return Ok(cond);
        }
        self.require(&cond, Ty::Bool, t.at)?;
        self.count_node(t.at)?;
        Ok(Expr::Not(Box::new(cond)))
    }

    /// Fold `(position, condition, value)` arms into nested conditionals.
    fn choose<T: Branch>(&mut self, arms: Vec<(usize, Expr, T)>, last: T) -> Result<T, Fail> {
        let mut no = last;
        for (at, cond, yes) in arms.into_iter().rev() {
            self.require(&cond, Ty::Bool, at)?;
            if yes.ty() != no.ty() {
                return fail("HDL_MISMATCH", at, "both arms need the same type");
            }
            self.count_node(at)?;
            no = T::choose(cond, yes, no);
        }
        Ok(no)
    }

    /// `if c then a elif d then b else e fi`; an arm may end in `;`.
    fn value_conditional(&mut self, d: usize) -> Result<Expr, Fail> {
        let at = self.peek().at;
        let mut arms = Vec::new();
        let cond = self.head(d)?;
        self.expect("then")?;
        arms.push((at, cond, self.arm(d)?));
        while self.is("elif") {
            let at = self.take().at;
            let cond = self.expression(d + 1)?;
            self.expect("then")?;
            arms.push((at, cond, self.arm(d)?));
        }
        self.expect("else")?;
        let last = self.arm(d)?;
        self.expect("fi")?;
        self.choose_value(arms, last)
    }

    /// As `choose`, but a literal arm takes the type of the others.
    fn choose_value(
        &mut self,
        mut arms: Vec<(usize, Expr, Expr)>,
        mut last: Expr,
    ) -> Result<Expr, Fail> {
        let values = arms.iter().map(|(_, _, e)| e).chain([&last]);
        let typed = values.map(Expr::ty).find(|ty| *ty != Ty::LITERAL);
        if let Some(ty) = typed {
            for (at, _, e) in &mut arms {
                self.adapt(e, ty, *at)?;
            }
            let at = arms[0].0;
            self.adapt(&mut last, ty, at)?;
        }
        self.choose(arms, last)
    }

    fn arm(&mut self, d: usize) -> Result<Expr, Fail> {
        self.scoped(d + 1, Self::arm_body)
    }

    /// `val int x = 5; x + 3` or `val int x = 5, x + 3`.
    fn arm_body(&mut self, d: usize) -> Result<Expr, Fail> {
        if self.is_declaration() {
            if d >= MAX_EXPR_DEPTH {
                return fail("HDL_DEPTH", self.peek().at, "expression nesting limit");
            }
            let bound = self.declaration(d)?;
            if !self.eat(",") {
                self.expect(";")?;
            }
            let body = self.arm_body(d + 1)?;
            return Ok(bind(bound, body));
        }
        let e = self.expression(d)?;
        self.eat(";");
        Ok(e)
    }

    /// `int value` or `value: int`.
    fn param(&mut self, params: &mut Vec<Param>) -> Result<(), Fail> {
        let at = self.peek().at;
        if params.len() >= MAX_PARAMS {
            return fail("HDL_PARAMS_LIMIT", at, "at most 16 inputs");
        }
        let name_first = self.ts.get(self.i + 1).is_some_and(|t| t.value == ":");
        let (name, ty) = if name_first {
            let name = self.ident()?;
            self.expect(":")?;
            (name, self.ty()?)
        } else {
            let ty = self.ty()?;
            (self.ident()?, ty)
        };
        if params.iter().any(|p| p.name == name) {
            let detail = format!("duplicate parameter {}", name);
            return fail("HDL_DUPLICATE", at, detail);
        }
        params.push(Param { name, ty });
        Ok(())
    }

    // Precedence, loosest to tightest: `? :`, `||`, `&&`, `^^`, comparison,
    // `+ -`, `*`, unary.
    fn expression(&mut self, d: usize) -> Result<Expr, Fail> {
        let cond = self.logic(d, LogicOp::Or, &["||", "or"], |p, d| {
            p.logic(d, LogicOp::And, &["&&", "and"], Self::exclusive)
        })?;
        let at = self.peek().at;
        if !self.eat("?") {
            return Ok(cond);
        }
        if d >= MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", at, "expression nesting limit");
        }
        let yes = self.expression(d + 1)?;
        self.expect(":")?;
        let no = self.expression(d + 1)?;
        self.choose_value(vec![(at, cond, yes)], no)
    }

    /// Boolean `^^`/`xor` is inequality, and always evaluates both sides.
    fn exclusive(&mut self, d: usize) -> Result<Expr, Fail> {
        let mut a = self.comparison(d)?;
        while self.is("^^") || self.is("xor") {
            let at = self.take().at;
            let b = self.comparison(d)?;
            self.require(&a, Ty::Bool, at)?;
            self.require(&b, Ty::Bool, at)?;
            self.count_node(at)?;
            a = Expr::Compare {
                op: CmpOp::Ne,
                lhs: Box::new(a),
                rhs: Box::new(b),
            };
        }
        Ok(a)
    }

    fn logic(
        &mut self,
        d: usize,
        op: LogicOp,
        spellings: &[&str],
        next: impl Fn(&mut Self, usize) -> Result<Expr, Fail>,
    ) -> Result<Expr, Fail> {
        let mut a = next(self, d)?;
        while spellings.contains(&self.peek().value.as_str()) {
            let at = self.take().at;
            let b = next(self, d)?;
            self.require(&a, Ty::Bool, at)?;
            self.require(&b, Ty::Bool, at)?;
            self.count_node(at)?;
            a = Expr::Logic {
                op,
                lhs: Box::new(a),
                rhs: Box::new(b),
            };
        }
        Ok(a)
    }

    /// Comparisons do not chain: `a < b < c` is a syntax error. `as` has the same
    /// precedence, so `a + b as i8` converts the sum.
    fn comparison(&mut self, d: usize) -> Result<Expr, Fail> {
        let mut a = self.additive(d)?;
        while self.is("as") {
            a = self.conversion(a)?;
        }
        let op = match self.peek().value.as_str() {
            "==" => CmpOp::Eq,
            "!=" => CmpOp::Ne,
            "<" => CmpOp::Lt,
            "<=" => CmpOp::Le,
            ">" => CmpOp::Gt,
            ">=" => CmpOp::Ge,
            _ => return Ok(a),
        };
        let at = self.take().at;
        let mut b = self.additive(d)?;
        if self.is("as") {
            let detail = "`as` here converts the whole comparison; write parentheses around \
                          the value to convert";
            return fail("HDL_MISMATCH", self.peek().at, detail);
        }
        self.unify(&mut a, &mut b, at)?;
        self.adapt(&mut a, Ty::INT, at)?;
        self.adapt(&mut b, Ty::INT, at)?;
        if !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            self.integer(&a, at)?;
        }
        self.require(&b, a.ty(), at)?;
        self.count_node(at)?;
        Ok(Expr::Compare {
            op,
            lhs: Box::new(a),
            rhs: Box::new(b),
        })
    }

    /// The rest of `value as i32`, as atto-spec
    /// `decisions/2027-01-01-integer-conversions.md` rules.
    fn conversion(&mut self, mut value: Expr) -> Result<Expr, Fail> {
        let at = self.take().at;
        if self.is("?") {
            let detail = "`as?` gives an Option, which is not supported yet; `as` faults if the \
                          value does not fit";
            return fail("HDL_CONVERSION_UNSUPPORTED", at, detail);
        }
        let target = self.ty()?;
        let Ty::Int(ty) = target else {
            let detail = "`as` converts only between integer types";
            return fail("HDL_CONVERSION_UNSUPPORTED", at, detail);
        };
        // A literal takes the type it is given.
        self.adapt(&mut value, target, at)?;
        self.integer(&value, at)?;
        self.count_node(at)?;
        match value {
            _ if value.ty() == target => Ok(value),
            Expr::Const(Value::Int(_, v)) if ty.contains(v) => Ok(Expr::Const(Value::Int(ty, v))),
            Expr::Const(_) => fail("HDL_CONSTANT_OVERFLOW", at, OVERFLOW),
            value => Ok(Expr::Convert {
                ty,
                value: Box::new(value),
            }),
        }
    }

    fn additive(&mut self, d: usize) -> Result<Expr, Fail> {
        let mut a = self.multiplicative(d)?;
        loop {
            let op = match self.peek().value.as_str() {
                "+" => ArithOp::Add,
                "-" => ArithOp::Sub,
                _ => return Ok(a),
            };
            let at = self.take().at;
            let b = self.multiplicative(d)?;
            a = self.arith(op, a, b, at)?;
        }
    }

    fn multiplicative(&mut self, d: usize) -> Result<Expr, Fail> {
        let mut a = self.unary(d)?;
        while self.is("*") {
            let at = self.take().at;
            let b = self.unary(d)?;
            a = self.arith(ArithOp::Mul, a, b, at)?;
        }
        Ok(a)
    }

    /// Two literals stay a literal, which is computed once its type is known.
    fn arith(&mut self, op: ArithOp, mut a: Expr, mut b: Expr, at: usize) -> Result<Expr, Fail> {
        self.unify(&mut a, &mut b, at)?;
        let ty = self.integer(&a, at)?;
        self.require(&b, a.ty(), at)?;
        self.count_node(at)?;
        let mut e = Expr::Arith {
            op,
            ty,
            lhs: Box::new(a),
            rhs: Box::new(b),
        };
        if ty != IntTy::LITERAL {
            self.fold(&mut e, at)?;
        }
        Ok(e)
    }

    fn unary(&mut self, d: usize) -> Result<Expr, Fail> {
        let t = self.peek();
        if d >= MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", t.at, "expression nesting limit");
        }
        if self.eat("!") {
            let e = self.unary(d + 1)?;
            self.require(&e, Ty::Bool, t.at)?;
            self.count_node(t.at)?;
            return Ok(Expr::Not(Box::new(e)));
        }
        if self.eat("-") {
            // The sign belongs to the literal, so the minimum is expressible.
            if self.peek().value.starts_with(|c: char| c.is_ascii_digit()) {
                return self.literal(true);
            }
            let e = self.unary(d + 1)?;
            return self.arith(ArithOp::Sub, Expr::Const(Ty::LITERAL.zero()), e, t.at);
        }
        self.primary(d)
    }

    fn primary(&mut self, d: usize) -> Result<Expr, Fail> {
        if self.peek().value.starts_with(|c: char| c.is_ascii_digit()) {
            return self.literal(false);
        }
        if self.is_conditional() {
            return self.value_conditional(d);
        }
        let t = self.take();
        self.count_node(t.at)?;
        match t.value.as_str() {
            "(" => {
                let e = self.expression(d + 1)?;
                self.expect(")")?;
                return Ok(e);
            }
            "true" => return Ok(Expr::Const(Value::Bool(true))),
            "false" => return Ok(Expr::Const(Value::Bool(false))),
            _ => {}
        }
        if !is_ident(&t.value)
            || KEYWORDS.contains(&t.value.as_str())
            || type_named(&t.value).is_some()
        {
            let detail = format!("expected expression, got {}", t.value);
            return fail("HDL_SYNTAX", t.at, detail);
        }
        if let Some(e) = self.member(&t.value)? {
            return Ok(e);
        }
        if t.value == "Integer" && self.is(".") {
            return self.integer_operation(t.at, d);
        }
        if self.is(".") {
            return fail(
                "HDL_CALL_UNSUPPORTED",
                t.at,
                "only functions in the same file can be called, by plain name",
            );
        }
        if self.is("(") {
            return self.call(t, d);
        }
        if let Some((name, binding)) = self.locals.iter().find(|(n, _)| *n == t.value) {
            return Ok(match binding {
                Binding::Constant(v) => Expr::Const(*v),
                Binding::Runtime(ty) => Expr::Local {
                    name: name.clone(),
                    ty: *ty,
                },
            });
        }
        match self.params.iter().find(|p| p.name == t.value) {
            Some(p) => Ok(Expr::Input {
                name: p.name.clone(),
                ty: p.ty,
            }),
            None => {
                let detail = format!("undeclared or unsupported expression {}", t.value);
                fail("HDL_UNBOUND", t.at, detail)
            }
        }
    }

    /// `Integer.div_trunc(a, b)` on any one integer type, or `Integer.rem(a, b)`
    /// on `int`, as atto-spec `decisions/2026-12-31-sized-integer-division.md`
    /// rules.
    fn integer_operation(&mut self, at: usize, d: usize) -> Result<Expr, Fail> {
        self.expect(".")?;
        let op = match self.take().value.as_str() {
            "div_trunc" => ArithOp::Div,
            "rem" => ArithOp::Rem,
            name => {
                let detail = format!(
                    "Integer.{name} is not supported yet; Integer.div_trunc and Integer.rem are"
                );
                return fail("HDL_CALL_UNSUPPORTED", at, detail);
            }
        };
        self.expect("(")?;
        let mut a = self.expression(d + 1)?;
        self.expect(",")?;
        let mut b = self.expression(d + 1)?;
        self.eat(",");
        self.expect(")")?;
        if op == ArithOp::Rem {
            self.coerce(&mut a, Ty::INT, at)?;
            self.coerce(&mut b, Ty::INT, at)?;
        }
        self.arith(op, a, b, at)
    }

    /// `f(1, b: 2, c = 3)`: a positional prefix, then labels in any order.
    fn call(&mut self, name: &'a Token, d: usize) -> Result<Expr, Fail> {
        let shadowed = self.params.iter().any(|p| p.name == name.value);
        let signatures = self.signatures;
        let callee = signatures.iter().find(|f| f.name == name.value);
        let Some(callee) = callee.filter(|_| !shadowed) else {
            let detail = format!("undeclared function {}", name.value);
            return fail("HDL_UNBOUND", name.at, detail);
        };
        let args = self.arguments(name, &callee.params, d)?;
        let names = callee.params.iter().map(|p| p.name.clone());
        Ok(Expr::Call {
            function: callee.name.clone(),
            args: names.zip(args).collect(),
            ty: callee.returns,
            faults: false, // set by `link`
        })
    }

    /// `(1, b: 2, c = 3)`, returned in the order of `params`.
    fn arguments(&mut self, name: &Token, params: &[Param], d: usize) -> Result<Vec<Expr>, Fail> {
        let mut slots: Vec<Option<Expr>> = vec![None; params.len()];
        let mut labelled = false;
        let mut next = 0;
        self.expect("(")?;
        while !self.is(")") {
            let t = self.peek();
            let after = self.ts.get(self.i + 1).map(|t| t.value.as_str());
            let slot = if is_ident(&t.value) && matches!(after, Some(":" | "=")) {
                labelled = true;
                self.take();
                self.take();
                params.iter().position(|p| p.name == t.value)
            } else if labelled {
                let detail = "positional argument after a labelled one";
                return fail("HDL_ARGUMENTS", t.at, detail);
            } else {
                next += 1;
                Some(next - 1).filter(|&k| k < slots.len())
            };
            let Some(slot) = slot.filter(|&k| slots[k].is_none()) else {
                let detail = "unknown, repeated or extra argument";
                return fail("HDL_ARGUMENTS", t.at, detail);
            };
            let mut e = self.expression(d + 1)?;
            self.coerce(&mut e, params[slot].ty, t.at)?;
            slots[slot] = Some(e);
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        match slots.into_iter().collect() {
            Some(args) => Ok(args),
            None => fail("HDL_ARGUMENTS", name.at, "missing argument"),
        }
    }

    fn literal(&mut self, negative: bool) -> Result<Expr, Fail> {
        let t = self.take();
        self.count_node(t.at)?;
        if t.value.len() > 1 && t.value.starts_with('0') {
            return fail("HDL_LITERAL_RANGE", t.at, "noncanonical decimal literal");
        }
        let text = format!("{}{}", if negative { "-" } else { "" }, t.value);
        match text.parse() {
            Ok(v) if (i64::MIN.into()..=u64::MAX.into()).contains(&v) => {
                Ok(Expr::Const(Value::Int(IntTy::LITERAL, v)))
            }
            _ => fail(
                "HDL_LITERAL_RANGE",
                t.at,
                "literal exceeds every integer type",
            ),
        }
    }

    /// If one operand is a literal, give it the type of the other.
    fn unify(&self, a: &mut Expr, b: &mut Expr, at: usize) -> Result<(), Fail> {
        if b.ty() != Ty::LITERAL {
            self.adapt(a, b.ty(), at)?;
        } else if a.ty() != Ty::LITERAL {
            self.adapt(b, a.ty(), at)?;
        }
        Ok(())
    }

    /// Give a literal the type `want`, or `int` if that is not an integer.
    /// Anything else keeps its type.
    fn adapt(&self, e: &mut Expr, want: Ty, at: usize) -> Result<(), Fail> {
        match want {
            _ if e.ty() != Ty::LITERAL => Ok(()),
            Ty::Int(ty) => self.retype(e, ty, at),
            Ty::Bool => self.retype(e, IntTy::INT, at),
        }
    }

    /// Adapt a literal, then require the type `want`.
    fn coerce(&self, e: &mut Expr, want: Ty, at: usize) -> Result<(), Fail> {
        self.adapt(e, want, at)?;
        self.require(e, want, at)
    }

    /// Replace arithmetic on constants by its value, so a constant overflow is a
    /// compile error instead of a circuit that always faults. What is left
    /// becomes hardware, so this also finds what is too slow for one cycle.
    fn fold(&self, e: &mut Expr, at: usize) -> Result<(), Fail> {
        let Expr::Arith { op, ty, lhs, rhs } = e else {
            return Ok(());
        };
        let slow = match op {
            ArithOp::Add | ArithOp::Sub => false,
            ArithOp::Mul => ty.bits > MAX_MULTIPLY_BITS,
            ArithOp::Div | ArithOp::Rem => true,
        };
        if slow {
            // A conditional on constants is a constant too, and needs no circuit.
            for operand in [&mut *lhs, &mut *rhs] {
                if let Some(Ok(v)) = operand.constant() {
                    **operand = Expr::Const(v);
                }
            }
        }
        if let (Expr::Const(Value::Int(_, a)), Expr::Const(Value::Int(_, b))) = (&**lhs, &**rhs) {
            match op.apply(*ty, *a, *b) {
                Some(v) => *e = Expr::Const(Value::Int(*ty, v)),
                None if *b == 0 && matches!(op, ArithOp::Div | ArithOp::Rem) => {
                    return fail("HDL_DIVIDE_BY_ZERO", at, "division by zero");
                }
                None => return fail("HDL_CONSTANT_OVERFLOW", at, OVERFLOW),
            }
        } else if slow {
            self.slow.set(self.slow.get().or(Some((at, *op))));
        }
        Ok(())
    }

    /// Give an untyped literal expression a type. Every literal in it, and every
    /// step of its arithmetic, must be in range.
    fn retype(&self, e: &mut Expr, want: IntTy, at: usize) -> Result<(), Fail> {
        match e {
            Expr::Const(Value::Int(ty, v)) => {
                if !want.contains(*v) {
                    let detail = format!("{v} is out of range for {}", spell(Ty::Int(want)));
                    return fail("HDL_LITERAL_RANGE", at, detail);
                }
                *ty = want;
            }
            Expr::Arith { ty, lhs, rhs, .. } => {
                self.retype(lhs, want, at)?;
                self.retype(rhs, want, at)?;
                *ty = want;
                self.fold(e, at)?;
            }
            Expr::If { yes, no, .. } => {
                self.retype(yes, want, at)?;
                self.retype(no, want, at)?;
            }
            Expr::Let { body, .. } => self.retype(body, want, at)?,
            _ => unreachable!("other expressions are typed when built"),
        }
        Ok(())
    }

    fn integer(&self, e: &Expr, at: usize) -> Result<IntTy, Fail> {
        match e.ty() {
            Ty::Int(ty) => Ok(ty),
            Ty::Bool => fail("HDL_MISMATCH", at, "expected an integer, got bool"),
        }
    }

    fn require(&self, e: &Expr, want: Ty, at: usize) -> Result<(), Fail> {
        if e.ty() != want {
            let detail = format!("expected {}, got {}", spell(want), spell(e.ty()));
            return fail("HDL_MISMATCH", at, detail);
        }
        Ok(())
    }

    fn count_node(&mut self, at: usize) -> Result<(), Fail> {
        self.nodes += 1;
        if self.nodes > MAX_EXPR_NODES {
            return fail("HDL_EXPR_LIMIT", at, "expression too complex");
        }
        Ok(())
    }
}

const STATE_FIRST: &str = "state is only reachable in handle_state, which comes first, as \
                           val name = self.handle_state(...)";
const OVERFLOW: &str = "constant is out of range for its type";

fn spell(ty: Ty) -> String {
    match ty {
        Ty::LITERAL => "an integer literal".into(),
        Ty::INT => "int".into(),
        Ty::Int(IntTy { signed: true, bits }) => format!("i{bits}"),
        Ty::Int(IntTy { bits, .. }) => format!("u{bits}"),
        Ty::Bool => "bool".into(),
    }
}

fn is_head(v: &str) -> bool {
    matches!(v, "if" | "ifnot" | "unless")
}

fn bind<T: Branch>(variable: Option<(String, Expr)>, body: T) -> T {
    match variable {
        None => body,
        Some((name, value)) => T::bind(name, value, body),
    }
}
