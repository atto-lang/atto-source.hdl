//! CIRCT back end for the `int` profile: one `hw.module` per function, with
//! the same port names as the SystemVerilog back end. CIRCT integers have no
//! sign, so signedness is explicit in the operations.

use crate::int_hir::{ArithOp, CmpOp, Expr, Function, Library, LogicOp, Ty, Value};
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
    out
}

fn spell(ty: Ty) -> &'static str {
    match ty {
        Ty::Int => "i64",
        Ty::Bool => "i1",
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
    let mut body = Body {
        out,
        next: 0,
        locals: HashMap::new(),
    };
    let (value, fault) = body.value(&f.body);
    let ty = spell(ty);
    match fault {
        None => {
            let _ = writeln!(out, "  hw.output {} : {}", value, ty);
        }
        Some(fault) => {
            let zero = body.constant(match f.body.ty() {
                Ty::Int => Value::Int(0),
                Ty::Bool => Value::Bool(false),
            });
            let gated = body.op(format!("comb.mux {}, {}, {} : {}", fault, zero, value, ty));
            let _ = writeln!(out, "  hw.output {}, {} : {}, i1", gated, fault, ty);
        }
    }
    out.push_str("}\n");
}

struct Body<'a> {
    out: &'a mut String,
    next: usize,
    /// The SSA value of each variable; a reused name replaces an ended one.
    locals: HashMap<String, String>,
}

impl Body<'_> {
    /// Emit one operation and return its new SSA value.
    fn op(&mut self, text: String) -> String {
        let name = format!("%{}", self.next);
        self.next += 1;
        let _ = writeln!(self.out, "  {} = {}", name, text);
        name
    }

    fn constant(&mut self, v: Value) -> String {
        self.op(match v {
            Value::Int(v) => format!("hw.constant {} : i64", v),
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

    fn sign_extend(&mut self, a: &str) -> String {
        let sign = self.op(format!("comb.extract {} from 63 : (i64) -> i1", a));
        self.op(format!("comb.concat {}, {} : i1, i64", sign, a))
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
            Expr::Arith { op, lhs, rhs } => {
                let (a, fa) = self.value(lhs);
                let (b, fb) = self.value(rhs);
                let operands = self.either(fa, fb);
                let (a, b) = (self.sign_extend(&a), self.sign_extend(&b));
                let op = match op {
                    ArithOp::Add => "add",
                    ArithOp::Sub => "sub",
                };
                let t = self.op(format!("comb.{} {}, {} : i65", op, a, b));
                let v = self.op(format!("comb.extract {} from 0 : (i65) -> i64", t));
                // The exact result fits when both top bits agree.
                let top = self.op(format!("comb.extract {} from 64 : (i65) -> i1", t));
                let sign = self.op(format!("comb.extract {} from 63 : (i65) -> i1", t));
                let fault = self.op(format!("comb.xor {}, {} : i1", top, sign));
                (v, self.either(operands, Some(fault)))
            }
            Expr::Compare { op, lhs, rhs } => {
                let (a, fa) = self.value(lhs);
                let (b, fb) = self.value(rhs);
                let op = match op {
                    CmpOp::Eq => "eq",
                    CmpOp::Ne => "ne",
                    CmpOp::Lt => "slt",
                    CmpOp::Le => "sle",
                    CmpOp::Gt => "sgt",
                    CmpOp::Ge => "sge",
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
                // Only the selected arm can fault.
                let arm = (fy.is_some() || fnn.is_some()).then(|| {
                    let fy = fy.unwrap_or_else(|| self.constant(Value::Bool(false)));
                    let fnn = fnn.unwrap_or_else(|| self.constant(Value::Bool(false)));
                    self.op(format!("comb.mux {}, {}, {} : i1", c, fy, fnn))
                });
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
