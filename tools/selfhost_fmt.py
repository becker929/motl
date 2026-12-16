"""motlfmt, MotL's formatter written in MotL (selfhost/fmt), against
`motlc fmt`, which it must match byte for byte.

    python3 -I tools/selfhost_fmt.py            # build it, compare, report
    python3 -I tools/selfhost_fmt.py --seed N   # other mutated inputs
    python3 -I tools/selfhost_fmt.py --tables   # print selfhost/front/src/tables.motl

It builds motlfmt and runs both formatters on every program under corpus/
and targets/ and on the source of motlfmt and of the front end it uses
(selfhost/front), and on mutated copies of each
corpus program: whitespace and indentation scrambled, two lines joined, a
token deleted, chosen by a fixed seed. Each input is compared in print
mode (`motlfmt FILE` and `motlc fmt --print FILE`) and in check mode
(`--check`): the same output and the same exit status.

In print mode a file that does not parse is named on standard error, by
both: standard output and standard error are each compared.

`motlfmt --why` prints a file's first lexing or parsing error. Each input
that passes the file checks of SPEC.md section 2 is compiled with motlc as
well, and the two must agree: the same code at the same place when motlc's
first error is one the lexer or the parser finds, and no error otherwise.
So must the NFC test cases of unicode/nfc_tests.txt, as strings.
"""
import concurrent.futures
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402

ROOT = motlkit.ROOT
MOTLC = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc')
PACKAGE = os.path.join(ROOT, 'selfhost', 'fmt')
FRONT = os.path.join(ROOT, 'selfhost', 'front')
SEED = 6

# The codes the lexer and the parser report (motlfmt --why knows these).
SYNTAX_CODES = {
    'syntax_error', 'literal_overflow', 'nesting_too_deep', 'bad_whitespace', 'illegal_character',
    'ascii_operator', 'bad_number', 'bad_identifier', 'bad_string', 'bad_char', 'mode_missing',
    'view_outside_header', 'field_of',
}

TOKEN = re.compile(r'''//[^\n]*|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|[A-Za-z0-9_]+(?:\.[0-9][0-9_]*)?|\S''')


def tables():
    """selfhost/front/src/tables.motl: the NFC data of unicode/, sorted."""
    def rows(name):
        with open(os.path.join(ROOT, 'unicode', name), encoding='utf-8') as f:
            return [line.strip() for line in f if line.strip()]
    parts = []
    for line in rows('decompositions.txt'):
        point, _, rest = line.split(';')
        values = [int(x, 16) for x in rest.split()]
        parts.append((int(point, 16), values[0], values[1] if len(values) > 1 else 0))
    classes = sorted((int(a, 16), int(b)) for a, b in (line.split(';') for line in rows('ccc.txt')))
    pairs = []
    for line in rows('compositions.txt'):
        pair, point = line.split(';')
        first, second = pair.split()
        pairs.append((int(first, 16), int(second, 16), int(point, 16)))
    parts.sort()
    pairs.sort()

    def constant(name, kind, values):
        return 'public constant %s: array of %s = array(%s);\n' % (name, kind, ', '.join(map(str, values)))
    text = ('// tables: the NFC data of unicode/ (SPEC.md section 2.1), made by\n'
            '// tools/selfhost_fmt.py --tables. Do not change it by hand.\n\n')
    text += '\n'.join([
        constant('canonical_points', 'u32', [p[0] for p in parts]),
        constant('canonical_firsts', 'u32', [p[1] for p in parts]),
        constant('canonical_seconds', 'u32', [p[2] for p in parts]),
        constant('combining_points', 'u32', [c[0] for c in classes]),
        constant('combining_classes', 'u8', [c[1] for c in classes]),
        constant('composed_firsts', 'u32', [p[0] for p in pairs]),
        constant('composed_seconds', 'u32', [p[1] for p in pairs]),
        constant('composed_points', 'u32', [p[2] for p in pairs]),
    ])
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
    for top in ('corpus', 'targets'):
        for d, _, names in sorted(os.walk(os.path.join(ROOT, top))):
            found += [os.path.join(d, n) for n in sorted(names) if n.endswith('.motl')]
    for package in (PACKAGE, FRONT):
        source = os.path.join(package, 'src')
        found += [os.path.join(source, n) for n in sorted(os.listdir(source)) if n.endswith('.motl')]
    return found


def mutants(path, index, seed, out):
    """Three mutated copies of the program at path, in out."""
    with open(path, 'rb') as f:
        data = f.read()
    try:
        text = data.decode('utf-8')
    except UnicodeDecodeError:
        return []
    rng = random.Random('%d %d' % (seed, index))
    lines = text.split('\n')
    made = []

    def keep(kind, new):
        name = os.path.join(out, '%04d-%s.motl' % (index, kind))
        with open(name, 'w', encoding='utf-8', newline='') as f:
            f.write(new)
        made.append(name)
    scrambled = []
    for line in lines:
        body = line.lstrip(' ')
        body = re.sub(r'(?<=\S) +(?=\S)', lambda m: ' ' * rng.choice((1, 1, 2, 3)), body)
        scrambled.append(' ' * rng.randrange(0, 5) + body if body else line)
    keep('spaces', '\n'.join(scrambled))
    if len(lines) > 2:
        k = rng.randrange(0, len(lines) - 2)
        joined = lines[:k] + [lines[k] + ' ' + lines[k + 1].lstrip(' ')] + lines[k + 2:]
        keep('joined', '\n'.join(joined))
    tokens = [m for m in TOKEN.finditer(text) if not m.group().startswith('//')]
    if tokens:
        m = rng.choice(tokens)
        keep('deleted', text[:m.start()] + text[m.end():])
    return made


def run(args, data=None):
    done = subprocess.run(args, input=data, capture_output=True)
    return done.stdout, done.stderr, done.returncode


def compare(motlfmt, path):
    """The differences between motlfmt and motlc on path: a list of
    (mode, what) pairs, empty when they agree."""
    wrong = []
    out, err, status = run([motlfmt, path])
    want_out, want_err, want_status = run([MOTLC, 'fmt', '--print', path])
    if (out, err, status) != (want_out, want_err, want_status):
        wrong.append(('print', path))
    out, err, status = run([motlfmt, '--check', path])
    if (out, err, status) != run([MOTLC, 'fmt', '--check', path]):
        wrong.append(('check', path))
    return wrong, bool(want_err)


def file_checks_pass(data):
    """SPEC.md section 2: UTF-8, NFC, a final newline, no trailing space."""
    try:
        text = data.decode('utf-8')
    except UnicodeDecodeError:
        return False
    import unicodedata
    if not unicodedata.is_normalized('NFC', text):
        return False
    return (not text or text.endswith('\n')) and ' \n' not in text


def why(motlfmt, path, scratch):
    """What motlc found first: 'skipped' (a file check fails), 'error' (the
    lexer's or the parser's) or 'parses'; and, if motlfmt --why disagrees,
    (path, motlfmt's, motlc's)."""
    with open(path, 'rb') as f:
        if not file_checks_pass(f.read()):
            return 'skipped', None
    out, _, _ = run([motlfmt, '--why', path])
    mine = out.decode().split(': ', 1)[-1].strip()
    target = os.path.join(scratch, '%d.c' % (hash(path) & 0xffffff))
    _, err, _ = run([MOTLC, path, '-o', target])
    first = re.match(r'error: (\w+) at (\d+):(\d+):', err.decode())
    if first and first.group(1) in SYNTAX_CODES:
        theirs = 'error: %s at %s:%s' % first.groups()
    else:
        theirs = 'parses'
    kind = 'parses' if theirs == 'parses' else 'error'
    return kind, None if mine == theirs else (path, mine, theirs)


def nfc_cases(out):
    """unicode/nfc_tests.txt as programs: a string that is NFC parses."""
    cases = []
    with open(os.path.join(ROOT, 'unicode', 'nfc_tests.txt'), encoding='utf-8') as f:
        for n, line in enumerate(f):
            if not line.strip():
                continue
            verdict, *points = line.split()
            text = ''.join(chr(int(p, 16)) if 32 <= int(p, 16) <= 126 and int(p, 16) not in (34, 92)
                           else '\\u{%x}' % int(p, 16) for p in points)
            name = os.path.join(out, 'nfc-%03d.motl' % n)
            with open(name, 'w', encoding='utf-8') as g:
                g.write('function main\n print(text: "%s");\nend function\n' % text)
            cases.append((name, verdict))
    return cases


def main(argv):
    if '--tables' in argv:
        sys.stdout.write(tables())
        return 0
    seed = int(argv[argv.index('--seed') + 1]) if '--seed' in argv else SEED
    motlfmt = build()
    files = programs()
    corpus = [f for f in files if not f.startswith((PACKAGE, FRONT))]
    scratch = tempfile.mkdtemp(prefix='selfhost-fmt-')
    made = []
    for index, path in enumerate(corpus):
        made += mutants(path, index, seed, scratch)
    wrong = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        results = list(pool.map(lambda p: compare(motlfmt, p), files + made))
        found = list(pool.map(lambda p: why(motlfmt, p, scratch), files + made))
    disagreements = [w for _, w in found if w]
    kinds = {k: sum(1 for kind, _ in found if kind == k) for k in ('error', 'parses', 'skipped')}
    to_stderr = 0
    for differences, used_stderr in results:
        wrong += differences
        to_stderr += used_stderr
    cases = nfc_cases(scratch)
    out, _, _ = run([motlfmt, '--why'] + [c[0] for c in cases])
    verdicts = out.decode().strip().split('\n')
    nfc_wrong = [c for c, v in zip(cases, verdicts)
                 if (c[1] == 'NFC') != v.endswith(': parses')]
    # the whole corpus in one run each, for the time and the summary line
    start = time.perf_counter()
    mine = run([motlfmt, '--check'] + corpus)
    middle = time.perf_counter()
    theirs = run([MOTLC, 'fmt', '--check'] + corpus)
    end = time.perf_counter()
    if mine != theirs:
        wrong.append(('check', 'all of the corpus at once'))
    stdin = run([motlfmt, '-'], data=open(files[0], 'rb').read())
    if stdin != run([MOTLC, 'fmt', '--print', '-'], data=open(files[0], 'rb').read()):
        wrong.append(('print', 'standard input'))
    for mode, what in wrong[:20]:
        print('differs (%s): %s' % (mode, what))
    for path, mine_why, theirs_why in disagreements[:20]:
        print('--why differs: %s: motlfmt %s, motlc %s' % (path, mine_why, theirs_why))
    for (path, verdict) in nfc_wrong[:20]:
        print('NFC differs: %s should be %s' % (path, verdict))
    inputs = len(files) + len(made)
    print('motlfmt: %d programs and %d mutated copies, print and check mode: %d differ'
          ' (%d with motlc on standard error)' % (len(files), len(made), len(wrong), to_stderr))
    print('motlfmt --why: %d inputs (%d with a syntax error, %d without, %d failing a file check),'
          ' %d disagree with motlc; NFC: %d cases, %d wrong'
          % (inputs, kinds['error'], kinds['parses'], kinds['skipped'], len(disagreements),
             len(cases), len(nfc_wrong)))
    shutil.rmtree(scratch, ignore_errors=True)
    print('time to check the corpus: motlfmt %.2f s, motlc fmt %.2f s' % (middle - start, end - middle))
    return 1 if wrong or disagreements or nfc_wrong else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
