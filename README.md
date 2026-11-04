# MotL slice 1

Three co-equal prototype compilers for the first slice of MotL, one shared test corpus, and a playground. The language is defined in [SPEC.md](SPEC.md); the design behind it is the MotL Design Document (https://claude.ai/artifact/AA6xXSfDhdjgNkRPk9EVVB).

## Try it

Open the playground: https://anthonys-mac-mini.tail771736.ts.net:8850/ on the tailnet, or http://127.0.0.1:8850/ on this Mac. To learn the language from scratch, press New for a blank page and press Run. Each error says what is wrong and how MotL writes it instead, and following the help leads to a working program. Write a program, press Run, and see what each compiler did, side by side: the output, the C it emitted, and the ARM64 assembly clang made from that C. The Examples menu loads every corpus program, including ones that trap or fail to compile.

## Commands

```bash
make          # build all three compilers
make test     # run the corpus against all three and list any disagreements
make play     # start the playground in tmux session motl-playground
make stop     # stop it
```

`python3 -I tools/run_corpus.py rust -k shadow` runs one compiler on part of the corpus.

## What's here

| Path | What it is |
|---|---|
| `SPEC.md` | the slice 1 language: lexical grammar, syntax, rules, error codes, emitted-C contract |
| `MESSAGES.md` | the exact text of every error message and its help line. All three compilers print it byte for byte |
| `c/` `ocaml/` `rust/` | the three compilers. Each reads `.motl` and writes C99 |
| `runtime/` | the trusted C runtime: checked arithmetic, traps, output |
| `corpus/run` `trap` `fail` | programs that must run, trap, or fail with a named error at a given line. `fail/*.err` locks each error's exact text |
| `tools/run_corpus.py` | the runner; `tools/gen_corpus.py` writes the corpus; `tools/snapshot_errors.py` writes `.err` files where all three compilers agree |
| `playground/` | `server.py` (stdlib Python) and `index.html` |

## How the three are kept honest

Each compiler was written from SPEC.md alone, without reading the other two. When they disagree, the spec is unclear. The fix goes into SPEC.md first, then a corpus program pins it, then the compilers change. Error messages work the same way: MESSAGES.md is the spec, each compiler generates its message table from it, and the runner flags any difference in wording. That loop has already fixed five gaps in the language rules: the order of errors within a statement, signature checking order, trigraphs in strings, warning-free C for uncalled functions, and string arguments to parameters of unknown type.

Every emitted program is built with the spec's fixed flags, including `-Werror` and UBSan plus ASan with recovery off. The C compiler also runs the corpus under its own sanitizer build: `make -C c check`.

## Known gaps

- The NFC check is reduced: text fails if it contains a combining mark (U+0300 to U+036F). Full NFC needs Unicode tables that the C prototype doesn't have.
- The stack-bound check and the separate emitted-C checker from the design doc are not built yet.
- Slice 1 has only `i64`, `bool`, functions, `let`/`var`, `if`, `while` and printing.
