"""The data files of the compiler written in MotL: the tables it reads
with `bytes_of(file: ...)` (SPEC.md section 12.5), which tools write from
the files they come from (MESSAGES.md, rust/src/builtins_data.rs and the
rest). Each is one entry a line: `key: value`, or one item.

    python3 -I tools/selfhost_data.py           # exit 1 if one is out of date
    python3 -I tools/selfhost_data.py --write   # write them all

Each tool writes its own with a flag, too: tools/selfhost_front.py
--messages and --language, tools/selfhost_names.py --texts and
--language, tools/selfhost_types.py --built-ins and tools/selfhost_c.py
--runtime-names. The lexicon has no copy: selfhost/names reads
lexicon/*.txt itself.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402

ROOT = motlkit.ROOT


def checked(line):
    """line, if a data file can hold it: printable ASCII, no newline."""
    for ch in line:
        if not 32 <= ord(ch) <= 126:
            raise ValueError('a data file holds printable ASCII only: %r' % line)
    return line


def lines(items):
    """The text of a data file of one item a line."""
    return ''.join(checked(item) + '\n' for item in items)


def pairs(entries):
    """The text of a data file of `key: value` lines."""
    return ''.join(checked('%s: %s' % (key, value)) + '\n' for key, value in entries)


def write(files):
    """Writes each file of files, {path from ROOT: text}."""
    for path, text in files.items():
        full = os.path.join(ROOT, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, 'w', encoding='ascii', newline='\n') as out:
            out.write(text)
    for path in sorted(files):
        print('wrote ' + path)


def every_file():
    """Every data file, {path from ROOT: text}, as the tools make them."""
    import selfhost_c
    import selfhost_front
    import selfhost_names
    import selfhost_types
    files = {}
    for make in (selfhost_front.messages, selfhost_front.language, selfhost_names.texts,
                 selfhost_names.language, selfhost_types.built_ins, selfhost_c.runtime_names):
        files.update(make())
    return files


def stale(files):
    """The paths of files whose text on disk is not the text made."""
    out = []
    for path, text in sorted(files.items()):
        full = os.path.join(ROOT, path)
        if not os.path.exists(full) or open(full, 'rb').read() != text.encode('ascii'):
            out.append(path)
    return out


def kept_by_hand():
    """What the MotL sources keep by hand beside the data files, where it
    differs from what it comes from: a list of problems."""
    import lexicon
    import selfhost_names
    problems = []
    language = open(os.path.join(ROOT, 'selfhost/names/src/language.motl'), encoding='utf-8').read()
    found = re.search(r'variant_counts: array of u64 =\s*array\(([^)]*)\)', language)
    counts = [int(n) for n in re.findall(r'\d+', found.group(1))] if found else None
    if counts != selfhost_names.variant_counts():
        problems.append('selfhost/names/src/language.motl: variant_counts is not %s'
                        % ', '.join(map(str, selfhost_names.variant_counts())))
    words = open(os.path.join(ROOT, 'selfhost/names/src/lexicon.motl'), encoding='utf-8').read()
    names = lexicon.names()
    if 'text: "%s"' % ' '.join(names) not in words or 'lexicon_count: u64 = %d;' % len(names) not in words:
        problems.append('selfhost/names/src/lexicon.motl: the lexicons are not %s' % ' '.join(names))
    files = re.findall(r'constant ([a-z]+)_words: array of u8 =\s*bytes_of\(\s*file: "\.\./\.\./lexicon/([a-z]+)\.txt"', words)
    if files != [(name, name) for name in names]:
        problems.append('selfhost/names/src/lexicon.motl: core_words and the rest are not lexicon/ %s'
                        % ', '.join(names))
    lexer = open(os.path.join(ROOT, 'rust/src/lexer.rs'), encoding='utf-8').read()
    found = re.search(r'pub const KEYWORDS: &\[&str\] = &\[(.*?)\];', lexer, re.S)
    keywords = re.findall(r'"([a-z_]+)"', found.group(1)) if found else []
    path = 'selfhost/front/data/keywords.txt'
    if open(os.path.join(ROOT, path), encoding='utf-8').read() != ''.join(k + '\n' for k in keywords):
        problems.append('%s: the keywords are not rust/src/lexer.rs KEYWORDS, one a line' % path)
    return problems


def main(argv):
    files = every_file()
    if '--write' in argv:
        write(files)
        return 0
    old = stale(files)
    for path in old:
        print('%s is out of date: run python3 -I tools/selfhost_data.py --write' % path)
    problems = kept_by_hand()
    for problem in problems:
        print(problem)
    print('selfhost data files: %d, %d out of date' % (len(files), len(old)))
    return 1 if old or problems else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
