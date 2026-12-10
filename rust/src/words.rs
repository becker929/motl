//! Names made of words (SPEC.md section 7.5).

use std::cell::RefCell;
use std::collections::HashSet;

use crate::error::{CompileError, Pos};
use crate::lexicon_data::{NAMES, WORDS};

/// One package's words: the lexicons it lists and its glossary.
#[derive(Clone)]
struct Words {
    used: Vec<bool>,
    glossary: HashSet<String>,
}

impl Words {
    fn new() -> Self {
        Words { used: vec![false; NAMES.len()], glossary: HashSet::new() }
    }
}

struct State {
    single_file: bool,
    /// Each package's words, the first package first (SPEC.md section
    /// 12.4), and the package whose names are checked now.
    packages: Vec<Words>,
    current: usize,
}

impl State {
    fn new() -> Self {
        State { single_file: false, packages: vec![Words::new()], current: 0 }
    }
    fn words(&self) -> Option<&Words> {
        self.packages.get(self.current)
    }
    fn words_mut(&mut self) -> Option<&mut Words> {
        self.packages.get_mut(self.current)
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::new());
}

/// Forgets the lexicons and glossary of the last compilation.
pub fn reset() {
    STATE.with(|s| *s.borrow_mut() = State::new());
}

/// A single file uses every lexicon.
pub fn single_file() {
    STATE.with(|s| s.borrow_mut().single_file = true);
}

/// The index of a lexicon other than `core`, by name.
pub fn lexicon_index(name: &str) -> Option<usize> {
    NAMES.iter().position(|n| *n == name).filter(|&i| i > 0)
}

/// Starts the words of another package, used by the first (SPEC.md
/// section 12.4): the lexicons and glossary words added from now on are
/// its own, and so are the names checked. Returns its number.
pub fn begin_package() -> usize {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.packages.push(Words::new());
        s.current = s.packages.len() - 1;
        s.current
    })
}

/// Checks names against the words of package `index` from now on.
pub fn select(index: usize) {
    STATE.with(|s| s.borrow_mut().current = index);
}

pub fn use_lexicon(index: usize) {
    STATE.with(|s| {
        if let Some(used) = s.borrow_mut().words_mut().and_then(|w| w.used.get_mut(index)) {
            *used = true;
        }
    });
}

pub fn add_glossary_word(word: &str) {
    STATE.with(|s| {
        if let Some(w) = s.borrow_mut().words_mut() {
            w.glossary.insert(word.to_string());
        }
    });
}

/// The lexicon a word is in.
pub fn lexicon_of(word: &str) -> Option<usize> {
    let i = WORDS.binary_search_by(|(w, _)| w.as_bytes().cmp(word.as_bytes())).ok()?;
    WORDS.get(i).map(|&(_, lexicon)| lexicon)
}

fn one_letter_repeated(part: &str) -> bool {
    match part.as_bytes() {
        [first, rest @ ..] => !rest.is_empty() && first.is_ascii_lowercase() && rest.iter().all(|c| c == first),
        [] => false,
    }
}

/// `unknown_word` for a declared name at `pos`, if it isn't made of words.
pub fn check(name: &str, pos: Pos) -> Option<CompileError> {
    STATE.with(|s| {
        let s = s.borrow();
        let empty = Words::new();
        let own = s.words().unwrap_or(&empty);
        let word = |part: &str| {
            let glossary = !s.single_file && own.glossary.contains(part);
            match lexicon_of(part) {
                Some(l) => l == 0 || s.single_file || own.used.get(l).copied().unwrap_or(false) || glossary,
                None => glossary,
            }
        };
        let ok = |part: &str| {
            if !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()) {
                return true;
            }
            // a plain plural: a word and `s` (SPEC.md section 7.5)
            let stem = part.strip_suffix('s').filter(|stem| stem.len() > 1);
            word(part) || stem.is_some_and(word)
        };
        let part = name.split('_').find(|p| !ok(p))?;
        let stem = part.strip_suffix('s').filter(|stem| stem.len() > 1 && lexicon_of(part).is_none());
        Some(match lexicon_of(part).or_else(|| stem.and_then(lexicon_of)) {
            Some(l) => {
                let lexicon = NAMES.get(l).copied().unwrap_or("");
                CompileError::new("unknown_word.lexicon", pos, &[("word", part), ("lexicon", lexicon)])
            }
            None if one_letter_repeated(part) => CompileError::new("unknown_word.repeated", pos, &[("word", part)]),
            None if s.single_file => CompileError::new("unknown_word.file", pos, &[("word", part)]),
            None => CompileError::new("unknown_word.package", pos, &[("word", part)]),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_words_and_numbers_pass() {
        reset();
        assert!(check("count_2", Pos::START).is_none());
        assert!(check("value", Pos::START).is_none());
    }

    #[test]
    fn a_domain_word_needs_its_lexicon() {
        reset();
        let net = lexicon_index("net").expect("the net lexicon");
        let word = WORDS.iter().find(|(_, l)| *l == net).map(|(w, _)| *w).expect("a net word");
        let e = check(word, Pos::START).expect("not listed");
        assert_eq!(e.code, "unknown_word");
        use_lexicon(net);
        assert!(check(word, Pos::START).is_none());
        reset();
        assert!(check(word, Pos::START).is_some(), "reset forgets the lexicon");
        single_file();
        assert!(check(word, Pos::START).is_none(), "a single file uses every lexicon");
        reset();
    }

    #[test]
    fn glossary_words_and_repeated_letters() {
        reset();
        assert!(check("zorp", Pos::START).is_some());
        add_glossary_word("zorp");
        assert!(check("zorp", Pos::START).is_none());
        reset();
        let e = check("xx", Pos::START).expect("not a word");
        assert!(e.message.contains("xx"));
        assert!(one_letter_repeated("aaa"));
        assert!(!one_letter_repeated("a"));
        assert!(!one_letter_repeated("ab"));
        assert!(!one_letter_repeated("11"));
    }

    #[test]
    fn core_is_not_an_optional_lexicon() {
        assert_eq!(lexicon_index("core"), None);
        assert_eq!(lexicon_index("no_such_lexicon"), None);
    }
}
