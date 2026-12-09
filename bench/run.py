"""Time the render target in MotL against the same program written by hand
in C (bench/render.c), on one long score.

    python3 -I bench/run.py PACKAGE_DIR

PACKAGE_DIR is a MotL package for the render target. Both programs are
built with SPEC.md 14.1's flags (-O2 -ffp-contract=off) without the
sanitizers; the MotL program is also timed as `motl build` makes it, with
them. Each runs three times and the fastest counts. The renders must be
byte for byte the same.
"""
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RUNTIME = os.path.join(ROOT, 'runtime')
FLAGS = ['clang', '-std=c99', '-O2', '-ffp-contract=off', '-w']


def score():
    """64 bars at 48 kHz and 100 BPM (about 2:34): a kick on every beat, a
    hat on every step, a three-note pad every two bars."""
    lines = ['rate 48000', 'tempo 100', 'length 1024']
    for step in range(1024):
        if step % 4 == 0:
            lines.append('%d kick %d 120' % (step, 45 + step % 7))
        lines.append('%d hat %s %d' % (step, 'open' if step % 8 == 6 else 'closed', 60 + step % 50))
        if step % 32 == 0:
            for note in (57, 60, 64):
                lines.append('%d pad %d 32 70' % (step, note + step // 32 % 5))
    return '\n'.join(lines) + '\n'


def fastest(exe, work, name):
    best, out = None, os.path.join(work, name)
    for _ in range(3):
        if os.path.exists(out):
            os.remove(out)
        t = time.monotonic()
        p = subprocess.run([exe, 'score.txt', name], cwd=work, capture_output=True, text=True)
        took = time.monotonic() - t
        if p.returncode != 0:
            sys.exit('%s failed: %s' % (exe, p.stdout + p.stderr))
        best = took if best is None else min(best, took)
    return best, open(out, 'rb').read()


def main(argv):
    if len(argv) != 1:
        sys.exit(__doc__)
    pkg = os.path.abspath(argv[0])
    p = subprocess.run([sys.executable, '-I', os.path.join(ROOT, 'tools', 'motl.py'), 'build', pkg],
                       capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(p.stdout + p.stderr)
    sanitized = p.stdout.strip().splitlines()[-1]
    emitted = sanitized + '.c'
    with tempfile.TemporaryDirectory() as work:
        open(os.path.join(work, 'score.txt'), 'w').write(score())
        plain_c, plain_motl = os.path.join(work, 'render_c'), os.path.join(work, 'render_motl')
        subprocess.run(FLAGS + [os.path.join(HERE, 'render.c'), '-o', plain_c, '-lm'], check=True)
        subprocess.run(FLAGS + ['-I', RUNTIME, emitted, os.path.join(RUNTIME, 'motl_rt.c'), '-o', plain_motl, '-lm'],
                       check=True)
        c_time, c_out = fastest(plain_c, work, 'c.wav')
        rows = [('C, by hand', c_time)]
        for label, exe in (('MotL', plain_motl), ('MotL, with sanitizers', sanitized)):
            took, out = fastest(exe, work, 'motl.wav')
            if out != c_out:
                sys.exit('%s rendered different bytes from the C' % label)
            rows.append((label, took))
        frames = (len(c_out) - 44) // 4
        print('%d frames (%.0f s of audio), the same bytes from all three' % (frames, frames / 48000))
        for label, took in rows:
            print('%-22s %6.2f s  %5.2fx C  %4.0fx real time' % (label, took, took / c_time, frames / 48000 / took))


if __name__ == '__main__':
    main(sys.argv[1:])
