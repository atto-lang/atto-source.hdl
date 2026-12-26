//! SystemVerilog back end. Output is byte-identical to `emitSystemVerilog`
//! in `src/compiler.mjs` for the scalar profile, so the existing Icarus and
//! Yosys evidence applies unchanged.

use crate::hir::{Expr, Module};
use std::fmt::Write;

pub fn emit(m: &Module) -> String {
    let mut ports: Vec<String> = m
        .inputs
        .iter()
        .map(|p| format!("    input logic [{}:0] in_{}", p.width - 1, p.name))
        .collect();
    ports.push(format!(
        "    output logic [{}:0] out_result",
        m.result_width - 1
    ));
    let mut out = String::new();
    out.push_str("// Generated from EXPERIMENTAL Oreslang hardware subset\n");
    out.push_str("// Unsigned arithmetic wraps at output width\n");
    let _ = write!(out, "module ores_{}(\n{}\n);\n", m.name, ports.join(",\n"));
    let _ = write!(
        out,
        "    assign out_result = {};\nendmodule\n",
        render(&m.body)
    );
    out
}

fn render(e: &Expr) -> String {
    match e {
        Expr::Input { name, .. } => format!("in_{}", name),
        Expr::Literal { value, width } => format!("{}'d{}", width, value),
        Expr::Binary { op, lhs, rhs, .. } => {
            format!("({} {} {})", render(lhs), op.symbol(), render(rhs))
        }
    }
}
