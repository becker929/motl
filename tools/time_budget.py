#!/usr/bin/env python3
"""Hold each test tier to a time budget (rust/README.md, "When it gets slow").

    python3 -I tools/time_budget.py NAME SECONDS COMMAND...   # make check and make test-long run this
    python3 -I tools/time_budget.py --report                  # the last run's steps, and past runs

It runs COMMAND, a make of the tier's steps, and times it. A tier that
passes but runs over its budget fails, and names its slowest steps. So
slowness gets found when it appears, not once it is everywhere.

Steps are timed one by one: COMMAND passes this file as make's SHELL,
and it runs each recipe line with /bin/sh. A run that started with a clean
Rust build (tools/rust_target.py) is logged, but not held to the budget.
Runs and steps are logged in build/timings/.
"""
import os
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGS = os.path.join(ROOT, 'build', 'timings')
HISTORY = os.path.join(LOGS, 'history.tsv')
STAMP = os.path.join(ROOT, 'rust', 'target', '.motl-toolchain')
SLOWEST = 5


def step(command):
    """make's SHELL: run one recipe line, and log how long it took."""
    start = time.monotonic()
    try:
        status = subprocess.call(['/bin/sh', '-c', command])
    except KeyboardInterrupt:
        status = 130
    log = os.environ.get('MOTL_STEP_LOG')
    if log:
        line = ' '.join(command.split())
        with open(log, 'a') as f:
            f.write('%.2f\t%s\t%s\n' % (time.monotonic() - start, os.environ.get('MAKELEVEL', '0'), line))
    return status


def read_steps(path):
    """(seconds, depth, command) for each step, depth 0 for the tier's own."""
    rows = []
    if os.path.exists(path):
        for line in open(path):
            seconds, level, command = line.rstrip('\n').split('\t', 2)
            rows.append((float(seconds), int(level), command))
    top = min((r[1] for r in rows), default=0)
    return [(s, level - top, c) for s, level, c in rows]


def show_steps(rows, limit=None):
    for seconds, depth, command in sorted(rows, key=lambda r: -r[0])[:limit]:
        inside = ' (inside another step)' if depth else ''
        print('  %6.1f s  %s%s' % (seconds, command[:100], inside))


def commit():
    out = subprocess.run(['git', 'rev-parse', '--short', 'HEAD'], cwd=ROOT, capture_output=True, text=True)
    return out.stdout.strip() or '?'


def dry_run():
    """make -n: the steps are printed, not run, so there is nothing to time."""
    flags = os.environ.get('MAKEFLAGS', '').split()
    return bool(flags) and not flags[0].startswith('-') and 'n' in flags[0]


def run(name, budget, command):
    if dry_run():
        return subprocess.call(command)
    os.makedirs(LOGS, exist_ok=True)
    steps = os.path.join(LOGS, name + '.steps.tsv')
    open(steps, 'w').close()
    started = time.time()
    status = subprocess.call(command, env=dict(os.environ, MOTL_STEP_LOG=steps))
    seconds = time.time() - started
    if status != 0:
        return status
    fresh = os.path.exists(STAMP) and os.path.getmtime(STAMP) >= started
    with open(HISTORY, 'a') as f:
        f.write('%s\t%s\t%.1f\t%d\t%s\t%s\n' % (time.strftime('%Y-%m-%d %H:%M'), name, seconds, budget, commit(),
                                              'clean build' if fresh else ''))
    if seconds <= budget:
        print('%s: %.0f s of its %d s budget' % (name, seconds, budget))
        return 0
    if fresh:
        print('%s: %.0f s, over its %d s budget, but it began with a clean Rust build. Not held to it.'
              % (name, seconds, budget))
        return 0
    print('%s passed, but took %.0f s: over its %d s budget. The slowest steps:' % (name, seconds, budget))
    show_steps(read_steps(steps), SLOWEST)
    print('Find what grew and speed it up: rust/README.md, "When it gets slow".')
    print('Raise the budget in the Makefile only with the reason in the commit message.')
    return 1


def report():
    for name in ('check', 'test-long'):
        rows = read_steps(os.path.join(LOGS, name + '.steps.tsv'))
        if rows:
            print('%s, last run, slowest first:' % name)
            show_steps(rows)
    if os.path.exists(HISTORY):
        print('Past runs (when, tier, seconds, budget, commit):')
        for line in open(HISTORY).readlines()[-20:]:
            print('  ' + line.rstrip('\n').replace('\t', '  '))


def main(argv):
    if len(argv) == 2 and argv[0] == '-c':
        return step(argv[1])
    if argv == ['--report']:
        report()
        return 0
    if len(argv) < 3:
        print(__doc__)
        return 2
    return run(argv[0], int(argv[1]), argv[2:])


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
