//! Types and the built-in operations (SPEC.md sections 5 and 7).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    I64,
    Bool,
    Str,
    Void,
    /// A type the checker could not resolve (an `unknown_type` reported
    /// elsewhere). It is compatible with everything, so it causes no
    /// follow-on errors.
    Unknown,
}

impl Type {
    pub fn from_name(name: &str) -> Option<Type> {
        match name {
            "i64" => Some(Type::I64),
            "bool" => Some(Type::Bool),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Type::I64 => "i64",
            Type::Bool => "bool",
            Type::Str => "str",
            Type::Void => "void",
            Type::Unknown => "unknown",
        }
    }

    pub fn c_name(self) -> &'static str {
        match self {
            Type::I64 => "int64_t",
            Type::Bool => "bool",
            _ => "void",
        }
    }
}

/// How a built-in operation is emitted.
#[derive(Clone, Copy, Debug)]
pub enum Emit {
    /// A call to a runtime function.
    Runtime(&'static str),
    /// A plain C binary operator.
    Binary(&'static str),
    /// C `!`.
    Not,
}

/// Every built-in operation's name.
pub const BUILTIN_NAMES: &[&str] = &[
    "add", "sub", "mul", "neg", "div_trunc", "div_floor", "rem", "mod", "wrap_add", "wrap_sub",
    "wrap_mul", "eq", "ne", "lt", "le", "gt", "ge", "and", "or", "not", "print", "print_i64",
    "print_bool", "exit",
];

pub struct Builtin {
    pub params: &'static [Type],
    pub result: Type,
    pub emit: Emit,
}

impl Builtin {
    /// How MESSAGES.md shows the signature: `` `add(i64, i64): i64` ``.
    pub fn signature(&self, name: &str) -> String {
        let params: Vec<&str> =
            self.params.iter().map(|&t| if t == Type::Str { "string" } else { t.name() }).collect();
        let result = if self.result == Type::Void { String::new() } else { format!(": {}", self.result.name()) };
        format!("`{name}({}){result}`", params.join(", "))
    }
}

const II: &[Type] = &[Type::I64, Type::I64];
const BB: &[Type] = &[Type::Bool, Type::Bool];

pub fn builtin(name: &str) -> Option<Builtin> {
    use Emit::*;
    use Type::*;
    let (params, result, emit): (&'static [Type], Type, Emit) = match name {
        "add" => (II, I64, Runtime("motl_add")),
        "sub" => (II, I64, Runtime("motl_sub")),
        "mul" => (II, I64, Runtime("motl_mul")),
        "neg" => (&[I64], I64, Runtime("motl_neg")),
        "div_trunc" => (II, I64, Runtime("motl_div_trunc")),
        "div_floor" => (II, I64, Runtime("motl_div_floor")),
        "rem" => (II, I64, Runtime("motl_rem")),
        "mod" => (II, I64, Runtime("motl_mod")),
        "wrap_add" => (II, I64, Runtime("motl_wrap_add")),
        "wrap_sub" => (II, I64, Runtime("motl_wrap_sub")),
        "wrap_mul" => (II, I64, Runtime("motl_wrap_mul")),
        "eq" => (II, Bool, Binary("==")),
        "ne" => (II, Bool, Binary("!=")),
        "lt" => (II, Bool, Binary("<")),
        "le" => (II, Bool, Binary("<=")),
        "gt" => (II, Bool, Binary(">")),
        "ge" => (II, Bool, Binary(">=")),
        "and" => (BB, Bool, Binary("&&")),
        "or" => (BB, Bool, Binary("||")),
        "not" => (&[Bool], Bool, Not),
        "print" => (&[Str], Void, Runtime("motl_print")),
        "print_i64" => (&[I64], Void, Runtime("motl_print_i64")),
        "print_bool" => (&[Bool], Void, Runtime("motl_print_bool")),
        "exit" => (&[I64], Void, Runtime("motl_exit")),
        _ => return None,
    };
    Some(Builtin { params, result, emit })
}

/// Words reserved for later and for habits from other languages.
pub fn is_future_word(name: &str) -> bool {
    matches!(
        name,
        "for" | "loop" | "do" | "until" | "repeat" | "foreach" | "switch" | "match" | "case"
            | "select" | "elif" | "elsif" | "elseif"
    )
}

/// Names that cannot be declared: the built-ins, the type names and the
/// future words.
pub fn is_reserved(name: &str) -> bool {
    builtin(name).is_some() || matches!(name, "i64" | "bool" | "str") || is_future_word(name)
}
