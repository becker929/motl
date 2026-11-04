# MotL slice 1

This is the language the three prototype compilers implement. It is a strict subset of MotL v0.1 as described in the MotL Design Document. Where this file and the compilers disagree, this file wins. Where this file is unclear, fix this file first, then the compilers.

Slice 1 has 64-bit signed integers, booleans, functions, local variables, `if`, `while`, the integer and logical operations, and printing. Everything else is absent.

## 1. Compiler interface

All three compilers take the same arguments:

```
motlc INPUT.motl -o OUTPUT.c
```

- Success: write `OUTPUT.c`, print nothing, exit with status 0.
- Error: write nothing, print exactly two lines to stderr, exit with status 1:

```
error: CODE at LINE:COL: MESSAGE
  help: HELP
```

`CODE` is one of the error codes in section 8. `LINE` and `COL` are 1-based. `COL` counts Unicode code points, not bytes. `MESSAGE` and `HELP` are defined exactly, for every error, in [MESSAGES.md](MESSAGES.md). They are meant to teach: someone should be able to learn the language from them, starting with an empty file. The compiler stops at the first error it finds, checking in this order: file checks, then lexing, then parsing, then checking. In the file, lexing and parsing phases, the first error is the one with the smallest position. The checking phase has its own order, in section 8.

Any other argument shape prints a usage line to stderr and exits with status 2. So does an input file that can't be read or an output file that can't be written.

## 2. Files

A source file must satisfy, in this order:

1. It is valid UTF-8. Otherwise `not_utf8` at 1:1.
2. It passes the NFC check. Otherwise `not_nfc` at 1:1.
3. If it is not empty, it ends with `\n`. Otherwise `bad_whitespace` at the end position. (An empty file is legal up to here; it has no `main`, so it fails with `missing_main` at 1:1.)
4. No line ends with a space (a space immediately before `\n`). Otherwise `bad_whitespace` at that space.

Checks 3 and 4 run before lexing. Tabs and carriage returns are found by the lexer (`bad_whitespace`).

**The NFC check in slice 1.** Full NFC needs Unicode's normalization tables, and the C prototype has no Unicode library. Slice 1 therefore uses a reduced check that is stricter than NFC: text fails if it contains any code point from U+0300 to U+036F (combining diacritical marks). Since every non-ASCII character is illegal in slice 1 source, this rejects the realistic non-NFC files, and all three compilers can implement it identically. Full NFC is a known gap, recorded in the design doc.

Positions: `LINE:COL` of a character counts lines from 1 and code points within the line from 1. The "end position" of a file is the position of its last character (for a well-formed file, its final `\n`). For an empty file it is 1:1.

## 3. Lexical grammar

Tokens are matched at the current position by trying these patterns in order. The patterns are regular expressions over code points with lookahead. They use no `\w`, `\d` or `\s`.

```
space    [ \n]+
comment  //[\x20-\x7e]*
float    (?:0|[1-9][0-9]*)\.[0-9]+(?![A-Za-z0-9_.])
int      (?:0x[0-9a-f]+|0o[0-7]+|0b[01]+|0|[1-9][0-9]*)(?![A-Za-z0-9_])(?!\.(?!\.))
ident    (?=[A-Za-z0-9_]{2,31}(?![A-Za-z0-9_]))[a-z][a-z0-9]*(?:_[a-z0-9]+)*(?![A-Za-z0-9_])
string   "(?:[\x20\x21\x23-\x5b\x5d-\x7e]|\\[nt\\"]|\\u\{UHEX\})*"
UHEX     [0-8b-f]|1[0-9a-f]|7f|[89a-f][0-9a-f]|[1-9a-f][0-9a-f]{2}|[1-9a-ce-f][0-9a-f]{3}|d[0-7][0-9a-f]{2}|[1-9a-f][0-9a-f]{4}|10[0-9a-f]{4}
punct    \.\.|_(?![A-Za-z0-9_])|=(?!=)|[()\[\]{},:;.?]
```

`space` and `comment` produce no token. The lookaheads include uppercase letters on purpose: `abC`, `12AB` and `0X1f` must fail as one piece, so the error points at the start of the whole word, not at its uppercase letter. A comment runs to the end of the line, so the `\n` after it is `space`.

After a `string` matches, its value is decoded (`\n` newline, `\t` tab, `\\` backslash, `\"` quote, `\u{H}` code point H). If the decoded value fails the NFC check (section 2: it contains a code point from U+0300 to U+036F), the error is `bad_string` at the string's opening quote.

### When no pattern matches

If no pattern matches at the current position, the error depends on the character there. Take the first rule that applies:

| Situation | Code |
|---|---|
| a tab (U+0009) or carriage return (U+000D) | `bad_whitespace` |
| any other character outside U+0020 to U+007E and not `\n` | `illegal_character` |
| one of `+ - * / % ! & \| ^ ~ < > @ # $ ' \` `` ` `` or `=` followed by `=` | `ascii_operator` |
| a digit (`0`-`9`) | `bad_number` |
| a lowercase letter, uppercase letter, or `_` | `bad_identifier` |
| `"` | `bad_string` |
| anything else | `illegal_character` |

The error position is the current position.

MESSAGES.md gives the message for each case; for `ascii_operator` it names the operation to use instead.

### Keywords

`fn let var if else while return true false` are keywords. They match `ident` but are keyword tokens, not identifiers.

### Integer literals

An `int` token's value is its number in base 10, 16 (`0x`), 8 (`0o`) or 2 (`0b`). If the value is greater than 9223372036854775807, the error is `literal_overflow` at the token. This is checked when the literal is parsed.

## 4. Syntax

EBNF. `{ x }` is zero or more, `[ x ]` is optional. Quoted strings are tokens; `IDENT`, `INT`, `STRING` and `FLOAT` are token classes.

```
program    = { function } ;
function   = "fn" IDENT "(" [ param { "," param } ] ")" [ ":" type ] block ;
param      = IDENT ":" type ;
type       = IDENT ;
block      = "{" { statement } "}" ;
statement  = let_stmt | var_stmt | assign | discard | if_stmt | while_stmt
           | return_stmt | call_stmt ;
let_stmt   = "let" IDENT ":" type "=" expr ";" ;
var_stmt   = "var" IDENT ":" type "=" expr ";" ;
assign     = IDENT "=" expr ";" ;
discard    = "_" "=" expr ";" ;
if_stmt    = "if" expr block [ "else" ( block | if_stmt ) ] ;
while_stmt = "while" expr block ;
return_stmt= "return" [ expr ] ";" ;
call_stmt  = call ";" ;
expr       = INT | STRING | "true" | "false" | IDENT | call ;
call       = IDENT "(" [ expr { "," expr } ] ")" ;
```

The grammar is LL(1) after one extra token of lookahead: a statement starting with `IDENT` is an `assign` if the next token is `=`, and a `call_stmt` if it is `(`.

Any token that does not fit the grammar is `syntax_error` at that token. This includes `FLOAT` tokens, `[`, `]`, `.`, `..`, `?`, and a missing `;`. Reaching the end of the file where a token is required is `syntax_error` at the end position.

## 5. Types

The type names are `i64` and `bool`. A `type` that is any other identifier is `unknown_type`.

String literals have the type `str`, which cannot be written. A string literal is legal only as the argument of `print`.

A function with no `: type` returns nothing. Its calls have no value (the `void` result).

## 6. Names

- There is one namespace for functions, parameters and local variables.
- The names of the built-in operations (section 7), the type names `i64`, `bool` and `str`, and the words `for loop do until repeat foreach switch match case select elif elsif elseif` are reserved. The last group is reserved so that habits from other languages get a clear message (MESSAGES.md, `syntax.foreign_*`), and so that MotL can use them later. Declaring a function, parameter or variable with one of them is `reserved_name`.
- Two functions with the same name: `duplicate_function` at the second.
- Within one function, every parameter and local variable must have a name no other parameter or local in that function has, and no function has. Otherwise `shadowing` at the second declaration. This holds across sibling blocks too: a function declares each name once.
- A local variable is visible from the statement after its declaration to the end of its block. Using a name that is not visible: `unknown_name`. Calling a name that is not a function or a built-in: `unknown_name`.
- Functions are visible everywhere, before and after their definition.
- Every parameter and every local must be read at least once. Otherwise `unused_variable` at its declaration. Being assigned does not count as being read. `_ = name;` counts as a read.
- A `var` must be assigned (with `=`) at least once after its declaration. Otherwise `var_never_assigned` at its declaration. Use `let` instead.
- Assigning to a `let` or a parameter: `not_assignable` at the name in the assignment.

`unused_variable` and `var_never_assigned` are checked when the function's body has been checked. If a declaration breaks both rules, report `unused_variable`.

## 7. Operations

Every operation is a call. Arguments are evaluated left to right, every one of them, always. There is no short-circuit evaluation.

| Name | Arguments | Result | Traps |
|---|---|---|---|
| `add` `sub` `mul` | i64, i64 | i64 | `overflow` if the exact result does not fit in i64 |
| `neg` | i64 | i64 | `overflow` for the minimum i64 |
| `div_trunc` | i64, i64 | i64, quotient rounded toward zero | `divide_by_zero`; `overflow` for min ÷ −1 |
| `div_floor` | i64, i64 | i64, quotient rounded toward negative infinity | `divide_by_zero`; `overflow` for min ÷ −1 |
| `rem` | i64, i64 | i64, remainder with the sign of the dividend (`a − b × div_trunc(a, b)`) | `divide_by_zero`. min rem −1 is 0, no trap |
| `mod` | i64, i64 | i64, remainder with the sign of the divisor (`a − b × div_floor(a, b)`) | `divide_by_zero`. min mod −1 is 0, no trap |
| `wrap_add` `wrap_sub` `wrap_mul` | i64, i64 | i64, the exact result reduced modulo 2^64 into the i64 range | none |
| `eq` `ne` `lt` `le` `gt` `ge` | i64, i64 | bool | none |
| `and` `or` | bool, bool | bool | none |
| `not` | bool | bool | none |
| `print` | str | void | none. Writes the string's decoded value to stdout |
| `print_i64` | i64 | void | none. Writes the value in decimal: an optional `-`, then digits, no leading zeros |
| `print_bool` | bool | void | none. Writes `true` or `false` |
| `exit` | i64 | void | `exit_range` unless 0 ≤ code ≤ 255. Otherwise ends the program with that status |

No print operation adds a newline. Write `print("\n")`.

## 8. Checking rules and error codes

Type rules:

- Each argument must have the parameter's type; the argument count must match. Wrong count: `wrong_arity` at the call's name. Wrong type: `type_mismatch` at that argument.
- A `void` call used where a value is needed (in an argument, an initializer, an assignment, a condition, a return value or after `_ =`): `void_value` at the call's name.
- A `str` anywhere but the argument of `print`: `type_mismatch` at the string.
- `let` and `var` initializers, assignments and `return` values must have the declared type: `type_mismatch` at the expression.
- `if` and `while` conditions must be `bool`: `type_mismatch` at the condition.
- A `call_stmt` must have a `void` result: `unused_result` at the call's name. Use `_ = call(...);` to discard a value.
- `return;` in a function with a result type, or `return expr;` in one without: `type_mismatch` at `return`.

Flow rules:

- A block *always returns* if its last statement is a `return`, or is an `if` with an `else` where both branches always return (applied recursively to `else if`). `while` never counts.
- A statement directly after a statement that always returns, in the same block, is `unreachable_code` at that statement. A `return` always returns; an `if`/`else` always returns when both branches do.
- A function with a result type whose body does not always return: `missing_return` at the function's closing `}`.

Program rules:

- There must be a function `main` with no parameters and no result type. None: `missing_main` at the end position. One with parameters or a result type: `bad_main` at its name.
- The call graph (user functions only) must have no cycles, including a function calling itself. A call from function F to function G is part of a cycle if G can reach F through calls (when G is F, it always is). Otherwise `recursion` at the name, in the call, of the first call in source order that is part of a cycle.

Order of checks in the checking phase:

1. Function names, in source order: `reserved_name`, then `duplicate_function` (see below).
2. Each function, in source order:
    1. Its signature, left to right: each parameter's name (`reserved_name`, `shadowing`) and type (`unknown_type`), then the result type (`unknown_type`).
    2. Its body, one statement at a time in source order. For `if` and `while`, the statement is the keyword and its condition; the statements inside its blocks are checked afterwards, in order, as statements of their own. **Of all the errors in one statement, report the one at the smallest position.** When several errors share a position, report the first in this list: `unreachable_code`, `unknown_name`, `reserved_name`, `shadowing`, `unknown_type`, `wrong_arity`, `not_assignable`, `void_value`, `unused_result`, `type_mismatch`.
    3. `unused_variable` and `var_never_assigned`, in declaration order (parameters first).
    4. `missing_return`.
3. `missing_main`, then `bad_main`.
4. `recursion`.

Examples of the statement rule: in `let xx: i64 = print(missing);` the error is `void_value` at `print`, not `unknown_name` at `missing`, because `print` comes first. In `let flag: bool = add(true, 1);` it is `type_mismatch` at `add` (the initializer is an i64), not at `true`.

A call to a function whose signature contains an unknown type is checked only against the types it does have: an unknown type matches any `i64` or `bool` argument (a string or a `void` call is still `type_mismatch` or `void_value`, as everywhere else), and a result of unknown type is accepted anywhere a value is needed. Such a function still declares a result, so calling it as a statement is `unused_result`. The `unknown_type` error itself is reported when that function's signature is checked.

A function name used as a value (`_ = helper;`) is `unknown_name`: only variables are values. Assigning to a function name is `not_assignable`.

All error codes:

| Phase | Codes |
|---|---|
| file | `not_utf8` `not_nfc` `bad_whitespace` |
| lexing | `bad_whitespace` `illegal_character` `ascii_operator` `bad_number` `bad_identifier` `bad_string` |
| parsing | `syntax_error` `literal_overflow` |
| checking | `unknown_type` `reserved_name` `duplicate_function` `shadowing` `unknown_name` `unused_variable` `var_never_assigned` `not_assignable` `wrong_arity` `type_mismatch` `void_value` `unused_result` `unreachable_code` `missing_return` `missing_main` `bad_main` `recursion` |

Function names are checked before any function body, in source order: for each function, first `reserved_name`, then `duplicate_function`. Function bodies (including their parameters) are checked after that.

## 9. Emitted C

The compilers emit C99 that includes `"motl_rt.h"` and uses only what that header provides for operations, traps and printing. It is compiled with exactly:

```
clang -std=c99 -O2 -ffp-contract=off -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all -I runtime OUTPUT.c runtime/motl_rt.c -o PROGRAM
```

and must compile with no warnings.

Rules:

- Every MotL function `name` becomes a C function `m_name`. Every parameter or local `name` becomes `v_name`. Temporaries are named `t_` followed by a number. MotL names cannot start with `_` or a capital, so these never collide.
- `i64` is `int64_t`. `bool` is `bool` from `<stdbool.h>`. A function with no result returns `void`.
- All functions are declared `static` and forward-declared before any definition.
- Every call is evaluated into its own temporary, in left-to-right order, before the statement that uses it. So each C statement has at most one call, and evaluation order is fixed.
- Operations call the runtime: `motl_add`, `motl_sub`, `motl_mul`, `motl_neg`, `motl_div_trunc`, `motl_div_floor`, `motl_rem`, `motl_mod`, `motl_wrap_add`, `motl_wrap_sub`, `motl_wrap_mul`, `motl_print`, `motl_print_i64`, `motl_print_bool`, `motl_exit`. Comparisons and `and`/`or`/`not` are emitted as plain C operators on already-evaluated temporaries.
- `print("…")` passes a C string literal and its length: `motl_print("…", N)`. Bytes outside printable ASCII, `"`, `\` and `?` are written as octal escapes `\NNN` (three digits), never `\x`, so a following hex digit can't extend the escape. `?` is escaped because `-std=c99` turns `??=` and similar trigraphs into other characters. Non-ASCII code points become their UTF-8 bytes.
- A `while` condition, calls included, is evaluated again before every iteration. The natural shape is `while (1) { /* condition temporaries */ if (!t_N) break; /* body */ }`.
- The C must compile without warnings in every case, including a function nobody calls (`-Wunused-function`) and an operation whose two arguments are the same variable (`eq(xx, xx)`: clang's self-comparison warning). How to avoid the warnings is up to the compiler.
- The program defines `int main(void)` that calls `motl_start()`, then `m_main()`, then returns `motl_finish()`.
- No VLAs, no `alloca`, no unions, no pointer casts, no comma operator, no `goto`.

## 10. Runtime behavior

- Output to stdout is buffered by the runtime and flushed at program end, at `exit` and at a trap.
- A trap flushes stdout, writes `trap: KIND\n` to stderr, and exits with status 101. `KIND` is `overflow`, `divide_by_zero` or `exit_range`.
- Falling off the end of `main` exits with status 0.

## 11. Corpus format

`corpus/run/NAME.motl` must compile and run. `NAME.out` holds the exact expected stdout. The exit status must be 0 unless the first line of the source is `// expect: exit N`.

`corpus/fail/NAME.motl` must fail to compile. Its first line is `// expect: error CODE LINE`.

`corpus/trap/NAME.motl` must compile, then trap. Its first line is `// expect: trap KIND`, and `NAME.out` holds the stdout expected before the trap.

The runner compares the error code and line. If `NAME.err` exists, it holds the exact expected stderr (both lines), and that is compared too. A fail file may also give the column, as `// expect: error CODE LINE:COL`; then the column is compared too.
