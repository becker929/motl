# MotL decision log: to decide by v0.3

Every decision here must be made before v0.3 ships. Each row names the choice, the options, and the current lean. A lean is a recommendation, not a decision. Status moves from Open to Leaning to Decided, or to Dropped. Most entries come from the v0.2 design critique of 2026-12-06. The rest came up while drawing programs in the proposed syntax.

The baseline is v0.2 with free whitespace (PR #12). Examples use the proposed syntax unless marked "today". When a row is decided, record the decision and the PR that makes it.

## Ready to take

These are small and low-risk. Each fixes something the critique showed is wrong or wordy.

| Decision | Options | Lean | Status |
| --- | --- | --- | --- |
| Fix outdated docs | Fix now, or batch with v0.3 | Fix now: MESSAGES says bit operations are missing, and still shows `?T` and `}`. (The tutorial's `[80]u8` and `{ file, net }` are fixed.) | Leaning |
| Handlers on `_ =` and `return` | Allow `_ = call(...) otherwise` and `return call(...) otherwise`, or keep temporaries | Allow. It removes throwaway names like `ok_length`. Fix the `unused_result` help too | Leaning |
| `at` with a dotted index | Make `buffer at line.path_low` index by the field, or keep "name it first" | Index by the field. Today it parses as `(buffer at line).path_low` | Leaning |
| Word for "up to, not including" | `until` for loops and slices, keep `to` | `until`: `0 until count`. `to` stays for `set` and `convert` | Leaning |
| Arrays where slices are expected | Pass an array whole as a slice; infer a constant's length | Both. `inout buffer: chunk` replaces `from 0 to 4096`; `array of u8` needs no count | Leaning |
| Reusing names in separate blocks | Allow in sibling blocks only, or keep the ban | Allow in sibling blocks. Still ban shadowing a live name | Leaning |
| Carriage return in strings | Add `\r`, or keep `\u{d}` | Add `\r` | Leaning |

## Words and marks

These change how programs read. Each one touches the grammar.

| Decision | Options | Lean | Status |
| --- | --- | --- | --- |
| A word for failure handlers | Keep `else`; use `otherwise` for handlers only | `otherwise ... end otherwise`. `else` then means only "the other branch" | Leaning |
| Naming the failure in a handler | `as failure` (today); drop `as` (needs 2-token lookahead, not LL(1)); `otherwise with failure`; `failure` as a keyword, no binding | `failure` as a keyword. Nested handlers see the innermost; save the outer with `let` | Leaning |
| `else if` chains | Keep `else` + `if` chaining, add a clear error; one keyword `else_if` | `else_if`. Today an `else` block cannot start with `if`, which is a gap in what the language can say | Leaning |
| Where `inout` and `sink` go | Mode first everywhere (`inout buffer: x`); mode after the colon everywhere (critique) | Mode first. Only labeled calls change; declarations and shorthand stay | Leaning |
| A word for building a struct | `make point(...)`; no word (today) | `make`. Today `point(east, north: 2)` looks like a call, and the compilers must look the name up to tell | Leaning |
| Order of operation arguments | Keep order, document the rule; labels on non-commutative operations | Keep order. State the rule in SPEC §6: the order you'd write with a symbol. IDE hover shows `a < b` | Leaning |

## What programs mean

These change what a program does, not just how it looks.

| Decision | Options | Lean | Status |
| --- | --- | --- | --- |
| `and` and `or` | Keep both sides always evaluated; add short-circuit versions (`and_then`); make `and`/`or` short-circuit | Short-circuit. The second argument runs only if needed. Bounds guards stop trapping | Leaning |
| Indexing past the end | Trap (today); every index takes `otherwise`; range-proving types; proven or handled | Proven or handled. The compiler accepts constants, `0 until length(values)` loops and listed guards; elsewhere it asks for `otherwise` | Leaning |
| A loop over values | Add `for value in values`, or keep index loops only | Add it. Most indexing then disappears | Leaning |
| Which guards count as proof | A fixed list in SPEC; flow analysis | A fixed list, written out exactly. Otherwise "proven" becomes a guess | Open |

## Flat code

Flat code is a norm, not a rule. The compilers accept deep code. Examples and tools steer toward flat.

| Decision | Options | Lean | Status |
| --- | --- | --- | --- |
| A style section in SPEC | Write the norms down, or leave them implicit | Write them: return early, move loops into functions, keep handlers short | Leaning |
| One-line "pass it on" | `otherwise fail;` fails with the same failure; keep the three-line form | Add it. The formatter always prints the short form, so there is still one stored form | Leaning |
| A nudge in the IDE | Darker rails past depth 3; a hint; nothing | Darker rails. Deep code looks heavy, with no error | Leaning |
| `otherwise` when a call wraps | Keep `otherwise` on the line of the closing `)`; give it its own line | Keep it with the `)`. Alone, it looks like an afterthought | Leaning |
| Cleanup when leaving | Scope-exit cleanup (like `defer`); keep nested handlers | Open. Only this removes handlers inside handlers, as in `file_size` | Open |

## Numbers, characters and words

| Decision | Options | Lean | Status |
| --- | --- | --- | --- |
| Grouping digits | View-only grouping in the IDE; `_` allowed inside numbers; the stored form always groups | The stored form groups: 3 digits for decimal, 4 for hex and binary. Fallback: view-only | Leaning |
| Byte literals for characters | A literal for one character's byte; keep raw numbers like 48 for `0` | Open. Today parsing digits needs 48 and 57 | Open |
| Words with several meanings | One meaning per word (today); several listed meanings; a glossary may add a meaning | Several listed meanings. A glossary adds, never removes. The promise becomes "every meaning is written down" | Leaning |
| Plurals | List each form (today); allow a plain `-s` plural | Allow `-s` only. Other inflections stay listed | Leaning |
| Screen coordinates | `east`/`north` (today); add `across`/`down`; use `column`/`row` | Add `across`/`down`. On screens, y grows downward | Leaning |
| The word `left` | Keep "first of two operands"; reword | Reword. Operations no longer use `left` as a label | Leaning |

## Raised but not worked through

These came up but have no options yet.

- **Closing-paren stacks aloud.** `not(is_some(value: find(...)))` ends in several `)`. Listeners lose track after two.
- **`to` and `two` aloud.** "Set count to two" is hard to hear. `until` helps only for ranges.
- **Nested conversions.** `convert convert 200 to u8 to i16` is hard to pair up. Grouping parentheses are banned.
- **`until` in slices.** `greeting from word.low until word.high` reads well but is long on a phone.
- **`make` inside arguments.** `step(make point(...))` hides the word mid-line. Highlighting may be enough.
- **The `else`-then-`if` error.** If `else_if` is not adopted, this error needs its own message.

## Glossary

| Term | Meaning |
| --- | --- |
| Handler | The block after a call that runs if the call fails or finds nothing |
| Short-circuit | `and` skips its second argument when the first is false; `or` when it is true |
| LL(1) | The parser decides each step from one token of lookahead. `tools/grammar.py` checks it |
| Stored form | The one way a file is written, printed by `tools/format.py` |
| View | How the IDE shows a file: any indent and width |
| Sibling blocks | Blocks side by side, like two loops one after the other |
| Shadowing | Declaring a name that hides another name still in use |
| Trap | The program stops with a line and column: a bug, not a failure |
| Mode | `inout` (may change the caller's variable) or `sink` (takes it away) |
