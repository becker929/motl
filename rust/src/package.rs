//! Packages (SPEC.md section 12): `motl.toml`, then the modules under
//! `src/`, each lexed and parsed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast::{Expr, ExprId, ExprKind};
use crate::check::{DataError, ModInfo};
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
    /// The folders of the packages it uses (SPEC.md section 12.4), as
    /// written, each with the position of its opening quote.
    pub uses: Vec<(String, Pos)>,
    /// The folders of data files it may read (SPEC.md section 12.5), as
    /// written, each with the position of its opening quote.
    pub data: Vec<(String, Pos)>,
}

/// A single file's stack budget (SPEC.md section 15.1).
pub const SINGLE_FILE_STACK_BUDGET: u64 = 1_048_576;

const KEYS: [&str; 6] = ["name", "kind", "stack_budget", "lexicons", "uses", "data"];

/// How many keys every `motl.toml` has: `uses` and `data` may be left out.
const REQUIRED_KEYS: usize = 4;

/// The most bytes a data file may have (SPEC.md section 12.5).
const DATA_FILE_ROOM: u64 = 16_777_216;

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
    // The place in KEYS of the first key that may come next.
    let mut next = 0;
    let mut program = true;
    let mut name = String::new();
    let mut name_pos = Pos::START;
    let mut stack_budget = SINGLE_FILE_STACK_BUDGET;
    let mut uses = Vec::new();
    let mut data = Vec::new();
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
        let Some(&expected_key) = KEYS.get(next) else {
            return Err(at(start, "bad_config.line", &[]));
        };
        // A key left out may only be one of the last, which may be.
        let place = KEYS.iter().position(|k| *k == key).unwrap_or(KEYS.len());
        let in_order = if next < REQUIRED_KEYS { place == next } else { place >= next };
        if !in_order {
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
            "uses" => uses = folder_list(value, value_pos, "bad_config.uses", "bad_config.uses_twice")?,
            "data" => data = folder_list(value, value_pos, "bad_config.data", "bad_config.data_twice")?,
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
        next = place + 1;
    }
    if let Some(expected_key) = KEYS.get(next).filter(|_| next < REQUIRED_KEYS) {
        return Err(at(source.end_pos(), "bad_config.missing_key", &[("expected_key", expected_key)]));
    }
    Ok(Config { program, name, name_pos, stack_budget, uses, data })
}

/// The entries of a list value, `[]` or `["a", "b"]`: each entry's offset
/// in `value` (of its opening quote, from 0) and its text, or `None` if
/// the value doesn't have that shape. `allowed` says which bytes an entry
/// may hold.
fn quoted_list(value: &str, allowed: impl Fn(u8) -> bool) -> Option<Vec<(usize, &str)>> {
    let inside = value.strip_prefix('[')?.strip_suffix(']')?;
    let mut entries = Vec::new();
    let mut rest = inside;
    let mut offset = 1;
    while !rest.is_empty() {
        let after_quote = rest.strip_prefix('"')?;
        let len = after_quote.bytes().take_while(|&b| allowed(b)).count();
        let (entry, after_entry) = after_quote.split_at_checked(len)?;
        let after_entry = after_entry.strip_prefix('"')?;
        entries.push((offset, entry));
        offset += len + 2;
        if after_entry.is_empty() {
            break;
        }
        rest = after_entry.strip_prefix(", ").filter(|n| !n.is_empty())?;
        offset += 2;
    }
    Some(entries)
}

/// The `uses` or `data` value (SPEC.md section 12.1): `[]` or
/// `["../front"]`. `shape` and `twice` are the keys of its errors.
fn folder_list(value: &str, value_pos: Pos, shape: &str, twice: &str) -> Result<Vec<(String, Pos)>> {
    let bad = || at(value_pos, shape, &[]);
    let folder = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'/');
    let entries = quoted_list(value, folder).ok_or_else(bad)?;
    let mut out: Vec<(String, Pos)> = Vec::new();
    for (offset, entry) in entries {
        let parts: Vec<&str> = entry.split('/').collect();
        let names_after = parts.iter().skip_while(|p| **p == "..").all(|p| is_ident(p));
        if entry.is_empty() || !names_after || parts.last().is_none_or(|p| *p == "..") {
            return Err(bad());
        }
        let col = u32::try_from(offset).map_or(u32::MAX, |s| value_pos.col.saturating_add(s));
        let pos = Pos { line: value_pos.line, col };
        if out.iter().any(|(f, _)| f == entry) {
            return Err(at(pos, twice, &[("folder", entry)]));
        }
        out.push((entry.to_string(), pos));
    }
    Ok(out)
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
    // Each entry: its line, its word and its meaning.
    let mut entries: Vec<(u32, &str, &str)> = Vec::new();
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
        entries.push((line_no, word, meaning.unwrap_or("")));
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
    synonyms(&entries).map_err(in_glossary)?;
    clashes(&entries).map_err(in_glossary)
}

/// The synonyms of a glossary (SPEC.md section 12.3), entry by entry: a
/// meaning that is one word of the package, or the same text as another
/// word's meaning, in the glossary or a lexicon the package uses.
fn synonyms(entries: &[(u32, &str, &str)]) -> Result<()> {
    // An entry for a plural of a word means what the word means: it is
    // left out, both ways.
    let plural = |word: &str| word.strip_suffix('s').filter(|stem| stem.len() > 1).is_some_and(crate::words::is_listed);
    let entries: Vec<(u32, &str, &str)> = entries.iter().copied().filter(|&(_, word, _)| !plural(word)).collect();
    for &(line, word, meaning) in &entries {
        let col = u32::try_from(word.len()).map_or(u32::MAX, |w| w.saturating_add(3));
        let pos = Pos { line, col };
        let one_word = meaning.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && meaning.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if one_word && crate::words::is_word(meaning) {
            return Err(CompileError::new("synonym.word", pos, &[("word", word), ("other", meaning)]));
        }
        if let Some(&(other_line, other, _)) = entries.iter().find(|&&(_, w, m)| w != word && m == meaning) {
            let other_line = other_line.to_string();
            let vars = [("word", word), ("other", other), ("line", other_line.as_str()), ("meaning", meaning)];
            return Err(CompileError::new("synonym.same", pos, &vars));
        }
        if let Some((other, lexicon)) = crate::words::lexicon_synonym(word, meaning) {
            let vars = [("word", word), ("other", other), ("lexicon", lexicon), ("meaning", meaning)];
            return Err(CompileError::new("synonym.lexicon", pos, &vars));
        }
    }
    Ok(())
}

/// Each word of a glossary, in file order, against the glossaries of the
/// packages checked before this one (SPEC.md section 12.3): `word_clash`
/// where its meanings differ. Then its meanings are kept.
fn clashes(entries: &[(u32, &str, &str)]) -> Result<()> {
    let mut k = 0;
    while let Some(&(line, word, _)) = entries.get(k) {
        let meanings: Vec<String> =
            entries.iter().skip(k).take_while(|&&(_, w, _)| w == word).map(|&(_, _, m)| m.to_string()).collect();
        k += meanings.len();
        if let Some((other, theirs)) = crate::words::clash(word, &meanings) {
            let package = crate::words::package_name();
            let vars = [
                ("word", word),
                ("package", package.as_str()),
                ("other", other.as_str()),
                ("meaning", &meanings.join("; ")),
                ("other_meaning", &theirs.join("; ")),
            ];
            return Err(CompileError::new("word_clash", Pos { line, col: 1 }, &vars));
        }
        crate::words::add_glossary_meanings(word, meanings);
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
        package: 0,
        prefix: String::new(),
        used_packages: Vec::new(),
        data: HashMap::new(),
    })
}

/// The `.motl` files under `src` (a package's `src/`, from the first
/// package) in packages held in memory, as paths relative to it.
fn listed(overlay: &Overlay, src: &str) -> Vec<String> {
    let src = Path::new(src);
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

/// A package being loaded (SPEC.md section 12.4).
struct Pkg {
    name: String,
    /// The folder as the first package names it: `` for itself,
    /// `../front` for a used one.
    rel: String,
    /// The folder, for telling packages apart.
    real: PathBuf,
    program: bool,
    /// The packages it uses, by number.
    uses: Vec<usize>,
    /// Its modules: (path in the package, file under `src/`).
    modules: Vec<(String, String)>,
    /// Its folders of data files, as `motl.toml` writes them.
    data: Vec<String>,
}

struct Loader<'a> {
    dir_text: &'a str,
    source: Files<'a>,
    building: bool,
    packages: Vec<Pkg>,
    /// The folders of the packages being loaded, outermost first.
    loading: Vec<PathBuf>,
}

/// `path`, relative to the first package, with `.` and `name/..` taken
/// out: `../front/../util` is `../util`.
fn tidy(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// `rel/name`, or `name` when `rel` is the first package's folder.
fn under(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.to_string()
    } else {
        format!("{rel}/{name}")
    }
}

impl Loader<'_> {
    fn dir(&self, rel: &str) -> PathBuf {
        let base = PathBuf::from(self.dir_text);
        if rel.is_empty() {
            base
        } else {
            base.join(rel)
        }
    }

    /// The folder of the package at `rel`, for telling packages apart.
    fn real(&self, rel: &str) -> PathBuf {
        let dir = self.dir(rel);
        if self.source.memory_only {
            return PathBuf::from(tidy(&dir.to_string_lossy()));
        }
        std::fs::canonicalize(&dir).unwrap_or_else(|_| PathBuf::from(tidy(&dir.to_string_lossy())))
    }

    /// An error in the package at `rel`: its path from the first package.
    fn moved(rel: &str, mut e: CompileError) -> CompileError {
        if !rel.is_empty() {
            e.path = e.path.map(|p| under(rel, &p));
        }
        e
    }

    /// Loads the package at `rel` and the packages it uses, depth first
    /// (SPEC.md section 11.1 step 1). Returns its number.
    fn package(&mut self, rel: &str) -> Result<usize> {
        let dir = self.dir(rel);
        let first = self.packages.is_empty();
        if !first {
            crate::words::begin_package();
        }
        let building = first && self.building;
        let cfg = config(&dir, building, self.source).map_err(|e| Self::moved(rel, e))?;
        self.data_folders(rel, &cfg.data)?;
        crate::words::name_package(&cfg.name);
        glossary(&dir, self.source).map_err(|e| Self::moved(rel, e))?;
        if let Some(mut e) = crate::words::check(&cfg.name, cfg.name_pos) {
            e.path = Some("motl.toml".to_string());
            return Err(Self::moved(rel, e));
        }
        let mut files = Vec::new();
        if self.source.memory_only {
            files = listed(self.source.overlay, &under(rel, "src"));
        } else {
            collect(&dir.join("src"), "", &mut files, &mut Vec::new());
        }
        let mut named: Vec<(String, String)> = files
            .into_iter()
            .map(|f| (f.strip_suffix(".motl").unwrap_or(&f).replace('/', "."), f.clone()))
            .collect();
        named.sort();
        for (module, file) in &named {
            let in_src = |mut e: CompileError| {
                e.path = Some(under(rel, &format!("src/{file}")));
                e
            };
            if let Some(part) = module.split('.').find(|p| !is_ident(p) || KEYWORDS.contains(p)) {
                return Err(in_src(CompileError::new("bad_module_name", Pos::START, &[("part", part)])));
            }
            for part in module.split('.') {
                if let Some(e) = crate::words::check(part, Pos::START) {
                    return Err(in_src(e));
                }
            }
        }
        let index = self.packages.len();
        let real = self.real(rel);
        self.packages.push(Pkg { name: cfg.name.clone(), rel: rel.to_string(), real: real.clone(), program: cfg.program, uses: Vec::new(), modules: named, data: cfg.data.iter().map(|(f, _)| f.clone()).collect() });
        self.loading.push(real);
        let in_toml = |pos: Pos, key: &str, vars: &[(&str, &str)]| Self::moved(rel, at(pos, key, vars));
        for (folder, pos) in &cfg.uses {
            let used_rel = tidy(&under(rel, folder));
            let used_real = self.real(&used_rel);
            if self.loading.contains(&used_real) {
                return Err(in_toml(*pos, "bad_config.uses_cycle", &[("name", folder)]));
            }
            let used = match self.packages.iter().position(|p| p.real == used_real) {
                Some(used) => used,
                None => {
                    if read(&self.dir(&used_rel).join("motl.toml"), self.source).is_err() {
                        return Err(in_toml(*pos, "bad_config.uses_missing", &[("folder", folder)]));
                    }
                    let used = self.package(&used_rel)?;
                    crate::words::select(index);
                    used
                }
            };
            let Some(info) = self.packages.get(used) else { return Err(CompileError::bug(*pos)) };
            if info.program {
                return Err(in_toml(*pos, "bad_config.uses_program", &[("name", &info.name)]));
            }
            if let Some(other) = self.packages.iter().find(|p| p.name == info.name && p.real != info.real) {
                let shown = if other.rel.is_empty() { ".".to_string() } else { other.rel.clone() };
                return Err(in_toml(*pos, "bad_config.uses_same_name", &[("name", &info.name), ("folder", &shown)]));
            }
            if let Some(p) = self.packages.get_mut(index) {
                p.uses.push(used);
            }
        }
        self.loading.pop();
        Ok(index)
    }

    /// Each folder of `data` must be there, and be a folder (SPEC.md
    /// section 12.1).
    fn data_folders(&self, rel: &str, data: &[(String, Pos)]) -> Result<()> {
        for (folder, pos) in data {
            let path = tidy(&under(rel, folder));
            let key = match self.kind_of(&path) {
                Some(true) => continue,
                Some(false) => "bad_config.data_not_folder",
                None => "bad_config.data_missing",
            };
            return Err(Self::moved(rel, at(*pos, key, &[("folder", folder)])));
        }
        Ok(())
    }

    /// Whether `path`, from the first package, is a folder (`true`) or
    /// something else (`false`), or `None` when nothing is there. In
    /// memory, a folder is there when a file under it is.
    fn kind_of(&self, path: &str) -> Option<bool> {
        if self.source.memory_only {
            let full = PathBuf::from(tidy(&self.dir(path).to_string_lossy()));
            let keys = self.source.overlay.keys().map(|k| PathBuf::from(tidy(&k.to_string_lossy())));
            let mut found = None;
            for k in keys {
                if k == full {
                    found = Some(false);
                } else if k.starts_with(&full) {
                    return Some(true);
                }
            }
            return found;
        }
        std::fs::metadata(self.dir(path)).ok().map(|m| m.is_dir())
    }

    /// The bytes of the data file at `path`, written in a module of the
    /// package `k` (SPEC.md section 12.5), or why they can't be read.
    /// `written` is the path as the string is written, for errors.
    fn data_file(&self, k: usize, path: &str, written: &str) -> std::result::Result<Vec<u8>, DataError> {
        let shown = || vec![("path", written.to_string())];
        if !data_path(path) {
            return Err(("data_file.bad_path", shown()));
        }
        let Some(p) = self.packages.get(k) else { return Err(("data_file.missing", shown())) };
        let listed = p.data.iter().any(|f| path.strip_prefix(f.as_str()).is_some_and(|r| r.starts_with('/')));
        if !listed {
            return Err(("data_file.not_listed", shown()));
        }
        let file = self.dir(&tidy(&under(&p.rel, path)));
        let in_overlay = self.source.overlay.contains_key(&file);
        if !in_overlay && !self.source.memory_only {
            match std::fs::metadata(&file) {
                Ok(m) if m.is_dir() => return Err(("data_file.missing", shown())),
                Ok(m) if m.len() > DATA_FILE_ROOM => {
                    return Err(("data_file.too_big", vec![("path", written.to_string()), ("size", m.len().to_string())]));
                }
                Ok(_) => {}
                Err(_) => return Err(("data_file.missing", shown())),
            }
        }
        let Ok(bytes) = read(&file, self.source) else { return Err(("data_file.missing", shown())) };
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if size > DATA_FILE_ROOM {
            return Err(("data_file.too_big", vec![("path", written.to_string()), ("size", size.to_string())]));
        }
        let (mut line, mut column) = (1u64, 1u64);
        for &b in &bytes {
            if b != b'\n' && !(32..=126).contains(&b) {
                let at = vec![("path", written.to_string()), ("line", line.to_string()), ("column", column.to_string())];
                return Err(("data_file.not_text", at));
            }
            if b == b'\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
        if bytes.last() != Some(&b'\n') {
            return Err(("data_file.final_newline", shown()));
        }
        Ok(bytes)
    }

    /// Reads the data file of each `bytes_of(file: ...)` in the constants
    /// of `info`, a module of package `k`, into its string, or keeps why
    /// it can't be.
    fn read_data(&self, k: usize, info: &mut ModInfo) {
        let mut found = Vec::new();
        for item in &mut info.ast.items {
            if let crate::ast::Item::Const(c) = item {
                data_calls(&mut c.value, &mut found);
            }
        }
        for (id, text, written) in found {
            // an escape is no part of a path, so the path is as written
            let path = if *text == written { written.as_str() } else { "\\" };
            let outcome = match self.data_file(k, path, &written) {
                Ok(bytes) => {
                    *text = String::from_utf8_lossy(&bytes).into_owned();
                    None
                }
                Err(e) => Some(e),
            };
            info.data.insert(id, outcome);
        }
    }

    /// The packages `start` uses, directly or not.
    fn reached(&self, start: usize) -> Vec<usize> {
        let mut found = vec![start];
        let mut k = 0;
        while let Some(&p) = found.get(k) {
            for &u in self.packages.get(p).map_or(&[] as &[usize], |p| p.uses.as_slice()) {
                if !found.contains(&u) {
                    found.push(u);
                }
            }
            k += 1;
        }
        found
    }
}

/// Whether `path` has the shape of a data file's path (SPEC.md section
/// 12.5): parts separated by `/`, any `..` first, then at least one
/// name of lowercase letters, digits, `_`, `-` and `.` that starts with a
/// letter or a digit.
fn data_path(path: &str) -> bool {
    let name = |p: &&str| {
        p.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.'))
    };
    let mut names = path.split('/').skip_while(|p| *p == "..").peekable();
    names.peek().is_some() && names.all(|p| name(&p))
}

/// The path strings of every `bytes_of(file: "...")` in `e`, a constant's
/// value: each one's id, its value, and its text as written, inside the
/// quotes.
fn data_calls<'a>(e: &'a mut Expr, found: &mut Vec<(ExprId, &'a mut String, String)>) {
    match &mut e.kind {
        ExprKind::Call { callee, args, .. } => {
            let bytes_of = callee.root == "bytes_of" && callee.parts.is_empty();
            for arg in args {
                let id = arg.expr.id;
                let file = bytes_of && arg.label == "file";
                if !(file && matches!(arg.expr.kind, ExprKind::Str(_))) {
                    data_calls(&mut arg.expr, found);
                } else if let ExprKind::Str(text) = &mut arg.expr.kind {
                    let written = arg.expr.text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or("");
                    found.push((id, text, written.to_string()));
                }
            }
        }
        ExprKind::Array(elems) => elems.iter_mut().for_each(|el| data_calls(el, found)),
        ExprKind::Struct { fields, .. } => fields.iter_mut().for_each(|(_, _, v)| data_calls(v, found)),
        ExprKind::Some(inner) => data_calls(inner, found),
        ExprKind::Convert { value, .. } => data_calls(value, found),
        ExprKind::Int(_) | ExprKind::Float | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None | ExprKind::Path(_) => {}
    }
}

fn load_from(dir_text: &str, building: bool, source: Files) -> Result<(Config, Vec<ModInfo>)> {
    let dir = PathBuf::from(dir_text);
    let cfg = config(&dir, building, source)?;
    let mut loader = Loader { dir_text, source, building, packages: Vec::new(), loading: Vec::new() };
    loader.package("")?;
    crate::words::select(0);
    // The first package's modules may not start with a used package's name.
    let root_uses: Vec<usize> = loader.packages.first().map(|p| p.uses.clone()).unwrap_or_default();
    for (k, &direct) in root_uses.iter().enumerate() {
        for used in loader.reached(direct) {
            let Some(name) = loader.packages.get(used).map(|p| p.name.clone()) else { continue };
            let root_modules = loader.packages.first().map_or(&[] as &[(String, String)], |p| p.modules.as_slice());
            let clash = root_modules.iter().find(|(m, _)| m.split('.').next() == Some(name.as_str()));
            if let (Some((module, _)), Some((_, pos))) = (clash, cfg.uses.get(k)) {
                return Err(at(*pos, "bad_config.uses_module", &[("module", module), ("name", &name)]));
            }
        }
    }
    // Every module of every package, in module order: the byte order of
    // the full paths (SPEC.md section 12.4).
    let mut all: Vec<(String, usize, String)> = Vec::new();
    for (k, p) in loader.packages.iter().enumerate() {
        for (module, file) in &p.modules {
            let full = if k == 0 { module.clone() } else { format!("{}.{module}", p.name) };
            all.push((full, k, file.clone()));
        }
    }
    all.sort();
    let mut modules = Vec::new();
    for (module_path, k, file) in all {
        let Some(p) = loader.packages.get(k) else { continue };
        let rel = under(&p.rel, &format!("src/{file}"));
        let line_path = if dir_text.ends_with('/') { format!("{dir_text}{rel}") } else { format!("{dir_text}/{rel}") };
        let bytes = read(&dir.join(&rel), source).unwrap_or_default();
        let ids = modules.last().map_or_else(crate::ast::Ids::default, |m: &ModInfo| m.ast.ids);
        crate::words::select(k);
        let mut info = module(&bytes, module_path, Some(rel), line_path, ids)?;
        info.package = k;
        if k > 0 {
            info.prefix = format!("{}.", p.name);
        }
        info.used_packages = p.uses.iter().filter_map(|&u| loader.packages.get(u)).map(|u| u.name.clone()).collect();
        loader.read_data(k, &mut info);
        modules.push(info);
    }
    crate::words::select(0);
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
        assert_eq!(error("zorp: one meaning\nzorp: another\n"), None);
        assert_eq!(error("zorp: one meaning\nquux: two\nzorp: three\n"), Some(("bad_config".to_string(), 3)));
        assert_eq!(error("zorp:\tone\n"), Some(("bad_whitespace".to_string(), 1)));
    }

    #[test]
    fn glossary_synonyms() {
        let error = |text: &str| {
            crate::words::reset();
            let kind = |m: &str| match () {
                () if m.contains("which is a word already") => "synonym.word",
                () if m.contains("in the lexicon") => "synonym.lexicon",
                () => "synonym.same",
            };
            glossary_text(text.as_bytes()).err().map(|e| (kind(&e.message), e.pos.line, e.pos.col, e.code))
        };
        // a meaning that is one word of core, a plural of one, or of the glossary
        assert_eq!(error("zorp: value\n"), Some(("synonym.word", 1, 7, "synonym".to_string())));
        assert_eq!(error("zorps: values\n"), Some(("synonym.word", 1, 8, "synonym".to_string())));
        assert_eq!(error("zorp: a made-up word\nquux: zorp\n"), Some(("synonym.word", 2, 7, "synonym".to_string())));
        // one word that isn't a word of the package
        assert_eq!(error("zorp: quux\n"), None);
        // the same text as another word's meaning, here or in core
        assert_eq!(error("zorp: a made-up word\nquux: a made-up word\n"), Some(("synonym.same", 1, 7, "synonym".to_string())));
        assert_eq!(error("zorp: one thing in a collection\n"), Some(("synonym.lexicon", 1, 7, "synonym".to_string())));
        // a plural of a listed word is left out, both ways
        assert_eq!(error("zorp: a made-up word\nzorps: a made-up word\n"), None);
        assert_eq!(error("values: what value means\n"), None);
    }

    #[test]
    fn glossary_clash_with_an_earlier_package() {
        crate::words::reset();
        crate::words::name_package("first");
        assert!(glossary_text(b"zorp: a made-up word\nzorp: and a second meaning\n").is_ok());
        crate::words::begin_package();
        crate::words::name_package("second");
        assert!(glossary_text(b"zorp: and a second meaning\nzorp: a made-up word\n").is_ok(), "the same meanings");
        crate::words::begin_package();
        crate::words::name_package("third");
        let e = glossary_text(b"quux: another made-up word\nzorp: a made-up word\n").expect_err("a clash");
        assert_eq!((e.code.as_str(), e.pos.line), ("word_clash", 2));
        assert!(e.message.contains("`first`") && e.message.contains("`third`"), "{}", e.message);
        crate::words::reset();
    }

    #[test]
    fn a_package_in_memory_uses_another() {
        crate::words::reset();
        let file = |path: &str, text: &str| (PathBuf::from(path), text.as_bytes().to_vec());
        let toml = "name = \"count\"\nkind = \"program\"\nstack_budget = 4096\nlexicons = []\nuses = [\"../front\"]\n";
        let front = "name = \"front\"\nkind = \"library\"\nstack_budget = 4096\nlexicons = []\nuses = [\"../back\"]\n";
        let back = "name = \"back\"\nkind = \"library\"\nstack_budget = 4096\nlexicons = []\n";
        let files: Overlay = [
            file("motl.toml", toml),
            file("src/main.motl", "use front.value;\n"),
            file("../front/motl.toml", front),
            file("../front/src/value.motl", "use back.value;\n"),
            file("../back/motl.toml", back),
            file("../back/src/value.motl", ""),
        ]
        .into_iter()
        .collect();
        let (_, modules) = load_memory(&files, true).expect("loads");
        let paths: Vec<&str> = modules.iter().map(|m| m.path.as_str()).collect();
        assert_eq!(paths, ["back.value", "front.value", "main"]);
        let front_value = modules.iter().find(|m| m.path == "front.value").expect("front.value");
        assert_eq!(front_value.prefix, "front.");
        assert_eq!(front_value.used_packages, ["back"]);
        assert_eq!(front_value.file.as_deref(), Some("../front/src/value.motl"));
        assert_eq!(front_value.c_prefix, "m_front__value__");
    }

    #[test]
    fn uses_entries_are_folders() {
        let pos = Pos { line: 5, col: 8 };
        let ok = |v: &str| folder_list(v, pos, "bad_config.uses", "bad_config.uses_twice").map(|u| u.into_iter().map(|(f, p)| (f, p.col)).collect::<Vec<_>>());
        assert_eq!(ok("[]").ok(), Some(vec![]));
        assert_eq!(ok("[\"../front\", \"lib/back\"]").ok(), Some(vec![("../front".to_string(), 9), ("lib/back".to_string(), 21)]));
        assert!(ok("[\"..\"]").is_err());
        assert!(ok("[\"../Front\"]").is_err());
        assert!(ok("[\"front/\"]").is_err());
        assert!(ok("[\"/abs\"]").is_err());
        assert_eq!(ok("[\"front\", \"front\"]").err().map(|e| e.pos.col), Some(18));
    }

    #[test]
    fn data_comes_last_and_each_optional_key_may_be_left_out() {
        let base = "name = \"app\"\nkind = \"program\"\nstack_budget = 4096\nlexicons = []\n";
        let bad = |code: &str, line: u32, col: u32| Some((code.to_string(), line, col));
        assert_eq!(config_error(&format!("{base}data = [\"data\"]\n")), None, "uses left out");
        assert_eq!(config_error(&format!("{base}uses = []\ndata = [\"data\", \"../../lexicon\"]\n")), None);
        assert_eq!(config_error(&format!("{base}data = []\nuses = []\n")), bad("bad_config", 6, 1), "out of order");
        assert_eq!(config_error(&format!("{base}data = [\"data\", \"data\"]\n")), bad("bad_config", 5, 17), "twice");
        assert_eq!(config_error(&format!("{base}data = [data]\n")), bad("bad_config", 5, 8), "no quotes");
        assert_eq!(config_error(&format!("{base}data = [\"x.txt\"]\n")), bad("bad_config", 5, 8), "not a name");
    }

    #[test]
    fn data_paths_have_one_shape() {
        for good in ["data/words.txt", "../../lexicon/core.txt", "a-b/c_d.e", "data/2.txt", "words.txt"] {
            assert!(data_path(good), "{good}");
        }
        for bad in ["", "..", "Data/x", "/data/x", "data//x", "data/..", "data/../x", "./x", "data/.hidden", "data/x y"] {
            assert!(!data_path(bad), "{bad}");
        }
    }

    #[test]
    fn a_data_file_in_memory_is_read_when_sent() {
        crate::words::reset();
        let file = |path: &str, text: &str| (PathBuf::from(path), text.as_bytes().to_vec());
        let toml = "name = \"count\"\nkind = \"program\"\nstack_budget = 4096\nlexicons = []\ndata = [\"data\"]\n";
        let main = "constant words: array of u8 =\n  bytes_of(file: \"data/words.txt\");\n";
        let files: Overlay = [file("motl.toml", toml), file("src/main.motl", main), file("data/words.txt", "hi\n")]
            .into_iter()
            .collect();
        let (_, modules) = load_memory(&files, true).expect("loads");
        let outcomes: Vec<bool> = modules.iter().flat_map(|m| m.data.values().map(Option::is_none)).collect();
        assert_eq!(outcomes, [true]);
        let without: Overlay = files.into_iter().filter(|(p, _)| p != Path::new("data/words.txt")).collect();
        let e = load_memory(&without, true).err().map(|e| e.code);
        assert_eq!(e.as_deref(), Some("bad_config"), "a data folder with no file sent is not there");
    }

    #[test]
    fn a_data_file_past_16_mib_is_too_big() {
        crate::words::reset();
        let dir = std::env::temp_dir().join(format!("motlc-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).expect("src");
        std::fs::create_dir_all(dir.join("data")).expect("data");
        let toml = "name = \"count\"\nkind = \"program\"\nstack_budget = 4096\nlexicons = []\ndata = [\"data\"]\n";
        std::fs::write(dir.join("motl.toml"), toml).expect("toml");
        std::fs::write(dir.join("src/main.motl"), "constant words: array of u8 =\n  bytes_of(file: \"data/big.txt\");\n")
            .expect("main");
        let big = std::fs::File::create(dir.join("data/big.txt")).expect("big");
        big.set_len(DATA_FILE_ROOM + 1).expect("length");
        let (_, modules) = load(&dir.to_string_lossy(), true).expect("loads");
        let keys: Vec<&str> = modules.iter().flat_map(|m| m.data.values().filter_map(|o| o.as_ref().map(|e| e.0))).collect();
        assert_eq!(keys, ["data_file.too_big"]);
        let _ = std::fs::remove_dir_all(&dir);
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
