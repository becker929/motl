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
#[derive(Clone, Debug)]
pub struct CompileError {
    pub code: String,
    /// The file, relative to the package directory, for a package.
    pub path: Option<String>,
    pub pos: Pos,
    pub message: String,
    pub help: String,
}

/// Placeholder values for a template: `("name", value)`.
pub type Vars<'a> = &'a [(&'a str, &'a str)];

fn template(key: &str) -> &'static Template {
    TEMPLATES
        .iter()
        .find(|t| t.key == key)
        .unwrap_or_else(|| panic!("no message template `{key}`"))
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
fn code_of(key: &str) -> String {
    let base = key.split('.').next().unwrap_or(key);
    if base == "syntax" { "syntax_error".to_string() } else { base.to_string() }
}

impl CompileError {
    /// The error for the MESSAGES.md entry `key`, with its placeholders filled.
    pub fn new(key: &str, pos: Pos, vars: Vars) -> Self {
        let t = template(key);
        // In a test, `${fn}` in backticks reads "this test" (MESSAGES.md 7).
        let in_test = vars.iter().any(|(n, _)| *n == "in_test");
        let prep = |text: &str| -> String {
            if in_test {
                text.replace("`${fn}`", "this test").replace("${fn}", "this test")
            } else {
                text.to_string()
            }
        };
        CompileError {
            code: code_of(key),
            path: None,
            pos,
            message: fill(&prep(t.message), vars),
            help: fill(&prep(t.help), vars),
        }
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
        let path = self.path.as_ref().map_or(String::new(), |p| format!("{p}:"));
        write!(
            f,
            "error: {} at {path}{}:{}: {}\n  help: {}",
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
