//! `motlc fmt`: a program's stored form, and views of it (SPEC.md section 4.1).
//!
//! Whitespace means nothing to the compiler. What a program's files hold is
//! the stored form printed here from the parser's own reading of the file:
//! one space of indentation a block, one statement per line, the spacing of
//! SPEC.md section 3, a blank line between items, comments where they were,
//! and no labels section 8.1 leaves out. An editor shows the same program
//! another way with an indent and a width; saving goes back through the
//! stored form.
//!
//! A file that doesn't parse has no stored form: it is left as it is.

use std::collections::{BTreeMap, HashMap};

use crate::lexer::{Comment, Punct, Token, TokenKind};

/// A token on a printed line, and its index among the source's tokens.
#[derive(Clone)]
struct Piece {
    text: String,
    kind: TokenKind,
    index: usize,
}

enum Line {
    Blank,
    Code { depth: usize, pieces: Vec<Piece> },
}

struct Parsed {
    tokens: Vec<Token>,
    comments: Vec<Comment>,
    lines: Vec<Line>,
}

/// The file's lines as the parser reads them, or `None` if it doesn't parse.
fn parse(src: &str) -> Option<Parsed> {
    let source = crate::source::text(src);
    let mut comments = Vec::new();
    let (tokens, lex_error) = crate::lexer::lex_keeping_comments(&source, &mut comments);
    if lex_error.is_some() {
        return None;
    }
    let layout = crate::parser::layout(tokens.clone(), &source.chars, None).ok()?;
    let eof = tokens.len().saturating_sub(1);
    let mut lines = Vec::new();
    for (k, &(from, depth)) in layout.lines.iter().enumerate() {
        let to = layout.lines.get(k + 1).map_or(eof, |&(next, _)| next);
        if layout.items.contains(&from) && !lines.is_empty() {
            lines.push(Line::Blank);
        }
        let pieces = (from..to)
            .filter(|i| !layout.dropped.contains(i))
            .filter_map(|i| tokens.get(i).map(|t| (i, t)))
            .map(|(index, t)| {
                // numbers are stored with their digits grouped (SPEC.md section 3)
                let text = match t.kind {
                    TokenKind::Int(_) | TokenKind::Float => crate::lexer::grouped(&t.text),
                    TokenKind::Str(_)
                    | TokenKind::Char(_)
                    | TokenKind::Ident(_)
                    | TokenKind::Keyword(_)
                    | TokenKind::Punct(_)
                    | TokenKind::Eof
                    | TokenKind::Error => t.text.clone(),
                };
                Piece { text, kind: t.kind.clone(), index }
            })
            .collect();
        lines.push(Line::Code { depth: usize::try_from(depth).unwrap_or(0), pieces });
    }
    Some(Parsed { tokens, comments, lines })
}

/// The spaces between two tokens on one line (SPEC.md section 3).
fn gap(a: &Piece, b: &Piece) -> usize {
    usize::from(!crate::lexer::no_space(&a.kind, &b.kind))
}

fn span(row: &[Piece]) -> usize {
    let text: usize = row.iter().map(|p| p.text.chars().count()).sum();
    text + row.windows(2).map(|w| if let [a, b] = w { gap(a, b) } else { 0 }).sum::<usize>()
}

/// Where a long line may break in a view: after these tokens...
fn breaks_after(p: &Piece) -> bool {
    matches!(p.kind, TokenKind::Punct(Punct::LParen | Punct::Comma | Punct::Assign))
}

/// ...or before these words.
fn breaks_before(p: &Piece) -> bool {
    matches!(p.kind, TokenKind::Keyword("then" | "do" | "else" | "returns" | "fails" | "takes"))
}

/// Splits one line's tokens into rows no wider than `width` where it can.
/// A row may end after `(`, `,` or `=`, or before then, do, else, returns,
/// fails or takes. If breaking after a top-level `=` lets the value fit on
/// one row, that is the break. Otherwise it is, of the breaks that fit, the
/// one least deep inside parentheses, and of those the latest; a break
/// before a word is the last resort, and if none fits, the earliest.
fn wrap(pieces: &[Piece], lead: usize, cont: usize, width: usize) -> Vec<Vec<Piece>> {
    let mut rows = Vec::new();
    let mut rest = pieces.to_vec();
    let mut col = lead;
    while !rest.is_empty() && col + span(&rest) > width {
        let mut depth: i64 = 0;
        let (mut marks, mut words, mut equals) = (Vec::new(), Vec::new(), Vec::new());
        for (k, pair) in rest.windows(2).enumerate() {
            let [p, next] = pair else { continue };
            match p.kind {
                TokenKind::Punct(Punct::LParen) => depth += 1,
                TokenKind::Punct(Punct::RParen) => depth -= 1,
                TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Char(_)
                | TokenKind::Ident(_)
                | TokenKind::Keyword(_)
                | TokenKind::Punct(_)
                | TokenKind::Eof
                | TokenKind::Error => {}
            }
            if breaks_after(p) {
                marks.push((depth, k));
                if p.kind == TokenKind::Punct(Punct::Assign) && depth == 0 {
                    equals.push(k);
                }
            } else if breaks_before(next) {
                words.push(k);
            }
        }
        let fits = |k: usize| col + span(rest.get(..=k).unwrap_or_default()) <= width;
        let mut pick = None;
        for &k in &equals {
            if fits(k) && cont + span(rest.get(k + 1..).unwrap_or_default()) <= width {
                pick = Some(k);
            }
        }
        if pick.is_none() {
            let ok: Vec<(i64, usize)> = marks.iter().copied().filter(|&(_, k)| fits(k)).collect();
            if let Some(least) = ok.iter().map(|&(d, _)| d).min() {
                pick = ok.iter().filter(|&&(d, _)| d == least).map(|&(_, k)| k).max();
            } else {
                pick = words.iter().copied().filter(|&k| fits(k)).max();
                if pick.is_none() {
                    pick = marks.iter().map(|&(_, k)| k).chain(words.iter().copied()).min();
                }
            }
        }
        let Some(k) = pick else { break };
        let tail = rest.split_off((k + 1).min(rest.len()));
        rows.push(rest);
        rest = tail;
        col = cont;
    }
    rows.push(rest);
    rows
}

struct Printed {
    text: String,
    /// Each source token's (line, column) in the text, by token index.
    places: HashMap<usize, (u32, u32)>,
    /// For each line of the text, the source line it begins, or 0 for a
    /// blank line or one that continues a wrapped line.
    origins: Vec<u32>,
}

fn render(parsed: &Parsed, indent: usize, width: Option<usize>) -> Printed {
    let tokens = &parsed.tokens;
    let line_of = |i: usize| tokens.get(i).map_or(0, |t| t.pos.line);
    let (mut own, mut trailing): (Vec<&Comment>, BTreeMap<usize, Vec<&str>>) = (Vec::new(), BTreeMap::new());
    for c in &parsed.comments {
        if c.before == 0 || line_of(c.before - 1) != c.line {
            own.push(c);
        } else {
            trailing.entry(c.before - 1).or_default().push(&c.text);
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut origins: Vec<u32> = Vec::new();
    let mut places = HashMap::new();
    let mut own = own.into_iter().peekable();
    for line in &parsed.lines {
        let (depth, pieces) = match line {
            Line::Blank => {
                if out.last().is_some_and(|l| !l.is_empty()) {
                    out.push(String::new());
                    origins.push(0);
                }
                continue;
            }
            Line::Code { depth, pieces } => (*depth, pieces),
        };
        let lead = indent * depth;
        if let Some(first) = pieces.iter().map(|p| p.index).min() {
            while let Some(c) = own.next_if(|c| c.before <= first) {
                out.push(format!("{}{}", " ".repeat(lead), c.text));
                origins.push(c.line);
            }
        }
        let cont = lead + 2 * indent.max(1);
        let rows = match width {
            Some(w) => wrap(pieces, lead, cont, w),
            None => vec![pieces.clone()],
        };
        let mut trail: Vec<&str> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let line_no = u32::try_from(out.len() + 1).unwrap_or(u32::MAX);
            let mut col = if r == 0 { lead } else { cont };
            let mut s = " ".repeat(col);
            let mut prev: Option<&Piece> = None;
            for p in row {
                if let Some(a) = prev {
                    let g = gap(a, p);
                    s.push_str(&" ".repeat(g));
                    col += g;
                }
                places.insert(p.index, (line_no, u32::try_from(col + 1).unwrap_or(u32::MAX)));
                trail.extend(trailing.remove(&p.index).unwrap_or_default());
                s.push_str(&p.text);
                col += p.text.chars().count();
                prev = Some(p);
            }
            out.push(s);
            origins.push(match row.first() {
                Some(p) if r == 0 => line_of(p.index),
                Some(_) | None => 0,
            });
        }
        if let Some(last) = out.last_mut() {
            for c in trail {
                last.push(' ');
                last.push_str(c);
            }
        }
    }
    for c in own {
        out.push(c.text.clone());
        origins.push(c.line);
    }
    for c in trailing.into_values().flatten() {
        out.push(c.to_string());
        origins.push(0);
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
        origins.pop();
    }
    Printed { text: out.join("\n") + "\n", places, origins }
}

/// Where each source token, by its (line, column), moved to.
type Moved = HashMap<(u32, u32), (u32, u32)>;

/// The stored form of a program, and where its tokens moved to.
fn stored(src: &str) -> Option<(String, Moved)> {
    let parsed = parse(src)?;
    let printed = render(&parsed, 1, None);
    let moved = printed
        .places
        .iter()
        .filter_map(|(&i, &to)| parsed.tokens.get(i).map(|t| ((t.pos.line, t.pos.col), to)))
        .collect();
    Some((printed.text, moved))
}

/// A view: `indent` spaces a block and lines up to `width`, with the source
/// line each of its lines begins.
fn view(src: &str, indent: usize, width: Option<usize>) -> Option<(String, Vec<u32>)> {
    let parsed = parse(src)?;
    let printed = render(&parsed, indent, width);
    Some((printed.text, printed.origins))
}

/// `// expect: error CODE LINE[:COL]`: the code and the position, if any.
fn expect_header(first: &str) -> Option<(&str, Option<(u32, u32)>)> {
    let rest = first.strip_prefix("// expect: error ")?;
    let (code, place) = rest.split_once(' ')?;
    if code.is_empty() || code.contains(char::is_whitespace) {
        return None;
    }
    let number = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            None
        } else {
            s.parse().ok()
        }
    };
    match place.split_once(':') {
        Some((line, col)) => Some((code, Some((number(line)?, number(col)?)))),
        None => number(place).map(|_| (code, None)),
    }
}

/// Errors that printing the stored form removes: a test expecting one is
/// kept as written.
const FIXED_BY_FORMAT: &[&str] = &["bad_whitespace", "wrong_label"];

/// The stored form of a file's text, with its `// expect: error` header
/// moved to where the same token now stands.
fn format_text(src: &str) -> Option<String> {
    let (text, moved) = stored(src)?;
    let first = src.split('\n').next().unwrap_or_default();
    if let Some((code, Some(old))) = expect_header(first) {
        if let Some(&(line, col)) = moved.get(&old) {
            let rest = text.split_once('\n').map_or("", |(_, rest)| rest);
            return Some(format!("// expect: error {code} {line}:{col}\n{rest}"));
        }
    }
    Some(text)
}

/// The stored form of a file's text, for the language server: `None` if
/// it doesn't parse, or says `// format: off`.
pub fn stored_form(src: &str) -> Option<String> {
    if src.contains("\n// format: off\n") {
        return None;
    }
    format_text(src)
}

/// A code block in a document: a whole program, statements, or a
/// function's first line. `None` if it is none of these, or shows an error.
fn format_block(code: &str) -> Option<String> {
    if let Some((text, _)) = stored(code) {
        return Some(text);
    }
    if let Some((text, _)) = stored(&format!("function main\n{code}end function\n")) {
        let lines: Vec<&str> = text.split('\n').collect();
        let inner = lines.get(1..lines.len().saturating_sub(2)).unwrap_or_default();
        let body: Vec<&str> = inner.iter().map(|l| l.get(1..).unwrap_or_default()).collect();
        return Some(body.join("\n") + "\n");
    }
    let (text, _) = stored(&format!("{code}end function\n"))?;
    text.strip_suffix("end function\n").map(str::to_string)
}

/// A document with its ```motl blocks in the stored form.
fn format_markdown(src: &str) -> String {
    let mut out = String::new();
    let mut block: Option<String> = None;
    for line in src.split_inclusive('\n') {
        match block.as_mut() {
            None => {
                out.push_str(line);
                if line == "```motl\n" {
                    block = Some(String::new());
                }
            }
            Some(code) if line == "```" || line == "```\n" => {
                out.push_str(&format_block(code).unwrap_or_else(|| code.clone()));
                out.push_str(line);
                block = None;
            }
            Some(code) => code.push_str(line),
        }
    }
    if let Some(code) = block {
        out.push_str(&code);
    }
    out
}

fn motl_files(path: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    if !path.is_dir() {
        found.push(path.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    let mut entries: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            motl_files(&entry, found);
        } else if entry.extension().is_some_and(|e| e == "motl") {
            found.push(entry);
        }
    }
}

pub const USAGE: &str = "usage: motlc fmt [--check [--strict]] [--print] PATH...      the stored form (- reads standard input)
       motlc fmt --markdown [--check | --print] FILE.md... the ```motl blocks of documents
       motlc fmt --indent N [--width W] [--origins] FILE   a view: N spaces a block, lines up to W";

struct Options {
    check: bool,
    print: bool,
    strict: bool,
    markdown: bool,
    origins: bool,
    indent: Option<usize>,
    width: Option<usize>,
    paths: Vec<String>,
}

fn options(args: &[String]) -> Option<Options> {
    let mut o = Options {
        check: false,
        print: false,
        strict: false,
        markdown: false,
        origins: false,
        indent: None,
        width: None,
        paths: Vec::new(),
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--check" => o.check = true,
            "--print" => o.print = true,
            "--strict" => o.strict = true,
            "--markdown" => o.markdown = true,
            "--origins" => o.origins = true,
            "--indent" => o.indent = Some(it.next()?.parse().ok().filter(|&n| (1..=8).contains(&n))?),
            "--width" => o.width = Some(it.next()?.parse().ok()?),
            _ if a.starts_with("--") => return None,
            _ => o.paths.push(a.clone()),
        }
    }
    (!o.paths.is_empty()).then_some(o)
}

fn read(path: &str) -> std::io::Result<String> {
    if path == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)?;
        Ok(text)
    } else {
        std::fs::read_to_string(path)
    }
}

/// What `motlc fmt` prints and its exit status: 0, 1 for files to format or
/// a view that doesn't parse, 2 for a usage error.
pub fn run(args: &[String]) -> (String, String, u8) {
    let Some(o) = options(args) else { return (String::new(), USAGE.to_string() + "\n", 2) };
    let (mut out, mut err) = (String::new(), String::new());
    if o.indent.is_some() || o.width.is_some() {
        for path in &o.paths {
            let Ok(src) = read(path) else { return (out, format!("motlc: cannot read {path}\n"), 2) };
            let width = o.width.filter(|&w| w >= 20);
            match view(&src, o.indent.unwrap_or(1), width) {
                Some((text, origins)) => {
                    if o.origins {
                        let numbers: Vec<String> = origins.iter().map(u32::to_string).collect();
                        out.push_str(&numbers.join(" "));
                        out.push('\n');
                    }
                    out.push_str(&text);
                }
                None => return (out, format!("{path}: does not parse\n"), 1),
            }
        }
        return (out, err, 0);
    }
    let mut bad = 0;
    if o.markdown {
        for path in &o.paths {
            let Ok(src) = read(path) else { return (out, format!("motlc: cannot read {path}\n"), 2) };
            let text = format_markdown(&src);
            if o.print {
                out.push_str(&text);
            } else if text != src {
                if o.check {
                    out.push_str(&format!("{path}: a code block is not in the stored form\n"));
                    bad += 1;
                } else if std::fs::write(path, text).is_err() {
                    return (out, format!("motlc: cannot write {path}\n"), 2);
                }
            }
        }
        return (out, err, u8::from(bad > 0));
    }
    let mut files = Vec::new();
    for path in &o.paths {
        if path == "-" {
            files.push(std::path::PathBuf::from("-"));
        } else {
            motl_files(std::path::Path::new(path), &mut files);
        }
    }
    for file in files {
        let path = file.to_string_lossy().to_string();
        let Ok(src) = read(&path) else { continue };
        let first = src.split('\n').next().unwrap_or_default();
        let fixed = expect_header(first).is_some_and(|(code, _)| FIXED_BY_FORMAT.contains(&code));
        if src.contains("\n// format: off\n") || fixed {
            continue;
        }
        let Some(text) = format_text(&src) else {
            if o.strict {
                out.push_str(&format!("{path}: does not parse\n"));
                bad += 1;
            }
            if o.print {
                err.push_str(&format!("{path}: does not parse\n"));
                bad += 1;
            }
            continue;
        };
        if o.print {
            out.push_str(&text);
        } else if o.check {
            if text != src {
                out.push_str(&format!("{path}: not in the stored form\n"));
                bad += 1;
            }
        } else if text != src && std::fs::write(&file, text).is_err() {
            return (out, format!("motlc: cannot write {path}\n"), 2);
        }
    }
    if o.check {
        if bad == 0 {
            out.push_str("format: every file is in the stored form\n");
        } else {
            out.push_str(&format!("format: {bad} files to format\n"));
        }
    }
    (out, err, u8::from(bad > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(src: &str) -> Option<String> {
        let src = src.to_string();
        crate::on_big_stack(move || format_text(&src)).flatten()
    }

    #[test]
    fn prints_the_stored_form() {
        let src = "function   main\n    let total: i64 =\n add(left: 1, right: 2);  // three\n  print_i64(value: total);\nend function\n";
        let want = "function main\n let total: i64 = add(1, 2); // three\n print_i64(value: total);\nend function\n";
        assert_eq!(fmt(src).as_deref(), Some(want));
    }

    #[test]
    fn drops_a_label_that_repeats_the_name() {
        let src = "function show takes value: i64\nend function\n\nfunction main\n let value: i64 = 1;\n show(value: value);\nend function\n";
        assert!(fmt(src).is_some_and(|t| t.contains(" show(value);")));
    }

    #[test]
    fn moves_the_expected_error_with_its_token() {
        let src = "// expect: error undefined 3:3\nfunction main\n  nothing();\nend function\n";
        let want = "// expect: error undefined 3:2\nfunction main\n nothing();\nend function\n";
        assert_eq!(fmt(src).as_deref(), Some(want));
    }

    #[test]
    fn leaves_what_does_not_parse() {
        assert_eq!(fmt("function main\n"), None);
    }

    #[test]
    fn a_view_wraps_at_the_width() {
        let src = "function main\n print_i64(value: add(add(1, 2), add(3, 4)));\nend function\n";
        let (text, origins) = view(src, 4, Some(24)).expect("parses");
        assert!(text.lines().all(|l| l.chars().count() <= 24), "{text}");
        assert_eq!(origins.first(), Some(&1));
    }
}
