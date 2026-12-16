# 15. The compiler in MotL

MotL has two compilers. One is written in Rust. It is the reference: where the two differ, Rust is right. The other is written in MotL, in the repository's `selfhost` folder. It is about 62,000 lines. This chapter is a tour of it.

Why write it twice? A compiler is a large, real program. Writing it in MotL tests the language on hard work. Each time the work got awkward, the language changed. Many rules in this book came from that.

## Eight packages

The compiler is eight packages, each a folder with its own `motl.toml`.

| Package | Its job |
|---|---|
| `front` | Reads a file into tokens, then a tree of nodes. |
| `tree` | Prints the tree, to compare with Rust's. |
| `fmt` | Writes the stored form. |
| `helpers` | Word lists and whole-file reading. |
| `names` | The name checks, and the parts every check shares. |
| `types` | Types, index proofs, the handle walk and recursion. |
| `emit` | Writes the C. |
| `namer` | The driver: reads a package and runs the rest. |

The driver is `motlnames`. It reads `motl.toml`, finds the modules, and loads the files. Then the checks run in order, as in Rust: names, types, proofs, handles. Last, `emit` writes C. The first error stops it, and it prints that error as Rust would.

A good place to start reading is `namer/src/checking.motl`. Its `check_modules` makes everything the checks share. The functions after it run each step.

## The parts

The checks share a lot: the source, the names found, the types, the proofs. Once, that was one struct with 63 fields. Most functions took all of it with `edit`. A header then said nothing about what a function changed.

Now it is eight parts, each a struct:

- `source_part`: the text, tokens, tree and modules. It only reads them.
- `name_part`: items, `use` lines and locals.
- `type_part`: the type of each node and each local.
- `proof_part`: the index proofs known at this point.
- `walk_part`: the handles in reach, and their regions.
- `graph_part`: who calls whom, for recursion.
- `output_part`: the C as it is written.
- `error_part`: the first error.

A function takes only the parts it uses. Here is the header of a check for a cycle of calls:

```excerpt selfhost/types/src/cycles.motl
function cycle_at
  takes view source: program.source_part,
  view names: program.name_part,
  view types: program.type_part,
  edit graph: program.graph_part,
  edit error: program.error_part,
  view caller: u64,
  view item_node: nodes.node,
  view call: nodes.node
  fails program.name_error
```

Read the modes. It looks at the source, names and types. It may change the call graph and the error. Nothing else. You know that from the header alone, without reading the body.

In Python you would pass one object and trust the reader. Here the header is a promise the compiler checks.

## A lookup that may find nothing

A path such as `geometry.area` names an item. It may be the module's own, or one from a module it uses. Here is the lookup:

```excerpt selfhost/names/src/named.motl
public function item_of_path
  takes view source: program.source_part,
  view names: program.name_part,
  view found: nodes.node
  returns optional path_item
 let root: u64 =
   program.whole_token(source,
   place: found.start);
 let item: u64 =
   own_item(source, names,
   name: root) otherwise
  return used_item_of(source, names,
    found, root);
 end otherwise
 return some make path_item(item,
   rest: found.first);
end function
```

`own_item` returns an optional. When it finds nothing, the handler runs. That handler tries the used modules instead, and leaves with their answer.

Older versions used a special number for "nothing": the largest `u64`. A caller could forget to test it, and nothing would stop them. An optional can't be read without a handler.

## Writing C

`emit` writes the C in five parts: types, prototypes, functions, scratch text and thread tasks. Each part is a list that grows. Here is the function that adds bytes:

```excerpt selfhost/emit/src/writing.motl
// Adds bytes to part.
public function put
  takes edit output: program.output_part,
  edit out: emitter, view where: part,
  view bytes: slice of u8
 for letter in bytes do
  put_byte(edit output, edit out, where,
    letter);
 end for
end function
```

`put_byte` adds to the right list. Adding can fail when memory runs out. Its handler doesn't just return. It notes the gap in `out`. At the end, a gap means no C. The compiler says what is missing and stops.

## How it is checked

The compiler in MotL is checked against Rust, step by step:

- `make selfhost-front` compares the trees.
- `make selfhost-names` and `make selfhost-types` compare what each name and node means.
- `make selfhost-proofs` compares the errors, for hundreds of failing programs.
- `make selfhost-c` compares the C, byte for byte.

Then comes the hardest test: the fixed point. Rust compiles the compiler in MotL. That compiler compiles itself. The result compiles itself again. All three write the same C, byte for byte. `make selfhost-fixed-point` checks this.

When they match, the compiler in MotL is whole. It builds itself, the same way each time.

## What you've seen

- The compiler in MotL has eight packages and makes every check that Rust makes.
- The checks share eight parts, and each function takes only those it uses.
- Lookups return optionals, not a special number.
- The C is written into lists that grow, and a failure there is an error.
- The fixed point: the compiler compiles itself to the same C, byte for byte.
