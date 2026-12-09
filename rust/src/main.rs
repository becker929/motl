//! motlc: compiles MotL v0.2 to C99 (see SPEC.md).
//!
//! Usage:
//!   motlc INPUT.motl -o OUTPUT.c
//!   motlc build PACKAGE_DIR -o OUTPUT.c
//!   motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c
//!   motlc fmt ...   (the stored form; `motlc fmt` alone says how)
//!   motlc lsp       (the language server, on standard input and output)

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::Mutex;

use motlc::{CompileError, Pos};

const USAGE: &str = "usage: motlc INPUT.motl -o OUTPUT.c\n       motlc build PACKAGE_DIR -o OUTPUT.c\n       motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c\n       motlc fmt ...\n       motlc lsp";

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

/// Where a panic happened. The compiler has none, but if one slipped
/// through, it is reported as the compiler bug it is (MESSAGES.md section 9).
static PANIC_AT: Mutex<Option<String>> = Mutex::new(None);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map_or_else(|| "an unknown place".to_string(), |l| format!("{}:{}", l.file(), l.line()));
        if let Ok(mut slot) = PANIC_AT.lock() {
            *slot = Some(place);
        }
    }));
    let result = motlc::on_big_stack(move || match mode.as_deref() {
        Some("build") => package(&input, false),
        Some(_) if std::path::Path::new(&input).is_dir() => package(&input, true),
        Some(_) => single(&input, true),
        None => single(&input, false),
    });
    let result = result.unwrap_or_else(|| {
        let place = PANIC_AT.lock().ok().and_then(|mut slot| slot.take());
        let place = place.unwrap_or_else(|| "an unknown place".to_string());
        Err(Failure::Error(CompileError::bug_named(&place, Pos::START)))
    });
    match result {
        Ok(c) => match std::fs::write(output, c) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("motlc: cannot write {output}: {e}");
                ExitCode::from(2)
            }
        },
        Err(Failure::Error(e)) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
        Err(Failure::Usage(text)) => {
            eprintln!("{text}");
            ExitCode::from(2)
        }
    }
}
