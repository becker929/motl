# MotL decision log

Each row names a choice, the options, and what was decided. Status moves from Open to Leaning to Decided, or to Dropped. The project is early, so a decision can still be reversed if using it shows it is wrong.

## v0.5: phase 4, real time

**Taken 9 Dec 2026.** Anthony asked Claude to go on through the plan on its own defaults (ROADMAP.md). Every v0.5 row below is Claude's default, made while drawing the `realtime` target in the proposed syntax. A row says which PR builds it once one does.

### Real-time code

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| How code says it is real-time | A keyword; a package setting; a naming rule | A keyword, `realtime`, written before `function`: `realtime function voice_step takes ...` | Decided |
| What `realtime` rules out | A fixed list of banned calls; an effect system; time bounds | A fixed list, as ROADMAP's risk row said. A `realtime` function calls only `realtime` functions, built-in operations, and the runtime functions SPEC marks real-time: sending and receiving on a queue, `midi_receive`, `audio_write`, the clock and `format_u64`. It can't take memory, open or close anything, print, read input, sleep or start threads. Loops, failing calls and traps stay | Decided |
| Proving it takes bounded time | Loop bounds; a cost model; measure | Measure. Loops stay allowed, and the target's load test is the check. Reopen if a dropout comes from something a rule could have caught | Decided |
| A trap on the audio thread | Trap as anywhere; play silence and count it | Trap as anywhere. A trap is a bug, and nothing is silent: the program ends | Decided |
| Who may call a `realtime` function | Anyone; only other `realtime` functions | Anyone. A test calls a filter directly, and an offline render calls the audio loop on the main thread | Decided |

### Threads

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| How threads start | `spawn` with a handle to `join`; a block that waits for all; only the audio callback | A block: `together`, call statements, `end together`. Each call runs on its own thread, and the block ends when every call has returned. Nothing outlives the block, so what the calls borrow needs no lifetimes | Decided |
| What threads may share | Anything behind a lock; only queues | Only queues. Exclusive access (SPEC 7.2) holds across all the calls of a `together`: a variable passed `inout` or `sink` to one call can't appear in another. `let` arguments are copies. The one exception is a `queue`, which several calls may have `inout` | Decided |
| What a call in `together` may be | Any call; a call of a function with no result and no `fails` | A call statement of a user function with no result and no `fails`. A failure on another thread would need a rule for where it goes, and the target doesn't need one | Decided |
| Locks | Mutexes; none | None. Queues only. Reopen at `engine` if a shared structure needs one | Decided |
| Stack | One size for every thread; a size per call | One budget, 1 MiB, the same as `main`'s. The driver checks each call of a `together` against it, from that call down | Decided |
| Threads in the interpreter | Real threads; one at a time; not yet | Not yet. `motlc run` stops on `together` with a clear message, and the corpus runs those programs compiled only. An audio program can't run there anyway, with no device. Reopen at phase 5 | Decided |

### Queues

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Shape | One sender and one receiver; many of each; a channel with two ends | One handle, `queue of T`, that any number of threads may send on and receive from. So one handle can go to several calls, and no new rule says which end is which. Bounded and lock-free: Vyukov's bounded multi-producer, multi-consumer ring | Decided |
| When it is full or empty | Wait; fail; drop | Never wait. `queue_send` fails with `full`; `queue_receive` gives `none`. A real-time thread must not wait, and a dropped message would be silent | Decided |
| What it carries | Any value type; bytes | Any value type, copied in and out. The declared type gives it, as for `region_take`: `mutable notes: queue of note = queue_create(capacity: 64) otherwise ... end otherwise` | Decided |
| Its memory | Taken from a region; its own | Its own, taken by `queue_create` and given back by `queue_release`. Neither of those is real-time | Decided |

### Audio and MIDI

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Who calls whom | The device calls a MotL function for each block; MotL writes each block and waits | MotL writes. A `realtime` loop calls `audio_write` once per block, and the call waits while the device has no room. That needs no function values and no new kind of call, and the loop keeps its state in ordinary variables. It costs one block of latency: 2.7 ms at 128 frames and 48 kHz | Decided |
| Scheduling | Ordinary threads; real-time threads | Real-time. The first `audio_write` from a thread joins it to the device's audio workgroup, so macOS schedules it like the device's own thread | Decided |
| Which device | The default output; by name | The system's default output. A recording device writes to a WAV file instead, paced in real time or as fast as it can, for tests and load tests that make no sound | Decided |
| Samples | `f32` interleaved; one slice per channel | `f32`, interleaved, as in a WAV file | Decided |
| Dropouts | Silent; counted | Counted. When the device needs a block and none is ready, it plays silence, and `audio_late_blocks` counts that block as late once the program writes the next one. So the wait after the last block, before `audio_close`, is not a dropout. A paced recording records a late block as a block of silence | Decided |
| MIDI in | Hardware sources; a virtual destination | Both. `midi_open` listens to every source present when it is called, and makes a virtual destination with the given name, so Live can send to it. Channel messages only, as three bytes in a `midi_message` | Decided |
| MIDI timing | Timestamps in frames; the next block | The next block: a message counts from the start of the block after it arrives. Sample-accurate MIDI waits for phase 5 | Decided |
| Input for a control thread | None; `read_standard_input` | `read_standard_input`, so a control thread can take typed commands | Decided |
| How reading input fails | `io_error`; a choice of its own | Its own, `input_error`: `timed_out`, `io` and `unexpected`. `io_error`'s other variants, `broken_pipe` and `no_space`, are about writing, and a timeout isn't an I/O error. It lives in `motl_rt.c`, so a program that only reads input links no audio framework | Decided |
| The type of a MIDI message | Three `u8` results; a choice by kind; a struct the language declares | A built-in struct, `midi_message`: `status`, `first` and `second`, all `u8`, as the bytes arrive. It needs no module and no `use`, and is made, read and set as any struct, `make midi_message(...)` included, so a test can build one. A choice by kind waits for a program that needs it | Decided |
| Platforms | CoreAudio only; also ALSA, JACK or PipeWire | CoreAudio and CoreMIDI only. ROADMAP's open question stays open | Decided |

### New words

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Keywords | — | `realtime`, `together` and `queue`. `queue` is a type word like `slice`, so it is no longer a name, but `work_queue` still is | Decided |

## v0.4: phase 3, offline audio

**Taken 8 Dec 2026.** Anthony asked Claude to go through phase 3 on its own defaults (ROADMAP.md). Every v0.4 row below is Claude's default, made while drawing `wav_tools`, `render` and `effects` in the proposed syntax. A row says which PR builds it once one does.

### Choices with data

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Variants that carry data | Fields on the variant's line; one value per variant; structs only (today) | Fields on the line after `with`: `kick with pitch: f64, decay: f64`. A long list goes in a struct, held in one field | Decided |
| Building a variant with data | `make sound.kick(pitch: 50.0, decay: 0.3)`; a call with no `make` | `make`, with the rules of a struct literal. A variant with no data is still `sound.rest` | Decided |
| Reading the data | `when sound.kick as drum then` names it; the fields become names in the arm; the matched name changes type in the arm | `as NAME`, on an arm with one variant: `drum.pitch` reads a field. In v0.4 the name is used only through its fields | Decided |
| Equality and conversion | Compare field by field; not at all | Not at all, as for structs. `convert` to and from integers only for a choice with no data | Decided |
| Failures with data | Error choices may carry data; error choices stay plain | They may: `fail make parse_error.bad_byte(position: index);`. The runtime's error choices stay plain | Decided |

### Numbers

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Math functions | Operations like `negate`; labeled functions (`sine(angle: x)`); a module | Operations: `square_root`, `sine`, `cosine`, `tangent`, `hyperbolic_tangent`, `exponential`, `logarithm`, `logarithm_10`, `power`, `floor`, `ceiling`, `round`, `absolute`, `minimum`, `maximum` | Decided |
| How exact | All correctly rounded; whatever the C library gives | `square_root`, `floor`, `ceiling`, `round`, `absolute`, `minimum` and `maximum` are exact. The rest are the platform C library's, and the interpreter calls the same library | Decided |
| `round` and ties | Away from zero, as C's `round`; to even | To even, as IEEE and `convert` round | Decided |
| `minimum` with NaN | NaN wins (IEEE 754-2019); the number wins (C's `fmin`) | NaN wins. A NaN that `minimum` quietly drops is a bug that hides | Decided |
| Printing floats | None (today); the fewest digits that read back; a format string | `print_f32` and `print_f64`: the fewest digits that read back exactly. `1.0`, not `1`. An exponent below 0.000001 or from 1e21. `nan`, `infinity`, `-infinity` | Decided |

### The outside world

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Program arguments | `argument_count` and `argument_copy`; `main` takes the arguments | Two runtime functions. `main` keeps no parameters. A test build has no arguments | Decided |
| WAV files | Runtime functions that read WAV; MotL code over bytes | MotL code over bytes, in `wav_tools`. The runtime only reads and writes bytes: the kernel is a library | Decided |

### Memory

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Memory sized at run time | Regions reserved up front; fixed arrays only (today); a general allocator | Regions | Decided |
| What a region is | A handle; a budget in `motl.toml`; a block statement | A handle, `region`, made by `region_create(bytes: ...)` and released exactly once by `region_release(sink memory)`, like a file. A path that ends in `exit` releases nothing | Decided |
| Memory taken from a region | A new `buffer of T`; a slice held by a `mutable` | A slice: `mutable samples: slice of f32 = region_take(inout memory, count: frames) otherwise ...`. No new type or keyword (`buffer` is a common name). Every element starts at zero | Decided |
| What such a slice can do | What an array can; what a slice parameter can | What a slice parameter can: index, set, `for`, `length`, pass on as a slice. It is never copied, returned or stored, so it never outlives its region | Decided |
| Freeing part of a region | Never; reset all at once; marks | Never, in v0.4. Real-time code will take all its memory before it starts | Decided |
| Cleanup when leaving (from v0.3) | `defer`; release by hand | By hand. A region is passed `inout` to the functions that take from it, so only `main` releases it, and `exit` needs no release. Reopen if `wav_tools` or `effects` shows otherwise. **8 Dec:** both worked by hand. Each resource gets an owner function that creates it, calls one inner function, and releases it on both paths. `effects` holds two files and three regions in three owner functions, each calling the next, each with the same shape. It is verbose but never wrong; `defer` would save lines, not bugs. Kept | Decided |

## v0.3: settled 8 Dec 2026

Anthony took every lean as it stood and left the three Open rows to Claude's defaults, which are marked below. Most entries come from the v0.2 design critique of 2026-12-06. The rest came up while drawing programs in the proposed syntax. The baseline was v0.2 with free whitespace (PR #12). **Every Decided row is built in PR #18** (8 Dec), with its SPEC rule and corpus tests.

### Ready to take

These are small and low-risk. Each fixes something the critique showed is wrong or wordy.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Fix outdated docs | Fix now, or batch with v0.3 | Fix now: MESSAGES says bit operations are missing, and still shows `?T` and `}`. (The tutorial's `[80]u8` and `{ file, net }` are fixed.) | Decided |
| Handlers on `_ =` and `return` | Allow `_ = call(...) otherwise` and `return call(...) otherwise`, or keep temporaries | Allow. It removes throwaway names like `ok_length`. Fix the `unused_result` help too | Decided |
| `at` with a dotted index | Make `buffer at line.path_low` index by the field, or keep "name it first" | Index by the field. Today it parses as `(buffer at line).path_low` | Decided |
| Word for "up to, not including" | `until` for loops and slices, keep `to` | `until`: `0 until count`. `to` stays for `set` and `convert` | Decided |
| Arrays where slices are expected | Pass an array whole as a slice; infer a constant's length | Both. `inout buffer: chunk` replaces `from 0 to 4096`; `array of u8` needs no count | Decided |
| Reusing names in separate blocks | Allow in sibling blocks only, or keep the ban | Allow in sibling blocks. Still ban shadowing a live name | Decided |
| Carriage return in strings | Add `\r`, or keep `\u{d}` | Add `\r` | Decided |

### Words and marks

These change how programs read. Each one touches the grammar.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| A word for failure handlers | Keep `else`; use `otherwise` for handlers only | `otherwise ... end otherwise`. `else` then means only "the other branch" | Decided |
| Naming the failure in a handler | `as failure` (today); drop `as` (needs 2-token lookahead, not LL(1)); `otherwise with failure`; `failure` as a keyword, no binding | `failure` as a keyword. Nested handlers see the innermost; save the outer with `let` | Decided |
| `else if` chains | Keep `else` + `if` chaining, add a clear error; one keyword `else_if` | `else_if`. Today an `else` block cannot start with `if`, which is a gap in what the language can say | Decided |
| Where `inout` and `sink` go | Mode first everywhere (`inout buffer: x`); mode after the colon everywhere (critique) | Mode first. Only labeled calls change; declarations and shorthand stay | Decided |
| A word for building a struct | `make point(...)`; no word (today) | `make`. Today `point(east, north: 2)` looks like a call, and the compilers must look the name up to tell | Decided |
| Order of operation arguments | Keep order, document the rule; labels on non-commutative operations | Keep order. State the rule in SPEC §6: the order you'd write with a symbol. IDE hover shows `a < b` | Decided |

### What programs mean

These change what a program does, not just how it looks.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| `and` and `or` | Keep both sides always evaluated; add short-circuit versions (`and_then`); make `and`/`or` short-circuit | Short-circuit. The second argument runs only if needed. Bounds guards stop trapping | Decided |
| Indexing past the end | Trap (today); every index takes `otherwise`; range-proving types; proven or handled | Proven or handled. The compiler accepts constants, `0 until length(values)` loops and listed guards; elsewhere it asks for `otherwise` | Decided |
| A loop over values | Add `for value in values`, or keep index loops only | Add it. Most indexing then disappears | Decided |
| Which guards count as proof | A fixed list in SPEC; flow analysis | A fixed list, written out exactly in SPEC. Otherwise "proven" becomes a guess. Default taken 8 Dec. `effects` added one entry the same day: `if and(C1, C2) then` proves what each part proves, since a delay line's read needs its position and the frame index both in range | Decided |

### Flat code

Flat code is a norm, not a rule. The compilers accept deep code. Examples and tools steer toward flat.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| A style section in SPEC | Write the norms down, or leave them implicit | Write them: return early, move loops into functions, keep handlers short | Decided |
| One-line "pass it on" | `otherwise fail;` fails with the same failure; keep the three-line form | Add it. The formatter always prints the short form, so there is still one stored form | Decided |
| A nudge in the IDE | Darker rails past depth 3; a hint; nothing | Darker rails. Deep code looks heavy, with no error | Decided |
| `otherwise` when a call wraps | Keep `otherwise` on the line of the closing `)`; give it its own line | Keep it with the `)`. Alone, it looks like an afterthought | Decided |
| Cleanup when leaving | Scope-exit cleanup (like `defer`); keep nested handlers | Not in v0.3. Cleanup belongs with regions and resources in v0.4, where `wav_tools` will show what it needs. Default taken 8 Dec | Dropped |

### Numbers, characters and words

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Grouping digits | View-only grouping in the IDE; `_` allowed inside numbers; the stored form always groups | The stored form groups: 3 digits for decimal, 4 for hex and binary. Fallback: view-only | Decided |
| Byte literals for characters | A literal for one character's byte; keep raw numbers like 48 for `0` | A character literal: `'0'` is the byte 48, typed `u8`. One ASCII character or one string escape. Default taken 8 Dec | Decided |
| Words with several meanings | One meaning per word (today); several listed meanings; a glossary may add a meaning | Several listed meanings. A glossary adds, never removes. The promise becomes "every meaning is written down" | Decided |
| Plurals | List each form (today); allow a plain `-s` plural | Allow `-s` only. Other inflections stay listed | Decided |
| Screen coordinates | `east`/`north` (today); add `across`/`down`; use `column`/`row` | Add `across`/`down`. On screens, y grows downward | Decided |
| The word `left` | Keep "first of two operands"; reword | Reword. Operations no longer use `left` as a label | Decided |

### Raised but not worked through

These came up without options. Each was closed on 8 Dec with Claude's default; none changes the grammar in v0.3.

- **Closing-paren stacks aloud.** `not(is_some(value: find(...)))` ends in several `)`. Dropped: the style section says to name inner results with `let`.
- **`to` and `two` aloud.** "Set count to two" is hard to hear. Dropped: `until` takes over ranges, and the read-aloud test checks the rest.
- **Nested conversions.** `convert convert 200 to u8 to i16` is hard to pair up. Dropped: convert in two `let` steps.
- **`until` in slices.** `greeting from word.low until word.high` is long on a phone. Dropped: the view wraps it.
- **`make` inside arguments.** `step(make point(...))` hides the word mid-line. Dropped: highlighting is enough.
- **The `else`-then-`if` gap.** `else_if` is adopted, so an `else` block may now start with an `if` of its own, which closes the gap.

## Glossary

| Term | Meaning |
| --- | --- |
| Handler | The block after a call that runs if the call fails or finds nothing |
| Short-circuit | `and` skips its second argument when the first is false; `or` when it is true |
| LL(1) | The parser decides each step from one token of lookahead. `tools/grammar.py` checks it |
| Stored form | The one way a file is written, printed by `motlc fmt` |
| View | How the IDE shows a file: any indent and width |
| Sibling blocks | Blocks side by side, like two loops one after the other |
| Shadowing | Declaring a name that hides another name still in use |
| Trap | The program stops with a line and column: a bug, not a failure |
| Mode | `inout` (may change the caller's variable) or `sink` (takes it away) |
| Region | Memory reserved up front, then handed out in pieces and never freed piece by piece |
| Choice with data | A closed set of variants, each carrying its own fields |
| Operation | A built-in called with no labels, such as `add` or `sine` |
