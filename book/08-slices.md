# 8. Slices and proofs

A slice is a view of part of an array. It doesn't copy anything. This chapter shows slices, and then MotL's rule about reading past the end of one. You must prove each index is in range, or handle the case where it isn't.

## A view of part of an array

```motl
function total
  takes view values: slice of u64
  returns u64
 mutable sum: u64 = 0;
 for value in values do
  set sum to add(sum, value);
 end for
 return sum;
end function

function main
 let values: array 5 of u64 =
   array(1, 2, 3, 4, 5);
 print_u64(value: total(values));
 print(text: " ");
 print_u64(
   value: total(
   values: values from 1 until 3));
 print(text: "\n");
end function
```

```output
15 5
```

`total` takes a `slice of u64`: some `u64` values in a row, of any length. The whole array can go in, or a part of it. `values from 1 until 3` is the elements at 1 and 2. Like a `for` range, it stops before the end.

In Python, `values[1:3]` makes a new list. A MotL slice copies nothing. It points into the array. So it costs the same for ten elements or ten million.

## Changing through a slice

An `edit` slice lets the callee change the caller's array. It changes only the part it was given:

```motl
function clear
  takes edit values: slice of u64
 for index in 0 until length(values) do
  set values at index to 0;
 end for
end function

function main
 mutable values: array 5 of u64 =
   array(1, 2, 3, 4, 5);
 clear(
   edit values: values from 1 until 4);
 for value in values do
  print_u64(value);
 end for
 print(text: "\n");
end function
```

```output
10005
```

`clear` can't reach the 1 or the 5. It never sees them.

## Text is a slice of bytes

A string is a `slice of u8`: its bytes. It can be measured and sliced like any other slice:

```motl
function main
 let word: slice of u8 = "hello";
 print_u64(value: length(values: word));
 print(text: " ");
 print_bytes(
   bytes: word from 1 until 4);
 print(text: "\n");
end function
```

```output
5 ell
```

## A named slice holds still

`let` can name a slice. While that name is visible, the array under it can't change:

```motl
function main
 mutable values: array 3 of u64 =
   array(7, 8, 9);
 let window: slice of u64 =
   values from 0 until 2;
 set values at 0 to 1;
 print_u64(value: window at 0);
end function
```

```output
error: not_assignable at 6:6: `values` can't change while `window`, a slice of it named on line 4, is visible.
  help: A named slice keeps what it held when it was named. Change `values` after the block that holds `window` ends, or move the work with `window` into a function.
```

So `window` always shows what it showed when it was named. A reader never has to wonder whether some other line changed it.

## Reading past the end

Reading past the end of an array is one of the oldest bugs there is. In C it reads whatever memory comes next. In Python it raises an `IndexError`, at run time, perhaps far from the cause.

MotL checks before the program runs. Every `values at index` must be proven in range, or handled. Here is one that is neither:

```motl
function last_value
  takes view values: slice of u64
  returns u64
 let place: u64 =
   subtract(length(values), 1);
 return values at place;
end function

function main
 let values: array 3 of u64 =
   array(7, 8, 9);
 print_u64(value: last_value(values));
end function
```

```output
error: unproven_index at 6:16: Nothing shows that `place` is less than the length of `values`.
  help: Handle it: `let value: T = values at place otherwise ... end otherwise`. Or prove it: loop `for place in 0 until length(values: values) do`, check first with `if less(place, length(values: values)) then`, or leave first with `if not(less(place, length(values: values))) then return; end if`.
```

`place` looks safe. It is one less than the length. But MotL's proofs are simple on purpose, and this isn't one of them. The help lists the ones it knows.

## Three proofs

MotL accepts an index in three cases. Each one is easy to see by eye, too.

**A number on an array.** `values at 0` on an `array 4 of u64` is in range. The type says so.

**A loop over the length.** In `for index in 0 until length(values) do`, every `values at index` is in range. Chapter 6's `fill` example used this.

**A check first.** After `if less(place, length(values)) then`, inside that block, `values at place` is in range. A check that leaves works too, and it reads better:

```motl
function last_value
  takes view values: slice of u64
  returns optional u64
 if equal(length(values), 0) then
  return none;
 end if
 let place: u64 =
   subtract(length(values), 1);
 if not(
   less(place, length(values))) then
  return none;
 end if
 return some values at place;
end function

function main
 let values: array 3 of u64 =
   array(7, 8, 9);
 let last: u64 =
   last_value(values) otherwise
  return;
 end otherwise
 print_u64(value: last);
 print(text: "\n");
end function
```

```output
9
```

The second check can never fail. It is there for the proof, and it costs one comparison. The first check matters too. For an empty slice, `subtract(0, 1)` would overflow and trap.

The proof only counts what can't change. `place` is a `let`, so after the check, it stays checked. A `mutable` index proves nothing, since a later line could change it.

## Or handle it

Sometimes a proof is more trouble than it's worth. Then the index gets a handler, like a value that may be missing:

```motl
function value_at
  takes view values: slice of u64,
  view place: u64 returns u64
 let value: u64 =
   values at place otherwise
  return 0;
 end otherwise
 return value;
end function

function main
 let values: array 3 of u64 =
   array(7, 8, 9);
 print_u64(
   value: value_at(values, place: 1));
 print_u64(
   value: value_at(values, place: 5));
 print(text: "\n");
end function
```

```output
80
```

The handler runs when the index is out of range. Here it gives 0. A handler on a `set` has one more rule. It can't simply return and drop the write, as chapter 7 showed.

Either way, the out-of-range case is written down. A reader sees what happens there, without running anything.

## What you've seen

- `slice of T` views part of an array without copying it.
- `values from 1 until 3` is a slice. A whole array passes as one too.
- An `edit` slice changes only the part it was given.
- A string is a `slice of u8`.
- A named slice's array can't change while the name is visible.
- Every index is proven in range, or has a handler.
- The proofs: a number on an array, a loop over the length, or a check first.
