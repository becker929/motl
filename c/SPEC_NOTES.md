# Spec notes from the C compiler

Places where SPEC.md or MESSAGES.md is unclear, or where a corpus file seems
to disagree with them. Each entry gives the file, the section, the readings,
and what the C compiler does.

## Corpus files that disagree with the spec

### 1. Stale `.err` snapshots from slice 1

Files: `corpus/fail/{assign_to_param, bool_to_add, foreign_const, foreign_switch, int_condition, let_type_mismatch, missing_semicolon, mutual_recursion, not_nfc, number_trailing_dot, print_a_number, self_recursion, str_type, string_as_number, string_as_value, string_not_nfc, string_to_unknown_param_type, syn_code_outside_function, syn_missing_body_after_type, syn_missing_type, syn_number_as_statement, syn_param_first, unreachable_after_if_else, unreachable_after_return, wrong_arity}.err` (25 files).

Section: MESSAGES.md throughout. The code and position of each file match, but the `.err` text is the slice 1 wording (for example `help: The types are `i64` for whole numbers and `bool` for `true` or `false`.`, `Use a `while` loop instead.`, `It is written `add(i64, i64): i64`.`). Several also changed meaning in v0.1: `print(42)` and `if 1` now see a literal with no type ("a whole number", not `` `i64` ``); `const` inside a function is now `syntax.local_const`; a missing `;` after a call is now `syntax.call_end`; `str` is now `unknown_type.foreign`.

Choice: the text of the current MESSAGES.md. These 25 files fail only on the message text. They are to be re-snapshotted once all three compilers agree.

### 2. `run/v1_optionals.out` has an extra space (resolved)

Fixed in the corpus.

### 3. `fail/foreign_for_loop.motl` expects column 17 (resolved)

Fixed in the corpus.

### 4. `fail/initializer_type_before_argument_type.motl` expects 3:22

`let flag: bool = add(true, 1);`. In slice 1, `add` was `(i64, i64): i64`, so the declaration mismatch at the `add` (3:22) came first. In v0.1 (sections 5.2 and 6) `add` takes the type of its first non-literal argument, `true`, which `add` doesn't accept: `type_mismatch` at `true`, 3:26. There is no meaningful result type for `add` to mismatch with `bool`.

Choice: 3:26, `Argument 1 of `add` must be a number, but this is `bool`.`

## Spec gaps and readings

### 5. An `inout` parameter that is only written (resolved)

SPEC.md section 7.1 now says assigning an `inout` parameter (as a whole or in part) counts as a use. The compiler exempts an `inout` parameter that is assigned; passing it on as `inout` or `sink` already counts as a read.

### 6. A handle `mutable` that is only returned (resolved)

SPEC.md section 7.1 now lists "(a handle) returned" as a change. Implemented as such.

### 7. `duplicate_variant` has no MESSAGES.md entry (resolved)

MESSAGES.md now has `[duplicate_variant]`; the compiler uses it.

### 8. `type_mismatch` for struct fields, array elements, `some(...)` and `fill(...)` values

Section 5.1 lists these as places where widening applies; MESSAGES.md has no `type_mismatch` entry for them (the list covers declarations, assignments, arguments, returns, conditions and so on).

Choice: `type_mismatch.widening` (`${expected} is expected here, but this is ${actual}.`), for numeric and non-numeric types alike. Its help talks about numbers, which is wrong for, say, `` `?i64` `` inside `some`.

### 9. `unknown_type.suggest` comes before `unknown_type.foreign` (resolved)

MESSAGES.md now lists `unknown_type.foreign` first; the compiler follows the file order, so `int` gives the foreign entry.

### 10. `${U}` in `bad_string.not_nfc` (resolved)

MESSAGES.md now defines `${U}` as the first code point at or after the first difference whose combining class isn't 0 (else the one at the difference); U+0301 for `e\u{301}`. Implemented in nfc.c (`nfc_report_index`).

### 11. A literal argument to `print`

`print(42)`: section 5.2 says a literal with nothing to give it a type is `i64`; MESSAGES.md shows "a whole number" for "an integer literal that has no type yet".

Choice: `print`'s parameter (a string) is the expected type, which a number can't take, so the literal stays untyped: "but this is a whole number". The same holds for every non-numeric expected type (`if 1`, `let flag: bool = 1`).

### 12. Which syntax entry after a `for` range

MESSAGES.md `syntax.cond_block` says "After the condition of if or while, or the range of for"; `syntax.for_block` says "After the range of a for".

Choice: `syntax.for_block` for `for` (otherwise it could never apply), `syntax.cond_block` for `if` and `while`.

### 13. Lexing errors versus syntax errors

Section 11.1 step 2: "file checks, then lexing, then parsing. Within a file, the first error is the one with the smallest position."

Choice: a lexing error becomes an error token; the parser reports it when it reaches it, so a syntax error earlier in the file wins, and at the same position the lexing error wins.

### 14. Operation arguments whose shared type isn't accepted

Section 6: when the first non-literal argument has a type the operation doesn't accept (`add(1, true)`), MESSAGES.md's rule ("for later arguments, it is argument 1's type") doesn't fit, because argument 1 is a literal with no type.

Choice: `type_mismatch.argument` at that argument, with `${expected}` the group name (`a number`). When every argument is a literal and nothing is expected, the first literal's default (`i64` or `f64`) is the shared type, so `add(1, 2.0)` is `type_mismatch.float_for_int` at `2.0`.

### 15. `none`, `fill` and array literals with a non-matching expected type (resolved)

SPEC.md section 5.2 now rules: `no_type_context` only with no expected type at all; with an expected type of the wrong kind, `type_mismatch` at the value, which shows as `` `none` ``, `an array` (for `fill`), or the literal's own array type. Implemented as such. Also resolved (section 7.3): a slice argument has type `[]T`, so `print(buf[0..4])` is `type_mismatch`, not `slice_position`.

### 16. `sink` and `inout` on handle parameters

Section 7.2 and 7.4 don't say whether an `inout` handle parameter may be passed on as `sink` (it would close the caller's handle behind its back), or whether a `sink` parameter may be used as an `inout` place.

Choice: `sink` needs a handle `mutable` or a `sink` parameter (`not_a_place.sink` otherwise); a `sink` parameter may also be passed as `inout`.

### 17. Extra keys in `motl.toml`

Section 12.1: "a missing, repeated or extra key" is `bad_config`, but MESSAGES.md's `bad_config.order` needs an expected key, and none is expected after `stack_budget`.

Choice: a known key after all three is `bad_config.line`; an unknown key is `bad_config.unknown_key`; a known key out of place is `bad_config.order`.

### 18. A struct literal whose name isn't a struct

`pointt { east: 1 }`: no entry is specified.

Choice: `unknown_type` (with suggestions) at the name when nothing has that name; `not_callable` at the `{` when the name is a variable or another kind of item.

### 19. Order of evaluation in an assignment

Section 6 says arguments are evaluated left to right; for `place = value` it says nothing.

Choice: the place's indexes (and their bounds checks) first, then the value, then the store.

### 20. When `missing_arm` and `match_else.missing` are checked

Section 11.1 step 7.3: arm rules are checked "with the arms, after the arm's values and before its block". `missing_arm` and a missing `else` concern the closing `}`.

Choice: `duplicate_arm` after each arm's values; `match_else.choice` before the `else` block; `missing_arm` and `match_else.missing` after the last arm's block, at the `}`.

### 21. `${name}` and `${signature}` for another module's function

Choice: `${name}` is the call as written (`http.parse`); the signature uses the function's own name (`` `parse(text: []u8): u64` ``), with other modules' types by their use name.

### 22. `??T`

Section 5: "T in ?T is any value type except a slice or an optional", with no error named.

Choice: not reported (a slice inside is `slice_position`).

### 23. A call on an unknown module

`helpres.greet();` where `helpres` is not a `use` name, a local, or an item. Section 8.1 makes the path not a name, which would be `not_callable`; but the priority list of section 11.1 includes `unknown_module` among statement errors.

Choice: `unknown_module` at the first name (`unknown_module.single_file` for a single file). A value path like `helpres.limit` stays `unknown_name`, and a type `helpres.kind` stays `unknown_type` (section 5).
