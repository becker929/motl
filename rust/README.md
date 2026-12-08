# The Rust compiler

This is MotL's reference compiler. Every tool uses it by default (ROADMAP.md, phase 1). It reads `.motl` files and writes C99. It passes the same corpus as the C and OCaml compilers. This file says how it stays safe on any input.

## Commands

```bash
make rust                       # build rust/target/release/motlc
make rust-check                 # clippy, unit tests, a short fuzz run; part of make test
make fuzz-rust FUZZ_SECONDS=3600 SEED=7   # a longer fuzz run
```

`rust-toolchain.toml`, at the top of the repo, pins the toolchain. rustup installs Rust 1.97.0 with clippy and rustfmt on first use. Without rustup, use Rust 1.97 or newer.

## Layout

| File | What it does |
|---|---|
| `src/lib.rs` | The compiler as a library, and the big stack it runs on |
| `src/main.rs` | The command line of SPEC.md section 1 |
| `src/bin/motlc_fuzz.rs` | The fuzzer |
| `src/source.rs` `lexer.rs` `parser.rs` | File checks, tokens, the syntax tree |
| `src/package.rs` `words.rs` | `motl.toml`, `glossary.txt`, modules, names made of words |
| `src/check.rs` `body.rs` `handles.rs` | Program checks, function bodies, the handle walk |
| `src/emitter.rs` | The C |
| `src/error.rs` | Positions, errors, and lookups that report compiler bugs |
| `src/messages.rs` `lexicon_data.rs` `nfc_data.rs` | Generated tables: don't edit them |

## Never panic

The compiler stops at the first error and prints it. A crash is never that error. Clippy enforces this rule. `Cargo.toml` denies `unwrap`, `expect`, `panic!`, `unreachable!`, `todo!` and `unimplemented!`. It also denies indexing and slicing that could go out of range. Tests may still unwrap and index (`clippy.toml`).

Some lookups can't fail in a correct compiler. A failure there is a compiler bug, never a mistake in the program. The compiler reports it as `internal_error`, naming the line of its own source that found it (MESSAGES.md section 9).

- `table.at(i)?` and `map.lookup(&key)?` return `internal_error` instead of panicking. Both are in `error.rs`.
- The body checker and the emitter can't stop mid-expression. They record the bug, use a placeholder and go on. The bug is reported at the end of the statement or program. It outranks every other error found with it.
- `main` catches any panic that slips through. It reports that as `internal_error` too, never a backtrace.
- Arithmetic that overflows stops release builds as well (`overflow-checks`). Wrong numbers in the C are worse than an error.

Two things bound the stack. The parser stops at 200 levels of nesting (`nesting_too_deep`, SPEC.md section 4.3). So every later pass recurses at most that deep. Each compilation also runs on a 64 MiB thread, far more than 200 levels need. Deep recursion the limit doesn't bound is written as a loop. That covers struct definitions in the C, and the module, type and call graphs.

## Exhaustive matches

Some `match`es are on syntax-tree types or on `Type`. These name every variant: no `_` arm. Clippy's `wildcard_enum_match_arm` is an error. So adding a variant lists every match to update. `_` stays only where variants can't be named: strings, numbers, slice shapes, and some `Option`s. A `matches!` test is a yes-or-no question, so it keeps its hidden `_`.

## Tests

- **Unit tests** (`cargo test`). Each pass has its own, from tokens to the order of C types. One more checks that the compiler has no dependencies.
- **The corpus** (`make test`). Every program in `corpus/`, compared with the C and OCaml compilers.
- **The fuzzer** (`motlc_fuzz`). See below.

## The fuzzer

`motlc_fuzz` uses the corpus as seeds. It reads every `.motl`, `motl.toml` and `glossary.txt` under the paths given. It mutates each seed a few times. It deletes, copies and swaps ranges. It splices in MotL's words and marks, numbers at type edges and bad string escapes. It adds bytes that aren't UTF-8. It wraps code in hundreds of levels of calls, blocks and types.

Each mutant is compiled twice, in the same process. The fuzzer saves anything that must never happen:

- a panic, with where it happened;
- an `internal_error`;
- two runs that disagree, which would mean hidden state such as hash order;
- an error positioned outside the file;
- a case slower than `--hang` seconds (10 by default), caught by a watchdog thread.

Findings go to `build/fuzz/`. Each is a `finding-N.motl` with a `.txt` saying why. Each cause is saved once. The case being compiled is always in `build/fuzz/current.motl` too. So an abort still leaves its input behind.

```bash
cargo run --profile fuzz --bin motlc_fuzz -- --seconds 600 --seed 7 corpus
```

The `fuzz` profile is a release build with debug assertions on. It runs thousands of cases a second.

The fuzzer checks this compiler alone. `tools/differential.py` checks the three compilers against each other. `targets/fuzz_http.py` checks a program the compiler built.

## Dependencies

There are none. `cargo test` fails if `Cargo.toml` lists one. It also fails if `Cargo.lock` holds another package. So the compiler builds from this repo alone. Nothing outside it can change the C it writes.

An exception goes in the list below before it goes in `Cargo.toml`. Its entry says what it replaces and why that's worth it. It must be for building or testing only, never part of `motlc`. It must be pinned to one version.

The exceptions:

- None yet.

The likely first is coverage-guided fuzzing (`cargo fuzz` with `libfuzzer-sys`). It needs nightly Rust, so it would get its own crate beside this one. `motlc_fuzz` would stay, for `make test`.

## Glossary

| Term | Meaning |
|---|---|
| Clippy | Rust's linter: it checks code for patterns to avoid |
| Coverage-guided fuzzing | Fuzzing that keeps the mutants that reach new code |
| Fuzzer | A program that feeds another one many changed inputs, looking for failures |
| Mutant | A seed with random changes |
| Panic | Rust stopping a program on a broken assumption |
| Seed | An input a fuzzer starts from |
| Syntax tree | The parsed program: items, statements, values and types |
| Watchdog | A thread that stops a run stuck on one case |
