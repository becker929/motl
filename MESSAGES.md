# MotL v0.11: error messages

Error messages are part of the spec. The compiler prints exactly this text, so a person can learn MotL from the messages alone, starting from an empty file. SPEC.md section 1 says where the text goes; this file says what it is.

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

**Types** (`${type}`, `${expected}`, `${actual}`): the type as MotL writes it, in backticks: `` `i64` ``, `` `u8` ``, `` `array 4 of u8` ``, `` `slice of u8` ``, `` `optional i64` ``, `` `point` ``, `` `http.request` `` (another module's type, by its use name), `` `file` ``. Except:

- a string literal: the words `a string`
- an integer literal that has no type yet: the words `a whole number`. That includes a literal where the expected type isn't a number, as in `print(text: 42)` or `if 1 then`: it can't take that type, so it never gets one.
- a float literal that has no type yet: the words `a float`, by the same rule
- an unknown type written in the source: its name in backticks
- `none` where something else is expected: `` `none` ``
- an array literal where no array is expected: its type with the elements' default types, like `` `array 2 of i64` ``; `fill(...)` there: the words `an array`

`${expected_bare}`, `${type_bare}` and `${t}` are the type's text with no backticks.

When a built-in operation accepts several types (SPEC.md section 6), `${expected}` for argument 1 names the group, without backticks: `a number` (num), `an integer` (int), `an unsigned integer` (uint), `a signed integer or float` (negate, absolute), `a float` (divide, fused_multiply_add, power, and the math operations of one argument), `a number, bool or choice` (equal, not_equal), `an integer or bool` (expect_equal), `an array or slice` (length, swap_elements), `an optional` (is_some). For later arguments, it is the shared type: argument 1's type, or the expected type the literals took (and the entry is `type_mismatch.operands`). A string argument never sets the shared type.

**Signatures** (`${signature}`), always in backticks unless noted:

- a user function: `` `name takes view param: type, edit param: type returns type fails error` ``. Leave out ` takes ...` when it has no parameters, ` returns type` when it returns nothing, and ` fails error` when it can't fail: with none of them, `` `name` ``. Types are written as above.
- runtime functions: as for user functions, from their signatures in SPEC.md section 9, like `` `file_read takes edit handle: file, edit buffer: slice of u8 returns u64 fails file_error` ``. The list built-ins the same way, from their signatures in SPEC.md section 6, with `T` as written there: `` `list_add takes edit items: list of T, view value: T fails memory_error` ``.
- built-ins with fixed types: `` `and(bool, bool)`, which returns `bool` `` (and `or`), `` `not(bool)`, which returns `bool` ``, `` `print takes view text: string` ``, `` `print_i64 takes view value: i64` ``, `` `print_u64 takes view value: u64` ``, `` `print_bool takes view value: bool` ``, `` `print_f32 takes view value: f32` ``, `` `print_f64 takes view value: f64` ``, `` `print_bytes takes view bytes: slice of u8` ``, `` `exit takes view code: i64` ``, `` `expect takes view condition: bool` ``, `` `trap takes view reason: string` ``, `` `length takes view values: array returns u64` ``, `` `is_some takes view value: optional returns bool` ``, `` `swap_elements takes edit values: array, view first: u64, view second: u64` ``, `` `copy_bytes takes edit destination: slice of u8, view position: u64, view source: slice of u8 returns u64 fails format_error` ``, `` `bytes_of takes view text: string` ``, `` `fill takes view value` ``.
- built-ins over several types, as a phrase:
  - `add subtract multiply`: `` `add(..., ...)`, where both are the same number type ``
  - `wrap_add wrap_subtract wrap_multiply divide_truncate divide_floor remainder modulo`: `` `divide_truncate(..., ...)`, where both are the same integer type ``
  - `divide`: `` `divide(..., ...)`, where both are the same float type ``
  - `negate`: `` `negate(...)`, where it is a signed integer or a float ``
  - `bit_and bit_or bit_exclusive_or shift_left shift_right`: `` `shift_left(..., ...)`, where both are the same unsigned type ``
  - `bit_not`: `` `bit_not(...)`, where it is an unsigned type ``
  - `fused_multiply_add`: `` `fused_multiply_add(..., ..., ...)`, where all three are the same float type ``
  - `square_root sine cosine tangent hyperbolic_tangent exponential logarithm logarithm_10 floor ceiling round`: `` `sine(...)`, where it is a float ``
  - `power`: `` `power(..., ...)`, where both are the same float type ``
  - `absolute`: `` `absolute(...)`, where it is a signed integer or a float ``
  - `minimum maximum`: `` `minimum(..., ...)`, where both are the same number type ``
  - `equal not_equal`: `` `equal(..., ...)`, where both are the same number type, `bool`, or choice ``
  - `less less_or_equal greater greater_or_equal`: `` `less(..., ...)`, where both are the same number type ``
  - `expect_equal`: `` `expect_equal(got: ..., expected: ...)`, where both are the same integer type or `bool` ``

  Each with its own name, of course.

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
M: This file isn't in Unicode NFC form.
H: Save it normalized to NFC (most editors can). MotL source is plain ASCII text, so it is always NFC.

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
H: Operations are written as calls: `add(count, 1)`, not `count + 1`.

[ascii_operator.minus]
# -
M: `-` is not an operator in MotL.
H: Write `subtract(total, 1)` to subtract. For a negative number, write `negate(5)`.

[ascii_operator.star]
# *
M: `*` is not an operator in MotL.
H: Write `multiply(width, height)` to multiply.

[ascii_operator.slash]
# /  (a single slash: two slashes start a comment)
M: `/` is not an operator in MotL.
H: Write `divide_truncate(total, count)` to divide rounding toward zero, or `divide_floor(total, count)` to round down. Comments start with `//`.

[ascii_operator.percent]
# %
M: `%` is not an operator in MotL.
H: Write `remainder(total, count)` for a remainder with the sign of `total`, or `modulo(total, count)` for one with the sign of `count`.

[ascii_operator.less]
# <
M: `<` is not an operator in MotL.
H: Write `less(count, 10)` for less than, or `less_or_equal(count, 10)` for less than or equal.

[ascii_operator.greater]
# >
M: `>` is not an operator in MotL.
H: Write `greater(count, 10)` for greater than, or `greater_or_equal(count, 10)` for greater than or equal.

[ascii_operator.equal_equal]
# = followed by =
M: `==` is not an operator in MotL.
H: Write `equal(count, 10)` to compare. A single `=` gives a new name its first value.

[ascii_operator.bang]
# !
M: `!` is not an operator in MotL.
H: Write `not(ready)`, or `not_equal(count, 10)` for not equal.

[ascii_operator.ampersand]
# &
M: `&` is not an operator in MotL.
H: Write `and(ready, open)`. The second argument is evaluated only when the first is `true`.

[ascii_operator.bar]
# |
M: `|` is not an operator in MotL.
H: Write `or(ready, open)`. The second argument is evaluated only when the first is `false`.

[ascii_operator.bits]
# ^ or ~
M: `${ch}` is not an operator in MotL.
H: Bit operations are named calls on unsigned integers: `bit_exclusive_or(flags, mask)` for `^`, `bit_not(flags)` for `~`.

[ascii_operator.hash]
# #
M: `#` has no meaning in MotL.
H: Comments start with `//`.

[ascii_operator.other]
# @, $, \ or `
M: `${ch}` has no meaning in MotL.
H: Delete it. MotL code uses letters, digits and a few punctuation marks.

[ascii_operator.bracket]
# [ or ]
M: `${ch}` has no meaning in MotL.
H: MotL writes arrays with words: the type `array 4 of u8`, the value `array(1, 2, 3, 4)`, and `items at 0` for an element.

[ascii_operator.brace]
# { or }
M: `${ch}` has no meaning in MotL.
H: Blocks are written with words: `if ready then`, the statements on the lines after it, then `end if`. A struct value starts with `make`: `make point(east: 1, north: 2)`.

[ascii_operator.question]
# ?
M: `?` has no meaning in MotL.
H: An optional type is written `optional i64`, and a value in it `some count`.

[ascii_operator.dot_dot]
# . followed by .
M: `..` has no meaning in MotL.
H: A range is written `low until high`: `for index in 0 until 10 do`. A slice is `items from low until high`.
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
H: A float has digits on both sides of its point and no exponent, like `1.0` or `0.25`. A whole number has no point: `${before}`.

[bad_number.grouping]
# Digits joined by _ in groups of the wrong size. ${grouped} is the run grouped as SPEC.md section 3 says.
M: The digits of `${run}` are grouped wrongly.
H: Group digits from the right, by threes in decimal and octal and by fours in hex and binary: `${grouped}`. Or write them with no `_` at all.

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
H: A single letter is easy to misread. Use a whole word that says what it holds, like `count` or `index`.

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

[bad_string.escape_return]
# The value is d.
M: Write a carriage return as `\r`, not as `\u{d}`.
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
# After decoding, the string's value is not in NFC (SPEC.md section 2.1). Find the first position where the value and its NFC form differ; ${U} is the first code point of the value, at or after that position, whose canonical combining class is not 0. If there is none, ${U} is the code point at that position. (For `e\u{301}` it is U+0301.)
M: This string isn't in NFC form: ${U} combines with what comes before it.
H: Write the combined character as one code point instead: `\u{e9}`, not `e\u{301}`.
```

### bad_char

Character literals (SPEC.md section 3). The error is at the opening `'`.

```
[bad_char.empty]
# A ' followed by another ', a newline or the end of the file.
M: A character literal holds exactly one character.
H: Write one character between single quotes, like `'0'`, or an escape: `'\n'`, `'\''`. Strings use double quotes: `"text"`.

[bad_char.unclosed]
# One character or escape after ', then something other than '.
M: This character literal has no closing `'` after its one character.
H: A character literal is one character between single quotes, like `'0'`. For more than one, use a string: `"text"`.

[bad_char.non_ascii]
# A code point of U+0080 or above, written or escaped.
M: `${c}` is not one byte, so it can't be a character literal.
H: A character literal is one ASCII character, a `u8`. For other characters, use a string: `"\u{${hex}}"`.

[bad_char.control]
# A control character other than newline written directly.
M: This character literal contains an invisible control character, ${U}.
H: Write it as `'\u{${hex}}'`.

[bad_char.escape_double_quote]
# \" inside single quotes.
M: Write a double quote as `'"'`, not as `'\"'`.
H: Each character has exactly one spelling. Only `'` needs a backslash between single quotes: `'\''`.
```

## 6. Parsing errors

```
[literal_overflow]
# ${text} is the literal's source text.
M: The number `${text}` is too big for any integer type.
H: The largest integer type is `u64`, up to 18446744073709551615.

[nesting_too_deep]
# At the first token of the first statement, value or type deeper than level 200 (SPEC.md section 4.3).
M: This is nested more than 200 levels deep.
H: Move the inner part into a function, or name an inner value with `let` first. Each block, each value or type inside another, and each `else_if` is one level.
```

### syntax_error

Each place in the grammar where parsing can fail has its own entry. `${found}` is the token found (section 3). Where an entry names the function being called (`${name}` in `syntax.argument`, `syntax.call_after` and `syntax.call_end`), it is the callee's path as written: `print`, `http.parse`, `values at 0`. Where an entry names a block (`${word}` and `${line}`), it is the innermost block still open: its word (`function`, `test`, `if`, `while`, `for`, `match` or `otherwise`) and the line of the token that opened it.

**Keyword rule.** For the entries marked `(name)`, if `${found}` is a keyword, the help line is instead:

```
H: ${found} is a keyword, so it can't be used as a name. Pick another name.
```

**Top level**

```
[syntax.program_foreign]
# At the top level, where an item must start, ${found} is an identifier, and its text ${name} is one of: def func fun proc sub int void.
M: MotL functions start with `function`, not `${name}`.
H: Write `function main` to start the main function, and `end function` to end it.

[syntax.old_keyword]
# At the top level where an item must start, or where a statement starts, ${found} is an identifier whose text ${name} is one of MotL's old keywords: fn pub const enum var. ${keyword} is the keyword now: function public constant choice mutable. This applies whatever token comes next, and comes before every other entry for that place.
M: MotL writes `${name}` as `${keyword}`.
H: Keywords are whole words: `function`, `public`, `constant`, `choice` and `mutable`.

[syntax.program_use_late]
# At the top level, ${found} is use, after an item has been declared.
M: `use` must come before everything else in the file.
H: Move every `use` line to the top of the file.

[syntax.program]
# At the top level, where an item must start (when no entry above applies).
M: Expected `function` to start a function, found ${found}.
H: Code goes inside functions, and every program starts in `main`. Write `function main` before your code and `end function` after it. At the top level you can also declare `struct`, `choice`, `constant` and `test`.

[syntax.pub_item]
# After public.
M: Expected `function`, `realtime`, `struct`, `choice`, `number` or `constant` after `public`, found ${found}.
H: `public` makes a declaration visible to other modules: `public function parse takes view text: slice of u8`.

[syntax.use_name] (name)
# After use, or after a . in a use.
M: Expected a module name, found ${found}.
H: Name a module by its path under `src`, with dots: `use net.http;` for `src/net/http.motl`.

[syntax.use_after]
# After a part of a use path: . or ; was expected.
M: Expected `.` or `;` in the `use`, found ${found}.
H: A `use` names one module and ends with `;`: `use net.http;`.
```

**Functions**

```
[syntax.fn_name] (name)
# After function.
M: Expected a function name after `function`, found ${found}.
H: Function names are lowercase words like `greet` or `add_total`.

[syntax.recurses_depth]
# After recurses in a function's header: an integer or a name was expected.
M: Expected a number or a constant's name after `recurses`, found ${found}.
H: `recurses` says how many calls deep the function may go: `recurses 200`, or `recurses tree_depth` for a constant of the module.

[syntax.fn_paren]
# After function ${name}, ${found} is (.
M: MotL lists parameters after `takes`, without parentheses.
H: Write `function ${name} takes view width: i64, view height: i64`, or just `function ${name}` when it has none.

[syntax.param_first]
# After takes: view, edit or sink was expected, and ${found} is not a name (a name is mode_missing).
M: Expected a parameter after `takes`, found ${found}.
H: Each parameter is a mode, a name and a type, separated by commas: `function area takes view width: i64, view height: i64 returns i64`. The mode is `view`, `edit` or `sink`.

[syntax.param_next]
# After a , in a parameter list, as syntax.param_first.
M: Expected a parameter after `,`, found ${found}.
H: Each parameter is a mode, a name and a type, separated by commas: `function area takes view width: i64, view height: i64 returns i64`. The mode is `view`, `edit` or `sink`.

[syntax.param_mode] (name)
# After view, edit or sink in a parameter list; ${kw} is that keyword.
M: Expected a parameter name after `${kw}`, found ${found}.
H: The mode comes first, then the parameter: `${kw} buffer: array 64 of u8`.

[syntax.param_colon]
# After the parameter name ${name}.
M: Expected `:` after the parameter `${name}`, found ${found}.
H: Each parameter has a type: `${name}: i64` or `${name}: bool`.

[mode_missing]
# A parameter ${name} with no mode: a name right after takes or a comma in a function's header. At the name.
M: The parameter `${name}` doesn't say its mode.
H: Every parameter starts with how the function uses it: `view ${name}` when it only looks at it, `edit ${name}` when it changes the caller's value, or `sink ${name}` when it takes a handle over.
```

**Types**

```
[syntax.type]
# Where a type was expected (when no entry below applies).
M: Expected a type, found ${found}.
H: Types are names like `i64`, `u8`, `f64` and `bool`, arrays like `array 16 of u8`, slices like `slice of u8` (parameters only), optionals like `optional i64`, queues like `queue of u64`, and tables like `table of u32`.

[syntax.array_size]
# After array in a type: an integer was expected.
M: Expected the array's length after `array`, found ${found}.
H: An array type gives its length as a number, then its element type: `array 16 of u8`.

[syntax.array_of]
# After the length in an array type.
M: Expected `of` after the array's length, found ${found}.
H: Write the length, then `of` and the element type: `array 16 of u8`.

[syntax.slice_of]
# After slice in a type.
M: Expected `of` after `slice`, found ${found}.
H: A slice type names its element type: `slice of u8`.

[syntax.queue_of]
# After queue in a type.
M: Expected `of` after `queue`, found ${found}.
H: A queue type names the type of its messages: `queue of u64`.

[syntax.table_of]
# After table in a type.
M: Expected `of` after `table`, found ${found}.
H: A table type names the type of its values, which are found by byte keys: `table of u32`.

[syntax.list_of]
# After list in a type.
M: Expected `of` after `list`, found ${found}.
H: A list type names the type of its values: `list of u64`.

[syntax.type_after_dot] (name)
# After module. in a type.
M: Expected a type name after `.`, found ${found}.
H: A type from another module is written `module.name`, like `http.request`.
```

**Structs, choices, constants and tests**

```
[syntax.struct_name] (name)
M: Expected a struct name after `struct`, found ${found}.
H: A struct lists one field per line and closes with `end struct`: `struct point`, then `east: i64`, then `end struct`.

[syntax.field_first] (name)
# After struct ${name}: the first field was expected.
M: Expected a field name after `struct ${name}`, found ${found}.
H: Each field is on its own line, written `name: type`. A struct has at least one field.

[syntax.field_next] (name)
# After a field's type: a field name or end was expected.
M: Expected a field name or `end`, found ${found}.
H: Each field is on its own line, written `name: type`, with no commas. Close the struct with `end struct`.

[syntax.field_colon]
# After the field name ${name}.
M: Expected `:` after the field `${name}`, found ${found}.
H: Each field has a type: `${name}: i64`.

[syntax.enum_name] (name)
M: Expected a choice name after `choice`, found ${found}.
H: A choice lists one variant per line and closes with `end choice`: `choice color`, then `red`, `green` and `blue`, then `end choice`.

[syntax.variant_first] (name)
# After choice ${name}: the first variant was expected.
M: Expected a variant name after `choice ${name}`, found ${found}.
H: Each variant is a name on its own line. A choice has at least one.

[syntax.variant_next] (name)
# After a variant: a variant name or end was expected.
M: Expected a variant name or `end`, found ${found}.
H: Each variant is a name on its own line, with no commas between variants. Data follows `with`: `kick with pitch: f64`. Close the choice with `end choice`.

[syntax.variant_field] (name)
# After with, or after a comma in a variant's fields: a field name was expected. ${name} is the variant.
M: Expected a field name after `with`, found ${found}.
H: A variant's data is fields, each with its type: `${name} with pitch: f64, decay: f64`.

[syntax.const_name] (name)
M: Expected a name after `constant`, found ${found}.
H: Write `constant limit: u32 = 100;`.

[syntax.number_name] (name)
M: Expected a type name after `number`, found ${found}.
H: A number type names its base integer type: `number node_id is u32`.

[syntax.number_is]
# After number ${name}.
M: Expected `is` after `number ${name}`, found ${found}.
H: A number type names its base integer type: `number ${name} is u32`.

[syntax.number_base]
# After number ${name} is.
M: Expected an integer type after `number ${name} is`, found ${found}.
H: The base is one of `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32` and `u64`: `number ${name} is u32`.

[syntax.const_colon]
# After constant ${name}.
M: Expected `:` and a type after `constant ${name}`, found ${found}.
H: Every constant has a type: `constant ${name}: u32 = 100;`.

[syntax.const_equals]
# After constant ${name}: ${type}.
M: Expected `=` and a value after `constant ${name}: ${type}`, found ${found}.
H: Every constant has a value: `constant ${name}: ${type} = ...;`.

[syntax.test_name]
# After test: a string was expected.
M: Expected a description in quotes after `test`, found ${found}.
H: Write `test "adds two numbers"`, then the test's statements, then `end test`.

[syntax.end_word]
# After end: the word naming the block it closes, ${word}, was expected. ${line} is the line where that block opens.
M: Expected `${word}` after `end`, to close the `${word}` on line ${line}; found ${found}.
H: Each block closes with `end` and the word that opened it: `end ${word}`.
```

**Blocks and statements**

```
[syntax.block_eof]
# A statement or end was expected, and ${found} is the end of the file.
M: The file ended inside the `${word}` that starts on line ${line}.
H: Close it with `end ${word}`. Every block closes with `end` and its word.

[syntax.realtime_item]
# After realtime.
M: Expected `function` after `realtime`, found ${found}.
H: `realtime` marks a function that may run on an audio thread: `realtime function next_sample takes view phase: f64 returns f64`. Only a function can be real-time.

[syntax.block_fn]
# A statement or end was expected, and ${found} is function.
M: Found `function` inside the `${word}` that starts on line ${line}.
H: Functions can't be nested. Close the block with `end ${word}` first.

[syntax.block_item]
# A statement or end was expected, and ${found} is one of struct choice number use public test realtime.
M: Found ${found} inside the `${word}` that starts on line ${line}.
H: Declarations like this go at the top level of the file, outside every function.

[syntax.local_const]
# A statement or end was expected, and ${found} is constant.
M: `constant` declares constants at the top level, outside functions.
H: Inside a function, use `let` for a value that never changes: `let limit: i64 = 10;`.

[syntax.statement]
# A statement or end was expected (any other token).
M: Expected a statement or `end`, found ${found}.
H: A statement is a `let`, `mutable`, `set`, `if`, `while`, `for`, `match`, `together`, `return`, `break`, `continue` or call, such as `print(text: "hi\n");`. A block closes with `end`.

[syntax.foreign_loop]
# A statement starts with the identifier ${name}, and ${name} is one of: loop repeat foreach. This applies whatever token comes next.
# The error is at ${name} itself, as for every syntax.foreign_* entry.
M: MotL has no `${name}` loop.
H: Loops are written `while condition do` or `for count in 0 until 10 do`, and close with `end while` or `end for`.

[syntax.foreign_switch]
# A statement starts with the identifier ${name}, and ${name} is one of: switch case select. This applies whatever token comes next.
M: MotL has no `${name}` statement.
H: Use `match value`, with `when 1 then` for each case, or `if`, `else_if` and `else`.

[syntax.foreign_const]
# A statement starts with the identifier ${name}, the next token is none of (, =, . and at, and ${name} is one of: final static val.
M: MotL has no `${name}`.
H: Use `let` for a value that never changes: `let limit: i64 = 10;`.

[syntax.foreign_type]
# A statement starts with the identifier ${name}, the next token is none of (, =, . and at, and ${name} is one of: int long short float double string char auto mut integer boolean.
M: In MotL the type comes after the name, not before it.
H: Write `let count: i64 = 0;`. Use `mutable` instead of `let` if it will change.

[syntax.foreign_elif]
# A statement starts with the identifier ${name}, and ${name} is one of: elif elsif elseif. This applies whatever token comes next.
M: MotL writes `${name}` as `else_if`.
H: Write `else_if condition then`, inside the `if`.

[syntax.old_assign]
# A statement starts with names joined by . whose last part is ${name}, and the next token is =.
M: MotL changes a variable with `set`, not `=`.
H: Write `set ${name} to value;`. A single `=` only gives a new name its first value.

[syntax.after_builtin]
# A statement starts with the identifier ${name}, the next token is neither (, =, . nor at, and ${name} is a built-in operation's or runtime function's name.
M: Expected `(` after `${name}`, found ${found}.
H: Calls always have parentheses around their arguments, even `print`: `${name}(...);`.

[syntax.after_name]
# A statement starts with names joined by . whose last part is ${name}, and the next token is not (, and no entry above applies.
M: Expected `(` after `${name}`, found ${found}.
H: To call a function, put its arguments in parentheses: `${name}(...);`. To change a variable, write `set ${name} to value;`.

[syntax.after_dot] (name)
# After a . in a path or value.
M: Expected a name after `.`, found ${found}.
H: A dot is followed by a field, a choice variant or a module's item: `point.east`, `color.red`, `http.parse`.

[syntax.index]
# After at: an integer or a name was expected.
M: Expected an index after `at`, found ${found}.
H: An index is a number, a name or a call: `items at 0`, `items at index`. To index by anything else, name it first with `let`.

[syntax.slice_to]
# After the first value of a slice.
M: Expected `until` in the slice, found ${found}.
H: A slice is written `items from low until high`, and stops before `high`.

[syntax.of_place] (name)
# After `of` in a value or a `set` target: the name a place starts with was expected.
M: Expected a place after `of`, found ${found}.
H: `of` takes a field of one element: `closed of walk at place` is the field `closed` of the element `walk at place`.

[field_of.not_element]
# `FIELD of PLACE` where PLACE doesn't end in `at` and an index (SPEC.md section 7.3). At the `of`. ${field} is the field as written, ${name} the place.
M: `of` takes a field of one element, but `${name}` doesn't end in `at` and an index.
H: A field of anything else is written after a dot: `${name}.${field}`.

[field_of.slice]
# `FIELD of PLACE` where PLACE goes on with `from`: a slice. At the `from`. ${field} is the field as written.
M: A slice has no fields: `of` takes a field of one element.
H: Name one element with `at`: `${field} of values at index`.

[field_of.after_index]
# A `.` right after an index, in a value or a `set` target. At the `.`. ${name} is the place as written up to it.
M: A field of an element is written before it, with `of`, not after `${name}`.
H: Write the field first: `place of points at 0` is the field `place` of the element `points at 0`.

[syntax.decl_name] (name)
# After let or mutable; ${kw} is that keyword.
M: Expected a name after `${kw}`, found ${found}.
H: Write `${kw} name: type = value;`, with a lowercase name like `count`.

[syntax.decl_colon]
# After ${kw} ${name}.
M: Expected `:` and a type after `${kw} ${name}`, found ${found}.
H: Every variable has a type: `${kw} ${name}: i64 = 0;`.

[syntax.decl_equals]
# After ${kw} ${name}: ${type}, where ${type} is the type as section 4.2 of SPEC.md writes it (`i64`, `array 4 of u8`, `http.request`). The same goes for ${type} in syntax.const_equals and syntax.decl_end.
M: Expected `=` and a starting value after `${kw} ${name}: ${type}`, found ${found}.
H: Every variable starts with a value: `${kw} ${name}: ${type} = ...;`.

[syntax.decl_end]
# After the value of a let or mutable: ; or otherwise was expected.
M: Expected `;` to end the declaration of `${name}`, found ${found}.
H: A declaration ends with `;`. If the value can fail, handle it with `otherwise`: `${kw} ${name}: ${type} = ... otherwise`.

[syntax.set_target] (name)
# After set: a variable was expected.
M: Expected a variable after `set`, found ${found}.
H: Write `set count to value;`. The variable must be a `mutable`, or an `edit` parameter.

[syntax.set_to]
# After set and its path.
M: Expected `to` after `set ${name}`, found ${found}.
H: Write `set ${name} to value;`.

[syntax.discard_equals]
# After _ at the start of a statement.
M: Expected `=` after `_`, found ${found}.
H: `_ = value;` discards a value you don't need.

[syntax.semicolon]
# The ; at the end of a statement.
M: Expected `;` to end the statement, found ${found}.
H: Every statement ends with `;`, except those that hold other statements: `if`, `while`, `for`, `match`, `together`, and those with an `otherwise` handler.

[syntax.call_end]
# After the ) of a call statement: ; or otherwise was expected.
M: Expected `;` after the call to `${name}`, found ${found}.
H: A call statement ends with `;`. If the call can fail, handle it with `otherwise`: `${name}(...) otherwise`.

[syntax.together_call]
# In a together block (SPEC.md section 8.7), where a call was expected: after `together`, or after a call's `;` when ${found} is not `end`.
M: Expected a call in the `together` block, found ${found}.
H: A `together` block holds only calls, each run on its own thread: `together`, then lines like `play(edit notes);`, then `end together`.

[syntax.together_end]
# After the ) of a call in a together block: only ; may follow. ${found} is often `otherwise`.
M: Expected `;` after the call to `${name}`, found ${found}.
H: A call in a `together` block ends with `;` and has no handler: the function it calls can't fail. Handle failures inside that function.

[syntax.cond_then]
# After the condition of if or else if; ${kw} is that keyword.
M: Expected `then` after the condition of `${kw}`, found ${found}.
H: Write `${kw} done then`, with the statements on the lines after it.

[syntax.cond_do]
# After the condition of while.
M: Expected `do` after the condition of `while`, found ${found}.
H: Write `while running do`, with the statements on the lines after it, and close it with `end while`.

[syntax.for_name] (name)
# After for.
M: Expected a name after `for`, found ${found}.
H: Write `for count in 0 until 10 do`.

[syntax.for_in]
# After for ${name}.
M: Expected `in` after `for ${name}`, found ${found}.
H: Write `for ${name} in 0 until 10 do`.

[syntax.for_range]
# After the first value of a for range.
M: Expected `until` in the range of `for ${name}`, found ${found}.
H: A range is `low until high`, and stops before `high`: `for ${name} in 0 until 10 do`.

[syntax.for_do]
# After the range of a for.
M: Expected `do` after the range of `for ${name}`, found ${found}.
H: Write `for ${name} in 0 until 10 do`, with the statements on the lines after it, and close it with `end for`.

[syntax.match_open]
# After the value of match: the first when was expected.
M: Expected `when` after the value of `match`, found ${found}.
H: Each case is `when value then`, on its own line, followed by its statements. For numbers, end with `else`. Close the match with `end match`.

[syntax.arm_after]
# After a value in a when: , or then was expected.
M: Expected `,` or `then` after the value in `when`, found ${found}.
H: List values with commas, then `then`: `when 1, 2 then`.

[syntax.arm_as] (name)
# After as in a when: the name for the variant's data was expected.
M: Expected a name after `as`, found ${found}.
H: `as` names the variant's data: `when sound.kick as drum then`.

[syntax.arm_after_as]
# After the name that follows as: then was expected.
M: Expected `then` after the name, found ${found}.
H: `as NAME` comes last, right before `then`: `when sound.kick as drum then`.

[syntax.return]
# After return, the next token is neither ; nor the start of a value.
M: Expected `;` or a value after `return`, found ${found}.
H: Write `return;` to leave a function, or `return value;` to give a value back.

[syntax.fail]
# After fail, the next token is not the start of a value.
M: Expected an error value after `fail`, found ${found}.
H: Write `fail` and a variant of the function's error type: `fail parse_error.too_long;`.
```

**Values**

```
[syntax.value_paren]
# A value was expected, and ${found} is (.
M: Expected a value, found `(`.
H: Parentheses only hold a call's arguments. Conditions need none: `if less(count, 10) then`.

[syntax.argument]
# After the ( or a , of a call to ${name}, an argument was expected (after ( a ) is also accepted).
M: Expected an argument in the call to `${name}`, found ${found}.
H: An argument is a value, or a parameter's name and a value: `add(count, 1)`, `area(width: 3, height: 4)`. Pass a variable to be changed with `edit`: `swap_elements(edit values, first: 0, second: 1)`.

[syntax.mode_value]
# After edit or sink in an argument; ${kw} is that keyword.
M: Expected a variable after `${kw}`, found ${found}.
H: Write `${kw}` before the variable you pass: `fill_buffer(${kw} buffer: bytes);`.

[syntax.mode_after_label]
# After a label and its : in an argument, the next token is edit or sink; ${kw} is that keyword and ${label} the label.
M: `${kw}` goes before the label, not after it.
H: Write `${kw} ${label}: value`. The mode comes first, as in a parameter: `${kw} ${label}: buffer`.

[view_outside_header]
# `view` where an argument starts, in a call, a together call or a make, or right after an argument's label and its :. At the view.
M: `view` is written only in a function's header, not in a call or a `make`.
H: Pass the value with no mode: it goes to a `view` parameter. A call writes only `edit` and `sink`, the modes that can change the caller's variable.

[view_outside_header.field]
# `view` where a struct's field starts. At the view.
M: A struct's field takes no `view`.
H: Write the field `name: type`. A field isn't a parameter: only a slice or list field its struct changes says a mode, `edit`.

[syntax.call_after]
# After an argument of a call to ${name}: , or ) was expected.
M: Expected `,` or `)` in the call to `${name}`, found ${found}.
H: Separate arguments with commas and close the call with `)`.

[syntax.convert_to]
# After the value in convert, truncate or bitcast; ${kw} is that keyword.
M: Expected `to` after the value in `${kw}`, found ${found}.
H: Write the value, then the type: `${kw} count to u8`.

[syntax.array_paren]
# After array where a value was expected.
M: Expected `(` after `array`, found ${found}.
H: An array value lists its elements in parentheses: `array(1, 2, 3)`.

[syntax.array_after]
# After an element of an array literal: , or ) was expected.
M: Expected `,` or `)` in the array, found ${found}.
H: Separate elements with commas and close the array with `)`: `array(1, 2, 3)`.

[syntax.failure_outside]
# The keyword failure where a value was expected, outside every handler.
M: `failure` is only known inside an `otherwise` handler.
H: In `call(...) otherwise ... end otherwise`, `failure` holds the error the call failed with.

[syntax.make_name]
# After make: a struct's name was expected.
M: Expected a struct's name after `make`, found ${found}.
H: Write `make` and the struct's name, then its fields: `make point(east: 1, north: 2)`.

[syntax.make_paren]
# After make and the struct's name, ${name}.
M: Expected `(` after `make ${name}`, found ${found}.
H: List the fields in parentheses: `make ${name}(field: value)`.

[syntax.value]
# A value was expected anywhere else.
M: Expected a value, found ${found}.
H: A value is a number like `42` or `1.5`, `true` or `false`, a variable name, a call like `add(1, 2)`, or an array like `array(1, 2, 3)`.
```

`syntax.value_paren` takes priority over `syntax.value`, `syntax.return` and `syntax.fail`.


## 7. Checking errors

`${name}` is the name involved, `${fn}` the function being checked (for a test, the words `this test`, without backticks, replace `` `${fn}` ``). `${kind}` is `function`, `parameter`, `variable`, `struct`, `choice`, `constant` or `module name`. `${line}` is the line of the earlier declaration; when it is in another file of the package, `${line}` is `PATH line N`, like `src/net/http.motl line 4`.

### Names

```
[unknown_word.lexicon]
# ${word} is the first part of the name that isn't a word, and it is a word of the lexicon ${lexicon}, which the package doesn't use (SPEC.md section 7.5).
M: `${word}` is a word of the `${lexicon}` lexicon, which this package doesn't use.
H: Add it to `lexicons` in `motl.toml`, like `lexicons = ["${lexicon}"]`.

[unknown_word.repeated]
# ${word} is one letter written two or more times, like xx.
M: `${word}` is not a word.
H: Names are made of whole words, joined by `_`. Say what it holds, like `index`, `count` or `total`.

[unknown_word.file]
# In a single file.
M: `${word}` is not a word in MotL's lexicon.
H: Names are made of words from the files in `lexicon/`, joined by `_`. For words of your own, make the program a package and define them in its `glossary.txt`.

[unknown_word.package]
# In a package.
M: `${word}` is not a word in MotL's lexicon or this package's glossary.
H: Names are made of words from the files in `lexicon/`, joined by `_`. To add a word, define it in `glossary.txt`: `${word}: what it means`.

[reserved_name.builtin]
# ${name} is a built-in operation or runtime function.
M: `${name}` is the name of a built-in operation, so it can't name a ${kind}.
H: Pick another name, made of words that say what this ${kind} is for.

[reserved_name.future]
# ${name} is one of the reserved words in SPEC.md section 7.1: loop until repeat foreach switch case select elif elsif elseif.
M: `${name}` is reserved, so it can't name a ${kind}.
H: MotL may use this word one day. Pick another name.

[reserved_name.type]
# ${name} is a built-in type name (SPEC.md section 7.1).
M: `${name}` is a type name, so it can't name a ${kind}.
H: Pick another name.

[unknown_type.foreign]
# ${name} is one of: int long short char byte float double string str usize isize size_t uint int64 uint64 boolean.
M: `${name}` is not a MotL type.
H: MotL's types say their size: `i8` to `i64` and `u8` to `u64` for integers, `f32` and `f64` for floats, and `bool`. Text is bytes: `slice of u8`.

[unknown_type.suggest]
# ${name} is the type's source text, and there is a suggestion ${s}: the candidates are the built-in type names and the struct and choice names of this module, compared as for unknown_name.
M: `${name}` is not a type.
H: Did you mean `${s}`?

[unknown_type.nested_optional]
# A type optional T where T is itself an optional; ${type} is T, as in section 3. Reported at T.
M: An optional can't hold ${type}, another optional.
H: Write ${type}, with one `optional`. To tell two kinds of nothing apart, declare a choice.

[struct_needs_make]
# A call on a struct's name, ${name} as written, without make before it.
M: `${name}(...)` makes a struct value, so it needs `make` before it.
H: Write `make ${name}(...)`. The word tells a struct value from a call.

[variant_data.missing]
# A variant that carries data, written as a value without make. ${fields} are its fields with their types.
M: `${variant}` carries data, so its value is built with `make`.
H: Write `make ${variant}(...)`, with a value for each field: ${fields}.

[variant_data.none]
# make before a variant that carries no data. The error is at the variant's name.
M: `${variant}` carries no data, so it has no fields to fill in.
H: Write it without `make` and without parentheses: `${variant}`.

[make_not_struct]
# make before ${name}, which names no struct. The error is at make.
M: `make` builds a struct value, but `${name}` is not a struct.
H: To call a function, leave out `make`: `${name}(...)`.

[unknown_type.not_struct]
# A call ${name}(...) where ${name} is a built-in type or a choice: a type, but not a struct, so it can't make a struct value.
M: `${name}` is not a struct, so it has no fields to fill in.
H: A struct value is written with `make`, with a label for each field: `make point(east: 1, north: 2)`.

[unknown_type]
M: `${name}` is not a type.
H: The built-in types are `i8`-`i64`, `u8`-`u64`, `f32`, `f64` and `bool`. Declare your own with `struct` or `choice`.

[duplicate_function]
M: A function named `${name}` already exists, on line ${line}.
H: Each function needs its own name.

[duplicate_name]
# Two items with one name, not both functions; ${kind} is the earlier one's kind.
M: `${name}` is already the name of a ${kind}, on line ${line}.
H: Each declaration in a module needs its own name.

[duplicate_test]
# ${desc} is the description's text.
M: This module already has a test called "${desc}", on line ${line}.
H: Give each test its own description, so a failure says which one broke.

[shadowing.function]
# The name already belongs to an item of this module; ${kind} is its kind.
M: `${name}` is already the name of a ${kind}, on line ${line}.
H: A name means one thing. Pick another name for this one.

[shadowing.module]
# The name is a use name of this module.
M: `${name}` is already the name of a module this file uses.
H: A name means one thing. Pick another name for this one.

[shadowing.local]
# The name is a parameter or local still in reach here.
M: `${name}` is already declared on line ${line}, and is still in reach here.
H: While a name is in reach it means one thing. Pick another name, or move this into a block of its own after the first one ends.
```

### unknown_name

"Declared in this function" means a parameter, `let` or `mutable` with that name exists anywhere in `${fn}`. For those entries `${line}` is the line of that declaration (the first, if there are several).

A name used as a value, as an assignment's target, or after `_ =`. Take the first that applies.

```
[unknown_name.function_as_value]
# The name is a user function or a built-in.
M: `${name}` is a function, not a value.
H: Call it to get its result: `${name}(...)`.

[unknown_name.own_declaration]
# The name is declared by the very let or mutable statement that uses it, as in `let east: i64 = east;`.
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
H: Declare it first with `mutable`: `mutable ${name}: i64 = 0;`.

[unknown_name.value]
M: Nothing named `${name}` exists here.
H: Declare it first: `let ${name}: i64 = 0;`.
```

A name being called. Take the first that applies.

```
[unknown_name.call_variable]
# The name is declared in this function.
M: `${name}` is a variable, so it can't be called.
H: Only functions are called. Operations are functions too, like `add(count, 1)`.

[unknown_name.call_suggest]
# There is a suggestion ${s}.
M: There is no function named `${name}`.
H: Did you mean `${s}`?

[unknown_name.call]
M: There is no function named `${name}`.
H: Define it with `function ${name}`, or check the list of operations.
```

A name after a module, as in `http.parse`. `${module}` is the use name.

```
[unknown_name.in_module_suggest]
# The module has no item ${name}, and a suggestion ${s} among its public items.
M: The module `${module}` has nothing named `${name}`.
H: Did you mean `${module}.${s}`?

[unknown_name.in_module]
M: The module `${module}` has nothing named `${name}`.
H: Check the module's file. Only its `public` declarations can be used from here.
```

**Suggestions.** For a call, first look the name up in this table:

```
println printf puts echo write console_log    -> print
print_int print_num print_number print_integer -> print_i64
print_uint print_unsigned                      -> print_u64
len size count                                 -> length
assert check                                   -> expect
assert_eq assert_equal check_eq expect_eq      -> expect_equal
plus                                           -> add
minus sub                                      -> subtract
times mul                                      -> multiply
div div_trunc                                  -> divide_truncate
div_floor                                      -> divide_floor
rem                                            -> remainder
mod                                            -> modulo
equals eq is_equal                             -> equal
ne                                             -> not_equal
lt less_than                                   -> less
le                                             -> less_or_equal
gt greater_than                                -> greater
ge                                             -> greater_or_equal
neg                                            -> negate
shl                                            -> shift_left
shr                                            -> shift_right
fma                                            -> fused_multiply_add
sqrt                                           -> square_root
sin                                            -> sine
cos                                            -> cosine
tan                                            -> tangent
tanh                                           -> hyperbolic_tangent
exp                                            -> exponential
log ln                                         -> logarithm
log10                                          -> logarithm_10
pow                                            -> power
ceil                                           -> ceiling
abs                                            -> absolute
min                                            -> minimum
max                                            -> maximum
print_float print_double                       -> print_f64
swap_elems                                     -> swap_elements
quit                                           -> exit
```

Otherwise the candidates are, for a call, every built-in and user function name; for a value, every parameter and local visible at that point. The suggestion is the candidate with the smallest Levenshtein distance to the name (inserting, deleting or replacing one character costs 1), if that distance is 1 or 2. Ties go to the candidate that comes first in byte order. If no candidate is within 2, there is no suggestion.

### Variables

`${t}` is the variable's declared type as written, without backticks.

```
[unused_variable.parameter]
M: The parameter `${name}` is never used.
H: Every parameter must be read. Use it, remove it, or write `_ = ${name};` to ignore it on purpose.

[unused_variable.handle_parameter]
# A handle can't be the value of `_ =` (handle_copy), so the help doesn't offer it.
M: The parameter `${name}` is never used.
H: Every parameter must be read. `${name}` is a handle, so `_ =` can't take it: use it, or remove the parameter.

[unused_variable.write_only]
# A local that is assigned somewhere but never read.
M: `${name}` is changed, but its value is never read.
H: Every variable must be read. Use it, remove it, or write `_ = ${name};` to ignore it on purpose.

[unused_variable.local]
M: `${name}` is never used.
H: Every variable must be read. Use it, remove it, or write `_ = ${name};` to ignore it on purpose.

[var_never_assigned]
# Changing means being assigned, having an element or field assigned, or being passed as edit or sink.
M: `${name}` is a `mutable`, but it never changes.
H: If it should change, change it somewhere, like `set ${name} to ...;`. If it shouldn't, declare it with `let`: `let ${name}: ${t} = ...;`.

[not_assignable.let]
M: `${name}` was declared with `let` on line ${line}, so it can't change.
H: To change it, declare it with `mutable`: `mutable ${name}: ${t} = ...;`.

[not_assignable.let_slice]
# A set on a named slice, a let declared slice of T, or on one of its elements.
M: `${name}` is a slice named with `let` on line ${line}, so nothing can change through it.
H: A named slice only reads. Set the array it reads by the array's own name, after the block that holds `${name}` ends, or pass the array `edit` to a function.

[not_assignable.parameter]
M: `${name}` is a parameter, and parameters can't change unless they are `edit`.
H: Copy it into a variable first: `mutable current: ${t} = ${name};`. To change the caller's value, declare it `edit ${name}: ${t}`.

[not_assignable.function]
# The name is a user function or a built-in.
M: `${name}` is a function, so it can't be assigned.
H: Only variables declared with `mutable` can change.

[not_assignable.constant]
M: `${name}` is a constant, so it can't change.
H: Copy it into a variable first: `mutable current: ${t} = ${name};`.

[not_assignable.for_variable]
M: `${name}` is the counter of a `for` loop, so it can't change.
H: `for` sets it on every pass. To count by hand, use `mutable` and `while`.

[not_assignable.binding]
M: `${name}` holds an error from `otherwise`, so it can't change.
H: Copy it into a variable if you need to change it.

[not_assignable.slice]
# set on a whole slice taken from a region, ${name}.
M: `${name}` holds memory taken from a region, so it can't be set to another slice.
H: Set its elements one at a time: `set ${name} at index to value;`.

[not_assignable.slice_parameter]
# set on a whole edit slice parameter, ${name}.
M: `${name}` is an `edit` slice, so its elements can change, but it can't be set to another slice.
H: Set its elements one at a time: `set ${name} at index to value;`.

[not_assignable.named_slice]
# A set on, or an edit argument of, ${name} while ${slice}, a let slice of it named on line ${line}, is visible.
M: `${name}` can't change while `${slice}`, a slice of it named on line ${line}, is visible.
H: A named slice keeps what it held when it was named. Change `${name}` after the block that holds `${slice}` ends, or move the work with `${slice}` into a function.

[not_assignable.holder_root]
# A set on, or an edit argument of, ${name} while ${holder}, a struct with a slice of it made on line ${line}, is visible.
M: `${name}` can't change while `${holder}`, made on line ${line} with `${name}` passed into it by `view`, is visible.
H: `${name}` was passed into `${holder}` by `view`, and a struct can never outlive what was passed into it by `view` or `edit`. Change `${name}` after the block that holds `${holder}` ends. Or pass it into an `edit` field.

[not_assignable.slice_field]
# A set on a whole slice field ${field} of a struct ${struct}.
M: `${field}` is a slice field of `${struct}`, so it can't be set to another slice.
H: Make a new `${struct}` in a block of its own. Or, for an `edit` field, set its elements: `set ${name}.${field} at index to value;`.

[not_assignable.holder_field]
# A change to an element of a slice field ${field} that isn't edit.
M: `${field}` is a slice field of `${struct}` without `edit`, so its elements can't change through it.
H: Declare the field `edit ${field}: ...` and give it with `edit` in the `make`.

[not_assignable.list]
# A set on a whole list ${name}: a list variable, a list parameter or a list field (SPEC.md section 9.11).
M: `${name}` is a list, so it can't be set to another list.
H: A list changes through its built-ins: `list_add(edit items: ${name}, value: value) otherwise ...`, `list_shorten(edit items: ${name}, length: 0);`, or `set ${name} at index to value;`.

[not_assignable.list_field]
# A change through a list field ${field} that isn't edit: setting an element, or passing it edit (list_add included).
M: `${field}` is a list field of `${struct}` without `edit`, so the list can't change through it.
H: Declare the field `edit ${field}: list of ...` and give it with `edit` in the `make`.

[not_assignable.arm_binding]
# A set on the name a when gives a variant's data with as.
M: `${name}` is the data of the variant this `when` matched, so it can't change.
H: Copy the field you need into a variable first: `mutable value: f64 = ${name}.field;`.
```

### Calls and types

`${i}` is an argument's position, counting from 1. `${kw}` is `if` or `while`.

```
[wrong_arity]
M: `${name}` takes ${args_n}, but this call gives ${args_m}.
H: It is written ${signature}.

[wrong_label]
# ${label} is the label written; ${expected} the name of the parameter in that place.
M: Expected the label `${expected}` here, found `${label}`.
H: Each argument is labeled with its parameter's name, in order: ${signature}.

[wrong_label.missing]
# An argument with no label that isn't a variable named ${expected}, the parameter in its place.
M: This argument needs the label `${expected}`.
H: Write `${expected}: value`. A label is left out only when the value is a variable named `${expected}`. The call is ${signature}.

[wrong_label.operation]
# A label on an argument of the operation ${name}.
M: `${name}` takes its arguments without labels.
H: Write the values in order: ${signature}.

[wrong_label.field]
# A value in a struct literal of ${struct} with no label that isn't a variable named like a field.
M: This value needs the name of its field in `${struct}`.
H: Write `field: value`. The name is left out only when the value is a variable named like its field.

[type_mismatch.print_argument]
# The argument of print is not a string.
M: Argument 1 of `print` must be a string, but this is ${actual}.
H: `print` prints text. For a signed number use `print_i64(value: ...)`, for an unsigned one `print_u64(value: ...)`, for a bool `print_bool(value: ...)` and for bytes `print_bytes(bytes: ...)`.

[type_mismatch.string_argument]
# A string passed to a parameter that isn't print's, bytes_of's, or a slice of u8.
M: Argument ${i} of `${name}` must be ${expected}, but this is a string.
H: A string stands for bytes only where a `slice of u8` is expected: `print_bytes(bytes: "hi")`. For an array of bytes, use `bytes_of(text: "hello")`.

[type_mismatch.operands]
# The arguments of a built-in operation must share a type, and argument ${i} differs from argument 1 (SPEC.md section 6).
M: Argument ${i} of `${name}` is ${actual}, but argument 1 is ${expected}.
H: Both sides of an operation must have the same type. Convert one with `convert value to ${expected_bare}`.

[type_mismatch.int_for_float]
# An integer literal where a float type ${expected} is expected.
M: `${text}` is a whole number, but ${expected} is expected here.
H: Write a float with a point: `${float}`.

[type_mismatch.float_for_int]
# A float literal where an integer type ${expected} is expected.
M: `${text}` is a float, but ${expected} is expected here.
H: Integers have no point. To convert a float, use `truncate value to ${expected_bare}`.

[type_mismatch.index]
# An index that is a signed integer or not an integer.
M: An index must be `u64`, but this is ${actual}.
H: Indexes count from 0 and are never negative. Convert with `convert value to u64`.

[type_mismatch.not_comparable]
# equal or not_equal on arrays, structs, optionals or choices with data.
M: `${name}` can't compare ${actual} values.
H: `equal` and `not_equal` compare numbers, bools and choices with no data. Compare arrays and structs part by part, and `match` a choice with data.

[type_mismatch.widening]
# A value of a numeric type that doesn't widen to the expected numeric type (SPEC.md section 5.1). ${where} is `the value of` followed by `${name}` for a declaration, `the new value of` for an assignment, `argument N of` for an argument, or `the returned value of` for a return, each followed by the name in backticks.
M: ${expected} is expected here, but this is ${actual}.
H: MotL only converts by itself when nothing can be lost, like `u8` to `u32`. Here write `convert value to ${expected_bare}`, which traps if the value doesn't fit, or `truncate value to ${expected_bare}`.

[type_mismatch.number]
# An integer value where a different integer type is expected, and one of them is a number type (SPEC.md section 5.3). Used in place of type_mismatch.widening. ${expected} and ${actual} as there.
M: ${expected} is expected here, but this is ${actual}.
H: A number type mixes with nothing, not even its base. Write `convert value to ${expected_bare}`.

[type_mismatch.fail_outside]
# fail in a function without fails.
M: `${fn}` has no error type, so it can't `fail`.
H: Declare what it fails with: `function ${fn} ... fails parse_error`, after its parameters and result.

[type_mismatch.fail_value]
M: `${fn}` fails with ${type}, but this is ${actual}.
H: `fail` takes a variant of the error type: `fail ${type_bare}.something;`.

[type_mismatch.fails_type]
# The type after fails is not a choice.
M: The error type after `fails` must be a choice, but ${type} is not.
H: Declare the errors as a choice: `choice parse_error`, then `too_long` and `bad_digit` on their own lines, then `end choice`.

[type_mismatch.arm_value]
# A when value that is not a constant of the matched type.
M: Each `when` value must be ${expected}, but this is ${actual}.
H: A `when` lists fixed values: choice variants like `color.red`, or numbers like `1`.

[type_mismatch.match_value]
# The value of match is not an integer or an choice.
M: `match` works on integers and choices, but this is ${actual}.
H: For a bool, use `if`.

[type_mismatch.for_values]
# `for name in values do` where values is not an array or slice.
M: `for` with no `until` goes over an array or slice, but this is ${actual}.
H: Write `for value in values do` over an array or slice, or `for index in 0 until 10 do` to count.

[type_mismatch.for_range]
# The range of a for is not two values of one integer type.
M: The range of `for` must be two integers of the same type, but this is ${actual}.
H: Write `for count in 0 until 10 do`, or with a variable bound, `for index in 0 until length(values: items) do`.

[type_mismatch.argument]
M: Argument ${i} of `${name}` must be ${expected}, but this is ${actual}.
H: It is written ${signature}.

[type_mismatch.string]
# A string anywhere other than an argument.
M: A string can only be bytes where a `slice of u8` is expected, or the argument of `print` or `bytes_of`.
H: Text as data is bytes. Name it as a slice, `let word: slice of u8 = "hello";`, or keep it in an array: `let word: array 5 of u8 = bytes_of(text: "hello");`.

[type_mismatch.condition]
M: The condition of `${kw}` must be `bool`, but this is ${actual}.
H: MotL doesn't treat numbers as true or false. Compare instead, as in `not_equal(count, 0)`.

[type_mismatch.declaration]
# The value of a let or mutable.
M: `${name}` is declared ${type}, but its value is ${actual}.
H: Change the type or the value so they match.

[type_mismatch.assignment]
# ${name} is the assignment's target as section 4.2 of SPEC.md writes it: `count`, `point.east`, `values at 0`.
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
H: To return a value, declare its type: `function ${fn} returns i64`. Otherwise write `return;`.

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

[unused_result.fallible]
# The callee can fail, so `_ = call(...);` would be unhandled_error; the help shows the handler form.
M: The result of `${name}` is thrown away.
H: `${name}` can fail, so discard it with a handler: `_ = ${name}(...) otherwise ... end otherwise`.

[unused_result.handle]
# The result is a handle: it can't be discarded, only closed.
M: The `${t}` that `${name}` gives is thrown away.
H: A handle is kept until it's closed. Keep it in a `mutable`, like `mutable value: ${t} = ${name}(...) otherwise ...`, and close it on every path.

[wrong_arity.convert]
# as, truncate or bitcast with other than a type and one value cannot happen: the grammar requires both. This entry is unused.

[literal_range]
# ${text} is the literal's source text (with negate when it was negate of a literal, written `negate(5)`); ${type} its type.
M: `${text}` doesn't fit in ${type}.
H: ${type} holds ${range}.

[no_type_context]
# none, fill, or an array literal with no expected type. ${what} is `` `none` `` or `` `fill` ``, with the backticks, or the words `an array`, without them.
M: The type of ${what} isn't known here.
H: Give it a declared type, like `let empty: optional i64 = none;` or `mutable buffer: array 64 of u8 = fill(value: 0);`.

[no_type_context.queue]
# queue_create where no queue type is expected (SPEC.md section 9.7). At queue_create.
M: The type of the messages `queue_create` makes room for isn't known here.
H: Hold the queue in a `mutable` declared with its type, like `mutable notes: queue of u64 = queue_create(capacity: 64) otherwise ... end otherwise`, or return it from a function whose result is a queue.

[no_type_context.table]
# table_create where no table type is expected (SPEC.md section 9.10). At table_create.
M: The type of the values `table_create` makes room for isn't known here.
H: Hold the table in a `mutable` declared with its type, like `mutable names: table of u32 = table_create(capacity: 64) otherwise ... end otherwise`, or return it from a function whose result is a table.

[array_length]
M: This array has ${n} elements, but ${type} needs ${m}.
H: Give exactly ${m} values, or use `fill(value: ...)` to repeat one.

[missing_field]
# ${field} is the first missing field in declaration order.
M: The value of `${struct}` is missing the field `${field}`.
H: A struct value gives every field, in order: ${fields}.

[field_order]
M: The field `${field}` is out of order.
H: Give the fields in the order they were declared: ${fields}.

[duplicate_field]
# In a struct literal, or in a struct declaration.
M: The field `${field}` is given twice.
H: Each field appears once.

[duplicate_variant]
M: The variant `${variant}` is listed twice.
H: Each variant of a choice appears once.

[unknown_field.not_struct]
# A field access `.${field}` on a value whose type ${type} is not a struct (a number, an array, a choice and so on).
M: ${type} has no fields, so it has no field named `${field}`.
H: Only a struct has fields. A choice's variants are written `color.red`, on the choice's name.

[unknown_field]
# A struct literal or field access with a name the struct doesn't have; ${struct} is the struct's name.
M: `${struct}` has no field named `${field}`.
H: Its fields are ${fields}.

[unknown_variant]
M: `${enum}` has no variant named `${variant}`.
H: Its variants are ${variants}.

[bad_conversion]
# ${kw} is convert, truncate or bitcast; ${from} and ${to} the types.
M: `${kw}` can't convert ${from} to ${to}.
H: ${conversion_help}

[not_callable]
M: Only functions can be called, and this is ${actual}.
H: Call a function by its name: `name(...)` or `module.name(...)`. To index, put the index after `at`.

[unproven_index]
# `values at index` where nothing proves the index in range (SPEC.md section 7.3), and no handler covers it. ${values} and ${index} are as written. At `at`.
M: Nothing shows that `${index}` is less than the length of `${values}`.
H: Handle it: `let value: T = ${values} at ${index} otherwise ... end otherwise`. Or prove it: loop `for ${index} in 0 until length(values: ${values}) do`, check first with `if less(${index}, length(values: ${values})) then`, or leave first with `if not(less(${index}, length(values: ${values}))) then return; end if`.

[unproven_index.expression]
# As unproven_index, when the index is not a plain name.
M: Nothing shows that `${index}` is less than the length of `${values}`.
H: Name it first, `let place: u64 = ${index};`, then check `if less(place, length(values: ${values})) then`. Or handle it: `let value: T = ${values} at ${index} otherwise ... end otherwise`.

[unproven_index.constant]
# As unproven_index, when the index is a constant or a field of one, which a guard proves but a loop can't name (SPEC.md section 7.3, rule 3).
M: Nothing shows that `${index}` is less than the length of `${values}`.
H: Check first with `if less(${index}, length(values: ${values})) then`, or leave first with `if not(less(${index}, length(values: ${values}))) then return; end if`. Or handle it: `let value: T = ${values} at ${index} otherwise ... end otherwise`.

[unproven_index.changeable]
# As unproven_index, when the index names a `mutable` or an `edit` parameter, which no check proves (SPEC.md section 7.3, rule 3).
M: Nothing shows that `${index}` is less than the length of `${values}`.
H: `${index}` can change, so checking it proves nothing. Copy it first, `let place: u64 = ${index};`, then check `if less(place, length(values: ${values})) then`. Or handle it: `let value: T = ${values} at ${index} otherwise ... end otherwise`.

[not_indexable]
M: Only arrays and slices can be indexed, and this is ${actual}.
H: Indexing is written `items at index`.
```

`${range}` is `0 to 255` for `u8`, `-128 to 127` for `i8`, and so on for each integer type, with the exact limits in digits; for floats, `finite values up to about 3.4e38` (`f32`) or `1.8e308` (`f64`).

`${fields}` lists the fields in declaration order as `` `name` ``, separated by `, ` with `and` before the last (`` `xx`, `yy` and `zz` ``; one field alone; two as `` `xx` and `yy` ``). `${variants}` lists variants the same way.

`${conversion_help}` is the first that applies:

- converting a type to itself: `It is already ${to}. Remove the conversion.`
- `truncate` to an integer type at least as wide: ``Use `convert`, which converts any value that fits.``
- `bitcast` between types of different widths: ``Bit casts keep the bits, so both types must have the same width.``
- `truncate` or `bitcast` with a choice, or `f32` to `f64` by `truncate`: ``Use `convert`.``
- anything with `bool`, an array, a struct, an optional or a handle: `Only numbers and choices convert.`
- otherwise: ``See the conversion table: `convert` for exact, `truncate` for rounding or cutting.``

### Modes and places

```
[mode_mismatch.missing]
# The parameter is edit or sink (${mode}), and the argument has no mode.
M: Argument ${i} of `${name}` is `${mode}`, so the call must say so.
H: Write `${mode}` before the value, like `${mode} buffer`. Then everyone reading the call sees it can change.

[mode_mismatch.extra]
# The argument has a mode ${mode}, and the parameter has none.
M: Argument ${i} of `${name}` is read-only, so it can't be passed as `${mode}`.
H: Remove `${mode}`.

[mode_mismatch.wrong]
# The argument's mode ${mode} differs from the parameter's ${param_mode}.
M: Argument ${i} of `${name}` is `${param_mode}`, not `${mode}`.
H: Write `${param_mode}` instead.

[mode_mismatch.field]
# A field of a struct literal written with edit or sink (${mode}); ${struct} is the struct's name.
M: A field of `${struct}` takes a value, not `${mode}`.
H: Remove `${mode}`. A struct value copies the values it is given.

[mode_mismatch.field_missing]
# A make of a struct whose field ${field} is edit, and the value has no edit.
M: The field `${field}` of `${struct}` is `edit`, so the `make` must say so.
H: Write `edit ${field}: name`. Then the reader sees that the struct can change what `name` holds.

[mode_mismatch.field_edit]
# edit on a struct field whose type is not a slice or a list.
M: Only a slice or list field can be `edit`, and `${field}` is neither.
H: Remove `edit`. A field that isn't a slice or a list changes when the struct does.

[mode_mismatch.sink_param]
# A sink parameter whose type is not a handle.
M: Only handles can be `sink` parameters, and ${type} is not a handle.
H: Values are copied when passed. Use `edit` to change the caller's value.

[mode_mismatch.handle_param]
# A handle parameter with no mode.
M: The handle parameter `${name}` must be `edit` or `sink`.
H: Use `edit ${name}: ${t}` to use the handle, or `sink ${name}: ${t}` to take it over and close it.

[not_a_place.edit]
M: An `edit` argument must be a variable you can change, and this is not.
H: Pass a `mutable`, an `edit` parameter, or part of one: `edit buffer`, `edit point.east`, `edit buffer from 0 until 16`.

[not_a_place.field]
# The value of an edit field in a make is not a variable that can change.
M: An `edit` field must be given a variable you can change, and this is not.
H: Give it a `mutable` array or an `edit` parameter: `edit tree: nodes`.

[not_a_place.sink]
M: A `sink` argument must be a handle variable, like `sink connection`.
H: `sink` hands the handle over, so the name can't be used afterwards.

[exclusive_access]
# ${root} is the shared root variable.
M: `${root}` is passed twice in this call, and one of them can change it.
H: While a call may change part of a variable, nothing else in the call may see that part. Two different fields may each go, with their own modes. A field or element passed without a mode is copied first, so it may go along: `step(edit ${root}, place: ${root}.next)`. To swap two elements, use `swap_elements(edit ${root}, index, place)`.

[exclusive_access.together]
# A root passed to two calls of one together block, edit or sink in at least one, and not a queue passed edit to both (SPEC.md section 8.7). At the later argument.
M: `${root}` is passed to two calls in this `together` block, and one of them can change it.
H: The calls run at the same time, so a variable that one of them may change can't go to another. Give each call its own variable. Threads pass values through a queue: several calls may take the same queue `edit`.
```

[exclusive_access.lent]
# ${name} is named while ${holder}, a struct it is lent to on line ${line}, is visible.
M: `${name}` was passed into `${holder}` by `edit` on line ${line}, so it can't be named while `${holder}` is visible.
H: Reach it through the struct, like `${holder}.field`. Or name `${name}` after the block that holds `${holder}` ends.

[exclusive_access.holder]
# One make of a struct that holds a slice names ${root} in an edit field and in another field.
M: `${root}` is given to an `edit` field here, so no other field may name it.
H: What was passed into a struct by `edit` is reached only through that struct while it is visible. Read `${root}` through that field.

### Slices, arrays and declarations

```
[slice_position.type]
M: A slice type can only be the type of a parameter, a struct's field, a `let`, a `mutable` that takes memory from a region, or `slice of u8` as a function's result.
H: A slice is part of an array, reached in place. Name one with `let`: `let window: slice of u8 = buffer from 0 until 4;`. Store data in an array, `array 64 of u8`, or take it from a region: `mutable samples: slice of f32 = region_take(edit memory, count: 64) otherwise ...`.

[slice_position.value]
M: A slice can only be made as an argument of a call, a slice field of a `make`, or the value of a `let` declared `slice of T`.
H: Pass it straight to a function, `parse(text: buffer from 0 until count)`, or name it: `let text: slice of u8 = buffer from 0 until count;`. To keep the data, copy it into an array.

[slice_position.take]
# region_take anywhere but the value of a mutable declared slice of T. The error is at region_take.
M: `region_take` gives memory that only a `mutable` declared `slice of T` can hold.
H: Take it into a variable first: `mutable samples: slice of f32 = region_take(edit memory, count: 64) otherwise ...`. Then pass `samples`.

[slice_position.result]
# The value of a return in a function that returns slice of u8 is not a string or a constant's bytes.
M: A function that returns `slice of u8` returns fixed text only: a string, a constant, or what another such function returns.
H: Return a string, `return "kick";`, or a constant, `return greeting;`, with no handler. Text made while the program runs goes to an `edit` parameter: `takes edit out: slice of u8`.

[slice_position.holder]
# A struct that holds a slice or a list, ${type}, used as a type anywhere but a parameter, a let or a mutable.
M: `${type}` holds a slice or a list, so it can only be the type of a parameter, a `let` or a `mutable`.
H: A struct can never outlive what was passed into it by `view` or `edit`. Pass it to a function, or keep the values in a struct without slices.

[slice_position.make]
# make of a struct that holds a slice or a list, ${struct}, anywhere but the value of a let or mutable.
M: `${struct}` holds a slice or a list, so it can only be made as the value of a `let` or `mutable`.
H: Name it first: `mutable now: ${struct} = make ${struct}(...);`. Then pass `now`.

[slice_position.holder_copy]
# A let or mutable of a struct that holds a slice or a list, ${type}, whose value is not a make.
M: `${type}` holds a slice or a list, so it can't be copied: a `let` or `mutable` of it takes a `make`.
H: Pass the struct itself to the function that needs it. Or make a new one from the same slices.

[slice_position.list]
# A list type anywhere but a parameter, a struct's field or a mutable (SPEC.md section 5): a let, a result, an element, an optional, a queue's, table's or list's value, a constant, or a variant's field. At list.
M: A list type can only be the type of a parameter, a struct's field, or a `mutable` that holds `list_create`.
H: A list lives in a region and is never copied. Make one, `mutable names: list of u64 = list_create(edit memory);`, and pass it on: `takes edit names: list of u64`.

[slice_position.list_create]
# list_create anywhere but the value of a mutable declared list of T. At list_create.
M: `list_create` gives a list that only a `mutable` declared `list of T` can hold.
H: Make it into a variable first: `mutable names: list of u64 = list_create(edit memory);`. Then pass `names`.

[slice_position.list_copy]
# A mutable declared list of T whose value is not list_create(...). At the value.
M: A `mutable` declared as a list takes `list_create(...)`, so a list is never copied.
H: Make a new list, `mutable names: list of u64 = list_create(edit memory);`, and pass the old one where it is needed: `takes view names: list of u64`.

[bad_array_size]
M: An array's length must be from 1 to 4294967295, and this is `${text}`.
H: Write a positive whole number: `array 16 of u8`.

[bad_array_size.missing]
# `array of T` with no length, anywhere but a constant's type. At `of`.
M: This array type has no length.
H: Write its length: `array 16 of u8`. Only a constant may leave it out, and then its value gives it.

[bad_array_size.not_inferred]
# A constant `array of T` whose value is neither array(...) nor bytes_of(text: "..."). At `of`.
M: This constant's length can't be read from its value.
H: Leave the length out only when the value is `array(...)` or `bytes_of(text: "...")`. Otherwise write it: `array 16 of u8`.

[handle_in_value]
# A handle type inside an array, struct, optional or constant, or as a let.
M: ${type} is a handle, so it can't be stored here.
H: A handle lives in one `mutable` and is closed exactly once, so it can't be copied into other values. Declare it `mutable ${example}: ${type_bare} = ...`.

[number_base]
# number ${name} is ${base}, and ${base} is a type name that isn't an integer type. At ${base}.
M: The base of `${name}` must be an integer type, but `${base}` isn't one.
H: A number type is an integer type of its own: `number ${name} is u32`. Its base is one of `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32` and `u64`.

[recursive_type]
M: `${struct}` contains itself, through the field `${field}`.
H: A value can't contain itself, or it would be infinitely big. Store an index into an array instead.

[not_constant]
M: A constant's value must be written out, and this is computed.
H: Constants hold literals: numbers, `true`/`false`, choice variants, `bytes_of(text: "...")`, `bytes_of(file: "...")`, and arrays and structs of these. Compute values inside a function instead.

[data_file.place]
# bytes_of(file: ...) outside a constant's value. At the path.
M: A data file can only be read as a constant's value.
H: The file is read when the program is built. Name its bytes once, at the top of a module: `constant words: array of u8 = bytes_of(file: "data/words.txt");`.

[data_file.single]
# bytes_of(file: ...) in a single file, which has no motl.toml. At the path.
M: Only a package can read a data file, and this is a single file.
H: Make a package: a folder with `motl.toml` and `src/main.motl`. List the folder of data files in it: `data = ["data"]`.

[data_file.bad_path]
# ${path} doesn't have the shape of SPEC.md section 12.5. At the path.
M: `${path}` is not a path to a data file.
H: Name the file from the package's folder, like `"data/words.txt"`: lowercase letters, digits, `_`, `-` and `.`, with `/` between folders. Any `..`, for the folder above, comes first: `"../../lexicon/core.txt"`.

[data_file.not_listed]
# ${path} is not in a folder that motl.toml lists in data. At the path.
M: `${path}` is not in a folder listed in `data`.
H: List its folder in `motl.toml`, like `data = ["data"]`. A package reads only the folders it lists, and the folders inside them.

[data_file.missing]
# There is no file at ${path}, or it can't be read. At the path.
M: There is no file `${path}` to read.
H: Check the path: it starts from the folder of this package's `motl.toml`.

[data_file.too_big]
# The file at ${path} has more than 16 MiB, ${size} bytes. At the path.
M: `${path}` has ${size} bytes, more than the 16777216 a data file may have.
H: Split the data into smaller files, each with its own constant.

[data_file.not_text]
# The file at ${path} has a byte that is not printable ASCII (32 to 126) or a newline: a tab, a carriage return, a control character or a byte of UTF-8 past ASCII. ${line} and ${column} are where the first one is in the file, counting bytes. At the path.
M: `${path}` has a byte that is not plain text at line ${line}, column ${column}.
H: A data file holds printable ASCII and newlines only. Write a tab as spaces, save the file with `\n` line ends, and spell other characters out.

[data_file.final_newline]
# The file at ${path} is empty, or doesn't end with a newline. At the path.
M: `${path}` doesn't end with a newline.
H: End the file's last line with a newline, as a source file's.
```

### Errors and optionals

```
[unhandled_error.nested]
# A failing call used inside another expression.
M: `${name}` can fail, so it can't be used inside another expression.
H: Call it on its own and handle the error: `let value: ${t} = ${name}(...) otherwise ...`.

[unhandled_error.nested_void]
# A failing call with no result, used inside another expression.
M: `${name}` can fail, so it can't be used inside another expression.
H: It gives no value. Call it as a statement of its own and handle the error: `${name}(...) otherwise ...`.

[unhandled_error.set_index]
# A failing call that is the whole value of a `set` whose handler is its target's last index's, because nothing proves that index in range (SPEC.md section 8.3). ${t} is the call's result type.
M: `${name}` can fail with ${type}, and the `otherwise` here handles the index, not this call.
H: When nothing proves the target's index in range, a `set`'s handler is the index's. Handle the call first, `let value: ${t} = ${name}(...) otherwise ... end otherwise`, then set the target to `value`. Or prove the index, and the handler is the call's.

[unhandled_error]
# A failing call with no else clause.
M: `${name}` can fail with ${type}, and this call doesn't handle it.
H: Every error is handled where it happens: `${name}(...) otherwise ...`. The handler must leave: `return`, `fail`, `break`, `continue`, `exit` or `trap`.

[bad_else.not_fallible]
M: This value can't fail and isn't optional, so it has nothing for `otherwise` to handle.
H: Remove the `otherwise` block.

[bad_else.binding_on_index]
# `failure` inside the handler of an index that may be out of range. At the first `failure`.
M: An index out of range has no error, so `failure` means nothing here.
H: The handler runs when the index is past the end. There is nothing more to know.

[bad_else.binding_on_optional]
# `failure` inside the handler of an optional. The error is at the first `failure`.
M: An optional has no error, so `failure` means nothing here.
H: When an optional is `none`, there is nothing more to know. To say why something failed, make the function `fails` with a choice.

[else_not_ending]
M: This `otherwise` block can reach its end.
H: The code after it runs only when nothing went wrong, so the block must leave: end it with `return`, `fail`, `break`, `continue`, `exit(code: ...)` or `trap(reason: "...")`.

[silent_handler]
# A handler on a `set` whose block is only `return;` (SPEC.md section 8.3). At the `return`.
M: This handler drops the write and returns as if nothing went wrong.
H: A dropped write must say so. End the program and say why, `trap(reason: "the list is full");`, or `fail` with an error the caller handles, or handle it.
```

### Handles

`${name}` is the handle variable; `${type}` its type.

```
[handle_copy]
M: `${name}` is a handle, so it can't be copied.
H: A handle is used only as `edit ${name}` and closed with `sink ${name}`. One variable holds it for its whole life.

[handle_copy.source]
# The initializer of a handle mutable isn't a call that returns a handle.
M: A handle variable can only be set by the call that opens it.
H: Open it in the declaration: `mutable document: file = file_open_read(path: name) otherwise ...`.

[handle_used_after_close]
M: `${name}` was already closed, on line ${line}.
H: After `sink ${name}`, the handle is gone. Use it before you close it.

[handle_used_after_close.slice]
# A slice taken from the region ${region}, used after the region was released, or given up with `sink`, on line ${line}. Also when one call takes both.
M: `${name}` was taken from `${region}`, which was released on line ${line}.
H: A slice's memory goes with its region. Use `${name}` before releasing `${region}`, and never pass both to one call.

[handle_used_after_close.list]
# A list made from the region ${region}, used after the region was released, or given up with `sink`, on line ${line}. Also when one call takes both.
M: `${name}` is a list of `${region}`, which was released on line ${line}.
H: A list's memory goes with its region. Use `${name}` before releasing `${region}`, and never pass both to one call.

[handle_used_after_close.holder]
# A struct holding a slice taken from the region ${region}, used after the region was released, or given up with `sink`, on line ${line}. Also when one call takes both.
M: `${name}` holds memory taken from `${region}`, which was released on line ${line}.
H: A struct's slices go with their region. Use `${name}` before releasing `${region}`, and never pass both to one call.

[handle_not_closed]
M: `${name}` is still open here, where it goes out of reach.
H: Close every handle on every path: ${close}. Even when leaving early on an error.

[handle_maybe_closed]
M: `${name}` is closed on one branch but not the other.
H: After an `if` or `match`, each handle must be either open or closed on every path. Close it in both branches, or after them.

[handle_maybe_closed.short_circuit]
# A sink argument inside the second argument of `and` or `or`. ${op} is `and` or `or`.
M: `${name}` is closed in the second argument of `${op}`, which runs only when the first doesn't decide the result.
H: Close it in a statement of its own, before or after the `${op}`.

[handle_closed_in_loop]
M: `${name}` is opened outside this loop, and closed inside it.
H: The loop could run again and use it after it's closed. Close it after the loop, or open it inside.
```

`${close}` is `` `file_close(sink handle: ${name}) otherwise ...` `` for a `file`, `` `file_table_close(sink files: ${name}) otherwise ...` `` for a `file_table`, `` `connection_close(sink peer: ${name}, linger_milliseconds: 1000) ...` `` for a `connection`, `` `listener_close(sink server: ${name}) ...` `` for a `listener`, `` `region_release(sink memory: ${name});` `` for a `region`, `` `queue_release(sink messages: ${name});` `` for a `queue of T`, `` `table_release(sink entries: ${name});` `` for a `table of T`, `` `audio_close(sink device: ${name}) otherwise ...` `` for an `audio`, and `` `midi_close(sink input: ${name});` `` for a `midi`. The label is left out when `${name}` is the parameter's name.

### Modules

```
[unknown_module]
M: There is no module named `${module}`.
H: A module is a file under `src`: `use net.http;` means `src/net/http.motl`. ${modules}

[unknown_module.self]
M: A module can't use itself.
H: Everything in this file is already visible here.

[unknown_module.single_file]
# use in a single file compiled by motlc INPUT.motl.
M: A single file has no other modules to use.
H: To split code across files, make a package: a folder with `motl.toml` and `src/main.motl`.

[duplicate_use]
M: Another `use` already makes `${module}` available, on line ${line}.
H: Each module is named by the last part of its path, so two modules ending in `${module}` can't both be used in one file.

[module_cycle]
# ${path} is the cycle, like `main` → `parse` → `main`, modules in backticks joined by ` → `, starting and ending with this module.
M: These modules use each other in a circle: ${path}.
H: Move what they share into a module that both use.

[unused_use]
M: This file uses `${module}`, but never mentions anything from it.
H: Remove the `use`.

[not_public]
M: `${module}.${name}` is not `public`.
H: Only `public` declarations can be used from other modules. Mark it `public` in its file.
```

`${modules}` is `The modules are `a`, `b` and `c`.` listing the package's module paths in module order, or nothing (an empty string, with no space before it) for a single file.

### Packages

```
[bad_config.missing]
M: This package has no `motl.toml`.
H: Every package starts with a `motl.toml` file: `name = "hello_world"`, `kind = "program"`, `stack_budget = 262144` and `lexicons = []`, one per line.

[bad_config.no_main]
# A program package without src/main.motl. Reported at motl.toml:1:1 as missing_main, not here. This entry is unused.

[bad_config.line]
# A line that isn't blank, a # comment, or key = value with single spaces.
M: This line isn't a setting.
H: Each line is `key = value`, with one space on each side of `=`.

[bad_config.unknown_key]
M: `${key}` is not a setting.
H: The settings are `name`, `kind`, `stack_budget`, `lexicons`, and, when needed, `uses` and `data`, in that order.

[bad_config.order]
# A known key in the wrong place; ${expected_key} is the key that belongs here.
M: Expected `${expected_key}` here, found `${key}`.
H: The settings are `name`, `kind`, `stack_budget`, `lexicons`, and, when needed, `uses` and `data`, in that order, each once.

[bad_config.missing_key]
# At the end of the file (its end position), ${expected_key} is missing.
M: `motl.toml` is missing `${expected_key}`.
H: The settings are `name`, `kind`, `stack_budget`, `lexicons`, and, when needed, `uses` and `data`, in that order, each once.

[bad_config.name]
M: The package name must be in quotes and follow the rules for names.
H: Write `name = "hello_world"`: lowercase letters, digits and single underscores, 2 to 31 characters.

[bad_config.kind]
M: `kind` must be "program" or "library".
H: A program has `main` and runs; a library only has tests.

[bad_config.budget]
M: `stack_budget` must be a whole number from 4096 to 67108864.
H: It is the most stack the program may use, in bytes. 262144 (256 KB) suits most programs.

[bad_config.lexicons]
# The lexicons value doesn't have the shape of SPEC.md section 12.1.
M: `lexicons` must be a list of lexicon names in quotes.
H: Write `lexicons = []` to use only the core words, or name lexicons from `lexicon/`, like `lexicons = ["net", "time"]`.

[bad_config.unknown_lexicon]
# ${lexicon} is not the name of a file in lexicon/, or it is core.
M: There is no lexicon named `${lexicon}` to add.
H: The lexicons are the files in `lexicon/`. `core` is always used, so it isn't listed.

[bad_config.duplicate_lexicon]
M: `${lexicon}` is listed twice.
H: List each lexicon once.

[bad_config.glossary_line]
# A line of glossary.txt that isn't blank, a # comment, or an entry.
M: This line isn't a glossary entry.
H: Each line is `word: what it means`. A word is a lowercase letter followed by lowercase letters and digits.

[bad_config.glossary_duplicate]
# ${word} is defined on an earlier line, ${line}.
M: `${word}` is already defined on line ${line}.
H: Put every meaning of a word on adjacent lines, under its first.

[synonym.word]
# The definition of ${word} is one word, ${other}, which is a word of this package: in a lexicon it uses or its glossary, or a plural of one.
M: `${word}` is defined as `${other}`, which is a word already.
H: Use `${other}` in names instead of `${word}`, and take this line out. If `${word}` means something more, say what in a few words.

[synonym.same]
# The definition of ${word} is the same text as the definition of ${other} on line ${line} of this glossary.
M: `${word}` means the same as `${other}`, on line ${line}: "${meaning}".
H: Keep one of the two words, use it in names, and take the other's line out. If they differ, say how in their definitions.

[synonym.lexicon]
# The definition of ${word} is the same text as a definition of ${other} in lexicon/${lexicon}.txt, which this package uses.
M: `${word}` means the same as `${other}` in the lexicon `${lexicon}`: "${meaning}".
H: Use `${other}` in names instead of `${word}`, and take this line out. If they differ, say how in the definition.

[word_clash]
# ${word} is in the glossary of ${package} and of ${other}, a package of the same program checked before it, with other definitions. ${meaning} and ${other_meaning} are their definitions, joined by `; `. At the word's first entry in ${package}'s glossary.
M: `${word}` means "${meaning}" in `${package}`, but "${other_meaning}" in `${other}`.
H: A word has one meaning in a program. Give `${word}` the same definitions in both glossaries, rename it in one of the two packages, or move it to a file in `lexicon/` that both list in `lexicons`.

[bad_config.uses]
# The uses value doesn't have the shape of SPEC.md section 12.1.
M: `uses` must be a list of folders in quotes.
H: Name each package's folder from this one, like `uses = ["../front"]`. Each part of the path is a name or `..`, separated by `/`.

[bad_config.uses_twice]
# ${folder} is listed twice in uses.
M: `${folder}` is listed twice.
H: List each package once.

[bad_config.uses_missing]
# The folder ${folder}, named in uses, has no motl.toml. At its entry.
M: `${folder}` is not a package.
H: A package is a folder with a `motl.toml` and a `src` folder. Check the path: it starts from this package's folder.

[bad_config.uses_program]
# The package ${name}, named in uses, is a program. At its entry.
M: `${name}` is a program, so no package can use it.
H: A package may use only libraries. Move the code to share into a library, and use it from both.

[bad_config.uses_cycle]
# Using the package at this entry, ${name}, leads back to a package already being loaded.
M: Using `${name}` leads back to a package that uses it.
H: Packages may not use each other in a cycle. Move what both need into a third package that both use.

[bad_config.uses_same_name]
# Two different folders hold packages named ${name}; this entry reaches the second. ${folder} is the first's folder.
M: Another package named `${name}` is already used, from `${folder}`.
H: Package names must differ, since a used package's modules are named after it. Rename one of them in its `motl.toml`.

[bad_config.uses_module]
# A module ${module} of the first package starts with the name of the used package ${name}. At the entry that uses ${name}, or that leads to it.
M: The module `${module}` starts with `${name}`, the name of a package this one uses.
H: A used package's modules are named after it, like `${name}.parser`. Rename the folder or file of this package's module.

[bad_config.data]
# The data value doesn't have the shape of SPEC.md section 12.1.
M: `data` must be a list of folders in quotes.
H: Name each folder of data files from this package's folder, like `data = ["data"]` or `data = ["../../lexicon"]`. Each part of the path is a name or `..`, separated by `/`.

[bad_config.data_twice]
# ${folder} is listed twice in data.
M: `${folder}` is listed twice.
H: List each folder once.

[bad_config.data_missing]
# The folder ${folder}, named in data, is not there. At its entry.
M: There is no folder `${folder}`.
H: Each entry of `data` is a folder of data files. Check the path: it starts from this package's folder.

[bad_config.data_not_folder]
# ${folder}, named in data, is there but is a file, not a folder. At its entry.
M: `${folder}` is a file, not a folder.
H: List the folder that holds the data files, like `data = ["data"]`, and name each file in `bytes_of(file: "data/words.txt")`.

[bad_config.library_build]
M: This package is a library, so it can't be built into a program.
H: Run its tests with `motl test`, or change `kind` to "program" and add `src/main.motl`.

[bad_module_name]
# ${part} is the first bad part of the path.
M: `${part}` can't be part of a module name.
H: Module files use the same rules as names: lowercase letters, digits and single underscores, 2 to 31 characters, and no keywords.
```


### Flow and program

```
[unreachable_code]
M: This statement can never run.
H: The code before it always leaves, by `return`, `fail`, `break`, `continue`, `exit` or `trap`. Delete it or move it above.

[break_outside]
# ${kw} is break or continue.
M: `${kw}` can only be used inside a loop.
H: `break` leaves the innermost `while` or `for`, and `continue` starts its next pass.

[missing_arm]
# ${variant} is the first missing variant in declaration order.
M: This `match` doesn't handle `${enum}.${variant}`.
H: A `match` on a choice lists every variant, or ends with an `else` for the rest. Add `when ${enum}.${variant} then`, or `else` after the last `when`.

[duplicate_arm]
M: `${value}` is already handled, on line ${line}.
H: Each value appears in one `when`.

[arm_binding.no_data]
# when VARIANT as NAME, where the variant carries no data. The error is at NAME.
M: `${variant}` carries no data for `${name}` to name.
H: Leave out `as ${name}`. Only a variant declared with `with` carries data.

[arm_binding.several]
# when A, B as NAME: as needs exactly one variant.
M: `as ${name}` names the data of one variant, but this `when` lists several.
H: Give the variant its own `when`: `when sound.kick as ${name} then`.

[arm_binding.not_choice]
# when VALUE as NAME in a match on ${actual}, which is not a choice.
M: `as ${name}` names a variant's data, but this `match` is on ${actual}.
H: Only a `match` on a choice has variants with data. Leave out `as ${name}`.

[match_else.enum]
M: This `else` catches no variant: every variant of `${enum}` has its own `when`.
H: Leave out the `else`. Then a variant added to `${enum}` later is `missing_arm` here, and shows this place to update.

[match_else.missing]
M: A `match` on a number needs `else` for the values it doesn't list.
H: Add `else` as the last case, before `end match`.

[missing_return]
M: `${fn}` can reach its end without returning ${type}.
H: Every path through it must end in `return`. Add a `return` before `end function`.

[missing_main]
M: This program has no `main` function.
H: Every program starts in `main`. Add `function main`, then `print(text: "hello\n");`, then `end function`.

[bad_main.parameters]
M: `main` can't have parameters.
H: Write `function main`. A program reads its arguments with `argument_copy` and its input with `read_standard_input`.

[bad_main.result]
M: `main` can't return a value.
H: Write `function main`. To end with a status code, call `exit(code: 1);`.

[bad_main.fails]
M: `main` can't fail.
H: Handle every error inside `main`. To end with a status code, call `exit(code: 1);`.

[not_realtime]
# A call, in a realtime function, of a built-in that isn't real-time (SPEC.md section 8.6). ${name} is the built-in. At the call's name.
M: `${name}` can't be called in a realtime function: it can wait for the system, and an audio thread must never wait.
H: A realtime function calls only realtime functions, built-in operations and the real-time runtime functions listed in SPEC.md section 8.6. Call `${name}` before or after the real-time work, outside the realtime function.

[not_realtime.memory]
# As not_realtime, for region_create, region_take, region_release, queue_create, queue_release, list_create and list_add.
M: `${name}` can't be called in a realtime function: taking or giving back memory can wait for the system.
H: Take all the memory the real-time work needs before it starts, outside the realtime function, and pass it in as parameters: slices from `region_take`, and queues from `queue_create`.

[not_realtime.device]
# As not_realtime, for audio_open, audio_record, audio_close, midi_open and midi_close (SPEC.md sections 9.8 and 9.9).
M: `${name}` can't be called in a realtime function: opening or closing a device can wait for the system.
H: Open the device before the real-time work and close it after, outside the realtime function. Pass it in as a parameter: `realtime function play takes edit device: audio, edit input: midi`.

[not_realtime.together]
# A together block in a realtime function (SPEC.md section 8.6). At together.
M: A realtime function can't start threads: starting a thread can wait for the system.
H: Start the threads outside the realtime function, then call it from one of them: a function that runs on its own thread may call a realtime function.

[together_call.builtin]
# A call of a built-in in a together block (SPEC.md section 8.7). ${name} is the built-in. At its name.
M: `${name}` is a built-in, and a `together` block runs only functions you write.
H: Each call in a `together` block runs a function of yours on its own thread. Put the work in a function with no result and no `fails`, and call that function in the block.

[together_call.list]
# A list, or a struct with an edit list field, passed edit to a call in a together block (SPEC.md section 8.7). ${name} is the argument's root. At the argument's edit.
M: `${name}` can grow, so it can't go `edit` to a call in a `together` block.
H: A list grows by taking memory from its region, and two threads must never take from one region at once. Add to the list before or after the block; a thread may read it without `edit`.

[together_call.result]
# A call in a together block of a user function with a result type or fails (SPEC.md section 8.7). ${name} is as written in the call. At its name.
M: `${name}` returns a value or can fail, so it can't run in a `together` block.
H: A thread has nowhere to give a result or a failure. Call a function with no `returns` and no `fails`, and have it send what it finds through a queue: `queue_send(edit messages: results, message: total) otherwise ... end otherwise`.

[not_realtime.function]
# As not_realtime, for a user function not declared realtime. ${name} is as written in the call.
M: `${name}` isn't declared `realtime`, so a realtime function can't call it.
H: If it does only what a realtime function may, declare it `realtime function ${name}`. Then the compiler checks its body too.

[recursion.self]
# A function calling itself, when it doesn't say recurses (SPEC.md section 8.8).
M: `${fn}` calls itself, but doesn't say how deep it may go.
H: Add `recurses` and a limit to its header, after `takes`, `returns` and `fails`: `recurses 200`. A call deeper than the limit stops the program, so its stack use is still known.

[recursion.cycle]
# ${fn} contains the reported call and doesn't say recurses; ${callee} is the function it calls.
M: `${fn}` calls `${callee}`, which leads back to `${fn}`, but `${fn}` doesn't say how deep it may go.
H: Every function in a cycle of calls says `recurses` and a limit in its header: `recurses 200`. A call deeper than the limit stops the program, so its stack use is still known.

[recursion.unneeded]
# At recurses, in a function that is in no cycle of calls. ${text} is the number after it.
M: `${fn}` says `recurses ${text}`, but it never leads back to itself.
H: Delete `recurses ${text}`. Only a function that calls itself, directly or through others, says it.

[bad_depth]
# The INT after recurses is 0 or more than 10000. ${text} is its text. At the INT.
M: `recurses ${text}` is out of range.
H: A function recurses from 1 to 10000 levels deep. Say how deep its input can go, like `recurses 200`.

[bad_depth.constant]
# recurses NAME, where the constant's value is 0 or more than 10000. At the name.
M: `recurses ${text}` is out of range: `${text}` is ${value}.
H: A function recurses from 1 to 10000 levels deep. Give `${text}` a value in that range.

[bad_depth.name]
# recurses NAME, where NAME is not a constant of this module. At the name.
M: `recurses ${text}` needs a constant, but `${text}` isn't a constant of this module.
H: Declare it at the top level, `constant ${text}: u64 = 200;`, or write the number: `recurses 200`.

[bad_depth.type]
# recurses NAME, where the constant is not of an integer type. At the name.
M: `recurses ${text}` needs a whole number, but `${text}` is ${type}.
H: Give `${text}` an integer type: `constant ${text}: u64 = 200;`.

[not_realtime.recurses]
# recurses in the header of a realtime function. At recurses.
M: A realtime function can't recurse.
H: Real-time code takes a fixed time for each block, and a trap on the audio thread stops the sound. Write the walk with a loop and a stack of your own, or do it outside the realtime function.
```

## 8. Driver errors

The driver (SPEC.md section 15) prints the same two lines. `WHERE` is the emitted file's line for `emitted_c_rejected`, and the program path for `stack_budget`. `stack_budget.loose` is not the driver's: the project's own checks print it, with the path of `motl.toml`.

```
[emitted_c_rejected]
# ${rule} is the checker's rule name; ${text} the rejected C text, up to 40 characters.
M: The emitted C breaks the rule `${rule}`: `${text}`.
H: This is a compiler bug, not a mistake in your program. Report it with the program that caused it.

[stack_budget]
# ${need} is the largest total; ${budget} the budget; ${path} the call path, function names in backticks joined by ` → `.
M: The deepest call path needs ${need} bytes of stack, over the budget of ${budget}: ${path}.
H: Raise `stack_budget` in `motl.toml`, or make the big local arrays on that path smaller.

[stack_budget.cycle]
# A cycle in the emitted C's call graph with a function that has no motl_depth_enter. ${fn} is that function.
M: `${fn}` is in a cycle of calls with no depth limit.
H: This is a compiler bug: every function in a cycle says `recurses`, and its C checks the depth. Report it.

[stack_budget.dynamic]
M: `${fn}` has a stack frame whose size isn't fixed.
H: This is a compiler bug: MotL's C never has variable-sized frames. Report it.

[stack_budget.loose]
# Not from the driver: make check (tools/stack_budgets.py) and targets/check.py, at motl.toml. ${need} is the largest total; ${budget} the budget; ${most} four times the need. A budget of 65536 or less is never loose.
M: The budget of ${budget} bytes is more than four times the ${need} bytes the deepest call path needs.
H: Lower `stack_budget` in `motl.toml` to at most ${most}, so the budget still says how deep the program goes.
```

## 9. Compiler bugs

A compiler checks its own work as it goes. When one of those checks fails, the bug is in the compiler, never in the program, and the compiler prints this error instead of crashing. `WHERE` is the position of what was being compiled when that is known, and 1:1 otherwise.

```
[internal_error]
# ${where} is the place in the compiler's own source that found the bug, like `src/emitter.rs:955`.
M: The compiler found a bug in itself, at `${where}`.
H: This is a compiler bug, not a mistake in your program. Report it with the program that caused it.
```
