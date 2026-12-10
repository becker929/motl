//! Hover text: what a name is and its type, written as SPEC.md section 4.2
//! writes types and signatures. A call to an operation is written with its
//! symbol, `less(a, b)` as `a < b` (DECISIONS.md, "Order of operation
//! arguments").

use super::names::{item, param_local, variant_struct, Hit, Local, Thing};
use crate::ast::*;
use crate::body::LocalKind;
use crate::check::{CallTarget, Program};
use crate::types::{builtin_type, Type, BUILTIN_ENUMS, BUILTIN_STRUCTS};

/// The hover's Markdown for what was found in module `m`.
pub fn text(p: &Program, m: usize, hit: &Hit<'_>) -> Option<String> {
    if let Some(call) = hit.call {
        if let Some(text) = call_text(p, m, call) {
            return Some(text);
        }
    }
    match &hit.thing {
        Thing::Local(local) => Some(local_text(p, m, local)),
        Thing::Param(im, i, k) => param_local(p, *im, *i, *k).map(|l| local_text(p, m, &l)),
        Thing::Module(t) => {
            let module = p.modules.get(*t)?;
            let file = module.file.as_deref().map_or(String::new(), |f| format!(", the file `{f}`"));
            Some(format!("{}\nModule{file}.", code(&module.path)))
        }
        Thing::Item(im, i) => item_text(p, m, *im, *i),
        Thing::Field(im, i, k) => {
            let Some(Item::Struct(s)) = item(p, *im, *i) else { return None };
            let (name, _, te) = s.fields.get(*k)?;
            let id = p.struct_of.get(&(*im, *i)).copied();
            let ty = id.and_then(|id| p.structs.get(id)).and_then(|info| info.fields.get(*k)).map(|f| f.1.clone());
            let shown = shown(p, m, ty.as_ref(), &te.text);
            let mode = if s.inout.get(*k).is_some_and(Option::is_some) { "inout " } else { "" };
            Some(format!("{}\nField of `{}`.", code(&format!("{mode}{name}: {shown}")), qualified(p, m, *im, &s.name)))
        }
        Thing::Variant(im, i, k) => {
            let Some(Item::Enum(e)) = item(p, *im, *i) else { return None };
            let v = e.variants.get(*k)?;
            let choice = qualified(p, m, *im, &e.name);
            let data = variant_data(p, m, *im, *i, *k, v);
            Some(format!("{}\nVariant {k} of the choice `{choice}`.", code(&format!("{choice}.{}{data}", v.name))))
        }
        Thing::VariantField(im, i, k, f) => {
            let Some(Item::Enum(e)) = item(p, *im, *i) else { return None };
            let v = e.variants.get(*k)?;
            let (name, _, te) = v.fields.get(*f)?;
            let ty = variant_struct(p, *im, *i, *k).and_then(|id| p.structs.get(id)).and_then(|s| s.fields.get(*f)).map(|x| x.1.clone());
            let shown = shown(p, m, ty.as_ref(), &te.text);
            let variant = format!("{}.{}", qualified(p, m, *im, &e.name), v.name);
            Some(format!("{}\nData of the variant `{variant}`.", code(&format!("{name}: {shown}"))))
        }
        Thing::BuiltinVariant(e, k) => {
            let (choice, variants) = BUILTIN_ENUMS.get(*e)?;
            let name = variants.get(*k)?;
            Some(format!("{}\nVariant {k} of the built-in error choice `{choice}`.", code(&format!("{choice}.{name}"))))
        }
        Thing::BuiltinField(id, k) => {
            let info = p.structs.get(*id)?;
            let (name, ty) = info.fields.get(*k)?;
            let shown = p.show_bare(ty, m);
            Some(format!("{}\nField of the built-in struct `{}`.", code(&format!("{name}: {shown}")), info.name))
        }
        Thing::BuiltinType(name) => builtin_type_text(name),
        Thing::Builtin(name) => Some(builtin_text(name)),
    }
}

/// A variant's data as its choice declares it: ` with pitch: f64, gain: f32`,
/// or nothing.
fn variant_data(p: &Program, m: usize, im: usize, i: usize, k: usize, v: &Variant) -> String {
    let id = variant_struct(p, im, i, k);
    let fields: Vec<String> = v
        .fields
        .iter()
        .enumerate()
        .map(|(f, (name, _, te))| {
            let ty = id.and_then(|id| p.structs.get(id)).and_then(|s| s.fields.get(f)).map(|x| x.1.clone());
            format!("{name}: {}", shown(p, m, ty.as_ref(), &te.text))
        })
        .collect();
    if fields.is_empty() {
        String::new()
    } else {
        format!(" with {}", fields.join(", "))
    }
}

fn code(text: &str) -> String {
    format!("```motl\n{text}\n```")
}

/// A name of module `owner` as module `m` writes it: `point`, `geometry.point`.
fn qualified(p: &Program, m: usize, owner: usize, name: &str) -> String {
    if owner == m {
        return name.to_string();
    }
    let path = p.modules.get(owner).map_or("", |md| md.path.as_str());
    let used = p.modules.get(m).and_then(|md| md.ast.uses.iter().find(|u| u.path() == path)).map(|u| u.name().to_string());
    let last = path.rsplit('.').next().unwrap_or(path);
    format!("{}.{name}", used.unwrap_or_else(|| last.to_string()))
}

/// A type in module `m`'s words; the text as written when it is unknown,
/// with the spacing of the stored form.
fn shown(p: &Program, m: usize, ty: Option<&Type>, text: &str) -> String {
    match ty {
        Some(t) if !t.unknown() => p.show_bare(t, m),
        Some(_) | None => text.split_whitespace().collect::<Vec<_>>().join(" ").replace(" .", ".").replace(". ", "."),
    }
}

fn local_text(p: &Program, m: usize, local: &Local) -> String {
    let ty = shown(p, m, local.ty.as_ref(), &local.text);
    let typed = |name: &str| if ty.is_empty() { name.to_string() } else { format!("{name}: {ty}") };
    match local.kind {
        LocalKind::Param(mode) => {
            let prefix = if mode == Mode::Let { String::new() } else { format!("{} ", mode.word()) };
            let of = if local.function.is_empty() { String::new() } else { format!(" of `{}`", local.function) };
            format!("{}\nParameter{of}.", code(&format!("{prefix}{}", typed(&local.name))))
        }
        LocalKind::Let => format!("{}\nLocal: it never changes.", code(&format!("let {}", typed(&local.name)))),
        LocalKind::Var => format!("{}\nLocal: it may change.", code(&format!("mutable {}", typed(&local.name)))),
        LocalKind::For => format!("{}\nThe variable of a `for` loop.", code(&typed(&local.name))),
        LocalKind::Binding => format!("{}\nThe error this `otherwise` handles.", code(&typed(&local.name))),
        LocalKind::Arm => format!("{}\nThe data of the variant this arm matches.", code(&typed(&local.name))),
    }
}

fn item_text(p: &Program, m: usize, im: usize, i: usize) -> Option<String> {
    let it = item(p, im, i)?;
    let public = |yes: bool| if yes { "public " } else { "" };
    let in_module = if im == m { String::new() } else { format!(" in `{}`", p.modules.get(im)?.path) };
    match it {
        Item::Function(f) => {
            let signature = match p.func_of.get(&(im, i)) {
                Some(&fi) => p.func_signature(fi, &f.name, m).trim_matches('`').to_string(),
                None => written_signature(f),
            };
            Some(format!("{}\n{}{in_module}.", code(&signature), function_kind(f.public, f.realtime)))
        }
        Item::Struct(s) => {
            let id = p.struct_of.get(&(im, i)).copied();
            let mut lines = vec![format!("{}struct {}", public(s.public), s.name)];
            for (k, (name, _, te)) in s.fields.iter().enumerate() {
                let ty = id.and_then(|id| p.structs.get(id)).and_then(|info| info.fields.get(k)).map(|f| f.1.clone());
                let mode = if s.inout.get(k).is_some_and(Option::is_some) { "inout " } else { "" };
                lines.push(format!(" {mode}{name}: {}", shown(p, im, ty.as_ref(), &te.text)));
            }
            lines.push("end struct".to_string());
            Some(format!("{}\nStruct{in_module}.", code(&lines.join("\n"))))
        }
        Item::Enum(e) => {
            let mut lines = vec![format!("{}choice {}", public(e.public), e.name)];
            lines.extend(e.variants.iter().enumerate().map(|(k, v)| format!(" {}{}", v.name, variant_data(p, im, im, i, k, v))));
            lines.push("end choice".to_string());
            Some(format!("{}\nChoice{in_module}.", code(&lines.join("\n"))))
        }
        Item::Const(c) => {
            let ty = p.const_of.get(&(im, i)).and_then(|&k| p.consts.get(k)).map(|c| c.ty.clone());
            let ty = shown(p, im, ty.as_ref(), &c.ty.text);
            let value = c.value.text.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(format!("{}\nConstant{in_module}.", code(&format!("{}constant {}: {ty} = {value}", public(c.public), c.name))))
        }
        Item::Number(n) => {
            let line = format!("{}number {} is {}", public(n.public), n.name, n.base);
            Some(format!("{}\nNumber type{in_module}: an integer type of its own.", code(&line)))
        }
        Item::Test(_) => None,
    }
}

/// A function's signature from its text, for one the checker didn't reach.
fn written_signature(f: &Function) -> String {
    let squash = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let params: Vec<String> = f
        .params
        .iter()
        .map(|q| {
            let mode = if q.mode == Mode::Let { String::new() } else { format!("{} ", q.mode.word()) };
            format!("{mode}{}: {}", q.name, squash(&q.ty.text))
        })
        .collect();
    let mut s = f.name.clone();
    if !params.is_empty() {
        s.push_str(&format!(" takes {}", params.join(", ")));
    }
    if let Some(t) = &f.result {
        s.push_str(&format!(" returns {}", squash(&t.text)));
    }
    if let Some(t) = &f.fails {
        s.push_str(&format!(" fails {}", squash(&t.text)));
    }
    if let Some(r) = &f.recurses {
        s.push_str(&format!(" recurses {}", r.text));
    }
    s
}

fn builtin_type_text(name: &str) -> Option<String> {
    let what = match builtin_type(name)? {
        Type::Int(k) | Type::Number(_, k) => format!("Built-in integer type: {} to {}.", k.min_value(), k.max_value()),
        Type::F32 => "Built-in float type: IEEE 754 binary32.".to_string(),
        Type::F64 => "Built-in float type: IEEE 754 binary64.".to_string(),
        Type::Bool => "Built-in type: `true` or `false`.".to_string(),
        Type::Handle(_) | Type::Queue(_) | Type::Table(_) => "Built-in handle type: moved, never copied, and closed exactly once.".to_string(),
        Type::Enum(e) => {
            let variants = BUILTIN_ENUMS.get(e).map(|(_, v)| v.join(", ")).unwrap_or_default();
            format!("Built-in error choice: {variants}.")
        }
        Type::Struct(id) => {
            let (_, _, fields) = BUILTIN_STRUCTS.get(id)?;
            let fields: Vec<String> = fields.iter().map(|(f, k)| format!("{f}: {}", k.name())).collect();
            format!("Built-in struct: {}.", fields.join(", "))
        }
        Type::Array(..)
        | Type::Slice(_)
        | Type::Optional(_)
        | Type::Void
        | Type::Str
        | Type::IntLit
        | Type::FloatLit
        | Type::NoneLit
        | Type::FillLit
        | Type::Unknown => return None,
    };
    Some(format!("{}\n{what}", code(name)))
}

/// A built-in's signature, as MESSAGES.md section 3 writes it.
fn builtin_text(name: &str) -> String {
    let signature = crate::builtins::signature(name);
    let one_span = signature.len() > 1 && signature.starts_with('`') && signature.ends_with('`') && signature.matches('`').count() == 2;
    if one_span {
        format!("{}\nBuilt-in.", code(signature.trim_matches('`')))
    } else {
        format!("{signature}.\n\nBuilt-in.")
    }
}

/// The hover for the function of a call: the operation with its symbol,
/// or the function's signature.
fn call_text(p: &Program, m: usize, call: &Expr) -> Option<String> {
    let ExprKind::Call { callee, .. } = &call.kind else { return None };
    if callee.parts.is_empty() && crate::builtins::is_operation(&callee.root) {
        return operation_text(p, m, call);
    }
    match p.annot.call.get(call.id) {
        Some(CallTarget::User(f)) => {
            let info = p.funcs.get(*f)?;
            let shown = callee.text.split_whitespace().collect::<String>();
            let signature = p.func_signature(*f, &shown, m);
            let in_module = if info.module == m { String::new() } else { format!(" in `{}`", p.modules.get(info.module)?.path) };
            Some(format!("{}\n{}{in_module}.", code(signature.trim_matches('`')), function_kind(info.public, info.realtime)))
        }
        Some(CallTarget::Builtin | CallTarget::NegLiteral) | None => None,
    }
}

/// The source text of a value, on one line.
fn flat(e: &Expr) -> String {
    e.text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An operation's arguments, `a`, `b` and `c`, written for a symbol: a
/// nested operation in parentheses.
fn operand(e: &Expr) -> String {
    match symbol_form(e) {
        Some((text, true)) => format!("({text})"),
        Some((text, false)) => text,
        None => flat(e),
    }
}

/// A call to an operation written with its symbol, and whether that form
/// has two sides (so needs parentheses inside another).
pub fn symbol_form(e: &Expr) -> Option<(String, bool)> {
    let ExprKind::Call { callee, args, .. } = &e.kind else { return None };
    if !callee.parts.is_empty() {
        return None;
    }
    let arg = |k: usize| args.get(k).map(|a| operand(&a.expr));
    let two = |symbol: &str| Some((format!("{} {symbol} {}", arg(0)?, arg(1)?), true));
    let one = |symbol: &str| Some((format!("{symbol}{}", arg(0)?), false));
    match callee.root.as_str() {
        "add" | "wrap_add" => two("+"),
        "subtract" | "wrap_subtract" => two("-"),
        "multiply" | "wrap_multiply" => two("*"),
        "divide" => two("/"),
        "remainder" => two("%"),
        "modulo" => two("mod"),
        "negate" => one("-"),
        "bit_and" => two("&"),
        "bit_or" => two("|"),
        "bit_exclusive_or" => two("^"),
        "bit_not" => one("~"),
        "shift_left" => two("<<"),
        "shift_right" => two(">>"),
        "fused_multiply_add" => Some((format!("{} * {} + {}", arg(0)?, arg(1)?, arg(2)?), true)),
        "equal" => two("=="),
        "not_equal" => two("!="),
        "less" => two("<"),
        "less_or_equal" => two("<="),
        "greater" => two(">"),
        "greater_or_equal" => two(">="),
        "and" => two("&&"),
        "or" => two("||"),
        "not" => one("!"),
        _ => None,
    }
}

fn operation_text(p: &Program, m: usize, call: &Expr) -> Option<String> {
    let ExprKind::Call { callee, args, .. } = &call.kind else { return None };
    let name = callee.root.as_str();
    let arg = |k: usize| args.get(k).map(|a| format!("`{}`", flat(&a.expr))).unwrap_or_default();
    let ty = p.annot.operand.get(call.id).cloned().or_else(|| args.first().and_then(|a| p.annot.ty.get(a.expr.id)).cloned());
    let ty = ty.filter(|t| (!t.unknown() && t.bits().is_some()) || *t == Type::Bool);
    let on = ty.as_ref().map_or(String::new(), |t| format!(" on `{}`", p.show_bare(t, m)));
    let integer = ty.as_ref().is_some_and(Type::is_int);
    let first = match name {
        "divide_truncate" => format!("{} divided by {}, rounded toward zero.", arg(0), arg(1)),
        "divide_floor" => format!("{} divided by {}, rounded down.", arg(0), arg(1)),
        _ => code(&symbol_form(call)?.0),
    };
    let note = match name {
        "add" | "subtract" | "multiply" if integer => "Traps if the result doesn't fit.".to_string(),
        "negate" if integer => "Traps for the smallest value, which has no opposite.".to_string(),
        "divide_truncate" | "divide_floor" => format!("Traps when {} is 0.", arg(1)),
        "remainder" => format!("The remainder takes the sign of the dividend, {}. Traps when {} is 0.", arg(0), arg(1)),
        "modulo" => format!("The result takes the sign of the divisor, {}. Traps when it is 0.", arg(1)),
        "wrap_add" | "wrap_subtract" | "wrap_multiply" => {
            match ty.as_ref().and_then(Type::bits) {
                Some(bits) => format!("Wraps around: the result is kept modulo 2 to the power {bits}."),
                None => "Wraps around instead of trapping.".to_string(),
            }
        }
        "shift_left" => format!("Drops the bits shifted out. Traps unless {} is less than the width.", arg(1)),
        "shift_right" => format!("Traps unless {} is less than the width.", arg(1)),
        "fused_multiply_add" => "With one rounding.".to_string(),
        "and" | "or" => format!("{} runs only when {} doesn't decide the result.", arg(1), arg(0)),
        _ => String::new(),
    };
    let mut text = format!("{first}\n`{name}`{on}.");
    if !note.is_empty() {
        text.push(' ');
        text.push_str(&note);
    }
    Some(text)
}

/// How hover names a function: "Function", "Public real-time function" ...
fn function_kind(public: bool, realtime: bool) -> &'static str {
    match (public, realtime) {
        (false, false) => "Function",
        (true, false) => "Public function",
        (false, true) => "Real-time function",
        (true, true) => "Public real-time function",
    }
}
