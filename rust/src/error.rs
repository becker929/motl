//! Source positions and the single error a compilation can report.

use std::fmt;

use crate::messages::{Template, KEYWORD_HELP, TEMPLATES};

/// A 1-based line and column; the column counts code points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub const START: Pos = Pos { line: 1, col: 1 };
}

/// The first error found; the compiler stops there (SPEC.md section 1).
#[derive(Debug)]
pub struct CompileError {
    pub code: &'static str,
    pub pos: Pos,
    pub message: String,
    pub help: String,
}

/// Placeholder values for a template: `("name", value)`.
pub type Vars<'a> = &'a [(&'a str, &'a str)];

fn template(key: &str) -> &'static Template {
    TEMPLATES.iter().find(|t| t.key == key).unwrap_or_else(|| panic!("no message template `{key}`"))
}

/// Replaces every `${name}` in `text` with its value from `vars`.
fn fill(text: &str, vars: Vars) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find('}').expect("placeholder is closed");
        let name = &after[..end];
        let value = vars
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no value for placeholder `{name}`"))
            .1;
        out.push_str(value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The error code for a template key: `syntax.*` is `syntax_error`, any
/// other key is its code, optionally followed by `.situation`.
fn code_of(key: &str) -> &'static str {
    const CODES: &[&str] = &[
        "not_utf8", "not_nfc", "bad_whitespace", "illegal_character", "ascii_operator",
        "bad_number", "bad_identifier", "bad_string", "syntax_error", "literal_overflow",
        "unknown_type", "reserved_name", "duplicate_function", "shadowing", "unknown_name",
        "unused_variable", "var_never_assigned", "not_assignable", "wrong_arity",
        "type_mismatch", "void_value", "unused_result", "unreachable_code", "missing_return",
        "missing_main", "bad_main", "recursion",
    ];
    let base = key.split('.').next().unwrap_or(key);
    let base = if base == "syntax" { "syntax_error" } else { base };
    CODES.iter().find(|c| **c == base).copied().unwrap_or_else(|| panic!("unknown code in `{key}`"))
}

impl CompileError {
    /// The error for the MESSAGES.md entry `key`, with its placeholders filled.
    pub fn new(key: &str, pos: Pos, vars: Vars) -> Self {
        let t = template(key);
        CompileError { code: code_of(key), pos, message: fill(t.message, vars), help: fill(t.help, vars) }
    }

    /// A syntax error; for an entry marked `(name)`, a keyword found there
    /// gets the keyword help line instead (MESSAGES.md section 6).
    pub fn syntax(key: &str, pos: Pos, found: &str, found_is_keyword: bool, vars: Vars) -> Self {
        let mut all: Vec<(&str, &str)> = vars.to_vec();
        all.push(("found", found));
        let mut e = CompileError::new(key, pos, &all);
        if found_is_keyword && template(key).names {
            e.help = fill(KEYWORD_HELP, &all);
        }
        e
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "error: {} at {}:{}: {}\n  help: {}",
            self.code, self.pos.line, self.pos.col, self.message, self.help
        )
    }
}

pub type Result<T> = std::result::Result<T, CompileError>;

/// `U+` and at least four uppercase hex digits.
pub fn code_point(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

/// Lowercase hex without leading zeros.
pub fn hex(c: char) -> String {
    format!("{:x}", c as u32)
}
