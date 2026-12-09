//! File checks (SPEC.md section 2) and the decoded source text.

use crate::error::{CompileError, Pos, Result};

/// Source text as code points, with the position of each one.
pub struct Source {
    pub chars: Vec<char>,
    pub positions: Vec<Pos>,
}

impl Source {
    /// The position of the last character, or 1:1 for an empty file.
    pub fn end_pos(&self) -> Pos {
        self.positions.last().copied().unwrap_or(Pos::START)
    }

    pub fn pos(&self, index: usize) -> Pos {
        self.positions.get(index).copied().unwrap_or_else(|| self.end_pos())
    }
}

/// Runs the four file checks in order and returns the decoded source.
pub fn load(bytes: &[u8]) -> Result<Source> {
    let text = std::str::from_utf8(bytes).map_err(|_| CompileError::new("not_utf8", Pos::START, &[]))?;
    let chars: Vec<char> = text.chars().collect();
    if crate::nfc::first_change(&chars).is_some() {
        return Err(CompileError::new("not_nfc", Pos::START, &[]));
    }
    let source = positioned(chars);

    if !source.chars.is_empty() && source.chars.last() != Some(&'\n') {
        return Err(CompileError::new("bad_whitespace.final_newline", source.end_pos(), &[]));
    }
    if let Some(i) = source.chars.windows(2).position(|pair| pair == [' ', '\n']) {
        return Err(CompileError::new("bad_whitespace.trailing_space", source.pos(i), &[]));
    }
    Ok(source)
}

/// The text with no file checks, for `motlc fmt`, which removes the
/// whitespace they would reject.
pub fn text(text: &str) -> Source {
    positioned(text.chars().collect())
}

fn positioned(chars: Vec<char>) -> Source {
    let mut positions = Vec::with_capacity(chars.len());
    let (mut line, mut col) = (1, 1);
    for &c in &chars {
        positions.push(Pos { line, col });
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    Source { chars, positions }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_code_points() {
        let s = load("é x\nab\n".as_bytes()).expect("loads");
        assert_eq!(s.chars.len(), 7);
        assert_eq!(s.pos(2), Pos { line: 1, col: 3 });
        assert_eq!(s.pos(4), Pos { line: 2, col: 1 });
        assert_eq!(s.pos(99), s.end_pos(), "past the end is the end");
    }

    #[test]
    fn the_four_file_checks_in_order() {
        let code = |bytes: &[u8]| load(bytes).err().map(|e| (e.code, e.pos.line, e.pos.col));
        assert_eq!(code(b"\xff\n"), Some(("not_utf8".to_string(), 1, 1)));
        assert_eq!(code("e\u{301}\n".as_bytes()), Some(("not_nfc".to_string(), 1, 1)));
        assert_eq!(code(b"ab"), Some(("bad_whitespace".to_string(), 1, 2)));
        assert_eq!(code(b"ab \ncd\n"), Some(("bad_whitespace".to_string(), 1, 3)));
        assert_eq!(code(b""), None);
        assert_eq!(code(b"ok\n"), None);
    }
}
