# 12. Threads and real time

MotL was built with music software in mind. Sound has to keep time. A late block of samples is a click you hear. This chapter shows how MotL runs work side by side. Then it shows how code that must never wait is marked.

## together

A `together` block runs its calls at the same time, each on its own thread. It ends when all of them have returned:

```motl
struct pair
 left: array 4 of u64
 right: array 4 of u64
end struct

function count_from
  takes edit values: array 4 of u64,
  view start: u64
 for index in 0 until 4 do
  set values at index to
    add(start, index);
 end for
end function

function main
 mutable both: pair =
   make pair(left: fill(value: 0),
   right: fill(value: 0));
 together
  count_from(edit values: both.left,
    start: 0);
  count_from(edit values: both.right,
    start: 100);
 end together
 print_u64(value: both.left at 3);
 print(text: " ");
 print_u64(value: both.right at 3);
 print(text: "\n");
end function
```

```output
3 103
```

There's no lock and no shared state. Each call changes its own field. Two fields of one struct are different memory, so the threads can't collide.

## Threads share nothing

The rule is chapter 4's, stretched over the block. The calls of a `together` are checked as if they were one call. So nothing one thread may change can reach another. Here two slices of one array go to two threads:

```motl
function count_from
  takes edit values: slice of u64,
  view start: u64
 for index in 0 until length(values) do
  set values at index to
    add(start, index);
 end for
end function

function main
 mutable values: array 8 of u64 =
   fill(value: 0);
 together
  count_from(
    edit values: values from 0 until 4,
    start: 0);
  count_from(
    edit values: values from 4 until 8,
    start: 100);
 end together
 print_u64(value: values at 7);
end function
```

```output
error: exclusive_access at 18:5: `values` is passed to two calls in this `together` block, and one of them can change it.
  help: The calls run at the same time, so a variable that one of them may change can't go to another. Give each call its own variable. Threads pass values through a queue: several calls may take the same queue `edit`.
```

These two slices don't overlap, as it happens. But MotL doesn't compare ranges. Ranges are often computed while the program runs. No check made before then could know them. So two slices of one array always clash. Fields are different: they are fixed in the code.

In Python, threads share every object, and a lock is up to you. A data race is a bug no test reliably finds. In MotL, a program with a data race doesn't compile.

## Queues

Threads that must talk while they run pass values through a queue. It's the one thing several threads may take by `edit`:

```motl
function count_up
  takes edit messages: queue of u64
 for index in 1 until 4 do
  queue_send(edit messages,
    message: index) otherwise
   trap(reason: "the queue is full");
  end otherwise
 end for
end function

function main
 mutable messages: queue of u64 =
   queue_create(capacity: 8) otherwise
  exit(code: 1);
 end otherwise
 together
  count_up(edit messages);
 end together
 mutable total: u64 = 0;
 while true do
  let message: u64 =
    queue_receive(
    edit messages) otherwise
   break;
  end otherwise
  set total to add(total, message);
 end while
 print_u64(value: total);
 print(text: "\n");
 queue_release(sink messages);
end function
```

```output
6
```

A queue is a handle, so chapter 10's rules hold. `queue_send` fails when the queue is full. `queue_receive` gives `none` when it's empty. Neither ever waits.

## Real-time functions

An audio thread fills a block of samples, many times a second. If it waits for the system even once, the sound breaks. Taking memory, opening a file and printing can all wait.

A function marked `realtime` promises never to wait. Every call in it must be to something that can't wait either:

```motl
realtime function scale_samples
  takes edit samples: slice of f32
 for index in 0 until length(
   values: samples) do
  set samples at index to
    multiply(samples at index, 2.0);
 end for
 print(text: "done\n");
end function

function main
 mutable samples: array 4 of f32 =
   fill(value: 0.25);
 scale_samples(edit samples);
end function
```

```output
error: not_realtime at 8:2: `print` can't be called in a realtime function: it can wait for the system, and an audio thread must never wait.
  help: A realtime function calls only realtime functions, built-in operations and the real-time runtime functions listed in SPEC.md section 8.6. Call `print` before or after the real-time work, outside the realtime function.
```

Without the `print`, it runs:

```motl
realtime function scale_samples
  takes edit samples: slice of f32
 for index in 0 until length(
   values: samples) do
  set samples at index to
    multiply(samples at index, 2.0);
 end for
end function

function main
 mutable samples: array 4 of f32 =
   fill(value: 0.25);
 scale_samples(edit samples);
 print_f32(value: samples at 0);
 print(text: "\n");
end function
```

```output
0.5
```

A real-time function may still compute, loop, fail and trap. It can send to and receive from a queue, which never waits. It can't take memory, open or close anything, print, sleep or recurse.

In most languages, this is a rule kept by care and code review. In MotL, the word `realtime` is checked, all the way down the calls.

## Audio and MIDI

`audio` and `midi` are handles for a sound device and MIDI input. A typical program runs two calls together. One is a real-time function that plays. The other steers it, sending changes through a queue. The book can't play sound here, so this section has no example.

## What you've seen

- `together` runs calls on threads, and waits for all of them.
- The calls are checked as one call: nothing one may change reaches another.
- Two fields of one struct may go to two threads. Two slices of one array may not.
- A queue passes values between threads. It never waits.
- `realtime` marks a function that never waits, checked through every call.
