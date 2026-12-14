//! motlc: compiles MotL v0.4 to C99 (see SPEC.md).
//!
//! Usage:
//!   motlc INPUT.motl -o OUTPUT.c
//!   motlc build PACKAGE_DIR -o OUTPUT.c
//!   motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c
//!   motlc run [--test] INPUT.motl|PACKAGE_DIR [ARGS...]   (the interpreter)
//!   motlc fmt ...   (the stored form; `motlc fmt` alone says how)
//!   motlc lsp       (the language server, on standard input and output)
//!   motlc tree INPUT.motl   (the syntax tree; not in the usage line: rust/README.md)
//!   motlc names [--declarations] INPUT.motl|PACKAGE_DIR   (what names mean; not in the usage line either)
//!   motlc types INPUT.motl|PACKAGE_DIR   (the type of each value; nor this)

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::Mutex;

use motlc::{CompileError, Pos};

const USAGE: &str = "usage: motlc INPUT.motl -o OUTPUT.c\n       motlc build PACKAGE_DIR -o OUTPUT.c\n       motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c\n       motlc run [--test] INPUT.motl|PACKAGE_DIR [ARGS...]\n       motlc fmt ...\n       motlc lsp";

enum Failure {
    Error(CompileError),
    /// Exit status 2: an input that can't be read.
    Usage(String),
}

impl From<CompileError> for Failure {
    fn from(e: CompileError) -> Self {
        Failure::Error(e)
    }
}

fn single(input: &str, testing: bool) -> Result<String, Failure> {
    let bytes = std::fs::read(input).map_err(|e| Failure::Usage(format!("motlc: cannot read {input}: {e}")))?;
    Ok(motlc::compile_file(&bytes, input, testing)?)
}

fn package(dir: &str, testing: bool) -> Result<String, Failure> {
    if !std::path::Path::new(dir).is_dir() {
        return Err(Failure::Usage(format!("motlc: cannot read the package directory {dir}")));
    }
    Ok(motlc::compile_package(dir, testing)?)
}

/// `motlc run`: checks, then runs in the interpreter with `arguments`.
/// Its exit status is the program's.
fn run(input: &str, testing: bool, arguments: Vec<Vec<u8>>) -> Result<u8, Failure> {
    let options = motlc::RunOptions { arguments, ..motlc::RunOptions::default() };
    let outcome = if std::path::Path::new(input).is_dir() {
        motlc::run_package(input, testing, options)?
    } else {
        let bytes = std::fs::read(input).map_err(|e| Failure::Usage(format!("motlc: cannot read {input}: {e}")))?;
        motlc::run_file(&bytes, input, testing, options)?
    };
    Ok(outcome.status)
}

/// Where a panic happened. The compiler has none, but if one slipped
/// through, it is reported as the compiler bug it is (MESSAGES.md section 9).
static PANIC_AT: Mutex<Option<String>> = Mutex::new(None);

fn main() -> ExitCode {
    // A program's arguments need not be UTF-8 (SPEC.md section 9.5), so
    // they are read as bytes; motlc's own are read as text.
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let args: Vec<String> = raw.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    if args.first().is_some_and(|a| a == "fmt") {
        let rest = args.get(1..).unwrap_or_default().to_vec();
        let Some((out, err, status)) = motlc::on_big_stack(move || motlc::fmt(&rest)) else {
            eprintln!("motlc: internal error in fmt");
            return ExitCode::from(1);
        };
        print!("{out}");
        eprint!("{err}");
        return ExitCode::from(status);
    }
    // Some editors' clients add `--stdio`, the only way the server talks.
    if let [first, rest @ ..] = args.as_slice() {
        if first == "lsp" && (rest.is_empty() || rest == ["--stdio"]) {
            return ExitCode::from(motlc::lsp());
        }
    }
    if let [first] = args.as_slice() {
        if first == "built-ins" {
            print!("{}", motlc::built_in_calls());
            return ExitCode::SUCCESS;
        }
    }
    if let [first, input] = args.as_slice() {
        if first == "tree" {
            return tree(input.clone());
        }
        if first == "names" {
            return names(input.clone(), false);
        }
        if first == "types" {
            return types(input.clone());
        }
        if first == "check" {
            return check_only(input.clone());
        }
    }
    if let [first, flag, input] = args.as_slice() {
        if first == "names" && flag == "--declarations" {
            return names(input.clone(), true);
        }
    }
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map_or_else(|| "an unknown place".to_string(), |l| format!("{}:{}", l.file(), l.line()));
        if let Ok(mut slot) = PANIC_AT.lock() {
            *slot = Some(place);
        }
    }));
    if args.first().is_some_and(|a| a == "run") {
        // `motlc run [--test] INPUT [ARGS...]`: ARGS go to the program, as
        // `argument_copy` gives them. A test run has none.
        let rest = args.get(1..).unwrap_or_default();
        let (testing, rest) = match rest.split_first() {
            Some((flag, rest)) if flag == "--test" => (true, rest),
            Some(_) | None => (false, rest),
        };
        let input = match rest {
            [input] => input.clone(),
            [input, ..] if !testing => input.clone(),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        };
        let first = 2 + usize::from(testing);
        let arguments = raw.into_iter().skip(first).map(std::os::unix::ffi::OsStringExt::into_vec).collect();
        let result = motlc::on_big_stack(move || run(&input, testing, arguments));
        return match result.unwrap_or_else(|| Err(Failure::Error(panicked()))) {
            Ok(status) => ExitCode::from(status),
            Err(failure) => report(failure),
        };
    }
    let (input, output, mode) = match args.as_slice() {
        [mode, input, flag, output] if flag == "-o" && (mode == "build" || mode == "test") => {
            (input.clone(), output, Some(mode.clone()))
        }
        [input, flag, output] if flag == "-o" => (input.clone(), output, None),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = motlc::on_big_stack(move || match mode.as_deref() {
        Some("build") => package(&input, false),
        Some(_) if std::path::Path::new(&input).is_dir() => package(&input, true),
        Some(_) => single(&input, true),
        None => single(&input, false),
    });
    let result = result.unwrap_or_else(|| Err(Failure::Error(panicked())));
    match result {
        Ok(c) => match std::fs::write(output, c) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("motlc: cannot write {output}: {e}");
                ExitCode::from(2)
            }
        },
        Err(failure) => report(failure),
    }
}

/// `motlc tree INPUT`: the tree on standard output, or the error on
/// standard error.
fn tree(input: String) -> ExitCode {
    let Ok(bytes) = std::fs::read(&input) else {
        eprintln!("motlc: cannot read {input}");
        return ExitCode::from(2);
    };
    match motlc::on_big_stack(move || motlc::tree(&bytes)) {
        Some(Ok(text)) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Some(Err(e)) => report(Failure::Error(e)),
        None => report(Failure::Error(panicked())),
    }
}

/// `motlc names INPUT`: the table on standard output, or the first error
/// if it is a name error, on standard error with status 1. Any other first
/// error is `not a name error: CODE` on standard output, with status 3.
fn names(input: String, declarations: bool) -> ExitCode {
    let shown = input.clone();
    match motlc::on_big_stack(move || motlc::names(&input, declarations)) {
        Some(Ok(Ok(text))) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Some(Ok(Err(code))) if code.is_empty() => {
            eprintln!("motlc: cannot read {shown}");
            ExitCode::from(2)
        }
        Some(Ok(Err(code))) => {
            println!("not a name error: {code}");
            ExitCode::from(3)
        }
        Some(Err(e)) => report(Failure::Error(e)),
        None => report(Failure::Error(panicked())),
    }
}

/// `motlc types INPUT`: the table on standard output, or the first error
/// if it is a name error or a type error, on standard error with status 1.
/// Any other first error is `not a type error: CODE` on standard output,
/// with status 3.
fn types(input: String) -> ExitCode {
    let shown = input.clone();
    match motlc::on_big_stack(move || motlc::types(&input)) {
        Some(Ok(Ok(text))) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Some(Ok(Err(code))) if code.is_empty() => {
            eprintln!("motlc: cannot read {shown}");
            ExitCode::from(2)
        }
        Some(Ok(Err(code))) => {
            println!("not a type error: {code}");
            ExitCode::from(3)
        }
        Some(Err(e)) => report(Failure::Error(e)),
        None => report(Failure::Error(panicked())),
    }
}

/// `motlc check INPUT`: nothing with status 0 when every check passes, or
/// the first error on standard error with status 1. Hidden: for
/// tools/selfhost_proofs.py.
fn check_only(input: String) -> ExitCode {
    let shown = input.clone();
    match motlc::on_big_stack(move || motlc::check_only(&input)) {
        Some(Some(Ok(()))) => ExitCode::SUCCESS,
        Some(Some(Err(e))) => report(Failure::Error(e)),
        Some(None) => {
            eprintln!("motlc: cannot read {shown}");
            ExitCode::from(2)
        }
        None => report(Failure::Error(panicked())),
    }
}

/// The bug a panic was: one slipped through, reported where it happened.
fn panicked() -> CompileError {
    let place = PANIC_AT.lock().ok().and_then(|mut slot| slot.take());
    let place = place.unwrap_or_else(|| "an unknown place".to_string());
    CompileError::bug_named(&place, Pos::START)
}

fn report(failure: Failure) -> ExitCode {
    match failure {
        Failure::Error(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
        Failure::Usage(text) => {
            eprintln!("{text}");
            ExitCode::from(2)
        }
    }
}
