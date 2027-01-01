//! SystemVerilog back end for the `int` profile: one module per function.

use crate::int_hir::{ArithOp, CmpOp, Expr, Function, Library, LogicOp, Ty, Value};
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
    out
}

fn logic(ty: Ty) -> &'static str {
    match ty {
        Ty::Int => "logic signed [63:0]",
        Ty::Bool => "logic",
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
            if ty == Ty::Int { "64'sd0" } else { "1'b0" },
            value
        ),
    };
    out.push_str("endmodule\n");
}

#[derive(Default)]
struct Body {
    wires: String,
    next: usize,
    /// The wire of each variable; a reused name replaces an ended one.
    locals: HashMap<String, String>,
}

impl Body {
    /// Returns the value and the condition under which computing it faults.
    /// Every `int` operand is a signed 64-bit name or literal, so comparisons are
    /// signed and the 65-bit wires below sign-extend their operands.
    fn lower(&mut self, e: &Expr) -> (String, Option<String>) {
        let either = |a: Option<String>, b: Option<String>| match (a, b) {
            (Some(a), Some(b)) => Some(format!("({} | {})", a, b)),
            (a, b) => a.or(b),
        };
        match e {
            Expr::Input { name, .. } => (format!("in_{}", name), None),
            Expr::Local { name, .. } => (self.locals[name].clone(), None),
            Expr::Let { name, value, body } => {
                let ty = logic(value.ty()).replace("logic", "wire");
                let (v, fv) = self.lower(value);
                let wire = format!("l_{}", self.next);
                self.next += 1;
                let _ = writeln!(self.wires, "    {ty} {wire} = {v};");
                self.locals.insert(name.clone(), wire);
                let (v, fb) = self.lower(body);
                (v, either(fv, fb))
            }
            Expr::Const(Value::Int(v)) => (format!("64'sh{:016x}", v), None),
            Expr::Const(Value::Bool(v)) => (format!("1'b{}", *v as u8), None),
            Expr::Arith { op, lhs, rhs } => {
                let (a, fa) = self.lower(lhs);
                let (b, fb) = self.lower(rhs);
                let n = self.next;
                self.next += 1;
                let op = match op {
                    ArithOp::Add => "+",
                    ArithOp::Sub => "-",
                };
                let _ = write!(
                    self.wires,
                    "    wire signed [64:0] t_{n} = {a} {op} {b};\n    \
                 wire signed [63:0] v_{n} = t_{n}[63:0];\n"
                );
                // The exact result fits when both top bits agree.
                let fault = format!("(t_{n}[64] ^ t_{n}[63])");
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
                // Only the selected arm can fault.
                let arm = (fy.is_some() || fnn.is_some()).then(|| {
                    let or_zero = |f: Option<String>| f.unwrap_or_else(|| "1'b0".into());
                    format!("({} ? {} : {})", c, or_zero(fy), or_zero(fnn))
                });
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
