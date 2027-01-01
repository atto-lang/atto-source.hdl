//! SystemVerilog back end for the `int` profile: one module per function, and
//! two per actor: the logic of a turn, and the registers around it.

use crate::int_hir::{
    Actor, ArithOp, CmpOp, Expr, Function, IntTy, Library, LogicOp, Turn, Ty, Value,
};
use std::collections::HashMap;
use std::fmt::Write;

pub fn emit(library: &Library) -> String {
    let mut out = String::from(
        "// Generated from EXPERIMENTAL AttoLang hardware subset (int profile)\n\
         // int is signed 64-bit and bool is one bit\n\
         // Checked arithmetic: on overflow out_fault is 1 and out_result is 0\n",
    );
    for f in library.functions() {
        out.push('\n');
        module(f, &mut out);
    }
    for a in library.actors() {
        out.push('\n');
        turn_module(a, &mut out);
        out.push('\n');
        actor(a, &mut out);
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
    let reply = a.turn.ty();
    ports.push(format!("    output {} out_result", logic(reply)));
    for s in &a.state {
        let ty = logic(s.initial.ty());
        ports.push(format!("    output {ty} out_state_{}", s.name));
    }
    ports.push("    output logic out_fault".into());
    let fault = fault.unwrap_or_else(|| "1'b0".into());
    let _ = write!(
        out,
        "module ores_{}_turn(\n{}\n);\n{}    assign out_fault = {fault};\n    \
         assign out_result = out_fault ? {} : {};\n",
        a.name,
        ports.join(",\n"),
        body.wires,
        zero(reply),
        values[0],
    );
    for (s, v) in a.state.iter().zip(&values[1..]) {
        let _ = writeln!(out, "    assign out_state_{} = {v};", s.name);
    }
    out.push_str("endmodule\n");
}

/// Mailbox, state, reply and failure flag of a serial actor. The rules are in
/// atto-spec `proposals/clocked-hardware-actors-v1.md`.
fn actor(a: &Actor, out: &mut String) {
    let (name, capacity) = (&a.name, a.capacity);
    let reply = a.turn.ty();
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
        "output logic out_error".into(),
        format!("output {} out_reply", logic(reply)),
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
    pins.push(".out_result(result)".into());
    pins.push(".out_fault(failed)".into());
    let _ = write!(
        out,
        "module ores_{name}(
    {ports}
);
    // mail_0 is the oldest of `count` messages.
    logic [{high}:0] count;
{regs}    logic reply_full;
    logic reply_error;
    {ty} reply;
    logic faulted;
    assign in_ready = !rst && count != {width}'d{capacity};
    assign out_valid = !rst && reply_full;
    assign out_error = reply_error;
    assign out_reply = reply;
    assign fault = !rst && faulted;
    // A turn needs a message, a working actor and somewhere to put the reply.
    wire run = count != {width}'d0 && !faulted && (!reply_full || out_ready);
    wire push = in_valid && in_ready;
    wire [{high}:0] left = run ? count - {width}'d1 : count;
    {ty} result;
    logic failed;
{wires}    ores_{name}_turn turn({pins});
    always_ff @(posedge clk) begin
        if (rst) begin
            count <= 0;
{resets}            reply_full <= 0;
            reply_error <= 0;
            reply <= 0;
            faulted <= 0;
        end else begin
            count <= push ? left + {width}'d1 : left;
{shifts}{commits}            if (run) begin
                reply_full <= 1;
                reply_error <= failed;
                reply <= result;
            end else if (out_ready) begin
                reply_full <= 0;
                reply_error <= 0;
                reply <= 0;
            end
            faulted <= run ? failed : faulted && !restart;
        end
    end
endmodule
",
        ports = ports.join(",\n    "),
        high = width - 1,
        ty = logic(reply),
        pins = pins.join(", "),
    );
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
    /// Returns the reply, then each new state field, and the fault condition.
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
            Turn::Done { reply, state } => {
                let (value, mut fault) = self.lower(reply);
                let mut values = vec![value];
                for e in state {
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
        let ty = logic(value.ty()).replace("logic", "wire");
        let (v, fault) = self.lower(value);
        let wire = format!("l_{}", self.next);
        self.next += 1;
        let _ = writeln!(self.wires, "    {ty} {wire} = {v};");
        self.locals.insert(name.to_string(), wire);
        fault
    }

    /// Returns the value and the condition under which computing it faults.
    /// Both operands of an operator are names or literals of one type, so comparisons are
    /// signed and the 65-bit wires below sign-extend their operands.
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
                let op = match op {
                    ArithOp::Add => "+",
                    ArithOp::Sub => "-",
                };
                let sign = if ty.signed { "signed " } else { "" };
                let (top, high) = (ty.bits, ty.bits - 1);
                let _ = write!(
                    self.wires,
                    "    wire {sign}[{top}:0] t_{n} = {a} {op} {b};\n    \
                 wire {sign}[{high}:0] v_{n} = t_{n}[{high}:0];\n"
                );
                // One more bit holds the exact result. It fits if that bit
                // repeats the sign, or is zero for an unsigned type.
                let fault = if ty.signed {
                    format!("(t_{n}[{top}] ^ t_{n}[{high}])")
                } else {
                    format!("t_{n}[{top}]")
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
