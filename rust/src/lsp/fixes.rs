//! Fix-its: code actions for errors whose help gives the exact text to
//! write (MESSAGES.md). Each fix is mechanical: it rewrites the tokens at
//! the error and nothing else, and the program it makes no longer has
//! that error. The tests below check this for every fix.
//!
//! The error says which template it was made from only through its text,
//! so the template is found by matching the message and help against
//! MESSAGES.md's, which also gives back the placeholders' values.

use crate::error::{CompileError, Pos};
use crate::lexer::{Punct, Token, TokenKind};
use crate::messages::{KEYWORD_HELP, TEMPLATES};

/// A change to the text: replace what is between two positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: Pos,
    pub end: Pos,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Fix {
    pub title: String,
    pub edits: Vec<Edit>,
    /// The one obvious fix, which an editor may apply on its own.
    pub preferred: bool,
}

/// The fixes for the error `e` in the file whose text is `text`.
pub fn fixes(text: &str, e: &CompileError) -> Vec<Fix> {
    let Some((key, vars)) = situation(e) else { return Vec::new() };
    let var = |name: &str| vars.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
    let tokens = crate::lexer::lex(&crate::source::text(text)).0;
    let Some(k) = tokens.iter().position(|t| t.pos == e.pos && !matches!(t.kind, TokenKind::Eof | TokenKind::Error)) else {
        return whole_file(text, key, e);
    };
    let kind = |i: usize| tokens.get(i).map(|t| &t.kind);
    let Some(token) = tokens.get(k) else { return Vec::new() };
    let one = |title: String, edits: Vec<Edit>| vec![Fix { title, edits, preferred: true }];
    let insert = |at: Pos, text: String| Edit { start: at, end: at, text };
    let replace = |t: &Token, text: &str| Edit { start: t.pos, end: end_of(t), text: text.to_string() };
    // a word and the spaces after it on its line
    let remove = |i: usize| {
        let t = tokens.get(i)?;
        let next = tokens.get(i + 1).filter(|n| n.pos.line == t.pos.line).map_or_else(|| end_of(t), |n| n.pos);
        Some(Edit { start: t.pos, end: next, text: String::new() })
    };
    match key {
        "struct_needs_make" => one(format!("Write `make {}(...)`", var("name")), vec![insert(e.pos, "make ".to_string())]),
        "make_not_struct" if token.kind == TokenKind::Keyword("make") => {
            remove(k).map_or_else(Vec::new, |edit| one(format!("Remove `make`: call `{}`", var("name")), vec![edit]))
        }
        "wrong_label" => one(format!("Change the label to `{}`", var("expected")), vec![replace(token, &var("expected"))]),
        "wrong_label.missing" => {
            let at = match token.kind {
                TokenKind::Keyword("edit" | "sink") => tokens.get(k + 1).map_or(e.pos, |t| t.pos),
                TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Char(_)
                | TokenKind::Ident(_)
                | TokenKind::Keyword(_)
                | TokenKind::Punct(_)
                | TokenKind::Eof
                | TokenKind::Error => e.pos,
            };
            one(format!("Add the label `{}`", var("expected")), vec![insert(at, format!("{}: ", var("expected")))])
        }
        "wrong_label.operation" if kind(k + 1) == Some(&TokenKind::Punct(Punct::Colon)) => match tokens.get(k + 2) {
            Some(value) => one(format!("Remove the label `{}`", token.text), vec![Edit { start: e.pos, end: value.pos, text: String::new() }]),
            None => Vec::new(),
        },
        "mode_mismatch.missing" => {
            // a labeled argument: the mode goes before its label
            let labeled = k >= 2
                && kind(k - 1) == Some(&TokenKind::Punct(Punct::Colon))
                && matches!(kind(k - 2), Some(TokenKind::Ident(_)));
            let at = if labeled { tokens.get(k - 2).map_or(e.pos, |t| t.pos) } else { e.pos };
            one(format!("Write `{}` before the argument", var("mode")), vec![insert(at, format!("{} ", var("mode")))])
        }
        "mode_missing" => one(format!("Write `view {}`", var("name")), vec![insert(e.pos, "view ".to_string())]),
        "view_outside_header" | "view_outside_header.field" if token.kind == TokenKind::Keyword("view") => {
            remove(k).map_or_else(Vec::new, |edit| one("Remove `view`".to_string(), vec![edit]))
        }
        "mode_mismatch.extra" | "mode_mismatch.field" if matches!(token.kind, TokenKind::Keyword("edit" | "sink")) => {
            remove(k).map_or_else(Vec::new, |edit| one(format!("Remove `{}`", token.text), vec![edit]))
        }
        "mode_mismatch.wrong" if matches!(token.kind, TokenKind::Keyword("edit" | "sink")) => {
            one(format!("Write `{}` instead", var("param_mode")), vec![replace(token, &var("param_mode"))])
        }
        "var_never_assigned" if k >= 1 && kind(k - 1) == Some(&TokenKind::Keyword("mutable")) => match tokens.get(k - 1) {
            Some(word) => one(format!("Declare `{}` with `let`", var("name")), vec![replace(word, "let")]),
            None => Vec::new(),
        },
        "unused_result" => one(format!("Discard the result: `_ = {}(...);`", var("name")), vec![insert(e.pos, "_ = ".to_string())]),
        "type_mismatch.int_for_float" => {
            // `5`, or `negate(5)`, which is a literal too
            let negated = token.kind == TokenKind::Ident("negate".to_string())
                && kind(k + 1) == Some(&TokenKind::Punct(Punct::LParen))
                && matches!(kind(k + 2), Some(TokenKind::Int(_)))
                && kind(k + 3) == Some(&TokenKind::Punct(Punct::RParen));
            let literal = if matches!(token.kind, TokenKind::Int(_)) && !token.text.starts_with('\'') {
                Some(token)
            } else if negated {
                tokens.get(k + 2)
            } else {
                None
            };
            match literal {
                Some(t) => one(format!("Write `{}.0`", t.text), vec![insert(end_of(t), ".0".to_string())]),
                None => Vec::new(),
            }
        }
        "syntax.old_keyword" => one(format!("Write `{}`", var("keyword")), vec![replace(token, &var("keyword"))]),
        "unused_use" => {
            let line = e.pos.line;
            let edit = Edit { start: Pos { line, col: 1 }, end: Pos { line: line.saturating_add(1), col: 1 }, text: String::new() };
            one(format!("Remove `use` of `{}`", var("module")), vec![edit])
        }
        _ => Vec::new(),
    }
}

/// Fixes for errors with no token at their position: the whitespace
/// errors, and operators the lexer stopped at.
fn whole_file(text: &str, key: &str, e: &CompileError) -> Vec<Fix> {
    match key {
        "bad_whitespace.final_newline" => {
            let at = Pos { line: e.pos.line, col: e.pos.col.saturating_add(1) };
            let edit = Edit { start: at, end: at, text: "\n".to_string() };
            vec![Fix { title: "Add a newline at the end".to_string(), edits: vec![edit], preferred: true }]
        }
        "bad_whitespace.trailing_space" => {
            let mut edits = Vec::new();
            for (n, line) in text.split('\n').enumerate() {
                let kept = line.trim_end_matches(' ').chars().count();
                let all = line.chars().count();
                if kept < all {
                    let line = u32::try_from(n).map_or(u32::MAX, |n| n.saturating_add(1));
                    let col = |c: usize| u32::try_from(c).map_or(u32::MAX, |c| c.saturating_add(1));
                    edits.push(Edit { start: Pos { line, col: col(kept) }, end: Pos { line, col: col(all) }, text: String::new() });
                }
            }
            vec![Fix { title: "Delete the trailing spaces".to_string(), edits, preferred: true }]
        }
        _ if e.code == "ascii_operator" => operator(text, e.pos),
        _ => Vec::new(),
    }
}

/// The position just after a token. A token is on one line.
fn end_of(t: &Token) -> Pos {
    let len = u32::try_from(t.text.chars().count()).unwrap_or(u32::MAX);
    Pos { line: t.pos.line, col: t.pos.col.saturating_add(len) }
}

/// The MESSAGES.md template an error was made from, and its values.
fn situation(e: &CompileError) -> Option<(&'static str, Vec<(String, String)>)> {
    for t in TEMPLATES {
        let base = t.key.split('.').next().unwrap_or(t.key);
        let code = if base == "syntax" { "syntax_error" } else { base };
        if code != e.code {
            continue;
        }
        let mut vars = Vec::new();
        if !matches(t.message, &e.message, &mut vars) {
            continue;
        }
        let mut help = Vec::new();
        if matches(t.help, &e.help, &mut help) || (t.names && matches(KEYWORD_HELP, &e.help, &mut help)) {
            vars.extend(help);
            return Some((t.key, vars));
        }
    }
    None
}

/// Whether `text` is `template` with each `${name}` filled in; the values
/// are added to `vars`.
fn matches(template: &str, text: &str, vars: &mut Vec<(String, String)>) -> bool {
    let mut literals = Vec::new();
    let mut names = Vec::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("${") {
        let Some((name, tail)) = after.split_once('}') else { return false };
        literals.push(before);
        names.push(name);
        rest = tail;
    }
    literals.push(rest);
    fill(text, &literals, &names, vars)
}

fn fill(text: &str, literals: &[&str], names: &[&str], vars: &mut Vec<(String, String)>) -> bool {
    let Some((first, more)) = literals.split_first() else { return text.is_empty() };
    let Some(after) = text.strip_prefix(first) else { return false };
    let Some((name, names)) = names.split_first() else { return after.is_empty() };
    let next = more.first().copied().unwrap_or_default();
    for (i, _) in after.match_indices(next) {
        let (Some(value), Some(tail)) = (after.get(..i), after.get(i..)) else { continue };
        let mut found = Vec::new();
        if fill(tail, more, names, &mut found) {
            vars.push((name.to_string(), value.to_string()));
            vars.extend(found);
            return true;
        }
    }
    false
}

/// The operation an operator character names (MESSAGES.md, ascii_operator),
/// and how many characters the operator is.
fn operation(c: char, next: Option<char>) -> Option<(&'static [&'static str], usize)> {
    Some(match (c, next) {
        ('+', _) => (&["add"], 1),
        ('-', _) => (&["subtract"], 1),
        ('*', _) => (&["multiply"], 1),
        ('/', _) => (&["divide_truncate", "divide_floor"], 1),
        ('%', _) => (&["remainder", "modulo"], 1),
        ('<', Some('=')) => (&["less_or_equal"], 2),
        ('<', _) => (&["less"], 1),
        ('>', Some('=')) => (&["greater_or_equal"], 2),
        ('>', _) => (&["greater"], 1),
        ('=', Some('=')) => (&["equal"], 2),
        ('!', Some('=')) => (&["not_equal"], 2),
        ('&', Some('&')) => (&["and"], 2),
        ('|', Some('|')) => (&["or"], 2),
        // a single `&` or `|` may mean C's bit operation, not `and` or `or`
        _ => return None,
    })
}

/// A token a value may start after: the value is then all of what an
/// operator's left side is. `at`, `from`, `some` and the conversions are
/// left out: an operator after their value could belong to either.
fn opens_value(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Punct(Punct::LParen | Punct::Comma | Punct::Assign | Punct::Colon)
            | TokenKind::Keyword("if" | "else_if" | "while" | "return" | "to" | "in" | "until" | "when" | "match")
    )
}

/// A token a value may end before.
fn closes_value(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Punct(Punct::RParen | Punct::Comma | Punct::Semicolon)
            | TokenKind::Keyword("then" | "do" | "until" | "otherwise")
    )
}

fn is_literal(kind: &TokenKind) -> bool {
    matches!(kind, TokenKind::Int(_) | TokenKind::Float | TokenKind::Char(_) | TokenKind::Keyword("true" | "false"))
}

/// The first token of a simple value that ends with token `last`: a
/// literal, a name with `.` parts, or a call.
fn value_before(tokens: &[Token], last: usize) -> Option<usize> {
    let mut k = last;
    let kind = &tokens.get(k)?.kind;
    if is_literal(kind) {
        return Some(k);
    }
    if *kind == TokenKind::Punct(Punct::RParen) {
        let mut depth = 0usize;
        loop {
            let kind = &tokens.get(k)?.kind;
            if *kind == TokenKind::Punct(Punct::RParen) {
                depth += 1;
            } else if *kind == TokenKind::Punct(Punct::LParen) {
                depth = depth.checked_sub(1)?;
            }
            if depth == 0 {
                break;
            }
            k = k.checked_sub(1)?;
        }
        k = k.checked_sub(1)?;
    }
    if !matches!(tokens.get(k)?.kind, TokenKind::Ident(_)) {
        return None;
    }
    while k >= 2
        && matches!(tokens.get(k - 1)?.kind, TokenKind::Punct(Punct::Dot))
        && matches!(tokens.get(k - 2)?.kind, TokenKind::Ident(_))
    {
        k -= 2;
    }
    Some(k)
}

/// The last token of a simple value that starts with token `first`.
fn value_after(tokens: &[Token], first: usize) -> Option<usize> {
    let mut k = first;
    let kind = &tokens.get(k)?.kind;
    if is_literal(kind) {
        return Some(k);
    }
    if !matches!(kind, TokenKind::Ident(_)) {
        return None;
    }
    while matches!(tokens.get(k + 1).map(|t| &t.kind), Some(TokenKind::Punct(Punct::Dot)))
        && matches!(tokens.get(k + 2).map(|t| &t.kind), Some(TokenKind::Ident(_)))
    {
        k += 2;
    }
    if matches!(tokens.get(k + 1).map(|t| &t.kind), Some(TokenKind::Punct(Punct::LParen))) {
        let mut depth = 0usize;
        k += 1;
        loop {
            let kind = &tokens.get(k)?.kind;
            if *kind == TokenKind::Punct(Punct::LParen) {
                depth += 1;
            } else if *kind == TokenKind::Punct(Punct::RParen) {
                depth = depth.checked_sub(1)?;
            } else if matches!(kind, TokenKind::Eof | TokenKind::Error) {
                return None;
            }
            if depth == 0 {
                break;
            }
            k += 1;
        }
    }
    Some(k)
}

/// `count + 1` as `add(count, 1)`, when both sides are simple values and
/// nothing else is around them that the operator could bind to. Also
/// `-5` as `negate(5)` and `!ready` as `not(ready)`.
fn operator(text: &str, pos: Pos) -> Vec<Fix> {
    let source = crate::source::text(text);
    let Some(at) = source.positions.iter().position(|p| *p == pos) else { return Vec::new() };
    let (Some(&c), next) = (source.chars.get(at), source.chars.get(at + 1).copied()) else { return Vec::new() };
    let unary = match c {
        '-' => Some("negate"),
        '!' if next != Some('=') => Some("not"),
        _ => None,
    };
    let (names, width): (&[&str], usize) = match operation(c, next) {
        Some(found) => found,
        None if unary.is_some() => (&[], 1),
        None => return Vec::new(),
    };
    // the text with the operator blanked out lexes on past it
    let mut blanked = source.chars.clone();
    for i in at..at + width {
        if let Some(slot) = blanked.get_mut(i) {
            *slot = ' ';
        }
    }
    let blanked: String = blanked.into_iter().collect();
    let tokens = crate::lexer::lex(&crate::source::text(&blanked)).0;
    let Some(after) = tokens.iter().position(|t| t.start >= at + width) else { return Vec::new() };
    let Some(right_end) = value_after(&tokens, after) else { return Vec::new() };
    if !tokens.get(right_end + 1).is_some_and(|t| closes_value(&t.kind)) {
        return Vec::new();
    }
    let span = |a: usize, b: usize| -> Option<String> {
        let (from, to) = (tokens.get(a)?.start, tokens.get(b)?.end);
        Some(source.chars.get(from..to)?.iter().collect())
    };
    let Some(right) = span(after, right_end) else { return Vec::new() };
    let Some(end) = tokens.get(right_end).map(end_of) else { return Vec::new() };
    let before = after.checked_sub(1);
    let opened = before.is_none_or(|b| tokens.get(b).is_some_and(|t| opens_value(&t.kind)));
    if opened {
        let Some(name) = unary else { return Vec::new() };
        let call = format!("{name}({right})");
        let edit = Edit { start: pos, end, text: call.clone() };
        return vec![Fix { title: format!("Write `{call}`"), edits: vec![edit], preferred: true }];
    }
    let Some(left_start) = before.and_then(|b| value_before(&tokens, b)) else { return Vec::new() };
    let opener = left_start.checked_sub(1).and_then(|k| tokens.get(k));
    if !opener.is_some_and(|t| opens_value(&t.kind)) {
        return Vec::new();
    }
    let (Some(left), Some(start)) = (before.and_then(|b| span(left_start, b)), tokens.get(left_start).map(|t| t.pos)) else {
        return Vec::new();
    };
    names
        .iter()
        .map(|name| {
            let call = format!("{name}({left}, {right})");
            Fix { title: format!("Write `{call}`"), edits: vec![Edit { start, end, text: call }], preferred: names.len() == 1 }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with the edits made (positions in the original text).
    pub fn apply(text: &str, edits: &[Edit]) -> String {
        let source = crate::source::text(text);
        let offset = |p: Pos| {
            source.positions.iter().position(|q| *q == p).unwrap_or_else(|| {
                // just past the last character, or past the end of a line
                let line_end = source.positions.iter().position(|q| q.line == p.line && q.col == p.col - 1);
                line_end.map_or(source.chars.len(), |i| i + 1)
            })
        };
        let mut sorted: Vec<&Edit> = edits.iter().collect();
        sorted.sort_by_key(|e| std::cmp::Reverse(offset(e.start)));
        let mut chars = source.chars.clone();
        for e in sorted {
            let (a, b) = (offset(e.start), offset(e.end));
            chars.splice(a..b, e.text.chars());
        }
        chars.into_iter().collect()
    }

    fn error(text: &str) -> Option<CompileError> {
        crate::compile_file(text.as_bytes(), "x.motl", false).err()
    }

    /// Each fix for the error in `text` removes it; the first gives `want`.
    fn check(text: &str, code: &str, want: &str) {
        let e = error(text).expect("an error");
        assert_eq!(e.code, code, "{e}");
        let found = fixes(text, &e);
        assert!(!found.is_empty(), "no fix for {e}");
        for fix in &found {
            let fixed = apply(text, &fix.edits);
            if let Some(after) = error(&fixed) {
                assert!(after.code != e.code || after.pos != e.pos, "{}: still {after}\n{fixed}", fix.title);
            }
        }
        let first = apply(text, &found[0].edits);
        assert_eq!(first, want, "{}", found[0].title);
    }

    fn main_with(body: &str) -> String {
        format!("function main\n{body}end function\n")
    }

    #[test]
    fn finds_the_template_and_its_values() {
        let e = error(&main_with(" print_i64(amount: 1);\n")).unwrap();
        let (key, vars) = situation(&e).unwrap();
        assert_eq!(key, "wrong_label");
        assert!(vars.contains(&("expected".to_string(), "value".to_string())), "{vars:?}");
        assert!(vars.contains(&("label".to_string(), "amount".to_string())), "{vars:?}");
        let mut v = Vec::new();
        assert!(matches("a ${x} b ${y}", "a 1 b 2 3", &mut v));
        assert_eq!(v, vec![("x".to_string(), "1".to_string()), ("y".to_string(), "2 3".to_string())]);
        assert!(!matches("a ${x} b", "a 1 c", &mut Vec::new()));
        assert!(matches("`${x}` and `${y}`", "`p` and `q` and `r`", &mut Vec::new()));
    }

    #[test]
    fn adds_make_before_a_struct_value() {
        let text = "struct point\n east: i64\n north: i64\nend struct\n\nfunction main\n let place: point = point(east: 1, north: 2);\n print_i64(value: place.east);\nend function\n";
        check(text, "struct_needs_make", &text.replace("= point(", "= make point("));
    }

    #[test]
    fn removes_make_before_a_function() {
        let text = main_with(" let total: i64 = make add(1, 2);\n print_i64(value: total);\n");
        check(&text, "make_not_struct", &text.replace("make add", "add"));
    }

    #[test]
    fn writes_operators_as_calls() {
        let text = main_with(" let count: i64 = 1;\n let total: i64 = count + 2;\n print_i64(value: total);\n");
        check(&text, "ascii_operator", &text.replace("count + 2", "add(count, 2)"));
        let text = main_with(" let count: i64 = 1;\n if count <= 2 then\n  print_i64(value: count);\n end if\n");
        check(&text, "ascii_operator", &text.replace("count <= 2", "less_or_equal(count, 2)"));
        let text = main_with(" let count: i64 = 4;\n print_bool(value: count == 4);\n");
        check(&text, "ascii_operator", &text.replace("count == 4", "equal(count, 4)"));
        let text = main_with(" let ready: bool = true;\n print_bool(value: ready && not(ready));\n");
        check(&text, "ascii_operator", &text.replace("ready && not(ready)", "and(ready, not(ready))"));
    }

    #[test]
    fn writes_unary_operators_as_calls() {
        let text = main_with(" let count: i64 = -1;\n print_i64(value: count);\n");
        check(&text, "ascii_operator", &text.replace("-1", "negate(1)"));
        let text = main_with(" let ready: bool = true;\n print_bool(value: !ready);\n");
        check(&text, "ascii_operator", &text.replace("!ready", "not(ready)"));
    }

    #[test]
    fn offers_both_divisions() {
        let text = main_with(" let total: i64 = 7;\n print_i64(value: total % 2);\n");
        let e = error(&text).unwrap();
        let found = fixes(&text, &e);
        let titles: Vec<&str> = found.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(titles, ["Write `remainder(total, 2)`", "Write `modulo(total, 2)`"]);
        assert!(found.iter().all(|f| !f.preferred));
        check(&text, "ascii_operator", &text.replace("total % 2", "remainder(total, 2)"));
    }

    #[test]
    fn leaves_operators_whose_reading_is_unclear() {
        for body in [
            " let total: i64 = 1 + 2 * 3;\n",
            " let total: i64 = 1 * 2 + 3;\n",
            " let total: i64 = convert 1 + 2 to i64;\n",
            " mutable values: array 2 of i64 = fill(value: 0);\n set values at 0 + 1 to 2;\n",
            " let ready: bool = true ^ false;\n",
            " let total: i64 = 6 & 3;\n",
            " let ready: bool = true | false;\n",
        ] {
            let text = main_with(body);
            let e = error(&text).unwrap();
            assert_eq!(e.code, "ascii_operator");
            assert!(fixes(&text, &e).is_empty(), "{body}");
        }
    }

    #[test]
    fn fixes_labels() {
        let text = main_with(" print_i64(amount: 1);\n");
        check(&text, "wrong_label", &text.replace("amount:", "value:"));
        let text = main_with(" let total: i64 = 1;\n print_i64(add(total, 1));\n");
        check(&text, "wrong_label", &text.replace("print_i64(add", "print_i64(value: add"));
        let text = main_with(" let total: i64 = add(left: 1, right: 2);\n print_i64(value: total);\n");
        let once = text.replace("left: 1", "1");
        check(&text, "wrong_label", &once);
        check(&once, "wrong_label", &text.replace("add(left: 1, right: 2)", "add(1, 2)"));
    }

    #[test]
    fn fixes_modes() {
        let callee = "function show takes edit value: i64\n set value to 1;\nend function\n\n";
        let text = format!("{callee}{}", main_with(" mutable count: i64 = 1;\n show(value: count);\n print_i64(value: count);\n"));
        check(&text, "mode_mismatch", &text.replace("show(value: count)", "show(edit value: count)"));
        let callee = "function show takes view value: i64\n print_i64(value);\nend function\n\n";
        let text = format!("{callee}{}", main_with(" let count: i64 = 1;\n show(edit value: count);\n"));
        check(&text, "mode_mismatch", &text.replace("edit value: count", "value: count"));
        let callee = "function show takes edit value: i64\n set value to 1;\nend function\n\n";
        let text = format!("{callee}{}", main_with(" mutable count: i64 = 1;\n show(sink value: count);\n print_i64(value: count);\n"));
        check(&text, "mode_mismatch", &text.replace("sink value", "edit value"));

        let callee = "function show takes value: i64\n print_i64(value);\nend function\n\n";
        let text = format!("{callee}{}", main_with(" show(value: 1);\n"));
        check(&text, "mode_missing", &text.replace("takes value", "takes view value"));
        let callee = "function show takes view value: i64\n print_i64(value);\nend function\n\n";
        let text = format!("{callee}{}", main_with(" show(view value: 1);\n"));
        check(&text, "view_outside_header", &text.replace("(view value", "(value"));
    }

    #[test]
    fn fixes_declarations_and_statements() {
        let text = main_with(" mutable count: i64 = 1;\n print_i64(value: count);\n");
        check(&text, "var_never_assigned", &text.replace("mutable", "let"));
        let text = format!("function size returns i64\n return 1;\nend function\n\n{}", main_with(" size();\n"));
        check(&text, "unused_result", &text.replace(" size();", " _ = size();"));
        let text = main_with(" let total: f64 = 1;\n print_bool(value: less(total, 2.0));\n");
        check(&text, "type_mismatch", &text.replace("= 1;", "= 1.0;"));
        let text = main_with(" let total: f64 = negate(2);\n print_bool(value: less(total, 2.0));\n");
        check(&text, "type_mismatch", &text.replace("negate(2)", "negate(2.0)"));
    }

    #[test]
    fn fixes_old_keywords() {
        check("fn main\nend function\n", "syntax_error", "function main\nend function\n");
        let text = main_with(" var count: i64 = 1;\n set count to 2;\n print_i64(value: count);\n");
        check(&text, "syntax_error", &text.replace("var", "mutable"));
    }

    #[test]
    fn fixes_whitespace() {
        check("function main\nend function", "bad_whitespace", "function main\nend function\n");
        check("function main   \n print(text: \"hi \");  \nend function\n", "bad_whitespace", "function main\n print(text: \"hi \");\nend function\n");
    }

    #[test]
    fn removes_an_unused_use() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/pkg/unused_use");
        let e = crate::compile_package(dir, false).expect_err("an unused use");
        assert_eq!(e.code, "unused_use");
        let path = format!("{dir}/{}", e.path.clone().unwrap());
        let text = std::fs::read_to_string(path).unwrap();
        let found = fixes(&text, &e);
        assert_eq!(found.len(), 1);
        let fixed = apply(&text, &found[0].edits);
        assert_eq!(fixed.lines().count() + 1, text.lines().count());
        assert!(!fixed.lines().any(|l| l.starts_with("use ") && l.contains(&e.message.split('`').nth(1).unwrap().to_string())));
    }

    /// Every fix for an error in corpus/fail removes that error. The
    /// deepest programs need the compiler's own stack.
    #[test]
    fn every_fix_in_the_corpus_removes_its_error() {
        let checked = crate::on_big_stack(|| {
            let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/fail");
            let mut fixed: Vec<String> = Vec::new();
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().and_then(|e| e.to_str()) != Some("motl") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let Some(e) = error(&text) else { continue };
                for fix in fixes(&text, &e) {
                    let after = error(&apply(&text, &fix.edits));
                    let same = after.as_ref().is_some_and(|a| a.code == e.code && a.pos == e.pos && a.message == e.message);
                    if same {
                        return Err(format!("{}: {} leaves {e}", path.display(), fix.title));
                    }
                    fixed.push(format!("{} {}: {}", e.code, path.file_name().unwrap().to_string_lossy(), fix.title));
                }
            }
            fixed.sort();
            Ok(fixed)
        });
        let fixed = checked.unwrap().unwrap();
        assert!(fixed.len() >= 25, "{} fixes:\n{}", fixed.len(), fixed.join("\n"));
    }

    #[test]
    fn offers_nothing_where_the_help_gives_no_text() {
        let text = main_with(" print_i64(value: missing);\n");
        let e = error(&text).unwrap();
        assert_eq!(e.code, "unknown_name");
        assert!(fixes(&text, &e).is_empty());
    }
}
