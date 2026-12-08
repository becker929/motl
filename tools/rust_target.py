"""Keep rust/target small (rust/README.md, "Builds").

    python3 -I tools/rust_target.py                  # make runs this before each Rust build
    python3 -I tools/rust_target.py --budget-mb 300  # a smaller budget
    python3 -I tools/rust_target.py --report         # what is in it, and why

Cargo never deletes old build files. A new toolchain builds everything
again beside the old files, and so does a changed build setting. So this
cleans rust/target when another toolchain built it, or when it holds more
than the budget. A clean build of the compiler takes about 15 seconds.
"""
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TARGET = os.path.join(ROOT, 'rust', 'target')
STAMP = os.path.join(TARGET, '.motl-toolchain')
MANIFEST = os.path.join(ROOT, 'rust', 'Cargo.toml')
BUDGET_MB = 500


def megabytes(path):
    """Disk used under path, as du counts it."""
    total = 0
    for top, dirs, files in os.walk(path):
        for name in dirs + files:
            try:
                total += os.lstat(os.path.join(top, name)).st_blocks * 512
            except OSError:
                pass
    return total // (1 << 20)


def toolchain():
    """`rustc -vV` as rustup resolves it in the repo: the pinned toolchain."""
    try:
        out = subprocess.run(['rustc', '-vV'], cwd=ROOT, capture_output=True, text=True, check=True)
    except (OSError, subprocess.CalledProcessError) as e:
        print('rust_target: cannot run rustc -vV: %s' % e, file=sys.stderr)
        return None
    return out.stdout


def release_of(version):
    for line in version.splitlines():
        if line.startswith('release: '):
            return line[len('release: '):]
    return '?'


def clean(why):
    print('rust/target: %s. Cleaning it; the next build starts fresh.' % why)
    if subprocess.run(['cargo', 'clean', '--quiet', '--manifest-path', MANIFEST], cwd=ROOT).returncode != 0:
        shutil.rmtree(TARGET, ignore_errors=True)


def report():
    if not os.path.isdir(TARGET):
        print('rust/target: not built')
        return
    print('%5d MB  rust/target' % megabytes(TARGET))
    for profile in sorted(os.listdir(TARGET)):
        path = os.path.join(TARGET, profile)
        if not os.path.isdir(path):
            continue
        incremental = os.path.join(path, 'incremental')
        line = '%5d MB    %s' % (megabytes(path), profile)
        if os.path.isdir(incremental):
            units = os.listdir(incremental)
            line += ' (incremental %d MB in %d crate dirs)' % (megabytes(incremental), len(units))
        print(line)
    if os.path.exists(STAMP):
        print('built by rustc %s' % release_of(open(STAMP).read()))


def main(argv):
    if '--report' in argv:
        report()
        return 0
    budget = BUDGET_MB
    if '--budget-mb' in argv:
        budget = int(argv[argv.index('--budget-mb') + 1])
    version = toolchain()
    if version is None:
        return 1
    if os.path.isdir(TARGET):
        built_by = open(STAMP).read() if os.path.exists(STAMP) else None
        size = megabytes(TARGET)
        if built_by != version:
            old = 'an unknown toolchain' if built_by is None else 'rustc ' + release_of(built_by)
            clean('built by %s, not rustc %s' % (old, release_of(version)))
            if built_by is not None and release_of(built_by) != release_of(version):
                print('rustup may still hold the old toolchain: rustup toolchain uninstall %s' % release_of(built_by))
        elif size > budget:
            clean('%d MB, over the %d MB budget' % (size, budget))
    # Written only when new, so its time marks the last clean (time_budget.py).
    if not os.path.exists(STAMP) or open(STAMP).read() != version:
        os.makedirs(TARGET, exist_ok=True)
        with open(STAMP, 'w') as f:
            f.write(version)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
