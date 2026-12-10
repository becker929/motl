# Epoch 2, stage 0: choices to read

Epoch 2 writes the MotL compiler in MotL. Agents write it. Anthony reads it. So each choice here is about how the compiler will read.

Each choice shows code as MotL reads today, then as it would read. Code marked *proposed* does not compile yet. Each ends with my pick. "Take your picks" settles all seven at once.

## 1. Recursion

A compiler walks trees, and a tree is easiest to read with recursion. A function that calls itself is recursion. MotL has none, so the stack can be measured before a program runs.

So `motlfmt` keeps its own stack of steps. This is how it reads one argument of a call today:

```motl
 set top.step to doing.after_argument;
 set_top(inout frames, now,
   changed: top);
 push(inout frames, inout now,
   step: doing.value_start);
end function
```

It pushes a step, `value_start`, and notes where to come back. A reader must follow 22 named steps to see the grammar.

*Proposed:* a function may call itself if it says so, with a limit.

```motl
recursive function read_value
  takes inout reader: reader
  returns node_id
  at most 200 deep
 let inner: node_id =
   read_value(inout reader);
```

The word `recursive` and the limit are visible. The stack stays measured: one frame times the limit. Going deeper than the limit stops the program, like reading past the end of an array.

The other options: keep the steps, or allow recursion with no limit. The first reads badly. The second gives up a measured stack.

**My pick:** `recursive`, with `at most N deep`.

## 2. Text

A compiler compares words and writes C. Today a quoted string works only in `print` and `bytes_of`. So `motlfmt` lists its words like this:

```motl
constant value_words: array of u8 =
  bytes_of(
  text: "true false none some");
```

Then it searches that list by hand.

*Proposed:* a quoted string can stand wherever bytes are expected.

```motl
if equal(word, "function") then
 write(inout out,
   bytes: "int64_t ");
end if
```

The other option is a new `text` type, apart from bytes, that is always valid UTF-8. It is cleaner, but it adds a type and conversions everywhere.

**My pick:** quoted strings as bytes. Revisit `text` if the compiler shows a need.

## 3. Lookup tables

A compiler looks names up all the time: which function is `main`? With no generics, a table written in MotL must be rewritten for each kind of value.

*Proposed:* a built-in table from bytes or a number to a value, kept in a region.

```motl
mutable names: table of u32 =
  table_create(inout memory,
  count: 1024) otherwise
 return;
end otherwise
table_put(inout names,
  key: "main", value: 7);
let found: u32 =
  table_find(names, key: word)
  otherwise
 return;
end otherwise
```

A missing key must be handled, so nothing is guessed. The table grows inside its region, and goes when the region is released.

**My pick:** the built-in table.

## 4. Trees

A tree in MotL is a list of nodes, and a node points at others by number. Today that number is a plain `u64`.

```motl
struct node
 first_child: u64
 next: u64
end struct
```

A plain number can point into the wrong list, and nothing catches it.

*Proposed:* a number type of its own that mixes with nothing else.

```motl
number node_id is u32

struct node
 first_child: node_id
 next: node_id
end struct
```

Adding a `node_id` to a token's number is then an error. The Rust compiler does the same with typed numbers.

**My pick:** number types of their own.

## 5. Packages that use packages

The compiler and `motlfmt` both need the same lexer and parser. Today a package can't use another package, so the code would be copied.

*Proposed:* `motl.toml` names a package by its folder.

```toml
name = "motlc"
uses = ["../front"]
```

```motl
use front.parser;
```

Folders only, on this disk. No versions, and nothing downloaded.

**My pick:** folders only.

## 6. Talking to the outside

Two things the compiler needs that MotL lacks.

- **Errors apart from output.** A compiler prints C to standard output and errors to standard error. MotL has only the first. *Proposed:* `print_error(text: "...")`.
- **Listing a folder.** A package's files are found by listing `src`. *Proposed:* `folder_list`, giving names in sorted order, so a run never depends on the disk.

**My pick:** both.

## 7. Small rows left from epoch 1

Each showed up in the song or `motlfmt`.

- **Naming a slice.** Today a slice can't go in a `let`. *Proposed:* `let window: slice of f32 = samples from 2 until 6;`. **Pick:** allow it.
- **A safety check kept in a `let`.** Today the check that proves an index safe must sit inside the `if`. *Proposed:* `let inside: bool = less(index, count);` proves it too, while nothing changes `index` or `count`. **Pick:** allow it.
- **Labels.** Today a label can be left out only when the variable has the parameter's name. **Pick:** keep that. It reads well, and agents don't mind typing.
- **Slices inside structs.** A reader that holds its tokens wants one. **Pick:** later. It needs rules for how long a slice lives.

## What happens next

Once these are settled, they become version 0.8: in the spec, the Rust compiler and the test programs. Then stage 1, the shared lexer and parser, begins.
