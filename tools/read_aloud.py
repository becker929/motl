"""Say a MotL program aloud, and check that every program can be said one way.

    python3 -I tools/read_aloud.py FILE.motl     print the program as words
    python3 -I tools/read_aloud.py --check       the reading-aloud test

MotL's rule is that nothing is ambiguous, and that includes hearing a
program. Words and numbers are said as they are written; a name's parts are
joined with hyphens, the way a compound word is (`print_i64` is
`print-i64`). Each mark is said as one word that is never a keyword, a
built-in or a word of any lexicon, so a listener can't take it for a name:

    (  given      )  finish     ,  also     :  being
    ;  stop       =  equals     _  discard  .  's  (point's east)

Blocks need no marks: every block already ends with `end` and the word it
closes. `else if` on one line, which continues an `if`, is said as one
compound, `else-if`, so it can't be heard as an `else` whose block starts
with an `if`. Comments are left out; strings are said as written.

The test checks two things: that no mark's word can be a name, and that
every program in the corpus comes back token for token from its spoken form.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

SPOKEN = {'(': 'given', ')': 'finish', ',': 'also', ':': 'being', ';': 'stop', '=': 'equals', '_': 'discard'}
HEARD = {w: m for m, w in SPOKEN.items()}
POSSESSIVE = "'s"

TOKEN = re.compile(r'''
    (?P<space>[ \n]+)
  | (?P<comment>//[^\n]*)
  | (?P<string>"(?:[^"\\\n]|\\.)*")
  | (?P<number>[0-9][0-9a-z.]*)
  | (?P<elseif>else\ if(?![A-Za-z0-9_]))
  | (?P<word>[a-z][a-z0-9_]*)
  | (?P<mark>[(),:;=._])
''', re.X)


def lex(text):
    """The tokens of a v0.2 program, or None if it doesn't lex this simply."""
    out, pos = [], 0
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m:
            return None
        if m.lastgroup not in ('space', 'comment'):
            out.append(m.group())
        pos = m.end()
    return out


def speak(tokens):
    words = []
    for t in tokens:
        if t == '.':
            if not words:
                return None
            words[-1] += POSSESSIVE
        elif t in SPOKEN:
            words.append(SPOKEN[t])
        elif t == 'else if':
            words.append('else-if')
        else:
            words.append(t.replace('_', '-'))
    return ' '.join(words)


def hear(spoken):
    tokens = []
    for m in re.finditer(r'"(?:[^"\\\n]|\\.)*"|\S+', spoken):
        w = m.group()
        dots = 0
        while w.endswith(POSSESSIVE) and not w.startswith('"'):
            w = w[:-len(POSSESSIVE)]
            dots += 1
        if w in HEARD:
            tokens.append(HEARD[w])
        elif w == 'else-if':
            tokens.append('else if')
        else:
            tokens.append(w.replace('-', '_'))
        tokens.extend(['.'] * dots)
    return tokens


def names_in_use():
    """Every spelling a name or keyword can have: lexicon words, keywords and
    built-in names."""
    words = set()
    for f in os.listdir(os.path.join(ROOT, 'lexicon')):
        for line in open(os.path.join(ROOT, 'lexicon', f), encoding='utf-8'):
            if line.strip() and not line.startswith('#'):
                words.add(line.split(':')[0])
    sys.path.insert(0, os.path.join(ROOT, 'tools'))
    import lexicon  # noqa: E402
    words |= lexicon.KEYWORDS
    builtins = open(os.path.join(ROOT, 'c', 'builtins.c'), encoding='utf-8').read()
    words |= set(re.findall(r'(?:shared|fixed|rt)\(B_[A-Z0-9_]+, "([a-z0-9_]+)"', builtins))
    return words


def programs():
    for root, _, files in os.walk(os.path.join(ROOT, 'corpus')):
        for f in sorted(files):
            if f.endswith('.motl'):
                yield os.path.join(root, f)


def check():
    problems = []
    taken = names_in_use()
    for mark, word in SPOKEN.items():
        if word in taken:
            problems.append('the word for `%s`, "%s", can also be a name' % (mark, word))
    count = 0
    for path in programs():
        text = open(path, encoding='utf-8', errors='replace').read()
        toks = lex(text)
        if toks is None:
            continue   # a lexing-error test: there is no program to say
        spoken = speak(toks)
        if spoken is None:
            continue
        if hear(spoken) != toks:
            problems.append('%s does not come back from its spoken form' % os.path.relpath(path, ROOT))
        count += 1
    for p in problems:
        print('read_aloud: ' + p)
    print('read_aloud: %d programs said and heard back, %s' % (count, 'one way each' if not problems else
                                                               '%d problems' % len(problems)))
    return 1 if problems else 0


def main(argv):
    if argv == ['--check']:
        return check()
    for path in argv:
        toks = lex(open(path, encoding='utf-8').read())
        if toks is None:
            print('read_aloud: %s does not lex' % path)
            return 1
        print(speak(toks))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
