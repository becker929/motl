"""Tests for the synonym rule of tools/lexicon.py (SPEC.md section 7.5).

    python3 -I tools/test_lexicon.py

Small lexicon folders, each with one thing wrong or nothing: a definition
that is one word of a lexicon, or a plural of one; a definition the same
as another word's, in the same file or in another; and what is fine: a
word given the same text twice, a one-word definition that is no word,
an inflection that isn't a plural, and an entry for a plural of a
listed word, which isn't checked. It takes well under a second
(`make check-steps`).
"""
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lexicon  # noqa: E402

CORE = '''# The core words of the test.
begin: make a start on something
end: the place after the last item
start: the position of the first item
'''

CASES = [
    # (what, {file: text}, the problems expected, as their start)
    ('clean', {}, []),
    ('one word', {'net': 'open: start\n'}, ['lexicon/net.txt:1: `open` is defined as `start`']),
    ('a plural', {'net': 'opens: starts\n'}, ['lexicon/net.txt:1: `opens` is defined as `starts`']),
    ('same text in one file', {'net': 'host: a machine\npeer: a machine\n'},
     ['lexicon/net.txt:2: `peer` means the same as `host`']),
    ('same text as core', {'net': 'origin: the position of the first item\n'},
     ['lexicon/net.txt:1: `origin` means the same as `start`']),
    ('one word that is no word', {'net': 'begun: started\n'}, []),
    ('two meanings, one text', {'net': 'host: a machine\nhost: a machine\n'}, []),
    ("a plural with its word's text", {'net': 'host: a machine\nhosts: a machine\n'}, []),
]


def problems(files):
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, 'core.txt'), 'w', encoding='utf-8') as f:
            f.write(CORE)
        for name, text in files.items():
            with open(os.path.join(d, name + '.txt'), 'w', encoding='utf-8') as f:
                f.write(text)
        return lexicon.synonyms(d)


def main():
    failed = 0
    for what, files, expected in CASES:
        found = problems(files)
        good = len(found) == len(expected) and all(p.startswith(e) for p, e in zip(found, expected))
        if not good:
            failed += 1
            print('test_lexicon: %s: expected %r, found %r' % (what, expected, found))
    print('test_lexicon: %d of %d cases pass' % (len(CASES) - failed, len(CASES)))
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
