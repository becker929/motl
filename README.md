# MotL v0.1

MotL is a language with no ambiguous words: every symbol has one meaning and every program has one behavior. Every name a program declares is made of words from a lexicon, and each word in the lexicon has one meaning. It compiles to a narrow, checked subset of C99. This repo holds:
- three co-equal prototype compilers, in C, OCaml and Rust
- one shared test corpus
- the trusted runtime and the build driver
- an IDE
- five target programs to write by hand

The language is defined in [SPEC.md](SPEC.md), and its error messages in [MESSAGES.md](MESSAGES.md). The design behind it is the MotL Design Document (https://claude.ai/artifact/AA6xXSfDhdjgNkRPk9EVVB).

## Try it

Open the IDE: https://anthonys-mac-mini.tail771736.ts.net:8850/ on the tailnet, or http://127.0.0.1:8850/ on this Mac.

- **Workspace:** your packages. Each has a `motl.toml` and a `src` folder of modules. **New program** and **New library** make one; **New module** adds a file to the open package.
- **Run:** builds and runs the open file's package with every compiler, side by side. You see the output, the emitted C and the ARM64 assembly. If the compilers disagree, the spec has a gap.
- **Test:** runs every `test "..." { }` block, each in its own process. A failure links to its line.
- **Debug:** builds without optimization and stops in `main`. Tap a line number to set a breakpoint. Step over, into and out go by MotL line. Variables show with their MotL names.
- **MotL source:** the language itself (spec, compilers, runtime, tools and corpus), with syntax highlighting for every language in it. You can edit any of it. **Build compilers** and **Run corpus** rebuild it and test it.

To learn the language, start with an empty file and follow the errors. Each one says what's wrong and how MotL writes it instead.

## Commands

```bash
make          # build all three compilers
make test     # check the lexicon, run the corpus against all three and list any disagreements
make lexicon  # regenerate the compilers' word tables after editing lexicon/
make play     # start the IDE in tmux session motl-ide
make stop     # stop it
```

```bash
python3 -I tools/motl.py run workspace/scratch          # build and run a package (or a .motl file)
python3 -I tools/motl.py test workspace/scratch         # run its tests
python3 -I tools/motl.py build FILE --compiler rust --debug
python3 -I targets/check.py http_server workspace/http_server
```

## What's here

| Path | What it is |
|---|---|
| `SPEC.md` | the language: grammar, types, rules, check order, error codes, runtime API, packages, tests, the emitted-C contract, the driver |
| `MESSAGES.md` | the exact text of every error and its help line; all three compilers print it byte for byte |
| `c/` `ocaml/` `rust/` | the three compilers; each reads `.motl` and writes C99 |
| `runtime/` | the trusted C runtime: checked arithmetic and conversions (generated, with 2.1 million generated tests), output, files, sockets, time, the test harness |
| `lexicon/` | the words names are made of: `core.txt` for every program, plus one file per domain (`net`, `audio`, `graph`, `parse`, `time`, `math`). Each word appears once, with what it means |
| `unicode/` | Unicode 13.0.0 data for the NFC check |
| `corpus/` | programs that must run, trap, fail with a named error, or pass and fail tests, plus packages (see `corpus/README.md`) |
| `tools/` | the driver (`motl.py`), the emitted-C checker (`check_c.py`), the corpus runner, generators and snapshot tool |
| `ide/` | the IDE: `server.py`, the lldb helper `debugger.py`, and the page |
| `targets/` | the five target programs: briefs, fixtures and a checker, no solutions |
| `docs/` | notes, such as `compcert.md`, which records that CompCert 3.18 compiles MotL's C on this Mac |

## How the three are kept honest

Each compiler is written from SPEC.md alone, without reading the other two. When they disagree, the spec is unclear. The fix goes into SPEC.md first, then a corpus program pins it, then the compilers change. Error messages work the same way: each compiler generates its message table from MESSAGES.md, and the runner flags any difference in wording.

Every program is built with the spec's fixed flags, including `-Werror` and UBSan plus ASan with recovery off. Before clang sees the C, the emitted-C checker rejects anything outside the allowed subset. After clang, the driver adds up the measured stack frames along the deepest call path and fails the build if they exceed the package's `stack_budget`.

## Words

A name is split at `_`, and each part must be a number or a word (SPEC.md section 7.5). `core` words work everywhere. A package lists the domains it uses in `motl.toml` (`lexicons = ["net"]`), and can define its own words in `glossary.txt`, one `word: what it means` per line. A glossary can't redefine a lexicon's word, so a word keeps one meaning across MotL. A single file can use every lexicon.

To add a word to MotL, add a line to the right file in `lexicon/` (keep it sorted), then `make lexicon` and `make test`. `tools/lexicon.py` rejects a word that is already in another file.

## Known gaps

- The lexicon checks spelling, not sense: it can't tell whether a program uses `frame` the way its definition says.
- Some built-in names are abbreviations (`shl`, `fma`, `div_trunc`, `clock_mono_ns`), so `core` holds them as words. Renaming the built-ins to whole words would let those leave the lexicon. One already gets in the way: `mono` means monotonic (from `clock_mono_ns`), so audio code can't use it for one channel.
- Recursion, references, generics, allocators, the `set` parameter mode and float printing are absent in v0.1, by design. SPEC.md section 16 lists where the spec narrows the design doc.
- CompCert is checked (see `docs/compcert.md`), but the driver builds with clang only.
- A value of the wrong kind inside an array or struct literal (`none` in a `[4]i64`) gets the numeric-conversion help line, which doesn't fit. It needs its own MESSAGES.md entry.
- Each compiler's `SPEC_NOTES.md` lists the readings it chose where the spec is silent and no corpus program tests the case. `tools/differential.py` finds such cases; the last run found no disagreements in 3,000 mutants.
