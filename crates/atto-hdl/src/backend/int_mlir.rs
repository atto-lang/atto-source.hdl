//! CIRCT back end for the `int` profile: one `hw.module` per function, two per
//! actor and one per pipeline, with the same port names as the SystemVerilog back end. CIRCT integers have no
//! sign, so signedness is explicit in the operations.

use super::int_sv::{count_width, emitted, slot, stages, step_width, SlotField};
use crate::int_hir::{
    Actor, ArithOp, CmpOp, Expr, Fit, Function, IntTy, Library, LogicOp, Param, Pipeline, Turn, Ty,
    Value,
};
use crate::steps::{Op, Steps};
use std::collections::HashMap;
use std::fmt::Write;

pub fn emit(library: &Library) -> String {
    let mut out = String::from(
        "// Generated from EXPERIMENTAL AttoLang hardware subset (int profile, CIRCT hw/comb dialects)\n\
         // Checked arithmetic: on overflow out_fault is 1 and out_result is 0\n",
    );
    for f in library.functions().iter().filter(|f| !f.needs_cycles()) {
        module(f, &mut out);
    }
    for a in library.actors() {
        match &a.steps {
            None => turn_module(a, &mut out),
            Some(steps) => steps_module(a, steps, &mut out),
        }
        actor(a, &mut out);
    }
    for p in library.pipelines() {
        pipeline(p, library, &mut out);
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
    match &a.emission {
        None => ports.push(format!("out out_result : {}", spell(a.turn.ty()))),
        Some(e) => {
            ports.push("out out_emit : i1".into());
            for f in &e.message {
                ports.push(format!("out out_mail_{} : {}", f.name, spell(f.ty)));
            }
        }
    }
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
    let (mut values, mut fault) = b.turn(&a.turn);
    // What leaves the actor comes first: the reply, or the emitted message.
    let mut leaving = 1;
    if let Some(e) = &a.emission {
        let (result, _) = values.remove(0);
        if let Some(name) = &e.result {
            b.locals.insert(name.clone(), result);
        }
        let (emitted, f) = b.turn(&e.body);
        fault = b.either(fault, f);
        leaving = emitted.len();
        values.splice(0..0, emitted);
    }
    let fault = fault.unwrap_or_else(|| b.constant(Value::Bool(false)));
    for (v, ty) in &mut values[..leaving] {
        let none = b.constant(ty.zero());
        *v = b.op(format!("comb.mux {fault}, {none}, {v} : {}", spell(*ty)));
    }
    values.push((fault, Ty::Bool));
    let names: Vec<&str> = values.iter().map(|(v, _)| v.as_str()).collect();
    let types: Vec<String> = values.iter().map(|(_, ty)| spell(*ty)).collect();
    let (names, types) = (names.join(", "), types.join(", "));
    let _ = writeln!(out, "  hw.output {names} : {types}\n}}");
}

/// The same steps as the SystemVerilog back end, which explains them.
fn steps_module(a: &Actor, steps: &Steps, out: &mut String) {
    let mut ports = vec!["in %clk : !seq.clock".to_string()];
    for p in a.turn_inputs() {
        ports.push(format!("in %in_{} : {}", p.name, spell(p.ty)));
    }
    for p in a.turn_outputs() {
        ports.push(format!("out out_{} : {}", p.name, spell(p.ty)));
    }
    let _ = writeln!(
        out,
        "hw.module @ores_{}_turn({}) {{",
        a.name,
        ports.join(", ")
    );
    let mut b = Body::new(out);
    let nodes = &steps.nodes;
    let kept = steps.kept();
    // The name of each value in the step that computes it.
    let mut names: Vec<String> = Vec::new();
    let read = |names: &[String], id: usize, step: u32| match steps.is_earlier(id, step) {
        true => format!("%r_{id}"),
        false => names[id].clone(),
    };
    for (id, n) in nodes.iter().enumerate() {
        let get = |id: &usize| read(&names, *id, n.step);
        let width = n.width;
        let of_width = |id: &usize| nodes[*id].width;
        let name = match &n.op {
            Op::Input(name) => format!("%in_{name}"),
            // Written as a signed number, which every width accepts.
            Op::Const(v) if width == 1 => b.constant(Value::Bool(*v == 1)),
            Op::Const(v) => {
                let v = i128::from(*v);
                let v = if v >> (width - 1) == 1 {
                    v - (1 << width)
                } else {
                    v
                };
                b.op(format!("hw.constant {v} : i{width}"))
            }
            Op::Add(x, y) => b.op(format!("comb.add {}, {} : i{width}", get(x), get(y))),
            Op::Sub(x, y) => b.op(format!("comb.sub {}, {} : i{width}", get(x), get(y))),
            Op::Mul { signed, a, b: c } => {
                let ty = IntTy {
                    signed: *signed,
                    bits: of_width(a),
                };
                let extra = width - ty.bits;
                let (x, y) = (b.extend(&get(a), ty, extra), b.extend(&get(c), ty, extra));
                b.op(format!("comb.mul {x}, {y} : i{width}"))
            }
            Op::Extract { of, low } => b.op(format!(
                "comb.extract {} from {low} : (i{}) -> i{width}",
                get(of),
                of_width(of)
            )),
            Op::Concat { high, low } => b.op(format!(
                "comb.concat {}, {} : i{}, i{}",
                get(high),
                get(low),
                of_width(high),
                of_width(low)
            )),
            Op::Extend { signed, of } => {
                let ty = IntTy {
                    signed: *signed,
                    bits: of_width(of),
                };
                b.extend(&get(of), ty, width - ty.bits)
            }
            Op::Less { signed, a, b: c } => {
                let sign = if *signed { "s" } else { "u" };
                let (x, y) = (get(a), get(c));
                b.op(format!("comb.icmp {sign}lt {x}, {y} : i{}", of_width(a)))
            }
            Op::Eq(x, y) => b.op(format!(
                "comb.icmp eq {}, {} : i{}",
                get(x),
                get(y),
                of_width(x)
            )),
            Op::And(x, y) => b.and(&get(x), &get(y)),
            Op::Or(x, y) => b.op(format!("comb.or {}, {} : i1", get(x), get(y))),
            Op::Xor(x, y) => b.op(format!("comb.xor {}, {} : i1", get(x), get(y))),
            Op::Not(x) => b.not(&get(x)),
            Op::Mux { cond, yes, no } => b.op(format!(
                "comb.mux {}, {}, {} : i{width}",
                get(cond),
                get(yes),
                get(no)
            )),
        };
        if kept[id] {
            let _ = writeln!(b.out, "  %r_{id} = seq.compreg {name}, %clk : i{width}");
        }
        names.push(name);
    }
    let last = steps.last();
    let outputs = steps.outputs.iter();
    let (shown, types): (Vec<String>, Vec<String>) = outputs
        .map(|&(_, id)| (read(&names, id, last), format!("i{}", nodes[id].width)))
        .unzip();
    let (shown, types) = (shown.join(", "), types.join(", "));
    let _ = writeln!(out, "  hw.output {shown} : {types}\n}}");
}

/// The same registers as the SystemVerilog back end, which explains them.
/// Registers are used before they are defined, as `hw.module` allows.
fn actor(a: &Actor, out: &mut String) {
    let (full, fills, slot) = slot(a);
    let mut ports = vec![
        "in %clk : !seq.clock".to_string(),
        "in %rst : i1".into(),
        "in %in_valid : i1".into(),
    ];
    for f in &a.message {
        ports.push(format!("in %in_{} : {}", f.name, spell(f.ty)));
    }
    ports.extend(["out in_ready : i1".into(), "out out_valid : i1".into()]);
    for f in &slot {
        ports.push(format!("out {} : {}", f.port, spell(f.ty)));
    }
    ports.extend([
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
    let capacity = b.op(format!("hw.constant {} : {count}", a.capacity));
    let room = b.op(format!("comb.icmp ne %count, {capacity} : {count}"));
    let in_ready = b.and(&live, &room);
    let out_valid = b.and(&live, &format!("%{full}"));
    let fault = b.and(&live, "%faulted");
    // A turn needs a message, a working actor and a free slot.
    let queued = b.op(format!("comb.icmp ne %count, {none} : {count}"));
    let working = b.not("%faulted");
    let empty = b.not(&format!("%{full}"));
    let free = b.op(format!("comb.or {empty}, %out_ready : i1"));
    let able = b.and(&queued, &working);
    let ready = b.and(&able, &free);
    let mut run = ready.clone();
    if a.cycles > 1 {
        let ty = format!("i{}", step_width(a.cycles));
        // As signed numbers, which every width accepts.
        let constant = |n: u32| {
            let top = 1u32 << (step_width(a.cycles) - 1);
            let v = i64::from(n) - if n >= top { 2 * i64::from(top) } else { 0 };
            format!("hw.constant {v} : {ty}")
        };
        let (zero, one) = (b.op(constant(0)), b.op(constant(1)));
        let last = b.op(constant(a.cycles - 1));
        run = b.op(format!("comb.icmp eq %step, {last} : {ty}"));
        let more = b.op(format!("comb.add %step, {one} : {ty}"));
        let next = b.op(format!("comb.mux {ready}, {more}, %step : {ty}"));
        let next = b.op(format!("comb.mux {run}, {zero}, {next} : {ty}"));
        b.register("step", &next, &zero, &ty);
    }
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
    if a.cycles > 1 {
        operands.push("clk: %clk: !seq.clock".to_string());
    }
    for f in &a.message {
        let (f, ty) = (&f.name, spell(f.ty));
        operands.push(format!("in_mail_{f}: %mail_0_{f}: {ty}"));
    }
    let (mut names, mut results) = (Vec::new(), Vec::new());
    match &a.emission {
        None => {
            names.push("%result".to_string());
            results.push(format!("out_result: {}", spell(a.turn.ty())));
        }
        Some(e) => {
            names.push("%emits".into());
            results.push("out_emit: i1".into());
            for f in &e.message {
                names.push(format!("%emitted_{}", f.name));
                results.push(format!("out_mail_{}: {}", f.name, spell(f.ty)));
            }
        }
    }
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
    let yes = match fills {
        None => b.constant(Value::Bool(true)),
        Some(wire) => format!("%{wire}"),
    };
    let mut fields = vec![(full.to_string(), yes, no.clone(), "i1".to_string())];
    for SlotField {
        reg, ty, staged, ..
    } in &slot
    {
        let nothing = match ty {
            Ty::Bool => no.clone(),
            Ty::Int(_) => b.constant(ty.zero()),
        };
        fields.push((reg.clone(), format!("%{staged}"), nothing, spell(*ty)));
    }
    for (name, staged, clear, ty) in fields {
        let kept = b.op(format!("comb.mux %out_ready, {clear}, %{name} : {ty}"));
        let next = b.op(format!("comb.mux {run}, {staged}, {kept} : {ty}"));
        b.register(&name, &next, &clear, &ty);
    }
    let waiting = b.not("%restart");
    let still = b.and("%faulted", &waiting);
    let next = b.op(format!("comb.mux {run}, %failed, {still} : i1"));
    b.register("faulted", &next, &no, "i1");
    let mut shown = vec![in_ready, out_valid];
    let mut types = vec!["i1".to_string(); 2];
    for f in &slot {
        shown.push(format!("%{}", f.reg));
        types.push(spell(f.ty));
    }
    shown.push(fault);
    types.push("i1".into());
    let (shown, types) = (shown.join(", "), types.join(", "));
    let _ = writeln!(out, "  hw.output {shown} : {types}\n}}");
}

/// The same connections as the SystemVerilog back end.
fn pipeline(p: &Pipeline, library: &Library, out: &mut String) {
    let stages = stages(p, library);
    let (first, last) = (stages[0], stages[stages.len() - 1]);
    let mut ports = vec![
        "in %clk : !seq.clock".to_string(),
        "in %rst : i1".into(),
        "in %in_valid : i1".into(),
    ];
    for f in &first.message {
        ports.push(format!("in %in_{} : {}", f.name, spell(f.ty)));
    }
    ports.push("out in_ready : i1".into());
    ports.push("out out_valid : i1".into());
    let (mut shown, mut types) = (vec!["%in_ready".to_string(), "%out_valid".into()], vec![]);
    types.extend(["i1".to_string(), "i1".into()]);
    for f in emitted(last) {
        ports.push(format!("out out_{} : {}", f.name, spell(f.ty)));
        shown.push(format!("%out_{}", f.name));
        types.push(spell(f.ty));
    }
    ports.push("in %out_ready : i1".into());
    for k in 0..stages.len() {
        ports.push(format!("out fault_{k} : i1"));
        ports.push(format!("in %restart_{k} : i1"));
        shown.push(format!("%fault_{k}"));
        types.push("i1".into());
    }
    let _ = writeln!(out, "hw.module @ores_{}({}) {{", p.name, ports.join(", "));
    for (k, a) in stages.iter().enumerate() {
        let (from, to) = (format!("link_{k}"), format!("link_{}", k + 1));
        let from = if k == 0 { "in" } else { &from };
        let to = if k + 1 == stages.len() { "out" } else { &to };
        let mut operands = vec![
            "clk: %clk: !seq.clock".to_string(),
            "rst: %rst: i1".into(),
            format!("in_valid: %{from}_valid: i1"),
        ];
        for Param { name: f, ty } in &a.message {
            operands.push(format!("in_{f}: %{from}_{f}: {}", spell(*ty)));
        }
        operands.push(format!("out_ready: %{to}_ready: i1"));
        operands.push(format!("restart: %restart_{k}: i1"));
        let mut names = vec![format!("%{from}_ready"), format!("%{to}_valid")];
        let mut results = vec!["in_ready: i1".to_string(), "out_valid: i1".into()];
        for Param { name: f, ty } in emitted(a) {
            names.push(format!("%{to}_{f}"));
            results.push(format!("out_{f}: {}", spell(*ty)));
        }
        names.push(format!("%fault_{k}"));
        results.push("fault: i1".into());
        let _ = writeln!(
            out,
            "  {} = hw.instance \"stage_{k}\" @ores_{}({}) -> ({})",
            names.join(", "),
            a.name,
            operands.join(", "),
            results.join(", "),
        );
    }
    let (shown, types) = (shown.join(", "), types.join(", "));
    let _ = writeln!(out, "  hw.output {shown} : {types}\n}}");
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

    /// Returns the value and type of each output, and the fault condition.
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
            Turn::Done(outputs) => {
                let (mut values, mut fault) = (Vec::new(), None);
                for e in outputs {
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

    /// `extra` bits wider, with the same value.
    fn extend(&mut self, a: &str, ty: IntTy, extra: u32) -> String {
        let bits = ty.bits;
        let top = if ty.signed {
            self.op(format!(
                "comb.extract {a} from {} : (i{bits}) -> i1",
                bits - 1
            ))
        } else {
            self.constant(Value::Bool(false))
        };
        let top = self.repeat(top, extra);
        self.op(format!("comb.concat {top}, {a} : i{extra}, i{bits}"))
    }

    fn repeat(&mut self, bit: String, times: u32) -> String {
        if times == 1 {
            return bit;
        }
        self.op(format!("comb.replicate {bit} : (i1) -> i{times}"))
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
                let bits = ty.bits;
                // The exact result: one more bit, or twice as many.
                let (op, extra) = match op {
                    ArithOp::Add => ("add", 1),
                    ArithOp::Sub => ("sub", 1),
                    ArithOp::Mul => ("mul", bits),
                    ArithOp::Div | ArithOp::Rem => unreachable!("divided into steps"),
                };
                let wide = bits + extra;
                let (a, b) = (self.extend(&a, *ty, extra), self.extend(&b, *ty, extra));
                let t = self.op(format!("comb.{op} {a}, {b} : i{wide}"));
                let v = self.op(format!("comb.extract {t} from 0 : (i{wide}) -> i{bits}"));
                // It fits if every extra bit repeats the sign, or is zero for
                // an unsigned type.
                let mut fault = self.op(format!(
                    "comb.extract {t} from {bits} : (i{wide}) -> i{extra}"
                ));
                if ty.signed {
                    let high = bits - 1;
                    let sign = self.op(format!("comb.extract {t} from {high} : (i{wide}) -> i1"));
                    let sign = self.repeat(sign, extra);
                    fault = self.op(format!("comb.xor {fault}, {sign} : i{extra}"));
                }
                if extra > 1 {
                    let none = self.op(format!("hw.constant 0 : i{extra}"));
                    fault = self.op(format!("comb.icmp ne {fault}, {none} : i{extra}"));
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
            Expr::Convert { ty, value } => {
                let (a, fa) = self.value(value);
                let from = value.int_ty();
                let bits = from.bits;
                let v = match ty.bits {
                    to if to < bits => {
                        self.op(format!("comb.extract {a} from 0 : (i{bits}) -> i{to}"))
                    }
                    to if to > bits => self.extend(&a, from, to - bits),
                    _ => a.clone(),
                };
                let (low, sign) = match from.fit(*ty) {
                    Fit::Always => return (v, fa),
                    Fit::ZeroFrom(low) => (low, false),
                    Fit::SignFrom(low) => (low, true),
                };
                let width = bits - low;
                let mut fault = self.op(format!(
                    "comb.extract {a} from {low} : (i{bits}) -> i{width}"
                ));
                if sign {
                    let top = bits - 1;
                    let sign = self.op(format!("comb.extract {a} from {top} : (i{bits}) -> i1"));
                    let sign = self.repeat(sign, width);
                    fault = self.op(format!("comb.xor {fault}, {sign} : i{width}"));
                }
                if width > 1 {
                    let none = self.op(format!("hw.constant 0 : i{width}"));
                    fault = self.op(format!("comb.icmp ne {fault}, {none} : i{width}"));
                }
                (v, self.either(fa, Some(fault)))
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
