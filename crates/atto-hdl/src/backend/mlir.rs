//! CIRCT back end: textual MLIR in the `hw` and `comb` dialects.
//!
//! Port names match the SystemVerilog back end (`in_<name>`, `out_result`)
//! and the module keeps the `ores_` prefix, so Verilog exported by CIRCT can
//! be checked against the existing RTL with the same Yosys miter and
//! testbenches. Run it through a pinned CIRCT, for example:
//!
//! ```text
//! circt-opt design.mlir --export-verilog -o /dev/null > design.sv
//! ```
//!
//! No CIRCT library is linked: the compiler only writes text, and the CIRCT
//! version used to lower it is part of the evidence record.

use crate::hir::{BinOp, Expr, Module};
use std::fmt::Write;

pub fn emit(m: &Module) -> String {
    let mut out = String::new();
    out.push_str(
        "// Generated from EXPERIMENTAL AttoLang hardware subset (CIRCT hw/comb dialects)\n",
    );
    out.push_str("// Unsigned arithmetic wraps at output width\n");
    let ports: Vec<String> = m
        .inputs
        .iter()
        .map(|p| format!("in %in_{} : i{}", p.name, p.width))
        .chain(std::iter::once(format!(
            "out out_result : i{}",
            m.result_width
        )))
        .collect();
    let _ = writeln!(out, "hw.module @ores_{}({}) {{", m.name, ports.join(", "));
    let mut body = Body {
        out: &mut out,
        next: 0,
    };
    let result = body.value(&m.body);
    let _ = writeln!(out, "  hw.output {} : i{}", result, m.result_width);
    out.push_str("}\n");
    out
}

struct Body<'a> {
    out: &'a mut String,
    next: usize,
}

impl Body<'_> {
    fn fresh(&mut self) -> String {
        let name = format!("%{}", self.next);
        self.next += 1;
        name
    }

    /// Emit operations for `e` in post-order and return its SSA value.
    fn value(&mut self, e: &Expr) -> String {
        match e {
            Expr::Input { name, .. } => format!("%in_{}", name),
            Expr::Literal { value, width } => {
                let v = self.fresh();
                let _ = writeln!(
                    self.out,
                    "  {} = hw.constant {}",
                    v,
                    constant(*value, *width)
                );
                v
            }
            Expr::Binary {
                op,
                lhs,
                rhs,
                width,
            } => {
                let (a, b) = (self.value(lhs), self.value(rhs));
                let v = self.fresh();
                let _ = writeln!(
                    self.out,
                    "  {} = comb.{} {}, {} : i{}",
                    v,
                    mnemonic(*op),
                    a,
                    b,
                    width
                );
                v
            }
        }
    }
}

fn mnemonic(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "sub",
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::Xor => "xor",
    }
}

/// `hw.constant` operand in CIRCT's canonical form: `true`/`false` for i1,
/// otherwise the signed (two's complement) decimal value of the bits.
fn constant(value: u64, width: u32) -> String {
    if width == 1 {
        return if value == 1 {
            "true".into()
        } else {
            "false".into()
        };
    }
    let signed = if width < 64 && value >= 1u64 << (width - 1) {
        value as i128 - (1i128 << width)
    } else if width == 64 {
        value as i64 as i128
    } else {
        value as i128
    };
    format!("{} : i{}", signed, width)
}

#[cfg(test)]
mod tests {
    use super::constant;

    #[test]
    fn constants_use_canonical_signed_form() {
        assert_eq!(constant(0, 1), "false");
        assert_eq!(constant(1, 1), "true");
        assert_eq!(constant(5, 8), "5 : i8");
        assert_eq!(constant(127, 8), "127 : i8");
        assert_eq!(constant(128, 8), "-128 : i8");
        assert_eq!(constant(255, 8), "-1 : i8");
        assert_eq!(constant(u64::MAX, 64), "-1 : i64");
        assert_eq!(constant(i64::MAX as u64, 64), "9223372036854775807 : i64");
    }
}
