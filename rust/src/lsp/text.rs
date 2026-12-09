//! Positions and file names, in MotL's terms and in the protocol's.
//!
//! MotL counts lines from 1 and columns in code points from 1 (SPEC.md
//! section 2). The protocol counts both from 0, and columns in UTF-16
//! code units. MotL source is printable ASCII, where the two columns agree;
//! a line with other characters has an error at the first of them, and the
//! conversion still counts it right.

use std::path::{Path, PathBuf};

use crate::error::Pos;
use crate::lexer::{Token, TokenKind};

/// Line `n` of a text, counting from 0, without its newline.
fn line(text: &str, n: u64) -> &str {
    usize::try_from(n).ok().and_then(|n| text.split('\n').nth(n)).unwrap_or_default()
}

/// The protocol's (line, character) for a MotL position.
pub fn to_lsp(text: &str, pos: Pos) -> (u64, u64) {
    let n = u64::from(pos.line.saturating_sub(1));
    let before = usize::try_from(pos.col.saturating_sub(1)).unwrap_or(usize::MAX);
    let chars = line(text, n).chars();
    let units: usize = chars.clone().take(before).map(char::len_utf16).sum();
    // a column past the end of the line: its newline, or the end of the file
    let past = before.saturating_sub(chars.count());
    (n, u64::try_from(units.saturating_add(past)).unwrap_or(u64::MAX))
}

/// The MotL position for the protocol's (line, character).
pub fn from_lsp(text: &str, n: u64, character: u64) -> Pos {
    let mut units = 0u64;
    let mut col = 1u32;
    for c in line(text, n).chars() {
        if units >= character {
            break;
        }
        units = units.saturating_add(u64::try_from(c.len_utf16()).unwrap_or(1));
        col = col.saturating_add(1);
    }
    let past = u32::try_from(character.saturating_sub(units)).unwrap_or(u32::MAX);
    Pos { line: u32::try_from(n.saturating_add(1)).unwrap_or(u32::MAX), col: col.saturating_add(past) }
}

/// The byte offset of the protocol's (line, character): within the line,
/// and within the text.
pub fn offset(text: &str, n: u64, character: u64) -> usize {
    let mut start = 0usize;
    let mut lines = text.split_inclusive('\n');
    for _ in 0..n {
        match lines.next() {
            Some(l) => start = start.saturating_add(l.len()),
            None => return text.len(),
        }
    }
    let mut units = 0u64;
    let mut at = start;
    for c in text.get(start..).unwrap_or_default().chars() {
        if units >= character || c == '\n' {
            break;
        }
        units = units.saturating_add(u64::try_from(c.len_utf16()).unwrap_or(1));
        at = at.saturating_add(c.len_utf8());
    }
    at
}

/// Where the protocol's whole text ends.
pub fn end_of_text(text: &str) -> (u64, u64) {
    let lines = text.split('\n').count().saturating_sub(1);
    let last = text.rsplit('\n').next().unwrap_or_default();
    let units: usize = last.chars().map(char::len_utf16).sum();
    (u64::try_from(lines).unwrap_or(u64::MAX), u64::try_from(units).unwrap_or(u64::MAX))
}

/// The tokens of a text, up to its first lexing error.
pub fn tokens(text: &str) -> Vec<Token> {
    crate::lexer::lex(&crate::source::text(text)).0
}

fn length(t: &Token) -> u32 {
    u32::try_from(t.text.chars().count()).unwrap_or(u32::MAX)
}

/// The name under the cursor: the identifier, or `failure`, that holds
/// it, or that ends just before it.
pub fn name_at(text: &str, at: Pos) -> Option<Token> {
    let is_name = |t: &Token| matches!(t.kind, TokenKind::Ident(_) | TokenKind::Keyword("failure"));
    let on_line = tokens(text).into_iter().filter(|t| t.pos.line == at.line && is_name(t));
    let mut ending = None;
    for t in on_line {
        let end = t.pos.col.saturating_add(length(&t));
        if t.pos.col <= at.col && at.col < end {
            return Some(t);
        }
        if end == at.col {
            ending = Some(t);
        }
    }
    ending
}

/// How many columns an error at `at` covers: the token there, or the
/// word or run of spaces there, or one character.
pub fn error_width(text: &str, at: Pos) -> u32 {
    if let Some(t) = tokens(text).iter().find(|t| t.pos == at && !t.text.is_empty()) {
        return length(t);
    }
    let rest: Vec<char> = line(text, u64::from(at.line.saturating_sub(1)))
        .chars()
        .skip(usize::try_from(at.col.saturating_sub(1)).unwrap_or(usize::MAX))
        .collect();
    let word = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
    let run = match rest.first() {
        Some(c) if word(c) => rest.iter().take_while(|c| word(c)).count(),
        Some(' ') => rest.iter().take_while(|c| **c == ' ').count(),
        Some(_) | None => 1,
    };
    u32::try_from(run).unwrap_or(1)
}

/// The path of a `file:` URI.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // an authority, such as `localhost`, before the path
    let path = if rest.starts_with('/') { rest.to_string() } else { format!("/{}", rest.split_once('/')?.1) };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let hex = |k: usize| bytes.get(k).and_then(|&h| char::from(h).to_digit(16));
        match (b, hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push(u8::try_from(high * 16 + low).unwrap_or(b'?'));
                i += 3;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok().map(PathBuf::from)
}

/// The `file:` URI of a path.
pub fn path_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_utf16_units() {
        let text = "ab\nx\u{e9}\u{1f600}y\n";
        assert_eq!(to_lsp(text, Pos { line: 1, col: 1 }), (0, 0));
        assert_eq!(to_lsp(text, Pos { line: 2, col: 3 }), (1, 2));
        assert_eq!(to_lsp(text, Pos { line: 2, col: 4 }), (1, 4), "past a character outside the BMP");
        assert_eq!(to_lsp(text, Pos { line: 2, col: 5 }), (1, 5));
        assert_eq!(to_lsp(text, Pos { line: 2, col: 6 }), (1, 6), "the newline");
        assert_eq!(from_lsp(text, 1, 4), Pos { line: 2, col: 4 });
        assert_eq!(from_lsp(text, 1, 5), Pos { line: 2, col: 5 });
        assert_eq!(from_lsp(text, 0, 9), Pos { line: 1, col: 10 }, "past the end of the line");
        assert_eq!(from_lsp(text, 7, 0), Pos { line: 8, col: 1 }, "past the end of the text");
        for col in 1..=6 {
            let pos = Pos { line: 2, col };
            let (n, c) = to_lsp(text, pos);
            if col != 4 {
                assert_eq!(from_lsp(text, n, c), pos);
            }
        }
    }

    #[test]
    fn offsets_of_positions() {
        let text = "ab\nx\u{e9}\u{1f600}y\n";
        assert_eq!(offset(text, 0, 0), 0);
        assert_eq!(offset(text, 0, 9), 2, "the end of the line");
        assert_eq!(offset(text, 1, 2), 6, "after a 2-byte character");
        assert_eq!(offset(text, 1, 4), 10, "after a 4-byte character");
        assert_eq!(offset(text, 1, 3), 10, "inside a surrogate pair: the character after");
        assert_eq!(offset(text, 2, 0), text.len());
        assert_eq!(offset(text, 9, 9), text.len());
    }

    #[test]
    fn the_end_of_a_text() {
        assert_eq!(end_of_text(""), (0, 0));
        assert_eq!(end_of_text("ab\n"), (1, 0));
        assert_eq!(end_of_text("ab\ncd"), (1, 2));
    }

    #[test]
    fn finds_the_name_under_the_cursor() {
        let text = "function main\n print_i64(value: count);\nend function\n";
        let at = |col| name_at(text, Pos { line: 2, col }).map(|t| t.text);
        assert_eq!(at(2).as_deref(), Some("print_i64"));
        assert_eq!(at(10).as_deref(), Some("print_i64"));
        assert_eq!(at(11).as_deref(), Some("print_i64"), "just after it");
        assert_eq!(at(12).as_deref(), Some("value"));
        assert_eq!(at(17).as_deref(), Some("value"), "the `:` after a name");
        assert_eq!(at(19).as_deref(), Some("count"));
        assert_eq!(at(1), None);
        assert!(name_at(text, Pos { line: 9, col: 1 }).is_none());
    }

    #[test]
    fn errors_cover_their_token() {
        let text = "function main\n let x: i64 = count + 1;\nend function  \n";
        assert_eq!(error_width(text, Pos { line: 1, col: 1 }), 8);
        assert_eq!(error_width(text, Pos { line: 2, col: 21 }), 1, "an operator the lexer stopped at");
        assert_eq!(error_width(text, Pos { line: 3, col: 13 }), 2, "trailing spaces");
        assert_eq!(error_width(text, Pos { line: 9, col: 1 }), 1);
    }

    #[test]
    fn file_uris() {
        assert_eq!(uri_path("file:///tmp/a%20b/main.motl"), Some(PathBuf::from("/tmp/a b/main.motl")));
        assert_eq!(uri_path("file://localhost/tmp/x.motl"), Some(PathBuf::from("/tmp/x.motl")));
        assert_eq!(uri_path("untitled:Untitled-1"), None);
        assert_eq!(uri_path("file:///bad%zz"), Some(PathBuf::from("/bad%zz")));
        assert_eq!(path_uri(Path::new("/tmp/a b/é.motl")), "file:///tmp/a%20b/%C3%A9.motl");
        assert_eq!(uri_path(&path_uri(Path::new("/tmp/a b/é.motl"))), Some(PathBuf::from("/tmp/a b/é.motl")));
    }
}
