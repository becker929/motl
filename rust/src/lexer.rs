//! The lexer (SPEC.md section 3). Each pattern is a hand-written matcher
//! that behaves like the spec's regular expression; when none matches, the
//! error situations follow MESSAGES.md section 5.

use crate::error::{code_point, hex, CompileError, Pos, Result};
use crate::nfc::first_change;
use crate::source::Source;

pub const KEYWORDS: &[&str] = &[
    "function", "takes", "returns", "fails", "let", "mutable", "set", "to", "if", "then", "else", "while", "do",
    "for", "in", "match", "when", "end", "break", "continue", "return", "fail", "true", "false", "none", "some",
    "public", "use", "struct", "choice", "constant", "view", "edit", "sink", "test", "convert", "truncate", "bitcast",
    "array", "slice", "optional", "of", "at", "from", "until", "otherwise", "failure", "else_if", "make", "as",
    "with", "realtime", "together", "queue", "recurses", "number", "is", "table", "list",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Punct {
    Underscore,
    Assign,
    LParen,
    RParen,
    Comma,
    Colon,
    Semicolon,
    Dot,
}

/// SPEC.md section 3, spacing: no space between `a` and `b`.
pub fn no_space(a: &TokenKind, b: &TokenKind) -> bool {
    use Punct::*;
    // `points at 0 .place` keeps its space: `0.place` would lex as a number
    if matches!((a, b), (TokenKind::Int(_), TokenKind::Punct(Dot))) {
        return false;
    }
    matches!(b, TokenKind::Punct(Comma | Semicolon | Colon | RParen | Dot))
        || matches!(a, TokenKind::Punct(LParen | Dot))
        || (matches!(b, TokenKind::Punct(LParen)) && matches!(a, TokenKind::Ident(_) | TokenKind::Keyword("array")))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// An integer literal; `None` when it exceeds the u64 range.
    Int(Option<u64>),
    Float,
    Str(String),
    /// A character literal, `'0'`: one byte.
    Char(u8),
    Ident(String),
    Keyword(&'static str),
    Punct(Punct),
    Eof,
    /// The first lexing error: the parser reports it when it gets here,
    /// unless it finds a syntax error earlier.
    Error,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub pos: Pos,
    /// The token's source text (empty for `Eof`).
    pub text: String,
    /// Code point offsets of the token in the source.
    pub start: usize,
    pub end: usize,
}

/// `[A-Za-z0-9_]`, the class every lookahead uses.
/// Digits per group: 3 for decimal and octal, 4 for hex and binary.
fn group_size(radix: u32) -> usize {
    if radix == 10 || radix == 8 { 3 } else { 4 }
}

/// The stored form of a number token: its digits grouped from the right
/// (SPEC.md section 3). A float's fraction is never grouped, so any `_` in
/// it goes.
pub fn grouped(text: &str) -> String {
    let (prefix, rest, radix) = match text.get(..2) {
        Some("0x") => ("0x", text.get(2..).unwrap_or_default(), 16),
        Some("0o") => ("0o", text.get(2..).unwrap_or_default(), 8),
        Some("0b") => ("0b", text.get(2..).unwrap_or_default(), 2),
        _ => ("", text, 10),
    };
    let (whole, fraction) = match rest.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (rest, None),
    };
    let digits: Vec<char> = whole.chars().filter(|&c| c != '_').collect();
    let size = group_size(radix);
    let mut out = String::from(prefix);
    for (k, c) in digits.iter().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(size) {
            out.push('_');
        }
        out.push(*c);
    }
    if let Some(f) = fraction {
        out.push('.');
        out.extend(f.chars().filter(|&c| c != '_'));
    }
    out
}

/// Whether `text` is an integer or float written without grouping.
fn plain_number(text: &str) -> bool {
    let all = |rest: &str, ok: fn(&u8) -> bool| !rest.is_empty() && rest.as_bytes().iter().all(ok);
    if let Some(rest) = text.strip_prefix("0x") {
        return all(rest, |b| b.is_ascii_digit() || (b'a'..=b'f').contains(b));
    }
    if let Some(rest) = text.strip_prefix("0o") {
        return all(rest, |b| (b'0'..=b'7').contains(b));
    }
    if let Some(rest) = text.strip_prefix("0b") {
        return all(rest, |b| *b == b'0' || *b == b'1');
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    all(whole, u8::is_ascii_digit) && all(fraction, u8::is_ascii_digit) && (whole == "0" || !whole.starts_with('0'))
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn keyword(word: &str) -> Option<&'static str> {
    KEYWORDS.iter().find(|k| **k == word).copied()
}

struct Lexer<'a> {
    chars: &'a [char],
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    /// Index just past a run of characters satisfying `pred`, starting at `i`.
    fn run(&self, mut i: usize, pred: impl Fn(char) -> bool) -> usize {
        while self.at(i).is_some_and(&pred) {
            i += 1;
        }
        i
    }

    fn text(&self, start: usize, end: usize) -> String {
        self.chars.get(start..end).unwrap_or_default().iter().collect()
    }

    /// `0|[1-9][0-9]*` at `i`, its digits grouped by threes or not at all.
    fn decimal(&self, i: usize) -> Option<usize> {
        match self.at(i)? {
            '0' => Some(i + 1),
            '1'..='9' => self.digits(i, |c| c.is_ascii_digit(), 3),
            _ => None,
        }
    }

    /// Digits at `i`: a plain run, or groups joined by `_`, every group but
    /// the first exactly `group` long and the first 1 to `group` long
    /// (SPEC.md section 3). The end index, or `None` if there are none.
    fn digits(&self, i: usize, digit: impl Fn(char) -> bool, group: usize) -> Option<usize> {
        let first = self.run(i, &digit);
        if first == i {
            return None;
        }
        if self.at(first) != Some('_') {
            return Some(first);
        }
        if first - i > group {
            return None;
        }
        let mut j = first;
        while self.at(j) == Some('_') {
            let end = self.run(j + 1, &digit);
            if end - (j + 1) != group {
                return None;
            }
            j = end;
        }
        Some(j)
    }

    /// `float`: `(?:0|[1-9][0-9]*)\.[0-9]+(?![A-Za-z0-9_.])`.
    fn float(&self, i: usize) -> Option<usize> {
        let j = self.decimal(i)?;
        if self.at(j) != Some('.') || !self.at(j + 1).is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
        let end = self.run(j + 1, |c| c.is_ascii_digit());
        match self.at(end) {
            Some(c) if is_word(c) || c == '.' => None,
            _ => Some(end),
        }
    }

    /// `int`; returns the end index and the value (`None` on overflow).
    fn int(&self, i: usize) -> Option<(usize, Option<u64>)> {
        let prefixed = |prefix: char, radix: u32| -> Option<(usize, u32, usize)> {
            if self.at(i) == Some('0') && self.at(i + 1) == Some(prefix) {
                let digit = |c: char| c.is_digit(radix) && !c.is_ascii_uppercase();
                let end = self.digits(i + 2, digit, group_size(radix))?;
                return Some((i + 2, radix, end));
            }
            None
        };
        let candidates = [
            prefixed('x', 16),
            prefixed('o', 8),
            prefixed('b', 2),
            self.decimal(i).map(|end| (i, 10, end)),
        ];
        for (start, radix, end) in candidates.into_iter().flatten() {
            let blocked = match self.at(end) {
                Some(c) if is_word(c) => true,
                Some('.') => self.at(end + 1) != Some('.'),
                _ => false,
            };
            if !blocked {
                return Some((end, self.value(start, end, radix)));
            }
        }
        None
    }

    fn value(&self, start: usize, end: usize, radix: u32) -> Option<u64> {
        let mut value: u64 = 0;
        for &c in self.chars.get(start..end)?.iter().filter(|&&c| c != '_') {
            let digit = u64::from(c.to_digit(radix)?);
            value = value.checked_mul(u64::from(radix))?.checked_add(digit)?;
        }
        Some(value)
    }

    /// `ident`: a run of 2 to 31 of `[A-Za-z0-9_]`, all lowercase, that
    /// starts with a letter, has no `__` and does not end with `_`.
    fn ident(&self, i: usize) -> Option<usize> {
        let end = self.run(i, is_word);
        let word = self.chars.get(i..end)?;
        let ok = (2..=31).contains(&word.len())
            && word.first().is_some_and(char::is_ascii_lowercase)
            && !word.iter().any(char::is_ascii_uppercase)
            && word.last() != Some(&'_')
            && !word.windows(2).any(|w| w == ['_', '_']);
        ok.then_some(end)
    }

    /// `string` at the `"` at `i`: the end index and the decoded value, or
    /// the first problem found scanning left to right.
    fn string(&self, i: usize, pos: Pos) -> Result<(usize, String)> {
        let fail = |key: &str, vars: &[(&str, &str)]| Err(CompileError::new(key, pos, vars));
        let mut value = String::new();
        let mut j = i + 1;
        loop {
            match self.at(j) {
                None | Some('\n') => return fail("bad_string.unclosed", &[]),
                Some('"') => break,
                // A backslash before anything but printable ASCII is not an
                // error itself: the character after it gets its own entry.
                Some('\\') if !self.at(j + 1).is_some_and(|c| (' '..='~').contains(&c)) => j += 1,
                Some('\\') => {
                    let (c, next) = self.escape(j + 1, pos)?;
                    value.push(c);
                    j = next;
                }
                Some(c) if c as u32 >= 0x80 => {
                    return fail("bad_string.non_ascii", &[("c", &c.to_string()), ("hex", &hex(c))])
                }
                Some('\t') => return fail("bad_string.tab", &[]),
                Some(c) if (c as u32) < 0x20 || c == '\x7f' => {
                    return fail("bad_string.control", &[("U", &code_point(c)), ("hex", &hex(c))])
                }
                Some(c) => {
                    value.push(c);
                    j += 1;
                }
            }
        }
        let decoded: Vec<char> = value.chars().collect();
        if let Some(i) = first_change(&decoded) {
            // The first combining mark at or after the first difference.
            let mark = decoded.iter().skip(i).find(|&&c| crate::nfc::ccc(c as u32) != 0).or(decoded.get(i));
            let shown = mark.map(|&c| code_point(c)).unwrap_or_default();
            return fail("bad_string.not_nfc", &[("U", &shown)]);
        }
        Ok((j + 1, value))
    }

    /// A character literal at the `'` at `i`: one printable ASCII character
    /// other than `'` and `\`, or one escape of an ASCII character
    /// (SPEC.md section 3). Its end index and byte.
    fn character(&self, i: usize, pos: Pos) -> Result<(usize, u8)> {
        let fail = |key: &str, vars: &[(&str, &str)]| Err(CompileError::new(key, pos, vars));
        let (c, next) = match self.at(i + 1) {
            None | Some('\n') | Some('\'') => return fail("bad_char.empty", &[]),
            Some('\\') if self.at(i + 2) == Some('\'') => ('\'', i + 3),
            Some('\\') if self.at(i + 2) == Some('"') => return fail("bad_char.escape_double_quote", &[]),
            Some('\\') if self.at(i + 2).is_some_and(|c| (' '..='~').contains(&c)) => self.escape(i + 2, pos)?,
            Some(c) if (' '..='~').contains(&c) && c != '\\' => (c, i + 2),
            Some(c) if c as u32 >= 0x80 => {
                return fail("bad_char.non_ascii", &[("c", &c.to_string()), ("hex", &hex(c))])
            }
            Some(c) => return fail("bad_char.control", &[("U", &code_point(c)), ("hex", &hex(c))]),
        };
        if self.at(next) != Some('\'') {
            return fail("bad_char.unclosed", &[]);
        }
        let Ok(byte) = u8::try_from(c as u32).map_err(|_| ()).and_then(|b| if b < 0x80 { Ok(b) } else { Err(()) }) else {
            return fail("bad_char.non_ascii", &[("c", &c.to_string()), ("hex", &hex(c))]);
        };
        Ok((next + 1, byte))
    }

    /// The escape after a backslash at `j`: its value and the index after it.
    fn escape(&self, j: usize, pos: Pos) -> Result<(char, usize)> {
        let fail = |key: &str, vars: &[(&str, &str)]| Err(CompileError::new(key, pos, vars));
        let Some(c) = self.at(j) else {
            // The caller saw a printable character here.
            return Err(CompileError::bug(pos));
        };
        match c {
            'n' => return Ok(('\n', j + 1)),
            't' => return Ok(('\t', j + 1)),
            'r' => return Ok(('\r', j + 1)),
            '\\' => return Ok(('\\', j + 1)),
            '"' => return Ok(('"', j + 1)),
            'u' => {}
            _ => return fail("bad_string.unknown_escape", &[("c", &c.to_string())]),
        }
        if self.at(j + 1) != Some('{') {
            return fail("bad_string.escape_no_brace", &[]);
        }
        let start = j + 2;
        let end = self.run(start, |c| c.is_ascii_hexdigit());
        if end == start || self.at(end) != Some('}') {
            return fail("bad_string.escape_no_digits", &[]);
        }
        let digits = self.text(start, end);
        let lower = digits.to_ascii_lowercase();
        if digits != lower {
            return fail("bad_string.escape_uppercase", &[("digits", &digits), ("lower", &lower)]);
        }
        let trimmed = lower.trim_start_matches('0');
        let hex = if trimmed.is_empty() { "0" } else { trimmed };
        if hex != lower {
            return fail("bad_string.escape_leading_zero", &[("digits", &digits), ("hex", hex)]);
        }
        let value = if hex.len() > 6 { u32::MAX } else { u32::from_str_radix(hex, 16).unwrap_or(u32::MAX) };
        let key = match value {
            0x22 => "bad_string.escape_quote",
            0x5c => "bad_string.escape_backslash",
            0x20..=0x7e => "bad_string.escape_printable",
            0x9 => "bad_string.escape_tab",
            0xa => "bad_string.escape_newline",
            0xd => "bad_string.escape_return",
            0xd800..=0xdfff => "bad_string.escape_surrogate",
            0x110000.. => "bad_string.escape_too_big",
            _ => {
                return match char::from_u32(value) {
                    Some(c) => Ok((c, end + 1)),
                    // Every other value up to 0x10ffff is a code point.
                    None => Err(CompileError::bug(pos)),
                };
            }
        };
        let c = char::from_u32(value).map(String::from).unwrap_or_default();
        fail(key, &[("hex", hex), ("c", &c)])
    }

    fn punct(&self, i: usize) -> Option<(usize, Punct)> {
        let c = self.at(i)?;
        let next = self.at(i + 1);
        let p = match c {
            '.' if next == Some('.') => return None,
            '_' if next.is_some_and(is_word) => return None,
            '_' => Punct::Underscore,
            '=' if next == Some('=') => return None,
            '=' => Punct::Assign,
            '(' => Punct::LParen,
            ')' => Punct::RParen,
            ',' => Punct::Comma,
            ':' => Punct::Colon,
            ';' => Punct::Semicolon,
            '.' => Punct::Dot,
            _ => return None,
        };
        Some((i + 1, p))
    }

    /// The error when no pattern matches at `i` (SPEC.md section 3's table,
    /// then the situations of MESSAGES.md section 5).
    fn no_match(&self, i: usize, pos: Pos) -> CompileError {
        let Some(c) = self.at(i) else { return CompileError::bug(pos) };
        let ch = c.to_string();
        let simple = |key: &str| CompileError::new(key, pos, &[("ch", &ch)]);
        match c {
            '\t' => simple("bad_whitespace.tab"),
            '\r' => simple("bad_whitespace.carriage_return"),
            c if c as u32 >= 0x80 => CompileError::new(
                "illegal_character.non_ascii",
                pos,
                &[("U", &code_point(c)), ("hex", &hex(c))],
            ),
            c if !('\x20'..='\x7e').contains(&c) && c != '\n' => {
                CompileError::new("illegal_character.control", pos, &[("U", &code_point(c))])
            }
            '+' => simple("ascii_operator.plus"),
            '-' => simple("ascii_operator.minus"),
            '*' => simple("ascii_operator.star"),
            '/' => simple("ascii_operator.slash"),
            '%' => simple("ascii_operator.percent"),
            '<' => simple("ascii_operator.less"),
            '>' => simple("ascii_operator.greater"),
            '=' => simple("ascii_operator.equal_equal"),
            '!' => simple("ascii_operator.bang"),
            '&' => simple("ascii_operator.ampersand"),
            '|' => simple("ascii_operator.bar"),
            '^' | '~' => simple("ascii_operator.bits"),
            // Character literals report their own errors.
            '\'' => CompileError::bug(pos),
            '#' => simple("ascii_operator.hash"),
            '@' | '$' | '\\' | '`' => simple("ascii_operator.other"),
            '[' | ']' => simple("ascii_operator.bracket"),
            '{' | '}' => simple("ascii_operator.brace"),
            '?' => simple("ascii_operator.question"),
            '.' => simple("ascii_operator.dot_dot"),
            '0'..='9' => self.bad_number(i, pos),
            c if c.is_ascii_alphabetic() || c == '_' => self.bad_identifier(i, pos),
            // Strings report their own errors.
            '"' => CompileError::bug(pos),
            _ => CompileError::new("illegal_character.control", pos, &[("U", &code_point(c))]),
        }
    }

    fn bad_number(&self, i: usize, pos: Pos) -> CompileError {
        let end = self.run(i, |c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        let run = self.text(i, end);
        let lower = run.to_ascii_lowercase();
        let bytes = run.as_bytes();
        let starts = |p: &str| run.starts_with(p);
        let hex_digits = |rest: &str| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_hexdigit());
        let key = if run.contains('_') && plain_number(&run.replace('_', "")) {
            "bad_number.grouping"
        } else if bytes.first() == Some(&b'0') && bytes.get(1).is_some_and(u8::is_ascii_digit) {
            "bad_number.leading_zero"
        } else if starts("0X") || starts("0O") || starts("0B") {
            "bad_number.uppercase_prefix"
        } else if starts("0x") && lower.strip_prefix("0x").is_some_and(hex_digits) {
            "bad_number.uppercase_hex"
        } else if starts("0x") {
            "bad_number.hex"
        } else if starts("0o") {
            "bad_number.octal"
        } else if starts("0b") {
            "bad_number.binary"
        } else if run.contains('.') {
            "bad_number.decimal_point"
        } else {
            "bad_number.letters"
        };
        let stripped = run.trim_start_matches('0');
        let stripped = if stripped.is_empty() { "0" } else { stripped };
        let before = run.split('.').next().unwrap_or("");
        CompileError::new(
            key,
            pos,
            &[("run", &run), ("lower", &lower), ("stripped", stripped), ("before", before), ("grouped", &grouped(&run))],
        )
    }

    fn bad_identifier(&self, i: usize, pos: Pos) -> CompileError {
        let end = self.run(i, |c| c.is_ascii_alphanumeric() || c == '_');
        let run = self.text(i, end);
        let len = run.chars().count();
        let key = if run.chars().any(|c| c.is_ascii_uppercase()) {
            "bad_identifier.uppercase"
        } else if run.starts_with('_') && run.chars().any(|c| c.is_ascii_alphanumeric()) {
            "bad_identifier.leading_underscore"
        } else if run.chars().all(|c| c == '_') {
            "bad_identifier.underscores"
        } else if len == 1 {
            "bad_identifier.too_short"
        } else if len > 31 {
            "bad_identifier.too_long"
        } else if run.contains("__") {
            "bad_identifier.double_underscore"
        } else {
            "bad_identifier.trailing_underscore"
        };
        let trimmed = run.trim_matches('_');
        let mut collapsed = String::new();
        for c in trimmed.chars() {
            if !(c == '_' && collapsed.ends_with('_')) {
                collapsed.push(c);
            }
        }
        CompileError::new(
            key,
            pos,
            &[
                ("run", &run),
                ("lower", &run.to_ascii_lowercase()),
                ("trimmed", trimmed),
                ("collapsed", &collapsed),
                ("len", &len.to_string()),
            ],
        )
    }
}

/// A comment, for `motlc fmt`: the index of the token after it, its line,
/// and its text.
pub struct Comment {
    pub before: usize,
    pub line: u32,
    pub text: String,
}

/// Splits the source into tokens, ending with `Eof` at the end position,
/// or with an `Error` token at the first lexing error.
pub fn lex(source: &Source) -> (Vec<Token>, Option<CompileError>) {
    let mut comments = Vec::new();
    lex_keeping_comments(source, &mut comments)
}

/// [`lex`], and the comments it skipped.
pub fn lex_keeping_comments(source: &Source, comments: &mut Vec<Comment>) -> (Vec<Token>, Option<CompileError>) {
    let lexer = Lexer { chars: &source.chars };
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    let error = |tokens: &mut Vec<Token>, pos: Pos, i: usize, e: CompileError| {
        tokens.push(Token { kind: TokenKind::Error, pos, text: String::new(), start: i, end: i });
        (std::mem::take(tokens), Some(e))
    };
    while let Some(&c) = source.chars.get(i) {
        let pos = source.pos(i);
        if c == ' ' || c == '\n' {
            i += 1;
            continue;
        }
        if c == '/' && lexer.at(i + 1) == Some('/') {
            let end = lexer.run(i + 2, |c| ('\x20'..='\x7e').contains(&c));
            comments.push(Comment { before: tokens.len(), line: pos.line, text: lexer.text(i, end) });
            i = end;
            continue;
        }
        let result = if let Some(end) = lexer.float(i) {
            Ok((end, TokenKind::Float))
        } else if let Some((end, value)) = lexer.int(i) {
            Ok((end, TokenKind::Int(value)))
        } else if let Some(end) = lexer.ident(i) {
            let word = lexer.text(i, end);
            let kind = match keyword(&word) {
                Some(k) => TokenKind::Keyword(k),
                None => TokenKind::Ident(word),
            };
            Ok((end, kind))
        } else if c == '"' {
            lexer.string(i, pos).map(|(end, value)| (end, TokenKind::Str(value)))
        } else if c == '\'' {
            lexer.character(i, pos).map(|(end, value)| (end, TokenKind::Char(value)))
        } else if let Some((end, p)) = lexer.punct(i) {
            Ok((end, TokenKind::Punct(p)))
        } else {
            Err(lexer.no_match(i, pos))
        };
        match result {
            Ok((end, kind)) => {
                tokens.push(Token { kind, pos, text: lexer.text(i, end), start: i, end });
                i = end;
            }
            Err(e) => return error(&mut tokens, pos, i, e),
        }
    }
    let n = source.chars.len();
    tokens.push(Token { kind: TokenKind::Eof, pos: source.end_pos(), text: String::new(), start: n, end: n });
    (tokens, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<TokenKind> {
        let source = crate::source::load(text.as_bytes()).expect("a valid file");
        let (tokens, error) = lex(&source);
        assert!(error.is_none(), "{error:?}");
        tokens.into_iter().map(|t| t.kind).collect()
    }

    fn error(text: &str) -> (String, u32, u32) {
        let source = crate::source::load(text.as_bytes()).expect("a valid file");
        let (tokens, error) = lex(&source);
        assert_eq!(tokens.last().map(|t| &t.kind), Some(&TokenKind::Error));
        let e = error.expect("a lexing error");
        (e.code, e.pos.line, e.pos.col)
    }

    #[test]
    fn words_numbers_and_marks() {
        use TokenKind::*;
        assert_eq!(
            kinds("let count: u8 = 0x1f; // note\n"),
            vec![
                Keyword("let"),
                Ident("count".to_string()),
                Punct(super::Punct::Colon),
                Ident("u8".to_string()),
                Punct(super::Punct::Assign),
                Int(Some(31)),
                Punct(super::Punct::Semicolon),
                Eof
            ]
        );
        assert_eq!(kinds("0b101 0o17 1.5 7\n"), vec![Int(Some(5)), Int(Some(15)), Float, Int(Some(7)), Eof]);
        assert_eq!(kinds("1_000 0xdead_beef 0b1_0101 12_345.5\n"), vec![Int(Some(1000)), Int(Some(0xdead_beef)), Int(Some(21)), Float, Eof]);
        assert_eq!(super::grouped("1000000"), "1_000_000");
        assert_eq!(super::grouped("0x1f"), "0x1f");
        assert_eq!(super::grouped("0b10101"), "0b1_0101");
        assert_eq!(super::grouped("12345.678"), "12_345.678");
        assert_eq!(super::grouped("999"), "999");
        assert_eq!(super::grouped("0.000_01"), "0.00001");
        assert_eq!(super::grouped("1000_0.5_0"), "10_000.50");
        assert_eq!(kinds("18446744073709551616\n"), vec![Int(None), Eof], "past u64 is kept for literal_overflow");
        assert_eq!(kinds("_ values from 0 to 2\n").len(), 7);
    }

    #[test]
    fn strings_decode_their_escapes() {
        assert_eq!(kinds("\"a\\n\\t\\\\\\\"\\u{e9}\"\n"), vec![TokenKind::Str("a\n\t\\\"é".to_string()), TokenKind::Eof]);
    }

    #[test]
    fn each_bad_character_has_its_own_error() {
        assert_eq!(error("ab\tcd\n"), ("bad_whitespace".to_string(), 1, 3));
        assert_eq!(error("a\n"), ("bad_identifier".to_string(), 1, 1));
        assert_eq!(error("xx + yy\n"), ("ascii_operator".to_string(), 1, 4));
        assert_eq!(error("let xy = 007;\n"), ("bad_number".to_string(), 1, 10));
        assert_eq!(error("Count\n"), ("bad_identifier".to_string(), 1, 1));
        assert_eq!(error("é\n"), ("illegal_character".to_string(), 1, 1));
        assert_eq!(error("\"\\u{D800}\"\n"), ("bad_string".to_string(), 1, 1));
        assert_eq!(error("\"\\u{d800}\"\n"), ("bad_string".to_string(), 1, 1));
        assert_eq!(error("\"open\n"), ("bad_string".to_string(), 1, 1));
        assert_eq!(error("ok \"\\q\"\n"), ("bad_string".to_string(), 1, 4));
    }

    #[test]
    fn spacing_follows_the_stored_form() {
        use super::Punct::*;
        assert!(no_space(&TokenKind::Ident("a".to_string()), &TokenKind::Punct(Comma)));
        assert!(no_space(&TokenKind::Ident("print".to_string()), &TokenKind::Punct(LParen)));
        assert!(no_space(&TokenKind::Keyword("array"), &TokenKind::Punct(LParen)));
        assert!(!no_space(&TokenKind::Keyword("if"), &TokenKind::Punct(LParen)));
    }
}
