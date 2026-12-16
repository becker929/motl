"""Check The Mot Language Book (book/): every example says what it shows.

    python3 -I tools/book.py            # every chapter
    python3 -I tools/book.py 02         # chapters whose file name contains 02

A ```motl block that declares `function main` is a whole program. The
reference interpreter (`motlc run`) runs it. If an ```output block follows
it, the run must print exactly that: standard output for a program that
ends well; for one that doesn't, what it printed before it stopped, then
the two error lines or the trap line it wrote to standard error. Every
other ```motl block is a piece of a program, and only has to be in the
stored form. `motlc fmt --markdown --check` checks
the stored form of every block.

Exit status 0 only if every example passes.
"""
import os
import re
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BOOK = os.path.join(ROOT, 'book')
MOTLC = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc')
FENCE = re.compile(r'^```(\w*)\n(.*?)^```\n', re.M | re.S)


def blocks(text):
    """[(kind, body, line)] for each fenced block of text."""
    found = []
    for m in FENCE.finditer(text):
        line = text.count('\n', 0, m.start()) + 1
        found.append((m.group(1), m.group(2), line))
    return found


def run(program):
    """What the program shows: stdout, then stderr if it doesn't end well."""
    with tempfile.TemporaryDirectory() as scratch:
        path = os.path.join(scratch, 'main.motl')
        with open(path, 'w') as f:
            f.write(program)
        done = subprocess.run([MOTLC, 'run', path], capture_output=True,
                              text=True, timeout=60)
    if done.returncode == 0:
        return done.stdout
    return done.stdout + done.stderr


def check(path):
    """The problems of one chapter, as lines."""
    problems = []
    name = os.path.relpath(path, ROOT)
    fmt = subprocess.run([MOTLC, 'fmt', '--markdown', '--check', path],
                         capture_output=True, text=True)
    if fmt.returncode != 0:
        problems.append('%s: %s' % (name, (fmt.stdout + fmt.stderr).strip()))
    found = blocks(open(path).read())
    for index, (kind, body, line) in enumerate(found):
        if kind != 'motl' or not re.search(r'^function main$', body, re.M):
            continue
        shown = run(body)
        after = found[index + 1] if index + 1 < len(found) else None
        if after is None or after[0] != 'output':
            if shown.startswith('error:') or '\ntrap:' in '\n' + shown:
                problems.append('%s:%d: the program fails, and no output block says so:\n%s'
                                % (name, line, shown))
            continue
        if shown != after[1]:
            problems.append('%s:%d: the output block says\n%s\nbut the program shows\n%s'
                            % (name, line, after[1], shown))
    return problems


def main(args):
    chapters = sorted(f for f in os.listdir(BOOK) if f.endswith('.md'))
    if args:
        chapters = [f for f in chapters if any(a in f for a in args)]
    problems, programs = [], 0
    for chapter in chapters:
        path = os.path.join(BOOK, chapter)
        text = open(path).read()
        programs += sum(1 for k, b, _ in blocks(text)
                        if k == 'motl' and re.search(r'^function main$', b, re.M))
        problems += check(path)
    for problem in problems:
        print(problem)
    print('book: %d chapters, %d programs, %d problems'
          % (len(chapters), programs, len(problems)))
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
