//! Program-level checks (SPEC.md section 11.1, steps 3 to 10) and the
//! tables the function checker and the emitter share: modules, structs,
//! enums, functions, constants and tests, plus the annotations the checker
//! leaves on expressions for the emitter.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::builtins::{is_builtin, is_future_word};
use crate::error::{CompileError, Pos, Result};
use crate::types::{builtin_type, Type, BUILTIN_ENUMS, BUILTIN_TYPE_NAMES};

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemRef {
    Func(usize),
    Struct(usize),
    Enum(usize),
    Const(usize),
}

pub struct StructInfo {
    pub module: usize,
    pub name: String,
    pub public: bool,
    pub fields: Vec<(String, Type)>,
}

pub struct EnumInfo {
    /// `None` for the built-in error enums.
    pub module: Option<usize>,
    pub name: String,
    pub public: bool,
    pub variants: Vec<String>,
}

pub struct FuncInfo {
    pub module: usize,
    pub item: usize,
    pub name: String,
    pub public: bool,
    pub params: Vec<(Mode, String, Type)>,
    /// Each parameter's type as written.
    pub texts: Vec<String>,
    /// The result and `fails` types as written.
    pub result_text: String,
    pub fails_text: String,
    pub result: Type,
    pub fails: Option<usize>,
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
}

/// What the checker learned, keyed by the address of the syntax node.
#[derive(Default)]
pub struct Annot {
    pub ty: HashMap<usize, Type>,
    pub path: HashMap<usize, PathRoot>,
    pub call: HashMap<usize, CallTarget>,
    /// Declared type of a `let`/`var`, or the counter type of a `for`.
    pub decl: HashMap<usize, Type>,
    pub else_kind: HashMap<usize, ElseKind>,
    /// The shared argument type of an operation over several types.
    pub operand: HashMap<usize, Type>,
}

pub fn addr<T>(node: &T) -> usize {
    node as *const T as usize
}

pub struct Program {
    pub modules: Vec<ModInfo>,
    pub structs: Vec<StructInfo>,
    pub enums: Vec<EnumInfo>,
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
    "handle_in_value", "wrong_arity", "wrong_label", "not_callable", "not_indexable", "mode_mismatch", "not_a_place",
    "not_assignable", "exclusive_access", "handle_copy", "unhandled_error", "bad_else", "void_value",
    "unused_result", "no_type_context", "array_length", "missing_field", "duplicate_field", "field_order",
    "bad_conversion", "literal_range", "type_mismatch",
];

pub fn rank(code: &str) -> usize {
    RANKS.iter().position(|c| *c == code).unwrap_or(RANKS.len())
}

/// Collects the errors of one unit (a statement) and reports the one at the
/// smallest position, ties broken by rank.
#[derive(Default)]
pub struct Errors {
    pub list: Vec<CompileError>,
}

impl Errors {
    pub fn push(&mut self, e: CompileError) {
        self.list.push(e);
    }
    pub fn flush(&mut self) -> Result<()> {
        if self.list.is_empty() {
            return Ok(());
        }
        let mut list = std::mem::take(&mut self.list);
        list.sort_by_key(|e| (e.pos, rank(&e.code)));
        Err(list.swap_remove(0))
    }
}

pub fn err<T>(key: &str, pos: Pos, vars: &[(&str, &str)]) -> Result<T> {
    Err(CompileError::new(key, pos, vars))
}

pub fn levenshtein(a: &[u8], b: &[u8]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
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
    match quoted.len() {
        0 => String::new(),
        1 => quoted[0].clone(),
        n => format!("{} and {}", quoted[..n - 1].join(", "), quoted[n - 1]),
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
    /// A `let`, a field, a constant: no handles, no slices.
    Value,
    /// The target of a conversion.
    Convert,
}

impl Program {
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
            Type::Struct(id) => self.qualify(self.structs[*id].module, &self.structs[*id].name, m),
            Type::Enum(id) => match self.enums[*id].module {
                None => self.enums[*id].name.clone(),
                Some(owner) => self.qualify(owner, &self.enums[*id].name, m),
            },
            Type::Handle(h) => h.name().to_string(),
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
            _ => format!("`{}`", self.show_bare(t, m)),
        }
    }

    fn qualify(&self, owner: usize, name: &str, m: usize) -> String {
        if owner == m {
            return name.to_string();
        }
        let module = &self.modules[m];
        let mut uses: Vec<(&String, &usize)> = module.use_names.iter().collect();
        uses.sort();
        if let Some((use_name, _)) = uses.iter().find(|(_, &target)| target == owner) {
            return format!("{use_name}.{name}");
        }
        let last = self.modules[owner].path.rsplit('.').next().unwrap_or("").to_string();
        format!("{last}.{name}")
    }

    /// A user function's signature, as messages show it.
    pub fn func_signature(&self, f: usize, shown_name: &str, m: usize) -> String {
        let info = &self.funcs[f];
        // A type that didn't resolve is shown as written.
        let shown = |t: &Type, text: &str| if t.unknown() { text.to_string() } else { self.show_bare(t, m) };
        let params: Vec<String> = info
            .params
            .iter()
            .zip(&info.texts)
            .map(|((mode, name, t), text)| {
                let prefix = if *mode == Mode::Let { String::new() } else { format!("{} ", mode.word()) };
                format!("{prefix}{name}: {}", shown(t, text))
            })
            .collect();
        let result =
            if info.result == Type::Void { String::new() } else { format!(" returns {}", shown(&info.result, &info.result_text)) };
        let fails = match (info.fails, info.fails_text.is_empty()) {
            (Some(e), _) => format!(" fails {}", self.show_bare(&Type::Enum(e), m)),
            (None, false) => format!(" fails {}", info.fails_text),
            (None, true) => String::new(),
        };
        let takes = if params.is_empty() { String::new() } else { format!(" takes {}", params.join(", ")) };
        format!("`{shown_name}{takes}{result}{fails}`")
    }

    /// The `${modules}` sentence of `unknown_module`.
    pub fn modules_sentence(&self) -> String {
        if self.single_file {
            return String::new();
        }
        let paths: Vec<String> = self.modules.iter().map(|m| m.path.clone()).collect();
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
                if *size == 0 || *size > 4294967295 {
                    errs.push(CompileError::new("bad_array_size", *size_pos, &[("text", size_text)]));
                }
                let e = self.resolve(elem, m, place, false, owner, errs);
                if e.unknown() {
                    return Type::Unknown;
                }
                Type::Array(*size, std::rc::Rc::new(e))
            }
            TypeExprKind::Slice(elem) => {
                if !(top && place == TypePlace::Param) {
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
                t
            }
        }
    }

    pub fn named_type(&self, name: &str, pos: Pos, m: usize, errs: &mut Errors) -> Type {
        if let Some(t) = builtin_type(name) {
            return t;
        }
        match self.modules[m].items.get(name) {
            Some(ItemRef::Struct(id)) => return Type::Struct(*id),
            Some(ItemRef::Enum(id)) => return Type::Enum(*id),
            _ => {}
        }
        let mut candidates: Vec<&str> = BUILTIN_TYPE_NAMES.iter().copied().filter(|n| *n != "str").collect();
        for (n, item) in &self.modules[m].items {
            if matches!(item, ItemRef::Struct(_) | ItemRef::Enum(_)) {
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
        let Some(&target) = self.modules[m].use_names.get(use_name) else {
            let modules = self.modules_sentence();
            errs.push(CompileError::new("unknown_module", use_pos, &[("module", use_name), ("modules", &modules)]));
            return Type::Unknown;
        };
        let (t, public) = match self.modules[target].items.get(name) {
            Some(ItemRef::Struct(id)) => (Type::Struct(*id), self.structs[*id].public),
            Some(ItemRef::Enum(id)) => (Type::Enum(*id), self.enums[*id].public),
            _ => {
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

    /// Resolves a type without reporting anything (for signatures used
    /// before their own checks run).
    pub fn quiet_type(&self, te: &TypeExpr, m: usize, place: TypePlace) -> Type {
        let mut errs = Errors::default();
        self.resolve_type(te, m, place, "", &mut errs)
    }

    pub fn error_in(&self, m: usize, mut e: CompileError) -> CompileError {
        e.path = self.modules[m].file.clone();
        e
    }
}

/// Builds the tables and runs the checks of SPEC.md section 11.1 steps 3
/// to 10. `program` is true for a single file or a `program` package;
/// `testing` for `motlc test`.
pub fn check(modules: Vec<ModInfo>, single_file: bool, program: bool, testing: bool) -> Result<Program> {
    let mut p = Program {
        modules,
        structs: Vec::new(),
        enums: BUILTIN_ENUMS
            .iter()
            .map(|(name, variants)| EnumInfo {
                module: None,
                name: name.to_string(),
                public: true,
                variants: variants.iter().map(|v| v.to_string()).collect(),
            })
            .collect(),
        funcs: Vec::new(),
        consts: Vec::new(),
        tests: Vec::new(),
        func_of: HashMap::new(),
        const_of: HashMap::new(),
        struct_of: HashMap::new(),
        annot: Annot::default(),
        single_file,
    };
    let in_module = |p: &Program, m: usize, r: Result<()>| r.map_err(|e| p.error_in(m, e));

    // Step 3: use declarations.
    for m in 0..p.modules.len() {
        let r = check_uses(&mut p, m);
        in_module(&p, m, r)?;
    }
    if let Some((m, e)) = module_cycle(&p) {
        return Err(p.error_in(m, e));
    }

    // Step 4: item names.
    for m in 0..p.modules.len() {
        let r = item_names(&mut p, m);
        in_module(&p, m, r)?;
    }
    for m in 0..p.modules.len() {
        let mut seen: HashMap<&str, Pos> = HashMap::new();
        for item in &p.modules[m].ast.items {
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
        let r = declarations(&mut p, m);
        in_module(&p, m, r)?;
    }
    recursive_types(&p)?;

    struct_literals(&mut p);

    // Signatures, quietly, so calls can be checked before their callee.
    for m in 0..p.modules.len() {
        for (i, item) in p.modules[m].ast.items.iter().enumerate() {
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
                let info = FuncInfo { module: m, item: i, name: f.name.clone(), public: f.public, params, texts, result_text, fails_text, result, fails };
                p.func_of.insert((m, i), p.funcs.len());
                p.funcs.push(info);
            }
        }
    }

    // Step 6: constants.
    for m in 0..p.modules.len() {
        let r = crate::body::constants(&mut p, m);
        in_module(&p, m, r)?;
    }

    // Step 7: functions and tests, in check order.
    let mut calls: Vec<(usize, usize, Pos)> = Vec::new();
    let mut mentioned: Vec<HashSet<String>> = vec![HashSet::new(); p.modules.len()];
    let mut node = 0;
    let mut node_name: Vec<(usize, String)> = Vec::new();
    let mut func_node: HashMap<usize, usize> = HashMap::new();
    for m in 0..p.modules.len() {
        for i in 0..p.modules[m].ast.items.len() {
            match &p.modules[m].ast.items[i] {
                Item::Function(_) => {
                    func_node.insert(p.func_of[&(m, i)], node);
                    node_name.push((m, p.modules[m].ast.items[i].name().map_or(String::new(), |n| n.0.to_string())));
                    node += 1;
                }
                Item::Test(_) => {
                    p.tests.push(TestInfo { module: m, item: i });
                    node_name.push((m, String::new()));
                    node += 1;
                }
                _ => {}
            }
        }
    }
    let mut current = 0;
    for m in 0..p.modules.len() {
        for i in 0..p.modules[m].ast.items.len() {
            let is_fn = matches!(p.modules[m].ast.items[i], Item::Function(_));
            let is_test = matches!(p.modules[m].ast.items[i], Item::Test(_));
            if !is_fn && !is_test {
                continue;
            }
            let mut fn_calls = Vec::new();
            let r = crate::body::check_function(&mut p, m, i, &mut fn_calls);
            in_module(&p, m, r)?;
            for (callee, pos) in fn_calls {
                calls.push((current, func_node[&callee], pos));
            }
            current += 1;
        }
    }

    // Step 8: unused uses.
    for (m, names) in mentioned.iter_mut().enumerate() {
        mentions(&p.modules[m].ast, names);
    }
    for m in 0..p.modules.len() {
        for u in &p.modules[m].ast.uses {
            if !mentioned[m].contains(u.name()) {
                let e = CompileError::new("unused_use", u.parts[0].1, &[("module", u.name())]);
                return Err(p.error_in(m, e));
            }
        }
    }

    // Step 9: main.
    let main_module = p.modules.iter().position(|md| md.path == "main");
    let main_fn = main_module.and_then(|m| match p.modules[m].items.get("main") {
        Some(ItemRef::Func(f)) => Some(*f),
        _ => None,
    });
    match main_fn {
        None if program && !testing => {
            return match main_module {
                Some(m) => Err(p.error_in(m, CompileError::new("missing_main", p.modules[m].ast.end, &[]))),
                None => {
                    let mut e = CompileError::new("missing_main", Pos::START, &[]);
                    e.path = Some("motl.toml".to_string());
                    Err(e)
                }
            };
        }
        None => {}
        Some(f) => {
            let item = &p.modules[p.funcs[f].module].ast.items[p.funcs[f].item];
            if let Item::Function(func) = item {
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
                    return Err(p.error_in(p.funcs[f].module, CompileError::new(key, func.name_pos, &[])));
                }
            }
        }
    }

    // Step 10: recursion.
    if let Some((from, to, pos)) = find_recursion(node, &calls) {
        let (m, caller) = &node_name[from];
        let caller_shown = if caller.is_empty() { "this test".to_string() } else { caller.clone() };
        let in_test: &[(&str, &str)] = if caller.is_empty() { &[("in_test", "1")] } else { &[] };
        let e = if from == to {
            let mut vars = vec![("fn", caller_shown.as_str())];
            vars.extend_from_slice(in_test);
            CompileError::new("recursion.self", pos, &vars)
        } else {
            let callee = &node_name[to].1;
            let mut vars = vec![("fn", caller_shown.as_str()), ("callee", callee.as_str())];
            vars.extend_from_slice(in_test);
            CompileError::new("recursion.cycle", pos, &vars)
        };
        return Err(p.error_in(*m, e));
    }
    Ok(p)
}

fn check_uses(p: &mut Program, m: usize) -> Result<()> {
    let n = p.modules[m].ast.uses.len();
    let mut seen: HashMap<String, Pos> = HashMap::new();
    for u in 0..n {
        let (path, first_pos, name, last_pos) = {
            let decl = &p.modules[m].ast.uses[u];
            (decl.path(), decl.parts[0].1, decl.name().to_string(), decl.parts.last().map_or(Pos::START, |x| x.1))
        };
        if p.single_file {
            return err("unknown_module.single_file", first_pos, &[]);
        }
        if path == p.modules[m].path {
            return err("unknown_module.self", first_pos, &[]);
        }
        let Some(target) = p.modules.iter().position(|md| md.path == path) else {
            let modules = p.modules_sentence();
            return err("unknown_module", first_pos, &[("module", &path), ("modules", &modules)]);
        };
        if let Some(first) = seen.get(&name) {
            return err("duplicate_use", first_pos, &[("module", &name), ("line", &first.line.to_string())]);
        }
        if let Some(e) = reserved(&name, last_pos, "module name") {
            return Err(e);
        }
        seen.insert(name.clone(), first_pos);
        p.modules[m].use_names.insert(name, target);
    }
    Ok(())
}

fn module_cycle(p: &Program) -> Option<(usize, CompileError)> {
    let target_of = |m: usize, u: &Use| p.modules[m].use_names.get(u.name()).copied();
    for m in 0..p.modules.len() {
        for u in &p.modules[m].ast.uses {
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
                for v in &p.modules[x].ast.uses {
                    if let Some(y) = target_of(x, v) {
                        if seen.insert(y) {
                            prev.insert(y, x);
                            queue.push_back(y);
                        }
                    }
                }
            }
            if found {
                let mut chain = vec![m];
                let mut x = m;
                while x != t {
                    x = prev[&x];
                    chain.push(x);
                }
                chain.push(m);
                // chain is m, ..., t, m reversed from m back: rebuild forward.
                let mut forward = vec![m];
                let mut back: Vec<usize> = chain[1..chain.len() - 1].to_vec();
                back.reverse();
                forward.extend(back);
                forward.push(m);
                let path: Vec<String> = forward.iter().map(|&i| format!("`{}`", p.modules[i].path)).collect();
                let e = CompileError::new("module_cycle", u.parts[0].1, &[("path", &path.join(" → "))]);
                return Some((m, e));
            }
        }
    }
    None
}

fn item_names(p: &mut Program, m: usize) -> Result<()> {
    let mut names: HashMap<String, (&'static str, Pos)> = HashMap::new();
    for u in &p.modules[m].ast.uses {
        names.entry(u.name().to_string()).or_insert(("module name", u.parts[0].1));
    }
    let mut items: HashMap<String, ItemRef> = HashMap::new();
    for (i, item) in p.modules[m].ast.items.iter().enumerate() {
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
            Item::Test(_) => continue,
        };
        let _ = i;
        items.insert(name.to_string(), r);
    }
    // Assign table indices in module order and source order.
    let mut func_count = p.funcs.len() + p.modules[..m].iter().map(|md| count_fns(&md.ast)).sum::<usize>();
    for item in p.modules[m].ast.items.iter() {
        match item {
            Item::Function(f) => {
                items.insert(f.name.clone(), ItemRef::Func(func_count));
                func_count += 1;
            }
            Item::Struct(s) => {
                items.insert(s.name.clone(), ItemRef::Struct(p.structs.len()));
                p.structs.push(StructInfo { module: m, name: s.name.clone(), public: s.public, fields: Vec::new() });
            }
            Item::Enum(e) => {
                items.insert(e.name.clone(), ItemRef::Enum(p.enums.len()));
                p.enums.push(EnumInfo {
                    module: Some(m),
                    name: e.name.clone(),
                    public: e.public,
                    variants: e.variants.iter().map(|v| v.0.clone()).collect(),
                });
            }
            Item::Const(c) => {
                items.insert(c.name.clone(), ItemRef::Const(p.consts.len()));
                p.consts.push(ConstInfo { module: m, item: 0, name: c.name.clone(), public: c.public, ty: Type::Unknown });
            }
            Item::Test(_) => {}
        }
    }
    let mut ci = p.consts.len() - p.modules[m].ast.items.iter().filter(|i| matches!(i, Item::Const(_))).count();
    for (i, item) in p.modules[m].ast.items.iter().enumerate() {
        if let Item::Const(_) = item {
            p.consts[ci].item = i;
            p.const_of.insert((m, i), ci);
            ci += 1;
        }
    }
    let mut si = p.structs.len() - p.modules[m].ast.items.iter().filter(|i| matches!(i, Item::Struct(_))).count();
    for (i, item) in p.modules[m].ast.items.iter().enumerate() {
        if let Item::Struct(_) = item {
            p.struct_of.insert((m, i), si);
            si += 1;
        }
    }
    p.modules[m].items = items;
    Ok(())
}

fn count_fns(module: &Module) -> usize {
    module.items.iter().filter(|i| matches!(i, Item::Function(_))).count()
}

fn declarations(p: &mut Program, m: usize) -> Result<()> {
    for i in 0..p.modules[m].ast.items.len() {
        match &p.modules[m].ast.items[i] {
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
                for (name, _, te) in &s.fields {
                    let mut errs = Errors::default();
                    let t = p.resolve_type(te, m, TypePlace::Value, name, &mut errs);
                    errs.flush()?;
                    fields.push((name.clone(), t));
                }
                let id = p.struct_of[&(m, i)];
                p.structs[id].fields = fields;
            }
            Item::Enum(e) => {
                let mut seen: HashSet<&str> = HashSet::new();
                for (name, pos) in &e.variants {
                    if let Some(e) = crate::words::check(name, *pos) {
                        return Err(e);
                    }
                    if !seen.insert(name) {
                        return err("duplicate_variant", *pos, &[("variant", name), ("field", name)]);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The structs a type contains directly or through arrays.
fn contained_structs(t: &Type, out: &mut Vec<usize>) {
    match t {
        Type::Struct(id) => out.push(*id),
        Type::Array(_, e) | Type::Optional(e) => contained_structs(e, out),
        _ => {}
    }
}

fn recursive_types(p: &Program) -> Result<()> {
    let n = p.structs.len();
    let edges: Vec<Vec<usize>> = p
        .structs
        .iter()
        .map(|s| {
            let mut out = Vec::new();
            for (_, t) in &s.fields {
                contained_structs(t, &mut out);
            }
            out
        })
        .collect();
    let reaches = |start: usize, goal: usize| {
        let mut seen = vec![false; n];
        let mut stack = vec![start];
        while let Some(x) = stack.pop() {
            if x == goal {
                return true;
            }
            if !std::mem::replace(&mut seen[x], true) {
                stack.extend(&edges[x]);
            }
        }
        false
    };
    for (id, s) in p.structs.iter().enumerate() {
        let item_index = p.struct_of.iter().find(|(_, &v)| v == id).map(|(k, _)| k.1).unwrap_or(0);
        let Item::Struct(decl) = &p.modules[s.module].ast.items[item_index] else { continue };
        for ((fname, _), (_, _, te)) in s.fields.iter().zip(&decl.fields) {
            let mut inner = Vec::new();
            contained_structs(&s.fields.iter().find(|f| &f.0 == fname).map_or(Type::Void, |f| f.1.clone()), &mut inner);
            if inner.iter().any(|&t| reaches(t, id)) {
                let e = CompileError::new("recursive_type", te.pos, &[("struct", &s.name), ("field", fname)]);
                return Err(p.error_in(s.module, e));
            }
        }
    }
    Ok(())
}

/// The first call in check order that is part of a cycle, if any.
fn find_recursion(count: usize, calls: &[(usize, usize, Pos)]) -> Option<(usize, usize, Pos)> {
    let mut edges = vec![Vec::new(); count];
    for &(from, to, _) in calls {
        edges[from].push(to);
    }
    let reaches = |start: usize, goal: usize| {
        let mut seen = vec![false; count];
        let mut stack = vec![start];
        while let Some(f) = stack.pop() {
            if f == goal {
                return true;
            }
            if !std::mem::replace(&mut seen[f], true) {
                stack.extend(&edges[f]);
            }
        }
        false
    };
    calls.iter().find(|&&(from, to, _)| reaches(to, from)).copied()
}

/// Every name a module's code starts a path or a type with: the use names
/// among them are the modules it mentions.
fn mentions(module: &Module, out: &mut HashSet<String>) {
    fn ty(t: &TypeExpr, out: &mut HashSet<String>) {
        match &t.kind {
            TypeExprKind::Array { elem, .. } | TypeExprKind::Slice(elem) | TypeExprKind::Optional(elem) => ty(elem, out),
            TypeExprKind::Named { module: Some((m, _)), .. } => {
                out.insert(m.clone());
            }
            TypeExprKind::Named { .. } => {}
        }
    }
    fn path(p: &Path, out: &mut HashSet<String>) {
        out.insert(p.root.clone());
        for part in &p.parts {
            match part {
                PathPart::Index { index, .. } => expr(index, out),
                PathPart::Slice { lo, hi, .. } => {
                    expr(lo, out);
                    expr(hi, out);
                }
                PathPart::Field { .. } => {}
            }
        }
    }
    fn expr(e: &Expr, out: &mut HashSet<String>) {
        match &e.kind {
            ExprKind::Some(inner) => expr(inner, out),
            ExprKind::Convert { ty: t, value, .. } => {
                ty(t, out);
                expr(value, out);
            }
            ExprKind::Array(elems) => elems.iter().for_each(|x| expr(x, out)),
            ExprKind::Path(p) => path(p, out),
            ExprKind::Call { callee, args, .. } => {
                path(callee, out);
                args.iter().for_each(|a| expr(&a.expr, out));
            }
            ExprKind::Struct { name, fields, .. } => {
                path(name, out);
                fields.iter().for_each(|f| expr(&f.2, out));
            }
            _ => {}
        }
    }
    fn block(b: &Block, out: &mut HashSet<String>) {
        b.statements.iter().for_each(|s| statement(s, out));
    }
    fn statement(s: &Statement, out: &mut HashSet<String>) {
        let oc = |o: &Option<ElseClause>, out: &mut HashSet<String>| {
            if let Some(o) = o {
                block(&o.block, out);
            }
        };
        match &s.kind {
            StatementKind::Declare { ty: t, init, otherwise, .. } => {
                ty(t, out);
                expr(init, out);
                oc(otherwise, out);
            }
            StatementKind::Assign { target, value, .. } => {
                path(target, out);
                expr(value, out);
            }
            StatementKind::Discard(x) | StatementKind::Fail(x) | StatementKind::Return(Some(x)) => expr(x, out),
            StatementKind::Call { call, otherwise } => {
                expr(call, out);
                oc(otherwise, out);
            }
            StatementKind::If { cond, then, otherwise } => {
                expr(cond, out);
                block(then, out);
                match otherwise {
                    Some(Else::Block(b)) => block(b, out),
                    Some(Else::If(s)) => statement(s, out),
                    None => {}
                }
            }
            StatementKind::While { cond, body } => {
                expr(cond, out);
                block(body, out);
            }
            StatementKind::For { lo, hi, body, .. } => {
                expr(lo, out);
                expr(hi, out);
                block(body, out);
            }
            StatementKind::Match { value, arms, else_arm, .. } => {
                expr(value, out);
                for a in arms {
                    a.values.iter().for_each(|v| expr(v, out));
                    block(&a.block, out);
                }
                if let Some((_, b)) = else_arm {
                    block(b, out);
                }
            }
            _ => {}
        }
    }
    for item in &module.items {
        match item {
            Item::Function(f) => {
                for q in &f.params {
                    ty(&q.ty, out);
                }
                if let Some(t) = &f.result {
                    ty(t, out);
                }
                if let Some(t) = &f.fails {
                    ty(t, out);
                }
                block(&f.body, out);
            }
            Item::Struct(st) => st.fields.iter().for_each(|f| ty(&f.2, out)),
            Item::Const(c) => {
                ty(&c.ty, out);
                expr(&c.value, out);
            }
            Item::Test(t) => block(&t.body, out),
            Item::Enum(_) => {}
        }
    }
}

/// SPEC.md section 8.2: a call whose name names a struct is a struct literal,
/// and so, for its `not_struct` error, is a call whose name is a built-in type
/// or a choice. Such calls become `ExprKind::Struct`, labels as field names,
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
    for m in 0..p.modules.len() {
        let uses = p.modules[m].use_names.clone();
        let items: HashSet<String> = p.modules[m].items.keys().cloned().collect();
        let is_struct = |path: &Path| -> bool {
            match path.parts.as_slice() {
                [] => {
                    kinds[m].contains(&path.root)
                        || (!items.contains(&path.root)
                            && path.root != "str"
                            && crate::types::BUILTIN_TYPE_NAMES.contains(&path.root.as_str()))
                }
                [PathPart::Field { name, .. }] => uses.get(&path.root).is_some_and(|&t| kinds[t].contains(name)),
                _ => false,
            }
        };
        let mut ast = std::mem::replace(&mut p.modules[m].ast, Module { uses: Vec::new(), items: Vec::new(), end: Pos { line: 1, col: 1 } });
        for item in &mut ast.items {
            match item {
                Item::Function(f) => walk_block(&mut f.body, &is_struct),
                Item::Test(t) => walk_block(&mut t.body, &is_struct),
                Item::Const(c) => walk_expr(&mut c.value, &is_struct),
                _ => {}
            }
        }
        p.modules[m].ast = ast;
    }

    fn walk_block(b: &mut Block, f: &dyn Fn(&Path) -> bool) {
        for s in &mut b.statements {
            walk_stmt(s, f);
        }
    }
    fn walk_else(o: &mut Option<ElseClause>, f: &dyn Fn(&Path) -> bool) {
        if let Some(o) = o {
            walk_block(&mut o.block, f);
        }
    }
    fn walk_stmt(s: &mut Statement, f: &dyn Fn(&Path) -> bool) {
        match &mut s.kind {
            StatementKind::Declare { init, otherwise, .. } => {
                walk_expr(init, f);
                walk_else(otherwise, f);
            }
            StatementKind::Assign { target, value, .. } => {
                walk_path(target, f);
                walk_expr(value, f);
            }
            StatementKind::Discard(e) | StatementKind::Fail(e) | StatementKind::Return(Some(e)) => walk_expr(e, f),
            StatementKind::Call { call, otherwise } => {
                walk_expr(call, f);
                walk_else(otherwise, f);
            }
            StatementKind::If { cond, then, otherwise } => {
                walk_expr(cond, f);
                walk_block(then, f);
                match otherwise {
                    Some(Else::Block(b)) => walk_block(b, f),
                    Some(Else::If(s)) => walk_stmt(s, f),
                    None => {}
                }
            }
            StatementKind::While { cond, body } => {
                walk_expr(cond, f);
                walk_block(body, f);
            }
            StatementKind::For { lo, hi, body, .. } => {
                walk_expr(lo, f);
                walk_expr(hi, f);
                walk_block(body, f);
            }
            StatementKind::Match { value, arms, else_arm, .. } => {
                walk_expr(value, f);
                for a in arms {
                    for v in &mut a.values {
                        walk_expr(v, f);
                    }
                    walk_block(&mut a.block, f);
                }
                if let Some((_, b)) = else_arm {
                    walk_block(b, f);
                }
            }
            StatementKind::Return(None) | StatementKind::Break | StatementKind::Continue => {}
        }
    }
    fn walk_path(p: &mut Path, f: &dyn Fn(&Path) -> bool) {
        for part in &mut p.parts {
            match part {
                PathPart::Index { index, .. } => walk_expr(index, f),
                PathPart::Slice { lo, hi, .. } => {
                    walk_expr(lo, f);
                    walk_expr(hi, f);
                }
                PathPart::Field { .. } => {}
            }
        }
    }
    fn walk_expr(e: &mut Expr, f: &dyn Fn(&Path) -> bool) {
        match &mut e.kind {
            ExprKind::Some(x) => walk_expr(x, f),
            ExprKind::Convert { value, .. } => walk_expr(value, f),
            ExprKind::Array(es) => es.iter_mut().for_each(|x| walk_expr(x, f)),
            ExprKind::Path(p) => walk_path(p, f),
            ExprKind::Call { callee, args, .. } => {
                walk_path(callee, f);
                for a in args.iter_mut() {
                    walk_expr(&mut a.expr, f);
                }
            }
            ExprKind::Struct { fields, .. } => fields.iter_mut().for_each(|x| walk_expr(&mut x.2, f)),
            _ => {}
        }
        if let ExprKind::Call { callee, .. } = &e.kind {
            if !f(callee) {
                return;
            }
        } else {
            return;
        }
        let ExprKind::Call { callee, open, args, close } = std::mem::replace(&mut e.kind, ExprKind::None) else {
            unreachable!("a call")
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
        e.kind = ExprKind::Struct { name: callee, open, fields, close, modes };
    }
}
