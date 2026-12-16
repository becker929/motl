# Appendix B. Reading aloud

MotL can be read aloud, and heard back without doubt. Words and numbers are said as written. Each mark has one word of its own, never a keyword, built-in or lexicon word. So a listener can't take a mark for a name.

## The marks

| Mark | Said |
|---|---|
| `(` | given |
| `)` | finish |
| `,` | also |
| `:` | being |
| `;` | stop |
| `=` | equals |
| `_` | discard |
| `.` | 's, as in "point's east" |

A name's parts are joined like a compound word: `print_i64` is "print-i64". Blocks need no marks, since each ends with `end` and its keyword. Comments are left out.

## A program, said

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

```spoken
function area takes view east being i64 also view north being i64 returns i64 return multiply given east also north finish stop end function function main let size being i64 equals area given east being 3 also north being 4 finish stop print-i64 given value being size finish stop print given text being "\n" finish stop end function
```

It's long, but nothing in it is in doubt. Written down again, word by word, it gives back the same program.

## Why it matters

Code read aloud is code reviewed by ear. That happens in meetings, on calls, and with screen readers. In most languages, punctuation is said many ways, or not at all. Brackets are easy to lose by ear.

`tools/read_aloud.py` turns a file into words. Its test reads every corpus program aloud, then back. Each must come back token for token.
