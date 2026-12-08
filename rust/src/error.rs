//! Source positions, the single error a compilation can report, and the
//! lookups that report a broken invariant as a compiler bug instead of
//! panicking (MESSAGES.md section 9).

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::panic::Location;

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

/// The error code of a compiler bug.
pub const INTERNAL: &str = "internal_error";

fn template(key: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.key == key)
}

/// Replaces every `${name}` in `text` with its value from `vars`; `None`
/// when a placeholder is unclosed or has no value.
fn fill(text: &str, vars: Vars) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        out.push_str(before);
        let (name, tail) = after.split_once('}')?;
        let value = vars.iter().find(|(n, _)| *n == name)?.1;
        out.push_str(value);
        rest = tail;
    }
    out.push_str(rest);
    Some(out)
}

/// The error code for a template key: `syntax.*` is `syntax_error`, any
/// other key is its code, optionally followed by `.situation`.
fn code_of(key: &str) -> String {
    let base = key.split('.').next().unwrap_or(key);
    if base == "syntax" { "syntax_error".to_string() } else { base.to_string() }
}

impl CompileError {
    /// The error for the MESSAGES.md entry `key`, with its placeholders
    /// filled. A key or placeholder the table lacks is a compiler bug.
    #[track_caller]
    pub fn new(key: &str, pos: Pos, vars: Vars) -> Self {
        let caller = Location::caller();
        let Some(t) = template(key) else {
            return CompileError::bug_at(caller, pos);
        };
        // In a test, `${fn}` in backticks reads "this test" (MESSAGES.md 7).
        let in_test = vars.iter().any(|(n, _)| *n == "in_test");
        let prep = |text: &str| -> String {
            if in_test {
                text.replace("`${fn}`", "this test").replace("${fn}", "this test")
            } else {
                text.to_string()
            }
        };
        match (fill(&prep(t.message), vars), fill(&prep(t.help), vars)) {
            (Some(message), Some(help)) => CompileError { code: code_of(key), path: None, pos, message, help },
            (None, _) | (_, None) => CompileError::bug_at(caller, pos),
        }
    }

    /// A syntax error; for an entry marked `(name)`, a keyword found there
    /// gets the keyword help line instead (MESSAGES.md section 6).
    #[track_caller]
    pub fn syntax(key: &str, pos: Pos, found: &str, found_is_keyword: bool, vars: Vars) -> Self {
        let mut all: Vec<(&str, &str)> = vars.to_vec();
        all.push(("found", found));
        let mut e = CompileError::new(key, pos, &all);
        if found_is_keyword && template(key).is_some_and(|t| t.names) {
            match fill(KEYWORD_HELP, &all) {
                Some(help) => e.help = help,
                None => e = CompileError::bug_at(Location::caller(), pos),
            }
        }
        e
    }

    /// A broken invariant: a bug in the compiler, found by the code that
    /// called this (MESSAGES.md section 9).
    #[track_caller]
    pub fn bug(pos: Pos) -> Self {
        CompileError::bug_at(Location::caller(), pos)
    }

    pub fn bug_at(caller: &Location<'_>, pos: Pos) -> Self {
        CompileError::bug_named(&format!("{}:{}", caller.file(), caller.line()), pos)
    }

    /// A compiler bug found at `place` in the compiler's own source.
    pub fn bug_named(place: &str, pos: Pos) -> Self {
        let text = |t: &str| t.replace("${where}", place);
        let (message, help) = match template(INTERNAL) {
            Some(t) => (text(t.message), text(t.help)),
            None => (format!("The compiler found a bug in itself, at `{place}`."), String::new()),
        };
        CompileError { code: INTERNAL.to_string(), path: None, pos, message, help }
    }

    pub fn is_bug(&self) -> bool {
        self.code == INTERNAL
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

/// An index into a table the compiler built itself: out of range is a
/// compiler bug, reported where the lookup was written.
pub trait At<T> {
    fn at(&self, index: usize) -> Result<&T>;
    fn at_mut(&mut self, index: usize) -> Result<&mut T>;
}

impl<T> At<T> for [T] {
    #[track_caller]
    fn at(&self, index: usize) -> Result<&T> {
        let caller = Location::caller();
        self.get(index).ok_or_else(|| CompileError::bug_at(caller, Pos::START))
    }

    #[track_caller]
    fn at_mut(&mut self, index: usize) -> Result<&mut T> {
        let caller = Location::caller();
        self.get_mut(index).ok_or_else(|| CompileError::bug_at(caller, Pos::START))
    }
}

/// A key the compiler put in a map itself: missing is a compiler bug.
pub trait Lookup<K, V> {
    fn lookup(&self, key: &K) -> Result<&V>;
}

impl<K: Eq + Hash, V> Lookup<K, V> for HashMap<K, V> {
    #[track_caller]
    fn lookup(&self, key: &K) -> Result<&V> {
        let caller = Location::caller();
        self.get(key).ok_or_else(|| CompileError::bug_at(caller, Pos::START))
    }
}

/// `U+` and at least four uppercase hex digits.
pub fn code_point(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

/// Lowercase hex without leading zeros.
pub fn hex(c: char) -> String {
    format!("{:x}", c as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_placeholders() {
        let e = CompileError::new("literal_overflow", Pos { line: 2, col: 5 }, &[("text", "99")]);
        assert_eq!(e.code, "literal_overflow");
        assert_eq!(e.pos, Pos { line: 2, col: 5 });
        assert!(e.message.contains("`99`"), "{}", e.message);
        assert!(!e.message.contains("${"));
    }

    #[test]
    fn syntax_keys_share_one_code() {
        let e = CompileError::syntax("syntax.fn_name", Pos::START, "`while`", true, &[]);
        assert_eq!(e.code, "syntax_error");
        // `syntax.fn_name` is marked (name): a keyword gets the keyword help.
        assert!(e.help.contains("is a keyword"), "{}", e.help);
    }

    #[test]
    fn a_missing_template_or_value_is_a_bug_not_a_panic() {
        let e = CompileError::new("no_such_entry", Pos::START, &[]);
        assert!(e.is_bug());
        assert!(e.message.contains("src/error.rs:"), "{}", e.message);
        let e = CompileError::new("literal_overflow", Pos::START, &[]);
        assert!(e.is_bug());
    }

    #[test]
    fn lookups_report_bugs() {
        let v = [1, 2, 3];
        assert_eq!(v.at(1).ok(), Some(&2));
        assert!(v.at(3).is_err_and(|e| e.is_bug()));
        let m: HashMap<u8, u8> = HashMap::from([(1, 2)]);
        assert_eq!(m.lookup(&1).ok(), Some(&2));
        assert!(m.lookup(&2).is_err_and(|e| e.is_bug()));
    }

    #[test]
    fn fill_rejects_unclosed_and_unknown_placeholders() {
        assert_eq!(fill("a ${x} b", &[("x", "1")]).as_deref(), Some("a 1 b"));
        assert_eq!(fill("a ${x b", &[("x", "1")]), None);
        assert_eq!(fill("a ${y}", &[("x", "1")]), None);
        assert_eq!(fill("no placeholders", &[]).as_deref(), Some("no placeholders"));
    }

    #[test]
    fn display_is_two_lines() {
        let mut e = CompileError::new("literal_overflow", Pos { line: 3, col: 7 }, &[("text", "1")]);
        assert_eq!(e.to_string().lines().count(), 2);
        assert!(e.to_string().starts_with("error: literal_overflow at 3:7: "));
        e.path = Some("src/a.motl".to_string());
        assert!(e.to_string().starts_with("error: literal_overflow at src/a.motl:3:7: "));
    }
}
