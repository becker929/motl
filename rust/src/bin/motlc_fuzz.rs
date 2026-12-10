//! motlc-fuzz: mutates the corpus and feeds every mutant to the compiler,
//! in this process, looking for what must never happen (ROADMAP.md, phase 1):
//!
//! - a panic, caught and saved with where it happened;
//! - `internal_error`, the compiler finding a bug in itself;
//! - two runs on the same input that disagree, which would mean the C
//!   depends on hash order or other hidden state;
//! - an error at a position outside the file;
//! - a case that runs longer than `--hang` seconds, saved by a watchdog.
//!
//! Every mutant that compiles is also run in the reference interpreter
//! (`motlc run`), in memory, with no OS calls and a step limit. A panic
//! there, or `internal_error`, is a finding too. With `--against-c`, the C
//! it compiled to is built with clang and run as well, and the two must
//! agree: the same exit status, standard output and standard error. That
//! needs clang and the runtime (`--runtime DIR`, `runtime` by default), so
//! it is slower, and `make check` leaves it out (`make fuzz-interp`).
//!
//! A stack overflow aborts the process, so the input being compiled is
//! always in `OUT/current.motl` too.
//!
//! Usage:
//!   motlc_fuzz [--cases N | --seconds N] [--seed N] [--hang SECONDS] [--out DIR]
//!              [--against-c] [--runtime DIR] PATH...
//!
//! Each PATH is a file or a directory searched for `.motl`, `motl.toml`
//! and `glossary.txt` files: the seeds. Zero dependencies: the random
//! numbers, the mutations and the watchdog are all here. Exit status 0 when
//! nothing was found, 1 when something was, 2 for bad arguments.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// SplitMix64: small, fast and good enough to pick mutations.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, or 0 when `n` is 0.
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        usize::try_from(self.next() % (n as u64)).unwrap_or(0)
    }

    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        items.get(self.below(items.len()))
    }
}

/// Pieces of MotL to splice in: keywords, marks, names, numbers at type
/// edges, strings with escapes, and text that is not MotL at all.
const PIECES: &[&str] = &[
    "function ", "end function\n", "takes ", "returns ", "fails ", "let ", "mutable ", "set ", " to ", "if ",
    " then\n", "else\n", "else if ", "end if\n", "while ", " do\n", "end while\n", "for ", " in ", "end for\n",
    "match ", "when ", "end match\n", "return", "fail ", "break;", "continue;", "true", "false", "none", "some ",
    "public ", "use ", "struct ", "end struct\n", "choice ", "end choice\n", "constant ", "view ", "edit ", "sink ",
    "test \"t\"\n", "end test\n", "convert ", "truncate ", "bitcast ", "realtime ", "together\n", "end together\n", " recurses ", "number ", " is ",
    "queue of ", "table of ", " as ", "array ", "array(", "slice of ",
    "optional ", " of ", " at ", " from ", "(", ")", ",", ";", ":", ".", "..", "=", "_", " ", "\n", "// note\n",
    "value", "count", "main", "print", "print_i64", "add", "negate", "length", "fill", "file", "connection", "i64",
    "u8", "u64", "f32", "f64", "bool", "0", "1", "255", "256", "65535", "4294967296", "9223372036854775807",
    "9223372036854775808", "18446744073709551615", "18446744073709551616", "0x7f", "0b101", "0o17", "1.5",
    "1e9", "0.0", "\"text\"", "\"\\n\"", "\"\\u{1f600}\"", "\"\\u{d800}\"", "\"\\u{110000}\"", "\"\\q\"",
    "\"unclosed", "\"\u{e9}\"", "e\u{301}", "\u{feff}", "\t", "\r", "\0", "$", "{", "}", "[", "]", "+", "->",
    "==", "&&", "\u{7f}", "\u{2028}", "x\u{301}",
];

/// Prefixes and suffixes that nest whatever they wrap one level deeper.
const WRAPPERS: &[(&str, &str)] = &[
    ("add(1, ", ")"),
    ("negate(", ")"),
    ("some ", ""),
    ("convert ", " to i64"),
    ("array(", ")"),
    ("optional ", ""),
    ("array 1 of ", ""),
    ("if true then\n", "\nend if"),
    ("while false do\n", "\nend while"),
    ("if false then\nelse if true then\n", "\nend if"),
];

/// A random char boundary in `text`.
fn boundary(text: &str, rng: &mut Rng) -> usize {
    let mut at = rng.below(text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// A random range of `text` on char boundaries, at most `max` bytes long.
fn range(text: &str, rng: &mut Rng, max: usize) -> (usize, usize) {
    let start = boundary(text, rng);
    let mut end = (start + 1 + rng.below(max)).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    (start, end)
}

/// One mutation of `text`; `other` is another seed, for splicing.
fn mutate(text: &str, other: &str, rng: &mut Rng) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    match rng.below(9) {
        0 => {
            // Delete a range.
            let (a, b) = range(text, rng, 16);
            out.push_str(text.get(..a).unwrap_or(""));
            out.push_str(text.get(b..).unwrap_or(""));
        }
        1 | 2 => {
            // Insert a piece.
            let at = boundary(text, rng);
            out.push_str(text.get(..at).unwrap_or(""));
            out.push_str(rng.pick(PIECES).copied().unwrap_or(""));
            out.push_str(text.get(at..).unwrap_or(""));
        }
        3 => {
            // Replace a range with a piece.
            let (a, b) = range(text, rng, 8);
            out.push_str(text.get(..a).unwrap_or(""));
            out.push_str(rng.pick(PIECES).copied().unwrap_or(""));
            out.push_str(text.get(b..).unwrap_or(""));
        }
        4 => {
            // Copy a range somewhere else, sometimes many times.
            let (a, b) = range(text, rng, 64);
            let chunk = text.get(a..b).unwrap_or("");
            let at = boundary(text, rng);
            let times = if rng.chance(8) { 1 + rng.below(300) } else { 1 };
            out.push_str(text.get(..at).unwrap_or(""));
            for _ in 0..times {
                out.push_str(chunk);
            }
            out.push_str(text.get(at..).unwrap_or(""));
        }
        5 => {
            // Splice in a range of another seed.
            let (a, b) = range(other, rng, 200);
            let at = boundary(text, rng);
            out.push_str(text.get(..at).unwrap_or(""));
            out.push_str(other.get(a..b).unwrap_or(""));
            out.push_str(text.get(at..).unwrap_or(""));
        }
        6 => {
            // Wrap a range, as deep as the nesting limit and past it.
            let (prefix, suffix) = rng.pick(WRAPPERS).copied().unwrap_or(("", ""));
            let (a, b) = range(text, rng, 40);
            let most = if rng.chance(2) { 4 } else { 260 };
            let times = 1 + rng.below(most);
            out.push_str(text.get(..a).unwrap_or(""));
            for _ in 0..times {
                out.push_str(prefix);
            }
            out.push_str(text.get(a..b).unwrap_or(""));
            for _ in 0..times {
                out.push_str(suffix);
            }
            out.push_str(text.get(b..).unwrap_or(""));
        }
        7 => {
            // Swap two ranges.
            let (a, b) = range(text, rng, 24);
            let (c, d) = range(text, rng, 24);
            if b <= c {
                out.push_str(text.get(..a).unwrap_or(""));
                out.push_str(text.get(c..d).unwrap_or(""));
                out.push_str(text.get(b..c).unwrap_or(""));
                out.push_str(text.get(a..b).unwrap_or(""));
                out.push_str(text.get(d..).unwrap_or(""));
            } else {
                out.push_str(text);
            }
        }
        _ => {
            // Change one ASCII character to another.
            let at = boundary(text, rng);
            let replacement = char::from(u8::try_from(32 + rng.below(95)).unwrap_or(b' '));
            out.push_str(text.get(..at).unwrap_or(""));
            out.push(replacement);
            let rest = text.get(at..).unwrap_or("");
            let mut chars = rest.chars();
            chars.next();
            out.push_str(chars.as_str());
        }
    }
    out
}

/// What one run of the compiler gave, comparable between runs.
#[derive(PartialEq, Eq)]
enum Outcome {
    C(String),
    Error { text: String, line: u32, col: u32, bug: bool },
    Panic(String),
}

thread_local! {
    static PANIC: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn outcome(r: std::thread::Result<Result<String, motlc::CompileError>>) -> Outcome {
    match r {
        Ok(Ok(c)) => Outcome::C(c),
        Ok(Err(e)) => Outcome::Error { text: e.to_string(), line: e.pos.line, col: e.pos.col, bug: e.code == "internal_error" },
        Err(_) => Outcome::Panic(PANIC.with(|p| p.borrow_mut().take()).unwrap_or_else(|| "a panic".to_string())),
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Source,
    Config,
    Glossary,
}

fn compile(kind: Kind, bytes: &[u8], testing: bool) -> Outcome {
    let run = || match kind {
        Kind::Source => motlc::compile_file(bytes, "fuzz.motl", testing),
        Kind::Config => motlc::check_config(bytes, !testing).map(|()| String::new()),
        Kind::Glossary => motlc::check_glossary(bytes).map(|()| String::new()),
    };
    outcome(std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)))
}

/// Why an outcome is a finding, or `None` if it is fine: a key that is the
/// same for findings with one cause, and what to tell the reader.
fn problem(first: &Outcome, second: &Outcome, lines: usize) -> Option<(String, String)> {
    match first {
        Outcome::Panic(at) => {
            let place = at.split(": ").next().unwrap_or(at);
            return Some((format!("panic {place}"), format!("panic at {at}")));
        }
        Outcome::Error { bug: true, text, .. } => {
            let place = text.split('`').nth(1).unwrap_or(text);
            return Some((format!("bug {place}"), format!("compiler bug: {text}")));
        }
        Outcome::Error { line, col, text, .. } => {
            let line_ok = *line >= 1 && usize::try_from(*line).is_ok_and(|l| l <= lines + 1);
            if !line_ok || *col < 1 {
                let code = text.split(' ').nth(1).unwrap_or("");
                return Some((format!("outside {code}"), format!("an error outside the file: {text}")));
            }
        }
        Outcome::C(_) => {}
    }
    if first != second {
        return Some(("disagree".to_string(), "two runs on the same input disagree".to_string()));
    }
    None
}

/// The interpreter's step limit for one mutant: loop turns and calls.
const FUEL: u64 = 200_000;

/// How long a mutant's compiled C may run.
const C_SECONDS: u64 = 5;

/// What running a mutant two ways showed.
enum Run {
    /// Nothing to compare: the interpreter stopped early (OS calls, the
    /// step limit), or the C program timed out or ran out of stack.
    Skipped,
    /// The interpreter ran it; with `--against-c`, so did the C, and they
    /// agree.
    Agreed(bool),
    /// A finding: its key and what to tell the reader.
    Finding(String, String),
}

/// Runs a mutant that compiled in the interpreter, and with `against`,
/// as C too.
fn run_both(bytes: &[u8], c: &str, testing: bool, against: Option<&AgainstC>) -> Run {
    let options = motlc::RunOptions { memory: true, fuel: Some(FUEL), sandbox: true, arguments: Vec::new(), input: None };
    let run = || motlc::run_file(bytes, "fuzz.motl", testing, options);
    let interp = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Err(_) => {
            let at = PANIC.with(|p| p.borrow_mut().take()).unwrap_or_else(|| "a panic".to_string());
            let place = at.split(": ").next().unwrap_or(&at).to_string();
            return Run::Finding(format!("interp panic {place}"), format!("interpreter panic at {at}"));
        }
        Ok(Err(e)) => {
            return Run::Finding("interp check".to_string(), format!("motlc run rejected what motlc compiled: {e}"))
        }
        Ok(Ok(outcome)) => outcome,
    };
    match interp.ending {
        motlc::Ending::Normal => {}
        motlc::Ending::Bug => {
            let text = String::from_utf8_lossy(&interp.stderr).into_owned();
            let place = text.split('`').nth(1).unwrap_or(&text).to_string();
            return Run::Finding(format!("interp bug {place}"), format!("interpreter bug: {text}"));
        }
        motlc::Ending::Unsupported | motlc::Ending::OutOfFuel => return Run::Skipped,
    }
    let Some(against) = against else { return Run::Agreed(false) };
    let compiled = match against.run(c) {
        Ok(Some(compiled)) => compiled,
        Ok(None) => return Run::Skipped,
        Err(why) => return Run::Finding("clang".to_string(), why),
    };
    let mine = (interp.status, interp.stdout, interp.stderr);
    if compiled != mine {
        let show = |(status, out, err): &(u8, Vec<u8>, Vec<u8>)| {
            format!("status {status}\n  stdout {:?}\n  stderr {:?}", String::from_utf8_lossy(out), String::from_utf8_lossy(err))
        };
        return Run::Finding(
            "disagree with C".to_string(),
            format!("the interpreter and the C disagree\nC: {}\ninterpreter: {}", show(&compiled), show(&mine)),
        );
    }
    Run::Agreed(true)
}

/// SPEC.md section 14.1: the one fixed set of flags.
const CFLAGS: &[&str] = &[
    "-std=c99", "-O2", "-ffp-contract=off", "-Wall", "-Wextra", "-Werror", "-fsanitize=undefined,address",
    "-fno-sanitize-recover=all", "-fsanitize-address-use-after-return=never",
];

/// Building and running the C of each mutant, in a work directory.
struct AgainstC {
    runtime: PathBuf,
    object: PathBuf,
    dir: PathBuf,
}

impl AgainstC {
    /// Builds the runtime once.
    fn new(runtime: PathBuf, dir: PathBuf) -> Result<AgainstC, String> {
        // Each case runs in dir/cwd, where a relative path to it would miss.
        let dir = dir.canonicalize().map_err(|e| format!("cannot find {}: {e}", dir.display()))?;
        let object = dir.join("motl_rt.o");
        let built = Command::new("clang")
            .args(CFLAGS)
            .arg("-I")
            .arg(&runtime)
            .arg("-c")
            .arg(runtime.join("motl_rt.c"))
            .arg("-o")
            .arg(&object)
            .status();
        match built {
            Ok(status) if status.success() => Ok(AgainstC { runtime, object, dir }),
            Ok(_) | Err(_) => Err(format!("cannot build {}", runtime.join("motl_rt.c").display())),
        }
    }

    /// Builds and runs `c` in an empty directory: its status, standard
    /// output and standard error. `Ok(None)` when it timed out or ran out
    /// of stack or was killed; `Err` when clang rejected it.
    #[allow(clippy::type_complexity)]
    fn run(&self, c: &str) -> Result<Option<(u8, Vec<u8>, Vec<u8>)>, String> {
        let source = self.dir.join("case.c");
        let exe = self.dir.join("case");
        std::fs::write(&source, c).map_err(|e| format!("cannot write {}: {e}", source.display()))?;
        let clang = Command::new("clang")
            .args(CFLAGS)
            .arg("-I")
            .arg(&self.runtime)
            .arg(&source)
            .arg(&self.object)
            .arg("-o")
            .arg(&exe)
            .output()
            .map_err(|e| format!("cannot run clang: {e}"))?;
        if !clang.status.success() {
            return Err(format!("clang rejected the emitted C:\n{}", String::from_utf8_lossy(&clang.stderr)));
        }
        let cwd = self.dir.join("cwd");
        let _ = std::fs::remove_dir_all(&cwd);
        std::fs::create_dir_all(&cwd).map_err(|e| format!("cannot make {}: {e}", cwd.display()))?;
        let mut child = Command::new(&exe)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
        let drain = |pipe: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut all = Vec::new();
                if let Some(mut pipe) = pipe {
                    let _ = pipe.read_to_end(&mut all);
                }
                all
            })
        };
        let out = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let err = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let deadline = Instant::now() + Duration::from_secs(C_SECONDS);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
                Ok(None) | Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
        let Some(code) = status.and_then(|s| s.code()).and_then(|c| u8::try_from(c).ok()) else { return Ok(None) };
        // The interpreter has no stack to run out of.
        if String::from_utf8_lossy(&err).contains("stack-overflow") {
            return Ok(None);
        }
        Ok(Some((code, out, err)))
    }
}

fn seeds(path: &Path, out: &mut Vec<(Kind, String)>) {
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            seeds(&entry, out);
        }
        return;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let kind = if name.ends_with(".motl") {
        Kind::Source
    } else if name == "motl.toml" {
        Kind::Config
    } else if name == "glossary.txt" {
        Kind::Glossary
    } else {
        return;
    };
    // Seeds that aren't UTF-8 (the not_utf8 tests) are mutated as text, so
    // they are skipped; mutations make plenty of bad bytes of their own.
    if let Ok(text) = std::fs::read_to_string(path) {
        out.push((kind, text));
    }
}

struct Options {
    cases: Option<u64>,
    seconds: Option<u64>,
    seed: u64,
    hang: u64,
    out: PathBuf,
    against_c: bool,
    runtime: PathBuf,
    paths: Vec<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut o = Options {
        cases: None,
        seconds: None,
        seed: 1,
        hang: 10,
        out: PathBuf::from("build/fuzz"),
        against_c: false,
        runtime: PathBuf::from("runtime"),
        paths: Vec::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut number = |name: &str| -> Result<u64, String> {
            args.next().and_then(|v| v.parse().ok()).ok_or_else(|| format!("{name} needs a number"))
        };
        match a.as_str() {
            "--cases" => o.cases = Some(number("--cases")?),
            "--seconds" => o.seconds = Some(number("--seconds")?),
            "--seed" => o.seed = number("--seed")?,
            "--hang" => o.hang = number("--hang")?,
            "--out" => o.out = PathBuf::from(args.next().ok_or("--out needs a directory")?),
            "--against-c" => o.against_c = true,
            "--runtime" => o.runtime = PathBuf::from(args.next().ok_or("--runtime needs a directory")?),
            _ if a.starts_with("--") => return Err(format!("unknown option {a}")),
            _ => o.paths.push(PathBuf::from(a)),
        }
    }
    if o.paths.is_empty() {
        return Err("no seed paths".to_string());
    }
    if o.cases.is_none() && o.seconds.is_none() {
        o.cases = Some(10_000);
    }
    Ok(o)
}

fn extension(kind: Kind) -> &'static str {
    match kind {
        Kind::Source => "motl",
        Kind::Config => "toml",
        Kind::Glossary => "txt",
    }
}

fn main() -> std::process::ExitCode {
    let o = match options() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("motlc_fuzz: {e}\nusage: motlc_fuzz [--cases N | --seconds N] [--seed N] [--hang SECONDS] [--out DIR] [--against-c] [--runtime DIR] PATH...");
            return std::process::ExitCode::from(2);
        }
    };
    let mut pool = Vec::new();
    for p in &o.paths {
        seeds(p, &mut pool);
    }
    let seed_count = pool.len();
    if pool.is_empty() {
        eprintln!("motlc_fuzz: no seeds under the paths given");
        return std::process::ExitCode::from(2);
    }
    if let Err(e) = std::fs::create_dir_all(&o.out) {
        eprintln!("motlc_fuzz: cannot create {}: {e}", o.out.display());
        return std::process::ExitCode::from(2);
    }
    let against = if o.against_c {
        match AgainstC::new(o.runtime.clone(), o.out.clone()) {
            Ok(a) => Some(a),
            Err(e) => {
                eprintln!("motlc_fuzz: {e}");
                return std::process::ExitCode::from(2);
            }
        }
    } else {
        None
    };
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map_or_else(String::new, |l| format!("{}:{}", l.file(), l.line()));
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        PANIC.with(|p| *p.borrow_mut() = Some(format!("{at}: {what}")));
    }));

    // The watchdog: a case that runs too long is saved, and the run stops.
    let started_case = Arc::new(AtomicU64::new(0));
    let current = Arc::new(Mutex::new((Kind::Source, String::new())));
    let begin = Instant::now();
    {
        let (started_case, current, out, hang) = (Arc::clone(&started_case), Arc::clone(&current), o.out.clone(), o.hang);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            let started = started_case.load(Ordering::Relaxed);
            let now = u64::try_from(begin.elapsed().as_millis()).unwrap_or(u64::MAX);
            if started != 0 && now.saturating_sub(started) > hang * 1000 {
                if let Ok(case) = current.lock() {
                    let path = out.join(format!("hang.{}", extension(case.0)));
                    let _ = std::fs::write(&path, &case.1);
                    eprintln!("motlc_fuzz: a case ran over {hang} s; saved as {}", path.display());
                }
                std::process::exit(1);
            }
        });
    }

    let cases = o.cases;
    let seconds = o.seconds;
    let out = o.out.clone();
    let seed = o.seed;
    let work = move || {
        let mut rng = Rng(seed);
        let mut found: HashSet<String> = HashSet::new();
        let mut done: u64 = 0;
        let mut panics = 0;
        // Mutants run in the interpreter, and of those, compared with C.
        let (mut ran, mut compared) = (0u64, 0u64);
        let deadline = seconds.map(|s| begin + Duration::from_secs(s));
        let current_path = out.join("current");
        loop {
            if cases.is_some_and(|n| done >= n) || deadline.is_some_and(|d| Instant::now() >= d) {
                break;
            }
            let Some((kind, base)) = rng.pick(&pool) else { break };
            let other = rng.pick(&pool).map_or("", |(_, t)| t.as_str());
            let mut text = base.clone();
            for _ in 0..1 + rng.below(4) {
                text = mutate(&text, other, &mut rng);
            }
            // Now and then, bytes that aren't UTF-8.
            let mut bytes = text.clone().into_bytes();
            if rng.chance(50) && !bytes.is_empty() {
                let at = rng.below(bytes.len());
                if let Some(b) = bytes.get_mut(at) {
                    *b = 0x80 | u8::try_from(rng.below(0x80)).unwrap_or(0);
                }
            }
            let testing = rng.chance(3);
            let _ = std::fs::write(current_path.with_extension(extension(*kind)), &bytes);
            if let Ok(mut c) = current.lock() {
                *c = (*kind, String::from_utf8_lossy(&bytes).into_owned());
            }
            started_case.store(u64::try_from(begin.elapsed().as_millis()).unwrap_or(1).max(1), Ordering::Relaxed);
            let first = compile(*kind, &bytes, testing);
            let second = compile(*kind, &bytes, testing);
            let lines = bytes.iter().filter(|&&b| b == b'\n').count();
            let mut finding = problem(&first, &second, lines);
            if let (None, Kind::Source, Outcome::C(c)) = (&finding, kind, &first) {
                match run_both(&bytes, c, testing, against.as_ref()) {
                    Run::Skipped => {}
                    Run::Agreed(with_c) => {
                        ran += 1;
                        compared += u64::from(with_c);
                    }
                    Run::Finding(key, why) => finding = Some((key, why)),
                }
            }
            started_case.store(0, Ordering::Relaxed);
            done += 1;
            if let Some((key, why)) = finding {
                if found.insert(key) {
                    panics += 1;
                    let name = format!("finding-{panics}");
                    let _ = std::fs::write(out.join(format!("{name}.{}", extension(*kind))), &bytes);
                    let _ = std::fs::write(out.join(format!("{name}.txt")), format!("{why}\ntesting: {testing}\n"));
                    eprintln!("motlc_fuzz: {why}\n  saved as {}", out.join(&name).display());
                }
            }
        }
        (done, panics, ran, compared)
    };
    let Some((done, findings, ran, compared)) = motlc::on_big_stack(work) else {
        eprintln!("motlc_fuzz: the fuzzer itself panicked");
        return std::process::ExitCode::from(1);
    };
    let secs = begin.elapsed().as_secs_f64();
    let with_c = if o.against_c { format!(", {compared} of them compared with C") } else { String::new() };
    println!(
        "motlc_fuzz: {done} cases from {seed_count} seeds in {secs:.0} s ({:.0} a second), seed {}, {findings} findings; {ran} ran in the interpreter{with_c}",
        done as f64 / secs.max(0.001),
        o.seed
    );
    if findings > 0 {
        std::process::ExitCode::from(1)
    } else {
        std::process::ExitCode::SUCCESS
    }
}
