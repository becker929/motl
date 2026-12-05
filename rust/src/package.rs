//! Packages (SPEC.md section 12): `motl.toml`, then the modules under
//! `src/`, each lexed and parsed.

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
}

const KEYS: [&str; 4] = ["name", "kind", "stack_budget", "lexicons"];

fn at(pos: Pos, key: &str, vars: &[(&str, &str)]) -> CompileError {
    let mut e = CompileError::new(key, pos, vars);
    e.path = Some("motl.toml".to_string());
    e
}

/// The `ident` pattern of SPEC.md section 3.
pub fn is_ident(word: &str) -> bool {
    let b = word.as_bytes();
    (2..=31).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
        && !word.ends_with('_')
        && !word.contains("__")
}

fn config(dir: &Path, building: bool) -> Result<Config> {
    let Ok(bytes) = std::fs::read(dir.join("motl.toml")) else {
        return Err(at(Pos::START, "bad_config.missing", &[]));
    };
    let source = crate::source::load(&bytes).map_err(|mut e| {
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
    for (n, line) in text.split('\n').enumerate() {
        let line_no = n as u32 + 1;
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
        if seen >= KEYS.len() {
            return Err(at(start, "bad_config.line", &[]));
        }
        if key != KEYS[seen] {
            return Err(at(start, "bad_config.order", &[("expected_key", KEYS[seen]), ("key", key)]));
        }
        let value_pos = Pos { line: line_no, col: key.chars().count() as u32 + 4 };
        match key {
            "name" => {
                let ok = value.len() >= 2
                    && value.starts_with('"')
                    && value.ends_with('"')
                    && is_ident(&value[1..value.len() - 1]);
                if !ok {
                    return Err(at(value_pos, "bad_config.name", &[]));
                }
                name = value[1..value.len() - 1].to_string();
                name_pos = Pos { line: line_no, col: value_pos.col + 1 };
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
                let ok = value.bytes().all(|b| b.is_ascii_digit())
                    && !value.starts_with('0')
                    && value.len() <= 9
                    && value.parse::<u64>().is_ok_and(|v| (4096..=67108864).contains(&v));
                if !ok {
                    return Err(at(value_pos, "bad_config.budget", &[]));
                }
            }
        }
        seen += 1;
    }
    if seen < KEYS.len() {
        return Err(at(source.end_pos(), "bad_config.missing_key", &[("expected_key", KEYS[seen])]));
    }
    Ok(Config { program, name, name_pos })
}

/// The `lexicons` value (SPEC.md section 12.1): `[]` or `["a", "b"]`.
fn lexicons(value: &str, value_pos: Pos) -> Result<()> {
    let bad = || Err(at(value_pos, "bad_config.lexicons", &[]));
    let b = value.as_bytes();
    let n = b.len();
    if n < 2 || b[0] != b'[' || b[n - 1] != b']' {
        return bad();
    }
    // (start, name) of each entry
    let mut entries: Vec<(usize, &str)> = Vec::new();
    if n > 2 {
        let mut k = 1;
        loop {
            if b[k] != b'"' {
                return bad();
            }
            let s = k + 1;
            let mut e = s;
            while e < n - 1 && (b[e].is_ascii_lowercase() || b[e].is_ascii_digit()) {
                e += 1;
            }
            if e == s || !b[s].is_ascii_lowercase() || b[e] != b'"' {
                return bad();
            }
            entries.push((s, &value[s..e]));
            k = e + 1;
            if k == n - 1 {
                break;
            }
            if k + 1 >= n || b[k] != b',' || b[k + 1] != b' ' {
                return bad();
            }
            k += 2;
        }
    }
    let mut listed: Vec<&str> = Vec::new();
    for (s, lexicon) in entries {
        let pos = Pos { line: value_pos.line, col: value_pos.col + s as u32 - 1 };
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
fn glossary(dir: &Path) -> Result<()> {
    let Ok(bytes) = std::fs::read(dir.join("glossary.txt")) else {
        return Ok(());
    };
    let in_glossary = |mut e: CompileError| {
        e.path = Some("glossary.txt".to_string());
        e
    };
    let source = crate::source::load(&bytes).map_err(in_glossary)?;
    if let Some(i) = source.chars.iter().position(|&c| c == '\t' || c == '\r') {
        let key = if source.chars[i] == '\t' { "bad_whitespace.tab" } else { "bad_whitespace.carriage_return" };
        return Err(in_glossary(CompileError::new(key, source.pos(i), &[])));
    }
    let text: String = source.chars.iter().collect();
    let mut defined: Vec<(String, u32)> = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        let line_no = n as u32 + 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let start = Pos { line: line_no, col: 1 };
        let b = line.as_bytes();
        let w = b.iter().take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).count();
        if w == 0 || w > 31 || !b[0].is_ascii_lowercase() || w + 2 >= b.len() || b[w] != b':' || b[w + 1] != b' ' || b[w + 2] == b' ' {
            return Err(in_glossary(CompileError::new("bad_config.glossary_line", start, &[])));
        }
        let word = &line[..w];
        if let Some(l) = crate::words::lexicon_of(word) {
            let lexicon = crate::lexicon_data::NAMES[l];
            return Err(in_glossary(CompileError::new("bad_config.glossary_known", start, &[("word", word), ("lexicon", lexicon)])));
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

fn collect(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if path.is_dir() {
            collect(&path, &child, out);
        } else if name.ends_with(".motl") {
            out.push(child);
        }
    }
}

/// Parses one source file into a module.
pub fn module(bytes: &[u8], path: String, file: Option<String>, line_path: String) -> Result<ModInfo> {
    let set_path = |mut e: CompileError| {
        e.path = file.clone();
        e
    };
    let source = crate::source::load(bytes).map_err(set_path)?;
    let (tokens, lex_error) = crate::lexer::lex(&source);
    let ast = crate::parser::parse(tokens, &source.chars, lex_error).map_err(set_path)?;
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

/// Loads a package: its configuration and every module, in module order.
pub fn load(dir_text: &str, building: bool) -> Result<(Config, Vec<ModInfo>)> {
    let dir = PathBuf::from(dir_text);
    let cfg = config(&dir, building)?;
    glossary(&dir)?;
    if let Some(mut e) = crate::words::check(&cfg.name, cfg.name_pos) {
        e.path = Some("motl.toml".to_string());
        return Err(e);
    }
    let mut files = Vec::new();
    collect(&dir.join("src"), "", &mut files);
    let mut named: Vec<(String, String)> =
        files.into_iter().map(|f| (f[..f.len() - ".motl".len()].replace('/', "."), f)).collect();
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
        let bytes = std::fs::read(dir.join(&rel)).unwrap_or_default();
        modules.push(module(&bytes, module_path, Some(rel), line_path)?);
    }
    Ok((cfg, modules))
}
