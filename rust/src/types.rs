//! MotL types (SPEC.md section 5).

use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IntK {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntK {
    pub fn name(self) -> &'static str {
        match self {
            IntK::I8 => "i8",
            IntK::I16 => "i16",
            IntK::I32 => "i32",
            IntK::I64 => "i64",
            IntK::U8 => "u8",
            IntK::U16 => "u16",
            IntK::U32 => "u32",
            IntK::U64 => "u64",
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, IntK::I8 | IntK::I16 | IntK::I32 | IntK::I64)
    }
    pub fn bits(self) -> u32 {
        match self {
            IntK::I8 | IntK::U8 => 8,
            IntK::I16 | IntK::U16 => 16,
            IntK::I32 | IntK::U32 => 32,
            IntK::I64 | IntK::U64 => 64,
        }
    }
    pub fn min_value(self) -> i128 {
        if self.signed() {
            -(1i128 << (self.bits() - 1))
        } else {
            0
        }
    }
    pub fn max_value(self) -> i128 {
        if self.signed() {
            (1i128 << (self.bits() - 1)) - 1
        } else {
            (1i128 << self.bits()) - 1
        }
    }
    pub fn c_name(self) -> &'static str {
        match self {
            IntK::I8 => "int8_t",
            IntK::I16 => "int16_t",
            IntK::I32 => "int32_t",
            IntK::I64 => "int64_t",
            IntK::U8 => "uint8_t",
            IntK::U16 => "uint16_t",
            IntK::U32 => "uint32_t",
            IntK::U64 => "uint64_t",
        }
    }
    /// Lossless widening (SPEC.md section 5.1).
    pub fn widens_to(self, to: IntK) -> bool {
        if self == to {
            return true;
        }
        match (self.signed(), to.signed()) {
            (true, true) | (false, false) => to.bits() > self.bits(),
            (false, true) => to.bits() > self.bits(),
            (true, false) => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandleK {
    File,
    /// Several open files, each in a numbered place (SPEC.md section 9.2).
    FileTable,
    Listener,
    Conn,
    /// Memory reserved at run time (SPEC.md section 9.6).
    Region,
    /// An audio device (SPEC.md section 9.8).
    Audio,
    /// MIDI input (SPEC.md section 9.9).
    Midi,
}

impl HandleK {
    pub fn name(self) -> &'static str {
        match self {
            HandleK::File => "file",
            HandleK::FileTable => "file_table",
            HandleK::Listener => "listener",
            HandleK::Conn => "connection",
            HandleK::Region => "region",
            HandleK::Audio => "audio",
            HandleK::Midi => "midi",
        }
    }
    pub fn c_name(self) -> &'static str {
        match self {
            HandleK::File => "motl_file",
            HandleK::FileTable => "motl_file_table",
            HandleK::Listener => "motl_listener",
            HandleK::Conn => "motl_conn",
            HandleK::Region => "motl_region",
            HandleK::Audio => "motl_audio",
            HandleK::Midi => "motl_midi",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int(IntK),
    F32,
    F64,
    Bool,
    Array(u64, Rc<Type>),
    Slice(Rc<Type>),
    Optional(Rc<Type>),
    /// A struct, by its index in the program's struct table.
    Struct(usize),
    /// An enum, by its index in the program's enum table.
    Enum(usize),
    /// A number type (SPEC.md section 5.3), by its index in the program's
    /// number table, with its base.
    Number(usize, IntK),
    Handle(HandleK),
    /// `queue of T`, a handle that carries messages of type T between
    /// threads (SPEC.md section 9.7).
    Queue(Rc<Type>),
    /// `table of T` (SPEC.md section 9.10)
    Table(Rc<Type>),
    /// `list of T`, a list that grows in a region's memory (SPEC.md
    /// section 9.11): neither a value nor a handle.
    List(Rc<Type>),
    Void,
    /// A string literal.
    Str,
    /// An integer literal that has no type yet.
    IntLit,
    /// A float literal that has no type yet.
    FloatLit,
    /// `none` where no optional is expected.
    NoneLit,
    /// `fill(...)` where no array is expected.
    FillLit,
    /// The type of something already reported as an error: compatible with
    /// everything, so it causes no follow-on errors.
    Unknown,
}

impl Type {
    /// An integer type, or a number type (SPEC.md section 5.3).
    pub fn is_int(&self) -> bool {
        matches!(self, Type::Int(_) | Type::Number(..))
    }
    pub fn is_number_type(&self) -> bool {
        matches!(self, Type::Number(..))
    }
    /// The type a number type stands for in C and at run time: its base.
    /// Every other type is itself, with number types inside it replaced.
    pub fn plain(&self) -> Type {
        match self {
            Type::Number(_, k) => Type::Int(*k),
            Type::Array(n, e) => Type::Array(*n, Rc::new(e.plain())),
            Type::Slice(e) => Type::Slice(Rc::new(e.plain())),
            Type::Optional(e) => Type::Optional(Rc::new(e.plain())),
            Type::Queue(e) => Type::Queue(Rc::new(e.plain())),
            Type::Table(e) => Type::Table(Rc::new(e.plain())),
            Type::List(e) => Type::List(Rc::new(e.plain())),
            other @ (Type::Int(_)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Struct(_)
            | Type::Enum(_)
            | Type::Handle(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown) => other.clone(),
        }
    }
    pub fn is_float(&self) -> bool {
        matches!(self, Type::F32 | Type::F64)
    }
    pub fn is_num(&self) -> bool {
        self.is_int() || self.is_float()
    }
    pub fn is_handle(&self) -> bool {
        matches!(self, Type::Handle(_) | Type::Queue(_) | Type::Table(_))
    }
    pub fn int(&self) -> Option<IntK> {
        match self {
            Type::Int(k) | Type::Number(_, k) => Some(*k),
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
            | Type::Unknown => None,
        }
    }
    pub fn unknown(&self) -> bool {
        matches!(self, Type::Unknown)
    }
    pub fn array_elem(&self) -> Option<&Type> {
        match self {
            Type::Array(_, e) | Type::Slice(e) => Some(e),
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
            | Type::List(_)
            | Type::Void
            | Type::Str
            | Type::IntLit
            | Type::FloatLit
            | Type::NoneLit
            | Type::FillLit
            | Type::Unknown => None,
        }
    }

    /// The element type of a slice.
    pub fn slice_elem(&self) -> Option<&Type> {
        match self {
            Type::Slice(e) => Some(e),
            Type::Int(_) | Type::Number(..)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Array(..)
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
            | Type::Unknown => None,
        }
    }

    /// Whether a value of this type may be given where `to` is declared.
    pub fn widens_to(&self, to: &Type) -> bool {
        if self == to || self.unknown() || to.unknown() {
            return true;
        }
        match (self, to) {
            (Type::Int(a), Type::Int(b)) => a.widens_to(*b),
            (Type::F32, Type::F64) => true,
            _ => false,
        }
    }

    /// The width in bits of a number type.
    pub fn bits(&self) -> Option<u32> {
        match self {
            Type::Int(k) | Type::Number(_, k) => Some(k.bits()),
            Type::F32 => Some(32),
            Type::F64 => Some(64),
            Type::Bool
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
            | Type::Unknown => None,
        }
    }

    /// The suffix the runtime uses for this number type: `i64`, `f32`.
    pub fn suffix(&self) -> &'static str {
        match self {
            Type::Int(k) | Type::Number(_, k) => k.name(),
            Type::F32 => "f32",
            Type::F64 => "f64",
            Type::Bool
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
            | Type::Unknown => "",
        }
    }
}

/// A built-in type name.
pub fn builtin_type(name: &str) -> Option<Type> {
    Some(match name {
        "i8" => Type::Int(IntK::I8),
        "i16" => Type::Int(IntK::I16),
        "i32" => Type::Int(IntK::I32),
        "i64" => Type::Int(IntK::I64),
        "u8" => Type::Int(IntK::U8),
        "u16" => Type::Int(IntK::U16),
        "u32" => Type::Int(IntK::U32),
        "u64" => Type::Int(IntK::U64),
        "f32" => Type::F32,
        "f64" => Type::F64,
        "bool" => Type::Bool,
        "file" => Type::Handle(HandleK::File),
        "file_table" => Type::Handle(HandleK::FileTable),
        "listener" => Type::Handle(HandleK::Listener),
        "connection" => Type::Handle(HandleK::Conn),
        "region" => Type::Handle(HandleK::Region),
        "audio" => Type::Handle(HandleK::Audio),
        "midi" => Type::Handle(HandleK::Midi),
        "midi_message" => Type::Struct(MIDI_MESSAGE),
        "io_error" => Type::Enum(0),
        "file_error" => Type::Enum(1),
        "net_error" => Type::Enum(2),
        "format_error" => Type::Enum(3),
        "argument_error" => Type::Enum(4),
        "memory_error" => Type::Enum(5),
        "queue_error" => Type::Enum(6),
        "input_error" => Type::Enum(7),
        "audio_error" => Type::Enum(8),
        "midi_error" => Type::Enum(9),
        "path_kind" => Type::Enum(PATH_KIND),
        _ => return None,
    })
}

/// The built-in type names (SPEC.md section 7.1), reserved.
pub const BUILTIN_TYPE_NAMES: &[&str] = &[
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "str", "file", "file_table", "listener", "connection",
    "region", "audio", "midi", "midi_message", "io_error", "file_error", "net_error", "format_error", "argument_error",
    "memory_error", "queue_error", "input_error", "audio_error", "midi_error", "path_kind",
];

/// A built-in struct: its name, its C type in the runtime, and its fields.
pub type BuiltinStruct = (&'static str, &'static str, &'static [(&'static str, IntK)]);

/// The built-in structs (SPEC.md section 5), in struct-table order: they
/// take the first indices of the struct table, as the built-in error
/// choices take the first of the enum table.
pub const BUILTIN_STRUCTS: &[BuiltinStruct] =
    &[("midi_message", "motl_midi_message", &[("status", IntK::U8), ("first", IntK::U8), ("second", IntK::U8)])];

/// `midi_message`'s index in the struct table (SPEC.md section 9.9).
pub const MIDI_MESSAGE: usize = 0;

/// `path_kind`'s index in the enum table (SPEC.md section 9.2).
pub const PATH_KIND: usize = 10;

/// The built-in choices, in enum-table order: the error choices (SPEC.md
/// section 9.4), then `path_kind` (section 9.2).
pub const BUILTIN_ENUMS: &[(&str, &[&str])] = &[
    ("io_error", &["broken_pipe", "no_space", "io", "unexpected"]),
    (
        "file_error",
        &[
            "not_found",
            "permission_denied",
            "already_exists",
            "is_directory",
            "not_directory",
            "no_space",
            "too_many_open",
            "bad_path",
            "is_link",
            "not_regular",
            "no_room",
            "io",
            "unexpected",
        ],
    ),
    (
        "net_error",
        &[
            "address_in_use",
            "address_unavailable",
            "permission_denied",
            "connection_reset",
            "timed_out",
            "too_many_open",
            "unexpected",
        ],
    ),
    ("format_error", &["no_room"]),
    ("argument_error", &["missing", "no_room"]),
    ("memory_error", &["no_memory", "no_room"]),
    ("queue_error", &["full"]),
    ("input_error", &["timed_out", "io", "unexpected"]),
    ("audio_error", &["no_device", "bad_format", "bad_block", "disconnected", "cannot_write", "unexpected"]),
    ("midi_error", &["bad_name", "unavailable", "unexpected"]),
    ("path_kind", &["file", "folder", "missing"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_ranges() {
        assert_eq!((IntK::I8.min_value(), IntK::I8.max_value()), (-128, 127));
        assert_eq!((IntK::U16.min_value(), IntK::U16.max_value()), (0, 65535));
        assert_eq!(IntK::U64.max_value(), i128::from(u64::MAX));
        assert_eq!(IntK::I64.min_value(), i128::from(i64::MIN));
    }

    #[test]
    fn widening_is_lossless_only() {
        assert!(IntK::U8.widens_to(IntK::I16));
        assert!(IntK::U8.widens_to(IntK::U64));
        assert!(!IntK::U8.widens_to(IntK::I8));
        assert!(!IntK::I8.widens_to(IntK::U64));
        assert!(Type::F32.widens_to(&Type::F64));
        assert!(!Type::F64.widens_to(&Type::F32));
        assert!(Type::Unknown.widens_to(&Type::Bool), "an error type causes no more errors");
    }

    #[test]
    fn built_in_names() {
        assert_eq!(builtin_type("u32"), Some(Type::Int(IntK::U32)));
        assert_eq!(builtin_type("file_error"), Some(Type::Enum(1)));
        assert_eq!(builtin_type("str"), None, "reserved, but not a type");
        assert_eq!(builtin_type("midi_message"), Some(Type::Struct(MIDI_MESSAGE)));
        assert!(BUILTIN_STRUCTS.get(MIDI_MESSAGE).is_some_and(|s| s.0 == "midi_message"));
        for (name, _) in BUILTIN_ENUMS {
            assert!(BUILTIN_TYPE_NAMES.contains(name), "{name}");
            assert!(matches!(builtin_type(name), Some(Type::Enum(e)) if BUILTIN_ENUMS.get(e).is_some_and(|x| x.0 == *name)));
        }
        assert_eq!(Type::Slice(Rc::new(Type::Bool)).slice_elem(), Some(&Type::Bool));
        assert_eq!(Type::Array(2, Rc::new(Type::Bool)).slice_elem(), None);
        assert_eq!(Type::Int(IntK::I16).suffix(), "i16");
        assert_eq!(Type::Bool.bits(), None);
    }
}
