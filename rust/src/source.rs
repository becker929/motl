//! File checks (SPEC.md section 2) and the decoded source text.

use crate::error::{code_point, CompileError, Pos, Result};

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

/// The slice-1 NFC check: no combining diacritical marks.
pub fn fails_nfc(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Runs the four file checks in order and returns the decoded source.
pub fn load(bytes: &[u8]) -> Result<Source> {
    let text = std::str::from_utf8(bytes).map_err(|_| CompileError::new("not_utf8", Pos::START, &[]))?;
    if let Some(mark) = text.chars().find(|&c| fails_nfc(c)) {
        return Err(CompileError::new("not_nfc", Pos::START, &[("U", &code_point(mark))]));
    }

    let chars: Vec<char> = text.chars().collect();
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
    let source = Source { chars, positions };

    if !source.chars.is_empty() && source.chars.last() != Some(&'\n') {
        return Err(CompileError::new("bad_whitespace.final_newline", source.end_pos(), &[]));
    }
    for (i, pair) in source.chars.windows(2).enumerate() {
        if pair == [' ', '\n'] {
            return Err(CompileError::new("bad_whitespace.trailing_space", source.positions[i], &[]));
        }
    }
    Ok(source)
}
