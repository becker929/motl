# 6. Structs, arrays and choices

So far every value has been one number or one `bool`. This chapter puts values together. A struct holds named fields. An array holds a fixed number of one type. A choice is one of a short list of things.

## Structs

```motl
struct point
 east: i64
 north: i64
end struct

function main
 mutable spot: point =
   make point(east: 3, north: 4);
 set spot.east to add(spot.east, 1);
 print_i64(value: spot.east);
 print(text: " ");
 print_i64(value: spot.north);
 print(text: "\n");
end function
```

```output
4 4
```

A struct is declared once, with each field's name and type. `make` builds a value of it. A dot reaches a field: `spot.east`.

`make` names every field, in the order the struct declares them. Leave one out, and the error names it:

```motl
struct point
 east: i64
 north: i64
end struct

function main
 let spot: point = make point(east: 3);
 print_i64(value: spot.east);
end function
```

```output
error: missing_field at 7:38: The value of `point` is missing the field `north`.
  help: A struct value gives every field, in order: `east` and `north`.
```

The order is fixed too. `make point(north: 4, east: 3)` is an error, `field_order`. Labels already say which value is which, so the order adds nothing for the compiler. It's for the reader. Every `make point` lists its fields the same way.

## Copies, not references

Here is the biggest difference from Python. Assigning a struct copies it:

```motl
struct point
 east: i64
 north: i64
end struct

function main
 let first: point =
   make point(east: 3, north: 4);
 mutable second: point = first;
 set second.east to 10;
 print_i64(value: first.east);
 print(text: " ");
 print_i64(value: second.east);
 print(text: "\n");
end function
```

```output
3 10
```

In Python, `second = first` would make two names for one object. Changing `second` would change `first`. In MotL, `second` is a copy. The two never share.

This holds for every value type: numbers, structs, arrays and choices. Passing a value to a `view` parameter copies it too. The only way to change someone else's value is `edit`, and the call shows it.

## Fields go one by one

Chapter 4 showed a rule about `edit`. One call can't take a variable twice if either one is `edit`. Two different fields of one struct are fine, though. They are different memory:

```motl
struct pair
 left: u64
 right: u64
end struct

function swap
  takes edit first: u64,
  edit second: u64
 let held: u64 = first;
 set first to second;
 set second to held;
end function

function main
 mutable both: pair =
   make pair(left: 1, right: 2);
 swap(edit first: both.left,
   edit second: both.right);
 print_u64(value: both.left);
 print_u64(value: both.right);
 print(text: "\n");
end function
```

```output
21
```

`both.left` and `both.left` would clash. `both` and `both.left` would clash too, since one holds the other.

## Arrays

An array has a fixed length, written in its type: `array 4 of u64`. `array(...)` lists its values:

```motl
function main
 let values: array 4 of u64 =
   array(5, 8, 13, 21);
 mutable total: u64 = 0;
 for value in values do
  set total to add(total, value);
 end for
 print_u64(value: total);
 print(text: " ");
 print_u64(value: values at 0);
 print(text: "\n");
end function
```

```output
47 5
```

`at` picks one element, counting from 0. `for value in values` visits each in turn.

The length must match exactly:

```motl
function main
 let values: array 4 of u64 =
   array(5, 8, 13);
 print_u64(value: values at 0);
end function
```

```output
error: array_length at 3:4: This array has 3 elements, but `array 4 of u64` needs 4.
  help: Give exactly 4 values, or use `fill(value: ...)` to repeat one.
```

`fill` makes every element the same. Then `set` changes one element at a time:

```motl
function main
 mutable values: array 4 of u64 =
   fill(value: 0);
 for index in 0 until 4 do
  set values at index to
    multiply(index, index);
 end for
 print_u64(value: values at 3);
 print(text: "\n");
end function
```

```output
9
```

A Python list can grow. An array can't. Chapter 9 shows lists, which grow. Arrays are for things whose size is known when the code is written.

Notice what didn't happen here. `values at index` could have been past the end. MotL checked that `index` stays below 4, from the loop's range. An index that MotL can't prove is in range is an error. Chapter 8 is about those proofs.

## Choices

A choice is one of a fixed list of variants. Python would use an enum, or a few strings:

```motl
choice color
 red
 green
 blue
end choice

function next_color
  takes view now: color returns color
 match now
  when color.red then
   return color.green;
  when color.green then
   return color.blue;
  when color.blue then
   return color.red;
 end match
end function

function main
 let after: color =
   next_color(now: color.blue);
 print_bool(
   value: equal(after, color.red));
 print(text: "\n");
end function
```

```output
true
```

A variant is written with its choice's name: `color.red`. So a reader always knows which choice it belongs to.

A `match` on a choice must handle every variant. Forget one, and MotL names it:

```motl
choice color
 red
 green
 blue
end choice

function next_color
  takes view now: color returns color
 match now
  when color.red then
   return color.green;
  when color.green then
   return color.blue;
 end match
end function

function main
 let after: color =
   next_color(now: color.red);
 _ = after;
end function
```

```output
error: missing_arm at 14:2: This `match` doesn't handle `color.blue`.
  help: A `match` on a choice lists every variant, or ends with an `else` for the rest. Add `when color.blue then`, or `else` after the last `when`.
```

This is the check that makes choices worth having. Add a variant later, and every `match` that forgot it becomes an error. The compiler finds each place for you.

## Choices that carry data

A variant can carry fields of its own. A kick drum has a pitch and a decay, while a rest has nothing:

```motl
choice sound
 kick with pitch: f64, decay: f64
 rest
end choice

function describe takes view hit: sound
 match hit
  when sound.kick as drum then
   print(text: "kick at ");
   print_f64(value: drum.pitch);
   print(text: " hertz\n");
  when sound.rest then
   print(text: "silence\n");
 end match
end function

function main
 describe(
   hit: make sound.kick(pitch: 50.0,
   decay: 0.3));
 describe(hit: sound.rest);
end function
```

```output
kick at 50.0 hertz
silence
```

`make sound.kick(...)` builds one, like a struct. In a `match`, `as drum` names the data for that arm. The fields are only reachable there, in the arm that knows which variant it has. So a program can never read a pitch from a rest.

## What you've seen

- `struct` declares fields. `make` builds one, naming every field in order.
- Assigning or passing a value copies it. Two variables never share.
- Two different fields can go to one call, each with its own mode.
- `array 4 of u64` has exactly four elements. `at` picks one.
- A `choice` is one of its variants, written `color.red`.
- A `match` on a choice handles every variant, or says `else`.
- A variant can carry data, reachable only in its own arm.
