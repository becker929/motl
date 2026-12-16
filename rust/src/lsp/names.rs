//! What a name in a module is: the walk behind hover and go-to-definition.
//!
//! The walk follows the scopes of SPEC.md section 7.1 itself, so it finds
//! a local's declaration even in code the checker didn't reach. Where the
//! checker did reach, its facts come first: `check::Annot` gives each
//! local's declaration and type, and each value's type.

use crate::ast::*;
use crate::body::LocalKind;
use crate::check::{Program, TypePlace};
use crate::error::Pos;
use crate::types::{builtin_type, Type};

/// A parameter, local, `for` variable, handler's `failure` or arm's
/// `as` name.
#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub kind: LocalKind,
    /// Where it is declared: its name, or for `failure`, the `otherwise`.
    pub pos: Pos,
    pub ty: Option<Type>,
    /// Its type as written, when the checker gave it none.
    pub text: String,
    /// For a parameter, its function.
    pub function: String,
}

/// What a name is. Module and item numbers are the program's.
#[derive(Clone, Debug)]
pub enum Thing {
    /// A module, by a `use` name or a `use` path.
    Module(usize),
    /// A function, struct, choice or constant: (module, item).
    Item(usize, usize),
    /// A struct's field: (module, struct item, field).
    Field(usize, usize, usize),
    /// A choice's variant: (module, choice item, variant).
    Variant(usize, usize, usize),
    /// A field of a variant's data: (module, choice item, variant, field).
    VariantField(usize, usize, usize, usize),
    /// A built-in type: `i64`, `file`, `file_error`.
    BuiltinType(String),
    /// A variant of a built-in error choice: (enum number, variant).
    BuiltinVariant(usize, usize),
    /// A field of a built-in struct: (struct number, field).
    BuiltinField(usize, usize),
    /// A built-in operation or runtime function.
    Builtin(String),
    Local(Local),
    /// A parameter, named by a call's label: (module, function item, parameter).
    Param(usize, usize, usize),
}

/// A name found at a position.
pub struct Hit<'a> {
    pub thing: Thing,
    pub pos: Pos,
    pub len: usize,
    /// When the name is the function of a call: the call.
    pub call: Option<&'a Expr>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// A value or a `set` target: its first name may be a local.
    Value,
    /// The function of a call.
    Callee,
    /// The struct of `make`.
    Struct,
}

/// What the name at `want`, in module `m`, is.
pub fn find(p: &Program, m: usize, want: Pos) -> Option<Hit<'_>> {
    let module = p.modules.get(m)?;
    let mut f = Finder { p, m, want, scopes: Vec::new(), function: String::new(), hit: None };
    for u in &module.ast.uses {
        let target = module_by_path(p, &u.path());
        for (part, pos) in &u.parts {
            if *pos == want {
                f.hit = target.map(|t| Hit { thing: Thing::Module(t), pos: *pos, len: part.len(), call: None });
            }
        }
    }
    for (i, item) in module.ast.items.iter().enumerate() {
        if f.hit.is_some() {
            break;
        }
        f.item(i, item);
    }
    f.hit
}

/// The module whose path is `path`.
pub fn module_by_path(p: &Program, path: &str) -> Option<usize> {
    p.modules.iter().position(|md| md.path == path)
}

/// The module that `name` is the `use` name of, in module `m`.
fn use_target(p: &Program, m: usize, name: &str) -> Option<usize> {
    let module = p.modules.get(m)?;
    let u = module.ast.uses.iter().find(|u| u.name() == name)?;
    module_by_path(p, &u.path())
}

/// The item of module `m` named `name`.
pub fn item_named(p: &Program, m: usize, name: &str) -> Option<usize> {
    p.modules.get(m)?.ast.items.iter().position(|i| i.name().is_some_and(|(n, _)| n == name))
}

pub fn item(p: &Program, m: usize, i: usize) -> Option<&Item> {
    p.modules.get(m)?.ast.items.get(i)
}

/// Field `k` of struct number `id`: of a struct, or of a variant's data.
fn struct_field(p: &Program, id: usize, k: usize) -> Option<Thing> {
    let info = p.structs.get(id)?;
    let Some(module) = info.module else { return Some(Thing::BuiltinField(id, k)) };
    Some(match info.variant {
        Some(v) => Thing::VariantField(module, info.item, v, k),
        None => Thing::Field(module, info.item, k),
    })
}

/// The struct that holds the data of variant `k` of choice item `i` of
/// module `m`.
pub fn variant_struct(p: &Program, m: usize, i: usize, k: usize) -> Option<usize> {
    p.structs.iter().position(|s| s.module == Some(m) && s.item == i && s.variant == Some(k))
}

/// A known type, or `None`.
fn known(t: Type) -> Option<Type> {
    if t.unknown() {
        None
    } else {
        Some(t)
    }
}

/// The type of constant `i` of module `m`.
fn const_type(p: &Program, m: usize, i: usize) -> Option<Type> {
    let from_table = p.const_of.get(&(m, i)).and_then(|&c| p.consts.get(c)).and_then(|c| known(c.ty.clone()));
    from_table.or_else(|| match item(p, m, i)? {
        Item::Const(c) => known(p.quiet_type(&c.ty, m, TypePlace::Value)),
        Item::Function(_) | Item::Struct(_) | Item::Enum(_) | Item::Number(_) | Item::Test(_) => None,
    })
}

struct Finder<'a> {
    p: &'a Program,
    m: usize,
    want: Pos,
    scopes: Vec<Vec<Local>>,
    /// The function being walked.
    function: String,
    hit: Option<Hit<'a>>,
}

impl<'a> Finder<'a> {
    fn found(&mut self, pos: Pos, len: usize, thing: Thing, call: Option<&'a Expr>) {
        if pos == self.want && self.hit.is_none() {
            self.hit = Some(Hit { thing, pos, len, call });
        }
    }

    fn declare(&mut self, local: Local, name_pos: Pos) {
        let len = local.name.len();
        self.found(name_pos, len, Thing::Local(local.clone()), None);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(local);
        }
    }

    fn visible(&self, name: &str) -> Option<&Local> {
        self.scopes.iter().rev().flat_map(|s| s.iter().rev()).find(|l| l.name == name)
    }

    fn item(&mut self, i: usize, it: &'a Item) {
        let m = self.m;
        if let Some((name, pos)) = it.name() {
            self.found(pos, name.len(), Thing::Item(m, i), None);
        }
        match it {
            Item::Function(f) => {
                self.function = f.name.clone();
                self.scopes = vec![Vec::new()];
                for q in &f.params {
                    self.ty(&q.ty);
                    let place = TypePlace::Param;
                    let local = Local {
                        name: q.name.clone(),
                        kind: LocalKind::Param(q.mode),
                        pos: q.pos,
                        ty: known(self.p.quiet_type(&q.ty, m, place)),
                        text: q.ty.text.clone(),
                        function: f.name.clone(),
                    };
                    self.declare(local, q.pos);
                }
                if let Some(t) = &f.result {
                    self.ty(t);
                }
                if let Some(t) = &f.fails {
                    self.ty(t);
                }
                self.statements(&f.body);
                self.scopes.clear();
            }
            Item::Struct(s) => {
                for (k, (name, pos, t)) in s.fields.iter().enumerate() {
                    self.found(*pos, name.len(), Thing::Field(m, i, k), None);
                    self.ty(t);
                }
            }
            Item::Enum(e) => {
                for (k, v) in e.variants.iter().enumerate() {
                    self.found(v.pos, v.name.len(), Thing::Variant(m, i, k), None);
                    for (f, (name, pos, t)) in v.fields.iter().enumerate() {
                        self.found(*pos, name.len(), Thing::VariantField(m, i, k, f), None);
                        self.ty(t);
                    }
                }
            }
            Item::Const(c) => {
                self.ty(&c.ty);
                self.expr(&c.value);
            }
            Item::Number(_) => {}
            Item::Test(t) => {
                self.function = "this test".to_string();
                self.scopes = vec![Vec::new()];
                self.statements(&t.body);
                self.scopes.clear();
            }
        }
    }

    fn ty(&mut self, t: &'a TypeExpr) {
        match &t.kind {
            TypeExprKind::Array { elem, .. }
            | TypeExprKind::Slice(elem)
            | TypeExprKind::Optional(elem)
            | TypeExprKind::Queue(elem)
            | TypeExprKind::Table(elem)
            | TypeExprKind::List(elem) => self.ty(elem),
            TypeExprKind::Named { module: Some((use_name, use_pos)), name, name_pos } => {
                if let Some(target) = use_target(self.p, self.m, use_name) {
                    self.found(*use_pos, use_name.len(), Thing::Module(target), None);
                    if let Some(j) = item_named(self.p, target, name) {
                        self.found(*name_pos, name.len(), Thing::Item(target, j), None);
                    }
                }
            }
            TypeExprKind::Named { module: None, name, name_pos } => {
                if let Some(j) = item_named(self.p, self.m, name) {
                    self.found(*name_pos, name.len(), Thing::Item(self.m, j), None);
                } else if builtin_type(name).is_some() {
                    self.found(*name_pos, name.len(), Thing::BuiltinType(name.clone()), None);
                }
            }
        }
    }

    /// A block's statements, in a scope of their own.
    fn statements(&mut self, b: &'a Block) {
        self.scopes.push(Vec::new());
        for s in &b.statements {
            self.statement(s);
        }
        self.scopes.pop();
    }

    /// The error type of a call to a function of the program, for a
    /// handler the checker didn't reach.
    fn fails_of(&self, handled: &Expr) -> Option<Type> {
        let ExprKind::Call { callee, .. } = &handled.kind else { return None };
        let (fm, fi) = if callee.parts.is_empty() {
            (self.m, item_named(self.p, self.m, &callee.root)?)
        } else {
            let target = use_target(self.p, self.m, &callee.root)?;
            match callee.parts.first() {
                Some(PathPart::Field { name, .. }) => (target, item_named(self.p, target, name)?),
                Some(PathPart::Index { .. } | PathPart::Slice { .. }) | None => return None,
            }
        };
        let f = *self.p.func_of.get(&(fm, fi))?;
        self.p.funcs.get(f)?.fails.map(Type::Enum)
    }

    /// A handler, after the value it handles.
    fn handler(&mut self, o: &'a Option<ElseClause>, handled: &Expr) {
        let Some(o) = o else { return };
        let mut scope = Vec::new();
        if let Binding::Name(name, _) = &o.binding {
            scope.push(Local {
                name: name.clone(),
                kind: LocalKind::Binding,
                pos: o.pos,
                ty: self.fails_of(handled),
                text: String::new(),
                function: String::new(),
            });
        }
        self.scopes.push(scope);
        self.statements(&o.block);
        self.scopes.pop();
    }

    fn statement(&mut self, s: &'a Statement) {
        match &s.kind {
            StatementKind::Declare { mutable, name, name_pos, ty, init, otherwise } => {
                self.ty(ty);
                self.expr(init);
                self.handler(otherwise, init);
                let (kind, place) = if *mutable { (LocalKind::Var, TypePlace::Var) } else { (LocalKind::Let, TypePlace::Let) };
                let checked = self.p.annot.decl.get(s.id).cloned().and_then(known);
                let local = Local {
                    name: name.clone(),
                    kind,
                    pos: *name_pos,
                    ty: checked.or_else(|| known(self.p.quiet_type(ty, self.m, place))),
                    text: ty.text.clone(),
                    function: String::new(),
                };
                self.declare(local, *name_pos);
            }
            StatementKind::Assign { target, value, otherwise, .. } => {
                self.path(target, Role::Value, None);
                self.expr(value);
                self.handler(otherwise, value);
            }
            StatementKind::Discard { value, otherwise } | StatementKind::Return { value: Some(value), otherwise } => {
                self.expr(value);
                self.handler(otherwise, value);
            }
            StatementKind::Call { call, otherwise } => {
                self.expr(call);
                self.handler(otherwise, call);
            }
            StatementKind::Fail(x) => self.expr(x),
            StatementKind::If { cond, then, otherwise } => {
                self.expr(cond);
                self.statements(then);
                match otherwise {
                    Some(Else::Block(b)) => self.statements(b),
                    Some(Else::If(s)) => self.statement(s),
                    None => {}
                }
            }
            StatementKind::While { cond, body } => {
                self.expr(cond);
                self.statements(body);
            }
            StatementKind::Together(calls) => self.statements(calls),
            StatementKind::For { name, name_pos, lo, hi, body } => {
                self.expr(lo);
                if let Some(hi) = hi {
                    self.expr(hi);
                }
                self.scopes.push(Vec::new());
                let local = Local {
                    name: name.clone(),
                    kind: LocalKind::For,
                    pos: *name_pos,
                    ty: self.p.annot.decl.get(s.id).cloned().and_then(known),
                    text: String::new(),
                    function: String::new(),
                };
                self.declare(local, *name_pos);
                self.statements(body);
                self.scopes.pop();
            }
            StatementKind::Match { value, arms, else_arm, .. } => {
                self.expr(value);
                for arm in arms {
                    let mut matched = None;
                    for v in &arm.values {
                        match &v.kind {
                            ExprKind::Path(path) => matched = self.path(path, Role::Value, None),
                            ExprKind::Some(_)
                            | ExprKind::Convert { .. }
                            | ExprKind::Array(_)
                            | ExprKind::Call { .. }
                            | ExprKind::Struct { .. }
                            | ExprKind::Int(_)
                            | ExprKind::Float
                            | ExprKind::Str(_)
                            | ExprKind::Bool(_)
                            | ExprKind::None => self.expr(v),
                        }
                    }
                    // `when sound.kick as kick then`: the variant's data
                    let Some((name, pos)) = &arm.binding else {
                        self.statements(&arm.block);
                        continue;
                    };
                    let ty = match matched {
                        Some(Thing::Variant(vm, vi, k)) if arm.values.len() == 1 => variant_struct(self.p, vm, vi, k).map(Type::Struct),
                        Some(_) | None => None,
                    };
                    self.scopes.push(Vec::new());
                    let local = Local {
                        name: name.clone(),
                        kind: LocalKind::Arm,
                        pos: *pos,
                        ty,
                        text: String::new(),
                        function: String::new(),
                    };
                    self.declare(local, *pos);
                    self.statements(&arm.block);
                    self.scopes.pop();
                }
                if let Some((_, b)) = else_arm {
                    self.statements(b);
                }
            }
            StatementKind::Return { value: None, .. } | StatementKind::Break | StatementKind::Continue => {}
        }
    }

    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::Some(x) => self.expr(x),
            ExprKind::Convert { ty, value, .. } => {
                self.expr(value);
                self.ty(ty);
            }
            ExprKind::Array(xs) => {
                for x in xs {
                    self.expr(x);
                }
            }
            ExprKind::Path(path) => {
                self.path(path, Role::Value, None);
            }
            ExprKind::Call { callee, args, .. } => {
                let function = self.path(callee, Role::Callee, Some(e));
                for arg in args {
                    if !arg.label.is_empty() {
                        let label = match &function {
                            Some(Thing::Item(fm, fi)) => match item(self.p, *fm, *fi) {
                                Some(Item::Function(f)) => {
                                    f.params.iter().position(|q| q.name == arg.label).map(|k| Thing::Param(*fm, *fi, k))
                                }
                                Some(Item::Struct(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) | Item::Test(_)) | None => None,
                            },
                            Some(Thing::Builtin(name)) => Some(Thing::Builtin(name.clone())),
                            Some(_) | None => None,
                        };
                        // a built-in's label: the built-in, with its call
                        if let Some(thing) = label {
                            let call = if matches!(thing, Thing::Builtin(_)) { Some(e) } else { None };
                            self.found(arg.label_pos, arg.label.len(), thing, call);
                        }
                    }
                    self.expr(&arg.expr);
                }
            }
            ExprKind::Struct { name, fields, .. } => {
                let made = self.path(name, Role::Struct, None);
                for (label, pos, value) in fields {
                    // a value named like its field has no label of its own
                    if *pos != value.pos {
                        let field = match (&made, made.as_ref().and_then(|t| match t {
                            Thing::Item(sm, si) | Thing::Variant(sm, si, _) => item(self.p, *sm, *si),
                            Thing::Module(_)
                            | Thing::Field(..)
                            | Thing::VariantField(..)
                            | Thing::BuiltinType(_)
                            | Thing::BuiltinVariant(..)
                            | Thing::BuiltinField(..)
                            | Thing::Builtin(_)
                            | Thing::Local(_)
                            | Thing::Param(..) => None,
                        })) {
                            (Some(Thing::Item(sm, si)), Some(Item::Struct(s))) => {
                                s.fields.iter().position(|f| &f.0 == label).map(|k| Thing::Field(*sm, *si, k))
                            }
                            (Some(Thing::Variant(sm, si, k)), Some(Item::Enum(e))) => e
                                .variants
                                .get(*k)
                                .and_then(|v| v.fields.iter().position(|f| &f.0 == label))
                                .map(|f| Thing::VariantField(*sm, *si, *k, f)),
                            _ => None,
                        };
                        if let Some(thing) = field {
                            self.found(*pos, label.len(), thing, None);
                        }
                    }
                    self.expr(value);
                }
            }
            ExprKind::Int(_) | ExprKind::Float | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None => {}
        }
    }

    /// The local a path's first name is: the checker's fact if it has one,
    /// else the scope's.
    fn local(&self, path: &Path) -> Option<Local> {
        let scoped = self.visible(&path.root).cloned();
        match (self.p.annot.local.get(path.id), scoped) {
            (Some(fact), Some(mut local)) => {
                local.ty = known(fact.ty.clone()).or(local.ty);
                Some(local)
            }
            (Some(fact), None) => Some(Local {
                name: path.root.clone(),
                kind: fact.kind,
                pos: fact.pos,
                ty: known(fact.ty.clone()),
                text: String::new(),
                function: self.function.clone(),
            }),
            (None, scoped) => scoped,
        }
    }

    /// Walks a path: what its first name and each `.name` after it are,
    /// then the values in its indexes. Returns what the path names.
    fn path(&mut self, path: &'a Path, role: Role, call: Option<&'a Expr>) -> Option<Thing> {
        let (p, m) = (self.p, self.m);
        let root = path.root.as_str();
        let mut names: Vec<(Pos, usize, Thing)> = Vec::new();
        let mut ty: Option<Type> = None;
        let mut used = 0;
        let field = |k: usize| match path.parts.get(k) {
            Some(PathPart::Field { name, pos }) => Some((name.as_str(), *pos)),
            Some(PathPart::Index { .. } | PathPart::Slice { .. }) | None => None,
        };
        let local = if role == Role::Value { self.local(path) } else { None };
        if let Some(local) = local {
            ty = local.ty.clone();
            names.push((path.root_pos, root.len(), Thing::Local(local)));
        } else if let Some(i) = item_named(p, m, root) {
            names.push((path.root_pos, root.len(), Thing::Item(m, i)));
            (ty, used) = self.inside_item(m, i, path, 0, &mut names);
        } else if let Some(target) = use_target(p, m, root) {
            names.push((path.root_pos, root.len(), Thing::Module(target)));
            used = 1;
            if let Some((name, pos)) = field(0) {
                if let Some(j) = item_named(p, target, name) {
                    names.push((pos, name.len(), Thing::Item(target, j)));
                    (ty, used) = self.inside_item(target, j, path, 1, &mut names);
                }
            }
        } else if role == Role::Callee && crate::builtins::is_builtin(root) {
            names.push((path.root_pos, root.len(), Thing::Builtin(root.to_string())));
        } else if let Some(t) = builtin_type(root) {
            names.push((path.root_pos, root.len(), Thing::BuiltinType(root.to_string())));
            if let (Type::Enum(e), Some((name, pos))) = (&t, field(0)) {
                let variants = p.enums.get(*e).map(|info| info.variants.as_slice()).unwrap_or_default();
                if let Some(k) = variants.iter().position(|v| v == name) {
                    names.push((pos, name.len(), Thing::BuiltinVariant(*e, k)));
                    ty = Some(t.clone());
                }
                used = 1;
            }
        }
        // the parts after what was resolved: fields, indexes and slices
        for part in path.parts.iter().skip(used) {
            match part {
                PathPart::Field { name, pos } => {
                    let Some(Type::Struct(id)) = ty.take() else { break };
                    let k = p.structs.get(id).and_then(|s| s.fields.iter().position(|f| &f.0 == name));
                    let Some(k) = k else { break };
                    let Some(thing) = struct_field(p, id, k) else { break };
                    ty = p.structs.get(id).and_then(|s| s.fields.get(k)).map(|f| f.1.clone()).and_then(known);
                    names.push((*pos, name.len(), thing));
                }
                PathPart::Index { .. } => ty = ty.as_ref().and_then(Type::array_elem).cloned(),
                PathPart::Slice { .. } => {}
            }
        }
        let named = names.last().map(|n| n.2.clone());
        let last = names.len().saturating_sub(1);
        for (k, (pos, len, thing)) in names.into_iter().enumerate() {
            let is_function = k == last && matches!(thing, Thing::Builtin(_) | Thing::Item(..));
            self.found(pos, len, thing, if is_function { call } else { None });
        }
        for part in &path.parts {
            match part {
                PathPart::Index { index, .. } => self.expr(index),
                PathPart::Slice { lo, hi, .. } => {
                    self.expr(lo);
                    self.expr(hi);
                }
                PathPart::Field { .. } => {}
            }
        }
        named
    }

    /// The parts of a path that item `i` of module `im` resolves, from
    /// part `at`: a choice's variant. Returns the value's type so far and
    /// how many parts are used.
    fn inside_item(&self, im: usize, i: usize, path: &Path, at: usize, names: &mut Vec<(Pos, usize, Thing)>) -> (Option<Type>, usize) {
        match item(self.p, im, i) {
            Some(Item::Const(_)) => (const_type(self.p, im, i), at),
            Some(Item::Enum(e)) => {
                if let Some(PathPart::Field { name, pos }) = path.parts.get(at) {
                    if let Some(k) = e.variants.iter().position(|v| &v.name == name) {
                        names.push((*pos, name.len(), Thing::Variant(im, i, k)));
                    }
                }
                (None, at.saturating_add(1))
            }
            Some(Item::Function(_) | Item::Struct(_) | Item::Number(_) | Item::Test(_)) | None => (None, path.parts.len()),
        }
    }
}

/// Where a thing is declared: its module and position, and the length of
/// its name there. Built-ins have no declaration in the program.
pub fn declaration(p: &Program, m: usize, thing: &Thing) -> Option<(usize, Pos, usize)> {
    match thing {
        Thing::Module(t) => Some((*t, Pos::START, 0)),
        Thing::Item(im, i) => item(p, *im, *i)?.name().map(|(name, pos)| (*im, pos, name.len())),
        Thing::Field(im, i, k) => match item(p, *im, *i)? {
            Item::Struct(s) => s.fields.get(*k).map(|f| (*im, f.1, f.0.len())),
            Item::Function(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) | Item::Test(_) => None,
        },
        Thing::Variant(im, i, k) => match item(p, *im, *i)? {
            Item::Enum(e) => e.variants.get(*k).map(|v| (*im, v.pos, v.name.len())),
            Item::Function(_) | Item::Struct(_) | Item::Const(_) | Item::Number(_) | Item::Test(_) => None,
        },
        Thing::VariantField(im, i, k, f) => match item(p, *im, *i)? {
            Item::Enum(e) => e.variants.get(*k)?.fields.get(*f).map(|x| (*im, x.1, x.0.len())),
            Item::Function(_) | Item::Struct(_) | Item::Const(_) | Item::Number(_) | Item::Test(_) => None,
        },
        Thing::Param(im, i, k) => match item(p, *im, *i)? {
            Item::Function(f) => f.params.get(*k).map(|q| (*im, q.pos, q.name.len())),
            Item::Struct(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) | Item::Test(_) => None,
        },
        Thing::Local(local) => {
            let len = if local.kind == LocalKind::Binding { "otherwise".len() } else { local.name.len() };
            Some((m, local.pos, len))
        }
        Thing::BuiltinType(_) | Thing::BuiltinVariant(..) | Thing::BuiltinField(..) | Thing::Builtin(_) => None,
    }
}

/// A parameter as a local, for hover on a call's label.
pub fn param_local(p: &Program, im: usize, i: usize, k: usize) -> Option<Local> {
    let Some(Item::Function(f)) = item(p, im, i) else { return None };
    let q = f.params.get(k)?;
    let ty = p.func_of.get(&(im, i)).and_then(|&fi| p.funcs.get(fi)).and_then(|info| info.params.get(k)).map(|t| t.2.clone());
    Some(Local {
        name: q.name.clone(),
        kind: LocalKind::Param(q.mode),
        pos: q.pos,
        ty: ty.and_then(known),
        text: q.ty.text.clone(),
        function: f.name.clone(),
    })
}
