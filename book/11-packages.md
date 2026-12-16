# 11. Packages

A program of one file goes a long way. A larger program is a package: a folder of files. This chapter shows a package's layout. Then it shows how files share names, and where tests and data go.

## A package is a folder

```toml motl.toml
name = "shapes"
kind = "program"
stack_budget = 262144
lexicons = ["math"]
```

```motl src/geometry.motl
public struct point
 east: i64
 north: i64
end struct

public function area
  takes view corner: point returns i64
 return multiply(corner.east,
   corner.north);
end function
```

```motl src/main.motl
use geometry;

function main
 let corner: geometry.point =
   make geometry.point(east: 3,
   north: 4);
 print_i64(
   value: geometry.area(corner));
 print(text: "\n");
end function
```

```output
12
```

A package is a folder with a `motl.toml` file and a `src` folder. Each file in `src` is a module. `src/main.motl` is the module `main`, and a program starts at its `main` function.

`motl.toml` says four things:

- `name` is the package's name, made of words like every name.
- `kind` is `program`, which runs, or `library`, which other packages use.
- `stack_budget` is how many bytes of stack the program may use. Chapter 13 says how it's checked.
- `lexicons` lists the lexicon files its names may use, beyond `core`. `multiply` is a math word, so this package lists `math`.

`use geometry;` lets `main` reach the module `geometry`. Its names are then written with the module's name in front: `geometry.point`, `geometry.area`. So a reader always knows where a name comes from. Python's `from geometry import *` has no counterpart.

## Public names

A module shows only what it marks `public`. Everything else is its own business. Here `area` has lost its `public`:

```motl src/geometry.motl
public struct point
 east: i64
 north: i64
end struct

function area takes view corner: point
  returns i64
 return multiply(corner.east,
   corner.north);
end function
```

```output
error: not_public at src/main.motl:8:20: `geometry.area` is not `public`.
  help: Only `public` declarations can be used from other modules. Mark it `public` in its file.
```

Python marks private names with a leading underscore, by custom only. In MotL the compiler holds the line.

## Tests

A test lives beside the code it tests, in the same module. It is a block that starts with `test` and a name in quotes:

```motl src/geometry.motl
public struct point
 east: i64
 north: i64
end struct

public function area
  takes view corner: point returns i64
 return multiply(corner.east,
   corner.north);
end function

test "a square"
 let corner: point =
   make point(east: 5, north: 5);
 expect_equal(got: area(corner),
   expected: 25);
end test

test "a line has no area"
 let corner: point =
   make point(east: 5, north: 0);
 expect_equal(got: area(corner),
   expected: 5);
end test
```

```output test
ok   geometry: a square
FAIL geometry: a line has no area
     trap: expect_equal at src/geometry.motl:22:2: got 0, expected 5
2 tests: 1 passed, 1 failed
```

`motlc run --test` runs every test of the package. The second test is wrong on purpose. Its report gives the line, what came back and what was expected.

A test can reach names that aren't public, since it sits inside the module. So a module's own helpers get tested where they live.

## Words of its own

A package may define words for its names in `glossary.txt`. Each line is a word, a colon, and what it means:

```text glossary.txt
# words of the shapes package

acre: a measure of land, 4840 square yards
```

```motl src/main.motl
use geometry;

function main
 let corner: geometry.point =
   make geometry.point(east: 3,
   north: 4);
 let acres: i64 = geometry.area(corner);
 print_i64(value: acres);
 print(text: "\n");
end function
```

```output
12
```

Chapter 2 showed the rules a glossary follows. A word must be new. One that means what a lexicon word means is a `synonym` error. One word means the same thing in every package a program uses.

## Data files

Some things are data, not code: names, word lists, lookup tables. They belong in their own files, not in long lines of source. A package lists its data folders in `motl.toml`:

```toml motl.toml
name = "shapes"
kind = "program"
stack_budget = 262144
lexicons = ["math"]
data = ["data"]
```

```text data/names.txt
circle
square
triangle
```

```motl src/main.motl
constant names: array of u8 =
  bytes_of(file: "data/names.txt");

function main
 print_bytes(bytes: names);
 print_u64(
   value: length(values: names));
 print(text: "\n");
end function
```

```output
circle
square
triangle
23
```

`bytes_of` reads the file when the program is built. Its bytes become a constant, as if they were typed into the source. The program needs no file at run time, and can't fail to find it.

This is new in v0.13. The MotL compiler written in MotL had tables in its source. Some lines were 30,000 characters long. They are data files now.

## Using another package

A package names the packages it uses in `motl.toml`, by folder: `uses = ["../geometry"]`. Then `use geometry.shapes;` reaches the module `shapes` of the package `geometry`. A package can't use itself, or form a cycle of uses.

## What you've seen

- A package is a folder: `motl.toml`, `src/`, and maybe `glossary.txt` and data.
- Each file in `src` is a module. `use` reaches one, and its names keep its name.
- Only `public` names leave their module.
- `test` blocks sit beside the code. `motlc run --test` runs them.
- `glossary.txt` adds words, each with its meaning.
- `bytes_of(file: ...)` makes a data file into a constant, when the program is built.
