# MotL decision log

Each row names a choice, the options, and what was decided. Status moves from Open to Leaning to Decided, or to Dropped. The project is early, so a decision can still be reversed if using it shows it is wrong.

## v0.13: what the compiler in MotL says about MotL

**Decided 15 Dec 2026 by Claude, under Anthony's go** ("go autonomously to 0.13"). An outside review held v0.12's compiler in MotL (54,215 lines, 8 packages) to MotL's own commitments, and found five places where it bends them. Each finding was checked on v0.12 before a row was written: 257 words defined in more than one glossary of one program; 691 of 1,233 functions take `edit check: program.checker`; 126 handlers that are only `return;`, two of which drop C output or handle records; 522 uses of `none_here` (u64's largest value as "nothing"), defined twice; lines of 30,060, 21,070 and 10,360 characters in generated tables; a budget of 64 MiB that the namer's stack still overflows on this Mac (87 MB), while SPEC.md section 4.3 caps nesting at 200 levels. Most of these were forced by a rule of the language, so the language changes first and the compiler in MotL is then rewritten to use it. Each row is built with corpus programs `v13_*`, in the Rust compiler, the interpreter and the compiler in MotL, which must still reach its fixed point.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Silent drops | Keep (today); `expect(condition: false)`; a `trap` built-in; make writes fail | A built-in `trap(reason: "...")` that ends the program as other traps do, with `trap: trap at LOCATION: REASON`, and counts as leaving, as `exit` does. A handler on a `set` whose block is only `return;` is an error (`silent_handler`): a dropped write must say so. The compiler in MotL traps or fails where it dropped | Built (SPEC.md sections 6, 8.3, 8.4 and 10): `trap` takes a string literal only, not a constant, and may be called in a `realtime` function, as other traps may happen there. `silent_handler` covers every handler a `set` has (its index's, a failing call's, an optional's); comments don't count as statements. Handlers on other statements are not checked. In the compiler in MotL, of 125 handlers that were only `return;`, the 64 on a `set` now trap (62) or record the emitter's gap, `room` or `statement` (2). Of the other 61, 57 cut output short if they ran: reads at a place that can't be past the end, and copies into a full buffer. They trap (56) or record `room` (1). Four stay: closing a file that was only read, two that pass on an error already reported, and a folder that can't be listed, which motlc skips too. None traps on any input of the corpus or the fixed point |
| Lists that grow | Guess a size (today: 80 bytes of C a byte of source, in five equal parts); a region's slice that grows; `list of T` | `list of T`, a handle like `table of T`: its own memory, which grows as items are added (like a Python list), released by hand. `list_create`, `list_add` (fails `memory_error`), `list_length`, `list_release`, and a slice of it for reading and setting by index, with the usual proofs. Adding is a visible call, so it is never `realtime`. Nothing may view a list while it is changed: `exclusive_access`, as for any `edit` | Built (SPEC.md section 9.11), not as a handle: a list lives in a region, as a region's slice does, and goes with it. So there is no `list_release`, no handle to close on every path, and lists can be struct fields: a field without `edit` reads its list, an `edit` field lends it to the struct, which can add to it, as a slice field is lent (section 5.4). That was the reason to differ: the compiler in MotL keeps its growing buffers in one struct, the checker, which no handle may be a field of. The built-ins are `list_create(edit memory)`, `list_add` (fails `memory_error.no_room` only when the region can't grow; it doubles, 8 values at first, and copies, and the old piece stays in the region), `list_length` and `list_shorten` (added: cut back as a stack is; past the end is a trap). Reading and setting by index, `FIELD of` and slices work as on an array, and `list_length(items: L)` is a bound of `L` for proofs. Nothing may view a list while it may grow: it is never copied (`slice_position.list_copy`), never set whole (`not_assignable.list`), and never passed `edit` to a thread (`together_call.list`). A named slice of it fixes it, and using it after its region is gone is `handle_used_after_close.list`. Only `list_create` and `list_add` aren't `realtime`. In the compiler in MotL, the C text is five lists in the checker instead of one slice cut five ways by `c_room` (160 bytes for each byte of MotL), and the C is the same, byte for byte. On the way: a mutable list, like a region's slice, needs no other change (`var_never_assigned`), and the job struct of a `together` call now holds a `view` list parameter as a pointer, as the callee takes it. Later fix (v0.13 part 7a found it): a list of a number type got two C structs, one in fields and signatures and one in bodies, and the C didn't compile. Arrays, optionals and slices of a number type had the same fault. Now each C type is named by its plain type, the number types made their bases, in both compilers |
| A field of an element | A whole element read, remade and written back (today); `walk at place.closed` (ambiguous: `place.closed` is an index today); `closed of walk at place` | `FIELD of PLACE`, only where `PLACE` ends in `at INDEX`, to read or `set` one field of an element: `set closed of walk at place to token`. Anywhere else the dot stays the one form. v0.6 left this out for speed; it is back for reading | Built (SPEC.md section 7.3): `of` reads and sets one field of an element, with handlers, proofs and exclusive access as for any index; an `edit` argument may lend one (the callee can change only that field), and a `sink` argument may not. A dot after an index is now `field_of.after_index`, so the old `points at 0 .place` form is gone, and a stored row never breaks at `of`. |
| Lending struct fields separately | Every `edit` field lends its whole root (today); a field lends only itself | Distinct fields of one struct may go to one call, each `edit` or `view`, when no field contains another: `lex(edit tokens: room.tokens, edit work: room.work)`. Settles the open stage 2 row | Built (SPEC.md section 7.2): exclusive access compares places, a root and its steps. Two places overlap when, step by step, each pair is one field's name, or an index or a slice on both sides (never told apart). Only overlapping places clash, in a call and across a `together` block's threads. Section 7.2 says why no two arguments then reach the same memory. Claude's picks: a `make` still lends whole roots (`exclusive_access.holder` stays), and a named slice still fixes its whole root. Neither blocked the uses below. On the way, a hole: an array field passed whole to a slice parameter counted as a copied part, so `f(edit target: pair.left, source: pair.left)` passed, and the C and the interpreter disagreed. An array is now never a copied part. In the compiler in MotL, the loader holds `list` (gone from six functions), `parse_module` takes `edit room` and the module's text (nine parameters to three), and the lexer's `lex_one` and `next_token` take one `lex_room`, whose fields go to the calls below them one by one |
| One meaning across packages | Glossaries checked only against lexicons (today); checked across the packages a program uses; shared words in a lexicon | A word in the glossaries of two packages of one program must have the same meanings in both: otherwise `word_clash` at the later entry. Words a compiler uses go in a new lexicon, `lexicon/compile.txt` (token, node, callee, statement, emit and the rest), which a package lists in `lexicons` | Built (SPEC.md sections 11.1 and 12.3): `word_clash` is checked as each glossary is read, against the glossaries read before it, so it falls at the used package's entry. `lexicon/compile.txt` holds 169 words, each with one meaning; `four` and `ten` joined `core`. Of the 257 words defined in more than one selfhost glossary, three stay there, with one meaning each time: `given`, `stop` and `discard` are said for marks when a program is read aloud, so no lexicon may have them. The selfhost glossaries went from 932 entries to 296. Where a word meant two things it was renamed: `mark` stays the punctuation token, and emit's, names' and types' other marks became `flag`, `reach_now` and `end_now` |
| Synonyms | Allowed (today: `hex` and `hexadecimal` are both "base sixteen"; `begin: start`) | A definition that is one word in reach, or the same text as another word's definition, is `synonym` (glossaries and lexicons alike). Use the word itself | Built (SPEC.md sections 7.5 and 12.3): three keys, `synonym.word`, `synonym.same` (another line of the glossary) and `synonym.lexicon`. Only the plural rule makes an inflection a word, so `checked: tested` is a synonym only where `tested` is listed. An entry for a plural of a listed word (`comments: text after //`, beside `comment`) means what the word means, so it is left out of both checks. `tools/lexicon.py` checks the lexicon files, tested by `tools/test_lexicon.py` |
| Data in source files | Generated `.motl` tables of one long line (today); read at run time; built into the program from a file | `bytes_of(file: "../../lexicon/core.txt")` in a constant: the file's bytes, read when the program is built, as `bytes_of(text: ...)` gives a string's. The file must be printable ASCII and newlines, at most 16 MiB, and in a folder `motl.toml` lists in `data`. A missing or bad file is an error at the call. Nothing is read at run time, so the program is still one file, and its C is the same bytes | Built (SPEC.md section 12.5): `data` is the sixth key of `motl.toml` (after `uses`; both may be left out), with `bad_config` for a folder that is missing, listed twice or a file. Eight keys `data_file.*`, at the path string: `place`, `single`, `bad_path` (`..` parts first, then lowercase names), `not_listed`, `missing`, `too_big`, `not_text` (with the line and column of the first bad byte) and `final_newline`. motlc, the interpreter, WebAssembly (the files sent with the package), the IDE and the compiler in MotL all read them. The compiler in MotL now keeps its tables in 22 data files under each package's `data/`, one entry a line, written by the same tools and checked by `tools/selfhost_data.py` in `make check`; it reads `lexicon/*.txt` itself, so the generated lexicon copy is gone |
| Typed rows from a data file | Later; now | Later: when a second program needs it. The compiler in MotL splits its data files' lines itself | Decided: nothing added. One small reader, `selfhost/helpers/src/words.motl`, splits every list and data file of the compiler in MotL: words end at a space or a newline, and a `key: value` line is found by its key |
| Recursion limits | Each cycle picks its own (today: 101 to 10,000); one limit from SPEC.md section 4.3 | A cycle over the tree's nesting takes its limit from the 200 levels of section 4.3 and its calls a level, through one named constant. Other cycles say what bounds them | Built (SPEC.md sections 4.3 and 8.8; v0.13 part 7d), with what the language has: `recurses` names a constant of its module, and a constant's value is a literal. So each module of the compiler in MotL has a constant for each number of calls a level its cycles take, that number times 201: the 200 levels of front's `reader.most_level`, and one more. A comment over it names the cycles, the calls a level, and `reader.most_level`. The 36 cycles of `selfhost/namer` use 10 limits: 201 to 1,608 in steps of 201, and two that don't follow the nesting. `c_types.type_depth` (16) counts the types a definition waits on, which `define_all` keeps in its own list, and `package.package_depth` (3,003) allows a chain of 1,000 packages, each using the next. An instrumented build measured each cycle's deepest call on the corpus and on programs nested 199 and 200 levels deep. One limit was too small: the name checks of a value take five calls a level, not four, on a name they don't know, so `motlnames` trapped `depth` where `motlc` reports `unknown_name` (`corpus/fail/v13_nesting_unknown_index`). Six smaller cycles had borrowed a bigger cycle's limit and now have their own |
| Loose stack budgets | A budget only has to cover the need (today); a budget near the need | `make check` fails when a package of `selfhost` or a target's solution has a budget more than four times its need. Not a language rule: the need depends on the C compiler | Built (v0.13 part 7c). `tools/stack_budgets.py`, in `make check`, builds each package of `selfhost` as the driver does, a program or a library's tests, and fails a budget more than four times the need with `stack_budget.loose` (MESSAGES.md section 8). `targets/check.py` fails a solution the same way, after its other checks. The solutions live outside the repo, so their budgets were fixed there. The driver now gives the need of every build it makes. Budgets stay powers of two. After views went by pointer, `selfhost/namer` needs 10.6 MB and its budget went from 48 MiB to 16 MiB; the libraries, whose tests need 17,888 bytes, from 256 KiB to 64 KiB; `fmt` and `tree` (2.3 MB) keep 4 MiB. Of the seven solutions, five went from 256 KiB to 64 KiB (needs of 28 to 34 KB), `song` from 2 MiB to 1 MiB (319 KB) and `engine` keeps 2 MiB (755 KB). The http_server tutorial and the IDE's new packages now start at 64 KiB. A budget of 64 KiB or less is never loose, so a learner whose solution needs little stack keeps the tutorial's budget |
| The checker that holds everything | One struct, `edit check`, in 691 functions (today); parts by job | Parts by job, made possible by the rows above: the tree (read only, `view`), the names, the types, the proofs, the handle walk, the C output. A function takes the parts it uses, so a call says what it may change | Built (v0.13 part 7b). The checker is eight holders, made once in `checking.check_modules`: `source_part` (the tree, read only but for the module being checked), `name_part`, `type_part`, `proof_part`, `walk_part` (the handle walk), `graph_part` (the call graph), `output_part` (the C output) and `error_part`. 1,172 functions took `edit check`. Now 908 take no part but the source, 453 one more, 236 two, 201 three and 107 four or more. 99 take the source to change it, and only to move the module being checked. A `view` of a holder was a copy in C, so the compiler in MotL ran 48% more instructions on itself, and `selfhost/namer` needed a stack budget of 48 MiB, up from 32. Part 7c passes it by pointer (the row "Views by pointer") |
| Views by pointer | A `view` is a copy in C (today: the compiler in MotL passes its 168-byte `source_part` by copy on almost every call); a pointer to `const` for structs above a size; a pointer to `const` for every struct, array, optional and choice with data | Decided by Claude under Anthony's go (v0.13 part 7c): a `view` parameter whose type is a struct, an array, an optional or a choice with data is a pointer to `const` in C. Scalars, choices without data and handles stay values; slices stay their pointer and length; lists were pointers already. One rule by type, not by size: a size limit would make both compilers work out C's layout, and the measurements below show no cost for small values. The meaning stays a value: nothing changes the place while the call runs, so the callee sees what a copy would hold | Built (SPEC.md sections 7.2 and 14.2). Exclusive access already keeps every other argument that may change the place away from it, in a call and across a `together` block. Two places may still change, and the C copies them into a temporary and points at that: a copied part beside `edit` or `sink` of its root, and a path whose root is a `mutable` or an `edit` parameter when a later argument makes a call. A value that isn't a path, such as a call's result, a `make` or a variant, goes in a temporary so it has an address. A job struct of `together` holds the pointer. The interpreter needed no change. Pinned by `v13_view_copied_part`, `v13_view_values`, `v13_view_together` (where a pointer to the variable would show the other thread's change) and the fail programs `v13_view_array_part` and `v13_view_together_whole`. The compiler in MotL compiling itself: 289.9G instructions to 200.3G, 10.4 s to 6.3 s, a static stack need of 40.6 MB to 10.6 MB, the same RSS (121 MB), and 6,221,367 bytes of C to 6,254,386. Two hidden solutions run as before: render 2.48G instructions to 2.47G, effects 3.53G to 3.53G |
| "Nothing" as a number | `none_here`, u64's largest value (today); `optional` | `optional` where a value may be missing, and choices where a number names a kind (`queue_kind = 7`). Records kept as numbers with a stride (`entry_size = 4`) become lists of structs | Built (SPEC.md section 8.3; v0.13 parts 7a, 7b and 7d). Every record kept with a stride in the compiler in MotL is a list of a struct on the checker: handles, region roots, proofs, kept proofs, local types, the call graph, the C types and their work list, the live flags, the call arguments, the jobs of a `together`. Kinds kept as numbers are choices (`handle_kind`, `root_kind`, `kept_kind`, `key_kind`, `item_use`). Part 7b made the lookups return `optional`: `own_item`, `item_named`, `use_named`, `local_type` and the rest that meant "not found". Part 7d removed `none_here`: 122 lines used it, now none. The numbers kept in records and parameters became `optional`: the type expected (`expected` and the hint in `types.values`), the type kept for a node (`node_types`, `noted`), the type of an operand (none for a temporary of C alone), the item of a type entry (none for a built-in type), the error key (none before an error), the fails and failure types of a unit and a handler, and the choice a call fails with. What a call calls is a choice, `calls.call_target`: a function item or a built-in with its entry and form. `link_at` and `local_at` are gone: their callers read `names.links` and `names.locals` by an index proven by a loop, or trap. Where a type is asked its form and none is expected, `store.or_unknown` gives unknown, the type nothing is known of. Other markers of "nothing" stay, each with its own name and meaning: `nodes.no_node`, `nodes.no_token`, `words.missing` |

The rows read as code, at 40 columns:

```motl
// A dropped write says so.
set check.walk at place to value
  otherwise
 trap(reason: "the walk is full");
end otherwise

// A list that grows.
mutable out: list of u8 =
  list_create() otherwise fail;
list_add(edit out, value: byte)
  otherwise fail;

// One field of an element.
set closed of walk at place to token;
let shut: optional token_id =
  closed of walk at place;

// Fields lent one by one.
lexer.lex(edit tokens: room.tokens,
  edit work: room.work);

// Data from a file, when built.
public constant messages: array of u8 =
  bytes_of(file: "data/messages.txt");
```

## v0.11: stage 2's walls

**Decided 10 Dec 2026 by Anthony.** Stage 2 reads well: the reading gate passed. He decided the six rows of "Stage 2 friction" below; each is built in v0.11, with corpus programs `v11_*`, and used in `selfhost`.

| Friction | Decided | Status |
| --- | --- | --- |
| Region memory in a struct | A slice from `region_take` may go in a struct when the struct is made where the slice is visible, so in the block that took the memory or one inside it: it can't outlive the region. A struct can never outlive what was passed into it by `view` or `edit` | Built (SPEC.md sections 5.4, 9.6 and 11.3): `slice_position.region_holder` is gone. The handle walk keeps such a struct with its regions, as it keeps a named slice, so using it after the region is released is `handle_used_after_close.holder`. It found a hole on the way: a call that takes a region's slice and the region by `sink`, in either order, let the callee release the region and then use the slice; it is now `handle_used_after_close.slice` (`.holder` for a struct). In selfhost, the package loader holds `text` and `paths`, and the checker and `program.loaded` are made right after their takes: `start_checks` (12 parameters) and `check_parsed` (10) are gone |
| A function that names a string | `returns slice of u8` when every `return` is a string literal or a constant's string | Built (SPEC.md section 8.1): a string, a constant of type `array N of u8` or a field of one, or a call to another such function. Anything else, or a `return` with a handler, is `slice_position.result`; another slice type as a result stays `slice_position.type`. In selfhost/names, `program.kind_word`, `local_word` and `type_word` replace a `match` at each place that adds or prints the word |
| A slice of a field beside `edit` | A slice of a holder's `view` field may go beside `edit` of the holder in the same call. `edit` fields still clash | Built (SPEC.md sections 5.4 and 7.2). The interpreter reads every slice argument before it takes the `edit` places. selfhost/names' errors pass `check.text` and `check.paths` whole, and copy with `copy_bytes` |
| Keywords that read as names | Keep the keywords (decided in v0.9) | Decided |
| Reading a whole file | A shared library written in MotL, not a built-in | Built: `selfhost/helpers`, a library package with one module, `files`: `read_all` (fails with `file_error`) and `close_read`. fmt, tree and namer use it; the four copies are gone. Claude's pick of name: `kit` is not a word in the lexicon, and in a music project a kit is drums. `helpers` is: functions that do part of another's work. The lexicon gained `files` |
| Is this path a folder? | A built-in `path_kind_of(path)` returning a built-in choice `path_kind`: `file`, `folder`, `missing` | Built (SPEC.md section 9.2), in the runtime, the interpreter and the kernel tests. Claude's picks: the name keeps `path_kind` for the choice, as `bytes_of` keeps `bytes` for the slice. Links are followed. `file` is anything there that isn't a folder, a FIFO or device included. `missing` is ENOENT or ENOTDIR. A path that can't be looked at fails with `file_error` (`permission_denied`, `unexpected` for a link loop, `bad_path`) and never answers `missing`. The IDE checks it as any built-in; like `folder_list`, it runs only in programs built here. motlnames tells a folder by it, not by `folder_list` into one byte |

### Stage 2, still open

What v0.11 left, met while using it.

| Friction | Today | Proposed | Status |
| --- | --- | --- | --- |
| Two `edit` fields of one struct in one call | `folder_list(path: now.paths from first until last, edit buffer: now.list)` and `lexer.lex(edit tokens: room.tokens, edit work: room.work, ...)` are `exclusive_access`: two fields of one root, one of them `edit`. So the loader's `list` stays a parameter of five functions, and `parse_module` keeps its nine parameters (seven `edit`) | The v0.9 row "An edit field from a part": a field lends only itself, so distinct fields of a struct may go to one call. What was passed into a struct's `edit` field is in no other field (`exclusive_access.holder`), so its fields never overlap | Built in v0.13 ("Lending struct fields separately") |

## Parameter modes: view, edit, sink

**Decided 9 Dec 2026 by Anthony.** Built as v0.10 (9 Dec), in SPEC.md sections 4, 5.4 and 7.2, with corpus programs `v10_*`.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| The word for a parameter the function may change | `inout` (today); `edit`; `by_reference`; `changeable`; `mutable`; `borrows`; twenty more (change, update, modify, alter, amend, lend, writable, mutating, reference and others) | `edit`. Short, and reads the same in a call and a header: `advance(edit now)`, `takes edit now: reader`. `borrows` was out: in Rust a borrow may also only read. `mutable` was out: a mutable local doesn't send changes back | Built: `inout` is gone everywhere, `edit` in its place: parameters, calls, fields and `make`s, `mode_mismatch.field_edit`, `not_a_place.edit` |
| A word for a parameter the function only looks at | None: a parameter with no word (today); `view`; `look`; `keep`; `see`. `read` and `copy` already have meanings in the lexicon | `view` | Built: `view` and `edit` are keywords, so neither names anything (`v10_view_as_name`, `v10_edit_as_name`) |
| Where the words are written | Headers only; headers and every call | Every parameter in a header says `view`, `edit` or `sink`. A call marks only `edit` and `sink`, the two that can affect the caller's variable | Built: a parameter with none is `mode_missing` at its name; `view` in a call, after a label or in a `make` is `view_outside_header`. Signatures in messages and hovers say every mode |
| A field of a struct that holds a slice | `inout` on a slice field (v0.9); `edit` on it, nothing on the rest; `view` on read-only slice fields too | `edit` on a slice field its struct may change, nothing on any other field. Fields aren't parameters: a bare field reads, as a bare argument does, and the `make` gives each field as a call gives an argument. `view` on a field is `view_outside_header.field` (Claude's pick) | Built |
| v0.9's "view", now that `view` is a keyword | Keep it; "a struct that holds a slice"; a word of its own | "A struct that holds a slice" in prose, described by the mode words: a struct can never outlive what was passed into it by `view` or `edit` (Anthony's wording, 9 Dec). The error keys say `holder`, the core lexicon's word for a struct that holds another value: `slice_position.holder`, `slice_position.holder_copy`, `slice_position.region_holder`, `not_assignable.holder_root`, `not_assignable.holder_field`, `exclusive_access.holder` | Built |

```motl
function while_head
  takes edit now: reader,
  view statement: node_id
  fails parse_error

while_head(edit now, statement);
```

## v0.8: epoch 2, the compiler in MotL

**Raised 9 Dec 2026.** Epoch 2 writes the MotL compiler in MotL (ROADMAP.md). Agents write it, Anthony reads it. Each row is shown as code to read in [docs/epoch-2/stage-0.md](docs/epoch-2/stage-0.md). Anthony decided every row on 9 Dec. For recursion he asked for a shorter limit than `at most N deep`; he chose `recurses N` from the alternatives below.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Recursion | Steps kept by hand (today); `recursive` and `at most N deep`; `recursive N function`; `maximum_recursion_depth N`; `depth N`; a limit in `motl.toml`; no limit | A header clause, `recurses 200`, beside `takes`, `returns` and `fails`. Deeper is a trap. Every function in a cycle of calls says it | Built (part 2): the limit is per cycle, counted from the first call into it, 1 to 10000. A function in no cycle may not say it, nor may a realtime function. The C passes the depth as a last parameter and traps `depth`; the driver bounds the stack as the limit times the cycle's largest frame |
| Text | Quoted strings only in `print` and `bytes_of` (today); quoted strings as bytes anywhere; a `text` type | Quoted strings as bytes | Built (part 1): as a `slice of u8` argument or `let` |
| Lookup tables | Written in MotL per value type; a built-in table in a region | The built-in table; a missing key must be handled | Built (part 2): `table of T`, a handle like a queue, with byte keys. `table_create`, `table_put`, `table_find` and `table_release` (SPEC.md section 9.10). `table_find` gives `optional T`, so a missing key is handled where it is found. The table keeps its own memory, not a region's, so it can't outlive what holds it, and its capacity is fixed when it is made. It has no order and nothing lists its keys, so output never depends on the hash. Not real-time. `table` is now a keyword, so `file_table`'s label `table` became `files`. Keys that are numbers (`table from K to T`) are left for later |
| Tree numbers | Plain `u64` (today); number types of their own | `number node_id is u32`, which mixes with nothing | Built (part 2): an item, `public` like a struct. Literals take it; every operation of its base takes it when all arguments are that type; `convert`, `truncate` and `bitcast` treat it as an integer; an unsigned base indexes. In C it is its base |
| Packages that use packages | None (today); folders on this disk; versions and downloads | Folders only | Built (part 2): `uses = ["../front"]`, last in `motl.toml`. Used packages must be libraries. Their modules are named after them (`use front.parser;`), each package's names use its own lexicons and glossary, and only the first package's tests run. Cycles, a program, a missing folder, two packages of one name, and a module named like a used package are `bad_config` |
| Standard error | None (today); `print_error` | `print_error` | Built (part 1) |
| Listing a folder | None (today); `folder_list`, sorted | `folder_list`, sorted | Built (part 1): names in byte order, each ended by a zero byte |
| Naming a slice | Not in a `let` (today); allowed | Allowed | Built (part 1): what it views is fixed while it is visible |
| A safety check in a `let` | Inside the `if` only (today); a `let` proves it while nothing changes | Allowed | Built (part 1) |
| Leaving out a label | Same name only (today); more | Keep today's rule | Decided |
| Slices inside structs | No (today); yes, with lifetime rules | Later | Decided |

### Stage 1 friction, decided as v0.9

Stage 1 wrote the lexer and a recursive-descent parser in MotL (`selfhost/front`, 9 Dec). Anthony read it on 9 Dec: it reads fine, and he wants structured inputs. He decided each wall on 9 Dec (the answer sheet of that day).

| Friction | Today | Decided | Status |
| --- | --- | --- | --- |
| Parser state in four parameters | `reader` can't hold the tokens or the tree, since a struct holds no slice, so most of the parser's 107 functions take `text, edit tokens, edit tree, edit now` | A struct may hold a slice, so `takes edit now: reader` carries them. A struct holding a slice can't outlive what it views. This replaces the v0.8 row "Slices inside structs: later" | Built |
| `else` in a match on a choice | `match shown.kind` names all 54 node kinds | `else` after the variants a match cares about. An `else` that catches no variant is an error | Built (Claude's pick; Anthony left it open) |
| `recurses` on every function of a cycle | 20 functions each say `recurses 1_601` | `recurses` takes a named constant too: `recurses statement_depth`. Each function still says it | Built |
| A name that is a module | The parameter `tree` hid the module `tree` | Keep refusing. One name, one meaning | Decided |
| Keywords as names | `end`, `then`, `number` and the rest can't name a local | Keep as is | Decided |
| A `let` of `minimum` as a bound | `let size: u64 = minimum(...)` proves nothing as a loop bound | A `let` whose value is a bound is a bound | Built (Claude's pick; Anthony left it open) |
| A field of an `edit` argument | `refuse_at(tokens, edit now, place: now.next)` is `exclusive_access` | Allowed: a plain field is copied before the call starts | Built |
| Stack budget of deep cycles | `recurses N` times the largest frame; motlfmt asks for 16 MiB | Keep the simple bound for now. A bound near the physical limit is a future project | Decided |
| The main thread's stack | `main` runs on the system's main thread, 8 MiB on macOS, while a budget may be up to 64 MiB, so a budget over 8 MiB isn't backed | `main` runs on a thread whose stack is the budget plus the reserve, like a `together` call's | Built |
| A table's memory | Its own memory, a fixed capacity, released by hand (built in v0.8 part 2); a region's | Keep it as built: like a file or a queue, and the compiler refuses a table never released | Decided |

Built in the v0.9 branch (9 Dec), with SPEC rules and corpus tests. A struct that holds a slice (SPEC section 5.4; v0.9 called it a view) starts narrow. What it leaves out is Open:

| Structs that hold slices: left out | Today | Options | Status |
| --- | --- | --- | --- |
| Returning one | It is made in the function that names what is passed into it, so `parse` returns a plain `reader.outcome` | One returned from a function that takes what is passed into it `edit`, tied to that in the caller | Open |
| One inside a struct, array or choice | `slice_position.holder` | Allow when the outer value itself holds a slice | Open |
| Copying one | `slice_position.holder_copy`: only a `make` names one | A `let` copy that holds the same slices, with nothing passed into it by `edit` | Open |
| A region's slice in one | `slice_position.region_holder` | Track the struct in the handle walk, as named slices are | Built in v0.11 |
| An `edit` field from a part | An `edit` field lends its whole root, `edit grid.row` included | Lend only the part, as `exclusive_access` would allow | Built in v0.13 ("Lending struct fields separately") |

### Stage 2 friction

Stage 2 began the name checks in MotL (`selfhost/names`, 9 Dec): steps 3 to 5 of SPEC.md section 11.1, for a single file. Part 2 (9 Dec) finished steps 1 to 8 and package loading (`selfhost/namer`). Anthony decided every row on 10 Dec; v0.11 built them (above).

| Friction | Today | Proposed | Status |
| --- | --- | --- | --- |
| Region memory in a struct | `make program.checker(edit items, ...)` with `items` from `region_take` is `slice_position`: the checker is made in `start_checks`, a function that takes the six slices as parameters only to pass them on. Part 2: nine slices now, and the package loader threads `edit text, edit paths, edit list, edit now` through twenty functions (`selfhost/namer/src/package.motl`) because the byte buffers can't sit in `loader` | The row "A region's slice in one" above, met again: a struct made in the function that took the slice, `make program.checker(edit items)` right after the take | Built in v0.11 |
| A function that names a string | No function returns `slice of u8`, so "the word for this item's kind" is a `match` at each place that prints it: `put_kind` adds it to an error's values, `print_kind` prints it | A function may return a string literal, or a slice of a constant: `returns slice of u8` when every `return` is one | Built in v0.11 |
| A slice of a field beside `edit` | `put_bytes(edit check, bytes: check.text from first until last)` is `exclusive_access`, so text is copied a byte at a time through `put_byte` | A slice of a holder's `view` field may go beside `edit` of the holder: the call can't change what the field views | Built in v0.11 |
| Keywords that read as names | `number`, `mark`, `field`, `public`, `file` (a type), `negate` (a built-in) are refused as locals, so a line's count, a path divider and an item's openness get second-choice names: `count`, `divider`, `open_to_all` | Keep the keywords; the help for `reserved_name` and `syntax_error` already says why. A list of keywords that most often trip a name, in the lexicon guide | Decided |
| Reading a whole file | `file_read` may return fewer bytes than asked, so each program writes `read_all` (a loop to the end) and `close_file` (a `file_close` whose failure is dropped): four copies now, in fmt, tree and twice in namer (`main.motl`, `package.motl`). Before: one call. After: 30 lines a copy | A library package in selfhost that the programs `use`, or `file_read_all` beside `file_read` | Built in v0.11 |
| Is this path a folder? | `motlnames` takes a file or a folder. Its test is `folder_list` into a one-byte buffer: `no_room` means a folder with names in it, success an empty folder, anything else a file (`folder.is_folder`, `package.is_folder`) | `path_kind` returning `file`, `folder` or `missing`, or a `not_directory` read made plain in SPEC's `folder_list` row | Built in v0.11 |

### Stage 3 friction

Stage 3 began the type checks in MotL (`selfhost/types`, 10 Dec): part 1, the types written (where each type may be written, array lengths, `edit` marks, number bases, headers, `recurses`, `main`), checked with the names in motlc's order. Open: none decided yet.

| Friction | Today | Proposed | Status |
| --- | --- | --- | --- |
| Running one of several checks | No function values, so "run the type checks of this step, then the name checks" is a `step_kind` choice and two `match`es that call the right function (`order.run_types`, `order.run_names`). Before: pass the check. After: a choice, two functions of three arms each | Keep: the `match` says every step in one place; revisit if a third checker joins | Open |
| Trying a call and going on | A handler must leave, so "did the names pass?" is a function of its own, `names_pass`, that turns `otherwise` into `return false`. Before: `let clean: bool = run_names(...) succeeded`. After: six lines | A way to ask whether a call failed without handling it, like `let ok: bool = succeeded run_names(...)` | Open |
| A keyword in a module name | `table` is a keyword, so the module that prints the table of types is `shown_types`; `listing` was taken by names, and two `use` lines can't end in one name | Keep; the help for `bad_module_name` names the keyword | Open |
| A label for a node named otherwise | `is_type(here)` is `wrong_label` because the parameter is `found`: loops name the node `here`, so every such call writes `found: here` | Keep: the label says which node it is | Open |

### Stage 3 defaults

**Taken 13 Dec 2026.** Anthony asked Claude to finish self-hosting (ROADMAP epoch 2) on its own defaults, recorded here. Each stage lands as its own branch and pull request, stacked on the one before; Anthony merges.

| Decision | Options | Default | Status |
| --- | --- | --- | --- |
| Where selfhost/types learns each built-in's labels and signature | Copy them into MotL by hand; generate them from motlc | Generate. A hidden `motlc built-ins` prints `NAME\|KIND\|LABELS\|SIGNATURE` a line, from `rust/src/builtins.rs`; `tools/selfhost_types.py --built-ins` writes it into `built_ins.built_in_calls`. One source, so the two can't drift | Built |
| How a constant's value is checked | When the table is printed; in step 6 | In step 6, then stop at its first error, as `rust/src/body.rs` `constants_in` does. Before, an error in a constant's value was printed after the table | Built |
| A queue or table of a type not known | Report `handle_in_value` too; only the unknown type | Only the unknown type, as `rust/src/check.rs` `resolve` does. This was a difference left from part 2, found by `--seed 3` | Built |
| A type in a signature that didn't resolve | Show `unknown`; show it as written | As written, as `func_signature` does. `shown.put_token_text` adds the tokens to a value begun | Built |
| What kind of local an argument's root is | Keep each local's kind beside its type; read it from the token before the local's name | Read it: the token before a name is `let`, `mutable`, `for` or a parameter's mode, so `local_types` stays a list of pairs. Used for `not_a_place.edit` and `.sink` | Built |
| `exclusive_access` | Check it with the argument checks in stage 3; with the proofs in stage 4 | Stage 4. `rust/src/typed.rs` counts it with the proofs, so `motlc types` doesn't print it. The MotL for it is written and waits for stage 4 | Decided |
| How a float literal too big for its type is found | Parse it as a float; compare its digits | Compare digits: the whole part against the halfway point from the type's largest value to the next power of two, where rounding goes to infinity. Literals have no exponent, so this is exact and needs no float parsing | Built |
| Where Rust's `Want` lives | Pass the message's values down; a `wants.want` naming the kind and its tokens | A `wants.want`: a choice of kind and the tokens a message names, so one `wants.mismatch` writes every `type_mismatch` of a value, as `mismatch` does in Rust | Built |
| Where a call learns if it stands alone, after `_ =`, at the top of a statement or nested | Pass Rust's `Ex` flags down through every value; walk each statement's value after it is typed | Walk it: `results.check_results` takes the statement's value and its role, and every call inside is nested, as every argument and part in Rust gets `Ex::default()`. The value checks stay as they were | Built |
| A `set` whose handler belongs to the target's index | Decide it in stage 3; with the index proofs | With the proofs, in stage 4: only a proof says whose handler it is, so `unhandled_error.set_index` waits | Decided |
| Whose handler it is when a value ends in an index | Wait for the proofs; take the index's until a proof says it is in range | The index's, for now: with no proofs yet, an index is never proven, so a handler after `values at index` handles the index. `bad_else.not_fallible` for a proven index waits for stage 4 | Built |
| Where the special built-ins check their arguments | One function each, as now; one table-driven check | One function each, as `rust/src/body.rs` `special` and `queue_call` have them, so a difference points at one place. `region_take` and the queue and table calls go through `argument_checked`, as Rust's go through `fixed_args` | Built |

### Stage 4 defaults

**Taken 14 Dec 2026.** These continue the stage 3 defaults: Claude's own choices, recorded so Anthony can read and overturn them.

| Decision | Options | Default | Status |
| --- | --- | --- | --- |
| What stage 4's gate compares against | The `.err` files alone; motlc too | Both. A hidden `motlc check INPUT` prints a build's first error, or nothing. `motlnames --check` does the same in MotL. `tools/selfhost_proofs.py` compares the two on every program, package and mutated copy, and counts the `.err` files as the gate | Built |
| Whether a single file needs `main` | Only for a build; for every check | Only for a build, as `motlc check` does. `motlc types` and `motlnames --types` still take a file without `main`. A package needs `main` when its `motl.toml` says `kind = "program"`. With no main module, the error is at `motl.toml:1:1`, as in Rust | Built |
| Where the index proofs live | In the checker, as Rust keeps them; rebuilt from the tree for each index | In the checker: a stack of proofs in `check.proofs`, and what each `let` keeps in `check.kept`. A block marks the stack and restores it at its end | Built |
| How the handle walk keeps its state | A tree of states; one list, copied for each branch | One list in `check.walk`, four numbers a handle. A branch walks a copy at the end of the list, and the branch that wins is copied back. This is how `rust/src/handles.rs` clones its `Vec`, so the two walk in the same order | Built |
| Where the walk runs | Inside the statement checks; after them | After them, as in Rust: the walk runs once a body's statements pass. So a walk error loses to any name error in the same function, except an unused local, which comes later | Built |
| Lends to a struct that holds slices | Their own list; a flag on the views list | A `lent` flag on `program.slice_holder`. `exclusive_access.lent` and `.holder` come from the names pass, as `not_assignable.named_slice` does | Built |
| A parse or package error under `--check` | Print it in full; hand it back as `not a name error: CODE` | Hand it back, as `--types` does. The front packages' own harnesses check those errors in full, so `selfhost_proofs.py` compares only the code | Built |

### Stage 5 defaults

**Taken 14 Dec 2026.** Claude's choices for the C emitter written in MotL, recorded so Anthony can read and overturn them.

| Decision | Options | Default | Status |
| --- | --- | --- | --- |
| Where the emitter lives | In selfhost/types; a package of its own | A package of its own, `selfhost/emit`, used by `motlnames`. `motlnames --c INPUT` writes a program's C and `--c-test INPUT` its tests' C, to standard output | Built |
| The header comment | Say the C comes from MotL; keep Rust's | Keep `/* Generated by motlc (Rust). */`, so the two compilers' C is the same, byte for byte. It changes when the MotL compiler replaces the Rust one | Built |
| How a value is passed between the parts that write it | Strings, as Rust does; operands | Operands: a temporary's number, a local, a literal, a count, or a run of text in a scratch part. The lines a value needs are written first, then the line that uses it writes the operand | Built |
| Where the C is held | One buffer; parts | Five parts of one buffer in the checker, `check.c_out`: the types, the prototypes, the functions, scratch text (operands and constants), and `together`'s task functions. They get 80 bytes for each byte of MotL source | Built |
| Value types | Type each value again as it is written; read what the type checks kept | Read what they kept: after the checks, the types run once more (`body_types.type_all`) and `values.noted` gives each value's type | Built |
| C type names | Copy Rust's numbering rules; name types another way | Copy them exactly: each array, optional, slice, struct and choice is defined innermost first and counted as Rust's `type_names` counts, so `struct t_0a3` is the same type in both | Built |
| The runtime's names for built-ins | Copy them by hand; generate them | Generate them: `tools/selfhost_c.py --runtime-names` writes `selfhost/emit/src/runtime.motl` from `C_NAMES` in `rust/src/builtins_data.rs` | Built |
| Two functions in one cycle | Keep the cycles step 10 finds; search the call graph | Search the call graph when a call needs it: two functions share a cycle when each reaches the other (`naming.reaches`) | Built |
| Who owns a `set`'s handler | Keep the proofs of stage 4; decide from the statement | Decide from the statement: the target's, when the target ends in an index and the value can't fail and isn't optional; else the value's. Every corpus program agrees with Rust | Built |
| The gate | Programs; programs, tests and packages | All of them: every program of corpus/run and corpus/trap and every program package, built as a program, and every test file and package, built as tests. That is 212 inputs, all the same byte for byte. The 64 motlc refuses are the corpus's error packages | Built |

### Stage 6 defaults

| Decision | Options | Default | Status |
| --- | --- | --- | --- |
| What compiles itself | A new compiler binary; `motlnames` | `motlnames`, which checks a program as motlc does (stages 2 to 4) and writes its C (stage 5). It is the MotL compiler | Built |
| How a generation is built | A script of its own; tools/motl.py | tools/motl.py, with the previous generation as the compiler through a small wrapper. The C passes the same emitted-C checks, clang flags and stack checks as any program | Built |
| The gate | C1 is C2; and generation 1 behaves as generation 0 | Both. `make selfhost-fixed-point` builds generation 1 from generation 0's C, checks that its C for itself is generation 0's (and Rust's), and that both generations write the same C for every program of corpus/run | Built |

## v0.7: phase 6, retiring Live

**Taken 9 Dec 2026.** Anthony asked Claude to go on through the plan on its own defaults (ROADMAP.md). Every v0.7 row below is Claude's default. Phase 6 asks for one zpkt track made end to end without Live. A survey of zpkt (9 Dec) ranked what its seven steps still need from Live: audio clips (step I, collage, and step III, arrange), insert effects with groups, buses and sidechain (steps IV and V), warping, a chain on the main (step VI), real instruments, each pad's own processing, more automation targets, larger limits, and resampling.

### What the engine takes on

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| A new target or a bigger engine | Grow `engine`; a new target | A new target, `song`, whose project lines are a superset of `engine`'s: every `engine` project renders to the same bytes under `song`. `engine` stays a finished step of the tutorial | Decided |
| Audio clips | Whole files; files with in and out points, fades and gain; warped clips | `track NAME audio` and `clip TRACK BEAT FILE GAIN`: a 48 kHz WAV played whole from beat `BEAT`, at `GAIN` dB. Clips on one track may overlap, and sum. zpkt already cuts, fades and reverses its collage material offline (`collage.prepare`, `lane.plan`), so the engine only plays files | Decided |
| Warping | Stretch in the engine; play files as they are | Not in phase 6. Files play at 48 kHz as they are. The adapter refuses a clip that Live would stretch to another tempo, as `lane.put` already refuses regions at two tempos. Time-stretching is a later target of its own | Decided |
| Groups and buses | None; groups of tracks; any routing | `track NAME group` and `route TRACK GROUP`. A group sums its tracks after their faders and pans, then runs its own effects, fader, pan and sends. Groups may hold groups, without cycles. Any track, group or return can be a stem | Decided |
| Sidechain | None; a key on `compress` | `key SOURCE` at the end of a `compress` effect: its detector hears `SOURCE` after `SOURCE`'s own chain and fader, in place of its own input. `SOURCE` must not depend on the keyed track. zpkt's rumble ducks under the kick this way | Decided |
| The main's chain | None; effects on the main; a fixed mastering chain | Effects on `main` as on any track, up to 8, plus one new effect, `limit CEILING RELEASE`: a lookahead peak limiter (48 frames, instant attack). The main has no fader, pan or sends. Its limiters are made up for, as Live makes up for delay: `MIX` is read 48 frames later for each one, so a limited mix lines up with its stems. A limiter on a track or group delays it, uncompensated. `ears` measures the true peak, as it does for a Live bounce, and the adapter lowers the ceiling and renders again if a render is over | Decided |
| Instruments | Host plug-ins; more synth parameters; one synth | One synth still (v0.6). Kits gain each pad's `tune`, `volume` and `pan`, since step IV picks a kick by its sound | Decided |
| Automation targets | The five of v0.6; any effect parameter | Also any effect's numeric parameter, by the effect's place in its track's chain and the parameter's place in the effect, read every 128 frames as the cutoff is. It covers the kick's scooping EQ | Decided |
| Limits | Those of v0.6; larger | 64 tracks, groups included; 512 bars; any number of stems. Still 4/4 and one tempo | Decided |
| Output | 32-bit float; 24-bit | 32-bit float still. zpkt's export makes the 24-bit master from it, as it does from a Live bounce | Decided |

### From the song's friction log

The MotL solution of `song` (4,201 lines, 9 Dec) passes the checker 106 of 106 and matches the reference on 1,260 random projects; release, debug and the interpreter agree on every command. Its author logged 14 compile errors before the first build. These rows take the ones that cost something. The rest stay as they are: `from`, `at` and `ceiling` stay reserved, and a function still can't return a slice (slices are views made for one call).

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Several open files | Handles in arrays and structs; one render pass per file; one handle that owns several files | One handle that owns several files: it is created with a capacity, opens files into numbered places, writes to a place by its number, and closes every file it holds when it is given up (`sink`). Each handle stays in one variable, so the rule that every handle is closed exactly once is still checked where it is written. Both `engine` and `song` hit this: `song` renders once per output, 9.1 s against 5.4 s for the mix alone. Built 9 Dec in phase-6-friction (SPEC.md section 9.2) as `file_table`: `file_table_create(capacity)` (1 to 65536, failing with `memory_error`, as other handles that take memory do), `file_table_create_file` and `file_table_open_read`, which open into the next place and return its number, `file_table_write` and `file_table_read` by place, and `file_table_close`. The row's numbered places are given out in order, not chosen, so a place is either a file or past the end: a full table is `too_many_open`, and a place past the end traps `bounds`, as an index does, with no third state for an empty place | Decided |
| Sizing regions | `size_of` a type; regions that grow; guess | Regions grow: a take that doesn't fit gets another block from the system, at least as big as the region's first block and big enough for the take, and `region_release` frees every block. `region_create`'s bytes are the first block's size. `memory_error.no_room` then means the system refused. The fuzz found a bug that was exactly a wrong guess (the outputs' paths left out of the room), and a choice's C form holds every variant, so a guess can't be checked by reading the source. Built 9 Dec in phase-6-friction (SPEC.md section 9.6): the rest of a block a take didn't fit in is never used, and nothing taken moves; a take of no bytes always succeeds; and a region still holds at most 1 TiB in all, counting every block, so `no_room` past that comes at the same take in C and in the interpreter. Two corpus programs showed a full region's `no_room`: `v4_regions`' million `f64`s now fit, and `v4_region_room` now shows the takes that grow; `run/v7_region_grow` shows `no_room` one byte past 1 TiB | Decided |
| Guards on constants | Only variables; constants too | A constant is a value that can't change, so a guard proves it as it proves a `let`. The `[unproven_index]` help already suggested that guard. Built 9 Dec in phase-6-friction (SPEC.md section 7.3), for a constant of this module or of a used one, and for a field of one, written the same way in the guard and the index (`place`, `ends.first`, `sizes.place`). Its value proves nothing by itself: a constant larger than the array still needs the guard | Decided |
| `minimum` as a bound | Prove nothing; prove both | `minimum(a, b)` is at most `a` and at most `b`, so `for index in 0 until minimum(count, length(values: s))` proves `s at index`. Built 9 Dec in phase-6-friction (SPEC.md section 7.3): a minimum is a bound wherever either of its values is, in a loop or a guard, nested minimums included; one of two values neither of which is a bound proves nothing, nor does `maximum` | Decided |
| A loop over two literals | `i64`, as a literal alone is; `u64` | `u64` when neither bound is negative: a loop over literals counts, and counts and indexes are `u64`. A negative bound keeps `i64`. Built 9 Dec in phase-6-friction (SPEC.md section 5.2): a bound is negative when it has a `negate` in it, which the checker can see without working the bound out. `subtract(0, 1)` as a bound is `u64`, and traps, as `let count: u64 = subtract(0, 1);` does. Two corpus programs printed such a variable with `print_i64` or kept it in an `i64` | Decided |

### Self-hosting opens

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| The first piece in MotL | The lexer; the formatter; the checker; the whole compiler | The formatter, `motlfmt`, which must print every corpus file byte for byte as `motlc fmt` does. It needs the whole parser and no types, so it is the smallest piece that shows MotL can hold its own syntax | Decided |
| The Rust compiler's role | Replace it; keep it | Keep it as the reference and the bootstrap. Each piece written in MotL is checked against it on the corpus, as hidden solutions are checked against their references | Decided |

### Read on a phone

Anthony reads MotL on GitHub on his phone, where the code view doesn't wrap. On 9 Dec he asked for the corpus to be stored as it reads there, and for flat code with `let` over nested calls.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| The stored form's width | Never wrapped (v0.3); wrapped at 40, the width new syntax is drawn at; wider | Wrapped at 40. The stored form is the view at 1 space and 40 characters (SPEC section 4.1). One form is still stored, so `make check` still compares bytes | Decided |
| Comments | Leave them as written; break a line too wide between words; fill paragraphs again | Break a line too wide. Filling every time would join comments that were meant apart, so `motlc fmt --fill` does it on asking. The corpus was filled once | Decided |
| A comment at the end of a line too wide | Leave it; move it above the line | Move it above the line | Decided |
| Flat code | A norm in SPEC section 17; a check | A norm, measured: `tools/flatness.py` counts the corpus's wrapped statements and calls inside calls inside calls. The corpus was rewritten with `let` to bring them down. In v0.13 part 7c the compiler in MotL lost its last 92 calls two deep, and `make check` keeps it so with `tools/flatness.py --nested --check`. The compilers still accept deep code | Decided |
| What `motlfmt` must print | The v0.3 form; the 40-column form | The 40-column form, comments wrapped included | Decided |
| Plain words the lexicon lacked | Rename around them; add them | Add them. Six passes over the corpus were refused `both`, `whole`, `largest`, `least`, `list`, `sort`, `short` and others, and settled for blander names. 28 words joined `core` | Decided |
| A `set` that is too long | Break inside its value; break after `to` | After `to`, as a `let` breaks after `=` | Decided |
| Naming a slice | Slices only as arguments (today); a `let` that names a view | Raised. `print_bytes(bytes: line from 0 until count)` can't be split, so it wraps. A named view would need the borrow rules of handles | Open |
| Dropping a label | Only when the variable has the parameter's name (today); also for a short prefix | Raised. Variables get renamed to `values` or `handle` just to drop a label. Kept as is for now: the rule is one a reader can say aloud | Open |
| A guard held in a `let` | Proofs see only the condition written in the `if` (today); follow a `let bool` back | Raised. `if not(or(less(...), less(...))) then` stays nested because a named `bool` proves nothing. Following a `let` is small in the checker, and would let the guard be read in two short lines | Open |

**motlfmt as built (9 Dec).** `selfhost/fmt` prints every corpus file, and 2,092 mutated copies, byte for byte as `motlc fmt` does (`make selfhost-fmt`), in about twice the time. Writing it found a bug in the stored form: `points at 0 .place` was stored as `0.place`, which reads as a number. An integer and a `.` now keep their space (SPEC section 4.1). What it ran into, raised and not yet worked through: no standard error, no listing a directory, slices can't be struct fields (so parameter lists grow long), a string literal can't be passed as a `slice of u8`, no `values at index otherwise 0` as a value, a parameter can't share its type's name, and a glossary can't take a word another lexicon holds.

### Stable

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| When MotL is stable | Now; after phase 6; much later | Much later. Phase 6 ended 9 Dec, and Anthony judged MotL nowhere close to v1.0. Stable will mean the syntax, the built-ins and the corpus freeze, and any change needs a row here and a new major version. The open rows, the self-hosted compiler and more real programs come first | Decided |

**As built (9 Dec).** The brief pins what the rows leave open: a track is routed at most once; notes, points and clips are each capped at 65,536, and effect points count as points; clip gain is −70 to 24 dB and pad volume −70 to 6 dB, with −70 silent; a sidechain key hears its source after the source's fader and before its balance; an automated number replaces the value on its effect line; a track may still be named `main`, as in `engine`.

The order: the `song` brief, its Python reference and checker; a MotL solution; zpkt's adapter, extended, and one track made end to end; then `motlfmt`.

## v0.6: phase 5, the engine

**Taken 9 Dec 2026.** Anthony asked Claude to go on through the plan on its own defaults (ROADMAP.md). Every v0.6 row below is Claude's default, made while drawing the `engine` target (targets/engine/README.md) after a survey of what zpkt asks Live to do. A row says which PR builds it once one does. Rows marked Leaning wait for a measurement of the engine.

### Where the engine meets zpkt

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| What `hands` drives | The Python strings `zpkt.live` sends Live; the app's bus commands; the agent song spec | The agent song spec (`zpkt.app.songbuild`). `zpkt.live` sends Live Python to run against its object model, not named intents, so there is nothing to translate one for one. The song spec is the one stream of named steps from a new song to a bounce, and its bounce is what `ears` measures. A zpkt adapter turns a spec into an engine project and runs the engine where `render.bounce` would ask Live | Decided |
| The project file | JSON; the song spec itself; lines | Lines, like `render`'s score and `effects`' chain. MotL has no maps or JSON, and the adapter expands patterns, lines, paints and transposes into plain notes in Python, where `zpkt.live.steps.to_notes` already does it | Decided |
| Time | Bars and steps; beats; frames | Beats from the song's start, as decimals to a thousandth, four to a bar, turned into frames exactly with whole numbers | Decided |
| Instruments | Host Live's devices and plug-ins; MotL's own | MotL's own: a sampler for kits, and the `realtime` target's synthesizer for every other instrument (Operator, Serum 2 and the rest). Hosting VST3 or AU plug-ins needs C++ and an unbounded host. The engine won't sound like Serum; the gate is the path, and `ears` measures what it gets | Decided |
| Kits | Samples in the repo; Live's own | Live's: the adapter reads the kit's Drum Rack preset (gzipped XML) for each pad's sample and converts it to 48 kHz. Nothing of Live's library goes in a repo, and the target's fixtures use made-up drum sounds | Decided |
| Effects | New ones; the `effects` target's | The `effects` target's EQ, compressor, saturator, delay and reverb, sample for sample, streamed. The reference reuses its arithmetic, and the checker confirms the streamed version matches | Decided |
| Mixer | Live's whole mixer; a small fixed one | Per track a fader, a balance and sends to two returns, `space` (reverb) and `echo` (delay), as ZPKT's mix desk has. No groups, sidechains or master chain | Decided |
| Automation | Any parameter; a few | The fader, balance, both sends and a synth's cutoff, as straight lines between points. Effect parameters wait for a song that needs them | Decided |
| Rate | Any; 48000 | 48000 only, as `realtime`. The adapter resamples samples | Decided |
| Threads | Render tracks on threads; one thread | One thread. It renders offline, so the interpreter runs it too and the corpus keeps two opinions. Playing the engine live waits for phase 6 | Decided |

### The language

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| A profiler | Instrument the code; sample it from outside | Sample it from outside. `motl.py profile` builds with `-O2 -g` and no sanitizers, which is the program that ships plus line tables, runs it under the system's sampler, and reports time by MotL function and line through the `#line` directives the C already has. Nothing is added to the program, so profiling can't change what it does. Built 9 Dec in phase-5-profiler (SPEC.md section 15.3): the sampler is the program's own task port, read through Mach calls, since `sample` merges a function's lines and `dtrace` needs root | Decided |
| Vectorizable loops | A vector type; operations on whole slices; leave plain loops to clang | Leave plain loops to clang; no language change in v0.6. Measured on the engine (a 124 s song, 8 tracks): the time is in filters that feed each sample into the next (the reverb's combs and allpasses, the synthesizer's voices, the state-variable filter), which no vectorizer can split across samples. The loops that could vectorize, the mixer's per-block gains and sums, are about 7% of the samples, so even perfect vectorization would save about 5%. clang's remarks say none of them vectorizes, mainly because of early exits from index checks. Reopen with a profile where such loops dominate | Decided |
| Incremental builds | Cache each module's C; cache the whole build; none | Cache the whole build. `motlc` emits the engine's 13,849 lines of C in 0.02 s, and clang takes the other 1.2 s, so the driver always makes the C and keys clang's work on it (SPEC 14.1): an unchanged package builds in 0.24 s instead of 0.9 s. Per-module C would save nothing measurable, so it waits until `motlc` itself takes more than about 0.5 s | Decided |
| Fields of an array's element in place | Let a place name a field after `at` (`set voices at index.envelope to ...`); keep copy, change, write back | Keep the copy. The profiler put about half of `realtime`'s synthesizer on the lines that copy a voice out and write it back, so in-place fields looked like a speed-up. Measured, they aren't: the same C using the voice through a pointer rendered 150 s in 0.19 s against 0.16 s, the same bytes, because clang keeps the copy in registers and must reload through a pointer. Reopen only for readability | Decided |
| Libraries shared between packages | Package dependencies; copying | Not yet. The engine is one package, and copies what it needs from the earlier targets. Dependencies come with the kernel-as-a-library work | Decided |
| Threads in the interpreter (v0.5: "reopen at phase 5") | Real threads; one at a time; not yet | Still not yet: the engine renders on one thread. Reopen when it plays live | Decided |
| Sample-accurate MIDI (v0.5: "waits for phase 5") | Timestamps in frames; the next block | Still the next block. The engine renders from notes, whose frames are exact, and doesn't take MIDI | Decided |

### From the engine's friction log

The MotL solution of `engine` (2,870 lines, 9 Dec) passes the checker and matches the reference on 650 random projects. Its author logged every place the language made it write something other than what it meant. These rows take the ones that cost the most.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| Handlers on `set` | Keep handlers to `let`, `mutable`, `_ =` and `return`, with a clearer message; allow `set PLACE to CALL(...) otherwise ...` | Allow it, with the same rules as on `let`: the call is the whole value, and the handler must end. Both phase 4 and phase 5 solutions wrote it first (10 times in the engine), and the error said the call was unhandled with the handler beside it. A `set` whose handler is on the place's index keeps working as now. Built 9 Dec in phase-5-friction (SPEC.md section 8.3): the handler takes everything `let`'s does, a failing call, an optional or the value's last index. When nothing proves the target's last index, the handler stays the index's, and a failing call as the value is `unhandled_error.set_index`, whose help says to handle the call in a `let` first. The target is worked out first, so when the handler runs nothing is set. The engine now writes 7 of them | Decided |
| Index proofs from copies | Prove only against `length(values: X)` written in place; let a copy prove too | A `let` copy of `length(values: X)` proves what `length(values: X)` proves, while `X` can't change between them (a `let`, or a variable not set in between). Built 9 Dec in phase-5-friction (SPEC.md section 7.3) without the "not set in between": a length can't change, since an array's length is its size and a slice is never set, so a `let` copy proves wherever it is visible, even after its array was set. A `mutable` copy, or a copy of the copy, proves nothing | Decided |
| Index proofs across arrays | Prove against each array; use sizes | An array's length is its size, so a proof that an index is less than one array's length holds for every array at least that size. Built 9 Dec in phase-5-friction (SPEC.md section 7.3), as an integer literal already was. Slices have no size, so they still prove only themselves. A stronger proof can make an old handler dead, which is `bad_else`: one corpus program's handler went | Decided |
| Index proofs from guards | Prove only inside `if less(...) then`; also after a guard that leaves | After `if CONDITION then ... end if` whose block always ends (section 8.4) and has no `else`, `not(CONDITION)` is known, as it is in an `else`. The engine nested 4 uses inside `if` only to prove them. Built 9 Dec in phase-5-friction (SPEC.md section 7.3) as one rule for every `if`: after an `if` where one branch reaches its end and the others end, the rest of the block knows what that branch knows, so an `if ... else` whose `then` ends counts too. Before, only a `then` block and the second argument of `and` knew anything; now `else`, `else_if`, the second argument of `or` and `not` do as well, since the guard needs them: `if not(less(index, length(values: samples))) then fail ...; end if` | Decided |
| Removing a file | Leave it to the shell; a runtime function | `file_remove(path: ...)`, failing with `file_error`. The engine brief says a failed run removes what it made, and MotL couldn't, so the solution rendered everything into memory first. Built 9 Dec in phase-5-friction (SPEC.md section 9.2): it removes a file or a link itself, and a directory is `is_directory`. The engine now removes the outputs it made when a later one fails; before, a stem in a read-only folder left the mix behind. It still renders into memory: a handle can't be in an array, so writing up to five files a block at a time would take five named handles | Decided |
| An argument's length | Copy into a buffer big enough; ask first | `argument_length(index: ...)`, failing with `argument_error.missing`, so a program can reserve just enough. The engine copied every argument into 2 MiB. Built 9 Dec in phase-5-friction (SPEC.md section 9.5); the engine's region for its arguments is now their length | Decided |
| Stack budgets of debug builds | One budget; a larger one for debug | One budget, still. The engine's debug build needed 1.13 MB against release's 0.80 MB, so its author set 2 MiB. A debug build is checked against the same budget because it runs on the same stack | Decided |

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
| What threads may share | Anything behind a lock; only queues | Only queues. Exclusive access (SPEC 7.2) holds across all the calls of a `together`: a variable passed `edit` or `sink` to one call can't appear in another. `let` arguments are copies. The one exception is a `queue`, which several calls may have `edit` | Decided |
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
| Memory taken from a region | A new `buffer of T`; a slice held by a `mutable` | A slice: `mutable samples: slice of f32 = region_take(edit memory, count: frames) otherwise ...`. No new type or keyword (`buffer` is a common name). Every element starts at zero | Decided |
| What such a slice can do | What an array can; what a slice parameter can | What a slice parameter can: index, set, `for`, `length`, pass on as a slice. It is never copied, returned or stored, so it never outlives its region | Decided |
| Freeing part of a region | Never; reset all at once; marks | Never, in v0.4. Real-time code will take all its memory before it starts | Decided |
| Cleanup when leaving (from v0.3) | `defer`; release by hand | By hand. A region is passed `edit` to the functions that take from it, so only `main` releases it, and `exit` needs no release. Reopen if `wav_tools` or `effects` shows otherwise. **8 Dec:** both worked by hand. Each resource gets an owner function that creates it, calls one inner function, and releases it on both paths. `effects` holds two files and three regions in three owner functions, each calling the next, each with the same shape. It is verbose but never wrong; `defer` would save lines, not bugs. Kept | Decided |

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
| Arrays where slices are expected | Pass an array whole as a slice; infer a constant's length | Both. `edit buffer: chunk` replaces `from 0 to 4096`; `array of u8` needs no count | Decided |
| Reusing names in separate blocks | Allow in sibling blocks only, or keep the ban | Allow in sibling blocks. Still ban shadowing a live name | Decided |
| Carriage return in strings | Add `\r`, or keep `\u{d}` | Add `\r` | Decided |

### Words and marks

These change how programs read. Each one touches the grammar.

| Decision | Options | Decided | Status |
| --- | --- | --- | --- |
| A word for failure handlers | Keep `else`; use `otherwise` for handlers only | `otherwise ... end otherwise`. `else` then means only "the other branch" | Decided |
| Naming the failure in a handler | `as failure` (today); drop `as` (needs 2-token lookahead, not LL(1)); `otherwise with failure`; `failure` as a keyword, no binding | `failure` as a keyword. Nested handlers see the innermost; save the outer with `let` | Decided |
| `else if` chains | Keep `else` + `if` chaining, add a clear error; one keyword `else_if` | `else_if`. Today an `else` block cannot start with `if`, which is a gap in what the language can say | Decided |
| Where `edit` and `sink` go | Mode first everywhere (`edit buffer: x`); mode after the colon everywhere (critique) | Mode first. Only labeled calls change; declarations and shorthand stay | Decided |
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
| View | How the IDE shows a file: any indent and width. The stored form is the view at 1 space and 40 characters |
| Sibling blocks | Blocks side by side, like two loops one after the other |
| Shadowing | Declaring a name that hides another name still in use |
| Trap | The program stops with a line and column: a bug, not a failure |
| Mode | `edit` (may change the caller's variable) or `sink` (takes it away) |
| Region | Memory reserved up front, then handed out in pieces and never freed piece by piece |
| Choice with data | A closed set of variants, each carrying its own fields |
| Operation | A built-in called with no labels, such as `add` or `sine` |
