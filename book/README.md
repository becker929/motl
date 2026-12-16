# The Mot Language Book

MotL is the Mot Language. A mot is a word, and MotL is a language of words. Each word has one meaning. Each program has one behavior.

This book teaches you to read MotL. Writing comes second. In this project, agents write most of the code and people read it. So the book is about what code says, and how to hear it.

It covers MotL v0.13, which is still being built. A chapter that leans on something not yet merged says so at the top.

## Who it is for

You know some programming already. Python is enough. Where MotL differs from Python, the book says how.

You don't need to know C. MotL compiles to C, but you never write it. One late chapter shows what the C looks like.

## How to read it

Read the chapters in order. Each one uses only what the ones before it taught.

Every example is a real program, or a piece of one. Under a program you'll often see its output. A checker runs each program and compares, so the output is what really happens. That includes the errors.

The code is in the stored form. It is 40 columns wide, with one space for each level of a block. That is the width of a phone held upright. Every example fits there.

## Contents

1. [Hello, reader](01-hello.md): the first program, how to run it, and how errors teach.
2. [Names are words](02-words.md): the lexicon, and why `cnt` is not a name.
3. [Values](03-values.md): numbers, operations written as calls, and what overflow does.
4. [Functions and modes](04-functions.md): `view`, `edit` and `sink`.
5. [Flow](05-flow.md): `if`, loops and `match`.
6. [Structs, arrays and choices](06-structs.md): values put together, and copied, never shared.
7. [Nothing and failure](07-failure.md): optionals, errors, handlers and `trap`.
8. [Slices and proofs](08-slices.md): views of arrays, and why an index must be proven.
9. [Memory](09-memory.md): regions, lists, and structs that hold slices.
10. [Handles](10-handles.md): files, tables and regions, each closed exactly once.
11. [Packages](11-packages.md): modules, public names, tests, glossaries and data files.
12. [Threads and real time](12-threads.md): `together`, queues, and functions that never wait.
13. [Recursion and the stack](13-recursion.md): `recurses`, cycles, and the stack budget.
14. [From MotL to C](14-c.md): reading the C the compiler writes.
15. [The compiler in MotL](15-compiler.md): a tour of its packages, its parts, and how it builds itself.

Appendices:

- A. [The stored form](a-stored-form.md): the one layout, and other views of it.
- B. [Reading aloud](b-aloud.md): a word for each mark.
- C. [The words of this book](c-words.md): its terms, and where each is explained.

## Checking the book

```bash
python3 -I tools/book.py
```

It runs every program in the book. It compares each run with the output shown under it. It also checks that every piece of code is in the stored form. Blocks of other kinds are checked too: packages, C excerpts, spoken forms, views, and excerpts of the compiler's own source. `tools/book.py` says how.

A package is shown as its files. Each file's fence names its path, such as ```` ```motl src/main.motl ````. A package starts at its `motl.toml` block. A later block with the same path replaces that file, and the output under it shows the package as it then stands. ```` ```output test ```` shows its tests.
