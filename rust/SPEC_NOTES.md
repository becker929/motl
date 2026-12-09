# Rust compiler: spec notes

Places where SPEC.md or MESSAGES.md is unclear, or where a corpus file
seems to disagree with them, and what this compiler does. Each entry gives
the file, the spec section, the readings, and the choice.

## Corpus files that disagree with the spec

### 1. Slice 1 `.err` files with old message text (25 files)

- Files: `corpus/fail/{assign_to_param, bool_to_add, foreign_const,
  foreign_switch, int_condition, let_type_mismatch, missing_semicolon,
  mutual_recursion, not_nfc, number_trailing_dot, print_a_number,
  self_recursion, str_type, string_as_number, string_as_value,
  string_not_nfc, string_to_unknown_param_type, syn_code_outside_function,
  syn_missing_body_after_type, syn_missing_type, syn_number_as_statement,
  syn_param_first, unreachable_after_if_else, unreachable_after_return,
  wrong_arity}.err`
- Spec: MESSAGES.md (all sections).
- These were snapshotted from the slice 1 compilers. The code and position
  of each still match; only the text differs, and in every case the text
  this compiler prints is the v0.1 template from MESSAGES.md (for example
  `not_nfc` no longer names a combining mark, `syntax.call_end` replaced
  `syntax.semicolon` after a call, `recursion`'s help no longer says
  `while`, the argument entries name type groups like "a number").
- Choice: follow MESSAGES.md. These `.err` files need regenerating.
- Two of them, `int_condition` and `let_type_mismatch`, also turn on
  the lead's ruling that a literal meeting a non-numeric type is shown as
  "a whole number", never `` `i64` ``.
- The lead has said these will be re-snapshotted; they are reported here
  and not matched.

## Gaps and ambiguities in the spec

### 2. The expected type inside `equal`, `less` and other operations whose result is `bool`

- Spec: section 5.2, "If every argument of such an operation is a literal,
  they take the type expected for the operation's result, when that is a
  type the operation accepts".
- `print_bool(equal(1, 2))`: the result is expected to be `bool`, and `equal`
  accepts `bool` arguments, so read literally the literals would have to
  be `bool`.
- Choice: the expected result type is passed on to the arguments only for
  operations whose result is the shared argument type (`add` ... `shift_right`,
  `negate`, `divide`, `fused_multiply_add`). For `equal`, `not_equal`, `less` ... `greater_or_equal` and `expect_equal`,
  literals default to `i64` / `f64`. A non-literal first argument gets the
  same expected type as a hint (so `let small: u8 = add(multiply(2, 3), 1);`
  types `multiply` as `u8`).

### 3. `${example}` in `handle_in_value` is not defined

- MESSAGES.md: the help line has `mutable ${example}: ${type_bare} = ...`.
- Choice: the name being declared (the `let`, field, constant or
  parameter); with no name (a conversion target), the handle type's name.

### 4. `${what}` in `no_type_context`

- MESSAGES.md: "`${what}` is `none`, `fill` or `an array`", all three
  marked as code.
- Choice: `` `none` ``, `` `fill` `` with backticks, `an array` without
  (it is a phrase, not code).

### 5. Mismatches inside struct fields, array elements and `some`

- Spec: section 5.1 (widening applies there); MESSAGES.md has
  `declaration`, `assignment`, `argument`, `return_value` entries, none
  for a field, an element or the value in `some`.
- Choice: `type_mismatch.widening` ("`T` is expected here, but this is
  ...") for any mismatch there, numeric or not, at the value.

### 6. `inout` arguments and widening

- Spec: section 8.1 says each argument must have the parameter's type
  "with widening".
- An `inout` argument is a place the callee writes, so `u8` can't stand in
  for `u32`. Choice: inout and sink arguments must have exactly the
  parameter's type (`type_mismatch.argument`).

### 7. Sinking or returning an `inout` handle parameter

- Spec: section 7.2 ("a sink argument must be a plain variable name of a
  handle type") and 7.4 (consumed exactly once on every path).
- Readings: (a) any handle-typed name, including an inout parameter, may
  be sunk; (b) an inout parameter is borrowed, so consuming it would let
  the caller use or close it again, which the handle walk can't see.
- Choice: (b): `sink` of an inout parameter is `not_a_place`, and
  `return name;` of one is `handle_copy`. The walk tracks inout handle
  parameters for use after close but doesn't require them to be closed;
  `sink` parameters must be consumed like `mutable`s.

### 8. "Declared in this function" for `unknown_name`

- MESSAGES.md: "a parameter, `let` or `mutable` with that name exists anywhere
  in `${fn}`".
- Choice: exactly those; `for` variables and `else` bindings are not
  counted, so using one outside its block gives the plain entries.

### 9. Struct literal field order

- Spec: section 8.2, "Fields out of order: `field_order` at the first
  field out of place."
- Readings: (a) the first field that differs from the declaration order
  position by position; (b) the first field that has a field declared
  before it written after it.
- Choice: (b). With (a), `point { north: 2 }` (missing `east`) would be
  `field_order`; with (b) it is `missing_field`, which says what is wrong.

### 10. `motl.toml` after all three settings

- Spec: section 12.1 ("a missing, repeated or extra key ... is
  `bad_config`").
- A known key after `stack_budget` has no "key that belongs here" for
  `bad_config.order`. Choice: `bad_config.line` at the line.

### 11. `??T`

- Spec: section 5, "T in ?T is any value type except a slice or an
  optional", with no error code given.
- Choice: not reported (it compiles as a nested optional). A slice inside
  `?` is `slice_position`.

### 12. `match_else`, `missing_arm` timing

- Spec: section 11.1 step 7.3, arm rules "are checked with the arms, after
  the arm's values and before its block".
- `duplicate_arm` is checked after each arm's values and before its block;
  `match_else.choice` when the `else` arm is reached, before its block;
  `missing_arm` and `match_else.missing`, which are at the closing `}`,
  after every arm.

### 13. `handle_closed_in_loop` and `handle_not_closed` at the same `break`

- Spec: section 11.3. Both can apply at one `break` or `continue`.
- Choice: `handle_closed_in_loop` first (the loop rule is listed first).

### 14. Values the spec leaves without an entry

- A struct name or module name used as a value, or a choice name with no
  variant: `unknown_name.value`.
- `.field` on a value that is not a struct: `unknown_field` with the
  type as `${struct}` and `none` as `${fields}`.
- A call on `module.item` where the item is not a function, or a struct
  literal on a name that is not a struct: `not_callable`.
- `some(value)` with no expected type, where the value is an optional,
  slice, handle or string: `type_mismatch.argument` on `some`.

### 15. A directory under `src/` that links back to one around it

- Spec: section 12.2, "Every file under `src/` whose name ends in `.motl` is
  a module". It says nothing of links.
- Following such a link never ends: `src/a/loop` → `src/a` → ...
- Choice: links are followed, as before, but a directory already being
  walked, reached again inside itself, is skipped. A link to anywhere else
  is still walked.

### 16. Compiler bugs

- Spec: section 11.2's `internal_error` and MESSAGES.md section 9.
- Where the checker or emitter finds a table entry missing that it made
  itself, it reports `internal_error` naming the line of `src/` that found
  it. The position is the statement being checked, or the line being
  emitted, when known, and 1:1 otherwise. No corpus program reaches one.

## Resolved by the lead during this work

- An `inout` parameter that is assigned counts as used, and a handle `mutable`
  that is returned counts as changed (SPEC 7.1). Implemented.
- `[unknown_type.foreign]` now comes before `[unknown_type.suggest]`, and
  `[duplicate_variant]` has an entry (MESSAGES.md). Implemented.
- `bad_string.not_nfc`'s `${U}` is the first code point with a nonzero
  combining class at or after the first difference. Implemented.
- `run/v1_optionals` and `fail/foreign_for_loop` were fixed in the corpus.
- A literal where the expected type isn't a number is "a whole number" or
  "a float" (`print(42)`, `if 1 {`, `when 1` on a choice, `is_some(3)`...).
  Implemented.
- An argument of a type the operation doesn't accept is the error, and the
  call then has no type (`initializer_type_before_argument_type` now
  expects 3:26). Already the behaviour.
