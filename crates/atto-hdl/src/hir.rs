//! Typed hardware IR: the contract between front ends and RTL back ends.
//!
//! Every value carries an explicit bit width. A [`Module`] can only be built
//! inside this crate, by a front end that has admitted the source, so back
//! ends never see an unchecked program. When the canonical AttoLang front end
//! can express fixed-width types, it lowers into this IR and the standalone
//! scalar parser in [`crate::frontend`] is retired.

/// Maximum depth of an admitted expression tree. Back ends may recurse.
pub const MAX_EXPR_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    /// Modular addition (wraps at the operand width).
    Add,
    /// Modular subtraction (wraps at the operand width).
    Sub,
    And,
    Or,
    Xor,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::And => "&",
            BinOp::Or => "|",
            BinOp::Xor => "^",
        }
    }
}

/// An unsigned, fixed-width combinational expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Input {
        name: String,
        width: u32,
    },
    Literal {
        value: u64,
        width: u32,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        width: u32,
    },
}

impl Expr {
    pub fn width(&self) -> u32 {
        match self {
            Expr::Input { width, .. }
            | Expr::Literal { width, .. }
            | Expr::Binary { width, .. } => *width,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub width: u32,
}

/// One admitted pure combinational function: inputs in, one result out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub(crate) name: String,
    pub(crate) inputs: Vec<Port>,
    pub(crate) result_width: u32,
    pub(crate) body: Expr,
}

impl Module {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn inputs(&self) -> &[Port] {
        &self.inputs
    }
    pub fn result_width(&self) -> u32 {
        self.result_width
    }
    pub fn body(&self) -> &Expr {
        &self.body
    }

    /// Reference semantics: evaluate the module on input values given in
    /// port order. Returns `None` if the count is wrong or a value does not
    /// fit its port width.
    pub fn evaluate(&self, inputs: &[u64]) -> Option<u64> {
        if inputs.len() != self.inputs.len() {
            return None;
        }
        for (port, value) in self.inputs.iter().zip(inputs) {
            if *value > mask(port.width) {
                return None;
            }
        }
        Some(eval(&self.body, &self.inputs, inputs))
    }
}

fn mask(width: u32) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}

fn eval(e: &Expr, ports: &[Port], values: &[u64]) -> u64 {
    match e {
        Expr::Input { name, .. } => {
            let i = ports
                .iter()
                .position(|p| &p.name == name)
                .expect("admitted input");
            values[i]
        }
        Expr::Literal { value, .. } => *value,
        Expr::Binary {
            op,
            lhs,
            rhs,
            width,
        } => {
            let (a, b) = (eval(lhs, ports, values), eval(rhs, ports, values));
            let v = match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
            };
            v & mask(*width)
        }
    }
}
