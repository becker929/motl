# The Rust compiler

This is MotL's compiler, and since phase 2 its only one (ROADMAP.md). It reads `.motl` files and writes C99. It can also run them itself, in a reference interpreter (`motlc run`). Built for WebAssembly, it checks and formats code in a browser. This file says how it all stays safe on any input.

## Commands

```bash
make rust                       # build rust/target/release/motlc, motlc_fuzz and motlc_wasm
make rust-check                 # clippy, unit tests, 2,000 fuzz cases; part of make check
make fuzz-rust FUZZ_SECONDS=3600 SEED=7   # a longer fuzz run
make fuzz-interp FUZZ_SECONDS=600 SEED=7  # fuzz, comparing the interpreter with clang's build
rust/target/release/motlc run hello.motl  # run a program in the interpreter
python3 -I tools/rust_target.py --report  # what is in rust/target
rust/target/release/motlc lsp   # the language server, for an editor (below)
make wasm                       # build/motlc.wasm: checks and formatting, for a browser (below)
make check-wasm                 # it against the native compiler, under node
rust/target/release/motlc tree FILE   # the syntax tree, for the parser in MotL (below)
rust/target/release/motlc names [--declarations] INPUT   # what names mean, for the name checks in MotL (below)
rust/target/release/motlc types INPUT   # the type of each type written and value, for the type checks in MotL (below)
```

`rust-toolchain.toml`, at the top of the repo, pins the toolchain. rustup installs Rust 1.97.0 with clippy and rustfmt on first use. Without rustup, use Rust 1.97 or newer.

## Layout

| File | What it does |
|---|---|
| `src/lib.rs` | The compiler as a library, and the big stack it runs on |
| `src/main.rs` | The command line of SPEC.md section 1 |
| `src/bin/motlc_fuzz.rs` | The fuzzer |
| `src/bin/motlc_wasm.rs` | Checks and the stored form, on standard input and output: the WebAssembly build |
| `src/source.rs` `lexer.rs` `parser.rs` `ast.rs` | File checks, tokens, the syntax tree, whose nodes are numbered |
| `src/tree.rs` | The syntax tree as text, for `motlc tree` |
| `src/names.rs` | What names mean, as text, for `motlc names` |
| `src/typed.rs` | The types written, as text, for `motlc types` |
| `src/walk.rs` | One walk over the tree, for passes that only need to see every node |
| `src/package.rs` `words.rs` | `motl.toml`, `glossary.txt`, modules, names made of words |
| `src/check.rs` `body.rs` `handles.rs` | Program checks, function bodies, the handle walk. Facts about nodes go in `check::Annot`, by node number |
| `src/emitter.rs` | The C |
| `src/interp/mod.rs` | The interpreter: a run, its ending, and the test harness |
| `src/interp/value.rs` | Its values, one variant per kind |
| `src/interp/ops.rs` | Arithmetic, comparisons and conversions, with their traps |
| `src/interp/float.rs` | The math operations, and the text `print_f32` and `print_f64` write |
| `src/interp/layout.rs` | Types as C lays them out, and their zero values, for regions |
| `src/interp/eval.rs` | Statements, expressions, places and calls |
| `src/interp/builtin.rs` | The built-ins, one arm each, and the runtime functions of SPEC.md section 9 |
| `src/interp/system.rs` | Standard input, the print buffer, files, sockets and the clock |
| `src/error.rs` | Positions, errors, and lookups that report compiler bugs |
| `src/lsp/` | The language server: `mod.rs` the messages, `json.rs` JSON, `text.rs` positions and file names, `names.rs` what a name is, `hover.rs` hover text, `fixes.rs` fix-its |
| `src/messages.rs` `lexicon_data.rs` `nfc_data.rs` | Generated tables: don't edit them |

## The language server

`motlc lsp` is a language server for editors. It speaks the Language Server Protocol 3.17 on standard input and output. It offers:

- **Errors as you type.** The compiler's error shows at its token, with its help after the message.
- **Hover.** A name shows what it is and its type. An operation shows its symbol: `less(a, b)` shows `a < b`. A call shows the function's signature.
- **Go to definition.** Locals, parameters, `for` variables, `failure`, functions, structs, choices, constants, fields, variants and modules.
- **Formatting.** The stored form, as `motlc fmt` writes it. A file that doesn't parse is left as it is.
- **Fix-its.** A quick fix for an error whose help gives the exact text to write. Examples are `make` before a struct, `add(count, 1)` for `count + 1`, and a label to add or drop.

A file in a package's `src` is checked with its package. Unsaved text in the editor counts, not just what is on disk. An error in another file of the package shows on that file. Any other file is checked on its own, as module `main`.

The server handles bad input without crashing. A message it can't read gets the JSON-RPC error for it. Each request runs inside `catch_unwind`, so a compiler bug fails that request alone. `tools/lsp_check.py` tests the server end to end, as part of `make check`.

To use it, put `rust/target/release/motlc` on your `PATH`, or write its full path below.

In Neovim 0.11 or newer, add this to `init.lua`:

```lua
vim.filetype.add({ extension = { motl = 'motl' } })
vim.lsp.config('motl', { cmd = { 'motlc', 'lsp' }, filetypes = { 'motl' }, root_markers = { 'motl.toml', '.git' } })
vim.lsp.enable('motl')
```

VS Code needs a small extension for a new language. Make a folder with two files. `package.json` declares the language, and `extension.js` starts the server with `vscode-languageclient`. Run `npm install` in the folder, then copy it into `~/.vscode/extensions/`.

```json
{
  "name": "motl", "publisher": "local", "version": "0.0.1", "main": "extension.js", "engines": { "vscode": "^1.90.0" },
  "activationEvents": ["onLanguage:motl"],
  "contributes": { "languages": [{ "id": "motl", "extensions": [".motl"] }] },
  "dependencies": { "vscode-languageclient": "^9.0.0" }
}
```

```js
const { LanguageClient } = require('vscode-languageclient/node');
let client;
exports.activate = () => {
  client = new LanguageClient('motl', 'MotL', { command: 'motlc', args: ['lsp'] },
    { documentSelector: [{ scheme: 'file', language: 'motl' }] });
  return client.start();
};
exports.deactivate = () => client && client.stop();
```

## The tree printout

`motlc tree FILE` is hidden: the usage line leaves it out, since it is for one test. It reads a file as `motlc` does, through the lexer and the parser only, and prints the syntax tree, one node a line. Each line is indented one space a level and names the node, then where it starts (`LINE:COLUMN`), then what it holds: a name, a mode, a number, or where a block or call closes. A file with an error prints the first lexing or parsing error as `motlc` would, with status 1.

`selfhost/front` is the lexer and parser written in MotL, and `selfhost/tree` prints its tree the same way. `make selfhost-front` (`tools/selfhost_front.py`) compares the two on every program, on mutated copies of the corpus, and on programs nested 199 to 2,000 levels deep: standard output, standard error and status, byte for byte. So the printout says what the parser read, not how `ast.rs` holds it: a change to either parser shows up as a difference, and a change to the printout needs one to `selfhost/front/src/show.motl` too.

## The names printout

`motlc names INPUT` is hidden too, for the name checks written in MotL. It checks a file or a package as `motlc test` does. When the checks pass, it prints, module by module, what each name use means, from `check::Annot`: a local (with where it is declared and what kind), a constant, a variant, a function or a built-in. When the first error is a name error (`names::NAME_CODES`: unknown or misspelled names, words, reserved names, duplicates, `use` lines and visibility), it prints that error as `motlc` would, with status 1. Any other first error prints `not a name error: CODE`, with status 3.

`motlc names --declarations INPUT` runs only steps 3 to 5 of SPEC.md section 11.1 (`check::check_declarations`): `use` lines, item names, and the fields and variants of structs and choices with the types their fields name. When they pass, it prints each item, field and variant by position, and what each type a field names means (`built-in`, or the item's module and name).

`motlc types INPUT` is hidden as well, for the type checks written in MotL (`selfhost/types`). It checks a file or a package as `motlc test` does. When the checks pass, it prints, module by module, each type written in the program (a field's, a constant's, a parameter's, a result, `fails`, a local's, a conversion's) and, after `=`, the type of each value (every literal, path, call, `make`, `some`, conversion and array), by position, resolved and shown as messages show types. When the first error is a name error or a type error (`typed::TYPE_CODES`: values, modes, `otherwise`, flow, `match`, the declarations and program rules that aren't names), it prints that error as `motlc` would, with status 1. Any other first error (a parse or package error, or one of the proofs: `unproven_index`, `exclusive_access`, `not_realtime`, `together_call` and the handle codes) prints `not a type error: CODE`, with status 3.

`selfhost/names` is the name checks written in MotL, and `selfhost/namer` (`motlnames`) prints the same for a file or a package. `make selfhost-names` (`tools/selfhost_names.py`) compares `motlnames` with `motlc names` on every file and package and on copies made to break a name: standard output, standard error and status, byte for byte. Interleaving limits what can be compared: motlc stops at the first error of any kind, in check order. A parse or package error comes before the names, and both print its code with status 3: that is compared. A type error comes after the names (or between them, within steps 3 to 5: a field's types are resolved before the next struct's names are checked); the MotL side reports only name errors, so there it is compared with `--declarations` (steps 3 to 5) alone, and counted when even that stops. The MotL side is right exactly when motlc's first error is a name error, a parse or package error, or there is none.

## Never panic

The compiler stops at the first error and prints it. A crash is never that error. Clippy enforces this rule. `Cargo.toml` denies `unwrap`, `expect`, `panic!`, `unreachable!`, `todo!` and `unimplemented!`. It also denies indexing and slicing that could go out of range. Tests may still unwrap and index (`clippy.toml`).

Some lookups can't fail in a correct compiler. A failure there is a compiler bug, never a mistake in the program. The compiler reports it as `internal_error`, naming the line of its own source that found it (MESSAGES.md section 9).

- `table.at(i)?` and `map.lookup(&key)?` return `internal_error` instead of panicking. Both are in `error.rs`.
- The body checker and the emitter can't stop mid-expression. They record the bug, use a placeholder and go on. The bug is reported at the end of the statement or program. It outranks every other error found with it.
- `main` catches any panic that slips through. It reports that as `internal_error` too, never a backtrace.
- Arithmetic that overflows stops release builds as well (`overflow-checks`). Wrong numbers in the C are worse than an error.
- The interpreter follows the same rules. A broken assumption there is a bug in the interpreter, reported as `internal_error` with exit status 1.

Two things bound the stack. The parser stops at 200 levels of nesting (`nesting_too_deep`, SPEC.md section 4.3). So every later pass recurses at most that deep. Each compilation also runs on a 256 MiB thread, far more than 200 levels need. Deep recursion the limit doesn't bound is written as a loop. That covers struct definitions in the C, and the module, type and call graphs.

The interpreter runs on the same thread. A program's recursion goes at most 10,000 calls deep (`recurses`, SPEC.md section 8.8), and the interpreter traps `depth` where the C does. A very long chain of calls could still fill the stack. So each call checks how much stack is used. Past half of it, the run stops with exit status 2 and says where. That is about 30,000 simple calls deep.

## Exhaustive matches

Some `match`es are on syntax-tree types or on `Type`. These name every variant: no `_` arm. Clippy's `wildcard_enum_match_arm` is an error. So adding a variant lists every match to update. `_` stays only where variants can't be named: strings, numbers, slice shapes, and some `Option`s. A `matches!` test is a yes-or-no question, so it keeps its hidden `_`.

## Tests

- **Unit tests** (`cargo test`). Each pass has its own, from tokens to the order of C types. One more checks that the compiler has no dependencies.
- **The corpus** (`tools/run_corpus.py`). Every program in `corpus/`, with its expected output or error. It runs twice: compiled with clang, and in the interpreter. The two must agree.
- **The fuzzer** (`motlc_fuzz`). See below.
- **The language server** (`tools/lsp_check.py`). It starts `motlc lsp` and talks to it as an editor would.
- **The WebAssembly build** (`tools/wasm_check.js`). It must agree with the native compiler, byte for byte (see WebAssembly).

The tests come in two tiers. Times are warm, on a 2-core Linux machine.

| Command | When | What | Time |
|---|---|---|---|
| `make check` | Every CI run, and before each commit | Clippy, the unit tests, 2,000 fuzz cases, the lexicon, grammar and stored-form checks, the language server, and the corpus through this compiler and the interpreter | 11 s; 15 s after an edit |
| `make test-long` | Before a merge, and on a schedule in CI | What `check` leaves out: unit tests marked `#[ignore]` and 20,000 fuzz cases | 30 s |
| `make test` | Before a release | Both, then `make check-wasm` | 45 s |
| `make check-wasm` | After a change to the compiler, and in `make test` | The WebAssembly build against the native compiler (below) | 1 s, after a 7 s build |

A unit test slower than about 0.1 seconds goes in the long tier. Mark it `#[ignore = "long tier, ...: make test-long"]`. Keep a smaller copy in the fast tier if one can still catch the bug. The struct-chain test is an example. 100 levels check the order of the C types. 5,000 levels, in the long tier, check that no recursion is left.

## The fuzzer

`motlc_fuzz` uses the corpus as seeds. It reads every `.motl`, `motl.toml` and `glossary.txt` under the paths given. It mutates each seed a few times. It deletes, copies and swaps ranges. It splices in MotL's words and marks, numbers at type edges and bad string escapes. It adds bytes that aren't UTF-8. It wraps code in hundreds of levels of calls, blocks and types.

Each mutant is compiled twice, in the same process. The fuzzer saves anything that must never happen:

- a panic, with where it happened;
- an `internal_error`;
- two runs that disagree, which would mean hidden state such as hash order;
- an error positioned outside the file;
- a case slower than `--hang` seconds (10 by default), caught by a watchdog thread.

Each mutant that compiles also runs in the interpreter. It runs in memory, with a step limit and no calls to the OS: a runtime function that reaches the OS stops it. A panic or an `internal_error` there is a finding too. Only about 1 mutant in 100 compiles, so this costs little.

With `--against-c` (`make fuzz-interp`), the fuzzer also builds each of those mutants with clang and runs it, with the flags of SPEC.md section 14.1. The exit status, standard output and standard error must match the interpreter's. A mismatch is a finding. This needs clang, which takes about 0.1 s for each mutant it builds: 30,000 cases took 27 s. So `make check` leaves it out.

Findings go to `build/fuzz/`. Each is a `finding-N.motl` with a `.txt` saying why. Each cause is saved once. The case being compiled is always in `build/fuzz/current.motl` too. So an abort still leaves its input behind.

```bash
make fuzz-rust FUZZ_SECONDS=600 SEED=7
```

It runs from the release build, about 5,000 cases a second.

The fuzzer checks the compiler and the interpreter. `targets/fuzz_http.py` checks a program the compiler built.

## The interpreter

`motlc run` runs a program with no C compiler (ROADMAP.md step 8). SPEC.md section 1 gives its command line.

```bash
motlc run hello.motl            # run main
motlc run --test PACKAGE_DIR    # run the tests
```

It checks the program exactly as `motlc` does. Errors come out the same, with exit status 1. Then it walks the checked syntax tree, in the same process. It reads the checker's facts in `check::Annot`: types, what each name means, and which function each call reaches.

It was written from SPEC.md and the runtime's documented behavior, not from the emitter. So each can check the other. A run must show what the compiled program shows:

- the same bytes on standard output, buffered the same way;
- the same trap line on standard error;
- the same exit status: 0, the `exit` code, or 101 after a trap.

With `--test`, it prints what the C test harness prints. Each test runs as if in its own process, so a trap ends only that test.

Some rules it keeps, each as SPEC.md says:

- Integers trap where `runtime/motl_ops.h` traps. Floats follow IEEE 754, with no fused multiply-add except `fused_multiply_add`.
- `sine`, `power` and the other math operations that aren't exact call the C library's functions (`sinf`, `pow`, ...), as the runtime does, so the bits agree. The runtime calls them from `motl_rt.c`, not inline, so that clang can't fold them at compile time or merge a sine and a cosine into one `sincos`.
- A region is charged as `motl_rt.c` charges it: each take from the next multiple of 16 bytes of its newest block, at the element's size in C, or from the start of a new block as big as the first or the take. So it grows, and `no_room` past 1 TiB in all comes exactly when it does there.
- A queue is the list of messages waiting, and its capacity. It runs on one thread, so `full` and `none` come exactly when SPEC.md section 9.7 says they do on one thread. `queue_create` counts cells as `motl_rt.c` does, so it fails with `no_memory` for the same sizes.
- `and` and `or` stop early.
- Values are copied. An array is shared until one copy is written, so copies stay cheap.
- An `edit` argument is written back to the caller's variable, even when the call fails. A slice reaches the caller's array in place.
- Every index is checked at run time, even one the checker proved. An `otherwise` handler runs when an index is out of range.
- The runtime functions of SPEC.md section 9 use Rust's standard library only.

One place holds each thing to extend. A new built-in is one arm in `builtin.rs`. A new kind of value is one variant in `value.rs`.

It is a tree walker, so it runs slower than the compiled program. But it needs no clang, so it starts at once. The whole corpus runs in it in under a second.

### What it can't do

Some runtime contracts need more than Rust's standard library gives. These are the gaps:

- **`together`** needs threads, and the interpreter runs one (SPEC.md section 1, DECISIONS.md v0.5). The run stops where it reaches the block: it prints `motlc run: together, at WHERE, runs its calls on threads, ...` to standard error and exits with status 2. It checks such a program as `motlc` does, so its errors still come out the same. The corpus runner counts these programs as compiled only.
- **The audio device and MIDI** (SPEC.md sections 9.8 and 9.9) need CoreAudio and CoreMIDI, which the standard library doesn't reach. A call of any of their functions stops the run once its arguments are evaluated: it prints `motlc run: audio_write, at WHERE, needs an audio device, ...` (or `needs MIDI`) to standard error and exits with status 2. A program that only uses the type `midi_message` runs. The corpus runner counts these programs as compiled only too.
- **`read_standard_input`** reads through a thread of its own, started at the first call, because the standard library can't wait for a descriptor with a timeout. The thread reads ahead, so the bytes can arrive in other pieces than in the compiled program, as SPEC.md section 9.1 allows of a pipe. Standard input closed altogether reads as its end, where the compiled program fails with `unexpected`.
- **`connection_abort`** needs `SO_LINGER` set to 0, which stable Rust can't set. The run stops: it prints `motlc run: connection_abort, at WHERE, needs SO_LINGER, ...` to standard error and exits with status 2. A server that aborts a silent client, as an `http_server` target solution may, needs the compiled program.
- **`tcp_listen`** ignores its backlog. The standard library picks its own.
- **`file_close` and `listener_close`** never fail. The standard library closes without reporting errors.
- **A closed pipe on standard output** gives `broken_pipe` from `write_standard_output`, or a trap `io` from `print`. Rust ignores the SIGPIPE signal, so the error comes back. The compiled program is killed by the signal instead, unless its parent ignores SIGPIPE too.
- **The monotonic clock** starts at one hour when the run starts. SPEC.md doesn't fix where it starts. The compiled program reads the system's clock.
- **Very large arrays.** A run stops with status 2 if a value would hold more than 2^24 plain values in all. Each takes 32 bytes, so that is 512 MiB. A slice from `region_take` counts too, so a region the compiled program fills with 100 million `f32` values stops the interpreter.
- **Regions and queues near 1 TiB.** The interpreter makes a region's memory as it is taken, and a queue's as messages are sent, so `region_create`, a growing `region_take` and `queue_create` fail only above 2^40 bytes, as SPEC.md sections 9.6 and 9.7 say they must. The compiled program asks `calloc` for each block, or the whole queue, at once, and the system may give less. On the Mac this was checked on, sizes from 2^39 to 4 KiB short of 2^40 were given. Above that, up to 2^40, AddressSanitizer refused: `no_memory` (`no_room` for a block a take asked for), and a warning on standard error.
- **Very long call chains** stop with status 2, as Never panic says.

Arguments after the input go to the program, byte for byte (`argument_count`, `argument_copy`). A test run has none.

## WebAssembly

The IDE checks and formats code in the browser, with no server (ROADMAP.md, step 10). `src/bin/motlc_wasm.rs` is a small program for that. `make wasm` builds it for WebAssembly, into `build/motlc.wasm`. It builds natively too, as `target/release/motlc_wasm`.

```
motlc_wasm check [--test]             one file, its bytes on standard input
motlc_wasm check [--test] --package   a package's files on standard input
motlc_wasm fmt ...                    motlc fmt; - reads standard input
```

`check` finds the first error as `motlc INPUT.motl -o OUTPUT.c` and `motlc build` do, or with `--test` as `motlc test` does. It writes no C. An error prints the two lines of SPEC.md section 1 to standard error, with status 1. No error prints nothing, with status 0.

A package comes as each of its files in turn: the file's path in the package, a newline, its length in bytes, a newline, then its bytes. The paths are `motl.toml`, `glossary.txt` and the modules under `src/`, such as `src/net/http.motl`, and the files of the folders `data` lists, by their paths from the first package: `data/words.txt`, `../../lexicon/core.txt` (SPEC.md section 12.5). Nothing is read from disk (`package::load_memory`), so a data file the page didn't send is `data_file.missing`, and a listed folder none of whose files it sent is not there.

**How a browser runs it.** The target is `wasm32-wasip1`: WebAssembly with WASI, the system interface for programs outside a browser. `ide/wasi.js` gives that interface in one file of plain JavaScript. It passes the arguments, standard input, output and error as bytes, the clock and random bytes. There is no file system, so the program can't reach one. `ide/motlc.js` runs the compiler on it. It compiles the module once, then starts a fresh instance for each call, as a command line starts a fresh process. The IDE page and `tools/wasm_check.js` both use these two files. There is no wasm-bindgen and no npm package.

**What it leaves out.** The interpreter needs a Unix for its files and sockets, so the WebAssembly build leaves it out (`#[cfg(unix)]`). The linker drops the emitter and the language server, since `motlc_wasm` doesn't call them.

**Size and speed.** `build/motlc.wasm` is 711 KB, and 272 KB gzipped, as the IDE server sends it. It is built for size (`[profile.wasm]` in `Cargo.toml`), with overflow checks still on. On the Mac mini, a 100-line file checks in 0.3 ms under node, a fresh instance included. The native `motlc` takes 1.5 ms, most of it to start the process. An 825-line file takes 3.2 ms in WebAssembly and 5.6 ms natively. In the IDE, a corpus file checks in 1 to 7 ms, in WebKit and in Chrome.

**The stack.** WebAssembly can't start a thread here, so `on_big_stack` runs the compiler on the main one. That stack is in the module's own memory, and `make wasm` makes it 8 MiB (`WASM_STACK`). A program 199 blocks deep, at the nesting limit, needs between 0.5 and 0.75 MiB of it. Its compiled frames also take 200 to 300 KB of the engine's own stack, which node and browsers make about 1 MB. A stack that runs out stops the program with a trap. The IDE then asks the server.

**A panic.** WebAssembly can't unwind, so a panic ends the program at once. `motlc_wasm`'s panic hook prints the `internal_error` first, as `motlc` would.

**In the IDE.** The IDE server sends `build/motlc.wasm` at `/motlc.wasm`. The page checks the open file as you type, with its package and the unsaved text of open tabs. It also formats views and saved files. Until the module loads, or if it can't, the server does both: `/api/format`, and `/api/check`, which runs the native `motlc_wasm` on the same files.

**Tests.** `make check-wasm` runs `tools/wasm_check.js` under node. It gives each input to the WebAssembly build, through the page's own `wasi.js` and `motlc.js`, and to the native compiler as a process. The bytes and the exit status must match. The inputs are every corpus program and package to check, every corpus program to format and to view at 4 spaces and 40 columns, and every Markdown file's code blocks. That is 1,815 comparisons, in about a second. It is part of `make test`, not `make check`, since the WebAssembly build takes about 7 seconds after an edit.

## Dependencies

There are none. `cargo test` fails if `Cargo.toml` lists one. It also fails if `Cargo.lock` holds another package. So the compiler builds from this repo alone. Nothing outside it can change the C it writes.

An exception goes in the list below before it goes in `Cargo.toml`. Its entry says what it replaces and why that's worth it. It must be for building or testing only, never part of `motlc`. It must be pinned to one version.

The exceptions:

- None yet.

The likely first is coverage-guided fuzzing (`cargo fuzz` with `libfuzzer-sys`). It needs nightly Rust, so it would get its own crate beside this one. `motlc_fuzz` would stay, for `make check`.

## Builds

`rust/target` holds every build, and Cargo never deletes from it. Left alone, it had grown past 600 MB. The settings below keep it near 200 MB, and keep rebuilds quick.

- **Tests build with line numbers only** (`debug = "line-tables-only"`). Backtraces keep their lines. `target/debug` is half the size, and test builds are quicker. For a debugger, build with `CARGO_PROFILE_DEV_DEBUG=true`.
- **The release build is incremental.** After an edit it takes 1 to 2 seconds, not 10. That costs about 65 MB. The fuzzer ran no slower.
- **There is one optimized build.** The fuzzer runs from the release build. A separate `fuzz` profile cost a second optimized build: 11 seconds per edit. It bought nothing. The code has no `debug_assert!`, and release checks overflow too.
- **There are no empty test builds.** The binaries have no tests (`test = false`). The library has no doc tests (`doctest = false`).
- **The target has a budget.** `make` runs `tools/rust_target.py` before each Rust build. It cleans `rust/target` when another toolchain built it. It also cleans it past 500 MB (`make RUST_TARGET_MB=300`). A clean build takes about 15 seconds.
- **CI builds without incremental files.** The Makefile sets `CARGO_INCREMENTAL=0` when `CI` is set. A CI build starts empty, so those files would only take disk. The whole target is then 21 MB.

Measured on the same machine, before and after:

| | Before | After |
|---|---|---|
| Clippy, tests and optimized builds, after an edit | 25 s | 5 s |
| `rust/target` after a few edits | 282 MB | 195 MB |
| `rust/target` here, with old toolchains' files | 622 MB | cleaned at the first `make` |

A toolchain bump also leaves the old toolchain installed, about 600 MB. `tools/rust_target.py` names it when it cleans: `rustup toolchain uninstall 1.97.0`, say.

Options tried or read about, and not used:

- `build.build-dir` (Cargo 1.91) moves the intermediate files elsewhere. It doesn't make them smaller.
- Cargo's garbage collection covers its download cache, not target directories. `cargo-sweep` does that, but it is a dependency, and the budget does the same job here.
- Leaner build files (`-Zembed-metadata=no`), Cranelift and the parallel front end all need nightly Rust.
- Faster linkers matter little here. Linux has used `lld` by default since Rust 1.90.
- On a Mac, macOS scans each new program on its first run. Each test build is a new program. Adding Terminal as a developer tool in System Settings skips the scan, and speeds up builds. It turns off a security check, so it is your call.

## When it gets slow

Each tier has a time budget in the Makefile. `make check` has 30 s, and `make test-long` 60 s. That is about twice what each takes now on a 2-core Linux machine. A tier that passes but runs over its budget fails. It prints its five slowest steps. A run that began with a clean Rust build isn't held to it. On a slower machine, such as a CI runner, pass a bigger one: `make check CHECK_SECONDS=60`.

When it fires, find what grew:

1. Read the slowest steps. `python3 -I tools/time_budget.py --report` shows each step of the last run. It also lists past runs. The logs are in `build/timings/`.
2. For a slow build, `cargo build --release --timings` shows where compile time goes.
3. For a slow unit test, make it smaller, or move it to the long tier (see Tests).
4. The corpus run is most of `make check` now. Clang compiles each program at `-O2`, one per core. Caching each binary by a hash of its C would skip most of that work.
5. Look again at the options in Builds that weren't used. Some may be stable by then.

Raise a budget only with the reason in the commit message. `make check-steps` and `make test-long-steps` run a tier without its budget.

## Glossary

| Term | Meaning |
|---|---|
| CI | Continuous integration: a server that builds and tests each push |
| Clippy | Rust's linter: it checks code for patterns to avoid |
| Coverage-guided fuzzing | Fuzzing that keeps the mutants that reach new code |
| Debug info | What a debugger needs to map machine code back to source |
| Fix-it | An edit an editor offers that removes an error |
| Fuzzer | A program that feeds another one many changed inputs, looking for failures |
| Gzip | A common compression, which browsers undo as they download |
| Incremental build | A build that reuses saved work, and redoes only what an edit changed |
| Interpreter | A program that runs another program directly, without compiling it first |
| JSON-RPC | A way to call a program's methods with JSON messages; the Language Server Protocol is built on it |
| Language server | A program an editor runs to show a language's errors, types and definitions |
| LSP | The Language Server Protocol: how an editor and a language server talk |
| Mutant | A seed with random changes |
| Panic | Rust stopping a program on a broken assumption |
| Profile | A named set of Cargo build settings, such as `dev` for tests and `release` |
| Seed | An input a fuzzer starts from |
| Shim | A small piece of code that gives a program the interface it expects |
| Step limit | How many loop turns and calls the fuzzer lets a made-up program take in the interpreter |
| Syntax tree | The parsed program: items, statements, values and types |
| Tree walker | An interpreter that runs a program by visiting its syntax tree, node by node |
| Target directory | Where Cargo keeps builds: `rust/target` |
| Toolchain | One Rust version: the compiler, Cargo and Clippy |
| Trap | WebAssembly stopping a program, as on a stack that runs out |
| Watchdog | A thread that stops a run stuck on one case |
| WASI | The WebAssembly System Interface: how a WebAssembly program reads its arguments, input and clock outside a browser |
| WebAssembly | A portable format for compiled code, which browsers and node run |
