# 4. Functions and modes

A function in MotL says how it uses each thing it is given. It may only look, or it may change the caller's value. The call says so too. This chapter is about those words, and why they appear twice.

## A function

```motl
function area
  takes view width: u64,
  view height: u64 returns u64
 return multiply(width, height);
end function

function main
 print_u64(
   value: area(width: 3, height: 4));
 print(text: "\n");
end function
```

```output
12
```

The header reads as a sentence. `area` takes a width and a height, and returns a `u64`. A function that returns nothing leaves out `returns`, as `main` does.

The call labels each argument with its parameter's name: `width: 3`. So a reader never has to count commas. The order still matters, and must match the header.

One shortcut is allowed. When the value is a variable of the same name, the label goes:

```motl
function area
  takes view width: u64,
  view height: u64 returns u64
 return multiply(width, height);
end function

function main
 let width: u64 = 3;
 print_u64(
   value: area(width, height: 4));
 print(text: "\n");
end function
```

```output
12
```

The name is the label. Nothing is lost.

## view: only looking

`view` means the function only looks at its parameter. It gets its own copy. Whatever it does, the caller's value stays as it was. In fact, it can't even change its own copy:

```motl
function double takes view count: u64
 set count to multiply(count, 2);
end function

function main
 double(count: 3);
end function
```

```output
error: not_assignable at 2:6: `count` is a parameter, and parameters can't change unless they are `edit`.
  help: Copy it into a variable first: `mutable current: u64 = count;`. To change the caller's value, declare it `edit count: u64`.
```

A function that wants to change something says so with `edit`.

## edit: changing the caller's value

```motl
function double takes edit count: u64
 set count to multiply(count, 2);
end function

function main
 mutable count: u64 = 3;
 double(edit count);
 print_u64(value: count);
 print(text: "\n");
end function
```

```output
6
```

`edit` is in the header and at the call. The call must say it:

```motl
function double takes edit count: u64
 set count to multiply(count, 2);
end function

function main
 mutable count: u64 = 3;
 double(count);
 print_u64(value: count);
end function
```

```output
error: mode_mismatch at 7:9: Argument 1 of `double` is `edit`, so the call must say so.
  help: Write `edit` before the value, like `edit buffer`. Then everyone reading the call sees it can change.
```

This is the point of the second `edit`. Read any call, and you know what it may change. You don't need to open the function. In Python, `fill(items)` might change `items` or might not. In MotL, `fill(edit items)` will, and `count(items)` won't.

A `view` argument is written with no word at the call. Most arguments are `view`, so the common case stays short. Only the calls that change things are marked.

## One owner at a time

While a call may change a value, nothing else in that call may see it. Pass the same variable twice, once as `edit`, and MotL refuses:

```motl
function swap
  takes edit first: u64,
  edit second: u64
 let held: u64 = first;
 set first to second;
 set second to held;
end function

function main
 mutable count: u64 = 3;
 swap(edit first: count,
   edit second: count);
 print_u64(value: count);
end function
```

```output
error: exclusive_access at 12:4: `count` is passed twice in this call, and one of them can change it.
  help: While a call may change part of a variable, nothing else in the call may see that part. Two different fields may each go, with their own modes. A field or element passed without a mode is copied first, so it may go along: `step(edit count, place: count.next)`. To swap two elements, use `swap_elements(edit count, index, place)`.
```

In Python, two names can point at one list. Change it through one name, and the other sees it too. Bugs hide there. In MotL, a parameter that may change never shares memory with another. So `first` and `second` really are two things.

The help mentions fields. Chapter 6 shows that two fields of one struct may each go to one call. They are different memory, so nothing overlaps.

## sink: handing over

The third mode is `sink`. It hands a value over for good. After the call, the caller no longer has it. Only handles move this way: open files, connections and other things that must be closed. Chapter 10 is about them.

## Every parameter says its mode

The header must say a mode for every parameter, `view` included:

```motl
function area
  takes width: u64, view height: u64
  returns u64
 return multiply(width, height);
end function

function main
 print_u64(value: area(width: 3,
   height: 4));
end function
```

```output
error: mode_missing at 2:9: The parameter `width` doesn't say its mode.
  help: Every parameter starts with how the function uses it: `view width` when it only looks at it, `edit width` when it changes the caller's value, or `sink width` when it takes a handle over.
```

The header is where a reader learns a function. So the header says everything, even the default.

## Results must be used

A function's result can't be quietly dropped:

```motl
function area
  takes view width: u64,
  view height: u64 returns u64
 return multiply(width, height);
end function

function main
 area(width: 3, height: 4);
end function
```

```output
error: unused_result at 8:2: The result of `area` is thrown away.
  help: Use it, or discard it on purpose with `_ = area(...);`.
```

`_ = area(width: 3, height: 4);` drops it on purpose. Then a reader knows it was meant.

## Returning text

A function may return text, as long as the text never changes. Each `return` gives a string written in the code:

```motl
function sign_word
  takes view amount: i64
  returns slice of u8
 if less(amount, 0) then
  return "negative";
 end if
 if equal(amount, 0) then
  return "zero";
 end if
 return "positive";
end function

function main
 let amount: i64 = negate(4);
 print_bytes(bytes: sign_word(amount));
 print(text: "\n");
end function
```

```output
negative
```

`slice of u8` is a view of some bytes. Chapter 8 is about slices. For now, it's enough that the text comes back and `print_bytes` prints it. `print` takes only a string written in the call.

## What you've seen

- A header says what a function takes and returns.
- Each argument has a label, unless it's a variable of the same name.
- `view` only looks. `edit` changes the caller's value. `sink` hands a handle over.
- `edit` and `sink` are written at the call, so the call shows what can change.
- In one call, nothing else sees what `edit` may change.
- Every parameter says its mode, and every result is used.
