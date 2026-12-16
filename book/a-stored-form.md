# Appendix A. The stored form

Every MotL file is kept in one layout, the stored form. `motlc fmt` writes it, and editors save through it. This appendix lists its rules. Then it shows the same code laid out another way.

## The rules

- **Indent one space** for each block. A function's statements are one space in. The statements inside an `if`, `for` or `otherwise` are one space deeper again.
- **One thing a line:** one statement, field, variant, `when`, `else` or `end`.
- **At most 40 columns.** A longer line wraps, and its next rows are two spaces deeper.
- **Wrap at set places:** after `(`, `,`, `=` or a `set`'s `to`, or before `then`, `do`, `else`, `takes`, `returns`, `fails` or `recurses`. A function's header breaks before `takes` and `returns` first.
- **Spacing** as MotL writes it: no space before `,` `;` `:` `)` `.`, none after `(` `.`, one space elsewhere.
- **One blank line** between items, and after the `use` lines.
- **No labels the shortcut leaves out:** `area(east, north: 4)`, not `area(east: east, north: 4)`.

Indentation means nothing to the compiler. Every block ends with `end` and its keyword. So the layout is only for the reader.

## Why 40 columns

Forty columns fit a phone held upright. MotL's readers often read on a phone, so the stored form is made for one. A wide screen loses little: the code is a narrow column with room beside it.

The rules also leave few choices. Two people, or two agents, writing the same code get the same text. So a change to a file shows only what changed.

## Another view

An editor may show a file with a wider indent and longer lines. Here is a function in the stored form:

```motl
function area
  takes view east: i64, view north: i64
  returns i64
 return multiply(east, north);
end function

function main
 let size: i64 =
   area(east: 3, north: 4);
 print_i64(value: size);
 print(text: "\n");
end function
```

The same code, at an indent of 4 and a width of 80:

```view 4x80
function area takes view east: i64, view north: i64 returns i64
    return multiply(east, north);
end function

function main
    let size: i64 = area(east: 3, north: 4);
    print_i64(value: size);
    print(text: "\n");
end function
```

`motlc fmt --indent 4 --width 80` prints this view. Saving goes back through the formatter, so the file still holds the stored form.

## Checking it

```bash
rust/target/release/motlc fmt --check src
```

This lists every file not in the stored form. `make check` runs it on the test corpus and the compiler written in MotL. `tools/book.py` runs it on every block of this book.
