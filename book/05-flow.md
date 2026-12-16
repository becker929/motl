# 5. Flow

This chapter covers choosing and repeating: `if`, `while`, `for` and `match`. Each block starts with a keyword and ends with `end` and that keyword. So you always know which block just closed.

## if

```motl
function size_word takes view count: u64
  returns slice of u8
 if equal(count, 0) then
  return "none";
 else_if less(count, 10) then
  return "few";
 else
  return "many";
 end if
end function

function main
 for count in 0 until 25 do
  if equal(remainder(count, 8), 0) then
   print_u64(value: count);
   print(text: " ");
   print_bytes(bytes: size_word(count));
   print(text: "\n");
  end if
 end for
end function
```

```output
0 none
8 few
16 many
24 many
```

`if` takes a condition and `then`. `else_if` adds another test, and `else` catches the rest. One `end if` closes the whole chain.

`else_if` is one word, joined by `_`, like any name. So there is no question of which `if` an `else` belongs to.

The condition must be a `bool`. A number is not true or false:

```motl
function main
 mutable count: u64 = 3;
 if count then
  set count to 1;
 end if
end function
```

```output
error: type_mismatch at 3:5: The condition of `if` must be `bool`, but this is `u64`.
  help: MotL doesn't treat numbers as true or false. Compare instead, as in `not_equal(count, 0)`.
```

In Python, `if count:` means "if count is not zero". It also means "if the list is not empty", and more besides. MotL asks for the comparison you mean.

## while

`while` repeats as long as its condition holds. This counts the steps of a famous puzzle. Halve an even number; for an odd one, triple it and add one. Stop at 1:

```motl
function main
 mutable steps: u64 = 0;
 mutable value: u64 = 27;
 while not_equal(value, 1) do
  if equal(remainder(value, 2), 0) then
   set value to divide_floor(value, 2);
  else
   set value to
     add(multiply(value, 3), 1);
  end if
  set steps to add(steps, 1);
 end while
 print_u64(value: steps);
 print(text: "\n");
end function
```

```output
111
```

## for

`for` counts through a range. `0 until 4` is 0, 1, 2 and 3: it stops before the end. That matches Python's `range(0, 4)`.

`break` leaves the loop. `continue` skips to the next turn:

```motl
function main
 for index in 0 until 10 do
  if equal(index, 2) then
   continue;
  end if
  if equal(index, 5) then
   break;
  end if
  print_u64(value: index);
  print(text: " ");
 end for
 print(text: "\n");
end function
```

```output
0 1 3 4 
```

The range is worked out once, before the loop starts. The loop variable can't be changed inside it. So the first line tells a reader the most times the body can run.

`for` also walks through the values of an array or slice: `for value in values do`. Chapter 6 shows arrays.

The loop variable must be used, like any variable. A loop that only repeats something still names what it counts, and reads it:

```motl
function main
 for index in 0 until 3 do
  for other in 0 until 3 do
   print_u64(value: other);
  end for
 end for
 print(text: "\n");
end function
```

```output
error: unused_variable at 2:6: `index` is never used.
  help: Every variable must be read. Use it, remove it, or write `_ = index;` to ignore it on purpose.
```

## match

`match` picks one arm by value. Each arm starts with `when`. An arm may list several values:

```motl
function count_word
  takes view count: u64
  returns slice of u8
 match count
  when 0 then
   return "none";
  when 1 then
   return "one";
  when 2, 3 then
   return "a few";
  else
   return "many";
 end match
end function

function main
 for count in 0 until 5 do
  print_bytes(bytes: count_word(count));
  print(text: "\n");
 end for
end function
```

```output
none
one
a few
a few
many
```

A `match` on a number must have `else`. A number has too many values to list:

```motl
function count_word
  takes view count: u64
  returns slice of u8
 match count
  when 0 then
   return "none";
  when 1 then
   return "one";
 end match
 return "many";
end function

function main
 print_bytes(
   bytes: count_word(count: 4));
end function
```

```output
error: match_else at 9:2: A `match` on a number needs `else` for the values it doesn't list.
  help: Add `else` as the last case, before `end match`.
```

Arms don't fall through to the next one, as they do in C. Exactly one arm runs.

`match` matters most with choices, which have a short list of values. Chapter 6 shows how MotL checks that every one is handled.

## Leaving early

`return`, `break`, `continue` and `trap` all leave the block they're in. Code right after one can never run, and MotL says so:

```motl
function main
 return;
 print(text: "never\n");
end function
```

```output
error: unreachable_code at 3:2: This statement can never run.
  help: The code before it always leaves, by `return`, `fail`, `break`, `continue`, `exit` or `trap`. Delete it or move it above.
```

A function that returns a value must return on every path. If it can reach its end without one, that's an error too.

Leaving early is good style in MotL. Handle the short case first and return. Then the main path stays at the left edge, where it is easiest to read. `size_word` above works this way.

## What you've seen

- Every block ends with `end` and its keyword.
- `else_if` is one word, so `else` is never ambiguous.
- Conditions are `bool`. Numbers aren't true or false.
- `for index in 0 until 4` stops before 4, and its range is fixed at the start.
- `match` on a number needs `else`. Arms never fall through.
- Code after `return` or `break` is an error, and so is a missing `return`.
