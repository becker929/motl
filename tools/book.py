"""Check The Mot Language Book (book/): every example says what it shows.

    python3 -I tools/book.py            # every chapter
    python3 -I tools/book.py 02         # chapters whose file name contains 02

A ```motl block that declares `function main` is a whole program. The
reference interpreter (`motlc run`) runs it; one with a `together` block
is compiled to C and run, since the interpreter has no threads. If an ```output block follows
it, the run must print exactly that: standard output for a program that
ends well; for one that doesn't, what it printed before it stopped, then
the two error lines or the trap line it wrote to standard error. Every
other ```motl block is a piece of a program, and only has to be in the
stored form. `motlc fmt --markdown --check` checks
the stored form of every block.

A block whose fence names a path after its kind, ```toml motl.toml or
```motl src/main.motl, is a file of a package. A package starts at its
motl.toml block; each later file block adds a file, or replaces the file
it names. An ```output block right after a file block runs the package as
it stands (`motlc run PACKAGE`), and ```output test runs its tests
(`motlc run --test PACKAGE`). Every .motl file must be in the stored form.

A ```spoken block is the last ```motl block above it read aloud
(tools/read_aloud.py), on one line. A ```view block, its fence naming an
indent and a width such as ```view 4x80, is that block as an editor shows
it (`motlc fmt --indent 4 --width 80`).

Each ```c block right after a program is part of the C that the compiler
writes for it (`motlc main.motl -o main.c`): its lines must appear in that
C, together and in order.

An ```excerpt block names a file of this repository after its kind, such
as ```excerpt selfhost/emit/src/writing.motl: its lines must appear in
that file, together and in order, so a tour of the compiler in MotL
can't drift from it.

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
FENCE = re.compile(r'^```(\w*)(?: +(\S+))?\n(.*?)^```\n', re.M | re.S)


def blocks(text):
    """[(kind, path, body, line)] for each fenced block of text."""
    found = []
    for m in FENCE.finditer(text):
        line = text.count('\n', 0, m.start()) + 1
        found.append((m.group(1), m.group(2), m.group(3), line))
    return found


def shown(done):
    """What a run shows: stdout, then stderr if it doesn't end well."""
    if done.returncode == 0:
        return done.stdout
    return done.stdout + done.stderr


def run(program):
    """What a one-file program shows. The interpreter runs no threads, so a
    program with a `together` block is compiled to C and run (tools/motl.py)."""
    with tempfile.TemporaryDirectory() as scratch:
        path = os.path.join(scratch, 'main.motl')
        with open(path, 'w') as f:
            f.write(program)
        command = [MOTLC, 'run', path]
        if re.search(r'^ *together$', program, re.M):
            command = [sys.executable, '-I', os.path.join(ROOT, 'tools', 'motl.py'),
                       'run', path]
        return shown(subprocess.run(command, capture_output=True, text=True,
                                    timeout=120))


def emitted(program):
    """The C the compiler writes for a one-file program named main.motl."""
    with tempfile.TemporaryDirectory() as scratch:
        with open(os.path.join(scratch, 'main.motl'), 'w') as f:
            f.write(program)
        done = subprocess.run([MOTLC, 'main.motl', '-o', 'main.c'], cwd=scratch,
                              capture_output=True, text=True)
        if done.returncode != 0:
            return done.stdout + done.stderr
        return open(os.path.join(scratch, 'main.c')).read()


def spoken(code):
    """The block read aloud, by tools/read_aloud.py."""
    with tempfile.TemporaryDirectory() as scratch:
        path = os.path.join(scratch, 'main.motl')
        with open(path, 'w') as f:
            f.write(code)
        done = subprocess.run([sys.executable, '-I', os.path.join(ROOT, 'tools', 'read_aloud.py'),
                               path], capture_output=True, text=True)
    return done.stdout + done.stderr


def viewed(code, shape):
    """The block laid out at an indent and a width, such as 4x80."""
    indent, width = shape.split('x')
    with tempfile.TemporaryDirectory() as scratch:
        path = os.path.join(scratch, 'main.motl')
        with open(path, 'w') as f:
            f.write(code)
        done = subprocess.run([MOTLC, 'fmt', '--indent', indent, '--width', width,
                               '--print', path], capture_output=True, text=True)
    return done.stdout + done.stderr


def write_package(files, folder):
    for name, body in files.items():
        path = os.path.join(folder, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, 'w') as f:
            f.write(body)


def run_package(files, test):
    """What a package shows, run or tested."""
    with tempfile.TemporaryDirectory() as scratch:
        folder = os.path.join(scratch, 'package')
        write_package(files, folder)
        command = [MOTLC, 'run'] + (['--test'] if test else []) + [folder]
        return shown(subprocess.run(command, capture_output=True, text=True,
                                    timeout=60, cwd=folder))


def stored(body):
    """'' if a package's .motl file is in the stored form, else the problem."""
    with tempfile.TemporaryDirectory() as scratch:
        path = os.path.join(scratch, 'file.motl')
        with open(path, 'w') as f:
            f.write(body)
        done = subprocess.run([MOTLC, 'fmt', '--check', path],
                              capture_output=True, text=True)
    return '' if done.returncode == 0 else (done.stdout + done.stderr).strip()


def check(path):
    """The problems of one chapter, as lines."""
    problems = []
    name = os.path.relpath(path, ROOT)
    fmt = subprocess.run([MOTLC, 'fmt', '--markdown', '--check', path],
                         capture_output=True, text=True)
    if fmt.returncode != 0:
        problems.append('%s: %s' % (name, (fmt.stdout + fmt.stderr).strip()))
    found = blocks(open(path).read())
    package = None
    above = None
    for index, (kind, where, body, line) in enumerate(found):
        after = found[index + 1] if index + 1 < len(found) else None
        if kind in ('spoken', 'view'):
            if above is None:
                problems.append('%s:%d: no ```motl block above it' % (name, line))
            elif kind == 'spoken' and spoken(above) != body:
                problems.append('%s:%d: the spoken block says\n%s\nbut the code reads\n%s'
                                % (name, line, body, spoken(above)))
            elif kind == 'view' and viewed(above, where or '1x40') != body:
                problems.append('%s:%d: the view block says\n%s\nbut the code shows\n%s'
                                % (name, line, body, viewed(above, where or '1x40')))
            continue
        if kind == 'excerpt':
            source = os.path.join(ROOT, where or '')
            if where is None or not os.path.isfile(source):
                problems.append('%s:%d: the excerpt names no file of the repository'
                                % (name, line))
            elif body not in open(source).read():
                problems.append('%s:%d: the excerpt is not in %s' % (name, line, where))
            continue
        if kind == 'motl' and where is None:
            above = body
        if where is not None and kind != 'output':
            if where == 'motl.toml':
                package = {}
            if package is None:
                problems.append('%s:%d: `%s` comes before its motl.toml block'
                                % (name, line, where))
                continue
            package[where] = body
            if where.endswith('.motl') and stored(body):
                problems.append('%s:%d: `%s` is not in the stored form'
                                % (name, line, where))
            if after is not None and after[0] == 'output':
                got = run_package(package, after[1] == 'test')
                if got != after[2]:
                    problems.append('%s:%d: the output block says\n%s\nbut the package shows\n%s'
                                    % (name, after[3], after[2], got))
            continue
        if kind != 'motl' or not re.search(r'^function main$', body, re.M):
            continue
        following = index + 1
        while following < len(found) and found[following][0] == 'c':
            if found[following][2] not in emitted(body):
                problems.append('%s:%d: the C block is not part of the C the program compiles to'
                                % (name, found[following][3]))
            following += 1
        after = found[following] if following < len(found) else None
        got = run(body)
        if after is None or after[0] != 'output':
            if got.startswith('error:') or '\ntrap:' in '\n' + got:
                problems.append('%s:%d: the program fails, and no output block says so:\n%s'
                                % (name, line, got))
            continue
        if got != after[2]:
            problems.append('%s:%d: the output block says\n%s\nbut the program shows\n%s'
                            % (name, line, after[2], got))
    return problems


def main(args):
    chapters = sorted(f for f in os.listdir(BOOK) if f.endswith('.md'))
    if args:
        chapters = [f for f in chapters if any(a in f for a in args)]
    problems, programs = [], 0
    for chapter in chapters:
        path = os.path.join(BOOK, chapter)
        text = open(path).read()
        found = blocks(text)
        programs += sum(1 for k, w, b, _ in found if k == 'motl' and w is None
                        and re.search(r'^function main$', b, re.M))
        programs += sum(1 for k, w, b, _ in found if w == 'motl.toml')
        problems += check(path)
    for problem in problems:
        print(problem)
    print('book: %d chapters, %d programs, %d problems'
          % (len(chapters), programs, len(problems)))
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
