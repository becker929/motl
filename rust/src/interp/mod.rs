//! The reference interpreter (ROADMAP.md step 8). It runs a checked
//! program by walking its syntax tree, in this process, with what the
//! compiled C program would show: the same standard output, the same trap
//! line on standard error, and the same exit status. It is written from
//! SPEC.md and the runtime's documented behavior, not from the emitter, so
//! that the two can check each other.
//!
//! - `value.rs`: the values, one variant per kind.
//! - `ops.rs`: the operations and conversions, with their traps.
//! - `float.rs`: the math operations, and how floats print.
//! - `eval.rs`: statements, expressions, places and calls.
//! - `builtin.rs`: the built-ins, one arm each.
//! - `layout.rs`: types as C lays them out, and their zero values, for
//!   regions.
//! - `system.rs`: the print buffer, files, sockets and time.

mod builtin;
mod eval;
mod float;
mod layout;
mod ops;
mod system;
mod value;

use eval::{trap, Machine, Stop};
use system::{Input, Output};

use crate::check::{Program, TestInfo};
use crate::error::At;

/// How to run.
#[derive(Clone, Debug, Default)]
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
    /// The program's arguments, not counting its name (SPEC.md section
    /// 9.5). Tests have none.
    pub arguments: Vec<Vec<u8>>,
    /// Standard input given in memory, for tests. `None` reads this
    /// process's.
    pub input: Option<Vec<u8>>,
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
    let input = options.input.as_deref().map_or_else(Input::process, Input::memory);
    let arguments = if testing { Vec::new() } else { options.arguments };
    let mut m = Machine::new(p, (out, input), options.fuel, options.sandbox, arguments);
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

#[cfg(test)]
mod tests {
    use super::{Ending, Options};

    /// Runs a one-file program in memory: its status, standard output and
    /// standard error, as text, and how it ended.
    fn run(source: &str, testing: bool) -> (u8, String, String, Ending) {
        let options = Options { memory: true, fuel: Some(100_000), sandbox: true, arguments: Vec::new(), input: None };
        let o = crate::run_file(source.as_bytes(), "t.motl", testing, options).expect("checks");
        let text = |b: Vec<u8>| String::from_utf8(b).expect("text");
        (o.status, text(o.stdout), text(o.stderr), o.ending)
    }

    fn normal(source: &str) -> (u8, String, String) {
        let (status, out, err, ending) = run(source, false);
        assert_eq!(ending, Ending::Normal, "{err}");
        (status, out, err)
    }

    #[test]
    fn prints_and_exits() {
        let src = "function main\n print(text: \"hello\\n\");\n exit(code: 7);\nend function\n";
        assert_eq!(normal(src), (7, "hello\n".to_string(), String::new()));
    }

    #[test]
    fn a_trap_flushes_then_names_its_kind() {
        let src = "function main\n print(text: \"before\\n\");\n let top: i64 = 9223372036854775807;\n \
                   print_i64(value: add(top, 1));\nend function\n";
        assert_eq!(normal(src), (101, "before\n".to_string(), "trap: overflow\n".to_string()));
    }

    #[test]
    fn exit_codes_past_255_trap() {
        let src = "function main\n exit(code: 256);\nend function\n";
        assert_eq!(normal(src), (101, String::new(), "trap: exit_range\n".to_string()));
    }

    #[test]
    fn and_stops_at_false() {
        let src = "function main\n let zero: i64 = subtract(1, 1);\n \
                   if and(less(1, 0), equal(divide_truncate(1, zero), 1)) then\n  print(text: \"yes\");\n \
                   end if\n print(text: \"done\");\nend function\n";
        assert_eq!(normal(src), (0, "done".to_string(), String::new()));
    }

    #[test]
    fn an_index_handler_runs_when_out_of_range() {
        let src = "function main\n let values: array 3 of i64 = array(1, 2, 3);\n let place: u64 = 5;\n \
                   let got: i64 = values at place otherwise\n  print(text: \"out \");\n  return;\n end otherwise\n \
                   print_i64(value: got);\nend function\n";
        assert_eq!(normal(src), (0, "out ".to_string(), String::new()));
    }

    #[test]
    fn inout_writes_back_even_on_failure() {
        let src = "choice outcome\n bad\nend choice\n\n\
                   function bump takes inout values: slice of i64 fails outcome\n \
                   let first: i64 = values at 0 otherwise\n  fail outcome.bad;\n end otherwise\n \
                   set values at 0 to add(first, 10) otherwise\n  fail outcome.bad;\n end otherwise\n \
                   fail outcome.bad;\nend function\n\n\
                   function main\n mutable values: array 3 of i64 = array(1, 2, 3);\n \
                   bump(inout values: values from 1 until 3) otherwise\n  print(text: \"failed \");\n  \
                   print_i64(value: values at 1);\n  return;\n end otherwise\nend function\n";
        assert_eq!(normal(src), (0, "failed 12".to_string(), String::new()));
    }

    #[test]
    fn copies_are_values() {
        let src = "function main\n mutable first: array 2 of i64 = array(1, 2);\n \
                   let second: array 2 of i64 = first;\n set first at 0 to 5;\n \
                   print_i64(value: second at 0);\nend function\n";
        assert_eq!(normal(src), (0, "1".to_string(), String::new()));
    }

    #[test]
    fn the_harness_reports_each_test() {
        let src = "function main\nend function\n\n\
                   test \"adds\"\n expect_equal(got: add(1, 1), expected: 2);\nend test\n\n\
                   test \"traps\"\n print(text: \"partial \");\n expect_equal(got: add(1, 1), expected: 3);\nend test\n\n\
                   test \"exits with zero\"\n exit(code: 0);\nend test\n";
        let (status, out, err, ending) = run(src, true);
        assert_eq!(ending, Ending::Normal);
        assert_eq!(status, 1);
        assert_eq!(err, "");
        let want = "ok   main: adds\npartial FAIL main: traps\n     trap: expect_equal at 10:2: got 2, expected 3\n\
                    ok   main: exits with zero\n3 tests: 2 passed, 1 failed\n";
        assert_eq!(out, want);
    }

    #[test]
    fn one_test_is_singular() {
        let src = "function main\nend function\n\ntest \"only\"\n expect(condition: true);\nend test\n";
        let (status, out, _, _) = run(src, true);
        assert_eq!((status, out.as_str()), (0, "ok   main: only\n1 test: 1 passed, 0 failed\n"));
    }

    #[test]
    fn the_sandbox_stops_at_the_os() {
        let src = "function main\n print(text: \"kept\");\n print_u64(value: clock_monotonic_nanoseconds());\nend function\n";
        let (status, out, err, ending) = run(src, false);
        assert_eq!((status, ending, out.as_str()), (2, Ending::Unsupported, "kept"));
        assert!(err.starts_with("motlc run: "), "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");
    }

    #[test]
    fn fuel_runs_out() {
        let src = "function main\n while true do\n end while\nend function\n";
        let (status, _, err, ending) = run(src, false);
        assert_eq!((status, ending), (2, Ending::OutOfFuel));
        assert_eq!(err, "motlc run: the step limit ran out\n");
    }

    #[test]
    fn errors_are_the_compilers() {
        let options = Options { memory: true, fuel: None, sandbox: true, arguments: Vec::new(), input: None };
        let e = crate::run_file(b"function main\nend function", "t.motl", false, options).expect_err("no final newline");
        assert_eq!(e.code, "bad_whitespace");
    }
}
