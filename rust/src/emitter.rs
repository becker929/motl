//! C99 emission (SPEC.md section 14). Runs only on a checked program.
//!
//! Every call is evaluated into its own temporary, in left-to-right order,
//! so each C statement holds at most one call. Operands of C operators are
//! always temporaries. Inside function bodies every C line has its own
//! `#line` directive. The compiler's own names start with `t_0` and a
//! letter, so they never meet a test's `t_N`.
//!
//! The checker leaves nothing for the emitter to reject. Where a lookup
//! that the checker guarantees still fails, the emitter records a compiler
//! bug, keeps going with a placeholder, and `emit` reports the bug instead
//! of the C (MESSAGES.md section 9).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;

use crate::ast::*;
use crate::body::is_literal;
use crate::check::*;
use crate::error::{At, CompileError, Pos, Result};
use crate::types::{HandleK, IntK, Type};

/// A C string literal: printable ASCII stays as is except `"`, `\` and `?`;
/// everything else is a three-digit octal escape.
pub fn c_string(value: &str) -> String {
    let mut s = String::from("\"");
    for &b in value.as_bytes() {
        if (0x20..=0x7e).contains(&b) && !matches!(b, b'"' | b'\\' | b'?') {
            s.push(b as char);
        } else {
            let _ = write!(s, "\\{b:03o}");
        }
    }
    s.push('"');
    s
}

fn int_c(v: i128, k: IntK) -> String {
    let (macro_name, min) = match k {
        IntK::I64 => ("INT64_C", i128::from(i64::MIN)),
        IntK::I32 => ("INT32_C", i128::from(i32::MIN)),
        IntK::U64 => return format!("UINT64_C({v})"),
        IntK::U32 => return format!("UINT32_C({v})"),
        IntK::I16 => {
            return if v == i128::from(i16::MIN) { "(-32767 - 1)".to_string() } else { v.to_string() };
        }
        IntK::I8 | IntK::U8 | IntK::U16 => return v.to_string(),
    };
    if v == min {
        format!("(-{macro_name}({}) - {macro_name}(1))", -(v + 1))
    } else if v < 0 {
        format!("(-{macro_name}({}))", -v)
    } else {
        format!("{macro_name}({v})")
    }
}

/// The `type_names` key of a type that needs a C definition: arrays (0),
/// optionals (1), read-only slices by element type (2) and structs (3).
/// Slices an `edit` parameter can write through are 4.
/// A key holds no number types, only their bases: `list of place_id`
/// is one C type wherever it is written, in a field or in a body.
fn type_key(t: &Type) -> Option<(u8, Type)> {
    match t {
        Type::Array(..) => Some((0, t.plain())),
        Type::Optional(_) => Some((1, t.plain())),
        Type::Slice(e) => Some((2, e.plain())),
        Type::Struct(_) => Some((3, t.clone())),
        Type::Enum(_) => Some((5, t.clone())),
        Type::List(e) => Some((6, e.plain())),
        Type::Int(_) | Type::Number(..)
        | Type::F32
        | Type::F64
        | Type::Bool
        | Type::Handle(_)
        | Type::Queue(_)
        | Type::Table(_)
        | Type::Void
        | Type::Str
        | Type::IntLit
        | Type::FloatLit
        | Type::NoneLit
        | Type::FillLit
        | Type::Unknown => None,
    }
}

#[derive(Clone)]
struct LocalE {
    ty: Type,
    /// Held by pointer: an edit parameter that is not a slice.
    ptr: bool,
    /// A slice whose C struct has a non-const pointer (an edit slice
    /// parameter).
    mutable_slice: bool,
    /// A `mutable` or an `edit` parameter: a call may change it.
    changes: bool,
}

struct Em<'a> {
    p: &'a Program,
    /// Struct definitions, in dependency order.
    types: String,
    type_names: HashMap<(u8, Type), String>,
    out: String,
    temps: usize,
    m: usize,
    line: u32,
    indent: usize,
    locals: HashMap<String, LocalE>,
    used_consts: HashSet<usize>,
    /// The current function: its C result is an error code.
    fails: bool,
    /// Its error choice carries data, returned through `t_0fail`.
    fail_data: bool,
    /// For a failing call whose error choice carries data, its error code's
    /// temporary to the temporary that receives the data.
    fail_of: HashMap<String, (String, Type)>,
    result: Type,
    /// The first compiler bug found, reported instead of the C.
    bug: Option<CompileError>,
    /// The task functions of `together` blocks (SPEC.md section 8.7), so
    /// far: how many, and their definitions, which follow every function.
    tasks: usize,
    task_out: String,
    /// The stack each task's thread gets: the budget plus the reserve
    /// (SPEC.md section 15.1).
    stack: u64,
    /// The C uses a type or function of the audio device or MIDI (SPEC.md
    /// sections 9.8 and 9.9), so it includes `motl_audio.h` (section 14.1).
    audio: bool,
    /// The cycle of calls the current function is in (SPEC.md section
    /// 8.8): a call to a function of the same cycle passes its depth on.
    cycle: Option<usize>,
}

/// The bytes the stack bound keeps for the C library (SPEC.md section 15.1).
const STACK_RESERVE: u64 = 16384;

impl<'a> Em<'a> {
    fn an(&self) -> &'a Annot {
        &self.p.annot
    }

    /// Records a compiler bug at the current line; the first one is kept.
    #[track_caller]
    fn bug(&mut self) {
        if self.bug.is_none() {
            let mut e = CompileError::bug(Pos { line: self.line, col: 1 });
            e.path = self.p.modules.get(self.m).and_then(|md| md.file.clone());
            self.bug = Some(e);
        }
    }

    /// Entry `index` of one of the program's tables; a missing one is a
    /// compiler bug.
    #[track_caller]
    fn entry<T>(&mut self, table: &'a [T], index: usize) -> Option<&'a T> {
        let found = table.get(index);
        if found.is_none() {
            self.bug();
        }
        found
    }

    /// The module being emitted.
    #[track_caller]
    fn module(&mut self) -> Option<&'a ModInfo> {
        let p = self.p;
        self.entry(&p.modules, self.m)
    }

    /// The first argument of a built-in, which the checker made sure of.
    #[track_caller]
    fn first<'e>(&mut self, args: &'e [Arg]) -> Option<&'e Expr> {
        let first = args.first().map(|a| &a.expr);
        if first.is_none() {
            self.bug();
        }
        first
    }

    fn ty_of(&self, e: &Expr) -> Type {
        // a number type is its base in C (SPEC.md section 5.3)
        self.p.annot.ty.get(e.id).map_or(Type::Unknown, Type::plain)
    }

    fn line(&mut self, text: &str) {
        let path = match self.module() {
            Some(md) => c_string_path(&md.line_path),
            None => c_string_path(""),
        };
        let _ = writeln!(self.out, "#line {} {path}", self.line);
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn temp_name(&mut self) -> String {
        self.temps += 1;
        format!("t_0t{}", self.temps)
    }

    fn temp(&mut self, cty: &str, value: &str) -> String {
        let name = self.temp_name();
        self.line(&format!("{cty} {name} = {value};"));
        name
    }

    // ----- C types -----

    /// The C type of `t`. Every array, optional, slice and struct type it
    /// needs is defined first, innermost first, from a work list rather than
    /// by recursion: structs can hold structs as deep as a program likes.
    fn cty(&mut self, t: &Type) -> String {
        let mut work: Vec<(Type, bool)> = vec![(t.clone(), false)];
        while let Some((t, parts_done)) = work.pop() {
            let Some(key) = type_key(&t) else { continue };
            if self.type_names.contains_key(&key) {
                continue;
            }
            if parts_done {
                self.define(&t, key);
                continue;
            }
            let parts = self.parts(&t);
            work.push((t, true));
            work.extend(parts.into_iter().rev().map(|part| (part, false)));
        }
        self.name_of(t)
    }

    /// The types a type's C definition names.
    fn parts(&mut self, t: &Type) -> Vec<Type> {
        match t {
            Type::Array(_, e) | Type::Optional(e) | Type::Slice(e) | Type::List(e) => vec![(**e).clone()],
            Type::Struct(id) => {
                let p = self.p;
                self.entry(&p.structs, *id).map_or_else(Vec::new, |s| s.fields.iter().map(|f| f.1.clone()).collect())
            }
            Type::Enum(e) => {
                let p = self.p;
                self.entry(&p.enums, *e).map_or_else(Vec::new, |info| info.data.iter().flatten().map(|&id| Type::Struct(id)).collect())
            }
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => Vec::new(),
        }
    }

    /// Writes the C definition of `t`, whose parts are defined already.
    fn define(&mut self, t: &Type, key: (u8, Type)) {
        let name = match t {
            Type::Array(n, e) => {
                let elem = self.name_of(e);
                let name = format!("struct t_0a{}", self.type_names.len() + 1);
                let _ = writeln!(self.types, "{name} {{ {elem} e[{n}]; }};");
                name
            }
            Type::Optional(e) => {
                let elem = self.name_of(e);
                let name = format!("struct t_0o{}", self.type_names.len() + 1);
                let _ = writeln!(self.types, "{name} {{ bool has; {elem} value; }};");
                name
            }
            Type::Slice(e) => {
                let elem = self.name_of(e);
                let name = format!("struct t_0s{}", self.type_names.len() + 1);
                let _ = writeln!(self.types, "{name} {{ const {elem} *p; uint64_t n; }};");
                name
            }
            Type::List(e) => {
                // its values, its length, its room and its region (SPEC.md section 14.2)
                let elem = self.name_of(e);
                let name = format!("struct t_0l{}", self.type_names.len() + 1);
                let _ = writeln!(self.types, "{name} {{ {elem} *p; uint64_t n; uint64_t room; motl_region *memory; }};");
                name
            }
            Type::Struct(id) => {
                let p = self.p;
                let Some(s) = self.entry(&p.structs, *id) else { return };
                let Some(module) = s.module else {
                    // A built-in struct is the runtime's (SPEC.md section 14.3).
                    let Some((_, c_name, _)) = crate::types::BUILTIN_STRUCTS.get(*id) else {
                        self.bug();
                        return;
                    };
                    self.audio = true;
                    self.type_names.insert(key, c_name.to_string());
                    return;
                };
                let prefix = self.entry(&p.modules, module).map_or("", |md| md.c_prefix.as_str());
                // a variant's data, `choice.variant`, is `choice_0variant`
                let name = format!("struct {prefix}{}", s.name.replace('.', "_0"));
                let mut fields = Vec::new();
                for (k, (f, ft)) in s.fields.iter().enumerate() {
                    // an `edit` slice field's elements change (SPEC.md section 5.4)
                    let edit = s.edit.get(k).copied().unwrap_or(false);
                    let c = match (ft, edit) {
                        (Type::Slice(e), true) => self.slice_cty(e, true),
                        // a list field is a pointer to the list (SPEC.md section 14.2)
                        (Type::List(_), true) => format!("{} *", self.name_of(ft)),
                        (Type::List(_), false) => format!("const {} *", self.name_of(ft)),
                        (_, _) => self.name_of(ft),
                    };
                    let sep = if c.ends_with('*') { "" } else { " " };
                    fields.push(format!("{c}{sep}v_{f};"));
                }
                let _ = writeln!(self.types, "{name} {{ {} }};", fields.join(" "));
                name
            }
            Type::Enum(e) => {
                let p = self.p;
                let Some(info) = self.entry(&p.enums, *e) else { return };
                if !info.has_data() {
                    "uint32_t".to_string()
                } else {
                    // a tag, the variant's ordinal, and each variant's data
                    let prefix = info.module.and_then(|m| p.modules.get(m)).map_or("", |md| md.c_prefix.as_str());
                    let name = format!("struct {prefix}{}", info.name);
                    let mut fields = vec!["uint32_t tag;".to_string()];
                    for (variant, id) in info.variants.iter().zip(&info.data) {
                        if let Some(id) = id {
                            fields.push(format!("{} d_{variant};", self.name_of(&Type::Struct(*id))));
                        }
                    }
                    let _ = writeln!(self.types, "{name} {{ {} }};", fields.join(" "));
                    name
                }
            }
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Handle(_)
            | Type::Queue(_)
            | Type::Table(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => return,
        };
        self.type_names.insert(key, name);
    }

    /// The C name of a type whose definition, if it needs one, exists.
    fn name_of(&mut self, t: &Type) -> String {
        match t {
            Type::Int(k) | Type::Number(_, k) => k.c_name().to_string(),
            Type::F32 => "float".to_string(),
            Type::F64 => "double".to_string(),
            Type::Bool => "bool".to_string(),
            Type::Enum(e) if !self.p.enums.get(*e).is_some_and(crate::check::EnumInfo::has_data) => "uint32_t".to_string(),
            Type::Handle(h) => {
                if matches!(h, HandleK::Audio | HandleK::Midi) {
                    self.audio = true;
                }
                h.c_name().to_string()
            }
            Type::Queue(_) => "motl_queue".to_string(),
            Type::Table(_) => "motl_table".to_string(),
            Type::Array(..) | Type::Optional(_) | Type::Slice(_) | Type::Struct(_) | Type::Enum(_) | Type::List(_) => {
                match type_key(t).and_then(|key| self.type_names.get(&key)) {
                    Some(name) => name.clone(),
                    None => {
                        self.bug();
                        "void".to_string()
                    }
                }
            }
            Type::Void | Type::Str | Type::IntLit | Type::FloatLit | Type::NoneLit | Type::FillLit | Type::Unknown => {
                "void".to_string()
            }
        }
    }

    fn slice_cty(&mut self, e: &Type, mutable: bool) -> String {
        if !mutable {
            return self.cty(&Type::Slice(Rc::new(e.clone())));
        }
        let key = (4u8, e.plain());
        if let Some(name) = self.type_names.get(&key) {
            return name.clone();
        }
        let elem = self.cty(e);
        let name = format!("struct t_0m{}", self.type_names.len() + 1);
        let _ = writeln!(self.types, "{name} {{ {elem} *p; uint64_t n; }};");
        self.type_names.insert(key, name.clone());
        name
    }

    fn zero(&self, t: &Type) -> &'static str {
        match t {
            Type::Enum(e) if self.p.enums.get(*e).is_some_and(crate::check::EnumInfo::has_data) => "{0}",
            Type::Int(_) | Type::Number(..) | Type::Enum(_) => "0",
            Type::F32 | Type::F64 => "0.0",
            Type::Bool => "false",
            Type::Array(..)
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
            | Type::Unknown => "{0}",
        }
    }

    // ----- expressions -----

    fn literal(&mut self, e: &Expr, t: &Type) -> String {
        let text = match &e.kind {
            // `negate` of a literal, whose digits may be grouped
            ExprKind::Call { args, .. } => match self.first(args) {
                Some(arg) => format!("-{}", arg.text.replace('_', "")),
                None => String::new(),
            },
            // digits may be grouped with `_`, which C doesn't allow
            ExprKind::Float => e.text.replace('_', ""),
            ExprKind::Int(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. }
            | ExprKind::Array(_)
            | ExprKind::Path(_)
            | ExprKind::Struct { .. } => e.text.clone(),
        };
        match t {
            Type::Int(k) | Type::Number(_, k) => {
                let v = crate::body::int_literal_value(e).unwrap_or(0);
                int_c(v, *k)
            }
            Type::F32 => format!("{text}f"),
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
            | Type::Unknown => text,
        }
    }

    /// Emits what evaluates `e` and returns a C operand for its value.
    fn expr(&mut self, e: &Expr) -> String {
        let t = self.ty_of(e);
        if is_literal(e) {
            return self.literal(e, &t);
        }
        match &e.kind {
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::None => {
                let c = self.cty(&t);
                self.temp(&c, "{0}")
            }
            ExprKind::Some(inner) => {
                let v = self.expr(inner);
                let c = self.cty(&t);
                self.temp(&c, &format!("{{ true, {v} }}"))
            }
            ExprKind::Convert { kind, value, .. } => {
                let from = self.ty_of(value);
                let v = self.expr(value);
                self.convert(*kind, &from, &t, &v)
            }
            ExprKind::Array(elems) => {
                let vals = self.values(elems);
                let c = self.cty(&t);
                self.temp(&c, &format!("{{{{ {} }}}}", vals.join(", ")))
            }
            ExprKind::Struct { name, fields, .. } => {
                let exprs: Vec<&Expr> = fields.iter().map(|f| &f.2).collect();
                let view = if let Type::Struct(id) = &t { self.p.structs.get(*id).filter(|s| s.holder).map(|_| *id) } else { None };
                let vals = match view {
                    Some(id) => self.view_values(id, &exprs),
                    None => self.values_ref(&exprs),
                };
                let c = self.cty(&t);
                let data = format!("{{ {} }}", vals.join(", "));
                if let Type::Enum(e) = t {
                    // `make choice.variant(...)`
                    let ord = match self.an().path.get(name.id) {
                        Some(PathRoot::Variant(_, ord)) => *ord,
                        Some(PathRoot::Local | PathRoot::Const(_)) | None => {
                            self.bug();
                            0
                        }
                    };
                    let init = self.variant_init(e, ord, Some(data));
                    return self.temp(&c, &init);
                }
                self.temp(&c, &data)
            }
            ExprKind::Path(path) => self.path(path),
            ExprKind::Call { .. } => self.call(e).0,
            ExprKind::Str(_) => e.text.clone(),
            // digits may be grouped with `_`, which C doesn't allow
            ExprKind::Int(_) | ExprKind::Float => e.text.replace('_', ""),
        }
    }

    /// A view's fields (SPEC.md section 5.4): each slice as its C struct,
    /// mutable for an `edit` field. A slice only reads its root, so no
    /// later value changes it.
    fn view_values(&mut self, id: usize, exprs: &[&Expr]) -> Vec<String> {
        let p = self.p;
        let Some(s) = p.structs.get(id) else { return Vec::new() };
        let mut out = Vec::new();
        for (k, e) in exprs.iter().enumerate() {
            let edit = s.edit.get(k).copied().unwrap_or(false);
            let v = if matches!(s.fields.get(k).map(|f| &f.1), Some(Type::Slice(_))) {
                self.slice_arg(e, edit)
            } else if matches!(s.fields.get(k).map(|f| &f.1), Some(Type::List(_))) {
                format!("&{}", self.expr(e))
            } else {
                let v = self.expr(e);
                self.snapshot(v, e, exprs.iter().skip(k + 1).any(|x| contains_call(x)))
            };
            out.push(v);
        }
        out
    }

    /// Values evaluated left to right; a plain read is copied into a
    /// temporary when a later value contains a call.
    fn values(&mut self, exprs: &[Expr]) -> Vec<String> {
        let refs: Vec<&Expr> = exprs.iter().collect();
        self.values_ref(&refs)
    }

    fn values_ref(&mut self, exprs: &[&Expr]) -> Vec<String> {
        let mut out = Vec::new();
        for (k, e) in exprs.iter().enumerate() {
            let v = self.expr(e);
            out.push(self.snapshot(v, e, exprs.iter().skip(k + 1).any(|x| contains_call(x))));
        }
        out
    }

    fn snapshot(&mut self, v: String, e: &Expr, later_call: bool) -> String {
        if later_call && matches!(e.kind, ExprKind::Path(_)) {
            let t = self.ty_of(e);
            let c = self.cty(&t);
            return self.temp(&c, &v);
        }
        v
    }

    /// An operand that is a temporary: copies anything else into one.
    fn as_temp(&mut self, t: &Type, v: String) -> String {
        if v.starts_with("t_0t") && !v.contains('.') && !v.contains('[') {
            v
        } else {
            let c = self.cty(t);
            self.temp(&c, &v)
        }
    }

    fn convert(&mut self, kind: Conversion, from: &Type, to: &Type, v: &str) -> String {
        // a number type converts as its base (SPEC.md section 5.3): to or
        // from its base, it is a copy
        let (from, to) = (&from.plain(), &to.plain());
        let cto = self.cty(to);
        if from == to {
            return self.temp(&cto, v);
        }
        match (from, to) {
            (Type::Enum(_), Type::Int(IntK::U32)) => self.temp(&cto, v),
            (Type::Enum(_), _) => self.temp(&cto, &format!("motl_as_u32_{}({v})", to.suffix())),
            (_, Type::Enum(e)) => {
                let raw = if *from == Type::Int(IntK::U32) {
                    self.temp("uint32_t", v)
                } else {
                    self.temp("uint32_t", &format!("motl_as_{}_u32({v})", from.suffix()))
                };
                let p = self.p;
                let count = self.entry(&p.enums, *e).map_or(0, |info| info.variants.len());
                let limit = self.temp("uint32_t", &format!("UINT32_C({count})"));
                let ok = self.temp("bool", &format!("{raw} < {limit}"));
                self.line(&format!("if (!{ok}) {{"));
                self.indent += 1;
                self.line("motl_trap(MOTL_TRAP_CONVERSION);");
                self.indent -= 1;
                self.line("}");
                raw
            }
            _ => {
                let call = format!("motl_{}_{}_{}({v})", kind.runtime_word(), from.suffix(), to.suffix());
                self.temp(&cto, &call)
            }
        }
    }

    fn root_text(&mut self, path: &Path) -> (String, Type) {
        match self.an().path.get(path.id) {
            Some(PathRoot::Local) | None => {
                let Some(l) = self.locals.get(&path.root).cloned() else {
                    // The checker declared every local it lets through.
                    self.bug();
                    return (format!("v_{}", path.root), Type::Unknown);
                };
                let text = if l.ptr { format!("(*v_{})", path.root) } else { format!("v_{}", path.root) };
                (text, l.ty)
            }
            Some(PathRoot::Const(c)) => {
                self.used_consts.insert(*c);
                let p = self.p;
                let Some(info) = self.entry(&p.consts, *c) else { return (String::new(), Type::Unknown) };
                let prefix = self.entry(&p.modules, info.module).map_or("", |md| md.c_prefix.as_str());
                (format!("{prefix}{}", info.name), info.ty.clone())
            }
            Some(PathRoot::Variant(e, ord)) => {
                let (e, ord) = (*e, *ord);
                let t = Type::Enum(e);
                if !self.data_choice(&t) {
                    return (format!("UINT32_C({ord})"), t);
                }
                let init = self.variant_init(e, ord, None);
                let c = self.cty(&t);
                (self.temp(&c, &init), t)
            }
        }
    }

    /// Whether `t` is a choice with data, a struct in C.
    fn data_choice(&self, t: &Type) -> bool {
        matches!(t, Type::Enum(e) if self.p.enums.get(*e).is_some_and(crate::check::EnumInfo::has_data))
    }

    /// The C initializer of a choice with data: the tag, then each data
    /// variant's struct, `data` for variant `ord` and zero for the others.
    fn variant_init(&mut self, e: usize, ord: u32, data: Option<String>) -> String {
        let p = self.p;
        let Some(info) = self.entry(&p.enums, e) else { return "{0}".to_string() };
        let mut parts = vec![format!("UINT32_C({ord})")];
        for (k, id) in info.data.iter().enumerate() {
            if id.is_some() {
                parts.push(match &data {
                    Some(d) if k == ord as usize => d.clone(),
                    Some(_) | None => "{0}".to_string(),
                });
            }
        }
        format!("{{ {} }}", parts.join(", "))
    }

    /// The number of path parts the root resolution consumed.
    fn root_parts(&mut self, path: &Path) -> usize {
        match self.an().path.get(path.id) {
            Some(PathRoot::Variant(..)) => path.parts.len(),
            Some(PathRoot::Const(_)) if self.module().is_some_and(|md| md.use_names.contains_key(&path.root)) => 1,
            Some(PathRoot::Local | PathRoot::Const(_)) | None => 0,
        }
    }

    /// An lvalue (or value) for a path's first `upto` parts, with its type.
    fn place(&mut self, path: &Path, upto: usize) -> (String, Type) {
        let (mut text, mut t) = self.root_text(path);
        let start = self.root_parts(path);
        for part in path.parts.iter().take(upto).skip(start) {
            match part {
                PathPart::Field { name, .. } => (text, t) = self.field_of(text, &t, name),
                PathPart::Index { index, .. } => {
                    let i = self.expr(index);
                    let (len, elem, field) = self.extent(&text, &t);
                    let checked = self.temp("uint64_t", &format!("motl_check_index({i}, {len})"));
                    text = format!("{text}.{field}[{checked}]");
                    t = elem;
                }
                PathPart::Slice { .. } => {}
            }
        }
        (text, t)
    }

    /// A field of a C value of type `t`, and the field's type.
    fn field_of(&mut self, text: String, t: &Type, name: &str) -> (String, Type) {
        let ft = match t {
            Type::Struct(id) => {
                let p = self.p;
                self.entry(&p.structs, *id).and_then(|s| s.fields.iter().find(|f| f.0 == name)).map(|f| f.1.clone())
            }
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
            | Type::List(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => None,
        };
        // A built-in struct's fields are the runtime's, named as in MotL.
        let builtin = matches!(t, Type::Struct(id) if self.p.structs.get(*id).is_some_and(|s| s.module.is_none()));
        let prefix = if builtin { "" } else { "v_" };
        // a list field points to the list (SPEC.md section 14.2)
        if let Some(ft @ Type::List(_)) = ft {
            return (format!("(*{text}.{prefix}{name})"), ft);
        }
        (format!("{text}.{prefix}{name}"), ft.unwrap_or(Type::Unknown))
    }

    /// The length, element type and pointer field of an array or slice.
    fn extent(&self, text: &str, t: &Type) -> (String, Type, &'static str) {
        match t {
            Type::Array(n, e) => (format!("UINT64_C({n})"), (**e).clone(), "e"),
            Type::Slice(e) | Type::List(e) => (format!("{text}.n"), (**e).clone(), "p"),
            Type::Int(_) | Type::Number(..)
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
            | Type::FillLit
            | Type::Unknown => ("0".to_string(), Type::Unknown, "e"),
        }
    }

    fn path(&mut self, path: &Path) -> String {
        self.place(path, path.parts.len()).0
    }

    /// The pointer and length of a slice argument.
    fn slice_parts(&mut self, e: &Expr) -> (String, String) {
        // A string's own bytes (SPEC.md section 14.2).
        if let ExprKind::Str(text) = &e.kind {
            let ptr = self.temp("const uint8_t *", &format!("motl_text({})", c_string(text)));
            return (ptr, format!("UINT64_C({})", text.len()));
        }
        if let ExprKind::Path(path) = &e.kind {
            if let Some(PathPart::Slice { lo, hi, .. }) = path.parts.last() {
                let (base, t) = self.place(path, path.parts.len().saturating_sub(1));
                let lo = self.expr(lo);
                let hi = self.expr(hi);
                let hi = self.snapshot_u64(hi);
                let (len, _, field) = self.extent(&base, &t);
                let start = self.temp("uint64_t", &format!("motl_check_slice({lo}, {hi}, {len})"));
                let n = self.temp("uint64_t", &format!("motl_sub_u64({hi}, {start})"));
                return (format!("{base}.{field} + {start}"), n);
            }
        }
        let v = self.expr(e);
        match self.ty_of(e) {
            Type::Array(n, _) => (format!("{v}.e"), format!("UINT64_C({n})")),
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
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
            | Type::Unknown => (format!("{v}.p"), format!("{v}.n")),
        }
    }

    fn snapshot_u64(&mut self, v: String) -> String {
        if v.starts_with("t_0t") || v.starts_with("UINT64_C") {
            v
        } else {
            self.temp("uint64_t", &v)
        }
    }

    /// A slice argument as the struct a function takes.
    fn slice_arg(&mut self, e: &Expr, mutable: bool) -> String {
        let t = self.ty_of(e);
        let elem = if let Type::Array(_, inner) = &t {
            // an array passed whole (SPEC.md section 7.3)
            (**inner).clone()
        } else {
            t.slice_elem().cloned().unwrap_or(Type::Unknown)
        };
        let whole = matches!(t, Type::Slice(_))
            && matches!(&e.kind, ExprKind::Path(p) if !matches!(p.parts.last(), Some(PathPart::Slice { .. })));
        if whole {
            if let ExprKind::Path(p) = &e.kind {
                if p.parts.is_empty() {
                    let is_mutable = self.locals.get(&p.root).is_some_and(|l| l.mutable_slice);
                    if is_mutable == mutable {
                        return format!("v_{}", p.root);
                    }
                }
            }
        }
        let (ptr, n) = self.slice_parts(e);
        let c = self.slice_cty(&elem, mutable);
        self.temp(&c, &format!("{{ {ptr}, {n} }}"))
    }

    fn location(&mut self, pos: Pos) -> String {
        let place = match self.module().and_then(|md| md.file.as_ref()) {
            Some(f) => format!("{f}:{}:{}", pos.line, pos.col),
            None => format!("{}:{}", pos.line, pos.col),
        };
        c_string(&place)
    }

    /// Emits a call. Returns its operand (empty for void) and, for a
    /// failing call, the temporary holding its error code.
    fn call(&mut self, e: &Expr) -> (String, Option<String>) {
        let ExprKind::Call { callee, args, .. } = &e.kind else {
            // Only calls come here.
            self.bug();
            return (String::new(), None);
        };
        let t = self.ty_of(e);
        match self.an().call.get(e.id).cloned() {
            Some(CallTarget::User(f)) => self.user_call(f, args),
            Some(CallTarget::NegLiteral) => (self.literal(e, &t), None),
            Some(CallTarget::Builtin) | None => self.builtin_call(e, &callee.root, args, &t),
        }
    }

    fn user_call(&mut self, f: usize, args: &[Arg]) -> (String, Option<String>) {
        let p = self.p;
        let Some(info) = self.entry(&p.funcs, f) else { return (String::new(), None) };
        let prefix = self.entry(&p.modules, info.module).map_or("", |md| md.c_prefix.as_str());
        let name = format!("{prefix}{}", info.name);
        let mut cargs = Vec::new();
        let changed = changed_roots(args);
        for (k, (arg, (mode, _, pty))) in args.iter().zip(&info.params).enumerate() {
            let later = args.iter().skip(k + 1).any(|a| contains_call(&a.expr));
            cargs.push(self.arg(arg, *mode, pty, later, &changed));
        }
        // the depth of the call in its cycle (SPEC.md section 14.2)
        if info.cycle.is_some() {
            cargs.push(if info.cycle == self.cycle { "t_0deep".to_string() } else { "UINT32_C(0)".to_string() });
        }
        self.finish_call(&name, cargs, &info.result, info.fails)
    }

    /// An argument as the callee's parameter takes it. `changed` holds
    /// the roots of the call's `edit` and `sink` arguments, or of the
    /// whole `together` block's.
    fn arg(&mut self, arg: &Arg, mode: Mode, pty: &Type, later_call: bool, changed: &[&str]) -> String {
        match (mode, pty) {
            // the list itself, in place (SPEC.md section 9.11)
            (_, Type::List(_)) => format!("&{}", self.expr(&arg.expr)),
            (Mode::View, Type::Slice(_)) => self.slice_arg(&arg.expr, false),
            (Mode::Edit, Type::Slice(_)) => self.slice_arg(&arg.expr, true),
            (Mode::Edit, _) => format!("&{}", self.expr(&arg.expr)),
            (Mode::View, _) if self.by_pointer(pty) => self.view_arg(arg, pty, later_call, changed),
            (Mode::View | Mode::Sink, _) => {
                let v = self.expr(&arg.expr);
                self.snapshot(v, &arg.expr, later_call)
            }
        }
    }

    /// Whether a `view` parameter of type `t` is a pointer to `const`:
    /// a struct, an array, an optional or a choice with data (SPEC.md
    /// section 14.2).
    fn by_pointer(&self, t: &Type) -> bool {
        matches!(t, Type::Struct(_) | Type::Array(..) | Type::Optional(_)) || self.data_choice(t)
    }

    /// A `view` argument passed by pointer: the address of its place, or
    /// of a copy where the place could change before the callee returns.
    /// A path is copied when it is a part of a variable that another
    /// argument may change (a copied part, SPEC.md section 7.2), or when
    /// a later argument makes a call and its root is a `mutable` or an
    /// `edit` parameter, which the call could change. Any other value
    /// goes in a temporary.
    fn view_arg(&mut self, arg: &Arg, pty: &Type, later_call: bool, changed: &[&str]) -> String {
        let v = self.expr(&arg.expr);
        let v = match &arg.expr.kind {
            ExprKind::Path(p) => {
                let shared = !p.parts.is_empty() && changed.contains(&p.root.as_str());
                let changes = self.locals.get(&p.root).is_some_and(|l| l.changes);
                if (later_call && changes) || shared {
                    let c = self.cty(pty);
                    self.temp(&c, &v)
                } else {
                    v
                }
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
            | ExprKind::Struct { .. } => self.as_temp(pty, v),
        };
        format!("&{v}")
    }

    fn finish_call(&mut self, name: &str, mut cargs: Vec<String>, result: &Type, fails: Option<usize>) -> (String, Option<String>) {
        if let Some(e) = fails {
            let mut out = String::new();
            if *result != Type::Void {
                let c = self.cty(result);
                let zero = self.zero(result);
                out = self.temp(&c, zero);
                cargs.push(format!("&{out}"));
            }
            let et = Type::Enum(e);
            let fail = if self.data_choice(&et) {
                let c = self.cty(&et);
                let fail = self.temp(&c, "{0}");
                cargs.push(format!("&{fail}"));
                Some(fail)
            } else {
                None
            };
            let code = self.temp("uint32_t", &format!("{name}({})", cargs.join(", ")));
            if let Some(fail) = fail {
                self.fail_of.insert(code.clone(), (fail, et));
            }
            return (out, Some(code));
        }
        let call = format!("{name}({})", cargs.join(", "));
        if *result == Type::Void {
            self.line(&format!("{call};"));
            (String::new(), None)
        } else {
            let c = self.cty(result);
            (self.temp(&c, &call), None)
        }
    }

    /// Two operands, which the checker made sure of.
    #[track_caller]
    fn pair(&mut self, vals: &[String]) -> (String, String) {
        match vals {
            [a, b, ..] => (a.clone(), b.clone()),
            _ => {
                self.bug();
                (String::new(), String::new())
            }
        }
    }

    fn builtin_call(&mut self, e: &Expr, name: &str, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let operand = self.an().operand.get(e.id).cloned().unwrap_or(Type::Unknown);
        let op = |sym: &str| sym.to_string();
        let none = (String::new(), None);
        match name {
            "add" | "subtract" | "multiply" | "negate" | "divide" | "divide_truncate" | "divide_floor" | "remainder"
            | "modulo" | "wrap_add" | "wrap_subtract" | "wrap_multiply" | "bit_and" | "bit_or" | "bit_exclusive_or"
            | "bit_not" | "shift_left" | "shift_right" | "fused_multiply_add" | "square_root" | "sine" | "cosine"
            | "tangent" | "hyperbolic_tangent" | "exponential" | "logarithm" | "logarithm_10" | "power" | "floor"
            | "ceiling" | "round" | "absolute" | "minimum" | "maximum" => {
                let vals = self.arg_values(args);
                let c = self.cty(t);
                if operand.is_int() || crate::builtins::is_math(name) {
                    let call =
                        format!("motl_{}_{}({})", crate::builtins::runtime_name(name), operand.suffix(), vals.join(", "));
                    return (self.temp(&c, &call), None);
                }
                let vals: Vec<String> = vals.into_iter().map(|v| self.as_temp(&operand, v)).collect();
                let text = match name {
                    "negate" => format!("-{}", vals.first().map_or("", String::as_str)),
                    _ => {
                        let sym = match name {
                            "add" => op("+"),
                            "subtract" => op("-"),
                            "multiply" => op("*"),
                            _ => op("/"),
                        };
                        let (a, b) = self.pair(&vals);
                        format!("{a} {sym} {b}")
                    }
                };
                (self.temp(&c, &text), None)
            }
            // `and` and `or` evaluate their second argument only when it
            // decides the result (SPEC.md section 6).
            "and" | "or" => {
                let (Some(left), Some(right)) = (args.first(), args.get(1)) else {
                    self.bug();
                    return none;
                };
                let a = self.expr(&left.expr);
                let result = self.temp("bool", &a);
                let test = if name == "and" { result.clone() } else { format!("!{result}") };
                self.line(&format!("if ({test}) {{"));
                self.indent += 1;
                let b = self.expr(&right.expr);
                self.line(&format!("{result} = {b};"));
                self.indent -= 1;
                self.line("}");
                (result, None)
            }
            "equal" | "not_equal" | "less" | "less_or_equal" | "greater" | "greater_or_equal" => {
                let vals = self.arg_values(args);
                let vals: Vec<String> = vals.into_iter().map(|v| self.as_temp(&operand, v)).collect();
                let sym = match name {
                    "equal" => "==",
                    "not_equal" => "!=",
                    "less" => "<",
                    "less_or_equal" => "<=",
                    "greater" => ">",
                    _ => ">=",
                };
                let (a, b) = self.pair(&vals);
                (self.temp("bool", &format!("{a} {sym} {b}")), None)
            }
            "not" => {
                let Some(arg) = self.first(args) else { return none };
                let v = self.expr(arg);
                let v = self.as_temp(&Type::Bool, v);
                (self.temp("bool", &format!("!{v}")), None)
            }
            "expect_equal" => {
                let vals = self.arg_values(args);
                let suffix = match operand {
                    Type::Bool => "bool",
                    Type::Int(k) | Type::Number(_, k) if k.signed() => "i64",
                    Type::Int(_) | Type::Number(..)
                    | Type::F32
                    | Type::F64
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
                    | Type::Unknown => "u64",
                };
                let at = self.location(e.pos);
                let (a, b) = self.pair(&vals);
                self.line(&format!("motl_expect_eq_{suffix}({a}, {b}, {at});"));
                none
            }
            "expect" => {
                let Some(arg) = self.first(args) else { return none };
                let v = self.expr(arg);
                let at = self.location(e.pos);
                self.line(&format!("motl_expect({v}, {at});"));
                none
            }
            "print" => {
                let Some(arg) = self.first(args) else { return none };
                let ExprKind::Str(text) = &arg.kind else {
                    // The checker allows only a string here.
                    self.bug();
                    return none;
                };
                self.line(&format!("motl_print({}, {});", c_string(text), text.len()));
                none
            }
            "trap" => {
                let Some(arg) = self.first(args) else { return none };
                let ExprKind::Str(text) = &arg.kind else {
                    // The checker allows only a string here.
                    self.bug();
                    return none;
                };
                let at = self.location(e.pos);
                self.line(&format!("motl_trap_reason({}, {}, {at});", c_string(text), text.len()));
                none
            }
            "print_i64" | "print_u64" | "print_bool" | "print_f32" | "print_f64" | "exit" | "sleep_milliseconds" => {
                let Some(arg) = self.first(args) else { return none };
                let v = self.expr(arg);
                self.line(&format!("motl_{}({v});", crate::builtins::runtime_name(name)));
                none
            }
            "connection_abort" => {
                // The one runtime function that takes a handle and can't fail.
                let Some(arg) = self.first(args) else { return none };
                let v = self.expr(arg);
                self.line(&format!("motl_conn_abort({v});"));
                none
            }
            "clock_monotonic_nanoseconds" => (self.temp("uint64_t", "motl_clock_mono_ns()"), None),
            "print_bytes" => {
                let Some(arg) = self.first(args) else { return none };
                let (ptr, n) = self.slice_parts(arg);
                self.line(&format!("motl_print_bytes({ptr}, {n});"));
                none
            }
            "bytes_of" => {
                let Some(arg) = self.first(args) else { return none };
                let ExprKind::Str(text) = &arg.kind else {
                    // The checker allows only a string here.
                    self.bug();
                    return none;
                };
                let bytes: Vec<String> = text.bytes().map(|b| b.to_string()).collect();
                let c = self.cty(t);
                (self.temp(&c, &format!("{{{{ {} }}}}", bytes.join(", "))), None)
            }
            "length" => {
                let Some(a) = self.first(args) else { return none };
                let at = self.ty_of(a);
                let is_slice_expr =
                    matches!(&a.kind, ExprKind::Path(p) if matches!(p.parts.last(), Some(PathPart::Slice { .. })));
                if is_slice_expr {
                    let (_, n) = self.slice_parts(a);
                    return (n, None);
                }
                let v = self.expr(a);
                match at {
                    Type::Array(n, _) => {
                        // Evaluated for its bounds checks and calls only.
                        self.line(&format!("(void){v};"));
                        (format!("UINT64_C({n})"), None)
                    }
                    Type::Int(_) | Type::Number(..)
                    | Type::F32
                    | Type::F64
                    | Type::Bool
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
                    | Type::Unknown => (self.temp("uint64_t", &format!("{v}.n")), None),
                }
            }
            "is_some" => {
                let Some(arg) = self.first(args) else { return none };
                let v = self.expr(arg);
                let ot = self.ty_of(arg);
                let v = self.as_temp(&ot, v);
                (self.temp("bool", &format!("{v}.has")), None)
            }
            "fill" => {
                let Some(arg) = self.first(args) else { return none };
                (self.fill(arg, t), None)
            }
            "swap_elements" => {
                self.swap(args);
                none
            }
            "region_take" => self.region_take(args, t),
            "list_create" => {
                // empty, with no memory yet (SPEC.md section 9.11)
                let Some(memory) = self.first(args) else { return none };
                let memory = self.expr(memory);
                let c = self.cty(t);
                (self.temp(&c, &format!("{{ 0, UINT64_C(0), UINT64_C(0), &{memory} }}")), None)
            }
            "list_add" => self.list_add(args),
            "list_length" => {
                let Some(items) = self.first(args) else { return none };
                let v = self.expr(items);
                (self.temp("uint64_t", &format!("{v}.n")), None)
            }
            "list_shorten" => {
                let (Some(items), Some(length)) = (args.first(), args.get(1)) else {
                    self.bug();
                    return none;
                };
                let v = self.expr(&items.expr);
                let length = self.expr(&length.expr);
                self.line(&format!("{v}.n = motl_list_shorten({length}, {v}.n);"));
                none
            }
            "queue_create" => self.queue_create(args, t),
            "queue_send" => self.queue_send(args),
            "queue_receive" => self.queue_receive(args, t),
            "queue_release" => {
                if let Some(messages) = self.first(args) {
                    let v = self.expr(messages);
                    self.line(&format!("motl_queue_release({v});"));
                }
                none
            }
            "midi_receive" => self.midi_receive(args, t),
            "table_create" => self.table_create(args, t),
            "table_put" => self.table_put(args),
            "table_find" => self.table_find(args, t),
            "table_release" => {
                if let Some(entries) = self.first(args) {
                    let v = self.expr(entries);
                    self.line(&format!("motl_table_release({v});"));
                }
                none
            }
            _ => self.runtime_call(name, args, t),
        }
    }

    fn arg_values(&mut self, args: &[Arg]) -> Vec<String> {
        let exprs: Vec<&Expr> = args.iter().map(|a| &a.expr).collect();
        self.values_ref(&exprs)
    }

    fn fill(&mut self, value: &Expr, t: &Type) -> String {
        let c = self.cty(t);
        if is_zero(value) {
            return self.temp(&c, "{0}");
        }
        let Type::Array(n, elem) = t else { return self.temp(&c, "{0}") };
        let elem = (**elem).clone();
        let v = self.expr(value);
        let ce = self.cty(&elem);
        let v = self.temp(&ce, &v);
        let arr = self.temp(&c, "{0}");
        let i = self.temp("uint64_t", "UINT64_C(0)");
        let limit = self.temp("uint64_t", &format!("UINT64_C({n})"));
        self.line("while (1) {");
        self.indent += 1;
        let more = self.temp("bool", &format!("{i} < {limit}"));
        self.line(&format!("if (!{more}) break;"));
        self.line(&format!("{arr}.e[{i}] = {v};"));
        self.line(&format!("{i} = motl_add_u64({i}, UINT64_C(1));"));
        self.indent -= 1;
        self.line("}");
        arr
    }

    fn swap(&mut self, args: &[Arg]) {
        let [target, first, second, ..] = args else {
            // The checker counted three arguments.
            self.bug();
            return;
        };
        let (target, first, second) = (&target.expr, &first.expr, &second.expr);
        let tt = self.ty_of(target);
        let slice_expr = matches!(&target.kind, ExprKind::Path(p) if matches!(p.parts.last(), Some(PathPart::Slice { .. })));
        let (base, field, len, elem) = if slice_expr {
            let elem = tt.array_elem().cloned().unwrap_or(Type::Unknown);
            let s = self.slice_arg(target, true);
            (s.clone(), "p", format!("{s}.n"), elem)
        } else {
            let v = self.expr(target);
            let (len, elem, field) = self.extent(&v, &tt);
            (v, field, len, elem)
        };
        let i = self.expr(first);
        let i = self.snapshot(i, first, contains_call(second));
        let j = self.expr(second);
        let a = self.temp("uint64_t", &format!("motl_check_index({i}, {len})"));
        let b = self.temp("uint64_t", &format!("motl_check_index({j}, {len})"));
        let ce = self.cty(&elem);
        let keep = self.temp(&ce, &format!("{base}.{field}[{a}]"));
        self.line(&format!("{base}.{field}[{a}] = {base}.{field}[{b}];"));
        self.line(&format!("{base}.{field}[{b}] = {keep};"));
    }

    /// `region_take(edit memory, count: n)` for a `slice of T`: the
    /// runtime gets the element size as `sizeof(T)` and hands back untyped
    /// memory, which C converts to `T *` without a cast.
    fn region_take(&mut self, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let (Some(memory), Some(count), Some(elem)) = (args.first(), args.get(1), t.slice_elem().cloned()) else {
            self.bug();
            return (String::new(), None);
        };
        let memory = format!("&{}", self.expr(&memory.expr));
        let count = self.expr(&count.expr);
        let count = self.temp("uint64_t", &count);
        let ce = self.cty(&elem);
        let raw = self.temp("void *", "0");
        let code = self.temp("uint32_t", &format!("motl_region_take({memory}, {count}, sizeof({ce}), &{raw})"));
        let cs = self.slice_cty(&elem, true);
        let out = self.temp(&cs, &format!("{{ {raw}, {count} }}"));
        (out, Some(code))
    }

    /// `list_add(edit items, value)`: the value is held in a temporary of
    /// the list's type first, which also widens it; the runtime copies it
    /// in, moving the values to a new piece of the region when the list is
    /// full, and gives back where they are now (SPEC.md section 9.11).
    fn list_add(&mut self, args: &[Arg]) -> (String, Option<String>) {
        let (Some(items), Some(value)) = (args.first(), args.get(1)) else {
            self.bug();
            return (String::new(), None);
        };
        let Type::List(vt) = self.ty_of(&items.expr) else {
            self.bug();
            return (String::new(), None);
        };
        let list = self.expr(&items.expr);
        let v = self.expr(&value.expr);
        let cv = self.cty(&vt);
        let held = self.temp(&cv, &v);
        let moved = self.temp("void *", "0");
        let code = self.temp(
            "uint32_t",
            &format!("motl_list_add({list}.memory, {list}.p, &{list}.n, &{list}.room, &{held}, sizeof({cv}), &{moved})"),
        );
        self.line(&format!("{list}.p = {moved};"));
        (String::new(), Some(code))
    }

    /// `queue_create(capacity: n)` for a `queue of T`: the runtime gets the
    /// message size as `sizeof(T)` (SPEC.md section 9.7).
    fn queue_create(&mut self, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let (Some(capacity), Type::Queue(message)) = (args.first(), t) else {
            self.bug();
            return (String::new(), None);
        };
        let capacity = self.expr(&capacity.expr);
        let capacity = self.temp("uint64_t", &capacity);
        let cm = self.cty(message);
        let out = self.temp("motl_queue", "{0}");
        let code = self.temp("uint32_t", &format!("motl_queue_create({capacity}, sizeof({cm}), &{out})"));
        (out, Some(code))
    }

    /// `queue_send(edit messages, message: value)`: the runtime copies the
    /// message from memory, so it is held in a temporary of the queue's
    /// message type first, which also widens it.
    fn queue_send(&mut self, args: &[Arg]) -> (String, Option<String>) {
        let (Some(messages), Some(message)) = (args.first(), args.get(1)) else {
            self.bug();
            return (String::new(), None);
        };
        let Type::Queue(mt) = self.ty_of(&messages.expr) else {
            self.bug();
            return (String::new(), None);
        };
        let queue = format!("&{}", self.expr(&messages.expr));
        let v = self.expr(&message.expr);
        let cm = self.cty(&mt);
        let held = self.temp(&cm, &v);
        let code = self.temp("uint32_t", &format!("motl_queue_send({queue}, &{held})"));
        (String::new(), Some(code))
    }

    /// `queue_receive(edit messages)`: an optional whose value the runtime
    /// writes, and whose `has` says if it did.
    fn queue_receive(&mut self, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let Some(messages) = self.first(args) else { return (String::new(), None) };
        let queue = format!("&{}", self.expr(messages));
        let co = self.cty(t);
        let out = self.temp(&co, "{0}");
        let got = self.temp("bool", &format!("motl_queue_receive({queue}, &{out}.value)"));
        self.line(&format!("{out}.has = {got};"));
        (out, None)
    }

    /// `table_create(capacity: n)` for a `table of T`: the runtime gets the
    /// value size as `sizeof(T)` (SPEC.md section 9.10).
    fn table_create(&mut self, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let (Some(capacity), Type::Table(value)) = (args.first(), t) else {
            self.bug();
            return (String::new(), None);
        };
        let capacity = self.expr(&capacity.expr);
        let capacity = self.temp("uint64_t", &capacity);
        let cv = self.cty(value);
        let out = self.temp("motl_table", "{0}");
        let code = self.temp("uint32_t", &format!("motl_table_create({capacity}, sizeof({cv}), &{out})"));
        (out, Some(code))
    }

    /// `table_put(edit entries, key: bytes, value: v)`: the runtime copies
    /// the value from memory, so it is held in a temporary of the table's
    /// value type first, which also widens it.
    fn table_put(&mut self, args: &[Arg]) -> (String, Option<String>) {
        let (Some(entries), Some(key), Some(value)) = (args.first(), args.get(1), args.get(2)) else {
            self.bug();
            return (String::new(), None);
        };
        let Type::Table(vt) = self.ty_of(&entries.expr) else {
            self.bug();
            return (String::new(), None);
        };
        let table = format!("&{}", self.expr(&entries.expr));
        let (ptr, n) = self.slice_parts(&key.expr);
        let v = self.expr(&value.expr);
        let cv = self.cty(&vt);
        let held = self.temp(&cv, &v);
        let code = self.temp("uint32_t", &format!("motl_table_put({table}, {ptr}, {n}, &{held})"));
        (String::new(), Some(code))
    }

    /// `table_find(edit entries, key: bytes)`: an optional whose value the
    /// runtime writes, and whose `has` says if it did.
    fn table_find(&mut self, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let (Some(entries), Some(key)) = (args.first(), args.get(1)) else {
            self.bug();
            return (String::new(), None);
        };
        let table = format!("&{}", self.expr(&entries.expr));
        let (ptr, n) = self.slice_parts(&key.expr);
        let co = self.cty(t);
        let out = self.temp(&co, "{0}");
        let got = self.temp("bool", &format!("motl_table_find({table}, {ptr}, {n}, &{out}.value)"));
        self.line(&format!("{out}.has = {got};"));
        (out, None)
    }

    /// `midi_receive(edit input)`: as `queue_receive`, an optional whose
    /// value the runtime writes, and whose `has` says if it did.
    fn midi_receive(&mut self, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let Some(input) = self.first(args) else { return (String::new(), None) };
        self.audio = true;
        let input = format!("&{}", self.expr(input));
        let co = self.cty(t);
        let out = self.temp(&co, "{0}");
        let got = self.temp("bool", &format!("motl_midi_receive({input}, &{out}.value)"));
        self.line(&format!("{out}.has = {got};"));
        (out, None)
    }

    fn runtime_call(&mut self, name: &str, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let Some(crate::builtins::Builtin::Fixed(fx)) = crate::builtins::builtin(name) else {
            return (String::new(), None);
        };
        if crate::builtins_data::AUDIO_RUNTIME.contains(&name) {
            self.audio = true;
        }
        let mut cargs = Vec::new();
        for (k, (arg, (mode, pty))) in args.iter().zip(&fx.params).enumerate() {
            let later = args.iter().skip(k + 1).any(|a| contains_call(&a.expr));
            match (mode, pty) {
                (_, Type::Slice(_)) => {
                    let (ptr, n) = self.slice_parts(&arg.expr);
                    cargs.push(ptr);
                    cargs.push(n);
                }
                (Mode::Edit, _) => cargs.push(format!("&{}", self.expr(&arg.expr))),
                (_, Type::Array(4, _)) => {
                    let v = self.expr(&arg.expr);
                    let v = self.snapshot(v, &arg.expr, later);
                    for i in 0..4 {
                        cargs.push(format!("{v}.e[{i}]"));
                    }
                }
                (Mode::View | Mode::Sink, _) => {
                    let v = self.expr(&arg.expr);
                    cargs.push(self.snapshot(v, &arg.expr, later));
                }
            }
        }
        let result = if fx.fails.is_some() { fx.result.clone() } else { t.clone() };
        self.finish_call(&format!("motl_{}", crate::builtins::runtime_name(name)), cargs, &result, fx.fails)
    }

    // ----- statements -----

    fn block(&mut self, b: &Block) {
        self.indent += 1;
        for s in &b.statements {
            self.statement(s);
        }
        self.indent -= 1;
    }

    /// The value of `init`, running the handler first if it failed or is
    /// `none`.
    fn handled_value(&mut self, s: &Statement, init: &Expr, otherwise: Option<&ElseClause>) -> String {
        let Some(oc) = otherwise else {
            return self.expr(init);
        };
        match self.an().else_kind.get(s.id) {
            Some(ElseKind::Optional) => {
                let ot = self.ty_of(init);
                let v = self.expr(init);
                let v = self.as_temp(&ot, v);
                self.line(&format!("if (!{v}.has) {{"));
                let saved = self.line;
                self.block(&oc.block);
                self.line = saved;
                self.line("}");
                format!("{v}.value")
            }
            Some(ElseKind::Index) => match &init.kind {
                ExprKind::Path(path) => self.checked_place(path, oc),
                ExprKind::Int(_)
                | ExprKind::Float
                | ExprKind::Str(_)
                | ExprKind::Bool(_)
                | ExprKind::None
                | ExprKind::Some(_)
                | ExprKind::Convert { .. }
                | ExprKind::Array(_)
                | ExprKind::Call { .. }
                | ExprKind::Struct { .. } => {
                    self.bug();
                    String::new()
                }
            },
            // A `set` target's handler: the value has none.
            Some(ElseKind::Target) => {
                self.bug();
                String::new()
            }
            Some(ElseKind::Fallible) | None => {
                let (v, code) = self.call(init);
                let code = code.unwrap_or_else(|| "0".to_string());
                self.else_block(oc, &code, true);
                v
            }
        }
    }

    /// A path whose last index runs the handler when out of range
    /// (SPEC.md section 7.3), as a C place. Fields of the element may
    /// follow the index: `closed of walk at place`.
    fn checked_place(&mut self, path: &Path, oc: &ElseClause) -> String {
        let Some(k) = path.parts.iter().rposition(|part| matches!(part, PathPart::Index { .. })) else {
            self.bug();
            return self.path(path);
        };
        let (base, t) = self.place(path, k);
        let Some(PathPart::Index { index, .. }) = path.parts.get(k) else {
            self.bug();
            return base;
        };
        let i = self.expr(index);
        let i = self.temp("uint64_t", &i);
        let (len, elem, field) = self.extent(&base, &t);
        self.line(&format!("if (!({i} < {len})) {{"));
        let saved = self.line;
        self.block(&oc.block);
        self.line = saved;
        self.line("}");
        let mut text = format!("{base}.{field}[{i}]");
        let mut t = elem;
        for part in path.parts.iter().skip(k + 1) {
            if let PathPart::Field { name, .. } = part {
                (text, t) = self.field_of(text, &t, name);
            }
        }
        text
    }

    fn else_block(&mut self, oc: &ElseClause, code: &str, binding: bool) {
        self.line(&format!("if ({code} != 0) {{"));
        self.indent += 1;
        if let Binding::Name(name, _) = &oc.binding {
            if binding {
                match self.fail_of.get(code).cloned() {
                    Some((fail, t)) => {
                        let c = self.cty(&t);
                        self.line(&format!("{c} v_{name} = {fail};"));
                        self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false, changes: false });
                    }
                    None => {
                        self.line(&format!("uint32_t v_{name} = motl_sub_u32({code}, UINT32_C(1));"));
                        self.locals.insert(name.clone(), LocalE { ty: Type::Enum(0), ptr: false, mutable_slice: false, changes: false });
                    }
                }
            }
        }
        self.indent -= 1;
        let saved = self.line;
        self.block(&oc.block);
        self.line = saved;
        self.line("}");
    }

    fn statement(&mut self, s: &Statement) {
        let saved = self.line;
        self.line = s.pos.line;
        self.statement_inner(s);
        self.line = saved;
    }

    fn statement_inner(&mut self, s: &Statement) {
        match &s.kind {
            StatementKind::Declare { name, init, otherwise, mutable, .. } => {
                let t = self.an().decl.get(s.id).map(Type::plain).unwrap_or(Type::Unknown);
                if let (false, Some(e)) = (*mutable, t.slice_elem().cloned()) {
                    // a named slice (SPEC.md section 7.3): read-only, made
                    // as an argument is
                    let c = self.slice_cty(&e, false);
                    let value = self.slice_arg(init, false);
                    self.line(&format!("{c} v_{name} = {value};"));
                    self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false, changes: false });
                    return;
                }
                // a slice from a region: its elements can change
                let mutable_slice = matches!(t, Type::Slice(_));
                let c = match t.slice_elem() {
                    Some(e) => self.slice_cty(&e.clone(), true),
                    None => self.cty(&t),
                };
                let value = self.handled_value(s, init, otherwise.as_ref());
                self.line(&format!("{c} v_{name} = {value};"));
                self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice, changes: *mutable });
            }
            StatementKind::Assign { target, value, otherwise, .. } => {
                // The target first, then the value (SPEC.md section 8.3).
                let (place, value_handler) = match otherwise {
                    Some(oc) if self.an().else_kind.get(s.id) == Some(&ElseKind::Target) => {
                        (self.checked_place(target, oc), None)
                    }
                    _ => (self.place(target, target.parts.len()).0, otherwise.as_ref()),
                };
                let v = self.handled_value(s, value, value_handler);
                self.line(&format!("{place} = {v};"));
            }
            StatementKind::Discard { value, otherwise } => {
                let v = self.handled_value(s, value, otherwise.as_ref());
                if !v.is_empty() {
                    self.line(&format!("(void){v};"));
                }
            }
            StatementKind::Call { call, otherwise } => {
                let (_, code) = self.call(call);
                if let (Some(oc), Some(code)) = (otherwise, code) {
                    self.else_block(oc, &code, true);
                }
            }
            StatementKind::If { cond, then, otherwise } => self.if_statement(s.pos.line, cond, then, otherwise),
            StatementKind::Together(calls) => self.together(calls),
            StatementKind::While { cond, body } => {
                self.line("while (1) {");
                self.indent += 1;
                let c = self.expr(cond);
                self.line(&format!("if (!{c}) break;"));
                self.indent -= 1;
                self.block(body);
                self.line = s.pos.line;
                self.line("}");
            }
            StatementKind::For { name, lo, hi: None, body, .. } => {
                // `for value in values do`: the values are read through a
                // pointer, so the loop sees changes made to them.
                let t = self.an().decl.get(s.id).map(Type::plain).unwrap_or(Type::Unknown);
                let c = self.cty(&t);
                let (ptr, n) = self.slice_parts(lo);
                let base = self.temp(&format!("const {c} *"), &ptr);
                let count = self.temp("uint64_t", &n);
                let next = self.temp("uint64_t", "UINT64_C(0)");
                self.line("while (1) {");
                self.indent += 1;
                self.line(&format!("if (!({next} < {count})) break;"));
                self.line(&format!("{c} v_{name} = {base}[{next}];"));
                self.line(&format!("{next} = {next} + 1;"));
                self.indent -= 1;
                self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false, changes: false });
                self.block(body);
                self.line = s.pos.line;
                self.line("}");
            }
            StatementKind::For { name, lo, hi: Some(hi), body, .. } => {
                let t = self.an().decl.get(s.id).map(Type::plain).unwrap_or(Type::Int(IntK::I64));
                let c = self.cty(&t);
                let lo_v = self.expr(lo);
                let lo_v = self.snapshot(lo_v, lo, contains_call(hi));
                let hi_v = self.expr(hi);
                let next = self.temp(&c, &lo_v);
                let limit = self.temp(&c, &hi_v);
                self.line("while (1) {");
                self.indent += 1;
                let more = self.temp("bool", &format!("{next} < {limit}"));
                self.line(&format!("if (!{more}) break;"));
                self.line(&format!("{c} v_{name} = {next};"));
                let one = int_c(1, t.int().unwrap_or(IntK::I64));
                self.line(&format!("{next} = motl_add_{}({next}, {one});", t.suffix()));
                self.indent -= 1;
                self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false, changes: false });
                self.block(body);
                self.line = s.pos.line;
                self.line("}");
            }
            StatementKind::Match { value, arms, else_arm, .. } => {
                let vt = self.ty_of(value);
                let v = self.expr(value);
                let v = self.as_temp(&vt, v);
                self.line(&format!("(void){v};"));
                let opened = self.arms(&v, &vt, arms, else_arm.as_ref().map(|e| &e.1), s.pos.line);
                for _ in 0..opened {
                    self.indent = self.indent.saturating_sub(1);
                    self.line("}");
                }
            }
            StatementKind::Return { value, otherwise } => {
                let v = match (value, self.result.clone()) {
                    // fixed text: a string's or a constant's bytes (SPEC.md section 8.1)
                    (Some(v), Type::Slice(elem)) => {
                        let (ptr, n) = self.slice_parts(v);
                        let c = self.slice_cty(&elem, false);
                        Some(self.temp(&c, &format!("{{ {ptr}, {n} }}")))
                    }
                    (v, _) => v.as_ref().map(|v| self.handled_value(s, v, otherwise.as_ref())),
                };
                match (self.fails, v) {
                    (false, None) => self.line("return;"),
                    (false, Some(v)) => self.line(&format!("return {v};")),
                    (true, v) => {
                        if let Some(v) = v {
                            self.line(&format!("*t_0out = {v};"));
                        }
                        self.line("return 0;");
                    }
                }
            }
            StatementKind::Fail(value) => {
                let v = self.expr(value);
                let t = self.ty_of(value);
                let code = if self.data_choice(&t) {
                    // the data goes out through `t_0fail`, the tag in the code
                    let v = self.as_temp(&t, v);
                    self.line(&format!("*t_0fail = {v};"));
                    self.temp("uint32_t", &format!("motl_add_u32({v}.tag, UINT32_C(1))"))
                } else {
                    self.temp("uint32_t", &format!("motl_add_u32({v}, UINT32_C(1))"))
                };
                self.line(&format!("return {code};"));
            }
            StatementKind::Break => self.line("break;"),
            StatementKind::Continue => self.line("continue;"),
        }
    }

    /// Emits a `match` as a chain of `if`s; returns how many blocks are
    /// left open.
    /// A `together` block (SPEC.md section 8.7). Each call's arguments are
    /// evaluated into a struct of its own, in source order; then the
    /// runtime runs each call's task function on its own thread, and
    /// returns when every one has returned.
    fn together(&mut self, calls: &Block) {
        let p = self.p;
        let line = self.line;
        let mut entries = Vec::new();
        // a copied part (SPEC.md section 8.7) is copied for any call's edit
        let mut changed = Vec::new();
        for s in &calls.statements {
            if let StatementKind::Call { call, .. } = &s.kind {
                if let ExprKind::Call { args, .. } = &call.kind {
                    changed.extend(changed_roots(args));
                }
            }
        }
        for s in &calls.statements {
            self.line = s.pos.line;
            let StatementKind::Call { call, .. } = &s.kind else {
                self.bug();
                return;
            };
            let (ExprKind::Call { args, .. }, Some(CallTarget::User(f))) = (&call.kind, self.an().call.get(call.id))
            else {
                self.bug();
                return;
            };
            let Some(info) = self.entry(&p.funcs, *f) else { return };
            // each member as the callee's parameter has it, by the same name
            let mut fields = Vec::new();
            let mut values = Vec::new();
            for (k, (arg, (mode, name, pty))) in args.iter().zip(&info.params).enumerate() {
                let c = match (mode, pty) {
                    (Mode::Edit, Type::Slice(e)) => self.slice_cty(e, true),
                    // a list, and a view the function takes by pointer, go
                    // as to the function itself
                    (Mode::View, Type::List(_)) => format!("const {} *", self.cty(pty)),
                    (Mode::View, _) if self.by_pointer(pty) => format!("const {} *", self.cty(pty)),
                    (Mode::Edit, _) => format!("{} *", self.cty(pty)),
                    (Mode::View | Mode::Sink, _) => self.cty(pty),
                };
                let sep = if c.ends_with('*') { "" } else { " " };
                fields.push(format!("{c}{sep}v_{name};"));
                let later = args.iter().skip(k + 1).any(|a| contains_call(&a.expr));
                values.push(self.arg(arg, *mode, pty, later, &changed));
            }
            self.tasks += 1;
            let n = self.tasks;
            let job = format!("struct t_0job{n}");
            if fields.is_empty() {
                // C has no empty structs
                fields.push("uint8_t t_0none;".to_string());
                values.push("0".to_string());
            }
            let _ = writeln!(self.types, "{job} {{ {} }};", fields.join(" "));
            let held = self.temp(&job, &format!("{{ {} }}", values.join(", ")));
            let prefix = self.entry(&p.modules, info.module).map_or("", |md| md.c_prefix.as_str());
            let callee = format!("{prefix}{}", info.name);
            let mut cargs: Vec<String> = info.params.iter().map(|(_, name, _)| format!("t_0job->v_{name}")).collect();
            if info.cycle.is_some() {
                cargs.push("UINT32_C(0)".to_string());
            }
            self.task(n, &job, &format!("{callee}({});", cargs.join(", ")));
            entries.push(format!("{{ t_0task{n}, &{held} }}"));
        }
        self.line = line;
        let list = self.temp_name();
        self.line(&format!("motl_task {list}[{}] = {{ {} }};", entries.len(), entries.join(", ")));
        self.line(&format!("motl_together({list}, UINT64_C({}), UINT64_C({}));", entries.len(), self.stack));
    }

    /// Task function `n`: it takes its arguments' struct by a pointer,
    /// which it may only convert (SPEC.md section 15.2), and makes the call.
    fn task(&mut self, n: usize, job: &str, call: &str) {
        let out = std::mem::take(&mut self.out);
        let indent = std::mem::replace(&mut self.indent, 1);
        let _ = write!(self.out, "\nstatic void t_0task{n}(void *t_0p) {{\n");
        self.line(&format!("{job} *t_0job = t_0p;"));
        if call.ends_with("();") {
            self.line("(void)t_0job;");
        }
        self.line(call);
        self.out.push_str("}\n");
        let task = std::mem::replace(&mut self.out, out);
        self.task_out.push_str(&task);
        self.indent = indent;
    }

    fn arms(&mut self, v: &str, vt: &Type, arms: &[Arm], else_arm: Option<&Block>, line: u32) -> usize {
        let mut opened = 0;
        // a choice with data is matched on its tag
        let data = self.data_choice(vt);
        let (tag, tag_c) = if data { (format!("{v}.tag"), "uint32_t".to_string()) } else { (v.to_string(), self.cty(vt)) };
        for (k, arm) in arms.iter().enumerate() {
            let last = k + 1 == arms.len() && else_arm.is_none() && matches!(vt, Type::Enum(_));
            if last {
                self.line("{");
                self.arm_binding(arm, v);
                self.block(&arm.block);
                self.line = line;
                self.line("}");
                return opened;
            }
            let mut cond: Option<String> = None;
            for value in &arm.values {
                let lit = match vt {
                    Type::Int(kk) | Type::Number(_, kk) => int_c(crate::body::int_literal_value(value).unwrap_or(0), *kk),
                    Type::F32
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
                    | Type::Unknown => match &value.kind {
                        ExprKind::Path(p) => match self.an().path.get(p.id) {
                            Some(PathRoot::Variant(_, ord)) => format!("UINT32_C({ord})"),
                            Some(PathRoot::Local | PathRoot::Const(_)) | None => "0".to_string(),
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
                        | ExprKind::Struct { .. } => "0".to_string(),
                    },
                };
                let lit = self.temp(&tag_c, &lit);
                let one = self.temp("bool", &format!("{tag} == {lit}"));
                cond = Some(match cond {
                    None => one,
                    Some(prev) => self.temp("bool", &format!("{prev} || {one}")),
                });
            }
            let cond = cond.unwrap_or_else(|| "false".to_string());
            self.line(&format!("if ({cond}) {{"));
            self.arm_binding(arm, v);
            self.block(&arm.block);
            self.line = line;
            self.line("} else {");
            self.indent += 1;
            opened += 1;
        }
        if let Some(b) = else_arm {
            self.block_plain(b, line);
        }
        opened
    }

    /// `when choice.variant as NAME then`: NAME is a copy of the variant's
    /// data, declared inside the arm's braces.
    fn arm_binding(&mut self, arm: &Arm, v: &str) {
        let Some((name, _)) = &arm.binding else { return };
        let found = match arm.values.first().map(|value| &value.kind) {
            Some(ExprKind::Path(p)) => match self.an().path.get(p.id) {
                Some(PathRoot::Variant(e, ord)) => {
                    let p = self.p;
                    self.entry(&p.enums, *e).and_then(|info| {
                        let id = info.data.get(*ord as usize).copied().flatten()?;
                        Some((id, info.variants.get(*ord as usize)?.clone()))
                    })
                }
                Some(PathRoot::Local | PathRoot::Const(_)) | None => None,
            },
            Some(
                ExprKind::Int(_)
                | ExprKind::Float
                | ExprKind::Str(_)
                | ExprKind::Bool(_)
                | ExprKind::None
                | ExprKind::Some(_)
                | ExprKind::Convert { .. }
                | ExprKind::Array(_)
                | ExprKind::Call { .. }
                | ExprKind::Struct { .. },
            )
            | None => None,
        };
        let Some((id, variant)) = found else {
            self.bug();
            return;
        };
        let t = Type::Struct(id);
        let c = self.cty(&t);
        self.indent += 1;
        self.line(&format!("{c} v_{name} = {v}.d_{variant};"));
        self.indent -= 1;
        self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false, changes: false });
    }

    /// A block's statements at the current indentation, in braces.
    fn block_plain(&mut self, b: &Block, line: u32) {
        self.line("{");
        self.block(b);
        self.line = line;
        self.line("}");
    }

    fn if_statement(&mut self, line: u32, cond: &Expr, then: &Block, otherwise: &Option<Else>) {
        let c = self.expr(cond);
        self.line(&format!("if ({c}) {{"));
        self.block(then);
        self.line = line;
        match otherwise {
            None => self.line("}"),
            Some(Else::Block(b)) => {
                self.line("} else {");
                self.block(b);
                self.line = line;
                self.line("}");
            }
            Some(Else::If(nested)) => {
                self.line("} else {");
                self.indent += 1;
                self.statement(nested);
                self.indent -= 1;
                self.line = line;
                self.line("}");
            }
        }
    }

    // ----- functions -----

    fn prototype(&mut self, f: usize) -> String {
        let p = self.p;
        let Some(info) = self.entry(&p.funcs, f) else { return String::new() };
        let fails = info.fails.is_some();
        let ret = if fails { "uint32_t".to_string() } else { self.cty(&info.result) };
        let mut params: Vec<String> = Vec::new();
        for (mode, name, t) in &info.params {
            let c = match (mode, t) {
                (Mode::Edit, Type::Slice(e)) => self.slice_cty(e, true),
                (Mode::View, Type::List(_)) => format!("const {} *", self.cty(t)),
                (Mode::View, _) if self.by_pointer(t) => format!("const {} *", self.cty(t)),
                (Mode::Edit, _) => format!("{} *", self.cty(t)),
                (Mode::View | Mode::Sink, _) => self.cty(t),
            };
            let sep = if c.ends_with('*') { "" } else { " " };
            params.push(format!("{c}{sep}v_{name}"));
        }
        if info.cycle.is_some() {
            params.push("uint32_t t_0depth".to_string());
        }
        if fails && info.result != Type::Void {
            let c = self.cty(&info.result);
            params.push(format!("{c} *t_0out"));
        }
        if let Some(e) = info.fails.map(Type::Enum).filter(|t| self.data_choice(t)) {
            let c = self.cty(&e);
            params.push(format!("{c} *t_0fail"));
        }
        let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        let prefix = self.entry(&p.modules, info.module).map_or("", |md| md.c_prefix.as_str());
        format!("static {ret} {prefix}{}({params})", info.name)
    }

    fn function(&mut self, f: usize, proto: &str) {
        let p = self.p;
        let Some(info) = self.entry(&p.funcs, f) else { return };
        let Some(Item::Function(func)) = self.entry(&p.modules, info.module).and_then(|md| md.ast.items.get(info.item))
        else {
            self.bug();
            return;
        };
        self.m = info.module;
        self.temps = 0;
        self.fail_of.clear();
        self.locals.clear();
        for (mode, name, t) in &info.params {
            let ptr = (*mode == Mode::Edit && !matches!(t, Type::Slice(_)))
                || matches!(t, Type::List(_))
                || (*mode == Mode::View && self.by_pointer(t));
            let mutable_slice = *mode == Mode::Edit && matches!(t, Type::Slice(_));
            let changes = *mode != Mode::View;
            self.locals.insert(name.clone(), LocalE { ty: t.clone(), ptr, mutable_slice, changes });
        }
        self.fails = info.fails.is_some();
        self.fail_data = info.fails.map(Type::Enum).is_some_and(|t| self.data_choice(&t));
        self.result = info.result.clone();
        self.out.push('\n');
        self.out.push_str(proto);
        self.out.push_str(" {\n");
        self.line = func.body.open.line;
        if self.fails && self.result != Type::Void {
            self.indent += 1;
            self.line("(void)t_0out;");
            self.indent -= 1;
        }
        if self.fail_data {
            self.indent += 1;
            self.line("(void)t_0fail;");
            self.indent -= 1;
        }
        self.cycle = info.cycle;
        if let (Some(_), Some(limit)) = (info.cycle, info.recurses) {
            // The runtime traps rather than give 0. Clang can't see that, so
            // it never finds that every path calls the function again.
            self.indent += 1;
            self.line(&format!("uint32_t t_0deep = motl_depth_enter(t_0depth, UINT32_C({limit}));"));
            self.line("if (t_0deep == 0) {");
            self.indent += 1;
            if self.fails {
                self.line("return 0;");
            } else if self.result == Type::Void {
                self.line("return;");
            } else {
                let result = self.result.clone();
                let c = self.cty(&result);
                let zero = self.zero(&result);
                self.line(&format!("{c} t_0none = {zero};"));
                self.line("return t_0none;");
            }
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
        }
        self.body(&func.body);
        self.out.push_str("}\n");
    }

    fn body(&mut self, body: &Block) {
        self.block(body);
        let c_non_void = self.fails || self.result != Type::Void;
        let last = body.statements.last().map(|s| &s.kind);
        let returns = matches!(last, Some(StatementKind::Return { .. } | StatementKind::Fail(_)));
        if c_non_void && !returns {
            self.line = body.close.line;
            self.indent += 1;
            if self.fails && self.result == Type::Void && !block_ends(body) {
                self.line("return 0;");
            } else {
                self.line("motl_trap_internal();");
            }
            self.indent -= 1;
        }
    }

    fn test(&mut self, index: usize) {
        let p = self.p;
        let Some(info) = self.entry(&p.tests, index) else { return };
        let Some(Item::Test(t)) = self.entry(&p.modules, info.module).and_then(|md| md.ast.items.get(info.item)) else {
            self.bug();
            return;
        };
        self.m = info.module;
        self.temps = 0;
        self.fail_of.clear();
        self.locals.clear();
        self.fails = false;
        self.fail_data = false;
        self.result = Type::Void;
        self.cycle = None;
        let _ = write!(self.out, "\nstatic void t_{index}(void) {{\n");
        self.line = t.body.open.line;
        self.body(&t.body);
        self.out.push_str("}\n");
    }

    fn const_init(&mut self, e: &Expr, t: &Type) -> String {
        if is_literal(e) {
            return self.literal(e, t);
        }
        match &e.kind {
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Path(p) => match self.an().path.get(p.id) {
                Some(PathRoot::Variant(e, ord)) if self.data_choice(t) => self.variant_init(*e, *ord, None),
                Some(PathRoot::Variant(_, ord)) => format!("UINT32_C({ord})"),
                Some(PathRoot::Local | PathRoot::Const(_)) | None => "0".to_string(),
            },
            // `bytes_of` a string: the checker allows no other call here.
            ExprKind::Call { args, .. } => match args.first().map(|a| &a.expr.kind) {
                Some(ExprKind::Str(text)) => {
                    let bytes: Vec<String> = text.bytes().map(|b| b.to_string()).collect();
                    format!("{{{{ {} }}}}", bytes.join(", "))
                }
                Some(
                    ExprKind::Int(_)
                    | ExprKind::Float
                    | ExprKind::Bool(_)
                    | ExprKind::None
                    | ExprKind::Some(_)
                    | ExprKind::Convert { .. }
                    | ExprKind::Array(_)
                    | ExprKind::Path(_)
                    | ExprKind::Call { .. }
                    | ExprKind::Struct { .. },
                )
                | None => "{0}".to_string(),
            },
            ExprKind::Array(elems) => {
                let et = t.array_elem().cloned().unwrap_or(Type::Unknown);
                let vals: Vec<String> = elems.iter().map(|el| self.const_init(el, &et)).collect();
                format!("{{{{ {} }}}}", vals.join(", "))
            }
            ExprKind::Struct { name, fields, .. } if matches!(t, Type::Enum(_)) => {
                let Some(PathRoot::Variant(e, ord)) = self.an().path.get(name.id).cloned() else { return "{0}".to_string() };
                let p = self.p;
                let id = p.enums.get(e).and_then(|info| info.data.get(ord as usize).copied().flatten());
                let Some(s) = id.and_then(|id| p.structs.get(id)) else { return "{0}".to_string() };
                let vals: Vec<String> =
                    fields.iter().zip(&s.fields).map(|((_, _, v), (_, ft))| self.const_init(v, ft)).collect();
                self.variant_init(e, ord, Some(format!("{{ {} }}", vals.join(", "))))
            }
            ExprKind::Struct { fields, .. } => {
                let Type::Struct(id) = t else { return "{0}".to_string() };
                let p = self.p;
                let Some(s) = self.entry(&p.structs, *id) else { return "{0}".to_string() };
                let vals: Vec<String> =
                    fields.iter().zip(&s.fields).map(|((_, _, v), (_, ft))| self.const_init(v, ft)).collect();
                format!("{{ {} }}", vals.join(", "))
            }
            ExprKind::Int(_)
            | ExprKind::Float
            | ExprKind::Str(_)
            | ExprKind::None
            | ExprKind::Some(_)
            | ExprKind::Convert { .. } => {
                "0".to_string()
            }
        }
    }
}

fn block_ends(b: &Block) -> bool {
    b.statements.last().is_some_and(statement_ends)
}

fn statement_ends(s: &Statement) -> bool {
    match &s.kind {
        StatementKind::Return { .. } | StatementKind::Fail(_) | StatementKind::Break | StatementKind::Continue => true,
        StatementKind::Call { call, otherwise: None } => crate::builtins::is_leaving_call(call),
        StatementKind::If { then, otherwise: Some(o), .. } => {
            block_ends(then)
                && match o {
                    Else::Block(b) => block_ends(b),
                    Else::If(s) => statement_ends(s),
                }
        }
        StatementKind::Match { arms, else_arm, .. } => {
            arms.iter().all(|a| block_ends(&a.block)) && else_arm.as_ref().is_none_or(|(_, b)| block_ends(b))
        }
        StatementKind::Declare { .. }
        | StatementKind::Assign { .. }
        | StatementKind::Discard { .. }
        | StatementKind::Call { .. }
        | StatementKind::If { .. }
        | StatementKind::While { .. }
        | StatementKind::For { .. }
        | StatementKind::Together(_) => false,
    }
}

fn c_string_path(path: &str) -> String {
    let mut s = String::from("\"");
    for c in path.chars() {
        if c == '"' || c == '\\' {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('"');
    s
}

/// The roots of the `edit` and `sink` arguments of a call.
fn changed_roots(args: &[Arg]) -> Vec<&str> {
    args.iter()
        .filter(|a| a.mode != Mode::View)
        .filter_map(|a| if let ExprKind::Path(p) = &a.expr.kind { Some(p.root.as_str()) } else { None })
        .collect()
}

fn contains_call(e: &Expr) -> bool {
    struct Found(bool);
    impl crate::walk::read::Visit for Found {
        fn expr(&mut self, e: &Expr) {
            self.0 |= matches!(e.kind, ExprKind::Call { .. }) && !is_literal(e);
        }
    }
    let mut found = Found(false);
    crate::walk::read::expr(&mut found, e);
    found.0
}

/// `fill(0)`, `fill(false)`, `fill(0.0)` or `fill(fill(...))` of those.
fn is_zero(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(0) | ExprKind::Bool(false) => true,
        ExprKind::Float => e.text.bytes().all(|b| b == b'0' || b == b'.'),
        ExprKind::Call { callee, args, .. } if callee.root == "fill" => match args.as_slice() {
            [arg] => is_zero(&arg.expr),
            _ => false,
        },
        ExprKind::Int(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::None
        | ExprKind::Some(_)
        | ExprKind::Convert { .. }
        | ExprKind::Array(_)
        | ExprKind::Path(_)
        | ExprKind::Call { .. }
        | ExprKind::Struct { .. } => false,
    }
}

/// Functions called from the given roots, through user calls.
fn reachable(p: &Program, roots: &[(usize, usize)]) -> Result<Vec<bool>> {
    let mut seen = vec![false; p.funcs.len()];
    let mut stack: Vec<(usize, usize)> = roots.to_vec();
    let mut visited_items: HashSet<(usize, usize)> = HashSet::new();
    while let Some((m, item)) = stack.pop() {
        if !visited_items.insert((m, item)) {
            continue;
        }
        if let Some(&f) = p.func_of.get(&(m, item)) {
            *seen.at_mut(f)? = true;
        }
        let body = match p.module(m)?.ast.items.at(item)? {
            Item::Function(f) => &f.body,
            Item::Test(t) => &t.body,
            Item::Struct(_) | Item::Enum(_) | Item::Const(_) | Item::Number(_) => continue,
        };
        let mut callees = Vec::new();
        calls_in_block(p, body, &mut callees);
        for f in callees {
            let info = p.funcs.at(f)?;
            stack.push((info.module, info.item));
        }
    }
    Ok(seen)
}

/// The user functions a block calls.
fn calls_in_block(p: &Program, b: &Block, out: &mut Vec<usize>) {
    struct Calls<'a> {
        p: &'a Program,
        out: &'a mut Vec<usize>,
    }
    impl crate::walk::read::Visit for Calls<'_> {
        fn expr(&mut self, e: &Expr) {
            if let Some(CallTarget::User(f)) = self.p.annot.call.get(e.id) {
                self.out.push(*f);
            }
        }
    }
    crate::walk::read::block(&mut Calls { p, out }, b);
}

/// The C program. `testing` emits the tests and the test harness instead of
/// running `main`. `stack_budget` is the package's (SPEC.md section 15.1).
pub fn emit(p: &Program, testing: bool, stack_budget: u64) -> Result<String> {
    let mut em = Em {
        p,
        types: String::new(),
        type_names: HashMap::new(),
        out: String::new(),
        temps: 0,
        m: 0,
        line: 1,
        indent: 0,
        locals: HashMap::new(),
        used_consts: HashSet::new(),
        fails: false,
        fail_data: false,
        fail_of: HashMap::new(),
        result: Type::Void,
        bug: None,
        tasks: 0,
        task_out: String::new(),
        stack: stack_budget.saturating_add(STACK_RESERVE),
        audio: false,
        cycle: None,
    };
    let roots: Vec<(usize, usize)> = if testing {
        p.tests.iter().map(|t| (t.module, t.item)).collect()
    } else {
        let main = p.modules.iter().find(|m| m.path == "main");
        match main.and_then(|m| m.items.get("main")) {
            Some(ItemRef::Func(f)) => {
                let info = p.funcs.at(*f)?;
                vec![(info.module, info.item)]
            }
            Some(ItemRef::Struct(_) | ItemRef::Enum(_) | ItemRef::Const(_) | ItemRef::Number(_)) | None => Vec::new(),
        }
    };
    let live = reachable(p, &roots)?;
    let mut protos = Vec::new();
    for (f, &is_live) in live.iter().enumerate() {
        if is_live {
            protos.push((f, em.prototype(f)));
        }
    }
    for (f, proto) in &protos {
        em.function(*f, proto);
    }
    if testing {
        for i in 0..p.tests.len() {
            em.test(i);
        }
    }
    // Constants, after the functions so we know which are used. A constant
    // never refers to another, so their order is free.
    let mut consts = String::new();
    let mut used: Vec<usize> = em.used_consts.iter().copied().collect();
    used.sort_unstable();
    for c in used {
        let info = p.consts.at(c)?;
        let module = p.module(info.module)?;
        let Item::Const(decl) = module.ast.items.at(info.item)? else { continue };
        let ty = info.ty.clone();
        let cty = em.cty(&ty);
        let init = em.const_init(&decl.value, &ty);
        let _ = writeln!(consts, "static const {cty} {}{} = {init};", module.c_prefix, info.name);
    }
    if let Some(bug) = em.bug {
        return Err(bug);
    }

    let mut out = String::new();
    out.push_str("/* Generated by motlc (Rust). */\n#include \"motl_rt.h\"\n");
    if em.audio {
        out.push_str("#include \"motl_audio.h\"\n");
    }
    out.push('\n');
    out.push_str(&em.types);
    if !em.types.is_empty() {
        out.push('\n');
    }
    out.push_str(&consts);
    if !consts.is_empty() {
        out.push('\n');
    }
    for (_, proto) in &protos {
        let _ = writeln!(out, "{proto};");
    }
    if testing {
        for i in 0..p.tests.len() {
            let _ = writeln!(out, "static void t_{i}(void);");
        }
    }
    for n in 1..=em.tasks {
        let _ = writeln!(out, "static void t_0task{n}(void *t_0p);");
    }
    out.push_str(&em.out);
    out.push_str(&em.task_out);
    out.push('\n');
    if testing {
        let mut names = Vec::new();
        for t in &p.tests {
            let module = p.module(t.module)?;
            let Item::Test(decl) = module.ast.items.at(t.item)? else { return Err(CompileError::bug(Pos::START)) };
            names.push(c_string(&format!("{}: {}", module.path, decl.desc)));
        }
        let count = names.len();
        let shown = if names.is_empty() { vec!["\"\"".to_string()] } else { names };
        let _ = writeln!(
            out,
            "static const char *const t_0names[{}] = {{ {} }};\n",
            shown.len(),
            shown.join(", ")
        );
        // the test runs on a thread of its own, as main does
        out.push_str("struct t_0job0 { int64_t t_0which; };\n\nstatic void t_0task0(void *t_0p) {\n");
        out.push_str("    struct t_0job0 *t_0job = t_0p;\n    switch (t_0job->t_0which) {\n");
        for i in 0..count {
            let _ = writeln!(out, "    case {i}:\n        t_{i}();\n        break;");
        }
        out.push_str("    default:\n        motl_trap_internal();\n    }\n}\n\n");
        out.push_str("int main(int argc, char **argv) {\n    motl_start();\n");
        let _ = writeln!(out, "    motl_test_start(argc, argv, UINT32_C({count}), t_0names);");
        out.push_str("    int64_t t_0which = motl_test_next();\n    struct t_0job0 t_0job = { t_0which };\n");
        out.push_str(&main_thread(em.stack));
        out.push_str("    motl_test_pass();\n}\n");
    } else {
        // `main` runs on a thread whose stack is the budget plus the
        // reserve, as a `together` call does (SPEC.md section 14.2)
        out.push_str("struct t_0job0 { uint8_t t_0none; };\n\nstatic void t_0task0(void *t_0p) {\n");
        out.push_str("    struct t_0job0 *t_0job = t_0p;\n    (void)t_0job;\n    m_main();\n}\n\n");
        out.push_str("int main(int argc, char **argv) {\n    motl_start();\n    motl_arguments(argc, argv);\n");
        out.push_str("    struct t_0job0 t_0job = { 0 };\n");
        out.push_str(&main_thread(em.stack));
        out.push_str("    return motl_finish();\n}\n");
    }
    Ok(out)
}

/// The lines of C `main` that run `t_0task0` on a thread whose stack is
/// `stack` bytes, the budget plus the reserve, and wait for it.
fn main_thread(stack: u64) -> String {
    format!(
        "    motl_task t_0main[1] = {{ {{ t_0task0, &t_0job }} }};\n    motl_together(t_0main, UINT64_C(1), UINT64_C({stack}));\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_strings_escape_everything_unprintable() {
        assert_eq!(c_string("hi"), "\"hi\"");
        assert_eq!(c_string("a\"b\\c?"), "\"a\\042b\\134c\\077\"");
        assert_eq!(c_string("\n"), "\"\\012\"");
        assert_eq!(c_string("é"), "\"\\303\\251\"");
    }

    #[test]
    fn integer_literals_stay_in_range_in_c() {
        assert_eq!(int_c(5, IntK::I64), "INT64_C(5)");
        assert_eq!(int_c(-5, IntK::I64), "(-INT64_C(5))");
        assert_eq!(int_c(i128::from(i64::MIN), IntK::I64), "(-INT64_C(9223372036854775807) - INT64_C(1))");
        assert_eq!(int_c(i128::from(i32::MIN), IntK::I32), "(-INT32_C(2147483647) - INT32_C(1))");
        assert_eq!(int_c(-32768, IntK::I16), "(-32767 - 1)");
        assert_eq!(int_c(7, IntK::U64), "UINT64_C(7)");
        assert_eq!(int_c(7, IntK::U8), "7");
    }

    fn program(src: &str) -> Program {
        crate::words::reset();
        crate::words::single_file();
        let module = crate::package::module(src.as_bytes(), "main".to_string(), None, "t.motl".to_string(), Ids::default())
            .expect("parses");
        check(vec![module], true, true, false).expect("checks")
    }

    fn emitter(p: &Program) -> Em<'_> {
        Em {
            p,
            types: String::new(),
            type_names: HashMap::new(),
            out: String::new(),
            temps: 0,
            m: 0,
            line: 1,
            indent: 0,
            locals: HashMap::new(),
            used_consts: HashSet::new(),
            fails: false,
            fail_data: false,
            fail_of: HashMap::new(),
            result: Type::Void,
            bug: None,
            tasks: 0,
            task_out: String::new(),
            stack: 1_048_576 + STACK_RESERVE,
            audio: false,
            cycle: None,
        }
    }

    /// Each struct holds the one before it, `depth` deep, defined on a test
    /// thread's small stack.
    fn struct_chain(depth: usize) {
        let last = depth - 1;
        let mut src = String::from("struct level_0\n value: array 2 of i64\nend struct\n");
        for i in 1..depth {
            src.push_str(&format!("\nstruct level_{i}\n inner: level_{}\n extra: optional i64\nend struct\n", i - 1));
        }
        src.push_str("\nfunction main\nend function\n");
        let p = program(&src);
        let mut em = emitter(&p);
        // the built-in structs come first in the struct table
        let last_id = last + crate::types::BUILTIN_STRUCTS.len();
        let name = em.cty(&Type::Struct(last_id));
        assert_eq!(name, format!("struct m_level_{last}"));
        assert!(em.bug.is_none());
        let first = |needle: &str| em.types.find(needle).expect(needle);
        assert!(first("struct t_0a1 { int64_t e[2]; };") < first("struct m_level_0 {"));
        // level_1's fields, in order, then level_1: its inner level_0, then
        // its optional, which every later level shares.
        assert!(first("struct m_level_0 {") < first("struct t_0o"));
        assert!(first("struct t_0o") < first("struct m_level_1 {"));
        assert!(first("struct m_level_1 {") < first("struct m_level_2 {"));
        assert_eq!(em.types.matches("bool has; int64_t value;").count(), 1);
        // Asking again defines nothing new.
        let before = em.types.len();
        assert_eq!(em.cty(&Type::Struct(last_id)), format!("struct m_level_{last}"));
        assert_eq!(em.types.len(), before);
    }

    #[test]
    fn struct_types_are_defined_innermost_first() {
        struct_chain(100);
    }

    #[test]
    #[ignore = "long tier, about 2 seconds: make test-long"]
    fn struct_types_are_defined_without_recursion() {
        struct_chain(5000);
    }

    #[test]
    fn slices_and_scalars() {
        let p = program("function main\nend function\n");
        let mut em = emitter(&p);
        let elem = Type::Int(IntK::U8);
        assert_eq!(em.cty(&elem), "uint8_t");
        assert_eq!(em.slice_cty(&elem, false), "struct t_0s1");
        assert_eq!(em.slice_cty(&elem, true), "struct t_0m2");
        assert_eq!(em.cty(&Type::Slice(Rc::new(elem))), "struct t_0s1");
        assert_eq!(em.types, "struct t_0s1 { const uint8_t *p; uint64_t n; };\nstruct t_0m2 { uint8_t *p; uint64_t n; };\n");
    }

    #[test]
    fn line_paths_escape_quotes_and_backslashes() {
        assert_eq!(c_string_path("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }
}
