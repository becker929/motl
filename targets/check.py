"""Check a target program against its fixtures.

    python3 -I targets/check.py NAME PACKAGE_DIR [--compiler rust|all]
    python3 -I targets/check.py all WORKSPACE_DIR [--compiler rust|all]

NAME is parser, graph_search, game_loop, mp3_to_wav, http_server,
wav_tools, render or effects.
PACKAGE_DIR is your MotL package for it (with motl.toml). The checker
builds it with the driver, copies the fixtures into a fresh directory, runs
the program there, and compares what it did with what the README asks for.

`all` checks each target that has a package of its name in WORKSPACE_DIR.
Both forms use the Rust compiler unless --compiler names another, or `all`
for every compiler, one after another. The IDE's Check targets button runs it on the workspace.
"""
import math
import os
import re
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
sys.path.insert(0, HERE)
import bs1770  # noqa: E402
import motl  # noqa: E402
import effects  # noqa: E402
import motlkit  # noqa: E402
import synth  # noqa: E402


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


def same_output(got, want):
    """Whether wav_tools printed what the brief asks: the numbers within
    0.05 of the reference's (0.02 for a peak), everything else exactly."""
    number = r'(-?[0-9]+(?:\.[0-9]+)?)'
    shapes = (('loudness %s LUFS, peak %s dBFS\n' % (number, number), (0.05, 0.02)),
              ('gain %s dB(, limited|)\n' % number, (0.05, None)))
    for shape, tolerances in shapes:
        g, w = re.fullmatch(shape, got), re.fullmatch(shape, want)
        if g and w:
            for a, b, t in zip(g.groups(), w.groups(), tolerances):
                if (t is None and a != b) or (t is not None and abs(float(a) - float(b)) > t):
                    return False
            return True
    return got == want


def check_wav(exe, work):
    status = 0
    for args in bs1770.COMMANDS:
        line = 'wav_tools ' + ' '.join(args)
        want, want_status = bs1770.expected(work, args)
        output = args[2] if args[:1] == ['normalize'] and len(args) == 4 else None
        before = open(os.path.join(work, output), 'rb').read() if output and os.path.exists(os.path.join(work, output)) else None
        try:
            p = subprocess.run([exe] + args, cwd=work, capture_output=True, timeout=60)
        except subprocess.TimeoutExpired:
            print('FAIL %s: still running after 60 s' % line)
            status = 1
            continue
        got = p.stdout.decode('utf-8', 'replace')
        problems = []
        if p.returncode != want_status:
            problems.append('exit status %d, want %d' % (p.returncode, want_status))
        if not same_output(got, want):
            problems.append('printed %r, want %r' % (got, want))
        if output:
            problems += check_wav_output(work, args, output, before, want_status)
        print('%s %s%s' % ('FAIL' if problems else 'PASS', line, ''.join('\n     ' + x for x in problems)))
        status |= 1 if problems else 0
    return status


def check_wav_output(work, args, output, before, want_status):
    """What a normalize run left in OUTPUT: the gained samples, or nothing."""
    path = os.path.join(work, output)
    if want_status != 0:
        after = open(path, 'rb').read() if os.path.exists(path) else None
        return [] if after == before else ['%s was %s' % (output, 'changed' if before else 'written')]
    if not os.path.exists(path):
        return ['%s was not written' % output]
    source = bs1770.read_wav(os.path.join(work, args[1]))
    try:
        got = bs1770.read_wav(path)
    except bs1770.WavError as e:
        return ['%s: %s' % (output, e.kind)]
    gain, limited, want = bs1770.normalize(source, int(args[3]))
    shape = lambda w: (w.channels, w.rate, w.kind, w.bits, w.frames())  # noqa: E731
    if shape(got) != shape(want):
        return ['%s is (channels, rate, kind, bits, frames) %r, want %r' % (output, shape(got), shape(want))]
    # the plain header, and the data padded to even
    data = want.frames() * want.channels * want.bits // 8
    raw = open(path, 'rb').read()
    head = bs1770.header(want.channels, want.rate, want.kind, want.bits, data)
    if raw[:len(head)] != head:
        return ['%s: the header is %s, want %s' % (output, raw[:len(head)].hex(' '), head.hex(' '))]
    if len(raw) != len(head) + data + (data & 1) or raw[len(head) + data:] not in (b'', b'\x00'):
        return ['%s is %d bytes, want %d: the header, the data, and a zero byte if the data is odd' % (
            output, len(raw), len(head) + data + (data & 1))]
    # integers: exactly the reference's rounding, either neighbour only at a
    # tie; floats: within float rounding
    full = {16: 32768, 24: 8388608}.get(want.bits) if want.kind == 'int' else None
    for c in range(want.channels):
        for i, (a, b) in enumerate(zip(got.samples[c], want.samples[c])):
            if full:
                exact = b * full
                q = round(a * full)
                rounded = max(-full, min(full - 1, round(exact)))
                tie = abs(abs(exact - math.floor(exact)) - 0.5) < 1e-6
                good = q == rounded or (tie and abs(q - rounded) == 1)
            else:
                good = abs(a - b) <= 1e-6 * abs(b)
            if not good:
                return ['%s: sample %d of channel %d is %r, want %r' % (output, i, c, a, b)]
    problems = []
    loudness, peak = bs1770.integrated(got), bs1770.peak(got)
    if limited and abs(peak + 1.0) > 0.01:
        problems.append('%s peaks at %.3f dBFS, want -1.00' % (output, peak))
    if not limited and abs(loudness - int(args[3])) > 0.05:
        problems.append('%s measures %.3f LUFS, want %s' % (output, loudness, args[3]))
    return problems


def check_render(exe, work):
    status = 0
    for args in synth.COMMANDS:
        line = 'render ' + ' '.join(args)
        want, want_status, golden = synth.expected(work, args)
        output = args[1] if len(args) == 2 else None
        before = open(os.path.join(work, output), 'rb').read() if output and os.path.exists(os.path.join(work, output)) else None
        try:
            p = subprocess.run([exe] + args, cwd=work, capture_output=True, timeout=60)
        except subprocess.TimeoutExpired:
            print('FAIL %s: still running after 60 s' % line)
            status = 1
            continue
        got = p.stdout.decode('utf-8', 'replace')
        problems = []
        if p.returncode != want_status:
            problems.append('exit status %d, want %d' % (p.returncode, want_status))
        if got != want:
            problems.append('printed %r, want %r' % (got, want))
        if output:
            path = os.path.join(work, output)
            if golden is None:
                after = open(path, 'rb').read() if os.path.exists(path) else None
                if after != before:
                    problems.append('%s was %s' % (output, 'changed' if before else 'written'))
            else:
                problems += same_render(path, os.path.join(HERE, 'render', 'fixtures', golden), output)
        print('%s %s%s' % ('FAIL' if problems else 'PASS', line, ''.join('\n     ' + x for x in problems)))
        status |= 1 if problems else 0
    return status


def same_render(path, golden, output):
    """A render's file against the golden one: the same header, and every
    sample within 0.00001 (-100 dBFS)."""
    if not os.path.exists(path):
        return ['%s was not written' % output]
    want_raw, raw = open(golden, 'rb').read(), open(path, 'rb').read()
    if raw[:44] != want_raw[:44] or len(raw) != len(want_raw):
        return ['%s starts %s and is %d bytes; want %s and %d bytes' % (
            output, raw[:44].hex(' '), len(raw), want_raw[:44].hex(' '), len(want_raw))]
    count = (len(raw) - 44) // 4
    got, want = struct.unpack('<%df' % count, raw[44:]), struct.unpack('<%df' % count, want_raw[44:])
    rate = struct.unpack('<I', want_raw[24:28])[0]
    for i, (a, b) in enumerate(zip(got, want)):
        if not abs(a - b) <= 1e-5:
            return ['%s: sample %d (%.4f s) is %r, want %r' % (output, i, i / rate, a, b)]
    return []


def check_effects(exe, work):
    status = 0
    for args in effects.COMMANDS:
        line = 'effects ' + ' '.join(args)
        want, want_status, want_wav = effects.expected(work, args)
        output = args[2] if len(args) == 3 else None
        before = open(os.path.join(work, output), 'rb').read() if output and os.path.exists(os.path.join(work, output)) else None
        try:
            p = subprocess.run([exe] + args, cwd=work, capture_output=True, timeout=60)
        except subprocess.TimeoutExpired:
            print('FAIL %s: still running after 60 s' % line)
            status = 1
            continue
        got = p.stdout.decode('utf-8', 'replace')
        problems = []
        if p.returncode != want_status:
            problems.append('exit status %d, want %d' % (p.returncode, want_status))
        if got != want:
            problems.append('printed %r, want %r' % (got, want))
        if output:
            path = os.path.join(work, output)
            if want_wav is None:
                after = open(path, 'rb').read() if os.path.exists(path) else None
                if after != before:
                    problems.append('%s was %s' % (output, 'changed' if before else 'written'))
            else:
                problems += same_effects(path, want_wav, output)
        print('%s %s%s' % ('FAIL' if problems else 'PASS', line, ''.join('\n     ' + x for x in problems)))
        status |= 1 if problems else 0
    return status


def same_effects(path, want, output):
    """The processed file against the reference's samples: a plain float
    header, and every sample within 0.00001 (-100 dBFS)."""
    if not os.path.exists(path):
        return ['%s was not written' % output]
    raw = open(path, 'rb').read()
    data = want.frames() * want.channels * 4
    head = bs1770.header(want.channels, want.rate, 'float', 32, data)
    if raw[:len(head)] != head or len(raw) != len(head) + data:
        return ['%s starts %s and is %d bytes; want %s and %d bytes' % (
            output, raw[:len(head)].hex(' '), len(raw), head.hex(' '), len(head) + data)]
    got = struct.unpack('<%df' % (data // 4), raw[len(head):])
    for i, a in enumerate(got):
        b = want.samples[i % want.channels][i // want.channels]
        if not abs(a - b) <= 1e-5:
            return ['%s: sample %d of channel %d (%.4f s) is %r, want %r' % (
                output, i // want.channels, i % want.channels, i // want.channels / want.rate, a, b)]
    return []


TARGETS = ('parser', 'graph_search', 'game_loop', 'mp3_to_wav', 'http_server', 'wav_tools', 'render', 'effects')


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
        sys.stderr.write('Unknown compiler %r. Use rust or all.\n' % compiler)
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
        if name == 'wav_tools':
            return check_wav(exe, work)
        if name == 'render':
            return check_render(exe, work)
        if name == 'effects':
            return check_effects(exe, work)
        return run_text(name, exe, work, 2.0 if name == 'game_loop' else 0.0)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
