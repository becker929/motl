"""The reference for the effects target (targets/effects/README.md): a
chain of EQs, compressors, saturators, delays and reverbs run over a WAV
file.

Standard library only. check.py runs the commands below against a program
and computes what each should write with this file.

    python3 -I targets/effects.py CHAIN INPUT.wav OUTPUT.wav
"""
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # bs1770, under python3 -I
import bs1770  # noqa: E402


class ChainError(Exception):
    """What effects prints: `bad chain at line N`."""

    def __init__(self, line):
        super().__init__('bad chain at line %d' % line)
        self.text = 'bad chain at line %d' % line


def decimal(word, low, high, line):
    """An optional `-`, one to six digits, and an optional `.` and one to
    three more: exactly the nearest f64 to it, as digits / 10^places."""
    m = re.fullmatch(r'(-?)([0-9]{1,6})(?:\.([0-9]{1,3}))?', word)
    if not m:
        raise ChainError(line)
    places = m.group(3) or ''
    value = int(m.group(2) + places) / 10 ** len(places)
    if m.group(1):
        value = -value
    if not low <= value <= high:
        raise ChainError(line)
    return value


EQ_TYPES = ('peak', 'low_shelf', 'high_shelf', 'low_pass', 'high_pass')


def parse(text):
    """The effects, in order: (name, parameters...)."""
    chain = []
    for k, raw in enumerate(text.split('\n'), 1):
        words = [w for w in raw.split(' ') if w != '']
        if not words or words[0].startswith('#'):
            continue
        name, args = words[0], words[1:]
        if name == 'eq' and len(args) == 4 and args[0] in EQ_TYPES:
            chain.append(('eq', args[0], decimal(args[1], 20, 20000, k), decimal(args[2], -24, 24, k),
                          decimal(args[3], 0.1, 10, k)))
        elif name == 'compress' and len(args) == 5:
            chain.append(('compress', decimal(args[0], -60, 0, k), decimal(args[1], 1, 20, k),
                          decimal(args[2], 0.1, 500, k), decimal(args[3], 1, 5000, k), decimal(args[4], 0, 24, k)))
        elif name == 'saturate' and len(args) == 2:
            chain.append(('saturate', decimal(args[0], 0, 36, k), decimal(args[1], 0, 1, k)))
        elif name == 'delay' and len(args) == 3:
            chain.append(('delay', decimal(args[0], 1, 2000, k), decimal(args[1], 0, 0.95, k), decimal(args[2], 0, 1, k)))
        elif name == 'reverb' and len(args) == 3:
            chain.append(('reverb', decimal(args[0], 0, 1, k), decimal(args[1], 0, 1, k), decimal(args[2], 0, 1, k)))
        else:
            raise ChainError(k)
    return chain


def eq_coefficients(kind, freq, gain, q, rate):
    """RBJ's Audio EQ Cookbook, normalized by a0: (b0, b1, b2, a1, a2)."""
    a = math.pow(10.0, gain / 40.0)
    w0 = 2.0 * math.pi * freq / rate
    c = math.cos(w0)
    alpha = math.sin(w0) / (2.0 * q)
    root = 2.0 * math.sqrt(a) * alpha
    if kind == 'peak':
        b0, b1, b2, a0, a1, a2 = 1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a
    elif kind == 'low_shelf':
        b0 = a * ((a + 1.0) - (a - 1.0) * c + root)
        b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * c)
        b2 = a * ((a + 1.0) - (a - 1.0) * c - root)
        a0 = (a + 1.0) + (a - 1.0) * c + root
        a1 = -2.0 * ((a - 1.0) + (a + 1.0) * c)
        a2 = (a + 1.0) + (a - 1.0) * c - root
    elif kind == 'high_shelf':
        b0 = a * ((a + 1.0) + (a - 1.0) * c + root)
        b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * c)
        b2 = a * ((a + 1.0) + (a - 1.0) * c - root)
        a0 = (a + 1.0) - (a - 1.0) * c + root
        a1 = 2.0 * ((a - 1.0) - (a + 1.0) * c)
        a2 = (a + 1.0) - (a - 1.0) * c - root
    elif kind == 'low_pass':
        b0, b1, b2, a0, a1, a2 = (1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha
    else:
        b0, b1, b2, a0, a1, a2 = (1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha
    return b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0


def eq(channels, rate, kind, freq, gain, q):
    b0, b1, b2, a1, a2 = eq_coefficients(kind, freq, gain, q, rate)
    for x in channels:
        x1 = x2 = y1 = y2 = 0.0
        for n, v in enumerate(x):
            y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
            x2, x1, y2, y1 = x1, v, y1, y
            x[n] = y


def compress(channels, rate, threshold, ratio, attack, release, makeup):
    up = math.exp(-1.0 / (attack * rate / 1000.0))
    down = math.exp(-1.0 / (release * rate / 1000.0))
    slope = 1.0 - 1.0 / ratio
    reduction = 0.0
    for n in range(len(channels[0])):
        peak = 0.0
        for x in channels:
            peak = max(peak, abs(x[n]))
        level = 20.0 * math.log10(peak) if peak > 0.00001 else -100.0
        want = max(0.0, level - threshold) * slope
        coefficient = up if want > reduction else down
        reduction = coefficient * reduction + (1.0 - coefficient) * want
        gain = math.pow(10.0, (makeup - reduction) / 20.0)
        for x in channels:
            x[n] = x[n] * gain


def saturate(channels, drive, mix):
    g = math.pow(10.0, drive / 20.0)
    top = math.tanh(g)
    for x in channels:
        for n, v in enumerate(x):
            x[n] = mix * (math.tanh(g * v) / top) + (1.0 - mix) * v


def delay(channels, rate, time, feedback, mix):
    size = math.floor(time * rate / 1000.0)
    for x in channels:
        line = [0.0] * size
        at = 0
        for n, v in enumerate(x):
            late = line[at]
            line[at] = v + feedback * late
            at = (at + 1) % size
            x[n] = (1.0 - mix) * v + mix * late


COMBS = (1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617)
ALLPASSES = (556, 441, 341, 225)
SPREAD = 23


def reverb(channels, rate, size, damping, mix):
    """Freeverb: eight damped combs in parallel, then four allpasses in
    series, per channel; the right channel's delays are 23 samples longer."""
    feedback = size * 0.28 + 0.7
    damp = damping * 0.4
    frames = len(channels[0])
    feed = [0.0] * frames
    for x in channels:
        for n in range(frames):
            feed[n] += x[n]
    for n in range(frames):
        feed[n] *= 0.015
    for c, x in enumerate(channels):
        wet = [0.0] * frames
        for length in COMBS:
            line = [0.0] * ((length + SPREAD * c) * rate // 44100)
            at, store = 0, 0.0
            for n in range(frames):
                out = line[at]
                store = out * (1.0 - damp) + store * damp
                line[at] = feed[n] + store * feedback
                at = (at + 1) % len(line)
                wet[n] += out
        for length in ALLPASSES:
            line = [0.0] * ((length + SPREAD * c) * rate // 44100)
            at = 0
            for n in range(frames):
                late = line[at]
                line[at] = wet[n] + late * 0.5
                at = (at + 1) % len(line)
                wet[n] = late - wet[n]
        for n in range(frames):
            x[n] = mix * (wet[n] * 3.0) + (1.0 - mix) * x[n]


def run(chain, w):
    """The input, a bs1770.Wav, through the chain: f64 samples per channel."""
    channels = [list(x) for x in w.samples]
    for effect in chain:
        name, args = effect[0], effect[1:]
        if name == 'eq':
            eq(channels, w.rate, *args)
        elif name == 'compress':
            compress(channels, w.rate, *args)
        elif name == 'saturate':
            saturate(channels, *args)
        elif name == 'delay':
            delay(channels, w.rate, *args)
        else:
            reverb(channels, w.rate, *args)
    return channels


def to_f32(values):
    return [bs1770.struct.unpack('<f', bs1770.struct.pack('<f', v))[0] for v in values]


def read_input(path):
    """The input, or what the brief prints for it."""
    try:
        w = bs1770.read_wav(path)
    except bs1770.WavError as e:
        return e.kind
    if w.rate < 44100:
        return 'unsupported format'
    return w


# The commands check.py runs, in this order, in a fresh copy of the fixtures.
COMMANDS = [
    ['eq.txt', 'drums_24.wav', 'eq_out.wav'],
    ['compress.txt', 'drums_24.wav', 'compress_out.wav'],
    ['saturate.txt', 'drums_24.wav', 'saturate_out.wav'],
    ['delay.txt', 'voice_16.wav', 'delay_out.wav'],
    ['reverb.txt', 'drums_24.wav', 'reverb_out.wav'],
    ['master.txt', 'drums_24.wav', 'master_out.wav'],
    ['vocal.txt', 'voice_16.wav', 'vocal_out.wav'],
    ['bad_effect.txt', 'drums_24.wav', 'bad_out.wav'],
    ['bad_number.txt', 'drums_24.wav', 'bad_out.wav'],
    ['missing.txt', 'drums_24.wav', 'bad_out.wav'],
    ['eq.txt', 'missing.wav', 'bad_out.wav'],
    ['eq.txt', 'not_a_wav.wav', 'bad_out.wav'],
    ['eq.txt', 'low_rate.wav', 'bad_out.wav'],
    ['eq.txt', 'drums_24.wav', 'voice_16.wav'],
    ['eq.txt', 'drums_24.wav'],
]


def expected(folder, args):
    """What the brief says `effects ARGS` prints and its exit status, and
    the samples it writes (a bs1770.Wav of f32 values) when it writes."""
    if len(args) != 3:
        return 'usage: effects CHAIN INPUT OUTPUT\n', 2, None
    chain_path = os.path.join(folder, args[0])
    if not os.path.exists(chain_path):
        return "can't open the chain\n", 1, None
    try:
        chain = parse(open(chain_path, encoding='utf-8', errors='replace').read())
    except ChainError as e:
        return e.text + '\n', 1, None
    input_path = os.path.join(folder, args[1])
    if not os.path.exists(input_path):
        return "can't open the input\n", 1, None
    w = read_input(input_path)
    if isinstance(w, str):
        return w + '\n', 1, None
    if os.path.exists(os.path.join(folder, args[2])):
        return "can't write the output\n", 1, None
    out = [to_f32(x) for x in run(chain, w)]
    return 'wrote %d frames\n' % w.frames(), 0, bs1770.Wav(w.channels, w.rate, 'float', 32, out)


def main(argv):
    if len(argv) != 3:
        sys.exit(__doc__)
    out, status, w = expected(os.getcwd(), argv)
    if w is None:
        sys.exit(out.rstrip('\n'))
    bs1770.write_wav(argv[2], w)


if __name__ == '__main__':
    main(sys.argv[1:])
