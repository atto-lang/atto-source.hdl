//! CIRCT back end for the `int` profile: one `hw.module` per function and two
//! per actor, with
//! the same port names as the SystemVerilog back end. CIRCT integers have no
//! sign, so signedness is explicit in the operations.

use super::int_sv::count_width;
use crate::int_hir::{
    Actor, ArithOp, CmpOp, Expr, Function, IntTy, Library, LogicOp, Turn, Ty, Value,
};
use std::collections::HashMap;
use std::fmt::Write;

pub fn emit(library: &Library) -> String {
    let mut out = String::from(
        "// Generated from EXPERIMENTAL AttoLang hardware subset (int profile, CIRCT hw/comb dialects)\n\
         // Checked arithmetic: on overflow out_fault is 1 and out_result is 0\n",
    );
    for f in library.functions() {
        module(f, &mut out);
    }
    for a in library.actors() {
        turn_module(a, &mut out);
        actor(a, &mut out);
    }
    out
}

fn spell(ty: Ty) -> String {
    match ty {
        Ty::Int(ty) => format!("i{}", ty.bits),
        Ty::Bool => "i1".into(),
    }
}

fn module(f: &Function, out: &mut String) {
    let mut ports: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("in %in_{} : {}", p.name, spell(p.ty)))
        .collect();
    let ty = f.body.ty();
    ports.push(format!("out out_result : {}", spell(ty)));
    if f.body.may_fault() {
        ports.push("out out_fault : i1".into());
    }
    let _ = writeln!(out, "hw.module @ores_{}({}) {{", f.name, ports.join(", "));
    let mut body = Body::new(out);
    let (value, fault) = body.value(&f.body);
    let ty = spell(ty);
    match fault {
        None => {
            let _ = writeln!(out, "  hw.output {} : {}", value, ty);
        }
        Some(fault) => {
            let zero = body.constant(f.body.ty().zero());
            let gated = body.op(format!("comb.mux {}, {}, {} : {}", fault, zero, value, ty));
            let _ = writeln!(out, "  hw.output {}, {} : {}, i1", gated, fault, ty);
        }
    }
    out.push_str("}\n");
}

/// One turn as combinational logic. The new state is meaningless on a fault.
fn turn_module(a: &Actor, out: &mut String) {
    let inputs = a.turn_inputs();
    let inputs = inputs.iter();
    let mut ports: Vec<String> = inputs
        .map(|p| format!("in %in_{} : {}", p.name, spell(p.ty)))
        .collect();
    ports.push(format!("out out_result : {}", spell(a.turn.ty())));
    for s in &a.state {
        ports.push(format!(
            "out out_state_{} : {}",
            s.name,
            spell(s.initial.ty())
        ));
    }
    ports.push("out out_fault : i1".into());
    let _ = writeln!(
        out,
        "hw.module @ores_{}_turn({}) {{",
        a.name,
        ports.join(", ")
    );
    let mut b = Body::new(out);
    let (mut values, fault) = b.turn(&a.turn);
    let fault = fault.unwrap_or_else(|| b.constant(Value::Bool(false)));
    let (reply, ty) = values[0].clone();
    let none = b.constant(ty.zero());
    values[0].0 = b.op(format!("comb.mux {fault}, {none}, {reply} : {}", spell(ty)));
    values.push((fault, Ty::Bool));
    let names: Vec<&str> = values.iter().map(|(v, _)| v.as_str()).collect();
    let types: Vec<String> = values.iter().map(|(_, ty)| spell(*ty)).collect();
    let (names, types) = (names.join(", "), types.join(", "));
    let _ = writeln!(out, "  hw.output {names} : {types}\n}}");
}

/// The same registers as the SystemVerilog back end, which explains them.
/// Registers are used before they are defined, as `hw.module` allows.
fn actor(a: &Actor, out: &mut String) {
    let reply = a.turn.ty();
    let mut ports = vec![
        "in %clk : !seq.clock".to_string(),
        "in %rst : i1".into(),
        "in %in_valid : i1".into(),
    ];
    for f in &a.message {
        ports.push(format!("in %in_{} : {}", f.name, spell(f.ty)));
    }
    ports.extend([
        "out in_ready : i1".into(),
        "out out_valid : i1".into(),
        "out out_error : i1".into(),
        format!("out out_reply : {}", spell(reply)),
        "in %out_ready : i1".into(),
        "out fault : i1".into(),
        "in %restart : i1".into(),
    ]);
    let _ = writeln!(out, "hw.module @ores_{}({}) {{", a.name, ports.join(", "));
    let mut b = Body::new(out);
    let count = format!("i{}", count_width(a.capacity));
    let live = b.not("%rst");
    let none = b.op(format!("hw.constant 0 : {count}"));
    let one = b.op(format!("hw.constant 1 : {count}"));
    let full = b.op(format!("hw.constant {} : {count}", a.capacity));
    let room = b.op(format!("comb.icmp ne %count, {full} : {count}"));
    let in_ready = b.and(&live, &room);
    let out_valid = b.and(&live, "%reply_full");
    let fault = b.and(&live, "%faulted");
    // A turn needs a message, a working actor and somewhere to put the reply.
    let queued = b.op(format!("comb.icmp ne %count, {none} : {count}"));
    let working = b.not("%faulted");
    let empty = b.not("%reply_full");
    let slot = b.op(format!("comb.or {empty}, %out_ready : i1"));
    let able = b.and(&queued, &working);
    let run = b.and(&able, &slot);
    let push = b.and("%in_valid", &in_ready);
    let fewer = b.op(format!("comb.sub %count, {one} : {count}"));
    let left = b.op(format!("comb.mux {run}, {fewer}, %count : {count}"));
    let more = b.op(format!("comb.add {left}, {one} : {count}"));
    let next = b.op(format!("comb.mux {push}, {more}, {left} : {count}"));
    b.register("count", &next, &none, &count);
    for k in 0..a.capacity {
        if a.message.is_empty() {
            break;
        }
        let index = b.op(format!("hw.constant {k} : {count}"));
        let last = b.op(format!("comb.icmp eq {left}, {index} : {count}"));
        let store = b.and(&push, &last);
        for f in &a.message {
            let ty = spell(f.ty);
            let mut next = format!("%mail_{k}_{}", f.name);
            if k + 1 < a.capacity {
                let behind = format!("%mail_{}_{}", k + 1, f.name);
                next = b.op(format!("comb.mux {run}, {behind}, {next} : {ty}"));
            }
            next = b.op(format!("comb.mux {store}, %in_{}, {next} : {ty}", f.name));
            let initial = b.constant(f.ty.zero());
            b.register(&format!("mail_{k}_{}", f.name), &next, &initial, &ty);
        }
    }
    let mut operands = Vec::new();
    for f in &a.message {
        let (f, ty) = (&f.name, spell(f.ty));
        operands.push(format!("in_mail_{f}: %mail_0_{f}: {ty}"));
    }
    let mut names = vec!["%result".to_string()];
    let mut results = vec![format!("out_result: {}", spell(reply))];
    for s in &a.state {
        let (s, ty) = (&s.name, spell(s.initial.ty()));
        operands.push(format!("in_state_{s}: %state_{s}: {ty}"));
        names.push(format!("%next_{s}"));
        results.push(format!("out_state_{s}: {ty}"));
    }
    names.push("%failed".into());
    results.push("out_fault: i1".into());
    let _ = writeln!(
        b.out,
        "  {} = hw.instance \"turn\" @ores_{}_turn({}) -> ({})",
        names.join(", "),
        a.name,
        operands.join(", "),
        results.join(", "),
    );
    let succeeded = b.not("%failed");
    let commit = b.and(&run, &succeeded);
    for s in &a.state {
        let ty = spell(s.initial.ty());
        let (next, old) = (format!("%next_{}", s.name), format!("%state_{}", s.name));
        let next = b.op(format!("comb.mux {commit}, {next}, {old} : {ty}"));
        let initial = b.constant(s.initial);
        b.register(&format!("state_{}", s.name), &next, &initial, &ty);
    }
    let no = b.constant(Value::Bool(false));
    let yes = b.constant(Value::Bool(true));
    let nothing = b.constant(reply.zero());
    let reply = spell(reply);
    for (name, staged, clear, ty) in [
        ("reply_full", &yes, &no, "i1"),
        ("reply_error", &"%failed".to_string(), &no, "i1"),
        ("reply", &"%result".to_string(), &nothing, &reply),
    ] {
        let kept = b.op(format!("comb.mux %out_ready, {clear}, %{name} : {ty}"));
        let next = b.op(format!("comb.mux {run}, {staged}, {kept} : {ty}"));
        b.register(name, &next, clear, ty);
    }
    let waiting = b.not("%restart");
    let still = b.and("%faulted", &waiting);
    let next = b.op(format!("comb.mux {run}, %failed, {still} : i1"));
    b.register("faulted", &next, &no, "i1");
    let _ = writeln!(
        out,
        "  hw.output {in_ready}, {out_valid}, %reply_error, %reply, {fault} : i1, i1, i1, {}, i1\n}}",
        reply
    );
}

struct Body<'a> {
    out: &'a mut String,
    next: usize,
    /// The SSA value of each variable; a reused name replaces an ended one.
    locals: HashMap<String, String>,
}

impl<'a> Body<'a> {
    fn new(out: &'a mut String) -> Self {
        Body {
            out,
            next: 0,
            locals: HashMap::new(),
        }
    }

    /// Returns the reply, then each new state field, and the fault condition.
    fn turn(&mut self, t: &Turn) -> (Vec<(String, Ty)>, Option<String>) {
        match t {
            Turn::Let { name, value, body } => {
                let (v, fault) = self.value(value);
                self.locals.insert(name.clone(), v);
                let (values, f) = self.turn(body);
                (values, self.either(fault, f))
            }
            Turn::If { cond, yes, no } => {
                let (c, fault) = self.value(cond);
                let (yes, fy) = self.turn(yes);
                let (no, fnn) = self.turn(no);
                let pairs = yes.into_iter().zip(no);
                let values = pairs
                    .map(|((y, ty), (n, _))| {
                        (
                            self.op(format!("comb.mux {c}, {y}, {n} : {}", spell(ty))),
                            ty,
                        )
                    })
                    .collect();
                let arm = self.select_fault(&c, fy, fnn);
                (values, self.either(fault, arm))
            }
            Turn::Done { reply, state } => {
                let (v, mut fault) = self.value(reply);
                let mut values = vec![(v, reply.ty())];
                for e in state {
                    let (v, f) = self.value(e);
                    values.push((v, e.ty()));
                    fault = self.either(fault, f);
                }
                (values, fault)
            }
        }
    }

    /// Only the selected arm can fault.
    fn select_fault(&mut self, c: &str, yes: Option<String>, no: Option<String>) -> Option<String> {
        if yes.is_none() && no.is_none() {
            return None;
        }
        let yes = yes.unwrap_or_else(|| self.constant(Value::Bool(false)));
        let no = no.unwrap_or_else(|| self.constant(Value::Bool(false)));
        Some(self.op(format!("comb.mux {c}, {yes}, {no} : i1")))
    }

    fn and(&mut self, a: &str, b: &str) -> String {
        self.op(format!("comb.and {a}, {b} : i1"))
    }

    /// A register clocked by `%clk` that `%rst` sets to `initial`.
    fn register(&mut self, name: &str, next: &str, initial: &str, ty: &str) {
        let _ = writeln!(
            self.out,
            "  %{name} = seq.compreg {next}, %clk reset %rst, {initial} : {ty}"
        );
    }

    /// Emit one operation and return its new SSA value.
    fn op(&mut self, text: String) -> String {
        let name = format!("%{}", self.next);
        self.next += 1;
        let _ = writeln!(self.out, "  {} = {}", name, text);
        name
    }

    fn constant(&mut self, v: Value) -> String {
        self.op(match v {
            // CIRCT integers have no sign: write the two's-complement value.
            Value::Int(ty, v) if v > IntTy::signed(ty.bits).max() => {
                format!("hw.constant {} : i{}", v - (1 << ty.bits), ty.bits)
            }
            Value::Int(ty, v) => format!("hw.constant {v} : i{}", ty.bits),
            Value::Bool(v) => format!("hw.constant {}", v),
        })
    }

    fn not(&mut self, a: &str) -> String {
        let one = self.constant(Value::Bool(true));
        self.op(format!("comb.xor {}, {} : i1", a, one))
    }

    fn either(&mut self, a: Option<String>, b: Option<String>) -> Option<String> {
        match (a, b) {
            (Some(a), Some(b)) => Some(self.op(format!("comb.or {}, {} : i1", a, b))),
            (a, b) => a.or(b),
        }
    }

    /// One bit wider, with the same value.
    fn extend(&mut self, a: &str, ty: IntTy) -> String {
        let bits = ty.bits;
        let top = if ty.signed {
            self.op(format!(
                "comb.extract {a} from {} : (i{bits}) -> i1",
                bits - 1
            ))
        } else {
            self.constant(Value::Bool(false))
        };
        self.op(format!("comb.concat {top}, {a} : i1, i{bits}"))
    }

    /// Returns the value and, if it can fault, an `i1` set when it does.
    fn value(&mut self, e: &Expr) -> (String, Option<String>) {
        match e {
            Expr::Input { name, .. } => (format!("%in_{}", name), None),
            Expr::Const(v) => (self.constant(*v), None),
            Expr::Local { name, .. } => (self.locals[name].clone(), None),
            Expr::Let { name, value, body } => {
                let (v, fv) = self.value(value);
                self.locals.insert(name.clone(), v);
                let (v, fb) = self.value(body);
                (v, self.either(fv, fb))
            }
            Expr::Arith { op, ty, lhs, rhs } => {
                let (a, fa) = self.value(lhs);
                let (b, fb) = self.value(rhs);
                let operands = self.either(fa, fb);
                let (a, b) = (self.extend(&a, *ty), self.extend(&b, *ty));
                let op = match op {
                    ArithOp::Add => "add",
                    ArithOp::Sub => "sub",
                };
                let (bits, wide) = (ty.bits, ty.bits + 1);
                let t = self.op(format!("comb.{op} {a}, {b} : i{wide}"));
                let v = self.op(format!("comb.extract {t} from 0 : (i{wide}) -> i{bits}"));
                // The exact result fits if the extra bit repeats the sign, or
                // is zero for an unsigned type.
                let mut fault = self.op(format!("comb.extract {t} from {bits} : (i{wide}) -> i1"));
                if ty.signed {
                    let high = bits - 1;
                    let sign = self.op(format!("comb.extract {t} from {high} : (i{wide}) -> i1"));
                    fault = self.op(format!("comb.xor {fault}, {sign} : i1"));
                }
                (v, self.either(operands, Some(fault)))
            }
            Expr::Compare { op, lhs, rhs } => {
                let (a, fa) = self.value(lhs);
                let (b, fb) = self.value(rhs);
                let sign = match lhs.ty() {
                    Ty::Int(IntTy { signed: true, .. }) => "s",
                    _ => "u",
                };
                let op = match op {
                    CmpOp::Eq => "eq".into(),
                    CmpOp::Ne => "ne".into(),
                    CmpOp::Lt => format!("{sign}lt"),
                    CmpOp::Le => format!("{sign}le"),
                    CmpOp::Gt => format!("{sign}gt"),
                    CmpOp::Ge => format!("{sign}ge"),
                };
                let ty = spell(lhs.ty());
                let v = self.op(format!("comb.icmp {} {}, {} : {}", op, a, b, ty));
                (v, self.either(fa, fb))
            }
            Expr::Logic { op, lhs, rhs } => {
                let (a, fa) = self.value(lhs);
                let (b, fb) = self.value(rhs);
                // A fault on the right counts only when the right is reached.
                let fb = fb.map(|fb| {
                    let reached = match op {
                        LogicOp::And => a.clone(),
                        LogicOp::Or => self.not(&a),
                    };
                    self.op(format!("comb.and {}, {} : i1", reached, fb))
                });
                let op = match op {
                    LogicOp::And => "and",
                    LogicOp::Or => "or",
                };
                let v = self.op(format!("comb.{} {}, {} : i1", op, a, b));
                (v, self.either(fa, fb))
            }
            Expr::Not(e) => {
                let (a, fa) = self.value(e);
                (self.not(&a), fa)
            }
            Expr::If { cond, yes, no } => {
                let (c, fc) = self.value(cond);
                let (y, fy) = self.value(yes);
                let (n, fnn) = self.value(no);
                let ty = spell(yes.ty());
                let v = self.op(format!("comb.mux {}, {}, {} : {}", c, y, n, ty));
                let arm = self.select_fault(&c, fy, fnn);
                (v, self.either(fc, arm))
            }
            Expr::Call {
                function,
                args,
                ty,
                faults,
            } => {
                let mut fault = None;
                let mut operands = Vec::new();
                for (name, arg) in args {
                    let (v, f) = self.value(arg);
                    fault = self.either(fault, f);
                    operands.push(format!("in_{}: {}: {}", name, v, spell(arg.ty())));
                }
                let n = self.next;
                self.next += 1;
                let (names, ports) = if *faults {
                    (format!("%{n}, %e{n}"), ", out_fault: i1")
                } else {
                    (format!("%{n}"), "")
                };
                let _ = writeln!(
                    self.out,
                    "  {names} = hw.instance \"u_{n}\" @ores_{function}({}) -> (out_result: {}{ports})",
                    operands.join(", "),
                    spell(*ty),
                );
                if *faults {
                    fault = self.either(fault, Some(format!("%e{n}")));
                }
                (format!("%{n}"), fault)
            }
        }
    }
}
