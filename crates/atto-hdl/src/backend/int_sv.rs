//! SystemVerilog back end for the `int` profile: one module per function, two
//! per actor (the logic of a turn, and the registers around it), and one per
//! pipeline that connects its actors.

use crate::int_hir::{
    Actor, ArithOp, CmpOp, Expr, Fit, Function, IntTy, Library, LogicOp, Param, Pipeline, Turn, Ty,
    Value,
};
use crate::steps::{Op, Steps};
use std::collections::HashMap;
use std::fmt::Write;

pub fn emit(library: &Library) -> String {
    let mut out = String::from(
        "// Generated from EXPERIMENTAL AttoLang hardware subset (int profile)\n\
         // int is signed 64-bit and bool is one bit\n\
         // Checked arithmetic: on overflow out_fault is 1 and out_result is 0\n",
    );
    for f in library.functions().iter().filter(|f| !f.needs_cycles()) {
        out.push('\n');
        module(f, &mut out);
    }
    for a in library.actors() {
        out.push('\n');
        match &a.steps {
            None => turn_module(a, &mut out),
            Some(steps) => steps_module(a, steps, &mut out),
        }
        out.push('\n');
        actor(a, &mut out);
    }
    for p in library.pipelines() {
        out.push('\n');
        pipeline(p, library, &mut out);
    }
    out
}

fn logic(ty: Ty) -> String {
    match ty {
        Ty::Int(IntTy { signed, bits }) => {
            let sign = if signed { "signed " } else { "" };
            format!("logic {sign}[{}:0]", bits - 1)
        }
        Ty::Bool => "logic".into(),
    }
}

fn module(f: &Function, out: &mut String) {
    let mut ports: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("    input {} in_{}", logic(p.ty), p.name))
        .collect();
    let ty = f.body.ty();
    ports.push(format!("    output {} out_result", logic(ty)));
    let mut body = Body::default();
    let (value, fault) = body.lower(&f.body);
    let wires = body.wires;
    if fault.is_some() {
        ports.push("    output logic out_fault".into());
    }
    let _ = write!(
        out,
        "module ores_{}(\n{}\n);\n{}",
        f.name,
        ports.join(",\n"),
        wires
    );
    let _ = match fault {
        None => writeln!(out, "    assign out_result = {};", value),
        Some(fault) => writeln!(
            out,
            "    assign out_fault = {};\n    assign out_result = out_fault ? {} : {};",
            fault,
            zero(ty),
            value
        ),
    };
    out.push_str("endmodule\n");
}

fn literal(v: Value) -> String {
    match v {
        Value::Int(IntTy { signed, bits }, v) => {
            let (sign, digits) = (if signed { "s" } else { "" }, bits as usize / 4);
            format!("{bits}'{sign}h{:0digits$x}", v & ((1 << bits) - 1))
        }
        Value::Bool(v) => format!("1'b{}", v as u8),
    }
}

fn zero(ty: Ty) -> String {
    match ty {
        Ty::Int(IntTy { signed, bits }) => {
            format!("{bits}'{}d0", if signed { "s" } else { "" })
        }
        Ty::Bool => "1'b0".into(),
    }
}

/// One turn as combinational logic. The new state is meaningless on a fault.
fn turn_module(a: &Actor, out: &mut String) {
    let mut ports: Vec<String> = a
        .turn_inputs()
        .iter()
        .map(|p| format!("    input {} in_{}", logic(p.ty), p.name))
        .collect();
    let mut body = Body::default();
    let (values, fault) = body.turn(&a.turn);
    let result = a.turn.ty();
    let mut fault = fault;
    // What leaves the actor: the reply, or whether to emit and the message.
    let mut results = vec![("result".to_string(), result, values[0].clone())];
    if let Some(e) = &a.emission {
        if let Some(name) = &e.result {
            body.wire(name, result, &values[0]);
        }
        let (emitted, f) = body.turn(&e.body);
        fault = either(fault, f);
        let fields = e.message.iter().map(|p| (format!("mail_{}", p.name), p.ty));
        let names = std::iter::once(("emit".to_string(), Ty::Bool)).chain(fields);
        results = names.zip(emitted).map(|((n, ty), v)| (n, ty, v)).collect();
    }
    for (name, ty, _) in &results {
        ports.push(format!("    output {} out_{name}", logic(*ty)));
    }
    for s in &a.state {
        let ty = logic(s.initial.ty());
        ports.push(format!("    output {ty} out_state_{}", s.name));
    }
    ports.push("    output logic out_fault".into());
    let fault = fault.unwrap_or_else(|| "1'b0".into());
    let _ = write!(
        out,
        "module ores_{}_turn(\n{}\n);\n{}    assign out_fault = {fault};\n",
        a.name,
        ports.join(",\n"),
        body.wires,
    );
    for (name, ty, v) in results {
        let none = zero(ty);
        let _ = writeln!(out, "    assign out_{name} = out_fault ? {none} : {v};");
    }
    for (s, v) in a.state.iter().zip(&values[1..]) {
        let _ = writeln!(out, "    assign out_state_{} = {v};", s.name);
    }
    out.push_str("endmodule\n");
}

/// One turn divided into steps. The outputs are valid in its last cycle.
///
/// The inputs do not change during a turn, so every register can take a new
/// value on every edge: it is right from the end of its step on.
fn steps_module(a: &Actor, steps: &Steps, out: &mut String) {
    let mut ports = vec!["    input logic clk".to_string()];
    for p in a.turn_inputs() {
        ports.push(format!("    input {} in_{}", logic(p.ty), p.name));
    }
    for p in a.turn_outputs() {
        ports.push(format!("    output {} out_{}", logic(p.ty), p.name));
    }
    let name = &a.name;
    let _ = writeln!(out, "module ores_{name}_turn(\n{}\n);", ports.join(",\n"));
    let nodes = &steps.nodes;
    let kept = steps.kept();
    // How a step reads a value.
    let read = |id: usize, step: u32| match &nodes[id].op {
        Op::Input(name) => format!("in_{name}"),
        _ if steps.is_earlier(id, step) => format!("r_{id}"),
        _ => format!("v_{id}"),
    };
    let bits = |width: u32| match width {
        1 => String::new(),
        _ => format!(" [{}:0]", width - 1),
    };
    let mut step = 0;
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by_key(|&id| nodes[id].step);
    for id in order {
        let n = &nodes[id];
        let get = |id: &usize| read(*id, n.step);
        // A signed operand is written so that SystemVerilog extends its sign.
        let number = |id: &usize, signed: bool| match signed {
            true => format!("$signed({})", get(id)),
            false => get(id),
        };
        let v = match &n.op {
            Op::Input(_) => continue,
            Op::Const(v) => format!("{}'h{v:x}", n.width),
            Op::Add(a, b) => format!("{} + {}", get(a), get(b)),
            Op::Sub(a, b) => format!("{} - {}", get(a), get(b)),
            Op::Mul { signed, a, b } => {
                format!("{} * {}", number(a, *signed), number(b, *signed))
            }
            Op::Extract { of, low } if n.width == 1 => format!("{}[{low}]", get(of)),
            Op::Extract { of, low } => format!("{}[{}:{low}]", get(of), low + n.width - 1),
            Op::Concat { high, low } => format!("{{{}, {}}}", get(high), get(low)),
            Op::Extend { signed, of } => {
                let width = nodes[*of].width;
                let extra = n.width - width;
                match (signed, width) {
                    (false, _) => format!("{{{extra}'h0, {}}}", get(of)),
                    (true, 1) => format!("{{{}{{{}}}}}", n.width, get(of)),
                    (true, _) => {
                        format!("{{{{{extra}{{{0}[{1}]}}}}, {0}}}", get(of), width - 1)
                    }
                }
            }
            Op::Less { signed, a, b } => {
                format!("{} < {}", number(a, *signed), number(b, *signed))
            }
            Op::Eq(a, b) => format!("{} == {}", get(a), get(b)),
            Op::And(a, b) => format!("{} & {}", get(a), get(b)),
            Op::Or(a, b) => format!("{} | {}", get(a), get(b)),
            Op::Xor(a, b) => format!("{} ^ {}", get(a), get(b)),
            Op::Not(a) => format!("~{}", get(a)),
            Op::Mux { cond, yes, no } => format!("{} ? {} : {}", get(cond), get(yes), get(no)),
        };
        if n.step > step {
            step = n.step;
            let _ = writeln!(out, "    // From cycle {step}");
        }
        let _ = writeln!(out, "    wire{} v_{id} = {v};", bits(n.width));
        if kept[id] {
            let _ = writeln!(out, "    logic{} r_{id};", bits(n.width));
        }
    }
    if kept.contains(&true) {
        out.push_str("    always_ff @(posedge clk) begin\n");
        for id in (0..nodes.len()).filter(|&id| kept[id]) {
            let _ = writeln!(out, "        r_{id} <= v_{id};");
        }
        out.push_str("    end\n");
    }
    let last = steps.last();
    for (name, id) in &steps.outputs {
        let _ = writeln!(out, "    assign out_{name} = {};", read(*id, last));
    }
    out.push_str("endmodule\n");
}

/// A register of the slot where a turn leaves its reply or emitted message.
pub(super) struct SlotField {
    pub reg: String,
    /// The output port that shows it.
    pub port: String,
    pub ty: Ty,
    /// The wire with its next value.
    pub staged: String,
}

/// The slot of an actor: its `full` flag, the wire that says whether a turn
/// fills it (`None` if every turn does), and its fields.
pub(super) fn slot(a: &Actor) -> (&'static str, Option<&'static str>, Vec<SlotField>) {
    let field = |reg: &str, port: &str, ty, staged: &str| SlotField {
        reg: reg.into(),
        port: port.into(),
        ty,
        staged: staged.into(),
    };
    match &a.emission {
        None => {
            let error = field("reply_error", "out_error", Ty::Bool, "failed");
            let reply = field("reply", "out_reply", a.turn.ty(), "result");
            ("reply_full", None, vec![error, reply])
        }
        Some(e) => {
            let fields = e.message.iter().map(|Param { name: f, ty }| {
                let (reg, port) = (format!("slot_{f}"), format!("out_{f}"));
                field(&reg, &port, *ty, &format!("emitted_{f}"))
            });
            ("pending", Some("emits"), fields.collect())
        }
    }
}

/// Mailbox, state, outgoing slot and failure flag of a serial actor. The rules
/// are in atto-spec `proposals/clocked-hardware-actors-v1.md`.
fn actor(a: &Actor, out: &mut String) {
    let (name, capacity) = (&a.name, a.capacity);
    let (full, fills, slot) = slot(a);
    let width = count_width(capacity);
    let mut ports = vec![
        "input logic clk".to_string(),
        "input logic rst".into(),
        "input logic in_valid".into(),
    ];
    for f in &a.message {
        ports.push(format!("input {} in_{}", logic(f.ty), f.name));
    }
    ports.extend([
        "output logic in_ready".into(),
        "output logic out_valid".into(),
    ]);
    for f in &slot {
        ports.push(format!("output {} {}", logic(f.ty), f.port));
    }
    ports.extend([
        "input logic out_ready".into(),
        "output logic fault".into(),
        "input logic restart".into(),
    ]);
    let mut regs = String::new();
    let mut resets = String::new();
    let mut shifts = String::new();
    let mut commits = String::new();
    let mut wires = String::new();
    let mut pins = Vec::new();
    for f in &a.message {
        let (f, ty) = (&f.name, logic(f.ty));
        pins.push(format!(".in_mail_{f}(mail_0_{f})"));
        for k in 0..capacity {
            let _ = writeln!(regs, "    {ty} mail_{k}_{f};");
            let _ = writeln!(resets, "            mail_{k}_{f} <= 0;");
            let _ = writeln!(
                shifts,
                "            if (push && left == {width}'d{k}) mail_{k}_{f} <= in_{f};"
            );
            if k + 1 < capacity {
                let _ = writeln!(
                    shifts,
                    "            else if (run) mail_{k}_{f} <= mail_{}_{f};",
                    k + 1
                );
            }
        }
    }
    for s in &a.state {
        let (ty, initial) = (logic(s.initial.ty()), literal(s.initial));
        let s = &s.name;
        let _ = writeln!(regs, "    {ty} state_{s};");
        let _ = writeln!(resets, "            state_{s} <= {initial};");
        let _ = writeln!(wires, "    {ty} next_{s};");
        let _ = writeln!(
            commits,
            "            if (run && !failed) state_{s} <= next_{s};"
        );
        pins.push(format!(".in_state_{s}(state_{s})"));
        pins.push(format!(".out_state_{s}(next_{s})"));
    }
    let mut slot_regs = format!("    logic {full};\n");
    let mut shown = format!("    assign out_valid = !rst && {full};\n");
    let mut slot_resets = format!("            {full} <= 0;\n");
    let mut stage = format!("                {full} <= {};\n", fills.unwrap_or("1"));
    let mut clear = format!("                {full} <= 0;\n");
    for SlotField {
        reg,
        port,
        ty,
        staged,
    } in &slot
    {
        let _ = writeln!(slot_regs, "    {} {reg};", logic(*ty));
        let _ = writeln!(shown, "    assign {port} = {reg};");
        let _ = writeln!(slot_resets, "            {reg} <= 0;");
        let _ = writeln!(stage, "                {reg} <= {staged};");
        let _ = writeln!(clear, "                {reg} <= 0;");
    }
    // Wires from the turn logic.
    let mut outputs = String::new();
    match &a.emission {
        None => {
            let _ = writeln!(outputs, "    {} result;", logic(a.turn.ty()));
            pins.push(".out_result(result)".into());
        }
        Some(e) => {
            let _ = writeln!(outputs, "    logic emits;");
            pins.push(".out_emit(emits)".into());
            for f in &e.message {
                let _ = writeln!(outputs, "    {} emitted_{};", logic(f.ty), f.name);
                pins.push(format!(".out_mail_{0}(emitted_{0})", f.name));
            }
        }
    }
    let output = match &a.emission {
        None => "the reply",
        Some(_) => "a message",
    };
    pins.push(".out_fault(failed)".into());
    let ready = format!("count != {width}'d0 && !faulted && (!{full} || out_ready)");
    let mut run = format!("    wire run = {ready};");
    let (mut first_step, mut next_step) = (String::new(), String::new());
    if a.cycles > 1 {
        pins.insert(0, ".clk(clk)".into());
        let (width, last) = (step_width(a.cycles), a.cycles - 1);
        let _ = writeln!(regs, "    // Cycles that the current turn has used.");
        let _ = writeln!(regs, "    logic [{}:0] step;", width - 1);
        run = format!(
            "    // All of this stays true until the turn ends, so a turn never pauses.
    wire busy = {ready};
    // Everything that a turn does happens at the end of its last cycle.
    wire run = step == {width}'d{last};"
        );
        first_step = "            step <= 0;\n".into();
        next_step = format!(
            "            if (run) step <= 0;
            else if (busy) step <= step + {width}'d1;\n"
        );
    }
    let _ = write!(
        out,
        "module ores_{name}(
    {ports}
);
    // mail_0 is the oldest of `count` messages.
    logic [{high}:0] count;
{regs}{slot_regs}    logic faulted;
    assign in_ready = !rst && count != {width}'d{capacity};
{shown}    assign fault = !rst && faulted;
    // A turn needs a message, a working actor and somewhere to put {output}.
{run}
    wire push = in_valid && in_ready;
    wire [{high}:0] left = run ? count - {width}'d1 : count;
{outputs}    logic failed;
{wires}    ores_{name}_turn turn({pins});
    always_ff @(posedge clk) begin
        if (rst) begin
            count <= 0;
{first_step}{resets}{slot_resets}            faulted <= 0;
        end else begin
            count <= push ? left + {width}'d1 : left;
{next_step}{shifts}{commits}            if (run) begin
{stage}            end else if (out_ready) begin
{clear}            end
            faulted <= run ? failed : faulted && !restart;
        end
    end
endmodule
",
        ports = ports.join(",\n    "),
        high = width - 1,
        pins = pins.join(", "),
    );
}

/// The actors of a pipeline, each output connected to the next mailbox. Every
/// connected port is a function of registers and `rst`, so no path runs
/// through two actors in one cycle.
fn pipeline(p: &Pipeline, library: &Library, out: &mut String) {
    let stages = stages(p, library);
    let (first, last) = (stages[0], stages[stages.len() - 1]);
    let mut ports = vec![
        "input logic clk".to_string(),
        "input logic rst".into(),
        "input logic in_valid".into(),
    ];
    for f in &first.message {
        ports.push(format!("input {} in_{}", logic(f.ty), f.name));
    }
    ports.push("output logic in_ready".into());
    ports.push("output logic out_valid".into());
    for f in emitted(last) {
        ports.push(format!("output {} out_{}", logic(f.ty), f.name));
    }
    ports.push("input logic out_ready".into());
    for k in 0..stages.len() {
        ports.push(format!("output logic fault_{k}"));
        ports.push(format!("input logic restart_{k}"));
    }
    let mut body = String::new();
    for (k, a) in stages.iter().enumerate() {
        let (from, to) = (format!("link_{k}"), format!("link_{}", k + 1));
        let from = if k == 0 { "in" } else { &from };
        let to = if k + 1 == stages.len() { "out" } else { &to };
        if to != "out" {
            let _ = writeln!(body, "    logic {to}_valid;\n    logic {to}_ready;");
            for f in emitted(a) {
                let _ = writeln!(body, "    {} {to}_{};", logic(f.ty), f.name);
            }
        }
        let mut pins = vec![".clk(clk)".to_string(), ".rst(rst)".into()];
        pins.push(format!(".in_valid({from}_valid)"));
        for Param { name: f, .. } in &a.message {
            pins.push(format!(".in_{f}({from}_{f})"));
        }
        pins.push(format!(".in_ready({from}_ready)"));
        pins.push(format!(".out_valid({to}_valid)"));
        for Param { name: f, .. } in emitted(a) {
            pins.push(format!(".out_{f}({to}_{f})"));
        }
        pins.push(format!(".out_ready({to}_ready)"));
        pins.push(format!(".fault(fault_{k}), .restart(restart_{k})"));
        let _ = writeln!(body, "    ores_{} stage_{k}({});", a.name, pins.join(", "));
    }
    let _ = write!(
        out,
        "module ores_{}(\n    {}\n);\n{body}endmodule\n",
        p.name,
        ports.join(",\n    ")
    );
}

pub(super) fn stages<'a>(p: &Pipeline, library: &'a Library) -> Vec<&'a Actor> {
    let actor = |name: &String| library.actor(name).expect("admitted stage");
    p.stages.iter().map(actor).collect()
}

/// Fields of the message class that a stage emits.
pub(super) fn emitted(a: &Actor) -> &[Param] {
    &a.emission.as_ref().expect("a stage emits").message
}

/// Bits that count the cycles of a turn, from 0.
pub(super) fn step_width(cycles: u32) -> u32 {
    u32::BITS - (cycles - 1).leading_zeros()
}

/// Bits that hold 0 to `capacity`.
pub(super) fn count_width(capacity: usize) -> u32 {
    (usize::BITS - capacity.leading_zeros()).max(2)
}

#[derive(Default)]
struct Body {
    wires: String,
    next: usize,
    /// The wire of each variable; a reused name replaces an ended one.
    locals: HashMap<String, String>,
}

impl Body {
    /// Returns the value of each output, and the fault condition.
    fn turn(&mut self, t: &Turn) -> (Vec<String>, Option<String>) {
        match t {
            Turn::Let { name, value, body } => {
                let fault = self.bind(name, value);
                let (values, f) = self.turn(body);
                (values, either(fault, f))
            }
            Turn::If { cond, yes, no } => {
                let (c, fault) = self.lower(cond);
                let (yes, fy) = self.turn(yes);
                let (no, fnn) = self.turn(no);
                let pairs = yes.iter().zip(&no);
                let values = pairs.map(|(y, n)| format!("({c} ? {y} : {n})")).collect();
                (values, either(fault, select_fault(&c, fy, fnn)))
            }
            Turn::Done(outputs) => {
                let (mut values, mut fault) = (Vec::new(), None);
                for e in outputs {
                    let (v, f) = self.lower(e);
                    values.push(v);
                    fault = either(fault, f);
                }
                (values, fault)
            }
        }
    }

    /// Give a variable its own wire; returns the fault of its value.
    fn bind(&mut self, name: &str, value: &Expr) -> Option<String> {
        let (v, fault) = self.lower(value);
        self.wire(name, value.ty(), &v);
        fault
    }

    fn wire(&mut self, name: &str, ty: Ty, v: &str) {
        let ty = logic(ty).replace("logic", "wire");
        let wire = format!("l_{}", self.next);
        self.next += 1;
        let _ = writeln!(self.wires, "    {ty} {wire} = {v};");
        self.locals.insert(name.to_string(), wire);
    }

    /// Returns the value and the condition under which computing it faults.
    /// Both operands of an operator are names or literals of one type, so comparisons are
    /// signed and the wider wires below sign-extend their operands.
    fn lower(&mut self, e: &Expr) -> (String, Option<String>) {
        match e {
            Expr::Input { name, .. } => (format!("in_{}", name), None),
            Expr::Local { name, .. } => (self.locals[name].clone(), None),
            Expr::Let { name, value, body } => {
                let fv = self.bind(name, value);
                let (v, fb) = self.lower(body);
                (v, either(fv, fb))
            }
            Expr::Const(v) => (literal(*v), None),
            Expr::Arith { op, ty, lhs, rhs } => {
                let (a, fa) = self.lower(lhs);
                let (b, fb) = self.lower(rhs);
                let n = self.next;
                self.next += 1;
                let (bits, high) = (ty.bits, ty.bits - 1);
                // The exact result: one more bit, or twice as many.
                let (op, top) = match op {
                    ArithOp::Add => ("+", bits),
                    ArithOp::Sub => ("-", bits),
                    ArithOp::Mul => ("*", 2 * bits - 1),
                    ArithOp::Div | ArithOp::Rem => unreachable!("divided into steps"),
                };
                let sign = if ty.signed { "signed " } else { "" };
                let _ = write!(
                    self.wires,
                    "    wire {sign}[{top}:0] t_{n} = {a} {op} {b};\n    \
                 wire {sign}[{high}:0] v_{n} = t_{n}[{high}:0];\n"
                );
                // It fits if every extra bit repeats the sign, or is zero for
                // an unsigned type.
                let fault = match (ty.signed, top == bits) {
                    (true, true) => format!("(t_{n}[{top}] ^ t_{n}[{high}])"),
                    (false, true) => format!("t_{n}[{top}]"),
                    (true, false) => {
                        format!("(t_{n}[{top}:{bits}] != {{{bits}{{t_{n}[{high}]}}}})")
                    }
                    (false, false) => format!("(|t_{n}[{top}:{bits}])"),
                };
                (format!("v_{n}"), either(either(fa, fb), Some(fault)))
            }
            Expr::Compare { op, lhs, rhs } => {
                let (a, fa) = self.lower(lhs);
                let (b, fb) = self.lower(rhs);
                let op = match op {
                    CmpOp::Eq => "==",
                    CmpOp::Ne => "!=",
                    CmpOp::Lt => "<",
                    CmpOp::Le => "<=",
                    CmpOp::Gt => ">",
                    CmpOp::Ge => ">=",
                };
                (format!("({} {} {})", a, op, b), either(fa, fb))
            }
            Expr::Logic { op, lhs, rhs } => {
                let (a, fa) = self.lower(lhs);
                let (b, fb) = self.lower(rhs);
                let (symbol, reached) = match op {
                    LogicOp::And => ("&", a.clone()),
                    LogicOp::Or => ("|", format!("(!{})", a)),
                };
                let fb = fb.map(|fb| format!("({} & {})", reached, fb));
                (format!("({} {} {})", a, symbol, b), either(fa, fb))
            }
            Expr::Convert { ty, value } => {
                let (a, fa) = self.lower(value);
                let from = value.int_ty();
                let n = self.next;
                self.next += 1;
                let sign = |ty: IntTy| if ty.signed { "signed " } else { "" };
                let (top, high) = (from.bits - 1, ty.bits - 1);
                // A wider wire repeats the sign of a signed value.
                let part = if high < top {
                    format!("[{high}:0]")
                } else {
                    String::new()
                };
                let _ = write!(
                    self.wires,
                    "    wire {}[{top}:0] t_{n} = {a};\n    wire {}[{high}:0] v_{n} = t_{n}{part};\n",
                    sign(from),
                    sign(*ty)
                );
                let fault = match from.fit(*ty) {
                    Fit::Always => None,
                    Fit::ZeroFrom(low) if low == top => Some(format!("t_{n}[{top}]")),
                    Fit::ZeroFrom(low) => Some(format!("(|t_{n}[{top}:{low}])")),
                    Fit::SignFrom(low) => Some(format!(
                        "(t_{n}[{top}:{low}] != {{{}{{t_{n}[{top}]}}}})",
                        from.bits - low
                    )),
                };
                (format!("v_{n}"), either(fa, fault))
            }
            Expr::Not(e) => {
                let (a, fa) = self.lower(e);
                (format!("(!{})", a), fa)
            }
            Expr::If { cond, yes, no } => {
                let (c, fc) = self.lower(cond);
                let (y, fy) = self.lower(yes);
                let (n, fnn) = self.lower(no);
                let arm = select_fault(&c, fy, fnn);
                (format!("({} ? {} : {})", c, y, n), either(fc, arm))
            }
            Expr::Call {
                function,
                args,
                ty,
                faults,
            } => {
                let mut fault = None;
                let mut ports = Vec::new();
                for (name, arg) in args {
                    let (v, f) = self.lower(arg);
                    fault = either(fault, f);
                    ports.push(format!(".in_{}({})", name, v));
                }
                let n = self.next;
                self.next += 1;
                ports.push(format!(".out_result(r_{n})"));
                let ty = logic(*ty).replace("logic", "wire");
                let _ = writeln!(self.wires, "    {ty} r_{n};");
                if *faults {
                    let _ = writeln!(self.wires, "    wire e_{n};");
                    ports.push(format!(".out_fault(e_{n})"));
                    fault = either(fault, Some(format!("e_{n}")));
                }
                let ports = ports.join(", ");
                let _ = writeln!(self.wires, "    ores_{function} u_{n}({ports});");
                (format!("r_{n}"), fault)
            }
        }
    }
}

/// Only the selected arm can fault.
fn select_fault(c: &str, yes: Option<String>, no: Option<String>) -> Option<String> {
    let or_zero = |f: Option<String>| f.unwrap_or_else(|| "1'b0".into());
    (yes.is_some() || no.is_some()).then(|| format!("({c} ? {} : {})", or_zero(yes), or_zero(no)))
}

fn either(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("({a} | {b})")),
        (a, b) => a.or(b),
    }
}
