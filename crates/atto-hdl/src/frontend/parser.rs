//! Scalar combinational parser (port of `parseHardwareSourceProfile` in
//! `src/compiler.mjs`, ordinary profile). Produces typed [`hir::Module`]s.

use super::lexer::{Token, EOF};
use crate::error::{fail, Fail};
use crate::hir::{BinOp, Expr, Module, Port, MAX_EXPR_DEPTH};

const MAX_PARAMS: usize = 16;
const MAX_EXPR_NODES: usize = 1024;

const RTL_RESERVED: &[&str] = &[
    "module",
    "endmodule",
    "input",
    "output",
    "wire",
    "reg",
    "logic",
    "assign",
    "always",
    "generate",
    "endgenerate",
    "begin",
    "end",
    "result",
    "if",
    "else",
    "for",
    "while",
    "case",
    "function",
    "task",
    "parameter",
    "localparam",
    "integer",
    "signed",
    "unsigned",
    "default",
    "initial",
    "final",
    "interface",
    "package",
    "import",
    "export",
    "time",
    "tri",
    "wand",
    "wor",
    "supply0",
    "supply1",
];

pub(crate) fn is_ident(v: &str) -> bool {
    let mut cs = v.chars();
    cs.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(crate) fn rtl_ident(v: &str) -> bool {
    !RTL_RESERVED.contains(&v.to_ascii_lowercase().as_str()) && v != "out_result"
}

/// `u1`..`u64` width spelling (without range check).
fn width_spelling(v: &str) -> Option<&str> {
    let digits = v.strip_prefix('u')?;
    let mut cs = digits.chars();
    (cs.next().is_some_and(|c| ('1'..='9').contains(&c)) && cs.all(|c| c.is_ascii_digit()))
        .then_some(digits)
}

struct Parser<'a> {
    ts: &'a [Token],
    i: usize,
    name: String,
    params: Vec<Port>,
    return_width: Option<u32>,
    inferred_return: bool,
    expression_nodes: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &'a Token {
        &self.ts[self.i]
    }
    fn peek_at(&self, k: usize) -> Option<&'a str> {
        self.ts.get(self.i + k).map(|t| t.value.as_str())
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
    fn expect(&mut self, want: &str) -> Result<&'a Token, Fail> {
        let t = self.take();
        if t.value != want {
            return fail(
                "HDL_SYNTAX",
                t.at,
                format!("expected {}, got {}", want, t.value),
            );
        }
        Ok(t)
    }
    fn ident(&mut self) -> Result<String, Fail> {
        let t = self.take();
        if !is_ident(&t.value) {
            return fail("HDL_IDENT", t.at, "expected identifier");
        }
        if !rtl_ident(&t.value) {
            return fail("HDL_RESERVED", t.at, "identifier reserved by RTL backend");
        }
        Ok(t.value.clone())
    }
    fn width(&mut self) -> Result<u32, Fail> {
        let t = self.take();
        match width_spelling(&t.value)
            .and_then(|d| d.parse::<u32>().ok())
            .filter(|&w| w <= 64)
        {
            Some(w) => Ok(w),
            None => fail("HDL_WIDTH", t.at, "only unsigned u1..u64 are supported"),
        }
    }

    fn file_export(&mut self, exports: &mut Vec<String>) -> Result<(), Fail> {
        let at = self.expect("export")?.at;
        self.expect("pub")?;
        if self.is("[") {
            self.take();
            self.expect("pkg")?;
            self.expect("]")?;
            return fail(
                "HDL_PACKAGE_EXPORT_UNSUPPORTED",
                at,
                "RTL module has no package-private linker authority",
            );
        }
        if self.is("class") {
            return fail(
                "HDL_EXPORT_KIND_UNSUPPORTED",
                self.peek().at,
                "HDL cannot lower nominal class types",
            );
        }
        if self.is("fnc") {
            self.take();
        }
        let target = self.ident()?;
        self.expect(";")?;
        if exports.contains(&target) {
            return fail("HDL_EXPORT_DUPLICATE", at, "duplicate export");
        }
        exports.push(target);
        Ok(())
    }

    // Check every discarded operand before removing it from the circuit.
    // Checked arithmetic is not droppable: its fault would disappear too.
    fn arm_value(&mut self, depth: usize) -> Result<Expr, Fail> {
        let mut prefixes = 0;
        loop {
            let at = self.peek().at;
            if self.is("elif") || self.is("else") || self.is("fi") {
                return fail("HDL_SYNTAX", at, "missing final arm expression");
            }
            let value = self.expression(depth)?;
            if !self.is(",") && !self.is(";") {
                return Ok(value);
            }
            let semi = self.take().value == ";";
            if semi && (self.is("elif") || self.is("else") || self.is("fi")) {
                return Ok(value);
            }
            prefixes += 1;
            self.count_node(at)?;
            if prefixes > 32 || tree_depth(&value) > MAX_EXPR_DEPTH {
                return fail("HDL_EXPR_LIMIT", at, "arm prefix limit");
            }
            if value.may_fault() {
                return fail(
                    "HDL_DISCARDED_FAULT",
                    at,
                    "discarded checked arithmetic would hide an overflow; use wrapping_add/wrapping_sub or remove it",
                );
            }
        }
    }

    fn primary(&mut self, depth: usize) -> Result<Expr, Fail> {
        if depth > MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", self.peek().at, "expression nesting limit");
        }
        if self.is("if") || self.is("ifnot") || self.is("unless") {
            let mut arms = Vec::new();
            while arms.is_empty() || self.is("elif") {
                let negated = self.is("ifnot") || self.is("unless");
                let at = self.take().at;
                if arms.len() >= 17 {
                    return fail("HDL_EXPR_LIMIT", at, "at most 16 elif arms");
                }
                self.count_node(at)?;
                let lhs = self.expression(depth + 1)?;
                let invert = self.is("neq");
                self.expect(if invert { "neq" } else { "eq" })?;
                let rhs = self.expression(depth + 1)?;
                if lhs.width() != rhs.width() {
                    return fail("HDL_MISMATCH", at, "comparison widths differ");
                }
                self.expect("then")?;
                arms.push((at, lhs, rhs, invert != negated, self.arm_value(depth + 1)?));
            }
            self.expect("else")?;
            let mut tail = self.arm_value(depth + 1)?;
            self.expect("fi")?;
            for (at, lhs, rhs, invert, value) in arms.into_iter().rev() {
                let width = tail.width();
                if value.width() != width {
                    return fail("HDL_MISMATCH", at, "branch widths differ");
                }
                let (yes, no) = if invert { (tail, value) } else { (value, tail) };
                tail = Expr::Mux {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    yes: Box::new(yes),
                    no: Box::new(no),
                    width,
                };
            }
            return Ok(tail);
        }
        if self.is("(") {
            self.take();
            let e = self.expression(depth + 1)?;
            self.expect(")")?;
            return Ok(e);
        }
        if self.is("^") {
            return fail(
                "HDL_REMOVED_OPERATOR",
                self.peek().at,
                "single caret is statement return, not an expression operator; use ^^ for bitwise XOR",
            );
        }
        if self.is("Integer") && self.peek_at(1) == Some(".") {
            let where_at = self.take().at;
            self.take();
            let member = self.take();
            if member.value != "bit_xor" {
                return fail(
                    "HDL_INTRINSIC",
                    member.at,
                    "only Integer.bit_xor is supported by this HDL subset",
                );
            }
            if self.params.iter().any(|p| p.name == "Integer") {
                return fail(
                    "HDL_INTRINSIC_SHADOW",
                    where_at,
                    "Integer intrinsic conflicts with an input named Integer",
                );
            }
            self.expect("(")?;
            let a = self.expression(depth + 1)?;
            self.expect(",")?;
            let b = self.expression(depth + 1)?;
            self.expect(")")?;
            if a.width() != b.width() {
                return fail(
                    "HDL_MISMATCH",
                    member.at,
                    "Integer.bit_xor requires equal unsigned bit widths",
                );
            }
            self.count_node(member.at)?;
            let width = a.width();
            return Ok(Expr::Binary {
                op: BinOp::Xor,
                lhs: Box::new(a),
                rhs: Box::new(b),
                width,
            });
        }
        let wrapping = match self.peek().value.as_str() {
            "wrapping_add" => Some(BinOp::WrappingAdd),
            "wrapping_sub" => Some(BinOp::WrappingSub),
            _ => None,
        };
        if let (Some(op), Some("(")) = (wrapping, self.peek_at(1)) {
            let t = self.take();
            if self.name == t.value || self.params.iter().any(|p| p.name == t.value) {
                return fail(
                    "HDL_INTRINSIC_SHADOW",
                    t.at,
                    format!(
                        "{} intrinsic conflicts with a declaration of the same name",
                        t.value
                    ),
                );
            }
            self.expect("(")?;
            let a = self.expression(depth + 1)?;
            self.expect(",")?;
            let b = self.expression(depth + 1)?;
            self.expect(")")?;
            if a.width() != b.width() {
                return fail(
                    "HDL_MISMATCH",
                    t.at,
                    format!("{} requires equal unsigned bit widths", t.value),
                );
            }
            self.count_node(t.at)?;
            let width = a.width();
            return Ok(Expr::Binary {
                op,
                lhs: Box::new(a),
                rhs: Box::new(b),
                width,
            });
        }
        let t = self.take();
        // Explicitly sized unsigned literals; never infer width or truncate.
        if !t.value.is_empty() && t.value.chars().all(|c| c.is_ascii_digit()) {
            let width = match self.return_width {
                Some(w) if !self.inferred_return => w,
                _ => {
                    return fail(
                        "HDL_LITERAL_WIDTH",
                        t.at,
                        "decimal literal requires explicit unsigned return width",
                    )
                }
            };
            if t.value.len() > 20 || (t.value.len() > 1 && t.value.starts_with('0')) {
                return fail(
                    "HDL_LITERAL_RANGE",
                    t.at,
                    "noncanonical or oversized decimal literal",
                );
            }
            let value: u128 = t.value.parse().expect("at most 20 decimal digits");
            if value >= 1u128 << width {
                return fail(
                    "HDL_LITERAL_RANGE",
                    t.at,
                    "decimal literal exceeds unsigned return width",
                );
            }
            return Ok(Expr::Literal {
                value: value as u64,
                width,
            });
        }
        match self.params.iter().find(|p| p.name == t.value) {
            Some(p) => Ok(Expr::Input {
                name: p.name.clone(),
                width: p.width,
            }),
            None => fail(
                "HDL_UNBOUND",
                t.at,
                format!("undeclared or unsupported expression {}", t.value),
            ),
        }
    }

    fn count_node(&mut self, at: usize) -> Result<(), Fail> {
        self.expression_nodes += 1;
        if self.expression_nodes > MAX_EXPR_NODES {
            return fail("HDL_EXPR_LIMIT", at, "expression too complex");
        }
        Ok(())
    }

    /// Left-associative layer: `next (op next)*`, equal widths required.
    fn layer(
        &mut self,
        depth: usize,
        ops: &[&str],
        next: fn(&mut Self, usize) -> Result<Expr, Fail>,
    ) -> Result<Expr, Fail> {
        let mut a = next(self, depth)?;
        while ops.contains(&self.peek().value.as_str()) {
            let op = self.take();
            let b = next(self, depth)?;
            if a.width() != b.width() {
                return fail(
                    "HDL_MISMATCH",
                    op.at,
                    "mixed widths require explicit cast (not implemented)",
                );
            }
            self.count_node(op.at)?;
            let op_kind = match op.value.as_str() {
                "+" => BinOp::Add,
                "-" => BinOp::Sub,
                "&" => BinOp::And,
                "|" => BinOp::Or,
                _ => BinOp::Xor,
            };
            let width = a.width();
            a = Expr::Binary {
                op: op_kind,
                lhs: Box::new(a),
                rhs: Box::new(b),
                width,
            };
        }
        Ok(a)
    }
    // Precedence, loosest to tightest: `|`, `^^`, `&`, `+ -`.
    fn additive(&mut self, d: usize) -> Result<Expr, Fail> {
        self.layer(d, &["+", "-"], Self::primary)
    }
    fn bit_and(&mut self, d: usize) -> Result<Expr, Fail> {
        self.layer(d, &["&"], Self::additive)
    }
    fn bit_xor(&mut self, d: usize) -> Result<Expr, Fail> {
        self.layer(d, &["^^"], Self::bit_and)
    }
    fn expression(&mut self, d: usize) -> Result<Expr, Fail> {
        let a = self.layer(d, &["|"], Self::bit_xor)?;
        if self.is("^") {
            return fail(
                "HDL_REMOVED_OPERATOR",
                self.peek().at,
                "single caret is statement return, not an expression operator; use ^^ for bitwise XOR",
            );
        }
        Ok(a)
    }
}

pub(crate) fn parse_module(ts: &[Token]) -> Result<Module, Fail> {
    let mut p = Parser {
        ts,
        i: 0,
        name: String::new(),
        params: Vec::new(),
        return_width: None,
        inferred_return: false,
        expression_nodes: 0,
    };
    // File-level namespace metadata never becomes a Verilog package.
    let mut has_namespace = false;
    if p.is("use") {
        p.take();
        p.expect("namespace")?;
        p.ident()?;
        p.expect(";")?;
        has_namespace = true;
    }
    let header_order = |p: &Parser, has_namespace: bool, detail: &str| -> Result<(), Fail> {
        if p.is("use") || p.is("namespace") {
            let code = if has_namespace {
                "HDL_NAMESPACE_DUPLICATE"
            } else {
                "HDL_NAMESPACE_HEADER_ORDER"
            };
            return fail(code, p.peek().at, detail.to_string());
        }
        Ok(())
    };
    header_order(
        &p,
        has_namespace,
        "namespace header must occur once before all declarations",
    )?;
    let mut exports = Vec::new();
    while p.is("export") {
        p.file_export(&mut exports)?;
    }
    if p.is("pub") {
        p.take();
    }
    // Header forms: `fnc name(...): uN {`, `fnc name(...) -> uN {`,
    // and return-first `[fnc] uN <- name(...) {|begin`.
    let has_fnc = p.is("fnc");
    if has_fnc {
        p.take();
    }
    let has_return_marker = matches!(p.peek_at(1), Some("<-" | "\u{2022}"));
    p.inferred_return = has_return_marker && p.is("infer");
    let return_first =
        has_return_marker && (p.inferred_return || width_spelling(&p.peek().value).is_some());
    if !has_fnc && !return_first {
        return fail(
            "HDL_SYNTAX",
            p.peek().at,
            "expected fnc or return-first typed header",
        );
    }
    if return_first {
        if p.inferred_return {
            p.take();
        } else {
            p.return_width = Some(p.width()?);
        }
        p.take(); // the `<-` or bullet separator
    }
    let name = p.ident()?;
    p.name.clone_from(&name);
    p.expect("(")?;
    if !p.is(")") {
        loop {
            if p.params.len() >= MAX_PARAMS {
                return fail("HDL_PARAMS_LIMIT", p.peek().at, "at most 16 inputs");
            }
            let width = p.width()?;
            let id = p.ident()?;
            if p.params.iter().any(|q| q.name == id) {
                return fail(
                    "HDL_DUPLICATE",
                    p.peek().at,
                    format!("duplicate parameter {}", id),
                );
            }
            p.params.push(Port { name: id, width });
            if !p.is(",") {
                break;
            }
            p.take();
        }
    }
    p.expect(")")?;
    if !return_first {
        let leading_arrow = p.is("->");
        if leading_arrow {
            p.take();
        } else {
            p.expect(":")?;
        }
        if p.is("infer") {
            p.take();
            p.inferred_return = true;
        } else {
            p.return_width = Some(p.width()?);
        }
        if !leading_arrow && p.is("->") {
            p.take();
        }
    }
    // Return-first headers may also open with `begin` (or with nothing).
    let braced = p.is("{");
    if braced || (return_first && p.is("begin")) {
        p.take();
    } else if !return_first {
        p.expect("{")?;
    }
    if p.is("^") {
        p.take();
    } else {
        p.expect("return")?;
    }
    let body = p.expression(0)?;
    p.expect(";")?;
    p.expect(if braced { "}" } else { "end" })?;
    if !braced && (p.is(";") || p.is(".")) {
        p.take();
    }
    while p.is("export") {
        p.file_export(&mut exports)?;
    }
    header_order(&p, has_namespace, "late or duplicate namespace header")?;
    p.expect(EOF)?;
    if exports.iter().any(|e| *e != name) {
        return fail(
            "HDL_EXPORT_UNBOUND",
            0,
            "export target must be the compiled fnc",
        );
    }
    let result_width = if p.inferred_return {
        body.width()
    } else {
        p.return_width.expect("explicit width")
    };
    if p.params.is_empty() && !matches!(body, Expr::Literal { .. }) {
        return fail(
            "HDL_PARAMS",
            0,
            "zero-input profile requires a single decimal literal",
        );
    }
    if body.width() != result_width {
        return fail(
            "HDL_RETURN_WIDTH",
            0,
            "return width does not equal expression width",
        );
    }
    if tree_depth(&body) > MAX_EXPR_DEPTH {
        return fail("HDL_DEPTH", 0, "constructed expression AST depth limit");
    }
    Ok(Module {
        name,
        inputs: p.params,
        result_width,
        body,
    })
}

/// Iterative depth of a (possibly very deep, left-leaning) tree.
fn tree_depth(e: &Expr) -> usize {
    let mut max = 0;
    let mut pending = vec![(e, 1usize)];
    while let Some((node, depth)) = pending.pop() {
        max = max.max(depth);
        if let Expr::Mux {
            lhs, rhs, yes, no, ..
        } = node
        {
            for child in [lhs, rhs, yes, no] {
                pending.push((child, depth + 1));
            }
        }
        if let Expr::Binary { lhs, rhs, .. } = node {
            pending.push((lhs, depth + 1));
            pending.push((rhs, depth + 1));
        }
    }
    max
}
