"""The front end written in MotL (selfhost/front) against motlc: the
syntax tree of every program, and every error it finds, byte for byte.

    python3 -I tools/selfhost_front.py              # build, compare, report
    python3 -I tools/selfhost_front.py --seed N     # other mutated inputs
    python3 -I tools/selfhost_front.py --messages   # print selfhost/front/src/messages.motl
    python3 -I tools/selfhost_front.py --language   # print selfhost/front/src/language.motl

It builds `motltree` (selfhost/tree), which prints a file's syntax tree as
`motlc tree FILE` does (rust/src/tree.rs), or its first error: a file check
(SPEC.md section 2), lexing or parsing error, on standard error, with its
message and help. Both run on every program under corpus/, targets/ and
selfhost/, and on mutated copies of each corpus program (the same as
tools/selfhost_fmt.py makes), and must agree: the same standard output,
standard error and exit status.
"""
import concurrent.futures
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402
import selfhost_fmt  # noqa: E402

ROOT = motlkit.ROOT
MOTLC = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc')
PACKAGE = os.path.join(ROOT, 'selfhost', 'tree')
SEED = 6

# The messages the front end can report: the file checks, the lexer's and
# the parser's, and a bug in itself.
PREFIXES = ('syntax.', 'bad_string.', 'bad_char.', 'bad_number.', 'bad_identifier.', 'bad_whitespace.',
            'illegal_character.', 'ascii_operator.', 'view_outside_header')
WHOLE = ('not_utf8', 'not_nfc', 'nesting_too_deep', 'literal_overflow', 'mode_missing', 'internal_error')


def entries():
    """[(key, message, help, names)] for the front end, in MESSAGES.md's
    order, read as rust/tools/gen_messages.py reads them."""
    lines = open(os.path.join(ROOT, 'MESSAGES.md'), encoding='utf-8').read().split('\n')
    found, current = [], None
    for line in lines:
        header = re.match(r'^\[([a-z0-9_.]+)\]( \(name\))?$', line)
        if header:
            current = [header.group(1), None, None, bool(header.group(2))]
            found.append(current)
        elif current and line.startswith('M: ') and current[1] is None:
            current[1] = line[3:]
        elif current and line.startswith('H: ') and current[2] is None:
            current[2] = line[3:]
    keyword_help = next(line[3:] for line in lines if line.startswith('H: ${found} is a keyword'))
    kept = [e for e in found if e[1] is not None and (e[0].startswith(PREFIXES) or e[0] in WHOLE)]
    return kept, keyword_help


def quoted(text):
    """text as a MotL string."""
    out = []
    for ch in text:
        if ch in '"\\':
            out.append('\\' + ch)
        elif 32 <= ord(ch) <= 126:
            out.append(ch)
        else:
            out.append('\\u{%x}' % ord(ch))
    return '"' + ''.join(out) + '"'


def messages():
    """selfhost/front/src/messages.motl."""
    kept, keyword_help = entries()
    texts, starts = [], [0]
    for _, message, help_text, _ in kept:
        for part in (message, help_text):
            texts.append(part)
            starts.append(starts[-1] + len(part.encode('utf-8')))
    text = ('// messages: the text of every error\n'
            '// the front end reports, from\n'
            '// MESSAGES.md. tools/selfhost_front.py\n'
            '// --messages makes it. Do not change\n'
            '// it by hand.\n\n'
            '// Each key, with a space between.\n'
            'public constant keys: array of u8 = bytes_of(text: %s);\n\n'
            "// Each key's message, then its help.\n"
            'public constant texts: array of u8 = bytes_of(text: %s);\n\n'
            '// Where each text starts in texts, and\n'
            '// where the last one ends.\n'
            'public constant starts: array of u32 = array(%s);\n\n'
            '// Whether a keyword found changes a\n'
            "// key's help: `(name)` in MESSAGES.md.\n"
            'public constant names: array of bool = array(%s);\n\n'
            '// The help then.\n'
            'public constant keyword_help: array of u8 = bytes_of(text: %s);\n'
            % (quoted(' '.join(e[0] for e in kept)), quoted(''.join(texts)),
               ', '.join(map(str, starts)), ', '.join('true' if e[3] else 'false' for e in kept),
               quoted(keyword_help)))
    run = subprocess.run([MOTLC, 'fmt', '--fill', '--print', '-'], input=text.encode(), capture_output=True, check=True)
    return run.stdout.decode()


def language():
    """selfhost/front/src/language.motl: the names of the built-ins and of
    the operations, from rust/src/builtins_data.rs."""
    data = open(os.path.join(ROOT, 'rust', 'src', 'builtins_data.rs'), encoding='utf-8').read()

    def names(constant):
        found = re.search(r'pub const %s: &\[&str\] = &\[(.*?)\];' % constant, data, re.S)
        return re.findall(r'"([a-z0-9_]+)"', found.group(1))
    text = ('// language: the names of the built-ins\n'
            '// and of the operations among them, from\n'
            '// rust/src/builtins_data.rs.\n'
            '// tools/selfhost_front.py --language\n'
            '// makes it. Do not change it by hand.\n\n'
            '// The built-ins, with a space between.\n'
            'public constant built_in_names: array of u8 = bytes_of(text: %s);\n\n'
            '// The operations (SPEC.md section 6).\n'
            'public constant operation_names: array of u8 = bytes_of(text: %s);\n'
            % (quoted(' '.join(names('BUILTIN_NAMES'))), quoted(' '.join(names('OPERATIONS')))))
    run = subprocess.run([MOTLC, 'fmt', '--fill', '--print', '-'], input=text.encode(), capture_output=True, check=True)
    return run.stdout.decode()


def build():
    run = subprocess.run([sys.executable, '-I', os.path.join(ROOT, 'tools', 'motl.py'), 'build', PACKAGE],
                         capture_output=True, text=True)
    if run.returncode != 0:
        sys.stderr.write(run.stdout + run.stderr)
        sys.exit(1)
    return run.stdout.strip().split('\n')[-1]


def programs():
    found = []
    for top in ('corpus', 'targets', 'selfhost'):
        for d, _, names in sorted(os.walk(os.path.join(ROOT, top))):
            if '.build' in d.split(os.sep):
                continue
            found += [os.path.join(d, n) for n in sorted(names) if n.endswith('.motl')]
    return found


def run(args):
    done = subprocess.run(args, capture_output=True)
    return done.stdout, done.stderr, done.returncode


def compare(motltree, path):
    """None if motltree and motlc tree agree on path, else what differs."""
    mine = run([motltree, path])
    theirs = run([MOTLC, 'tree', path])
    if mine == theirs:
        return None, bool(theirs[1])
    for name, a, b in zip(('output', 'error', 'status'), mine, theirs):
        if a != b:
            return (path, name, a, b), bool(theirs[1])
    return None, bool(theirs[1])


def first_difference(a, b):
    """The first line where a and b differ, from each."""
    if isinstance(a, int):
        return str(a), str(b)
    left, right = a.decode(errors='replace').split('\n'), b.decode(errors='replace').split('\n')
    for n, (x, y) in enumerate(zip(left, right)):
        if x != y:
            return '%d: %s' % (n + 1, x), '%d: %s' % (n + 1, y)
    return '%d lines' % len(left), '%d lines' % len(right)


def nested(scratch):
    """Programs nested 199, 200 and 201 levels deep in each way the
    parser recurses: the 200th level is refused with nesting_too_deep."""
    shapes = {
        'call': lambda n: ' let xx: u64 = %s;\n' % ('add(' * n + '1' + ', 1)' * n),
        'make': lambda n: ' let xx: u64 = %s;\n' % ('make pp(aa: ' * n + '1' + ')' * n),
        'index': lambda n: ' let xx: u64 = %s;\n' % ('aa at ff(' * (n // 2) + 'xx' + ')' * (n // 2)),
        'type': lambda n: ' let xx: %su8 = 1;\n' % ('slice of ' * n),
        'if': lambda n: ''.join(' ' * (i + 1) + 'if aa then\n' for i in range(n))
        + ''.join(' ' * (i + 1) + 'end if\n' for i in reversed(range(n))),
        'else_if': lambda n: ' if aa then\n' + ' else_if aa then\n' * n + ' end if\n',
        'when': lambda n: ''.join(' ' * (i + 1) + 'match aa\n' + ' ' * (i + 1) + 'when 1 then\n'
                                  for i in range(n))
        + ''.join(' ' * (i + 1) + 'end match\n' for i in reversed(range(n))),
        'otherwise': lambda n: ''.join(' ' * (i + 1) + 'return ff() otherwise\n' for i in range(n))
        + ''.join(' ' * (i + 1) + 'end otherwise\n' for i in reversed(range(n))),
    }
    made = []
    for name, shape in shapes.items():
        for n in (199, 200, 201, 2000):
            path = os.path.join(scratch, 'nested_%s_%d.motl' % (name, n))
            with open(path, 'w') as out:
                out.write('function main\n' + shape(n) + 'end function\n')
            made.append(path)
    return made


def main(argv):
    if '--messages' in argv:
        sys.stdout.write(messages())
        return 0
    if '--language' in argv:
        sys.stdout.write(language())
        return 0
    seed = int(argv[argv.index('--seed') + 1]) if '--seed' in argv else SEED
    motltree = build()
    files = programs()
    corpus = [f for f in files if f.startswith(os.path.join(ROOT, 'corpus'))]
    scratch = tempfile.mkdtemp(prefix='selfhost-front-')
    made = nested(scratch)
    for index, path in enumerate(corpus):
        made += selfhost_fmt.mutants(path, index, seed, scratch)
    start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        results = list(pool.map(lambda p: compare(motltree, p), files + made))
    seconds = time.perf_counter() - start
    wrong = [w for w, _ in results if w]
    errors = sum(1 for _, e in results if e)
    for path, name, a, b in wrong[:20]:
        mine, theirs = first_difference(a, b)
        print('differs (%s): %s\n  motltree %s\n  motlc    %s' % (name, path, mine, theirs))
    print('motltree: %d programs and %d mutated copies: %d trees and %d errors, %d differ from motlc tree (%.1f s)'
          % (len(files), len(made), len(results) - errors, errors, len(wrong), seconds))
    shutil.rmtree(scratch, ignore_errors=True)
    return 1 if wrong else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
