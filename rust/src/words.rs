//! Names made of words (SPEC.md section 7.5).

use std::cell::RefCell;
use std::collections::HashSet;

use crate::error::{CompileError, Pos};
use crate::lexicon_data::{NAMES, WORDS};

struct State {
    single_file: bool,
    used: Vec<bool>,
    glossary: HashSet<String>,
}

thread_local! {
    static STATE: RefCell<State> =
        RefCell::new(State { single_file: false, used: vec![false; NAMES.len()], glossary: HashSet::new() });
}

/// A single file uses every lexicon.
pub fn single_file() {
    STATE.with(|s| s.borrow_mut().single_file = true);
}

/// The index of a lexicon other than `core`, by name.
pub fn lexicon_index(name: &str) -> Option<usize> {
    NAMES.iter().position(|n| *n == name).filter(|&i| i > 0)
}

pub fn use_lexicon(index: usize) {
    STATE.with(|s| s.borrow_mut().used[index] = true);
}

pub fn add_glossary_word(word: &str) {
    STATE.with(|s| {
        s.borrow_mut().glossary.insert(word.to_string());
    });
}

/// The lexicon a word is in.
pub fn lexicon_of(word: &str) -> Option<usize> {
    WORDS.binary_search_by(|(w, _)| w.as_bytes().cmp(word.as_bytes())).ok().map(|i| WORDS[i].1)
}

fn one_letter_repeated(part: &str) -> bool {
    let b = part.as_bytes();
    b.len() >= 2 && b[0].is_ascii_lowercase() && b.iter().all(|&c| c == b[0])
}

/// `unknown_word` for a declared name at `pos`, if it isn't made of words.
pub fn check(name: &str, pos: Pos) -> Option<CompileError> {
    STATE.with(|s| {
        let s = s.borrow();
        let ok = |part: &str| {
            if !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()) {
                return true;
            }
            match lexicon_of(part) {
                Some(l) => l == 0 || s.single_file || s.used[l],
                None => !s.single_file && s.glossary.contains(part),
            }
        };
        let part = name.split('_').find(|p| !ok(p))?;
        Some(match lexicon_of(part) {
            Some(l) => CompileError::new("unknown_word.lexicon", pos, &[("word", part), ("lexicon", NAMES[l])]),
            None if one_letter_repeated(part) => CompileError::new("unknown_word.repeated", pos, &[("word", part)]),
            None if s.single_file => CompileError::new("unknown_word.file", pos, &[("word", part)]),
            None => CompileError::new("unknown_word.package", pos, &[("word", part)]),
        })
    })
}
