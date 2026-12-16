# MotL v0.13

This is the language the compiler implements: MotL v0.13, as far as it is built. It is MotL v0.1 as described in the MotL Design Document (https://claude.ai/artifact/AA6xXSfDhdjgNkRPk9EVVB). v0.2 changed the syntax so every mark has one job and everything else is a word; v0.3 settled the decisions in DECISIONS.md (section 4); v0.4 adds what offline audio needs. It adds math operations, float printing, program arguments, choices with data and regions. v0.5 adds what real-time audio needs: real-time functions (section 8.6), threads (section 8.7), queues (section 9.7), standard input (section 9.1), the audio device (section 9.8) and MIDI input (section 9.9). v0.6 adds what the engine's friction log asked for: handlers on `set` (section 8.3), more index proofs (section 7.3), `file_remove` (section 9.2) and `argument_length` (section 9.5). v0.7 adds what the song's friction log asked for: file tables (section 9.2), regions that grow (section 9.6), guards that prove constants and `minimum` as a loop bound (section 7.3), and `u64` loops over literals (section 5.2). v0.8 begins epoch 2, the compiler in MotL. Its part 1 adds what a compiler written in MotL needs first: a string stands for its bytes where a `slice of u8` is expected (section 6), `print_error` (section 9.1), `folder_list` (section 9.2), a `let` that names a slice, and a condition kept in a `let` that proves an index (section 7.3). Its part 2 adds number types (section 5.3), recursion with a stated depth (section 8.8), lookup tables (section 9.10) and packages that use packages (section 12.4). v0.9 adds what the parser in MotL asked for: a struct that holds slices (section 5.4), `else` in a match on a choice (section 8.4), `recurses` with a constant's name (section 8.8), a `let` of a bound as a bound (section 7.3), a field of an `edit` argument passed by value beside it (section 7.2), and `main` on a thread whose stack is the budget (section 14.2). v0.10 names every parameter's mode: `inout` became `edit`, a parameter the function only looks at says `view`, and every parameter in a header says one of `view`, `edit` and `sink` (section 7.2). A call still marks only `edit` and `sink`. What v0.9 called a view is now just a struct that holds a slice. v0.11 adds what the name checks in MotL asked for: a struct may hold a slice taken from a region (section 5.4), a function may return fixed text, `returns slice of u8` (section 8.1), a struct's slice field that isn't `edit` may go beside `edit` of the struct (section 5.4), and `path_kind_of` says whether a path is a file, a folder or nothing (section 9.2). v0.12 changes no rule: the compiler written in MotL checks and compiles as the Rust one does. v0.13 adds what that compiler showed was missing: a handler that drops a write says so, and `trap` gives a reason (sections 6 and 8.3); lists that grow in a region (section 9.11); one field of an element, and two fields of one struct lent to one call (sections 7.2 and 7.3); one meaning for a word across packages, and synonyms (sections 7.5 and 12.3); data files (section 12.5); and a `view` of a struct passed as a pointer in the C (section 14.2). Where this file and the compilers disagree, this file wins. Where this file is unclear, fix this file first, then the compilers.

v0.13 has integer and float types, booleans, fixed arrays, slices (as parameters, `let`s and fields of structs), lists that grow in a region, structs, closed choices (whose variants may carry data), optionals, number types, error unions, functions with parameter modes and bounded recursion, move-only handles, threads that share only queues, modules and packages, tests, and a small runtime for standard input and output, files, sockets, memory, queues, lookup tables, time, program arguments, data files read when the program is built, the audio device and MIDI. Anything not described here is absent.

Section 16 lists where this file narrows the design doc, and why.

## 1. Compiler interface

The compiler takes these arguments:

```
motlc INPUT.motl -o OUTPUT.c          a single file: the module main
motlc build PACKAGE_DIR -o OUTPUT.c   a package (section 12)
motlc test INPUT.motl -o OUTPUT.c     a single file's tests (section 13)
motlc test PACKAGE_DIR -o OUTPUT.c    a package's tests
motlc lsp                             a language server, for editors
```

- Success: write `OUTPUT.c`, print nothing, exit with status 0.
- Error: write nothing, print exactly two lines to stderr, exit with status 1:

```
error: CODE at WHERE: MESSAGE
  help: HELP
```

For a single file, `WHERE` is `LINE:COL`. For a package it is `PATH:LINE:COL`, where `PATH` is the file's path relative to the package directory, with `/` between parts (`src/net/http.motl`, `motl.toml`).

`CODE` is one of the error codes in section 11. `LINE` and `COL` are 1-based. `COL` counts Unicode code points, not bytes. `MESSAGE` and `HELP` are defined exactly, for every error, in [MESSAGES.md](MESSAGES.md). They are meant to teach: someone should be able to learn the language from them, starting with an empty file. The compiler stops at the first error it finds, in the order of section 11.

`motlc lsp` speaks the Language Server Protocol on standard input and output. It shows the same first error as the commands above, as the text changes. It also gives hover, go-to-definition, formatting and fix-its (rust/README.md, "The language server").

Any other argument shape prints a usage line to stderr and exits with status 2. So does an input that can't be read or an output file that can't be written.

The reference interpreter runs a program with no C compiler:

```
motlc run INPUT.motl [ARGS...]        run a single file
motlc run PACKAGE_DIR [ARGS...]       run a package
motlc run --test INPUT.motl           run a single file's tests
motlc run --test PACKAGE_DIR          run a package's tests
```

It checks the input exactly as the forms above do. An error prints the same two lines and exits with status 1. Then it runs the program in its own process. The run must show what the compiled program shows: the same standard output, the same trap line on stderr, and the same exit status. With `--test`, it prints what the test harness prints (section 13). `ARGS` are the program's arguments (section 9.5); a test run has none.

A runtime function the interpreter can't provide as section 9 says stops the run. It prints one line to stderr, `motlc run: ` and the reason, and exits with status 2. So does reaching a `together` block: the interpreter runs one thread (DECISIONS.md, v0.5). So does a call of a function of sections 9.8 or 9.9, once its arguments are evaluated: the interpreter has no audio device or MIDI. [rust/README.md](rust/README.md) lists these cases.

## 2. Files

A source file must satisfy, in this order:

1. It is valid UTF-8. Otherwise `not_utf8` at 1:1.
2. It is in Unicode Normalization Form C (section 2.1). Otherwise `not_nfc` at 1:1.
3. If it is not empty, it ends with `\n`. Otherwise `bad_whitespace` at the end position. (An empty file is legal up to here.)
4. No line ends with a space (a space immediately before `\n`). Otherwise `bad_whitespace` at that space.

Checks 3 and 4 run before lexing. Tabs and carriage returns are found by the lexer (`bad_whitespace`).

Positions: `LINE:COL` of a character counts lines from 1 and code points within the line from 1. The "end position" of a file is the position of its last character (for a well-formed file, its final `\n`). For an empty file it is 1:1.

### 2.1 NFC

The check is full NFC as defined by Unicode Standard Annex #15, using the Unicode 13.0.0 character database. A text is in NFC exactly when normalizing it to NFC gives the same sequence of code points.

The data is in [unicode/](unicode/), generated from that database (`unicode/README.md` says how):

- `unicode/decompositions.txt`: one line per code point with a canonical decomposition, as `CODEPOINT;CCC;D1 D2 ...` in uppercase hex, where the decomposition is one level (apply it recursively).
- `unicode/ccc.txt`: one line per code point whose canonical combining class is not 0, as `CODEPOINT;CCC`.
- `unicode/compositions.txt`: one line per primary composite, as `FIRST SECOND;COMPOSITE`. It already leaves out composition exclusions, singletons and non-starter decompositions.

Hangul syllables are decomposed and composed by the arithmetic in section 3.12 of the Unicode Standard (SBase U+AC00, LBase U+1100, VBase U+1161, TBase U+11A7, LCount 19, VCount 21, TCount 28). They are not in the files.

The algorithm: decompose every code point fully (recursively, Hangul by arithmetic); reorder each run of code points with nonzero combining class into stable ascending order of class; then compose: for each code point C after a starter S, if C is not blocked from S (no code point between them has class 0 or a class greater than or equal to C's), and S C has a composite (from the file, or Hangul LV and LVT), replace S with the composite and remove C. Each compiler generates its own tables from these files.

## 3. Lexical grammar

Tokens are matched at the current position by trying these patterns in order. The patterns are regular expressions over code points with lookahead. They use no `\w`, `\d` or `\s`.

```
space    [ \n]+
comment  //[\x20-\x7e]*
float    (?:0|DEC)\.[0-9]+(?![A-Za-z0-9_.])
int      (?:0x(?:HEX)|0o(?:OCT)|0b(?:BIN)|0|DEC)(?![A-Za-z0-9_])(?!\.(?!\.))
DEC      [1-9](?:[0-9]*|[0-9]{0,2}(?:_[0-9]{3})+)
HEX      [0-9a-f]+|[0-9a-f]{1,4}(?:_[0-9a-f]{4})+
OCT      [0-7]+|[0-7]{1,3}(?:_[0-7]{3})+
BIN      [01]+|[01]{1,4}(?:_[01]{4})+
ident    (?=[A-Za-z0-9_]{2,31}(?![A-Za-z0-9_]))[a-z][a-z0-9]*(?:_[a-z0-9]+)*(?![A-Za-z0-9_])
string   "(?:[\x20\x21\x23-\x5b\x5d-\x7e]|\\[ntr\\"]|\\u\{UHEX\})*"
char     '(?:[\x20-\x26\x28-\x5b\x5d-\x7e]|\\[ntr\\']|\\u\{CHEX\})'
UHEX     [0-8bcef]|1[0-9a-f]|7f|[89a-f][0-9a-f]|[1-9a-f][0-9a-f]{2}|[1-9a-ce-f][0-9a-f]{3}|d[0-7][0-9a-f]{2}|[1-9a-f][0-9a-f]{4}|10[0-9a-f]{4}
CHEX     [0-8bcef]|1[0-9a-f]|7f
punct    _(?![A-Za-z0-9_])|=(?!=)|\.(?!\.)|[(),:;]
```

A number's digits may be grouped with `_`, from the right: by threes in decimal and octal, by fours in hex and binary, and only in the whole part of a float. The stored form (section 4.1) always groups them: `1_000`, `0xdead_beef`, `0b1_0101`, `12_345.678`. Digits grouped any other way are `bad_number`.

`space` and `comment` produce no token. The lookaheads include uppercase letters on purpose: `abC`, `12AB` and `0X1f` must fail as one piece, so the error points at the start of the whole word, not at its uppercase letter. A comment runs to the end of the line, so the `\n` after it is `space`.

After a `string` matches, its value is decoded (`\n` newline, `\t` tab, `\r` carriage return, `\\` backslash, `\"` quote, `\u{H}` code point H).

A `char` is a **character literal**: one ASCII character, the byte it is. Its escapes are those of a string, with `\'` for `'` in place of `\"` (a double quote is written `'"'`). It is an integer of type `u8` wherever it appears, never another type: `let zero: u8 = '0';` is 48, and `let zero: i64 = '0';` is `type_mismatch`. A `u8` widens as usual (section 5.1), so it may be passed where a `u64` is expected. If the decoded value is not in NFC (section 2.1), the error is `bad_string` at the string's opening quote.

The marks are `( ) , : ; . = _`. Each has one job:

| Mark | Job |
|---|---|
| `( )` | hold the arguments of a call: `add(1, 2)`, `area(width: 3, height: 4)` |
| `,` | separate arguments, parameters, elements and `when` values |
| `:` | follow a name with its type or its value: `count: i64`, `width: 3` |
| `;` | end a statement that has no block |
| `.` | name a part: a field, a choice variant, a module's item, a module path |
| `=` | give a declared name its first value: `let count: i64 = 0;` |
| `_` | stand for a value that is not kept: `_ = call(...);` |

### When no pattern matches

If no pattern matches at the current position, the error depends on the character there. Take the first rule that applies:

| Situation | Code |
|---|---|
| a tab (U+0009) or carriage return (U+000D) | `bad_whitespace` |
| any other character outside U+0020 to U+007E and not `\n` | `illegal_character` |
| one of `+ - * / % ! & \| ^ ~ < > @ # $ \` `` ` `` `[ ] { } ?`, or `=` followed by `=`, or `.` followed by `.` | `ascii_operator` |
| a digit (`0`-`9`) | `bad_number` |
| a lowercase letter, uppercase letter, or `_` | `bad_identifier` |
| `"` | `bad_string` |
| `'` | `bad_char` (`bad_string` for an escape a string would reject too) |
| anything else | `illegal_character` |

The error position is the current position. MESSAGES.md gives the message for each case; for `ascii_operator` it names the operation or the word to use instead. `[ ] { } ?` and `..` were MotL v0.1 marks, so their messages name the v0.2 words.

### Keywords

These match `ident` but are keyword tokens, not identifiers:

```
function takes returns fails let mutable set to if then else else_if while do for in until
match when as end break continue return fail otherwise failure true false none some public use
struct choice with constant view edit sink test make convert truncate bitcast array slice optional
of at from realtime together queue recurses number is table list
```

### Integer literals

An `int` token's value is its number in base 10, 16 (`0x`), 8 (`0o`) or 2 (`0b`). If the value is greater than 18446744073709551615 (the largest `u64`), the error is `literal_overflow` at the token, when the literal is parsed. Whether it fits its type is checked later (`literal_range`).

## 4. Syntax

EBNF. `{ value }` is zero or more, `[ value ]` is optional. Quoted strings are tokens; `IDENT`, `INT`, `FLOAT` and `STRING` are token classes. The same grammar is in [grammar.ebnf](grammar.ebnf), where `tools/grammar.py` checks that it is LL(1).

```
file          = { use_decl } { item } ;
use_decl      = "use" IDENT { "." IDENT } ";" ;
item          = [ "public" ] ( function | struct_decl | choice_decl | number_decl | constant_decl ) | test_decl ;
function      = [ "realtime" ] "function" IDENT [ "takes" param { "," param } ] [ "returns" type ] [ "fails" type ]
                [ "recurses" ( INT | IDENT ) ] { statement } "end" "function" ;
param         = mode IDENT ":" type ;
mode          = "view" | "edit" | "sink" ;
struct_decl   = "struct" IDENT struct_field { struct_field } "end" "struct" ;
struct_field  = [ "edit" ] field ;
field         = IDENT ":" type ;
choice_decl   = "choice" IDENT variant { variant } "end" "choice" ;
variant       = IDENT [ "with" field { "," field } ] ;
number_decl   = "number" IDENT "is" IDENT ;
constant_decl = "constant" IDENT ":" type "=" expr ";" ;
test_decl     = "test" STRING { statement } "end" "test" ;

type          = "array" [ INT ] "of" type | "slice" "of" type | "optional" type | "queue" "of" type | "table" "of" type
              | "list" "of" type | IDENT [ "." IDENT ] ;

statement     = fail_stmt | fail_free ;
let_stmt      = "let" IDENT ":" type "=" expr ( ";" | handler ) ;
mutable_stmt  = "mutable" IDENT ":" type "=" expr ( ";" | handler ) ;
handler       = "otherwise" ( "fail" fail_rest | [ fail_free { statement } ] "end" "otherwise" ) ;
fail_rest     = ";" | expr ";" { statement } "end" "otherwise" ;
fail_free     = if_stmt | let_stmt | mutable_stmt | set_stmt | discard | while_stmt | for_stmt | match_stmt
              | return_stmt | break_stmt | continue_stmt | call_stmt | together_stmt ;
set_stmt      = "set" place "to" expr ( ";" | handler ) ;
discard       = "_" "=" expr ( ";" | handler ) ;
call_stmt     = IDENT { "." IDENT } args ( ";" | handler ) ;
if_stmt       = "if" expr "then" { statement } { "else_if" expr "then" { statement } } [ "else" { statement } ]
                "end" "if" ;
while_stmt    = "while" expr "do" { statement } "end" "while" ;
for_stmt      = "for" IDENT "in" expr [ "until" expr ] "do" { statement } "end" "for" ;
match_stmt    = "match" expr arm { arm } [ "else" { statement } ] "end" "match" ;
arm           = "when" expr { "," expr } [ "as" IDENT ] "then" { statement } ;
return_stmt   = "return" ( ";" | expr ( ";" | handler ) ) ;
fail_stmt     = "fail" expr ";" ;
break_stmt    = "break" ";" ;
continue_stmt = "continue" ";" ;
together_stmt = "together" together_call { together_call } "end" "together" ;
together_call = IDENT { "." IDENT } args ";" ;

expr          = IDENT name_tail | value ;
value         = INT | CHAR | FLOAT | STRING | "true" | "false" | "none" | "failure"
              | "some" expr
              | "make" IDENT { "." IDENT } args
              | ( "convert" | "truncate" | "bitcast" ) expr "to" type
              | "array" "(" expr { "," expr } ")" ;
name_tail     = { "." IDENT } ( args | "of" element | place_rest ) ;
place         = IDENT { "." IDENT } ( "of" element | place_rest ) ;
element       = IDENT { "." IDENT } place_rest ;
place_rest    = { "at" index } [ "from" expr "until" expr ] ;
index         = INT | IDENT { "." IDENT } [ args ] ;
args          = "(" [ arg { "," arg } ] ")" ;
arg           = [ arg_mode ] IDENT ( ":" expr | name_tail ) | value ;
arg_mode      = "edit" | "sink" ;
```

The grammar is LL(1): one token always decides which rule applies. The parser never looks at names, types or whitespace to decide.

- Only a name, or names joined by `.`, can be called: `print(...)`, `http.parse(...)`. A call's result can't be indexed, and an indexed value can't be called.
- `at` takes one index: an integer, a name, a field of a name, or a call: `buffer at line.path_low` indexes by the field `path_low` of `line`. To index by anything else, name it first with `let`.
- `of` takes a field of one element: `closed of walk at place` is the field `closed` of the element `walk at place`, and `line.first of rows at index` a field of that field (section 7.3). The place after `of` must end in `at` and an index. The grammar accepts any place there, and the parser rejects the others: a place with no index last is `field_of.not_element` at the `of`, and a slice is `field_of.slice` at its `from`. Anywhere but an element, a field is written after a dot: `walk.closed`. A `.` right after an index is `field_of.after_index` at the `.`: the field goes before, with `of`.
- A slice, `from` … `until`, is legal only as an argument (section 7.3); the grammar accepts it in any place, and the checker rejects it elsewhere.
- Every parameter starts with its mode: `view count: u64`, `edit buffer: slice of u8`, `sink handle: file` (section 7.2). A parameter that has none is `mode_missing` at its name.
- An argument is a value, or a label and a value: `add(count, 1)`, `area(width: 3, height: 4)`. A mode comes first: `edit buffer: chunk`. Only `edit` and `sink` are written in a call; an argument with neither goes to a `view` parameter. `view` in a call, a `make` or a struct's field is `view_outside_header` at the `view`. Section 8.1 says which calls take labels.
- `make` and a struct's name is a struct literal: `make point(east: 1, north: 2)` (section 8.2).
- `else_if` continues an `if`: `if ... then ... else_if ... then ... else ... end if`, with one `end if`. An `else` block may begin with an `if` of its own.
- A `handler` follows a value that can fail or be `none` (section 8.3). Inside it, `failure` is the error the value failed with. `otherwise fail;` fails with that same error.

Any token that does not fit the grammar is `syntax_error` at that token. Reaching the end of the file where a token is required is `syntax_error` at the end position. Which syntax message applies is in MESSAGES.md.

The grammar accepts some shapes the checker then rejects with a named error: a call on names that aren't a function (`point.east(value: 1)`), a slice outside an argument, a string outside `print` and `bytes_of`, and so on. Section 8 lists them.

### 4.1 Whitespace and the stored form

Spaces and newlines only separate tokens; where they are and how many there are means nothing. The words that close each block carry the structure, so the compilers never look at indentation.

A program still has one stored form: the text `motlc fmt` prints from its syntax tree. That text is what a program's files hold, and `make test` fails on a corpus file that differs from it. The stored form is:

- one space of indentation for each block: a function's or test's statements, a struct's fields and a choice's variants are one space in; the statements inside an `if`, `else`, `while`, `for` or `otherwise` are one space deeper than the statement that holds them; in a `match`, each `when` and the `else` are one space deeper than the `match`, and their statements one more;
- one statement, field, variant, `when`, `else`, `else_if` or `end` per line; `otherwise fail;` stays on its statement's line, and a handler that only does `fail failure;` is stored that way;
- lines up to 40 characters wide, so a file reads on a phone as it is stored. A longer line is wrapped: its next rows are two spaces deeper than it. A row may end after `(`, `,`, `=` or a `set`'s `to`, or before `then`, `do`, `else`, `returns`, `fails`, `recurses` or `takes`; a function's header breaks before `takes`, `returns`, `fails` and `recurses` first. A row never ends at `of` or `at`, so a field of an element stays on one row, as an indexing does: `set line.first of rows at index to 1;` wraps after its `to`. A line with no break that fits stays wider. A comment too wide is broken between words, and a comment at the end of a line that would make it too wide goes above the line. `motlc fmt --fill` fills each paragraph of comments again;
- spacing within a line as section 4.2 writes it: no space before `, ; : ) .`, none after `( .`, none between a name or `array` and its `(`, and one space between other tokens;
- one blank line between items and after the `use` lines, comments where they were, and no labels that section 8.1 leaves out.

An editor may show the same program another way, with any indentation and wrapped to the width of the screen: `motlc fmt --indent N --width W` prints that layout. The stored form is the layout at 1 space and 40 characters, with comments wrapped too. Saving goes back through the formatter, so the files always hold the stored form.

```
function multiply_point takes origin: point, factor: i64 returns point
 mutable numbers: array 2 of i64 = array(origin.east, origin.north);
 for index in 0 until length(values: numbers) do
  set numbers at index to multiply(numbers at index, factor);
 end for
 return make point(east: numbers at 0, north: numbers at 1);
end function
```

### 4.2 Written forms

Messages show types, signatures and paths as MotL writes them, with the spacing of the stored form: `array 4 of u8`, `slice of u8`, `optional i64`, `http.request`, `values at 0`. A function's signature is written `name takes view first: i64, edit second: slice of u8 returns u64 fails file_error`, leaving out `takes ...`, `returns ...` and `fails ...` when there is nothing to say.

### 4.3 Nesting

A program nests at most 200 levels deep. No readable program comes near that. The limit bounds the compilers' own stacks, and how deep the C they emit nests.

Statements, values and types each have a level. A function's or test's statements are at level 1. So are the types and values an item declares directly: parameter, result, `fails` and field types, and a constant's type and value. Anything else is one level deeper than the nearest statement, value or type around it:

- a value in a statement or in another value: a condition, a range bound, an argument, an array element, the value after `some` or a conversion, an index after `at`, a slice bound. An index is a value even when it is a name;
- a type in a statement, a value or another type;
- a statement in a block of another statement, including a handler.

An `else_if` chain nests too. Each `else_if` is one level deeper than the branch before it. Its condition and statements are one level deeper than the `else_if` itself. The statements after a final `else` are at the level of the last branch's statements.

The first statement, value or type deeper than level 200 is `nesting_too_deep`, at its first token. If lexing failed at that token, the lexing error is reported instead.

## 5. Types

| Type | Values | C |
|---|---|---|
| `i8` `i16` `i32` `i64` | signed integers, two's complement | `int8_t` … `int64_t` |
| `u8` `u16` `u32` `u64` | unsigned integers | `uint8_t` … `uint64_t` |
| `f32` `f64` | IEEE 754 binary32 and binary64 | `float`, `double` |
| `bool` | `true`, `false` | `bool` |
| `array N of T` | a fixed array of N values of type T | compiler's choice |
| `slice of T` | a slice: part of an array, reached in place, as a parameter or a `let` | compiler's choice |
| `optional T` | an optional: `some value` or `none` | compiler's choice |
| a struct name | a struct value | compiler's choice |
| a choice name | one of the choice's variants | compiler's choice |
| a number type's name | a value of its base integer type, as a type of its own (section 5.3) | its base's C type |
| `file` `file_table` `listener` `connection` `region` | move-only handles (section 7) | `motl_file` and so on |
| `queue of T` | a move-only handle to a queue of messages of type T (section 9.7) | `motl_queue` |
| `table of T` | a move-only handle to a lookup table from byte keys to values of type T (section 9.10) | `motl_table` |
| `list of T` | a list of values of type T that grows, in a region's memory (section 9.11) | compiler's choice |
| `audio` | a move-only handle to an audio device (section 9.8) | `motl_audio` |
| `midi` | a move-only handle to MIDI input (section 9.9) | `motl_midi` |
| `midi_message` | a built-in struct: `status: u8`, `first: u8`, `second: u8` (section 9.9) | `motl_midi_message` |
| `path_kind` | a built-in choice: `file`, `folder`, `missing` (section 9.2) | `uint32_t` |

Every type except the handles and the lists is a **value type**: assigning or passing it copies it, and no two variables ever share storage. A list is never copied: it is passed in place, as a slice is (section 9.11). `midi_message` is a struct like one a program declares, except that the language declares it: its fields are read and set as any struct's (section 8.1), and `make midi_message(status: 144, first: 60, second: 100)` builds one (section 8.2).

- `N` in `array N of T` is an `INT` from 1 to 4294967295. Otherwise `bad_array_size` at the `INT`.
- `T` in `array N of T`, `slice of T`, `queue of T`, `table of T` and `list of T` is any value type except a slice. `T` in `optional T` is any value type except a slice or an optional. A slice there is `slice_position`; an optional there is `unknown_type` at `T` (`optional optional i64` is at the second `optional`).
- A slice type is legal only as the type of a parameter, of a `let` (section 7.3), or of a `mutable` whose value is `region_take(...)` (section 9.6). Anywhere else: `slice_position` at the `slice`.
- A list type is legal only as the type of a parameter, of a struct's field (section 5.4), or of a `mutable` (section 9.11). Anywhere else, inside another list included: `slice_position.list` at the `list`.
- A handle type is legal only as the type of a parameter, a function result, or a `mutable`. Inside an array, struct field, optional, queue, table, list or constant, or as a `let`: `handle_in_value` at the type's name. A handle parameter must be `edit` or `sink`: otherwise `mode_mismatch` at the parameter's name.
- A struct may not contain itself, directly or through other structs, arrays, optionals or the data of a choice's variants: `recursive_type` at the type of the field that leads into the cycle, in the struct or variant declared first (in module order and source order) among those in the cycle; if it has several such fields, the first.
- A type name is a built-in type, a struct, choice or number type declared in this module, or `module.name` for a `public` one of a used module. Otherwise `unknown_type`.
- A function result type may be any type except a slice, but for `slice of u8`, fixed text (section 8.1). `fails E` names a choice type E, the error type.

**Choices with data.** A variant may carry data: after its name, `with` and its fields, each `name: type`, separated by `,`:

```motl
choice sound
 kick with pitch: f64, decay: f64
 rest
end choice
```

A variant's fields follow the rules of a struct's fields: names (`unknown_word`, `duplicate_field`), types (as for a struct field), and `recursive_type`, whose message names the variant as `choice.variant`. A choice holds the data of its variants: copying the choice copies the data. A choice some variant of which carries data is a **choice with data**: it has no equality (section 6) and no conversion (section 5.1). Its value is built with `make` (section 8.2) and its data is read in a `match` (section 8.4). A long list of fields goes in a struct, held in one field.

The built-in error choices (section 9.4) are `io_error`, `file_error`, `net_error`, `format_error`, `argument_error`, `memory_error`, `queue_error`, `input_error`, `audio_error` and `midi_error`. One more built-in choice is not an error: `path_kind` (`file`, `folder`, `missing`), the result of `path_kind_of` (section 9.2).

### 5.1 Conversions

The only implicit conversion is **lossless widening**, applied where a value meets a declared type: an initializer, an assignment, an argument to a parameter with a declared type (user functions, and built-ins whose parameter types are fixed), a `return` value, a struct field, an array element, and the value inside `some`. It allows:

- `i8 → i16 → i32 → i64`, and each to any wider signed type
- `u8 → u16 → u32 → u64`, and each to any wider unsigned type
- `u8 → i16`, `u16 → i32`, `u32 → i64` (and each to any wider signed type)
- `f32 → f64`

Nothing else converts implicitly: not integer to float, not signed to unsigned, not an element type inside an array. A mismatch is `type_mismatch`.

Explicit conversions are written `convert value to TYPE`, `truncate value to TYPE` and `bitcast value to TYPE`:

| From → to | `convert` | `truncate` | `bitcast` |
|---|---|---|---|
| integer → integer | exact: traps `conversion` if the value doesn't fit | to a narrower type only: keeps the low bits (two's complement) | same width only (`i32 ↔ u32`) |
| float → integer | exact: traps `conversion` unless the value is an integer that fits | rounds toward zero; traps `conversion` for NaN, infinities, or a result that doesn't fit | same width only (`f32 ↔ u32`/`i32`, `f64 ↔ u64`/`i64`) |
| integer → float | exact: traps `conversion` unless the float holds the value exactly | rounds to nearest, ties to even | (as above) |
| `f64 → f32` | exact: traps `conversion` unless the value is unchanged (NaN converts to NaN) | rounds to nearest, ties to even; overflow gives an infinity | not allowed |
| `f32 → f64` | always exact | not allowed | not allowed |
| choice → integer | exact, from the variant's ordinal (0, 1, 2…); a choice with no data only | not allowed | not allowed |
| integer → choice | the variant with that ordinal; traps `conversion` if there is none; a choice with no data only | not allowed | not allowed |

A number type (section 5.3) converts as its base does: it counts as an integer type in every row of the table, on either side. So `convert id to u32` is exact for a `node_id` whose base is `u32`, and `bitcast` goes between a number type and any integer or number type of its width.

Any other pair, including converting a type to itself, is `bad_conversion` at the keyword.

### 5.2 Literal types

An integer literal has no type of its own. It takes the type **expected** where it appears: the declared type it meets (as in section 5.1), or, as an argument of a built-in operation whose arguments must share one type (section 6), the type of the first argument that is not a literal. If every argument of such an operation is a literal, they take the type expected for the operation's result, when that is a type the operation accepts (so `let small: u8 = add(1, 2);` is legal). Otherwise the first argument's own default type (`i64` for an integer literal, `f64` for a float literal) is the shared type, and the other literals are checked against it: in `multiply(0.1, 255)` the shared type is `f64`, so `255` is `type_mismatch` ("write `255.0`"). When nothing gives a type at all, an integer literal is `i64`. **An operation whose arguments are all literals, or such operations, is itself untyped in the same way**: it takes the type expected where it appears and passes it down to its arguments. So in `print_i64(value: add(2, multiply(1.0, 4)))`, `multiply(1.0, 4)` is expected to be `i64`, and the error is at `1.0`. A float literal works the same way, defaulting to `f64`. The same goes for the two bounds of a `for` range, except that when both are untyped they count, and counts are `u64`: `for index in 0 until 4 do` counts in `u64`. When either has a `negate` in it, both are `i64`: `for offset in negate(2) until 3 do`. An argument counts as untyped when it is a literal, `negate` of a literal, or such an operation itself, however deeply nested, and the first argument's default type is that of its leftmost literal: in `less(2.5, add(2, 3))` the shared type is `f64`, so `add` is expected to be `f64` and the error is at `2`. When that default type is one the operation doesn't accept (`fused_multiply_add(2, 1.0, 1.0)`), argument 1 has that type, and the message names it: "must be a float, but this is `i64`".

- An integer literal expected as a float type, or a float literal expected as an integer type: `type_mismatch` at the literal. (`1.0` is a float; `1` is an integer.)
- An integer literal whose value doesn't fit its type: `literal_range` at the literal. Negative numbers are written `negate(5)`. **`negate` applied directly to an integer or float literal is itself a literal**, with the negative value: it takes its type like any literal, and its position is that of `negate`. So `let low: i8 = negate(128);` is legal, `let low: u8 = negate(1);` is `literal_range` at `negate`, and `negate(0)` is 0.
- A float literal is rounded to the nearest value of its type. If that is infinite: `literal_range`. The compilers write float literals into the C as their source text with a suffix (`f` for `f32`), so the C compiler does the rounding.

`none`, `fill(...)` and array literals also take their type from the expected type. A parameter's declared type is an expected type, so `file_open_read(path: array(255))` is a `type_mismatch`; so is an operation's argument (section 6). With no expected type at all: `no_type_context` at `none`, `fill` or `array`. With an expected type of the wrong kind (`none` where no optional is expected, `fill` or `array(1, 2)` where no array is expected): `type_mismatch` at it, saying what was expected.

### 5.3 Number types

A number type is an integer type of its own. It is declared as an item: `number node_id is u32`. Its values are those of its **base**, here `u32`, but it mixes with nothing: not its base, not another integer type, not another number type. So a node's number can't be added to a count by mistake, or passed where an edge's number is expected.

```motl
number node_id is u32

function next_node
  takes view current: node_id
  returns node_id
 return add(current, 1);
end function
```

- The base is an integer type, `i8` to `u64`. Anything else: `number_base` at it.
- `public number` makes it visible from other modules as `module.name`, as for a struct.
- Nothing widens to a number type, and a number type widens to nothing (section 5.1). Giving a `u32` where a `node_id` is declared, or the reverse, is `type_mismatch`.
- An integer literal takes a number type like any integer type, and must fit its base: `let first: node_id = 0;`.
- Every operation that takes the base takes the number type, with every argument of that number type (section 6): `add(current, 1)` is a `node_id`, and `less(current, last)` compares two. `expect_equal` takes two of them too.
- `convert`, `truncate` and `bitcast` go between a number type and the integer types, or another number type, by the integer rules (section 5.1).
- A number type whose base is unsigned indexes an array or slice, as its base does (section 7.3): `nodes at current`.
- A `for` range may count in a number type: `for current in first until last do`, both bounds of that type. A `match` takes one as it takes an integer.
- Printing goes through a conversion: `print_u64(value: convert current to u64)`.
- In C, a number type is its base type, and its values are its base's values.

### 5.4 Structs that hold slices

A struct may hold a slice, or a list (section 9.11). **A struct can never outlive what was passed into it by `view` or `edit`.** The `make` that builds one gives each slice field the way a call gives an argument: bare, passed into it by `view`, or with `edit`, passed into it by `edit`. A parser's state can be one value this way: the text, the tokens, the tree, and where it has reached. The error keys of this section call such a struct a **holder** (lexicon/core.txt: a struct that holds another value). What this section says of a slice field holds for a list field too, except where it says otherwise.

```motl
struct reader
 text: slice of u8
 edit tree: slice of node
 next: u64
end struct
```

- A struct's field may be a slice (section 7.3) or a list (section 9.11). A choice's variant may hold neither: `slice_position.type` for a slice, `slice_position.list` for a list.
- A slice field marked `edit` lets its elements change through the struct. A list field marked `edit` lets the list change through the struct: its elements set, added and cut off. A field says no other mode: fields aren't parameters, and a slice or list field without `edit` only reads. `edit` on a field that isn't a slice or a list is `mode_mismatch.field_edit`; `view` on a field is `view_outside_header`.
- A struct that holds a slice or a list is the type of a parameter, a `let` or a `mutable` only. It is never a result, a field, an element, an optional, a queue's, table's or list's value, or a constant's type: `slice_position.holder` at its name.
- It is made only as the value of a `let` or `mutable`: `mutable now: reader = make reader(text, edit tree, next: 0);`. A `make` of it anywhere else is `slice_position.make`. A `let` or `mutable` of it whose value isn't a `make` is `slice_position.holder_copy`: such a struct is never copied. It is passed on to `view` or `edit` parameters.
- In a `make`, a slice field takes what a `view` slice parameter takes: `place from lo until hi`, a slice by name, a whole array, or a string. An `edit` field takes what an `edit` slice parameter takes, written with `edit`, and the place must be changeable (a `mutable` or an `edit` parameter). Without `edit`: `mode_mismatch.field_missing`. Not a changeable place: `not_a_place.field`. A list field takes what a list parameter takes: a list by name, or a list field of a struct (section 9.11), with `edit` for an `edit` field.
- **A region's slice in one.** A slice taken from a region (section 9.6), or named from one, may go in a field, `edit` or not. So may a list (section 9.11), whose memory is a region's too. The struct belongs to the region then, as a named slice of it does: once the region is released or passed on with `sink`, using the struct is `handle_used_after_close.holder` at its name (section 11.3). It is made where the slice is visible, so in the block that took the memory or a block inside it, and it is never returned, stored or copied: it can't outlive the region's memory.
- **Its roots.** The root of what was passed into it by `view` is fixed while the struct is visible, as for a named slice (section 7.3): `not_assignable.holder_root`. The root of what was passed into it by `edit` is **lent** to the struct: from the `let` or `mutable` to the end of its block, naming the root at all is `exclusive_access.lent`. The struct is then the only way to it, as an `edit` parameter is the only way to the caller's place. A lent root is given to no other field of the same `make`: `exclusive_access.holder`.
- A slice field is never set, through any struct: `not_assignable.slice_field`. So `length(values: now.text)` is a bound of `now.text` (section 7.3). Neither is a list field: `not_assignable.list`.
- The elements of an `edit` field change through a struct held in a `mutable` or an `edit` parameter: `set now.tree at index to value;`, or `grow(edit tree: now.tree)`. A slice field without `edit` only reads: setting its elements, or passing it `edit`, is `not_assignable.holder_field`. A list field without `edit` only reads too: setting its elements, or passing it `edit`, to `list_add` or anything else, is `not_assignable.list_field`. A struct held in a `let`, or passed to a `view` parameter, only reads.
- A struct that holds a slice, passed `edit`, goes alone, as any `edit` argument does (section 7.2): `step(edit now, tree: now.tree)` is `exclusive_access`. A field of it that isn't a slice is copied, so `step(edit now, place: now.next)` is allowed. A slice field that isn't `edit`, or a slice of one, may go beside it too, with no mode: `put(edit now, bytes: now.text from first until last)`. The call can't change what that field views: the field is never set, and its root is fixed while the struct is visible. An `edit` field beside the whole struct still clashes. Two different fields of the struct, `edit` or not, may go to one call, each with its own mode, as for any struct (section 7.2): `lex(edit tokens: now.tokens, edit work: now.work, text: now.text)`.
- Why this is sound: what was passed into the struct by `view` or `edit` is named before it, in its block or an outer one, so it outlives the struct. The struct is never returned, stored or copied, so it can't outlive its block. What was passed into it by `edit` is reached only through the struct; what was passed into it by `view` never changes. So no slice in it ever sees memory that changed under it, or memory that is gone.
- In C, it is a struct whose slice fields are the slice structs of section 14.2: a pointer and a length, with a pointer to `const` unless the field is `edit`. A list field is a pointer to the list's own struct, to `const` unless the field is `edit` (section 14.2): the struct reaches the list in place, so a list grown through the struct is grown where it was named.

## 6. Operations

Every operation is a call. Arguments are evaluated left to right, every one of them, except in `and` and `or`: their second argument is evaluated only when the first doesn't decide the result (`false` for `and`, `true` for `or`). So `and(less(index, length(values)), equal(values at index, 0))` never indexes out of bounds.

The **operations** are `add`, `subtract`, `multiply`, `divide`, `divide_truncate`, `divide_floor`, `remainder`, `modulo`, `wrap_add`, `wrap_subtract`, `wrap_multiply`, `negate`, `bit_and`, `bit_or`, `bit_exclusive_or`, `bit_not`, `shift_left`, `shift_right`, `fused_multiply_add`, `equal`, `not_equal`, `less`, `less_or_equal`, `greater`, `greater_or_equal`, `and`, `or`, `not`, `square_root`, `sine`, `cosine`, `tangent`, `hyperbolic_tangent`, `exponential`, `logarithm`, `logarithm_10`, `power`, `floor`, `ceiling`, `round`, `absolute`, `minimum` and `maximum`. An operation takes its arguments in order, with no labels: `add(count, 1)`. Every other built-in labels its arguments with its parameters' names (section 8.1): `got` and `expected` for `expect_equal`, and for the rest the names in this table and in section 9. The compiler's table of built-ins is generated from these tables (`rust/tools/gen_builtins.py`).

| Built-in | Signature |
|---|---|
| `print` | `takes view text: string` |
| `print_i64` | `takes view value: i64` |
| `print_u64` | `takes view value: u64` |
| `print_bool` | `takes view value: bool` |
| `print_f32` | `takes view value: f32` |
| `print_f64` | `takes view value: f64` |
| `print_bytes` | `takes view bytes: slice of u8` |
| `exit` | `takes view code: i64` |
| `expect` | `takes view condition: bool` |
| `trap` | `takes view reason: string` |
| `length` | `takes view values: array returns u64` |
| `is_some` | `takes view value: optional returns bool` |
| `swap_elements` | `takes edit values: array, view first: u64, view second: u64` |
| `copy_bytes` | `takes edit destination: slice of u8, view position: u64, view source: slice of u8 returns u64 fails format_error` |
| `bytes_of` | `takes view text: string` |
| `fill` | `takes value` |
| `list_create` | `takes edit memory: region returns list of T` |
| `list_add` | `takes edit items: list of T, view value: T fails memory_error` |
| `list_length` | `takes view items: list of T returns u64` |
| `list_shorten` | `takes edit items: list of T, view length: u64` |

In this table, `string` is a string literal, `array` any array or slice, `optional` any optional, and `fill`'s `value` any value of the expected array's element type. `T` is a list's element type (section 9.11).

If an argument has a type the operation doesn't accept (`add(true, 1)`), the error is `type_mismatch` at that argument, and the call itself then has no type: it is accepted wherever it appears, so it causes no second error. That holds whatever the operation's result, so `print(text: less(array(1, 2), 3))` reports only the array, not a `bool` given to `print`. The same holds for a call to a function whose result type is unknown. A void operation, `expect_equal`, stays `void`, so as a statement it is never a thrown-away result. (A wrong argument count is different: the call keeps its declared result type, section 8.1.) **Only that call loses its type.** An argument that merely differs from the shared type (`add(small, big)` with `small: u8` and `big: u32`, or a float literal where the shared type is `i64`) is a `type_mismatch` at that argument, but the call keeps the shared type. So does an operation whose arguments are all untyped (section 5.2) when one of them fails: in `truncate multiply(fused_multiply_add(2, 1.0, 1.0), 3) to i64`, `fused_multiply_add` has no type, `multiply` is still `i64`, and the error reported is the `bad_conversion` at `truncate`, the smallest position.

In the table, `int` is any integer type, `sint` any signed integer type, `uint` any unsigned integer type, `float` `f32` or `f64`, and `num` any integer or float type. **All arguments of one call share one type** (after literals take it, section 5.2); widening does not apply between them. The shared type comes from the first argument that is not untyped and not a string. That argument is checked with the operation's expected type, when there is one the operation accepts; every other argument is then checked against the shared type. **An operation's argument is never without a context**: `none`, `fill(...)` or an array literal there is a `type_mismatch`, never `no_type_context`. As the argument that sets the shared type, its message names the operation's group (`less(none, count)`: "must be a number, but this is `none`"); as a later argument, it names the shared type (`less(count, none)`). If the argument that sets the shared type has no type, because of an error of its own, there is no shared type and the literals are not checked against anything. If it has a type the operation doesn't accept, the error is at that argument, whatever its position: in `divide(2, count)` with `count: i64`, it is argument 2. A mismatch is `type_mismatch` at the first argument whose type differs from the first argument's.

| Name | Arguments | Result | Traps |
|---|---|---|---|
| `add` `subtract` `multiply` | num, num | same | integers: `overflow` if the exact result does not fit |
| `negate` | sint or float | same | `overflow` for the minimum signed value |
| `divide` | float, float | same | none (IEEE: x/0 is an infinity or NaN) |
| `divide_truncate` `divide_floor` | int, int | same | `divide_by_zero`; `overflow` for the minimum signed value ÷ −1 |
| `remainder` `modulo` | int, int | same | `divide_by_zero` |
| `wrap_add` `wrap_subtract` `wrap_multiply` | int, int | same, reduced modulo 2^width | none |
| `bit_and` `bit_or` `bit_exclusive_or` | uint, uint | same | none |
| `bit_not` | uint | same | none |
| `shift_left` `shift_right` | uint, uint | same; `shift_left` drops the bits shifted out | `shift_range` if the shift is ≥ the type's width |
| `fused_multiply_add` | float, float, float | `a × b + c` with one rounding | none |
| `square_root` | float | same: the correctly rounded square root | none. Negative: NaN |
| `sine` `cosine` `tangent` `hyperbolic_tangent` | float, in radians | same | none |
| `exponential` `logarithm` `logarithm_10` | float | same: e to the power, the natural logarithm, the base-10 logarithm | none. A negative logarithm is NaN, and of 0 is −infinity |
| `power` | float, float | same: the first to the power of the second | none |
| `floor` `ceiling` `round` | float | same: the whole number below, above, or nearest (ties to even) | none |
| `absolute` | sint or float | same | `overflow` for the minimum signed value |
| `minimum` `maximum` | num, num | same: the smaller or larger | none |
| `equal` `not_equal` | num, num; or bool, bool; or choice, choice (same choice, with no data) | bool | none. Floats compare by IEEE |
| `less` `less_or_equal` `greater` `greater_or_equal` | num, num | bool | none |
| `and` `or` | bool, bool | bool | none |
| `not` | bool | bool | none |
| `length` | an array or slice | `u64` | none |
| `fill` | one value | the expected array type, every element that value | none |
| `bytes_of` | a string literal, or with `file:` a data file's path (section 12.5) | `array N of u8`, the string's UTF-8 bytes or the file's bytes | none. `bytes_of(text: "")` is `bad_array_size` at the string |
| `is_some` | an optional | bool | none |
| `swap_elements` | `edit` array or slice, `u64`, `u64` | void | `bounds` |
| `copy_bytes` | `edit slice of u8`, `u64` position, `slice of u8` | `u64` count copied, `fails format_error` | none |
| `print` | a string literal | void | `io` |
| `print_i64` `print_u64` | `i64` / `u64` | void | `io` |
| `print_bool` | bool | void | `io` |
| `print_f32` `print_f64` | `f32` / `f64` | void | `io` |
| `print_bytes` | `slice of u8` | void | `io` |
| `exit` | `i64` | ends the program | `exit_range` unless 0 ≤ code ≤ 255 |
| `expect` | bool | void | `expect` if false |
| `trap` | a string literal | ends the program | `trap`, always |
| `expect_equal` | int, int; or bool, bool (shared type) | void | `expect_equal` if they differ |
| `list_create` | `edit region` | an empty `list of T` (section 9.11) | none |
| `list_add` | `edit list of T`, `T` | void, `fails memory_error` | none |
| `list_length` | `list of T` | `u64` | none |
| `list_shorten` | `edit list of T`, `u64` | void | `bounds` if the length is more than the list's |

`remainder` gives the remainder with the sign of the dividend (`a − b × divide_truncate(a, b)`); `modulo` with the sign of the divisor (`a − b × divide_floor(a, b)`). For unsigned types `divide_truncate` and `divide_floor` agree, as do `remainder` and `modulo`. The minimum signed value `remainder` or `modulo` −1 is 0, with no trap.

`print_i64` and `print_u64` write decimal: an optional `-`, then digits, no leading zeros. `print_bool` writes `true` or `false`. No print operation adds a newline.

**The math operations.** `square_root`, `floor`, `ceiling`, `round`, `absolute`, `minimum` and `maximum` are exact: the result is the true one, rounded once if it must be. The others are not exactly rounded: they give what the platform's C library gives (`sin`, `cos`, `tan`, `tanh`, `exp`, `log`, `log10`, `pow` and their `f32` forms), and the interpreter calls the same library, so the two agree. `power`'s special cases are C's: `power(x, 0.0)` is 1 for every `x`, NaN included. For `minimum` and `maximum` on floats, a NaN argument gives NaN (the first one, if both are), and −0.0 is less than 0.0. `round` rounds a half to the even neighbor: `round(2.5)` is 2.0 and `round(3.5)` is 4.0.

**Printing floats.** `print_f64` writes the fewest significant digits, from 1 to 17, that read back as the same `f64`. `print_f32` does the same for `f32`, with 1 to 9 digits. With k digits, the digits are the value correctly rounded to k significant digits; the first k whose digits read back (rounding to nearest, ties to even) is used. With those digits as d.ddd × 10^e, the text is:

- NaN: `nan`. Infinities: `infinity` and `-infinity`.
- When −7 < e < 21: plain decimal. An optional `-`, the digits before the point (`0` if none), `.`, then the digits after it, or `0` if none: `1.0`, `0.5`, `-12.25`, `0.000001`, `100000000000000000000.0`. Zero is `0.0` or `-0.0`.
- Otherwise: an optional `-`, the first digit, then `.` and the other digits if there are any, `e`, and the exponent with `-` if it is negative: `1e21`, `1.5e-7`, `-2.5e300`.


**`trap(reason: "...")`** ends the program at once, as any trap does (section 10), and says why: `trap: trap at 12:2: the walk is full`. Its reason is a string literal, and nothing else: a name, even a constant's, is `type_mismatch` at it, as for `bytes_of`. The reason is written as its bytes, as `print` writes them. Use it where the program can't go on and no caller could do better: a write with no room, a state that can't happen. A `trap` call statement ends, as `exit` does (section 8.4), so it may close a handler, and nothing may follow it in its block.

**`bytes_of(file: "data/words.txt")`** is the other form of `bytes_of`: the bytes of a file of the package, read when the program is built (section 12.5). Its argument is labeled `file` instead of `text`, and is a string literal too. It may only be a constant's value, or part of one.

A string literal is the argument of `print`, `bytes_of` or `trap`, or stands for its UTF-8 bytes where a `slice of u8` is expected. That is an argument to a `view` parameter of type `slice of u8`: `print_bytes(bytes: "hi\n")`, `file_open_read(path: "notes.txt")`, or a function of the program's own. The bytes are a read-only slice, so a string given to an `edit` parameter is `not_a_place`. `""` is a slice of length 0. As an argument anywhere else: `type_mismatch` at the string (`type_mismatch.string_argument`). Anywhere else at all: `type_mismatch` at the string, with the string's own message (`type_mismatch.string`) rather than the place's, as in `match "one"`. A string is never an array: `bytes_of` makes one.

`fill(value: ...)`: the value takes the element type of the expected array, so `mutable buffer: array 512 of u8 = fill(value: 0);` and `mutable grid: array 8 of array 8 of bool = fill(value: fill(value: false));` work.

`copy_bytes(edit destination: buffer, position: start, source: bytes)` copies all of `source` into `destination` starting at `position` and returns the length of `source`. If `position` plus that length is more than the length of `destination`, it copies nothing and fails with `format_error.no_room`.

The runtime functions of section 9 are also built-ins, with the signatures given there.

## 7. Names, modules and modes

### 7.1 Names

- Each module has one namespace for its items (functions, structs, choices, constants) and its `use` names. Two items with the same name: `duplicate_function` at the second if both are functions, otherwise `duplicate_name` at the second.
- A parameter, local variable or `for` variable may not take a name that is visible where it is declared (section 7.1's next rule), nor the name of an item or `use` name of the module. Otherwise `shadowing` at the second declaration. Sibling blocks may reuse a name: the `then` and `else` blocks of an `if`, two arms of a `match`, or two loops one after the other may each declare `size`. A handler's `failure` is the one exception: it hides the `failure` of a handler around it (section 8.3).
- The names of the built-in operations and runtime functions, the built-in type names (`i8` … `u64`, `f32`, `f64`, `bool`, `str`, `file`, `file_table`, `listener`, `connection`, `region`, `audio`, `midi`, `midi_message`, `io_error`, `file_error`, `net_error`, `format_error`, `argument_error`, `memory_error`, `queue_error`, `input_error`, `audio_error`, `midi_error`, `path_kind`), and the words `loop until repeat foreach switch case select elif elsif elseif` are reserved. The last group is reserved so that habits from other languages get a clear message, and so that MotL can use them later. Declaring anything with a reserved name: `reserved_name`. Struct fields and choice variants are not names in this sense: they may be any identifier, reserved words included, except that two fields of one struct, or two variants of one choice, may not share a name (`duplicate_field`, `duplicate_variant`). They must still be made of words (section 7.5).
- A local is visible from the statement after its declaration to the end of its block. A `for` variable and a handler's `failure` are visible in their block. Using a name that is not visible: `unknown_name`.
- Items are visible everywhere in their module, before and after their definition. An item of another module is written `module.item`, where `module` is the last part of a `use` (section 12.2), and must be `public`: otherwise `not_public` at the item's name.
- Every parameter, local, `for` variable and handler's `failure` must be read at least once. Otherwise `unused_variable` at its declaration. Being assigned does not count as being read, except for an `edit` parameter: assigning it (as a whole or in part) passes a result back to the caller, so it counts as a use. `_ = name;` counts as a read; so does passing it as an argument in any mode.
- A `mutable` must change at least once after its declaration: be assigned (as a whole, or one of its elements or fields), passed as `edit` or `sink`, or (a handle) returned. Otherwise `var_never_assigned`. Use `let` instead. A slice that takes a region's memory and a list (section 9.11) are exempt: each must be a `mutable`, and each changes through its elements.
- Assigning to (any part of) a `let`, a `view` parameter, a constant, a `for` variable or `failure`: `not_assignable` at the path's first name.
- Setting a whole `edit` slice parameter, `set values to ...;`: `not_assignable` at its name. `edit` lets a slice's elements change, not which elements they are. A slice variable is the same (section 9.6).

`unused_variable` and `var_never_assigned` are checked when the function's body has been checked, in declaration order. If a declaration breaks both rules, report `unused_variable`.

### 7.2 Parameter modes

| Mode | In the signature | At the call | Meaning |
|---|---|---|---|
| view | `view name: T` | `name: value` | the callee only looks; it sees the value as it was at the call |
| edit | `edit name: T` | `edit name: place` | the callee may change the caller's place; exclusive for the call |
| sink | `sink name: T` | `sink name: variable` | the value moves to the callee. Handles only |

- Every parameter in a header says its mode, `view` included: `function area takes view width: i64, view height: i64`. A parameter without one is `mode_missing` at its name.
- A call writes only `edit` and `sink`, the modes that can change the caller's variable. An argument with no mode goes to a `view` parameter. `view` written in a call, or before a field of a `make`, is `view_outside_header` at the `view`.
- The mode written at the call must match the parameter's: otherwise `mode_mismatch` at the argument's `edit` or `sink` keyword if it has one, or at the start of its value if it has none.
- An `edit` argument must be a **place**: a `mutable`, an `edit` parameter, or an element or field of one, a field of an element included (`edit closed of walk at place`, section 7.3), or (for a slice parameter) a slice of one. Otherwise `not_a_place` at the start of the expression after `edit`.
- A `sink` argument must be a plain variable name of a handle type. Otherwise `not_a_place` at the start of the expression after `sink`. `sink` parameters must have a handle type: otherwise `mode_mismatch` at the parameter's name.
- **Places.** An argument that is a path names a **place**: its root variable (the first name of the path, or of the place after `of`), then its steps in the order they are taken, each a field's name, an index or a slice. `closed of walk at place` is the root `walk`, an index, then the field `closed`. Two places **overlap** when they have the same root and, step by step for as long as both have steps, the two steps are the same field's name, or each is an index or a slice. So one place is the other, or holds it: `room` and `room.tokens` overlap, so do `room.a` and `room.a.b`, `rows at i` and `rows at j` (two indexes are never told apart), `rows at 5` and `rows from 0 until 2`, and `walk` and `closed of walk at place`. Places that part at two different fields of one value don't: `room.tokens` and `room.work`, `room.a.b` and `room.a.c`, `closed of walk at i` and `open of walk at j`.
- **Exclusive access.** In one call, if the places of two arguments overlap and at least one of them is `edit` or `sink`, the error is `exclusive_access` at the later argument. A field lends only itself, so different fields of one variable may go to one call, each with its own mode: `lex(edit tokens: room.tokens, edit work: room.work)`, or `folder_list(path: now.paths from first until last, edit buffer: now.list)`. Two exceptions let overlapping places go together. A **copied part** is an argument with no mode that is a field or element of a variable (a path with `.` or `at` after its first name, and no `from`), whose type is not an array or a slice, and holds no slice. An array is never one: passed whole to a slice parameter, it is a slice of the array (section 7.3), not a copy. A copied part's value is copied before the call starts, so it takes no part: `refuse(edit now, place: now.next)` passes a copy of `now.next` and lets the call change `now`. And a struct's slice field that isn't `edit`, or a slice of one, with no mode, may go beside the struct (section 5.4). A `together` block (section 8.7) is checked as if its calls were one call, except that a `queue` may be passed `edit` to several of them: `exclusive_access.together`. `swap_elements(edit values: numbers, first: index, second: place)` swaps two elements of one array.
- **A view is a value.** The callee can't change a `view` parameter, and nothing else changes it while the call runs, so it sees the value the argument had when the call started. The C passes some views by pointer (section 14.2). Exclusive access is what makes that the same as a copy: no other argument that may change the place goes with it, in the call or in a `together` block. A copied part is the one place that may change, so the C copies it first. A `view` argument may be any value, a call's result or a `make` too.
- **Why no two arguments reach the same memory.** Places that don't overlap part at two different fields of one value, after the same steps. Two fields of a struct are different memory, as are their fields in turn. A slice field reaches memory outside the struct, and only a struct that holds a slice has one (section 5.4). What an `edit` field reaches was passed into it by `edit`: no other field of the struct reaches it (`exclusive_access.holder`), and no other name does while the struct is visible (`exclusive_access.lent`). A slice field that isn't `edit` is never passed `edit` (`not_assignable.holder_field`) and its elements are never set. So when one of two arguments may change what it reaches, the other reaches none of it. Indexes and slices are never told apart, as their values may be equal. The arguments are evaluated before the call starts (section 6), so a change the callee makes is seen by no argument of the same call.

### 7.3 Slices

- A slice is made only as an argument, as a slice field in a `make` (section 5.4), or as the value of a `let` (below), written `place from lo until hi` (half-open: `lo` up to but not including `hi`), where `place` is an array (any variable, parameter or constant), a slice parameter, or a list (section 9.11). Elsewhere: `slice_position` at the `from`. `lo` and `hi` are `u64` (narrower unsigned types widen). At run time `lo ≤ hi ≤ length(place)`, or `list_length(place)` for a list, or the program traps `bounds`.
- A slice parameter may also be passed on whole, by name, to another slice parameter. So may an array of the slice's element type: a variable, parameter, constant, or element or field of one, written without `from`. It is a slice of the whole array: `total(values: numbers)` is `total(values: numbers from 0 until length(values: numbers))`. For `edit`, the array must be a place, as for any `edit` argument.
- A slice argument has the type `slice of T`. Passed to a parameter that isn't a slice, it is `type_mismatch` at the argument, like any other wrong type (`print(text: buffer from 0 until 4)`: use `print_bytes`).
- For an `edit` slice parameter, the argument is `edit place from lo until hi` and the place must be changeable (a `mutable` or an `edit` parameter). Writing `set buffer at index to value;` inside the callee changes the caller's array.
- **Naming a slice.** A `let` may name a slice: `let window: slice of f32 = samples from 2 until 6;`. Its value is what a `view` parameter of type `slice of T` takes: `place from lo until hi`, a slice variable by name, a whole array of `T`, or for `slice of u8` a string (section 6). Anything else is `type_mismatch`, as for an argument. The name is a slice like a parameter: index it, loop over it, take its `length`, slice it again, and pass it on to a `view` parameter. It is a `let`, so its elements can't be set through it (`not_assignable`), and it can't be passed `edit` (`not_a_place`).
- **What a named slice reads can't change while it is visible.** The root of its value, the first name of `place`, is fixed from the `let` to the end of the `let`'s block: setting any part of the root, or passing it `edit`, is `not_assignable` at the root's name (`not_assignable.named_slice`). So the slice always holds what it held when it was named, whether the program reads the array through it or by its own name. A string or a constant never changes, and a slice of a slice is fixed through the first: the root of `window from 0 until 2` is `window`, and `samples` stays fixed while `window` is visible. To change the array, end the block first, or move the work with the slice into a function.
- A slice named from a slice that a region gave (section 9.6) belongs to that region too: once the region is released, using it is `handle_used_after_close.slice`.
- Indexing: `values at index` on an array, slice or list, where `index` is `u64` (narrower unsigned types widen, and so does a number type whose base is unsigned, section 5.3; a signed index is `type_mismatch`). Indexing anything else: `not_indexable` at the `at`.
- **A field of an element.** `FIELD of PLACE` is one field of the element `PLACE`, where `PLACE` ends in `at` and an index: `closed of walk at place`. `FIELD` is a field's name, or names joined by `.` for a field of a field: `line.first of rows at index`. It is read as a value and set as a target, so a program never copies a whole element to read or change one field: `set closed of walk at place to token;`. `PLACE` may index more than once, `first of grid at row at column`, but a field of an element can't be indexed again: to index it, name it first with `let`. Each name of `FIELD` must be a field of the struct before it, the element's type first: otherwise `unknown_field` at that name (`unknown_field.not_struct` when it isn't a struct). The index is the element's, so everything below holds for it as for `walk at place`: it is proven or handled, and its handler covers the field (`set closed of walk at place to token otherwise ... end otherwise`). Passed `edit`, it is a place (section 7.2): the callee may change that field of that element and nothing else, `bump(edit value: count of totals at index)`. Its root is the first name of `PLACE`, for exclusive access and for what may change. `sink` takes a variable's name only, so `sink` before it is `not_a_place`.
- **An index is proven or handled.** `values at index` is *proven* in range when one of these holds, where `values` is compared as written up to its `at`:
  1. `index` is an integer literal and `values` is an array longer than it.
  2. `index` is the variable of a `for index in lo until hi do` that holds the indexing, and `hi` is a **bound** of `values`:
     - `length(values: V)` with `V` written exactly as `values`;
     - when `values` is a list: `list_length(items: V)` with `V` written exactly as `values` (section 9.11);
     - when `values` is an array: an integer literal, or `length(values: V)` where `V` is an array, no larger than the length of `values`. An array's length is its size, so an index less than one array's length is in range in every array at least that long: `for index in 0 until length(values: flags) do` proves `totals at index` when `totals` has at least as many elements as `flags`;
     - `minimum(A, B)` where `A` or `B` is a bound of `values`: the minimum is at most each. `for index in 0 until minimum(count, length(values: samples)) do` proves `samples at index`, whatever `count` is. When neither is a bound, it proves nothing;
     - the name of a `let` declared `u64` whose value is a bound, with no handler: it is a bound wherever its value would be, as long as it is visible. `let size: u64 = minimum(count, length(values: samples));` then `for index in 0 until size do` proves `samples at index`. Neither can change: a `let` is never set, an array's length is its size, and a slice is never set (section 7.1). A `let` whose value is the name of such a `let` is a bound too. A `mutable` proves nothing, nor does any other value, such as `add(length(values: samples), 0)`.
  3. `index` is a value that can't change, and a condition known where the indexing is says `less(index, B)`, where `B` is a bound of `values`. A value that can't change is the plain name of a `let`, a `for` variable or a `view` parameter, or a constant (section 8.5) or a field of one, written the same way in the condition and the indexing: `place`, `layout.place` or `geometry.place`.

  **Known conditions.** A condition `C` is known true in the `then` block of `if C then`, and in the second argument of `and(C, ...)`. It is known false in the `else` block of `if C then`, in an `else_if` after it (its condition and its block), and in the second argument of `or(C, ...)`, which runs only when `C` is false. After an `if` where one branch reaches its end and every other branch ends (section 8.4), the statements after it, to the end of its block, know what that branch knows. An `if` with no `else` has an empty one, which reaches its end. So after a **guard**, `if not(less(index, length(values: samples))) then fail ...; end if`, `samples at index` is proven.

  **What a known condition says.** A true `less(index, B)` says that `index` is less than `B`. A true `and(C1, C2)` says what `C1` and `C2` each say when true, and a false `or(C1, C2)` what each says when false. `not(C)` says what `C` says when the opposite is known. Nothing else says anything: not a true `or`, a false `and`, or any other call. `if and(less(place, length(values: line)), less(index, length(values: input))) then` proves both indexes in its `then` block, and so does `if not(and(...)) then return; end if` after it.

  **A condition kept in a `let`.** The plain name of a `let` declared `bool`, with no handler, says what its value says: `let inside: bool = less(index, count);` then `if inside then` proves `samples at index` as `if less(index, count) then` would, when `count` is a bound of `samples`. The name stands for its value wherever a condition is read: in `if`, `else_if`, `not`, `and` and `or`, and after a guard, `if not(inside) then return; end if`. What the value says is worked out at the `let`. It still holds where the name is visible: a `let` is never set, and a condition says something only about an index that can't change (rule 3) and a bound that can't change (rule 2). A `mutable` bool says nothing, nor does a condition on a `mutable` index, wherever it is kept.

  No other fact counts, however true. An index that isn't proven must be the last index of the whole value of a `let`, `mutable`, `set`, `_ =` or `return`, or of a `set` target, with a handler: `let byte: u8 = bytes at place otherwise ... end otherwise`. A field of its element may follow it: `let first: u64 = first of lines at place otherwise ... end otherwise`. The handler runs when the index is not less than the length, and has no `failure` (`bad_else` at a `failure` in it). Anywhere else: `unproven_index` at the `at`. A proven index is still checked at run time; it can't fail, so it never traps. **A list is the one exception.** Its length goes down when `list_shorten` cuts it (section 9.11), so `list_length(items: V)` stays a bound after that, though the list is shorter now. An index it proved that is now past the end traps `bounds`. Adding never does this: a list only grows by `list_add`, so what was less than its length still is.

### 7.4 Handles

`file`, `file_table`, `listener`, `connection`, `region`, `queue of T`, `table of T`, `audio` and `midi` are move-only handles to OS resources: a file table is several open files (section 9.2), a region is memory (section 9.6), a queue carries messages between threads (section 9.7), a table finds values by key (section 9.10), `audio` is an audio device (section 9.8) and `midi` is MIDI input (section 9.9). They come only from runtime functions, or from user functions that return one.

- A handle is held only in a `mutable` declared with an initializer that is a call returning a handle (with its handler). Any other source, including another variable: `handle_copy` at the initializer. Assigning to a handle variable: `handle_copy` at the `to` of the `set`.
- A handle is used only as an `edit` argument, a `sink` argument, or as `return name;` in a function whose result is that handle type. Any other use (`_ = document;`, `let duplicate: file = document;`, passing it without a mode): `handle_copy` at the name.
- **It must be consumed exactly once on every path.** Consuming means passing it as `sink` or returning it. The rules, checked by walking the body (section 11.3):
  - Using a handle after it has been consumed: `handle_used_after_close` at the use.
  - Leaving the scope of a handle variable while it is live: `handle_not_closed`. The position is the statement that leaves the scope (a `return`, `fail`, `break` or `continue`) or the `end` that closes the variable's block.
  - The branches of an `if` or `match` that don't end (section 8.4) must leave every handle in the same state. Otherwise `handle_maybe_closed` at the `if` or `match` keyword. An `if` without `else` has an empty `else`.
  - The second argument of `and` or `or` may not run, so it must not close a handle: otherwise `handle_maybe_closed` at the `and` or `or`.
  - In a loop body, a handle declared outside the loop must have the same state at the end of the body, and at each `break` and `continue`, as at the start. Otherwise `handle_closed_in_loop` at the `end` of the body, or at the `break` or `continue`.
  - Using a slice taken from a region after the region has been consumed: `handle_used_after_close` at the slice's name (`handle_used_after_close.slice`).
  - A path that ends with a call to `exit` or `trap` needs no handle to be consumed.

### 7.5 Words

Every name a program declares is made of words. A name is split at each `_` into parts, and each part must be one of these:

- a number: only digits, as in `http_10`
- a word of a lexicon that applies (below)
- a word of the package's glossary (section 12.3)

Otherwise the error is `unknown_word` at the name, naming its first part that isn't a word.

This applies to the names of functions, structs, choices, constants, struct fields, choice variants, parameters, local variables (`let` and `mutable`), and `for` variables, and to module names and the package name (section 12). It doesn't apply to the names of built-ins, which belong to the language, nor to test descriptions, strings or comments.

**Lexicons.** A lexicon is a file `lexicon/NAME.txt` in the MotL repository. Its words are listed there with what each one means:

```
# comment
word: what it means
```

Each line is blank, a comment starting with `#`, or an entry: a word, `: `, and a definition of at least one character that doesn't start with a space. A word is a lowercase letter followed by lowercase letters and digits, 1 to 31 characters in all. Entries are sorted by word. A word with several meanings has one entry for each, on adjacent lines. **A word is in exactly one lexicon file, and every meaning it has is written there**, or in a package's glossary, which may add meanings but never removes one.

**Plurals.** A part that is a word followed by `s`, where the word has at least two letters, is a word too, with the same lexicon: `items`, `values`, `packets`. Other inflections (`indices`, `bodies`) are words only when they are listed. A lexicon file follows the source file rules of section 2.

**No synonyms.** A definition says what a word means in words of its own; it doesn't point at another word. So in the lexicon files, two kinds of definition are synonyms:

- a definition that is one word (a lowercase letter followed by lowercase letters and digits) that is a word of a lexicon file, or a plural of one by the rule above: `begin: start`
- a definition whose text is the same, byte for byte, as a definition of another word in a lexicon file: `hex: base sixteen` and `hexadecimal: base sixteen`

`tools/lexicon.py` refuses both. Keep one of the two words and use it everywhere. Only the plural rule makes an inflection a word here: `checked: tested` is a synonym only where `tested` is listed. An entry for a plural of a listed word (`comments`, where `comment` is listed) means what the word means, so it is left out of both checks: it isn't checked, and no definition is compared with its own. The word's entry is checked. A glossary follows the same rule (section 12.3).

`lexicon/core.txt` always applies. It holds the language's own words, such as the parts of the built-in names, and general programming words. The other files are domains, such as `net` or `audio`. `lexicon/compile.txt` holds the words of programs that read programs: compilers, formatters and their tools (`token` is in `parse`, `callee` and `statement` are in `compile`). A single file uses every lexicon. A package uses `core` and the lexicons listed in its `motl.toml` (section 12.1).

The compilers take the lexicons from these files when they are built, the way they take the Unicode tables (section 2.1). `tools/lexicon.py` checks the files.

**Which message.** The help depends on the part, `WORD`, that isn't a word. Take the first that applies:

1. `WORD` is in a lexicon that doesn't apply: `unknown_word.lexicon`, naming that lexicon.
2. `WORD` is one letter written two or more times, like `xx`: `unknown_word.repeated`.
3. In a single file: `unknown_word.file`.
4. In a package: `unknown_word.package`.

## 8. Statements and checking rules

### 8.1 Values and calls

- The arguments come in the parameters' order. An operation (section 6) takes them with no labels: `add(count, 1)`. Every other call labels each argument with the name of its parameter: `area(width: 3, height: 4)` for `function area takes view width: i64, view height: i64`. A built-in's labels are in sections 6 and 9.
- An argument that is just a variable's name, with or without `edit` or `sink`, needs no label when the name is the parameter's: `area(width, height: 4)`, `swap_elements(edit values, first: 0, second: 1)`. That is the stored form: `motlc fmt` leaves such labels out.
- The count must match: otherwise `wrong_arity` at the call's name, and the call still has its declared result type. Then, left to right, the labels. On an operation, any label is `wrong_label` at it (`wrong_label.operation`). On any other call, a label that isn't the name of the parameter in its place is `wrong_label` at the label, and an argument with no label that isn't the parameter's name is `wrong_label` at the argument (`wrong_label.missing`). Then each argument must have the parameter's type (with widening): otherwise `type_mismatch` at that argument.
- A `void` call used where a value is needed: `void_value` at the call's name.
- An expression statement that is a call must have a `void` result: `unused_result` at the call's name. A void operation stays void when an argument is wrong (section 6), so `expect_equal(got: level, expected: 1.5);` with `level` an `f64` is `type_mismatch` at `level`, not `unused_result`. Use `_ = call(...);` to discard a value. A call that can fail is discarded with a handler: `_ = call(...) otherwise ... end otherwise`. A handle can't be discarded at all; it is kept in a `mutable` and closed.
- `let` and `mutable` initializers, `set` values and `return` values must have the declared type (with widening): `type_mismatch` at the expression.
- `if` and `while` conditions must be `bool`: `type_mismatch` at the condition.
- `return;` in a function with a result type, or `return expr;` in one without: `type_mismatch` at `return`.
- **Fixed text.** A function may return `slice of u8` when every `return` gives text that never changes and is never gone: a string, `return "kick";`, a constant of type `array N of u8` or a field of one, `return greeting;`, or a call to another such function. So the word for a value is one function: `function kind_word takes view kind: node_kind returns slice of u8`. Any other value, or a `return` with a handler, is `slice_position.result` at the value. The result is a slice as a `let`'s is: pass it on, name it with `let`, give it to a struct's field that isn't `edit`. No other slice type is a result: `returns slice of f32` is `slice_position.type`. In C it is the slice struct of section 14.2, pointing at the string's or the constant's static bytes.
- A call on names that aren't a function or a module's function, like `point.east(value: 1)` for a local `point`: `not_callable` at the `(`.
- A path's first name is resolved as: a local or parameter; else a constant of this module; else a `use` name (then `.item` names an item of that module, which may be followed by `.variant` for a choice); else a choice of this module (then `.variant`). Then each `.field`, and each name before `of` (section 7.3), must name a field of the struct value (`unknown_field`), each `at` must index an array or slice (`not_indexable`), and a choice's `.variant` must exist (`unknown_variant`).
- A choice value is written `color.red` (or `module.color.red`). A variant that carries data is a value only through `make` (section 8.2): named alone outside a `when`, it is `variant_data` at the variant's name (`variant_data.missing`).

### 8.2 Struct and array literals

- `make` and a struct's name (`point` or `module.point`), then fields in parentheses, is a **struct literal**: its labels are field names. As for a call, a value that is just a variable named like its field needs no label: `make point(east, north: 2)`. Any other value with no label: `wrong_label` at it (`wrong_label.field`). A name that is a built-in type other than the built-in struct `midi_message`, or a choice (`make bool(value: 1)`, `make color(red: 1)`): `unknown_type` at the name, as `unknown_type.not_struct`. `make` before any other name: `make_not_struct` at `make`. A struct's name called without `make`: `struct_needs_make` at the name.
- `make` and a variant that carries data (`sound.kick` or `module.sound.kick`), then fields in parentheses, is a **variant literal**: `make sound.kick(pitch: 50.0, decay: 0.3)`. It follows every rule of a struct literal, with the variant's fields, and its value has the choice's type. `make` before a variant that carries no data: `variant_data` at the variant's name (`variant_data.none`); such a variant is written `sound.rest`, also in a choice with data.
- A struct literal gives every field exactly once, in declaration order: `make point(east: 1, north: 2)`. A field the struct doesn't have: `unknown_field`. A field given twice: `duplicate_field`. A field written with `edit` or `sink`: `mode_mismatch` at that keyword. A missing field: `missing_field` at the `)`. Fields out of order: `field_order` at the first field that a later field in the literal is declared before. Only the struct's own fields count, each at its first appearance: an unknown or repeated field is ignored for the order, and a missing field is `missing_field`, not `field_order` (`make point(north: 2)` is missing `east`; it is not out of order).
- An array literal `array(first, second, third)` has the expected array type, which must exist (`no_type_context` at `array`), and exactly N elements (`array_length` at `array`). Its elements are values, not arguments, so they have no labels.
- Equality (`equal`, `not_equal`) is not defined on arrays, structs, optionals or choices with data: `type_mismatch` at the argument.

### 8.3 Optionals and error unions

- `some value` has the expected optional type `optional T`; with no expected type, it is `optional T` where T is the value's type. `none` needs an expected type.
- A function declared `fails E` returns either its result or an error, a variant of the choice E. In its body, `fail value;` returns the error, which must be of type E. E may be a choice with data: `fail make parse_error.bad_byte(position: index);`. `fail` in a function without `fails`: `type_mismatch` at `fail`.
- **Every call to a function that fails must be handled where it is made**, by a handler on the statement that contains it, and it must be the whole value of a `let`, `mutable`, `set`, `_ =` or `return` (`let value: T = call(...) otherwise ... end otherwise`, `set total to call(...) otherwise fail;`, `return call(...) otherwise fail;`) or the whole statement (`call(...) otherwise ... end otherwise`). A failing call anywhere else, or with no handler: `unhandled_error` at the call's name.
- A `set` has one handler. When nothing proves its target's last index in range (section 7.3), the handler is that index's, and the value has none: a failing call that is the whole value is then `unhandled_error` at its name (`unhandled_error.set_index`). Otherwise the handler is the value's, by the same rules as on a `let`. The target is evaluated first, then the value; when the handler runs, nothing is set.
- Inside a handler, the keyword `failure` is the error value, of type E. In a handler inside another handler, `failure` is the inner one's; to use the outer one there, name it first: `let outer: E = failure;`. `failure` outside every handler: `syntax_error`.
- `otherwise fail;` fails with the same error, in a function that `fails` the same choice. It is the stored form of a handler whose only statement is `fail failure;`.
- An optional is unwrapped the same way: `let value: T = maybe otherwise ... end otherwise`, or `set value to maybe otherwise ... end otherwise`. `maybe` is any expression of type `optional T`. Its handler has no `failure`: using it there is `bad_else` at it.
- The handler **must end** (section 8.4): leave by `return`, `fail`, `break`, `continue`, `exit` or `trap`. Otherwise `else_not_ending` at its `end`.
- **A dropped write says so.** A handler on a `set` whose block is only `return;` is `silent_handler` at the `return`. That holds for every handler a `set` has: its index's, a failing call's (`failure`) and an optional's. Comments are not statements, so a block of comments and `return;` is still only `return;`. `return` with a value, `fail`, `trap` or any other statement before the `return` is not silent. Handlers on `let`, `mutable`, `_ =`, a call statement and `return` are not checked: they write nothing.
- A handler on a value that neither fails nor is optional: `bad_else` at `otherwise`.

### 8.4 Flow

- A statement **ends** if it is `return`, `fail`, `break`, `continue`, or a call statement of `exit` or `trap` with no handler; an `if` with an `else` where both branches end; or a `match` where every arm (and the `else` arm, if any) ends. A block ends if its last statement does. `while` and `for` never end.
- A statement directly after a statement that ends, in the same block, is `unreachable_code` at that statement.
- A function with a result type whose body does not end: `missing_return` at the function's `end`. (Ending by `break` or `continue` outside a loop can't happen, see below.)
- `break` and `continue` outside a loop: `break_outside` at the keyword. They act on the innermost `while` or `for`.
- `for name in lo until hi do`: `lo` and `hi` share one integer type (as an operation's arguments do; two literals count in `u64`, section 5.2), evaluated once, before the loop. `name` is a read-only variable of that type that takes `lo`, `lo + 1`, … up to but not including `hi`. If `hi ≤ lo` the body never runs.
- `for name in values do`: `values` is an array or slice, evaluated once, before the loop. `name` is a read-only variable of its element type that takes each element in turn, from the first. An element changed in the loop before the loop reaches it is seen changed. Anything but an array or slice: `type_mismatch` at `values`.
- `match value`: the value is an integer or a choice.
  - For a choice, every variant must appear in at most one arm: a repeated one is `duplicate_arm`. An `else` after the arms catches every variant no arm lists. With no `else`, every variant must appear: a missing one is `missing_arm` at the `match`'s `end`. An `else` must catch at least one variant: when every variant has its arm, it is `match_else` at that `else` (`match_else.enum`).
  - For an integer, arm values are integer literals (or `negate` of one) of the value's type, each at most once (`duplicate_arm`), and the `else` arm is required: `match_else` at the `end` if it is missing.
  - Arm values must be constants of the value's type: a choice variant (`color.red`) or an integer literal. Anything else: `type_mismatch`. A variant that carries data is named in a `when` without `make`.
  - `when sound.kick as drum then` names the variant's data `drum` in the arm's statements: a read-only copy, used through its fields (`drum.pitch`). `as` goes on an arm whose one value is a variant that carries data: on an arm with several values, on a variant with no data, or in a match on an integer, it is `arm_binding` at the name. The name follows the rules of a local's name (`reserved_name`, `unknown_word`, `shadowing`) and `unused_variable`; `set` on it is `not_assignable`.

### 8.5 Constants

`constant name: T = value;` at module level. The value is a literal: an integer, float, `true`/`false`, a choice variant, `negate` of a numeric literal, `bytes_of(text: "...")`, `bytes_of(file: "...")` (section 12.5), or an array, struct or variant literal made of these. Anything else, including another constant's name: `not_constant` at the first part of the value that isn't. Constants are read-only values; indexing and field access work on them.

A constant's type may leave out an array's length, `array of T`, when the value is `array(...)`, `bytes_of(text: "...")` or `bytes_of(file: "...")`: the length is the number of elements or of bytes. `constant greeting: array of u8 = bytes_of(text: "hi\n");` is `array 3 of u8`. With any other value: `bad_array_size` at the `of`. Outside a constant's type, an array type with no length is `bad_array_size` at the `of`.

### 8.6 Real-time functions

`realtime function name ...` declares a **real-time** function: one that may run on an audio thread, which must never wait for the system. Its body may call only real-time functions:

- a user function declared `realtime`;
- a built-in of section 6, except the ones that print, exit or take memory: `print`, `print_i64`, `print_u64`, `print_bool`, `print_f32`, `print_f64`, `print_bytes`, `exit`, `list_create` and `list_add`;
- one of the **real-time runtime functions**: `clock_monotonic_nanoseconds`, `format_u64`, `queue_send`, `queue_receive`, `audio_write`, `audio_late_blocks` and `midi_receive`.

Any other call in its body: `not_realtime` at the call's name. A real-time function never recurses (section 8.8). A `together` block in its body (section 8.7): `not_realtime` at `together` (`not_realtime.together`). A real-time function may loop, fail, handle failures and trap like any function, `trap(reason: ...)` included; it only can't take memory, open or close anything, print, read input, sleep or exit. So it may read a list, set its elements and cut it with `list_shorten`, but not add to it. `audio_write` waits while the device has no room (section 9.8). That wait is for the device's clock, which is how an audio thread keeps time, so it is the one wait a real-time function may make. Anything may call a real-time function. `public` goes before `realtime`: `public realtime function`.

### 8.7 Threads

A `together` block runs calls at the same time, each on its own thread, and ends when all of them have returned:

```motl
together
 play(edit device: speakers,
   edit notes, edit lines);
 steer(edit notes);
end together
```

- Each statement in the block is a call of a user function that has no result type and no `fails`. A call of a built-in: `together_call` at its name (`together_call.builtin`). A function with a result type or `fails`: `together_call` at its name (`together_call.result`). Anything else in the block, a handler included, is a syntax error.
- The arguments of every call are evaluated first, in source order, on the current thread. Then each call starts on a new thread, and the current thread waits until every call has returned. The statement after the block runs only then.
- Exclusive access (section 7.2) holds across the block's calls as if they were one call, so no two threads share memory that either may change. The one exception is a `queue`: several calls may take the same queue `edit`. Any other place passed `edit` or `sink` to one call, and a place that overlaps it (section 7.2) passed to another: `exclusive_access` at the later argument (`exclusive_access.together`). So different fields of one variable may go to different threads: one call may take `edit values: pair.left` while another takes `edit values: pair.right`. Two fields of a struct are different memory in C too, so two threads may change them at once. A `let` argument is a copy, so any number of calls may take it, and a copied part (section 7.2) may go to one call while another takes its variable `edit`.
- A list (section 9.11), or a struct with an `edit` list field, is never passed `edit` to a call in the block: `together_call.list` at the argument's `edit`. A list grows by taking memory from its region, which no call names, and two threads must never take from one region at once. A list may go to a thread without `edit`, to read.
- Threads share nothing else. A queue (section 9.7) is how they pass values to each other while they run.
- A call in the block may run its own `together`. `together` in a realtime function: `not_realtime` (section 8.6).
- Text printed by different threads goes to stdout in an order that isn't specified, but each `print` call's text stays whole.
- A trap on any thread ends the whole program as section 10 says. `exit` on any thread ends it too. If the system can't start a thread, the program traps with `thread`.
- Each thread's stack is checked against the same budget as `main` (section 15.1).

### 8.8 Recursion

A function may call itself, directly or through other functions, only if its header says how deep it may go: `recurses` and a number, after `takes`, `returns` and `fails`.

```motl
function walk
  takes view nodes: slice of node,
  view place: u64 returns u64
  recurses 200
```

- A **cycle** is a set of functions that each can reach all the others through calls, and a function that calls itself is a cycle on its own. A call from F to G is part of a cycle when G can reach F.
- Every function in a cycle says `recurses`. A call that is part of a cycle, made by a function that doesn't: `recursion` (section 10).
- A function that says `recurses` but is in no cycle: `recursion` at `recurses` (`recursion.unneeded`). The clause says something true, or it isn't there.
- The number is an `INT` from 1 to 10000. Otherwise `bad_depth` at it.
- The number may be a constant's name instead: `recurses statement_depth`, after `constant statement_depth: u64 = 1_601;`. It names a constant of the same module (section 8.5), of an integer type, whose value is from 1 to 10000. Each function of a cycle still says `recurses`, so a cycle of many functions names its limit once and each function names the constant. A name that isn't a constant of the module is `bad_depth.name`; a constant of another type, `bad_depth.type`; a value out of range, `bad_depth.constant`; each at the name.
- A `realtime` function may not say `recurses` (`not_realtime.recurses` at `recurses`). Real-time code has a fixed cost per block, and a trap on the audio thread stops the sound.
- **Depth.** Each call of a function in a cycle runs at a depth. A call from outside the cycle, or from a test or `together`, is at depth 1. A call from a function of the cycle to a function of the same cycle is one deeper than the caller. A call deeper than the callee's number traps with `depth`, before any of its statements run. So `recurses 200` lets 200 calls of the cycle be active at once, one inside another, and the 201st traps.
- Depth is counted per cycle, not per function: in a cycle of `read_value` and `read_list`, each call of either one is one level. When the functions of a cycle say different numbers, each call is checked against its own callee's.
- The stack stays measured: a cycle takes at most its largest number times its largest frame (section 15.1).

## 9. Runtime functions

The runtime is all the program sees of the OS. Each function below is a built-in with the signature shown, as section 4.2 writes it. Its labels are its parameters' names: `file_read(edit handle: document, edit buffer: bytes)`. Bytes and samples are passed as slices; no function keeps a slice after the call. Every socket gets `SO_NOSIGPIPE`.

### 9.1 Standard input and output

| Function | Signature |
|---|---|
| `write_standard_output` | `takes view bytes: slice of u8 returns u64 fails io_error` — writes directly, after flushing the print buffer |
| `read_standard_input` | `takes edit buffer: slice of u8, view timeout_milliseconds: u32 returns u64 fails input_error` — reads what is waiting on standard input, at most `length(values: buffer)` bytes, waiting at most `timeout_milliseconds` for the first (0: no limit); returns the count, 0 at the end of the input |
| `print_error` | `takes view text: slice of u8` — writes `text` to standard error now, after flushing the print buffer |

`read_standard_input` writes the bytes it reads at the start of `buffer`, and leaves the rest of it as it was. With nothing to read in time, it fails with `timed_out` and reads nothing. A line typed at a terminal arrives whole, newline included; from a pipe, the bytes come as they were written, so a line may arrive in pieces. It doesn't flush the print buffer.

`print_error` is for messages about the run, apart from its output: a compiler prints C on standard output and its errors here. A string literal stands for its bytes (section 6), so `print_error(text: "no file\n")` and `print_error(text: path)` both work. Like `print`, it adds no newline, and it traps `io` if it can't write. It isn't buffered: standard output is flushed first, then `text` is written whole, so the two keep their order on a terminal.

### 9.2 Files

| Function | Signature |
|---|---|
| `file_open_read` | `takes view path: slice of u8 returns file fails file_error` |
| `file_create` | `takes view path: slice of u8 returns file fails file_error` — fails with `already_exists` if the file exists |
| `file_read` | `takes edit handle: file, edit buffer: slice of u8 returns u64 fails file_error` — count read; 0 at the end of the file |
| `file_write` | `takes edit handle: file, view bytes: slice of u8 returns u64 fails file_error` — count written |
| `file_open_under` | `takes view root: slice of u8, view path: slice of u8 returns file fails file_error` — opens a regular file inside the directory `root`, by the rules below |
| `file_size` | `takes edit handle: file returns u64 fails file_error` — the file's size in bytes at the time of the call |
| `file_close` | `takes sink handle: file fails file_error` |
| `file_remove` | `takes view path: slice of u8 fails file_error` — removes the file at `path`, by the rules below |
| `folder_list` | `takes view path: slice of u8, edit buffer: slice of u8 returns u64 fails file_error` — writes the names in the folder `path` to the start of `buffer`, sorted, each followed by a zero byte; returns the count of bytes written |
| `path_kind_of` | `takes view path: slice of u8 returns path_kind fails file_error` — what is at `path`: a file, a folder, or nothing, by the rules below |

Paths are relative to the current directory or absolute. A path that is empty, longer than 1023 bytes, or contains a zero byte fails with `bad_path`.

`file_remove(path)` removes the directory entry `path`, so the name is gone. It removes a file, or a symbolic link itself, never what the link points to. A directory fails with `is_directory`, and nothing is removed. A name that isn't there fails with `not_found`, and a name below something that isn't a directory with `not_directory`. A file that is open stays readable and writable through its handle until it is closed: the program that made a file can remove it when a later step fails, before or after closing it.

`folder_list(path, edit buffer)` lists a folder, so a program can find its files without a shell, as a compiler finds a package's modules. What it gives never depends on the disk's own order:

- `path` follows the path rules above. A name that isn't there fails with `not_found`, and one that isn't a folder with `not_directory`. A link to a folder lists the folder.
- Every entry but `.` and `..` is listed: files, folders, links and anything else, by name only.
- The names are sorted by their bytes, as `memcmp` orders them: a name that is the start of another comes first. So `B` comes before `a`, and `a` before `a.txt`.
- Each name is followed by a zero byte, which no name can hold. The count is every name's bytes plus one each, so an empty folder gives 0.
- When the names don't fit in `buffer`, it fails with `no_room`, and `buffer` stays as it was. A larger buffer from a region (section 9.6) can try again.

`path_kind_of(path)` says what is at a path, so a program can take a file or a folder, as a compiler takes a file or a package. Its result is `path_kind`, a built-in choice: `file`, `folder`, `missing`, in that order.

- `path` follows the path rules above.
- A link is followed: a link to a folder is `folder`, a link to nothing is `missing`.
- `folder` is a directory. `file` is anything else that is there: a regular file, and also a FIFO, socket or device, which reading may treat differently.
- `missing` when nothing is there: no such name (ENOENT), or a name before the last that isn't a folder (ENOTDIR), so nothing could be.
- A path that can't be looked at fails: a folder on the way that may not be searched is `permission_denied`, a link that loops or anything else unexpected is `unexpected`, and so on by the table of section 9.4. It never answers `missing` for a path it couldn't look at.

**File tables.** A `file_table` is one handle that holds several open files, so a program can keep as many open as it needs, such as a mix and each of its stems, written a block at a time. It is made with a capacity, opens each file into the next numbered place, from 0, and reads or writes a file by its place's number. Giving it up with `sink` closes every file it holds. `file_table` is a handle (section 7): made once, closed once, never copied. The files in it are not handles of their own.

| Function | Signature |
|---|---|
| `file_table_create` | `takes view capacity: u64 returns file_table fails memory_error` — a table with room for `capacity` open files, holding none |
| `file_table_create_file` | `takes edit files: file_table, view path: slice of u8 returns u64 fails file_error` — creates a file as `file_create` does and holds it in the next place; returns the place |
| `file_table_open_read` | `takes edit files: file_table, view path: slice of u8 returns u64 fails file_error` — opens a file as `file_open_read` does and holds it in the next place; returns the place |
| `file_table_write` | `takes edit files: file_table, view place: u64, view bytes: slice of u8 returns u64 fails file_error` — writes to the file in `place`, as `file_write` does |
| `file_table_read` | `takes edit files: file_table, view place: u64, edit buffer: slice of u8 returns u64 fails file_error` — reads from the file in `place`, as `file_read` does |
| `file_table_close` | `takes sink files: file_table fails file_error` — closes every file the table holds, then the table |

- `capacity` is from 1 to 65536; otherwise `file_table_create` fails with `no_room`. It fails with `no_memory` if the system won't give the table's memory.
- The places are numbered from 0, in the order the files were opened: the first file opened is in place 0, the next in place 1. A file that fails to open takes no place. When the table already holds `capacity` files, opening another fails with `too_many_open`, and nothing is opened or created.
- `file_table_write` and `file_table_read` on a place that holds no file, `place` not less than the number of files opened, trap `bounds`. A place is an index into the table.
- `file_table_close` closes the files in place order, then gives back the table's memory. It closes every file whatever fails, and the handle is closed either way. It fails with the first error a file's close gave.

`file_open_under(root, path)` never leaves `root`, and what it opens doesn't depend on the volume:

- `root` is opened as a directory by the path rules above. A `root` that isn't a directory fails with `not_directory`.
- `path` is one or more names joined by single `/`. It is relative: no leading or trailing `/`, no empty name, and no name `.` or `..`. Otherwise `bad_path`. Each name is 1 to 255 bytes.
- Each name must equal an entry of its directory **byte for byte**. On a volume that ignores case or Unicode normalization, `INDEX.HTML` does not open `index.html`. No exact match: `not_found`.
- No name may be a symbolic link: `is_link`. Every name but the last must be a directory: `not_directory`.
- The last name must be a regular file. A directory fails with `is_directory`; anything else (a FIFO, socket or device) fails with `not_regular`, without being opened.

### 9.3 Sockets and time

| Function | Signature |
|---|---|
| `tcp_listen` | `takes view address: array 4 of u8, view port: u16, view backlog: u32 returns listener fails net_error` — IPv4, with `SO_REUSEADDR` |
| `tcp_accept` | `takes edit server: listener returns connection fails net_error` |
| `connection_read` | `takes edit peer: connection, edit buffer: slice of u8, view timeout_milliseconds: u32 returns u64 fails net_error` — 0 when the peer closed |
| `connection_write` | `takes edit peer: connection, view bytes: slice of u8, view timeout_milliseconds: u32 returns u64 fails net_error` |
| `connection_close` | `takes sink peer: connection, view linger_milliseconds: u32 fails net_error` — ends the connection without a reset, as below |
| `connection_abort` | `takes sink peer: connection` — resets the connection now; anything unsent or unread is dropped |
| `listener_close` | `takes sink server: listener fails net_error` |
| `clock_monotonic_nanoseconds` | `returns u64` — nanoseconds from a monotonic clock |
| `sleep_milliseconds` | `takes view milliseconds: u32` |
| `format_u64` | `takes edit buffer: slice of u8, view position: u64, view value: u64 returns u64 fails format_error` — writes the decimal digits at `position`, returns the count |

A timeout of 0 means wait without limit.

`connection_close(sink peer, linger_milliseconds: limit)` sends the end of data after everything already written, then reads and drops what the peer sends until the peer closes its side, waiting at most `linger_milliseconds` in all. Then it closes the socket. Because nothing the peer sent is left unread, the close never turns into a reset that could destroy the reply. If the peer hasn't closed by the time limit, it fails with `timed_out`; if the peer reset the connection, `connection_reset`. The socket is closed in every case. Use `connection_abort` for a peer you are giving up on, such as one that timed out: it doesn't wait.

### 9.4 Error choices

The variants, in ordinal order, and the errno values each maps from. Any other errno becomes `unexpected`.

| Choice | Variants |
|---|---|
| `io_error` | `broken_pipe` (EPIPE), `no_space` (ENOSPC, EDQUOT), `io` (EIO), `unexpected` |
| `file_error` | `not_found` (ENOENT), `permission_denied` (EACCES, EPERM), `already_exists` (EEXIST), `is_directory` (EISDIR), `not_directory` (ENOTDIR), `no_space` (ENOSPC, EDQUOT), `too_many_open` (EMFILE, ENFILE, and a full file table), `bad_path` (ENAMETOOLONG, and the checks above), `is_link` (`file_open_under` only), `not_regular` (`file_open_under` only), `no_room` (`folder_list` only), `io` (EIO), `unexpected` |
| `net_error` | `address_in_use` (EADDRINUSE), `address_unavailable` (EADDRNOTAVAIL), `permission_denied` (EACCES, EPERM), `connection_reset` (ECONNRESET, EPIPE, ECONNABORTED), `timed_out` (a timeout, ETIMEDOUT, EAGAIN, EWOULDBLOCK), `too_many_open` (EMFILE, ENFILE), `unexpected` |
| `format_error` | `no_room` |
| `argument_error` | `missing`, `no_room` |
| `memory_error` | `no_memory` (the system gives no memory), `no_room` (sections 9.2, 9.6 and 9.7) |
| `queue_error` | `full` |
| `input_error` | `timed_out` (a timeout), `io` (EIO), `unexpected` |
| `audio_error` | `no_device`, `bad_format`, `bad_block`, `disconnected`, `cannot_write`, `unexpected` (section 9.8) |
| `midi_error` | `bad_name`, `unavailable`, `unexpected` (section 9.9) |

`EINTR` is retried inside the runtime, never returned.

### 9.5 Arguments

| Function | Signature |
|---|---|
| `argument_count` | `returns u64` — how many arguments the program was started with, not counting its own name |
| `argument_length` | `takes view index: u64 returns u64 fails argument_error` — the length in bytes of argument `index`, counted from 0 |
| `argument_copy` | `takes view index: u64, edit buffer: slice of u8 returns u64 fails argument_error` — copies argument `index`, counted from 0, to the start of `buffer`, and returns its length in bytes |

`argument_length` and `argument_copy` fail with `missing` when `index` is not less than `argument_count()`. `argument_copy` fails with `no_room` when the argument is longer than `buffer`; then it copies nothing. So a program can ask an argument's length first and take just that much from a region (section 9.6). An argument's bytes are the bytes the program was given, which need not be UTF-8. A test build (section 13) has no arguments.

### 9.6 Regions

A **region** is memory reserved while the program runs, for data whose size is known only then, such as the samples of a WAV file. It grows as it is taken from, a block at a time. `region` is a handle (section 7): made once, released once, never copied.

| Function | Signature |
|---|---|
| `region_create` | `takes view bytes: u64 returns region fails memory_error` — reserves a first block of `bytes` bytes; fails with `no_memory` if the system won't give them |
| `region_take` | `takes edit memory: region, view count: u64 returns slice of T fails memory_error` — `count` elements of type T from the region, every one zero; when they don't fit, it takes another block from the system, and fails with `no_room` if the system won't give it |
| `region_release` | `takes sink memory: region` — gives every block back |

`region_take` gives a slice, and a slice from a region is held by a `mutable` declared with its type: `mutable samples: slice of f32 = region_take(edit memory, count: frames) otherwise ... end otherwise`. The declared type gives T, any value type. That is the only place `region_take` may appear: anywhere else it is `slice_position` at its name (`slice_position.take`). A `mutable` declared `slice of T` with any other value is `slice_position` at `slice`, as before.

Such a variable does what a slice parameter does: index it, `set` its elements, loop over it with `for`, take its `length`, take a slice of it with `from ... until`, and pass it on as a slice, `edit` to change its elements. It is never copied, returned or stored: `set samples to ...` is `not_assignable` at `samples` (`not_assignable.slice`). A `let` may name a slice of it (section 7.3). Every element starts at zero: integers 0, floats `0.0`, `false`, `none`, a choice's first variant with its data zero, and so on inside arrays and structs.

Its memory belongs to the region. Once the region is released (or passed on with `sink`), using a slice taken from it is `handle_used_after_close` at the slice's name (`handle_used_after_close.slice`), by the handle walk (section 11.3), and so is using a struct that holds one (`handle_used_after_close.holder`, section 5.4). A call that passes the region on with `sink` can't also be given such a slice or struct, before or after it: the callee could release the region, then use them. Memory is taken in order and never given back on its own: the whole region is released at once. A path that ends in `exit` or `trap` releases nothing.

**How a region grows.** The runtime aligns each take to 16 bytes from the start of the region's newest block, and takes `count` times the element's size in C from there. When that doesn't fit in what is left of the block, the take gets a new block from the system, as big as the first block or as the take, whichever is bigger, and starts it. The rest of the old block is never used, and nothing taken moves: a slice taken earlier stays as it was. So `region_create`'s `bytes` is where the region starts, not a limit: a good guess is one block, and a poor one only more blocks. A take of no bytes takes nothing and always succeeds.

A region never holds more than 2^40 bytes (1 TiB) in all, counting every block. `region_create` with more fails with `no_memory`. A take fails with `no_room`, and takes nothing, when `count` times the element's size doesn't fit in a `u64`, when its new block would take the region past 1 TiB, or when the system won't give the block.

### 9.7 Queues

A **queue** carries messages of one value type between threads. It holds at most a fixed number of them. Any thread that has it may send and receive, and none of these calls ever waits: a sender finds out at once that the queue is full, and a receiver that it is empty. `queue of T` is a handle (section 7): made once, released once, never copied.

| Function | Signature |
|---|---|
| `queue_create` | `takes view capacity: u64 returns queue of T fails memory_error` — room for `capacity` messages, from 1 to 16777216; otherwise it fails with `no_room` |
| `queue_send` | `takes edit messages: queue of T, view message: T fails queue_error` — adds a copy of `message`; fails with `full` when `capacity` messages are waiting |
| `queue_receive` | `takes edit messages: queue of T returns optional T` — takes the oldest message, or gives `none` when there is none |
| `queue_release` | `takes sink messages: queue of T` — gives the queue's memory back |

`T` in `queue_create` comes from the queue type expected where the call is: the declared type of the `mutable` that holds it, `mutable notes: queue of note = queue_create(capacity: 64) otherwise ... end otherwise`, or the result type of the function, for `return queue_create(...)`. With no queue type expected: `no_type_context` at `queue_create` (`no_type_context.queue`). In `queue_send`, `message` is expected as `T`; in `queue_receive` the result is `optional T`.

Messages from one thread arrive in the order that thread sent them. A message is received once, by one receiver. The queue is lock-free: no thread ever holds a lock that another waits for. `queue_create` and `queue_release` take and give back memory, so they are not real-time; `queue_send` and `queue_receive` are (section 8.6).

On one thread, `full` means `capacity` messages are waiting, and `none` means no message is. With several threads, a call can see a send or receive that another thread is in the middle of, and then it answers early. A send may fail with `full` while another thread is still copying a message out. A receive may give `none` while another thread is still copying in the oldest message, even if newer messages are already in. Either lasts only as long as that copy.

The runtime keeps each message in a cell of 8 bytes plus the message's size in C, rounded up to a multiple of 8. It keeps a power of two of cells, the smallest that is at least `capacity`. If the cells would take more than 2^40 bytes (1 TiB), `queue_create` fails with `no_memory`.

### 9.8 Audio

An **audio device** plays blocks of samples as a program writes them, at the device's own pace. `audio` is a handle (section 7): opened once, closed once, never copied.

| Function | Signature |
|---|---|
| `audio_open` | `takes view rate: u32, view channels: u32, view frames: u32 returns audio fails audio_error` — the system's default output, playing blocks of `frames` frames |
| `audio_record` | `takes view path: slice of u8, view rate: u32, view channels: u32, view frames: u32, view paced: bool returns audio fails audio_error` — a device that writes a WAV file at `path` instead of playing |
| `audio_write` | `takes edit device: audio, view samples: slice of f32 fails audio_error` — one block; waits while the device has no room |
| `audio_late_blocks` | `takes edit device: audio returns u64` — how many blocks the device has played as silence because they weren't written in time |
| `audio_close` | `takes sink device: audio fails audio_error` — plays or records what was written, then closes |

- `rate` is 8000 to 192000 frames a second, `channels` 1 or 2, and `frames` 16 to 4096. Otherwise `bad_format`, and nothing is opened or created. A device that can't play the format also fails with `bad_format`.
- A **block** is `frames × channels` samples, interleaved as in a WAV file: the first frame's channels, then the next frame's. Full scale is 1.0. `audio_write` with any other number of samples fails with `bad_block` and writes nothing.
- The device keeps a queue of samples with room for two blocks, plus twice what it takes at once: a sound card takes its own buffer, up to 4096 frames, and a paced recording takes one block, so its queue holds four. It starts playing when the queue is first full, with no room for another block, or at `audio_close`. `audio_write` waits while the queue is full, so a loop that writes one block a turn runs at the device's pace. If the device takes nothing for a second, `audio_write` fails with `disconnected`.
- The first `audio_write` on a thread, to a device or a paced recording, makes it a real-time thread, scheduled with the device's own (on macOS, it joins the device's audio workgroup). It stays one until `audio_close`, or until the thread ends.
- When the device needs a block and none is waiting, it plays silence. That block counts as late once the next block is written, so a wait after the last write, before `audio_close`, is not late.
- `audio_open` fails with `no_device` when there is no default output, or it won't start.
- `audio_record`'s `path` follows section 9.2's rules, and the file must not exist yet. If it exists, the path is bad, or the file can't be created: `cannot_write`. The file is created at once and written at `audio_close`. If that fails, the file is removed and `audio_close` fails with `cannot_write`. The handle is closed either way.
- A **paced** recording takes one block a period, `frames / rate` seconds, from when its queue is first full, as a device does. A late block is recorded as a block of silence. It is a load test that makes no sound. An **unpaced** recording takes each block at once: `audio_write` never waits, and no block is late.
- A recording's file is a 32-bit float WAV file (format 3) with a plain 44-byte header, holding every block in order: `RIFF`, the size of the rest, `WAVE`, a 16-byte `fmt ` chunk (format 3, `channels`, `rate`, `rate × channels × 4` bytes a second, a block align of `channels × 4`, 32 bits), then `data` and the size of the samples. Every value is little-endian, and the samples are `f32` as `audio_write` was given them. A recording too long for a WAV file's 32-bit sizes, about 4 GiB of samples, can't be written: `audio_close` fails with `cannot_write`.
- `audio_write` and `audio_late_blocks` are real-time (section 8.6).

### 9.9 MIDI

**MIDI input** gathers the messages that keyboards and other programs send. `midi` is a handle (section 7): opened once, closed once, never copied.

| Function | Signature |
|---|---|
| `midi_open` | `takes view name: slice of u8 returns midi fails midi_error` — listens to every MIDI source present now, and to a new virtual destination called `name` that other programs can send to |
| `midi_receive` | `takes edit input: midi returns optional midi_message` — the oldest message not yet received, or `none`; never waits |
| `midi_close` | `takes sink input: midi` |

- `midi_message` is a built-in struct (section 5) with the fields `status`, `first` and `second`, all `u8`. `status` is the status byte: the kind of message in its high four bits, the channel (0 to 15) in its low four. `first` and `second` are its data bytes, 0 when it has fewer.
- Only channel messages are kept: note off and on, key pressure, control change, program change, channel pressure and pitch bend. Others, the clock and system exclusive included, are dropped. A note on with velocity 0 is kept as it came, so the program decides what it means.
- Messages from one source arrive in the order they were sent. Up to 1024 wait to be received; more are dropped.
- `name` is 1 to 255 bytes of UTF-8; otherwise `bad_name`. When MIDI won't start: `unavailable`.
- `midi_receive` is real-time (section 8.6).

### 9.10 Lookup tables

A **table** finds a value by its key, a run of bytes, such as a name. It holds at most a fixed number of keys, each with one value of type T. `table of T` is a handle (section 7): made once, released once, never copied. Its keys are copies, so a key's bytes may change or go after it is put.

| Function | Signature |
|---|---|
| `table_create` | `takes view capacity: u64 returns table of T fails memory_error` — room for `capacity` keys, from 1 to 16777216; otherwise it fails with `no_room` |
| `table_put` | `takes edit entries: table of T, view key: slice of u8, view value: T fails memory_error` — gives `key` the value `value`, in place of any value it had; fails with `no_room` when `key` is new and the table holds `capacity` keys |
| `table_find` | `takes edit entries: table of T, view key: slice of u8 returns optional T` — the value of `key`, or `none` when the table doesn't hold it |
| `table_release` | `takes sink entries: table of T` — gives the table's memory back |

`T` in `table_create` comes from the table type expected where the call is, as for `queue_create` (section 9.7): with none, `no_type_context` at `table_create` (`no_type_context.table`). In `table_put`, `value` is expected as `T`; in `table_find` the result is `optional T`. A missing key is `none`, so nothing is guessed: the program says what a missing key means.

Two keys are the same when they have the same bytes. A table has no order: nothing in MotL lists its keys, so a program's output never depends on where a key is kept. `table_put` with a new key takes memory, so it fails with `no_memory` if the system won't give it, and the table is as it was. No table function is real-time (section 8.6). Like every handle but a queue, a table is never shared between threads (section 8.7).

The runtime keeps a power of two of slots, the smallest that is at least twice `capacity`, each with the key's hash and length and room for the value. It finds a key by its FNV-1a hash, trying the next slot until it finds the key or an empty slot. If the slots would take more than 2^40 bytes (1 TiB), `table_create` fails with `no_memory`.

### 9.11 Lists

A **list** holds values of one type, one after another, and grows as values are added. Its memory is a region's (section 9.6), so it needs no size up front. `list of T` is neither a value nor a handle: it is never copied, as a region's slice isn't, and it goes with its region.

```motl
mutable names: list of u64 =
  list_create(edit memory);
list_add(edit items: names,
  value: 7) otherwise fail;
let count: u64 =
  list_length(items: names);
```

Its built-ins are in section 6: `list_create`, `list_add`, `list_length` and `list_shorten`.

- **Making one.** `list_create(edit memory)` gives an empty list that takes its memory from `memory`. It takes nothing yet, so it can't fail. It is held by a `mutable` declared with its type, which gives T: `mutable names: list of u64 = list_create(edit memory);`. That is the only place `list_create` may appear: anywhere else it is `slice_position.list_create` at its name. A `mutable` declared `list of T` with any other value is `slice_position.list_copy` at the value: a list is never copied.
- **T** is any value type but a slice (`slice_position`), a list (`slice_position.list`), a handle (`handle_in_value`) or a struct that holds a slice or a list (`slice_position.holder`).
- **Adding.** `list_add(edit items, value)` puts a copy of `value` after the list's last value. When the list's memory is full, it takes a new piece twice as big from the region (8 values for an empty list), copies the values there, and adds. It fails with `memory_error.no_room`, and the list is as it was, only when the region can't give that piece: the system won't, or the region would pass 1 TiB (section 9.6). **The cost:** the old piece is not given back. It stays in the region, unused, until the region is released, so a list that grew to N values has taken room for fewer than 4N + 8 values in all: each piece is as big as all the ones before it, plus 8. The value is evaluated before anything is added, so `list_add(edit items: names, value: names at 0)` adds a copy of the first.
- **Reading.** `list_length(items)` is how many values it holds. `items at index` is a value, indexed as an array is (section 7.3), with a proof or a handler: `list_length(items: names)` is a bound of `names`. `set items at index to value` sets one, and `FIELD of items at index` reads or sets one field of one (section 7.3). `items from lo until hi` is a slice of it, as of an array: an argument, a named slice, or a slice field of a `make`. A `for` loop over a list goes by index: `for place in 0 until list_length(items: names) do`. (`for value in items` is `type_mismatch`: a list isn't an array.)
- **Shortening.** `list_shorten(edit items, length)` keeps the first `length` values and drops the rest, as a stack is cut back. A `length` more than the list's is a trap, `bounds`. Its memory stays the list's, to be added to again. After it, an index proved by `list_length` may be past the end and trap (section 7.3).
- **Passing one.** A list is passed to a parameter of type `list of T`: to `view`, to read, or to `edit`, to set, add and shorten. `sink` is for handles only (`mode_mismatch`). The argument is a list by name, a list parameter, or a list field of a struct (section 5.4), and nothing else: not an element, not a slice. For `edit`, it must be changeable, as any `edit` argument (section 7.2). The callee reaches the caller's list in place, so what it adds is there when the call returns.
- **Nothing may see a list while it may grow.** Every rule above is the rule of an `edit` argument: a list passed `edit` goes alone (`exclusive_access`, section 7.2), so no other argument of the call views it, or a slice of it. While a slice named from a list is visible, the list is fixed (`not_assignable.named_slice`, section 7.3): adding to it, shortening it or setting its elements is refused. A struct that holds a list holds it as a slice: by `view`, fixed while the struct is visible, or by `edit`, lent to the struct (section 5.4). So no slice ever views memory a list has left behind.
- **Setting a whole list** is refused, as for a region's slice: `not_assignable.list` at its name. It changes only through the built-ins and its elements.
- **Its life is its region's.** A list declared `list of T` from `list_create(edit memory)` belongs to `memory`. Once `memory` is released or passed on with `sink`, using the list is `handle_used_after_close.list` at its name, and using a struct that holds it is `handle_used_after_close.holder` (section 11.3). A call that passes `memory` on with `sink` can't also take the list, or a struct that holds it. A list is never returned or stored but in a struct made where it is visible (section 5.4), so it can't outlive its region.
- **Threads.** A list, or a struct with an `edit` list field, is never passed `edit` to a call of a `together` block (`together_call.list`, section 8.7).
- **Real time.** `list_length`, `list_shorten`, reading and setting by index, and slices are real-time; `list_create` and `list_add` are not (`not_realtime.memory`, section 8.6): adding may take memory.
- **In C** (section 14.2), a list is a struct of a pointer to its values, its length, its room and a pointer to its region. A list parameter or field is a pointer to that struct.

## 10. Programs

- A program (a single file, or a package of kind `program`) must have a function `main` in its module `main`, with no parameters, no result type and no `fails`. None: `missing_main` at the end position of the main module's file (or `motl.toml:1:1` if the package has no `src/main.motl`). One with parameters, a result or `fails`: `bad_main` at its name. For `motlc test`, a missing `main` is not an error, but a `main` that exists must still be valid (`bad_main`). A library doesn't need `main`; if its module `main` has a function named `main`, the same rules apply to it.
- A function may be part of a cycle of calls only if it says `recurses` (section 8.8). The first call in check order that is part of a cycle and is made by a function that doesn't say `recurses`: `recursion` at the name, in the call. Then the first function in check order that says `recurses` and is in no cycle: `recursion` at `recurses` (`recursion.unneeded`).
- Output to stdout is buffered by the runtime and flushed at program end, at `exit`, before `write_standard_output` and `print_error`, and at a trap.
- A trap flushes stdout, writes `trap: KIND\n` to stderr, and exits with status 101. `KIND` is `overflow`, `divide_by_zero`, `exit_range`, `bounds`, `shift_range`, `conversion`, `io`, `thread` (section 8.7) or `depth` (section 8.8). For `expect`, `expect_equal` and `trap` the line has a location and, for `expect_equal`, the values, and for `trap`, the reason:

```
trap: expect at 12:2
trap: expect_equal at src/parse.motl:12:2: got 4, expected 5
trap: trap at 30:4: the walk is full
```

  The location is that of the call's name, written as in error messages (section 1). `got` is the first argument, `expected` the second, printed as `print_i64`, `print_u64` or `print_bool` would.
- Falling off the end of `main` exits with status 0.

## 11. Check order and error codes

### 11.1 Order

The compiler stops at the first error, in this order:

1. Package: `motl.toml` (section 12.1), then `glossary.txt` (section 12.3: its lines, then `synonym`, then `word_clash` against the glossaries of the packages checked before it), then the package name's words (`unknown_word`), then module names in module order (section 12.2), each with `bad_module_name` and then `unknown_word`. Then each entry of `uses` in order (section 12.4): a cycle, then the folder, then the used package's own step 1, depth first, then its kind and its name; last, the first package's module names against the used packages' names.
2. Each file, in module order (section 12.2): file checks, then lexing, then parsing. Within a file, the first error is the one with the smallest position.
3. `use` declarations, for each module in module order, in source order: `unknown_module`, `duplicate_use`, `reserved_name`. Then `module_cycle`.
4. Item names, for each module in module order, in source order: `reserved_name`, then `unknown_word`, then `duplicate_function` / `duplicate_name`; then `duplicate_test` for tests, across the package in check order.
5. Struct, choice and number declarations, each module in order, in source order: for a number type, its base (`number_base`); for a struct or choice, each field or variant in order, with `unknown_word` and then `duplicate_field` or `duplicate_variant` (`reserved_name` does not apply), then field types (`unknown_type`, `not_public`, `slice_position`, `handle_in_value`, `bad_array_size`). Then `recursive_type`.
6. Constants, each module in order, in source order: the type (as in step 5), then the value (`not_constant`, then the value's type rules, among them `data_file`, section 12.5).
7. Each function and test, in module order, in source order:
    1. Its signature, left to right: each parameter's name (`reserved_name`, `unknown_word`, `shadowing`), mode and type (`unknown_type`, `not_public`, `bad_array_size`, `handle_in_value`, `mode_mismatch`), then the result type, then the `fails` type (must be a choice: `type_mismatch` at it), then `recurses`: `not_realtime.recurses` at the keyword, then `bad_depth` at its number or name.
    2. Its body, one statement at a time in source order. For `if`, `while`, `for` and `match`, the statement is the keyword and its header (condition, range, value); the statements inside its blocks, and its arms, are checked afterwards in order. For `together`, the statement is the keyword, where `not_realtime` is checked; then each call is a statement of its own, in order, and `exclusive_access.together` belongs to the later call. For a statement with a handler, the statement is everything before the handler's statements, including `otherwise`; the block's statements are checked afterwards, then, on a `set`, `silent_handler`, then `else_not_ending`. **Of all the errors in one statement, report the one at the smallest position.** When several share a position, report the first in this list: `unreachable_code`, `break_outside`, `unknown_name`, `unknown_module`, `not_public`, `unknown_field`, `unknown_variant`, `reserved_name`, `unknown_word`, `shadowing`, `unknown_type`, `bad_array_size`, `slice_position`, `handle_in_value`, `together_call`, `wrong_arity`, `wrong_label`, `not_callable`, `not_realtime`, `not_indexable`, `unproven_index`, `mode_mismatch`, `not_a_place`, `not_assignable`, `exclusive_access`, `handle_copy`, `unhandled_error`, `bad_else`, `void_value`, `unused_result`, `no_type_context`, `variant_data`, `array_length`, `missing_field`, `duplicate_field`, `field_order`, `bad_conversion`, `literal_range`, `type_mismatch`, `data_file`.
    3. `match` arm rules (`duplicate_arm`, `arm_binding`, `missing_arm`, `match_else`) are checked with the arms, after the arm's values and before its block.
    4. The handle walk (section 11.3).
    5. `unused_variable` and `var_never_assigned`, in declaration order (parameters first).
    6. `missing_return`.
8. `unused_use`, each module in order, each `use` in source order: a module that is used but none of whose items is mentioned.
9. `missing_main`, then `bad_main` (programs only).
10. `recursion`.

"Check order" for functions and tests means step 7's order.

### 11.2 Codes

| Phase | Codes |
|---|---|
| package | `bad_config` `bad_module_name` `synonym` `word_clash` |
| file | `not_utf8` `not_nfc` `bad_whitespace` |
| lexing | `bad_whitespace` `illegal_character` `ascii_operator` `bad_number` `bad_identifier` `bad_string` `bad_char` |
| parsing | `syntax_error` `literal_overflow` `nesting_too_deep` `mode_missing` `view_outside_header` |
| modules | `unknown_module` `duplicate_use` `module_cycle` `unused_use` `not_public` |
| declarations | `reserved_name` `duplicate_function` `duplicate_name` `duplicate_test` `duplicate_field` `duplicate_variant` `recursive_type` `not_constant` `bad_array_size` `slice_position` `handle_in_value` `number_base` `data_file` |
| names | `unknown_word` `unknown_type` `unknown_name` `unknown_field` `unknown_variant` `shadowing` `unused_variable` `var_never_assigned` `not_assignable` |
| values | `wrong_arity` `wrong_label` `type_mismatch` `void_value` `unused_result` `literal_range` `no_type_context` `array_length` `missing_field` `field_order` `bad_conversion` `not_callable` `not_indexable` `unproven_index` `variant_data` |
| modes | `mode_mismatch` `not_a_place` `exclusive_access` `not_realtime` `together_call` |
| errors | `unhandled_error` `bad_else` `else_not_ending` `silent_handler` |
| handles | `handle_copy` `handle_used_after_close` `handle_not_closed` `handle_maybe_closed` `handle_closed_in_loop` |
| flow | `unreachable_code` `missing_return` `break_outside` `missing_arm` `duplicate_arm` `match_else` `arm_binding` |
| program | `missing_main` `bad_main` `recursion` `bad_depth` |
| compiler | `internal_error`: a bug in the compiler, never in the program (MESSAGES.md section 9) |

### 11.3 The handle walk

For each function and test, walk the body in source order, keeping a state (live or consumed) for each handle variable in scope:

- A `mutable` holding a handle starts live after its statement.
- An argument `sink name`, labeled or not, or `return name;`: if `name` is consumed, `handle_used_after_close`; otherwise it becomes consumed. An argument `edit name` when consumed: `handle_used_after_close`.
- A `mutable` whose value is `region_take(edit memory, ...)` is a slice of `memory`, and so is a `let` whose value is a path that starts with the name of a slice of `memory`. Wherever a path starts with its name, if `memory` is consumed: `handle_used_after_close.slice` at the name.
- A `mutable` whose value is `list_create(edit memory)` is a list of `memory` (section 9.11). Wherever a path starts with its name, if `memory` is consumed: `handle_used_after_close.list` at the name.
- A `let` or `mutable` whose value is a `make` with a field whose value is a path that starts with the name of a slice or list of `memory` (or of a struct that holds one) holds `memory`, and maybe other regions too. Wherever a path starts with its name, if one of them is consumed: `handle_used_after_close.holder` at the name.
- In a call, an argument that is a path starting with the name of a slice or list of `memory`, or of a struct that holds `memory`, when the call consumes `memory` (by `sink memory`, before or after it): `handle_used_after_close.slice`, `.list` or `.holder` at the name.
- `if`: walk the then-block, then the else-block (if any), each from the state before the `if`. Then merge the branches that don't end: if they disagree on any handle, `handle_maybe_closed` at `if`. If all branches end, the code after is unreachable anyway. `match` works the same over its arms, in order.
- `while` and `for`: walk the body from the state before the loop. A handle declared outside the loop must have its starting state at the body's end and at each `break` and `continue` inside it (not inside a nested loop): otherwise `handle_closed_in_loop` there.
- At `return`, `fail`, `break` and `continue`: every handle that is live and declared in a scope this statement leaves (for `return` and `fail`: all of them) is `handle_not_closed` at the keyword. The handle returned by `return name;` is consumed first.
- At the `end` of a block that doesn't end: every handle declared in that block and still live is `handle_not_closed` at the `end`. For an `if` or `match`, each branch's block ends at the token that follows it: the next `else_if`, `else` or `when`, or the `end`.
- `together`: walk its calls in order, as if they were call statements one after another.
- A path ending in a call to `exit` or `trap` checks nothing.
- The first error found in this walk is reported.

## 12. Packages and modules

### 12.1 motl.toml

A package is a directory with a `motl.toml` file and a `src` directory. `motl.toml` has exactly these lines, in this order, each `key = value` with one space on each side of `=`, followed by `\n`. The last two, `uses` and `data`, may each be left out. Blank lines and lines starting with `#` may appear anywhere.

```
name = "http_server"
kind = "program"
stack_budget = 262144
lexicons = ["net"]
```

- `name`: a string that matches the `ident` pattern. Its words must be words (section 7.5): otherwise `unknown_word` at the name's first character, inside the quotes.
- `kind`: `"program"` (has `main`) or `"library"` (no `main`; can be tested, not built).
- `stack_budget`: the stack the program may use, in bytes, an integer from 4096 to 67108864 (section 15).
- `lexicons`: the lexicons the package uses besides `core` (section 7.5), as `[]` or a list of names in quotes, separated by `, `: `["net"]`, `["audio", "time"]`. Each name is a lowercase letter followed by lowercase letters and digits. A value of any other shape: `bad_config` at the value. Then, left to right, a name that isn't a lexicon file other than `core`, or a name listed twice: `bad_config` at that name's opening quote.

- `uses`: the packages this one uses (section 12.4), as `[]` or a list of folders in quotes, separated by `, `: `["../front"]`. Each is a path relative to this package's folder, made of names that match the `ident` pattern, separated by `/`, each but the last possibly `..`. Left out, it is `[]`. A value of any other shape: `bad_config` at the value. A folder listed twice: `bad_config` at the second's opening quote.
- `data`: the folders of data files the package may read (section 12.5), in the shape of `uses`: `["data"]`, `["data", "../../lexicon"]`. Left out, it is `[]`. A value of any other shape: `bad_config` at the value. Then, left to right, at each entry's opening quote: a folder listed twice, written the same way, is `bad_config`; a folder that isn't there is `bad_config`; and so is a path that is there but is not a folder.

Anything else (a missing, repeated or extra key, a bad value, a missing file) is `bad_config` at the position of the problem in `motl.toml` (1:1 if the file is missing or empty). `motlc build` on a library is `bad_config` at the `kind` value.

The file follows the source file rules of section 2 (UTF-8, NFC, final newline, no trailing spaces, no tabs) before anything else.

### 12.2 Modules

Every file under `src/` whose name ends in `.motl` is a module; other files are ignored. The module's path is its path under `src/` without `.motl`, with `.` between directories: `src/net/http.motl` is the module `net.http`. Each part must match the `ident` pattern, and a part can't be a keyword: otherwise `bad_module_name` at `PATH:1:1`. Then each part must be made of words (section 7.5): otherwise `unknown_word` at `PATH:1:1`. **Module order** is the byte order of the module paths.

A single file given to `motlc INPUT.motl` is the module `main`, with no other modules.

- `use net.http;` makes the module `net.http` available as `http`. The module must exist (`unknown_module` at its first part) and not be the module itself (`unknown_module`). Two `use`s in one module ending in the same name: `duplicate_use` at the second's first part. The name may not be reserved (`reserved_name` at its last part).
- The `use` graph must have no cycles: `module_cycle` at the first `use`, in module order and source order, that is part of a cycle.
- Every `use` must be needed: `unused_use` at its first part if no item of that module is mentioned.

### 12.3 glossary.txt

A package may have a file `glossary.txt` next to `motl.toml`. It defines the package's own words, in the format of a lexicon file (section 7.5): blank lines, comments starting with `#`, and entries `word: what it means`. Unlike a lexicon file, it needn't be sorted. Its words apply only to this package.

- The file follows the source file rules of section 2 before anything else, and has no tabs or carriage returns: `bad_whitespace` at the first one.
- A line that isn't blank, a comment or an entry: `bad_config` at the line's first character.
- A word that is in a lexicon file adds a meaning to it, and the package may use it even if it doesn't use that lexicon.
- A word with several meanings has one entry for each, on adjacent lines. A word defined again on a later, non-adjacent line: `bad_config` at that entry's first character.
- **Synonyms** (section 7.5). Once every line is checked, each entry in file order. An entry for a plural of a word of the package (a word listed in a lexicon it uses or in its glossary, and `s`) is left out, as is an entry of a lexicon for a plural of a word of the lexicon files. A definition that is one word, where that word is a word of the package (in `core`, a lexicon the package lists, or its glossary, or a plural of one of these): `synonym.word`. A definition whose text is the same as the definition of another word, on another line of the glossary: `synonym.same`; or in a lexicon the package uses: `synonym.lexicon`. Each is at the definition's first character.
- **One meaning in a program.** A word in the glossaries of two packages of one program (section 12.4) must have the same meanings in both: the same set of definitions, each the same text, in any order. Once the synonyms are checked, each word of the glossary in file order is compared with the glossaries of the packages checked before it (section 11.1 step 1). A word whose meanings differ: `word_clash` at its first entry, naming both packages and both meanings. To fix it, give the word the same definitions in both, rename it in one package, or move it to a lexicon file that both list.

No `glossary.txt` means no words of the package's own.

### 12.4 Packages that use packages

A package may use other packages, each a folder on this disk, named in its `uses` (section 12.1). There are no versions and no downloads: a package is the files in its folder.

- A used package must be a `library`: otherwise `bad_config` at its entry in `uses`. So must every package it uses, and so on. Its `motl.toml` and `glossary.txt` are checked as its own (sections 12.1 and 12.3), and an error in them is reported at the file's path from the first package: `../front/motl.toml:2:8`.
- A folder that is not a package (no `motl.toml`): `bad_config` at its entry.
- Packages that use each other in a cycle: `bad_config` at the entry, in the first package to reach it, that closes the cycle.
- Two different folders, used anywhere, whose packages have the same name: `bad_config` at the entry that reaches the second. The same folder reached twice is one package.
- **Module paths.** A used package's modules are named after it: the module `parser` of the package `front` is `front.parser` to everything outside `front`. The first package's own modules keep their names. A module of the first package whose first part is the name of a used package, directly or not: `bad_config` at that package's entry. So `use front.parser;` names one module, wherever it is written.
- **Which modules a module may use.** Its own package's modules, by their names in that package, and the modules of the packages its package lists in `uses`, by their full names. Not those of a package used only by a used package. Inside `front`, `use parser;` is `front.parser`.
- **Words.** Each package's names are checked against its own `lexicons` and `glossary.txt` (section 7.5). A used package's errors in its source files are reported at paths from the first package: `../front/src/parser.motl:12:5`.
- **Tests.** `motlc test` runs the first package's tests only. A used package's tests are checked, and run when that package is tested itself.
- The check order (section 11.1) treats every module of every package as one list, in module order: the byte order of the full module paths.
- In C, a used package's module `front.parser` has the prefix `m_front__parser__` (section 14.2).

### 12.5 Data files

A table a program needs, such as a list of words, may live in a file of its own instead of in a long string. `bytes_of(file: "PATH")` as a constant's value gives the file's bytes, read when the program is built: `public constant words: array of u8 = bytes_of(file: "data/words.txt");`. Its type is `array N of u8`, with `N` the file's length, or `array of u8`, which takes that length (section 8.5). Nothing is read when the program runs, so the program is still one file of C. The C is the same as for `bytes_of(text: "...")` with the same bytes, so moving a table from a string into a file changes no byte of it.

`PATH` names the file from the folder of the `motl.toml` of the package whose module holds the call, and its folder must be listed in that package's `data` (section 12.1). The checks go in this order, and each failure is `data_file` at the path, the string:

1. The call is a constant's value, or part of one (section 8.5). Anywhere else: `data_file.place`.
2. The program is a package. A single file has no `motl.toml`, so no folder to read: `data_file.single`.
3. `PATH` is parts separated by `/`: any number of `..` first, then at least one name. A name is lowercase letters, digits, `_`, `-` and `.`, and starts with a letter or a digit. Otherwise: `data_file.bad_path`. So `data/../words.txt` is not a path: write `words.txt`.
4. `PATH` starts with a folder of `data`, as written there, then `/`. So the file is directly in a listed folder or below it, and `..` climbs only as far as a listed folder does. Otherwise: `data_file.not_listed`. Links are not looked at here: the paths are compared as written.
5. There is a file there that can be read: `data_file.missing` if not, for a folder too.
6. It has at most 16 MiB, 16,777,216 bytes: `data_file.too_big` if not.
7. Each byte is printable ASCII, 32 to 126, or a newline, 10. The first other byte, a tab or a carriage return among them, is `data_file.not_text`, which names its line and column, counting bytes from 1.
8. It ends with a newline: `data_file.final_newline` if not, as for an empty file.

The file's bytes are part of the program: a tool that keeps a build must build again when they change. `tools/motl.py` keeps a build by its C, which holds them. The WebAssembly build (rust/README.md, "WebAssembly") reads no disk: a page sends the data files with the package's other files, each by its path from the first package. A file it didn't send is `data_file.missing`.

## 13. Tests

`test "description"` declares a test, and `end test` closes it. Its body is checked like a function with no parameters and no result. Tests may call any function in their module, `public` or not. Two tests in a package with the same module and description: `duplicate_test` at the second's string.

`motlc INPUT.motl` and `motlc build` check tests but do not emit them. `motlc test` emits every test, in check order, and a `main` that runs them (section 14.4); in a program it also checks `main` but does not run it. A test passes if it returns; it fails if it traps.

The test program's output:

```
ok   main: adds two numbers
FAIL parse: reads the method
     trap: expect_equal at src/parse.motl:12:2: got 4, expected 5
2 tests: 1 passed, 1 failed
```

The last line is `N tests: P passed, F failed`, with `1 test:` when there is exactly one, and `0 tests: 0 passed, 0 failed` when there are none. Each test's name is its module, `: `, and its description. Each test runs in its own child process, so a trap fails only that test; its stdout passes through, and its stderr is shown after `FAIL`, indented five spaces. The exit status is 0 if every test passed and 1 otherwise. Run with the argument `--one N` (N counted from 0 in check order) to run one test in-process, as a debugger does.

## 14. Emitted C

### 14.1 Build

The compilers emit C99 that includes `"motl_rt.h"` and uses only what that header provides. A program that uses a type or function of sections 9.8 or 9.9 also includes `"motl_audio.h"`, after it, and uses what that header provides. The driver (section 15) compiles it with exactly:

```
clang -std=c99 -O2 -ffp-contract=off -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all -fsanitize-address-use-after-return=never -I runtime OUTPUT.c runtime/motl_rt.c -o PROGRAM
```

A program that calls a function of sections 9.8 or 9.9 also links `runtime/motl_audio.c`, compiled with the same flags, and the AudioToolbox, CoreAudio, CoreMIDI and CoreFoundation frameworks (`-framework AudioToolbox` and so on). Other programs don't.

`-fsanitize-address-use-after-return=never` keeps every stack frame a fixed size, so the stack bound (section 15.1) measures the frames that actually run, redzones included. MotL has no pointer that can outlive its call, so the check it turns off has nothing to find.

A debug build uses `-O0 -g` in place of `-O2`. Nothing else changes, and since the C has no undefined behavior, the program's behavior is the same.

A profile build (section 15.3) keeps `-O2`, adds `-g`, and leaves out the three `-fsanitize` flags. It is the program that ships, plus line tables.

The driver emits the C every time and runs clang only when the build would change: it keeps beside each program a key made from the C, clang's commands and version, the runtime objects, and the program file itself. An unchanged package builds without clang. A changed source, flag, runtime or program file builds again.

### 14.2 Rules

- A function `name` in module `main` becomes the C function `m_name`. In another module `a.b` it becomes `m_a__b__name`. Tests become `t_` followed by their index in check order. Parameters, locals and struct fields `name` become `v_name`, except the fields of the built-in struct `midi_message`, which are the runtime's `motl_midi_message` and keep their names. The compiler's own names start with `t_` followed by a digit, or with `motl_` only when they come from the runtime. MotL names never contain `__` or start with `_`, so these never collide.
- All functions are `static` and forward-declared before any definition.
- Every call is evaluated into its own temporary, in left-to-right order, before the statement that uses it. Each C statement has at most one call, so evaluation order is fixed.
- Integer operations call the runtime: `motl_OP_T` for `T` in `i8 … u64` (where the operation exists for T). The runtime keeps short names for its C functions: `OP` is the operation's name, except for those in the table below. The runtime functions of section 9 call `motl_NAME`, with the same exceptions, so `connection_read` calls `motl_conn_read`. Every runtime function's C name is declared in `runtime/motl_rt.h`, or for sections 9.8 and 9.9 in `runtime/motl_audio.h`; the generator checks it. Conversions call `motl_as_FROM_TO` (for `convert`), `motl_truncate_FROM_TO` and `motl_bitcast_FROM_TO`. Bounds checks call `motl_check_index(index, length)` and `motl_check_slice(lo, hi, length)`. `fused_multiply_add` and the math operations call the runtime too, `motl_OP_T` with `T` the operand type: `motl_fma_f64`, `motl_sqrt_f32`, `motl_min_u8`. Float arithmetic and all comparisons are plain C operators on already-evaluated temporaries.

  | Built-in | C name |
  |---|---|
  | `subtract` | `sub` |
  | `multiply` | `mul` |
  | `negate` | `neg` |
  | `divide` | `div` |
  | `divide_truncate` | `div_trunc` |
  | `divide_floor` | `div_floor` |
  | `remainder` | `rem` |
  | `modulo` | `mod` |
  | `wrap_subtract` | `wrap_sub` |
  | `wrap_multiply` | `wrap_mul` |
  | `bit_exclusive_or` | `bit_xor` |
  | `shift_left` | `shl` |
  | `shift_right` | `shr` |
  | `fused_multiply_add` | `fma` |
  | `square_root` | `sqrt` |
  | `sine` | `sin` |
  | `cosine` | `cos` |
  | `tangent` | `tan` |
  | `hyperbolic_tangent` | `tanh` |
  | `exponential` | `exp` |
  | `logarithm` | `log` |
  | `logarithm_10` | `log10` |
  | `power` | `pow` |
  | `ceiling` | `ceil` |
  | `absolute` | `abs` |
  | `minimum` | `min` |
  | `maximum` | `max` |
  | `equal` | `eq` |
  | `not_equal` | `ne` |
  | `less` | `lt` |
  | `less_or_equal` | `le` |
  | `greater` | `gt` |
  | `greater_or_equal` | `ge` |
  | `length` | `len` |
  | `swap_elements` | `swap_elems` |
  | `expect_equal` | `expect_eq` |
  | `write_standard_output` | `write_stdout` |
  | `connection_read` | `conn_read` |
  | `connection_write` | `conn_write` |
  | `connection_close` | `conn_close` |
  | `connection_abort` | `conn_abort` |
  | `clock_monotonic_nanoseconds` | `clock_mono_ns` |
  | `sleep_milliseconds` | `sleep_ms` |
- Inside function bodies, **every line of C** is preceded by its own `#line LINE "PATH"` directive naming the MotL line it comes from: the line of the statement's first token, and for the C lines that evaluate a loop's condition or range, the line of `while` or `for`. (A `#line N` numbers the line after it N, the next N+1, and so on, so one directive per statement would drift.) This is how a debugger stops on MotL lines. `PATH` is the input path as given (single file) or the package directory as given joined with the file's path under it.
- `print("…")` passes a C string literal and its length: `motl_print("…", N)`. `trap(reason: "…")` passes them the same way, then the location of the call's name, as section 10 writes it, as a C string: `motl_trap_reason("…", N, "12:2")`. Bytes outside printable ASCII, `"`, `\` and `?` are written as octal escapes `\NNN` (three digits), never `\value`. Non-ASCII code points become their UTF-8 bytes. The same goes for `bytes_of` and for test descriptions.
- A string literal that stands for bytes (section 6) becomes a pointer temporary, `const uint8_t *t_0tN = motl_text("…");`, written as for `print`, and its length, `UINT64_C(N)`. `motl_text` gives back the literal's own storage as bytes, so nothing is copied. A C string literal lives as long as the program, so the slice never outlives it. The literal is a call's argument, which the emitted-C checker already allows (section 15.2).
- A function that says `recurses` (section 8.8) takes one more parameter, after its own and before the pointers a result or a failure comes back through: `uint32_t t_0depth`, the depth of its caller in its cycle, or 0 from outside the cycle. Its body starts with `uint32_t t_0deep = motl_depth_enter(t_0depth, UINT32_C(N));`, where N is its number: the runtime traps `depth` unless `t_0depth` is less than N, and gives `t_0depth` plus 1. Then `if (t_0deep == 0) {`, a return of a zero value, and `}`. That return never runs, since the runtime never gives 0, but clang can't tell, so it never warns that every path calls the function again (`-Winfinite-recursion`). A call to a function of the same cycle passes `t_0deep`; any other call to it passes `UINT32_C(0)`.
- A list of element type `T` (section 9.11) is a struct the file defines, `struct t_0lN { T *p; uint64_t n; uint64_t room; motl_region *memory; }`: its values, its length, how many values its memory has room for, and its region. The file defines one such struct for each `T` in C: a number type is its base, so `list of place_id` and `list of u32` share one. Arrays, optionals and slices of a number type share theirs the same way. A `mutable` list is that struct, made by `list_create` with no memory, `{ 0, UINT64_C(0), UINT64_C(0), REGION }`, where `REGION` points to the region. A list parameter or field is a pointer to the struct, to `const` for a `view` one. `list_add` evaluates the value into a temporary, then calls `motl_list_add(memory, p, &n, &room, &value, sizeof(T), &out)`. That grows the memory when it is full, copies the value after the last, counts it, and gives back the pointer to the values through `out`, which the next line puts in `p`. `list_length` is `n`, and `list_shorten` calls `motl_list_shorten(length, n)`, which traps `bounds` unless `length` is at most `n`, and gives it back to be put in `n`. Indexes and slices of a list use `p` and `n` as those of a slice do.
- A `view` parameter whose type is a struct, an array, an optional or a choice with data is a pointer to `const` in C, `const struct m_pair *v_both`, and the body reads it as `(*v_both)`. Other `view` parameters are values, and slices are their pointer and length. The argument is the address of its place, `&v_both` or `&v_room.v_inner`, or of a temporary that holds its value. A value that isn't a path goes in a temporary first, so it has an address. So does a path in two cases where its place could change before the callee returns: a copied part (section 7.2), when another argument of the call, or of any call of the `together` block, passes its root `edit` or `sink`; and a path whose root is a `mutable` or an `edit` parameter when a later argument makes a call, since arguments are evaluated in order (section 6). Everything else can't change during the call: a `let`, a `for` variable, a constant and a `view` parameter never change, and exclusive access keeps any other argument from changing the place. A `together` block's job struct holds the pointer, as the callee takes it.
- A `while` condition is evaluated again before every iteration: `while (1) { /* condition */ if (!t_N) break; /* body */ }`.
- The C must compile without warnings in every case. How to avoid them is up to the compiler.
- A program defines `int main(int argc, char **argv)` that calls `motl_start()`, then `motl_arguments(argc, argv)`, then runs `m_main()` on a thread of its own, then returns `motl_finish()`. That thread's stack is the budget plus the reserve (section 15.1), as a `together` call's is, so the stack bound is backed whatever the system gives its own main thread (8 MiB on macOS, while a budget may be 64 MiB). The emitted file defines `struct t_0job0 { uint8_t t_0none; };` and a task function `t_0task0` that calls `m_main()`, and `main` runs it with `motl_together` and a list of one task, as a `together` block runs its calls. The program's exit status, its traps, the flushing of stdout and what a signal does are those of one process, so they are the same as on the system's main thread.
- A `together` block becomes, for each call in order, a struct of the call's arguments as the callee's parameters take them, `struct t_0jobN`, filled on the current thread. Then an array of `motl_task`, each the task function `t_0taskN` and a pointer to its struct, and one call `motl_together(TASKS, COUNT, STACK)`, where STACK is the budget plus the reserve (section 15.1). The task function `static void t_0taskN(void *t_0p)` converts its pointer to the struct and makes the call. `N` counts the calls of all the program's `together` blocks, from 1.
- The emitted C must pass the emitted-C checker (section 15.2).

### 14.3 Runtime interface

`runtime/motl_rt.h` is the complete interface, with `runtime/motl_audio.h` for sections 9.8 and 9.9. Their comments are part of this spec. In short:

- Each fallible runtime function returns `uint32_t`: 0 for success, or the error variant's ordinal plus 1. Results come back through a final pointer parameter.
- Handles are the structs `motl_file`, `motl_file_table`, `motl_listener`, `motl_conn`, `motl_region`, `motl_queue`, `motl_table`, `motl_audio` and `motl_midi`. The built-in struct `midi_message` is `motl_midi_message`, from `motl_audio.h`.
- `together` passes the runtime an array of tasks, each a function of the emitted file and a pointer to its arguments, and the runtime runs each on its own thread (`motl_together`).
- Slices passed to the runtime are a pointer and a length.

### 14.4 Test harness

A test build defines `int main(int argc, char **argv)` that calls `motl_start()`, then `motl_test_start(argc, argv, COUNT, NAMES)` where `NAMES` is a `static const char *const` array of the test names (section 13), then `motl_test_next()`, which returns the index of the test to run in this process. It runs that test on a thread of its own, as a program runs `main` (section 14.2): the task function `t_0task0` takes a `struct t_0job0 { int64_t t_0which; }` and calls the test's function through a `switch` whose `default` calls `motl_trap_internal()`. Then `main` calls `motl_test_pass()`.

## 15. The driver

`tools/motl.py` builds and runs programs. It is part of the trusted base, with the runtime.

```
python3 tools/motl.py build DIR_OR_FILE [--compiler rust] [--debug] [-o PROGRAM]
python3 tools/motl.py run   DIR_OR_FILE [--compiler ...] [-- ARGUMENTS...]
python3 tools/motl.py test  DIR_OR_FILE [--compiler ...]
python3 tools/motl.py profile DIR_OR_FILE [--compiler ...] [--seconds N] [--interval MS] [--report FILE] [-- ARGUMENTS...]
python3 tools/motl.py check-c FILE.c
```

It runs the compiler, then the emitted-C checker, then clang with the flags of section 14.1 plus `-fstack-usage`, then the stack bound. Its own errors use the same two-line format, with codes `emitted_c_rejected` and `stack_budget`, and messages from MESSAGES.md.

### 15.1 Stack bound

Clang writes each function's frame size to a `.su` file. The driver takes the call graph from the emitted C (calls between `m_` and `t_` functions, and calls into the runtime), adds each frame along every path from `main` (or from each test), adds the runtime's own worst case for each runtime function called (measured the same way from `motl_rt.c`, and from `motl_audio.c` when it is linked) plus a fixed reserve of 16384 bytes for the C library, and fails with `stack_budget` if the largest total exceeds the budget. A frame clang reports as dynamic fails the build too. A single file's budget is 1048576 bytes.

A cycle of calls (section 8.8) counts as one step of the path. Its functions are those that reach each other in the call graph of the emitted C. Each holds the call `motl_depth_enter(t_0depth, UINT32_C(N))`, and the cycle's depth is the largest of their N. The step adds that depth times the largest frame among them, then the deepest path out of the cycle from any of them. That is sound: a chain of calls in the cycle never holds more frames than its depth, and each is at most the largest. A cycle in which a function has no `motl_depth_enter` fails the build with `stack_budget.cycle`: the compiler emitted a recursion it didn't bound. Each call in a `together` block runs on its own thread, so it is a root of its own: the driver checks the path from it (through the emitted task function that calls it) against the same budget, and the path from `main` does not go into it. The runtime gives each such thread a stack of at least the budget plus the reserve. It may be a little more: the system rounds it up to whole pages. `main` and each test run on such a thread too (sections 14.2 and 14.4), through the task function `t_0task0`, so the path from it is checked the same way.

### 15.2 Emitted-C checker

`tools/check_c.py` reads an emitted C file and rejects anything outside this list. It is deliberately stricter than C99:

- Preprocessor lines: only `#include "motl_rt.h"`, `#include "motl_audio.h"` and `#line N "PATH"`.
- Types: `void`, `bool`, `int8_t` … `uint64_t`, `float`, `double`, the runtime's `motl_` types, `struct` types the file defines, pointers to these, and fixed-size arrays with integer-literal sizes. `char` only as `const char *` in a `NAMES` table and `int main(int argc, char **argv)`. `int` only in `main`.
- Statements: blocks, declarations with initializers, expression statements, `if`/`else`, `while (1)`, `break`, `continue`, `return`, and `switch` whose last label is `default:` followed by a call to `motl_trap_internal()`.
- Not allowed anywhere: `goto`, `union`, `typedef` of anything but a struct, casts to a pointer type, the comma operator, `?:`, `++`/`--`, compound assignment (`+=` and so on), `sizeof` (except `sizeof(TYPE)` as the third argument of `motl_region_take`, section 9.6, as the second argument of `motl_queue_create`, section 9.7, and as the sixth argument of `motl_list_add`, section 14.2), `alloca`, variable-length arrays, `__builtin` anything, `asm`, `volatile`, `register`, `extern`, `static` local variables, string literals outside a call argument or the `NAMES` table, and calls to anything but `m_`, `t_` and `motl_` functions (the `<stdint.h>` constant macros `INT8_C` … `UINT64_C` are allowed).
- Functions are only called, never used as values, with one exception for `together` (section 14.2). A task function, `static void NAME(void *P)`, may be named as the first value of an entry in a list of tasks: `motl_task LIST[N] = { { NAME, &ARGUMENTS }, ... };`, with exactly N entries. `motl_task` appears nowhere else. Function pointer types and calls through them, `(*NAME)(`, are not allowed anywhere.

### 15.3 Profiling

`profile` shows where a program spends its time, by MotL function and line. It adds nothing to the program: it samples it from outside, with `tools/profiler.py`.

- **The build.** The flags of a profile build (section 14.1), plus `-mllvm -pick-merged-source-locations` when compiling. Where `-O2` merges instructions from several lines, clang's line table would say line 0; with that flag it keeps one of the lines. The code is the same. The products sit beside the normal and debug builds as `NAME-profile`, with the line tables gathered into `NAME-profile.dSYM`. The program is signed ad hoc with the one entitlement `com.apple.security.get-task-allow`. That lets a process of the same user read the program's threads and memory, as a debugger does. It needs macOS in Developer Mode (`DevToolsSecurity -status`), and no root and no prompt.
- **The run.** The program runs in the current directory with `ARGUMENTS`, the driver's standard input, output and error, until it ends, or for `--seconds N`, after which it gets SIGTERM. The exit status is the program's, or 128 plus the signal that ended it.
- **The samples.** Every `--interval` milliseconds (default 1), the profiler suspends the program, reads the registers of each thread that is running, walks its frame-pointer chain, and resumes it. A thread that is waiting (sleeping, or blocked on a queue, a file or the device) gives no sample, so the report is of time on a CPU. At the default the program runs about 2% slower; at `--interval 0.1`, about 20% slower, with ten times the samples.
- **Names.** `atos` reads the build's line tables, which come from the `#line` directives (section 14.2), inlined functions included. A function is named as MotL names it: `synth.next_frame`, or `main.start` in a package and `start` in a single file, and `test N` for a test. Runtime code inlined into a MotL function is part of that function's line. Other runtime code is `[runtime]` and its C name, and code outside the program is `[system]` and the system's name. The emitted glue (`main`, task functions) is left out.
- **Lines.** A sample's line is that of the innermost MotL function on its stack. A sample in a function's prologue counts on its header line. One that `-O2` left no single line for counts as `PATH:?`, "no one line, in FUNCTION".

The report goes to standard error after the program's own output, or with `--report FILE` to that file. It gives the number of samples and the wall time, then three tables of the top 15, in columns that fit a phone: self time by function (samples where the function is running), total time by function (samples where it is anywhere on the stack), and self time by line, as `src/synth.motl:155` with the line's text beneath.

A line's share is where `-O2` put the machine code, not what the line costs. A copy that the optimizer keeps in registers shows the loads and stores the work needs on the copy's line. In the `realtime` synthesizer, the lines that copy a voice out of its array and write it back take about half the samples. Rewriting the C to use the voice in place, through a pointer, made the render 19% slower. Change code because a measurement says it helps, not because the profile points at a line.

## 16. Where this file narrows the design doc

- **No `set` mode, no allocators.** Values only means every array lives in a variable, so nothing needs allocating, and no program here needs a callee to initialize a caller's variable. Both come back with references.
- **Printing** is `print` with a literal plus one function per type (`print_i64`, `print_u64`, `print_bool`, `print_f32`, `print_f64`, `print_bytes`). There is no format string, so a `{` in a string is always just a brace.
- **The runtime's errors carry no payload.** `unexpected` doesn't carry the errno. A program's own error choices may carry data (section 5).
- **Exits.** `exit` takes an `i64` (as in slice 1); `u8` values widen to it.
- **`sleep_milliseconds`** is added to the runtime so a game loop doesn't spin.
- **Words.** The design doc asks for a language without ambiguous words. Section 7.5 carries that to names: every declared name is made of words from a lexicon, each with one meaning. That is the rule. The norm, which the rule can't check, is that a name says what it is: MotL's keywords and built-ins are whole words for that reason. Only spelling is checked, against one definition per word; the compiler can't check that a program uses a word in its defined sense.
- **The stack budget** is declared in `motl.toml`, the package's source of truth, rather than in a `.motl` file.
- **v0.2 and v0.3 syntax.** Every mark has one job (section 3), and everything else is a word: blocks close with `end` and the word they close, arrays are `array 4 of u8` and `array(1, 2)`, indexing is `values at index`, slices are `buffer from 0 until count`, struct values are `make point(...)`, errors are handled with `otherwise`, assignment is `set`, optionals are `optional T` and `some value`, conversions are `convert value to T`, and every argument of a function is labeled, unless it is a variable named like its parameter. Whitespace means nothing to the compilers. A program's files hold the one stored form that the formatter prints, and an editor may show it at any indent and width (section 4.1). A reader can say every program aloud in one way (`tools/read_aloud.py`).
- **Kernel contracts.** `connection_close` takes a linger time and never resets; `connection_abort` resets on purpose; `file_open_under` and `file_size` are added, with two `file_error` variants (`is_link`, `not_regular`), `file_remove`, which never removes a directory or follows a link, the `file_table`, whose close closes every file it holds, and `folder_list`, whose order is the names' bytes, never the disk's. Each runtime function promises an effect on the world, not a system call: a plain `close` on a socket with unread input, or `open` through a link or on a case-insensitive volume, does something the call doesn't say. `runtime/test/test_kernel.c` checks each promise against the real OS (`make kernel`).

## 17. Style

This section is advice, not rules: no compiler checks it. It describes the shape that MotL code reads best in, aloud and on a phone.

- **Return early.** Handle the short case first and leave: `if equal(length(values: bytes), 0) then return none; end if`. The main path then stays at the left edge. A guard that leaves also proves an index for the rest of the block (section 7.3), so the indexing needs no `if` around it.
- **Move a loop into a function.** A loop inside a loop is usually a function waiting to be named. `has_at` in the tutorial is the inner loop of `find`. Two levels of blocks is plenty. Past three, the IDE draws the rails darker.
- **Keep handlers short.** An `otherwise` block says what to do instead, in a line or two: `return`, `fail`, `continue`, or a default value. If it needs more, move that into a function.
- **Loop over values, not places.** `for value in values do` needs no index, so it needs no proof. Count with `for index in 0 until length(values: values) do` only when the index itself matters.
- **Keep lines short.** The stored form wraps at 40 characters, and a wrapped statement is harder to read than two short ones. A statement that wraps is usually one that does too much: split it with `let`.
- **Name inner results.** Instead of `not(is_some(value: find(...)))`, write `let found: optional u64 = find(...);` and then test `found`. A line with one call is a sentence; a line with four is a puzzle. Put at most one call inside another.
