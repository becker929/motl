//! motlc: compiles a MotL slice-1 source file to C99 (see SPEC.md).
//!
//! Usage: `motlc INPUT.motl -o OUTPUT.c`

#![forbid(unsafe_code)]

mod ast;
mod builtins;
mod checker;
mod emitter;
mod error;
mod lexer;
mod messages;
mod parser;
mod source;

use std::process::ExitCode;

/// Runs every phase in order; returns the C text or the first error.
fn compile(bytes: &[u8]) -> error::Result<String> {
    let source = source::load(bytes)?;
    let tokens = lexer::lex(&source)?;
    let program = parser::parse(tokens)?;
    checker::check(&program)?;
    Ok(emitter::emit(&program))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, flag, output] = args.as_slice() else {
        eprintln!("usage: motlc INPUT.motl -o OUTPUT.c");
        return ExitCode::from(2);
    };
    if flag != "-o" {
        eprintln!("usage: motlc INPUT.motl -o OUTPUT.c");
        return ExitCode::from(2);
    }
    let bytes = match std::fs::read(input) {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("motlc: cannot read {input}: {e}");
            return ExitCode::from(2);
        }
    };
    match compile(&bytes) {
        Ok(c) => match std::fs::write(output, c) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("motlc: cannot write {output}: {e}");
                ExitCode::from(2)
            }
        },
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}
