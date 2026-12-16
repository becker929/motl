# MotL roadmap: Rust compiler, ZPKT engine, self-hosting

As of 9 Dec 2026. Epoch 1 (phases 0 to 6) is merged; epoch 2 is below.

MotL's goal is to carry large programs, starting with ZPKT's audio engine. The path: one hardened Rust compiler, a ladder of audio targets that each force new language features, and a compiler written in MotL once ZPKT is in good shape.

## At a glance

Read down a column to follow one track. ZPKT work starts at phase 3, once the compiler is consolidated. Self-hosting starts once ZPKT is good.

| Phase | Language | Rust compiler | ZPKT | Self-hosting |
| --- | --- | --- | --- | --- |
| 0. Land v0.2 | v0.2 | Three compilers agree | HTTP checks on the Mac | Starts once ZPKT is good |
| 1. Harden Rust | v0.2 | No wildcards, no panics, default | | |
| 2. v0.3 in Rust | v0.3: the decision log, settled 8 Dec | C, OCaml removed; `motlc fmt` | | |
| 3. Offline audio | v0.4: regions, choices with data | Interpreter, language server | `wav_tools`, `render`, `effects` | |
| 4. Real time | v0.5: `realtime`, threads, queues | WebAssembly (built 9 Dec) | `realtime` | |
| 5. Engine | v0.6: vectorizing, profiler | Incremental builds | `engine`; `hands` adapter | |
| 6. Retire Live | v0.7: song, the phone form | Bootstrap for self-hosting | Clips, arrangement, export: no Live | MotL compiler written in MotL |

## What holds throughout

Every phase keeps the same five commitments.

1. **Nothing hidden.** Each new power arrives as a visible word the compiler checks. Allocation, blocking and time become visible too.
2. **One stored form.** Files hold one canonical text. Views vary by screen.
3. **Readable on a phone and aloud.** New syntax is drawn at 40 columns before it is adopted.
4. **A real program drives each feature.** Features come from targets, not from wish lists.
5. **Every step pays off alone.** Stopping after any phase still leaves something useful.

[DECISIONS.md](DECISIONS.md) holds the open design choices. This roadmap orders the work around them.

## The phases

There are seven phases, from landing v0.2 to retiring Live. Each phase ends at a gate: checks that must pass before the next phase starts. Phases are in order, but have no dates yet.

| Phase | Delivers | Language | Gate |
| --- | --- | --- | --- |
| 0. Land v0.2 | Done 8 Dec. PR #14 merged on 7 Dec. On the Mac, `check.py` passed 18 of 18 cases with each compiler, and `fuzz_http.py --slow` passed 2,000 cases | v0.2 | #14 merged; `targets/check.py` and `fuzz_http.py` pass |
| 1. Harden Rust | Checked exhaustiveness, no panics, a fuzzed compiler, a pinned toolchain. Rust becomes the default | v0.2 | No wildcard arms on syntax-tree types; a long fuzz run finds no panic; every tool defaults to Rust |
| 2. v0.3 in Rust only | v0.3 built 8 Dec (PR #18): every decision is in the compiler, SPEC, corpus and tutorial. Remove C and OCaml; the v0.2 corpus and both compilers live in git history (decided 8 Dec). Settle the decision log. `motlc fmt` replaces `format.py`. Built-in tables are generated | v0.3 | Every decision is Decided or Dropped; the corpus, upgraded to v0.3, passes |
| 3. Offline audio | Merged 9 Dec. v0.4 decided 8 Dec (DECISIONS.md, Claude's defaults); built: math, float printing, program arguments, choices with data (PR #20), regions (PR #21). `wav_tools` done 8 Dec: a reference solution passes its checker, and `ears` measures its normalized files at their targets to 0.001 LU. `render` done 8 Dec: a reference solution's renders are byte for byte the golden files, and as fast as the same program in hand-written C. `effects` done 8 Dec: a reference solution's outputs are byte for byte the Python reference's, and it runs at 1.07× the time of hand-written C. The language server is `motlc lsp` (PR #22). The interpreter runs all of v0.4 and agrees with the compiled C on every corpus program. Left: comparing `effects` with the third-party plugins' renders in Live. Targets `wav_tools`, `render` and `effects`. An interpreter as a second opinion. A language server | v0.4: regions, choices with data, `for value in values`, math library, WAV files | `ears` matches reference renders |
| 4. Real time | Merged 9 Dec. v0.5 decided 9 Dec (DECISIONS.md, Claude's defaults); built: realtime functions (part 1, PR #27), threads and queues (part 2, PR #29), and the audio device, MIDI and standard input (part 3), which the corpus tests with recordings, never the real device. `realtime` done 9 Dec: a reference solution passes all 18 checks five runs in a row, among them a play with every core busy that matches the render byte for byte with no late blocks, and it renders at 0.96× the time of hand-written C. Target `realtime`. A WebAssembly build of the compiler: built 9 Dec (PR #31), so the IDE checks and formats code in the browser (step 10) | v0.5: `realtime`, threads, lock-free queues, audio devices, MIDI | The checker proves the audio callback; a load test shows no dropouts |
| 5. Engine | Merged 9 Dec. v0.6 decided 9 Dec (DECISIONS.md, Claude's defaults). `hands` sends Live Python, not intents, so the engine meets zpkt at the agent song spec. Built 9 Dec: the `engine` brief, its Python reference and checker (PR #32); `motl.py profile` (PR #33); a MotL solution that passes the checker and renders a 124 s, 8-track song in 3.3 s, 36 times real time (86 times the reference); and the zpkt adapter, `zpkt build run SPEC --engine CMD` (zpkt PR #335, merged), whose renders match the reference byte for byte. Measured, then decided: no vectorizing change (the time is in recursive filters) and a whole-build cache (clang is 98% of a build). The friction log's rows built 9 Dec (phase-5-friction): handlers on `set`, three index proofs, `file_remove` and `argument_length`, and the engine solution uses each of them and passes all 45 checks | v0.6: vectorizable loops, a profiler, incremental builds, handlers on `set`, more index proofs, `file_remove`, `argument_length` | `hands` drives the engine with the intents it sends Live; `ears` needs no change |
| 6. Retire Live | Merged 9 Dec. v0.7 decided 9 Dec (DECISIONS.md, Claude's defaults), from a survey of what zpkt's seven steps still need from Live. Built 9 Dec: the `song` target, a superset of `engine` with audio clips, groups, sidechain keys, a limiter on the main (made up for), each pad's tune, volume and pan, and automation of effect numbers; its Python reference and checker (106 checks; 28 of 28 mutants caught). The song's friction log's five rows built 9 Dec (phase-6-friction): a `file_table` handle that owns several open files, regions that grow, guards that prove constants, `minimum` as a loop bound, and `u64` loops over literals; the song solution renders its mix and stems in one pass with them, 5.4 s where it took 9.3 s, and passes all 106 checks. Built 9 Dec (phase-6-fmt): `motlfmt` (selfhost/fmt), the formatter written in MotL, which prints every corpus program, and mutated copies of each, byte for byte as `motlc fmt` does (`make selfhost-fmt`). zpkt's adapter extended to `song` (zpkt PR #336, merged), and a MotL solution that passes all 106 checks. Done 9 Dec: one short track, HW003's engine sketch, made from a song spec with no Live; Anthony heard it and judged that the audio works. Also 9 Dec (PR #38): the stored form is 40 columns wide, and the corpus is flat, so it reads on a phone. Phases 0 to 6 merged to main 9 Dec. Left: warping and plug-in instruments | v0.7 | One ZPKT track made end to end without Live: met 9 Dec |

This moves the cut to one compiler earlier than first discussed. Implementing v0.3 three times would triple 28 decisions' worth of work. Decided 7 Dec: freeze before v0.3, with Rust as the one compiler. Decided 8 Dec: drop the v0.2 corpus rather than keep it running, so C and OCaml are removed, not kept frozen.

## Rust compiler: consolidation and upgrade

Rust becomes the one reference compiler. It was chosen for checked exhaustiveness, its toolchain on the Mac, and its ecosystem for large-codebase tools. Its costs are more code than OCaml and some borrow-checker friction.

**Where it stands (8 Dec 2026).** Phases 0 and 1 are done. All 527 corpus tests pass. Unsafe code is forbidden. It has no dependencies. [rust/README.md](rust/README.md) says how it never panics, and how it is fuzzed.

| Measure | Before phase 1 | Now | Target | Phase |
| --- | --- | --- | --- | --- |
| Code lines (no generated tables, tests, blanks or comments) | 7,170 | 7,840 | about 6,000 | 2 |
| Wildcard `_ =>` arms | 129 | 0 on syntax-tree types; clippy denies them on every enum | 0 on syntax-tree types | 1 |
| `unwrap`, `expect`, `panic!` | 27 | 0, enforced by lint, with indexing | 0, enforced by lint | 1 |
| `.clone()` calls | 158 | 164 | Fewer; typed ids didn't remove them (they copy types and names) | 2 |
| Unit tests | 1 | 61 (2 in the long tier), plus a fuzzer | Per pass, plus fuzzing | 1 |

Explicit match arms added most of the new lines. Phase 2's node table should more than win them back.

**Steps, in order:**

1. **Exhaustiveness (phase 1).** Replace every wildcard arm with explicit ones. Make clippy's `wildcard_enum_match_arm` an error. Adding a node kind then lists every site to update.
2. **Never panic (phase 1).** Deny `unwrap_used`, `expect_used`, `panic` and `indexing_slicing`. Fuzz the compiler with the corpus as seeds. Add a nesting-depth limit with its own message.
3. **Pin and default (phase 1).** Add `rust-toolchain.toml`. Make Rust the default in `tools/motl.py`, `targets/check.py` and the IDE. Keep zero dependencies, with a short written exception list.
4. **Remove the others (phase 2).** Done 8 Dec. C, OCaml and the differential fuzzer are gone; git history keeps them, with the v0.2 corpus they agreed on.
5. **One source for built-ins (phase 2).** Done 8 Dec. `rust/tools/gen_builtins.py` writes the names, signatures, labels, C names and parameter types from SPEC.md's tables, and checks each runtime function against `motl_rt.h`. `make check` fails if the table is stale. Hand-copied tables drifted during the #4 merge.
6. **One parser (phase 2).** Done 8 Dec. `motlc fmt` prints the stored form from the compiler's own parser; `tools/format.py`, its separate parser and the v0.1 converter are gone. It printed the same text as `format.py` for every program, view and document it parses.
7. **Smaller code (phase 2).** Done 8 Dec. The parser numbers every expression, statement and path (`ExprId`, `StmtId`, `PathId`, unique across modules), and the checker keeps its facts in tables by number instead of hash maps keyed by node addresses. `rust/src/walk.rs` is one walk, made in a borrowing and a changing form, that replaced four hand-written ones (mentions, struct literals, reachable calls, declared names). It saved less than hoped: 82 code lines net, and no `.clone()` calls, because those copy types and names, not node keys. The passes that follow control flow keep their own walks.
8. **A second opinion (phase 3).** Done 8 Dec. `motlc run` checks a program as `motlc` does, then runs it from the checked tree with no C compiler; all 585 corpus programs, v0.4 included, give the same output, trap and status both ways, and the fuzzer compares the two. It brings back what three-way agreement gave, and later powers a step debugger.
9. **Language server (phase 3).** Done 8 Dec. `motlc lsp` gives errors as you type, hover that shows `less(a, b)` as `a < b`, go-to-definition across a package, formatting, and fix-its from help texts (rust/README.md, "The language server").
10. **WebAssembly (phase 4).** Done 9 Dec. The IDE checks and formats code on the phone, with no server. `make wasm` builds `motlc_wasm` for `wasm32-wasip1`: 711 KB, or 272 KB gzipped. The page runs it on a WASI of its own, in plain JavaScript, with no new dependency. The IDE checks the open file's package as you type, in a few milliseconds, and the server is the fallback. `make check-wasm` compares it with the native compiler on every corpus program, package and document: all 1,815 agree (rust/README.md, "WebAssembly").

## ZPKT: from Live to one MotL engine

The goal is a single audio engine in MotL, replacing Ableton Live and third-party effects. The work replaces Live one piece at a time. Live keeps running until the engine can do its job.

ZPKT's existing parts anchor every step. `ears` measures sound, so it judges whether MotL's output is right. `hands` turns intent into changes in Live, so it gets a MotL adapter later.

**Why MotL fits.** An audio callback must never allocate, lock, call the system or overrun its time. MotL already hides no allocation and has no exceptions. It also measures its stack bound. A checked `realtime` word would make the rest provable.

| Target | What it does | Language it forces | Checked by | Phase |
| --- | --- | --- | --- | --- |
| `wav_tools` | Read a WAV, normalize it to a loudness target, write it back | Regions, float math, WAV files | `ears` loudness matches the target | 3 |
| `render` | Render a kick, hats and a pad from code to WAV | Choices with data, math library, sample-accurate sequencing | Golden files; `ears` | 3 |
| `effects` | EQ, compressor, saturator, delay, reverb on stems exported from Live | `for value in values`; proven indexing in inner loops | A Python reference of the textbook algorithms (RBJ's cookbook, Freeverb), sample by sample. Then `ears` against the third-party plugins' renders, not done yet | 3 |
| `realtime` | Live audio out, control-thread parameters, MIDI in | `realtime`, threads, lock-free queues, audio devices | The checker proves the callback; a load test | 4 |
| `engine` | Tracks, a processing graph, automation, project files | Vectorizable loops, profiler, incremental builds | `hands` drives it; `ears` unchanged | 5 |
| Retire Live | Clips, arrangement, export | v0.7 | One track made without Live | 6 |

Third-party effects start leaving at `effects`, while Live still hosts the session. The first three targets pay off even if the later ones wait.

Each target follows the HTTP server's pattern: a brief, a tutorial, a checker and a fuzzer.

## Epoch 2: MotL in MotL

Decided 9 Dec. Phases 0 to 6 were epoch 1. It asked whether a strict, wordy language can carry real audio work, and the answer was yes. Epoch 2 writes the MotL compiler in MotL.

**The directive, tentative.** MotL is a language agents write and people read. Anthony reads MotL; agents write it. So a change is judged by how it reads, not by how it types. Choices go to Anthony as short code to read, before and after.

**Why now.** The engine and the song passed phase 6's gate. The formatter, `motlfmt`, already lexes and parses MotL in MotL. A compiler is the largest program MotL could carry. It finds the walls a small target can't.

**The stages.** Each pays off alone. The Rust compiler stays the bootstrap and the judge.

| Stage | Delivers | Gate |
| --- | --- | --- |
| 0. Design | Text, maps and tree-shaped data under MotL's rules. Whether the compiler needs recursion, or keeps its own stack as `motlfmt` does. Packages that depend on packages, so the compiler can share `motlfmt`'s parser. The open rows from epoch 1 | Each choice read and decided by Anthony |
| 1. Front end | The lexer and parser as one package, shared by `motlfmt` and the compiler | Every corpus program parses; syntax errors match `motlc` byte for byte |
| 2. Names | Name resolution and the lexicon check | Every name error in the corpus matches |
| 3. Types | The type checker | Every type error in the corpus matches |
| 4. Proofs | Index proofs, handles, regions, `realtime` and threads | Every `.err` file in the corpus matches |
| 5. C | The C emitter | Its C is byte for byte the Rust compiler's, for every corpus program |
| 6. Fixed point | The compiler compiles itself | Compiling itself twice gives the same output |

**Stage 3, 13 Dec.** Every type error of `motlc types` matches in the comparison (`make selfhost-types`), on the corpus and on mutated copies of it: 95% of inputs are compared in full, with 0 differences on seeds 1 to 3. The rest stop first at a proof (stage 4). One type error waits for the proofs: `unhandled_error.set_index`, since only a proof says whose handler a `set` has. Stacked pull requests #58 to #65; Claude's defaults are in DECISIONS.md, "Stage 3 defaults". The reading gate is Anthony's.

**Stage 4, 14 Dec.** All 568 `.err` files in the corpus match (`make selfhost-proofs`). The comparison runs `motlnames --check` against a hidden `motlc check` on every program, all 54 packages, and about 10,700 mutated copies. Every input is compared in full, with 0 differences on seeds 1 to 3. The proofs are index proofs, `realtime`, `together`, exclusive access (lends to holder structs included), handle copies, and the handle walk. The walk covers closing, use after close, branches, loops, short circuits, and regions with their slices. Stacked pull requests #66 and #67; Claude's defaults are in DECISIONS.md, "Stage 4 defaults". The reading gate is Anthony's.

**Stage 5, 14 Dec.** `motlnames --c` writes every program's C byte for byte as motlc does (`make selfhost-c`). That covers every program of corpus/run and corpus/trap and every program package. `--c-test` does the same for every test file and every package's tests: 212 of 212 inputs are the same. The emitter is `selfhost/emit`. Draft pull request #68; Claude's defaults are in DECISIONS.md, "Stage 5 defaults".

**Stage 6, 14 Dec.** The fixed point is reached (`make selfhost-fixed-point`). `motlnames`, built from Rust's C, writes the C of its own package, 5.4 MB. That C, built by clang as tools/motl.py builds any program, gives a second `motlnames`. The second writes the same C for itself, byte for byte, and the same as Rust's. Both generations write the same C for every program of corpus/run. Pull request #69. Epoch 2's stages are done; what is left is Anthony's reading gate, and the switch from the Rust compiler to the MotL one.

**v0.13, after the fixed point (15 Dec).** An outside review held the compiler in MotL to MotL's five commitments and found where it bends them: one word with two meanings across packages, `edit check` in most functions, writes dropped by `otherwise return;`, `none_here` as "nothing", tables of data on lines 30,000 characters long, and loose stack budgets. Most were forced by a rule of the language. v0.13 changes those rules (DECISIONS.md, "v0.13"), then rewrites the compiler in MotL to use them, keeping the fixed point. Data moves out of the source: a constant may take its bytes from a file when the program is built.

**Reading is a gate too.** Every stage keeps the phone form: 40 columns, flat code, inner results named with `let`. Each file opens with a comment saying what it does, in plain words. At the end of each stage, Anthony reads a function or two on his phone. If he can't follow one, it is rewritten.

**What waits.** Warping, plug-in instruments, and comparing `effects` with Live's plug-ins. The engine keeps working; epoch 2 changes the language only where the compiler needs it.

## Risks and open questions

| Risk | Why it matters | Response |
| --- | --- | --- |
| DSP speed | Bounds checks and missed vectorization could cost 2–5× in inner loops | Benchmark against hand-written C in `render`. Settle proven-or-handled indexing first. **8 Dec:** `render` in MotL runs at 0.97× the time of hand-written C, and 1.45× with the sanitizers on (`bench/run.py`). Its time goes to `sin` and `exp`. `effects` runs at 1.07× (2.35× with the sanitizers); its delay, reverb and EQ loops alone, all arithmetic and proven indexes, at 1.12×. So far, checked arithmetic and bounds checks cost about a tenth. Then the interpreter's port moved `sine`, `power` and the other inexact functions out of line, so a call gives the same bits wherever it is; `effects` went to 1.14× and `render` stayed at 0.98×. **9 Dec:** `realtime`'s 16-voice synthesizer renders at 0.96× hand-written C (874× real time), 2.15× with the sanitizers |
| Losing the second opinion | Three agreeing compilers caught real bugs | Accepted 8 Dec for phase 2. Restored 8 Dec by the interpreter (step 8): the corpus and the fuzzer run each program both ways |
| Live is mostly interface | Editing clips and arrangement is decades of work; the engine is the smaller part | The editing interface may stay a web app driven by `hands` |
| Borrow-checker friction | Compiler passes rewrite trees in place | Typed ids into one node table |
| Scope creep in `realtime` | A full effect system is a research project | Start with a fixed list of banned calls, then grow |

**Open questions:**

- Should the HTTP target stay in the corpus once audio targets exist?
- Which audio platform comes after CoreAudio: ALSA, JACK or PipeWire?
- Does the step debugger belong to the interpreter or to the compiled program?
- How are ZPKT's Python parts (`ears`, `hands`) and MotL parts tested together?

## Glossary

| Term | Meaning |
| --- | --- |
| Audio callback | The function the audio device calls for each block of samples |
| Bootstrap | The existing compiler used to build the first self-hosted one |
| Choice with data | A closed set of variants, each carrying its own fields |
| Corpus | MotL's test programs, each with its expected result |
| Differential testing | Running several implementations on one program and comparing |
| Exhaustiveness | The compiler checks that every case of a type is handled |
| Fixed point | Compiling the compiler with itself gives identical output |
| Gate | Checks that must pass before the next phase starts |
| Language server | A process that gives editors live errors, hover and navigation |
| Lock-free queue | A way for threads to pass messages without waiting on each other |
| Region | Memory reserved up front, then never allocated again |
| Self-hosting | A language's compiler written in that language |
| Vectorization | One instruction working on several samples at once |
| WASI | The system interface a WebAssembly program uses outside a browser: arguments, input and output, the clock |
| WebAssembly | A portable format that runs compiled code in a browser |
