//! Packages (SPEC.md section 12): `motl.toml`, then the modules under
//! `src/`, each lexed and parsed.

use std::path::{Path, PathBuf};

use crate::check::ModInfo;
use crate::error::{CompileError, Pos, Result};
use crate::lexer::KEYWORDS;

/// What `motl.toml` says.
pub struct Config {
    pub program: bool,
}

const KEYS: [&str; 3] = ["name", "kind", "stack_budget"];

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
            }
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
    Ok(Config { program })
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
