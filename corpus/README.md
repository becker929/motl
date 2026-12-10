# The corpus

Programs every compiler must handle identically. `make test` runs them all against every built compiler. The files themselves are the source: edit them directly. Files starting with `v1_` began in MotL v0.1, and `v2_` in v0.2; a converter, now in git history, moved them to v0.2 syntax.

| Directory | Built with | First line | Also |
|---|---|---|---|
| `run/` | `motlc FILE` | `// expect: exit N` | `NAME.out`: the exact stdout; `NAME.err`, if present: the exact stderr, which is otherwise empty |
| `trap/` | `motlc FILE` | `// expect: trap KIND` | `NAME.out`: stdout before the trap; `NAME.err`, if present: the exact stderr |
| `fail/` | `motlc FILE` | `// expect: error CODE LINE` or `LINE:COL` | `NAME.err`, if present: the exact two lines |
| `test/` | `motlc test FILE` | `// expect: test STATUS` | `NAME.out`: the test program's exact stdout |
| `pkg/NAME/` | `motlc build` or `motlc test` | the file `expect` holds `exit N`, `trap KIND`, `test STATUS`, or `error CODE PATH:LINE:COL` | `out`, `err` as above |

A package is built with `motlc test` when `expect` says `test`, and with `motlc build` otherwise.

A package may use others (SPEC.md section 12.4). `uses_front` uses `front_library`, which uses `back_library`; each of these is in the corpus in its own right. A package used only to make an error, like a broken one or one of a cycle, sits in a `parts/` folder inside the package that uses it, so the corpus doesn't run it alone.

A single file's second line may be `// arguments: A B ...`: the program then runs with those arguments, split at spaces.

A single file `NAME.motl` with a `NAME.in` beside it gets that file's bytes as its standard input, through a pipe that is closed after them. Any other program's standard input is empty.

Each program runs in a fresh empty directory, so programs that create files don't see each other, and nothing they create lands in the repository. No program opens the real audio device or makes a sound: the audio programs record to files instead. `.err` files are written by `tools/snapshot_errors.py`, and then lock the text.

## Both ways

`make check` runs the corpus twice. The `rust` run compiles each program to C, builds it with clang and runs it. The `interp` run gives the same file to `motlc run`, the reference interpreter, with no C compiler. Each run must match the expected results, and the two must agree with each other.

```bash
python3 -I tools/run_corpus.py rust interp   # what make check runs
python3 -I tools/run_corpus.py interp        # the interpreter alone, in under a second
```

`motlc run --test` stands in for `motlc test`, and `motlc run PACKAGE_DIR` for `motlc build`. A `fail/` program must give the same error both ways.

A program the interpreter can't run, such as one that calls `connection_abort`, is skipped, not failed. The runner counts the skipped programs and prints each one with the reason. None are skipped today.

A program that reaches a `together` block is compiled only. The interpreter runs one thread, so it stops at the block with status 2 (SPEC.md section 1). So is a program that calls a function of the audio device or MIDI (SPEC.md sections 9.8 and 9.9): the interpreter has neither, so it stops at the call. The runner counts these programs apart from the skipped ones, says why, and names each one with what stopped it and where. A `fail/` program with `together` still runs both ways: the interpreter checks it before it runs.
