//! The reference interpreter (ROADMAP.md step 8). It runs a checked
//! program by walking its syntax tree, in this process, with what the
//! compiled C program would show: the same standard output, the same trap
//! line on standard error, and the same exit status. It is written from
//! SPEC.md and the runtime's documented behavior, not from the emitter, so
//! that the two can check each other.
//!
//! - `value.rs`: the values, one variant per kind.
//! - `ops.rs`: the operations and conversions, with their traps.
//! - `eval.rs`: statements, expressions, places and calls.
//! - `builtin.rs`: the built-ins, one arm each.
//! - `system.rs`: the print buffer, files, sockets and time.

mod builtin;
mod eval;
mod ops;
mod system;
mod value;

use eval::{trap, Machine, Stop};
use system::Output;

use crate::check::{Program, TestInfo};
use crate::error::At;

/// How to run.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Keep standard output and error in the outcome instead of writing
    /// them to this process's.
    pub memory: bool,
    /// The most loop turns and calls the run may take: a watchdog for the
    /// fuzzer. `None` is no limit.
    pub fuel: Option<u64>,
    /// Stop at any runtime function that reaches the OS (files, sockets,
    /// time), for programs the fuzzer made up.
    pub sandbox: bool,
}

/// Why a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// As the compiled program would end: at the end, at `exit`, or at a
    /// trap.
    Normal,
    /// A bug in the interpreter, reported as `internal_error`.
    Bug,
    /// Something the interpreter can't do as the spec says.
    Unsupported,
    /// The fuel ran out.
    OutOfFuel,
}

/// What a run did.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// Standard output and error, when kept in memory.
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The exit status: 0, the `exit` code, or 101 after a trap; 1 for an
    /// internal error and 2 for something unsupported.
    pub status: u8,
    pub ending: Ending,
}

/// Runs a checked program: `main`, or with `testing`, its tests as the C
/// test harness does (SPEC.md section 13).
pub fn run(p: &Program, testing: bool, options: Options) -> Outcome {
    let out = if options.memory { Output::memory() } else { Output::process() };
    let mut m = Machine::new(p, out, options.fuel, options.sandbox);
    let (status, ending) = if testing { tests(&mut m) } else { program(&mut m) };
    let (stdout, stderr) = std::mem::replace(&mut m.out, Output::memory()).kept();
    Outcome { stdout, stderr, status, ending }
}

fn program(m: &mut Machine<'_>) -> (u8, Ending) {
    let stop = match m.constants().and_then(|()| m.main()) {
        // Falling off the end of `main` flushes and exits with 0.
        Ok(()) => match m.out.flush() {
            Ok(()) => return (0, Ending::Normal),
            Err(_) => trap("io"),
        },
        Err(stop) => stop,
    };
    end(m, stop)
}

/// The end of a run that stopped early.
fn end(m: &mut Machine<'_>, stop: Stop) -> (u8, Ending) {
    match stop {
        Stop::Trap(text) => {
            let _ = m.out.flush();
            m.out.error(format!("trap: {text}\n").as_bytes());
            (101, Ending::Normal)
        }
        Stop::Exit(code) => match m.out.flush() {
            Ok(()) => (code, Ending::Normal),
            Err(_) => {
                m.out.error(b"trap: io\n");
                (101, Ending::Normal)
            }
        },
        Stop::Bug(e) => {
            let _ = m.out.flush();
            m.out.error(format!("{e}\n").as_bytes());
            (1, Ending::Bug)
        }
        Stop::Unsupported(text) => {
            let _ = m.out.flush();
            m.out.error(format!("motlc run: {text}\n").as_bytes());
            (2, Ending::Unsupported)
        }
        Stop::OutOfFuel => {
            let _ = m.out.flush();
            m.out.error(b"motlc run: the step limit ran out\n");
            (2, Ending::OutOfFuel)
        }
    }
}

/// A test's name: its module, `: `, and its description. The C harness
/// prints it as a C string, so it stops at a zero byte.
fn test_name(p: &Program, t: &TestInfo) -> Result<Vec<u8>, Stop> {
    let module = p.module(t.module)?;
    let crate::ast::Item::Test(decl) = module.ast.items.at(t.item)? else { return Err(eval::bug(crate::Pos::START)) };
    let name = format!("{}: {}", module.path, decl.desc).into_bytes();
    Ok(name.split(|b| *b == 0).next().unwrap_or_default().to_vec())
}

/// Runs every test in check order, each as if in its own child process:
/// a trap ends only that test. Prints what the C test harness prints.
fn tests(m: &mut Machine<'_>) -> (u8, Ending) {
    if let Err(stop) = m.constants() {
        return end(m, stop);
    }
    let p = m.p;
    let (mut passed, mut failed) = (0u64, 0u64);
    for (i, t) in p.tests.iter().enumerate() {
        let name = match test_name(p, t) {
            Ok(name) => name,
            Err(stop) => return end(m, stop),
        };
        // The harness flushes before it starts each child.
        if m.out.flush().is_err() {
            return end(m, trap("io"));
        }
        // A child starts with no handles open, and its own are closed when
        // it exits.
        m.handles.clear();
        m.out.keep_errors();
        let status = match m.test(i) {
            // A test that returns flushes and exits with 0.
            Ok(()) | Err(Stop::Exit(0)) => match m.out.flush() {
                Ok(()) => 0,
                Err(_) => {
                    m.out.error(b"trap: io\n");
                    101
                }
            },
            Err(stop @ (Stop::Trap(_) | Stop::Exit(_))) => end(m, stop).0,
            Err(stop @ (Stop::Bug(_) | Stop::Unsupported(_) | Stop::OutOfFuel)) => {
                m.out.kept_errors();
                return end(m, stop);
            }
        };
        let errors = m.out.kept_errors();
        m.handles.clear();
        let mut report = Vec::new();
        if status == 0 {
            passed += 1;
            report.extend_from_slice(b"ok   ");
            report.extend_from_slice(&name);
            report.push(b'\n');
        } else {
            failed += 1;
            report.extend_from_slice(b"FAIL ");
            report.extend_from_slice(&name);
            report.push(b'\n');
            // Each line of its standard error, indented five spaces.
            let mut rest = errors.as_slice();
            while !rest.is_empty() {
                let (line, after) = match rest.iter().position(|b| *b == b'\n') {
                    Some(k) => (rest.get(..k).unwrap_or_default(), rest.get(k + 1..).unwrap_or_default()),
                    None => (rest, &[][..]),
                };
                report.extend_from_slice(b"     ");
                report.extend_from_slice(line);
                report.push(b'\n');
                rest = after;
            }
        }
        if !m.out.print(&report) {
            return end(m, trap("io"));
        }
    }
    let total = passed + failed;
    let noun = if total == 1 { "test" } else { "tests" };
    let summary = format!("{total} {noun}: {passed} passed, {failed} failed\n");
    if !m.out.print(summary.as_bytes()) || m.out.flush().is_err() {
        return end(m, trap("io"));
    }
    (u8::from(failed != 0), Ending::Normal)
}
