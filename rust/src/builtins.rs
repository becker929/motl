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
            Group::Equatable => "a number, bool or enum",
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
    "add", "sub", "mul", "neg", "div", "div_trunc", "div_floor", "rem", "mod", "wrap_add", "wrap_sub", "wrap_mul",
    "bit_and", "bit_or", "bit_xor", "bit_not", "shl", "shr", "fma", "eq", "ne", "lt", "le", "gt", "ge", "and", "or",
    "not", "len", "fill", "bytes_of", "is_some", "swap_elems", "copy_bytes", "print", "print_i64", "print_u64",
    "print_bool", "print_bytes", "exit", "expect", "expect_eq", "write_stdout", "file_open_read", "file_create",
    "file_open_under", "file_size", "file_read", "file_write", "file_close", "tcp_listen", "tcp_accept", "conn_read",
    "conn_write", "conn_close", "conn_abort", "listener_close", "clock_mono_ns", "sleep_ms", "format_u64",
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
        "add" | "sub" | "mul" => shared(Num, 2, Same),
        "neg" => shared(SignedOrFloat, 1, Same),
        "div" => shared(Float, 2, Same),
        "div_trunc" | "div_floor" | "rem" | "mod" | "wrap_add" | "wrap_sub" | "wrap_mul" => shared(Int, 2, Same),
        "bit_and" | "bit_or" | "bit_xor" | "shl" | "shr" => shared(Uint, 2, Same),
        "bit_not" => shared(Uint, 1, Same),
        "fma" => shared(Float, 3, Same),
        "eq" | "ne" => shared(Equatable, 2, Bool),
        "lt" | "le" | "gt" | "ge" => shared(Num, 2, Bool),
        "expect_eq" => shared(IntOrBool, 2, Void),
        "and" | "or" => fixed(vec![(Let, Type::Bool), (Let, Type::Bool)], Type::Bool, None),
        "not" => fixed(vec![(Let, Type::Bool)], Type::Bool, None),
        "print_i64" | "exit" => fixed(vec![(Let, Type::Int(IntK::I64))], Type::Void, None),
        "print_u64" => fixed(vec![(Let, U64)], Type::Void, None),
        "print_bool" | "expect" => fixed(vec![(Let, Type::Bool)], Type::Void, None),
        "print_bytes" => fixed(vec![(Let, bytes())], Type::Void, None),
        "copy_bytes" => fixed(vec![(Inout, bytes()), (Let, U64), (Let, bytes())], U64, Some(FORMAT_ERROR)),
        "write_stdout" => fixed(vec![(Let, bytes())], U64, Some(IO_ERROR)),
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
        "conn_read" => fixed(vec![(Inout, conn), (Inout, bytes()), (Let, U32)], U64, Some(NET_ERROR)),
        "conn_write" => fixed(vec![(Inout, conn), (Let, bytes()), (Let, U32)], U64, Some(NET_ERROR)),
        "conn_close" => fixed(vec![(Sink, conn), (Let, U32)], Type::Void, Some(NET_ERROR)),
        "conn_abort" => fixed(vec![(Sink, conn)], Type::Void, None),
        "listener_close" => fixed(vec![(Sink, listener)], Type::Void, Some(NET_ERROR)),
        "clock_mono_ns" => fixed(vec![], U64, None),
        "sleep_ms" => fixed(vec![(Let, U32)], Type::Void, None),
        "format_u64" => fixed(vec![(Inout, bytes()), (Let, U64), (Let, U64)], U64, Some(FORMAT_ERROR)),
        "print" => Some(Builtin::Special(Special::Print)),
        "len" => Some(Builtin::Special(Special::Len)),
        "fill" => Some(Builtin::Special(Special::Fill)),
        "bytes_of" => Some(Builtin::Special(Special::BytesOf)),
        "is_some" => Some(Builtin::Special(Special::IsSome)),
        "swap_elems" => Some(Builtin::Special(Special::SwapElems)),
        _ => None,
    }
}

/// `${signature}` for a built-in (MESSAGES.md section 3), in backticks
/// unless it is a phrase.
pub fn signature(name: &str) -> String {
    let s = match name {
        "add" | "sub" | "mul" => return format!("`{name}(aa, bb)`, where both are the same number type"),
        "wrap_add" | "wrap_sub" | "wrap_mul" | "div_trunc" | "div_floor" | "rem" | "mod" => {
            return format!("`{name}(aa, bb)`, where both are the same integer type")
        }
        "div" => return format!("`{name}(aa, bb)`, where both are the same float type"),
        "neg" => return format!("`{name}(aa)`, where it is a signed integer or a float"),
        "bit_and" | "bit_or" | "bit_xor" | "shl" | "shr" => {
            return format!("`{name}(aa, bb)`, where both are the same unsigned type")
        }
        "bit_not" => return format!("`{name}(aa)`, where it is an unsigned type"),
        "fma" => return format!("`{name}(aa, bb, cc)`, where all three are the same float type"),
        "eq" | "ne" => return format!("`{name}(aa, bb)`, where both are the same number type, `bool`, or enum"),
        "lt" | "le" | "gt" | "ge" => return format!("`{name}(aa, bb)`, where both are the same number type"),
        "expect_eq" => return format!("`{name}(got, expected)`, where both are the same integer type or `bool`"),
        "and" | "or" => format!("{name}(bool, bool): bool"),
        "not" => "not(bool): bool".to_string(),
        "print" => "print(string)".to_string(),
        "print_i64" => "print_i64(i64)".to_string(),
        "print_u64" => "print_u64(u64)".to_string(),
        "print_bool" => "print_bool(bool)".to_string(),
        "print_bytes" => "print_bytes([]u8)".to_string(),
        "exit" => "exit(i64)".to_string(),
        "expect" => "expect(bool)".to_string(),
        "len" => "len(array): u64".to_string(),
        "is_some" => "is_some(optional): bool".to_string(),
        "swap_elems" => "swap_elems(inout array, u64, u64)".to_string(),
        "copy_bytes" => "copy_bytes(inout dst: []u8, pos: u64, src: []u8): u64 fails format_error".to_string(),
        "bytes_of" => "bytes_of(\"text\")".to_string(),
        "fill" => "fill(value)".to_string(),
        "write_stdout" => "write_stdout(bytes: []u8): u64 fails io_error".to_string(),
        "file_open_read" => "file_open_read(path: []u8): file fails file_error".to_string(),
        "file_create" => "file_create(path: []u8): file fails file_error".to_string(),
        "file_open_under" => "file_open_under(root: []u8, path: []u8): file fails file_error".to_string(),
        "file_size" => "file_size(inout handle: file): u64 fails file_error".to_string(),
        "file_read" => "file_read(inout handle: file, inout buf: []u8): u64 fails file_error".to_string(),
        "file_write" => "file_write(inout handle: file, bytes: []u8): u64 fails file_error".to_string(),
        "file_close" => "file_close(sink handle: file) fails file_error".to_string(),
        "tcp_listen" => "tcp_listen(address: [4]u8, port: u16, backlog: u32): listener fails net_error".to_string(),
        "tcp_accept" => "tcp_accept(inout server: listener): conn fails net_error".to_string(),
        "conn_read" => "conn_read(inout peer: conn, inout buf: []u8, timeout_ms: u32): u64 fails net_error".to_string(),
        "conn_write" => "conn_write(inout peer: conn, bytes: []u8, timeout_ms: u32): u64 fails net_error".to_string(),
        "conn_close" => "conn_close(sink peer: conn, linger_ms: u32) fails net_error".to_string(),
        "conn_abort" => "conn_abort(sink peer: conn)".to_string(),
        "listener_close" => "listener_close(sink server: listener) fails net_error".to_string(),
        "clock_mono_ns" => "clock_mono_ns(): u64".to_string(),
        "sleep_ms" => "sleep_ms(ms: u32)".to_string(),
        "format_u64" => "format_u64(inout buf: []u8, pos: u64, value: u64): u64 fails format_error".to_string(),
        _ => name.to_string(),
    };
    format!("`{s}`")
}

/// The number of parameters of a special built-in.
pub fn special_arity(s: Special) -> usize {
    match s {
        Special::SwapElems => 3,
        _ => 1,
    }
}

/// Words reserved for later and for habits from other languages.
pub fn is_future_word(name: &str) -> bool {
    matches!(
        name,
        "loop" | "do" | "until" | "repeat" | "foreach" | "switch" | "case" | "select" | "elif" | "elsif" | "elseif"
    )
}
