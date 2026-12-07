"""Differential testing: mutate corpus programs and compare the three
compilers on each mutant. Any difference in the error (code, position,
text) or in the built program's behavior points at a gap in the spec.

    python3 -I tools/differential.py [-n 2000] [--seed 1] [--run] [--compilers c,rust]

Without --run, only compile results are compared, which is fast. With
--run, programs that compile are also built and run. Disagreements are
written to build/differential/ as NAME.motl with a .txt beside it.
"""
import os
import random
import re
import shutil
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402

TOKEN = re.compile(r'//[^\n]*|"(?:[^"\\\n]|\\.)*"|[0-9][A-Za-z0-9_.]*|[A-Za-z_][A-Za-z0-9_]*|\.\.|[^\s]')
WORDS = ['let', 'mutable', 'set', 'to', 'function', 'takes', 'returns', 'if', 'then', 'else', 'else if', 'while', 'do',
         'for', 'in', 'match', 'when', 'end', 'return', 'fail', 'break', 'continue', 'inout', 'sink', 'some', 'none',
         'convert', 'truncate', 'bitcast', 'as', 'array', 'slice', 'optional', 'of', 'at', 'from', 'public', 'use',
         'struct', 'choice', 'constant', 'test', 'fn', 'var', 'u8', 'i8', 'u16', 'i32', 'u64', 'i64', 'f32', 'f64',
         'bool', 'add', 'subtract', 'multiply', 'negate', 'equal', 'less', 'length', 'fill', 'print', 'print_i64',
         'print_u64', 'expect', 'expect_equal', 'file', 'connection', 'true', 'false', '0', '1', '255', '256',
         'negate(1)', 'negate(value: 1)', '1.5', '"x"', 'xx', 'gizmo', 'request', 'value_2', 'left:', 'right:', 'value:', 'text:', 'first:', 'got:', 'east:',
         'array(1, 2)', 'connection_close', 'connection_abort', 'file_open_under', 'file_size', 'listener', '[', ']', '(', ')', '{', '}', ',', ';', ':', '.', '..', '=', '_', '?', '\n', '\n    ', '    ']


def mutate(src, r):
    toks = [(m.start(), m.end()) for m in TOKEN.finditer(src)]
    if not toks:
        return src
    kind = r.randrange(6)
    a, b = toks[r.randrange(len(toks))]
    if kind == 0:   # delete a token
        return src[:a] + src[b:]
    if kind == 1:   # replace a token with a word from the language
        return src[:a] + r.choice(WORDS) + src[b:]
    if kind == 2:   # duplicate a token
        return src[:b] + ' ' + src[a:b] + src[b:]
    if kind == 3:   # swap two tokens
        c, d = toks[r.randrange(len(toks))]
        if c < a:
            a, b, c, d = c, d, a, b
        if b > c:
            return src
        return src[:a] + src[c:d] + src[b:c] + src[a:b] + src[d:]
    if kind == 4:   # change a number
        nums = [(s, e) for s, e in toks if src[s].isdigit()]
        if not nums:
            return src
        s, e = r.choice(nums)
        return src[:s] + r.choice(['0', '1', '2', '7', '127', '128', '255', '256', '65536', '4294967296',
                                   '9223372036854775808', '18446744073709551615', '0x10', '1.0']) + src[e:]
    # rename an identifier everywhere
    idents = sorted({src[s:e] for s, e in toks if src[s].isalpha() and src[s:e] not in WORDS})
    if not idents:
        return src
    old = r.choice(idents)
    new = r.choice(['xx', 'yy', 'count', old + '_b', 'main', 'length', 'print', 'item', old])
    return re.sub(r'\b%s\b' % re.escape(old), new, src)


def observe(compiler, path, work, run):
    stem = os.path.join(work, compiler)
    ok, err = motlkit.compile_motl(compiler, path, stem + '.c')
    if not ok:
        return 'error', err[3]
    if not run:
        return 'ok', ''
    built, log = motlkit.build_c(stem + '.c', stem)
    if not built:
        return 'clang_failed', log[:2000]
    # Each build runs in a directory of its own, so files one creates
    # don't change what the next one sees.
    rundir = os.path.join(work, compiler + '_run')
    os.makedirs(rundir)
    status, out, errtext = motlkit.run_exe(stem, timeout=5, cwd=rundir)
    return 'ran', '%s\n%r\n%s' % (status, out[:4000], errtext[:2000])


def main(argv):
    n, seed, run = 2000, 1, '--run' in argv
    if '-n' in argv:
        n = int(argv[argv.index('-n') + 1])
    if '--seed' in argv:
        seed = int(argv[argv.index('--seed') + 1])
    compilers = motlkit.available()
    if '--compilers' in argv:
        compilers = argv[argv.index('--compilers') + 1].split(',')
    if len(compilers) < 2:
        print('need at least two built compilers')
        return 2
    sources = []
    for kind in ('run', 'trap', 'fail'):
        d = os.path.join(motlkit.ROOT, 'corpus', kind)
        for f in sorted(os.listdir(d)):
            if f.endswith('.motl'):
                text = open(os.path.join(d, f), encoding='utf-8', errors='replace').read()
                sources.append((f[:-5], text.split('\n', 1)[1] if text.startswith('// expect') else text))
    r = random.Random(seed)
    out_dir = os.path.join(motlkit.BUILD, 'differential')
    shutil.rmtree(out_dir, ignore_errors=True)
    os.makedirs(out_dir)
    if run:
        motlkit.runtime_object()
    jobs = []
    for i in range(n):
        name, src = r.choice(sources)
        m = src
        for _ in range(r.choice([1, 1, 1, 2, 3])):
            m = mutate(m, r)
        jobs.append(('%04d_%s' % (i, name), m))

    def one(job):
        name, src = job
        with tempfile.TemporaryDirectory() as work:
            path = os.path.join(work, 'program.motl')
            with open(path, 'w', encoding='utf-8', newline='') as f:
                f.write(src)
            results = {c: observe(c, path, work, run) for c in compilers}
        if len(set(results.values())) > 1:
            return name, src, results
        return None

    found = []
    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        for res in pool.map(one, jobs):
            if res:
                found.append(res)
    # Group by which compiler is the odd one out and the error codes involved.
    groups = {}
    for name, src, results in found:
        codes = {c: (v[1].split(' at ')[0][len('error: '):] if v[0] == 'error' else v[0]) for c, v in results.items()}
        key = ' | '.join('%s=%s' % (c, codes[c]) for c in compilers)
        groups.setdefault(key, []).append(name)
        with open(os.path.join(out_dir, name + '.motl'), 'w', encoding='utf-8') as f:
            f.write(src)
        with open(os.path.join(out_dir, name + '.txt'), 'w', encoding='utf-8') as f:
            for c in compilers:
                f.write('== %s: %s\n%s\n' % (c, results[c][0], results[c][1]))
    print('%d mutants, %d disagreements, %d kinds' % (n, len(found), len(groups)))
    for key, names in sorted(groups.items(), key=lambda kv: -len(kv[1])):
        print('%4d  %s   e.g. %s' % (len(names), key, names[0]))
    print('details: ' + out_dir)
    return 0 if not found else 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
