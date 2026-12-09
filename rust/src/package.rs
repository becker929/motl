//! Packages (SPEC.md section 12): `motl.toml`, then the modules under
//! `src/`, each lexed and parsed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::check::ModInfo;
use crate::error::{CompileError, Pos, Result};
use crate::lexer::KEYWORDS;

/// What `motl.toml` says.
pub struct Config {
    pub program: bool,
    /// The package name, and the position of its first character.
    pub name: String,
    pub name_pos: Pos,
    /// The stack budget in bytes (SPEC.md section 15.1).
    pub stack_budget: u64,
}

/// A single file's stack budget (SPEC.md section 15.1).
pub const SINGLE_FILE_STACK_BUDGET: u64 = 1_048_576;

const KEYS: [&str; 4] = ["name", "kind", "stack_budget", "lexicons"];

/// Texts that stand in for files on disk, by path: the language server's
/// unsaved documents.
pub type Overlay = HashMap<PathBuf, Vec<u8>>;

/// Where a package's files come from: the disk, with an overlay's texts
/// over it, or the overlay alone.
#[derive(Clone, Copy)]
struct Files<'a> {
    overlay: &'a Overlay,
    /// Read nothing from disk: the package is all in `overlay`.
    memory_only: bool,
}

fn read(path: &Path, files: Files) -> std::io::Result<Vec<u8>> {
    match files.overlay.get(path) {
        Some(bytes) => Ok(bytes.clone()),
        None if files.memory_only => Err(std::io::ErrorKind::NotFound.into()),
        None => std::fs::read(path),
    }
}

fn at(pos: Pos, key: &str, vars: &[(&str, &str)]) -> CompileError {
    let mut e = CompileError::new(key, pos, vars);
    e.path = Some("motl.toml".to_string());
    e
}

/// The `ident` pattern of SPEC.md section 3.
pub fn is_ident(word: &str) -> bool {
    let b = word.as_bytes();
    (2..=31).contains(&b.len())
        && b.first().is_some_and(u8::is_ascii_lowercase)
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
        && !word.ends_with('_')
        && !word.contains("__")
}

fn config(dir: &Path, building: bool, files: Files) -> Result<Config> {
    let Ok(bytes) = read(&dir.join("motl.toml"), files) else {
        return Err(at(Pos::START, "bad_config.missing", &[]));
    };
    config_text(&bytes, building)
}

/// `motl.toml`, from its bytes.
pub fn config_text(bytes: &[u8], building: bool) -> Result<Config> {
    let source = crate::source::load(bytes).map_err(|mut e| {
        e.path = Some("motl.toml".to_string());
        e
    })?;
    if let Some(i) = source.chars.iter().position(|&c| c == '\t') {
        return Err(at(source.pos(i), "bad_whitespace.tab", &[]));
    }
    let text: String = source.chars.iter().collect();
    let mut seen = 0;
    let mut program = true;
    let mut name = String::new();
    let mut name_pos = Pos::START;
    let mut stack_budget = SINGLE_FILE_STACK_BUDGET;
    for (n, line) in text.split('\n').enumerate() {
        let line_no = u32::try_from(n).map_or(u32::MAX, |n| n.saturating_add(1));
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let start = Pos { line: line_no, col: 1 };
        let Some((key, value)) = line.split_once(" = ") else {
            return Err(at(start, "bad_config.line", &[]));
        };
        if key.is_empty() || key.contains(' ') || key.contains('=') || value.is_empty() || value.starts_with(' ') {
            return Err(at(start, "bad_config.line", &[]));
        }
        if !KEYS.contains(&key) {
            return Err(at(start, "bad_config.unknown_key", &[("key", key)]));
        }
        let Some(&expected_key) = KEYS.get(seen) else {
            return Err(at(start, "bad_config.line", &[]));
        };
        if key != expected_key {
            return Err(at(start, "bad_config.order", &[("expected_key", expected_key), ("key", key)]));
        }
        let value_pos = Pos { line: line_no, col: col_after(key, 4) };
        match key {
            "name" => {
                let quoted = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).filter(|v| is_ident(v));
                let Some(quoted) = quoted else {
                    return Err(at(value_pos, "bad_config.name", &[]));
                };
                name = quoted.to_string();
                name_pos = Pos { line: line_no, col: value_pos.col.saturating_add(1) };
            }
            "lexicons" => lexicons(value, value_pos)?,
            "kind" => match value {
                "\"program\"" => program = true,
                "\"library\"" => {
                    if building {
                        return Err(at(value_pos, "bad_config.library_build", &[]));
                    }
                    program = false;
                }
                _ => return Err(at(value_pos, "bad_config.kind", &[])),
            },
            _ => {
                let budget = value.parse::<u64>().ok().filter(|v| (4096..=67108864).contains(v));
                let ok = value.bytes().all(|b| b.is_ascii_digit()) && !value.starts_with('0') && value.len() <= 9;
                match budget {
                    Some(budget) if ok => stack_budget = budget,
                    Some(_) | None => return Err(at(value_pos, "bad_config.budget", &[])),
                }
            }
        }
        seen += 1;
    }
    if let Some(expected_key) = KEYS.get(seen) {
        return Err(at(source.end_pos(), "bad_config.missing_key", &[("expected_key", expected_key)]));
    }
    Ok(Config { program, name, name_pos, stack_budget })
}

/// The column `offset` code points after the end of `text`, which starts
/// at column 1.
fn col_after(text: &str, offset: u32) -> u32 {
    u32::try_from(text.chars().count()).map_or(u32::MAX, |n| n.saturating_add(offset))
}

/// The `lexicons` value (SPEC.md section 12.1): `[]` or `["a", "b"]`.
fn lexicons(value: &str, value_pos: Pos) -> Result<()> {
    let bad = || Err(at(value_pos, "bad_config.lexicons", &[]));
    let Some(inside) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
        return bad();
    };
    // (offset in `value`, name) of each entry
    let mut entries: Vec<(usize, &str)> = Vec::new();
    let mut rest = inside;
    let mut offset = 1;
    while !rest.is_empty() {
        let Some(after_quote) = rest.strip_prefix('"') else { return bad() };
        let len = after_quote.bytes().take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit()).count();
        let (name, after_name) = after_quote.split_at_checked(len).unwrap_or(("", after_quote));
        let starts_with_letter = name.bytes().next().is_some_and(|b| b.is_ascii_lowercase());
        let Some(after_entry) = after_name.strip_prefix('"').filter(|_| starts_with_letter) else {
            return bad();
        };
        entries.push((offset + 1, name));
        offset += len + 2;
        if after_entry.is_empty() {
            break;
        }
        let Some(next) = after_entry.strip_prefix(", ").filter(|n| !n.is_empty()) else { return bad() };
        rest = next;
        offset += 2;
    }
    let mut listed: Vec<&str> = Vec::new();
    for (s, lexicon) in entries {
        let col = u32::try_from(s).map_or(u32::MAX, |s| value_pos.col.saturating_add(s).saturating_sub(1));
        let pos = Pos { line: value_pos.line, col };
        let Some(index) = crate::words::lexicon_index(lexicon) else {
            return Err(at(pos, "bad_config.unknown_lexicon", &[("lexicon", lexicon)]));
        };
        if listed.contains(&lexicon) {
            return Err(at(pos, "bad_config.duplicate_lexicon", &[("lexicon", lexicon)]));
        }
        listed.push(lexicon);
        crate::words::use_lexicon(index);
    }
    Ok(())
}

/// `glossary.txt` (SPEC.md section 12.3), if the package has one.
fn glossary(dir: &Path, files: Files) -> Result<()> {
    let Ok(bytes) = read(&dir.join("glossary.txt"), files) else {
        return Ok(());
    };
    glossary_text(&bytes)
}

/// `glossary.txt`, from its bytes.
pub fn glossary_text(bytes: &[u8]) -> Result<()> {
    let in_glossary = |mut e: CompileError| {
        e.path = Some("glossary.txt".to_string());
        e
    };
    let source = crate::source::load(bytes).map_err(in_glossary)?;
    if let Some((i, &c)) = source.chars.iter().enumerate().find(|(_, &c)| c == '\t' || c == '\r') {
        let key = if c == '\t' { "bad_whitespace.tab" } else { "bad_whitespace.carriage_return" };
        return Err(in_glossary(CompileError::new(key, source.pos(i), &[])));
    }
    let text: String = source.chars.iter().collect();
    let mut defined: Vec<(String, u32)> = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        let line_no = u32::try_from(n).map_or(u32::MAX, |n| n.saturating_add(1));
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let start = Pos { line: line_no, col: 1 };
        let w = line.bytes().take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).count();
        let (word, after) = line.split_at_checked(w).unwrap_or(("", line));
        // `word: meaning`, the meaning starting with something other than a space
        let meaning = after.strip_prefix(": ").filter(|m| !m.is_empty() && !m.starts_with(' '));
        let starts_with_letter = word.bytes().next().is_some_and(|b| b.is_ascii_lowercase());
        if w > 31 || !starts_with_letter || meaning.is_none() {
            return Err(in_glossary(CompileError::new("bad_config.glossary_line", start, &[])));
        }
        // another meaning of the word just defined
        if defined.last().is_some_and(|(d, _)| d == word) {
            continue;
        }
        if let Some((_, first)) = defined.iter().find(|(d, _)| d == word) {
            let first = first.to_string();
            return Err(in_glossary(CompileError::new("bad_config.glossary_duplicate", start, &[("word", word), ("line", &first)])));
        }
        defined.push((word.to_string(), line_no));
        crate::words::add_glossary_word(word);
    }
    Ok(())
}

/// The `.motl` files under `dir`, as paths relative to it. A directory
/// reached again through a link, inside itself, is not walked again: it
/// would never end.
fn collect(dir: &Path, rel: &str, out: &mut Vec<String>, open: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let real = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if open.contains(&real) {
        return;
    }
    open.push(real);
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if path.is_dir() {
            collect(&path, &child, out, open);
        } else if name.ends_with(".motl") {
            out.push(child);
        }
    }
    open.pop();
}

/// Parses one source file into a module.
pub fn module(bytes: &[u8], path: String, file: Option<String>, line_path: String, ids: crate::ast::Ids) -> Result<ModInfo> {
    let set_path = |mut e: CompileError| {
        e.path = file.clone();
        e
    };
    let source = crate::source::load(bytes).map_err(set_path)?;
    let (tokens, lex_error) = crate::lexer::lex(&source);
    let ast = crate::parser::parse(tokens, &source.chars, lex_error, ids).map_err(set_path)?;
    let c_prefix = if path == "main" { "m_".to_string() } else { format!("m_{}__", path.replace('.', "__")) };
    Ok(ModInfo {
        path,
        file,
        line_path,
        ast,
        use_names: Default::default(),
        items: Default::default(),
        c_prefix,
    })
}

/// The `.motl` files under `src/` in a package held in memory, as paths
/// relative to `src`.
fn listed(overlay: &Overlay) -> Vec<String> {
    let src = Path::new("src");
    let under = overlay.keys().filter_map(|path| path.strip_prefix(src).ok());
    under.filter_map(Path::to_str).filter(|f| f.ends_with(".motl")).map(str::to_string).collect()
}

/// Loads a package: its configuration and every module, in module order.
pub fn load(dir_text: &str, building: bool) -> Result<(Config, Vec<ModInfo>)> {
    load_overlaid(dir_text, building, &Overlay::new())
}

/// [`load`], reading a file's text from `overlay` when it is there.
pub fn load_overlaid(dir_text: &str, building: bool, overlay: &Overlay) -> Result<(Config, Vec<ModInfo>)> {
    load_from(dir_text, building, Files { overlay, memory_only: false })
}

/// [`load`] for a package held in memory, each file by its path in the
/// package: `motl.toml`, `glossary.txt`, `src/main.motl`. Nothing is read
/// from disk.
pub fn load_memory(files: &Overlay, building: bool) -> Result<(Config, Vec<ModInfo>)> {
    load_from("", building, Files { overlay: files, memory_only: true })
}

fn load_from(dir_text: &str, building: bool, source: Files) -> Result<(Config, Vec<ModInfo>)> {
    let dir = PathBuf::from(dir_text);
    let cfg = config(&dir, building, source)?;
    glossary(&dir, source)?;
    if let Some(mut e) = crate::words::check(&cfg.name, cfg.name_pos) {
        e.path = Some("motl.toml".to_string());
        return Err(e);
    }
    let mut files = Vec::new();
    if source.memory_only {
        files = listed(source.overlay);
    } else {
        collect(&dir.join("src"), "", &mut files, &mut Vec::new());
    }
    let mut named: Vec<(String, String)> = files
        .into_iter()
        .map(|f| (f.strip_suffix(".motl").unwrap_or(&f).replace('/', "."), f.clone()))
        .collect();
    named.sort();
    for (module, file) in &named {
        if let Some(part) = module.split('.').find(|p| !is_ident(p) || KEYWORDS.contains(p)) {
            let mut e = CompileError::new("bad_module_name", Pos::START, &[("part", part)]);
            e.path = Some(format!("src/{file}"));
            return Err(e);
        }
        for part in module.split('.') {
            if let Some(mut e) = crate::words::check(part, Pos::START) {
                e.path = Some(format!("src/{file}"));
                return Err(e);
            }
        }
    }
    let mut modules = Vec::new();
    for (module_path, file) in named {
        let rel = format!("src/{file}");
        let line_path = if dir_text.ends_with('/') { format!("{dir_text}{rel}") } else { format!("{dir_text}/{rel}") };
        let bytes = read(&dir.join(&rel), source).unwrap_or_default();
        let ids = modules.last().map_or_else(crate::ast::Ids::default, |m: &ModInfo| m.ast.ids);
        modules.push(module(&bytes, module_path, Some(rel), line_path, ids)?);
    }
    Ok((cfg, modules))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_number_their_nodes_apart() {
        crate::words::reset();
        // a cycle is found later, by the checker; the three modules load
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/pkg/module_cycle");
        let (_, modules) = load(dir, true).expect("loads");
        assert!(modules.len() > 1);
        let mut from = crate::ast::Ids::default();
        for m in &modules {
            assert!(m.ast.ids.expr > from.expr && m.ast.ids.stmt > from.stmt && m.ast.ids.path > from.path);
            from = m.ast.ids;
        }
    }

    fn config_error(text: &str) -> Option<(String, u32, u32)> {
        crate::words::reset();
        config_text(text.as_bytes(), true).err().map(|e| (e.code, e.pos.line, e.pos.col))
    }

    #[test]
    fn a_good_config() {
        crate::words::reset();
        let cfg = config_text(b"# a package\nname = \"http_server\"\nkind = \"program\"\nstack_budget = 262144\nlexicons = [\"net\", \"time\"]\n", true)
            .expect("valid");
        assert!(cfg.program);
        assert_eq!(cfg.name, "http_server");
        assert_eq!(cfg.name_pos, Pos { line: 2, col: 9 });
    }

    #[test]
    fn config_errors_point_at_the_problem() {
        let base = "name = \"app\"\nkind = \"program\"\nstack_budget = 4096\n";
        let bad = |code: &str, line: u32, col: u32| Some((code.to_string(), line, col));
        assert_eq!(config_error(&format!("{base}lexicons = []\n")), None);
        assert_eq!(config_error(base), bad("bad_config", 3, 20), "a missing key, at the last character");
        assert_eq!(config_error("kind = \"program\"\n"), bad("bad_config", 1, 1), "out of order");
        assert_eq!(config_error(&format!("{base}lexicons = [\"net\",\"time\"]\n")), bad("bad_config", 4, 12));
        assert_eq!(config_error(&format!("{base}lexicons = [\"net\", \"nope\"]\n")), bad("bad_config", 4, 20));
        assert_eq!(config_error(&format!("{base}lexicons = [\"net\", \"net\"]\n")), bad("bad_config", 4, 20));
        assert_eq!(config_error(&format!("{base}lexicons = [\"net\", ]\n")), bad("bad_config", 4, 12));
        assert_eq!(config_error("name = \"App\"\n"), bad("bad_config", 1, 8));
        assert_eq!(config_error("name = \"\n"), bad("bad_config", 1, 8));
        assert_eq!(config_error("name = \"app\"\nkind = \"library\"\n"), bad("bad_config", 2, 8), "can't build a library");
        assert_eq!(config_error("name = \"app\"\nkind = \"program\"\nstack_budget = 99\n"), bad("bad_config", 3, 16));
        assert_eq!(config_error("name=\"app\"\n"), bad("bad_config", 1, 1));
    }

    #[test]
    fn glossary_lines() {
        let error = |text: &str| {
            crate::words::reset();
            glossary_text(text.as_bytes()).err().map(|e| (e.code, e.pos.line))
        };
        assert_eq!(error("# words\nzorp: a made-up word\n\nquux: another\n"), None);
        assert_eq!(error("zorp a word\n"), Some(("bad_config".to_string(), 1)));
        assert_eq!(error("zorp:  two spaces\n"), Some(("bad_config".to_string(), 1)));
        assert_eq!(error("zorp:\n"), Some(("bad_config".to_string(), 1)));
        assert_eq!(error("value: a meaning of a lexicon word\n"), None);
        assert_eq!(error("zorp: one\nzorp: two\n"), None);
        assert_eq!(error("zorp: one\nquux: two\nzorp: three\n"), Some(("bad_config".to_string(), 3)));
        assert_eq!(error("zorp:\tone\n"), Some(("bad_whitespace".to_string(), 1)));
    }

    #[test]
    fn module_names_follow_the_ident_pattern() {
        assert!(is_ident("http"));
        assert!(is_ident("net_2"));
        assert!(!is_ident("x"));
        assert!(!is_ident("Http"));
        assert!(!is_ident("a__b"));
        assert!(!is_ident("trailing_"));
    }
}
