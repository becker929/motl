# 1. Hello, reader

This chapter shows a whole MotL program. It says how to run one. Then it breaks a program on purpose, to show how MotL answers.

## The first program

```motl
function main
 print(text: "Hello, reader.\n");
end function
```

```output
Hello, reader.
```

Read it from the top. `function main` starts a function called `main`. Every program starts there. `end function` closes it.

Inside is one statement. It calls `print` and gives it some text. The text goes in after a label, `text:`. The `\n` at the end starts a new line. The statement ends with `;`.

Python would say this in one line: `print("Hello, reader.")`. MotL says more. The label names what the value is for. The `end function` names what is ending. Nothing has to be inferred from the indentation.

## Hearing it

MotL is meant to be read aloud as well as on a screen. Each mark has one spoken word. `(` is "given", `)` is "finish", `:` is "being" and `;` is "stop". So the program sounds like this:

> function main print given text being "Hello, reader.\n" finish stop end function

No two programs sound the same. A listener can write the program back down, token for token. The repo's `tools/read_aloud.py` does this to every program in its test corpus.

## Running it

The quickest way is the IDE. Open it, make a new program, paste the code, and press **Run**. The IDE checks the code as you type. It underlines each error where it is.

From a shell, the reference interpreter runs a file directly:

```bash
rust/target/release/motlc run main.motl
```

The driver compiles it to C, builds it with clang, and runs it:

```bash
python3 -I tools/motl.py run main.motl
```

Both must print the same thing. They are two separate ways to run MotL, and the tests check that they agree.

## The stored form

A MotL file is stored one way only. Each block indents by one space. No line is wider than 40 columns. A formatter, `motlc fmt`, writes this form, and the checks reject any other.

You don't have to read it that way, though. The IDE can show any indent and width. Here is the same program at four spaces:

```
function main
    print(text: "Hello, reader.\n");
end function
```

The file on disk doesn't change. Only the view does. So two people with different tastes never fight over layout in a diff.

## When it goes wrong

Leave out the label, and MotL refuses the program:

```motl
function main
 print("Hello, reader.\n");
end function
```

```output
error: wrong_label at 2:8: This argument needs the label `text`.
  help: Write `text: value`. A label is left out only when the value is a variable named `text`. The call is `print takes view text: string`.
```

Every error has this shape. The first line names the error, where it is, and what is wrong. The second line says how to fix it.

The help line is written for a learner. It gives the form MotL wants, and often the reason. You could learn the language from these messages alone, starting from an empty file. That was a goal from the start.

Here is a second one. It's about the name `x`:

```motl
function main
 let x: i64 = 5;
 print_i64(value: x);
end function
```

```output
error: bad_identifier at 2:6: Names need at least 2 characters: `x`.
  help: A single letter is easy to misread. Use a whole word that says what it holds, like `count` or `index`.
```

The next chapter is about names. They follow stricter rules than any other part of MotL.

## Only the first error

MotL reports one error at a time: the first one it finds. It checks in a fixed order, and the spec lists that order. So the same program always gets the same error.

This can feel slow. Fix one, and the next one appears. But everything before the error has passed every check.

## What you've seen

- A program is a `function main`.
- A call names each argument with a label.
- Blocks end with `end` and the word they close.
- Each mark has a spoken word, so a program can be heard.
- Files have one stored form. Views can differ.
- Each error has one line of what and one line of how.
