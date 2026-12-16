# 2. Names are words

In most languages a name is any string of letters. In MotL a name is made of words. Each word must be in a list. This chapter says why, and how the list works.

## The rule

A name is split at each `_`. Each part must be a word. `total_count` is `total` and `count`, and both are words. `cnt` is not:

```motl
function main
 let cnt: i64 = 3;
 print_i64(value: cnt);
end function
```

```output
error: unknown_word at 2:6: `cnt` is not a word in MotL's lexicon.
  help: Names are made of words from the files in `lexicon/`, joined by `_`. For words of your own, make the program a package and define them in its `glossary.txt`.
```

A part may also be a number, as in `http_10`. And a word with `s` added is a word too. So `items` and `values` need no entry of their own.

```motl
function main
 let total_items: u64 = 3;
 print_u64(value: total_items);
 print(text: "\n");
end function
```

```output
3
```

The rule covers every name a program declares. That means functions, structs, fields, choices, variants, constants, parameters, variables, modules and packages. It doesn't cover the built-ins, like `print_u64`. Those belong to the language.

## Why words

Code is read far more often than it is written. An abbreviation saves the writer a second. It costs every reader a guess. Is `cnt` a count or a content? Is `tmp` a temperature?

A list of words takes the guess away. Each word in it has a written meaning. A reader can look up any part of any name.

This matters more when an agent writes the code. An agent will happily invent `ctx`, `cfg` and `buf`. The list stops that at the first build.

## The lexicon

The list is called the lexicon. It lives in files, one word to a line, each with its meaning:

```
count: how many there are
total: a running sum
```

`lexicon/core.txt` holds the language's own words and general programming words. The other files hold the words of one field each. `net.txt` has `request` and `server`. `audio.txt` has the words of sound. `compile.txt` has the words of programs that read programs, like `callee` and `statement`.

A single file may use every lexicon. A package lists the ones it uses, in its `motl.toml`. A word may come from a lexicon the package doesn't list. Then the error says which one to add:

```
error: unknown_word at src/main.motl:2:6: `request` is a word of the `net` lexicon, which this package doesn't use.
  help: Add it to `lexicons` in `motl.toml`, like `lexicons = ["net"]`.
```

## One letter, two letters

A name needs at least two characters. A single letter is the easiest thing to misread. Doubling one doesn't help, either:

```motl
function main
 let xx: i64 = 5;
 print_i64(value: xx);
end function
```

```output
error: unknown_word at 2:6: `xx` is not a word.
  help: Names are made of whole words, joined by `_`. Say what it holds, like `index`, `count` or `total`.
```

So loops count with `index`, not `i`. Points have `east` and `north`, not `x` and `y`.

## Words of your own

Sometimes a program needs a word the lexicon lacks. A weather program needs `weather`. It goes in the package's `glossary.txt`, next to its `motl.toml`:

```
weather: the state of the air outside
celsius: degrees on the scale where water freezes at 0 and boils at 100
```

The format is the lexicon's: a word, a colon, and what it means. Now the package can use both words, starting with its own name:

```toml
name = "weather"
kind = "program"
stack_budget = 65536
lexicons = []
```

A glossary's words belong to its package only. Another package that wants `celsius` must define it too. If both define it, they must give it the same meaning. Two meanings for one word in one program is an error, `word_clash`.

## No synonyms

A word is defined in words of its own. It doesn't just point at another word:

```
weather: the state of the air outside
celsius: degrees on the scale where water freezes at 0 and boils at 100
centigrade: celsius
```

```
error: synonym at glossary.txt:3:13: `centigrade` is defined as `celsius`, which is a word already.
  help: Use `celsius` in names instead of `centigrade`, and take this line out. If `centigrade` means something more, say what in a few words.
```

Two words for one thing is the mirror of one word for two things. Both make a reader wonder whether two names mean the same. MotL refuses both. The same rule holds in the lexicon files, and a tool checks them.

## Reserved names

Some names are taken. The built-ins are: a variable can't be called `print`. So are a few words from other languages, like `elif` and `foreach`:

```motl
function main
 let elif: u64 = 3;
 print_u64(value: elif);
end function
```

```output
error: reserved_name at 2:6: `elif` is reserved, so it can't name a variable.
  help: MotL may use this word one day. Pick another name.
```

These are reserved so that a habit from Python or C gets a clear message. MotL writes `else_if`, and the next chapters show why.

## What you've seen

- A name is words joined by `_`, and each word is in the lexicon.
- A word plus `s` is a word.
- A name needs at least two letters.
- A package adds words in `glossary.txt`, each with its meaning.
- One word has one meaning in a program: `word_clash` otherwise.
- A definition can't be just another word: `synonym`.
