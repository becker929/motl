"""Tests for `motl.py profile` (tools/profiler.py; SPEC.md section 15.3).

    python3 -I tools/test_profile.py

A package whose time goes almost all to one loop line of one function,
`churn.stir`, must be reported with that function and that line at the
top, by self time. The profile build must sit beside the normal one and
differ from it only as section 15.3 says, and --seconds must stop a
program that would run for minutes. It takes about five seconds, and needs
macOS in Developer Mode, as the profiler does (`make profile-test`).
"""
import os
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motl  # noqa: E402
import motlkit  # noqa: E402
import profiler  # noqa: E402

MOTL = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'motl.py')

FILES = {
    'motl.toml': 'name = "churn"\nkind = "program"\nstack_budget = 262144\nlexicons = []\n',
    'glossary.txt': 'churn: mix bits until they look random\nstir: mix bits once more\nwarm: spend a little time\n',
    'src/churn.motl': '''public function stir takes view start: u64, view rounds: u64 returns u64
 mutable value: u64 = start;
 for index in 0 until rounds do
  set value to bit_exclusive_or(wrap_multiply(value, 6364136223846793005), shift_right(index, 3));
 end for
 return value;
end function
''',
    # With any argument, stir runs for minutes, to be stopped by --seconds.
    'src/main.motl': '''use churn;

function warm takes view start: u64, view rounds: u64 returns u64
 mutable total: u64 = start;
 for index in 0 until rounds do
  set total to wrap_add(shift_right(total, 1), multiply(index, 3));
 end for
 return total;
end function

function main
 mutable rounds: u64 = 600000000;
 if greater(argument_count(), 0) then
  set rounds to 1000000000000;
 end if
 let first: u64 = warm(start: argument_count(), rounds: 30000000);
 print_u64(value: churn.stir(start: first, rounds));
 print(text: "\\n");
end function
''',
}
HOT_LINE = FILES['src/churn.motl'].split('\n').index(
    '  set value to bit_exclusive_or(wrap_multiply(value, 6364136223846793005), shift_right(index, 3));') + 1


def write_package(root):
    pkg = os.path.join(root, 'churn')
    for rel, text in FILES.items():
        path = os.path.join(pkg, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, 'w', encoding='utf-8') as f:
            f.write(text)
    return pkg


def text_section(obj):
    """The machine code of an object file, as otool prints it."""
    out = subprocess.run(['otool', '-t', obj], capture_output=True, text=True, check=True).stdout
    return out.split('\n', 1)[1]


def main():
    if sys.platform != 'darwin':
        print('skipped: the profiler samples with Mach calls, so it runs on macOS only')
        return 0
    failures = []

    def check(ok, what):
        if not ok:
            failures.append(what)
            print('FAIL ' + what)

    with tempfile.TemporaryDirectory() as root:
        pkg = write_package(root)
        out = os.path.join(root, 'out.txt')

        # The hot function and line come first.
        with open(out, 'w') as f:
            b, r, prof, report = profiler.profile(pkg, stdout=f)
        if r is None:
            print('FAIL the profile build: ' + b['error'])
            return 1
        check(not r.error, 'the sampler starts: ' + r.error)
        check(r.status == 0, 'the program exits 0, not %s' % r.status)
        check(re.fullmatch(r'[0-9]+\n', open(out).read()) is not None, 'the program prints its number')
        check(prof.samples >= 100, 'at least 100 samples, not %d' % prof.samples)
        top_fn = prof.self_fn.most_common(1)[0] if prof.samples else ('', 0)
        check(top_fn[0] == 'churn.stir', 'churn.stir has the most self time, not %s' % top_fn[0])
        check(top_fn[1] > 0.6 * prof.samples, 'churn.stir has over 60%% of the samples: %d of %d' % (
            top_fn[1], prof.samples))
        top_line = prof.self_line.most_common(1)[0][0] if prof.samples else ('', 0, '')
        check(motl_place(top_line, pkg) == ('src/churn.motl', HOT_LINE),
              'src/churn.motl:%d has the most self time, not %s' % (HOT_LINE, top_line[:2]))
        check(prof.total_fn['main.main'] >= 0.9 * prof.samples, 'main.main is on 90% of the stacks')
        check('main.warm' in prof.total_fn, 'main.warm is in the profile')
        check('src/churn.motl:%d' % HOT_LINE in report and 'churn.stir' in report, 'the report names both')
        check('set value to bit_exclusive_or' in report, "the report shows the hot line's text")

        # Beside the normal build, not over it; and without the sanitizers.
        normal = motl.build(pkg)
        check(normal['ok'] and os.path.exists(b['exe']) and normal['exe'] != b['exe'],
              'the profile build and the normal build are two programs')
        undefined = {e: subprocess.run(['nm', '-u', e], capture_output=True, text=True).stdout
                     for e in (normal['exe'], b['exe'])}
        check('asan' in undefined[normal['exe']] and 'asan' not in undefined[b['exe']],
              'only the normal build has the sanitizers')
        check(os.path.isdir(b['exe'] + '.dSYM'), 'the profile build has its dSYM')

        # PROFILE_LINES changes the line table, not the code.
        objs = []
        for extra in ([], motl.PROFILE_LINES):
            obj = os.path.join(root, 'lines%d.o' % len(objs))
            subprocess.run(['clang', *motl.flags(False, True), *extra, '-I', motlkit.RUNTIME, '-c', b['c'], '-o',
                            obj], check=True)
            objs.append(text_section(obj))
        check(objs[0] == objs[1], 'PROFILE_LINES leaves the machine code as it was')

        # --seconds stops a long run, through the command line.
        saved = os.path.join(root, 'report.txt')
        started = time.monotonic()
        p = subprocess.run([sys.executable, '-I', MOTL, 'profile', pkg, '--seconds', '0.5', '--report', saved, '--',
                            'longer'], capture_output=True, text=True)
        took = time.monotonic() - started
        check(p.returncode == 128 + 15, 'a stopped program ends with SIGTERM: %d %s' % (p.returncode, p.stderr))
        check(took < 15, 'the stopped run takes seconds, not %.1f' % took)
        text = open(saved).read() if os.path.exists(saved) else ''
        check('stopped after 0.5 s' in text, 'the report says it stopped the program')
        check(re.search(r'\n *[0-9.]+ +[0-9]+  churn\.stir\n', text.split('Total time')[0]) is not None and
              text.split('Self time by function')[1].split('\n')[2].endswith('churn.stir'),
              'the stopped run has churn.stir at the top too')

    print('%d failed' % len(failures) if failures else 'profile: all passed')
    return 1 if failures else 0


def motl_place(key, pkg):
    """(path under the package, line) of a self_line key."""
    path, line = key[0], key[1]
    return os.path.relpath(os.path.realpath(path), os.path.realpath(pkg)), line


if __name__ == '__main__':
    sys.exit(main())
