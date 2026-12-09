"""The reference for the render target (targets/render/README.md): a score
of kicks, hats and pads, rendered sample by sample.

Standard library only. make_fixtures.py writes the golden renders with it,
and check.py runs the commands below against a program.

    python3 -I targets/synth.py SCORE OUTPUT.wav
"""
import math
import os
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # bs1770, under python3 -I
import bs1770  # noqa: E402


class ScoreError(Exception):
    """What render prints: `bad score at line N` or `bad score: no length`."""

    def __init__(self, text):
        super().__init__(text)
        self.text = text


def number(word, low, high, line):
    if not re.fullmatch('[0-9]{1,9}', word):
        raise ScoreError('bad score at line %d' % line)
    value = int(word)
    if not low <= value <= high:
        raise ScoreError('bad score at line %d' % line)
    return value


def parse(text):
    """(rate, tempo, length, hits), a hit being (step, kind, fields...)."""
    rate, tempo, length, hits = 48000, 120, None, []
    for k, raw in enumerate(text.split('\n'), 1):
        words = [w for w in raw.split(' ') if w != '']
        if not words or words[0].startswith('#'):
            continue
        head = words[0]
        if head == 'rate' and len(words) == 2:
            rate = number(words[1], 8000, 96000, k)
            if rate % 10 != 0:
                raise ScoreError('bad score at line %d' % k)
        elif head == 'tempo' and len(words) == 2:
            tempo = number(words[1], 40, 300, k)
        elif head == 'length' and len(words) == 2:
            length = number(words[1], 1, 1024, k)
        elif len(words) >= 2 and words[1] == 'kick' and len(words) == 4:
            hits.append((number(words[0], 0, 1023, k), 'kick', number(words[2], 20, 200, k), number(words[3], 1, 127, k), k))
        elif len(words) >= 2 and words[1] == 'hat' and len(words) == 4 and words[2] in ('closed', 'open'):
            hits.append((number(words[0], 0, 1023, k), 'hat', words[2] == 'open', number(words[3], 1, 127, k), k))
        elif len(words) >= 2 and words[1] == 'pad' and len(words) == 5:
            hits.append((number(words[0], 0, 1023, k), 'pad', number(words[2], 0, 127, k), number(words[3], 1, 1024, k),
                         number(words[4], 1, 127, k), k))
        else:
            raise ScoreError('bad score at line %d' % k)
    if length is None:
        raise ScoreError('bad score: no length')
    for hit in hits:
        if hit[0] >= length:
            raise ScoreError('bad score at line %d' % hit[-1])
    return rate, tempo, length, [h[:-1] for h in hits]


def start_of(step, rate, tempo):
    """A step is a sixteenth note: 60 / tempo / 4 seconds."""
    return step * rate * 15 // tempo


def xorshift(x):
    x ^= (x << 13) & 0xFFFFFFFF
    x ^= x >> 17
    x ^= (x << 5) & 0xFFFFFFFF
    return x


def render(text):
    """(rate, samples): the mix, as f64."""
    rate, tempo, length, hits = parse(text)
    total = start_of(length, rate, tempo)
    out = [0.0] * total
    hat_starts = sorted(start_of(h[0], rate, tempo) for h in hits if h[1] == 'hat')
    for hit in hits:
        start = start_of(hit[0], rate, tempo)
        if hit[1] == 'kick':
            _, _, pitch, velocity = hit
            gain = 0.6 * velocity / 127.0
            for n in range(rate // 2):
                if start + n >= total:
                    break
                t = n / rate
                phase = 2.0 * math.pi * (pitch * t + 0.12 * pitch * (1.0 - math.exp(-t / 0.03)))
                out[start + n] += gain * math.exp(-t / 0.08) * math.sin(phase)
        elif hit[1] == 'hat':
            _, _, is_open, velocity = hit
            gain = velocity / 127.0
            span, decay = (rate // 2, 0.1) if is_open else (rate // 10, 0.02)
            later = [s for s in hat_starts if s > start]
            if later:
                span = min(span, later[0] - start)
            x = (start * 2654435761 + 1) & 0xFFFFFFFF
            if x == 0:
                x = 1
            last = 0.0
            for n in range(span):
                if start + n >= total:
                    break
                x = xorshift(x)
                white = x / 2147483648.0 - 1.0
                t = n / rate
                out[start + n] += gain * math.exp(-t / decay) * 0.5 * (white - last)
                last = white
        else:
            _, _, note, steps, velocity = hit
            gain = 0.08 * velocity / 127.0
            frequency = 440.0 * math.pow(2.0, (note - 69) / 12.0)
            hold = start_of(hit[0] + steps, rate, tempo) - start
            attack, release = rate // 4, rate // 2
            held = min(1.0, hold / attack)
            for n in range(hold + release):
                if start + n >= total:
                    break
                t = n / rate
                if n < hold:
                    envelope = min(1.0, n / attack)
                else:
                    envelope = held * (1.0 - (n - hold) / release)
                w = 2.0 * math.pi * frequency * t
                tone = math.sin(w) + math.sin(1.004 * w) + math.sin(0.996 * w) + 0.5 * math.sin(0.5 * w)
                out[start + n] += gain * envelope * tone
    return rate, out


def to_f32(values):
    return [struct.unpack('<f', struct.pack('<f', v))[0] for v in values]


def write(path, rate, samples):
    bs1770.write_wav(path, bs1770.Wav(1, rate, 'float', 32, [to_f32(samples)]))


# The commands check.py runs, in this order, in a fresh copy of the fixtures.
COMMANDS = [
    ['groove.txt', 'groove.wav'],
    ['slow.txt', 'slow.wav'],
    ['broken.txt', 'broken.wav'],
    ['no_length.txt', 'no_length.wav'],
    ['past_end.txt', 'past_end.wav'],
    ['odd_rate.txt', 'odd_rate.wav'],
    ['missing.txt', 'missing.wav'],
    ['groove.txt', 'slow.txt'],
    ['groove.txt'],
]


def expected(folder, args):
    """What the brief says `render ARGS` prints and its exit status, and
    the golden render's name when it writes one."""
    if len(args) != 2:
        return 'usage: render SCORE OUTPUT\n', 2, None
    path = os.path.join(folder, args[0])
    if not os.path.exists(path):
        return "can't open the score\n", 1, None
    try:
        rate, samples = render(open(path, encoding='utf-8', errors='replace').read())
    except ScoreError as e:
        return e.text + '\n', 1, None
    if os.path.exists(os.path.join(folder, args[1])):
        return "can't write the output\n", 1, None
    return 'wrote %d frames\n' % len(samples), 0, args[0].rsplit('.', 1)[0] + '.reference.wav'


def main(argv):
    if len(argv) != 2:
        sys.exit(__doc__)
    try:
        rate, samples = render(open(argv[0], encoding='utf-8').read())
    except ScoreError as e:
        sys.exit(e.text)
    write(argv[1], rate, samples)


if __name__ == '__main__':
    main(sys.argv[1:])
