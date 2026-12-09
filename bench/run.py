"""Time a target in MotL against the same program written by hand in C
(bench/render.c, bench/effects.c, bench/realtime.c), on one long input.

    python3 -I bench/run.py render PACKAGE_DIR
    python3 -I bench/run.py effects PACKAGE_DIR
    python3 -I bench/run.py realtime PACKAGE_DIR

For realtime it times `realtime render`, with the audio runtime linked.

PACKAGE_DIR is a MotL package for that target. Both programs are built
with SPEC.md 14.1's flags (-O2 -ffp-contract=off) without the sanitizers;
the MotL program is also timed as `motl build` makes it, with them. Each
runs three times and the fastest counts. The outputs must be byte for
byte the same.
"""
import math
import os
import random
import struct
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RUNTIME = os.path.join(ROOT, 'runtime')
FLAGS = ['clang', '-std=c99', '-O2', '-ffp-contract=off', '-w']
AUDIO = [os.path.join(RUNTIME, 'motl_audio.c'), '-framework', 'AudioToolbox', '-framework', 'CoreAudio',
         '-framework', 'CoreMIDI', '-framework', 'CoreFoundation']
TARGETS = ('render', 'effects', 'realtime')


def score():
    """64 bars at 48 kHz and 100 BPM (about 2:34): a kick on every beat, a
    hat on every step, a three-note pad every two bars."""
    lines = ['rate 48000', 'tempo 100', 'length 1024']
    for step in range(1024):
        if step % 4 == 0:
            lines.append('%d kick %d 120' % (step, 45 + step % 7))
        lines.append('%d hat %s %d' % (step, 'open' if step % 8 == 6 else 'closed', 60 + step % 50))
        if step % 32 == 0:
            for note in (57, 60, 64):
                lines.append('%d pad %d 32 70' % (step, note + step // 32 % 5))
    return '\n'.join(lines) + '\n'


def polyphony():
    """Two and a half minutes at 120 BPM for the realtime synthesizer: a
    bass, four-note chords and a sixteenth-note arpeggio, so 12 to 16
    voices sound most of the time, with the cutoff sweeping every bar."""
    lines = ['length 150']
    roots = (45, 41, 48, 43, 45, 41, 50, 52)
    for bar in range(75):
        at, root = bar * 2.0, roots[bar % 8]
        lines.append('cutoff %g %d' % (at, 300 + 300 * (bar % 16)))
        lines.append('note %g 1.9 %d 110' % (at, root - 12))
        for k, step in enumerate((0, 7, 12, 16)):
            lines.append('note %g 1.95 %d %d' % (at, root + 12 + step, 70 + 6 * k))
        for i in range(16):
            key = root + 24 + (0, 7, 12, 16)[i % 4] + 12 * (i // 8)
            lines.append('note %.3f 0.3 %d %d' % (at + i * 0.125, key, 60 + 3 * i))
    return '\n'.join(lines) + '\n'


CHAIN = """eq high_pass 30 0 0.7
eq low_shelf 120 2 0.7
eq peak 3000 -3 1.2
eq high_shelf 9000 1.5 0.7
compress -20 3 10 150 4
saturate 4.5 0.25
delay 375 0.3 0.15
reverb 0.6 0.4 0.2
"""


def stem(path):
    """60 s of stereo 24-bit audio at 48 kHz: a chord, a pulse and noise."""
    rate, rng, frames = 48000, random.Random(5), 48000 * 60
    body = bytearray()
    for i in range(frames):
        t = i / rate
        beat = math.exp(-(t % 0.5) * 12.0)
        chord = 0.2 * (math.sin(2 * math.pi * 110 * t) + math.sin(2 * math.pi * 165 * t))
        for c in (0, 1):
            v = 0.5 * beat * math.sin(2 * math.pi * (55 + 5 * c) * t) + chord + 0.05 * rng.uniform(-1, 1)
            body += struct.pack('<i', max(-8388608, min(8388607, round(v * 8388608))))[:3]
    fmt = struct.pack('<HHIIHH', 1, 2, rate, rate * 6, 6, 24)
    head = b'RIFF' + struct.pack('<I', 36 + len(body)) + b'WAVEfmt ' + struct.pack('<I', 16) + fmt
    open(path, 'wb').write(head + b'data' + struct.pack('<I', len(body)) + bytes(body))
    return frames, rate


def fastest(exe, work, name, inputs):
    best, out = None, os.path.join(work, name)
    for _ in range(3):
        if os.path.exists(out):
            os.remove(out)
        t = time.monotonic()
        p = subprocess.run([exe] + inputs + [name], cwd=work, capture_output=True, text=True)
        took = time.monotonic() - t
        if p.returncode != 0:
            sys.exit('%s failed: %s' % (exe, p.stdout + p.stderr))
        best = took if best is None else min(best, took)
    return best, open(out, 'rb').read()


def main(argv):
    if len(argv) != 2 or argv[0] not in TARGETS:
        sys.exit(__doc__)
    target, pkg = argv[0], os.path.abspath(argv[1])
    p = subprocess.run([sys.executable, '-I', os.path.join(ROOT, 'tools', 'motl.py'), 'build', pkg],
                       capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(p.stdout + p.stderr)
    sanitized = p.stdout.strip().splitlines()[-1]
    emitted = sanitized + '.c'
    with tempfile.TemporaryDirectory() as work:
        extra = []
        if target == 'render':
            open(os.path.join(work, 'score.txt'), 'w').write(score())
            inputs, rate = ['score.txt'], 48000
        elif target == 'realtime':
            open(os.path.join(work, 'score.txt'), 'w').write(polyphony())
            inputs, rate, extra = ['render', 'score.txt'], 48000, AUDIO
        else:
            open(os.path.join(work, 'chain.txt'), 'w').write(CHAIN)
            rate = stem(os.path.join(work, 'stem.wav'))[1]
            inputs = ['chain.txt', 'stem.wav']
        plain_c, plain_motl = os.path.join(work, target + '_c'), os.path.join(work, target + '_motl')
        # bench/realtime.c reads standard input with motl_rt.c's read_standard_input.
        hand = [os.path.join(HERE, target + '.c')] + ([os.path.join(RUNTIME, 'motl_rt.c')] if target == 'realtime' else [])
        subprocess.run(FLAGS + ['-I', RUNTIME] + hand + extra + ['-o', plain_c, '-lm'], check=True)
        subprocess.run(FLAGS + ['-I', RUNTIME, emitted, os.path.join(RUNTIME, 'motl_rt.c')] + extra + ['-o', plain_motl, '-lm'],
                       check=True)
        c_time, c_out = fastest(plain_c, work, 'c.wav', inputs)
        rows = [('C, by hand', c_time)]
        for label, exe in (('MotL', plain_motl), ('MotL, with sanitizers', sanitized)):
            took, out = fastest(exe, work, 'motl.wav', inputs)
            if out != c_out:
                sys.exit('%s rendered different bytes from the C' % label)
            rows.append((label, took))
        channels = 1 if target == 'render' else 2
        frames = (len(c_out) - 44) // 4 // channels
        print('%s: %d frames (%.0f s of audio), the same bytes from all three' % (target, frames, frames / rate))
        for label, took in rows:
            print('%-22s %6.2f s  %5.2fx C  %4.0fx real time' % (label, took, took / c_time, frames / rate / took))


if __name__ == '__main__':
    main(sys.argv[1:])
