"""Stage 6 of self-hosting (ROADMAP.md, epoch 2): the fixed point. The
compiler written in MotL compiles itself, and compiling itself twice gives
the same C, byte for byte.

    python3 -I tools/selfhost_fixed_point.py

The compiler is `motlnames` (selfhost/namer), whose `--c` prints the C of a
program as `motlc` writes it (stage 5). Three generations:

  0. motlnames built from the C that Rust's motlc writes for selfhost/namer.
  1. C1, the C motlnames 0 writes for selfhost/namer, built into
     motlnames 1 by clang, as tools/motl.py builds any program.
  2. C2, the C motlnames 1 writes for selfhost/namer.

The gate: C2 is C1, byte for byte. Both are also compared with Rust's C,
which stage 5 already makes them equal to. motlnames 1 then checks and
compiles the corpus as motlnames 0 does: every program of corpus/run is
compiled by both and the C compared.
"""
import os
import stat
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motl  # noqa: E402
import motlkit  # noqa: E402
import selfhost_names  # noqa: E402

ROOT = motlkit.ROOT
NAMER = os.path.join(ROOT, 'selfhost', 'namer')
WORK = os.path.join(NAMER, '.build', 'fixed-point')


def c_of(motlnames, target, testing=False):
    """The C motlnames writes for target, or exits with its error."""
    flag = '--c-test' if testing else '--c'
    done = subprocess.run([motlnames, flag, target], capture_output=True, cwd=ROOT)
    if done.returncode != 0:
        sys.stderr.write('%s %s %s failed with status %d:\n%s%s' % (
            motlnames, flag, target, done.returncode, done.stdout.decode('utf-8', 'replace')[:2000],
            done.stderr.decode('utf-8', 'replace')[:2000]))
        sys.exit(1)
    return done.stdout


def wrapper(motlnames, name):
    """A compiler tools/motl.py can run as it runs motlc: `NAME [build|test]
    INPUT -o OUT` writes the C motlnames prints for INPUT to OUT."""
    path = os.path.join(WORK, name)
    script = '''#!/bin/sh
mode=""
if [ "$1" = build ] || [ "$1" = test ]; then mode="$1"; shift; fi
input="$1"; out="$3"
flag=--c
if [ "$mode" = test ]; then flag=--c-test; fi
exec "%s" "$flag" "$input" > "$out"
''' % motlnames
    with open(path, 'w') as f:
        f.write(script)
    os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC | stat.S_IXGRP | stat.S_IXOTH)
    return path


def build_with(compiler_path, name, exe):
    """motlnames built by compiler_path into exe, as tools/motl.py builds."""
    motlkit.COMPILERS[name] = compiler_path
    result = motl.build(NAMER, compiler=name, exe=exe)
    if not result['ok']:
        sys.stderr.write('building motlnames with %s stopped at %s:\n%s\n' % (name, result['stage'],
                                                                             result['error'][:2000]))
        sys.exit(1)
    return exe


def first_difference(one, other):
    for index, (a, b) in enumerate(zip(one.split(b'\n'), other.split(b'\n'))):
        if a != b:
            return index + 1, a, b
    return None


def main(argv):
    # a whole compiler takes longer to compile than a program
    motlkit.TIMEOUT = 900
    os.makedirs(WORK, exist_ok=True)
    start = time.perf_counter()
    target = os.path.relpath(NAMER, ROOT)
    rust_c = os.path.join(WORK, 'rust.c')
    subprocess.run([motlkit.COMPILERS['rust'], 'build', target, '-o', rust_c], cwd=ROOT, check=True)
    rust = open(rust_c, 'rb').read()
    generation_0 = selfhost_names.build()
    c1 = c_of(generation_0, target)
    generation_1 = build_with(wrapper(generation_0, 'motlc-generation-0'), 'generation_0',
                              os.path.join(WORK, 'motlnames-1'))
    c2 = c_of(generation_1, target)
    print('C of selfhost/namer: Rust %d bytes, generation 1 %d bytes, generation 2 %d bytes'
          % (len(rust), len(c1), len(c2)))
    failed = False
    for name, one, other in (('C2 against C1', c2, c1), ('C1 against Rust', c1, rust)):
        if one == other:
            print('%s: the same, byte for byte' % name)
        else:
            failed = True
            line = first_difference(one, other)
            print('%s: differ%s' % (name, ' at line %d:\n  %r\n  %r' % line if line else ' in length'))
    # generation 1 compiles the corpus as generation 0 does
    programs = sorted(os.path.join('corpus', 'run', n) for n in os.listdir(os.path.join(ROOT, 'corpus', 'run'))
                      if n.endswith('.motl'))
    same = 0
    for program in programs:
        a = subprocess.run([generation_0, '--c', program], capture_output=True, cwd=ROOT)
        b = subprocess.run([generation_1, '--c', program], capture_output=True, cwd=ROOT)
        if (a.returncode, a.stdout) == (b.returncode, b.stdout):
            same += 1
        else:
            failed = True
            print('differs between generations 0 and 1: %s' % program)
    print('corpus/run: generations 0 and 1 write the same C for %d of %d programs' % (same, len(programs)))
    print('fixed point: %s (%.1f s)' % ('reached' if not failed else 'NOT reached', time.perf_counter() - start))
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
