//! The built-in operations (SPEC.md section 6) and runtime functions
//! (section 9), with the signatures MESSAGES.md shows for them.

use crate::ast::Mode;
use crate::types::Type;

/// The types an operation over several types accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Num,
    Int,
    Uint,
    /// A signed integer or a float (`neg`).
    SignedOrFloat,
    Float,
    /// A number, bool or enum (`eq`, `ne`).
    Equatable,
    /// An integer or bool (`expect_eq`).
    IntOrBool,
}

impl Group {
    pub fn accepts(self, t: &Type) -> bool {
        match self {
            Group::Num => t.is_num(),
            Group::Int => t.is_int(),
            Group::Uint => t.int().is_some_and(|k| !k.signed()),
            Group::SignedOrFloat => t.is_float() || t.int().is_some_and(|k| k.signed()),
            Group::Float => t.is_float(),
            Group::Equatable => t.is_num() || matches!(t, Type::Bool | Type::Enum(_)),
            Group::IntOrBool => t.is_int() || *t == Type::Bool,
        }
    }

    /// `${expected}` for argument 1.
    pub fn phrase(self) -> &'static str {
        match self {
            Group::Num => "a number",
            Group::Int => "an integer",
            Group::Uint => "an unsigned integer",
            Group::SignedOrFloat => "a signed integer or float",
            Group::Float => "a float",
            Group::Equatable => "a number, bool or choice",
            Group::IntOrBool => "an integer or bool",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedResult {
    /// The arguments' type.
    Same,
    Bool,
    Void,
}

/// An operation whose arguments share one type.
#[derive(Clone, Copy, Debug)]
pub struct Shared {
    pub group: Group,
    pub arity: usize,
    pub result: SharedResult,
}

/// A built-in with fixed parameter types, written like a function.
pub struct Fixed {
    pub params: Vec<(Mode, Type)>,
    pub result: Type,
    /// The error enum, for the runtime functions that fail.
    pub fails: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    Print,
    /// `trap(reason: "...")`: a string, as `print` takes (SPEC.md section 6).
    Trap,
    Len,
    Fill,
    BytesOf,
    IsSome,
    SwapElems,
    /// `region_take`: its slice's element type comes from the `mutable` it
    /// initializes (SPEC.md section 9.6).
    RegionTake,
    /// The queue built-ins (SPEC.md section 9.7): their message type comes
    /// from the queue's type.
    QueueCreate,
    QueueSend,
    QueueReceive,
    QueueRelease,
    /// The table built-ins (SPEC.md section 9.10): their value type comes
    /// from the table's type.
    TableCreate,
    TablePut,
    TableFind,
    TableRelease,
    /// The list built-ins (SPEC.md section 9.11): their value type comes
    /// from the list's type, or for `list_create`, from the `mutable` it
    /// initializes.
    ListCreate,
    ListAdd,
    ListLength,
    ListShorten,
}

pub enum Builtin {
    Shared(Shared),
    Fixed(Fixed),
    Special(Special),
}

pub use crate::builtins_data::BUILTIN_NAMES;
use crate::builtins_data::{C_NAMES, LABELS, OPERATIONS, SIGNATURES};

pub fn is_builtin(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

pub fn builtin(name: &str) -> Option<Builtin> {
    use Group::*;
    use Mode::View;
    use SharedResult::*;
    let shared = |group, arity, result| Some(Builtin::Shared(Shared { group, arity, result }));
    let fixed = |params: Vec<(Mode, Type)>, result: Type, fails: Option<usize>| {
        Some(Builtin::Fixed(Fixed { params, result, fails }))
    };
    match name {
        "add" | "subtract" | "multiply" => shared(Num, 2, Same),
        "negate" => shared(SignedOrFloat, 1, Same),
        "divide" => shared(Float, 2, Same),
        "divide_truncate"
        | "divide_floor"
        | "remainder"
        | "modulo"
        | "wrap_add"
        | "wrap_subtract"
        | "wrap_multiply" => shared(Int, 2, Same),
        "bit_and" | "bit_or" | "bit_exclusive_or" | "shift_left" | "shift_right" => shared(Uint, 2, Same),
        "bit_not" => shared(Uint, 1, Same),
        "fused_multiply_add" => shared(Float, 3, Same),
        "square_root" | "sine" | "cosine" | "tangent" | "hyperbolic_tangent" | "exponential" | "logarithm"
        | "logarithm_10" | "floor" | "ceiling" | "round" => shared(Float, 1, Same),
        "power" => shared(Float, 2, Same),
        "absolute" => shared(SignedOrFloat, 1, Same),
        "minimum" | "maximum" => shared(Num, 2, Same),
        "equal" | "not_equal" => shared(Equatable, 2, Bool),
        "less" | "less_or_equal" | "greater" | "greater_or_equal" => shared(Num, 2, Bool),
        "expect_equal" => shared(IntOrBool, 2, Void),
        "and" | "or" => fixed(vec![(View, Type::Bool), (View, Type::Bool)], Type::Bool, None),
        "not" => fixed(vec![(View, Type::Bool)], Type::Bool, None),
        "print" => Some(Builtin::Special(Special::Print)),
        "trap" => Some(Builtin::Special(Special::Trap)),
        "length" => Some(Builtin::Special(Special::Len)),
        "fill" => Some(Builtin::Special(Special::Fill)),
        "bytes_of" => Some(Builtin::Special(Special::BytesOf)),
        "is_some" => Some(Builtin::Special(Special::IsSome)),
        "swap_elements" => Some(Builtin::Special(Special::SwapElems)),
        "region_take" => Some(Builtin::Special(Special::RegionTake)),
        "queue_create" => Some(Builtin::Special(Special::QueueCreate)),
        "queue_send" => Some(Builtin::Special(Special::QueueSend)),
        "queue_receive" => Some(Builtin::Special(Special::QueueReceive)),
        "queue_release" => Some(Builtin::Special(Special::QueueRelease)),
        "table_create" => Some(Builtin::Special(Special::TableCreate)),
        "table_put" => Some(Builtin::Special(Special::TablePut)),
        "table_find" => Some(Builtin::Special(Special::TableFind)),
        "table_release" => Some(Builtin::Special(Special::TableRelease)),
        "list_create" => Some(Builtin::Special(Special::ListCreate)),
        "list_add" => Some(Builtin::Special(Special::ListAdd)),
        "list_length" => Some(Builtin::Special(Special::ListLength)),
        "list_shorten" => Some(Builtin::Special(Special::ListShorten)),
        _ => crate::builtins_data::fixed(name).map(Builtin::Fixed),
    }
}

/// `${signature}` for a built-in (MESSAGES.md section 3), in backticks
/// unless it is a phrase.
pub fn signature(name: &str) -> String {
    let s = match name {
        "add" | "subtract" | "multiply" => {
            return format!("`{name}(..., ...)`, where both are the same number type")
        }
        "wrap_add"
        | "wrap_subtract"
        | "wrap_multiply"
        | "divide_truncate"
        | "divide_floor"
        | "remainder"
        | "modulo" => {
            return format!("`{name}(..., ...)`, where both are the same integer type")
        }
        "divide" => return format!("`{name}(..., ...)`, where both are the same float type"),
        "negate" => return format!("`{name}(...)`, where it is a signed integer or a float"),
        "bit_and" | "bit_or" | "bit_exclusive_or" | "shift_left" | "shift_right" => {
            return format!("`{name}(..., ...)`, where both are the same unsigned type")
        }
        "bit_not" => return format!("`{name}(...)`, where it is an unsigned type"),
        "fused_multiply_add" => {
            return format!("`{name}(..., ..., ...)`, where all three are the same float type")
        }
        "square_root" | "sine" | "cosine" | "tangent" | "hyperbolic_tangent" | "exponential" | "logarithm"
        | "logarithm_10" | "floor" | "ceiling" | "round" => return format!("`{name}(...)`, where it is a float"),
        "power" => return format!("`{name}(..., ...)`, where both are the same float type"),
        "absolute" => return format!("`{name}(...)`, where it is a signed integer or a float"),
        "minimum" | "maximum" => return format!("`{name}(..., ...)`, where both are the same number type"),
        "equal" | "not_equal" => {
            return format!("`{name}(..., ...)`, where both are the same number type, `bool`, or choice")
        }
        "less" | "less_or_equal" | "greater" | "greater_or_equal" => {
            return format!("`{name}(..., ...)`, where both are the same number type")
        }
        "expect_equal" => return format!("`{name}(got: ..., expected: ...)`, where both are the same integer type or `bool`"),
        "and" | "or" => format!("{name}(bool, bool)`, which returns `bool"),
        "not" => "not(bool)`, which returns `bool".to_string(),
        _ => SIGNATURES.iter().find(|(n, _)| *n == name).map_or_else(|| name.to_string(), |(_, s)| s.to_string()),
    };
    format!("`{s}`")
}

/// The labels of a built-in's arguments: its parameters' names (SPEC.md
/// sections 6 and 9).
pub fn labels(name: &str) -> Vec<String> {
    let l: &[&str] = match LABELS.iter().find(|(n, _)| *n == name) {
        Some((_, labels)) => labels,
        None if name == "fused_multiply_add" => &["first", "second", "third"],
        None if matches!(name, "negate" | "bit_not" | "not") || is_math_one(name) => &["value"],
        None => &["left", "right"],
    };
    l.iter().map(|s| s.to_string()).collect()
}

/// Whether a call statement's call ends the program: `exit` or `trap`
/// (SPEC.md section 8.4). The caller checks that it has no handler.
pub fn is_leaving_call(call: &crate::ast::Expr) -> bool {
    matches!(&call.kind, crate::ast::ExprKind::Call { callee, .. }
        if matches!(callee.root.as_str(), "exit" | "trap") && callee.parts.is_empty())
}

/// The number of parameters of a special built-in.
pub fn special_arity(s: Special) -> usize {
    match s {
        Special::SwapElems | Special::TablePut => 3,
        Special::RegionTake | Special::QueueSend | Special::TableFind | Special::ListAdd | Special::ListShorten => 2,
        Special::Print
        | Special::Trap
        | Special::Len
        | Special::Fill
        | Special::BytesOf
        | Special::IsSome
        | Special::QueueCreate
        | Special::QueueReceive
        | Special::QueueRelease
        | Special::TableCreate
        | Special::TableRelease
        | Special::ListCreate
        | Special::ListLength => 1,
    }
}

/// Words reserved for later and for habits from other languages.
pub fn is_future_word(name: &str) -> bool {
    matches!(
        name,
        "loop" | "repeat" | "foreach" | "switch" | "case" | "select" | "elif" | "elsif" | "elseif"
    )
}

/// The runtime keeps the short C names of its functions (SPEC.md section 14.2).
pub fn runtime_name(name: &str) -> &str {
    C_NAMES.iter().find(|(n, _)| *n == name).map_or(name, |(_, c)| c)
}

/// The math operations of one argument (SPEC.md section 6).
pub fn is_math_one(name: &str) -> bool {
    matches!(
        name,
        "square_root"
            | "sine"
            | "cosine"
            | "tangent"
            | "hyperbolic_tangent"
            | "exponential"
            | "logarithm"
            | "logarithm_10"
            | "floor"
            | "ceiling"
            | "round"
            | "absolute"
    )
}

/// The math operations, which call the runtime for every operand type.
pub fn is_math(name: &str) -> bool {
    is_math_one(name) || matches!(name, "power" | "minimum" | "maximum" | "fused_multiply_add")
}

/// SPEC.md section 6: the operations, which take no labels.
pub fn is_operation(name: &str) -> bool {
    OPERATIONS.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_has_a_signature_and_labels() {
        for name in BUILTIN_NAMES {
            assert!(is_builtin(name), "{name}");
            assert!(builtin(name).is_some(), "{name}");
            assert!(!signature(name).is_empty(), "{name}");
        }
        assert!(!is_builtin("print_line"));
    }

    #[test]
    fn operations_take_no_labels_and_keep_short_c_names() {
        assert!(is_operation("add"));
        assert!(!is_operation("print"));
        assert_eq!(runtime_name("shift_left"), "shl");
        assert_eq!(runtime_name("print_i64"), "print_i64");
        assert_eq!(special_arity(Special::SwapElems), 3);
        assert_eq!(special_arity(Special::Len), 1);
    }
}
