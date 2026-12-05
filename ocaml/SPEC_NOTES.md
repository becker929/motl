# OCaml compiler: spec notes

Places where SPEC.md, MESSAGES.md or the corpus left a choice, and what this
compiler does. Each entry gives the file, the section, the readings and the
choice.

## Settled by the lead (already in SPEC.md / MESSAGES.md)

1. **`inout` parameter that is only assigned** (SPEC 7.1; `run/v1_inout`,
   `run/v1_var_changed_by_inout_only`, `fail/v1_exclusive_access`). Assigning
   an `inout` parameter counts as a use. Implemented.
2. **A handle `mutable` that is only returned** (SPEC 7.1). Counts as changed, so
   it is not `var_never_assigned`. Implemented.
3. **`unknown_type.foreign` before `.suggest`** (MESSAGES.md). Implemented
   (otherwise `int` would suggest `i16`, and `str` would suggest itself).
4. **`duplicate_variant`** now has a MESSAGES.md entry; generated like the rest.
5. **`bad_string.not_nfc` `${U}`**: the first code point at or after the first
   difference whose combining class isn't 0. Implemented (U+0301 for `e\u{301}`).
6. **`run/v1_optionals.out`** and **`fail/foreign_for_loop.motl`** (3:18) were
   corpus bugs; this compiler already gave the fixed results.

## Stale slice 1 `.err` files (25)

These give the right code and position but old wording, so they fail only on
text: `fail/` `assign_to_param` `bool_to_add` `foreign_const` `foreign_switch`
`int_condition` `let_type_mismatch`
`missing_semicolon` `mutual_recursion` `not_nfc` `number_trailing_dot`
`print_a_number` `self_recursion` `str_type` `string_as_number`
`string_as_value` `string_not_nfc` `string_to_unknown_param_type`
`syn_code_outside_function` `syn_missing_body_after_type` `syn_missing_type`
`syn_number_as_statement` `syn_param_first` `unreachable_after_if_else`
`unreachable_after_return` `wrong_arity`.

Two of them differ in more than template text, so check them when
re-snapshotting:

- `int_condition`, `let_type_mismatch` (MESSAGES 3, "how types are shown"):
  `if 1 {` / `let flag: bool = 5;`. The old text calls the literal `` `i64` ``.
  Settled by the lead (MESSAGES.md section 3): a literal where the expected
  type isn't a number is always "a whole number". That includes the argument
  of `print`, `bytes_of`, `length` and `is_some` (so `print_a_number` is stale
  too).
- `initializer_type_before_argument_type`: settled by the lead (SPEC 6). An
  argument of a type the operation doesn't accept is `type_mismatch` there,
  and the call then has no type, so it is accepted wherever it appears. The
  file now expects 3:26.

## Spec readings

7. **Lexing vs parsing errors** (SPEC 11.1 step 2: "the first error is the one
   with the smallest position"). Lexing stops at its first error and leaves an
   error token. A syntax error at an earlier token is reported first.
8. **`for` range block** (MESSAGES `syntax.cond_block` says it also covers
   "the range of for", and `syntax.for_block` covers the same place).
   **Chosen: `for_block`.** It is specific to `for`, and `cond_block`'s help
   (`for done { ... }`) doesn't fit.
9. **`${example}` in `handle_in_value`** is not defined. **Chosen:** the name
   being declared (variable, field, constant or parameter).
10. **`??T`** (SPEC 5: "T in ?T is any value type except a slice or an
    optional") names no error code. **Chosen:** `unknown_type` at the inner
    `?`, with `${name}` the whole type's text.
11. **Expected result type for an all-literal operation** (SPEC 5.2). Used
    only for operations whose result has the operands' type (`add` …
    `fused_multiply_add`). It is not used for `equal` … `greater_or_equal` or `expect_equal`: otherwise
    `expect(equal(1, 2))` would make both literals `bool`.
12. **Operands that are not literals** are checked with no expected type.
    Only literals take the shared type.
13. **`bytes_of` in the C** (SPEC 14.2 says it is written like `print`'s
    string literal). The checker (15.2) forbids string literals outside call
    arguments, and no runtime function takes one to fill an array. **Chosen:**
    a brace list of byte values.
14. **`${what}` in `no_type_context`**: settled by the lead (MESSAGES.md). It is
    `` `none` `` or `` `fill` `` with backticks, or the words "an array".
15. **Field access on a value that isn't a struct** (`east.right` with `east: i64`) has
    no entry of its own. **Chosen:** `unknown_field` with `${struct}` the type
    and an empty field list.
16. **Mismatches for array elements, `fill` values and `some` values** have no
    entry of their own. **Chosen:** `type_mismatch.widening`, whose text is
    generic. Struct literal fields use `type_mismatch.declaration` with the
    field's name.
17. **Calls through a module** (`http.parse(...)`): `${name}` in messages is
    the path as written, and "the call's name" (for `wrong_arity`,
    `unhandled_error`, `recursion`, `expect` locations) is the path's first
    token.
18. **`syntax.after_name` `${name}`** ("the path's last part"): the path's last
    identifier, skipping index parts.
19. **motl.toml:** an extra known key after all three keys gives
    `bad_config.line`, since no key belongs there for `bad_config.order`.
    `stack_budget` must be decimal, with no leading zeros.
20. **"Declared in this function"** (MESSAGES `unknown_name`): parameters,
    `let`s and `mutable`s only, as written. `for` variables and `else` bindings
    don't count. Suggestions draw on every visible name.
21. **`unused_use` `${module}`**: the module's full path as written in the `use`.
22. **Check order inside steps 4 and 5:** one item at a time, in source order
    (step 4: `reserved_name` then the duplicate check; step 5: a declaration's
    duplicate fields or variants, then its field types).
23. **`sink` parameters** (SPEC 11.3 tracks only `mutable`s). A `sink` handle
    parameter is tracked like a `mutable`: live at entry, and it must be consumed.
    Passing an `inout` handle parameter as `sink` is `not_a_place.sink`, since
    the caller still owns it.
24. **Field order in struct literals** (SPEC 8.2, "the first field out of
    place"). The known, non-repeated fields as given are compared with the
    same fields in declaration order. The first mismatch is out of place.
25. **`bytes_of("")`**: `bad_array_size` with `${text}` = `0`.
26. **`recursive_type`** also follows optional fields (`?node` holds a `node`).
27. **Unknown types in signatures** (slice 1 corpus:
    `string_to_unknown_param_type`, `void_to_unknown_param_type`,
    `unknown_result_type_as_statement`). Before a function's own signature is
    checked, calls to it see an unknown type as "anything but a string or
    nothing". So earlier calls still report `type_mismatch`, `void_value` and
    `unused_result`.
28. **Test names** use the module path (`net.http: touch`).
29. **The checker vs the naming rule** (SPEC 14.2 vs 15.2): `tools/check_c.py`
    rejects every identifier ending in `_t` that isn't a `<stdint.h>` type. A
    MotL name like `my_t` is legal, but its required C name `v_my_t` is
    rejected. This compiler follows 14.2, so such programs fail the checker.
    The spec or the checker should change.
30. **`#line` inside `match`**: the C lines that test an arm's values carry the
    `when` line.
