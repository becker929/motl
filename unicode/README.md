# Unicode data for the NFC check

These files come from the Unicode 13.0.0 character database, by way of Python's `unicodedata` module. `python3 -I unicode/gen.py` rewrites them. SPEC.md section 2.1 gives their format and the algorithm that uses them.

- `decompositions.txt`: `CODEPOINT;CCC;PARTS`, one level of canonical decomposition. Hangul syllables are left out, because they are decomposed by arithmetic.
- `ccc.txt`: `CODEPOINT;CCC`, for every code point whose canonical combining class isn't 0.
- `compositions.txt`: `FIRST SECOND;COMPOSITE`, every primary composite that NFC composes. Exclusions, singletons and non-starter decompositions are already left out.

`nfc_tests.txt` holds test strings, one per line: `NFC` or `NOT` and a space, then the code points in hex. The corpus and each compiler's tests use it.
