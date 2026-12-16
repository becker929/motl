//! Program-level checks (SPEC.md section 11.1, steps 3 to 10) and the
//! tables the function checker and the emitter share: modules, structs,
//! enums, functions, constants and tests, plus the annotations the checker
//! leaves on expressions for the emitter.

use std::collections::{HashMap, HashSet};
use std::iter::once;

use crate::ast::*;
use crate::builtins::{is_builtin, is_future_word};
use crate::error::{At, CompileError, Lookup, Pos, Result};
use crate::types::{builtin_type, IntK, Type, BUILTIN_ENUMS, BUILTIN_STRUCTS, BUILTIN_TYPE_NAMES};

pub struct ModInfo {
    /// The module path: `main`, `net.http`.
    pub path: String,
    /// The file as errors name it (`src/net/http.motl`); `None` for a
    /// single file.
    pub file: Option<String>,
    /// The path `#line` directives use.
    pub line_path: String,
    pub ast: Module,
    /// Use name to module index.
    pub use_names: HashMap<String, usize>,
    /// Item name to item.
    pub items: HashMap<String, ItemRef>,
    /// `m_` or `m_net__http__`.
    pub c_prefix: String,
    /// The package it is in (SPEC.md section 12.4): 0 for the first
    /// package, whose tests run.
    pub package: usize,
    /// For a used package's module, its package's name and a `.`, which
    /// its own `use`s start from; empty in the first package.
    pub prefix: String,
    /// The names of the packages its package uses, whose modules it may
    /// `use` by their full paths.
    pub used_packages: Vec<String>,
    /// What came of each `bytes_of(file: ...)` in its constants, by the
    /// path string's id (SPEC.md section 12.5): `None` when the file was
    /// read, and the string now holds its bytes; otherwise the error.
    pub data: HashMap<crate::ast::ExprId, Option<DataError>>,
}

/// Why a data file can't be read: the key of the error at the call, and
/// the values of its message.
pub type DataError = (&'static str, Vec<(&'static str, String)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemRef {
    Func(usize),
    Struct(usize),
    Enum(usize),
    Const(usize),
    Number(usize),
}

/// A number type (SPEC.md section 5.3).
pub struct NumberInfo {
    pub module: usize,
    pub name: String,
    pub public: bool,
    pub base: IntK,
}

pub struct StructInfo {
    /// `None` for the built-in structs (SPEC.md section 5).
    pub module: Option<usize>,
    /// For a variant's data, `choice.variant`.
    pub name: String,
    pub public: bool,
    pub fields: Vec<(String, Type)>,
    /// For each field, whether it is `edit`: a slice whose elements may
    /// change through the struct (SPEC.md section 5.4).
    pub edit: Vec<bool>,
    /// It holds a slice (SPEC.md section 5.4).
    pub holder: bool,
    /// The item that declares it, and for a variant's data, the variant's
    /// index among the choice's variants.
    pub item: usize,
    pub variant: Option<usize>,
}

pub struct EnumInfo {
    /// `None` for the built-in error enums.
    pub module: Option<usize>,
    pub name: String,
    pub public: bool,
    pub variants: Vec<String>,
    /// For each variant, the struct that holds its data, if it has any
    /// (SPEC.md section 5, choices with data).
    pub data: Vec<Option<usize>>,
}

impl EnumInfo {
    /// Whether any variant carries data: then the choice is a struct in C,
    /// with no equality and no conversion.
    pub fn has_data(&self) -> bool {
        self.data.iter().any(Option::is_some)
    }
}

pub struct FuncInfo {
    pub module: usize,
    pub item: usize,
    pub name: String,
    pub public: bool,
    /// Declared `realtime` (SPEC.md section 8.6).
    pub realtime: bool,
    pub params: Vec<(Mode, String, Type)>,
    /// Each parameter's type as written.
    pub texts: Vec<String>,
    /// The result and `fails` types as written.
    pub result_text: String,
    pub fails_text: String,
    pub result: Type,
    pub fails: Option<usize>,
    /// The limit of `recurses N` (SPEC.md section 8.8), once checked.
    pub recurses: Option<u32>,
    /// The number `recurses` gives, a constant's value for `recurses
    /// NAME`, once step 7 has checked the signature.
    pub depth: Option<u64>,
    /// The cycle of calls the function is in, by number, once step 10
    /// has found it: functions in one cycle share it.
    pub cycle: Option<usize>,
}

pub struct ConstInfo {
    pub module: usize,
    pub item: usize,
    pub name: String,
    pub public: bool,
    pub ty: Type,
}

pub struct TestInfo {
    pub module: usize,
    pub item: usize,
}

/// What a path's first name resolved to.
#[derive(Clone, Debug)]
pub enum PathRoot {
    /// A parameter or local.
    Local,
    Const(usize),
    /// A whole path that names an enum variant.
    Variant(usize, u32),
}

#[derive(Clone, Debug)]
pub enum CallTarget {
    User(usize),
    Builtin,
    /// `neg` of a literal: a literal itself.
    NegLiteral,
}

/// How a `let`/`var` with `else`, or a call statement with `else`, unwraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElseKind {
    Fallible,
    Optional,
    /// The value's last index may be out of range (SPEC.md section 7.3).
    Index,
    /// A `set` target's last index may be out of range: the handler is
    /// that index's, not the value's (SPEC.md section 8.3).
    Target,
}

/// A node number that indexes a `Table`.
pub trait NodeId: Copy {
    fn index(self) -> usize;
}

impl NodeId for ExprId {
    fn index(self) -> usize {
        self.0 as usize
    }
}

impl NodeId for StmtId {
    fn index(self) -> usize {
        self.0 as usize
    }
}

impl NodeId for PathId {
    fn index(self) -> usize {
        self.0 as usize
    }
}

/// One fact about the nodes of one kind, in a row per node number.
pub struct Table<I, T> {
    rows: Vec<Option<T>>,
    id: std::marker::PhantomData<I>,
}

impl<I, T> Default for Table<I, T> {
    fn default() -> Self {
        Table { rows: Vec::new(), id: std::marker::PhantomData }
    }
}

impl<I: NodeId, T> Table<I, T> {
    pub fn get(&self, id: I) -> Option<&T> {
        self.rows.get(id.index()).and_then(Option::as_ref)
    }
    pub fn contains(&self, id: I) -> bool {
        self.get(id).is_some()
    }
    pub fn insert(&mut self, id: I, value: T) {
        let i = id.index();
        if self.rows.len() <= i {
            self.rows.resize_with(i.saturating_add(1), || None);
        }
        if let Some(row) = self.rows.get_mut(i) {
            *row = Some(value);
        }
    }
}

/// What the checker learned about the syntax tree, by node number.
#[derive(Default)]
pub struct Annot {
    pub ty: Table<ExprId, Type>,
    pub path: Table<PathId, PathRoot>,
    pub call: Table<ExprId, CallTarget>,
    /// Declared type of a `let`/`mutable`, or the counter type of a `for`.
    pub decl: Table<StmtId, Type>,
    pub else_kind: Table<StmtId, ElseKind>,
    /// The shared argument type of an operation over several types.
    pub operand: Table<ExprId, Type>,
    /// The local a path's first name is, when that is a local: for the
    /// language server's hover and go-to-definition.
    pub local: Table<PathId, LocalRef>,
}

/// A parameter, local, `for` variable or handler's `failure`, as a path
/// names it: where it is declared, what it is, and its type.
#[derive(Clone, Debug)]
pub struct LocalRef {
    pub pos: Pos,
    pub kind: crate::body::LocalKind,
    pub ty: Type,
}

pub struct Program {
    pub modules: Vec<ModInfo>,
    pub structs: Vec<StructInfo>,
    pub enums: Vec<EnumInfo>,
    pub numbers: Vec<NumberInfo>,
    pub funcs: Vec<FuncInfo>,
    pub consts: Vec<ConstInfo>,
    pub tests: Vec<TestInfo>,
    /// (module, item index) to function / constant index.
    pub func_of: HashMap<(usize, usize), usize>,
    pub const_of: HashMap<(usize, usize), usize>,
    pub struct_of: HashMap<(usize, usize), usize>,
    pub annot: Annot,
    /// Whether this is a single file (no `use` possible).
    pub single_file: bool,
}

/// The error ranks of SPEC.md section 11.1 step 7.2: among errors at one
/// position, the lowest rank is reported.
const RANKS: &[&str] = &[
    "unreachable_code", "break_outside", "unknown_name", "unknown_module", "not_public", "unknown_field",
    "unknown_variant", "reserved_name", "unknown_word", "shadowing", "unknown_type", "bad_array_size", "slice_position",
    "handle_in_value", "together_call", "wrong_arity", "wrong_label", "not_callable", "not_realtime", "not_indexable", "unproven_index", "mode_mismatch", "not_a_place",
    "not_assignable", "exclusive_access", "handle_copy", "unhandled_error", "bad_else", "void_value",
    "unused_result", "no_type_context", "variant_data", "array_length", "missing_field", "duplicate_field", "field_order",
    "bad_conversion", "literal_range", "type_mismatch", "data_file",
];

pub fn rank(code: &str) -> usize {
    RANKS.iter().position(|c| *c == code).unwrap_or(RANKS.len())
}

/// Collects the errors of one unit (a statement) and reports the one at the
/// smallest position, ties broken by rank. A compiler bug comes first.
#[derive(Default)]
pub struct Errors {
    pub list: Vec<CompileError>,
}

impl Errors {
    pub fn push(&mut self, e: CompileError) {
        self.list.push(e);
    }
    pub fn flush(&mut self) -> Result<()> {
        let mut list = std::mem::take(&mut self.list);
        list.sort_by_key(|e| (!e.is_bug(), e.pos, rank(&e.code)));
        match list.into_iter().next() {
            Some(first) => Err(first),
            None => Ok(()),
        }
    }
}

pub fn err<T>(key: &str, pos: Pos, vars: &[(&str, &str)]) -> Result<T> {
    Err(CompileError::new(key, pos, vars))
}

pub fn levenshtein(a: &[u8], b: &[u8]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let Some((first, rest)) = row.split_first_mut() else { break };
        let mut diagonal = *first;
        *first = i + 1;
        let mut left = *first;
        for (cell, &cb) in rest.iter_mut().zip(b) {
            let above = *cell;
            *cell = (above + 1).min(left + 1).min(diagonal + usize::from(ca != cb));
            diagonal = above;
            left = *cell;
        }
    }
    row.last().copied().unwrap_or(0)
}

/// The closest candidate within distance 2; ties go to byte order.
pub fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    candidates
        .filter(|c| *c != name)
        .map(|c| (levenshtein(name.as_bytes(), c.as_bytes()), c))
        .filter(|&(d, _)| d <= 2)
        .min()
        .map(|(_, c)| c)
}

/// `a`, `a` and `b`, `a`, `b` and `c`: each in backticks.
pub fn list_and(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("`{i}`")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn reserved_key(name: &str) -> Option<&'static str> {
    if BUILTIN_TYPE_NAMES.contains(&name) {
        Some("reserved_name.type")
    } else if is_future_word(name) {
        Some("reserved_name.future")
    } else if is_builtin(name) {
        Some("reserved_name.builtin")
    } else {
        None
    }
}

pub fn reserved(name: &str, pos: Pos, kind: &str) -> Option<CompileError> {
    reserved_key(name).map(|key| CompileError::new(key, pos, &[("name", name), ("kind", kind)]))
}

/// Where a type appears, for the slice and handle rules.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TypePlace {
    Param,
    Result,
    Var,
    /// A `let` that isn't a slice: a struct that holds a slice may be its type.
    Let,
    /// A struct's field: a slice may be its type (SPEC.md section 5.4).
    Field,
    /// A variant's field, a constant: no handles, no slices.
    Value,
    /// The target of a conversion.
    Convert,
}

impl Program {
    /// Module `m`.
    #[track_caller]
    pub fn module(&self, m: usize) -> Result<&ModInfo> {
        self.modules.at(m)
    }

    /// A type as MotL writes it, from module `m`, without backticks.
    pub fn show_bare(&self, t: &Type, m: usize) -> String {
        match t {
            Type::Int(k) => k.name().to_string(),
            Type::F32 => "f32".to_string(),
            Type::F64 => "f64".to_string(),
            Type::Bool => "bool".to_string(),
            Type::Array(n, e) => format!("array {n} of {}", self.show_bare(e, m)),
            Type::Slice(e) => format!("slice of {}", self.show_bare(e, m)),
            Type::Optional(e) => format!("optional {}", self.show_bare(e, m)),
            Type::Struct(id) => match self.structs.get(*id) {
                Some(StructInfo { module: None, name, .. }) => name.clone(),
                Some(StructInfo { module: Some(owner), name, .. }) => self.qualify(*owner, name, m),
                None => "unknown".to_string(),
            },
            Type::Enum(id) => match self.enums.get(*id) {
                Some(EnumInfo { module: None, name, .. }) => name.clone(),
                Some(EnumInfo { module: Some(owner), name, .. }) => self.qualify(*owner, name, m),
                None => "unknown".to_string(),
            },
            Type::Number(id, _) => match self.numbers.get(*id) {
                Some(n) => self.qualify(n.module, &n.name, m),
                None => "unknown".to_string(),
            },
            Type::Handle(h) => h.name().to_string(),
            Type::Queue(e) => format!("queue of {}", self.show_bare(e, m)),
            Type::Table(e) => format!("table of {}", self.show_bare(e, m)),
            Type::List(e) => format!("list of {}", self.show_bare(e, m)),
            Type::Void => "void".to_string(),
            Type::Str => "a string".to_string(),
            Type::IntLit => "a whole number".to_string(),
            Type::FloatLit => "a float".to_string(),
            Type::NoneLit => "none".to_string(),
            Type::FillLit => "an array".to_string(),
            Type::Unknown => "unknown".to_string(),
        }
    }

    /// A type as messages show it: in backticks, except the literal kinds.
    pub fn show(&self, t: &Type, m: usize) -> String {
        match t {
            Type::Str | Type::IntLit | Type::FloatLit | Type::FillLit => self.show_bare(t, m),
            Type::Int(_)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Array(..)
            | Type::Slice(_)
            | Type::Optional(_)
            | Type::Struct(_)
            | Type::Enum(_)
            | Type::Number(..)
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::List(_)
            | Type::Void
            | Type::NoneLit
            | Type::Unknown => format!("`{}`", self.show_bare(t, m)),
        }
    }

    fn qualify(&self, owner: usize, name: &str, m: usize) -> String {
        if owner == m {
            return name.to_string();
        }
        let Some(module) = self.modules.get(m) else { return name.to_string() };
        let mut uses: Vec<(&String, &usize)> = module.use_names.iter().collect();
        uses.sort();
        if let Some((use_name, _)) = uses.iter().find(|(_, &target)| target == owner) {
            return format!("{use_name}.{name}");
        }
        let last = self.modules.get(owner).and_then(|o| o.path.rsplit('.').next()).unwrap_or("");
        format!("{last}.{name}")
    }

    /// A user function's signature, as messages show it.
    pub fn func_signature(&self, f: usize, shown_name: &str, m: usize) -> String {
        let Some(info) = self.funcs.get(f) else { return format!("`{shown_name}`") };
        // A type that didn't resolve is shown as written.
        let shown = |t: &Type, text: &str| if t.unknown() { text.to_string() } else { self.show_bare(t, m) };
        let params: Vec<String> = info
            .params
            .iter()
            .zip(&info.texts)
            .map(|((mode, name, t), text)| {
                let prefix = format!("{} ", mode.word());
                format!("{prefix}{name}: {}", shown(t, text))
            })
            .collect();
        let result = if info.result == Type::Void {
            String::new()
        } else {
            format!(" returns {}", shown(&info.result, &info.result_text))
        };
        let fails = match (info.fails, info.fails_text.is_empty()) {
            (Some(e), _) => format!(" fails {}", self.show_bare(&Type::Enum(e), m)),
            (None, false) => format!(" fails {}", info.fails_text),
            (None, true) => String::new(),
        };
        let takes = if params.is_empty() { String::new() } else { format!(" takes {}", params.join(", ")) };
        format!("`{shown_name}{takes}{result}{fails}`")
    }

    /// The `${modules}` sentence of `unknown_module`.
    /// The modules module `m` may use, as it names them (SPEC.md section
    /// 12.4), in a sentence.
    pub fn modules_sentence(&self, m: usize) -> String {
        if self.single_file {
            return String::new();
        }
        let Some(from) = self.modules.get(m) else { return String::new() };
        let paths: Vec<String> = self
            .modules
            .iter()
            .filter_map(|md| {
                if md.package == from.package {
                    return Some(md.path.strip_prefix(from.prefix.as_str()).unwrap_or(&md.path).to_string());
                }
                let name = md.prefix.strip_suffix('.')?;
                from.used_packages.iter().any(|u| u == name).then(|| md.path.clone())
            })
            .collect();
        format!("The modules are {}.", list_and(&paths))
    }

    /// Resolves a type expression in module `m`, pushing every error.
    /// `owner` names what is declared, for `handle_in_value`'s example.
    pub fn resolve_type(&self, te: &TypeExpr, m: usize, place: TypePlace, owner: &str, errs: &mut Errors) -> Type {
        self.resolve(te, m, place, true, owner, errs)
    }

    fn resolve(&self, te: &TypeExpr, m: usize, place: TypePlace, top: bool, owner: &str, errs: &mut Errors) -> Type {
        match &te.kind {
            TypeExprKind::Array { size, size_pos, size_text, elem } => {
                if size_text.is_empty() {
                    errs.push(CompileError::new("bad_array_size.missing", *size_pos, &[]));
                } else if *size == 0 || *size > 4294967295 {
                    errs.push(CompileError::new("bad_array_size", *size_pos, &[("text", size_text)]));
                }
                let e = self.resolve(elem, m, place, false, owner, errs);
                if e.unknown() {
                    return Type::Unknown;
                }
                Type::Array(*size, std::rc::Rc::new(e))
            }
            TypeExprKind::Slice(elem) => {
                // A function may return fixed text, `slice of u8` (SPEC.md section 8.1).
                let text = matches!(&elem.kind, TypeExprKind::Named { module: None, name, .. } if name == "u8");
                let result = top && place == TypePlace::Result && text;
                if !(top && matches!(place, TypePlace::Param | TypePlace::Field)) && !result {
                    errs.push(CompileError::new("slice_position.type", te.pos, &[]));
                }
                let e = self.resolve(elem, m, place, false, owner, errs);
                if e.unknown() {
                    return Type::Unknown;
                }
                Type::Slice(std::rc::Rc::new(e))
            }
            TypeExprKind::Optional(inner) => {
                let e = self.resolve(inner, m, place, false, owner, errs);
                if e.unknown() {
                    return Type::Unknown;
                }
                if let Type::Optional(_) = e {
                    let shown = self.show(&e, m);
                    errs.push(CompileError::new("unknown_type.nested_optional", inner.pos, &[("type", &shown)]));
                    return Type::Unknown;
                }
                Type::Optional(std::rc::Rc::new(e))
            }
            TypeExprKind::List(elem) => {
                // a parameter, a struct's field, or a `mutable` that holds
                // `list_create` (SPEC.md sections 5 and 9.11)
                if !(top && matches!(place, TypePlace::Param | TypePlace::Field | TypePlace::Var)) {
                    errs.push(CompileError::new("slice_position.list", te.pos, &[]));
                }
                let e = self.resolve(elem, m, place, false, owner, errs);
                if e.unknown() {
                    return Type::Unknown;
                }
                Type::List(std::rc::Rc::new(e))
            }
            TypeExprKind::Queue(inner) | TypeExprKind::Table(inner) => {
                // a handle, held where any handle may be (SPEC.md section 5)
                let ok = top && matches!(place, TypePlace::Param | TypePlace::Result | TypePlace::Var | TypePlace::Convert);
                let e = self.resolve(inner, m, place, false, owner, errs);
                if e.unknown() {
                    return Type::Unknown;
                }
                let table = matches!(te.kind, TypeExprKind::Table(_));
                let t = if table { Type::Table(std::rc::Rc::new(e)) } else { Type::Queue(std::rc::Rc::new(e)) };
                if !ok {
                    let bare = self.show_bare(&t, m);
                    let shown = format!("`{bare}`");
                    let example = match (owner.is_empty(), table) {
                        (false, _) => owner,
                        (true, true) => "entries",
                        (true, false) => "messages",
                    };
                    errs.push(CompileError::new(
                        "handle_in_value",
                        te.pos,
                        &[("type", &shown), ("type_bare", &bare), ("example", example)],
                    ));
                }
                t
            }
            TypeExprKind::Named { module, name, name_pos } => {
                let t = match module {
                    None => self.named_type(name, *name_pos, m, errs),
                    Some((use_name, use_pos)) => self.qualified_type(use_name, *use_pos, name, *name_pos, m, errs),
                };
                if let Type::Handle(h) = &t {
                    let ok = top && matches!(place, TypePlace::Param | TypePlace::Result | TypePlace::Var | TypePlace::Convert);
                    if !ok {
                        let shown = format!("`{}`", h.name());
                        let example = if owner.is_empty() { h.name() } else { owner };
                        errs.push(CompileError::new(
                            "handle_in_value",
                            *name_pos,
                            &[("type", &shown), ("type_bare", h.name()), ("example", example)],
                        ));
                    }
                }
                // A struct that holds a slice lives only as long as what was passed into it: a
                // parameter, a `let` or a `mutable` (SPEC.md section 5.4).
                if let Type::Struct(id) = &t {
                    let ok = top && matches!(place, TypePlace::Param | TypePlace::Var | TypePlace::Let);
                    if !ok && self.structs.get(*id).is_some_and(|s| s.holder) {
                        let shown = self.show_bare(&t, m);
                        errs.push(CompileError::new("slice_position.holder", *name_pos, &[("type", &shown)]));
                    }
                }
                t
            }
        }
    }

    pub fn named_type(&self, name: &str, pos: Pos, m: usize, errs: &mut Errors) -> Type {
        if let Some(t) = builtin_type(name) {
            return t;
        }
        let Some(module) = self.modules.get(m) else {
            errs.push(CompileError::bug(pos));
            return Type::Unknown;
        };
        match module.items.get(name) {
            Some(ItemRef::Struct(id)) => return Type::Struct(*id),
            Some(ItemRef::Enum(id)) => return Type::Enum(*id),
            Some(ItemRef::Number(id)) => return self.number_type(*id),
            Some(ItemRef::Func(_) | ItemRef::Const(_)) | None => {}
        }
        let mut candidates: Vec<&str> = BUILTIN_TYPE_NAMES.iter().copied().filter(|n| *n != "str").collect();
        for (n, item) in &module.items {
            if matches!(item, ItemRef::Struct(_) | ItemRef::Enum(_) | ItemRef::Number(_)) {
                candidates.push(n);
            }
        }
        let n = ("name", name);
        let e = if matches!(
            name,
            "int" | "long" | "short" | "char" | "byte" | "float" | "double" | "string" | "str" | "usize" | "isize"
                | "size_t" | "uint" | "int64" | "uint64" | "boolean"
        ) {
            CompileError::new("unknown_type.foreign", pos, &[n])
        } else if let Some(s) = closest(name, candidates.into_iter()) {
            CompileError::new("unknown_type.suggest", pos, &[n, ("s", s)])
        } else {
            CompileError::new("unknown_type", pos, &[n])
        };
        errs.push(e);
        Type::Unknown
    }

    fn qualified_type(&self, use_name: &str, use_pos: Pos, name: &str, pos: Pos, m: usize, errs: &mut Errors) -> Type {
        let Some(&target) = self.modules.get(m).and_then(|md| md.use_names.get(use_name)) else {
            let modules = self.modules_sentence(m);
            errs.push(CompileError::new("unknown_module", use_pos, &[("module", use_name), ("modules", &modules)]));
            return Type::Unknown;
        };
        let public = |public: Option<bool>, errs: &mut Errors| {
            if public.is_none() {
                errs.push(CompileError::bug(pos));
            }
            public.unwrap_or(false)
        };
        let (t, public) = match self.modules.get(target).and_then(|md| md.items.get(name)) {
            Some(ItemRef::Struct(id)) => (Type::Struct(*id), public(self.structs.get(*id).map(|s| s.public), errs)),
            Some(ItemRef::Enum(id)) => (Type::Enum(*id), public(self.enums.get(*id).map(|e| e.public), errs)),
            Some(ItemRef::Number(id)) => (self.number_type(*id), public(self.numbers.get(*id).map(|n| n.public), errs)),
            Some(ItemRef::Func(_) | ItemRef::Const(_)) | None => {
                errs.push(CompileError::new("unknown_type", pos, &[("name", &format!("{use_name}.{name}"))]));
                return Type::Unknown;
            }
        };
        if !public {
            errs.push(CompileError::new("not_public", pos, &[("module", use_name), ("name", name)]));
            return Type::Unknown;
        }
        t
    }

    /// Number type `id` (SPEC.md section 5.3).
    pub fn number_type(&self, id: usize) -> Type {
        self.numbers.get(id).map_or(Type::Unknown, |n| Type::Number(id, n.base))
    }

    /// Resolves a type without reporting anything (for signatures used
    /// before their own checks run).
    pub fn quiet_type(&self, te: &TypeExpr, m: usize, place: TypePlace) -> Type {
        let mut errs = Errors::default();
        self.resolve_type(te, m, place, "", &mut errs)
    }

    pub fn error_in(&self, m: usize, mut e: CompileError) -> CompileError {
        e.path = self.modules.get(m).and_then(|md| md.file.clone());
        e
    }
}

/// Builds the tables and runs the checks of SPEC.md section 11.1 steps 3
/// to 10. `program` is true for a single file or a `program` package;
/// `testing` for `motlc test`.
pub fn check(modules: Vec<ModInfo>, single_file: bool, program: bool, testing: bool) -> Result<Program> {
    let (p, checked) = check_keeping(modules, single_file, program, testing);
    checked.map(|()| p)
}

/// [`check`], keeping the program when it finds an error: its tables then
/// hold what the checks learned before it. The language server uses them.
pub fn check_keeping(modules: Vec<ModInfo>, single_file: bool, program: bool, testing: bool) -> (Program, Result<()>) {
    let mut p = new_program(modules, single_file);
    let checked = checks(&mut p, program, testing);
    (p, checked)
}

/// Steps 3 to 5 only (`motlc names --declarations`).
pub fn check_declarations(modules: Vec<ModInfo>, single_file: bool) -> Result<Program> {
    let mut p = new_program(modules, single_file);
    declare(&mut p).map(|()| p)
}

/// The tables before any check: the built-in structs and choices.
fn new_program(modules: Vec<ModInfo>, single_file: bool) -> Program {
    Program {
        modules,
        structs: BUILTIN_STRUCTS
            .iter()
            .map(|(name, _, fields)| StructInfo {
                module: None,
                name: name.to_string(),
                public: true,
                fields: fields.iter().map(|(f, k)| (f.to_string(), Type::Int(*k))).collect(),
                edit: vec![false; fields.len()],
                holder: false,
                item: 0,
                variant: None,
            })
            .collect(),
        enums: BUILTIN_ENUMS
            .iter()
            .map(|(name, variants)| EnumInfo {
                module: None,
                name: name.to_string(),
                public: true,
                variants: variants.iter().map(|v| v.to_string()).collect(),
                data: vec![None; variants.len()],
            })
            .collect(),
        numbers: Vec::new(),
        funcs: Vec::new(),
        consts: Vec::new(),
        tests: Vec::new(),
        func_of: HashMap::new(),
        const_of: HashMap::new(),
        struct_of: HashMap::new(),
        annot: Annot::default(),
        single_file,
    }
}

fn checks(p: &mut Program, program: bool, testing: bool) -> Result<()> {
    let in_module = |p: &Program, m: usize, r: Result<()>| r.map_err(|e| p.error_in(m, e));
    declare(p)?;
    struct_literals(p);

    // Signatures, quietly, so calls can be checked before their callee.
    for (m, module) in p.modules.iter().enumerate() {
        for (i, item) in module.ast.items.iter().enumerate() {
            if let Item::Function(f) = item {
                let params = f.params.iter().map(|q| (q.mode, q.name.clone(), p.quiet_type(&q.ty, m, TypePlace::Param))).collect();
                let result = f.result.as_ref().map_or(Type::Void, |t| p.quiet_type(t, m, TypePlace::Result));
                let fails = match f.fails.as_ref().map(|t| p.quiet_type(t, m, TypePlace::Value)) {
                    Some(Type::Enum(e)) => Some(e),
                    _ => None,
                };
                let texts = f.params.iter().map(|q| q.ty.text.clone()).collect();
                let result_text = f.result.as_ref().map_or(String::new(), |t| t.text.clone());
                let fails_text = f.fails.as_ref().map_or(String::new(), |t| t.text.clone());
                let info = FuncInfo { module: m, item: i, name: f.name.clone(), public: f.public, realtime: f.realtime, params, texts, result_text, fails_text, result, fails, recurses: None, depth: None, cycle: None };
                p.func_of.insert((m, i), p.funcs.len());
                p.funcs.push(info);
            }
        }
    }

    // Step 6: constants.
    for m in 0..p.modules.len() {
        let r = crate::body::constants(p, m);
        in_module(p, m, r)?;
    }

    // Step 7: functions and tests, in check order.
    let mut calls: Vec<(usize, usize, Pos)> = Vec::new();
    let mut mentioned: Vec<HashSet<String>> = vec![HashSet::new(); p.modules.len()];
    let mut node = 0;
    let mut node_name: Vec<(usize, String)> = Vec::new();
    let mut node_func: Vec<Option<usize>> = Vec::new();
    let mut func_node: HashMap<usize, usize> = HashMap::new();
    let mut units: Vec<(usize, usize)> = Vec::new();
    for (m, module) in p.modules.iter().enumerate() {
        for (i, item) in module.ast.items.iter().enumerate() {
            match item {
                Item::Function(_) => {
                    let f = *p.func_of.lookup(&(m, i))?;
                    func_node.insert(f, node);
                    node_func.push(Some(f));
                    node_name.push((m, item.name().map_or(String::new(), |n| n.0.to_string())));
                }
                Item::Test(_) => {
                    // only the first package's tests run (SPEC.md section 12.4)
                    if module.package == 0 {
                        p.tests.push(TestInfo { module: m, item: i });
                    }
                    node_func.push(None);
                    node_name.push((m, String::new()));
                }
                Item::Struct(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) => continue,
            }
            node += 1;
            units.push((m, i));
        }
    }
    for (current, (m, i)) in units.into_iter().enumerate() {
        let mut fn_calls = Vec::new();
        let r = crate::body::check_function(p, m, i, &mut fn_calls);
        in_module(p, m, r)?;
        for (callee, pos) in fn_calls {
            calls.push((current, *func_node.lookup(&callee)?, pos));
        }
    }

    // Step 8: unused uses.
    for (names, module) in mentioned.iter_mut().zip(&p.modules) {
        mentions(&module.ast, names);
    }
    for (m, (module, names)) in p.modules.iter().zip(&mentioned).enumerate() {
        for u in &module.ast.uses {
            if !names.contains(u.name()) {
                let e = CompileError::new("unused_use", u.pos(), &[("module", u.name())]);
                return Err(p.error_in(m, e));
            }
        }
    }

    // Step 9: main.
    let main_module = p.modules.iter().position(|md| md.path == "main");
    let main_fn = main_module.and_then(|m| p.modules.get(m)).and_then(|md| match md.items.get("main") {
        Some(ItemRef::Func(f)) => Some(*f),
        Some(ItemRef::Struct(_) | ItemRef::Enum(_) | ItemRef::Const(_) | ItemRef::Number(_)) | None => None,
    });
    match main_fn {
        None if program && !testing => {
            return match main_module.and_then(|m| p.modules.get(m).map(|md| (m, md))) {
                Some((m, md)) => Err(p.error_in(m, CompileError::new("missing_main", md.ast.end, &[]))),
                None => {
                    let mut e = CompileError::new("missing_main", Pos::START, &[]);
                    e.path = Some("motl.toml".to_string());
                    Err(e)
                }
            };
        }
        None => {}
        Some(f) => {
            let info = p.funcs.at(f)?;
            if let Item::Function(func) = p.module(info.module)?.ast.items.at(info.item)? {
                let key = if !func.params.is_empty() {
                    Some("bad_main.parameters")
                } else if func.result.is_some() {
                    Some("bad_main.result")
                } else if func.fails.is_some() {
                    Some("bad_main.fails")
                } else {
                    None
                };
                if let Some(key) = key {
                    return Err(p.error_in(info.module, CompileError::new(key, func.name_pos, &[])));
                }
            }
        }
    }

    // Step 10: recursion (SPEC.md section 8.8).
    let cycles = cycles_of(node, &calls);
    let header = |p: &Program, n: usize| -> Result<Option<(usize, u64, String, Pos)>> {
        let Some(f) = *node_func.at(n)? else { return Ok(None) };
        let info = p.funcs.at(f)?;
        let Item::Function(decl) = p.module(info.module)?.ast.items.at(info.item)? else {
            return Err(CompileError::bug(Pos::START));
        };
        Ok(decl.recurses.as_ref().map(|r| (f, info.depth.unwrap_or(r.value), r.text.clone(), r.pos)))
    };
    let mut unbounded = None;
    for &(from, to, pos) in &calls {
        if cycles.at(from)?.is_some() && cycles.at(from)? == cycles.at(to)? && header(p, from)?.is_none() {
            unbounded = Some((from, to, pos));
            break;
        }
    }
    if let Some((from, to, pos)) = unbounded {
        let (m, caller) = node_name.at(from)?;
        let caller_shown = if caller.is_empty() { "this test".to_string() } else { caller.clone() };
        let in_test: &[(&str, &str)] = if caller.is_empty() { &[("in_test", "1")] } else { &[] };
        let e = if from == to {
            let mut vars = vec![("fn", caller_shown.as_str())];
            vars.extend_from_slice(in_test);
            CompileError::new("recursion.self", pos, &vars)
        } else {
            let callee = &node_name.at(to)?.1;
            let mut vars = vec![("fn", caller_shown.as_str()), ("callee", callee.as_str())];
            vars.extend_from_slice(in_test);
            CompileError::new("recursion.cycle", pos, &vars)
        };
        return Err(p.error_in(*m, e));
    }
    for n in 0..node {
        let Some((f, value, text, pos)) = header(p, n)? else { continue };
        let Some(cycle) = *cycles.at(n)? else {
            let (m, name) = node_name.at(n)?;
            let e = CompileError::new("recursion.unneeded", pos, &[("fn", name), ("text", &text)]);
            return Err(p.error_in(*m, e));
        };
        let info = p.funcs.at_mut(f)?;
        info.recurses = u32::try_from(value).ok();
        info.cycle = Some(cycle);
    }
    Ok(())
}

/// Steps 3 to 5 of SPEC.md section 11.1: `use` lines, item names, and
/// the fields and variants of structs and choices. `motlc names
/// --declarations` stops after them.
fn declare(p: &mut Program) -> Result<()> {
    let in_module = |p: &Program, m: usize, r: Result<()>| r.map_err(|e| p.error_in(m, e));

    // Step 3: use declarations.
    for m in 0..p.modules.len() {
        let r = check_uses(p, m);
        in_module(p, m, r)?;
    }
    if let Some((m, e)) = module_cycle(p) {
        return Err(p.error_in(m, e));
    }

    // Step 4: item names.
    for m in 0..p.modules.len() {
        let r = item_names(p, m);
        in_module(p, m, r)?;
    }
    for (m, module) in p.modules.iter().enumerate() {
        let mut seen: HashMap<&str, Pos> = HashMap::new();
        for item in &module.ast.items {
            if let Item::Test(t) = item {
                if let Some(first) = seen.get(t.desc.as_str()) {
                    let line = first.line.to_string();
                    let e = CompileError::new("duplicate_test", t.pos, &[("desc", &t.desc), ("line", &line)]);
                    return Err(p.error_in(m, e));
                }
                seen.insert(&t.desc, t.pos);
            }
        }
    }

    // Step 5: structs and enums.
    for m in 0..p.modules.len() {
        let r = declarations(p, m);
        in_module(p, m, r)?;
    }
    recursive_types(p)
}

/// For each node, the cycle of calls it is in, by number: nodes that
/// reach each other share one, and a node that calls itself has one of
/// its own. `None` for a node in no cycle. Tarjan's algorithm, kept on a
/// stack of its own rather than the compiler's.
fn cycles_of(count: usize, calls: &[(usize, usize, Pos)]) -> Vec<Option<usize>> {
    let mut edges = vec![Vec::new(); count];
    let mut looped = vec![false; count];
    for &(from, to, _) in calls {
        if let Some(out) = edges.get_mut(from) {
            out.push(to);
        }
        if from == to {
            if let Some(l) = looped.get_mut(from) {
                *l = true;
            }
        }
    }
    let mut index = vec![usize::MAX; count];
    let mut low = vec![0usize; count];
    let mut on_stack = vec![false; count];
    let mut stack: Vec<usize> = Vec::new();
    let mut found: Vec<Option<usize>> = vec![None; count];
    let mut next_index = 0;
    let mut next_cycle = 0;
    for start in 0..count {
        if index.get(start) != Some(&usize::MAX) {
            continue;
        }
        // (node, how many of its edges are done)
        let mut work: Vec<(usize, usize)> = vec![(start, 0)];
        while let Some(&mut (v, ref mut done)) = work.last_mut() {
            if *done == 0 && index.get(v) == Some(&usize::MAX) {
                if let (Some(i), Some(l), Some(o)) = (index.get_mut(v), low.get_mut(v), on_stack.get_mut(v)) {
                    (*i, *l, *o) = (next_index, next_index, true);
                }
                next_index += 1;
                stack.push(v);
            }
            let out = edges.get(v).map_or(&[] as &[usize], Vec::as_slice);
            if let Some(&w) = out.get(*done) {
                *done += 1;
                if index.get(w) == Some(&usize::MAX) {
                    work.push((w, 0));
                } else if on_stack.get(w) == Some(&true) {
                    let wi = index.get(w).copied().unwrap_or(0);
                    if let Some(l) = low.get_mut(v) {
                        *l = (*l).min(wi);
                    }
                }
                continue;
            }
            work.pop();
            let lv = low.get(v).copied().unwrap_or(0);
            if let Some(&(parent, _)) = work.last() {
                if let Some(l) = low.get_mut(parent) {
                    *l = (*l).min(lv);
                }
            }
            if Some(&lv) == index.get(v) {
                let mut members = Vec::new();
                while let Some(w) = stack.pop() {
                    if let Some(o) = on_stack.get_mut(w) {
                        *o = false;
                    }
                    members.push(w);
                    if w == v {
                        break;
                    }
                }
                if members.len() > 1 || looped.get(v) == Some(&true) {
                    for w in members {
                        if let Some(c) = found.get_mut(w) {
                            *c = Some(next_cycle);
                        }
                    }
                    next_cycle += 1;
                }
            }
        }
    }
    found
}

fn check_uses(p: &mut Program, m: usize) -> Result<()> {
    let own_path = p.module(m)?.path.clone();
    let uses: Vec<(String, Pos, String, Pos)> = p
        .module(m)?
        .ast
        .uses
        .iter()
        .map(|decl| (decl.path(), decl.pos(), decl.name().to_string(), decl.parts.last().map_or(Pos::START, |x| x.1)))
        .collect();
    let mut seen: HashMap<String, Pos> = HashMap::new();
    for (path, first_pos, name, last_pos) in uses {
        if p.single_file {
            return err("unknown_module.single_file", first_pos, &[]);
        }
        // a module of its own package, by its path there, or of a package
        // its package uses, by its full path (SPEC.md section 12.4)
        let (package, prefix, used) = {
            let md = p.module(m)?;
            (md.package, md.prefix.clone(), md.used_packages.clone())
        };
        let own = format!("{prefix}{path}");
        if own == own_path {
            return err("unknown_module.self", first_pos, &[]);
        }
        let first_part = path.split('.').next().unwrap_or("");
        let used_prefix = format!("{first_part}.");
        let target = p.modules.iter().position(|md| md.package == package && md.path == own).or_else(|| {
            let visible = used.iter().any(|u| u == first_part);
            p.modules.iter().position(|md| visible && md.prefix == used_prefix && md.path == path)
        });
        let Some(target) = target else {
            let modules = p.modules_sentence(m);
            return err("unknown_module", first_pos, &[("module", &path), ("modules", &modules)]);
        };
        if let Some(first) = seen.get(&name) {
            return err("duplicate_use", first_pos, &[("module", &name), ("line", &first.line.to_string())]);
        }
        if let Some(e) = reserved(&name, last_pos, "module name") {
            return Err(e);
        }
        seen.insert(name.clone(), first_pos);
        p.modules.at_mut(m)?.use_names.insert(name, target);
    }
    Ok(())
}

fn module_cycle(p: &Program) -> Option<(usize, CompileError)> {
    let target_of = |m: usize, u: &Use| p.modules.get(m).and_then(|md| md.use_names.get(u.name())).copied();
    let uses_of = |m: usize| p.modules.get(m).map_or(&[] as &[Use], |md| md.ast.uses.as_slice());
    for (m, module) in p.modules.iter().enumerate() {
        for u in &module.ast.uses {
            let Some(t) = target_of(m, u) else { continue };
            // Breadth-first from the target back to m.
            let mut prev: HashMap<usize, usize> = HashMap::new();
            let mut queue = std::collections::VecDeque::from([t]);
            let mut seen = HashSet::from([t]);
            let mut found = t == m;
            while let Some(x) = queue.pop_front() {
                if x == m {
                    found = true;
                    break;
                }
                for v in uses_of(x) {
                    if let Some(y) = target_of(x, v) {
                        if seen.insert(y) {
                            prev.insert(y, x);
                            queue.push_back(y);
                        }
                    }
                }
            }
            if found {
                // From m back to t, then the cycle forward: m, t, ..., m.
                let mut back = Vec::new();
                let mut x = m;
                while x != t {
                    let Some(&before) = prev.get(&x) else { return Some((m, CompileError::bug(u.pos()))) };
                    x = before;
                    back.push(x);
                }
                let forward = once(m).chain(back.into_iter().rev()).chain(once(m));
                let path: Vec<String> =
                    forward.map(|i| format!("`{}`", p.modules.get(i).map_or("", |md| md.path.as_str()))).collect();
                let e = CompileError::new("module_cycle", u.pos(), &[("path", &path.join(" → "))]);
                return Some((m, e));
            }
        }
    }
    None
}

fn item_names(p: &mut Program, m: usize) -> Result<()> {
    // names are made of the words of the module's own package
    crate::words::select(p.module(m)?.package);
    let mut names: HashMap<String, (&'static str, Pos)> = HashMap::new();
    for u in &p.module(m)?.ast.uses {
        names.entry(u.name().to_string()).or_insert(("module name", u.pos()));
    }
    let mut items: HashMap<String, ItemRef> = HashMap::new();
    for item in &p.module(m)?.ast.items {
        let Some((name, pos)) = item.name() else { continue };
        let kind = item.kind();
        if let Some(e) = reserved(name, pos, kind) {
            return Err(e);
        }
        if let Some(e) = crate::words::check(name, pos) {
            return Err(e);
        }
        if let Some((first_kind, first_pos)) = names.get(name) {
            let line = first_pos.line.to_string();
            if kind == "function" && *first_kind == "function" {
                return err("duplicate_function", pos, &[("name", name), ("line", &line)]);
            }
            return err("duplicate_name", pos, &[("name", name), ("kind", first_kind), ("line", &line)]);
        }
        names.insert(name.to_string(), (kind, pos));
        let r = match item {
            Item::Function(_) => ItemRef::Func(usize::MAX),
            Item::Struct(_) => ItemRef::Struct(usize::MAX),
            Item::Enum(_) => ItemRef::Enum(usize::MAX),
            Item::Const(_) => ItemRef::Const(usize::MAX),
            Item::Number(_) => ItemRef::Number(usize::MAX),
            Item::Test(_) => continue,
        };
        items.insert(name.to_string(), r);
    }
    // Assign table indices in module order and source order.
    let mut func_count = p.funcs.len() + p.modules.iter().take(m).map(|md| count_fns(&md.ast)).sum::<usize>();
    let module = p.modules.at(m)?;
    for (i, item) in module.ast.items.iter().enumerate() {
        match item {
            Item::Function(f) => {
                items.insert(f.name.clone(), ItemRef::Func(func_count));
                func_count += 1;
            }
            Item::Struct(s) => {
                items.insert(s.name.clone(), ItemRef::Struct(p.structs.len()));
                p.struct_of.insert((m, i), p.structs.len());
                let public = s.public;
                let edit = s.edit.iter().map(Option::is_some).collect();
                let holder = s.fields.iter().any(|f| matches!(f.2.kind, TypeExprKind::Slice(_) | TypeExprKind::List(_)));
                let name = s.name.clone();
                p.structs.push(StructInfo { module: Some(m), name, public, fields: Vec::new(), edit, holder, item: i, variant: None });
            }
            Item::Enum(e) => {
                items.insert(e.name.clone(), ItemRef::Enum(p.enums.len()));
                let mut data = Vec::new();
                for (k, v) in e.variants.iter().enumerate() {
                    if v.fields.is_empty() {
                        data.push(None);
                        continue;
                    }
                    data.push(Some(p.structs.len()));
                    let name = format!("{}.{}", e.name, v.name);
                    let edit = vec![false; v.fields.len()];
                    let fields = Vec::new();
                    let (public, holder, variant) = (e.public, false, Some(k));
                    p.structs.push(StructInfo { module: Some(m), name, public, fields, edit, holder, item: i, variant });
                }
                p.enums.push(EnumInfo {
                    module: Some(m),
                    name: e.name.clone(),
                    public: e.public,
                    variants: e.variants.iter().map(|v| v.name.clone()).collect(),
                    data,
                });
            }
            Item::Const(c) => {
                items.insert(c.name.clone(), ItemRef::Const(p.consts.len()));
                p.consts.push(ConstInfo { module: m, item: 0, name: c.name.clone(), public: c.public, ty: Type::Unknown });
            }
            Item::Number(n) => {
                items.insert(n.name.clone(), ItemRef::Number(p.numbers.len()));
                // a base that isn't an integer type is reported in step 5
                let base = builtin_type(&n.base).and_then(|t| t.int()).unwrap_or(IntK::U64);
                p.numbers.push(NumberInfo { module: m, name: n.name.clone(), public: n.public, base });
            }
            Item::Test(_) => {}
        }
    }
    let const_count = module.ast.items.iter().filter(|i| matches!(i, Item::Const(_))).count();
    let mut ci = p.consts.len().saturating_sub(const_count);
    for (i, item) in module.ast.items.iter().enumerate() {
        if let Item::Const(_) = item {
            p.consts.at_mut(ci)?.item = i;
            p.const_of.insert((m, i), ci);
            ci += 1;
        }
    }
    p.modules.at_mut(m)?.items = items;
    Ok(())
}

fn count_fns(module: &Module) -> usize {
    module.items.iter().filter(|i| matches!(i, Item::Function(_))).count()
}

fn declarations(p: &mut Program, m: usize) -> Result<()> {
    crate::words::select(p.module(m)?.package);
    for (i, item) in p.modules.at(m)?.ast.items.iter().enumerate() {
        match item {
            Item::Struct(s) => {
                let mut seen: HashSet<&str> = HashSet::new();
                for (name, pos, _) in &s.fields {
                    if let Some(e) = crate::words::check(name, *pos) {
                        return Err(e);
                    }
                    if !seen.insert(name) {
                        return err("duplicate_field", *pos, &[("field", name)]);
                    }
                }
                let mut fields = Vec::new();
                for ((name, _, te), mark) in s.fields.iter().zip(&s.edit) {
                    let mut errs = Errors::default();
                    let t = p.resolve_type(te, m, TypePlace::Field, name, &mut errs);
                    errs.flush()?;
                    // `edit` marks a slice whose elements may change
                    // through the struct, or a list that may (SPEC.md
                    // section 5.4).
                    if let Some(at) = mark {
                        if !matches!(t, Type::Slice(_) | Type::List(_)) && !t.unknown() {
                            return err("mode_mismatch.field_edit", *at, &[("field", name)]);
                        }
                    }
                    fields.push((name.clone(), t));
                }
                let id = *p.struct_of.lookup(&(m, i))?;
                p.structs.at_mut(id)?.fields = fields;
            }
            Item::Enum(e) => {
                let mut seen: HashSet<&str> = HashSet::new();
                for v in &e.variants {
                    if let Some(e) = crate::words::check(&v.name, v.pos) {
                        return Err(e);
                    }
                    if !seen.insert(&v.name) {
                        return err("duplicate_variant", v.pos, &[("variant", &v.name), ("field", &v.name)]);
                    }
                    let mut names: HashSet<&str> = HashSet::new();
                    for (name, pos, _) in &v.fields {
                        if let Some(e) = crate::words::check(name, *pos) {
                            return Err(e);
                        }
                        if !names.insert(name) {
                            return err("duplicate_field", *pos, &[("field", name)]);
                        }
                    }
                }
                let ids = p.enums.iter().position(|info| info.module == Some(m) && info.name == e.name);
                let data = ids.and_then(|id| p.enums.get(id)).map(|info| info.data.clone()).unwrap_or_default();
                for (v, id) in e.variants.iter().zip(data) {
                    let Some(id) = id else { continue };
                    let mut fields = Vec::new();
                    for (name, _, te) in &v.fields {
                        let mut errs = Errors::default();
                        let t = p.resolve_type(te, m, TypePlace::Value, name, &mut errs);
                        errs.flush()?;
                        fields.push((name.clone(), t));
                    }
                    p.structs.at_mut(id)?.fields = fields;
                }
            }
            Item::Number(n) => {
                if !matches!(builtin_type(&n.base), Some(Type::Int(_))) {
                    return err("number_base", n.base_pos, &[("name", &n.name), ("base", &n.base)]);
                }
            }
            Item::Function(_) | Item::Const(_) | Item::Test(_) => {}
        }
    }
    Ok(())
}

/// The structs a type contains directly or through arrays.
fn contained_structs(enums: &[EnumInfo], t: &Type, out: &mut Vec<usize>) {
    match t {
        Type::Struct(id) => out.push(*id),
        Type::Array(_, e) | Type::Optional(e) => contained_structs(enums, e, out),
        // a choice holds its variants' data
        Type::Enum(id) => out.extend(enums.get(*id).into_iter().flat_map(|info| info.data.iter().flatten())),
        Type::Int(_)
        | Type::Number(..)
        | Type::F32
        | Type::F64
        | Type::Bool
        | Type::Slice(_)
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
}

/// Whether `goal` can be reached from `start` along `edges`.
fn reaches(edges: &[Vec<usize>], start: usize, goal: usize) -> bool {
    let mut seen = vec![false; edges.len()];
    let mut stack = vec![start];
    while let Some(x) = stack.pop() {
        if x == goal {
            return true;
        }
        let Some(visited) = seen.get_mut(x) else { continue };
        if !std::mem::replace(visited, true) {
            stack.extend(edges.get(x).into_iter().flatten());
        }
    }
    false
}

fn recursive_types(p: &Program) -> Result<()> {
    let edges: Vec<Vec<usize>> = p
        .structs
        .iter()
        .map(|s| {
            let mut out = Vec::new();
            for (_, t) in &s.fields {
                contained_structs(&p.enums, t, &mut out);
            }
            out
        })
        .collect();
    for (id, s) in p.structs.iter().enumerate() {
        // A built-in struct holds only numbers.
        let Some(module) = s.module else { continue };
        let declared = match (p.module(module)?.ast.items.at(s.item)?, s.variant) {
            (Item::Struct(decl), None) => &decl.fields,
            (Item::Enum(decl), Some(k)) => &decl.variants.at(k)?.fields,
            (Item::Struct(_) | Item::Enum(_) | Item::Function(_) | Item::Const(_) | Item::Number(_) | Item::Test(_), _) => {
                continue
            }
        };
        for ((fname, _), (_, _, te)) in s.fields.iter().zip(declared) {
            let mut inner = Vec::new();
            let ft = s.fields.iter().find(|f| &f.0 == fname).map_or(Type::Void, |f| f.1.clone());
            contained_structs(&p.enums, &ft, &mut inner);
            if inner.iter().any(|&t| reaches(&edges, t, id)) {
                let e = CompileError::new("recursive_type", te.pos, &[("struct", &s.name), ("field", fname)]);
                return Err(p.error_in(module, e));
            }
        }
    }
    Ok(())
}

/// Every name a module's code starts a path or a type with: the use names
/// among them are the modules it mentions.
fn mentions(module: &Module, out: &mut HashSet<String>) {
    struct Names<'o>(&'o mut HashSet<String>);
    impl crate::walk::read::Visit for Names<'_> {
        fn ty(&mut self, t: &TypeExpr) {
            if let TypeExprKind::Named { module: Some((m, _)), .. } = &t.kind {
                self.0.insert(m.clone());
            }
        }
        fn path(&mut self, p: &Path) {
            self.0.insert(p.root.clone());
        }
    }
    crate::walk::read::module(&mut Names(out), module);
}

/// SPEC.md section 8.2: a call whose name names a struct, or a choice's
/// variant, is a struct literal, and so, for its `not_struct` error, is a
/// call whose name is a built-in type or a choice. Such calls become `ExprKind::Struct`, labels as field names,
/// before anything is checked. (A local with such a name is already an error
/// at its declaration, so locals need not be consulted.)
fn struct_literals(p: &mut Program) {
    use crate::ast::*;
    let kinds: Vec<HashSet<String>> = p
        .modules
        .iter()
        .map(|mi| {
            mi.items
                .iter()
                .filter(|(_, r)| matches!(r, ItemRef::Struct(_) | ItemRef::Enum(_)))
                .map(|(n, _)| n.clone())
                .collect()
        })
        .collect();
    let choices: Vec<HashSet<String>> = p
        .modules
        .iter()
        .map(|mi| mi.items.iter().filter(|(_, r)| matches!(r, ItemRef::Enum(_))).map(|(n, _)| n.clone()).collect())
        .collect();
    for (m, module) in p.modules.iter_mut().enumerate() {
        let uses = module.use_names.clone();
        let items: HashSet<String> = module.items.keys().cloned().collect();
        let own = kinds.get(m);
        let own_choices = choices.get(m);
        let is_struct = |path: &Path| -> bool {
            match path.parts.as_slice() {
                [] => {
                    own.is_some_and(|k| k.contains(&path.root))
                        || (!items.contains(&path.root)
                            && path.root != "str"
                            && crate::types::BUILTIN_TYPE_NAMES.contains(&path.root.as_str()))
                }
                // `module.struct`, or `choice.variant` (SPEC.md section 8.2)
                [PathPart::Field { name, .. }] => {
                    uses.get(&path.root).is_some_and(|&t| kinds.get(t).is_some_and(|k| k.contains(name)))
                        || own_choices.is_some_and(|k| k.contains(&path.root))
                }
                // `module.choice.variant`
                [PathPart::Field { name, .. }, PathPart::Field { .. }] => {
                    uses.get(&path.root).is_some_and(|&t| choices.get(t).is_some_and(|k| k.contains(name)))
                }
                _ => false,
            }
        };
        crate::walk::write::module(&mut Literals(&is_struct), &mut module.ast);
    }

    struct Literals<'f>(&'f dyn Fn(&Path) -> bool);
    impl crate::walk::write::Visit for Literals<'_> {
        fn expr(&mut self, e: &mut Expr) {
            if !matches!(&e.kind, ExprKind::Call { callee, .. } if (self.0)(callee)) {
                return;
            }
            let kind = std::mem::replace(&mut e.kind, ExprKind::None);
            let ExprKind::Call { callee, open, args, close, made } = kind else {
                e.kind = kind;
                return;
            };
            let modes = args.iter().map(|a| (a.mode, a.pos)).collect();
            // a value that is just a variable named like its field needs no label
            let fields = args
                .into_iter()
                .map(|a| {
                    let label = if a.label.is_empty() {
                        crate::body::bare_name(&a.expr).unwrap_or("").to_string()
                    } else {
                        a.label
                    };
                    (label, a.label_pos, a.expr)
                })
                .collect();
            e.kind = ExprKind::Struct { name: callee, open, fields, close, modes, made: made.is_some() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levenshtein_distances() {
        assert_eq!(levenshtein(b"", b""), 0);
        assert_eq!(levenshtein(b"abc", b""), 3);
        assert_eq!(levenshtein(b"", b"ab"), 2);
        assert_eq!(levenshtein(b"kitten", b"sitting"), 3);
        assert_eq!(levenshtein(b"print", b"prnit"), 2);
    }

    #[test]
    fn closest_prefers_distance_then_byte_order() {
        let names = ["count", "counts", "amount"];
        assert_eq!(closest("cuont", names.iter().copied()), Some("count"));
        assert_eq!(closest("count", names.iter().copied()), Some("counts"), "the name itself is skipped");
        assert_eq!(closest("zzzzzz", names.iter().copied()), None);
        assert_eq!(closest("ab", ["ac", "ab", "aa"].iter().copied()), Some("aa"));
    }

    #[test]
    fn lists_with_and() {
        let s = |v: &[&str]| list_and(&v.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&[]), "");
        assert_eq!(s(&["a"]), "`a`");
        assert_eq!(s(&["a", "b"]), "`a` and `b`");
        assert_eq!(s(&["a", "b", "c"]), "`a`, `b` and `c`");
    }

    #[test]
    fn errors_report_the_smallest_position_then_rank_and_bugs_first() {
        let at = |line, col| Pos { line, col };
        let mut errs = Errors::default();
        assert!(errs.flush().is_ok());
        errs.push(CompileError::new("type_mismatch.condition", at(2, 3), &[("kw", "if"), ("actual", "x")]));
        errs.push(CompileError::new("unreachable_code", at(2, 3), &[]));
        errs.push(CompileError::new("literal_overflow", at(1, 9), &[("text", "1")]));
        assert_eq!(errs.flush().map_err(|e| e.code).err().as_deref(), Some("literal_overflow"));
        errs.push(CompileError::new("type_mismatch.condition", at(2, 3), &[("kw", "if"), ("actual", "x")]));
        errs.push(CompileError::new("unreachable_code", at(2, 3), &[]));
        assert_eq!(errs.flush().map_err(|e| e.code).err().as_deref(), Some("unreachable_code"));
        errs.push(CompileError::new("unreachable_code", at(1, 1), &[]));
        errs.push(CompileError::bug(at(9, 9)));
        assert!(errs.flush().is_err_and(|e| e.is_bug()));
    }

    #[test]
    fn reachability_follows_edges() {
        let edges = vec![vec![1], vec![2], vec![], vec![3]];
        assert!(reaches(&edges, 0, 2));
        assert!(!reaches(&edges, 2, 0));
        assert!(reaches(&edges, 3, 3));
        assert!(!reaches(&edges, 9, 0), "an unknown start reaches nothing");
    }

    #[test]
    fn cycles_are_the_nodes_that_reach_each_other() {
        let at = |line| Pos { line, col: 1 };
        let calls = [(0, 1, at(1)), (1, 0, at(2)), (2, 2, at(3)), (3, 0, at(4)), (1, 4, at(5)), (4, 5, at(6)), (5, 4, at(7))];
        let found = cycles_of(6, &calls);
        assert_eq!(found[0], found[1]);
        assert!(found[0].is_some() && found[2].is_some() && found[4].is_some());
        assert_ne!(found[0], found[2]);
        assert_ne!(found[0], found[4]);
        assert_eq!(found[4], found[5]);
        assert_eq!(found[3], None, "3 calls into a cycle but is in none");
        assert_eq!(cycles_of(2, &[(0, 1, at(1))]), vec![None, None]);
    }

    #[test]
    fn reserved_names() {
        assert_eq!(reserved_key("i64"), Some("reserved_name.type"));
        assert_eq!(reserved_key("loop"), Some("reserved_name.future"));
        assert_eq!(reserved_key("print"), Some("reserved_name.builtin"));
        assert_eq!(reserved_key("count"), None);
    }
}
