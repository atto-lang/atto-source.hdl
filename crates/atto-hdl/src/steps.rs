//! Turns of several clock cycles, following section 9 of atto-spec
//! `proposals/clocked-hardware-actors-v1.md`.
//!
//! The logic of a turn becomes a graph of small operations, and each operation
//! gets one of the turn's steps, one per cycle. A value used in a later step
//! than its own passes through a register. The message and the state do not
//! change during a turn, so these registers need no control: each one is loaded
//! on every clock edge, and holds its final value once its step is over.

use crate::int_hir::{
    Actor, ArithOp, CmpOp, EvalError, Expr, Fit, Function, IntTy, LogicOp, Turn, Ty, Value,
    MAX_MULTIPLY_BITS,
};
use std::collections::HashMap;

/// Index of an operation in [`Steps::nodes`]. Operands come first.
pub type Id = usize;

/// An operation on bit patterns. Widths are in [`Node`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// Input port `in_<name>`.
    Input(String),
    Const(u64),
    /// Operands are as wide as the result, and carries out are dropped.
    Add(Id, Id),
    Sub(Id, Id),
    /// The exact product, twice as wide as each operand.
    Mul {
        signed: bool,
        a: Id,
        b: Id,
    },
    /// Bits `low` and up.
    Extract {
        of: Id,
        low: u32,
    },
    Concat {
        high: Id,
        low: Id,
    },
    Extend {
        signed: bool,
        of: Id,
    },
    Less {
        signed: bool,
        a: Id,
        b: Id,
    },
    Eq(Id, Id),
    // On single bits.
    And(Id, Id),
    Or(Id, Id),
    Xor(Id, Id),
    Not(Id),
    Mux {
        cond: Id,
        yes: Id,
        no: Id,
    },
}

impl Op {
    pub fn operands(&self) -> Vec<Id> {
        match *self {
            Op::Input(_) | Op::Const(_) => vec![],
            Op::Extract { of, .. } | Op::Extend { of, .. } | Op::Not(of) => vec![of],
            Op::Add(a, b)
            | Op::Sub(a, b)
            | Op::Mul { a, b, .. }
            | Op::Less { a, b, .. }
            | Op::Eq(a, b)
            | Op::And(a, b)
            | Op::Or(a, b)
            | Op::Xor(a, b)
            | Op::Concat { high: a, low: b } => vec![a, b],
            Op::Mux { cond, yes, no } => vec![cond, yes, no],
        }
    }

    fn operands_mut(&mut self) -> Vec<&mut Id> {
        match self {
            Op::Input(_) | Op::Const(_) => vec![],
            Op::Extract { of, .. } | Op::Extend { of, .. } | Op::Not(of) => vec![of],
            Op::Add(a, b)
            | Op::Sub(a, b)
            | Op::Mul { a, b, .. }
            | Op::Less { a, b, .. }
            | Op::Eq(a, b)
            | Op::And(a, b)
            | Op::Or(a, b)
            | Op::Xor(a, b)
            | Op::Concat { high: a, low: b } => vec![a, b],
            Op::Mux { cond, yes, no } => vec![cond, yes, no],
        }
    }
}

/// Remove the operations that no output needs. They would take space, and steps
/// of their own after the outputs are ready.
fn remove_unused(nodes: &mut Vec<Node>, outputs: &mut [(String, Id)]) {
    let mut used = vec![false; nodes.len()];
    for &(_, id) in outputs.iter() {
        used[id] = true;
    }
    // Operands come first, so each operation is reached after all of its users.
    for id in (0..nodes.len()).rev() {
        if used[id] {
            for operand in nodes[id].op.operands() {
                used[operand] = true;
            }
        }
    }
    // The new place of each operation that stays.
    let places = used.iter().scan(0, |next, &used| {
        let place = *next;
        *next += usize::from(used);
        Some(place)
    });
    let places: Vec<Id> = places.collect();
    let mut each = used.into_iter();
    nodes.retain(|_| each.next().expect("one for each node"));
    for node in nodes {
        for operand in node.op.operands_mut() {
            *operand = places[*operand];
        }
    }
    for (_, id) in outputs {
        *id = places[*id];
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub op: Op,
    pub width: u32,
    /// The cycle that computes it, from 1, or 0 for an input or constant, which
    /// is there throughout.
    pub step: u32,
}

/// The logic of a turn, divided over its cycles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Steps {
    pub nodes: Vec<Node>,
    /// Output ports `out_<name>`, valid in the last cycle.
    pub outputs: Vec<(String, Id)>,
}

/// Why a turn cannot be divided.
pub(crate) enum Refused {
    TooLarge,
    /// The fewest cycles that it can take.
    Needs(u32),
}

const MAX_NODES: usize = 1 << 16;
/// Wide products are made of products of digits with this many bits.
const DIGIT: u32 = MAX_MULTIPLY_BITS;

/// The fewest cycles for one product, the same for every target. On an ECP5 these
/// allow about 90 MHz or more, like a 16-bit product in one cycle. With one cycle
/// less, `i32`, `u32` and `i64` reach only about 60, and `u64` about 80.
fn product_cycles(bits: u32) -> u32 {
    match bits {
        64 => 4,
        32 => 2,
        _ => 0,
    }
}

/// The same for one division, whose quotient bits come one after another. With
/// one cycle less, the signed ones reach only 76 to 88 MHz.
fn division_cycles(bits: u32) -> u32 {
    match bits {
        64 => 66,
        32 => 17,
        16 => 9,
        _ => 4,
    }
}

/// Rough time for one operation with its wiring, in picoseconds on an ECP5. It
/// only guides where to divide the work: it cannot change a result, and real
/// speeds come from a timing report.
fn delay(op: &Op, width: impl Fn(Id) -> u32) -> u32 {
    match *op {
        Op::Mul { .. } => 6000,
        Op::Add(a, _) | Op::Sub(a, _) | Op::Less { a, .. } => 1500 + 30 * width(a),
        Op::Eq(a, _) => 1200 + 20 * width(a),
        Op::And(..) | Op::Or(..) | Op::Xor(..) => 800,
        Op::Mux { .. } => 1000,
        _ => 0,
    }
}
/// Time from an output to the registers that keep it.
const COMMIT: u32 = 1000;

/// Divide the turn of `actor` over `cycles` cycles.
pub(crate) fn divide(actor: &Actor, functions: &[Function], cycles: u32) -> Result<Steps, Refused> {
    let mut b = Builder::new(functions, DIGIT);
    let outputs = b.actor(actor).ok_or(Refused::TooLarge)?;
    // Also of values that nothing uses, so that the rule stays simple.
    let needs = b.needs.iter().copied().max();
    match needs {
        Some(needs) if needs > cycles => Err(Refused::Needs(needs)),
        _ => Ok(schedule(b.nodes, outputs, cycles)),
    }
}

/// Give every operation the earliest step that keeps each step shorter than
/// some limit, for the lowest limit that fits in `cycles`.
fn schedule(mut nodes: Vec<Node>, mut outputs: Vec<(String, Id)>, cycles: u32) -> Steps {
    remove_unused(&mut nodes, &mut outputs);
    let delays: Vec<u32> = nodes
        .iter()
        .map(|n| delay(&n.op, |id| nodes[id].width))
        .collect();
    // The step of every operation, and the number of steps in all.
    let place = |limit: u32| {
        let mut places: Vec<(u32, u32)> = Vec::with_capacity(nodes.len());
        for (node, &delay) in nodes.iter().zip(&delays) {
            let ready = node.op.operands().iter().map(|&id| places[id]).max();
            places.push(match ready {
                None => (0, 0),
                Some((step, time)) if step > 0 && time + delay <= limit => (step, time + delay),
                Some((step, _)) => (step + 1, delay),
            });
        }
        let ends = outputs.iter().map(|&(_, id)| {
            let (step, time) = places[id];
            step + u32::from(time + COMMIT > limit)
        });
        let last = ends.max().unwrap_or(1);
        (places, last)
    };
    let slowest = delays.iter().max().copied().unwrap_or(0) + COMMIT;
    let (mut low, mut high) = (slowest, slowest);
    while place(high).1 > cycles {
        low = high + 1;
        high *= 2;
    }
    while low < high {
        let middle = low + (high - low) / 2;
        if place(middle).1 > cycles {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    let (places, _) = place(high);
    for (node, (step, _)) in nodes.iter_mut().zip(places) {
        node.step = step;
    }
    let steps = Steps { nodes, outputs };
    assert!(steps.last() <= cycles, "the work fits in the turn");
    steps
}

fn mask(width: u32) -> u128 {
    u128::MAX >> (128 - width)
}

fn signed(v: u128, width: u32) -> i128 {
    let unused = 128 - width;
    (v << unused) as i128 >> unused
}

fn bits(v: Value) -> (u64, u32) {
    match v {
        Value::Int(ty, v) => ((v as u128 & mask(ty.bits)) as u64, ty.bits),
        Value::Bool(v) => (v.into(), 1),
    }
}

impl Steps {
    /// Which values need a register: those used in a later step than their own,
    /// and the outputs that are ready before the last step.
    pub fn kept(&self) -> Vec<bool> {
        let mut kept = vec![false; self.nodes.len()];
        for node in &self.nodes {
            for id in node.op.operands() {
                kept[id] |= self.is_earlier(id, node.step);
            }
        }
        let last = self.last();
        for &(_, id) in &self.outputs {
            kept[id] |= self.is_earlier(id, last);
        }
        kept
    }

    /// Whether `step` must read this value from its register.
    pub fn is_earlier(&self, id: Id, step: u32) -> bool {
        (1..step).contains(&self.nodes[id].step)
    }

    /// The last step with any work, whose cycle and later ones show the outputs.
    pub fn last(&self) -> u32 {
        self.nodes.iter().map(|n| n.step).max().unwrap_or(0)
    }

    /// Reference semantics of the registers: the outputs after `cycles` cycles
    /// with steady inputs, when every register starts with a value from `junk`.
    pub fn run(
        &self,
        inputs: &[(&str, Value)],
        cycles: u32,
        mut junk: impl FnMut() -> u128,
    ) -> Vec<(&str, u128)> {
        let keep = |n: &Node, v: u128| v & mask(n.width);
        let mut kept: Vec<u128> = self.nodes.iter().map(|n| keep(n, junk())).collect();
        for cycle in 1.. {
            let mut now: Vec<u128> = Vec::with_capacity(self.nodes.len());
            for n in &self.nodes {
                let get = |id| [now[id], kept[id]][usize::from(self.is_earlier(id, n.step))];
                let width = |id: Id| self.nodes[id].width;
                let sign = |id: Id| signed(get(id), width(id));
                let v = match &n.op {
                    Op::Input(name) => {
                        let input = inputs.iter().find(|(given, _)| given == name);
                        bits(input.expect("every input is given").1).0.into()
                    }
                    Op::Const(v) => (*v).into(),
                    Op::Add(a, b) => get(*a).wrapping_add(get(*b)),
                    Op::Sub(a, b) => get(*a).wrapping_sub(get(*b)),
                    Op::Mul { signed, a, b } if *signed => (sign(*a) * sign(*b)) as u128,
                    Op::Mul { a, b, .. } => get(*a) * get(*b),
                    Op::Extract { of, low } => get(*of) >> low,
                    Op::Concat { high, low } => get(*high) << width(*low) | get(*low),
                    Op::Extend { signed, of } if *signed => sign(*of) as u128,
                    Op::Extend { of, .. } => get(*of),
                    Op::Less { signed, a, b } if *signed => (sign(*a) < sign(*b)).into(),
                    Op::Less { a, b, .. } => (get(*a) < get(*b)).into(),
                    Op::Eq(a, b) => (get(*a) == get(*b)).into(),
                    Op::And(a, b) => get(*a) & get(*b),
                    Op::Or(a, b) => get(*a) | get(*b),
                    Op::Xor(a, b) => get(*a) ^ get(*b),
                    Op::Not(a) => !get(*a),
                    Op::Mux { cond, yes, no } => get(if get(*cond) == 1 { *yes } else { *no }),
                };
                now.push(keep(n, v));
            }
            if cycle == cycles {
                let last = self.last();
                let early = |id| self.is_earlier(id, last);
                let value = |id| [now[id], kept[id]][usize::from(early(id))];
                let outputs = self.outputs.iter();
                return outputs.map(|(name, id)| (&**name, value(*id))).collect();
            }
            kept = now;
        }
        unreachable!("a turn ends")
    }

    /// The result of [`Steps::run`] as the actor sees it: what leaves the actor,
    /// then the new state.
    pub fn turn(
        &self,
        actor: &Actor,
        state: &[Value],
        message: &[Value],
        junk: impl FnMut() -> u128,
    ) -> Result<Vec<u128>, EvalError> {
        let names = actor.turn_inputs();
        let given = message.iter().chain(state).copied();
        let inputs: Vec<(&str, Value)> = names.iter().map(|p| p.name.as_str()).zip(given).collect();
        let outputs = self.run(&inputs, actor.cycles, junk);
        let (fault, values) = outputs.split_last().expect("a fault output");
        match fault.1 {
            0 => Ok(values.iter().map(|(_, v)| *v).collect()),
            _ => Err(EvalError::Fault),
        }
    }
}

/// Names in scope while building one turn or function.
type Names = HashMap<String, Id>;

struct Builder<'a> {
    functions: &'a [Function],
    digit: u32,
    nodes: Vec<Node>,
    /// Equal operations are built once.
    known: HashMap<(Op, u32), Id>,
    /// The fewest cycles before each value is ready.
    needs: Vec<u32>,
}

impl<'a> Builder<'a> {
    fn new(functions: &'a [Function], digit: u32) -> Self {
        Builder {
            functions,
            digit,
            nodes: vec![],
            known: HashMap::new(),
            needs: vec![],
        }
    }

    /// The output ports of the turn logic, with `fault` last. The new state is
    /// meaningless on a fault. `None` if the graph is too large.
    fn actor(&mut self, a: &Actor) -> Option<Vec<(String, Id)>> {
        let mut inputs = Names::new();
        for p in a.turn_inputs() {
            let width = match p.ty {
                Ty::Int(ty) => ty.bits,
                Ty::Bool => 1,
            };
            let id = self.push(Op::Input(p.name.clone()), width);
            inputs.insert(p.name, id);
        }
        let mut locals = Names::new();
        let (mut state, mut fault) = self.turn(&a.turn, &inputs, &mut locals)?;
        let result = state.remove(0);
        // What leaves the actor: the reply, or whether to emit and the message.
        let mut leaving = vec![("result".to_string(), result)];
        if let Some(e) = &a.emission {
            let mut locals = Names::new();
            if let Some(name) = &e.result {
                locals.insert(name.clone(), result);
            }
            let (emitted, f) = self.turn(&e.body, &inputs, &mut locals)?;
            fault = self.either(fault, f);
            let fields = e.message.iter().map(|p| format!("mail_{}", p.name));
            let names = std::iter::once("emit".to_string()).chain(fields);
            leaving = names.zip(emitted).collect();
        }
        let fault = fault.unwrap_or_else(|| self.constant(0, 1));
        for (_, id) in &mut leaving {
            let none = self.constant(0, self.nodes[*id].width);
            *id = self.mux(fault, none, *id);
        }
        let names = a.state.iter().map(|s| format!("state_{}", s.name));
        leaving.extend(names.zip(state));
        leaving.push(("fault".into(), fault));
        Some(leaving)
    }

    fn push(&mut self, op: Op, width: u32) -> Id {
        let key = (op, width);
        if let Some(&id) = self.known.get(&key) {
            return id;
        }
        let id = self.nodes.len();
        let needs = key.0.operands().iter().map(|&o| self.needs[o]).max();
        self.needs.push(needs.unwrap_or(0));
        self.nodes.push(Node {
            op: key.0.clone(),
            width,
            step: 0,
        });
        self.known.insert(key, id);
        id
    }

    fn constant(&mut self, v: u64, width: u32) -> Id {
        self.push(Op::Const(v), width)
    }

    fn mux(&mut self, cond: Id, yes: Id, no: Id) -> Id {
        if yes == no {
            return yes;
        }
        self.push(Op::Mux { cond, yes, no }, self.nodes[yes].width)
    }

    fn extract(&mut self, of: Id, low: u32, width: u32) -> Id {
        if width == self.nodes[of].width {
            return of;
        }
        self.push(Op::Extract { of, low }, width)
    }

    fn extend(&mut self, of: Id, signed: bool, width: u32) -> Id {
        if width == self.nodes[of].width {
            return of;
        }
        self.push(Op::Extend { signed, of }, width)
    }

    fn either(&mut self, a: Option<Id>, b: Option<Id>) -> Option<Id> {
        match (a, b) {
            (Some(a), Some(b)) => Some(self.push(Op::Or(a, b), 1)),
            (a, b) => a.or(b),
        }
    }

    /// Only the selected arm can fault.
    fn selected(&mut self, cond: Id, yes: Option<Id>, no: Option<Id>) -> Option<Id> {
        if yes.is_none() && no.is_none() {
            return None;
        }
        let none = self.constant(0, 1);
        Some(self.mux(cond, yes.unwrap_or(none), no.unwrap_or(none)))
    }

    /// Returns the value of each output, and the fault condition.
    fn turn(
        &mut self,
        t: &Turn,
        inputs: &Names,
        locals: &mut Names,
    ) -> Option<(Vec<Id>, Option<Id>)> {
        Some(match t {
            Turn::Let { name, value, body } => {
                let (v, fault) = self.value(value, inputs, locals)?;
                locals.insert(name.clone(), v);
                let (values, f) = self.turn(body, inputs, locals)?;
                (values, self.either(fault, f))
            }
            Turn::If { cond, yes, no } => {
                let (c, fault) = self.value(cond, inputs, locals)?;
                let (yes, fy) = self.turn(yes, inputs, locals)?;
                let (no, fnn) = self.turn(no, inputs, locals)?;
                let pairs = yes.into_iter().zip(no);
                let values = pairs.map(|(y, n)| self.mux(c, y, n)).collect();
                let arm = self.selected(c, fy, fnn);
                (values, self.either(fault, arm))
            }
            Turn::Done(outputs) => {
                let (mut values, mut fault) = (Vec::new(), None);
                for e in outputs {
                    let (v, f) = self.value(e, inputs, locals)?;
                    values.push(v);
                    fault = self.either(fault, f);
                }
                (values, fault)
            }
        })
    }

    /// Returns the value and, if it can fault, a bit set when it does.
    fn value(&mut self, e: &Expr, inputs: &Names, locals: &mut Names) -> Option<(Id, Option<Id>)> {
        if self.nodes.len() > MAX_NODES {
            return None;
        }
        Some(match e {
            Expr::Input { name, .. } => (inputs[name], None),
            Expr::Local { name, .. } => (locals[name], None),
            Expr::Const(v) => {
                let (v, width) = bits(*v);
                (self.constant(v, width), None)
            }
            Expr::Let { name, value, body } => {
                let (v, fault) = self.value(value, inputs, locals)?;
                locals.insert(name.clone(), v);
                let (v, f) = self.value(body, inputs, locals)?;
                (v, self.either(fault, f))
            }
            Expr::Arith { op, ty, lhs, rhs } => {
                let (a, fa) = self.value(lhs, inputs, locals)?;
                let (b, fb) = self.value(rhs, inputs, locals)?;
                let operands = self.either(fa, fb);
                let (v, fault) = match op {
                    ArithOp::Mul => self.product(a, b, *ty),
                    ArithOp::Div | ArithOp::Rem => self.division(*op, a, b, *ty),
                    ArithOp::Add | ArithOp::Sub => {
                        // One more bit holds the exact result.
                        let (bits, wide) = (ty.bits, ty.bits + 1);
                        let a = self.extend(a, ty.signed, wide);
                        let b = self.extend(b, ty.signed, wide);
                        let add = *op == ArithOp::Add;
                        let sum = self.push(if add { Op::Add(a, b) } else { Op::Sub(a, b) }, wide);
                        let mut fault = self.extract(sum, bits, 1);
                        if ty.signed {
                            let sign = self.extract(sum, bits - 1, 1);
                            fault = self.push(Op::Xor(fault, sign), 1);
                        }
                        (self.extract(sum, 0, bits), fault)
                    }
                };
                (v, self.either(operands, Some(fault)))
            }
            Expr::Compare { op, lhs, rhs } => {
                let signed = matches!(lhs.ty(), Ty::Int(ty) if ty.signed);
                let (a, fa) = self.value(lhs, inputs, locals)?;
                let (b, fb) = self.value(rhs, inputs, locals)?;
                let less = |a, b| Op::Less { signed, a, b };
                let (op, negate) = match op {
                    CmpOp::Eq => (Op::Eq(a, b), false),
                    CmpOp::Ne => (Op::Eq(a, b), true),
                    CmpOp::Lt => (less(a, b), false),
                    CmpOp::Ge => (less(a, b), true),
                    CmpOp::Gt => (less(b, a), false),
                    CmpOp::Le => (less(b, a), true),
                };
                let mut v = self.push(op, 1);
                if negate {
                    v = self.push(Op::Not(v), 1);
                }
                (v, self.either(fa, fb))
            }
            Expr::Logic { op, lhs, rhs } => {
                let (a, fa) = self.value(lhs, inputs, locals)?;
                let (b, fb) = self.value(rhs, inputs, locals)?;
                // A fault on the right counts only when the right is reached.
                let (v, fb) = match op {
                    LogicOp::And => (self.push(Op::And(a, b), 1), self.selected(a, fb, None)),
                    LogicOp::Or => (self.push(Op::Or(a, b), 1), self.selected(a, None, fb)),
                };
                (v, self.either(fa, fb))
            }
            Expr::Convert { ty, value } => {
                let from = value.int_ty();
                let (v, fault) = self.value(value, inputs, locals)?;
                let wrong = match from.fit(*ty) {
                    Fit::Always => None,
                    Fit::ZeroFrom(low) => {
                        let width = from.bits - low;
                        let zero = self.constant(0, width);
                        Some((self.extract(v, low, width), zero))
                    }
                    Fit::SignFrom(low) => {
                        let width = from.bits - low;
                        let sign = self.extract(v, from.bits - 1, 1);
                        let signs = self.extend(sign, true, width);
                        Some((self.extract(v, low, width), signs))
                    }
                };
                let wrong = wrong.map(|(high, expected)| {
                    let same = self.push(Op::Eq(high, expected), 1);
                    self.push(Op::Not(same), 1)
                });
                let v = if ty.bits < from.bits {
                    self.extract(v, 0, ty.bits)
                } else {
                    self.extend(v, from.signed, ty.bits)
                };
                (v, self.either(fault, wrong))
            }
            Expr::Not(e) => {
                let (v, fault) = self.value(e, inputs, locals)?;
                (self.push(Op::Not(v), 1), fault)
            }
            Expr::If { cond, yes, no } => {
                let (c, fault) = self.value(cond, inputs, locals)?;
                let (y, fy) = self.value(yes, inputs, locals)?;
                let (n, fnn) = self.value(no, inputs, locals)?;
                let arm = self.selected(c, fy, fnn);
                (self.mux(c, y, n), self.either(fault, arm))
            }
            // A called function becomes part of the turn.
            Expr::Call { function, args, .. } => {
                let (mut given, mut fault) = (Names::new(), None);
                for (name, arg) in args {
                    let (v, f) = self.value(arg, inputs, locals)?;
                    given.insert(name.clone(), v);
                    fault = self.either(fault, f);
                }
                let functions = self.functions;
                let callee = functions.iter().find(|f| f.name() == function);
                let body = callee.expect("admitted call").body();
                let (v, f) = self.value(body, &given, &mut Names::new())?;
                (v, self.either(fault, f))
            }
        })
    }

    /// The checked product: its value, and whether it does not fit.
    ///
    /// A wide one is long multiplication. Products of two digits are added up by
    /// column, and then each column takes the carry of the one below it, so no
    /// addition is much wider than two digits.
    fn product(&mut self, a: Id, b: Id, ty: IntTy) -> (Id, Id) {
        let (bits, digit, signed) = (ty.bits, self.digit, ty.signed);
        let needs = self.needs[a].max(self.needs[b]) + product_cycles(bits);
        // The lower and upper half of the exact result.
        let (low, high) = if bits <= digit {
            let exact = self.push(Op::Mul { signed, a, b }, 2 * bits);
            (
                self.extract(exact, 0, bits),
                self.extract(exact, bits, bits),
            )
        } else {
            let digits = bits / digit;
            let wide = 2 * digit + 6;
            let mut columns: Vec<Vec<Id>> = vec![vec![]; 2 * digits as usize - 1];
            for i in 0..digits {
                for j in 0..digits {
                    let (a, b) = (self.digit(a, i, signed), self.digit(b, j, signed));
                    let exact = self.push(Op::Mul { signed, a, b }, 2 * self.nodes[a].width);
                    let exact = self.extend(exact, signed, wide);
                    columns[(i + j) as usize].push(exact);
                }
            }
            let (mut done, mut total) = (Vec::new(), None);
            for mut column in columns {
                while column.len() > 1 {
                    let pairs = column.chunks(2);
                    column = pairs
                        .map(|pair| match *pair {
                            [a, b] => self.push(Op::Add(a, b), wide),
                            _ => pair[0],
                        })
                        .collect();
                }
                total = Some(match total {
                    None => column[0],
                    Some(below) => {
                        done.push(self.extract(below, 0, digit));
                        let carry = self.extract(below, digit, wide - digit);
                        let carry = self.extend(carry, signed, wide);
                        self.push(Op::Add(column[0], carry), wide)
                    }
                });
            }
            // The last column holds the two highest digits.
            let top = total.expect("at least one column");
            done.push(self.extract(top, 0, 2 * digit));
            let high = done.split_off(digits as usize);
            (self.join(done), self.join(high))
        };
        // It fits if every upper bit repeats the sign, or is zero for an
        // unsigned type.
        let expected = if signed {
            let sign = self.extract(low, bits - 1, 1);
            self.extend(sign, true, bits)
        } else {
            self.constant(0, bits)
        };
        let fits = self.push(Op::Eq(high, expected), 1);
        let fault = self.push(Op::Not(fits), 1);
        for id in [low, fault] {
            self.needs[id] = self.needs[id].max(needs);
        }
        (low, fault)
    }

    /// A quotient or remainder, and whether the division faults.
    ///
    /// This is long division of the magnitudes, highest bit first: each step
    /// subtracts the divisor if it still fits. The quotient and remainder of the
    /// same numbers are two results of one division, which is built once.
    fn division(&mut self, op: ArithOp, a: Id, b: Id, ty: IntTy) -> (Id, Id) {
        let bits = ty.bits;
        let needs = self.needs[a].max(self.needs[b]) + division_cycles(bits);
        let zero = self.constant(0, bits);
        let by_zero = self.push(Op::Eq(b, zero), 1);
        let (negative_a, a) = self.magnitude(a, ty);
        let (negative_b, b) = self.magnitude(b, ty);
        let divisor = self.extend(b, false, bits + 1);
        let (mut rest, mut quotient) = (zero, Vec::new());
        for k in (0..bits).rev() {
            let low = self.extract(a, k, 1);
            let part = self.push(Op::Concat { high: rest, low }, bits + 1);
            let less = self.push(Op::Sub(part, divisor), bits + 1);
            // `rest` was below the divisor, so a difference that is not negative
            // is below it too, and leaves the top bit zero.
            let negative = self.extract(less, bits, 1);
            let (part, less) = (self.extract(part, 0, bits), self.extract(less, 0, bits));
            rest = self.mux(negative, part, less);
            quotient.push(self.push(Op::Not(negative), 1));
        }
        quotient.reverse();
        let (value, fault) = if op == ArithOp::Rem {
            (self.negated(negative_a, rest), by_zero)
        } else {
            let highest = quotient[bits as usize - 1];
            let quotient = self.join(quotient);
            match (negative_a, negative_b) {
                (Some(a), Some(b)) => {
                    let negative = self.push(Op::Xor(a, b), 1);
                    // Only the minimum divided by -1 is too large.
                    let positive = self.push(Op::Not(negative), 1);
                    let overflow = self.push(Op::And(highest, positive), 1);
                    let fault = self.push(Op::Or(by_zero, overflow), 1);
                    (self.negated(Some(negative), quotient), fault)
                }
                _ => (quotient, by_zero),
            }
        };
        // Not the fault, which the program may also compute: `b == 0`.
        self.needs[value] = self.needs[value].max(needs);
        (value, fault)
    }

    /// The sign of a number of a signed type, and its distance from zero.
    fn magnitude(&mut self, of: Id, ty: IntTy) -> (Option<Id>, Id) {
        let negative = ty.signed.then(|| self.extract(of, ty.bits - 1, 1));
        (negative, self.negated(negative, of))
    }

    /// Minus `of` if `negative`.
    fn negated(&mut self, negative: Option<Id>, of: Id) -> Id {
        let Some(negative) = negative else { return of };
        let width = self.nodes[of].width;
        let zero = self.constant(0, width);
        let minus = self.push(Op::Sub(zero, of), width);
        self.mux(negative, minus, of)
    }

    /// Digit `k` of a number. In a signed one the highest digit has the sign, so
    /// every digit gets one more bit to be multiplied as a signed number.
    fn digit(&mut self, of: Id, k: u32, signed: bool) -> Id {
        let width = self.digit;
        let digit = self.extract(of, k * width, width);
        if !signed {
            return digit;
        }
        let highest = (k + 1) * width == self.nodes[of].width;
        self.extend(digit, highest, width + 1)
    }

    /// Put parts together, lowest first.
    fn join(&mut self, parts: Vec<Id>) -> Id {
        let joined = parts.into_iter().reduce(|low, high| {
            let width = self.nodes[low].width + self.nodes[high].width;
            self.push(Op::Concat { high, low }, width)
        });
        joined.expect("at least one part")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pair of 8-bit values, with digits small enough that the product is
    /// put together as for 32 and 64 bits. One cycle, because this is about the
    /// arithmetic; `tests/turn_cycles.rs` covers the division into steps.
    #[test]
    fn long_multiplication_is_exact() {
        let types = [IntTy::signed(8), IntTy::unsigned(8)];
        std::thread::scope(|scope| {
            for (digit, ty) in [4, 2].into_iter().flat_map(|d| types.map(|ty| (d, ty))) {
                scope.spawn(move || every_product(digit, ty));
            }
        });
    }

    /// Every pair of 8-bit values, in one cycle and divided into steps.
    #[test]
    fn long_division_is_exact() {
        std::thread::scope(|scope| {
            for ty in [IntTy::signed(8), IntTy::unsigned(8)] {
                for op in [ArithOp::Div, ArithOp::Rem] {
                    for cycles in [1, 3, 9] {
                        scope.spawn(move || every_division(op, ty, cycles));
                    }
                }
            }
        });
    }

    fn every_division(op: ArithOp, ty: IntTy, cycles: u32) {
        let mut b = Builder::new(&[], DIGIT);
        let inputs = ["a", "b"].map(|name| b.push(Op::Input(name.into()), 8));
        let (value, fault) = b.division(op, inputs[0], inputs[1], ty);
        let outputs = vec![("value".to_string(), value), ("fault".to_string(), fault)];
        let steps = schedule(b.nodes, outputs, cycles);
        for x in ty.min()..=ty.max() {
            for y in ty.min()..=ty.max() {
                let given = [("a", Value::Int(ty, x)), ("b", Value::Int(ty, y))];
                let out = steps.run(&given, cycles, || 0xa5a5);
                // Written out, so that it does not repeat `ArithOp::apply`.
                let exact = match op {
                    _ if y == 0 => None,
                    ArithOp::Div if (x, y) == (-128, -1) => None,
                    ArithOp::Div => {
                        let size = x.abs() / y.abs();
                        Some(if (x < 0) != (y < 0) { -size } else { size })
                    }
                    _ => {
                        let size = x.abs() % y.abs();
                        Some(if x < 0 { -size } else { size })
                    }
                };
                let given = format!("{op:?} {x} {y} in {cycles}");
                assert_eq!(out[1].1, u128::from(exact.is_none()), "{given}");
                if let Some(exact) = exact {
                    assert_eq!(out[0].1, exact as u128 & 0xff, "{given}");
                }
                assert_eq!(op.apply(ty, x, y), exact, "{given}");
            }
        }
    }

    /// The remainder of a division that is there already costs only its sign.
    #[test]
    fn a_quotient_and_its_remainder_share_the_division() {
        let mut b = Builder::new(&[], DIGIT);
        let inputs = ["a", "b"].map(|name| b.push(Op::Input(name.into()), 64));
        b.division(ArithOp::Div, inputs[0], inputs[1], IntTy::INT);
        let one = b.nodes.len();
        b.division(ArithOp::Rem, inputs[0], inputs[1], IntTy::INT);
        assert_eq!(b.nodes.len(), one + 2, "{one}");
    }

    fn every_product(digit: u32, ty: IntTy) {
        let mut b = Builder::new(&[], digit);
        let inputs = ["a", "b"].map(|name| b.push(Op::Input(name.into()), 8));
        let (value, fault) = b.product(inputs[0], inputs[1], ty);
        let outputs = vec![("value".to_string(), value), ("fault".to_string(), fault)];
        let steps = schedule(b.nodes, outputs, 1);
        for x in ty.min()..=ty.max() {
            for y in ty.min()..=ty.max() {
                let given = [("a", Value::Int(ty, x)), ("b", Value::Int(ty, y))];
                let out = steps.run(&given, 1, || 0);
                let wrapped = (x * y) as u128 & 0xff;
                let fault = u128::from(!ty.contains(x * y));
                assert_eq!(out, [("value", wrapped), ("fault", fault)], "{x} * {y}");
            }
        }
    }
}
