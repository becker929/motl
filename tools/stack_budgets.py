"""No loose stack budgets in the compiler in MotL (DECISIONS v0.13,
"Loose stack budgets").

    python3 -I tools/stack_budgets.py      # make check runs this

Each package of selfhost/ is built as the driver builds it: a program, or
a library's tests. A budget more than four times the stack its deepest
call path needs fails (MESSAGES.md, `stack_budget.loose`): a budget near
the need still says how deep the program goes, and a stack that grows
shows up as soon as it passes the budget. The need depends on the C
compiler, so this is a check of the project, not a rule of the language.
targets/check.py holds the target solutions to the same rule.

The builds run at once, one a package. An unchanged package builds
without clang (SPEC.md section 14.1), so most runs take a few seconds.
"""
import os
import sys
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motl  # noqa: E402
import motlkit  # noqa: E402

SELFHOST = os.path.join(motlkit.ROOT, 'selfhost')


def kind_of(package):
    """The kind line of a package's motl.toml: 'program' or 'library'."""
    with open(os.path.join(package, 'motl.toml'), encoding='utf-8') as f:
        for line in f:
            if line.startswith('kind = '):
                return line.split('"')[1]
    return 'program'


def measure(package):
    """(package, the need, or the build's error)."""
    mode = 'build' if kind_of(package) == 'program' else 'test'
    result = motl.build(package, mode=mode)
    if not result['ok']:
        return package, None, result['error']
    return package, result['stack'], ''


def main():
    packages = sorted(os.path.join(SELFHOST, name) for name in os.listdir(SELFHOST)
                      if os.path.exists(os.path.join(SELFHOST, name, 'motl.toml')))
    # the runtime's objects once, before the builds share them
    motl.runtime_build(False)
    with ThreadPoolExecutor(max_workers=len(packages)) as pool:
        results = list(pool.map(measure, packages))
    failed = 0
    for package, need, error in results:
        shown = os.path.relpath(package, motlkit.ROOT)
        if need is None:
            sys.stderr.write('%s did not build:\n%s\n' % (shown, error))
            failed += 1
            continue
        loose = motl.loose_budget(package, need)
        if loose:
            sys.stderr.write(loose.replace(package, shown))
            failed += 1
    if failed:
        return 1
    print('stack budgets: %d selfhost packages, each at most %d times its need' % (len(results), motl.LOOSE))
    return 0


if __name__ == '__main__':
    sys.exit(main())
