# MotL v0.13

v0.13 changes the language where the compiler written in MotL showed it bending MotL's own rules (DECISIONS.md, "v0.13"). A handler that drops a write must say so, and `trap` gives a reason (SPEC.md sections 6 and 8.3). A `list of T` grows in a region (section 9.11). `FIELD of LIST at INDEX` reads and sets one field of an element, and a call may take two fields of one struct, each with its own mode (sections 7.2 and 7.3). A word means one thing across every package of a program, and a glossary may name synonyms (sections 7.5 and 12.3). A package may read data files with `bytes_of(file: ...)` (section 12.5). A `view` of a struct passes as a pointer in the C (section 14.2). The compiler in MotL was rewritten with them: no guessed sizes, records as structs, `optional` instead of a "nothing" number, and its checker in eight parts, each function taking the parts it uses. It still compiles itself to a fixed point.

MotL is a language with no ambiguous words: every symbol has one meaning and every program has one behavior. Every name a program declares is made of words from a lexicon, and each word in the lexicon has one meaning. It compiles to a narrow, checked subset of C99. This repo holds:
- the compiler, written in Rust (the C and OCaml prototypes were frozen at v0.2 and live in git history)
- one shared test corpus
- the trusted runtime and the build driver
- an IDE
- target programs to write by hand: the five of v0.1, then six audio ones

To learn to read it, start with [The Mot Language Book](book/README.md).

The language is defined in [SPEC.md](SPEC.md), its grammar in [grammar.ebnf](grammar.ebnf), and its error messages in [MESSAGES.md](MESSAGES.md). The design behind it is the MotL Design Document (https://claude.ai/artifact/AA6xXSfDhdjgNkRPk9EVVB).

## Try it

Open the IDE: https://anthonys-mac-mini.tail771736.ts.net:8850/ on the tailnet, or http://127.0.0.1:8850/ on this Mac.

- **Workspace:** your packages. Each has a `motl.toml` and a `src` folder of modules. **New program** and **New library** make one; **New module** adds a file to the open package.
- **Check:** errors show as you type, at their line, for the open file and the rest of its package. The page finds them itself, with the compiler built for WebAssembly. It also shows and saves code at your indent and width with no server. Tap the status line in the dock for the error's help.
- **Run:** builds and runs the open file's package with the Rust compiler, or with every compiler side by side when you pick "All three". You see the output, the emitted C and the ARM64 assembly. If the compilers disagree, the spec has a gap.
- **Test:** runs every `test "..."` block, each in its own process. A failure links to its line.
- **Debug:** builds without optimization and stops in `main`. Tap a line number to set a breakpoint. Step over, into and out go by MotL line. Variables show with their MotL names.
- **MotL source:** the language itself (spec, compilers, runtime, tools and corpus), with syntax highlighting for every language in it. You can edit any of it. **Build compilers** and **Run corpus** rebuild it and test it.

Every parameter says how the function uses it: `view` when it only looks, `edit` when it changes the caller's value, `sink` when it takes a handle over. A call writes only `edit` and `sink`, so a reader sees at the call what can change (v0.10; SPEC.md section 7.2).

A struct can hold slices, memory taken from a region among them, so a program's state can be one value: `takes edit now: loader` (v0.11; SPEC.md section 5.4). A function can return fixed text, so the word for a value is one function: `function kind_word takes view kind: node_kind returns slice of u8` (SPEC.md section 8.1).

To learn the language, start with an empty file and follow the errors. Each one says what's wrong and how MotL writes it instead.

## What it looks like

```motl
struct point
 east: i64
 north: i64
end struct

function multiply_point
  takes view origin: point,
  view factor: i64 returns point
 mutable numbers: array 2 of i64 =
   array(origin.east, origin.north);
 for index in 0 until length(
   values: numbers) do
  set numbers at index to
    multiply(numbers at index, factor);
 end for
 return make point(east: numbers at 0,
   north: numbers at 1);
end function
```

**Every mark has one job, and everything else is a word.** Parentheses hold a call's arguments, and nothing else: an array is `array(1, 2)`, a struct value is `make point(east: 1, north: 2)`. An operation takes its arguments in order, `add(count, 1)`; every other call labels each argument with its parameter's name, `area(width: 3, height: 4)`, unless the argument is a variable of that name, `area(width, height: 4)`. Indexing is `values at index`, a slice is `buffer from 0 until count`, a type is `array 4 of u8`, `slice of u8` or `optional i64`, a conversion is `convert count to u8`, and a change is `set count to 1;`. Blocks open with a word (`then`, `do`, or the header itself) and close with `end` and the word they close: `end if`, `end while`, `end function`.

**A program is stored one way and shown any way.** Whitespace means nothing to the compilers: the words and marks carry the structure. A file holds the stored form, which `motlc fmt` prints from the compiler's own syntax tree: 1 space of indentation a block, one statement a line, fixed spacing, and lines up to 40 characters, so a file reads on a phone (on GitHub too) as it is stored. `make check` fails on a program not in that form. The IDE shows code at the indent and width you pick (`1 space, fit` suits a phone) and saves the stored form, numbering the lines as the file does.

**Nothing is guessed.** The grammar is LL(1), and `tools/grammar.py` proves it from `grammar.ebnf` on every `make check`. `tools/read_aloud.py` says a program in words and checks that each program has one spoken form.

## Commands

```bash
make            # build the compiler
make check      # the fast tier, for every commit and CI run: the Rust compiler, the lexicon, the grammar, the stored form, and the corpus against Rust
make test-long  # the long tier: slow unit tests and more fuzzing
make test       # both tiers, then the WebAssembly build (rust/README.md, "Tests")
make rust-check # just the Rust compiler: clippy, unit tests and a short fuzz run
make fuzz-rust  # a longer run of the Rust compiler's fuzzer: make fuzz-rust FUZZ_SECONDS=3600
make lexicon    # regenerate the compiler's word table after editing lexicon/
make wasm       # build the compiler for the browser: build/motlc.wasm, which the IDE checks and formats with
make check-wasm # check it against the native compiler, under node
make profile-test # check the profiler on a program whose hot line is known (macOS, Developer Mode)
make play       # start the IDE in tmux session motl-ide
make stop       # stop it
```

```bash
python3 -I tools/motl.py run workspace/scratch          # build and run a package (or a .motl file), with the Rust compiler
python3 -I tools/motl.py test workspace/scratch         # run its tests
python3 -I tools/motl.py build FILE --debug   # build without optimizing
python3 -I tools/motl.py profile workspace/scratch -- ARGS   # run it and report where its time goes, by MotL function and line
python3 -I targets/check.py http_server workspace/http_server   # check a target
```

## What's here

| Path | What it is |
|---|---|
| `SPEC.md` | the language: grammar, stored form, types, rules, check order, error codes, runtime API, packages, tests, the emitted-C contract, the driver |
| `grammar.ebnf` | the grammar alone, as data, which `tools/grammar.py` checks is LL(1) and the same as SPEC.md's |
| `MESSAGES.md` | the exact text of every error and its help line; the compiler prints it byte for byte |
| `DECISIONS.md` | the design decisions of v0.3 to v0.13, each with its options and what was decided |
| `ROADMAP.md` | the plan from v0.3 to a ZPKT audio engine: one Rust compiler, a ladder of audio targets, then self-hosting |
| `rust/` | the compiler; it reads `.motl` and writes C99. `rust/README.md` says how it never panics, and how it is fuzzed |
| `rust-toolchain.toml` | the Rust toolchain the Rust compiler is built with |
| `runtime/` | the trusted C runtime: checked arithmetic and conversions (generated, with 2.1 million generated tests), standard input and output, files, sockets, time, queues and threads, the test harness; and in `motl_audio.c`, linked only into programs that use it, the audio device and MIDI |
| `lexicon/` | the words names are made of: `core.txt` for every program, plus one file per domain (`net`, `audio`, `graph`, `parse`, `time`, `math`). Each word appears once, with what it means |
| `unicode/` | Unicode 13.0.0 data for the NFC check |
| `corpus/` | programs that must run, trap, fail with a named error, or pass and fail tests, plus packages (see `corpus/README.md`) |
| `tools/` | the driver (`motl.py`) and its profiler (`profiler.py`), the emitted-C checker (`check_c.py`), the corpus runner, the snapshot tool, the grammar checker, the reading-aloud test, and the check of the WebAssembly build (`wasm_check.js`) |
| `ide/` | the IDE: `server.py`, the lldb helper `debugger.py`, and the page. It shows MotL at the indent and width you pick, names each mark's job on hover and draws each level of indentation as a rail. It checks and formats code in the browser, running the compiler built for WebAssembly on `wasi.js` and `motlc.js`. The same server serves `/critique/` (`pages/critique/`, the v0.2 design critique) and `/progress/` (`progress.py`, epoch progress) |
| `selfhost/` | MotL written in MotL: `front/` is the lexer and parser, `fmt/` is `motlfmt`, the formatter, `tree/` prints the syntax tree, `names/` and `namer/` are the name checks and `motlnames`, and `helpers/` is what the programs share |
| `targets/` | the target programs (the five of v0.1, then the audio ones): briefs, fixtures, Python references and a checker, no solutions |
| `bench/` | speed baselines: `render.c` and `effects.c`, two targets written by hand in C, and `run.py`, which times a MotL solution against one |
| `docs/` | notes, such as `compcert.md`, which records that CompCert 3.18 compiles MotL's C on this Mac |

## How the compiler is kept honest

Until v0.2, three compilers, in C, OCaml and Rust, were each written from SPEC.md alone and checked against each other. Phase 2 kept only Rust (ROADMAP.md). A change still goes into SPEC.md first, then a corpus program pins it, then the compiler changes. The compiler generates its message table from MESSAGES.md. Since 8 Dec, a reference interpreter, `motlc run`, is a second opinion: it was written from SPEC.md too, and `make check` runs the corpus through it and through the C.

Every program is built with the spec's fixed flags, including `-Werror` and UBSan plus ASan with recovery off. Before clang sees the C, the emitted-C checker rejects anything outside the allowed subset. After clang, the driver adds up the measured stack frames along the deepest call path and fails the build if they exceed the package's `stack_budget`.

## Words

**The rule is that no word is ambiguous. The norm is that a name says what it is.** The compilers enforce the rule. The norm guides MotL's own vocabulary: keywords and built-ins are whole words (`function`, `choice`, `mutable`, `length`, `shift_left`), and so are the names in this repo's programs. A third idea follows from both: one meaning, one form. Each mark does one job, and a program has one stored form.

A name is split at `_`, and each part must be a number or a word (SPEC.md section 7.5). `core` words work everywhere. A package lists the domains it uses in `motl.toml` (`lexicons = ["net"]`), and can define its own words in `glossary.txt`, one `word: what it means` per line. A glossary can't redefine a lexicon's word, so a word keeps one meaning across MotL. A single file can use every lexicon.

To add a word to MotL, add a line to the right file in `lexicon/` (keep it sorted), then `make lexicon` and `make test`. `tools/lexicon.py` rejects a word that is already in another file.

## Self-hosting

The first parts of MotL written in MotL are its front end and its formatter. `selfhost/front` is a library package: the lexer, a recursive-descent parser with one function a grammar rule, the file checks, and the error report, which prints a lexing or parsing error as `motlc` does, message, position and help. `selfhost/fmt` is `motlfmt`, a program that uses it and prints the stored form as `motlc fmt` does: `motlfmt FILE...` prints it, `motlfmt --check FILE...` checks it, and `motlfmt --why FILE...` prints the first lexing or parsing error. `selfhost/tree` is `motltree`, which prints front's syntax tree as the hidden `motlc tree` does (rust/README.md). `make selfhost-fmt` (`tools/selfhost_fmt.py`) and `make selfhost-front` (`tools/selfhost_front.py`) build them and compare them with `motlc` on every program, on their own source, and on mutated copies of the corpus, byte for byte. motlfmt differs in one way: what motlc prints on standard error for `--why`, motlfmt prints on standard output. `selfhost/names` is the name checks (SPEC.md section 11.1 steps 1 to 8): every name made of words, the `use` lines and module cycles, the item names, the fields and variants of structs and choices with the types they name, constants, and function headers and bodies with their locals and scopes, then unused `use` lines. `selfhost/helpers` is a library the programs share: reading a whole file, and closing one that was only read. `selfhost/namer` is `motlnames`, which loads a file or a package as motlc does (motl.toml, glossary.txt, the modules under src, the packages it `uses`) and prints what each name means, or the first name error; `make selfhost-names` (`tools/selfhost_names.py`) compares it with the hidden `motlc names` (rust/README.md). `selfhost/types` is the type checks: where each type may be written (a slice, a handle, a struct that holds a slice), array lengths, `edit` marks, number bases, each function's header and `recurses`, `main`'s header, the type of every value, and each body's flow (code that can't run, a handler that can reach its end, a `return` missing), each call's arguments (their count, labels, modes and types, and the places `edit` and `sink` take), each value against the type it is wanted as, literals and their ranges, the fields of a `make`, what each call gives where it stands (an error not handled, a value from a call that gives none, a result thrown away), each `match` (its value, each `when` value once, the data `as` names, and every variant or an `else`), conversions, constants, structs that hold themselves, recursion, and where slices may be. `motlnames --types` runs it with the name checks, in motlc's order, and prints each type written and each value's type, or the first error; `make selfhost-types` (`tools/selfhost_types.py`) compares it with the hidden `motlc types`. The proofs come after it: index proofs, `realtime`, `together`, exclusive access, and the handle walk, which checks that every handle is closed once on every path. `motlnames --check` runs every check and prints the first error, as a build would. `make selfhost-proofs` (`tools/selfhost_proofs.py`) compares it with the hidden `motlc check`, and every `.err` file of the corpus must match. `selfhost/emit` writes the C: `motlnames --c INPUT` prints a program's C and `motlnames --c-test INPUT` its tests' C, byte for byte as motlc writes them. `make selfhost-c` (`tools/selfhost_c.py`) compares the two on every program, test file and package. `make selfhost-fixed-point` (`tools/selfhost_fixed_point.py`) builds `motlnames` from the C it writes for itself, and checks that the new compiler writes that same C again. Its checks share eight parts, from the source to the C written, and each function takes only the parts it uses; [chapter 15 of the book](book/15-compiler.md) is a tour.

## Known gaps

- The lexicon checks spelling, not sense: it can't tell whether a program uses `frame` the way its definition says.
- Recursion is bounded: each function in a cycle of calls says how deep it may go, `recurses 200` (SPEC.md section 8.8). References, generics, a general allocator and the design doc's `set` parameter mode are absent, by design. Memory sized at run time comes from regions (SPEC.md section 9.6), which are released whole. (`set` is the word for assignment instead.) SPEC.md section 16 lists where the spec narrows the design doc.
- CompCert is checked (see `docs/compcert.md`), but the driver builds with clang only.
- A value of the wrong kind inside an array or struct literal (`none` in an `array 4 of i64`) gets the numeric-conversion help line, which doesn't fit. It needs its own MESSAGES.md entry.
- `else` followed by `if` always continues the chain, so an `else` block can't begin with an `if`. Writing one leaves an extra `end if`, and the error is about the `end` after it, not the `else`. It needs its own MESSAGES.md entry.
- `motlc fmt` keeps each comment where it was, except inside a statement: a comment after a token there moves to the end of the statement's line, and one on a line of its own moves below the statement.
- A program nests at most 200 levels deep (SPEC.md section 4.3). Still, a `match` with more than about 250 arms, or a long `else_if` chain inside deep code, is emitted as C nested deeper than clang's limit of 256 brackets, and clang rejects it.
- The interpreter can't do everything the compiled program does. `connection_abort`, `together`, and the audio device and MIDI stop it. [rust/README.md](rust/README.md) lists the gaps.
