# MotL slice 1: error messages

Error messages are part of the spec. All three compilers print exactly the same text, so a person can learn MotL from the messages alone, starting from an empty file. SPEC.md section 1 says where the text goes; this file says what it is.

## 1. Format

An error is exactly two lines on stderr:

```
error: CODE at LINE:COL: MESSAGE
  help: HELP
```

The second line starts with two spaces, then `help: `. MESSAGE says what is wrong, naming what was found. HELP teaches the rule and shows the right form.

## 2. How to read the templates

Templates are in plain-text blocks. Each entry is:

```
[key]
M: message template
H: help template
```

- Lines starting with `#` are comments: they say when the entry applies.
- **Everything after `M: ` or `H: ` is literal text**, including backticks, quotes, braces and backslashes, except placeholders.
- **A placeholder is `$` followed by `{`, a name, and `}`**, like `${name}`. It is replaced by the value described for it. A `$` never appears in a template except as part of a placeholder.
- Where several entries share a code, a list says which one applies. Take the first one that applies.

## 3. How values are shown

**`${found}`, a token:**

- an identifier, keyword, punctuation mark, integer or float: its source text inside backticks, like `` `count` ``, `` `while` ``, `` `(` ``, `` `42` ``, `` `1.5` ``
- a string literal: the words `a string`, no backticks
- the end of the file: the words `the end of the file`

**Types** (`${type}`, `${expected}`, `${actual}`): `` `i64` `` and `` `bool` `` in backticks; a string value as the words `a string`; an unknown type written in the source as its name in backticks.

**Signatures** (`${signature}`), always in backticks:

- a user function: `` `name(param: type, param: type): type` ``. Leave out `: type` when it returns nothing. With no parameters: `` `name()` `` or `` `name(): i64` ``. Types are their source text.
- built-ins: `` `add(i64, i64): i64` `` for every two-argument i64 operation (`add sub mul div_trunc div_floor rem mod wrap_add wrap_sub wrap_mul`), `` `neg(i64): i64` ``, `` `eq(i64, i64): bool` `` for every comparison (`eq ne lt le gt ge`), `` `and(bool, bool): bool` `` for `and` and `or`, `` `not(bool): bool` ``, `` `print(string)` ``, `` `print_i64(i64)` ``, `` `print_bool(bool)` ``, `` `exit(i64)` ``. Each with its own name, of course.

**`${args_n}` and `${args_m}`**, counts of arguments: `no arguments`, `1 argument`, or the number then `arguments` (`2 arguments`).

**`${U}`**, a code point: `U+` then at least four uppercase hex digits: `U+00E9`, `U+0007`, `U+1F600`.

**`${hex}`**: the same number in lowercase hex without leading zeros: `e9`, `7`, `1f600`, `0`.

**`${line}`**: a line number in digits.

## 4. File and whitespace errors

```
[not_utf8]
M: This file isn't valid UTF-8 text.
H: Save it as UTF-8. MotL source is plain ASCII text.

[not_nfc]
# ${U} is the first code point from U+0300 to U+036F in the file.
M: This file contains a combining mark, ${U}, so it isn't in NFC form.
H: Delete the mark. MotL source is plain ASCII text.

[bad_whitespace.final_newline]
M: The file doesn't end with a newline.
H: Add a newline after the last line.

[bad_whitespace.trailing_space]
M: This line ends with a space.
H: Delete the trailing spaces. Many editors can trim them when you save.

[bad_whitespace.tab]
# A tab outside a string.
M: Tabs aren't allowed in MotL source.
H: Indent with spaces, so the code looks the same in every editor.

[bad_whitespace.carriage_return]
M: This line ends with a carriage return, as Windows files do.
H: Save the file with plain newline line endings.
```

An empty file is not an error here: it has no functions, so it reports `missing_main`.

## 5. Lexing errors

### ascii_operator

`${ch}` is the character at the error position.

```
[ascii_operator.plus]
# +
M: `+` is not an operator in MotL.
H: Operations are written as calls: `add(aa, bb)`, not `aa + bb`.

[ascii_operator.minus]
# -
M: `-` is not an operator in MotL.
H: Write `sub(aa, bb)` to subtract. For a negative number, write `neg(5)`.

[ascii_operator.star]
# *
M: `*` is not an operator in MotL.
H: Write `mul(aa, bb)` to multiply.

[ascii_operator.slash]
# /  (a single slash: two slashes start a comment)
M: `/` is not an operator in MotL.
H: Write `div_trunc(aa, bb)` to divide rounding toward zero, or `div_floor(aa, bb)` to round down. Comments start with `//`.

[ascii_operator.percent]
# %
M: `%` is not an operator in MotL.
H: Write `rem(aa, bb)` for a remainder with the sign of `aa`, or `mod(aa, bb)` for one with the sign of `bb`.

[ascii_operator.less]
# <
M: `<` is not an operator in MotL.
H: Write `lt(aa, bb)` for less than, or `le(aa, bb)` for less than or equal.

[ascii_operator.greater]
# >
M: `>` is not an operator in MotL.
H: Write `gt(aa, bb)` for greater than, or `ge(aa, bb)` for greater than or equal.

[ascii_operator.equal_equal]
# = followed by =
M: `==` is not an operator in MotL.
H: Write `eq(aa, bb)` to compare. A single `=` gives a variable a value.

[ascii_operator.bang]
# !
M: `!` is not an operator in MotL.
H: Write `not(flag)`, or `ne(aa, bb)` for not equal.

[ascii_operator.ampersand]
# &
M: `&` is not an operator in MotL.
H: Write `and(aa, bb)`. Both arguments are always evaluated.

[ascii_operator.bar]
# |
M: `|` is not an operator in MotL.
H: Write `or(aa, bb)`. Both arguments are always evaluated.

[ascii_operator.bits]
# ^ or ~
M: `${ch}` is not an operator in MotL.
H: Bit operations aren't in MotL yet.

[ascii_operator.quote]
# '
M: `'` has no meaning in MotL.
H: Strings use double quotes: `"text"`.

[ascii_operator.hash]
# #
M: `#` has no meaning in MotL.
H: Comments start with `//`.

[ascii_operator.other]
# @, $, \ or `
M: `${ch}` has no meaning in MotL.
H: Delete it. MotL code uses letters, digits and a few punctuation marks.
```

### illegal_character

```
[illegal_character.non_ascii]
# A code point of U+0080 or above.
M: MotL code is plain ASCII, and this character is ${U}.
H: Names and code use ASCII only. Inside a string, write this character as `\u{${hex}}`.

[illegal_character.control]
# Any other illegal character.
M: This file contains an invisible control character, ${U}.
H: Delete it. Only spaces and newlines may separate code.
```

### bad_number

`${run}` is the longest sequence of characters from `0`-`9`, `A`-`Z`, `a`-`z`, `_` and `.` starting at the error position. `${lower}` is `${run}` in lowercase. `${stripped}` is `${run}` without its leading zeros (`0` if nothing is left). `${before}` is the part of `${run}` before its first `.`.

Take the first entry whose condition holds.

```
[bad_number.leading_zero]
# ${run} starts with 0 followed by a digit.
M: Numbers don't start with `0`: `${run}`.
H: Write `${stripped}`. For an octal number, write `0o${stripped}`.

[bad_number.uppercase_prefix]
# ${run} starts with 0X, 0O or 0B.
M: Number prefixes are lowercase: `0x`, `0o` and `0b`.
H: Write `${lower}`.

[bad_number.uppercase_hex]
# ${run} starts with 0x, and all of ${lower} is 0x followed by one or more of 0-9 and a-f.
M: Hex digits are lowercase: `${run}`.
H: Write `${lower}`.

[bad_number.hex]
# ${run} starts with 0x.
M: `${run}` is not a valid hex number.
H: After `0x`, use the digits `0` to `9` and the lowercase letters `a` to `f`.

[bad_number.octal]
# ${run} starts with 0o.
M: `${run}` is not a valid octal number.
H: After `0o`, use only the digits `0` to `7`.

[bad_number.binary]
# ${run} starts with 0b.
M: `${run}` is not a valid binary number.
H: After `0b`, use only the digits `0` and `1`.

[bad_number.decimal_point]
# ${run} contains a dot.
M: `${run}` is not a valid number.
H: MotL has whole numbers only so far. Write `${before}`.

[bad_number.letters]
# Anything else: digits running into letters or _.
M: A number can't run straight into letters: `${run}`.
H: Names start with a letter, and numbers stand alone. Separate them with a space or a comma.
```

### bad_identifier

`${run}` is the longest sequence of characters from `0`-`9`, `A`-`Z`, `a`-`z` and `_` starting at the error position. `${lower}` is `${run}` in lowercase. `${trimmed}` is `${run}` without leading and trailing underscores. `${collapsed}` is `${trimmed}` with every run of underscores replaced by one. `${len}` is the length of `${run}` in characters.

Take the first entry whose condition holds.

```
[bad_identifier.uppercase]
# ${run} contains an uppercase letter.
M: Names use lowercase letters only: `${run}`.
H: Write `${lower}`.

[bad_identifier.leading_underscore]
# ${run} starts with _ and contains a letter or digit.
M: Names can't start with `_`: `${run}`.
H: Names start with a letter. Write `${trimmed}`. A lone `_` is only for discarding a value.

[bad_identifier.underscores]
# ${run} is made of underscores only (two or more).
M: `${run}` is not a name.
H: Write `_ = value;` to discard a value, or use a name that starts with a letter.

[bad_identifier.too_short]
# ${run} is one character long.
M: Names need at least 2 characters: `${run}`.
H: A single letter is easy to misread. Use a word like `count`, or write `${run}${run}`.

[bad_identifier.too_long]
# ${run} is longer than 31 characters.
M: Names can be at most 31 characters long, and this one has ${len}.
H: Shorten it.

[bad_identifier.double_underscore]
# ${run} contains __.
M: Names can't contain `__`: `${run}`.
H: Use single underscores between words: `${collapsed}`.

[bad_identifier.trailing_underscore]
# ${run} ends with _.
M: Names can't end with `_`: `${run}`.
H: Write `${trimmed}`.
```

### bad_string

The error position is the opening `"`. Scan the characters after it from left to right until the closing `"` that is not part of an escape. The first problem found is reported. If the string closes with no problem, decode it and check `bad_string.not_nfc`.

`${c}` is the character involved. In the escape entries, `${digits}` is the escape's hex digits as written, `${lower}` is `${digits}` in lowercase, and `${hex}` is its value in lowercase hex without leading zeros.

The escape checks, for `\u` followed by `{`, hex digits and `}`, apply in this order: uppercase, leading zero, then the value checks.

```
[bad_string.unclosed]
# A newline or the end of the file comes before the closing quote. This includes a \ directly before the newline or the end of the file.
M: This string has no closing `"` on its line.
H: A string ends on the line it starts. Add `"` at its end. For a line break in the text, write `\n`.

[bad_string.non_ascii]
# A code point of U+0080 or above.
M: The character `${c}` must be written as an escape in a string.
H: Write `\u{${hex}}`. Strings spell every character outside printable ASCII as an escape, so each string has one spelling.

[bad_string.tab]
# A tab character.
M: A tab inside a string must be written as an escape.
H: Write `\t`.

[bad_string.control]
# Any other control character (below U+0020, or U+007F).
M: This string contains an invisible control character, ${U}.
H: Write it as `\u{${hex}}`.

[bad_string.unknown_escape]
# \ followed by a printable ASCII character ${c} (space through ~) that is not n, t, \, " or u.
# A \ followed by anything else is not reported itself: the scan moves on to the character after it, which then hits one of the other entries (a tab, a control character, a non-ASCII character, or the end of the line).
M: `\${c}` is not an escape.
H: The escapes are `\n`, `\t`, `\\`, `\"` and `\u{...}`.

[bad_string.escape_no_brace]
# \u not followed by {.
M: `\u` needs braces around its hex digits.
H: Write it like `\u{e9}`.

[bad_string.escape_no_digits]
# \u{ not followed by one or more hex digits (0-9, a-f, A-F) and then }.
M: `\u{` needs hex digits and a closing `}`.
H: Write it like `\u{e9}`.

[bad_string.escape_uppercase]
M: Escapes use lowercase hex digits: `\u{${digits}}`.
H: Write `\u{${lower}}`.

[bad_string.escape_leading_zero]
# The digits start with 0 and are not exactly 0.
M: Escapes don't use leading zeros: `\u{${digits}}`.
H: Write `\u{${hex}}`.

[bad_string.escape_quote]
# The value is 22 (hex).
M: Write a quote as `\"`, not as `\u{22}`.
H: Each character has exactly one spelling in a string.

[bad_string.escape_backslash]
# The value is 5c.
M: Write a backslash as `\\`, not as `\u{5c}`.
H: Each character has exactly one spelling in a string.

[bad_string.escape_printable]
# The value is from 20 to 7e; ${c} is that character.
M: `\u{${hex}}` is the character `${c}`, which is written directly.
H: Write `${c}`. Each character has exactly one spelling in a string.

[bad_string.escape_tab]
# The value is 9.
M: Write a tab as `\t`, not as `\u{9}`.
H: Each character has exactly one spelling in a string.

[bad_string.escape_newline]
# The value is a.
M: Write a newline as `\n`, not as `\u{a}`.
H: Each character has exactly one spelling in a string.

[bad_string.escape_surrogate]
# The value is from d800 to dfff.
M: `\u{${hex}}` is a surrogate, not a character.
H: Use the character's own code point.

[bad_string.escape_too_big]
# The value is above 10ffff.
M: `\u{${hex}}` is past the last Unicode character, U+10FFFF.
H: Check the code point.

[bad_string.not_nfc]
# After decoding, the string contains a code point from U+0300 to U+036F; ${U} is the first.
M: This string contains a combining mark, ${U}, so it isn't in NFC form.
H: Write the combined character as one code point instead: for é, `\u{e9}`.
```

## 6. Parsing errors

```
[literal_overflow]
# ${text} is the literal's source text.
M: The number `${text}` is too big for `i64`.
H: The largest `i64` is 9223372036854775807.
```

### syntax_error

Each place in the grammar where parsing can fail has its own entry. `${found}` is the token found (section 3).

**Keyword rule.** For the entries marked `(name)`, if `${found}` is a keyword, the help line is instead:

```
H: ${found} is a keyword, so it can't be used as a name. Pick another name.
```

```
[syntax.program_foreign]
# At the top level, where a function must start with fn, ${found} is an identifier, and its text ${name} is one of: def func function fun proc sub int void.
M: MotL functions start with `fn`, not `${name}`.
H: Write `fn main() {` to start the main function, and `}` to end it.

[syntax.program]
# At the top level, where a function must start with fn (when syntax.program_foreign doesn't apply).
M: Expected `fn` to start a function, found ${found}.
H: Code goes inside functions, and every program starts in `main`. Write `fn main() {` before your code and `}` after it.

[syntax.fn_name] (name)
# After fn.
M: Expected a function name after `fn`, found ${found}.
H: Function names are lowercase words like `greet` or `add_tax`.

[syntax.fn_paren]
# After fn ${name}.
M: Expected `(` after `fn ${name}`, found ${found}.
H: Every function has parentheses for its parameters, even when there are none: `fn ${name}() {`.

[syntax.param_first] (name)
# After the ( of a parameter list: a parameter name or ) was expected.
M: Expected a parameter name or `)`, found ${found}.
H: Parameters are written `name: type` and separated by commas: `fn area(width: i64, height: i64): i64 {`.

[syntax.param_next] (name)
# After a , in a parameter list.
M: Expected a parameter name after `,`, found ${found}.
H: Parameters are written `name: type` and separated by commas: `fn area(width: i64, height: i64): i64 {`.

[syntax.param_colon]
# After the parameter name ${name}.
M: Expected `:` after the parameter `${name}`, found ${found}.
H: Each parameter has a type: `${name}: i64` or `${name}: bool`.

[syntax.type]
# Where a type was expected: in a parameter, a result, a let or a var.
M: Expected a type, found ${found}.
H: The types are `i64` for whole numbers and `bool` for `true` or `false`.

[syntax.param_after]
# After the type of parameter ${name}: , or ) was expected.
M: Expected `,` or `)` after the parameter `${name}`, found ${found}.
H: Separate parameters with commas and close the list with `)`.

[syntax.fn_body]
# After the ) of the parameter list of function ${name}: { or : was expected.
M: Expected `{` to start the body of `${name}`, found ${found}.
H: The body is a block in braces after the parameters. To return a value, put its type first: `): i64 {`.

[syntax.fn_body_after_type]
# After the result type of function ${name}: { was expected.
M: Expected `{` to start the body of `${name}`, found ${found}.
H: The body is a block in braces after the result type.

[syntax.block_eof]
# A statement or } was expected, and ${found} is the end of the file.
# ${line} is the line of the { that opened the innermost unclosed block.
M: The file ended inside the block that opens on line ${line}.
H: Add `}` to close it. Every `{` needs a matching `}`.

[syntax.block_fn]
# A statement or } was expected, and ${found} is fn. ${line} as in syntax.block_eof.
M: Found `fn` inside the block that opens on line ${line}.
H: Functions can't be nested. Close the block with `}` first.

[syntax.statement]
# A statement or } was expected (any other token).
M: Expected a statement or `}`, found ${found}.
H: A statement is a `let`, `var`, assignment, `if`, `while`, `return` or call, such as `print("hi\n");`. A block ends with `}`.

[syntax.foreign_loop]
# A statement starts with the identifier ${name}, and ${name} is one of: for loop do until repeat foreach. This applies whatever token comes next.
# The error is at ${name} itself, as for every syntax.foreign_* entry.
M: MotL has no `${name}` loop.
H: Loops are written `while condition { ... }`, for example `while lt(count, 10) { ... }`.

[syntax.foreign_switch]
# A statement starts with the identifier ${name}, and ${name} is one of: switch match case select. This applies whatever token comes next.
M: MotL has no `${name}` statement yet.
H: Use `if`, `else if` and `else`.

[syntax.foreign_const]
# A statement starts with the identifier ${name}, the next token is neither ( nor =, and ${name} is one of: const final static val.
M: MotL has no `${name}`.
H: Use `let` for a value that never changes: `let limit: i64 = 10;`.

[syntax.foreign_type]
# A statement starts with the identifier ${name}, the next token is neither ( nor =, and ${name} is one of: int long short float double string char auto mut integer number boolean.
M: In MotL the type comes after the name, not before it.
H: Write `let count: i64 = 0;`. Use `var` instead of `let` if it will change.

[syntax.foreign_elif]
# A statement starts with the identifier ${name}, and ${name} is one of: elif elsif elseif. This applies whatever token comes next.
M: MotL writes `${name}` as `else if`.
H: Write `} else if condition {`.

[syntax.after_builtin]
# A statement starts with the identifier ${name}, the next token is neither ( nor =, and ${name} is a built-in operation's name (SPEC.md section 7).
M: Expected `(` after `${name}`, found ${found}.
H: Calls always have parentheses around their arguments, even `print`: `${name}(...);`.

[syntax.after_name]
# A statement starts with the identifier ${name}, and the next token is neither ( nor =, and no entry above applies.
M: Expected `(` or `=` after `${name}`, found ${found}.
H: To call a function, put its arguments in parentheses: `${name}(...);`. To change a variable, write `${name} = value;`.

[syntax.decl_name] (name)
# After let or var; ${kw} is that keyword.
M: Expected a name after `${kw}`, found ${found}.
H: Write `${kw} name: type = value;`, with a lowercase name like `count`.

[syntax.decl_colon]
# After ${kw} ${name}.
M: Expected `:` and a type after `${kw} ${name}`, found ${found}.
H: Every variable has a type: `${kw} ${name}: i64 = 0;`.

[syntax.decl_equals]
# After ${kw} ${name}: ${type}, where ${type} is the type's source text.
M: Expected `=` and a starting value after `${kw} ${name}: ${type}`, found ${found}.
H: Every variable starts with a value: `${kw} ${name}: ${type} = ...;`.

[syntax.discard_equals]
# After _ at the start of a statement.
M: Expected `=` after `_`, found ${found}.
H: `_ = value;` discards a value you don't need.

[syntax.value_float]
# A value was expected, and ${found} is a float.
M: Expected a value, found ${found}.
H: MotL has whole numbers only so far. Write a number without a decimal point.

[syntax.value_paren]
# A value was expected, and ${found} is (.
M: Expected a value, found `(`.
H: Parentheses only follow a function's name. Conditions need none: `if lt(aa, bb) {`.

[syntax.argument]
# A value was expected right after the ( or a , of a call to ${name} (after ( a ) is also accepted).
M: Expected an argument in the call to `${name}`, found ${found}.
H: Arguments are values separated by commas, like `add(1, 2)`.

[syntax.return]
# After return, the next token is neither ; nor the start of a value (an integer, string, true, false or identifier).
M: Expected `;` or a value after `return`, found ${found}.
H: Write `return;` to leave a function, or `return value;` to give a value back.

[syntax.value]
# A value was expected anywhere else: after = or as a condition.
M: Expected a value, found ${found}.
H: A value is a number like `42`, `true` or `false`, a variable name, or a call like `add(1, 2)`.

[syntax.call_after]
# After an argument of a call to ${name}: , or ) was expected.
M: Expected `,` or `)` in the call to `${name}`, found ${found}.
H: Separate arguments with commas and close the call with `)`.

[syntax.semicolon]
# The ; at the end of a statement.
M: Expected `;` to end the statement, found ${found}.
H: Every statement except `if` and `while` ends with `;`.

[syntax.cond_block]
# After the condition of if or while; ${kw} is that keyword.
M: Expected `{` after the condition of `${kw}`, found ${found}.
H: The body of `${kw}` is always a block in braces: `${kw} done { ... }`.

[syntax.else]
# After else.
M: Expected `{` or `if` after `else`, found ${found}.
H: Write `else { ... }` or `else if condition { ... }`.
```

`syntax.value_float` and `syntax.value_paren` take priority over `syntax.argument`, `syntax.value` and `syntax.return`.

## 7. Checking errors

`${name}` is the name involved, `${fn}` the function being checked. `${kind}` is `function`, `parameter` or `variable`. `${line}` is the line of the earlier declaration.

### Names

```
[reserved_name.builtin]
M: `${name}` is the name of a built-in operation, so it can't name a ${kind}.
H: Pick another name, like `my_${name}`.

[reserved_name.future]
# ${name} is one of the reserved words in SPEC.md section 6: for loop do until repeat foreach switch match case select elif elsif elseif.
M: `${name}` is reserved, so it can't name a ${kind}.
H: MotL may use this word one day. Pick another name.

[reserved_name.type]
# ${name} is i64, bool or str.
M: `${name}` is a type name, so it can't name a ${kind}.
H: Pick another name.

[unknown_type]
# ${name} is the type's source text.
M: `${name}` is not a type.
H: The types are `i64` for whole numbers and `bool` for `true` or `false`.

[duplicate_function]
M: A function named `${name}` already exists, on line ${line}.
H: Each function needs its own name.

[shadowing.function]
# The name already belongs to a function.
M: `${name}` is already the name of a function, on line ${line}.
H: A name means one thing. Pick another name for this one.

[shadowing.local]
# The name is already a parameter or local in this function.
M: `${name}` is already declared in this function, on line ${line}.
H: A name means one thing within a function, even in separate blocks. Pick another name.
```

### unknown_name

"Declared in this function" means a parameter, `let` or `var` with that name exists anywhere in `${fn}`. For those entries `${line}` is the line of that declaration (the first, if there are several).

A name used as a value, as an assignment's target, or after `_ =`. Take the first that applies.

```
[unknown_name.function_as_value]
# The name is a user function or a built-in.
M: `${name}` is a function, not a value.
H: Call it to get its result: `${name}(...)`.

[unknown_name.own_declaration]
# The name is declared by the very let or var statement that uses it, as in `let xx: i64 = xx;`.
M: `${name}` can't be used in its own declaration.
H: A variable exists only after its declaration. Start it with a different value.

[unknown_name.before_declaration]
# Declared in this function, on a later line or later on the same line.
M: `${name}` is used before it is declared, on line ${line}.
H: Move the declaration above this line.

[unknown_name.out_of_scope]
# Declared in this function, earlier, inside a block that has ended.
M: `${name}` was declared inside a block on line ${line}, and that block has ended.
H: Declare it before the block to use it after the block.

[unknown_name.suggest]
# There is a suggestion ${s} (see below).
M: Nothing named `${name}` exists here.
H: Did you mean `${s}`?

[unknown_name.assign_target]
# The name is the target of an assignment.
M: Nothing named `${name}` exists here.
H: Declare it first with `var`: `var ${name}: i64 = 0;`.

[unknown_name.value]
M: Nothing named `${name}` exists here.
H: Declare it first: `let ${name}: i64 = 0;`.
```

A name being called. Take the first that applies.

```
[unknown_name.call_variable]
# The name is declared in this function.
M: `${name}` is a variable, so it can't be called.
H: Only functions are called. Operations are functions too, like `add(aa, bb)`.

[unknown_name.call_suggest]
# There is a suggestion ${s}.
M: There is no function named `${name}`.
H: Did you mean `${s}`?

[unknown_name.call]
M: There is no function named `${name}`.
H: Define it with `fn ${name}() { ... }`, or check the list of operations.
```

**Suggestions.** For a call, first look the name up in this table:

```
println printf puts echo write console_log    -> print
print_int print_num print_number print_integer -> print_i64
plus                                           -> add
minus subtract                                 -> sub
times multiply                                 -> mul
div divide                                     -> div_trunc
modulo                                         -> mod
equals equal is_equal                          -> eq
less less_than                                 -> lt
greater greater_than                           -> gt
negate                                         -> neg
quit                                           -> exit
```

Otherwise the candidates are, for a call, every built-in and user function name; for a value, every parameter and local visible at that point. The suggestion is the candidate with the smallest Levenshtein distance to the name (inserting, deleting or replacing one character costs 1), if that distance is 1 or 2. Ties go to the candidate that comes first in byte order. If no candidate is within 2, there is no suggestion.

### Variables

`${t}` is the variable's declared type as written, without backticks.

```
[unused_variable.parameter]
M: The parameter `${name}` is never used.
H: Every parameter must be read. Use it, remove it, or write `_ = ${name};` to ignore it on purpose.

[unused_variable.write_only]
# A local that is assigned somewhere but never read.
M: `${name}` is changed, but its value is never read.
H: Every variable must be read. Use it, remove it, or write `_ = ${name};` to ignore it on purpose.

[unused_variable.local]
M: `${name}` is never used.
H: Every variable must be read. Use it, remove it, or write `_ = ${name};` to ignore it on purpose.

[var_never_assigned]
M: `${name}` is a `var`, but it never changes.
H: If it should change, assign it somewhere, like `${name} = ...;`. If it shouldn't, declare it with `let`: `let ${name}: ${t} = ...;`.

[not_assignable.let]
M: `${name}` was declared with `let` on line ${line}, so it can't change.
H: To change it, declare it with `var`: `var ${name}: ${t} = ...;`.

[not_assignable.parameter]
M: `${name}` is a parameter, and parameters can't change.
H: Copy it into a variable first: `var current: ${t} = ${name};`.

[not_assignable.function]
# The name is a user function or a built-in.
M: `${name}` is a function, so it can't be assigned.
H: Only variables declared with `var` can change.
```

### Calls and types

`${i}` is an argument's position, counting from 1. `${kw}` is `if` or `while`.

```
[wrong_arity]
M: `${name}` takes ${args_n}, but this call gives ${args_m}.
H: It is written ${signature}.

[type_mismatch.print_argument]
# The argument of print is not a string.
M: Argument 1 of `print` must be a string, but this is ${actual}.
H: `print` prints text. For a number use `print_i64(...)`, and for a bool `print_bool(...)`.

[type_mismatch.string_argument]
# A string passed to any function other than print.
M: Argument ${i} of `${name}` must be ${expected}, but this is a string.
H: Only `print` takes a string. It is written ${signature}.

[type_mismatch.argument]
M: Argument ${i} of `${name}` must be ${expected}, but this is ${actual}.
H: It is written ${signature}.

[type_mismatch.string]
# A string anywhere other than an argument.
M: A string can only be the argument of `print`.
H: MotL has no string type yet, so strings can only be printed.

[type_mismatch.condition]
M: The condition of `${kw}` must be `bool`, but this is ${actual}.
H: MotL doesn't treat numbers as true or false. Compare instead: `${kw} ne(count, 0) {`.

[type_mismatch.declaration]
# The value of a let or var.
M: `${name}` is declared ${type}, but its value is ${actual}.
H: Change the type or the value so they match.

[type_mismatch.assignment]
M: `${name}` is ${type}, but the new value is ${actual}.
H: A variable keeps the type it was declared with.

[type_mismatch.return_value]
M: `${fn}` returns ${type}, but this value is ${actual}.
H: The returned value must match the function's result type.

[type_mismatch.return_missing]
# return; in a function with a result type.
M: `${fn}` returns ${type}, so `return` needs a value.
H: Write `return` followed by a value, then `;`.

[type_mismatch.return_extra]
# return with a value in a function without a result type.
M: `${fn}` has no result type, so `return` can't carry a value.
H: To return a value, declare its type: `fn ${fn}(...): i64 {`. Otherwise write `return;`.

[void_value.discard]
# After _ =.
M: `_ =` discards a value, but `${name}` gives none.
H: Call it on its own instead: `${name}(...);`.

[void_value]
M: `${name}` gives no value, so it can't be used here.
H: It only does something. Call it as its own statement: `${name}(...);`.

[unused_result]
M: The result of `${name}` is thrown away.
H: Use it, or discard it on purpose with `_ = ${name}(...);`.
```

### Flow and program

```
[unreachable_code]
M: This statement can never run.
H: The code before it always returns. Delete it or move it above the `return`.

[missing_return]
M: `${fn}` can reach its end without returning ${type}.
H: Every path through it must end in `return`. Add a `return` before this `}`.

[missing_main]
M: This program has no `main` function.
H: Every program starts in `main`. Add: `fn main() { print("hello\n"); }`.

[bad_main.parameters]
M: `main` can't have parameters.
H: Write `fn main() {`. A program gets no input in this version.

[bad_main.result]
M: `main` can't return a value.
H: Write `fn main() {`. To end with a status code, call `exit(code);`.

[recursion.self]
# A function calling itself.
M: `${fn}` calls itself.
H: MotL has no recursion, so every program's stack use is known. Use a `while` loop instead.

[recursion.cycle]
# ${fn} contains the reported call; ${callee} is the function it calls.
M: `${fn}` calls `${callee}`, which leads back to `${fn}`.
H: MotL has no recursion, so every program's stack use is known. Use a `while` loop instead.
```
