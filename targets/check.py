"""Check a target program against its fixtures.

    python3 -I targets/check.py NAME PACKAGE_DIR [--compiler rust|c|ocaml|all]
    python3 -I targets/check.py all WORKSPACE_DIR [--compiler rust|c|ocaml|all]

NAME is parser, graph_search, game_loop, mp3_to_wav or http_server.
PACKAGE_DIR is your MotL package for it (with motl.toml). The checker
builds it with the driver, copies the fixtures into a fresh directory, runs
the program there, and compares what it did with what the README asks for.

`all` checks each target that has a package of its name in WORKSPACE_DIR.
Both forms use the Rust compiler unless --compiler names another, or `all`
for all three, one after another. The IDE's Check targets button runs it on the workspace.
"""
import math
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
PORT = 8089  # targets/http_server/README.md
sys.path.insert(0, os.path.join(os.path.dirname(HERE), 'tools'))
import motl  # noqa: E402
import motlkit  # noqa: E402


def fixtures(name, work):
    src = os.path.join(HERE, name, 'fixtures')
    for f in os.listdir(src):
        if not f.endswith(('.expected', '.reference.wav')):
            p = os.path.join(src, f)
            (shutil.copytree if os.path.isdir(p) else shutil.copy)(p, os.path.join(work, f))


def compare_text(got, want):
    if got == want:
        print('PASS: the output matches exactly.')
        return 0
    g, w = got.split('\n'), want.split('\n')
    for i, (a, b) in enumerate(zip(g, w), 1):
        if a != b:
            print('FAIL at output line %d:\n  got:  %r\n  want: %r' % (i, a, b))
            return 1
    print('FAIL: the output has %d lines, the expected output %d.' % (len(g), len(w)))
    return 1


def run_text(name, exe, work, min_seconds=0.0):
    start = time.monotonic()
    p = subprocess.run([exe], cwd=work, capture_output=True, timeout=120)
    took = time.monotonic() - start
    if p.returncode != 0:
        print('FAIL: the program exited with status %d.\n%s' % (p.returncode, p.stderr.decode('utf-8', 'replace')))
        return 1
    want = open(os.path.join(HERE, name, 'fixtures', 'output.expected'), encoding='utf-8').read()
    status = compare_text(p.stdout.decode('utf-8', 'replace'), want)
    if status == 0 and took < min_seconds:
        print('FAIL: it took %.2f s; frames must be paced, so it should take at least %.1f s.' % (took, min_seconds))
        return 1
    return status


def read_wav(path):
    with wave.open(path, 'rb') as w:
        if w.getsampwidth() != 2:
            raise ValueError('%s is not 16-bit' % path)
        frames = w.readframes(w.getnframes())
        n = len(frames) // 2
        return w.getnchannels(), w.getframerate(), struct.unpack('<%dh' % n, frames)


def check_mp3(exe, work):
    p = subprocess.run([exe], cwd=work, capture_output=True, timeout=300)
    if p.returncode != 0:
        print('FAIL: the program exited with status %d.\n%s' % (p.returncode, p.stderr.decode('utf-8', 'replace')))
        return 1
    status = 0
    for stem in ('stereo_44k', 'mono_48k'):
        out = os.path.join(work, stem + '.wav')
        ref = os.path.join(HERE, 'mp3_to_wav', 'fixtures', stem + '.reference.wav')
        if not os.path.exists(out):
            print('FAIL %s: no %s.wav was written.' % (stem, stem))
            status = 1
            continue
        try:
            ch, rate, got = read_wav(out)
        except (wave.Error, ValueError, EOFError) as e:
            print('FAIL %s: %s.wav is not a valid 16-bit PCM WAV file: %s' % (stem, stem, e))
            status = 1
            continue
        rch, rrate, want = read_wav(ref)
        if (ch, rate) != (rch, rrate):
            print('FAIL %s: %d channels at %d Hz, expected %d at %d Hz.' % (stem, ch, rate, rch, rrate))
            status = 1
            continue
        # Decoders may differ in how many leading samples they keep; find the
        # alignment, within one frame, where the two agree best.
        best = None
        for shift in range(-1152, 1153):
            a0 = max(0, shift) * ch
            b0 = max(0, -shift) * ch
            n = min(len(got) - a0, len(want) - b0)
            if n < len(want) // 2:
                continue
            step = max(1, n // 4000)
            err = sum((got[a0 + i] - want[b0 + i]) ** 2 for i in range(0, n, step))
            if best is None or err < best[0]:
                best = (err, shift, a0, b0, n)
        if best is None:
            print('FAIL %s: the output is far shorter than the reference.' % stem)
            status = 1
            continue
        _, shift, a0, b0, n = best
        diffs = [abs(got[a0 + i] - want[b0 + i]) for i in range(n)]
        rms = math.sqrt(sum(d * d for d in diffs) / n)
        worst = max(diffs)
        verdict = rms <= 2.0 and worst <= 64
        print('%s %s: aligned at %+d samples; RMS difference %.3f, largest %d (limits: 2.0 and 64).' % (
            'PASS' if verdict else 'FAIL', stem, shift, rms, worst))
        status |= 0 if verdict else 1
    return status


def http_request(raw, timeout=5):
    s = socket.create_connection(('127.0.0.1', PORT), timeout=timeout)
    s.sendall(raw)
    s.shutdown(socket.SHUT_WR)
    data = b''
    while True:
        chunk = s.recv(65536)
        if not chunk:
            break
        data += chunk
    s.close()
    return data


def check_http(exe, work):
    # Made here, not stored: a copied fixture would follow the link.
    os.symlink('../secret.txt', os.path.join(work, 'www', 'escape.txt'))
    proc = subprocess.Popen([exe], cwd=work, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        for _ in range(50):
            try:
                socket.create_connection(('127.0.0.1', PORT), timeout=0.2).close()
                break
            except OSError:
                time.sleep(0.1)
        else:
            print('FAIL: nothing is listening on 127.0.0.1:%d.' % PORT)
            return 1
        index = open(os.path.join(work, 'www', 'index.html'), 'rb').read()
        logo = open(os.path.join(work, 'www', 'logo.png'), 'rb').read()
        notes = open(os.path.join(work, 'www', 'docs', 'notes.txt'), 'rb').read()

        def ok(kind, body):
            return b'HTTP/1.0 200 OK\r\nContent-Type: ' + kind + b'\r\nContent-Length: ' + str(len(body)).encode() + b'\r\n\r\n' + body

        def err(code, reason):
            body = ('%d %s\n' % (code, reason)).encode()
            return ('HTTP/1.0 %d %s\r\nContent-Type: text/plain\r\nContent-Length: %d\r\n\r\n' % (code, reason, len(body))).encode() + body

        cases = [
            ('the index', b'GET / HTTP/1.0\r\n\r\n', ok(b'text/html', index)),
            ('a file by name', b'GET /index.html HTTP/1.0\r\nHost: x\r\n\r\n', ok(b'text/html', index)),
            ('a binary file', b'GET /logo.png HTTP/1.0\r\n\r\n', ok(b'image/png', logo)),
            ('a file in a folder', b'GET /docs/notes.txt HTTP/1.0\r\n\r\n', ok(b'text/plain', notes)),
            ('HTTP/1.1 is answered as 1.0', b'GET /docs/notes.txt HTTP/1.1\r\nHost: x\r\n\r\n', ok(b'text/plain', notes)),
            ('a missing file', b'GET /nope.html HTTP/1.0\r\n\r\n', err(404, 'Not Found')),
            ('a folder', b'GET /docs HTTP/1.0\r\n\r\n', err(404, 'Not Found')),
            ('a path in the wrong case', b'GET /INDEX.HTML HTTP/1.0\r\n\r\n', err(404, 'Not Found')),
            ('an empty name in a path', b'GET /docs//notes.txt HTTP/1.0\r\n\r\n', err(404, 'Not Found')),
            ('a symbolic link out of www', b'GET /escape.txt HTTP/1.0\r\n\r\n', err(404, 'Not Found')),
            ('escaping the folder', b'GET /../secret.txt HTTP/1.0\r\n\r\n', err(400, 'Bad Request')),
            ('.. hidden in a path', b'GET /docs/../../secret.txt HTTP/1.0\r\n\r\n', err(400, 'Bad Request')),
            ('another method', b'POST / HTTP/1.0\r\n\r\n', err(405, 'Method Not Allowed')),
            ('a broken request line', b'GARBAGE\r\n\r\n', err(400, 'Bad Request')),
            ('a path without a slash', b'GET index.html HTTP/1.0\r\n\r\n', err(400, 'Bad Request')),
            ('a request over 4096 bytes', b'GET /' + b'a' * 5000 + b' HTTP/1.0\r\n\r\n', err(400, 'Bad Request')),
            ('the index again', b'GET / HTTP/1.0\r\n\r\n', ok(b'text/html', index)),
        ]
        status = 0
        for name, req, want in cases:
            try:
                got = http_request(req)
            except OSError as e:
                print('FAIL %s: %s' % (name, e))
                status = 1
                continue
            if got == want:
                print('PASS %s' % name)
            else:
                print('FAIL %s:\n  got:  %r\n  want: %r' % (name, got[:200], want[:200]))
                status = 1
        # A client that connects and says nothing must not block the server forever.
        idle = socket.create_connection(('127.0.0.1', PORT))
        start = time.monotonic()
        try:
            got = http_request(b'GET / HTTP/1.0\r\n\r\n', timeout=15)
            took = time.monotonic() - start
            good = got == ok(b'text/html', index) and took < 12
            print('%s a silent client is dropped after its timeout (%.1f s)' % ('PASS' if good else 'FAIL', took))
            status |= 0 if good else 1
        except OSError as e:
            print('FAIL a silent client blocked the server: %s' % e)
            status = 1
        idle.close()
        if proc.poll() is not None:
            print('FAIL: the server exited (status %d).' % proc.returncode)
            status = 1
        return status
    finally:
        proc.kill()
        proc.wait()


TARGETS = ('parser', 'graph_search', 'game_loop', 'mp3_to_wav', 'http_server')


def check_all(workspace, compilers):
    found = [n for n in TARGETS if os.path.exists(os.path.join(workspace, n, 'motl.toml'))]
    if not found:
        print('No target packages in %s. Make a program package named after a target, like http_server.' % workspace)
        return 1
    status = 0
    for name in found:
        status |= check_package(name, os.path.join(workspace, name), compilers)
    return status


def check_package(name, pkg, compilers):
    status = 0
    for compiler in compilers:
        print('== %s (%s compiler)' % (name, compiler))
        sys.stdout.flush()
        r = motl.build(pkg, compiler, 'build')
        if not r['ok']:
            print(r['error'].rstrip('\n'))
            print('FAIL: the build failed.')
            status = 1
            continue
        status |= check_one(name, r['exe'])
        sys.stdout.flush()
    return status


def main(argv):
    compiler = None
    if '--compiler' in argv:
        i = argv.index('--compiler')
        if i + 1 >= len(argv):
            sys.stderr.write(__doc__)
            return 2
        compiler = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
    if compiler not in (None, 'all') and compiler not in motlkit.ORDER:
        sys.stderr.write('Unknown compiler %r. Use rust, c, ocaml or all.\n' % compiler)
        return 2
    compilers = motlkit.ORDER if compiler == 'all' else [compiler or motlkit.DEFAULT]
    if len(argv) == 2 and argv[0] == 'all':
        return check_all(os.path.abspath(argv[1]), compilers)
    if len(argv) != 2 or argv[0] not in TARGETS:
        sys.stderr.write(__doc__)
        return 2
    name, pkg = argv
    return check_package(name, os.path.abspath(pkg), compilers)


def check_one(name, exe):
    with tempfile.TemporaryDirectory() as work:
        fixtures(name, work)
        if name == 'mp3_to_wav':
            return check_mp3(exe, work)
        if name == 'http_server':
            return check_http(exe, work)
        return run_text(name, exe, work, 2.0 if name == 'game_loop' else 0.0)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
