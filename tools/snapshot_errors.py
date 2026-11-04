"""Write corpus/fail/NAME.err from the compilers' output, but only where all
built compilers print exactly the same text. From then on the runner
compares every compiler with that file.

    python3 -I tools/snapshot_errors.py           # only files without a .err yet
    python3 -I tools/snapshot_errors.py --all     # rewrite every .err (after a deliberate MESSAGES.md change)
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402


def main(argv):
    rewrite = '--all' in argv
    compilers = motlkit.available()
    d = os.path.join(motlkit.ROOT, 'corpus', 'fail')
    written = skipped = 0
    for name in sorted(os.listdir(d)):
        if not name.endswith('.motl'):
            continue
        src = os.path.join(d, name)
        err_file = src[:-5] + '.err'
        if os.path.exists(err_file) and not rewrite:
            continue
        texts = set()
        for c in compilers:
            ok, err = motlkit.compile_motl(c, src, os.devnull)
            texts.add(None if ok else err[3])
        if len(texts) != 1 or None in texts:
            print('not written, compilers differ: ' + name)
            skipped += 1
            continue
        with open(err_file, 'w', encoding='utf-8') as f:
            f.write(texts.pop())
        written += 1
    print('wrote %d .err files, skipped %d' % (written, skipped))
    return 1 if skipped else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
