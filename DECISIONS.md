# MotL decision log

Each row names a choice, the options, and what was decided. Status moves from Open to Leaning to Decided, or to Dropped. The project is early, so a decision can still be reversed if using it shows it is wrong.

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
