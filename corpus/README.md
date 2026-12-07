# The corpus

Programs every compiler must handle identically. `make test` runs them all against every built compiler. The files themselves are the source: edit them directly. Files starting with `v1_` began in MotL v0.1, and `v2_` in v0.2; `tools/upgrade.py` converted the v0.1 programs to v0.2 syntax, and moved each expected error position to where the same token now stands.

| Directory | Built with | First line | Also |
|---|---|---|---|
| `run/` | `motlc FILE` | `// expect: exit N` | `NAME.out`: the exact stdout |
| `trap/` | `motlc FILE` | `// expect: trap KIND` | `NAME.out`: stdout before the trap; `NAME.err`, if present: the exact stderr |
| `fail/` | `motlc FILE` | `// expect: error CODE LINE` or `LINE:COL` | `NAME.err`, if present: the exact two lines |
| `test/` | `motlc test FILE` | `// expect: test STATUS` | `NAME.out`: the test program's exact stdout |
| `pkg/NAME/` | `motlc build` or `motlc test` | the file `expect` holds `exit N`, `trap KIND`, `test STATUS`, or `error CODE PATH:LINE:COL` | `out`, `err` as above |

A package is built with `motlc test` when `expect` says `test`, and with `motlc build` otherwise.

Each program runs in a fresh empty directory, so programs that create files don't see each other. `.err` files are written by `tools/snapshot_errors.py`, only where all three compilers already agree, and then lock the text.
