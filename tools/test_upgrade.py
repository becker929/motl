"""Tests for tools/upgrade.py: the v0.2 it writes compiles with the Rust
compiler, and v0.1 names that are v0.2 keywords are reported, not passed on.

    python3 -I tools/test_upgrade.py
"""
import contextlib
import io
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402
import upgrade  # noqa: E402

# Operations, built-ins with labels, own functions with labels, and shorthand.
PROGRAM ='''function step(count: u64, limit: u64): u64 {
    if greater(add(count, 1), limit) {
        return subtract(limit, 1);
    }
    return add(count, 1);
}

function main() {
    let count: u64 = 3;
    let next: u64 = step(count, 10);
    print_u64(next);
    if not(less(next, 4)) {
        exit(1);
    }
}
'''

KEYWORD_NAME = '''function find(haystack: []u8, from: u64): u64 {
    return add(from, length(haystack));
}
'''


def convert(src, work, name):
    path = os.path.join(work, name)
    with open(path, 'w', encoding='utf-8') as f:
        f.write(src)
    return path, upgrade.convert_file(path, write=False)[0]


def main():
    failures = []
    with tempfile.TemporaryDirectory() as work:
        path, text = convert(PROGRAM, work, 'program.motl')
        for want in ('greater(add(count, 1), limit)', 'subtract(limit, 1)', 'step(count, limit: 10)',
                     'print_u64(value: next)', 'not(less(next, 4))', 'exit(code: 1)'):
            if want not in text:
                failures.append('program: expected %r in\n%s' % (want, text))
        with open(path, 'w', encoding='utf-8') as f:
            f.write(text)
        ok, err = motlkit.compile_motl(motlkit.DEFAULT, path, os.path.join(work, 'program.c'))
        if not ok:
            failures.append('program: the upgraded text does not compile: %s\n%s' % (err[3] if err else '', text))

        path, _ = convert(KEYWORD_NAME, work, 'keyword.motl')
        found = upgrade.keyword_names(path)
        if [line.split(': ', 1)[0].rsplit(':', 2)[1:] for line in found] != [['1', '31'], ['2', '16']]:
            failures.append('keyword names: expected 1:31 and 2:16, got %r' % found)
        said = io.StringIO()
        with contextlib.redirect_stderr(said):
            status = upgrade.main([path])
        if status != 1 or said.getvalue().count('is a keyword in v0.2') != 2:
            failures.append('keyword names: upgrade.py should refuse the file and say why, got %d and %r'
                            % (status, said.getvalue()))
        if open(path, encoding='utf-8').read() != KEYWORD_NAME:
            failures.append('keyword names: upgrade.py changed a file it refused')
    for f in failures:
        print('FAIL ' + f)
    print('test_upgrade: %d failures' % len(failures))
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
