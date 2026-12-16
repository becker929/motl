//! motlc_wasm: the compiler's checks and stored form, for a page that runs
//! them with no server. `make wasm` builds it for WebAssembly, and the IDE
//! runs it in the browser. It builds natively too, for tests. rust/README.md,
//! "WebAssembly", says how a page runs it.
//!
//! Usage:
//!   motlc_wasm check [--test]             one file, its bytes on standard input
//!   motlc_wasm check [--test] --package   a package's files on standard input
//!   motlc_wasm fmt ...                    `motlc fmt`; `-` reads standard input
//!
//! `check` answers as `motlc INPUT.motl -o OUTPUT.c` and `motlc build` do,
//! or with `--test` as `motlc test` does, but writes no C. A program with
//! no error prints nothing, with status 0. An error prints the two lines of
//! SPEC.md section 1 to standard error, with status 1. A request it can't
//! read prints one line to standard error, with status 2.
//!
//! A package comes as each of its files in turn: the file's path in the
//! package, a newline, its length in bytes, a newline, then its bytes. The
//! paths are `motl.toml`, `glossary.txt` and the modules under `src/`, such
//! as `src/net/http.motl`, with `/` between parts, and the files of the
//! folders `data` lists, by their paths from the first package, such as
//! `data/words.txt` or `../../lexicon/core.txt` (SPEC.md section 12.5). It
//! reads no disk, so a data file not sent can't be read.

#![forbid(unsafe_code)]

use std::io::Read;
use std::process::ExitCode;

use motlc::CompileError;

const USAGE: &str = "usage: motlc_wasm check [--test] [--package]   (the input on standard input)\n       motlc_wasm fmt ...";

fn main() -> ExitCode {
    // WebAssembly can't unwind: a panic stops the program right after this
    // hook. So the hook itself prints the compiler bug a panic is, as the two
    // lines motlc prints for it (MESSAGES.md section 9).
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map_or_else(|| "an unknown place".to_string(), |l| format!("{}:{}", l.file(), l.line()));
        eprintln!("{}", CompileError::bug_named(&place, motlc::Pos::START));
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else { return usage() };
    if command == "fmt" {
        let rest = rest.to_vec();
        let Some((out, err, status)) = motlc::on_big_stack(move || motlc::fmt(&rest)) else { return ExitCode::from(1) };
        print!("{out}");
        eprint!("{err}");
        return ExitCode::from(status);
    }
    if command != "check" {
        return usage();
    }
    let (mut testing, mut package) = (false, false);
    for flag in rest {
        match flag.as_str() {
            "--test" if !testing => testing = true,
            "--package" if !package => package = true,
            _ => return usage(),
        }
    }
    let mut input = Vec::new();
    if std::io::stdin().read_to_end(&mut input).is_err() {
        eprintln!("motlc_wasm: cannot read standard input");
        return ExitCode::from(2);
    }
    let files = if package {
        let Some(files) = files(&input) else {
            eprintln!("motlc_wasm: standard input is not a package's files: each is its path, a newline, its length, a newline and its bytes");
            return ExitCode::from(2);
        };
        Some(files)
    } else {
        None
    };
    let checked = motlc::on_big_stack(move || match files {
        Some(files) => motlc::check_package_files(files, testing),
        None => motlc::check_text(&input, testing),
    });
    match checked {
        Some(Ok(())) => ExitCode::SUCCESS,
        Some(Err(e)) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
        // The panic hook has said why.
        None => ExitCode::from(1),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

/// A package's files from a request, or `None` if it isn't one.
fn files(mut rest: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    while !rest.is_empty() {
        let (path, after) = line(rest)?;
        let (length, after) = line(after)?;
        let length: usize = std::str::from_utf8(length).ok()?.parse().ok()?;
        let (bytes, after) = after.split_at_checked(length)?;
        files.push((String::from_utf8(path.to_vec()).ok()?, bytes.to_vec()));
        rest = after;
    }
    Some(files)
}

/// The bytes before the first newline, and those after it.
fn line(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|&b| b == b'\n')?;
    let (line, rest) = bytes.split_at_checked(end)?;
    Some((line, rest.get(1..)?))
}
