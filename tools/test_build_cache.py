"""Tests for the whole-build cache of `motl.py build` (DECISIONS v0.6,
incremental builds; SPEC.md section 14.1).

    python3 -I tools/test_build_cache.py

A second build of an unchanged program must skip clang and leave the same
program. A changed source, a changed program file and a debug build must
each build again. It takes about two seconds (`make check-steps`).
"""
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motl  # noqa: E402

PROGRAM = '''function main
 print_i64(value: add(2, multiply(3, 4)));
 print(text: "\\n");
end function
'''


def build(path, debug=False):
    result = motl.build(path, debug=debug)
    assert result['ok'], result['error']
    return result


def output(exe):
    return subprocess.run([exe], capture_output=True, text=True, check=True).stdout


def main():
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, 'sum.motl')
        with open(path, 'w', encoding='utf-8') as f:
            f.write(PROGRAM)
        first = build(path)
        assert not first['cached'], 'a first build ran clang'
        assert output(first['exe']) == '14\n'
        again = build(path)
        assert again['cached'], 'an unchanged program skipped clang'
        assert output(again['exe']) == '14\n'

        with open(path, 'w', encoding='utf-8') as f:
            f.write(PROGRAM.replace('3, 4', '3, 5'))
        changed = build(path)
        assert not changed['cached'], 'a changed source built again'
        assert output(changed['exe']) == '17\n'

        with open(changed['exe'], 'ab') as f:
            f.write(b'\0')
        tampered = build(path)
        assert not tampered['cached'], 'a changed program file built again'
        assert output(tampered['exe']) == '17\n'

        debug = build(path, debug=True)
        assert not debug['cached'], 'a debug build is its own program'
        assert build(path, debug=True)['cached']
        assert build(path)['cached'], 'the release build was left alone'
    print('build cache: all passed')


if __name__ == '__main__':
    main()
