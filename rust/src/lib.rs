//! motlc compiles MotL v0.4 to C99 (see SPEC.md). This library is the
//! compiler and its reference interpreter (`interp/`); `main.rs` is its
//! command line and `bin/motlc_fuzz.rs` its fuzzer.
//!
//! The compiler builds for WebAssembly too (`wasm32-wasip1`), without the
//! interpreter, which needs a Unix: `bin/motlc_wasm.rs` checks and formats
//! there (rust/README.md, "WebAssembly").
//!
//! The compiler never panics: every lookup that a correct compiler can't
//! miss reports `internal_error` instead (MESSAGES.md section 9), and the
//! parser bounds the nesting depth (SPEC.md section 4.3), so no input can
//! overflow the stack that [`on_big_stack`] gives it.

#![forbid(unsafe_code)]

mod ast;
mod body;
mod builtins;
mod builtins_data;
mod check;
mod emitter;
mod error;
mod format;
mod handles;
#[cfg(unix)]
mod interp;
mod lexer;
mod lexicon_data;
mod lsp;
mod messages;
mod names;
mod typed;
mod nfc;
mod nfc_data;
mod package;
mod parser;
mod source;
mod tree;
mod types;
mod walk;
mod words;

pub use error::{CompileError, Pos};
#[cfg(unix)]
pub use interp::{Ending, Options as RunOptions, Outcome};

/// The stack the compiler runs on. The deepest program the parser accepts
/// needs a small fraction of it, even in a debug build. The interpreter
/// runs on it too, and a recursion may go 10000 calls deep (SPEC.md
/// section 8.8), each call a few frames of the interpreter's own. The
/// system gives a thread's stack pages only as they are used.
pub const STACK_BYTES: usize = 256 << 20;

/// Checks one file, the module `main` (SPEC.md section 1). `line_path`
/// is the path `#line` directives name. `testing` checks it for `motlc
/// test`.
fn check_file(bytes: &[u8], line_path: &str, testing: bool) -> Result<check::Program, CompileError> {
    words::reset();
    words::single_file();
    let module = package::module(bytes, "main".to_string(), None, line_path.to_string(), ast::Ids::default())?;
    check::check(vec![module], true, true, testing)
}

/// Checks the package in `dir` (SPEC.md section 12). Also gives its stack
/// budget.
fn check_package(dir: &str, testing: bool) -> Result<(check::Program, u64), CompileError> {
    words::reset();
    let (cfg, modules) = package::load(dir, !testing)?;
    Ok((check::check(modules, false, cfg.program, testing)?, cfg.stack_budget))
}

/// Compiles one file, the module `main` (SPEC.md section 1). `line_path`
/// is the path `#line` directives name. `testing` builds its tests.
pub fn compile_file(bytes: &[u8], line_path: &str, testing: bool) -> Result<String, CompileError> {
    let program = check_file(bytes, line_path, testing)?;
    emitter::emit(&program, testing, package::SINGLE_FILE_STACK_BUDGET)
}

/// Compiles the package in `dir` (SPEC.md section 12). `testing` builds
/// its tests.
pub fn compile_package(dir: &str, testing: bool) -> Result<String, CompileError> {
    let (program, stack_budget) = check_package(dir, testing)?;
    emitter::emit(&program, testing, stack_budget)
}

/// `motlc lsp`: the language server, on standard input and output, until
/// the client says to exit. Returns the exit status.
pub fn lsp() -> u8 {
    on_big_stack(|| lsp::serve(std::io::stdin().lock(), std::io::stdout().lock())).unwrap_or(1)
}

/// Checks one file as `compile_file` does, and writes no C.
pub fn check_text(bytes: &[u8], testing: bool) -> Result<(), CompileError> {
    check_file(bytes, "main.motl", testing).map(|_| ())
}

/// Checks a package held in memory as `compile_package` does, and writes
/// no C. `files` are its `motl.toml`, its `glossary.txt` if it has one, and
/// its modules under `src/`, each by its path in the package, and the
/// files of the packages it uses, by their paths from it:
/// `../front/src/parser.motl` (SPEC.md section 12.4). Nothing is read from
/// disk.
pub fn check_package_files(files: Vec<(String, Vec<u8>)>, testing: bool) -> Result<(), CompileError> {
    words::reset();
    let files: package::Overlay = files.into_iter().map(|(path, bytes)| (std::path::PathBuf::from(path), bytes)).collect();
    let (cfg, modules) = package::load_memory(&files, !testing)?;
    check::check(modules, false, cfg.program, testing).map(|_| ())
}

/// `motlc run`: checks one file exactly as `compile_file` does, then runs
/// it in the interpreter, or with `testing`, runs its tests.
#[cfg(unix)]
pub fn run_file(bytes: &[u8], line_path: &str, testing: bool, options: RunOptions) -> Result<Outcome, CompileError> {
    let program = check_file(bytes, line_path, testing)?;
    Ok(interp::run(&program, testing, options))
}

/// `motlc run` on a package: checks it exactly as `compile_package` does,
/// then runs it, or with `testing`, runs its tests.
#[cfg(unix)]
pub fn run_package(dir: &str, testing: bool, options: RunOptions) -> Result<Outcome, CompileError> {
    let (program, _) = check_package(dir, testing)?;
    Ok(interp::run(&program, testing, options))
}

/// `motlc fmt ARGS`: what it prints to standard output and standard error,
/// and its exit status.
pub fn fmt(args: &[String]) -> (String, String, u8) {
    format::run(args)
}

/// `motlc tree FILE`: the syntax tree of one file, one node a line
/// (`tree.rs`), or its first file, lexing or parsing error.
pub fn tree(bytes: &[u8]) -> Result<String, CompileError> {
    let source = source::load(bytes)?;
    let (tokens, lex_error) = lexer::lex(&source);
    let module = parser::parse(tokens, &source.chars, lex_error, ast::Ids::default())?;
    Ok(tree::print(&module))
}

/// `motlc names INPUT`: a file or a package checked as `motlc test`
/// checks it, and what each name in it means (`names.rs`). `Ok` holds the
/// table, or for a first error that isn't a name error, its code alone.
/// With `declarations`, only steps 3 to 5 run, and the table is theirs.
pub fn names(input: &str, declarations: bool) -> Result<Result<String, String>, CompileError> {
    let Some(checked) = checked(input, declarations) else { return Ok(Err(String::new())) };
    match checked {
        Ok(program) if declarations => Ok(Ok(names::declarations(&program))),
        Ok(program) => Ok(Ok(names::table(&program))),
        Err(e) if names::is_name_code(&e.code) => Err(e),
        Err(e) => Ok(Err(e.code)),
    }
}

/// Each built-in's argument labels and signature, as messages write
/// them: one line each, `NAME|KIND|LABEL,LABEL|SIGNATURE`, where KIND
/// is `operation` for an operation (labels never written) or `call`. The hidden
/// `motlc built-ins`, which tools/selfhost_types.py --built-ins reads
/// for selfhost/types.
pub fn built_in_calls() -> String {
    let mut out = String::new();
    for name in builtins::BUILTIN_NAMES {
        let kind = if builtins::is_operation(name) { "operation" } else { "call" };
        out.push_str(&format!("{name}|{kind}|{}|{}\n", builtins::labels(name).join(","), builtins::signature(name)));
    }
    out
}

/// `motlc types INPUT`: a file or a package checked as `motlc test`
/// checks it, and the type of each value in it (`typed.rs`). `Ok` holds the
/// table, or for a first error that is neither a name error nor a type
/// error, its code alone.
pub fn types(input: &str) -> Result<Result<String, String>, CompileError> {
    let Some(checked) = checked(input, false) else { return Ok(Err(String::new())) };
    match checked {
        Ok(program) => Ok(Ok(typed::table(&program))),
        Err(e) if typed::is_type_code(&e.code) => Err(e),
        Err(e) => Ok(Err(e.code)),
    }
}

/// A file or a package checked through every step but building, as the
/// hidden `motlc check` does for tools/selfhost_proofs.py: `Ok(())`, or the
/// first error. `None` when the file can't be read.
pub fn check_only(input: &str) -> Option<Result<(), CompileError>> {
    checked_as(input, false, false).map(|r| r.map(|_| ()))
}

/// A file or a package checked as `motlc test` checks it, or with
/// `declarations` only to step 5; `None` when the file can't be read.
fn checked(input: &str, declarations: bool) -> Option<Result<check::Program, CompileError>> {
    checked_as(input, declarations, true)
}

/// As `checked`, and with `testing` false, as a build checks it: a file
/// needs `main`.
fn checked_as(input: &str, declarations: bool, testing: bool) -> Option<Result<check::Program, CompileError>> {
    let checked = if std::path::Path::new(input).is_dir() {
        words::reset();
        package::load(input, false).and_then(|(cfg, modules)| {
            if declarations {
                check::check_declarations(modules, false)
            } else {
                check::check(modules, false, cfg.program, testing)
            }
        })
    } else {
        let Ok(bytes) = std::fs::read(input) else {
            return None;
        };
        words::reset();
        words::single_file();
        let module = package::module(&bytes, "main".to_string(), None, input.to_string(), ast::Ids::default());
        module.and_then(|module| {
            if declarations {
                check::check_declarations(vec![module], true)
            } else {
                check::check(vec![module], true, true, testing)
            }
        })
    };
    Some(checked)
}

/// Checks a `motl.toml` file's text and nothing else, for the fuzzer.
pub fn check_config(bytes: &[u8], building: bool) -> Result<(), CompileError> {
    words::reset();
    package::config_text(bytes, building).map(|_| ())
}

/// Checks a `glossary.txt` file's text and nothing else, for the fuzzer.
pub fn check_glossary(bytes: &[u8]) -> Result<(), CompileError> {
    words::reset();
    package::glossary_text(bytes)
}

/// Runs `work` on a thread with a [`STACK_BYTES`] stack, or on this thread
/// if no such thread can be started. `None` if `work` panicked.
pub fn on_big_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let builder = std::thread::Builder::new().name("motlc".to_string()).stack_size(STACK_BYTES);
    let (sender, receiver) = std::sync::mpsc::channel();
    let job = std::sync::Arc::new(std::sync::Mutex::new(Some(work)));
    let theirs = std::sync::Arc::clone(&job);
    let spawned = builder.spawn(move || {
        let work = theirs.lock().ok().and_then(|mut slot| slot.take());
        if let Some(work) = work {
            let _ = sender.send(work());
        }
    });
    match spawned {
        Ok(handle) => {
            let _ = handle.join();
            receiver.try_recv().ok()
        }
        Err(_) => {
            let work = job.lock().ok().and_then(|mut slot| slot.take())?;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = "function main\n print(text: \"hello\\n\");\nend function\n";

    #[test]
    fn compiles_a_file() {
        let c = compile_file(HELLO.as_bytes(), "hello.motl", false).expect("compiles");
        assert!(c.starts_with("/* Generated by motlc (Rust). */"));
        assert!(c.contains("motl_print(\"hello\\012\", 6);"));
        assert!(c.contains("#line 2 \"hello.motl\""));
    }

    #[test]
    fn compiling_twice_gives_the_same_c() {
        let a = compile_file(HELLO.as_bytes(), "x.motl", false).expect("compiles");
        let b = compile_file(HELLO.as_bytes(), "x.motl", false).expect("compiles");
        assert_eq!(a, b);
    }

    #[test]
    fn reports_the_first_error() {
        let e = compile_file(b"function main\nend function", "x.motl", false).expect_err("no final newline");
        assert_eq!(e.code, "bad_whitespace");
    }

    /// A corpus package's files, as `check_package_files` takes them.
    fn package_files(name: &str, paths: &[&str]) -> Vec<(String, Vec<u8>)> {
        let dir = format!("{}/../corpus/pkg/{name}", env!("CARGO_MANIFEST_DIR"));
        paths.iter().map(|p| (p.to_string(), std::fs::read(format!("{dir}/{p}")).expect("reads"))).collect()
    }

    #[test]
    fn checks_a_package_held_in_memory_as_on_disk() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/pkg/error_in_module");
        let on_disk = compile_package(dir, false).expect_err("a type error").to_string();
        let files = package_files("error_in_module", &["motl.toml", "src/helpers.motl", "src/main.motl"]);
        let in_memory = check_package_files(files, false).expect_err("a type error").to_string();
        assert_eq!(in_memory, on_disk);
        assert!(in_memory.starts_with("error: type_mismatch at src/helpers.motl:2:14: "), "{in_memory}");
        let nested = package_files("nested_module", &["motl.toml", "src/main.motl", "src/net/http.motl"]);
        assert!(check_package_files(nested, false).is_ok(), "src/net/http.motl is the module net.http");
    }

    #[test]
    fn a_package_in_memory_reads_nothing_from_disk() {
        let files = vec![("src/main.motl".to_string(), HELLO.as_bytes().to_vec())];
        let e = check_package_files(files, false).expect_err("no motl.toml");
        assert_eq!((e.code.as_str(), e.path.as_deref(), e.pos), ("bad_config", Some("motl.toml"), Pos::START));
        assert!(check_text(HELLO.as_bytes(), false).is_ok());
    }

    #[test]
    fn runs_on_a_big_stack() {
        assert_eq!(on_big_stack(|| 6 * 7), Some(42));
    }

    #[test]
    fn the_dependency_list_is_empty() {
        // ROADMAP.md: no dependencies, except those listed in rust/README.md.
        let manifest = include_str!("../Cargo.toml");
        let mut section = "";
        for line in manifest.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
            } else if !line.is_empty() && !line.starts_with('#') {
                assert!(!section.contains("dependencies"), "a dependency in {section}: {line}");
            }
        }
        let lock = include_str!("../Cargo.lock");
        assert_eq!(lock.matches("[[package]]").count(), 1, "Cargo.lock lists another package");
    }
}
