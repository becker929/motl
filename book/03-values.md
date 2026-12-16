# 3. Values

This chapter is about numbers and truth values. It shows how to name them and combine them. It also shows what happens at their edges. It also shows MotL's strangest-looking choice. There are no operators like `+` and `<`. Every operation is a call.

## Naming a value

`let` names a value that never changes. `mutable` names one that may. `set` changes it:

```motl
function main
 mutable count: u64 = 0;
 for index in 0 until 4 do
  set count to add(count, index);
 end for
 print_u64(value: count);
 print(text: "\n");
end function
```

```output
6
```

Each name says its type after a colon: `count: u64`. MotL never guesses a variable's type from its value.

Change a `let`, and the error tells you which word to use instead:

```motl
function main
 let count: u64 = 0;
 set count to 1;
 print_u64(value: count);
end function
```

```output
error: not_assignable at 3:6: `count` was declared with `let` on line 2, so it can't change.
  help: To change it, declare it with `mutable`: `mutable count: u64 = ...;`.
```

The opposite mistake is an error too. A `mutable` that never changes should have been a `let`. So the word in front of a name always tells the truth:

```motl
function main
 mutable count: u64 = 0;
 print_u64(value: count);
end function
```

```output
error: var_never_assigned at 2:10: `count` is a `mutable`, but it never changes.
  help: If it should change, change it somewhere, like `set count to ...;`. If it shouldn't, declare it with `let`: `let count: u64 = ...;`.
```

Every variable must also be read. A value nobody reads is usually a bug.

## The types

| Type | What it holds |
| --- | --- |
| `i8` `i16` `i32` `i64` | whole numbers, negative or not |
| `u8` `u16` `u32` `u64` | whole numbers from 0 up |
| `f32` `f64` | numbers with a point, like `0.5` |
| `bool` | `true` or `false` |

The digits say how many bits. A `u8` holds 0 to 255. An `i64` holds about nine quintillion either way.

Python has one integer type, and it grows as needed. MotL has eight, and none of them grows. Fixed sizes are what make a program's memory known in advance. They also mean a number can run out of room. That comes up below.

A number written in the code, like `3`, has no type of its own. It takes the type the place expects. In `let count: u64 = 3;`, the `3` is a `u64`.

A whole number and a number with a point are different things. `1` is a whole number and `1.0` is not.

## Operations are calls

Where Python writes `2 + 3 * 4`, MotL writes this:

```motl
function main
 let total: i64 =
   add(2, multiply(3, 4));
 print_i64(value: total);
 print(text: "\n");
end function
```

```output
14
```

There is no `+`, no `*` and no `<`. There are `add`, `multiply` and `less`. This looks wordy, and it is. It buys three things.

First, there is no precedence to remember. In `2 + 3 * 4`, the reader must know that `*` goes first. In `add(2, multiply(3, 4))`, the nesting says it.

Second, every name has one meaning. In many languages, `/` divides whole numbers one way and decimals another. In MotL, `divide` is for numbers with a point. Whole numbers have two kinds of division, and each has its own name:

```motl
function main
 let low: i64 = negate(7);
 print_i64(
   value: divide_truncate(low, 2));
 print(text: " ");
 print_i64(value: divide_floor(low, 2));
 print(text: "\n");
end function
```

```output
-3 -4
```

`divide_truncate` drops what's after the point, toward zero. `divide_floor` rounds down. Python's `//` is the second one, and C's `/` is the first. MotL makes you say which.

Third, a program can be read aloud. "add given two also multiply given three also four finish finish" is clumsy. But it can't be heard two ways.

A minus sign is a call too: `negate(7)` is minus seven.

## Comparing and deciding

Comparisons are calls that give a `bool`: `equal`, `not_equal`, `less`, `less_or_equal`, `greater` and `greater_or_equal`. `and`, `or` and `not` combine them:

```motl
function main
 let count: u64 = 7;
 let odd: bool =
   equal(remainder(count, 2), 1);
 print_bool(
   value: and(odd, greater(count, 5)));
 print(text: "\n");
end function
```

```output
true
```

Both sides of an operation must have the same type. A `u64` can't be compared with a `u8`:

```motl
function main
 let count: u64 = 7;
 let small: u8 = 7;
 print_bool(value: equal(count, small));
end function
```

```output
error: type_mismatch at 4:33: Argument 2 of `equal` is `u8`, but argument 1 is `u64`.
  help: Both sides of an operation must have the same type. Convert one with `convert value to u64`.
```

## At the edge: overflow

A `u8` holds up to 255. What is 200 plus 100?

```motl
function main
 let big: u8 = 200;
 let total: u8 = add(big, 100);
 print_u64(value: total);
end function
```

```output
trap: overflow
```

The program stops. It prints `trap: overflow` and exits with status 101. This is a trap: a stop that the language defines. C would quietly give 44 here, or something worse. Python would give 300, since its integers grow.

MotL's rule is that every program has one behavior. An answer that is silently wrong breaks that rule. A trap keeps it. The same program, given the same input, stops at the same place every time.

When wrapping around is what you want, say so. `wrap_add` gives the low eight bits:

```motl
function main
 let big: u8 = 200;
 let total: u8 = wrap_add(big, 100);
 print_u64(value: total);
 print(text: "\n");
end function
```

```output
44
```

Dividing by zero traps too, as `divide_by_zero`. So does any other operation whose answer doesn't fit its type.

## Changing type

A value moves to a wider type by itself, when no information can be lost. A `u8` fits in a `u64`:

```motl
function main
 let small: u8 = 7;
 let wide: u64 = small;
 print_u64(value: wide);
 print(text: "\n");
end function
```

```output
7
```

Nothing else changes type by itself. Going narrower takes one of three words, and each says how:

- `convert value to u8` keeps the value exactly, or traps.
- `truncate value to u8` keeps the low bits, and drops the rest.
- `bitcast value to i8` keeps every bit and reads them as the other type.

```motl
function main
 let wide: u64 = 300;
 let small: u8 = convert wide to u8;
 print_u64(value: small);
end function
```

```output
trap: conversion
```

300 doesn't fit in a `u8`, so `convert` traps. `truncate` would give 44.

## Printing

Each type has its own print: `print_i64`, `print_u64`, `print_f64` and `print_bool`. `print` takes text. None of them adds a new line, so the examples print `"\n"` after.

A narrower number prints through the wider function. A `u8` goes to `print_u64` by the widening rule above.

## What you've seen

- `let` never changes, `mutable` must change, and `set` changes it.
- Every name says its type.
- Operations are calls: `add`, `less`, `negate`.
- Each kind of division has its own name.
- Both sides of an operation have one type.
- Overflow, division by zero and a lossy `convert` trap.
- Widening is automatic. Narrowing is `convert`, `truncate` or `bitcast`.
