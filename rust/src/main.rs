//! motlc: compiles MotL v0.1 to C99 (see SPEC.md).
//!
//! Usage:
//!   motlc INPUT.motl -o OUTPUT.c
//!   motlc build PACKAGE_DIR -o OUTPUT.c
//!   motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c

#![forbid(unsafe_code)]

mod ast;
mod body;
mod builtins;
mod check;
mod emitter;
mod error;
mod handles;
mod lexer;
mod lexicon_data;
mod messages;
mod nfc;
mod nfc_data;
mod package;
mod parser;
mod source;
mod types;
mod words;

use std::process::ExitCode;

const USAGE: &str = "usage: motlc INPUT.motl -o OUTPUT.c\n       motlc build PACKAGE_DIR -o OUTPUT.c\n       motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c";

enum Failure {
    Error(error::CompileError),
    /// Exit status 2: an input that can't be read.
    Usage(String),
}

impl From<error::CompileError> for Failure {
    fn from(e: error::CompileError) -> Self {
        Failure::Error(e)
    }
}

fn single(input: &str, testing: bool) -> Result<String, Failure> {
    let bytes = std::fs::read(input).map_err(|e| Failure::Usage(format!("motlc: cannot read {input}: {e}")))?;
    words::single_file();
    let module = package::module(&bytes, "main".to_string(), None, input.to_string())?;
    let program = check::check(vec![module], true, true, testing)?;
    Ok(emitter::emit(&program, testing))
}

fn package(dir: &str, testing: bool) -> Result<String, Failure> {
    if !std::path::Path::new(dir).is_dir() {
        return Err(Failure::Usage(format!("motlc: cannot read the package directory {dir}")));
    }
    let (cfg, modules) = package::load(dir, !testing)?;
    let program = check::check(modules, false, cfg.program, testing)?;
    Ok(emitter::emit(&program, testing))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (result, output) = match args.as_slice() {
        [mode, input, flag, output] if flag == "-o" && mode == "build" => (package(input, false), output),
        [mode, input, flag, output] if flag == "-o" && mode == "test" => {
            let r = if std::path::Path::new(input).is_dir() { package(input, true) } else { single(input, true) };
            (r, output)
        }
        [input, flag, output] if flag == "-o" => (single(input, false), output),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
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
