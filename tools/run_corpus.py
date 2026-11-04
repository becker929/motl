"""Run the corpus against one or more compilers and compare them.

The corpus (SPEC.md section 11 of the corpus format, in corpus/README.md):
run/, trap/ and fail/ hold single files; test/ holds single files built
with `motlc test`; pkg/ holds packages, one directory each.

    python3 -I tools/run_corpus.py              # every compiler that is built
    python3 -I tools/run_corpus.py rust ocaml   # just these
    python3 -I tools/run_corpus.py -k shadow    # only corpus files whose name contains "shadow"

Exit status 0 only if every compiler passes every file.
"""
import os
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402


def corpus_name(src):
    return os.path.relpath(src, os.path.join(motlkit.ROOT, 'corpus')).replace(os.sep, '_')


def mode_of(src):
    """None (single file), 'build' or 'test'."""
    exp = motlkit.expectation(expect_file(src))
    if os.path.isdir(src):
        return 'test' if exp[0] == 'test' else 'build'
    return 'test' if exp[0] == 'test' else None


def expect_file(src):
    return os.path.join(src, 'expect') if os.path.isdir(src) else src


def side_file(src, ext):
    """NAME.out / NAME.err beside a single file, or out / err inside a package."""
    return os.path.join(src, ext) if os.path.isdir(src) else src[:-5] + '.' + ext


def observe(compiler, src, work):
    """What the compiler and the program did: (summary, detail, stderr).
    The summary is a short comparable string."""
    stem = os.path.join(work, compiler + '_' + corpus_name(src).replace('.motl', ''))
    mode = mode_of(src)
    ok, err = motlkit.compile_motl(compiler, src, stem + '.c', mode)
    if not ok:
        where = '%s:%d:%d' % (err[4], err[1], err[2]) if err[4] else '%d:%d' % (err[1], err[2])
        return 'error %s %s' % (err[0], where), err[3], None
    built, log = motlkit.build_c(stem + '.c', stem)
    if not built:
        return 'clang_failed', log[:800], None
    rundir = stem + '_cwd'
    os.makedirs(rundir, exist_ok=True)
    status, out, errtext = motlkit.run_exe(stem, cwd=rundir)
    if status is None:
        return 'timeout', '', None
    if mode == 'test':
        return 'test %d' % status, out, errtext
    if status == 101 and errtext.startswith('trap: '):
        return 'trap %s' % errtext.split()[1], out, errtext
    if status not in range(256) or errtext.strip():
        return 'crash %s' % status, errtext[:800], errtext
    return 'exit %d' % status, out, errtext


def expected(src):
    exp = motlkit.expectation(expect_file(src))
    out_file = side_file(src, 'out')
    out = open(out_file, 'rb').read() if os.path.exists(out_file) else b''
    if exp[0] == 'error':
        where = ('%s:%d' % (exp[4], exp[2]) if exp[4] else '%d' % exp[2]) + (':%d' % exp[3] if exp[3] else '')
        return 'error %s %s' % (exp[1], where), None
    if exp[0] == 'trap':
        return 'trap %s' % exp[1], out
    if exp[0] == 'test':
        return 'test %d' % exp[1], out
    return 'exit %d' % exp[1], out


def main(argv):
    pattern = None
    if '-k' in argv:
        i = argv.index('-k')
        pattern = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
    compilers = argv or motlkit.available()
    missing = [c for c in compilers if c not in motlkit.COMPILERS or not os.path.exists(motlkit.COMPILERS[c])]
    if missing:
        print('not built: ' + ', '.join(missing))
        return 2
    files = []
    for kind in ('run', 'trap', 'fail', 'test'):
        d = os.path.join(motlkit.ROOT, 'corpus', kind)
        if os.path.isdir(d):
            files += [os.path.join(d, f) for f in sorted(os.listdir(d)) if f.endswith('.motl')]
    pkg = os.path.join(motlkit.ROOT, 'corpus', 'pkg')
    if os.path.isdir(pkg):
        files += [os.path.join(pkg, d) for d in sorted(os.listdir(pkg)) if os.path.isdir(os.path.join(pkg, d))]
    if pattern:
        files = [f for f in files if pattern in os.path.basename(f)]
    motlkit.runtime_object()

    with tempfile.TemporaryDirectory() as work:
        jobs = [(c, f) for f in files for c in compilers]
        with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
            got = dict(zip(jobs, pool.map(lambda job: observe(job[0], job[1], work), jobs)))

    failures = {c: [] for c in compilers}
    disagreements = []
    for f in files:
        want, want_out = expected(f)
        err_file = side_file(f, 'err')
        want_err = open(err_file, encoding='utf-8').read() if os.path.exists(err_file) else None
        name = os.path.relpath(f, os.path.join(motlkit.ROOT, 'corpus'))
        summaries = {}
        texts = {}
        for c in compilers:
            summary, detail, stderr = got[(c, f)]
            if summary.startswith('error ') and want.startswith('error ') and want.split()[-1].count(':') < summary.split()[-1].count(':'):
                summary = summary.rsplit(':', 1)[0]  # this file pins the line only
            summaries[c] = summary
            if summary.startswith('error '):
                texts[c] = detail
            elif stderr:
                texts[c] = stderr
            good = summary == want and (want_out is None or detail == want_out)
            actual_err = detail if summary.startswith('error ') else stderr
            if good and want_err is not None and actual_err != want_err:
                detail = actual_err
                good = False
                failures[c].append('%s: message differs from %s.err\n        got:  %s\n        want: %s' % (
                    name, os.path.basename(f)[:-5], detail.rstrip().replace('\n', '\n              '),
                    want_err.rstrip().replace('\n', '\n              ')))
                continue
            if not good:
                if summary == want:  # right outcome, wrong output
                    note = 'stdout %r, want %r' % (detail[:200], want_out[:200])
                else:
                    note = 'got %s, want %s' % (summary, want)
                    if isinstance(detail, str) and detail and not summary.startswith('exit'):
                        note += '\n        ' + detail.strip().replace('\n', '\n        ')
                failures[c].append('%s: %s' % (name, note))
        if len(set(summaries.values())) > 1:
            disagreements.append('%s: %s' % (name, ', '.join('%s=%s' % kv for kv in summaries.items())))
        elif len(texts) > 1 and len(set(texts.values())) > 1:
            disagreements.append('%s: same error, different wording:\n        %s' % (name, '\n        '.join(
                '%-6s %s' % (c, t.rstrip().replace('\n', '\n               ')) for c, t in texts.items())))

    total = len(files)
    for c in compilers:
        print('%-6s %3d/%d pass' % (c, total - len(failures[c]), total))
        for line in failures[c]:
            print('    ' + line)
    if len(compilers) > 1:
        print('disagreements between compilers: %d' % len(disagreements))
        for line in disagreements:
            print('    ' + line)
    return 0 if not any(failures.values()) else 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
