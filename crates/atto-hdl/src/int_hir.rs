//! Typed IR for the `int` profile: files of functions over `int` and `bool`.
//!
//! Integers have a fixed width and range: `int` is signed 64-bit, and `i8` to
//! `i32` and `u8` to `u64` are types of their own. `bool` is one bit. Integer
//! types convert only where the program says so. As in [`crate::hir`], only a front end in this crate
//! can build a [`Library`], so back ends never see an unchecked program.

pub use crate::hir::EvalError;
use crate::steps::Steps;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntTy {
    pub signed: bool,
    pub bits: u32,
}

impl IntTy {
    pub const INT: IntTy = IntTy::signed(64);
    /// A literal whose context has not given it a type yet. It is wide enough
    /// for every literal, and the front end replaces it in every program.
    pub(crate) const LITERAL: IntTy = IntTy::signed(100);

    pub const fn signed(bits: u32) -> Self {
        IntTy { signed: true, bits }
    }
    pub const fn unsigned(bits: u32) -> Self {
        IntTy {
            signed: false,
            bits,
        }
    }
    pub const fn min(self) -> i128 {
        if self.signed {
            -(1 << (self.bits - 1))
        } else {
            0
        }
    }
    pub const fn max(self) -> i128 {
        (1 << (self.bits - self.signed as u32)) - 1
    }
    pub fn contains(self, v: i128) -> bool {
        (self.min()..=self.max()).contains(&v)
    }
    /// Which bits of a value of type `self` decide whether it fits in `to`.
    pub(crate) fn fit(self, to: IntTy) -> Fit {
        if to.contains(self.min()) && to.contains(self.max()) {
            return Fit::Always;
        }
        match (self.signed, to.signed) {
            (true, true) => Fit::SignFrom(to.bits - 1),
            // A negative value has its highest bit set.
            (true, false) => Fit::ZeroFrom(to.bits.min(self.bits - 1)),
            (false, true) => Fit::ZeroFrom(to.bits - 1),
            (false, false) => Fit::ZeroFrom(to.bits),
        }
    }
}

/// When a value fits in another integer type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    Always,
    /// If all bits from this one up are zero.
    ZeroFrom(u32),
    /// If all bits from this one up equal the sign.
    SignFrom(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int(IntTy),
    Bool,
}

impl Ty {
    pub const INT: Ty = Ty::Int(IntTy::INT);
    pub(crate) const LITERAL: Ty = Ty::Int(IntTy::LITERAL);

    pub fn zero(self) -> Value {
        match self {
            Ty::Int(ty) => Value::Int(ty, 0),
            Ty::Bool => Value::Bool(false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Int(IntTy, i128),
    Bool(bool),
}

impl Value {
    /// A value of type `int`.
    pub fn int(v: i64) -> Self {
        Value::Int(IntTy::INT, v.into())
    }
    pub fn ty(self) -> Ty {
        match self {
            Value::Int(ty, _) => Ty::Int(ty),
            Value::Bool(_) => Ty::Bool,
        }
    }
    /// Whether this is a value of type `ty`, within its range.
    fn fits(self, ty: Ty) -> bool {
        self.ty() == ty && !matches!(self, Value::Int(ty, v) if !ty.contains(v))
    }
}

/// The widest multiplication in one clock cycle with the rest of its turn. On an
/// ECP5 that allows about 90 MHz for 16 bits, but only about 60 MHz for 32.
pub const MAX_MULTIPLY_BITS: u32 = 16;

/// Checked arithmetic: overflow is a fault, never a wrapped value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    /// On types wider than [`MAX_MULTIPLY_BITS`], only in turns of several cycles.
    Mul,
    /// `Integer.div_trunc`, which rounds toward zero. Only in turns of several
    /// cycles. A zero divisor is a fault.
    Div,
    /// `Integer.rem`, with the sign of the dividend. Otherwise like `Div`.
    Rem,
}

impl ArithOp {
    /// The result for operands in the range of `ty`, if it is in range too.
    pub fn apply(self, ty: IntTy, a: i128, b: i128) -> Option<i128> {
        let exact = match self {
            ArithOp::Add => a + b,
            ArithOp::Sub => a - b,
            // Two `u64` values can have a product beyond even `i128`.
            ArithOp::Mul => a.checked_mul(b)?,
            ArithOp::Div => a.checked_div(b)?,
            ArithOp::Rem => a.checked_rem(b)?,
        };
        ty.contains(exact).then_some(exact)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicOp {
    And,
    Or,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Input {
        name: String,
        ty: Ty,
    },
    Const(Value),
    /// Both operands are of type `ty`.
    Arith {
        op: ArithOp,
        ty: IntTy,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// `value as ty`, from one integer type to another. A value that does not fit
    /// is a fault.
    Convert {
        ty: IntTy,
        value: Box<Expr>,
    },
    /// Both operands have the same type, and orderings are on integers only.
    Compare {
        op: CmpOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Short-circuiting: a fault in `rhs` counts only when `rhs` is reached.
    Logic {
        op: LogicOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Not(Box<Expr>),
    /// Only the selected arm is evaluated. Both arms have the same type.
    If {
        cond: Box<Expr>,
        yes: Box<Expr>,
        no: Box<Expr>,
    },
    /// Named arguments are in parameter order, and all of them are evaluated.
    Call {
        function: String,
        args: Vec<(String, Expr)>,
        ty: Ty,
        /// Whether the called function can fault.
        faults: bool,
    },
    /// A variable bound by an enclosing [`Expr::Let`].
    Local {
        name: String,
        ty: Ty,
    },
    /// Evaluate `value` once, then `body`. Names are never shadowed, but
    /// separate scopes may reuse one.
    Let {
        name: String,
        value: Box<Expr>,
        body: Box<Expr>,
    },
}

impl Expr {
    pub fn ty(&self) -> Ty {
        match self {
            Expr::Input { ty, .. } | Expr::Local { ty, .. } => *ty,
            Expr::Const(v) => v.ty(),
            Expr::Arith { ty, .. } | Expr::Convert { ty, .. } => Ty::Int(*ty),
            Expr::Compare { .. } | Expr::Logic { .. } | Expr::Not(_) => Ty::Bool,
            Expr::If { yes, .. } => yes.ty(),
            Expr::Call { ty, .. } => *ty,
            Expr::Let { body, .. } => body.ty(),
        }
    }

    /// The type of an expression that is known to be an integer.
    pub(crate) fn int_ty(&self) -> IntTy {
        match self.ty() {
            Ty::Int(ty) => ty,
            Ty::Bool => unreachable!("the front end checked the types"),
        }
    }

    fn children(&self) -> Vec<&Expr> {
        match self {
            Expr::Input { .. } | Expr::Const(_) | Expr::Local { .. } => vec![],
            Expr::Let { value, body, .. } => vec![value, body],
            Expr::Not(e) | Expr::Convert { value: e, .. } => vec![e],
            Expr::If { cond, yes, no } => vec![cond, yes, no],
            Expr::Call { args, .. } => args.iter().map(|(_, e)| e).collect(),
            Expr::Arith { lhs, rhs, .. }
            | Expr::Compare { lhs, rhs, .. }
            | Expr::Logic { lhs, rhs, .. } => vec![lhs, rhs],
        }
    }

    pub fn may_fault(&self) -> bool {
        let here = match self {
            Expr::Arith { .. } | Expr::Call { faults: true, .. } => true,
            Expr::Convert { ty, value } => value.int_ty().fit(*ty) != Fit::Always,
            _ => false,
        };
        here || self.children().iter().any(|e| e.may_fault())
    }

    pub(crate) fn depth(&self) -> usize {
        1 + self.children().iter().map(|e| e.depth()).max().unwrap_or(0)
    }

    /// The value of a closed expression: no inputs, runtime locals or calls.
    pub(crate) fn constant(&self) -> Option<Result<Value, EvalError>> {
        fn closed(e: &Expr) -> bool {
            !matches!(
                e,
                Expr::Input { .. } | Expr::Local { .. } | Expr::Call { .. }
            ) && e.children().into_iter().all(closed)
        }
        let empty = Library {
            functions: vec![],
            actors: vec![],
            pipelines: vec![],
        };
        closed(self).then(|| {
            empty.eval(
                self,
                Env {
                    inputs: &[],
                    local: None,
                },
            )
        })
    }

    /// Visit every call in this tree.
    pub(crate) fn for_each_call(&mut self, visit: &mut impl FnMut(&str, &mut bool)) {
        match self {
            Expr::Input { .. } | Expr::Const(_) | Expr::Local { .. } => {}
            Expr::Let { value, body, .. } => {
                value.for_each_call(visit);
                body.for_each_call(visit);
            }
            Expr::Not(e) | Expr::Convert { value: e, .. } => e.for_each_call(visit),
            Expr::Arith { lhs, rhs, .. }
            | Expr::Compare { lhs, rhs, .. }
            | Expr::Logic { lhs, rhs, .. } => {
                lhs.for_each_call(visit);
                rhs.for_each_call(visit);
            }
            Expr::If { cond, yes, no } => {
                for e in [cond, yes, no] {
                    e.for_each_call(visit);
                }
            }
            Expr::Call {
                function,
                args,
                faults,
                ..
            } => {
                visit(function, faults);
                for (_, e) in args {
                    e.for_each_call(visit);
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
}

/// One function. It becomes one combinational hardware module, or part of every
/// turn that calls it if it needs several cycles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub(crate) needs_cycles: bool,
    pub(crate) name: String,
    pub(crate) params: Vec<Param>,
    pub(crate) body: Expr,
}

impl Function {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn params(&self) -> &[Param] {
        &self.params
    }
    pub fn body(&self) -> &Expr {
        &self.body
    }
    /// Whether this has no module of its own.
    pub fn needs_cycles(&self) -> bool {
        self.needs_cycles
    }
}

/// What one statement block does: bind variables, choose arms, then return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    Let {
        name: String,
        value: Expr,
        body: Box<Turn>,
    },
    If {
        cond: Expr,
        yes: Box<Turn>,
        no: Box<Turn>,
    },
    /// One value per output. In a `handle_state` callback these are its result
    /// and the new value of every state field; in an [`Emission`], whether to
    /// emit and then every field.
    Done(Vec<Expr>),
}

impl Turn {
    pub fn ty(&self) -> Ty {
        match self {
            Turn::Let { body, .. } => body.ty(),
            Turn::If { yes, .. } => yes.ty(),
            Turn::Done(values) => values[0].ty(),
        }
    }

    pub fn may_fault(&self) -> bool {
        match self {
            Turn::Let { value, body, .. } => value.may_fault() || body.may_fault(),
            Turn::If { cond, yes, no } => cond.may_fault() || yes.may_fault() || no.may_fault(),
            Turn::Done(values) => values.iter().any(Expr::may_fault),
        }
    }

    pub(crate) fn depth(&self) -> usize {
        1 + match self {
            Turn::Let { value, body, .. } => value.depth().max(body.depth()),
            Turn::If { cond, yes, no } => cond.depth().max(yes.depth()).max(no.depth()),
            Turn::Done(values) => values.iter().map(Expr::depth).max().unwrap_or(1) - 1,
        }
    }

    pub(crate) fn for_each_call(&mut self, visit: &mut impl FnMut(&str, &mut bool)) {
        match self {
            Turn::Let { value, body, .. } => {
                value.for_each_call(visit);
                body.for_each_call(visit);
            }
            Turn::If { cond, yes, no } => {
                cond.for_each_call(visit);
                yes.for_each_call(visit);
                no.for_each_call(visit);
            }
            Turn::Done(values) => {
                for e in values {
                    e.for_each_call(visit);
                }
            }
        }
    }

    /// The result alone, as one expression: the body of a function.
    pub(crate) fn into_expr(self) -> Expr {
        match self {
            Turn::Let { name, value, body } => Expr::Let {
                name,
                value: Box::new(value),
                body: Box::new(body.into_expr()),
            },
            Turn::If { cond, yes, no } => Expr::If {
                cond: Box::new(cond),
                yes: Box::new(yes.into_expr()),
                no: Box::new(no.into_expr()),
            },
            Turn::Done(mut values) => values.swap_remove(0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateField {
    pub name: String,
    pub initial: Value,
}

/// What a pipeline stage passes on, decided after its `handle_state` callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emission {
    /// The variable holding the result of the callback, if there is one.
    pub result: Option<String>,
    /// Fields of the emitted message class.
    pub message: Vec<Param>,
    pub body: Turn,
}

/// A serial actor: one module with a mailbox, state registers and one slot for
/// its reply or emitted message.
/// Its turn reads inputs `mail_<field>` and `state_<field>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub name: String,
    pub capacity: usize,
    /// Clock cycles that every turn takes.
    pub cycles: u32,
    /// The logic of a turn of more than one cycle.
    pub steps: Option<Steps>,
    /// Fields of the message class.
    pub message: Vec<Param>,
    pub state: Vec<StateField>,
    pub turn: Turn,
    /// `None` if the actor answers with the result of `turn` instead.
    pub emission: Option<Emission>,
}

impl Actor {
    /// Inputs of the turn logic: the message, then the state.
    pub fn turn_inputs(&self) -> Vec<Param> {
        let mail = self.message.iter().map(|p| Param {
            name: format!("mail_{}", p.name),
            ty: p.ty,
        });
        let state = self.state.iter().map(|s| Param {
            name: format!("state_{}", s.name),
            ty: s.initial.ty(),
        });
        mail.chain(state).collect()
    }

    /// Outputs of the turn logic: the reply, or whether to emit and the message,
    /// then the new state, and whether the turn fails.
    pub fn turn_outputs(&self) -> Vec<Param> {
        let param = |name: String, ty| Param { name, ty };
        let mut list = match &self.emission {
            None => vec![param("result".into(), self.turn.ty())],
            Some(e) => {
                let fields = e.message.iter();
                let fields = fields.map(|p| param(format!("mail_{}", p.name), p.ty));
                let emit = std::iter::once(param("emit".into(), Ty::Bool));
                emit.chain(fields).collect()
            }
        };
        let state = self.state.iter();
        list.extend(state.map(|s| param(format!("state_{}", s.name), s.initial.ty())));
        list.push(param("fault".into(), Ty::Bool));
        list
    }
}

/// Actors connected in order: what one emits, the next receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipeline {
    pub name: String,
    /// Names of the actors. Each position is an instance of its own.
    pub stages: Vec<String>,
}

/// What a stage emitted, if anything, and its new state.
pub type Emitted = (Option<Vec<Value>>, Vec<Value>);

/// Names in scope while evaluating one function.
#[derive(Clone, Copy)]
struct Env<'a> {
    inputs: &'a [(&'a str, Value)],
    local: Option<&'a Bound<'a>>,
}

struct Bound<'a> {
    name: &'a str,
    value: Value,
    outer: Option<&'a Bound<'a>>,
}

impl Env<'_> {
    fn get(&self, name: &str) -> Value {
        let mut local = self.local;
        while let Some(b) = local {
            if b.name == name {
                return b.value;
            }
            local = b.outer;
        }
        let input = self.inputs.iter().find(|(n, _)| *n == name);
        input.expect("admitted name").1
    }
}

/// The functions of one admitted file, in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub(crate) functions: Vec<Function>,
    pub(crate) actors: Vec<Actor>,
    pub(crate) pipelines: Vec<Pipeline>,
}

impl Library {
    pub fn functions(&self) -> &[Function] {
        &self.functions
    }
    pub fn function(&self, name: &str) -> Option<&Function> {
        self.functions.iter().find(|f| f.name == name)
    }

    pub fn actors(&self) -> &[Actor] {
        &self.actors
    }
    pub fn actor(&self, name: &str) -> Option<&Actor> {
        self.actors.iter().find(|a| a.name == name)
    }

    pub fn pipelines(&self) -> &[Pipeline] {
        &self.pipelines
    }

    /// Reference semantics of one turn: the reply and the new state, or a
    /// fault, which leaves the state as it was. `None` if no such actor
    /// answers requests.
    pub fn evaluate_turn(
        &self,
        actor: &str,
        state: &[Value],
        message: &[Value],
    ) -> Option<Result<(Value, Vec<Value>), EvalError>> {
        let actor = self.actor(actor).filter(|a| a.emission.is_none())?;
        let turn = self.with_inputs(actor, state, message, |env| {
            self.take_turn(&actor.turn, env)
        });
        Some(turn.map(|mut values: Vec<Value>| (values.remove(0), values)))
    }

    /// As [`Library::evaluate_turn`], for an actor that emits.
    pub fn evaluate_emission(
        &self,
        actor: &str,
        state: &[Value],
        message: &[Value],
    ) -> Option<Result<Emitted, EvalError>> {
        let actor = self.actor(actor)?;
        let emission = actor.emission.as_ref()?;
        Some(self.with_inputs(actor, state, message, |env| {
            let mut state = self.take_turn(&actor.turn, env)?;
            let result = Bound {
                name: emission.result.as_deref().unwrap_or(""),
                value: state.remove(0),
                outer: None,
            };
            let env = Env {
                local: Some(&result),
                ..env
            };
            let mut fields = self.take_turn(&emission.body, env)?;
            let emits = fields.remove(0) == Value::Bool(true);
            Ok((emits.then_some(fields), state))
        }))
    }

    fn with_inputs<T>(
        &self,
        actor: &Actor,
        state: &[Value],
        message: &[Value],
        run: impl FnOnce(Env) -> Result<T, EvalError>,
    ) -> Result<T, EvalError> {
        let params = actor.turn_inputs();
        let given: Vec<Value> = message.iter().chain(state).copied().collect();
        let fits = params.iter().zip(&given).all(|(p, v)| v.fits(p.ty));
        if message.len() != actor.message.len() || given.len() != params.len() || !fits {
            return Err(EvalError::BadInput);
        }
        let names = params.iter().map(|p| p.name.as_str());
        let inputs: Vec<(&str, Value)> = names.zip(given).collect();
        run(Env {
            inputs: &inputs,
            local: None,
        })
    }

    fn take_turn(&self, turn: &Turn, env: Env) -> Result<Vec<Value>, EvalError> {
        match turn {
            Turn::Let { name, value, body } => {
                let local = Bound {
                    name,
                    value: self.eval(value, env)?,
                    outer: env.local,
                };
                let env = Env {
                    local: Some(&local),
                    ..env
                };
                self.take_turn(body, env)
            }
            Turn::If { cond, yes, no } => {
                let taken = self.eval(cond, env)? == Value::Bool(true);
                self.take_turn(if taken { yes } else { no }, env)
            }
            Turn::Done(values) => values.iter().map(|e| self.eval(e, env)).collect(),
        }
    }

    /// Reference semantics of one function, on arguments in parameter
    /// order. `None` if there is no such function.
    pub fn evaluate(&self, name: &str, args: &[Value]) -> Option<Result<Value, EvalError>> {
        Some(self.call(self.function(name)?, args))
    }

    fn call(&self, f: &Function, args: &[Value]) -> Result<Value, EvalError> {
        let types = f.params.iter().map(|p| p.ty);
        if f.params.len() != args.len() || !types.zip(args).all(|(ty, a)| a.fits(ty)) {
            return Err(EvalError::BadInput);
        }
        let names = f.params.iter().map(|p| p.name.as_str());
        let inputs: Vec<(&str, Value)> = names.zip(args.iter().copied()).collect();
        let env = Env {
            inputs: &inputs,
            local: None,
        };
        self.eval(&f.body, env)
    }

    fn eval(&self, e: &Expr, env: Env) -> Result<Value, EvalError> {
        let int = |e: &Expr| match self.eval(e, env)? {
            Value::Int(_, v) => Ok(v),
            Value::Bool(_) => unreachable!("admitted int operand"),
        };
        let boolean = |e: &Expr| match self.eval(e, env)? {
            Value::Bool(v) => Ok(v),
            Value::Int(..) => unreachable!("admitted bool operand"),
        };
        Ok(match e {
            Expr::Input { name, .. } | Expr::Local { name, .. } => env.get(name),
            Expr::Let { name, value, body } => {
                let local = Bound {
                    name,
                    value: self.eval(value, env)?,
                    outer: env.local,
                };
                let env = Env {
                    local: Some(&local),
                    ..env
                };
                self.eval(body, env)?
            }
            Expr::Const(v) => *v,
            Expr::Arith { op, ty, lhs, rhs } => {
                let (a, b) = (int(lhs)?, int(rhs)?);
                Value::Int(*ty, op.apply(*ty, a, b).ok_or(EvalError::Fault)?)
            }
            Expr::Compare { op, lhs, rhs } => {
                let (a, b) = match lhs.ty() {
                    Ty::Int(_) => (int(lhs)?, int(rhs)?),
                    Ty::Bool => (boolean(lhs)?.into(), boolean(rhs)?.into()),
                };
                Value::Bool(match op {
                    CmpOp::Eq => a == b,
                    CmpOp::Ne => a != b,
                    CmpOp::Lt => a < b,
                    CmpOp::Le => a <= b,
                    CmpOp::Gt => a > b,
                    CmpOp::Ge => a >= b,
                })
            }
            Expr::Logic { op, lhs, rhs } => Value::Bool(match op {
                LogicOp::And => boolean(lhs)? && boolean(rhs)?,
                LogicOp::Or => boolean(lhs)? || boolean(rhs)?,
            }),
            Expr::Not(e) => Value::Bool(!boolean(e)?),
            Expr::Convert { ty, value } => {
                let v = int(value)?;
                if !ty.contains(v) {
                    return Err(EvalError::Fault);
                }
                Value::Int(*ty, v)
            }
            Expr::If { cond, yes, no } => {
                let arm = if boolean(cond)? { yes } else { no };
                self.eval(arm, env)?
            }
            Expr::Call {
                function,
                args: given,
                ..
            } => {
                let values: Result<Vec<Value>, EvalError> =
                    given.iter().map(|(_, e)| self.eval(e, env)).collect();
                self.call(self.function(function).expect("admitted call"), &values?)?
            }
        })
    }
}
