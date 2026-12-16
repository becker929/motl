# 10. Handles

A file, a network connection or a device belongs to the operating system. The program borrows it and must give it back. MotL calls such a thing a handle. Chapter 9 met one already: a region. This chapter shows the rule all handles follow. Each one is closed exactly once, on every path.

## A table

A table finds values by a text key, like a Python `dict`. It's a handle too:

```motl
function main
 mutable scores: table of u64 =
   table_create(capacity: 16) otherwise
  exit(code: 1);
 end otherwise
 table_put(edit entries: scores,
   key: "ada", value: 36) otherwise
  trap(reason: "the table is full");
 end otherwise
 let score: u64 =
   table_find(edit entries: scores,
   key: "ada") otherwise
  table_release(sink entries: scores);
  return;
 end otherwise
 print_u64(value: score);
 print(text: "\n");
 table_release(sink entries: scores);
end function
```

```output
36
```

The pattern is the same for every handle. A call opens it, and the `mutable` holds it. Calls use it by `edit`. One call closes it by `sink`.

MotL's handles are a short list. There are files, network listeners and connections, regions, queues, tables, and audio and MIDI devices. Each comes with its own functions to open, use and close it.

## Closed on every path

Python closes a file for you with `with open(...)`, if you remember to write `with`. MotL checks every path instead. Here the handler leaves early, and forgets the table:

```motl
function main
 mutable scores: table of u64 =
   table_create(capacity: 16) otherwise
  exit(code: 1);
 end otherwise
 let score: u64 =
   table_find(edit entries: scores,
   key: "ada") otherwise
  return;
 end otherwise
 print_u64(value: score);
 table_release(sink entries: scores);
end function
```

```output
error: handle_not_closed at 9:3: `scores` is still open here, where it goes out of reach.
  help: Close every handle on every path: `table_release(sink entries: scores);`. Even when leaving early on an error.
```

An early `return` is where most leaks hide. So MotL walks every path through the function, the early ones too. Each must close the handle, or hand it on.

## One handle, one name

A handle can't be copied. Two names for one file would let one close it while the other still writes:

```motl
function main
 mutable scores: table of u64 =
   table_create(capacity: 16) otherwise
  exit(code: 1);
 end otherwise
 mutable other: table of u64 = scores;
 table_release(sink entries: other);
end function
```

```output
error: handle_copy at 6:32: A handle variable can only be set by the call that opens it.
  help: Open it in the declaration: `mutable document: file = file_open_read(path: name) otherwise ...`.
```

The help shows a file, but the rule is the same for a table. A handle is set only by the call that opens it.

## Closed exactly once

Closing twice is an error, found before the program runs:

```motl
function main
 mutable scores: table of u64 =
   table_create(capacity: 16) otherwise
  exit(code: 1);
 end otherwise
 table_release(sink entries: scores);
 table_release(sink entries: scores);
end function
```

```output
error: handle_used_after_close at 7:30: `scores` was already closed, on line 6.
  help: After `sink scores`, the handle is gone. Use it before you close it.
```

After `sink`, the name is gone. Nothing can use it, close it again, or pass it on.

## Branches and loops

An `if` must leave each handle the same way on every branch. Otherwise, the code after it couldn't know whether the handle is open:

```motl
function main
 mutable scores: table of u64 =
   table_create(capacity: 16) otherwise
  exit(code: 1);
 end otherwise
 let done: bool = true;
 if done then
  table_release(sink entries: scores);
 end if
end function
```

```output
error: handle_maybe_closed at 7:2: `scores` is closed on one branch but not the other.
  help: After an `if` or `match`, each handle must be either open or closed on every path. Close it in both branches, or after them.
```

A loop has the same rule. The body must end with each outside handle as it began. Otherwise the second time round would use a closed handle:

```motl
function main
 mutable scores: table of u64 =
   table_create(capacity: 16) otherwise
  exit(code: 1);
 end otherwise
 for index in 0 until 3 do
  table_release(sink entries: scores);
 end for
end function
```

```output
error: handle_closed_in_loop at 8:2: `scores` is opened outside this loop, and closed inside it.
  help: The loop could run again and use it after it's closed. Close it after the loop, or open it inside.
```

## Handing a handle on

A function can open a handle and return it. Then the caller owns it, and must close it:

```motl
function first_table
  returns table of u64
  fails memory_error
 mutable made: table of u64 =
   table_create(
   capacity: 16) otherwise fail;
 table_put(edit entries: made,
   key: "one", value: 1) otherwise
  table_release(sink entries: made);
  fail failure;
 end otherwise
 return made;
end function

function main
 mutable numbers: table of u64 =
   first_table() otherwise
  exit(code: 1);
 end otherwise
 let one: u64 =
   table_find(edit entries: numbers,
   key: "one") otherwise
  table_release(sink entries: numbers);
  return;
 end otherwise
 print_u64(value: one);
 print(text: "\n");
 table_release(sink entries: numbers);
end function
```

```output
1
```

`first_table` must still close what it opened on every path. If `table_put` fails, it releases the table and then fails. Returning the table counts as handing it on, like `sink`.

## What you've seen

- A handle is something the program borrows: a file, a table, a region.
- A call opens it into a `mutable`. Calls use it by `edit`. `sink` closes it.
- Every path closes each handle exactly once, early returns included.
- A handle is never copied.
- Each branch of an `if`, and each turn of a loop, leaves handles as they were.
- A function can return a handle. The caller then closes it.
