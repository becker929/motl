//! motlc compiles MotL v0.4 to C99 (see SPEC.md). This library is the
//! compiler and its reference interpreter (`interp/`); `main.rs` is its
//! command line and `bin/motlc_fuzz.rs` its fuzzer.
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
mod interp;
mod lexer;
mod lexicon_data;
mod lsp;
mod messages;
mod nfc;
mod nfc_data;
mod package;
mod parser;
mod source;
mod types;
mod walk;
mod words;

pub use error::{CompileError, Pos};
pub use interp::{Ending, Options as RunOptions, Outcome};

/// The stack the compiler runs on. The deepest program the parser accepts
/// needs a small fraction of it, even in a debug build.
pub const STACK_BYTES: usize = 64 << 20;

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

/// `motlc run`: checks one file exactly as `compile_file` does, then runs
/// it in the interpreter, or with `testing`, runs its tests.
pub fn run_file(bytes: &[u8], line_path: &str, testing: bool, options: RunOptions) -> Result<Outcome, CompileError> {
    let program = check_file(bytes, line_path, testing)?;
    Ok(interp::run(&program, testing, options))
}

/// `motlc run` on a package: checks it exactly as `compile_package` does,
/// then runs it, or with `testing`, runs its tests.
pub fn run_package(dir: &str, testing: bool, options: RunOptions) -> Result<Outcome, CompileError> {
    let (program, _) = check_package(dir, testing)?;
    Ok(interp::run(&program, testing, options))
}

/// `motlc fmt ARGS`: what it prints to standard output and standard error,
/// and its exit status.
pub fn fmt(args: &[String]) -> (String, String, u8) {
    format::run(args)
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
