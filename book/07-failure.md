# 7. Nothing and failure

Some values may be missing. Some work may fail. Python has `None` for the first and exceptions for the second. Both can be ignored until they crash something far away. In MotL, a missing value or a failure must be handled right where it appears. This chapter shows how.

## optional: a value that may be missing

```motl
function first_even
  takes view values: array 4 of u64
  returns optional u64
 for value in values do
  if equal(remainder(value, 2), 0) then
   return some value;
  end if
 end for
 return none;
end function

function main
 let values: array 4 of u64 =
   array(5, 8, 13, 21);
 let found: u64 =
   first_even(values) otherwise
  print(text: "no even value\n");
  return;
 end otherwise
 print_u64(value: found);
 print(text: "\n");
end function
```

```output
8
```

`optional u64` is a `u64` or nothing. `some value` gives one, and `none` gives nothing.

To get the number out, the caller adds `otherwise`. The block after it runs when there is nothing. Below it, `found` is a plain `u64` that is surely there.

An optional can't be used as if it were its value:

```motl
function first_even
  takes view values: array 4 of u64
  returns optional u64
 for value in values do
  if equal(remainder(value, 2), 0) then
   return some value;
  end if
 end for
 return none;
end function

function main
 let values: array 4 of u64 =
   array(5, 7, 13, 21);
 let found: u64 = first_even(values);
 print_u64(value: found);
end function
```

```output
error: type_mismatch at 15:19: `found` is declared `u64`, but its value is `optional u64`.
  help: Change the type or the value so they match.
```

In Python, a function that sometimes returns `None` looks like any other. The reader finds out at run time. In MotL, the header says `optional`, and the caller can't forget.

## A handler must leave

The `otherwise` block must leave. It ends with `return`, `break`, `continue`, `fail`, `exit` or `trap`:

```motl
function main
 let found: optional u64 = none;
 let value: u64 = found otherwise
  print(text: "nothing\n");
 end otherwise
 print_u64(value);
end function
```

```output
error: else_not_ending at 5:2: This `otherwise` block can reach its end.
  help: The code after it runs only when nothing went wrong, so the block must leave: end it with `return`, `fail`, `break`, `continue`, `exit(code: ...)` or `trap(reason: "...")`.
```

If the block fell through, the code below would run with no value. So it can't.

## fails: work that may fail

A function that can fail says what errors it gives. The errors are a choice:

```motl
choice amount_error
 negative
 over_limit
end choice

function checked_amount
  takes view amount: i64 returns i64
  fails amount_error
 if less(amount, 0) then
  fail amount_error.negative;
 end if
 if greater(amount, 1_000) then
  fail amount_error.over_limit;
 end if
 return amount;
end function

function main
 let kept: i64 =
   checked_amount(
   amount: 5_000) otherwise
  match failure
   when amount_error.negative then
    print(text: "negative\n");
   when amount_error.over_limit then
    print(text: "over the limit\n");
  end match
  return;
 end otherwise
 print_i64(value: kept);
end function
```

```output
over the limit
```

`fail` returns an error instead of a value. In the caller's handler, `failure` is that error. Because it's a choice, a `match` on it must cover every kind.

## Every error is handled where it happens

A call that can fail must have a handler, right there:

```motl
choice amount_error
 negative
end choice

function checked_amount
  takes view amount: i64 returns i64
  fails amount_error
 if less(amount, 0) then
  fail amount_error.negative;
 end if
 return amount;
end function

function main
 let kept: i64 =
   checked_amount(amount: 5);
 print_i64(value: kept);
end function
```

```output
error: unhandled_error at 16:4: `checked_amount` can fail with `amount_error`, and this call doesn't handle it.
  help: Every error is handled where it happens: `checked_amount(...) otherwise ...`. The handler must leave: `return`, `fail`, `break`, `continue`, `exit` or `trap`.
```

This is the opposite of exceptions. A Python exception can pass up through many functions that never mention it. A reader can't tell which calls might throw. In MotL, every call that can fail is marked where it's made.

## Passing an error up

Often the right thing is to hand the error to your own caller. `otherwise fail` does that in two words:

```motl
choice amount_error
 negative
end choice

function checked_amount
  takes view amount: i64 returns i64
  fails amount_error
 if less(amount, 0) then
  fail amount_error.negative;
 end if
 return amount;
end function

function total
  takes view first: i64,
  view second: i64 returns i64
  fails amount_error
 let one: i64 =
   checked_amount(
   amount: first) otherwise fail;
 let two: i64 =
   checked_amount(
   amount: second) otherwise fail;
 return add(one, two);
end function

function main
 let sum: i64 =
   total(first: 3,
   second: negate(2)) otherwise
  print(
    text: "an amount is negative\n");
  exit(code: 1);
 end otherwise
 print_i64(value: sum);
end function
```

```output
an amount is negative
```

The error still travels up, as an exception would. But every step it passes is written down. `total` says `fails amount_error` in its header, and each call says `otherwise fail`.

## trap: when nothing can be done

Sometimes there is no sensible way to go on. Then `trap` ends the program, with a reason:

```motl
function main
 mutable values: array 4 of u64 =
   fill(value: 0);
 let place: u64 = 9;
 set values at place to 1 otherwise
  trap(
    reason: "the place is past the end");
 end otherwise
 print_u64(value: values at 0);
end function
```

```output
trap: trap at 6:3: the place is past the end
```

A trap is not a crash. It is a defined stop. The same input gives the same line, every time, with status 101.

## A dropped write must say so

One handler is refused outright. When a `set` can't happen, the handler can't just `return` as if all were well:

```motl
function main
 mutable values: array 4 of u64 =
   fill(value: 0);
 let place: u64 = 9;
 set values at place to 1 otherwise
  return;
 end otherwise
 print_u64(value: values at 0);
end function
```

```output
error: silent_handler at 6:3: This handler drops the write and returns as if nothing went wrong.
  help: A dropped write must say so. End the program and say why, `trap(reason: "the list is full");`, or `fail` with an error the caller handles, or handle it.
```

This rule is new in v0.13. The MotL compiler, written in MotL, had 125 handlers like this. Some of them could silently drop parts of its output. Now each one either traps with a reason or reports an error.

## What you've seen

- `optional T` is a value or `none`. `otherwise` handles the `none`.
- `fails E` lists a function's errors as a choice. `fail` gives one.
- Every call that can fail is handled where it's made.
- In a handler, `failure` is the error.
- A handler must leave. `otherwise fail` passes the error up.
- `trap(reason: "...")` ends the program, the same way every time.
- A handler can't quietly drop a write.
