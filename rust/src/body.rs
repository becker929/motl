//! Constants (SPEC.md section 8.5) and function and test bodies (sections
//! 5 to 8, checked as in section 11.1 step 7). Within a statement every
//! error is collected and the one at the smallest position is reported.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::*;
use crate::builtins::{builtin, signature, Builtin, Fixed, Group, Shared, SharedResult, Special, BUILTIN_NAMES};
use crate::check::*;
use crate::error::{At, CompileError, Lookup, Pos, Result};
use crate::types::{builtin_type, HandleK, IntK, Type};

const U64: Type = Type::Int(IntK::U64);

/// The largest limit `recurses` may give (SPEC.md section 8.8).
pub const MOST_DEPTH: u64 = 10_000;

/// An expected type for a place that takes no number: a literal there stays
/// "a whole number" or "a float" (MESSAGES.md section 3).
const NOT_A_NUMBER: Option<&Type> = Some(&Type::Void);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    Param(Mode),
    Let,
    Var,
    For,
    /// The `failure` of an `otherwise`.
    Binding,
    /// The data of the variant a `when ... as NAME` arm matched.
    Arm,
}

pub struct Local {
    pub name: String,
    pub pos: Pos,
    pub kind: LocalKind,
    pub ty: Type,
    pub ty_text: String,
    pub read: bool,
    pub changed: bool,
}

/// A parameter, `let` or `var` declared anywhere in the function, for the
/// `unknown_name` situations.
struct Declared {
    name: String,
    pos: Pos,
    /// The `}` of the block it is declared in; `None` for parameters.
    block_close: Option<Pos>,
}

/// A fact that proves an index in range (SPEC.md section 7.3): `index` is
/// less than the length of `values`, a path as written, or than `upto`.
#[derive(Clone)]
struct Proof {
    index: String,
    values: Option<String>,
    upto: Option<u64>,
}

/// How an expression is used.
#[derive(Clone, Copy, Default)]
struct Ex {
    /// The whole value of a statement (not inside another expression).
    top: bool,
    /// A failing call here is handled by the statement's `else`.
    handled: bool,
    /// A call statement: the call must be void.
    stmt: bool,
    /// After `_ =`.
    discard: bool,
    /// A slice may be made here (a direct argument).
    slice_ok: bool,
    /// A handle variable may be named here.
    handle_ok: bool,
    /// A `when` value: a variant with data may be named without `make`.
    arm: bool,
    /// The value of a `set` whose handler is its target's index's: a
    /// failing call here is `unhandled_error.set_index`.
    set_index: bool,
    /// The value of a `let` or `mutable`: a struct that holds a slice may be made here
    /// (SPEC.md section 5.4).
    view_ok: bool,
}

/// What a value check is for, to pick the `type_mismatch` entry.
#[derive(Clone, Copy)]
enum Want<'a> {
    Decl(&'a str),
    Assign(&'a str),
    Arg { callee: &'a str, index: usize, signature: &'a str, text: &'a str },
    Return,
    Cond(&'static str),
    Fail,
    /// A struct field, array element or the value in `some`.
    Other,
}

enum Lit {
    Int(i128),
    /// A float literal: its digits with a sign.
    Float(String),
}

pub struct Fx<'a> {
    p: &'a Program,
    pub an: &'a mut Annot,
    m: usize,
    /// Module `m`.
    module: &'a ModInfo,
    fname: String,
    is_test: bool,
    /// A constant's value is checked: `bytes_of(file: ...)` may be here
    /// (SPEC.md section 12.5).
    in_constant: bool,
    /// The function is declared `realtime` (SPEC.md section 8.6).
    realtime: bool,
    result: Type,
    fails: Option<usize>,
    pub locals: Vec<Local>,
    scopes: Vec<Vec<usize>>,
    declared: Vec<Declared>,
    declaring: Option<String>,
    /// The initializer of a `mutable` declared `slice of T` is being
    /// checked: `region_take` may give its slice here.
    taking: bool,
    /// Whether the `mutable` being declared is a list made by
    /// `list_create` (SPEC.md section 9.11).
    listing: bool,
    loops: usize,
    /// What makes an index proven here (SPEC.md section 7.3), innermost last.
    proofs: Vec<Proof>,
    /// The `let` locals whose value is a bound (SPEC.md section 7.3), by
    /// index: what that value proves, for an index named "".
    bounds: HashMap<usize, Vec<Proof>>,
    /// Each `let` that names a slice, and the local its value views: that
    /// local can't change while the slice is visible (SPEC.md section 7.3).
    views: Vec<(usize, usize)>,
    /// Each view, and a local lent to it by an `edit` field: that local
    /// can't be named while the view is visible (SPEC.md section 5.4).
    lends: Vec<(usize, usize)>,
    /// Each `let` declared `bool` whose value says something: what it says
    /// when true, and when false (SPEC.md section 7.3).
    held: HashMap<usize, (Vec<Proof>, Vec<Proof>)>,
    /// Set when the last index of a handled value was not proven.
    index_handled: bool,
    errs: Errors,
    pub calls: Vec<(usize, Pos)>,
    /// Calls that fail, with their error enum.
    failing: Table<ExprId, usize>,
    item_names: HashMap<String, (&'static str, Pos)>,
    /// Void calls used as values.
    void_calls: std::collections::HashSet<ExprId>,
    /// The number the function's `recurses` gives, once checked.
    depth: Option<u64>,
}

/// A plain place, not a slice of one: it may be passed whole as a slice.
fn whole_array(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Path(p) if !matches!(p.parts.last(), Some(PathPart::Slice { .. })))
}

/// Whether the places of two arguments with the same root overlap (SPEC.md
/// section 7.2): step by step, while both have steps, each pair is the
/// same field's name, or an index or a slice on both sides, which are
/// never told apart. Places that part at two fields reach different
/// memory. An argument that isn't a path overlaps everything.
fn overlap(one: &Arg, other: &Arg) -> bool {
    let (ExprKind::Path(a), ExprKind::Path(b)) = (&one.expr.kind, &other.expr.kind) else { return true };
    a.parts.iter().zip(&b.parts).all(|pair| match pair {
        (PathPart::Field { name: x, .. }, PathPart::Field { name: y, .. }) => x == y,
        (PathPart::Index { .. } | PathPart::Slice { .. }, PathPart::Index { .. } | PathPart::Slice { .. }) => true,
        (PathPart::Field { .. }, PathPart::Index { .. } | PathPart::Slice { .. })
        | (PathPart::Index { .. } | PathPart::Slice { .. }, PathPart::Field { .. }) => true,
    })
}

/// The first name of a named slice's value: the variable it views.
fn view_root(init: &Expr) -> Option<&str> {
    match &init.kind {
        ExprKind::Path(p) => Some(p.root.as_str()),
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
    }
}

/// `slice of u8`, where a string stands for its bytes (SPEC.md section 6).
fn is_byte_slice(t: &Type) -> bool {
    matches!(t, Type::Slice(inner) if **inner == Type::Int(IntK::U8))
}

/// Whether `t` is an array of the element type of the slice type `to`.
fn array_of(t: &Type, to: &Type) -> bool {
    matches!((t, to), (Type::Array(_, a), Type::Slice(b)) if a == b)
}

fn collect_declared(params: &[Param], body: &Block) -> Vec<Declared> {
    struct Names(Vec<Declared>);
    impl crate::walk::read::Visit for Names {
        fn statement(&mut self, s: &Statement, close: Pos) {
            if let StatementKind::Declare { name, name_pos, .. } = &s.kind {
                self.0.push(Declared { name: name.clone(), pos: *name_pos, block_close: Some(close) });
            }
        }
    }
    let mut names =
        Names(params.iter().map(|p| Declared { name: p.name.clone(), pos: p.pos, block_close: None }).collect());
    crate::walk::read::block(&mut names, body);
    names.0.sort_by_key(|d| d.pos);
    names.0
}

/// The alias table of MESSAGES.md section 7, for calls.
fn alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "println" | "printf" | "puts" | "echo" | "write" | "console_log" => "print",
        "print_int" | "print_num" | "print_number" | "print_integer" => "print_i64",
        "print_uint" | "print_unsigned" => "print_u64",
        "len" | "size" | "count" => "length",
        "assert" | "check" => "expect",
        "assert_eq" | "assert_equal" | "check_eq" | "expect_eq" => "expect_equal",
        "plus" => "add",
        "minus" | "sub" => "subtract",
        "times" | "mul" => "multiply",
        "div" | "div_trunc" => "divide_truncate",
        "div_floor" => "divide_floor",
        "rem" => "remainder",
        "mod" => "modulo",
        "equals" | "eq" | "is_equal" => "equal",
        "ne" => "not_equal",
        "lt" | "less_than" => "less",
        "le" => "less_or_equal",
        "gt" | "greater_than" => "greater",
        "ge" => "greater_or_equal",
        "neg" => "negate",
        "shl" => "shift_left",
        "shr" => "shift_right",
        "fma" => "fused_multiply_add",
        "sqrt" => "square_root",
        "sin" => "sine",
        "cos" => "cosine",
        "tan" => "tangent",
        "tanh" => "hyperbolic_tangent",
        "exp" => "exponential",
        "log" | "ln" => "logarithm",
        "log10" => "logarithm_10",
        "pow" => "power",
        "ceil" => "ceiling",
        "abs" => "absolute",
        "min" => "minimum",
        "max" => "maximum",
        "print_float" | "print_double" => "print_f64",
        "swap_elems" => "swap_elements",
        "quit" => "exit",
        _ => return None,
    })
}

fn count(k: usize) -> String {
    match k {
        0 => "no arguments".to_string(),
        1 => "1 argument".to_string(),
        k => format!("{k} arguments"),
    }
}

fn range_text(t: &Type) -> String {
    match t {
        Type::Int(k) | Type::Number(_, k) => format!("{} to {}", k.min_value(), k.max_value()),
        Type::F32 => "finite values up to about 3.4e38".to_string(),
        Type::F64
        | Type::Bool
        | Type::Array(..)
        | Type::Slice(_)
        | Type::Optional(_)
        | Type::Struct(_)
        | Type::Enum(_)
        | Type::Handle(_)
        | Type::Queue(_)
        | Type::Table(_)
        | Type::List(_)
        | Type::Void
        | Type::Str
        | Type::IntLit
        | Type::FloatLit
        | Type::NoneLit
        | Type::FillLit
        | Type::Unknown => "finite values up to about 1.8e308".to_string(),
    }
}

/// `neg(literal)` or a literal.
fn literal_of(e: &Expr) -> Option<Lit> {
    match &e.kind {
        ExprKind::Int(v) => Some(Lit::Int(i128::from(*v))),
        ExprKind::Float => Some(Lit::Float(e.text.clone())),
        ExprKind::Call { callee, args, .. } if callee.root == "negate" && callee.parts.is_empty() => {
            let [arg] = args.as_slice() else { return None };
            if arg.mode != Mode::View {
                return None;
            }
            match &arg.expr.kind {
                ExprKind::Int(v) => Some(Lit::Int(-i128::from(*v))),
                ExprKind::Float => Some(Lit::Float(format!("-{}", arg.expr.text))),
                ExprKind::Str(_)
                | ExprKind::Bool(_)
                | ExprKind::None
                | ExprKind::Some(_)
                | ExprKind::Convert { .. }
                | ExprKind::Array(_)
                | ExprKind::Path(_)
                | ExprKind::Call { .. }
                | ExprKind::Struct { .. } => None,
            }
        }
        ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::None
        | ExprKind::Some(_)
        | ExprKind::Convert { .. }
        | ExprKind::Array(_)
        | ExprKind::Path(_)
        | ExprKind::Call { .. }
        | ExprKind::Struct { .. } => None,
    }
}

/// A literal, or an operation whose result is its arguments' shared type
/// and whose arguments are all untyped: it takes the type expected where
/// it appears (SPEC.md section 5.2).
fn untyped(e: &Expr) -> bool {
    if is_literal(e) {
        return true;
    }
    let ExprKind::Call { callee, args, .. } = &e.kind else { return false };
    if !callee.parts.is_empty() || args.is_empty() || args.iter().any(|a| a.mode != Mode::View) {
        return false;
    }
    match builtin(&callee.root) {
        Some(Builtin::Shared(op)) => {
            op.result == SharedResult::Same && op.arity == args.len() && args.iter().all(|a| untyped(&a.expr))
        }
        _ => false,
    }
}

/// Whether an untyped value has a `negate` in it, at any depth: a `for`
/// over such a bound counts in `i64` (SPEC.md section 5.2).
fn has_negate(e: &Expr) -> bool {
    let ExprKind::Call { callee, args, .. } = &e.kind else { return false };
    (callee.root == "negate" && callee.parts.is_empty()) || args.iter().any(|a| has_negate(&a.expr))
}

/// `none`, `fill(...)` and array literals take their type from the context.
fn needs_context(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::None | ExprKind::Array(_) => true,
        ExprKind::Call { callee, .. } => callee.root == "fill" && callee.parts.is_empty(),
        ExprKind::Int(_)
        | ExprKind::Float
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::Some(_)
        | ExprKind::Convert { .. }
        | ExprKind::Path(_)
        | ExprKind::Struct { .. } => false,
    }
}

/// The default type of an untyped expression: its first literal's.
fn default_of(e: &Expr) -> Option<Type> {
    match literal_of(e) {
        Some(Lit::Int(_)) => Some(Type::Int(IntK::I64)),
        Some(Lit::Float(_)) => Some(Type::F64),
        None => match &e.kind {
            ExprKind::Call { args, .. } if untyped(e) => args.first().and_then(|a| default_of(&a.expr)),
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_)
            | ExprKind::Call { .. }
            | ExprKind::Struct { .. } => None,
        },
    }
}

pub fn is_literal(e: &Expr) -> bool {
    literal_of(e).is_some()
}

/// The value of a literal expression, for match arms and C.
pub fn int_literal_value(e: &Expr) -> Option<i128> {
    match literal_of(e) {
        Some(Lit::Int(v)) => Some(v),
        _ => None,
    }
}

impl<'a> Fx<'a> {
    fn new(p: &'a Program, an: &'a mut Annot, m: usize) -> Result<Self> {
        let module = p.module(m)?;
        // names are made of the words of the module's own package
        crate::words::select(module.package);
        let mut item_names = HashMap::new();
        for item in &module.ast.items {
            if let Some((name, pos)) = item.name() {
                item_names.entry(name.to_string()).or_insert((item.kind(), pos));
            }
        }
        Ok(Fx {
            p,
            an,
            m,
            module,
            fname: String::new(),
            is_test: false,
            in_constant: false,
            realtime: false,
            result: Type::Void,
            fails: None,
            locals: Vec::new(),
            scopes: vec![Vec::new()],
            declared: Vec::new(),
            declaring: None,
            taking: false,
            listing: false,
            loops: 0,
            proofs: Vec::new(),
            bounds: HashMap::new(),
            views: Vec::new(),
            lends: Vec::new(),
            held: HashMap::new(),
            index_handled: false,
            errs: Errors::default(),
            calls: Vec::new(),
            failing: Table::default(),
            item_names,
            void_calls: Default::default(),
            depth: None,
        })
    }

    /// A compiler bug, reported with this statement's errors.
    #[track_caller]
    fn bug(&mut self, pos: Pos) {
        self.errs.push(CompileError::bug(pos));
    }

    /// Entry `index` of one of the program's tables; a missing one is a
    /// compiler bug.
    #[track_caller]
    fn entry<T>(&mut self, table: &'a [T], index: usize, pos: Pos) -> Option<&'a T> {
        let found = table.get(index);
        if found.is_none() {
            self.bug(pos);
        }
        found
    }

    /// The local at `i`, an index `visible` gave; a missing one is a
    /// compiler bug.
    #[track_caller]
    fn local_mut(&mut self, i: usize, pos: Pos) -> Option<&mut Local> {
        if self.locals.get(i).is_none() {
            self.bug(pos);
        }
        self.locals.get_mut(i)
    }

    fn report(&mut self, key: &str, pos: Pos, vars: &[(&str, &str)]) {
        let mut all: Vec<(&str, &str)> = vars.to_vec();
        all.push(("fn", &self.fname));
        if self.is_test {
            all.push(("in_test", "1"));
        }
        let e = CompileError::new(key, pos, &all);
        self.errs.push(e);
    }

    fn flush(&mut self) -> Result<()> {
        self.errs.flush()
    }

    fn show(&self, t: &Type) -> String {
        self.p.show(t, self.m)
    }

    fn bare(&self, t: &Type) -> String {
        self.p.show_bare(t, self.m)
    }

    /// The innermost local named `name`. Only a nested handler's `failure`
    /// hides another: other names may not be declared twice.
    fn visible(&self, name: &str) -> Option<usize> {
        self.scopes.iter().rev().flat_map(|s| s.iter().rev()).copied().find(|&i| self.locals.get(i).is_some_and(|l| l.name == name))
    }

    fn is_function(&self, name: &str) -> bool {
        crate::builtins::is_builtin(name) || matches!(self.module.items.get(name), Some(ItemRef::Func(_)))
    }

    fn type_of(&mut self, te: &TypeExpr, place: TypePlace, owner: &str) -> Type {
        self.p.resolve_type(te, self.m, place, owner, &mut self.errs)
    }

    // ----- declarations of locals -----

    /// The name rules for a new local: reserved names and shadowing.
    fn name_check(&mut self, name: &str, pos: Pos, kind: &str) {
        if let Some(e) = crate::words::check(name, pos) {
            self.errs.push(e);
        }
        if let Some(e) = reserved(name, pos, kind) {
            self.errs.push(e);
        } else if let Some((item_kind, item_pos)) = self.item_names.get(name).copied() {
            let line = item_pos.line.to_string();
            self.report("shadowing.function", pos, &[("name", name), ("kind", item_kind), ("line", &line)]);
        } else if self.module.use_names.contains_key(name) {
            self.report("shadowing.module", pos, &[("name", name)]);
        } else if let Some(earlier) = self.visible(name).and_then(|i| self.locals.get(i)) {
            // Only a name still in reach is taken: sibling blocks may reuse
            // one (SPEC.md section 7.1).
            let line = earlier.pos.line.to_string();
            self.report("shadowing.local", pos, &[("name", name), ("line", &line)]);
        }
    }

    fn add_local(&mut self, name: &str, pos: Pos, kind: LocalKind, ty: Type, ty_text: String) -> usize {
        self.locals.push(Local { name: name.to_string(), pos, kind, ty, ty_text, read: false, changed: false });
        self.locals.len() - 1
    }

    fn bring_into_scope(&mut self, index: usize) {
        match self.scopes.last_mut() {
            Some(scope) => scope.push(index),
            None => self.bug(Pos::START),
        }
    }

    /// What was passed into a struct that holds slices (SPEC.md section
    /// 5.4): the root of an `edit` field's value is lent to it, and the
    /// root of any other is fixed. A lent root is named by no other field.
    fn view_roots(&mut self, local: usize, init: &Expr) {
        let ExprKind::Struct { fields, modes, .. } = &init.kind else { return };
        let mut seen: Vec<(usize, bool)> = Vec::new();
        for ((_, _, value), (mode, _)) in fields.iter().zip(modes) {
            let Some(root) = view_root(value).and_then(|r| self.visible(r)) else { continue };
            let slice = self.an.ty.get(value.id).is_some_and(|t| matches!(t, Type::Slice(_) | Type::Array(..) | Type::List(_)));
            let edit = *mode == Mode::Edit;
            if !slice && !edit {
                continue;
            }
            if seen.iter().any(|&(r, lent)| r == root && (lent || edit)) {
                let name = self.locals.get(root).map(|l| l.name.clone()).unwrap_or_default();
                self.report("exclusive_access.holder", value.pos, &[("root", &name)]);
            }
            seen.push((root, edit));
            if edit {
                self.lends.push((local, root));
            } else {
                self.views.push((local, root));
            }
        }
    }

    /// A change through `path`, whose root has type `t`: a holder's slice
    /// field is never set, and only an `edit` one's elements change
    /// (SPEC.md section 5.4). `set` is false for an `edit` argument.
    fn view_change(&mut self, t: &Type, path: &Path, set: bool) {
        let Type::Struct(id) = t else { return };
        let Some(s) = self.p.structs.get(*id).filter(|s| s.holder) else { return };
        let Some(PathPart::Field { name, pos }) = path.parts.first() else { return };
        let Some(k) = s.fields.iter().position(|f| &f.0 == name) else { return };
        let list = matches!(s.fields.get(k).map(|f| &f.1), Some(Type::List(_)));
        if !list && !matches!(s.fields.get(k).map(|f| &f.1), Some(Type::Slice(_))) {
            return;
        }
        let edit = s.edit.get(k).copied().unwrap_or(false);
        let whole = path.parts.len() == 1;
        if list {
            // a list field is never set whole, and changes only when `edit`
            // (SPEC.md sections 5.4 and 9.11)
            if set && whole {
                let shown = format!("{}.{name}", path.root);
                self.report("not_assignable.list", *pos, &[("name", &shown)]);
            } else if !edit {
                let shown = self.bare(t);
                self.report("not_assignable.list_field", *pos, &[("field", name), ("struct", &shown)]);
            }
            return;
        }
        let key = if set && whole {
            "not_assignable.slice_field"
        } else if !edit {
            "not_assignable.holder_field"
        } else {
            return;
        };
        let shown = self.bare(t);
        self.report(key, *pos, &[("field", name), ("struct", &shown), ("name", &path.root)]);
    }

    /// `exclusive_access.lent` when local `root` is named while a struct that holds it
    /// it is lent to is visible (SPEC.md section 5.4).
    fn lent(&mut self, root: usize, pos: Pos) {
        let in_scope = |i: usize| self.scopes.iter().any(|s| s.contains(&i));
        let Some(&(view, _)) = self.lends.iter().find(|&&(v, r)| r == root && in_scope(v)) else { return };
        let (Some(r), Some(v)) = (self.locals.get(root), self.locals.get(view)) else { return };
        let (name, view_name, line) = (r.name.clone(), v.name.clone(), v.pos.line.to_string());
        self.report("exclusive_access.lent", pos, &[("name", &name), ("holder", &view_name), ("line", &line)]);
    }

    /// `not_assignable.named_slice` when a named slice of local `root` is
    /// visible: the local can't change then (SPEC.md section 7.3).
    fn named_slice_root(&mut self, root: usize, pos: Pos) {
        let in_scope = |i: usize| self.scopes.iter().any(|s| s.contains(&i));
        let Some(&(view, _)) = self.views.iter().find(|&&(v, r)| r == root && in_scope(v)) else { return };
        let (Some(r), Some(v)) = (self.locals.get(root), self.locals.get(view)) else { return };
        let (name, view_name, line) = (r.name.clone(), v.name.clone(), v.pos.line.to_string());
        let key = if self.holds_slice(&v.ty) { "not_assignable.holder_root" } else { "not_assignable.named_slice" };
        let slot = if key == "not_assignable.named_slice" { "slice" } else { "holder" };
        self.report(key, pos, &[("name", &name), (slot, &view_name), ("line", &line)]);
    }

    // ----- unknown names -----

    fn unknown_value(&mut self, name: &str, pos: Pos, assign: bool) {
        let n = ("name", name);
        if !assign && self.is_function(name) {
            return self.report("unknown_name.function_as_value", pos, &[n]);
        }
        if !assign && self.declaring.as_deref() == Some(name) {
            return self.report("unknown_name.own_declaration", pos, &[n]);
        }
        if let Some(d) = self.declared.iter().find(|d| d.name == name) {
            let line = d.pos.line.to_string();
            if d.pos > pos {
                return self.report("unknown_name.before_declaration", pos, &[n, ("line", &line)]);
            }
            if d.block_close.is_some_and(|close| close < pos) {
                return self.report("unknown_name.out_of_scope", pos, &[n, ("line", &line)]);
            }
        }
        let visible: Vec<String> =
            self.scopes.iter().flatten().filter_map(|&i| self.locals.get(i)).map(|l| l.name.clone()).collect();
        if let Some(s) = closest(name, visible.iter().map(String::as_str)) {
            let s = s.to_string();
            return self.report("unknown_name.suggest", pos, &[n, ("s", &s)]);
        }
        let key = if assign { "unknown_name.assign_target" } else { "unknown_name.value" };
        self.report(key, pos, &[n]);
    }

    fn unknown_call(&mut self, name: &str, pos: Pos) {
        let n = ("name", name);
        if self.declared.iter().any(|d| d.name == name) || self.visible(name).is_some() {
            return self.report("unknown_name.call_variable", pos, &[n]);
        }
        let mut functions: Vec<&str> = BUILTIN_NAMES.to_vec();
        for (item, r) in &self.module.items {
            if matches!(r, ItemRef::Func(_)) {
                functions.push(item);
            }
        }
        if let Some(s) = alias(name).or_else(|| closest(name, functions.into_iter())) {
            let s = s.to_string();
            return self.report("unknown_name.call_suggest", pos, &[n, ("s", &s)]);
        }
        self.report("unknown_name.call", pos, &[n]);
    }

    /// An item of a used module, by name: reports a missing or non-`pub`
    /// one.
    fn module_item(&mut self, use_name: &str, target: usize, name: &str, pos: Pos) -> Option<ItemRef> {
        let p = self.p;
        let module = self.entry(&p.modules, target, pos)?;
        let Some(&item) = module.items.get(name) else {
            let public: Vec<String> = module
                .items
                .iter()
                .filter(|(_, r)| self.item_public(**r))
                .map(|(n, _)| n.clone())
                .collect();
            let vars = [("module", use_name), ("name", name)];
            match closest(name, public.iter().map(String::as_str)) {
                Some(s) => {
                    let s = s.to_string();
                    self.report("unknown_name.in_module_suggest", pos, &[vars[0], vars[1], ("s", &s)]);
                }
                None => self.report("unknown_name.in_module", pos, &vars),
            }
            return None;
        };
        if !self.item_public(item) {
            self.report("not_public", pos, &[("module", use_name), ("name", name)]);
            return None;
        }
        Some(item)
    }

    fn item_public(&self, r: ItemRef) -> bool {
        let p = self.p;
        match r {
            ItemRef::Func(f) => p.funcs.get(f).is_some_and(|i| i.public),
            ItemRef::Struct(s) => p.structs.get(s).is_some_and(|i| i.public),
            ItemRef::Enum(e) => p.enums.get(e).is_some_and(|i| i.public),
            ItemRef::Const(c) => p.consts.get(c).is_some_and(|i| i.public),
            ItemRef::Number(n) => p.numbers.get(n).is_some_and(|i| i.public),
        }
    }

    // ----- literals -----

    fn int_lit(&mut self, value: i128, e: &Expr, expected: Option<&Type>) -> Type {
        // a number type takes a literal as its base does (SPEC.md section 5.3)
        let (k, t) = match expected {
            Some(Type::Int(k)) => (*k, Type::Int(*k)),
            Some(t @ Type::Number(_, k)) => (*k, t.clone()),
            Some(t @ (Type::F32 | Type::F64)) => {
                let shown = self.show(t);
                let bare = self.bare(t);
                // `negate(2)` is how a negative literal is written: `negate(2.0)`
                let float = match e.text.strip_suffix(')') {
                    Some(inner) => format!("{inner}.0)"),
                    None => format!("{}.0", e.text),
                };
                self.report(
                    "type_mismatch.int_for_float",
                    e.pos,
                    &[("text", &e.text), ("expected", &shown), ("expected_bare", &bare), ("float", &float)],
                );
                return Type::Unknown;
            }
            Some(Type::Unknown) => return Type::Unknown,
            Some(_) => return Type::IntLit,
            None => (IntK::I64, Type::Int(IntK::I64)),
        };
        if value < k.min_value() || value > k.max_value() {
            let shown = self.show(&t);
            let range = range_text(&t);
            self.report("literal_range", e.pos, &[("text", &e.text), ("type", &shown), ("range", &range)]);
        }
        t
    }

    fn float_lit(&mut self, digits: &str, e: &Expr, expected: Option<&Type>) -> Type {
        let digits = &digits.replace('_', "");
        let t = match expected {
            Some(t @ (Type::F32 | Type::F64)) => t.clone(),
            Some(t @ (Type::Int(_) | Type::Number(..))) => {
                let shown = self.show(t);
                let bare = self.bare(t);
                self.report(
                    "type_mismatch.float_for_int",
                    e.pos,
                    &[("text", &e.text), ("expected", &shown), ("expected_bare", &bare)],
                );
                return Type::Unknown;
            }
            Some(Type::Unknown) => return Type::Unknown,
            Some(_) => return Type::FloatLit,
            None => Type::F64,
        };
        let infinite = match t {
            Type::F32 => digits.parse::<f32>().map_or(true, f32::is_infinite),
            Type::Int(_) | Type::Number(..)
            | Type::F64
            | Type::Bool
            | Type::Array(..)
            | Type::Slice(_)
            | Type::Optional(_)
            | Type::Struct(_)
            | Type::Enum(_)
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::List(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => digits.parse::<f64>().map_or(true, f64::is_infinite),
        };
        if infinite {
            let shown = self.show(&t);
            let range = range_text(&t);
            self.report("literal_range", e.pos, &[("text", &e.text), ("type", &shown), ("range", &range)]);
        }
        t
    }

    // ----- values -----

    fn expr(&mut self, e: &Expr, expected: Option<&Type>, ex: Ex) -> Type {
        let t = self.expr_inner(e, expected, ex);
        self.an.ty.insert(e.id, t.clone());
        t
    }

    fn expr_inner(&mut self, e: &Expr, expected: Option<&Type>, ex: Ex) -> Type {
        let nested = Ex::default();
        match &e.kind {
            // A character literal is a u8 wherever it is (SPEC.md section 3).
            ExprKind::Int(_) if e.text.starts_with('\'') => Type::Int(IntK::U8),
            ExprKind::Int(v) => self.int_lit(i128::from(*v), e, expected),
            ExprKind::Float => self.float_lit(&e.text, e, expected),
            // A string stands for its bytes where a `slice of u8` is
            // expected (SPEC.md section 6).
            ExprKind::Str(_) if expected.is_some_and(is_byte_slice) => Type::Slice(Rc::new(Type::Int(IntK::U8))),
            ExprKind::Str(_) => {
                self.report("type_mismatch.string", e.pos, &[]);
                Type::Unknown
            }
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::None => match expected {
                Some(t @ Type::Optional(_)) => t.clone(),
                Some(Type::Unknown) => Type::Unknown,
                Some(_) => Type::NoneLit,
                None => {
                    self.report("no_type_context", e.pos, &[("what", "`none`")]);
                    Type::Unknown
                }
            },
            ExprKind::Some(inner) => match expected {
                Some(Type::Optional(t)) => {
                    let t = (**t).clone();
                    self.value(inner, &t, Want::Other, nested);
                    Type::Optional(Rc::new(t))
                }
                _ => {
                    let t = self.expr(inner, None, nested);
                    match t {
                        Type::Unknown => Type::Unknown,
                        Type::Optional(_) | Type::Slice(_) | Type::Void | Type::Str | Type::Handle(_) | Type::Queue(_) | Type::Table(_) | Type::List(_) => {
                            let shown = self.show(&t);
                            self.report("type_mismatch.argument", inner.pos, &[
                                ("i", "1"), ("name", "some"), ("expected", "a value"), ("actual", &shown),
                                ("signature", "`some(value)`"),
                            ]);
                            Type::Unknown
                        }
                        t @ (Type::Int(_) | Type::Number(..)
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                        | Type::Array(..)
                        | Type::Struct(_)
                        | Type::Enum(_)
                        | Type::IntLit
                        | Type::FloatLit
                        | Type::NoneLit
                        | Type::FillLit) => Type::Optional(Rc::new(t)),
                    }
                }
            },
            ExprKind::Convert { kind, ty, value } => self.convert(e, *kind, ty, value),
            ExprKind::Array(elems) => match expected {
                Some(t @ Type::Array(n, elem)) => {
                    let (n, elem) = (*n, (**elem).clone());
                    if elems.len() as u64 != n {
                        let shown = self.show(t);
                        self.report(
                            "array_length",
                            e.pos,
                            &[("n", &elems.len().to_string()), ("type", &shown), ("m", &n.to_string())],
                        );
                    }
                    for el in elems {
                        self.value(el, &elem, Want::Other, nested);
                    }
                    t.clone()
                }
                Some(Type::Unknown) => {
                    for el in elems {
                        self.expr(el, Some(&Type::Unknown), nested);
                    }
                    Type::Unknown
                }
                Some(_) => {
                    // The wrong kind of type: the array's own type, with
                    // the elements' default types.
                    let types: Vec<Type> = elems.iter().map(|el| self.expr(el, None, nested)).collect();
                    match types.first() {
                        Some(t) if !t.unknown() => Type::Array(elems.len() as u64, Rc::new(t.clone())),
                        _ => Type::Unknown,
                    }
                }
                None => {
                    self.report("no_type_context", e.pos, &[("what", "an array")]);
                    for el in elems {
                        self.expr(el, None, nested);
                    }
                    Type::Unknown
                }
            },
            ExprKind::Path(path) => self.path_value(path, ex),
            ExprKind::Call { .. } => self.call(e, expected, ex),
            ExprKind::Struct { name, open, fields, close, modes, made } => {
                if !made {
                    self.report("struct_needs_make", name.root_pos, &[("name", &name.text)]);
                }
                self.struct_lit(name, *open, fields, *close, modes, ex.view_ok)
            }
        }
    }

    /// A value where `declared` is the declared type, with widening.
    fn value(&mut self, e: &Expr, declared: &Type, want: Want, ex: Ex) -> Type {
        if let ExprKind::Str(_) = e.kind {
            if is_byte_slice(declared) {
                return self.expr(e, Some(declared), ex);
            }
            if let Want::Arg { callee, index, text, .. } = want {
                let expected = if declared.unknown() { format!("`{text}`") } else { self.show(declared) };
                let i = index.to_string();
                self.report(
                    "type_mismatch.string_argument",
                    e.pos,
                    &[("i", &i), ("name", callee), ("expected", &expected)],
                );
                self.an.ty.insert(e.id, Type::Unknown);
                return Type::Unknown;
            }
        }
        let t = self.expr(e, Some(declared), ex);
        if !t.widens_to(declared) {
            self.mismatch(&t, declared, &want, e.pos);
        }
        t
    }

    fn mismatch(&mut self, actual: &Type, declared: &Type, want: &Want, pos: Pos) {
        let a = self.show(actual);
        let d = self.show(declared);
        let db = self.bare(declared);
        if actual.is_int() && declared.is_int() && (actual.is_number_type() || declared.is_number_type()) {
            let (a, d) = (&a, &d);
            return self.report("type_mismatch.number", pos, &[("expected", d), ("actual", a), ("expected_bare", &db)]);
        }
        if (actual.is_num() && declared.is_num()) || matches!(want, Want::Other) {
            return self.report(
                "type_mismatch.widening",
                pos,
                &[("expected", &d), ("actual", &a), ("expected_bare", &db)],
            );
        }
        match want {
            Want::Decl(name) => {
                self.report("type_mismatch.declaration", pos, &[("name", name), ("type", &d), ("actual", &a)])
            }
            Want::Assign(name) => {
                self.report("type_mismatch.assignment", pos, &[("name", name), ("type", &d), ("actual", &a)])
            }
            Want::Arg { callee, index, signature, .. } => {
                let i = index.to_string();
                self.report(
                    "type_mismatch.argument",
                    pos,
                    &[("i", &i), ("name", callee), ("expected", &d), ("actual", &a), ("signature", signature)],
                )
            }
            Want::Return => self.report("type_mismatch.return_value", pos, &[("type", &d), ("actual", &a)]),
            Want::Cond(kw) => self.report("type_mismatch.condition", pos, &[("kw", kw), ("actual", &a)]),
            Want::Fail => {
                self.report("type_mismatch.fail_value", pos, &[("type", &d), ("actual", &a), ("type_bare", &db)])
            }
            Want::Other => {}
        }
    }

    // ----- paths -----

    /// The type of a path used as a value.
    fn path_value(&mut self, path: &Path, ex: Ex) -> Type {
        let Some((t, start)) = self.root(path, ex) else {
            self.parts_quietly(path);
            return Type::Unknown;
        };
        self.parts(path, t, start, ex.slice_ok, ex.handled)
    }

    /// Checks the index expressions of a path whose root failed.
    fn parts_quietly(&mut self, path: &Path) {
        for part in &path.parts {
            match part {
                PathPart::Index { index, .. } => {
                    self.expr(index, Some(&U64), Ex::default());
                }
                PathPart::Slice { lo, hi, .. } => {
                    self.expr(lo, Some(&U64), Ex::default());
                    self.expr(hi, Some(&U64), Ex::default());
                }
                PathPart::Field { .. } => {}
            }
        }
    }

    fn parts(&mut self, path: &Path, mut t: Type, start: usize, slice_ok: bool, handled: bool) -> Type {
        let n = path.parts.len();
        let mut written = path.root.clone();
        for (k, part) in path.parts.iter().enumerate().skip(start) {
            let before = written.clone();
            match part {
                PathPart::Field { name, .. } => written = format!("{written}.{name}"),
                PathPart::Index { index, .. } => written = format!("{written} at {}", index.text),
                PathPart::Slice { .. } => {}
            }
            t = match part {
                PathPart::Field { name, pos } => match &t {
                    Type::Struct(id) => {
                        let p = self.p;
                        let Some(s) = self.entry(&p.structs, *id, *pos) else { return Type::Unknown };
                        match s.fields.iter().find(|f| &f.0 == name) {
                            Some(f) => f.1.clone(),
                            None => {
                                let fields: Vec<String> = s.fields.iter().map(|f| f.0.clone()).collect();
                                let shown = self.bare(&t);
                                self.report(
                                    "unknown_field",
                                    *pos,
                                    &[("struct", &shown), ("field", name), ("fields", &list_and(&fields))],
                                );
                                Type::Unknown
                            }
                        }
                    }
                    Type::Unknown => Type::Unknown,
                    other @ (Type::Int(_) | Type::Number(..)
                    | Type::F32
                    | Type::F64
                    | Type::Bool
                    | Type::Array(..)
                    | Type::Slice(_)
                    | Type::Optional(_)
                    | Type::Enum(_)
                    | Type::Handle(_)
                    | Type::Queue(_)
                    | Type::Table(_)
                    | Type::List(_)
                    | Type::Void
                    | Type::Str
                    | Type::IntLit
                    | Type::FloatLit
                    | Type::NoneLit
                    | Type::FillLit) => {
                        let shown = self.show(other);
                        self.report("unknown_field.not_struct", *pos, &[("type", &shown), ("field", name)]);
                        Type::Unknown
                    }
                },
                PathPart::Index { index, open } => {
                    let typed = self.index_expr(index);
                    if typed && !t.unknown() && !self.proven(index, &before, &t) {
                        // the last index, perhaps with a field of its
                        // element after it (`closed of walk at place`)
                        let last = path.parts.iter().skip(k + 1).all(|part| matches!(part, PathPart::Field { .. }));
                        if handled && last {
                            self.index_handled = true;
                        } else {
                            let name =
                                if let ExprKind::Path(p) = &index.kind { p.parts.is_empty().then_some(p.root.as_str()) } else { None };
                            let changeable = name.and_then(|r| self.visible(r)).and_then(|i| self.locals.get(i)).is_some_and(|l| {
                                matches!(l.kind, LocalKind::Var | LocalKind::Param(Mode::Edit))
                            });
                            // a constant, or a field of one: a guard proves it,
                            // but a loop can't be named like it
                            let constant = match &index.kind {
                                ExprKind::Path(p) => {
                                    p.parts.iter().all(|part| matches!(part, PathPart::Field { .. }))
                                        && matches!(self.an.path.get(p.id), Some(PathRoot::Const(_)))
                                }
                                ExprKind::Int(_)
                                | ExprKind::Float
                                | ExprKind::Str(_)
                                | ExprKind::Bool(_)
                                | ExprKind::None
                                | ExprKind::Some(_)
                                | ExprKind::Convert { .. }
                                | ExprKind::Array(_)
                                | ExprKind::Call { .. }
                                | ExprKind::Struct { .. } => false,
                            };
                            let key = match (name, changeable, constant) {
                                (_, _, true) => "unproven_index.constant",
                                (Some(_), true, false) => "unproven_index.changeable",
                                (Some(_), false, false) => "unproven_index",
                                (None, _, false) => "unproven_index.expression",
                            };
                            self.report(key, *open, &[("values", &before), ("index", &index.text)]);
                        }
                    }
                    match &t {
                        Type::Array(_, e) | Type::Slice(e) | Type::List(e) => (**e).clone(),
                        Type::Unknown => Type::Unknown,
                        other @ (Type::Int(_) | Type::Number(..)
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                        | Type::Optional(_)
                        | Type::Struct(_)
                        | Type::Enum(_)
                        | Type::Handle(_)
                        | Type::Queue(_)
                        | Type::Table(_)
                        | Type::Void
                        | Type::Str
                        | Type::IntLit
                        | Type::FloatLit
                        | Type::NoneLit
                        | Type::FillLit) => {
                            let shown = self.show(other);
                            self.report("not_indexable", *open, &[("actual", &shown)]);
                            Type::Unknown
                        }
                    }
                }
                PathPart::Slice { lo, hi, open, dots } => {
                    let misplaced = !(slice_ok && k + 1 == n);
                    if misplaced {
                        self.report("slice_position.value", *dots, &[]);
                    }
                    self.index_expr(lo);
                    self.index_expr(hi);
                    match &t {
                        _ if misplaced => Type::Unknown,
                        Type::Array(_, e) | Type::Slice(e) | Type::List(e) => Type::Slice(e.clone()),
                        Type::Unknown => Type::Unknown,
                        other @ (Type::Int(_) | Type::Number(..)
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                        | Type::Optional(_)
                        | Type::Struct(_)
                        | Type::Enum(_)
                        | Type::Handle(_)
                        | Type::Queue(_)
                        | Type::Table(_)
                        | Type::Void
                        | Type::Str
                        | Type::IntLit
                        | Type::FloatLit
                        | Type::NoneLit
                        | Type::FillLit) => {
                            let shown = self.show(other);
                            self.report("not_indexable", *open, &[("actual", &shown)]);
                            Type::Unknown
                        }
                    }
                }
            };
        }
        t
    }

    /// Whether `values at index` is proven in range (SPEC.md section 7.3):
    /// `values` is the path as written up to `at`, of type `t`.
    fn proven(&self, index: &Expr, values: &str, t: &Type) -> bool {
        let length = if let Type::Array(n, _) = t { Some(*n) } else { None };
        if let (ExprKind::Int(v), Some(n)) = (&index.kind, length) {
            return *v < n;
        }
        let ExprKind::Path(p) = &index.kind else { return false };
        let Some(key) = self.fixed(p) else { return false };
        self.proofs.iter().any(|proof| {
            proof.index == key
                && (proof.values.as_deref() == Some(values) || matches!((proof.upto, length), (Some(u), Some(n)) if u <= n))
        })
    }

    /// The name a proof knows an index by, when the index is a value that
    /// can't change (SPEC.md section 7.3): a `let`, a `for` variable or a
    /// parameter that isn't `edit`, by its name; or a constant, or a field
    /// of one, as written (`place`, `layout.place`, `geometry.place`).
    fn fixed(&self, p: &Path) -> Option<String> {
        if let Some(i) = self.visible(&p.root) {
            let l = self.locals.get(i)?;
            let fixed = p.parts.is_empty() && matches!(l.kind, LocalKind::Let | LocalKind::For | LocalKind::Param(Mode::View));
            return fixed.then(|| p.root.clone());
        }
        let fields = p.parts.iter().all(|part| matches!(part, PathPart::Field { .. }));
        match self.an.path.get(p.id) {
            Some(PathRoot::Const(_)) if fields => Some(p.text.clone()),
            Some(_) | None => None,
        }
    }

    /// The proofs a condition `less(index, B)` gives inside what it guards,
    /// when `index` is a value that can't change and `B` is a bound.
    fn guard(&self, cond: &Expr) -> Vec<Proof> {
        let ExprKind::Call { callee, args, .. } = &cond.kind else { return Vec::new() };
        if callee.root != "less" || !callee.parts.is_empty() || self.visible("less").is_some() {
            return Vec::new();
        }
        let [index, bound] = args.as_slice() else { return Vec::new() };
        let ExprKind::Path(p) = &index.expr.kind else { return Vec::new() };
        match self.fixed(p) {
            Some(key) => self.bound(&key, &bound.expr),
            None => Vec::new(),
        }
    }

    /// In a realtime function, a call of something that isn't real-time
    /// (SPEC.md section 8.6).
    fn realtime_call(&mut self, target: &CallTarget, callee: &Path) {
        let name = callee.text.as_str();
        match target {
            CallTarget::User(f) => {
                if self.p.funcs.get(*f).is_some_and(|info| !info.realtime) {
                    self.report("not_realtime.function", callee.root_pos, &[("name", name)]);
                }
            }
            CallTarget::Builtin => {
                let root = callee.root.as_str();
                if !crate::builtins_data::REALTIME.contains(&root) {
                    let key = if root.starts_with("region_") || root.starts_with("queue_") || root.starts_with("list_") {
                        "not_realtime.memory"
                    } else if crate::builtins_data::AUDIO_RUNTIME.contains(&root) {
                        // opening or closing the audio device or MIDI
                        "not_realtime.device"
                    } else {
                        "not_realtime"
                    };
                    self.report(key, callee.root_pos, &[("name", name)]);
                }
            }
            CallTarget::NegLiteral => {}
        }
    }

    /// What a condition proves where it is known to be `holds` (SPEC.md
    /// section 7.3): `less(index, B)` true is a guard; `and` true and `or`
    /// false say what both their conditions say; `not` turns true to false.
    fn facts(&self, cond: &Expr, holds: bool) -> Vec<Proof> {
        // a condition kept in a `let`
        if let ExprKind::Path(p) = &cond.kind {
            if p.parts.is_empty() {
                if let Some((yes, no)) = self.visible(&p.root).and_then(|i| self.held.get(&i)) {
                    return if holds { yes.clone() } else { no.clone() };
                }
            }
            return Vec::new();
        }
        if let ExprKind::Call { callee, args, .. } = &cond.kind {
            if callee.parts.is_empty() && self.visible(&callee.root).is_none() {
                match (callee.root.as_str(), holds, args.as_slice()) {
                    ("and", true, [first, second]) | ("or", false, [first, second]) => {
                        let mut facts = self.facts(&first.expr, holds);
                        facts.extend(self.facts(&second.expr, holds));
                        return facts;
                    }
                    ("not", _, [inner]) => return self.facts(&inner.expr, !holds),
                    _ => {}
                }
            }
        }
        if holds {
            self.guard(cond)
        } else {
            Vec::new()
        }
    }

    /// The proofs that `index` is less than `bound` (SPEC.md section 7.3):
    /// one if `bound` is `length(values: V)` for a path V or an integer
    /// literal; for `minimum(A, B)`, those of `A` and of `B`, since the
    /// minimum is at most each; and for the name of a `let` whose value is
    /// a bound, what that value proves, since neither changes.
    fn bound(&self, index: &str, bound: &Expr) -> Vec<Proof> {
        if let ExprKind::Call { callee, args, .. } = &bound.kind {
            if callee.root == "minimum" && callee.parts.is_empty() && self.visible("minimum").is_none() {
                return args.iter().filter(|a| a.mode == Mode::View).flat_map(|a| self.bound(index, &a.expr)).collect();
            }
        }
        if let ExprKind::Path(p) = &bound.kind {
            if p.parts.is_empty() {
                if let Some(held) = self.visible(&p.root).and_then(|i| self.bounds.get(&i)) {
                    return held.iter().map(|b| Proof { index: index.to_string(), ..b.clone() }).collect();
                }
            }
        }
        self.one_bound(index, bound).into_iter().collect()
    }

    /// The proof that `index` is less than `bound`, if `bound` is
    /// `length(values: V)` for a path V, or an integer literal.
    fn one_bound(&self, index: &str, bound: &Expr) -> Option<Proof> {
        let index = index.to_string();
        if let ExprKind::Int(n) = &bound.kind {
            return Some(Proof { index, values: None, upto: Some(*n) });
        }
        let (values, upto) = self.length_of(bound)?;
        Some(Proof { index, values: Some(values), upto })
    }

    /// `length(values: V)` for a path V: V as written, and when V is an
    /// array, its size. An array's length is its size, so an index less
    /// than it is in range in any array at least that long (SPEC.md
    /// section 7.3).
    fn length_of(&self, e: &Expr) -> Option<(String, Option<u64>)> {
        let ExprKind::Call { callee, args, .. } = &e.kind else { return None };
        // `list_length(items: L)` is a bound of L too (SPEC.md section 9.11)
        if !matches!(callee.root.as_str(), "length" | "list_length") || !callee.parts.is_empty() {
            return None;
        }
        let [values] = args.as_slice() else { return None };
        let ExprKind::Path(v) = &values.expr.kind else { return None };
        if v.parts.iter().any(|part| matches!(part, PathPart::Slice { .. })) {
            return None;
        }
        let size = match self.an.ty.get(values.expr.id) {
            Some(Type::Array(n, _)) => Some(*n),
            Some(_) | None => None,
        };
        Some((v.text.clone(), size))
    }

    /// Checks an index or slice bound; whether it has an unsigned type.
    fn index_expr(&mut self, e: &Expr) -> bool {
        let t = self.expr(e, Some(&U64), Ex::default());
        let ok = t.unknown() || t.int().is_some_and(|k| !k.signed());
        if !ok {
            let shown = self.show(&t);
            self.report("type_mismatch.index", e.pos, &[("actual", &shown)]);
        }
        ok && !t.unknown()
    }

    /// Resolves a path's first name (and, for modules and enums, the parts
    /// that belong to it): the type so far and the parts used.
    fn root(&mut self, path: &Path, ex: Ex) -> Option<(Type, usize)> {
        let name = path.root.as_str();
        let pos = path.root_pos;
        if let Some(i) = self.visible(name) {
            self.lent(i, pos);
            let local = self.local_mut(i, pos)?;
            local.read = true;
            let t = local.ty.clone();
            let fact = LocalRef { pos: local.pos, kind: local.kind, ty: t.clone() };
            if t.is_handle() && !ex.handle_ok {
                self.report("handle_copy", pos, &[("name", name)]);
            }
            self.an.path.insert(path.id, PathRoot::Local);
            self.an.local.insert(path.id, fact);
            return Some((t, 0));
        }
        let (p, module) = (self.p, self.module);
        if let Some(&ItemRef::Const(c)) = module.items.get(name) {
            self.an.path.insert(path.id, PathRoot::Const(c));
            return Some((self.entry(&p.consts, c, pos)?.ty.clone(), 0));
        }
        if let Some(&target) = module.use_names.get(name) {
            let Some(PathPart::Field { name: item, pos: item_pos }) = path.parts.first() else {
                self.report("unknown_name.value", pos, &[("name", name)]);
                return None;
            };
            match self.module_item(name, target, item, *item_pos)? {
                ItemRef::Const(c) => {
                    self.an.path.insert(path.id, PathRoot::Const(c));
                    return Some((self.entry(&p.consts, c, *item_pos)?.ty.clone(), 1));
                }
                ItemRef::Enum(e) => return self.variant(path, e, 1, ex),
                ItemRef::Func(_) => {
                    self.report("unknown_name.function_as_value", *item_pos, &[("name", item)]);
                    return None;
                }
                ItemRef::Struct(_) | ItemRef::Number(_) => {
                    self.report("unknown_name.value", *item_pos, &[("name", item)]);
                    return None;
                }
            }
        }
        let enum_id = match module.items.get(name) {
            Some(ItemRef::Enum(e)) => Some(*e),
            _ => match builtin_type(name) {
                Some(Type::Enum(e)) => Some(e),
                _ => None,
            },
        };
        if let Some(e) = enum_id {
            return self.variant(path, e, 0, ex);
        }
        self.unknown_value(name, pos, false);
        None
    }

    /// `enum.variant` where the enum is named by the parts before `at`.
    fn variant(&mut self, path: &Path, e: usize, at: usize, ex: Ex) -> Option<(Type, usize)> {
        let p = self.p;
        let info = self.entry(&p.enums, e, path.root_pos)?;
        let Some(PathPart::Field { name, pos }) = path.parts.get(at) else {
            let pos = path.root_pos;
            self.report("unknown_name.value", pos, &[("name", &path.text)]);
            return None;
        };
        match info.variants.iter().position(|v| v == name) {
            Some(ordinal) => {
                self.an.path.insert(path.id, PathRoot::Variant(e, ordinal as u32));
                if !ex.arm && info.data.get(ordinal).is_some_and(Option::is_some) {
                    // a variant with data is built with `make` (SPEC.md section 8.2)
                    let shown = format!("{}.{}", self.bare(&Type::Enum(e)), name);
                    let fields = self.variant_fields(e, ordinal);
                    self.report("variant_data.missing", *pos, &[("variant", &shown), ("fields", &fields)]);
                }
                Some((Type::Enum(e), at + 1))
            }
            None => {
                let shown = self.bare(&Type::Enum(e));
                let variants = list_and(&info.variants);
                self.report("unknown_variant", *pos, &[("enum", &shown), ("variant", name), ("variants", &variants)]);
                None
            }
        }
    }

    /// An assignment's target: its type, after the assignability rules.
    fn target(&mut self, path: &Path, handled: bool) -> Type {
        let name = path.root.as_str();
        let pos = path.root_pos;
        let Some(i) = self.visible(name) else {
            let (p, module) = (self.p, self.module);
            if let Some(&ItemRef::Const(c)) = module.items.get(name) {
                let item = self.entry(&p.consts, c, pos).map(|info| info.item);
                let text = match item.and_then(|item| module.ast.items.get(item)) {
                    Some(Item::Const(cd)) => cd.ty.text.clone(),
                    Some(Item::Function(_) | Item::Struct(_) | Item::Enum(_) | Item::Number(_) | Item::Test(_)) | None => {
                        String::new()
                    }
                };
                self.report("not_assignable.constant", pos, &[("name", name), ("t", &text)]);
            } else if self.is_function(name) {
                self.report("not_assignable.function", pos, &[("name", name)]);
            } else {
                self.unknown_value(name, pos, true);
            }
            self.parts_quietly(path);
            return Type::Unknown;
        };
        self.lent(i, pos);
        let Some(local) = self.local_mut(i, pos) else { return Type::Unknown };
        let line = local.pos.line.to_string();
        let vars: Vec<(&str, String)> = vec![("name", name.to_string()), ("t", local.ty_text.clone()), ("line", line)];
        let key = match local.kind {
            // a slice from a region is set element by element (SPEC.md section 9.6)
            LocalKind::Var if path.parts.is_empty() && matches!(local.ty, Type::Slice(_)) => Some("not_assignable.slice"),
            // and so is an edit slice parameter: the caller's elements change, never which ones they are
            LocalKind::Param(Mode::Edit) if path.parts.is_empty() && matches!(local.ty, Type::Slice(_)) => {
                Some("not_assignable.slice_parameter")
            }
            // a list changes through its built-ins and its elements (SPEC.md section 9.11)
            LocalKind::Var | LocalKind::Param(Mode::Edit) if path.parts.is_empty() && matches!(local.ty, Type::List(_)) => {
                Some("not_assignable.list")
            }
            LocalKind::Var | LocalKind::Param(Mode::Edit) => None,
            LocalKind::Let if matches!(local.ty, Type::Slice(_)) => Some("not_assignable.let_slice"),
            LocalKind::Let => Some("not_assignable.let"),
            LocalKind::Param(_) => Some("not_assignable.parameter"),
            LocalKind::For => Some("not_assignable.for_variable"),
            LocalKind::Arm => Some("not_assignable.arm_binding"),
            LocalKind::Binding => Some("not_assignable.binding"),
        };
        if let Some(key) = key {
            let v: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
            self.report(key, pos, &v);
        } else {
            self.named_slice_root(i, pos);
            let t = self.locals.get(i).map(|l| l.ty.clone()).unwrap_or(Type::Unknown);
            self.view_change(&t, path, true);
        }
        let Some(local) = self.local_mut(i, pos) else { return Type::Unknown };
        local.changed = true;
        if local.kind == LocalKind::Param(Mode::Edit) {
            // The caller reads what an edit parameter is given.
            local.read = true;
        }
        let t = local.ty.clone();
        let fact = LocalRef { pos: local.pos, kind: local.kind, ty: t.clone() };
        self.an.path.insert(path.id, PathRoot::Local);
        self.an.local.insert(path.id, fact);
        self.parts(path, t, 0, false, handled)
    }

    // ----- struct literals and conversions -----

    fn struct_lit(
        &mut self,
        name: &Path,
        open: Pos,
        fields: &[(String, Pos, Expr)],
        close: Pos,
        modes: &[(Mode, Pos)],
        view_ok: bool,
    ) -> Type {
        // SPEC.md section 8.2: a value with no label that isn't a variable named like its field
        for (fname, fpos, _) in fields {
            if fname.is_empty() {
                self.report("wrong_label.field", *fpos, &[("struct", &name.text)]);
            }
        }
        let found = match self.choice_of(name) {
            Some((e, at)) => self.variant_struct(name, e, at).map(|id| (id, Type::Enum(e))),
            None => self.struct_name(name, open).map(|id| (id, Type::Struct(id))),
        };
        let Some((id, made)) = found else {
            for (_, _, v) in fields {
                self.expr(v, None, Ex::default());
            }
            return Type::Unknown;
        };
        let p = self.p;
        let Some(info) = self.entry(&p.structs, id, open) else { return Type::Unknown };
        let decl: &[(String, Type)] = &info.fields;
        let names: Vec<String> = decl.iter().map(|f| f.0.clone()).collect();
        let all = list_and(&names);
        let sname = self.bare(&Type::Struct(id));
        let mut given: Vec<(usize, Pos, &str)> = Vec::new();
        for ((fname, fpos, value), (mode, mode_pos)) in fields.iter().zip(modes) {
            if fname.is_empty() {
                self.expr(value, None, Ex::default());
                continue;
            }
            match decl.iter().enumerate().find(|(_, f)| &f.0 == fname) {
                None => {
                    self.report("unknown_field", *fpos, &[("struct", &sname), ("field", fname), ("fields", &all)]);
                    self.expr(value, None, Ex::default());
                }
                Some((k, (_, t))) => {
                    if given.iter().any(|g| g.0 == k) {
                        self.report("duplicate_field", *fpos, &[("field", fname)]);
                    } else {
                        given.push((k, *fpos, fname));
                    }
                    let edit = info.edit.get(k).copied().unwrap_or(false);
                    if edit && *mode != Mode::Edit {
                        self.report("mode_mismatch.field_missing", value.pos, &[("struct", &sname), ("field", fname)]);
                    } else if !edit && *mode != Mode::View {
                        self.report("mode_mismatch.field", *mode_pos, &[("struct", &sname), ("mode", mode.word())]);
                    }
                    if matches!(t, Type::Slice(_) | Type::List(_)) {
                        self.view_field(value, t, edit);
                    } else {
                        self.value(value, t, Want::Other, Ex::default());
                    }
                }
            }
        }
        let out_of_order = given.iter().enumerate().find(|&(j, g)| given.iter().skip(j + 1).any(|h| h.0 < g.0));
        if let Some(&(_, fpos, fname)) = out_of_order.map(|(_, g)| g) {
            self.report("field_order", fpos, &[("field", fname), ("fields", &all)]);
        }
        if let Some((_, (missing, _))) = decl.iter().enumerate().find(|(k, _)| !given.iter().any(|g| g.0 == *k)) {
            self.report("missing_field", close, &[("struct", &sname), ("field", missing), ("fields", &all)]);
        }
        if info.holder && !view_ok {
            self.report("slice_position.make", name.root_pos, &[("struct", &sname)]);
        }
        made
    }

    /// A slice field's value in a `make` (SPEC.md section 5.4). An `edit`
    /// field's is a place that can change. A region's slice may go in
    /// either: the handle walk keeps the struct with the region
    /// (SPEC.md section 11.3).
    fn view_field(&mut self, value: &Expr, t: &Type, edit: bool) {
        let root = view_root(value).and_then(|r| self.visible(r));
        if edit {
            let place = root.filter(|&i| {
                self.locals.get(i).is_some_and(|l| matches!(l.kind, LocalKind::Var | LocalKind::Param(Mode::Edit)))
            });
            match place {
                None => self.report("not_a_place.field", value.pos, &[]),
                Some(i) => {
                    self.named_slice_root(i, value.pos);
                    if let ExprKind::Path(path) = &value.kind {
                        let t = self.locals.get(i).map(|l| l.ty.clone()).unwrap_or(Type::Unknown);
                        self.view_change(&t, path, false);
                    }
                }
            }
            if let Some(local) = place.and_then(|i| self.local_mut(i, value.pos)) {
                local.changed = true;
            }
        }
        if let ExprKind::Str(_) = value.kind {
            if edit {
                self.report("not_a_place.field", value.pos, &[]);
            }
            self.value(value, t, Want::Other, Ex::default());
            return;
        }
        let got = self.expr(value, Some(t), Ex { slice_ok: true, ..Ex::default() });
        let fits = if edit { got == *t || array_of(&got, t) } else { got.widens_to(t) || array_of(&got, t) };
        if !fits && !got.unknown() {
            self.mismatch(&got, t, &Want::Other, value.pos);
        }
    }

    /// The choice a struct literal's name starts with, `choice.variant` or
    /// `module.choice.variant`, and the index of the variant's part.
    fn choice_of(&mut self, name: &Path) -> Option<(usize, usize)> {
        if self.visible(&name.root).is_some() {
            return None;
        }
        let module = self.module;
        match name.parts.as_slice() {
            [PathPart::Field { .. }] => match module.items.get(&name.root) {
                Some(ItemRef::Enum(e)) => Some((*e, 0)),
                _ => None,
            },
            [PathPart::Field { name: item, pos }, PathPart::Field { .. }] => {
                let &target = module.use_names.get(&name.root)?;
                let p = self.p;
                let is_enum = p
                    .modules
                    .get(target)
                    .is_some_and(|md| matches!(md.items.get(item.as_str()), Some(ItemRef::Enum(_))));
                if !is_enum {
                    return None;
                }
                match self.module_item(&name.root, target, item, *pos)? {
                    ItemRef::Enum(e) => Some((e, 1)),
                    ItemRef::Struct(_) | ItemRef::Func(_) | ItemRef::Const(_) | ItemRef::Number(_) => None,
                }
            }
            _ => None,
        }
    }

    /// The struct that holds the data of the variant a struct literal
    /// names; `None` after an error.
    fn variant_struct(&mut self, name: &Path, e: usize, at: usize) -> Option<usize> {
        let p = self.p;
        let info = self.entry(&p.enums, e, name.root_pos)?;
        let Some(PathPart::Field { name: variant, pos }) = name.parts.get(at) else {
            self.bug(name.root_pos);
            return None;
        };
        let shown = self.bare(&Type::Enum(e));
        let Some(ordinal) = info.variants.iter().position(|v| v == variant) else {
            let variants = list_and(&info.variants);
            self.report("unknown_variant", *pos, &[("enum", &shown), ("variant", variant), ("variants", &variants)]);
            return None;
        };
        self.an.path.insert(name.id, PathRoot::Variant(e, ordinal as u32));
        match info.data.get(ordinal).copied().flatten() {
            Some(id) => Some(id),
            None => {
                let text = format!("{shown}.{variant}");
                self.report("variant_data.none", *pos, &[("variant", &text)]);
                None
            }
        }
    }

    /// A variant's fields, for messages: `pitch: f64, decay: f64`.
    fn variant_fields(&self, e: usize, ordinal: usize) -> String {
        let p = self.p;
        let id = p.enums.get(e).and_then(|info| info.data.get(ordinal).copied().flatten());
        let Some(s) = id.and_then(|id| p.structs.get(id)) else { return String::new() };
        let parts: Vec<String> = s.fields.iter().map(|(n, t)| format!("{n}: {}", self.bare(t))).collect();
        parts.join(", ")
    }

    /// Whether `t` is a struct that holds a slice (SPEC.md
    /// section 5.4).
    /// Whether `t` is a list, or a struct with an `edit` list field: what
    /// a call given it `edit` may add to.
    fn grows(&self, t: &Type) -> bool {
        match t {
            Type::List(_) => true,
            Type::Struct(id) => self.p.structs.get(*id).is_some_and(|s| {
                s.fields.iter().zip(&s.edit).any(|(f, &edit)| edit && matches!(f.1, Type::List(_)))
            }),
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Array(..)
            | Type::Slice(_)
            | Type::Optional(_)
            | Type::Enum(_)
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => false,
        }
    }

    fn holds_slice(&self, t: &Type) -> bool {
        matches!(t, Type::Struct(id) if self.p.structs.get(*id).is_some_and(|s| s.holder))
    }

    /// Whether `t` is a choice some variant of which carries data.
    fn has_data(&self, t: &Type) -> bool {
        match t {
            Type::Enum(e) => self.p.enums.get(*e).is_some_and(crate::check::EnumInfo::has_data),
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Array(..)
            | Type::Slice(_)
            | Type::Optional(_)
            | Type::Struct(_)
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::List(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => false,
        }
    }

    /// The struct a struct literal names.
    fn struct_name(&mut self, name: &Path, open: Pos) -> Option<usize> {
        let module = self.module;
        // SPEC.md section 8.2: the name names a struct; a built-in type or a
        // choice is not_struct, and any other name an unknown type.
        if name.parts.is_empty() {
            if self.visible(&name.root).is_none() {
                match module.items.get(&name.root) {
                    Some(ItemRef::Struct(id)) => return Some(*id),
                    Some(ItemRef::Enum(_)) => {
                        self.report("unknown_type.not_struct", name.root_pos, &[("name", &name.root)]);
                        return None;
                    }
                    _ => {}
                }
                // a built-in struct, `midi_message` (SPEC.md section 9.9)
                if let Some(Type::Struct(id)) = builtin_type(&name.root) {
                    return Some(id);
                }
                if name.root != "str" && crate::types::BUILTIN_TYPE_NAMES.contains(&name.root.as_str()) {
                    self.report("unknown_type.not_struct", name.root_pos, &[("name", &name.root)]);
                    return None;
                }
            }
            let mut errs = crate::check::Errors::default();
            let _ = self.p.named_type(&name.root, name.root_pos, self.m, &mut errs);
            let unknown = errs.list.into_iter().next().unwrap_or_else(|| {
                crate::error::CompileError::new("unknown_type", name.root_pos, &[("name", &name.root)])
            });
            self.errs.push(unknown);
            return None;
        } else if let (Some(&target), [PathPart::Field { name: item, pos }]) =
            (module.use_names.get(&name.root), name.parts.as_slice())
        {
            if self.visible(&name.root).is_none() {
                let text = format!("{}.{}", name.root, item);
                return match self.module_item(&name.root, target, item, *pos)? {
                    ItemRef::Struct(id) => Some(id),
                    ItemRef::Enum(_) | ItemRef::Number(_) => {
                        self.report("unknown_type.not_struct", name.root_pos, &[("name", &text)]);
                        None
                    }
                    ItemRef::Func(_) | ItemRef::Const(_) => {
                        self.report("unknown_type", name.root_pos, &[("name", &text)]);
                        None
                    }
                };
            }
        }
        let t = self.path_value(name, Ex { handle_ok: true, ..Ex::default() });
        if !t.unknown() {
            let shown = self.show(&t);
            self.report("not_callable", open, &[("actual", &shown)]);
        }
        None
    }

    fn convert(&mut self, e: &Expr, kind: Conversion, te: &TypeExpr, value: &Expr) -> Type {
        let to = self.type_of(te, TypePlace::Convert, "");
        let from = self.expr(value, None, Ex::default());
        if to.unknown() || from.unknown() {
            return to;
        }
        if !conversion_allowed(kind, &from, &to) || self.has_data(&from) || self.has_data(&to) {
            let f = self.show(&from);
            let t = self.show(&to);
            let help = conversion_help(kind, &from, &to, &t);
            self.report("bad_conversion", e.pos, &[("kw", kind.word()), ("from", &f), ("to", &t), ("conversion_help", &help)]);
        }
        to
    }

    // ----- calls -----

    fn call(&mut self, e: &Expr, expected: Option<&Type>, ex: Ex) -> Type {
        let ExprKind::Call { callee, open, args, made, .. } = &e.kind else {
            // Only calls come here.
            self.bug(e.pos);
            return Type::Unknown;
        };
        if let Some(make) = made {
            self.report("make_not_struct", *make, &[("name", &callee.text)]);
            for a in args {
                self.expr(&a.expr, None, Ex::default());
            }
            return Type::Unknown;
        }
        if let Some(lit) = literal_of(e) {
            self.an.call.insert(e.id, CallTarget::NegLiteral);
            let t = match lit {
                Lit::Int(v) => self.int_lit(v, e, expected),
                Lit::Float(digits) => self.float_lit(&digits, e, expected),
            };
            // A literal is `negate` of one argument.
            if let Some(inner) = args.first() {
                self.an.ty.insert(inner.expr.id, t.clone());
            }
            if ex.stmt {
                self.report("unused_result", callee.root_pos, &[("name", &callee.text)]);
            }
            return t;
        }
        let name_text = callee.text.as_str();
        let module = self.module;
        // Resolve the callee: a user function, a built-in, or an error.
        let target: Option<CallTarget> = if callee.parts.is_empty() {
            if let Some(ItemRef::Func(f)) = module.items.get(&callee.root) {
                Some(CallTarget::User(*f))
            } else if builtin(&callee.root).is_some() {
                Some(CallTarget::Builtin)
            } else {
                self.unknown_call(&callee.root, callee.root_pos);
                None
            }
        } else if let (Some(&target), [PathPart::Field { name: item, pos }], None) =
            (module.use_names.get(&callee.root), callee.parts.as_slice(), self.visible(&callee.root))
        {
            match self.module_item(&callee.root, target, item, *pos) {
                Some(ItemRef::Func(f)) => Some(CallTarget::User(f)),
                Some(_) => {
                    self.report("not_callable", *open, &[("actual", "not a function")]);
                    None
                }
                None => None,
            }
        } else {
            let t = self.path_value(callee, Ex { handle_ok: true, ..Ex::default() });
            if !t.unknown() {
                let shown = self.show(&t);
                self.report("not_callable", *open, &[("actual", &shown)]);
            }
            None
        };
        let Some(target) = target else {
            for a in args {
                self.expr(&a.expr, None, Ex { slice_ok: true, handle_ok: true, ..Ex::default() });
            }
            return Type::Unknown;
        };
        self.an.call.insert(e.id, target.clone());
        if self.realtime {
            self.realtime_call(&target, callee);
        }
        let (result, fails) = match target {
            CallTarget::User(f) => {
                self.calls.push((f, callee.root_pos));
                let p = self.p;
                let Some(info) = self.entry(&p.funcs, f, callee.root_pos) else { return Type::Unknown };
                let params: Vec<(Mode, Type)> = info.params.iter().map(|(m, _, t)| (*m, t.clone())).collect();
                let (result, fails) = (info.result.clone(), info.fails);
                let labels: Vec<String> = info.params.iter().map(|(_, n, _)| n.clone()).collect();
                let sig = p.func_signature(f, name_text, self.m);
                self.fixed_args(name_text, callee.root_pos, &params, args, &sig, &info.texts, &labels);
                (result, fails)
            }
            CallTarget::Builtin | CallTarget::NegLiteral => match builtin(&callee.root) {
                None => {
                    // The callee resolved to a built-in above.
                    self.bug(callee.root_pos);
                    return Type::Unknown;
                }
                Some(Builtin::Shared(op)) => (self.shared(e, &callee.root, op, args, expected), None),
                Some(Builtin::Fixed(Fixed { params, result, fails })) => {
                    let sig = signature(&callee.root);
                    let labels = crate::builtins::labels(&callee.root);
                    self.fixed_args(name_text, callee.root_pos, &params, args, &sig, &[], &labels);
                    (result, fails)
                }
                Some(Builtin::Special(Special::RegionTake)) => {
                    // `takes edit memory: region, count: u64 returns slice of T fails memory_error`
                    let sig = signature(&callee.root);
                    let labels = crate::builtins::labels(&callee.root);
                    let params = vec![(Mode::Edit, Type::Handle(HandleK::Region)), (Mode::View, U64)];
                    self.fixed_args(name_text, callee.root_pos, &params, args, &sig, &[], &labels);
                    let memory_error = builtin_type("memory_error").and_then(|t| match t {
                        Type::Enum(e) => Some(e),
                        Type::Int(_) | Type::Number(..)
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                        | Type::Array(..)
                        | Type::Slice(_)
                        | Type::Optional(_)
                        | Type::Struct(_)
                        | Type::Handle(_)
                        | Type::Queue(_)
                        | Type::Table(_)
                        | Type::List(_)
                        | Type::Void
                        | Type::Str
                        | Type::IntLit
                        | Type::FloatLit
                        | Type::NoneLit
                        | Type::FillLit
                        | Type::Unknown => None,
                    });
                    let result = match expected {
                        Some(t @ Type::Slice(_)) if self.taking => t.clone(),
                        Some(Type::Unknown) if self.taking => Type::Unknown,
                        _ => {
                            self.report("slice_position.take", callee.root_pos, &[]);
                            Type::Unknown
                        }
                    };
                    (result, memory_error)
                }
                Some(Builtin::Special(
                    s @ (Special::QueueCreate
                    | Special::QueueSend
                    | Special::QueueReceive
                    | Special::QueueRelease
                    | Special::TableCreate
                    | Special::TablePut
                    | Special::TableFind
                    | Special::TableRelease),
                )) => self.queue_call(callee, s, args, expected),
                Some(Builtin::Special(
                    s @ (Special::ListCreate | Special::ListAdd | Special::ListLength | Special::ListShorten),
                )) => self.list_call(callee, s, args, expected),
                Some(Builtin::Special(s)) => (self.special(e, &callee.root, s, args, expected), None),
            },
        };
        let n = ("name", name_text);
        if let Some(err_enum) = fails {
            self.failing.insert(e.id, err_enum);
            if !ex.handled {
                if ex.top {
                    let shown = self.show(&Type::Enum(err_enum));
                    if ex.set_index {
                        let t = self.bare(&result);
                        self.report("unhandled_error.set_index", callee.root_pos, &[n, ("type", &shown), ("t", &t)]);
                    } else {
                        self.report("unhandled_error", callee.root_pos, &[n, ("type", &shown)]);
                    }
                } else if result == Type::Void {
                    self.report("unhandled_error.nested_void", callee.root_pos, &[n]);
                } else {
                    let t = self.bare(&result);
                    self.report("unhandled_error.nested", callee.root_pos, &[n, ("t", &t)]);
                }
            }
        }
        if result == Type::Void {
            if ex.stmt {
                return Type::Void;
            }
            let key = if ex.discard { "void_value.discard" } else { "void_value" };
            self.void_calls.insert(e.id);
            self.report(key, callee.root_pos, &[n]);
            return Type::Unknown;
        }
        if ex.stmt {
            if result.is_handle() {
                let t = self.bare(&result);
                self.report("unused_result.handle", callee.root_pos, &[n, ("t", &t)]);
            } else if fails.is_some() {
                // `_ =` can't take a call that can fail, so the help shows the way that works.
                let t = self.bare(&result);
                self.report("unused_result.fallible", callee.root_pos, &[n, ("t", &t)]);
            } else {
                self.report("unused_result", callee.root_pos, &[n]);
            }
        }
        if ex.discard && result.is_handle() {
            self.report("handle_copy", callee.root_pos, &[n]);
        }
        result
    }

    /// Whether the data file of `bytes_of(file: path)` was read, so that
    /// `path` now holds its bytes; otherwise its error is reported
    /// (SPEC.md section 12.5).
    fn data_file_read(&mut self, path: &Expr) -> bool {
        if !self.in_constant {
            self.report("data_file.place", path.pos, &[]);
            return false;
        }
        if self.module.file.is_none() {
            self.report("data_file.single", path.pos, &[]);
            return false;
        }
        match self.module.data.get(&path.id) {
            Some(None) => true,
            Some(Some((key, values))) => {
                let values: Vec<(&str, &str)> = values.iter().map(|(n, v)| (*n, v.as_str())).collect();
                self.report(key, path.pos, &values);
                false
            }
            None => {
                self.bug(path.pos);
                false
            }
        }
    }

    fn mode_check(&mut self, arg: &Arg, param: Mode, i: usize, name: &str) {
        if arg.mode == param {
            return;
        }
        let i = i.to_string();
        match (arg.mode, param) {
            (Mode::View, pm) => self.report(
                "mode_mismatch.missing",
                arg.pos,
                &[("i", &i), ("name", name), ("mode", pm.word())],
            ),
            (am, Mode::View) => {
                self.report("mode_mismatch.extra", arg.pos, &[("i", &i), ("name", name), ("mode", am.word())])
            }
            (am, pm) => self.report(
                "mode_mismatch.wrong",
                arg.pos,
                &[("i", &i), ("name", name), ("mode", am.word()), ("param_mode", pm.word())],
            ),
        }
    }

    /// SPEC.md section 8.1: after the count, the labels, left to right. An
    /// operation takes none; on any other call a label not written is the
    /// argument's own name when the argument is just a variable.
    fn check_labels(&mut self, args: &[Arg], labels: &[String], sig: &str, name: &str) {
        let operation = crate::builtins::is_operation(name);
        for (a, l) in args.iter().zip(labels) {
            if operation {
                if !a.label.is_empty() {
                    self.report("wrong_label.operation", a.label_pos, &[("name", name), ("signature", sig)]);
                    return;
                }
            } else if !a.label.is_empty() {
                // `bytes_of(file: ...)`, the other form (SPEC.md section 12.5)
                let file = name == "bytes_of" && a.label == "file";
                if &a.label != l && !file {
                    self.report("wrong_label", a.label_pos, &[("label", &a.label), ("expected", l), ("signature", sig)]);
                    return;
                }
            } else if bare_name(&a.expr) != Some(l.as_str()) {
                self.report("wrong_label.missing", a.label_pos, &[("expected", l), ("signature", sig)]);
                return;
            }
        }
    }

    /// Arguments of a function with fixed parameter types.
    #[allow(clippy::too_many_arguments)]
    fn fixed_args(
        &mut self,
        name: &str,
        pos: Pos,
        params: &[(Mode, Type)],
        args: &[Arg],
        sig: &str,
        texts: &[String],
        labels: &[String],
    ) {
        if args.len() != params.len() {
            let (n, m) = (count(params.len()), count(args.len()));
            self.report("wrong_arity", pos, &[("name", name), ("args_n", &n), ("args_m", &m), ("signature", sig)]);
            for a in args {
                self.expr(&a.expr, None, Ex { slice_ok: true, handle_ok: true, ..Ex::default() });
            }
            return;
        }
        self.check_labels(args, labels, sig, name);
        for (k, (arg, (pmode, pty))) in args.iter().zip(params).enumerate() {
            // `and(less(index, length(values: V)), ...)` guards its second
            // argument, and `or` its second where the first is false
            // (SPEC.md section 7.3).
            let mark = self.proofs.len();
            if k == 1 && matches!(name, "and" | "or") {
                let facts = args.first().map(|a| self.facts(&a.expr, name == "and")).unwrap_or_default();
                self.proofs.extend(facts);
            }
            self.mode_check(arg, *pmode, k + 1, name);
            let text = texts.get(k).map_or("", String::as_str);
            let want = Want::Arg { callee: name, index: k + 1, signature: sig, text };
            match pmode {
                Mode::Edit => self.edit_arg(arg, pty, want),
                Mode::Sink => self.sink_arg(arg, pty, want),
                Mode::View if whole_array(&arg.expr) && pty.slice_elem().is_some() => {
                    // An array passed whole where a slice is expected
                    // (SPEC.md section 7.3).
                    let ex = Ex { slice_ok: true, ..Ex::default() };
                    let t = self.expr(&arg.expr, Some(pty), ex);
                    if !t.widens_to(pty) && !array_of(&t, pty) {
                        self.mismatch(&t, pty, &want, arg.expr.pos);
                    }
                }
                Mode::View => {
                    let ex = Ex { slice_ok: true, ..Ex::default() };
                    self.value(&arg.expr, pty, want, ex);
                }
            }
            self.proofs.truncate(mark);
        }
        self.exclusive(args);
    }

    /// The queue built-ins (SPEC.md section 9.7) and the table built-ins
    /// (section 9.10): their result and error choice. `queue of T` and
    /// `table of T` take T from the handle the call is given, or for
    /// `queue_create` and `table_create`, from the type expected.
    fn queue_call(&mut self, callee: &Path, s: Special, args: &[Arg], expected: Option<&Type>) -> (Type, Option<usize>) {
        let name = callee.text.as_str();
        let sig = signature(&callee.root);
        let labels = crate::builtins::labels(&callee.root);
        let error_choice = |choice: &str| if let Some(Type::Enum(e)) = builtin_type(choice) { Some(e) } else { None };
        let table = matches!(s, Special::TableCreate | Special::TablePut | Special::TableFind | Special::TableRelease);
        let fits = |t: &Type| if table { matches!(t, Type::Table(_)) } else { matches!(t, Type::Queue(_)) };
        if matches!(s, Special::QueueCreate | Special::TableCreate) {
            self.fixed_args(name, callee.root_pos, &[(Mode::View, U64)], args, &sig, &[], &labels);
            let result = match expected {
                Some(t) if fits(t) => t.clone(),
                Some(Type::Unknown) => Type::Unknown,
                _ => {
                    let code = if table { "no_type_context.table" } else { "no_type_context.queue" };
                    self.report(code, callee.root_pos, &[]);
                    Type::Unknown
                }
            };
            return (result, error_choice("memory_error"));
        }
        // The queue's own type, if the first argument is a queue variable;
        // anything else is checked against no type, then reported below.
        let queue = match args.first().map(|a| &a.expr.kind) {
            Some(ExprKind::Path(p)) if p.parts.is_empty() => self
                .visible(&p.root)
                .and_then(|i| self.locals.get(i))
                .map(|l| l.ty.clone())
                .filter(|t| fits(t))
                .unwrap_or(Type::Unknown),
            _ => Type::Unknown,
        };
        let message = if let Type::Queue(t) | Type::Table(t) = &queue { (**t).clone() } else { Type::Unknown };
        let mode = if matches!(s, Special::QueueRelease | Special::TableRelease) { Mode::Sink } else { Mode::Edit };
        let mut params = vec![(mode, queue.clone())];
        if matches!(s, Special::TablePut | Special::TableFind) {
            params.push((Mode::View, Type::Slice(Rc::new(Type::Int(IntK::U8)))));
        }
        if matches!(s, Special::QueueSend | Special::TablePut) {
            params.push((Mode::View, message.clone()));
        }
        self.fixed_args(name, callee.root_pos, &params, args, &sig, &[], &labels);
        if queue.unknown() && args.len() == params.len() {
            if let Some(first) = args.first() {
                let t = self.an.ty.get(first.expr.id).cloned().unwrap_or(Type::Unknown);
                if !t.unknown() && !fits(&t) {
                    let actual = self.show(&t);
                    let expected = if table { "a table" } else { "a queue" };
                    self.report(
                        "type_mismatch.argument",
                        first.expr.pos,
                        &[("i", "1"), ("name", name), ("expected", expected), ("actual", &actual), ("signature", &sig)],
                    );
                }
            }
        }
        match s {
            Special::QueueSend => (Type::Void, error_choice("queue_error")),
            Special::TablePut => (Type::Void, error_choice("memory_error")),
            Special::QueueReceive | Special::TableFind if message.unknown() => (Type::Unknown, None),
            Special::QueueReceive | Special::TableFind => (Type::Optional(Rc::new(message)), None),
            Special::QueueRelease
            | Special::QueueCreate
            | Special::TableRelease
            | Special::TableCreate
            | Special::Print
            | Special::Trap
            | Special::Len
            | Special::Fill
            | Special::BytesOf
            | Special::IsSome
            | Special::SwapElems
            | Special::RegionTake
            | Special::ListCreate
            | Special::ListAdd
            | Special::ListLength
            | Special::ListShorten => (Type::Void, None),
        }
    }

    /// The list built-ins (SPEC.md section 9.11): their result and error
    /// choice. `list of T` takes T from the list the call is given, or for
    /// `list_create`, from the `mutable` it initializes.
    fn list_call(&mut self, callee: &Path, s: Special, args: &[Arg], expected: Option<&Type>) -> (Type, Option<usize>) {
        let name = callee.text.as_str();
        let sig = signature(&callee.root);
        let labels = crate::builtins::labels(&callee.root);
        let memory_error = if let Some(Type::Enum(e)) = builtin_type("memory_error") { Some(e) } else { None };
        if s == Special::ListCreate {
            let params = [(Mode::Edit, Type::Handle(HandleK::Region))];
            self.fixed_args(name, callee.root_pos, &params, args, &sig, &[], &labels);
            let result = match expected {
                Some(t @ Type::List(_)) if self.listing => t.clone(),
                Some(Type::Unknown) if self.listing => Type::Unknown,
                _ => {
                    self.report("slice_position.list_create", callee.root_pos, &[]);
                    Type::Unknown
                }
            };
            return (result, None);
        }
        let list = args.first().map_or(Type::Unknown, |a| self.list_of(&a.expr));
        let value = if let Type::List(t) = &list { (**t).clone() } else { Type::Unknown };
        let mode = if s == Special::ListLength { Mode::View } else { Mode::Edit };
        let mut params = vec![(mode, list.clone())];
        if s == Special::ListAdd {
            params.push((Mode::View, value));
        } else if s == Special::ListShorten {
            params.push((Mode::View, U64));
        }
        self.fixed_args(name, callee.root_pos, &params, args, &sig, &[], &labels);
        if list.unknown() && args.len() == params.len() {
            if let Some(first) = args.first() {
                let t = self.an.ty.get(first.expr.id).cloned().unwrap_or(Type::Unknown);
                if !t.unknown() && !matches!(t, Type::List(_)) {
                    let actual = self.show(&t);
                    self.report(
                        "type_mismatch.argument",
                        first.expr.pos,
                        &[("i", "1"), ("name", name), ("expected", "a list"), ("actual", &actual), ("signature", &sig)],
                    );
                }
            }
        }
        if s == Special::ListAdd {
            (Type::Void, memory_error)
        } else if s == Special::ListLength {
            (U64, None)
        } else {
            (Type::Void, None)
        }
    }

    /// The type of a list argument, when it is a list variable or
    /// parameter, or a list field of a struct one (SPEC.md section 9.11);
    /// otherwise unknown, and the argument is checked against no type.
    fn list_of(&self, e: &Expr) -> Type {
        let ExprKind::Path(p) = &e.kind else { return Type::Unknown };
        let Some(mut t) = self.visible(&p.root).and_then(|i| self.locals.get(i)).map(|l| l.ty.clone()) else {
            return Type::Unknown;
        };
        for part in &p.parts {
            let (PathPart::Field { name, .. }, Type::Struct(id)) = (part, &t) else { return Type::Unknown };
            let Some(field) = self.p.structs.get(*id).and_then(|s| s.fields.iter().find(|f| &f.0 == name)) else {
                return Type::Unknown;
            };
            t = field.1.clone();
        }
        if matches!(t, Type::List(_)) { t } else { Type::Unknown }
    }

    /// The local an argument's path starts with, if it is a path.
    fn arg_root(&self, arg: &Arg) -> Option<String> {
        match &arg.expr.kind {
            ExprKind::Path(p) if self.visible(&p.root).is_some() => Some(p.root.clone()),
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_)
            | ExprKind::Call { .. }
            | ExprKind::Struct { .. } => None,
        }
    }

    /// A `view` argument that is a field or element of a variable, not an
    /// array or a slice and holding none: it is copied before the call
    /// starts, so it takes no part in exclusive access (SPEC.md section
    /// 7.2). An array may be passed as a slice of it, so it is never one.
    fn copied_part(&self, arg: &Arg) -> bool {
        let ExprKind::Path(p) = &arg.expr.kind else { return false };
        let parts = !p.parts.is_empty() && p.parts.iter().all(|part| !matches!(part, PathPart::Slice { .. }));
        let lent = self.an.ty.get(arg.expr.id).is_none_or(|t| matches!(t, Type::Slice(_) | Type::Array(..) | Type::List(_)) || self.holds_slice(t));
        arg.mode == Mode::View && parts && !lent
    }

    /// An argument with no mode that is a slice field of a struct that
    /// holds slices, or a slice of one, where the field isn't `edit`: no
    /// call can change what it views, so it may go beside `edit` of the
    /// struct (SPEC.md section 5.4).
    fn viewed_field(&self, arg: &Arg) -> bool {
        let ExprKind::Path(p) = &arg.expr.kind else { return false };
        let Some(PathPart::Field { name, .. }) = p.parts.first() else { return false };
        if arg.mode != Mode::View || p.parts.iter().skip(1).any(|part| !matches!(part, PathPart::Slice { .. })) {
            return false;
        }
        let Some(local) = self.visible(&p.root).and_then(|i| self.locals.get(i)) else { return false };
        let Type::Struct(id) = local.ty else { return false };
        let Some(info) = self.p.structs.get(id) else { return false };
        let Some(k) = info.fields.iter().position(|f| &f.0 == name) else { return false };
        info.holder && matches!(info.fields.get(k), Some((_, Type::Slice(_) | Type::List(_)))) && !info.edit.get(k).copied().unwrap_or(true)
    }

    fn exclusive(&mut self, args: &[Arg]) {
        let roots: Vec<(&Arg, Option<String>)> = args.iter().map(|a| (a, self.arg_root(a))).collect();
        let mut clashes = Vec::new();
        for (j, (arg_j, root_j)) in roots.iter().enumerate().skip(1) {
            let Some(rj) = root_j else { continue };
            let clash = roots.iter().take(j).any(|(arg_i, root_i)| {
                root_i.as_ref() == Some(rj)
                    && (arg_i.mode != Mode::View || arg_j.mode != Mode::View)
                    && overlap(arg_i, arg_j)
                    && !self.copied_part(arg_i)
                    && !self.copied_part(arg_j)
                    && !self.viewed_field(arg_i)
                    && !self.viewed_field(arg_j)
            });
            if clash {
                clashes.push((rj.clone(), arg_j.pos));
            }
        }
        for (rj, pos) in clashes {
            self.report("exclusive_access", pos, &[("root", &rj)]);
        }
    }

    /// An `edit` argument: a place of exactly the parameter's type.
    fn edit_arg(&mut self, arg: &Arg, pty: &Type, want: Want) {
        let slice_ok = true;
        let ExprKind::Path(path) = &arg.expr.kind else {
            self.report("not_a_place.edit", arg.expr.pos, &[]);
            self.expr(&arg.expr, Some(pty), Ex::default());
            return;
        };
        let place = self.visible(&path.root).filter(|&i| {
            self.locals.get(i).is_some_and(|l| matches!(l.kind, LocalKind::Var | LocalKind::Param(Mode::Edit)))
        });
        match place {
            None => self.report("not_a_place.edit", arg.expr.pos, &[]),
            Some(i) => {
                self.named_slice_root(i, arg.expr.pos);
                let t = self.locals.get(i).map(|l| l.ty.clone()).unwrap_or(Type::Unknown);
                self.view_change(&t, path, false);
            }
        }
        let t = self.expr(&arg.expr, Some(pty), Ex { slice_ok, handle_ok: true, ..Ex::default() });
        if let Some(local) = place.and_then(|i| self.local_mut(i, arg.expr.pos)) {
            local.changed = true;
        }
        if t != *pty && !t.unknown() && !pty.unknown() && !array_of(&t, pty) {
            self.mismatch_exact(&t, pty, want, arg.expr.pos);
        }
    }

    fn mismatch_exact(&mut self, t: &Type, pty: &Type, want: Want, pos: Pos) {
        if let Want::Arg { callee, index, signature, .. } = want {
            let (a, d) = (self.show(t), self.show(pty));
            let i = index.to_string();
            self.report(
                "type_mismatch.argument",
                pos,
                &[("i", &i), ("name", callee), ("expected", &d), ("actual", &a), ("signature", signature)],
            );
        }
    }

    /// A `sink` argument: a plain handle variable.
    fn sink_arg(&mut self, arg: &Arg, pty: &Type, want: Want) {
        let local = match &arg.expr.kind {
            ExprKind::Path(p) if p.parts.is_empty() => {
                // An edit handle parameter is only borrowed: the caller
                // still owns it, so it can't be consumed here.
                self.visible(&p.root).filter(|&i| {
                    self.locals
                        .get(i)
                        .is_some_and(|l| l.ty.is_handle() && matches!(l.kind, LocalKind::Var | LocalKind::Param(Mode::Sink)))
                })
            }
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_)
            | ExprKind::Call { .. }
            | ExprKind::Struct { .. } => None,
        };
        if local.is_none() {
            self.report("not_a_place.sink", arg.expr.pos, &[]);
        }
        let t = self.expr(&arg.expr, Some(pty), Ex { handle_ok: true, ..Ex::default() });
        if let Some(local) = local.and_then(|i| self.local_mut(i, arg.expr.pos)) {
            local.changed = true;
        }
        if t != *pty && !t.unknown() && !pty.unknown() && !array_of(&t, pty) {
            self.mismatch_exact(&t, pty, want, arg.expr.pos);
        }
    }

    fn no_modes(&mut self, args: &[Arg], name: &str) {
        for (k, a) in args.iter().enumerate() {
            if a.mode != Mode::View {
                self.mode_check(a, Mode::View, k + 1, name);
            }
        }
    }

    /// An operation whose arguments share one type (SPEC.md sections 5.2
    /// and 6).
    fn shared(&mut self, e: &Expr, name: &str, op: Shared, args: &[Arg], expected: Option<&Type>) -> Type {
        let sig = signature(name);
        let pos = match &e.kind {
            ExprKind::Call { callee, .. } => callee.root_pos,
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_)
            | ExprKind::Struct { .. } => e.pos,
        };
        let failed = |op: Shared| match op.result {
            SharedResult::Void => Type::Void,
            SharedResult::Bool => Type::Bool,
            SharedResult::Same => Type::Unknown,
        };
        // A wrong argument takes the call's type away, but a void operation
        // stays void, so it is never a thrown-away result (SPEC.md section 6).
        let no_type = |op: Shared| if op.result == SharedResult::Void { Type::Void } else { Type::Unknown };
        if args.len() != op.arity {
            let (n, m) = (count(op.arity), count(args.len()));
            self.report("wrong_arity", pos, &[("name", name), ("args_n", &n), ("args_m", &m), ("signature", &sig)]);
            for a in args {
                self.expr(&a.expr, None, Ex::default());
            }
            return failed(op);
        }
        self.check_labels(args, &crate::builtins::labels(name), &sig, name);
        self.no_modes(args, name);
        let mut types: Vec<Option<Type>> = vec![None; args.len()];
        // Each string argument: its argument number from 0, and the string.
        let mut strings: Vec<(usize, &Expr)> = Vec::new();
        for (k, (a, slot)) in args.iter().zip(types.iter_mut()).enumerate() {
            if let ExprKind::Str(_) = a.expr.kind {
                strings.push((k, &a.expr));
                self.an.ty.insert(a.expr.id, Type::Unknown);
                *slot = Some(Type::Unknown);
            }
        }
        let hint = match expected {
            Some(t) if op.result == SharedResult::Same && op.group.accepts(t) => Some(t.clone()),
            _ => None,
        };
        let first = args.iter().zip(&types).position(|(a, t)| t.is_none() && !untyped(&a.expr));
        let shared = match first.and_then(|k| args.get(k).map(|a| (k, &a.expr))) {
            Some((k, value)) => {
                // An operation's argument always has a context, so `none`,
                // `fill` and array literals are a type_mismatch here, never
                // no_type_context (SPEC.md section 6).
                let context = match &hint {
                    None if needs_context(value) => Some(Type::Int(IntK::I64)),
                    h => h.clone(),
                };
                let t = self.expr(value, context.as_ref(), Ex { slice_ok: true, ..Ex::default() });
                if let Some(slot) = types.get_mut(k) {
                    *slot = Some(t.clone());
                }
                // The argument that sets the shared type is checked against
                // the operation's group first, at its own position.
                let data = op.group == Group::Equatable && self.has_data(&t);
                if !t.unknown() && (!op.group.accepts(&t) || data) {
                    let actual = self.show(&t);
                    if op.group == Group::Equatable && (data || matches!(t, Type::Array(..) | Type::Struct(_) | Type::Optional(_))) {
                        self.report("type_mismatch.not_comparable", value.pos, &[("name", name), ("actual", &actual)]);
                    } else {
                        let i = (k + 1).to_string();
                        self.report(
                            "type_mismatch.argument",
                            value.pos,
                            &[("i", &i), ("name", name), ("expected", op.group.phrase()), ("actual", &actual), ("signature", &sig)],
                        );
                    }
                    for (a, slot) in args.iter().zip(&types) {
                        if slot.is_none() {
                            self.expr(&a.expr, Some(&Type::Unknown), Ex { slice_ok: true, ..Ex::default() });
                        }
                    }
                    for &(j, text) in &strings {
                        let expected = if j == 0 { op.group.phrase().to_string() } else { actual.clone() };
                        let i = (j + 1).to_string();
                        self.report("type_mismatch.string_argument", text.pos, &[("i", &i), ("name", name), ("expected", &expected)]);
                    }
                    // SPEC.md section 6: the call then has no type.
                    return no_type(op);
                }
                Some(t)
            }
            // All literals and no expected type: the first one's default
            // type is the shared type (SPEC.md section 5.2).
            None => hint.or_else(|| args.first().and_then(|a| default_of(&a.expr))),
        };
        for (a, slot) in args.iter().zip(types.iter_mut()) {
            if slot.is_none() {
                *slot = Some(self.expr(&a.expr, shared.as_ref(), Ex { slice_ok: true, ..Ex::default() }));
            }
        }
        // A string argument: ${expected} is the group for argument 1, and
        // argument 1's type for later ones (MESSAGES.md section 3).
        for &(k, text) in &strings {
            let expected = match &shared {
                Some(s) if k > 0 && !s.unknown() => self.show(s),
                _ => op.group.phrase().to_string(),
            };
            let i = (k + 1).to_string();
            self.report("type_mismatch.string_argument", text.pos, &[("i", &i), ("name", name), ("expected", &expected)]);
        }
        let types: Vec<Type> = types.into_iter().map(|t| t.unwrap_or(Type::Unknown)).collect();
        // With every argument untyped, the call has the shared type, even
        // when an untyped argument failed and so has no type of its own.
        let t1 = match (first, &shared) {
            (None, Some(s)) => s.clone(),
            _ => types.first().cloned().unwrap_or(Type::Unknown),
        };
        if t1.unknown() {
            return failed(op);
        }
        let first_pos = args.first().map_or(pos, |a| a.expr.pos);
        let data = op.group == Group::Equatable && self.has_data(&t1);
        if !op.group.accepts(&t1) || data {
            let actual = self.show(&t1);
            if op.group == Group::Equatable && (data || matches!(t1, Type::Array(..) | Type::Struct(_) | Type::Optional(_))) {
                self.report("type_mismatch.not_comparable", first_pos, &[("name", name), ("actual", &actual)]);
            } else {
                self.report(
                    "type_mismatch.argument",
                    first_pos,
                    &[("i", "1"), ("name", name), ("expected", op.group.phrase()), ("actual", &actual), ("signature", &sig)],
                );
            }
            return no_type(op);
        }
        for (k, (t, a)) in types.iter().zip(args).enumerate().skip(1) {
            if *t != t1 && !t.unknown() {
                let (actual, x, xb) = (self.show(t), self.show(&t1), self.bare(&t1));
                let i = (k + 1).to_string();
                self.report(
                    "type_mismatch.operands",
                    a.expr.pos,
                    &[("i", &i), ("name", name), ("actual", &actual), ("expected", &x), ("expected_bare", &xb)],
                );
            }
        }
        self.an.operand.insert(e.id, t1.clone());
        match op.result {
            SharedResult::Same => t1,
            SharedResult::Bool => Type::Bool,
            SharedResult::Void => Type::Void,
        }
    }

    fn special(&mut self, e: &Expr, name: &str, s: Special, args: &[Arg], expected: Option<&Type>) -> Type {
        let sig = signature(name);
        let pos = e.pos;
        let arity = crate::builtins::special_arity(s);
        if args.len() != arity {
            let (n, m) = (count(arity), count(args.len()));
            self.report("wrong_arity", pos, &[("name", name), ("args_n", &n), ("args_m", &m), ("signature", &sig)]);
            for a in args {
                if !matches!(a.expr.kind, ExprKind::Str(_)) {
                    self.expr(&a.expr, None, Ex { slice_ok: true, ..Ex::default() });
                }
            }
            return match s {
                Special::Print | Special::Trap | Special::SwapElems => Type::Void,
                Special::IsSome => Type::Bool,
                Special::Len => U64,
                Special::Fill
                | Special::BytesOf
                | Special::RegionTake
                | Special::QueueCreate
                | Special::QueueSend
                | Special::QueueReceive
                | Special::QueueRelease
                | Special::TableCreate
                | Special::TablePut
                | Special::TableFind
                | Special::TableRelease
                | Special::ListCreate
                | Special::ListAdd
                | Special::ListLength
                | Special::ListShorten => Type::Unknown,
            };
        }
        self.check_labels(args, &crate::builtins::labels(name), &sig, name);
        let Some(arg) = args.first() else {
            // The arity check above saw at least one argument.
            self.bug(pos);
            return Type::Unknown;
        };
        if !matches!(s, Special::Print | Special::Trap | Special::BytesOf) {
            for (k, a) in args.iter().enumerate() {
                if let ExprKind::Str(_) = a.expr.kind {
                    let expected = match (s, k) {
                        (Special::Len | Special::SwapElems, 0) => "an array or slice",
                        (Special::IsSome, _) => "an optional",
                        (Special::Fill, _) => "a value",
                        _ => "`u64`",
                    };
                    let i = (k + 1).to_string();
                    self.report("type_mismatch.string_argument", a.expr.pos, &[("i", &i), ("name", name), ("expected", expected)]);
                    self.an.ty.insert(a.expr.id, Type::Unknown);
                    return match s {
                        Special::SwapElems => Type::Void,
                        Special::IsSome => Type::Bool,
                        Special::Len => U64,
                        Special::Print
                        | Special::Trap
                        | Special::Fill
                        | Special::BytesOf
                        | Special::RegionTake
                        | Special::QueueCreate
                        | Special::QueueSend
                        | Special::QueueReceive
                        | Special::QueueRelease
                | Special::TableCreate
                | Special::TablePut
                | Special::TableFind
                | Special::TableRelease
                | Special::ListCreate
                | Special::ListAdd
                | Special::ListLength
                | Special::ListShorten => Type::Unknown,
                    };
                }
            }
        }
        let argument_error = |fx: &mut Self, expected: &str, t: &Type| {
            if !t.unknown() {
                let actual = fx.show(t);
                fx.report(
                    "type_mismatch.argument",
                    arg.expr.pos,
                    &[("i", "1"), ("name", name), ("expected", expected), ("actual", &actual), ("signature", &sig)],
                );
            }
        };
        match s {
            // checked with the fixed built-ins, in `call`
            Special::RegionTake
            | Special::QueueCreate
            | Special::QueueSend
            | Special::QueueReceive
            | Special::QueueRelease
            | Special::TableCreate
            | Special::TablePut
            | Special::TableFind
            | Special::TableRelease
            | Special::ListCreate
            | Special::ListAdd
            | Special::ListLength
            | Special::ListShorten => {
                self.bug(pos);
                Type::Unknown
            }
            Special::Print => {
                self.no_modes(args, name);
                if let ExprKind::Str(_) = arg.expr.kind {
                    self.an.ty.insert(arg.expr.id, Type::Str);
                } else {
                    let t = self.expr(&arg.expr, NOT_A_NUMBER, Ex { slice_ok: true, ..Ex::default() });
                    if !t.unknown() {
                        let actual = self.show(&t);
                        self.report("type_mismatch.print_argument", arg.expr.pos, &[("actual", &actual)]);
                    }
                }
                Type::Void
            }
            Special::Trap => {
                // a string, and nothing else (SPEC.md section 6)
                self.no_modes(args, name);
                if let ExprKind::Str(_) = arg.expr.kind {
                    self.an.ty.insert(arg.expr.id, Type::Str);
                } else {
                    let t = self.expr(&arg.expr, NOT_A_NUMBER, Ex { slice_ok: true, ..Ex::default() });
                    argument_error(self, "a string", &t);
                }
                Type::Void
            }
            Special::BytesOf => {
                self.no_modes(args, name);
                if let ExprKind::Str(text) = &arg.expr.kind {
                    self.an.ty.insert(arg.expr.id, Type::Str);
                    if arg.label == "file" && !self.data_file_read(&arg.expr) {
                        return Type::Unknown;
                    }
                    let n = text.len() as u64;
                    if n == 0 {
                        self.report("bad_array_size", arg.expr.pos, &[("text", "0")]);
                        return Type::Unknown;
                    }
                    Type::Array(n, Rc::new(Type::Int(IntK::U8)))
                } else {
                    let t = self.expr(&arg.expr, NOT_A_NUMBER, Ex { slice_ok: true, ..Ex::default() });
                    argument_error(self, "a string", &t);
                    Type::Unknown
                }
            }
            Special::Len => {
                self.no_modes(args, name);
                let t = self.expr(&arg.expr, NOT_A_NUMBER, Ex { slice_ok: true, ..Ex::default() });
                if !matches!(t, Type::Array(..) | Type::Slice(_)) {
                    argument_error(self, "an array or slice", &t);
                }
                U64
            }
            Special::IsSome => {
                self.no_modes(args, name);
                let t = self.expr(&arg.expr, NOT_A_NUMBER, Ex { slice_ok: true, ..Ex::default() });
                if !matches!(t, Type::Optional(_)) {
                    argument_error(self, "an optional", &t);
                }
                Type::Bool
            }
            Special::Fill => {
                self.no_modes(args, name);
                match expected {
                    Some(t @ Type::Array(_, elem)) => {
                        let elem = (**elem).clone();
                        self.value(&arg.expr, &elem, Want::Other, Ex { slice_ok: true, ..Ex::default() });
                        t.clone()
                    }
                    Some(Type::Unknown) => {
                        self.expr(&arg.expr, Some(&Type::Unknown), Ex::default());
                        Type::Unknown
                    }
                    Some(_) => {
                        self.expr(&arg.expr, None, Ex::default());
                        Type::FillLit
                    }
                    None => {
                        self.report("no_type_context", pos, &[("what", "`fill`")]);
                        self.expr(&arg.expr, None, Ex::default());
                        Type::Unknown
                    }
                }
            }
            Special::SwapElems => {
                self.mode_check(arg, Mode::Edit, 1, name);
                let ExprKind::Path(path) = &arg.expr.kind else {
                    self.report("not_a_place.edit", arg.expr.pos, &[]);
                    self.expr(&arg.expr, None, Ex::default());
                    self.swap_indexes(args, &sig);
                    return Type::Void;
                };
                let place = self.visible(&path.root).filter(|&i| {
                    self.locals.get(i).is_some_and(|l| matches!(l.kind, LocalKind::Var | LocalKind::Param(Mode::Edit)))
                });
                if place.is_none() {
                    self.report("not_a_place.edit", arg.expr.pos, &[]);
                }
                let t = self.expr(&arg.expr, NOT_A_NUMBER, Ex { slice_ok: true, ..Ex::default() });
                if let Some(local) = place.and_then(|i| self.local_mut(i, arg.expr.pos)) {
                    local.changed = true;
                }
                if !matches!(t, Type::Array(..) | Type::Slice(_)) {
                    argument_error(self, "an array or slice", &t);
                }
                self.swap_indexes(args, &sig);
                self.exclusive(args);
                Type::Void
            }
        }
    }

    fn swap_indexes(&mut self, args: &[Arg], sig: &str) {
        for (k, arg) in args.iter().enumerate().skip(1).take(2) {
            self.mode_check(arg, Mode::View, k + 1, "swap_elements");
            let want = Want::Arg { callee: "swap_elements", index: k + 1, signature: sig, text: "" };
            self.value(&arg.expr, &U64, want, Ex { slice_ok: true, ..Ex::default() });
        }
    }

    // ----- statements -----

    fn block(&mut self, b: &Block) -> Result<bool> {
        self.scopes.push(Vec::new());
        let r = self.statements(b);
        self.scopes.pop();
        r
    }

    /// A block's statements: whether the block ends. What a guard proves
    /// lasts to the end of the block (SPEC.md section 7.3).
    fn statements(&mut self, b: &Block) -> Result<bool> {
        let mark = self.proofs.len();
        let mut ends = Ok(false);
        for s in &b.statements {
            if matches!(ends, Ok(true)) {
                ends = err("unreachable_code", s.pos, &[]);
            }
            if ends.is_err() {
                break;
            }
            ends = self.statement(s);
        }
        self.proofs.truncate(mark);
        ends
    }

    /// A handler's `failure`, when it uses it and the value can fail.
    fn else_binding(&mut self, oc: &ElseClause, fails: Option<usize>, _callee: &str) -> Option<usize> {
        let err_enum = fails?;
        match &oc.binding {
            Binding::None => None,
            // `failure`, a keyword: it can't clash with a name, and a nested
            // handler's hides the outer one (SPEC.md section 8.3).
            Binding::Name(name, pos) => {
                let t = Type::Enum(err_enum);
                let text = self.bare(&t);
                Some(self.add_local(name, *pos, LocalKind::Binding, t, text))
            }
        }
    }

    /// The handler on a `let`, `mutable`, `set`, `_ =` or `return` value
    /// (SPEC.md section 8.3): what it handles, and the local `failure`
    /// names in it. `want` is the type the value must have, if any, and
    /// `why` what it is for.
    fn handled(&mut self, s: &Statement, value: &Expr, oc: &ElseClause, got: &Type, want: Option<&Type>, why: Want) -> Option<usize> {
        let fails = self.failing.get(value.id).copied();
        if std::mem::take(&mut self.index_handled) {
            self.an.else_kind.insert(s.id, ElseKind::Index);
            if let Some(t) = want.filter(|t| !got.widens_to(t)) {
                self.mismatch(got, t, &why, value.pos);
            }
            self.no_failure(oc);
            return None;
        }
        if fails.is_some() {
            self.an.else_kind.insert(s.id, ElseKind::Fallible);
            if let Some(t) = want.filter(|t| !got.widens_to(t)) {
                self.mismatch(got, t, &why, value.pos);
            }
            return self.else_binding(oc, fails, &Self::callee_text(value));
        }
        if let Type::Optional(inner) = got {
            self.an.else_kind.insert(s.id, ElseKind::Optional);
            if let Some(t) = want.filter(|t| !inner.widens_to(t)) {
                self.mismatch(inner, t, &why, value.pos);
            }
            if let Binding::Name(_, at) = &oc.binding {
                self.report("bad_else.binding_on_optional", *at, &[]);
            }
        } else if !got.unknown() {
            self.report("bad_else.not_fallible", oc.pos, &[]);
            if let Some(t) = want.filter(|t| !got.widens_to(t)) {
                self.mismatch(got, t, &why, value.pos);
            }
        }
        None
    }

    /// An index handler has no error value: `failure` there is an error.
    fn no_failure(&mut self, oc: &ElseClause) {
        if let Binding::Name(_, at) = &oc.binding {
            self.report("bad_else.binding_on_index", *at, &[]);
        }
    }

    fn else_block(&mut self, oc: &ElseClause, binding: Option<usize>) -> Result<()> {
        self.scopes.push(Vec::new());
        if let Some(b) = binding {
            self.bring_into_scope(b);
        }
        let ends = self.statements(&oc.block);
        self.scopes.pop();
        if !ends? {
            return err("else_not_ending", oc.block.close, &[]);
        }
        Ok(())
    }

    fn callee_text(e: &Expr) -> String {
        match &e.kind {
            ExprKind::Call { callee, .. } | ExprKind::Struct { name: callee, .. } => callee.text.clone(),
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_) => e.text.clone(),
        }
    }

    fn statement(&mut self, s: &Statement) -> Result<bool> {
        let top = Ex { top: true, ..Ex::default() };
        match &s.kind {
            StatementKind::Declare { mutable, name, name_pos, ty, init, otherwise } => {
                self.name_check(name, *name_pos, "variable");
                // `mutable samples: slice of f32 = region_take(...)` (SPEC.md section 9.6)
                let taking = *mutable && matches!(ty.kind, TypeExprKind::Slice(_)) && is_region_take(init);
                // `let window: slice of f32 = samples from 2 until 6;`
                // names a slice (SPEC.md section 7.3).
                let viewing = !*mutable && matches!(ty.kind, TypeExprKind::Slice(_));
                let place = if taking || viewing {
                    TypePlace::Param
                } else if *mutable {
                    TypePlace::Var
                } else {
                    TypePlace::Let
                };
                let t = self.type_of(ty, place, name);
                // `mutable names: list of u64 = list_create(edit memory);`
                // (SPEC.md section 9.11); a list is never copied.
                let listing = *mutable && matches!(t, Type::List(_)) && is_list_create(init);
                if *mutable && matches!(t, Type::List(_)) && !listing {
                    self.report("slice_position.list_copy", init.pos, &[]);
                }
                self.taking = taking;
                self.listing = listing;
                self.an.decl.insert(s.id, t.clone());
                self.declaring = Some(name.clone());
                let handle_var = *mutable && t.is_handle();
                let is_call = matches!(init.kind, ExprKind::Call { .. });
                if handle_var && !is_call {
                    self.report("handle_copy.source", init.pos, &[]);
                }
                let mut binding = None;
                match otherwise {
                    None => {
                        if handle_var && !is_call {
                            self.expr(init, Some(&t), Ex { handle_ok: true, ..top });
                        } else if viewing && whole_array(init) {
                            // a slice variable, or an array named whole, as
                            // a slice parameter takes it
                            let got = self.expr(init, Some(&t), Ex { slice_ok: true, ..top });
                            if !got.widens_to(&t) && !array_of(&got, &t) {
                                self.mismatch(&got, &t, &Want::Decl(name), init.pos);
                            }
                        } else {
                            self.value(init, &t, Want::Decl(name), Ex { slice_ok: viewing, view_ok: true, ..top });
                        }
                    }
                    Some(oc) => {
                        let ex = Ex { handled: true, handle_ok: handle_var && !is_call, slice_ok: viewing, ..top };
                        self.index_handled = false;
                        let got = self.expr(init, Some(&t), ex);
                        binding = self.handled(s, init, oc, &got, Some(&t), Want::Decl(name));
                    }
                }
                if handle_var && is_call {
                    // A call that returns something other than a handle.
                    let got = self.an.ty.get(init.id).cloned().unwrap_or(Type::Unknown);
                    if !got.is_handle() && (!got.unknown() || self.void_calls.contains(&init.id)) {
                        self.report("handle_copy.source", init.pos, &[]);
                    }
                }
                self.declaring = None;
                self.taking = false;
                self.listing = false;
                // A view is made where it is named (SPEC.md section 5.4).
                let made = matches!(init.kind, ExprKind::Struct { .. });
                if self.holds_slice(&t) && !made {
                    let shown = self.bare(&t);
                    self.report("slice_position.holder_copy", init.pos, &[("type", &shown)]);
                }
                let kind = if *mutable { LocalKind::Var } else { LocalKind::Let };
                // `let count: u64 = length(values: V);`, or any bound, stands
                // for its value in index proofs: neither can change (SPEC.md
                // section 7.3).
                let held = if *mutable || otherwise.is_some() || t != U64 { Vec::new() } else { self.bound("", init) };
                let local = self.add_local(name, *name_pos, kind, t, ty.text.clone());
                if !held.is_empty() {
                    self.bounds.insert(local, held);
                }
                if viewing {
                    if let Some(root) = view_root(init).and_then(|r| self.visible(r)) {
                        self.views.push((local, root));
                    }
                }
                if self.locals.get(local).is_some_and(|l| self.holds_slice(&l.ty)) {
                    self.view_roots(local, init);
                }
                // `let inside: bool = less(index, count);` keeps what the
                // condition says, for wherever `inside` is read.
                if !*mutable && otherwise.is_none() && self.locals.get(local).is_some_and(|l| l.ty == Type::Bool) {
                    let held = (self.facts(init, true), self.facts(init, false));
                    if !held.0.is_empty() || !held.1.is_empty() {
                        self.held.insert(local, held);
                    }
                }
                self.flush()?;
                if let Some(oc) = otherwise {
                    self.else_block(oc, binding)?;
                }
                self.bring_into_scope(local);
                Ok(false)
            }
            StatementKind::Assign { target, eq_pos, value, otherwise } => {
                self.index_handled = false;
                let t = self.target(target, otherwise.is_some());
                // A handler is the target's last index's when nothing proves
                // it (SPEC.md section 7.3), and the value's otherwise, by the
                // rules of a `let` (section 8.3).
                let on_target = std::mem::take(&mut self.index_handled);
                if t.is_handle() {
                    self.report("handle_copy", *eq_pos, &[("name", &target.root)]);
                }
                let why = Want::Assign(&target.text);
                let mut binding = None;
                match otherwise {
                    Some(oc) if !on_target => {
                        let got = self.expr(value, Some(&t), Ex { handled: true, ..top });
                        binding = self.handled(s, value, oc, &got, Some(&t), why);
                    }
                    Some(oc) => {
                        self.value(value, &t, why, Ex { set_index: true, ..top });
                        self.an.else_kind.insert(s.id, ElseKind::Target);
                        self.no_failure(oc);
                    }
                    None => {
                        self.value(value, &t, why, top);
                    }
                }
                self.flush()?;
                if let Some(oc) = otherwise {
                    self.else_block(oc, binding)?;
                    // a dropped write says so (SPEC.md section 8.3)
                    if let [only] = oc.block.statements.as_slice() {
                        if let StatementKind::Return { value: None, .. } = only.kind {
                            return err("silent_handler", only.pos, &[]);
                        }
                    }
                }
                Ok(false)
            }
            StatementKind::Discard { value, otherwise } => {
                let ex = Ex { discard: true, handled: otherwise.is_some(), ..top };
                self.index_handled = false;
                let got = self.expr(value, None, ex);
                let binding = match otherwise {
                    Some(oc) => self.handled(s, value, oc, &got, None, Want::Return),
                    None => None,
                };
                self.flush()?;
                if let Some(oc) = otherwise {
                    self.else_block(oc, binding)?;
                }
                Ok(false)
            }
            StatementKind::Call { call, otherwise } => {
                let t = self.expr(call, None, Ex { stmt: true, handled: otherwise.is_some(), ..top });
                // a call on a struct's name is a struct literal (SPEC.md section 8.2)
                let literal = matches!(call.kind, ExprKind::Struct { .. }) && !t.unknown();
                if literal {
                    self.report("unused_result", call.pos, &[("name", &Self::callee_text(call))]);
                }
                let mut binding = None;
                if let Some(oc) = otherwise {
                    let fails = self.failing.get(call.id).copied();
                    let known = self.an.call.contains(call.id) || literal;
                    if fails.is_some() {
                        self.an.else_kind.insert(s.id, ElseKind::Fallible);
                        binding = self.else_binding(oc, fails, &Self::callee_text(call));
                    } else if known {
                        self.report("bad_else.not_fallible", oc.pos, &[]);
                    }
                }
                self.flush()?;
                if let Some(oc) = otherwise {
                    self.else_block(oc, binding)?;
                    return Ok(false);
                }
                Ok(crate::builtins::is_leaving_call(call))
            }
            StatementKind::If { cond, then, otherwise } => {
                let (ends, after) = self.if_statement(cond, then, otherwise)?;
                // what the branch that reaches the end knows, the rest of
                // the block knows (SPEC.md section 7.3)
                self.proofs.extend(after);
                Ok(ends)
            }
            StatementKind::While { cond, body } => {
                self.value(cond, &Type::Bool, Want::Cond("while"), top);
                self.flush()?;
                self.loops += 1;
                self.block(body)?;
                self.loops -= 1;
                Ok(false)
            }
            StatementKind::For { name, name_pos, lo, hi: None, body } => {
                // `for value in values do` (SPEC.md section 8.4)
                self.name_check(name, *name_pos, "variable");
                let tv = self.expr(lo, None, Ex { slice_ok: true, ..top });
                let t = if let Type::Array(_, e) = &tv {
                    (**e).clone()
                } else if let Some(e) = tv.slice_elem() {
                    e.clone()
                } else {
                    if !tv.unknown() {
                        let a = self.show(&tv);
                        self.report("type_mismatch.for_values", lo.pos, &[("actual", &a)]);
                    }
                    Type::Unknown
                };
                self.an.decl.insert(s.id, t.clone());
                let text = self.bare(&t);
                let local = self.add_local(name, *name_pos, LocalKind::For, t, text);
                self.flush()?;
                self.scopes.push(vec![local]);
                self.loops += 1;
                let r = self.statements(body);
                self.loops -= 1;
                self.scopes.pop();
                r?;
                Ok(false)
            }
            StatementKind::For { name, name_pos, lo, hi: Some(hi), body } => {
                self.name_check(name, *name_pos, "variable");
                let (tl, th) = if !untyped(lo) {
                    let tl = self.expr(lo, None, top);
                    let hint = if tl.is_int() { Some(tl.clone()) } else { None };
                    (tl, self.expr(hi, hint.as_ref(), top))
                } else if !untyped(hi) {
                    let th = self.expr(hi, None, top);
                    let hint = if th.is_int() { Some(th.clone()) } else { None };
                    (self.expr(lo, hint.as_ref(), top), th)
                } else {
                    // A loop over literals counts, and counts are `u64`,
                    // unless a bound is written with `negate` (SPEC.md
                    // section 5.2).
                    let k = if has_negate(lo) || has_negate(hi) { IntK::I64 } else { IntK::U64 };
                    let both = Type::Int(k);
                    (self.expr(lo, Some(&both), top), self.expr(hi, Some(&both), top))
                };
                if !tl.unknown() && !tl.is_int() {
                    let a = self.show(&tl);
                    self.report("type_mismatch.for_range", lo.pos, &[("actual", &a)]);
                } else if !tl.unknown() && !th.unknown() && th != tl {
                    let a = self.show(&th);
                    self.report("type_mismatch.for_range", hi.pos, &[("actual", &a)]);
                }
                let t = if tl.is_int() { tl } else { Type::Unknown };
                self.an.decl.insert(s.id, t.clone());
                let text = self.bare(&t);
                let local = self.add_local(name, *name_pos, LocalKind::For, t, text);
                self.flush()?;
                self.scopes.push(vec![local]);
                // the loop's bound proves its variable in range (SPEC.md section 7.3)
                let mark = self.proofs.len();
                let proofs = self.bound(name, hi);
                self.proofs.extend(proofs);
                self.loops += 1;
                let r = self.statements(body);
                self.loops -= 1;
                self.proofs.truncate(mark);
                self.scopes.pop();
                r?;
                Ok(false)
            }
            StatementKind::Match { value, arms, else_arm, close } => self.match_statement(value, arms, else_arm, *close),
            StatementKind::Return { value: Some(v), otherwise: Some(oc) } => {
                let result = self.result.clone();
                if result == Type::Void {
                    self.report("type_mismatch.return_extra", s.pos, &[]);
                }
                if matches!(result, Type::Slice(_)) {
                    self.report("slice_position.result", v.pos, &[]);
                }
                let expected = if result == Type::Void { None } else { Some(&result) };
                self.index_handled = false;
                let got = self.expr(v, expected, Ex { handled: true, ..top });
                let binding = self.handled(s, v, oc, &got, expected, Want::Return);
                self.flush()?;
                self.else_block(oc, binding)?;
                Ok(true)
            }
            StatementKind::Return { value, .. } => {
                match (value, self.result.clone()) {
                    (None, Type::Void) => {}
                    (None, result) => {
                        let shown = self.show(&result);
                        self.report("type_mismatch.return_missing", s.pos, &[("type", &shown)]);
                    }
                    (Some(_), Type::Void) => self.report("type_mismatch.return_extra", s.pos, &[]),
                    (Some(v), result) => {
                        let plain_name = matches!(&v.kind, ExprKind::Path(p) if p.parts.is_empty()
                            && self.visible(&p.root).and_then(|i| self.locals.get(i))
                                .is_some_and(|l| l.kind != LocalKind::Param(Mode::Edit)));
                        let ex = Ex { handle_ok: result.is_handle() && plain_name, ..top };
                        if matches!(result, Type::Slice(_)) {
                            self.fixed_text(v);
                        } else {
                            self.value(v, &result, Want::Return, ex);
                        }
                        // Returning a handle consumes it, as `sink` does.
                        if let ExprKind::Path(p) = &v.kind {
                            if let (true, Some(i)) = (plain_name, self.visible(&p.root)) {
                                if let Some(local) = self.local_mut(i, v.pos).filter(|l| l.ty.is_handle()) {
                                    local.changed = true;
                                }
                            }
                        }
                    }
                }
                self.flush()?;
                Ok(true)
            }
            StatementKind::Fail(value) => {
                match self.fails {
                    None => {
                        self.report("type_mismatch.fail_outside", s.pos, &[]);
                        self.expr(value, None, top);
                    }
                    Some(e) => {
                        self.value(value, &Type::Enum(e), Want::Fail, top);
                    }
                }
                self.flush()?;
                Ok(true)
            }
            StatementKind::Break | StatementKind::Continue => {
                if self.loops == 0 {
                    let kw = if matches!(s.kind, StatementKind::Break) { "break" } else { "continue" };
                    self.report("break_outside", s.pos, &[("kw", kw)]);
                }
                self.flush()?;
                Ok(true)
            }
            StatementKind::Together(calls) => {
                self.together(s.pos, calls)?;
                Ok(false)
            }
        }
    }

    /// A `together` block (SPEC.md section 8.7): each call is a statement of
    /// its own, checked in order. Exclusive access holds across the calls as
    /// if they were one, except that several may take a queue `edit`.
    fn together(&mut self, pos: Pos, calls: &Block) -> Result<()> {
        if self.realtime {
            self.report("not_realtime.together", pos, &[]);
        }
        self.flush()?;
        let top = Ex { top: true, ..Ex::default() };
        // (root, mode, whether it is a queue) of every earlier call's arguments
        let mut earlier: Vec<(String, Mode, bool, bool, &Arg)> = Vec::new();
        for s in &calls.statements {
            // the parser makes every statement of the block a call
            let StatementKind::Call { call, .. } = &s.kind else {
                self.bug(s.pos);
                return self.flush();
            };
            let t = self.expr(call, None, Ex { stmt: true, ..top });
            match (&call.kind, self.an.call.get(call.id)) {
                // a call on a struct's name is a struct literal (SPEC.md section 8.2)
                (ExprKind::Struct { .. }, _) if !t.unknown() => {
                    self.report("unused_result", call.pos, &[("name", &Self::callee_text(call))]);
                }
                (ExprKind::Call { callee, .. }, Some(CallTarget::User(f))) => {
                    let has_result =
                        self.p.funcs.get(*f).is_some_and(|info| info.result != Type::Void || info.fails.is_some());
                    if has_result {
                        self.report("together_call.result", callee.root_pos, &[("name", &callee.text)]);
                    }
                }
                (ExprKind::Call { callee, .. }, Some(CallTarget::Builtin | CallTarget::NegLiteral)) => {
                    self.report("together_call.builtin", callee.root_pos, &[("name", &callee.text)]);
                }
                _ => {}
            }
            let args: &[Arg] = if let ExprKind::Call { args, .. } = &call.kind { args } else { &[] };
            let mut mine = Vec::new();
            for arg in args {
                let Some(root) = self.arg_root(arg) else { continue };
                // two threads never take from one region (SPEC.md section 9.11)
                if arg.mode == Mode::Edit && self.an.ty.get(arg.expr.id).is_some_and(|t| self.grows(t)) {
                    self.report("together_call.list", arg.pos, &[("name", &root)]);
                }
                let queue = self.visible(&root).and_then(|i| self.locals.get(i)).is_some_and(|l| matches!(l.ty, Type::Queue(_)));
                // a field copied before the threads start is no one's
                let copied = self.copied_part(arg);
                let clash = earlier.iter().any(|(r, mode, q, c, other)| {
                    *r == root
                        && (*mode != Mode::View || arg.mode != Mode::View)
                        && !(*q && queue && *mode == Mode::Edit && arg.mode == Mode::Edit)
                        && !(*c || copied)
                        && overlap(other, arg)
                });
                if clash {
                    self.report("exclusive_access.together", arg.pos, &[("root", &root)]);
                }
                mine.push((root, arg.mode, queue, copied, arg));
            }
            earlier.extend(mine);
            self.flush()?;
        }
        Ok(())
    }

    /// An `if`: whether it ends, and what is known after it (SPEC.md
    /// section 7.3). Its `then` block knows the condition true, and its
    /// `else`, or the `if` of an `else_if`, knows it false. When one
    /// branch reaches its end and the others end, the statements after
    /// the `if` know what that branch knows. An `if` with no `else` has
    /// an empty one, which reaches its end.
    fn if_statement(&mut self, cond: &Expr, then: &Block, otherwise: &Option<Else>) -> Result<(bool, Vec<Proof>)> {
        self.value(cond, &Type::Bool, Want::Cond("if"), Ex { top: true, ..Ex::default() });
        self.flush()?;
        let (yes, no) = (self.facts(cond, true), self.facts(cond, false));
        let mark = self.proofs.len();
        self.proofs.extend(yes.iter().cloned());
        let then_ends = self.block(then);
        self.proofs.truncate(mark);
        let then_ends = then_ends?;
        self.proofs.extend(no.iter().cloned());
        let rest = match otherwise {
            None => Ok((false, Vec::new())),
            Some(Else::Block(b)) => self.block(b).map(|ends| (ends, Vec::new())),
            Some(Else::If(nested)) => match &nested.kind {
                StatementKind::If { cond, then, otherwise } => self.if_statement(cond, then, otherwise),
                StatementKind::Declare { .. }
                | StatementKind::Assign { .. }
                | StatementKind::Discard { .. }
                | StatementKind::Call { .. }
                | StatementKind::While { .. }
                | StatementKind::For { .. }
                | StatementKind::Match { .. }
                | StatementKind::Return { .. }
                | StatementKind::Fail(_)
                | StatementKind::Break
                | StatementKind::Continue
                | StatementKind::Together(_) => Err(CompileError::bug(nested.pos)),
            },
        };
        self.proofs.truncate(mark);
        let (else_ends, else_after) = rest?;
        let after = match (then_ends, else_ends) {
            (true, false) => no.into_iter().chain(else_after).collect(),
            (false, true) => yes,
            (true, true) | (false, false) => Vec::new(),
        };
        Ok((then_ends && else_ends, after))
    }

    fn match_statement(&mut self, value: &Expr, arms: &[Arm], else_arm: &Option<(Pos, Block)>, close: Pos) -> Result<bool> {
        let top = Ex { top: true, ..Ex::default() };
        let t = self.expr(value, None, top);
        let ok = matches!(t, Type::Int(_) | Type::Number(..) | Type::Enum(_));
        if !ok && !t.unknown() {
            let a = self.show(&t);
            self.report("type_mismatch.match_value", value.pos, &[("actual", &a)]);
        }
        self.flush()?;
        let mut seen: Vec<(String, Pos)> = Vec::new();
        let mut ends = true;
        for arm in arms {
            let mut keys = Vec::new();
            for v in &arm.values {
                keys.push(self.arm_value(v, &t));
            }
            self.flush()?;
            for (v, key) in arm.values.iter().zip(&keys) {
                let Some(key) = key else { continue };
                if let Some((_, first)) = seen.iter().find(|(k, _)| k == key) {
                    let line = first.line.to_string();
                    return err("duplicate_arm", v.pos, &[("value", &v.text), ("line", &line)]);
                }
                seen.push((key.clone(), v.pos));
            }
            let Some((name, pos)) = &arm.binding else {
                ends &= self.block(&arm.block)?;
                continue;
            };
            // `when choice.variant as NAME then` (SPEC.md section 8.3)
            let data = match (&t, keys.as_slice()) {
                (Type::Enum(e), [Some(variant)]) => {
                    let info = self.p.enums.at(*e)?;
                    let ordinal = info.variants.iter().position(|v| v == variant);
                    match ordinal.and_then(|k| info.data.get(k).copied().flatten()) {
                        Some(id) => Ok(id),
                        None => {
                            let shown = format!("{}.{}", self.bare(&t), variant);
                            Err(("arm_binding.no_data", shown))
                        }
                    }
                }
                (Type::Enum(_), [_]) => Err(("arm_binding.no_data", String::new())),
                (Type::Enum(_), _) => Err(("arm_binding.several", String::new())),
                _ => Err(("arm_binding.not_choice", self.show(&t))),
            };
            let id = match data {
                Ok(id) => id,
                Err((key, shown)) => return err(key, *pos, &[("name", name), ("variant", &shown), ("actual", &shown)]),
            };
            self.name_check(name, *pos, "variable");
            let text = self.bare(&Type::Struct(id));
            let local = self.add_local(name, *pos, LocalKind::Arm, Type::Struct(id), text);
            self.flush()?;
            self.scopes.push(vec![local]);
            let r = self.block(&arm.block);
            self.scopes.pop();
            ends &= r?;
        }
        if let Some((else_pos, block)) = else_arm {
            // a choice's `else` catches the variants no arm lists, and must
            // catch one (SPEC.md section 8.4)
            if let Type::Enum(e) = &t {
                let info = self.p.enums.at(*e)?;
                if info.variants.iter().all(|v| seen.iter().any(|(k, _)| k == v)) {
                    let shown = self.bare(&t);
                    return err("match_else.enum", *else_pos, &[("enum", &shown)]);
                }
            }
            ends &= self.block(block)?;
        }
        match &t {
            Type::Enum(e) => {
                let info = self.p.enums.at(*e)?;
                let missing = info.variants.iter().find(|v| !seen.iter().any(|(k, _)| k == *v));
                if let (Some(missing), None) = (missing, else_arm) {
                    let shown = self.bare(&t);
                    return err("missing_arm", close, &[("enum", &shown), ("variant", missing)]);
                }
            }
            Type::Int(_) | Type::Number(..) if else_arm.is_none() => return err("match_else.missing", close, &[]),
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Array(..)
            | Type::Slice(_)
            | Type::Optional(_)
            | Type::Struct(_)
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::List(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => {}
        }
        Ok(ends)
    }

    /// Checks one `when` value; returns a key that identifies it, for
    /// `duplicate_arm`.
    fn arm_value(&mut self, v: &Expr, t: &Type) -> Option<String> {
        let expected = self.show(t);
        match t {
            Type::Int(_) | Type::Number(..) => {
                if let Some(value) = int_literal_value(v) {
                    let got = self.expr(v, Some(t), Ex::default());
                    return if got.unknown() { None } else { Some(value.to_string()) };
                }
                let got = self.expr(v, NOT_A_NUMBER, Ex::default());
                if !got.unknown() {
                    let a = self.show(&got);
                    self.report("type_mismatch.arm_value", v.pos, &[("expected", &expected), ("actual", &a)]);
                }
                None
            }
            Type::Enum(_) => {
                let got = self.expr(v, Some(t), Ex { arm: true, ..Ex::default() });
                let variant = match &v.kind {
                    ExprKind::Path(p) => match self.an.path.get(p.id) {
                        Some(PathRoot::Variant(e, ord)) if Type::Enum(*e) == *t => {
                            let variant = self.p.enums.get(*e).and_then(|info| info.variants.get(*ord as usize)).cloned();
                            if variant.is_none() {
                                self.bug(v.pos);
                            }
                            variant
                        }
                        Some(PathRoot::Variant(..) | PathRoot::Local | PathRoot::Const(_)) | None => None,
                    },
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
                };
                if variant.is_none() && !got.unknown() {
                    let a = self.show(&got);
                    self.report("type_mismatch.arm_value", v.pos, &[("expected", &expected), ("actual", &a)]);
                }
                variant
            }
            Type::F32
            | Type::F64
            | Type::Bool
            | Type::Array(..)
            | Type::Slice(_)
            | Type::Optional(_)
            | Type::Struct(_)
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::List(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => {
                self.expr(v, None, Ex::default());
                None
            }
        }
    }

    /// The value of a `return` in a function that returns `slice of u8`:
    /// fixed text, a string or a constant's bytes, which never change and
    /// are never gone (SPEC.md section 8.1).
    fn fixed_text(&mut self, v: &Expr) {
        let want = Type::Slice(Rc::new(Type::Int(IntK::U8)));
        if let ExprKind::Str(_) = v.kind {
            self.value(v, &want, Want::Return, Ex::default());
            return;
        }
        let got = self.expr(v, Some(&want), Ex { slice_ok: true, ..Ex::default() });
        // a call that gives a slice gives fixed text: no other call may
        // (region_take is the value of a `mutable` only)
        let call = matches!(v.kind, ExprKind::Call { .. }) && matches!(got, Type::Slice(_));
        let constant = call
            || matches!(&v.kind, ExprKind::Path(p)
            if matches!(self.an.path.get(p.id), Some(PathRoot::Const(_)))
                && p.parts.iter().all(|part| matches!(part, PathPart::Field { .. })));
        if got.unknown() {
            return;
        }
        if !constant {
            self.report("slice_position.result", v.pos, &[]);
        } else if !call && !array_of(&got, &want) {
            self.mismatch(&got, &want, &Want::Return, v.pos);
        }
    }

    // ----- functions -----

    fn signature(&mut self, f: &Function) -> Result<()> {
        for param in &f.params {
            self.name_check(&param.name, param.pos, "parameter");
            self.flush()?;
            let t = self.type_of(&param.ty, TypePlace::Param, &param.name);
            self.flush()?;
            if param.mode == Mode::Sink && !t.is_handle() && !t.unknown() {
                let shown = self.show(&t);
                self.report("mode_mismatch.sink_param", param.pos, &[("type", &shown)]);
            } else if param.mode == Mode::View && t.is_handle() {
                self.report("mode_mismatch.handle_param", param.pos, &[("name", &param.name), ("t", &param.ty.text)]);
            }
            self.flush()?;
            let local = self.add_local(&param.name, param.pos, LocalKind::Param(param.mode), t, param.ty.text.clone());
            self.bring_into_scope(local);
        }
        if let Some(te) = &f.result {
            self.result = self.type_of(te, TypePlace::Result, "");
            self.flush()?;
        }
        if let Some(te) = &f.fails {
            let t = self.type_of(te, TypePlace::Value, "");
            self.flush()?;
            match t {
                Type::Enum(e) => self.fails = Some(e),
                Type::Unknown => {}
                other @ (Type::Int(_) | Type::Number(..)
                | Type::F32
                | Type::F64
                | Type::Bool
                | Type::Array(..)
                | Type::Slice(_)
                | Type::Optional(_)
                | Type::Struct(_)
                | Type::Handle(_)
                | Type::Queue(_)
                | Type::Table(_)
                | Type::List(_)
                | Type::Void
                | Type::Str
                | Type::IntLit
                | Type::FloatLit
                | Type::NoneLit
                | Type::FillLit) => {
                    let shown = self.show(&other);
                    self.report("type_mismatch.fails_type", te.pos, &[("type", &shown)]);
                    self.flush()?;
                }
            }
        }
        // `recurses N` or `recurses NAME` (SPEC.md section 8.8)
        if let Some(r) = &f.recurses {
            if f.realtime {
                return err("not_realtime.recurses", r.pos, &[]);
            }
            let value = if r.named { self.depth_constant(r)? } else { i128::from(r.value) };
            if !(1..=i128::from(MOST_DEPTH)).contains(&value) {
                let key = if r.named { "bad_depth.constant" } else { "bad_depth" };
                return err(key, r.value_pos, &[("text", &r.text), ("value", &value.to_string())]);
            }
            self.depth = u64::try_from(value).ok();
        }
        Ok(())
    }

    /// The value of the constant `recurses NAME` names: one of this module,
    /// of an integer type (SPEC.md section 8.8).
    fn depth_constant(&mut self, r: &Recurses) -> Result<i128> {
        let p = self.p;
        let found = match self.module.items.get(&r.text) {
            Some(&ItemRef::Const(c)) => p.consts.get(c),
            _ => None,
        };
        let Some(info) = found else {
            return err("bad_depth.name", r.value_pos, &[("text", &r.text)]);
        };
        if !matches!(info.ty, Type::Int(_)) {
            let shown = self.show(&info.ty);
            return err("bad_depth.type", r.value_pos, &[("text", &r.text), ("type", &shown)]);
        }
        let value = match self.module.ast.items.get(info.item) {
            Some(Item::Const(c)) => int_literal_value(&c.value),
            _ => None,
        };
        value.ok_or_else(|| CompileError::bug(r.value_pos))
    }

    fn finish(&mut self, body: &Block, ends: bool) -> Result<()> {
        let mut order: Vec<&Local> = self.locals.iter().collect();
        order.sort_by_key(|l| l.pos);
        for local in order {
            let n = ("name", local.name.as_str());
            if !local.read {
                let key = match local.kind {
                    LocalKind::Param(_) if local.ty.is_handle() => "unused_variable.handle_parameter",
                    LocalKind::Param(_) => "unused_variable.parameter",
                    LocalKind::Let | LocalKind::Var | LocalKind::For | LocalKind::Binding | LocalKind::Arm if local.changed => {
                        "unused_variable.write_only"
                    }
                    LocalKind::Let | LocalKind::Var | LocalKind::For | LocalKind::Binding | LocalKind::Arm => "unused_variable.local",
                };
                return err(key, local.pos, &[n]);
            }
            // a slice from a region, or a list, changes through its elements
            if local.kind == LocalKind::Var && !local.changed && !matches!(local.ty, Type::Slice(_) | Type::List(_)) {
                return err("var_never_assigned", local.pos, &[n, ("t", &local.ty_text)]);
            }
        }
        if self.result != Type::Void && !self.result.unknown() && !ends {
            let shown = self.show(&self.result.clone());
            self.report("missing_return", body.close, &[("type", &shown)]);
            self.flush()?;
        }
        Ok(())
    }
}

pub fn conversion_allowed(kind: Conversion, from: &Type, to: &Type) -> bool {
    if from == to {
        return false;
    }
    let (fi, ti) = (from.is_int(), to.is_int());
    let (ff, tf) = (from.is_float(), to.is_float());
    match kind {
        Conversion::As => {
            (fi || ff) && (ti || tf)
                || matches!(from, Type::Enum(_)) && ti
                || fi && matches!(to, Type::Enum(_))
        }
        Conversion::Truncate => {
            (fi && ti && to.bits() < from.bits()) || (ff && ti) || (fi && tf) || (*from == Type::F64 && *to == Type::F32)
        }
        Conversion::Bitcast => (fi || ff) && (ti || tf) && !(ff && tf) && from.bits() == to.bits(),
    }
}

fn conversion_help(kind: Conversion, from: &Type, to: &Type, to_shown: &str) -> String {
    let is_enum = |t: &Type| matches!(t, Type::Enum(_));
    let not_number = |t: &Type| {
        matches!(
            t,
            Type::Bool | Type::Array(..) | Type::Slice(_) | Type::Struct(_) | Type::Optional(_) | Type::Handle(_) | Type::Queue(_)
        )
    };
    if from == to {
        format!("It is already {to_shown}. Remove the conversion.")
    } else if kind == Conversion::Truncate && from.is_int() && to.is_int() && to.bits() >= from.bits() {
        "Use `convert`, which converts any value that fits.".to_string()
    } else if kind == Conversion::Bitcast && from.is_num() && to.is_num() && from.bits() != to.bits() {
        "Bit casts keep the bits, so both types must have the same width.".to_string()
    } else if (kind != Conversion::As && (is_enum(from) || is_enum(to)))
        || (kind == Conversion::Truncate && *from == Type::F32 && *to == Type::F64)
    {
        "Use `convert`.".to_string()
    } else if not_number(from) || not_number(to) {
        "Only numbers and choices convert.".to_string()
    } else {
        "See the conversion table: `convert` for exact, `truncate` for rounding or cutting.".to_string()
    }
}

/// The first part of a constant's value that is not a literal.
fn first_non_constant(p: &Program, m: usize, e: &Expr) -> Option<Pos> {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float | ExprKind::Bool(_) => None,
        ExprKind::Call { callee, args, .. } => {
            if is_literal(e) {
                return None;
            }
            let bytes = callee.root == "bytes_of"
                && callee.parts.is_empty()
                && matches!(args.as_slice(), [arg] if arg.mode == Mode::View && matches!(arg.expr.kind, ExprKind::Str(_)));
            if bytes {
                None
            } else {
                Some(e.pos)
            }
        }
        ExprKind::Array(elems) => elems.iter().find_map(|el| first_non_constant(p, m, el)),
        ExprKind::Struct { fields, .. } => fields.iter().find_map(|(_, _, v)| first_non_constant(p, m, v)),
        ExprKind::Path(path) => {
            let Some(module) = p.modules.get(m) else { return Some(e.pos) };
            let is_enum = |md: &ModInfo, name: &str| {
                matches!(md.items.get(name), Some(ItemRef::Enum(_))) || matches!(builtin_type(name), Some(Type::Enum(_)))
            };
            let variant = match path.parts.as_slice() {
                [PathPart::Field { .. }] => is_enum(module, &path.root),
                [PathPart::Field { name, .. }, PathPart::Field { .. }] => module
                    .use_names
                    .get(&path.root)
                    .and_then(|&t| p.modules.get(t))
                    .is_some_and(|target| matches!(target.items.get(name), Some(ItemRef::Enum(_)))),
                _ => false,
            };
            if variant {
                None
            } else {
                Some(e.pos)
            }
        }
        ExprKind::Str(_) | ExprKind::None | ExprKind::Some(_) | ExprKind::Convert { .. } => Some(e.pos),
    }
}

/// The length of a constant's value that is `array(...)` or
/// `bytes_of(text: "...")`, the two forms whose length shows.
fn inferred_length(value: &Expr) -> Option<u64> {
    if let ExprKind::Array(elems) = &value.kind {
        return u64::try_from(elems.len()).ok().filter(|&n| n > 0);
    }
    let ExprKind::Call { callee, args, .. } = &value.kind else { return None };
    if callee.root != "bytes_of" || !callee.parts.is_empty() {
        return None;
    }
    let [Arg { expr: Expr { kind: ExprKind::Str(text), .. }, .. }] = args.as_slice() else { return None };
    u64::try_from(text.len()).ok().filter(|&n| n > 0)
}

/// Step 6: the constants of module `m`.
pub fn constants(p: &mut Program, m: usize) -> Result<()> {
    let mut an = std::mem::take(&mut p.annot);
    let r = constants_in(p, &mut an, m);
    p.annot = an;
    let types = r?;
    for (c, t) in types {
        p.consts.at_mut(c)?.ty = t;
    }
    Ok(())
}

fn constants_in(p: &mut Program, an: &mut Annot, m: usize) -> Result<Vec<(usize, Type)>> {
    let mut out = Vec::new();
    for i in 0..p.module(m)?.ast.items.len() {
        let Item::Const(c) = p.module(m)?.ast.items.at(i)? else { continue };
        let id = *p.const_of.lookup(&(m, i))?;
        let t = {
            let mut fx = Fx::new(p, an, m)?;
            let t = match &c.ty.kind {
                // `array of T`: the length is the value's (SPEC.md section 8.5)
                TypeExprKind::Array { size_text, size_pos, elem, .. } if size_text.is_empty() => {
                    let e = fx.type_of(elem, TypePlace::Value, &c.name);
                    match inferred_length(&c.value) {
                        Some(n) if !e.unknown() => Type::Array(n, std::rc::Rc::new(e)),
                        Some(_) => Type::Unknown,
                        None => return err("bad_array_size.not_inferred", *size_pos, &[]),
                    }
                }
                TypeExprKind::Array { .. }
                | TypeExprKind::Slice(_)
                | TypeExprKind::Optional(_)
                | TypeExprKind::Queue(_)
                | TypeExprKind::Table(_)
                | TypeExprKind::List(_)
                | TypeExprKind::Named { .. } => fx.type_of(&c.ty, TypePlace::Value, &c.name),
            };
            fx.flush()?;
            if let Some(pos) = first_non_constant(p, m, &c.value) {
                return err("not_constant", pos, &[]);
            }
            fx.in_constant = true;
            fx.value(&c.value, &t, Want::Decl(&c.name), Ex { top: true, ..Ex::default() });
            fx.flush()?;
            t
        };
        // Later constants of this module see this one's type (for C).
        p.consts.at_mut(id)?.ty = t.clone();
        out.push((id, t));
    }
    Ok(out)
}

/// Step 7 for one function or test: signature, body, the handle walk,
/// unused variables and `missing_return`.
pub fn check_function(p: &mut Program, m: usize, item: usize, calls: &mut Vec<(usize, Pos)>) -> Result<()> {
    let mut an = std::mem::take(&mut p.annot);
    let r = check_function_in(p, &mut an, m, item, calls);
    p.annot = an;
    let depth = r?;
    if let (Some(depth), Some(&f)) = (depth, p.func_of.get(&(m, item))) {
        p.funcs.at_mut(f)?.depth = Some(depth);
    }
    Ok(())
}

/// The checks of `check_function`: the number the function's `recurses`
/// gives, if it says it.
fn check_function_in(
    p: &Program,
    an: &mut Annot,
    m: usize,
    item: usize,
    calls: &mut Vec<(usize, Pos)>,
) -> Result<Option<u64>> {
    let mut fx = Fx::new(p, an, m)?;
    let (params, body): (&[Param], &Block) = match p.module(m)?.ast.items.at(item)? {
        Item::Function(f) => {
            fx.fname = f.name.clone();
            fx.realtime = f.realtime;
            fx.signature(f)?;
            (&f.params, &f.body)
        }
        Item::Test(t) => {
            fx.fname = "this test".to_string();
            fx.is_test = true;
            (&[], &t.body)
        }
        Item::Struct(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) => return Ok(None),
    };
    fx.declared = collect_declared(params, body);
    let ends = fx.statements(body)?;
    // A compiler bug found after the last statement's errors were reported.
    fx.flush()?;
    crate::handles::walk(&fx, body)?;
    fx.finish(body, ends)?;
    fx.flush()?;
    calls.extend(fx.calls.iter().copied());
    Ok(fx.depth)
}

/// SPEC.md section 8.1: an argument that is just a variable's name.
/// Whether `e` is a call of `region_take`.
fn is_list_create(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { callee, .. } if callee.parts.is_empty() && callee.root == "list_create")
}

fn is_region_take(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { callee, .. } if callee.parts.is_empty() && callee.root == "region_take")
}

pub fn bare_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Path(p) if p.parts.is_empty() => Some(p.root.as_str()),
        ExprKind::Int(_)
        | ExprKind::Float
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::None
        | ExprKind::Some(_)
        | ExprKind::Convert { .. }
        | ExprKind::Array(_)
        | ExprKind::Path(_)
        | ExprKind::Call { .. }
        | ExprKind::Struct { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    /// The error code and position for a file, or `ok`.
    fn check(src: &str) -> String {
        match crate::compile_file(src.as_bytes(), "t.motl", false) {
            Ok(_) => "ok".to_string(),
            Err(e) => format!("{} {}:{}", e.code, e.pos.line, e.pos.col),
        }
    }

    fn main_with(body: &str) -> String {
        check(&format!("function main\n{body}end function\n"))
    }

    #[test]
    fn literals_take_the_expected_type() {
        assert_eq!(main_with(" let small: u8 = add(1, 2);\n print_u64(value: convert small to u64);\n"), "ok");
        assert_eq!(main_with(" let small: u8 = 300;\n print_u64(value: convert small to u64);\n"), "literal_range 2:18");
        // All literals take `i64`, the type `print_i64` expects (SPEC.md 5.2).
        assert_eq!(main_with(" print_i64(value: multiply(0.5, 2));\n"), "type_mismatch 2:28");
    }

    #[test]
    fn names_must_be_declared_and_used() {
        assert_eq!(main_with(" let count: i64 = 1;\n"), "unused_variable 2:6");
        assert_eq!(main_with(" print_i64(value: cuont);\n"), "unknown_name 2:19");
        assert_eq!(main_with(" mutable count: i64 = 1;\n print_i64(value: count);\n"), "var_never_assigned 2:10");
    }

    #[test]
    fn flow_rules() {
        assert_eq!(main_with(" return;\n print(text: \"x\");\n"), "unreachable_code 3:2");
        assert_eq!(main_with(" break;\n"), "break_outside 2:2");
        let missing = "function value returns i64\n if true then\n  return 1;\n end if\nend function\n\nfunction main\n print_i64(value: value());\nend function\n";
        assert_eq!(check(missing), "missing_return 5:1");
    }

    #[test]
    fn recursion_is_found_across_functions() {
        let src = "function first\n second();\nend function\n\nfunction second\n first();\nend function\n\nfunction main\n first();\nend function\n";
        assert_eq!(check(src), "recursion 2:2");
    }

    #[test]
    fn match_needs_every_variant() {
        let src = "choice level\n low\n high\nend choice\n\nfunction main\n let current: level = level.low;\n match current\n when level.low then\n  print(text: \"low\");\n end match\nend function\n";
        assert_eq!(check(src), "missing_arm 11:2");
    }
}
