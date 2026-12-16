# Appendix C. The words of this book

The terms this book uses, each with the chapter that explains it.

| Term | Meaning | Chapter |
|---|---|---|
| bound | A value an index is proven less than, such as a slice's `length` | 8 |
| choice | A type that is one of a fixed list of variants | 6 |
| cycle | Functions that reach each other through calls | 13 |
| data file | A file whose bytes become a constant when the program is built | 11 |
| `edit` | A mode: the callee may change the caller's value | 4 |
| exclusive access | The rule that one call can't reach the same memory twice if either may change it | 4 |
| glossary | A package's own words, in `glossary.txt` | 2 |
| handle | Something borrowed from the system, closed exactly once | 10 |
| handler | The `otherwise` block that runs when a value is missing, a call fails or an index is out of range | 7 |
| holder | A struct that holds a slice or a list | 9 |
| lexicon | The files of words that names are made of | 2 |
| list | Values of one type that grow, in a region | 9 |
| mode | `view`, `edit` or `sink`: what a call may do with an argument | 4 |
| module | One file of a package's `src` folder | 11 |
| optional | A value that may be `none` | 7 |
| package | A folder with `motl.toml` and `src` | 11 |
| proof | What shows an index is in range, before the program runs | 8 |
| `realtime` | A function that never waits for the system | 12 |
| region | Memory taken while the program runs, and given back all at once | 9 |
| runtime | The C file of helpers that every program links | 14 |
| `sink` | A mode: the callee takes the value for good | 9, 10 |
| slice | A view of part of an array, list or region's memory | 8 |
| stack budget | The most stack a package may use, checked when it's built | 13 |
| stored form | The one layout every file is kept in | Appendix A |
| trap | A defined stop, with status 101 | 3, 7 |
| `view` | A mode: the callee only reads | 4 |
| word | A part of a name, from a lexicon or a glossary | 2 |
