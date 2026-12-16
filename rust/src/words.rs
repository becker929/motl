//! Names made of words (SPEC.md section 7.5).

use std::cell::RefCell;
use std::collections::HashSet;

use crate::error::{CompileError, Pos};
use crate::lexicon_data::{MEANINGS, NAMES, WORDS};

/// One package's words: the lexicons it lists and its glossary, with
/// each glossary word's meanings, and the package's name.
#[derive(Clone)]
struct Words {
    used: Vec<bool>,
    glossary: HashSet<String>,
    meanings: Vec<(String, Vec<String>)>,
    name: String,
}

impl Words {
    fn new() -> Self {
        Words { used: vec![false; NAMES.len()], glossary: HashSet::new(), meanings: Vec::new(), name: String::new() }
    }

    /// Whether `part` is listed in a lexicon this package uses or in its
    /// glossary (SPEC.md section 7.5), plurals aside.
    fn listed(&self, part: &str, single_file: bool) -> bool {
        let glossary = !single_file && self.glossary.contains(part);
        match lexicon_of(part) {
            Some(l) => l == 0 || single_file || self.used.get(l).copied().unwrap_or(false) || glossary,
            None => glossary,
        }
    }

    /// Whether `part` is a word here: listed, or a plural of a listed word.
    fn is_word(&self, part: &str, single_file: bool) -> bool {
        let stem = part.strip_suffix('s').filter(|stem| stem.len() > 1);
        self.listed(part, single_file) || stem.is_some_and(|stem| self.listed(stem, single_file))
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

/// Names the package whose glossary is read now, for `word_clash`.
pub fn name_package(name: &str) {
    STATE.with(|s| {
        if let Some(w) = s.borrow_mut().words_mut() {
            w.name = name.to_string();
        }
    });
}

/// The name of the package checked now.
pub fn package_name() -> String {
    STATE.with(|s| s.borrow().words().map(|w| w.name.clone()).unwrap_or_default())
}

/// Whether `part` is listed in a lexicon the package checked now uses
/// or in its glossary: plurals of such a word aren't checked for
/// synonyms (SPEC.md section 12.3).
pub fn is_listed(part: &str) -> bool {
    STATE.with(|s| {
        let s = s.borrow();
        let empty = Words::new();
        s.words().unwrap_or(&empty).listed(part, s.single_file)
    })
}

/// Whether `part` is a word of the package checked now, as a name part
/// is (SPEC.md section 7.5): for `synonym.word`.
pub fn is_word(part: &str) -> bool {
    STATE.with(|s| {
        let s = s.borrow();
        let empty = Words::new();
        s.words().unwrap_or(&empty).is_word(part, s.single_file)
    })
}

/// Another word whose meaning in a lexicon the package uses is
/// `meaning`, and that lexicon's name: for `synonym.lexicon`.
pub fn lexicon_synonym(word: &str, meaning: &str) -> Option<(&'static str, &'static str)> {
    STATE.with(|s| {
        let s = s.borrow();
        let empty = Words::new();
        let own = s.words().unwrap_or(&empty);
        MEANINGS.iter().find_map(|&(other, text)| {
            let lexicon = lexicon_of(other)?;
            // an entry for a plural of a lexicon word is left out
            if other.strip_suffix('s').filter(|stem| stem.len() > 1).is_some_and(|stem| lexicon_of(stem).is_some()) {
                return None;
            }
            let applies = lexicon == 0 || own.used.get(lexicon).copied().unwrap_or(false);
            (applies && other != word && text == meaning).then(|| (other, NAMES.get(lexicon).copied().unwrap_or("")))
        })
    })
}

/// Keeps a glossary word's meanings, after its checks.
pub fn add_glossary_meanings(word: &str, meanings: Vec<String>) {
    STATE.with(|s| {
        if let Some(w) = s.borrow_mut().words_mut() {
            w.meanings.push((word.to_string(), meanings));
        }
    });
}

/// The first package checked before this one whose glossary gives `word`
/// other meanings than `meanings` (SPEC.md section 12.3): its name and
/// those meanings.
pub fn clash(word: &str, meanings: &[String]) -> Option<(String, Vec<String>)> {
    STATE.with(|s| {
        let s = s.borrow();
        let mine: HashSet<&String> = meanings.iter().collect();
        s.packages.iter().enumerate().filter(|&(i, _)| i != s.current).find_map(|(_, p)| {
            let (_, theirs) = p.meanings.iter().find(|(w, _)| w == word)?;
            let set: HashSet<&String> = theirs.iter().collect();
            (set != mine).then(|| (p.name.clone(), theirs.clone()))
        })
    })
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
        let ok = |part: &str| {
            if !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()) {
                return true;
            }
            // a word, or a plain plural: a word and `s` (SPEC.md section 7.5)
            own.is_word(part, s.single_file)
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
