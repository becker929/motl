# 9. Memory

Arrays have a size fixed in the code. Real programs often learn their sizes while they run. A WAV file says how many samples it holds only once it's opened. This chapter shows where such data lives: in a region. It also shows lists, which grow, and structs that hold slices.

## Regions

A region is memory taken while the program runs. Here is one holding a thousand numbers:

```motl
function main
 mutable memory: region =
   region_create(bytes: 4_096) otherwise
  exit(code: 1);
 end otherwise
 let count: u64 = 1_000;
 mutable squares: slice of u64 =
   region_take(edit memory,
   count) otherwise
  trap(reason: "the region is full");
 end otherwise
 for index in 0 until length(
   values: squares) do
  set squares at index to
    multiply(index, index);
 end for
 mutable total: u64 = 0;
 for value in squares do
  set total to add(total, value);
 end for
 print_u64(value: total);
 print(text: "\n");
 region_release(sink memory);
end function
```

```output
332833500
```

There are three steps. `region_create` makes the region. `region_take` takes a slice from it, of any length, every element zero. `region_release` gives all of it back at once.

The 4096 is only a first guess. When a take doesn't fit, the region asks the system for another block. Both can fail, so both have handlers.

## Memory goes back once, all together

Python frees memory for you, when nothing refers to it any more. C makes you free each piece. A slip there is a famous kind of bug. MotL does neither. A region's slices are never freed one by one. They all go back together, with the region.

Then MotL checks two things. A region must be released, on every path:

```motl
function main
 mutable memory: region =
   region_create(bytes: 4_096) otherwise
  exit(code: 1);
 end otherwise
 print(text: "done\n");
end function
```

```output
error: handle_not_closed at 7:1: `memory` is still open here, where it goes out of reach.
  help: Close every handle on every path: `region_release(sink memory);`. Even when leaving early on an error.
```

And after it's released, nothing taken from it may be used:

```motl
function main
 mutable memory: region =
   region_create(bytes: 4_096) otherwise
  exit(code: 1);
 end otherwise
 mutable squares: slice of u64 =
   region_take(edit memory,
   count: 4) otherwise
  trap(reason: "the region is full");
 end otherwise
 region_release(sink memory);
 print_u64(
   value: length(values: squares));
end function
```

```output
error: handle_used_after_close at 13:26: `squares` was taken from `memory`, which was released on line 11.
  help: A slice's memory goes with its region. Use `squares` before releasing `memory`, and never pass both to one call.
```

Notice `sink` in `region_release(sink memory)`. It is the third mode, after `view` and `edit`. A `sink` parameter takes the thing away for good. After the call, the caller can't use it. Chapter 10 says more.

## Lists grow

A slice from a region has its length when it's taken. A list starts empty and grows:

```motl
function is_prime
  takes view candidate: u64,
  view primes: list of u64 returns bool
 for place in 0 until list_length(
   items: primes) do
  let known: u64 = primes at place;
  if equal(remainder(candidate, known),
    0) then
   return false;
  end if
 end for
 return true;
end function

function main
 mutable memory: region =
   region_create(bytes: 64) otherwise
  exit(code: 1);
 end otherwise
 mutable primes: list of u64 =
   list_create(edit memory);
 for candidate in 2 until 100 do
  if is_prime(candidate, primes) then
   list_add(edit items: primes,
     value: candidate) otherwise
    trap(reason: "the region is full");
   end otherwise
  end if
 end for
 print_u64(
   value: list_length(items: primes));
 print(text: " primes\n");
 region_release(sink memory);
end function
```

```output
25 primes
```

This is the closest thing to a Python list. `list_add` is `append`. `list_length` is `len`. `primes at place` reads one value, with the same proofs as an array.

A list lives in a region. When it fills, `list_add` takes a piece twice as big and copies the values over. The old piece stays in the region until the region goes. So a list needs no size guessed up front.

## Nothing watches a list grow

There is one thing a list won't allow. Nothing may view it while it might grow. Growing moves its values to new memory. A slice of the old memory would then read stale values.

So the rules of `edit` cover it. `list_add` takes the list by `edit`, so nothing else in that call may see it. A slice named from a list fixes the list, as chapter 8 showed for arrays. While the slice is visible, the list can't grow.

## Structs that hold slices

A struct can hold a slice or a list. So one value can carry a job's whole state: its input, its results and its settings.

```motl
struct picked
 edit kept: list of u64
 limit: u64
end struct

function keep_small
  takes edit picks: picked,
  view value: u64
 if greater(value, picks.limit) then
  return;
 end if
 list_add(edit items: picks.kept,
   value) otherwise
  trap(reason: "the region is full");
 end otherwise
end function

function main
 mutable memory: region =
   region_create(bytes: 64) otherwise
  exit(code: 1);
 end otherwise
 mutable kept: list of u64 =
   list_create(edit memory);
 mutable picks: picked =
   make picked(edit kept, limit: 10);
 keep_small(edit picks, value: 4);
 keep_small(edit picks, value: 40);
 keep_small(edit picks, value: 7);
 print_u64(
   value: list_length(
   items: picks.kept));
 print(text: "\n");
 region_release(sink memory);
end function
```

```output
2
```

The field `kept` says `edit`. So `picks` may add to the list. Without `edit`, the struct could only read it.

## A lent list

Once `kept` is lent to `picks`, the name `kept` is off limits. The struct is the only way in:

```motl
struct picked
 edit kept: list of u64
 limit: u64
end struct

function main
 mutable memory: region =
   region_create(bytes: 64) otherwise
  exit(code: 1);
 end otherwise
 mutable kept: list of u64 =
   list_create(edit memory);
 mutable picks: picked =
   make picked(edit kept, limit: 10);
 print_u64(
   value: list_length(items: kept));
 _ = picks;
 region_release(sink memory);
end function
```

```output
error: exclusive_access at 16:30: `kept` was passed into `picks` by `edit` on line 13, so it can't be named while `picks` is visible.
  help: Reach it through the struct, like `picks.field`. Or name `kept` after the block that holds `picks` ends.
```

It's the `edit` rule again, stretched over a block. One way to reach each piece of memory, at any moment.

Such a struct has limits of its own. It is never returned, copied or stored. It lives in the block where it was made. That's how MotL knows it can't outlive what it holds.

## What you've seen

- A region is memory taken while the program runs, and given back all at once.
- `region_take` gives a slice of any length, every element zero.
- A region is released on every path. Nothing from it is used after.
- `sink` takes a value away from the caller for good.
- `list of T` grows with `list_add`. Its memory is a region's.
- Nothing may view a list while it may grow.
- A struct can hold slices and lists. Its `edit` fields are lent to it.
