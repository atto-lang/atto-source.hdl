//! Parser for the `int` profile: one or more functions over `int` and `bool`,
//! each returning on every path. The JavaScript reference has no
//! such profile, so nothing here affects parity.

use super::lexer::{Token, EOF};
use super::parser::{is_ident, rtl_ident};
use crate::error::{fail, Fail};
use crate::hir::MAX_EXPR_DEPTH;
use crate::int_hir::{ArithOp, CmpOp, Expr, Function, Library, LogicOp, Param, Ty, Value};

const MAX_PARAMS: usize = 16;
const MAX_EXPR_NODES: usize = 1024;
/// Words that are part of the expression or type grammar, never names.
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
    "int",
    "i64",
    "int64",
    "bool",
    "void",
    "return",
    "fnc",
    "pub",
    "use",
    "namespace",
];

/// Bounds on the hardware that calls can multiply into.
const MAX_CALL_DEPTH: usize = 64;
const MAX_INSTANCES: usize = 4096;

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
    nodes: usize,
    /// Variables in scope, innermost last.
    locals: Vec<(String, Binding)>,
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
            nodes: 0,
            locals: Vec::new(),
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
        if p.is(EOF) && !signatures.is_empty() {
            break;
        }
        let at = p.peek().at;
        let f = p.signature()?;
        if signatures.iter().any(|g| g.name == f.name) {
            return fail("HDL_DUPLICATE", at, format!("duplicate fnc {}", f.name));
        }
        signatures.push(f);
        p.skip_body()?;
    }
    let mut functions = Vec::new();
    for f in &signatures {
        let mut p = Parser::at(ts, f.body);
        (p.signatures, p.params) = (&signatures, &f.params);
        let at = p.peek().at;
        let body = p.block(0)?;
        p.expect("}")?;
        if body.ty() != f.returns {
            let detail = format!("fnc {} returns {}", f.name, spell(f.returns));
            return fail("HDL_RETURN_TYPE", at, detail);
        }
        if body.depth() > MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", at, "constructed expression AST depth limit");
        }
        functions.push(Function {
            name: f.name.clone(),
            params: f.params.clone(),
            body,
        });
    }
    link(&mut functions, |k| ts[signatures[k].body].at)?;
    Ok(Library { functions })
}

/// Reject recursion, bound the instance hierarchy, and record which calls can
/// fault. Callees are finished before their callers.
fn link(functions: &mut [Function], at: impl Fn(usize) -> usize) -> Result<(), Fail> {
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
    }
    Ok(())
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
        if !is_ident(&t.value) || KEYWORDS.contains(&t.value.as_str()) {
            return fail("HDL_IDENT", t.at, "expected identifier");
        }
        if !rtl_ident(&t.value) {
            return fail("HDL_RESERVED", t.at, "identifier reserved by RTL backend");
        }
        Ok(t.value.clone())
    }
    fn ty(&mut self) -> Result<Ty, Fail> {
        let t = self.take();
        match t.value.as_str() {
            "int" | "i64" | "int64" => Ok(Ty::Int),
            "bool" => Ok(Ty::Bool),
            other => {
                let detail = format!("the int profile supports int and bool, got {}", other);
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

    fn skip_body(&mut self) -> Result<(), Fail> {
        let mut depth = 1;
        while depth > 0 {
            if self.is(EOF) {
                return self.expect("}");
            }
            match self.take().value.as_str() {
                "{" => depth += 1,
                "}" => depth -= 1,
                _ => {}
            }
        }
        Ok(())
    }

    /// Statements that return on every path: early returns inside
    /// conditionals, then a final return. Desugars to one expression.
    fn block(&mut self, d: usize) -> Result<Expr, Fail> {
        let t = self.peek();
        if d >= MAX_EXPR_DEPTH {
            return fail("HDL_DEPTH", t.at, "statement nesting limit");
        }
        if self.is_declaration() {
            let bound = self.declaration(d)?;
            self.expect(";")?;
            let body = self.block(d + 1)?;
            return Ok(bind(bound, body));
        }
        let prefixed = self.eat("do");
        if !prefixed && !self.is_conditional() {
            if !self.eat("^") {
                self.expect("return")?;
            }
            let e = self.expression(d)?;
            self.expect(";")?;
            return Ok(e);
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
                self.block(d + 1)?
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
            self.block(d + 1)?
        };
        self.choose(arms, last)
    }

    /// Parse a block or arm whose variables end with it.
    fn scoped(
        &mut self,
        d: usize,
        parse: fn(&mut Self, usize) -> Result<Expr, Fail>,
    ) -> Result<Expr, Fail> {
        let outer = self.locals.len();
        let e = parse(self, d);
        self.locals.truncate(outer);
        e
    }

    fn is_declaration(&self) -> bool {
        let next = self.ts.get(self.i + 1).map_or("", |t| t.value.as_str());
        match self.peek().value.as_str() {
            "val" | "const" | "let" | "var" | "mut" | "final" => true,
            "int" | "i64" | "int64" | "bool" => is_ident(next),
            _ => false,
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
        if !self.is(EOF) && matches!(self.peek().value.as_str(), "int" | "i64" | "int64" | "bool") {
            declared = Some(self.ty()?);
        }
        let at = self.peek().at;
        let name = self.ident()?;
        if declared.is_none() && self.eat(":") {
            declared = Some(self.ty()?);
        }
        let taken = self.params.iter().any(|p| p.name == name)
            || self.locals.iter().any(|(n, _)| *n == name)
            || self.signatures.iter().any(|f| f.name == name);
        if taken {
            let detail = format!("{} is already declared; shadowing is not allowed", name);
            return fail("HDL_DUPLICATE", at, detail);
        }
        self.expect("=")?;
        let value = self.expression(d + 1)?;
        self.require(&value, declared.unwrap_or(value.ty()), at)?;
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
            Some(Err(_)) => fail("HDL_CONSTANT_OVERFLOW", at, "constant exceeds signed i64"),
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
    fn choose(&mut self, arms: Vec<(usize, Expr, Expr)>, last: Expr) -> Result<Expr, Fail> {
        let mut no = last;
        for (at, cond, yes) in arms.into_iter().rev() {
            self.require(&cond, Ty::Bool, at)?;
            self.require(&yes, no.ty(), at)?;
            self.count_node(at)?;
            no = Expr::If {
                cond: Box::new(cond),
                yes: Box::new(yes),
                no: Box::new(no),
            };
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
    // `+ -`, unary.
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
        self.choose(vec![(at, cond, yes)], no)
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

    /// Comparisons do not chain: `a < b < c` is a syntax error.
    fn comparison(&mut self, d: usize) -> Result<Expr, Fail> {
        let a = self.additive(d)?;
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
        let b = self.additive(d)?;
        let equality = matches!(op, CmpOp::Eq | CmpOp::Ne);
        self.require(&a, if equality { a.ty() } else { Ty::Int }, at)?;
        self.require(&b, a.ty(), at)?;
        self.count_node(at)?;
        Ok(Expr::Compare {
            op,
            lhs: Box::new(a),
            rhs: Box::new(b),
        })
    }

    fn additive(&mut self, d: usize) -> Result<Expr, Fail> {
        let mut a = self.unary(d)?;
        loop {
            let op = match self.peek().value.as_str() {
                "+" => ArithOp::Add,
                "-" => ArithOp::Sub,
                _ => return Ok(a),
            };
            let at = self.take().at;
            let b = self.unary(d)?;
            a = self.arith(op, a, b, at)?;
        }
    }

    /// Constant operands are computed here, so a constant overflow is a
    /// compile error instead of a circuit that always faults.
    fn arith(&mut self, op: ArithOp, a: Expr, b: Expr, at: usize) -> Result<Expr, Fail> {
        self.require(&a, Ty::Int, at)?;
        self.require(&b, Ty::Int, at)?;
        self.count_node(at)?;
        if let (Expr::Const(Value::Int(x)), Expr::Const(Value::Int(y))) = (&a, &b) {
            return match op.apply(*x, *y) {
                Some(v) => Ok(Expr::Const(Value::Int(v))),
                None => fail("HDL_CONSTANT_OVERFLOW", at, "constant exceeds signed i64"),
            };
        }
        Ok(Expr::Arith {
            op,
            lhs: Box::new(a),
            rhs: Box::new(b),
        })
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
            return self.arith(ArithOp::Sub, Expr::Const(Value::Int(0)), e, t.at);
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
        if !is_ident(&t.value) || KEYWORDS.contains(&t.value.as_str()) {
            let detail = format!("expected expression, got {}", t.value);
            return fail("HDL_SYNTAX", t.at, detail);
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

    /// `f(1, b: 2, c = 3)`: a positional prefix, then labels in any order.
    fn call(&mut self, name: &'a Token, d: usize) -> Result<Expr, Fail> {
        let shadowed = self.params.iter().any(|p| p.name == name.value);
        let signatures = self.signatures;
        let callee = signatures.iter().find(|f| f.name == name.value);
        let Some(callee) = callee.filter(|_| !shadowed) else {
            let detail = format!("undeclared function {}", name.value);
            return fail("HDL_UNBOUND", name.at, detail);
        };
        let mut slots: Vec<Option<Expr>> = vec![None; callee.params.len()];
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
                callee.params.iter().position(|p| p.name == t.value)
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
            let e = self.expression(d + 1)?;
            self.require(&e, callee.params[slot].ty, t.at)?;
            slots[slot] = Some(e);
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        let names = callee.params.iter().map(|p| p.name.clone());
        match slots.into_iter().collect::<Option<Vec<Expr>>>() {
            Some(args) => Ok(Expr::Call {
                function: callee.name.clone(),
                args: names.zip(args).collect(),
                ty: callee.returns,
                faults: false, // set by `link`
            }),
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
            Ok(v) => Ok(Expr::Const(Value::Int(v))),
            Err(_) => fail("HDL_LITERAL_RANGE", t.at, "literal exceeds signed i64"),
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

fn spell(ty: Ty) -> &'static str {
    match ty {
        Ty::Int => "int",
        Ty::Bool => "bool",
    }
}

fn is_head(v: &str) -> bool {
    matches!(v, "if" | "ifnot" | "unless")
}

fn bind(variable: Option<(String, Expr)>, body: Expr) -> Expr {
    match variable {
        None => body,
        Some((name, value)) => Expr::Let {
            name,
            value: Box::new(value),
            body: Box::new(body),
        },
    }
}
