"""The reference for the realtime target (targets/realtime/README.md): a
polyphonic synthesizer playing a score, sample by sample.

Standard library only. make_fixtures.py writes the golden renders with it,
and check.py runs the commands below against a program.

    python3 -I targets/polysynth.py SCORE OUTPUT.wav
"""
import math
import os
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # bs1770, under python3 -I
import bs1770  # noqa: E402

RATE = 48000
BLOCK = 128
VOICES = 16
DETUNE = 0.003
ATTACK = 240
RELEASE = math.exp(-1.0 / 12000.0)
SILENT = 0.0001
DAMPING = 0.8
DELAY = 14400
FEEDBACK = 0.4
WET = 0.3


class ScoreError(Exception):
    """What realtime prints: `bad score at line N` or `bad score: no length`."""

    def __init__(self, text):
        super().__init__(text)
        self.text = text


def milliseconds(word, low, high, line):
    """Seconds with up to three decimals, as whole milliseconds."""
    m = re.fullmatch(r'([0-9]{1,4})(?:\.([0-9]{1,3}))?', word)
    if not m:
        raise ScoreError('bad score at line %d' % line)
    value = int(m.group(1)) * 1000 + int((m.group(2) or '').ljust(3, '0'))
    if not low <= value <= high:
        raise ScoreError('bad score at line %d' % line)
    return value


def whole(word, low, high, line):
    if not re.fullmatch('[0-9]{1,3}', word) or not low <= int(word) <= high:
        raise ScoreError('bad score at line %d' % line)
    return int(word)


def decimal(word, low, high, line):
    """An optional `-`, one to five digits, and an optional `.` and one to
    three more: the nearest f64 to it, as digits / 10^places."""
    m = re.fullmatch(r'(-?)([0-9]{1,5})(?:\.([0-9]{1,3}))?', word)
    if not m:
        raise ScoreError('bad score at line %d' % line)
    places = m.group(3) or ''
    value = int(m.group(2) + places) / 10 ** len(places)
    if m.group(1):
        value = -value
    if not low <= value <= high:
        raise ScoreError('bad score at line %d' % line)
    return value


# The order of events at one frame: note offs, then settings, then note ons.
OFF, SET, ON = 0, 1, 2


def parse(text):
    """(frames, events): the length in frames, rounded up to whole blocks,
    and the events as (frame, order, line, kind, values...), sorted."""
    length, events = None, []
    for k, raw in enumerate(text.split('\n'), 1):
        words = [w for w in raw.split(' ') if w != '']
        if not words or words[0].startswith('#'):
            continue
        head = words[0]
        if head == 'length' and len(words) == 2:
            length = milliseconds(words[1], 1, 600000, k)
        elif head == 'note' and len(words) == 5:
            start = milliseconds(words[1], 0, 600000, k)
            held = milliseconds(words[2], 1, 600000, k)
            key, velocity = whole(words[3], 0, 127, k), whole(words[4], 1, 127, k)
            events.append((start * 48, ON, k, 'on', key, velocity))
            events.append(((start + held) * 48, OFF, k, 'off', key))
        elif head == 'cutoff' and len(words) == 3:
            events.append((milliseconds(words[1], 0, 600000, k) * 48, SET, k, 'cutoff', decimal(words[2], 20, 6000, k)))
        elif head == 'volume' and len(words) == 3:
            events.append((milliseconds(words[1], 0, 600000, k) * 48, SET, k, 'volume', decimal(words[2], -100, 12, k)))
        else:
            raise ScoreError('bad score at line %d' % k)
    if length is None:
        raise ScoreError('bad score: no length')
    for e in events:
        if e[3] != 'off' and e[0] >= length * 48:
            raise ScoreError('bad score at line %d' % e[2])
    frames = -(-length * 48 // BLOCK) * BLOCK
    return frames, sorted(events, key=lambda e: (e[0], e[1], e[2]))


class Voice:
    def __init__(self):
        self.key, self.gate, self.env, self.gain = 0, False, 0.0, 0.0
        self.started = 0
        self.phase_1 = self.phase_2 = self.step_1 = self.step_2 = 0.0
        self.low = self.band = 0.0
        self.left = self.right = 0.0

    def idle(self):
        return not self.gate and self.env == 0.0

    def start(self, key, velocity, count, fresh):
        if fresh:
            self.phase_1 = self.phase_2 = self.low = self.band = self.env = 0.0
        frequency = 440.0 * 2.0 ** ((key - 69) / 12.0)
        self.step_1 = frequency * (1.0 + DETUNE) / RATE
        self.step_2 = frequency * (1.0 - DETUNE) / RATE
        pan = min(1.0, max(-1.0, (key - 60) / 48.0))
        self.left, self.right = 0.5 - 0.3 * pan, 0.5 + 0.3 * pan
        self.key, self.gate, self.gain, self.started = key, True, velocity / 127.0 * 0.15, count


class Synth:
    def __init__(self):
        self.voices = [Voice() for _ in range(VOICES)]
        self.count = 0
        self.tune = 2.0 * math.sin(math.pi * 2000.0 / RATE)
        self.volume = 1.0
        self.line_left = [0.0] * DELAY
        self.line_right = [0.0] * DELAY
        self.place = 0

    def note_on(self, key, velocity):
        self.count += 1
        for v in self.voices:
            if v.gate and v.key == key:
                v.start(key, velocity, self.count, False)
                return
        for v in self.voices:
            if v.idle():
                v.start(key, velocity, self.count, True)
                return
        oldest = min(self.voices, key=lambda v: v.started)
        oldest.start(key, velocity, self.count, True)

    def note_off(self, key):
        for v in self.voices:
            if v.gate and v.key == key:
                v.gate = False

    def cutoff(self, hertz):
        self.tune = 2.0 * math.sin(math.pi * hertz / RATE)

    def set_volume(self, decibels):
        self.volume = 10.0 ** (decibels / 20.0)

    def voices_frame(self):
        """The voices' frame, before the echo and the volume. The engine
        target (engine.py) plays these alone."""
        left = right = 0.0
        f = self.tune
        for v in self.voices:
            if v.idle():
                continue
            if v.gate:
                v.env = min(1.0, v.env + 1.0 / ATTACK)
            else:
                v.env = v.env * RELEASE
                if v.env < SILENT:
                    v.env = 0.0
                    continue
            wave = (2.0 * v.phase_1 - 1.0) + (2.0 * v.phase_2 - 1.0)
            v.phase_1 += v.step_1
            if v.phase_1 >= 1.0:
                v.phase_1 -= 1.0
            v.phase_2 += v.step_2
            if v.phase_2 >= 1.0:
                v.phase_2 -= 1.0
            v.low = v.low + f * v.band
            high = 0.5 * wave - v.low - DAMPING * v.band
            v.band = v.band + f * high
            out = v.low * v.env * v.gain
            left += out * v.left
            right += out * v.right
        return left, right

    def frame(self):
        left, right = self.voices_frame()
        middle = 0.5 * (left + right)
        late_left, late_right = self.line_left[self.place], self.line_right[self.place]
        self.line_left[self.place] = middle + FEEDBACK * late_right
        self.line_right[self.place] = FEEDBACK * late_left
        self.place = self.place + 1 if self.place + 1 < DELAY else 0
        left += WET * late_left
        right += WET * late_right
        return left * self.volume, right * self.volume


def render(text):
    frames, events = parse(text)
    synth, out, e = Synth(), ([], []), 0
    for t in range(frames):
        while e < len(events) and events[e][0] == t:
            ev = events[e]
            if ev[3] == 'on':
                synth.note_on(ev[4], ev[5])
            elif ev[3] == 'off':
                synth.note_off(ev[4])
            elif ev[3] == 'cutoff':
                synth.cutoff(ev[4])
            else:
                synth.set_volume(ev[4])
            e += 1
        left, right = synth.frame()
        out[0].append(left)
        out[1].append(right)
    return out


def to_f32(values):
    return [struct.unpack('<f', struct.pack('<f', v))[0] for v in values]


def write(path, channels):
    bs1770.write_wav(path, bs1770.Wav(2, RATE, 'float', 32, [to_f32(c) for c in channels]))


USAGE = 'usage: realtime render SCORE OUTPUT\n       realtime play SCORE [OUTPUT]\n'

# The commands check.py runs, in this order, in a fresh copy of the fixtures.
# None of them plays: check.py runs play itself, with a recording.
COMMANDS = [
    ['render', 'groove.txt', 'groove.wav'],
    ['render', 'steal.txt', 'steal.wav'],
    ['render', 'bad_line.txt', 'bad_line.wav'],
    ['render', 'no_length.txt', 'no_length.wav'],
    ['render', 'past_end.txt', 'past_end.wav'],
    ['render', 'missing.txt', 'missing.wav'],
    ['render', 'groove.txt', 'steal.txt'],
    ['play', 'bad_line.txt', 'bad_line.wav'],
    ['play', 'missing.txt', 'missing.wav'],
    ['play', 'groove.txt', 'steal.txt'],
    ['render', 'groove.txt'],
    ['play'],
    ['play', 'groove.txt', 'a.wav', 'b.wav'],
    ['dance', 'groove.txt', 'groove.wav'],
    [],
]


def expected(folder, args):
    """What the brief says `realtime ARGS` prints and its exit status, and
    for a render the channels it writes. Only for the commands above:
    play always has an output that fails here."""
    if not (len(args) == 3 and args[0] == 'render' or len(args) in (2, 3) and args[0] == 'play'):
        return USAGE, 2, None
    path = os.path.join(folder, args[1])
    if not os.path.exists(path):
        return "can't open the score\n", 1, None
    text = open(path, encoding='utf-8', errors='replace').read()
    try:
        frames, _ = parse(text)
    except ScoreError as e:
        return e.text + '\n', 1, None
    if len(args) == 3 and os.path.exists(os.path.join(folder, args[2])):
        return "can't write the output\n", 1, None
    if args[0] == 'play':
        raise ValueError('expected() does not play')
    return 'wrote %d frames\n' % frames, 0, render(text)


def main(argv):
    if len(argv) != 2:
        sys.exit(__doc__)
    try:
        channels = render(open(argv[0], encoding='utf-8').read())
    except ScoreError as e:
        sys.exit(e.text)
    write(argv[1], channels)


if __name__ == '__main__':
    main(sys.argv[1:])
