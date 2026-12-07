//! C99 emission (SPEC.md section 14). Runs only on a checked program.
//!
//! Every call is evaluated into its own temporary, in left-to-right order,
//! so each C statement holds at most one call. Operands of C operators are
//! always temporaries. Inside function bodies every C line has its own
//! `#line` directive. The compiler's own names start with `t_0` and a
//! letter, so they never meet a test's `t_N`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::ast::*;
use crate::body::is_literal;
use crate::check::*;
use crate::types::{IntK, Type};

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
        _ => return v.to_string(),
    };
    if v == min {
        format!("(-{macro_name}({}) - {macro_name}(1))", -(v + 1))
    } else if v < 0 {
        format!("(-{macro_name}({}))", -v)
    } else {
        format!("{macro_name}({v})")
    }
}

#[derive(Clone)]
struct LocalE {
    ty: Type,
    /// Held by pointer: an inout parameter that is not a slice.
    ptr: bool,
    /// A slice whose C struct has a non-const pointer (an inout slice
    /// parameter).
    mutable_slice: bool,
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
    result: Type,
}

impl<'a> Em<'a> {
    fn an(&self) -> &'a Annot {
        &self.p.annot
    }

    fn ty_of(&self, e: &Expr) -> Type {
        self.p.annot.ty.get(&addr(e)).cloned().unwrap_or(Type::Unknown)
    }

    fn line(&mut self, text: &str) {
        let path = c_string_path(&self.p.modules[self.m].line_path);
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

    fn cty(&mut self, t: &Type) -> String {
        match t {
            Type::Int(k) => k.c_name().to_string(),
            Type::F32 => "float".to_string(),
            Type::F64 => "double".to_string(),
            Type::Bool => "bool".to_string(),
            Type::Enum(_) => "uint32_t".to_string(),
            Type::Handle(h) => h.c_name().to_string(),
            Type::Array(n, e) => {
                let key = (0u8, t.clone());
                if let Some(name) = self.type_names.get(&key) {
                    return name.clone();
                }
                let elem = self.cty(e);
                let name = format!("struct t_0a{}", self.type_names.len() + 1);
                let _ = writeln!(self.types, "{name} {{ {elem} e[{n}]; }};");
                self.type_names.insert(key, name.clone());
                name
            }
            Type::Optional(e) => {
                let key = (1u8, t.clone());
                if let Some(name) = self.type_names.get(&key) {
                    return name.clone();
                }
                let elem = self.cty(e);
                let name = format!("struct t_0o{}", self.type_names.len() + 1);
                let _ = writeln!(self.types, "{name} {{ bool has; {elem} value; }};");
                self.type_names.insert(key, name.clone());
                name
            }
            Type::Slice(e) => self.slice_cty(e, false),
            Type::Struct(id) => {
                let key = (3u8, t.clone());
                if let Some(name) = self.type_names.get(&key) {
                    return name.clone();
                }
                let s = &self.p.structs[*id];
                let name = format!("struct {}{}", self.p.modules[s.module].c_prefix, s.name);
                let fields: Vec<String> = s
                    .fields
                    .clone()
                    .iter()
                    .map(|(f, ft)| {
                        let c = self.cty(ft);
                        format!("{c} v_{f};")
                    })
                    .collect();
                let _ = writeln!(self.types, "{name} {{ {} }};", fields.join(" "));
                self.type_names.insert(key, name.clone());
                name
            }
            _ => "void".to_string(),
        }
    }

    fn slice_cty(&mut self, e: &Type, mutable: bool) -> String {
        let key = (if mutable { 4u8 } else { 2u8 }, (*e).clone());
        if let Some(name) = self.type_names.get(&key) {
            return name.clone();
        }
        let elem = self.cty(e);
        let (letter, konst) = if mutable { ("m", "") } else { ("s", "const ") };
        let name = format!("struct t_0{letter}{}", self.type_names.len() + 1);
        let _ = writeln!(self.types, "{name} {{ {konst}{elem} *p; uint64_t n; }};");
        self.type_names.insert(key, name.clone());
        name
    }

    fn zero(&self, t: &Type) -> &'static str {
        match t {
            Type::Int(_) | Type::Enum(_) => "0",
            Type::F32 | Type::F64 => "0.0",
            Type::Bool => "false",
            _ => "{0}",
        }
    }

    // ----- expressions -----

    fn literal(&self, e: &Expr, t: &Type) -> String {
        let text = match &e.kind {
            ExprKind::Call { args, .. } => format!("-{}", args[0].expr.text),
            _ => e.text.clone(),
        };
        match t {
            Type::Int(k) => {
                let v = crate::body::int_literal_value(e).unwrap_or(0);
                int_c(v, *k)
            }
            Type::F32 => format!("{text}f"),
            _ => text,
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
            ExprKind::Struct { fields, .. } => {
                let exprs: Vec<&Expr> = fields.iter().map(|f| &f.2).collect();
                let vals = self.values_ref(&exprs);
                let c = self.cty(&t);
                self.temp(&c, &format!("{{ {} }}", vals.join(", ")))
            }
            ExprKind::Path(path) => self.path(path),
            ExprKind::Call { .. } => self.call(e).0,
            ExprKind::Str(_) | ExprKind::Int(_) | ExprKind::Float => e.text.clone(),
        }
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
            out.push(self.snapshot(v, e, exprs[k + 1..].iter().any(|x| contains_call(x))));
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
        let cto = self.cty(to);
        match (from, to) {
            (Type::Enum(_), Type::Int(IntK::U32)) => self.temp(&cto, v),
            (Type::Enum(_), _) => self.temp(&cto, &format!("motl_as_u32_{}({v})", to.suffix())),
            (_, Type::Enum(e)) => {
                let raw = if *from == Type::Int(IntK::U32) {
                    self.temp("uint32_t", v)
                } else {
                    self.temp("uint32_t", &format!("motl_as_{}_u32({v})", from.suffix()))
                };
                let count = self.p.enums[*e].variants.len();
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
        match self.an().path.get(&addr(path)) {
            Some(PathRoot::Local) | None => {
                let l = self.locals.get(&path.root).cloned().expect("a declared local");
                let text = if l.ptr { format!("(*v_{})", path.root) } else { format!("v_{}", path.root) };
                (text, l.ty)
            }
            Some(PathRoot::Const(c)) => {
                self.used_consts.insert(*c);
                let info = &self.p.consts[*c];
                (format!("{}{}", self.p.modules[info.module].c_prefix, info.name), info.ty.clone())
            }
            Some(PathRoot::Variant(e, ord)) => (format!("UINT32_C({ord})"), Type::Enum(*e)),
        }
    }

    /// The number of path parts the root resolution consumed.
    fn root_parts(&self, path: &Path) -> usize {
        match self.an().path.get(&addr(path)) {
            Some(PathRoot::Variant(..)) => path.parts.len(),
            Some(PathRoot::Const(_)) if self.p.modules[self.m].use_names.contains_key(&path.root) => 1,
            _ => 0,
        }
    }

    /// An lvalue (or value) for a path's first `upto` parts, with its type.
    fn place(&mut self, path: &Path, upto: usize) -> (String, Type) {
        let (mut text, mut t) = self.root_text(path);
        let start = self.root_parts(path);
        for part in path.parts.iter().take(upto).skip(start) {
            match part {
                PathPart::Field { name, .. } => {
                    let ft = match &t {
                        Type::Struct(id) => {
                            self.p.structs[*id].fields.iter().find(|f| &f.0 == name).map(|f| f.1.clone())
                        }
                        _ => None,
                    };
                    text = format!("{text}.v_{name}");
                    t = ft.unwrap_or(Type::Unknown);
                }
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

    /// The length, element type and pointer field of an array or slice.
    fn extent(&self, text: &str, t: &Type) -> (String, Type, &'static str) {
        match t {
            Type::Array(n, e) => (format!("UINT64_C({n})"), (**e).clone(), "e"),
            Type::Slice(e) => (format!("{text}.n"), (**e).clone(), "p"),
            _ => ("0".to_string(), Type::Unknown, "e"),
        }
    }

    fn path(&mut self, path: &Path) -> String {
        self.place(path, path.parts.len()).0
    }

    /// The pointer and length of a slice argument.
    fn slice_parts(&mut self, e: &Expr) -> (String, String) {
        if let ExprKind::Path(path) = &e.kind {
            if let Some(PathPart::Slice { lo, hi, .. }) = path.parts.last() {
                let (base, t) = self.place(path, path.parts.len() - 1);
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
            _ => (format!("{v}.p"), format!("{v}.n")),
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
        let elem = match self.ty_of(e) {
            Type::Slice(el) => (*el).clone(),
            _ => Type::Unknown,
        };
        let whole = matches!(&e.kind, ExprKind::Path(p) if !matches!(p.parts.last(), Some(PathPart::Slice { .. })));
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

    fn location(&self, pos: crate::error::Pos) -> String {
        let place = match &self.p.modules[self.m].file {
            Some(f) => format!("{f}:{}:{}", pos.line, pos.col),
            None => format!("{}:{}", pos.line, pos.col),
        };
        c_string(&place)
    }

    /// Emits a call. Returns its operand (empty for void) and, for a
    /// failing call, the temporary holding its error code.
    fn call(&mut self, e: &Expr) -> (String, Option<String>) {
        let ExprKind::Call { callee, args, .. } = &e.kind else { unreachable!("a call") };
        let t = self.ty_of(e);
        match self.an().call.get(&addr(e)).cloned() {
            Some(CallTarget::User(f)) => self.user_call(f, args),
            Some(CallTarget::NegLiteral) => (self.literal(e, &t), None),
            _ => self.builtin_call(e, &callee.root, args, &t),
        }
    }

    fn user_call(&mut self, f: usize, args: &[Arg]) -> (String, Option<String>) {
        let info = &self.p.funcs[f];
        let params = info.params.clone();
        let result = info.result.clone();
        let fails = info.fails.is_some();
        let name = format!("{}{}", self.p.modules[info.module].c_prefix, info.name);
        let mut cargs = Vec::new();
        for (k, (arg, (mode, _, pty))) in args.iter().zip(&params).enumerate() {
            let later = args[k + 1..].iter().any(|a| contains_call(&a.expr));
            cargs.push(self.arg(arg, *mode, pty, later));
        }
        self.finish_call(&name, cargs, &result, fails)
    }

    fn arg(&mut self, arg: &Arg, mode: Mode, pty: &Type, later_call: bool) -> String {
        match (mode, pty) {
            (Mode::Let, Type::Slice(_)) => self.slice_arg(&arg.expr, false),
            (Mode::Inout, Type::Slice(_)) => self.slice_arg(&arg.expr, true),
            (Mode::Inout, _) => format!("&{}", self.expr(&arg.expr)),
            _ => {
                let v = self.expr(&arg.expr);
                self.snapshot(v, &arg.expr, later_call)
            }
        }
    }

    fn finish_call(&mut self, name: &str, mut cargs: Vec<String>, result: &Type, fails: bool) -> (String, Option<String>) {
        if fails {
            let mut out = String::new();
            if *result != Type::Void {
                let c = self.cty(result);
                let zero = self.zero(result);
                out = self.temp(&c, zero);
                cargs.push(format!("&{out}"));
            }
            let code = self.temp("uint32_t", &format!("{name}({})", cargs.join(", ")));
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

    fn builtin_call(&mut self, e: &Expr, name: &str, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let operand = self.an().operand.get(&addr(e)).cloned().unwrap_or(Type::Unknown);
        let op = |sym: &str| sym.to_string();
        match name {
            "add" | "subtract" | "multiply" | "negate" | "divide" | "divide_truncate" | "divide_floor" | "remainder" | "modulo" | "wrap_add"
            | "wrap_subtract" | "wrap_multiply" | "bit_and" | "bit_or" | "bit_exclusive_or" | "bit_not" | "shift_left" | "shift_right" | "fused_multiply_add" => {
                let vals = self.arg_values(args);
                let c = self.cty(t);
                if operand.is_int() {
                    let call = format!("motl_{}_{}({})", crate::builtins::runtime_name(name), operand.suffix(), vals.join(", "));
                    return (self.temp(&c, &call), None);
                }
                if name == "fused_multiply_add" {
                    let call = format!("motl_fma_{}({})", operand.suffix(), vals.join(", "));
                    return (self.temp(&c, &call), None);
                }
                let vals: Vec<String> = vals.into_iter().map(|v| self.as_temp(&operand, v)).collect();
                let text = match name {
                    "negate" => format!("-{}", vals[0]),
                    _ => {
                        let sym = match name {
                            "add" => op("+"),
                            "subtract" => op("-"),
                            "multiply" => op("*"),
                            _ => op("/"),
                        };
                        format!("{} {sym} {}", vals[0], vals[1])
                    }
                };
                (self.temp(&c, &text), None)
            }
            "equal" | "not_equal" | "less" | "less_or_equal" | "greater" | "greater_or_equal" | "and" | "or" => {
                let vals = self.arg_values(args);
                let ot = if matches!(name, "and" | "or") { Type::Bool } else { operand };
                let vals: Vec<String> = vals.into_iter().map(|v| self.as_temp(&ot, v)).collect();
                let sym = match name {
                    "equal" => "==",
                    "not_equal" => "!=",
                    "less" => "<",
                    "less_or_equal" => "<=",
                    "greater" => ">",
                    "greater_or_equal" => ">=",
                    "and" => "&&",
                    _ => "||",
                };
                (self.temp("bool", &format!("{} {sym} {}", vals[0], vals[1])), None)
            }
            "not" => {
                let v = self.expr(&args[0].expr);
                let v = self.as_temp(&Type::Bool, v);
                (self.temp("bool", &format!("!{v}")), None)
            }
            "expect_equal" => {
                let vals = self.arg_values(args);
                let suffix = match operand {
                    Type::Bool => "bool",
                    Type::Int(k) if k.signed() => "i64",
                    _ => "u64",
                };
                let at = self.location(e.pos);
                self.line(&format!("motl_expect_eq_{suffix}({}, {}, {at});", vals[0], vals[1]));
                (String::new(), None)
            }
            "expect" => {
                let v = self.expr(&args[0].expr);
                let at = self.location(e.pos);
                self.line(&format!("motl_expect({v}, {at});"));
                (String::new(), None)
            }
            "print" => {
                let ExprKind::Str(text) = &args[0].expr.kind else { unreachable!("checked: a string") };
                self.line(&format!("motl_print({}, {});", c_string(text), text.len()));
                (String::new(), None)
            }
            "print_i64" | "print_u64" | "print_bool" | "exit" | "sleep_milliseconds" => {
                let v = self.expr(&args[0].expr);
                self.line(&format!("motl_{}({v});", crate::builtins::runtime_name(name)));
                (String::new(), None)
            }
            "connection_abort" => {
                // The one runtime function that takes a handle and can't fail.
                let v = self.expr(&args[0].expr);
                self.line(&format!("motl_conn_abort({v});"));
                (String::new(), None)
            }
            "clock_monotonic_nanoseconds" => (self.temp("uint64_t", "motl_clock_mono_ns()"), None),
            "print_bytes" => {
                let (ptr, n) = self.slice_parts(&args[0].expr);
                self.line(&format!("motl_print_bytes({ptr}, {n});"));
                (String::new(), None)
            }
            "bytes_of" => {
                let ExprKind::Str(text) = &args[0].expr.kind else { unreachable!("checked: a string") };
                let bytes: Vec<String> = text.bytes().map(|b| b.to_string()).collect();
                let c = self.cty(t);
                (self.temp(&c, &format!("{{{{ {} }}}}", bytes.join(", "))), None)
            }
            "length" => {
                let a = &args[0].expr;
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
                    _ => (self.temp("uint64_t", &format!("{v}.n")), None),
                }
            }
            "is_some" => {
                let v = self.expr(&args[0].expr);
                let ot = self.ty_of(&args[0].expr);
                let v = self.as_temp(&ot, v);
                (self.temp("bool", &format!("{v}.has")), None)
            }
            "fill" => (self.fill(&args[0].expr, t), None),
            "swap_elements" => {
                self.swap(args);
                (String::new(), None)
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
        let target = &args[0].expr;
        let tt = self.ty_of(target);
        let (base, field, len, elem) = match &target.kind {
            ExprKind::Path(p) if matches!(p.parts.last(), Some(PathPart::Slice { .. })) => {
                let elem = tt.array_elem().cloned().unwrap_or(Type::Unknown);
                let s = self.slice_arg(target, true);
                (s.clone(), "p", format!("{s}.n"), elem)
            }
            _ => {
                let v = self.expr(target);
                let (len, elem, field) = self.extent(&v, &tt);
                (v, field, len, elem)
            }
        };
        let i = self.expr(&args[1].expr);
        let i = self.snapshot(i, &args[1].expr, contains_call(&args[2].expr));
        let j = self.expr(&args[2].expr);
        let a = self.temp("uint64_t", &format!("motl_check_index({i}, {len})"));
        let b = self.temp("uint64_t", &format!("motl_check_index({j}, {len})"));
        let ce = self.cty(&elem);
        let keep = self.temp(&ce, &format!("{base}.{field}[{a}]"));
        self.line(&format!("{base}.{field}[{a}] = {base}.{field}[{b}];"));
        self.line(&format!("{base}.{field}[{b}] = {keep};"));
    }

    fn runtime_call(&mut self, name: &str, args: &[Arg], t: &Type) -> (String, Option<String>) {
        let Some(crate::builtins::Builtin::Fixed(fx)) = crate::builtins::builtin(name) else {
            return (String::new(), None);
        };
        let mut cargs = Vec::new();
        for (k, (arg, (mode, pty))) in args.iter().zip(&fx.params).enumerate() {
            let later = args[k + 1..].iter().any(|a| contains_call(&a.expr));
            match (mode, pty) {
                (_, Type::Slice(_)) => {
                    let (ptr, n) = self.slice_parts(&arg.expr);
                    cargs.push(ptr);
                    cargs.push(n);
                }
                (Mode::Inout, _) => cargs.push(format!("&{}", self.expr(&arg.expr))),
                (_, Type::Array(4, _)) => {
                    let v = self.expr(&arg.expr);
                    let v = self.snapshot(v, &arg.expr, later);
                    for i in 0..4 {
                        cargs.push(format!("{v}.e[{i}]"));
                    }
                }
                _ => {
                    let v = self.expr(&arg.expr);
                    cargs.push(self.snapshot(v, &arg.expr, later));
                }
            }
        }
        let result = if fx.fails.is_some() { fx.result.clone() } else { t.clone() };
        self.finish_call(&format!("motl_{}", crate::builtins::runtime_name(name)), cargs, &result, fx.fails.is_some())
    }

    // ----- statements -----

    fn block(&mut self, b: &Block) {
        self.indent += 1;
        for s in &b.statements {
            self.statement(s);
        }
        self.indent -= 1;
    }

    fn else_block(&mut self, oc: &ElseClause, code: &str, binding: bool) {
        self.line(&format!("if ({code} != 0) {{"));
        self.indent += 1;
        if let Binding::Name(name, _) = &oc.binding {
            if binding {
                self.line(&format!("uint32_t v_{name} = motl_sub_u32({code}, UINT32_C(1));"));
                self.locals.insert(name.clone(), LocalE { ty: Type::Enum(0), ptr: false, mutable_slice: false });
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
            StatementKind::Declare { name, init, otherwise, .. } => {
                let t = self.an().decl.get(&addr(s)).cloned().unwrap_or(Type::Unknown);
                let c = self.cty(&t);
                let value = match otherwise {
                    None => self.expr(init),
                    Some(oc) => match self.an().else_kind.get(&addr(s)) {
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
                        _ => {
                            let (v, code) = self.call(init);
                            let code = code.unwrap_or_else(|| "0".to_string());
                            self.else_block(oc, &code, true);
                            v
                        }
                    },
                };
                self.line(&format!("{c} v_{name} = {value};"));
                self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false });
            }
            StatementKind::Assign { target, value, .. } => {
                let (place, _) = self.place(target, target.parts.len());
                let v = self.expr(value);
                self.line(&format!("{place} = {v};"));
            }
            StatementKind::Discard(e) => {
                let v = self.expr(e);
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
            StatementKind::If { .. } => self.if_statement(s),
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
            StatementKind::For { name, lo, hi, body, .. } => {
                let t = self.an().decl.get(&addr(s)).cloned().unwrap_or(Type::Int(IntK::I64));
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
                self.locals.insert(name.clone(), LocalE { ty: t, ptr: false, mutable_slice: false });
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
                    self.indent -= 1;
                    self.line("}");
                }
            }
            StatementKind::Return(value) => {
                let v = value.as_ref().map(|v| self.expr(v));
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
                let code = self.temp("uint32_t", &format!("motl_add_u32({v}, UINT32_C(1))"));
                self.line(&format!("return {code};"));
            }
            StatementKind::Break => self.line("break;"),
            StatementKind::Continue => self.line("continue;"),
        }
    }

    /// Emits a `match` as a chain of `if`s; returns how many blocks are
    /// left open.
    fn arms(&mut self, v: &str, vt: &Type, arms: &[Arm], else_arm: Option<&Block>, line: u32) -> usize {
        let mut opened = 0;
        for (k, arm) in arms.iter().enumerate() {
            let last = k + 1 == arms.len() && else_arm.is_none() && matches!(vt, Type::Enum(_));
            if last {
                self.block_plain(&arm.block, line);
                return opened;
            }
            let mut cond: Option<String> = None;
            for value in &arm.values {
                let lit = match vt {
                    Type::Int(kk) => int_c(crate::body::int_literal_value(value).unwrap_or(0), *kk),
                    _ => match &value.kind {
                        ExprKind::Path(p) => match self.an().path.get(&addr(p)) {
                            Some(PathRoot::Variant(_, ord)) => format!("UINT32_C({ord})"),
                            _ => "0".to_string(),
                        },
                        _ => "0".to_string(),
                    },
                };
                let c = self.cty(vt);
                let lit = self.temp(&c, &lit);
                let one = self.temp("bool", &format!("{v} == {lit}"));
                cond = Some(match cond {
                    None => one,
                    Some(prev) => self.temp("bool", &format!("{prev} || {one}")),
                });
            }
            let cond = cond.unwrap_or_else(|| "false".to_string());
            self.line(&format!("if ({cond}) {{"));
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

    /// A block's statements at the current indentation, in braces.
    fn block_plain(&mut self, b: &Block, line: u32) {
        self.line("{");
        self.block(b);
        self.line = line;
        self.line("}");
    }

    fn if_statement(&mut self, s: &Statement) {
        let StatementKind::If { cond, then, otherwise } = &s.kind else { unreachable!("an if") };
        let c = self.expr(cond);
        self.line(&format!("if ({c}) {{"));
        self.block(then);
        self.line = s.pos.line;
        match otherwise {
            None => self.line("}"),
            Some(Else::Block(b)) => {
                self.line("} else {");
                self.block(b);
                self.line = s.pos.line;
                self.line("}");
            }
            Some(Else::If(nested)) => {
                self.line("} else {");
                self.indent += 1;
                self.statement(nested);
                self.indent -= 1;
                self.line = s.pos.line;
                self.line("}");
            }
        }
    }

    // ----- functions -----

    fn prototype(&mut self, f: usize) -> String {
        let info = &self.p.funcs[f];
        let fails = info.fails.is_some();
        let ret = if fails { "uint32_t".to_string() } else { self.cty(&info.result.clone()) };
        let mut params: Vec<String> = Vec::new();
        for (mode, name, t) in info.params.clone() {
            let c = match (mode, &t) {
                (Mode::Inout, Type::Slice(e)) => self.slice_cty(e, true),
                (Mode::Inout, _) => format!("{} *", self.cty(&t)),
                _ => self.cty(&t),
            };
            let sep = if c.ends_with('*') { "" } else { " " };
            params.push(format!("{c}{sep}v_{name}"));
        }
        if fails && info.result != Type::Void {
            let c = self.cty(&info.result.clone());
            params.push(format!("{c} *t_0out"));
        }
        let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        let info = &self.p.funcs[f];
        format!("static {ret} {}{}({params})", self.p.modules[info.module].c_prefix, info.name)
    }

    fn function(&mut self, f: usize, proto: &str) {
        let info = &self.p.funcs[f];
        let Item::Function(func) = &self.p.modules[info.module].ast.items[info.item] else { return };
        self.m = info.module;
        self.temps = 0;
        self.locals.clear();
        for (mode, name, t) in &info.params {
            let ptr = *mode == Mode::Inout && !matches!(t, Type::Slice(_));
            let mutable_slice = *mode == Mode::Inout && matches!(t, Type::Slice(_));
            self.locals.insert(name.clone(), LocalE { ty: t.clone(), ptr, mutable_slice });
        }
        self.fails = info.fails.is_some();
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
        self.body(&func.body);
        self.out.push_str("}\n");
    }

    fn body(&mut self, body: &Block) {
        self.block(body);
        let c_non_void = self.fails || self.result != Type::Void;
        let last = body.statements.last().map(|s| &s.kind);
        let returns = matches!(last, Some(StatementKind::Return(_) | StatementKind::Fail(_)));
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
        let info = &self.p.tests[index];
        let Item::Test(t) = &self.p.modules[info.module].ast.items[info.item] else { return };
        self.m = info.module;
        self.temps = 0;
        self.locals.clear();
        self.fails = false;
        self.result = Type::Void;
        let _ = write!(self.out, "\nstatic void t_{index}(void) {{\n");
        self.line = t.body.open.line;
        self.body(&t.body);
        self.out.push_str("}\n");
    }

    fn const_init(&self, e: &Expr, t: &Type) -> String {
        if is_literal(e) {
            return self.literal(e, t);
        }
        match &e.kind {
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Path(p) => match self.an().path.get(&addr(p)) {
                Some(PathRoot::Variant(_, ord)) => format!("UINT32_C({ord})"),
                _ => "0".to_string(),
            },
            ExprKind::Call { args, .. } => match &args[0].expr.kind {
                ExprKind::Str(text) => {
                    let bytes: Vec<String> = text.bytes().map(|b| b.to_string()).collect();
                    format!("{{{{ {} }}}}", bytes.join(", "))
                }
                _ => "{0}".to_string(),
            },
            ExprKind::Array(elems) => {
                let et = t.array_elem().cloned().unwrap_or(Type::Unknown);
                let vals: Vec<String> = elems.iter().map(|el| self.const_init(el, &et)).collect();
                format!("{{{{ {} }}}}", vals.join(", "))
            }
            ExprKind::Struct { fields, .. } => {
                let Type::Struct(id) = t else { return "{0}".to_string() };
                let s = &self.p.structs[*id];
                let vals: Vec<String> =
                    fields.iter().zip(&s.fields).map(|((_, _, v), (_, ft))| self.const_init(v, ft)).collect();
                format!("{{ {} }}", vals.join(", "))
            }
            _ => "0".to_string(),
        }
    }
}

fn block_ends(b: &Block) -> bool {
    b.statements.last().is_some_and(statement_ends)
}

fn statement_ends(s: &Statement) -> bool {
    match &s.kind {
        StatementKind::Return(_) | StatementKind::Fail(_) | StatementKind::Break | StatementKind::Continue => true,
        StatementKind::Call { call, otherwise: None } => {
            matches!(&call.kind, ExprKind::Call { callee, .. } if callee.root == "exit" && callee.parts.is_empty())
        }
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
        _ => false,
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

fn contains_call(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { .. } => !is_literal(e),
        ExprKind::Some(inner) => contains_call(inner),
        ExprKind::Convert { value, .. } => contains_call(value),
        ExprKind::Array(elems) => elems.iter().any(contains_call),
        ExprKind::Struct { fields, .. } => fields.iter().any(|f| contains_call(&f.2)),
        ExprKind::Path(p) => p.parts.iter().any(|part| match part {
            PathPart::Index { index, .. } => contains_call(index),
            PathPart::Slice { lo, hi, .. } => contains_call(lo) || contains_call(hi),
            PathPart::Field { .. } => false,
        }),
        _ => false,
    }
}

/// `fill(0)`, `fill(false)`, `fill(0.0)` or `fill(fill(...))` of those.
fn is_zero(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(0) | ExprKind::Bool(false) => true,
        ExprKind::Float => e.text.bytes().all(|b| b == b'0' || b == b'.'),
        ExprKind::Call { callee, args, .. } if callee.root == "fill" && args.len() == 1 => is_zero(&args[0].expr),
        _ => false,
    }
}

/// Functions called from the given roots, through user calls.
fn reachable(p: &Program, roots: &[(usize, usize)]) -> Vec<bool> {
    let mut seen = vec![false; p.funcs.len()];
    let mut stack: Vec<(usize, usize)> = roots.to_vec();
    let mut visited_items: HashSet<(usize, usize)> = HashSet::new();
    while let Some((m, item)) = stack.pop() {
        if !visited_items.insert((m, item)) {
            continue;
        }
        if let Some(&f) = p.func_of.get(&(m, item)) {
            seen[f] = true;
        }
        let body = match &p.modules[m].ast.items[item] {
            Item::Function(f) => &f.body,
            Item::Test(t) => &t.body,
            _ => continue,
        };
        let mut callees = Vec::new();
        calls_in_block(p, body, &mut callees);
        for f in callees {
            let info = &p.funcs[f];
            stack.push((info.module, info.item));
        }
    }
    seen
}

fn calls_in_block(p: &Program, b: &Block, out: &mut Vec<usize>) {
    for s in &b.statements {
        calls_in_statement(p, s, out);
    }
}

fn calls_in_statement(p: &Program, s: &Statement, out: &mut Vec<usize>) {
    let e = |x: &Expr, out: &mut Vec<usize>| calls_in_expr(p, x, out);
    let oc = |o: &Option<ElseClause>, out: &mut Vec<usize>| {
        if let Some(oc) = o {
            calls_in_block(p, &oc.block, out);
        }
    };
    match &s.kind {
        StatementKind::Declare { init, otherwise, .. } => {
            e(init, out);
            oc(otherwise, out);
        }
        StatementKind::Assign { target, value, .. } => {
            calls_in_path(p, target, out);
            e(value, out);
        }
        StatementKind::Discard(x) | StatementKind::Fail(x) | StatementKind::Return(Some(x)) => e(x, out),
        StatementKind::Call { call, otherwise } => {
            e(call, out);
            oc(otherwise, out);
        }
        StatementKind::If { cond, then, otherwise } => {
            e(cond, out);
            calls_in_block(p, then, out);
            match otherwise {
                Some(Else::Block(b)) => calls_in_block(p, b, out),
                Some(Else::If(s)) => calls_in_statement(p, s, out),
                None => {}
            }
        }
        StatementKind::While { cond, body } => {
            e(cond, out);
            calls_in_block(p, body, out);
        }
        StatementKind::For { lo, hi, body, .. } => {
            e(lo, out);
            e(hi, out);
            calls_in_block(p, body, out);
        }
        StatementKind::Match { value, arms, else_arm, .. } => {
            e(value, out);
            for a in arms {
                calls_in_block(p, &a.block, out);
            }
            if let Some((_, b)) = else_arm {
                calls_in_block(p, b, out);
            }
        }
        _ => {}
    }
}

fn calls_in_path(p: &Program, path: &Path, out: &mut Vec<usize>) {
    for part in &path.parts {
        match part {
            PathPart::Index { index, .. } => calls_in_expr(p, index, out),
            PathPart::Slice { lo, hi, .. } => {
                calls_in_expr(p, lo, out);
                calls_in_expr(p, hi, out);
            }
            PathPart::Field { .. } => {}
        }
    }
}

fn calls_in_expr(p: &Program, e: &Expr, out: &mut Vec<usize>) {
    match &e.kind {
        ExprKind::Call { callee, args, .. } => {
            if let Some(CallTarget::User(f)) = p.annot.call.get(&addr(e)) {
                out.push(*f);
            }
            calls_in_path(p, callee, out);
            for a in args {
                calls_in_expr(p, &a.expr, out);
            }
        }
        ExprKind::Some(inner) => calls_in_expr(p, inner, out),
        ExprKind::Convert { value, .. } => calls_in_expr(p, value, out),
        ExprKind::Array(elems) => elems.iter().for_each(|x| calls_in_expr(p, x, out)),
        ExprKind::Struct { fields, .. } => fields.iter().for_each(|f| calls_in_expr(p, &f.2, out)),
        ExprKind::Path(path) => calls_in_path(p, path, out),
        _ => {}
    }
}

/// The C program. `testing` emits the tests and the test harness instead of
/// running `main`.
pub fn emit(p: &Program, testing: bool) -> String {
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
        result: Type::Void,
    };
    let roots: Vec<(usize, usize)> = if testing {
        p.tests.iter().map(|t| (t.module, t.item)).collect()
    } else {
        let main = p.modules.iter().position(|m| m.path == "main");
        match main.and_then(|m| match p.modules[m].items.get("main") {
            Some(ItemRef::Func(f)) => Some(*f),
            _ => None,
        }) {
            Some(f) => vec![(p.funcs[f].module, p.funcs[f].item)],
            None => Vec::new(),
        }
    };
    let live = reachable(p, &roots);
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
        let info = &p.consts[c];
        let Item::Const(decl) = &p.modules[info.module].ast.items[info.item] else { continue };
        let ty = info.ty.clone();
        let cty = em.cty(&ty);
        let init = em.const_init(&decl.value, &ty);
        let _ = writeln!(consts, "static const {cty} {}{} = {init};", p.modules[info.module].c_prefix, info.name);
    }

    let mut out = String::new();
    out.push_str("/* Generated by motlc (Rust). */\n#include \"motl_rt.h\"\n\n");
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
    out.push_str(&em.out);
    out.push('\n');
    if testing {
        let names: Vec<String> = p
            .tests
            .iter()
            .map(|t| {
                let Item::Test(decl) = &p.modules[t.module].ast.items[t.item] else { return String::new() };
                c_string(&format!("{}: {}", p.modules[t.module].path, decl.desc))
            })
            .collect();
        let count = names.len();
        let shown = if names.is_empty() { vec!["\"\"".to_string()] } else { names };
        let _ = writeln!(
            out,
            "static const char *const t_0names[{}] = {{ {} }};\n",
            shown.len(),
            shown.join(", ")
        );
        out.push_str("int main(int argc, char **argv) {\n    motl_start();\n");
        let _ = writeln!(out, "    motl_test_start(argc, argv, UINT32_C({count}), t_0names);");
        out.push_str("    int64_t t_0which = motl_test_next();\n    switch (t_0which) {\n");
        for i in 0..count {
            let _ = writeln!(out, "    case {i}:\n        t_{i}();\n        break;");
        }
        out.push_str("    default:\n        motl_trap_internal();\n    }\n    motl_test_pass();\n}\n");
    } else {
        out.push_str("int main(void) {\n    motl_start();\n    m_main();\n    return motl_finish();\n}\n");
    }
    out
}
