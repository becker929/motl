"""The lexicons of SPEC.md section 7.5: read them, and check them.

    python3 -I tools/lexicon.py          check lexicon/*.txt (synonyms too),
                                         the compilers' generated tables, and
                                         the MotL code in the docs

The compilers' generators import load() from here, so every compiler gets
the same words."""
import os
import re
import sys
import unicodedata

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LEXICON_DIR = os.path.join(ROOT, 'lexicon')
WORD = re.compile(r'[a-z][a-z0-9]{0,30}')
ENTRY = re.compile(r'([a-z][a-z0-9]*): (\S.*)')


class LexiconError(Exception):
    pass


def names(directory=LEXICON_DIR):
    """The lexicon names, `core` first, then the rest in byte order."""
    found = sorted(f[:-4] for f in os.listdir(directory) if f.endswith('.txt'))
    if 'core' not in found:
        raise LexiconError('lexicon/core.txt is missing')
    return ['core'] + [n for n in found if n != 'core']


def read_entries(path):
    """[(line, word, definition)] from a file in the lexicon format."""
    raw = open(path, 'rb').read()
    where = os.path.relpath(path, ROOT)
    try:
        text = raw.decode('utf-8')
    except UnicodeDecodeError:
        raise LexiconError('%s: not UTF-8' % where)
    if unicodedata.normalize('NFC', text) != text:
        raise LexiconError('%s: not NFC' % where)
    if text and not text.endswith('\n'):
        raise LexiconError('%s: no final newline' % where)
    out = []
    for n, line in enumerate(text.split('\n')[:-1], 1):
        if '\t' in line or '\r' in line or line.endswith(' '):
            raise LexiconError('%s:%d: tab, carriage return or trailing space' % (where, n))
        if line == '' or line.startswith('#'):
            continue
        m = ENTRY.fullmatch(line)
        if not m or not WORD.fullmatch(m.group(1)):
            raise LexiconError('%s:%d: not an entry `word: what it means`' % (where, n))
        out.append((n, m.group(1), m.group(2)))
    return out


def load(directory=LEXICON_DIR):
    """{word: (lexicon name, definition)}, checking every rule of section 7.5
    but synonyms (synonyms() below)."""
    words = {}
    for name in names(directory):
        if not WORD.fullmatch(name):
            raise LexiconError('lexicon/%s.txt: the name must be a lowercase word' % name)
        previous = None
        for n, word, definition in read_entries(os.path.join(directory, name + '.txt')):
            if previous is not None and word < previous:
                raise LexiconError('lexicon/%s.txt:%d: `%s` is out of order' % (name, n, word))
            if word == previous:
                # another meaning of the same word, on the next line
                words[word] = (name, words[word][1] + '; ' + definition)
                continue
            previous = word
            if word in words:
                raise LexiconError('lexicon/%s.txt:%d: `%s` is already in lexicon/%s.txt' % (name, n, word, words[word][0]))
            words[word] = (name, definition)
    return words


def meanings(directory=LEXICON_DIR):
    """[(word, lexicon name, line, definition)]: every entry of every
    lexicon file, sorted by word, a word's meanings in file order."""
    found = []
    for name in names(directory):
        for n, word, definition in read_entries(os.path.join(directory, name + '.txt')):
            found.append((word, name, n, definition))
    return sorted(found, key=lambda e: e[0].encode())


def is_word(words, part):
    """Whether part is a word of words, or a plural of one (section 7.5)."""
    return part in words or (len(part) > 2 and part.endswith('s') and part[:-1] in words)


def synonyms(directory=LEXICON_DIR):
    """The synonyms of section 7.5 in the lexicon files: a definition that
    is one word of a lexicon, or the same text as another word's."""
    words = load(directory)
    problems, first = [], {}
    for word, name, n, definition in sorted(meanings(directory), key=lambda e: (names(directory).index(e[1]), e[2])):
        where = 'lexicon/%s.txt:%d' % (name, n)
        if len(word) > 2 and word.endswith('s') and word[:-1] in words:
            continue  # a plural: its word's entry is checked
        if WORD.fullmatch(definition) and is_word(words, definition):
            problems.append('%s: `%s` is defined as `%s`, which is a word already' % (where, word, definition))
            continue
        other = first.get(definition)
        if other and other[0] != word:
            problems.append('%s: `%s` means the same as `%s` (%s): "%s"' % (where, word, other[0], other[1], definition))
        first.setdefault(definition, (word, where))
    return problems


# MotL code in the docs: every part of every identifier must be a word.
DOCS = ['targets/http_server/TUTORIAL.md']
KEYWORDS = set('function takes returns fails let mutable set to if then else while do for in match when end break '
               'continue return fail true false none some public use struct choice constant view edit sink test convert '
               'truncate bitcast array slice optional of at from until otherwise failure else_if make as with realtime together queue recurses number is table list'.split())


def doc_problems(words):
    problems = []
    for rel in DOCS:
        text = open(os.path.join(ROOT, rel), encoding='utf-8').read()
        for block in re.finditer(r'```motl\n(.*?)```', text, re.S):
            code = re.sub(r'"(?:[^"\\\n]|\\.)*"|//[^\n]*', '', block.group(1))
            line = text[:block.start()].count('\n') + 2
            for ident in re.findall(r'(?<![A-Za-z0-9_])[a-z][a-z0-9_]*', code):
                if ident in KEYWORDS:
                    continue
                for part in ident.split('_'):
                    plural = len(part) > 2 and part.endswith('s') and part[:-1] in words
                    if part and not part.isdigit() and part not in words and not plural:
                        problems.append('%s (block at line %d): `%s` in `%s` is not a word' % (rel, line, part, ident))
    return sorted(set(problems))


# The compiler's generated tables, and the generator that writes each.
GENERATED = [
    ('rust/tools/gen_lexicon.py', 'rust/src/lexicon_data.rs'),
    ('rust/tools/gen_builtins.py', 'rust/src/builtins_data.rs'),
]


def stale_tables():
    import subprocess
    import tempfile
    stale = []
    for gen, table in GENERATED:
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, 'table')
            subprocess.run([sys.executable, '-I', os.path.join(ROOT, gen), out], check=True)
            if open(out, 'rb').read() != open(os.path.join(ROOT, table), 'rb').read():
                stale.append('%s is out of date: run python3 -I %s %s' % (table, gen, table))
    return stale


def main():
    try:
        words = load()
    except LexiconError as e:
        print('lexicon: ' + str(e))
        return 1
    problems = synonyms() + doc_problems(words) + stale_tables()
    for p in problems:
        print('lexicon: ' + p)
    counts = {}
    for name, _ in words.values():
        counts[name] = counts.get(name, 0) + 1
    print('lexicon: %d words in %s' % (len(words), ', '.join('%s %d' % (n, counts.get(n, 0)) for n in names())))
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main())
