"""Check a target program against its fixtures.

    python3 -I targets/check.py NAME PACKAGE_DIR [--compiler rust|all]
    python3 -I targets/check.py all WORKSPACE_DIR [--compiler rust|all]

NAME is parser, graph_search, game_loop, mp3_to_wav, http_server,
wav_tools, render, effects, realtime, engine or song.
PACKAGE_DIR is your MotL package for it (with motl.toml). The checker
builds it with the driver, copies the fixtures into a fresh directory, runs
the program there, and compares what it did with what the README asks for.
A `stack_budget` more than four times the stack the program needs fails
too: a budget near the need still says how deep the program goes.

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
import engine  # noqa: E402
import motlkit  # noqa: E402
import polysynth  # noqa: E402
import song  # noqa: E402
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


def check_realtime(exe, work):
    """realtime: the commands that don't play, then three plays, each to a
    recording, so none makes a sound."""
    status = 0
    for args in polysynth.COMMANDS:
        line = 'realtime ' + ' '.join(args)
        want, want_status, want_channels = polysynth.expected(work, args)
        output = args[2] if len(args) == 3 and args[0] in ('render', 'play') else None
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
            if want_channels is None:
                after = open(path, 'rb').read() if os.path.exists(path) else None
                if after != before:
                    problems.append('%s was %s' % (output, 'changed' if before else 'written'))
            else:
                problems += same_effects(path, bs1770.Wav(2, polysynth.RATE, 'float', 32, want_channels), output)
        print('%s %s%s' % ('FAIL' if problems else 'PASS', line, ''.join('\n     ' + x for x in problems)))
        status |= 1 if problems else 0
    for check in (play_loaded, play_commands, play_midi):
        problems, line = check(exe, work)
        print('%s %s%s' % ('FAIL' if problems else 'PASS', line, ''.join('\n     ' + x for x in problems)))
        status |= 1 if problems else 0
        sys.stdout.flush()
    return status


def play(exe, work, score, output, typed=(), midi=None):
    """Runs `realtime play SCORE OUTPUT`, typing each (seconds, line) of
    typed at its time, and sending midi (lines for midi_send) to its
    virtual destination. (problems, printed, seconds it took, recording)."""
    start = time.monotonic()
    p = subprocess.Popen([exe, 'play', score, output], cwd=work, stdin=subprocess.PIPE if typed else subprocess.DEVNULL,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    sender = None
    if midi is not None:
        sender = subprocess.Popen([os.path.join(work, 'midi_send'), 'realtime'], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        sender.stdin.write(midi.encode())
        sender.stdin.close()
        sender.stdin = None
    try:
        for at, line in typed:
            time.sleep(max(0.0, start + at - time.monotonic()))
            p.stdin.write((line + '\n').encode())
            p.stdin.flush()
        if typed:
            p.stdin.close()
            p.stdin = None  # so communicate doesn't flush it
        out, err = p.communicate(timeout=30)
    except (subprocess.TimeoutExpired, BrokenPipeError):
        p.kill()
        out, err = p.communicate()
        return ['still running after 30 s, or stopped reading its input'], '', 0.0, None
    seconds = time.monotonic() - start
    problems = []
    if sender is not None:
        sent = sender.communicate(timeout=10)[0].decode('utf-8', 'replace')
        if not sent.startswith('sent '):
            problems.append('midi_send: %s' % sent.strip())
    printed = out.decode('utf-8', 'replace')
    if p.returncode != 0:
        problems.append('exit status %d, want 0; printed %r %s' % (p.returncode, printed, err.decode('utf-8', 'replace')[-300:]))
    path = os.path.join(work, output)
    recording = None
    if not problems:
        try:
            recording = bs1770.read_wav(path)
            if (recording.channels, recording.rate, recording.kind, recording.bits) != (2, polysynth.RATE, 'float', 32):
                problems.append('%s is not 48000 Hz stereo 32-bit float' % output)
        except (OSError, bs1770.WavError) as e:
            problems.append("can't read %s: %s" % (output, e))
    return problems, printed, seconds, recording


def peak(recording, start, end):
    """The loudest sample of both channels between two times in seconds."""
    a, b = int(start * polysynth.RATE), int(end * polysynth.RATE)
    return max(max((abs(x) for x in c[a:b]), default=0.0) for c in recording.samples)


def play_loaded(exe, work):
    """With nothing typed and no MIDI, play writes what render writes, in
    real time, with no late blocks, while every core is kept busy."""
    line = 'realtime play long.txt long_play.wav, every core busy: the same as render, no late blocks'
    r = subprocess.run([exe, 'render', 'long.txt', 'long_render.wav'], cwd=work, capture_output=True, timeout=60)
    if r.returncode != 0:
        return ['realtime render long.txt long_render.wav: exit status %d' % r.returncode], line
    hogs = [subprocess.Popen([sys.executable, '-I', '-c', 'while True: pass']) for _ in range(os.cpu_count() or 4)]
    try:
        problems, printed, seconds, _ = play(exe, work, 'long.txt', 'long_play.wav')
    finally:
        for h in hogs:
            h.kill()
            h.wait()
    if problems:
        return problems, line
    if printed != 'late blocks: 0\n':
        problems.append('printed %r, want %r' % (printed, 'late blocks: 0\n'))
    if seconds < 7.6:
        problems.append('took %.2f s to play 8 s' % seconds)
    a = open(os.path.join(work, 'long_render.wav'), 'rb').read()
    b = open(os.path.join(work, 'long_play.wav'), 'rb').read()
    if a != b:
        first = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]), min(len(a), len(b)))
        problems.append('long_play.wav (%d bytes) differs from long_render.wav (%d bytes) from byte %d' % (len(b), len(a), first))
    return problems, line


def play_commands(exe, work):
    """level, a bad command, volume and quit, typed while long.txt plays."""
    line = 'realtime play long.txt typed.wav, typing level, hello, volume -100, level, level, quit'
    typed = [(0.5, 'level'), (0.8, 'hello'), (1.0, 'volume -100'), (1.5, 'level'), (2.0, 'level'), (2.5, 'quit')]
    problems, printed, seconds, rec = play(exe, work, 'long.txt', 'typed.wav', typed)
    if problems:
        return problems, line
    lines = printed.split('\n')
    m = [re.fullmatch(r'level (-?[0-9]+|silent)', x) for x in lines[:5]]
    if len(lines) != 6 or not all(m[:1] + m[2:4]) or lines[1] != 'bad command' or lines[4:] != ['late blocks: 0', '']:
        return ['printed %r; want a level, bad command, two levels, and late blocks: 0' % printed], line
    first, last = m[0].group(1), m[3].group(1)
    if first == 'silent' or not -30 <= int(first) <= 0:
        problems.append('the first level is %s; the score is about -13 dB then' % first)
    if last != 'silent' and int(last) > -90:
        problems.append('the last level is %s, after volume -100' % last)
    frames = rec.frames()
    if not 2.3 <= frames / polysynth.RATE <= 3.2:
        problems.append('typed.wav is %.2f s long; quit was typed at 2.5 s' % (frames / polysynth.RATE))
    rendered = bs1770.read_wav(os.path.join(work, 'long_render.wav')) if os.path.exists(os.path.join(work, 'long_render.wav')) else None
    if rendered:
        early = int(0.8 * polysynth.RATE)
        if any(rec.samples[c][:early] != rendered.samples[c][:early] for c in (0, 1)):
            problems.append("typed.wav's first 0.8 s differ from long_render.wav's")
    loud = peak(rec, 1.3, frames / polysynth.RATE)
    if loud > 0.0001:
        problems.append('after volume -100, the loudest sample is %.6f' % loud)
    return problems, line


MIDI_SENT = '200 176 74 0\n300 144 69 100\n800 128 69 0\n1500 176 74 127\n1600 144 69 100\n2300 144 69 0\n'


def play_midi(exe, work):
    """Notes and control 74 sent to the virtual destination `realtime`."""
    line = 'realtime play quiet.txt midi.wav, sending control 74 and two notes to the destination realtime'
    helper = os.path.join(HERE, 'realtime', 'midi_send.c')
    c = subprocess.run(['clang', '-O1', helper, '-framework', 'CoreMIDI', '-framework', 'CoreFoundation', '-o',
                        os.path.join(work, 'midi_send')], capture_output=True, text=True)
    if c.returncode != 0:
        return ["can't build midi_send: " + c.stderr[-300:]], line
    problems, printed, seconds, rec = play(exe, work, 'quiet.txt', 'midi.wav', midi=MIDI_SENT)
    if problems:
        return problems, line
    if printed != 'late blocks: 0\n':
        problems.append('printed %r, want %r' % (printed, 'late blocks: 0\n'))
    left = rec.samples[0]
    onset = next((i for i in range(rec.frames()) if left[i] != 0.0 or rec.samples[1][i] != 0.0), None)
    if onset is None:
        return problems + ['midi.wav is silent: the notes sent to realtime never sounded'], line
    t = onset / polysynth.RATE
    if t > 0.6:
        return problems + ['the first note sounds at %.2f s; it was sent about 0.3 s after the destination appeared' % t], line
    # The first note, at a cutoff of 20 Hz, is far quieter than the second, at 6000 Hz.
    closed, opened = peak(rec, t + 0.1, t + 0.45), peak(rec, t + 1.4, t + 1.95)
    if opened < 0.01:
        problems.append('the second note is too quiet: its loudest sample is %.4f' % opened)
    elif closed > 0.1 * opened:
        problems.append('control 74 did nothing: the note at a cutoff of 20 Hz peaks at %.4f, at 6000 Hz %.4f' % (closed, opened))
    # Its pitch: key 69 is 440 Hz, a period of about 109 frames.
    a = int((t + 1.5) * polysynth.RATE)
    x = left[a:a + 4096]
    if len(x) == 4096 and opened >= 0.01:
        lag = max(range(90, 131), key=lambda k: sum(x[i] * x[i + k] for i in range(4096 - k)))
        if not 107 <= lag <= 111:
            problems.append('key 69 repeats every %d frames, want about 109 (440 Hz)' % lag)
    # A note on with velocity 0 ends it, and it fades rather than stopping.
    fading, faded = peak(rec, t + 2.02, t + 2.08), peak(rec, t + 2.9, t + 3.2)
    if opened >= 0.01 and fading < 0.5 * opened:
        problems.append('the note stops at once (%.4f just after its end, %.4f before)' % (fading, opened))
    if opened >= 0.01 and faded > 0.25 * opened:
        problems.append('a note on with velocity 0 did not end the note (%.4f 0.9 s later, %.4f before)' % (faded, opened))
    return problems, line


def check_streaming(who='engine'):
    """engine.py streams the effects target's effects one frame at a time.
    Its results must be effects.py's, bit for bit, on every chain of the
    effects target that writes, or nothing the engine's checker compares
    can be trusted. For song.py, the same, and again with every effect
    worked out from its own numbers every 128 frames, as an automated one
    is, and every delay keeping 96000 frames, as one with its time
    automated does."""
    reference = song if who == 'song' else engine
    ways = [('streamed', lambda chain, w: reference.stream(chain, w))]
    if who == 'song':
        ways.append(('retuned every 128 frames', lambda chain, w: song.stream(chain, w, retune=True)))
    folder = os.path.join(HERE, 'effects', 'fixtures')
    status = 0
    pairs = []
    for args in effects.COMMANDS:  # the ones that write
        if len(args) == 3 and not os.path.exists(os.path.join(folder, args[2])) and tuple(args[:2]) not in pairs:
            pairs.append(tuple(args[:2]))
    for args in pairs:
        try:
            chain = effects.parse(open(os.path.join(folder, args[0]), encoding='utf-8').read())
            w = bs1770.read_wav(os.path.join(folder, args[1]))
        except (OSError, effects.ChainError, bs1770.WavError):
            continue
        if w.rate < 44100:
            continue
        whole = effects.run(chain, w)
        for way, run in ways:
            streamed = run(chain, w)
            problem = None
            for c, (a, b) in enumerate(zip(whole, streamed)):
                if struct.pack('<%dd' % len(a), *a) != struct.pack('<%dd' % len(b), *b):
                    n = next(i for i in range(len(a)) if struct.pack('<d', a[i]) != struct.pack('<d', b[i]))
                    problem = 'sample %d of channel %d is %r %s, %r whole' % (n, c, b[n], way, a[n])
                    break
            line = "%s.py's effects, %s, against effects.py's: %s on %s" % (who, way, args[0], args[1])
            print('%s %s%s' % ('FAIL' if problem else 'PASS', line, '\n     ' + problem if problem else ''))
            status |= 1 if problem else 0
    if status:
        print('FAIL: the reference itself is wrong. Fix targets/%s.py before trusting the checks below.' % who)
    return status


def files_in(work):
    """Every file under work, by its path from there, with its bytes."""
    found = {}
    for top, _, names in os.walk(work):
        for name in names:
            path = os.path.join(top, name)
            found[os.path.relpath(path, work)] = open(path, 'rb').read()
    return found


def check_engine(exe, work):
    """engine: the reference's own self-check, then every command, comparing
    what it prints, its exit status and every byte it writes. A command
    that fails must leave every file as it was, and one that works must
    write its outputs and nothing else."""
    status = check_streaming()
    for name, text in engine.GENERATED.items():
        with open(os.path.join(work, name), 'w') as f:
            f.write(text)
    return status | run_commands('engine', exe, work, engine.COMMANDS, engine.expected)


def check_song(exe, work):
    """song: the reference's own self-checks, then every command of its
    own, then every command of the engine's in a fresh copy of the
    engine's fixtures, wanting what engine.py says: every engine project
    renders to the same bytes under song. engine.py and song.py must agree
    on those commands but the ones song.ENGINE_CHANGES names, and the usage
    line, which names song."""
    status = check_streaming('song')
    for name, text in song.GENERATED.items():
        with open(os.path.join(work, name), 'w') as f:
            f.write(text)
    status |= run_commands('song', exe, work, song.COMMANDS, song.expected)
    with tempfile.TemporaryDirectory() as old:
        fixtures('engine', old)
        for name, text in engine.GENERATED.items():
            with open(os.path.join(old, name), 'w') as f:
                f.write(text)
        status |= run_commands("song (engine's)", exe, old, engine.COMMANDS, engine_under_song)
    return status


class WrongReference(Exception):
    """The reference disagrees with itself: nothing it says can be trusted."""


def engine_under_song(folder, args):
    """What `song ARGS` must do with an engine command: engine.py's result,
    and song.py's must be the same, but for the changes song makes on
    purpose. A difference is the reference's fault, reported as such."""
    want = engine.expected(folder, args)
    got = song.expected(folder, args)
    if tuple(args) in song.ENGINE_CHANGES:
        return got
    if want[0] == engine.USAGE + '\n':
        want = (song.USAGE + '\n',) + want[1:]
    if got != want:
        raise WrongReference('song.py does not do what engine.py does: it prints %r, exit status %d, and writes %s'
                             % (got[0], got[1], sorted(got[2] or [])))
    return want


def run_commands(name, exe, work, commands, expected):
    """Each command in work, against what expected(work, args) says it
    prints, its exit status and the files it writes."""
    status = 0
    for args in commands:
        line = name + ' ' + ' '.join(args)
        try:
            want, want_status, want_files = expected(work, args)
        except WrongReference as e:
            print('FAIL %s\n     %s\nFAIL: the reference itself is wrong.' % (line, e))
            status = 1
            continue
        before = files_in(work)
        try:
            p = subprocess.run([exe] + args, cwd=work, capture_output=True, timeout=120)
        except subprocess.TimeoutExpired:
            print('FAIL %s: still running after 120 s' % line)
            status = 1
            continue
        got = p.stdout.decode('utf-8', 'replace')
        problems = []
        if p.returncode != want_status:
            problems.append('exit status %d, want %d' % (p.returncode, want_status))
        if got != want:
            problems.append('printed %r, want %r' % (got, want))
        problems += engine_files(before, files_in(work), want_files or {})
        print('%s %s%s' % ('FAIL' if problems else 'PASS', line, ''.join('\n     ' + x for x in problems)))
        status |= 1 if problems else 0
        sys.stdout.flush()
    return status


def engine_files(before, after, want):
    """What a command did to the files: exactly the outputs in want, each
    byte for byte, and no other file written, changed or removed."""
    want = {os.path.normpath(k): v for k, v in want.items()}
    problems = []
    for path in sorted(set(before) | set(after)):
        if path in want:
            if path not in after:
                problems.append('%s was not written' % path)
            else:
                problems += same_bytes(path, after[path], want[path])
        elif path not in after:
            problems.append('%s was removed' % path)
        elif path not in before:
            problems.append('%s was written' % path)
        elif after[path] != before[path]:
            problems.append('%s was changed' % path)
    return problems


def same_bytes(name, got, want):
    """A WAV file the engine wrote against the reference's, byte for byte;
    a difference is reported as the first sample that differs."""
    if got == want:
        return []
    if got[:44] != want[:44] or len(got) != len(want):
        return ['%s starts %s and is %d bytes; want %s and %d bytes' % (
            name, got[:44].hex(' '), len(got), want[:44].hex(' '), len(want))]
    i = next(i for i in range(44, len(got), 4) if got[i:i + 4] != want[i:i + 4])
    k = (i - 44) // 4
    a, b = struct.unpack('<f', got[i:i + 4])[0], struct.unpack('<f', want[i:i + 4])[0]
    return ['%s: frame %d (%.4f s into the file), %s channel, is %r (%s), want %r (%s)' % (
        name, k // 2, k // 2 / engine.RATE, ('left', 'right')[k % 2], a, got[i:i + 4].hex(), b, want[i:i + 4].hex())]


TARGETS = ('parser', 'graph_search', 'game_loop', 'mp3_to_wav', 'http_server', 'wav_tools', 'render', 'effects', 'realtime',
           'engine', 'song')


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
        # a budget near the need (DECISIONS v0.13, "Loose stack budgets")
        loose = motl.loose_budget(pkg, r['stack'])
        if loose:
            print(loose.rstrip('\n'))
            print('FAIL: the stack budget is more than %d times what the program needs.' % motl.LOOSE)
            status = 1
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
        if name == 'realtime':
            return check_realtime(exe, work)
        if name == 'engine':
            return check_engine(exe, work)
        if name == 'song':
            return check_song(exe, work)
        return run_text(name, exe, work, 2.0 if name == 'game_loop' else 0.0)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
