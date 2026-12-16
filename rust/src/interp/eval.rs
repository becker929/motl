//! The walk over the checked syntax tree: statements, expressions, places
//! and calls. It reads what the checker learned (`check::Annot`) instead of
//! working it out again: each expression's type, what each path's first
//! name is, which call is which function, and how each handler unwraps.

use std::collections::VecDeque;
use std::fs::File;
use std::mem;
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::time::Instant;

use super::builtin;
use super::layout::Layouts;
use super::ops::{self, Fault};
use super::system::{Input, Output};
use super::value::{byte_array, Value};
use crate::ast::*;
use crate::check::{CallTarget, ElseKind, FuncInfo, PathRoot, Program};
use crate::error::{At, CompileError, Pos};
use crate::types::{IntK, Type};

/// Why the program stopped before its end.
#[derive(Debug)]
pub enum Stop {
    /// A trap: the text after `trap: ` (SPEC.md section 10).
    Trap(String),
    /// `exit` with this code.
    Exit(u8),
    /// A bug in the interpreter: something the checker rules out happened.
    Bug(CompileError),
    /// Something the interpreter can't do as the spec says, in one line.
    Unsupported(String),
    /// The step budget ran out (the fuzzer's watchdog).
    OutOfFuel,
}

impl From<CompileError> for Stop {
    fn from(e: CompileError) -> Stop {
        Stop::Bug(e)
    }
}

pub type Eval<T> = Result<T, Stop>;

pub fn trap(kind: &str) -> Stop {
    Stop::Trap(kind.to_string())
}

#[track_caller]
pub fn bug(pos: Pos) -> Stop {
    Stop::Bug(CompileError::bug(pos))
}

/// An operation's fault, as a stop.
#[track_caller]
pub fn fault(f: Fault, pos: Pos) -> Stop {
    match f {
        Fault::Trap(kind) => trap(kind),
        Fault::Bug => bug(pos),
    }
}

/// How a statement ended.
pub enum Flow {
    Next,
    Break,
    Continue,
    Return(Value),
    /// `fail`, with the error: a variant of the function's error choice.
    Fail(Value),
}

/// An open OS resource, behind a handle value.
pub enum Resource {
    File(File),
    FileTable(FileTable),
    Listener(TcpListener),
    Conn(TcpStream),
    Region(Region),
    Queue(Queue),
    Table(Table),
}

/// A table (SPEC.md section 9.10): each key's value, and how many keys it
/// may hold. Nothing lists the keys, so their order never shows.
pub struct Table {
    pub capacity: u64,
    pub values: std::collections::HashMap<Vec<u8>, Value>,
}

/// A file table (SPEC.md section 9.2): the files it holds, in place order,
/// and how many it may hold.
pub struct FileTable {
    pub files: Vec<File>,
    pub capacity: u64,
}

/// A queue (SPEC.md section 9.7): the messages waiting, oldest first, and
/// how many it may hold. The interpreter runs one thread, so no message is
/// ever half sent or half received.
pub struct Queue {
    pub capacity: u64,
    pub messages: VecDeque<Value>,
}

/// A region (SPEC.md section 9.6), counted in bytes as the runtime counts
/// it: its newest block's size and how much of that is taken, the first
/// block's size, and every block's together. The memory itself is made
/// only when it is taken, as the values of the slice.
#[derive(Clone, Copy)]
pub struct Region {
    pub size: u64,
    pub used: u64,
    pub first: u64,
    pub total: u64,
}

/// One function's or test's variables, newest last. A block's variables
/// are dropped when it ends.
pub struct Frame<'p> {
    pub module: usize,
    locals: Vec<(&'p str, Value)>,
    /// What each view holds lent (SPEC.md section 5.4): the view's local,
    /// the field, and the place it is given back to when the view's
    /// block ends.
    loans: Vec<(usize, usize, Place<'p>, Shape)>,
    /// The cycle of calls the function is in, and the call's depth in it
    /// (SPEC.md section 8.8); 0 outside every cycle.
    cycle: Option<usize>,
    depth: u32,
}

impl<'p> Frame<'p> {
    pub fn new(module: usize) -> Frame<'p> {
        Frame { module, locals: Vec::new(), loans: Vec::new(), cycle: None, depth: 0 }
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.locals.iter().rposition(|(n, _)| *n == name)
    }
}

/// Where a place starts.
#[derive(Clone, Debug)]
pub enum Root {
    /// A variable of the current frame, by its position.
    Local(usize),
    Const(usize),
}

#[derive(Clone, Debug)]
pub enum Step<'p> {
    Field(&'p str),
    /// An index already checked against the length.
    Index(usize),
}

/// A place: a variable, or an element or field of one, with its indexes
/// evaluated and checked (SPEC.md section 7.2).
#[derive(Clone, Debug)]
pub struct Place<'p> {
    pub root: Root,
    pub steps: Vec<Step<'p>>,
}

/// An argument evaluated but not yet given to the callee. Most arguments
/// are values at once; a slice and an `edit` place are read when the
/// call starts, after every argument is evaluated, as C reads them
/// through pointers.
pub enum Pending<'p> {
    Value(Value),
    /// A `let` slice: elements `lo` up to `hi` of the place.
    View(Place<'p>, usize, usize),
    /// An `edit` argument; for a slice parameter, the range.
    Edit(Place<'p>, Option<(usize, usize)>),
    Sink(Place<'p>),
}

/// What a place held before it was lent to a call as a slice.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Array,
    Slice(usize, usize),
    /// A list, with its room and its region (SPEC.md section 9.11).
    List(u64, usize),
    /// The value itself: a list lent whole to an `edit` field.
    Whole,
}

/// An `edit` place lent to a call, to be given back when it returns.
pub struct Lent<'p> {
    pub place: Place<'p>,
    pub shape: Option<Shape>,
}

/// The largest array the interpreter makes, in elements: each takes 32
/// bytes, so this is 512 MiB.
const MOST_ELEMENTS: u64 = 1 << 24;

/// The largest in the sandbox, where programs are made up.
const MOST_SANDBOX_ELEMENTS: u64 = 1 << 16;

pub struct Machine<'p> {
    pub p: &'p Program,
    consts: Vec<Value>,
    pub out: Output,
    /// Standard input (SPEC.md section 9.1).
    pub input: Input,
    pub handles: Vec<Option<Resource>>,
    pub start: Instant,
    /// Steps left before the run stops: loop turns and calls. `None` is no
    /// limit.
    fuel: Option<u64>,
    /// When true, every runtime function that reaches the OS stops the run
    /// instead (the fuzzer runs programs it made up).
    pub sandbox: bool,
    /// Where the stack was when the run began, to tell how much it uses.
    base: usize,
    /// The program's arguments (SPEC.md section 9.5).
    pub arguments: Vec<Vec<u8>>,
    /// The C layouts and zero values `region_take` has needed.
    pub layouts: Layouts,
}

/// How much stack the calls may use before the run stops: half of what
/// `on_big_stack` gives. The rest is room for one function's statements
/// and values, which the parser bounds at 200 levels.
const MOST_STACK: usize = crate::STACK_BYTES / 2;

/// Where the stack is now, roughly: the address of a local.
#[inline(never)]
fn stack_here() -> usize {
    let here = 0u8;
    std::hint::black_box(std::ptr::addr_of!(here)).addr()
}

impl<'p> Machine<'p> {
    pub fn new(
        p: &'p Program,
        (out, input): (Output, Input),
        fuel: Option<u64>,
        sandbox: bool,
        arguments: Vec<Vec<u8>>,
    ) -> Machine<'p> {
        let base = stack_here();
        let start = Instant::now();
        let layouts = Layouts::default();
        Machine { p, consts: Vec::new(), out, input, handles: Vec::new(), start, fuel, sandbox, base, arguments, layouts }
    }

    /// Works out every constant's value. Constants are literals (SPEC.md
    /// section 8.5), so this can't trap.
    pub fn constants(&mut self) -> Eval<()> {
        let p = self.p;
        for info in &p.consts {
            let module = p.module(info.module)?;
            let Item::Const(decl) = module.ast.items.at(info.item)? else { return Err(bug(Pos::START)) };
            let mut frame = Frame::new(info.module);
            let v = self.expr(&mut frame, &decl.value)?;
            self.consts.push(v);
        }
        Ok(())
    }

    /// One step of the budget.
    fn tick(&mut self) -> Eval<()> {
        if let Some(fuel) = &mut self.fuel {
            if *fuel == 0 {
                return Err(Stop::OutOfFuel);
            }
            *fuel -= 1;
        }
        Ok(())
    }

    /// The type the checker gave `e`, with literal types at their defaults.
    pub fn ty(&self, e: &Expr) -> Eval<Type> {
        match self.p.annot.ty.get(e.id) {
            Some(Type::IntLit) => Ok(Type::Int(IntK::I64)),
            Some(Type::FloatLit) => Ok(Type::F64),
            // a number type runs as its base (SPEC.md section 5.3)
            Some(t) => Ok(t.plain()),
            None => Err(bug(e.pos)),
        }
    }

    /// Stops the run if an array made of `count` copies of something of
    /// `weight` (`Value::weight`) is too large to make.
    pub fn room_for(&self, count: u64, weight: u64, pos: Pos) -> Eval<usize> {
        let most = if self.sandbox { MOST_SANDBOX_ELEMENTS } else { MOST_ELEMENTS };
        let total = count.saturating_mul(weight);
        if total > most {
            return Err(Stop::Unsupported(format!(
                "an array of {total} values in all, at {}, is more than the interpreter makes ({most})",
                self.location(pos, None)
            )));
        }
        usize::try_from(count).map_err(|_| bug(pos))
    }

    /// A position as traps and errors write it: `LINE:COL`, or
    /// `PATH:LINE:COL` in a package.
    pub fn location(&self, pos: Pos, module: Option<usize>) -> String {
        match module.and_then(|m| self.p.modules.get(m)).and_then(|md| md.file.as_ref()) {
            Some(file) => format!("{file}:{}:{}", pos.line, pos.col),
            None => format!("{}:{}", pos.line, pos.col),
        }
    }

    // ----- functions and tests -----

    fn function(&self, id: usize) -> Eval<(&'p FuncInfo, &'p Function)> {
        let p = self.p;
        let info = p.funcs.at(id)?;
        let module = p.module(info.module)?;
        match module.ast.items.at(info.item)? {
            Item::Function(func) => Ok((info, func)),
            Item::Struct(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) | Item::Test(_) => Err(bug(Pos::START)),
        }
    }

    /// Runs `main`.
    pub fn main(&mut self) -> Eval<()> {
        let p = self.p;
        let main = p.modules.iter().find(|m| m.path == "main").and_then(|m| m.items.get("main"));
        let Some(crate::check::ItemRef::Func(id)) = main else { return Err(bug(Pos::START)) };
        let (info, func) = self.function(*id)?;
        let mut frame = Frame::new(info.module);
        match self.body(&mut frame, &func.body)? {
            Ok(_) => Ok(()),
            Err(_) => Err(bug(func.name_pos)),
        }
    }

    /// Runs test number `index`.
    pub fn test(&mut self, index: usize) -> Eval<()> {
        let p = self.p;
        let t = p.tests.at(index)?;
        let Item::Test(decl) = p.module(t.module)?.ast.items.at(t.item)? else { return Err(bug(Pos::START)) };
        let mut frame = Frame::new(t.module);
        match self.body(&mut frame, &decl.body)? {
            Ok(_) => Ok(()),
            Err(_) => Err(bug(decl.pos)),
        }
    }

    /// A function's or test's body: its result, or its error.
    fn body(&mut self, f: &mut Frame<'p>, b: &'p Block) -> Eval<Result<Value, Value>> {
        match self.block(f, b)? {
            Flow::Next => Ok(Ok(Value::Void)),
            Flow::Return(v) => Ok(Ok(v)),
            Flow::Fail(error) => Ok(Err(error)),
            Flow::Break | Flow::Continue => Err(bug(b.close)),
        }
    }

    // ----- statements -----

    pub fn block(&mut self, f: &mut Frame<'p>, b: &'p Block) -> Eval<Flow> {
        let mark = f.locals.len();
        let mut flow = Flow::Next;
        for s in &b.statements {
            flow = self.statement(f, s)?;
            if !matches!(flow, Flow::Next) {
                break;
            }
        }
        // A view's block ends: what it holds lent goes back.
        while f.loans.last().is_some_and(|loan| loan.0 >= mark) {
            let Some((view, k, place, shape)) = f.loans.pop() else { break };
            let held = f.locals.get_mut(view).map(|l| &mut l.1);
            let Some(Value::Struct(_, fields)) = held else { return Err(bug(b.close)) };
            let slot = Rc::make_mut(fields).get_mut(k).ok_or_else(|| bug(b.close))?;
            let back = from_view(mem::replace(slot, Value::Void), shape).ok_or_else(|| bug(b.close))?;
            *place_mut(self.p, f, &place, b.close)? = back;
        }
        f.locals.truncate(mark);
        Ok(flow)
    }

    fn condition(&mut self, f: &mut Frame<'p>, e: &'p Expr) -> Eval<bool> {
        self.expr(f, e)?.boolean().ok_or_else(|| bug(e.pos))
    }

    fn statement(&mut self, f: &mut Frame<'p>, s: &'p Statement) -> Eval<Flow> {
        match &s.kind {
            StatementKind::Declare { name, init, otherwise: None, .. } if self.is_view(init) => {
                let (v, loans) = self.view(f, init)?;
                let local = f.locals.len();
                f.locals.push((name, v));
                f.loans.extend(loans.into_iter().map(|(k, place, shape)| (local, k, place, shape)));
                Ok(Flow::Next)
            }
            StatementKind::Declare { name, init, otherwise, .. } => match self.handled(f, s, init, otherwise.as_ref())? {
                Ok(v) => {
                    // An array named whole as a slice is a view of all of
                    // it (SPEC.md section 7.3).
                    let v = match (&v, self.p.annot.decl.get(s.id)) {
                        (Value::Array(all), Some(Type::Slice(_))) => v.view(0, all.len()).ok_or_else(|| bug(s.pos))?,
                        _ => v,
                    };
                    f.locals.push((name, v));
                    Ok(Flow::Next)
                }
                Err(flow) => Ok(flow),
            },
            StatementKind::Assign { target, value, otherwise, .. } => {
                // The target first, then the value (SPEC.md section 8.3).
                let (place, value_handler) = match otherwise {
                    Some(oc) if self.p.annot.else_kind.get(s.id) == Some(&ElseKind::Target) => {
                        match self.checked_place(f, target, oc)? {
                            Ok(place) => (place, None),
                            Err(flow) => return Ok(flow),
                        }
                    }
                    Some(_) | None => (self.place(f, target, target.parts.len())?, otherwise.as_ref()),
                };
                // The checker allows no whole slice to be set (SPEC.md section 7.1).
                if place.steps.is_empty() && matches!(self.get(f, &place, s.pos)?, Value::Slice(..)) {
                    return Err(bug(s.pos));
                }
                let v = match self.handled(f, s, value, value_handler)? {
                    Ok(v) => v,
                    Err(flow) => return Ok(flow),
                };
                *place_mut(self.p, f, &place, s.pos)? = v;
                Ok(Flow::Next)
            }
            StatementKind::Discard { value, otherwise } => match self.handled(f, s, value, otherwise.as_ref())? {
                Ok(_) => Ok(Flow::Next),
                Err(flow) => Ok(flow),
            },
            StatementKind::Call { call, otherwise } => match (self.call(f, call)?, otherwise) {
                (Ok(_), _) => Ok(Flow::Next),
                (Err(error), Some(oc)) => self.handler(f, oc, Some(error)),
                (Err(_), None) => Err(bug(call.pos)),
            },
            StatementKind::If { cond, then, otherwise } => {
                if self.condition(f, cond)? {
                    self.block(f, then)
                } else {
                    match otherwise {
                        None => Ok(Flow::Next),
                        Some(Else::Block(b)) => self.block(f, b),
                        Some(Else::If(next)) => self.statement(f, next),
                    }
                }
            }
            StatementKind::While { cond, body } => {
                loop {
                    self.tick()?;
                    if !self.condition(f, cond)? {
                        return Ok(Flow::Next);
                    }
                    match self.block(f, body)? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => return Ok(Flow::Next),
                        flow @ (Flow::Return(_) | Flow::Fail(_)) => return Ok(flow),
                    }
                }
            }
            StatementKind::For { name, lo, hi: Some(hi), body, .. } => {
                // Both bounds once, before the loop (SPEC.md section 8.4).
                let first = self.expr(f, lo)?.int().ok_or_else(|| bug(lo.pos))?;
                let limit = self.expr(f, hi)?.int().ok_or_else(|| bug(hi.pos))?;
                let mut next = first;
                while next < limit {
                    self.tick()?;
                    let flow = self.turn(f, name, Value::Int(next), body)?;
                    next += 1;
                    match flow {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        flow @ (Flow::Return(_) | Flow::Fail(_)) => return Ok(flow),
                    }
                }
                Ok(Flow::Next)
            }
            StatementKind::For { name, lo, hi: None, body, .. } => {
                // The values are read as the loop reaches them, so an
                // element changed in the loop is seen changed.
                let (source, start, count) = self.source(f, lo)?;
                for k in 0..count {
                    self.tick()?;
                    let element = match &source {
                        Ok(place) => self.get(f, place, lo.pos)?.elems().and_then(|e| e.get(start + k)).cloned(),
                        Err(value) => value.elems().and_then(|e| e.get(start + k)).cloned(),
                    };
                    let flow = self.turn(f, name, element.ok_or_else(|| bug(lo.pos))?, body)?;
                    match flow {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        flow @ (Flow::Return(_) | Flow::Fail(_)) => return Ok(flow),
                    }
                }
                Ok(Flow::Next)
            }
            StatementKind::Match { value, arms, else_arm, .. } => {
                let v = self.expr(f, value)?;
                for arm in arms {
                    for candidate in &arm.values {
                        if same(&v, &self.expr(f, candidate)?) {
                            return self.arm(f, arm, v);
                        }
                    }
                }
                match else_arm {
                    Some((_, b)) => self.block(f, b),
                    None => Ok(Flow::Next),
                }
            }
            StatementKind::Return { value: None, .. } => Ok(Flow::Return(Value::Void)),
            StatementKind::Return { value: Some(value), otherwise } => {
                match self.handled(f, s, value, otherwise.as_ref())? {
                    Ok(v) => Ok(Flow::Return(v)),
                    Err(flow) => Ok(flow),
                }
            }
            StatementKind::Fail(e) => Ok(Flow::Fail(self.expr(f, e)?)),
            StatementKind::Break => Ok(Flow::Break),
            StatementKind::Continue => Ok(Flow::Continue),
            // The interpreter runs one thread (SPEC.md section 1).
            StatementKind::Together(_) => Err(Stop::Unsupported(format!(
                "together, at {}, runs its calls on threads, which the interpreter can't; use the compiled program",
                self.location(s.pos, Some(f.module))
            ))),
        }
    }

    /// The arm a `match` chose, with `as NAME` bound to a copy of the
    /// variant's data (SPEC.md section 8.4).
    fn arm(&mut self, f: &mut Frame<'p>, arm: &'p Arm, v: Value) -> Eval<Flow> {
        let Some((name, pos)) = &arm.binding else { return self.block(f, &arm.block) };
        let variant = arm.values.first().and_then(|value| match &value.kind {
            ExprKind::Path(path) => self.p.annot.path.get(path.id),
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Call { .. }
            | ExprKind::Struct { .. } => None,
        });
        let Some(PathRoot::Variant(e, ordinal)) = variant else { return Err(bug(*pos)) };
        let id = self.p.enums.at(*e)?.data.get(*ordinal as usize).copied().flatten().ok_or_else(|| bug(*pos))?;
        let Value::Choice(_, Some(data)) = v else { return Err(bug(*pos)) };
        self.turn(f, name, Value::Struct(id, data), &arm.block)
    }

    /// Whether `init` makes a struct that holds a slice (SPEC.md section 5.4).
    fn is_view(&self, init: &Expr) -> bool {
        matches!(init.kind, ExprKind::Struct { .. })
            && matches!(self.p.annot.ty.get(init.id), Some(Type::Struct(id)) if self.p.structs.get(*id).is_some_and(|s| s.holder))
    }

    /// Makes a struct that holds a slice: each `edit` field takes its place's elements, as
    /// an `edit` argument does, until the view's block ends.
    #[allow(clippy::type_complexity)]
    fn view(&mut self, f: &mut Frame<'p>, init: &'p Expr) -> Eval<(Value, Vec<(usize, Place<'p>, Shape)>)> {
        let ExprKind::Struct { fields, modes, .. } = &init.kind else { return Err(bug(init.pos)) };
        let Some(Type::Struct(id)) = self.p.annot.ty.get(init.id).cloned() else { return Err(bug(init.pos)) };
        let names = &self.p.structs.at(id)?.fields;
        let mut values = vec![Value::Void; names.len()];
        let mut loans = Vec::new();
        for ((name, _, value), (mode, _)) in fields.iter().zip(modes) {
            let k = names.iter().position(|(n, _)| n == name).ok_or_else(|| bug(value.pos))?;
            let slice = matches!(names.get(k).map(|n| &n.1), Some(Type::Slice(_)));
            let list = matches!(names.get(k).map(|n| &n.1), Some(Type::List(_)));
            if let (ExprKind::Path(path), true, Mode::Edit) = (&value.kind, list, *mode) {
                // an `edit` list field holds the list itself until the view's block ends
                let place = self.place(f, path, path.parts.len())?;
                let v = self.take(f, &place, value.pos)?;
                loans.push((k, place, Shape::Whole));
                *values.get_mut(k).ok_or_else(|| bug(value.pos))? = v;
                continue;
            }
            let path = if let (ExprKind::Path(path), true) = (&value.kind, slice) { Some(path) } else { None };
            let v = match (path, *mode == Mode::Edit) {
                (Some(path), true) => {
                    let (place, lo, hi) = self.slice_or_whole(f, path, value.pos)?;
                    let (view, shape) = into_view(self.take(f, &place, value.pos)?, lo, hi).ok_or_else(|| bug(value.pos))?;
                    loans.push((k, place, shape));
                    view
                }
                (Some(path), false) => {
                    let (place, lo, hi) = self.slice_or_whole(f, path, value.pos)?;
                    self.get(f, &place, value.pos)?.view(lo, hi).ok_or_else(|| bug(value.pos))?
                }
                (None, _) if slice => {
                    let v = self.expr(f, value)?;
                    let len = v.elems().ok_or_else(|| bug(value.pos))?.len();
                    v.view(0, len).ok_or_else(|| bug(value.pos))?
                }
                (None, _) => self.expr(f, value)?,
            };
            *values.get_mut(k).ok_or_else(|| bug(value.pos))? = v;
        }
        Ok((Value::Struct(id, Rc::new(values)), loans))
    }

    /// One turn of a `for` loop, with its variable.
    fn turn(&mut self, f: &mut Frame<'p>, name: &'p str, value: Value, body: &'p Block) -> Eval<Flow> {
        let mark = f.locals.len();
        f.locals.push((name, value));
        let flow = self.block(f, body);
        f.locals.truncate(mark);
        flow
    }

    /// What `for name in values` walks: a place and the range of it, or a
    /// value made once.
    #[allow(clippy::type_complexity)]
    fn source(&mut self, f: &mut Frame<'p>, e: &'p Expr) -> Eval<(Result<Place<'p>, Value>, usize, usize)> {
        if let ExprKind::Path(path) = &e.kind {
            if !matches!(self.p.annot.path.get(path.id), Some(PathRoot::Variant(..))) {
                if matches!(path.parts.last(), Some(PathPart::Slice { .. })) {
                    let (place, lo, hi) = self.slice_range(f, path)?;
                    return Ok((Ok(place), lo, hi - lo));
                }
                let place = self.place(f, path, path.parts.len())?;
                let count = self.length(f, &place, e.pos)?;
                return Ok((Ok(place), 0, count));
            }
        }
        let value = self.expr(f, e)?;
        let count = value.elems().ok_or_else(|| bug(e.pos))?.len();
        Ok((Err(value), 0, count))
    }

    /// The value of a `let`, `mutable`, `set`, `_ =` or `return`, unwrapped
    /// by its handler (SPEC.md section 8.3): the value, or how the handler
    /// left.
    fn handled(
        &mut self,
        f: &mut Frame<'p>,
        s: &'p Statement,
        init: &'p Expr,
        otherwise: Option<&'p ElseClause>,
    ) -> Eval<Result<Value, Flow>> {
        let Some(oc) = otherwise else { return Ok(Ok(self.expr(f, init)?)) };
        match self.p.annot.else_kind.get(s.id) {
            Some(ElseKind::Optional) => match self.expr(f, init)? {
                Value::Optional(Some(v)) => Ok(Ok(Rc::unwrap_or_clone(v))),
                Value::Optional(None) => Ok(Err(self.handler(f, oc, None)?)),
                Value::Int(_)
                | Value::F32(_)
                | Value::F64(_)
                | Value::Bool(_)
                | Value::Choice(..)
                | Value::Array(_)
                | Value::Slice(..)
                | Value::List(..)
                | Value::Struct(..)
                | Value::Handle(_)
                | Value::Void => Err(bug(init.pos)),
            },
            Some(ElseKind::Index) => {
                let ExprKind::Path(path) = &init.kind else { return Err(bug(init.pos)) };
                match self.checked_place(f, path, oc)? {
                    Ok(place) => Ok(Ok(self.get(f, &place, init.pos)?.clone())),
                    Err(flow) => Ok(Err(flow)),
                }
            }
            // A `set` target's handler: the value has none.
            Some(ElseKind::Target) => Err(bug(init.pos)),
            Some(ElseKind::Fallible) | None => match self.call(f, init)? {
                Ok(v) => Ok(Ok(v)),
                Err(error) => Ok(Err(self.handler(f, oc, Some(error))?)),
            },
        }
    }

    /// Runs a handler, with `failure` bound to the error if it names it.
    /// A handler always leaves (SPEC.md section 8.3).
    fn handler(&mut self, f: &mut Frame<'p>, oc: &'p ElseClause, failure: Option<Value>) -> Eval<Flow> {
        let mark = f.locals.len();
        if let (Binding::Name(name, _), Some(error)) = (&oc.binding, failure) {
            f.locals.push((name, error));
        }
        let flow = self.block(f, &oc.block);
        f.locals.truncate(mark);
        match flow? {
            Flow::Next => Err(bug(oc.block.close)),
            flow @ (Flow::Break | Flow::Continue | Flow::Return(_) | Flow::Fail(_)) => Ok(flow),
        }
    }

    // ----- places -----

    /// The place a path names, through its first `upto` parts. Each index
    /// is evaluated and checked in turn, left to right.
    pub fn place(&mut self, f: &mut Frame<'p>, path: &'p Path, upto: usize) -> Eval<Place<'p>> {
        let p = self.p;
        let (root, start) = match p.annot.path.get(path.id) {
            Some(PathRoot::Local) | None => (Root::Local(f.find(&path.root).ok_or_else(|| bug(path.root_pos))?), 0),
            // `module.name` takes one part for the constant's name.
            Some(PathRoot::Const(c)) => {
                let used = p.module(f.module)?.use_names.contains_key(&path.root);
                (Root::Const(*c), usize::from(used))
            }
            Some(PathRoot::Variant(..)) => return Err(bug(path.root_pos)),
        };
        let mut place = Place { root, steps: Vec::new() };
        for part in path.parts.iter().take(upto).skip(start) {
            match part {
                PathPart::Field { name, .. } => place.steps.push(Step::Field(name)),
                PathPart::Index { index, open } => {
                    let i = self.expr(f, index)?.int().ok_or_else(|| bug(index.pos))?;
                    let len = self.length(f, &place, *open)?;
                    match usize::try_from(i) {
                        Ok(i) if i < len => place.steps.push(Step::Index(i)),
                        Ok(_) | Err(_) => return Err(trap("bounds")),
                    }
                }
                PathPart::Slice { open, .. } => return Err(bug(*open)),
            }
        }
        Ok(place)
    }

    /// A path ending in `from lo until hi`: the place before it and the
    /// range, checked: `lo ≤ hi ≤ length` (SPEC.md section 7.3).
    pub fn slice_range(&mut self, f: &mut Frame<'p>, path: &'p Path) -> Eval<(Place<'p>, usize, usize)> {
        let Some(PathPart::Slice { lo, hi, open, .. }) = path.parts.last() else { return Err(bug(path.root_pos)) };
        let place = self.place(f, path, path.parts.len().saturating_sub(1))?;
        let lo = self.expr(f, lo)?.int().ok_or_else(|| bug(lo.pos))?;
        let hi = self.expr(f, hi)?.int().ok_or_else(|| bug(hi.pos))?;
        let len = self.length(f, &place, *open)?;
        match (usize::try_from(lo), usize::try_from(hi)) {
            (Ok(lo), Ok(hi)) if lo <= hi && hi <= len => Ok((place, lo, hi)),
            (Ok(_) | Err(_), Ok(_) | Err(_)) => Err(trap("bounds")),
        }
    }

    /// A path whose last index runs the handler when it is out of range
    /// (SPEC.md section 7.3): the place, or how the handler left. Fields of
    /// the element may follow the index: `closed of walk at place`.
    fn checked_place(&mut self, f: &mut Frame<'p>, path: &'p Path, oc: &'p ElseClause) -> Eval<Result<Place<'p>, Flow>> {
        let k = path.parts.iter().rposition(|part| matches!(part, PathPart::Index { .. }));
        let Some(PathPart::Index { index, open }) = k.and_then(|k| path.parts.get(k)) else {
            return Err(bug(path.root_pos));
        };
        let k = k.unwrap_or(0);
        let mut place = self.place(f, path, k)?;
        let i = self.expr(f, index)?.int().ok_or_else(|| bug(index.pos))?;
        let len = self.length(f, &place, *open)?;
        match usize::try_from(i) {
            Ok(i) if i < len => {
                place.steps.push(Step::Index(i));
                for part in path.parts.iter().skip(k + 1) {
                    if let PathPart::Field { name, .. } = part {
                        place.steps.push(Step::Field(name));
                    }
                }
                Ok(Ok(place))
            }
            Ok(_) | Err(_) => Ok(Err(self.handler(f, oc, None)?)),
        }
    }

    /// The value at a place.
    pub fn get<'a>(&'a self, f: &'a Frame<'p>, place: &Place<'p>, pos: Pos) -> Eval<&'a Value> {
        let mut v = match place.root {
            Root::Local(i) => &f.locals.get(i).ok_or_else(|| bug(pos))?.1,
            Root::Const(c) => self.consts.get(c).ok_or_else(|| bug(pos))?,
        };
        for step in &place.steps {
            v = match step {
                Step::Field(name) => v.field(&self.p.structs, name),
                Step::Index(i) => v.elems().and_then(|e| e.get(*i)),
            }
            .ok_or_else(|| bug(pos))?;
        }
        Ok(v)
    }

    /// The length of the array or slice at a place.
    pub fn length(&self, f: &Frame<'p>, place: &Place<'p>, pos: Pos) -> Eval<usize> {
        Ok(self.get(f, place, pos)?.elems().ok_or_else(|| bug(pos))?.len())
    }

    /// Takes the value out of a place, leaving `Void` until it is given back.
    pub fn take(&self, f: &mut Frame<'p>, place: &Place<'p>, pos: Pos) -> Eval<Value> {
        Ok(mem::replace(place_mut(self.p, f, place, pos)?, Value::Void))
    }

    // ----- expressions -----

    pub fn expr(&mut self, f: &mut Frame<'p>, e: &'p Expr) -> Eval<Value> {
        match &e.kind {
            ExprKind::Int(v) => Ok(Value::Int(i128::from(*v))),
            ExprKind::Float => self.float(e, e, false),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::None => Ok(Value::Optional(None)),
            ExprKind::Some(inner) => Ok(Value::Optional(Some(Rc::new(self.expr(f, inner)?)))),
            ExprKind::Convert { kind, value, .. } => {
                let from = self.ty(value)?;
                let to = self.ty(e)?;
                let v = self.expr(f, value)?;
                let variants = if let Type::Enum(id) = &to { self.p.enums.at(*id)?.variants.len() } else { 0 };
                ops::convert(*kind, &from, &to, &v, variants).map_err(|x| fault(x, e.pos))
            }
            ExprKind::Array(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.expr(f, item)?);
                }
                let array = Value::Array(Rc::new(values));
                self.room_for(1, array.weight(), e.pos)?;
                Ok(array)
            }
            ExprKind::Path(path) => self.path_value(f, path),
            ExprKind::Call { .. } => match self.call(f, e)? {
                Ok(v) => Ok(v),
                // A call that can fail is always handled by its statement.
                Err(_) => Err(bug(e.pos)),
            },
            ExprKind::Struct { name, fields, .. } => {
                // A struct literal, or a variant literal: then its fields are
                // those of the struct that holds the variant's data.
                let (id, variant) = match (self.ty(e)?, self.p.annot.path.get(name.id)) {
                    (Type::Struct(id), _) => (id, None),
                    (Type::Enum(_), Some(PathRoot::Variant(enm, ordinal))) => {
                        let data = self.p.enums.at(*enm)?.data.get(*ordinal as usize).copied().flatten();
                        (data.ok_or_else(|| bug(e.pos))?, Some(*ordinal))
                    }
                    (_, _) => return Err(bug(e.pos)),
                };
                let names = &self.p.structs.at(id)?.fields;
                let mut values = vec![Value::Void; names.len()];
                for (name, _, value) in fields {
                    let v = self.expr(f, value)?;
                    let k = names.iter().position(|(n, _)| n == name).ok_or_else(|| bug(value.pos))?;
                    *values.get_mut(k).ok_or_else(|| bug(value.pos))? = v;
                }
                match variant {
                    None => Ok(Value::Struct(id, Rc::new(values))),
                    Some(ordinal) => Ok(Value::Choice(ordinal, Some(Rc::new(values)))),
                }
            }
            // A string where a `slice of u8` is expected: its bytes
            // (SPEC.md section 6). `print` and `bytes_of` read it themselves.
            ExprKind::Str(text) => {
                let bytes = byte_array(text.as_bytes());
                bytes.view(0, text.len()).ok_or_else(|| bug(e.pos))
            }
        }
    }

    /// A float literal `lit`, of the type the checker gave `typed` (the
    /// literal, or the `negate` around it).
    fn float(&self, typed: &Expr, lit: &Expr, negate: bool) -> Eval<Value> {
        let text = lit.text.replace('_', "");
        let sign = if negate { -1.0 } else { 1.0 };
        if self.ty(typed)? == Type::F32 {
            text.parse::<f32>().map(|x| Value::F32(sign as f32 * x)).map_err(|_| bug(lit.pos))
        } else {
            text.parse::<f64>().map(|x| Value::F64(sign * x)).map_err(|_| bug(lit.pos))
        }
    }

    /// `negate` of a literal, which is a literal itself (SPEC.md section 5.2).
    fn negative_literal(&self, e: &'p Expr, args: &'p [Arg]) -> Eval<Value> {
        let Some(arg) = args.first() else { return Err(bug(e.pos)) };
        match &arg.expr.kind {
            ExprKind::Int(v) => Ok(Value::Int(-i128::from(*v))),
            ExprKind::Float => self.float(e, &arg.expr, true),
            ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_)
            | ExprKind::Call { .. }
            | ExprKind::Struct { .. } => Err(bug(e.pos)),
        }
    }

    /// A path's value: a choice's variant, or what its place holds. A
    /// slice (`place from lo until hi`) is a view of the place.
    pub fn path_value(&mut self, f: &mut Frame<'p>, path: &'p Path) -> Eval<Value> {
        if let Some(PathRoot::Variant(_, ordinal)) = self.p.annot.path.get(path.id) {
            return Ok(Value::Choice(*ordinal, None));
        }
        if matches!(path.parts.last(), Some(PathPart::Slice { .. })) {
            let (place, lo, hi) = self.slice_range(f, path)?;
            return self.get(f, &place, path.root_pos)?.view(lo, hi).ok_or_else(|| bug(path.root_pos));
        }
        let place = self.place(f, path, path.parts.len())?;
        Ok(self.get(f, &place, path.root_pos)?.clone())
    }

    // ----- calls -----

    /// A call: its value, or the error it failed with.
    pub fn call(&mut self, f: &mut Frame<'p>, e: &'p Expr) -> Eval<Result<Value, Value>> {
        let ExprKind::Call { callee, args, .. } = &e.kind else { return Err(bug(e.pos)) };
        match self.p.annot.call.get(e.id) {
            Some(CallTarget::User(id)) => self.user_call(f, *id, args, e.pos),
            Some(CallTarget::NegLiteral) => Ok(Ok(self.negative_literal(e, args)?)),
            Some(CallTarget::Builtin) | None => builtin::call(self, f, e, &callee.root, args),
        }
    }

    fn user_call(&mut self, f: &mut Frame<'p>, id: usize, args: &'p [Arg], pos: Pos) -> Eval<Result<Value, Value>> {
        self.tick()?;
        // Recursion is at most 10000 deep (SPEC.md section 8.8), so only a
        // very long chain of calls gets here.
        if self.base.abs_diff(stack_here()) > MOST_STACK {
            return Err(Stop::Unsupported(format!(
                "the call at {} is nested deeper than the interpreter's stack allows",
                self.location(pos, None)
            )));
        }
        let (info, func) = self.function(id)?;
        let params: Vec<(Mode, &Type)> = info.params.iter().map(|(mode, _, t)| (*mode, t)).collect();
        let pending = self.pending(f, args, &params)?;
        let (values, lent) = self.bind(f, pending, pos)?;
        let mut callee = Frame::new(info.module);
        // A call in a cycle is one deeper than its caller in the same
        // cycle, and 1 from anywhere else (SPEC.md section 8.8).
        if let (Some(cycle), Some(limit)) = (info.cycle, info.recurses) {
            let caller = if f.cycle == Some(cycle) { f.depth } else { 0 };
            if caller >= limit {
                return Err(trap("depth"));
            }
            callee.cycle = Some(cycle);
            callee.depth = caller + 1;
        }
        for ((_, name, _), v) in info.params.iter().zip(values) {
            callee.locals.push((name, v));
        }
        let result = self.body(&mut callee, &func.body)?;
        callee.locals.truncate(info.params.len());
        let values = callee.locals.into_iter().map(|(_, v)| v).collect();
        self.give_back(f, values, lent, pos)?;
        Ok(result)
    }

    /// Evaluates a call's arguments, left to right (SPEC.md section 6).
    pub fn pending(&mut self, f: &mut Frame<'p>, args: &'p [Arg], params: &[(Mode, &Type)]) -> Eval<Vec<Pending<'p>>> {
        let mut out = Vec::with_capacity(args.len());
        for (arg, (mode, ty)) in args.iter().zip(params) {
            let e = &arg.expr;
            let slice = matches!(ty, Type::Slice(_));
            let path = match &e.kind {
                ExprKind::Path(path) if !matches!(self.p.annot.path.get(path.id), Some(PathRoot::Variant(..))) => {
                    Some(path)
                }
                ExprKind::Path(_)
                | ExprKind::Int(_)
                | ExprKind::Float
                | ExprKind::Str(_)
                | ExprKind::Bool(_)
                | ExprKind::None
                | ExprKind::Some(_)
                | ExprKind::Convert { .. }
                | ExprKind::Array(_)
                | ExprKind::Call { .. }
                | ExprKind::Struct { .. } => None,
            };
            let next = match (mode, path) {
                (Mode::Sink, Some(path)) => Pending::Sink(self.place(f, path, path.parts.len())?),
                (Mode::Edit, Some(path)) if slice => {
                    let (place, lo, hi) = self.slice_or_whole(f, path, e.pos)?;
                    Pending::Edit(place, Some((lo, hi)))
                }
                (Mode::Edit, Some(path)) => Pending::Edit(self.place(f, path, path.parts.len())?, None),
                (Mode::View, Some(path)) if slice => {
                    let (place, lo, hi) = self.slice_or_whole(f, path, e.pos)?;
                    Pending::View(place, lo, hi)
                }
                (Mode::View, _) if slice => {
                    // An array made by the expression, passed whole.
                    let v = self.expr(f, e)?;
                    let len = v.elems().ok_or_else(|| bug(e.pos))?.len();
                    Pending::Value(v.view(0, len).ok_or_else(|| bug(e.pos))?)
                }
                (Mode::View, _) => Pending::Value(self.expr(f, e)?),
                // `edit` and `sink` take places only.
                (Mode::Edit | Mode::Sink, None) => return Err(bug(e.pos)),
            };
            out.push(next);
        }
        Ok(out)
    }

    /// A slice argument's place and range: `place from lo until hi`, or a
    /// whole array or slice.
    fn slice_or_whole(&mut self, f: &mut Frame<'p>, path: &'p Path, pos: Pos) -> Eval<(Place<'p>, usize, usize)> {
        if matches!(path.parts.last(), Some(PathPart::Slice { .. })) {
            return self.slice_range(f, path);
        }
        let place = self.place(f, path, path.parts.len())?;
        let len = self.length(f, &place, pos)?;
        Ok((place, 0, len))
    }

    /// Gives the arguments to the callee: reads the slices and takes the
    /// `edit` and `sink` places. The caller can't see them during the call,
    /// so taking them is the same as C's pointers.
    #[allow(clippy::type_complexity)]
    pub fn bind(
        &mut self,
        f: &mut Frame<'p>,
        pending: Vec<Pending<'p>>,
        pos: Pos,
    ) -> Eval<(Vec<Value>, Vec<Option<Lent<'p>>>)> {
        let mut values = Vec::with_capacity(pending.len());
        let mut lent = Vec::with_capacity(pending.len());
        // Slices are read before any place is taken: a struct's view field
        // may go beside `edit` of the struct (SPEC.md section 5.4), and a
        // field beside `edit` of another field (section 7.2). Places that
        // don't overlap are taken and given back in any order with the
        // same result: no two of them hold a part of one value.
        let mut read = Vec::with_capacity(pending.len());
        for arg in &pending {
            read.push(match arg {
                Pending::View(place, lo, hi) => Some(self.get(f, place, pos)?.view(*lo, *hi).ok_or_else(|| bug(pos))?),
                Pending::Value(_) | Pending::Edit(..) | Pending::Sink(_) => None,
            });
        }
        for (arg, seen) in pending.into_iter().zip(read) {
            match arg {
                Pending::Value(v) => {
                    values.push(v);
                    lent.push(None);
                }
                Pending::View(..) => {
                    values.push(seen.ok_or_else(|| bug(pos))?);
                    lent.push(None);
                }
                Pending::Edit(place, None) => {
                    values.push(self.take(f, &place, pos)?);
                    lent.push(Some(Lent { place, shape: None }));
                }
                Pending::Edit(place, Some((lo, hi))) => {
                    let (view, shape) = into_view(self.take(f, &place, pos)?, lo, hi).ok_or_else(|| bug(pos))?;
                    values.push(view);
                    lent.push(Some(Lent { place, shape: Some(shape) }));
                }
                Pending::Sink(place) => {
                    values.push(self.take(f, &place, pos)?);
                    lent.push(None);
                }
            }
        }
        Ok((values, lent))
    }

    /// Puts each `edit` argument back where it came from.
    pub fn give_back(&mut self, f: &mut Frame<'p>, values: Vec<Value>, lent: Vec<Option<Lent<'p>>>, pos: Pos) -> Eval<()> {
        for (v, lent) in values.into_iter().zip(lent) {
            let Some(Lent { place, shape }) = lent else { continue };
            let back = match shape {
                None => v,
                Some(shape) => from_view(v, shape).ok_or_else(|| bug(pos))?,
            };
            *place_mut(self.p, f, &place, pos)? = back;
        }
        Ok(())
    }
}

/// The value at a place, to change. Constants are never changed.
pub fn place_mut<'f, 'p>(p: &Program, f: &'f mut Frame<'p>, place: &Place<'p>, pos: Pos) -> Eval<&'f mut Value> {
    let Root::Local(i) = place.root else { return Err(bug(pos)) };
    let mut v = &mut f.locals.get_mut(i).ok_or_else(|| bug(pos))?.1;
    for step in &place.steps {
        v = match step {
            Step::Field(name) => v.field_mut(&p.structs, name),
            Step::Index(i) => v.elems_mut().and_then(|e| e.get_mut(*i)),
        }
        .ok_or_else(|| bug(pos))?;
    }
    Ok(v)
}

/// An array or slice lent as the slice `lo` up to `hi` of it, sharing its
/// elements; and what it was, to give it back.
fn into_view(v: Value, lo: usize, hi: usize) -> Option<(Value, Shape)> {
    match v {
        Value::Array(all) => Some((Value::Slice(all, lo, hi), Shape::Array)),
        Value::Slice(all, start, end) => {
            Some((Value::Slice(all, start.checked_add(lo)?, start.checked_add(hi)?), Shape::Slice(start, end)))
        }
        Value::List(all, room, memory) => Some((Value::Slice(all, lo, hi), Shape::List(room, memory))),
        Value::Int(_)
        | Value::F32(_)
        | Value::F64(_)
        | Value::Bool(_)
        | Value::Choice(..)
        | Value::Struct(..)
        | Value::Optional(_)
        | Value::Handle(_)
        | Value::Void => None,
    }
}

/// The array or slice a view was made from, with the view's elements.
fn from_view(v: Value, shape: Shape) -> Option<Value> {
    if let Shape::Whole = shape {
        return Some(v);
    }
    let Value::Slice(all, _, _) = v else { return None };
    match shape {
        Shape::Array => Some(Value::Array(all)),
        Shape::Slice(start, end) => Some(Value::Slice(all, start, end)),
        Shape::List(room, memory) => Some(Value::List(all, room, memory)),
        Shape::Whole => None,
    }
}

/// Whether a `match` value equals an arm's value: for a choice, whether
/// they are the same variant.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Choice(x, _), Value::Choice(y, _)) => x == y,
        _ => false,
    }
}
