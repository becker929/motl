"""The C emitter written in MotL (selfhost/emit) against motlc's, byte for
byte: stage 5 of self-hosting (ROADMAP.md, epoch 2).

    python3 -I tools/selfhost_c.py            # build, compare, report
    python3 -I tools/selfhost_c.py --gaps     # and where each stops

It builds `motlnames` (selfhost/namer) and runs `motlnames --c INPUT`, which
makes every check, then prints the C program as `motlc INPUT -o OUT.c` (or
`motlc build DIR -o OUT.c` for a package) writes it. Every program of
corpus/run and corpus/trap, and every program package, is compared.

The emitter is built in slices. What a slice can't write yet stops it with
`not emitted yet: PART at LINE:COLUMN` and exit status 4: those inputs are
counted by part, not compared. Every other input must match byte for byte.
The gate of stage 5 is that every input matches.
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
import selfhost_names  # noqa: E402

ROOT = motlkit.ROOT
MOTLC = selfhost_names.MOTLC


def inputs():
    """The programs: corpus/run and corpus/trap, then program packages,
    as paths relative to the root, as motlc's `#line` names them."""
    found = []
    for top in ('corpus/run', 'corpus/trap'):
        for name in sorted(os.listdir(os.path.join(ROOT, top))):
            if name.endswith('.motl'):
                found.append(top + '/' + name)
    for folder in selfhost_names.packages():
        toml = open(os.path.join(folder, 'motl.toml'), encoding='utf-8').read()
        if 'kind = "program"' in toml:
            found.append(os.path.relpath(folder, ROOT))
    return found


def motlc_c(path, scratch):
    """motlc's C for path, or None if motlc refuses it."""
    out = os.path.join(scratch, path.replace('/', '_') + '.c')
    args = [MOTLC, path, '-o', out]
    if os.path.isdir(os.path.join(ROOT, path)):
        args = [MOTLC, 'build', path, '-o', out]
    done = subprocess.run(args, capture_output=True, cwd=ROOT)
    if done.returncode != 0:
        return None
    return open(out, 'rb').read()


def compare(motlnames, path, scratch):
    """('same', None), ('gap', PART), ('refused', None) when motlc makes no
    C, or ('differs', LINE): the first line that differs."""
    want = motlc_c(path, scratch)
    if want is None:
        return path, ('refused', None)
    done = subprocess.run([motlnames, '--c', path], capture_output=True, cwd=ROOT)
    if done.returncode == 4:
        found = re.match(rb'not emitted yet: ([a-z]+)', done.stdout)
        return path, ('gap', found.group(1).decode() if found else '?')
    if done.returncode == 0 and done.stdout == want:
        return path, ('same', None)
    mine = done.stdout.split(b'\n')
    theirs = want.split(b'\n')
    for index, (a, b) in enumerate(zip(mine, theirs)):
        if a != b:
            return path, ('differs', (index + 1, a, b))
    return path, ('differs', (min(len(mine), len(theirs)) + 1, done.stderr[:200], b'(length)'))


def runtime_names():
    """selfhost/emit/src/runtime.motl: each built-in whose runtime
    function has another name, then that name, from C_NAMES in
    rust/src/builtins_data.rs."""
    data = open(os.path.join(ROOT, 'rust', 'src', 'builtins_data.rs'), encoding='utf-8').read()
    block = re.search(r'pub const C_NAMES.*?\n\];', data, re.S).group(0)
    pairs = re.findall(r'\("([a-z0-9_]+)", "([a-z0-9_]+)"\)', block)
    text = ' '.join('%s %s' % pair for pair in pairs)
    lines = ['// runtime: the built-ins whose', '// runtime function has another name,',
             '// each followed by that name, from', '// C_NAMES in rust/src/builtins_data.rs.',
             '// tools/selfhost_c.py --runtime-names', '// makes it. Do not change it by hand.',
             'public constant c_names: array of u8 =', '  bytes_of(', '  text: "%s");' % text, '']
    return '\n'.join(lines)


def main(argv):
    if '--runtime-names' in argv:
        path = os.path.join(ROOT, 'selfhost', 'emit', 'src', 'runtime.motl')
        open(path, 'w', encoding='utf-8').write(runtime_names())
        return 0
    motlnames = selfhost_names.build()
    found = inputs()
    scratch = tempfile.mkdtemp(prefix='selfhost-c-')
    start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        results = list(pool.map(lambda p: compare(motlnames, p, scratch), found))
    seconds = time.perf_counter() - start
    shutil.rmtree(scratch, ignore_errors=True)
    counts = {}
    wrong = []
    for path, (kind, detail) in results:
        key = kind if kind != 'gap' else 'gap ' + detail
        counts[key] = counts.get(key, 0) + 1
        if kind == 'differs':
            wrong.append((path, detail))
    for path, (line, a, b) in wrong[:20]:
        print('differs: %s line %d\n  motlnames %r\n  motlc     %r' % (path, line, a, b))
    if '--gaps' in argv:
        for path, (kind, detail) in results:
            if kind == 'gap':
                print('  %-10s %s' % (detail, path))
    gaps = sum(v for k, v in counts.items() if k.startswith('gap'))
    parts = ', '.join('%s %d' % (k[4:], v) for k, v in sorted(counts.items()) if k.startswith('gap'))
    print('motlnames --c: %d programs: %d the same byte for byte, %d stop at a part not emitted yet (%s),'
          ' %d differ, %d refused by motlc (%.1f s)'
          % (len(results), counts.get('same', 0), gaps, parts or 'none', len(wrong), counts.get('refused', 0),
             seconds))
    return 1 if wrong else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
