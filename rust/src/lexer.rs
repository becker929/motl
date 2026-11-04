//! The lexer (SPEC.md section 3). Each pattern is a hand-written matcher
//! that behaves like the spec's regular expression; when none matches, the
//! error situations follow MESSAGES.md section 5.

use crate::error::{code_point, hex, CompileError, Pos, Result};
use crate::source::{fails_nfc, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Fn,
    Let,
    Var,
    If,
    Else,
    While,
    Return,
    True,
    False,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Punct {
    DotDot,
    Underscore,
    Assign,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semicolon,
    Dot,
    Question,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// An integer literal; `None` when it exceeds the i64 range.
    Int(Option<i64>),
    Float,
    Str(String),
    Ident(String),
    Keyword(Keyword),
    Punct(Punct),
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub pos: Pos,
    /// The token's source text (empty for `Eof`).
    pub text: String,
}

/// `[A-Za-z0-9_]`, the class every lookahead uses.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn keyword(word: &str) -> Option<Keyword> {
    Some(match word {
        "fn" => Keyword::Fn,
        "let" => Keyword::Let,
        "var" => Keyword::Var,
        "if" => Keyword::If,
        "else" => Keyword::Else,
        "while" => Keyword::While,
        "return" => Keyword::Return,
        "true" => Keyword::True,
        "false" => Keyword::False,
        _ => return None,
    })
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
        self.chars[start..end].iter().collect()
    }

    /// `0|[1-9][0-9]*` at `i`.
    fn decimal(&self, i: usize) -> Option<usize> {
        match self.at(i)? {
            '0' => Some(i + 1),
            '1'..='9' => Some(self.run(i + 1, |c| c.is_ascii_digit())),
            _ => None,
        }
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
    fn int(&self, i: usize) -> Option<(usize, Option<i64>)> {
        let prefixed = |prefix: char, radix: u32| -> Option<(usize, u32, usize)> {
            if self.at(i) == Some('0') && self.at(i + 1) == Some(prefix) {
                let digits = |c: char| c.is_digit(radix) && !c.is_ascii_uppercase();
                let end = self.run(i + 2, digits);
                if end > i + 2 {
                    return Some((i + 2, radix, end));
                }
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

    fn value(&self, start: usize, end: usize, radix: u32) -> Option<i64> {
        let mut value: i64 = 0;
        for &c in &self.chars[start..end] {
            let digit = c.to_digit(radix)? as i64;
            value = value.checked_mul(radix as i64)?.checked_add(digit)?;
        }
        Some(value)
    }

    /// `ident`: a run of 2 to 31 of `[A-Za-z0-9_]`, all lowercase, that
    /// starts with a letter, has no `__` and does not end with `_`.
    fn ident(&self, i: usize) -> Option<usize> {
        let end = self.run(i, is_word);
        let word = &self.chars[i..end];
        let ok = (2..=31).contains(&word.len())
            && word[0].is_ascii_lowercase()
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
        if let Some(mark) = value.chars().find(|&c| fails_nfc(c)) {
            return fail("bad_string.not_nfc", &[("U", &code_point(mark))]);
        }
        Ok((j + 1, value))
    }

    /// The escape after a backslash at `j`: its value and the index after it.
    fn escape(&self, j: usize, pos: Pos) -> Result<(char, usize)> {
        let fail = |key: &str, vars: &[(&str, &str)]| Err(CompileError::new(key, pos, vars));
        let c = self.at(j).expect("the caller saw a printable character");
        match c {
            'n' => return Ok(('\n', j + 1)),
            't' => return Ok(('\t', j + 1)),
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
            0xd800..=0xdfff => "bad_string.escape_surrogate",
            0x110000.. => "bad_string.escape_too_big",
            _ => {
                let c = char::from_u32(value).expect("a valid code point");
                return Ok((c, end + 1));
            }
        };
        let c = char::from_u32(value).map(String::from).unwrap_or_default();
        fail(key, &[("hex", hex), ("c", &c)])
    }

    fn punct(&self, i: usize) -> Option<(usize, Punct)> {
        let c = self.at(i)?;
        let next = self.at(i + 1);
        let p = match c {
            '.' if next == Some('.') => return Some((i + 2, Punct::DotDot)),
            '_' if next.is_some_and(is_word) => return None,
            '_' => Punct::Underscore,
            '=' if next == Some('=') => return None,
            '=' => Punct::Assign,
            '(' => Punct::LParen,
            ')' => Punct::RParen,
            '[' => Punct::LBracket,
            ']' => Punct::RBracket,
            '{' => Punct::LBrace,
            '}' => Punct::RBrace,
            ',' => Punct::Comma,
            ':' => Punct::Colon,
            ';' => Punct::Semicolon,
            '.' => Punct::Dot,
            '?' => Punct::Question,
            _ => return None,
        };
        Some((i + 1, p))
    }

    /// The error when no pattern matches at `i` (SPEC.md section 3's table,
    /// then the situations of MESSAGES.md section 5).
    fn no_match(&self, i: usize, pos: Pos) -> CompileError {
        let c = self.chars[i];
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
            '\'' => simple("ascii_operator.quote"),
            '#' => simple("ascii_operator.hash"),
            '@' | '$' | '\\' | '`' => simple("ascii_operator.other"),
            '0'..='9' => self.bad_number(i, pos),
            c if c.is_ascii_alphabetic() || c == '_' => self.bad_identifier(i, pos),
            '"' => unreachable!("strings report their own errors"),
            _ => CompileError::new("illegal_character.control", pos, &[("U", &code_point(c))]),
        }
    }

    fn bad_number(&self, i: usize, pos: Pos) -> CompileError {
        let end = self.run(i, |c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        let run = self.text(i, end);
        let lower = run.to_ascii_lowercase();
        let bytes = run.as_bytes();
        let starts = |p: &str| run.starts_with(p);
        let key = if bytes[0] == b'0' && bytes.get(1).is_some_and(u8::is_ascii_digit) {
            "bad_number.leading_zero"
        } else if starts("0X") || starts("0O") || starts("0B") {
            "bad_number.uppercase_prefix"
        } else if starts("0x") && lower.len() > 2 && lower[2..].bytes().all(|b| b.is_ascii_hexdigit()) {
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
            &[("run", &run), ("lower", &lower), ("stripped", stripped), ("before", before)],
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

/// Splits the source into tokens, ending with `Eof` at the end position.
pub fn lex(source: &Source) -> Result<Vec<Token>> {
    let lexer = Lexer { chars: &source.chars };
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < source.chars.len() {
        let pos = source.pos(i);
        let c = source.chars[i];
        if c == ' ' || c == '\n' {
            i += 1;
            continue;
        }
        if c == '/' && lexer.at(i + 1) == Some('/') {
            i = lexer.run(i + 2, |c| ('\x20'..='\x7e').contains(&c));
            continue;
        }
        let (end, kind) = if let Some(end) = lexer.float(i) {
            (end, TokenKind::Float)
        } else if let Some((end, value)) = lexer.int(i) {
            (end, TokenKind::Int(value))
        } else if let Some(end) = lexer.ident(i) {
            let word = lexer.text(i, end);
            let kind = match keyword(&word) {
                Some(k) => TokenKind::Keyword(k),
                None => TokenKind::Ident(word),
            };
            (end, kind)
        } else if c == '"' {
            let (end, value) = lexer.string(i, pos)?;
            (end, TokenKind::Str(value))
        } else if let Some((end, p)) = lexer.punct(i) {
            (end, TokenKind::Punct(p))
        } else {
            return Err(lexer.no_match(i, pos));
        };
        tokens.push(Token { kind, pos, text: lexer.text(i, end) });
        i = end;
    }
    tokens.push(Token { kind: TokenKind::Eof, pos: source.end_pos(), text: String::new() });
    Ok(tokens)
}
