//! The built-in operations (SPEC.md section 6) and runtime functions
//! (section 9), with the signatures MESSAGES.md shows for them.

use std::rc::Rc;

use crate::ast::Mode;
use crate::types::{HandleK, IntK, Type};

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
    Len,
    Fill,
    BytesOf,
    IsSome,
    SwapElems,
}

pub enum Builtin {
    Shared(Shared),
    Fixed(Fixed),
    Special(Special),
}

/// Every built-in operation's and runtime function's name.
pub const BUILTIN_NAMES: &[&str] = &[
    "add", "subtract", "multiply", "negate", "divide", "divide_truncate", "divide_floor", "remainder", "modulo", "wrap_add", "wrap_subtract", "wrap_multiply",
    "bit_and", "bit_or", "bit_exclusive_or", "bit_not", "shift_left", "shift_right", "fused_multiply_add", "equal", "not_equal", "less", "less_or_equal", "greater", "greater_or_equal", "and", "or",
    "not", "length", "fill", "bytes_of", "is_some", "swap_elements", "copy_bytes", "print", "print_i64", "print_u64",
    "print_bool", "print_bytes", "exit", "expect", "expect_equal", "write_standard_output", "file_open_read", "file_create",
    "file_open_under", "file_size", "file_read", "file_write", "file_close", "tcp_listen", "tcp_accept", "connection_read", "connection_write", "connection_close", "connection_abort",
    "listener_close", "clock_monotonic_nanoseconds", "sleep_milliseconds", "format_u64",
];

pub fn is_builtin(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

fn bytes() -> Type {
    Type::Slice(Rc::new(Type::Int(IntK::U8)))
}

const U64: Type = Type::Int(IntK::U64);
const U32: Type = Type::Int(IntK::U32);
const IO_ERROR: usize = 0;
const FILE_ERROR: usize = 1;
const NET_ERROR: usize = 2;
const FORMAT_ERROR: usize = 3;

pub fn builtin(name: &str) -> Option<Builtin> {
    use Group::*;
    use Mode::{Inout, Let, Sink};
    use SharedResult::*;
    let shared = |group, arity, result| Some(Builtin::Shared(Shared { group, arity, result }));
    let fixed = |params: Vec<(Mode, Type)>, result: Type, fails: Option<usize>| {
        Some(Builtin::Fixed(Fixed { params, result, fails }))
    };
    let file = Type::Handle(HandleK::File);
    let listener = Type::Handle(HandleK::Listener);
    let conn = Type::Handle(HandleK::Conn);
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
        "equal" | "not_equal" => shared(Equatable, 2, Bool),
        "less" | "less_or_equal" | "greater" | "greater_or_equal" => shared(Num, 2, Bool),
        "expect_equal" => shared(IntOrBool, 2, Void),
        "and" | "or" => fixed(vec![(Let, Type::Bool), (Let, Type::Bool)], Type::Bool, None),
        "not" => fixed(vec![(Let, Type::Bool)], Type::Bool, None),
        "print_i64" | "exit" => fixed(vec![(Let, Type::Int(IntK::I64))], Type::Void, None),
        "print_u64" => fixed(vec![(Let, U64)], Type::Void, None),
        "print_bool" | "expect" => fixed(vec![(Let, Type::Bool)], Type::Void, None),
        "print_bytes" => fixed(vec![(Let, bytes())], Type::Void, None),
        "copy_bytes" => fixed(vec![(Inout, bytes()), (Let, U64), (Let, bytes())], U64, Some(FORMAT_ERROR)),
        "write_standard_output" => fixed(vec![(Let, bytes())], U64, Some(IO_ERROR)),
        "file_open_read" | "file_create" => fixed(vec![(Let, bytes())], file, Some(FILE_ERROR)),
        "file_open_under" => fixed(vec![(Let, bytes()), (Let, bytes())], file, Some(FILE_ERROR)),
        "file_size" => fixed(vec![(Inout, file)], U64, Some(FILE_ERROR)),
        "file_read" => fixed(vec![(Inout, file), (Inout, bytes())], U64, Some(FILE_ERROR)),
        "file_write" => fixed(vec![(Inout, file), (Let, bytes())], U64, Some(FILE_ERROR)),
        "file_close" => fixed(vec![(Sink, file)], Type::Void, Some(FILE_ERROR)),
        "tcp_listen" => fixed(
            vec![(Let, Type::Array(4, Rc::new(Type::Int(IntK::U8)))), (Let, Type::Int(IntK::U16)), (Let, U32)],
            listener,
            Some(NET_ERROR),
        ),
        "tcp_accept" => fixed(vec![(Inout, listener)], conn, Some(NET_ERROR)),
        "connection_read" => fixed(vec![(Inout, conn), (Inout, bytes()), (Let, U32)], U64, Some(NET_ERROR)),
        "connection_write" => fixed(vec![(Inout, conn), (Let, bytes()), (Let, U32)], U64, Some(NET_ERROR)),
        "connection_close" => fixed(vec![(Sink, conn), (Let, U32)], Type::Void, Some(NET_ERROR)),
        "connection_abort" => fixed(vec![(Sink, conn)], Type::Void, None),
        "listener_close" => fixed(vec![(Sink, listener)], Type::Void, Some(NET_ERROR)),
        "clock_monotonic_nanoseconds" => fixed(vec![], U64, None),
        "sleep_milliseconds" => fixed(vec![(Let, U32)], Type::Void, None),
        "format_u64" => fixed(vec![(Inout, bytes()), (Let, U64), (Let, U64)], U64, Some(FORMAT_ERROR)),
        "print" => Some(Builtin::Special(Special::Print)),
        "length" => Some(Builtin::Special(Special::Len)),
        "fill" => Some(Builtin::Special(Special::Fill)),
        "bytes_of" => Some(Builtin::Special(Special::BytesOf)),
        "is_some" => Some(Builtin::Special(Special::IsSome)),
        "swap_elements" => Some(Builtin::Special(Special::SwapElems)),
        _ => None,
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
        "equal" | "not_equal" => {
            return format!("`{name}(..., ...)`, where both are the same number type, `bool`, or choice")
        }
        "less" | "less_or_equal" | "greater" | "greater_or_equal" => {
            return format!("`{name}(..., ...)`, where both are the same number type")
        }
        "expect_equal" => return format!("`{name}(got: ..., expected: ...)`, where both are the same integer type or `bool`"),
        "and" | "or" => format!("{name}(bool, bool)`, which returns `bool"),
        "not" => "not(bool)`, which returns `bool".to_string(),
        "print" => "print takes text: string".to_string(),
        "print_i64" => "print_i64 takes value: i64".to_string(),
        "print_u64" => "print_u64 takes value: u64".to_string(),
        "print_bool" => "print_bool takes value: bool".to_string(),
        "print_bytes" => "print_bytes takes bytes: slice of u8".to_string(),
        "exit" => "exit takes code: i64".to_string(),
        "expect" => "expect takes condition: bool".to_string(),
        "length" => "length takes values: array returns u64".to_string(),
        "is_some" => "is_some takes value: optional returns bool".to_string(),
        "swap_elements" => "swap_elements takes inout values: array, first: u64, second: u64".to_string(),
        "copy_bytes" => "copy_bytes takes inout destination: slice of u8, position: u64, source: slice of u8 returns u64 fails format_error".to_string(),
        "bytes_of" => "bytes_of takes text: string".to_string(),
        "fill" => "fill takes value".to_string(),
        "write_standard_output" => "write_standard_output takes bytes: slice of u8 returns u64 fails io_error".to_string(),
        "file_open_read" => "file_open_read takes path: slice of u8 returns file fails file_error".to_string(),
        "file_create" => "file_create takes path: slice of u8 returns file fails file_error".to_string(),
        "file_read" => "file_read takes inout handle: file, inout buffer: slice of u8 returns u64 fails file_error".to_string(),
        "file_write" => "file_write takes inout handle: file, bytes: slice of u8 returns u64 fails file_error".to_string(),
        "file_open_under" => "file_open_under takes root: slice of u8, path: slice of u8 returns file fails file_error".to_string(),
        "file_size" => "file_size takes inout handle: file returns u64 fails file_error".to_string(),
        "file_close" => "file_close takes sink handle: file fails file_error".to_string(),
        "tcp_listen" => "tcp_listen takes address: array 4 of u8, port: u16, backlog: u32 returns listener fails net_error".to_string(),
        "tcp_accept" => "tcp_accept takes inout server: listener returns connection fails net_error".to_string(),
        "connection_read" => "connection_read takes inout peer: connection, inout buffer: slice of u8, timeout_milliseconds: u32 returns u64 fails net_error".to_string(),
        "connection_write" => "connection_write takes inout peer: connection, bytes: slice of u8, timeout_milliseconds: u32 returns u64 fails net_error".to_string(),
        "connection_close" => "connection_close takes sink peer: connection, linger_milliseconds: u32 fails net_error".to_string(),
        "connection_abort" => "connection_abort takes sink peer: connection".to_string(),
        "listener_close" => "listener_close takes sink server: listener fails net_error".to_string(),
        "clock_monotonic_nanoseconds" => "clock_monotonic_nanoseconds returns u64".to_string(),
        "sleep_milliseconds" => "sleep_milliseconds takes milliseconds: u32".to_string(),
        "format_u64" => "format_u64 takes inout buffer: slice of u8, position: u64, value: u64 returns u64 fails format_error".to_string(),
        _ => name.to_string(),
    };
    format!("`{s}`")
}

/// The labels of a built-in's arguments: its parameters' names (SPEC.md
/// sections 6 and 9).
pub fn labels(name: &str) -> Vec<String> {
    let l: &[&str] = match name {
        "negate" | "bit_not" | "not" | "fill" | "is_some" | "print_i64" | "print_u64" | "print_bool" => &["value"],
        "fused_multiply_add" => &["first", "second", "third"],
        "expect_equal" => &["got", "expected"],
        "print" | "bytes_of" => &["text"],
        "print_bytes" | "write_standard_output" => &["bytes"],
        "exit" => &["code"],
        "expect" => &["condition"],
        "length" => &["values"],
        "swap_elements" => &["values", "first", "second"],
        "copy_bytes" => &["destination", "position", "source"],
        "file_open_read" | "file_create" => &["path"],
        "file_read" => &["handle", "buffer"],
        "file_write" => &["handle", "bytes"],
        "file_close" => &["handle"],
        "file_open_under" => &["root", "path"],
        "file_size" => &["handle"],
        "tcp_listen" => &["address", "port", "backlog"],
        "tcp_accept" | "listener_close" => &["server"],
        "connection_read" => &["peer", "buffer", "timeout_milliseconds"],
        "connection_write" => &["peer", "bytes", "timeout_milliseconds"],
        "connection_close" => &["peer", "linger_milliseconds"],
        "connection_abort" => &["peer"],
        "clock_monotonic_nanoseconds" => &[],
        "sleep_milliseconds" => &["milliseconds"],
        "format_u64" => &["buffer", "position", "value"],
        _ => &["left", "right"],
    };
    l.iter().map(|s| s.to_string()).collect()
}

/// The number of parameters of a special built-in.
pub fn special_arity(s: Special) -> usize {
    match s {
        Special::SwapElems => 3,
        Special::Print | Special::Len | Special::Fill | Special::BytesOf | Special::IsSome => 1,
    }
}

/// Words reserved for later and for habits from other languages.
pub fn is_future_word(name: &str) -> bool {
    matches!(
        name,
        "loop" | "until" | "repeat" | "foreach" | "switch" | "case" | "select" | "elif" | "elsif" | "elseif"
    )
}

/// The runtime keeps the short C names of its functions (SPEC.md section 14.2).
pub fn runtime_name(name: &str) -> &str {
    match name {
        "subtract" => "sub",
        "multiply" => "mul",
        "negate" => "neg",
        "divide" => "div",
        "divide_truncate" => "div_trunc",
        "divide_floor" => "div_floor",
        "remainder" => "rem",
        "modulo" => "mod",
        "wrap_subtract" => "wrap_sub",
        "wrap_multiply" => "wrap_mul",
        "bit_exclusive_or" => "bit_xor",
        "shift_left" => "shl",
        "shift_right" => "shr",
        "fused_multiply_add" => "fma",
        "equal" => "eq",
        "not_equal" => "ne",
        "less" => "lt",
        "less_or_equal" => "le",
        "greater" => "gt",
        "greater_or_equal" => "ge",
        "length" => "len",
        "swap_elements" => "swap_elems",
        "expect_equal" => "expect_eq",
        "write_standard_output" => "write_stdout",
        "connection_read" => "conn_read",
        "connection_write" => "conn_write",
        "connection_close" => "conn_close",
        "connection_abort" => "conn_abort",
        "clock_monotonic_nanoseconds" => "clock_mono_ns",
        "sleep_milliseconds" => "sleep_ms",
        _ => name,
    }
}

/// SPEC.md section 6: the operations, which take no labels.
pub fn is_operation(name: &str) -> bool {
    matches!(
        name,
        "add" | "subtract" | "multiply" | "divide" | "divide_truncate" | "divide_floor" | "remainder" | "modulo"
            | "wrap_add" | "wrap_subtract" | "wrap_multiply" | "negate" | "bit_and" | "bit_or" | "bit_exclusive_or"
            | "bit_not" | "shift_left" | "shift_right" | "fused_multiply_add" | "equal" | "not_equal" | "less"
            | "less_or_equal" | "greater" | "greater_or_equal" | "and" | "or" | "not"
    )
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
