"""The reference for the engine target (targets/engine/README.md): a song of
tracks, effects, sends and automation, rendered to a stereo mix and stems.

Standard library only. check.py runs the commands below against a program
and computes what each should write with this file; make_fixtures.py writes
output.expected with it.

    python3 -I targets/engine.py PROJECT MIX [TRACK STEM]...

The effects are the effects target's (effects.py), streamed one frame at a
time, and the synthesizer is the realtime target's voices (polysynth.py).
"""
import array
import bisect
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # siblings, under python3 -I
import bs1770  # noqa: E402
import effects  # noqa: E402
import polysynth  # noqa: E402

RATE = 48000
USAGE = 'usage: engine PROJECT MIX [TRACK STEM]...'
MAX_TRACKS, MAX_EFFECTS, MAX_NOTES, MAX_POINTS, MAX_STEMS = 8, 8, 65536, 65536, 4
FADE = 64          # frames a cut-off sound takes to fade out
CUTOFF_EVERY = 128  # a synth reads its cutoff at frames 0, 128, 256, ...
DEFAULT_CUTOFF = 6000.0
SETTINGS = ('volume', 'pan', 'space', 'echo', 'cutoff')
RANGES = {'volume': (-70, 6), 'pan': (-1, 1), 'space': (0, 1), 'echo': (0, 1), 'cutoff': (20, 6000)}
NAME = re.compile(r'[a-z0-9_-]{1,40}')


# ---------------------------------------------------------------- the effects, streamed

class Eq:
    def __init__(self, kind, frequency, gain, q, rate, channels):
        self.coefficients = effects.eq_coefficients(kind, frequency, gain, q, rate)
        self.state = [[0.0, 0.0, 0.0, 0.0] for _ in range(channels)]  # x1, x2, y1, y2

    def step(self, frame):
        b0, b1, b2, a1, a2 = self.coefficients
        for c, s in enumerate(self.state):
            v = frame[c]
            x1, x2, y1, y2 = s
            y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
            s[0], s[1], s[2], s[3] = v, x1, y, y1
            frame[c] = y


class Compress:
    def __init__(self, threshold, ratio, attack, release, makeup, rate, channels):
        self.up = math.exp(-1.0 / (attack * rate / 1000.0))
        self.down = math.exp(-1.0 / (release * rate / 1000.0))
        self.slope = 1.0 - 1.0 / ratio
        self.threshold, self.makeup = threshold, makeup
        self.reduction = 0.0

    def step(self, frame):
        peak = 0.0
        for v in frame:
            peak = max(peak, abs(v))
        level = 20.0 * math.log10(peak) if peak > 0.00001 else -100.0
        want = max(0.0, level - self.threshold) * self.slope
        coefficient = self.up if want > self.reduction else self.down
        self.reduction = coefficient * self.reduction + (1.0 - coefficient) * want
        gain = math.pow(10.0, (self.makeup - self.reduction) / 20.0)
        for c in range(len(frame)):
            frame[c] = frame[c] * gain


class Saturate:
    def __init__(self, drive, mix, rate, channels):
        self.g = math.pow(10.0, drive / 20.0)
        self.top = math.tanh(self.g)
        self.mix = mix

    def step(self, frame):
        g, top, mix = self.g, self.top, self.mix
        for c, v in enumerate(frame):
            frame[c] = mix * (math.tanh(g * v) / top) + (1.0 - mix) * v


class Delay:
    """`size`, when given, is the line's length in frames, in place of the
    one worked out from `time`: the engine's echo return gives it exactly."""

    def __init__(self, time, feedback, mix, rate, channels, size=None):
        self.size = math.floor(time * rate / 1000.0) if size is None else size
        self.lines = [[0.0] * self.size for _ in range(channels)]
        self.feedback, self.mix = feedback, mix
        self.at = 0

    def step(self, frame):
        at, feedback, mix = self.at, self.feedback, self.mix
        for c, line in enumerate(self.lines):
            v = frame[c]
            late = line[at]
            line[at] = v + feedback * late
            frame[c] = (1.0 - mix) * v + mix * late
        self.at = (at + 1) % self.size


class Reverb:
    def __init__(self, size, damping, mix, rate, channels):
        self.feedback = size * 0.28 + 0.7
        self.damp = damping * 0.4
        self.mix = mix
        # per channel: each comb as [line, position, store], each allpass as [line, position]
        self.combs = [[[[0.0] * ((n + effects.SPREAD * c) * rate // 44100), 0, 0.0] for n in effects.COMBS]
                      for c in range(channels)]
        self.allpasses = [[[[0.0] * ((n + effects.SPREAD * c) * rate // 44100), 0] for n in effects.ALLPASSES]
                          for c in range(channels)]

    def step(self, frame):
        feedback, damp, mix = self.feedback, self.damp, self.mix
        feed = 0.0
        for v in frame:
            feed += v
        feed *= 0.015
        for c in range(len(frame)):
            wet = 0.0
            for comb in self.combs[c]:
                line, at, store = comb
                out = line[at]
                store = out * (1.0 - damp) + store * damp
                line[at] = feed + store * feedback
                comb[1] = (at + 1) % len(line)
                comb[2] = store
                wet += out
            for allpass in self.allpasses[c]:
                line, at = allpass
                late = line[at]
                line[at] = wet + late * 0.5
                allpass[1] = (at + 1) % len(line)
                wet = late - wet
            frame[c] = mix * (wet * 3.0) + (1.0 - mix) * frame[c]


KINDS = {'eq': Eq, 'compress': Compress, 'saturate': Saturate, 'delay': Delay, 'reverb': Reverb}


def make_effect(effect, rate, channels):
    """A streaming effect from one of effects.parse's tuples."""
    return KINDS[effect[0]](*effect[1:], rate, channels)


def stream(chain, w):
    """effects.run, one frame at a time: what check.py compares with it."""
    channels = [list(x) for x in w.samples]
    chain = [make_effect(e, w.rate, w.channels) for e in chain]
    frame = [0.0] * w.channels
    for n in range(w.frames()):
        for c, x in enumerate(channels):
            frame[c] = x[n]
        for e in chain:
            e.step(frame)
        for c, x in enumerate(channels):
            x[n] = frame[c]
    return channels


# ---------------------------------------------------------------- the project

class ProjectError(Exception):
    """What engine prints: `bad project at line N`, `bad project: no tempo`,
    `bad project: no bars` or `bad sample at line N`."""

    def __init__(self, text):
        super().__init__(text)
        self.text = text


def bad(line):
    return ProjectError('bad project at line %d' % line)


def whole(word, low, high, line):
    """One to three digits."""
    if not re.fullmatch('[0-9]{1,3}', word) or not low <= int(word) <= high:
        raise bad(line)
    return int(word)


def thousandths(word, line):
    """A beat or a length: one to six digits and optionally `.` and one to
    three more, as a whole number of thousandths of a beat."""
    m = re.fullmatch(r'([0-9]{1,6})(?:\.([0-9]{1,3}))?', word)
    if not m:
        raise bad(line)
    return int(m.group(1)) * 1000 + int((m.group(2) or '').ljust(3, '0'))


def hundredths(word, line):
    """A tempo: one to three digits and optionally `.` and one or two more,
    as a whole number of hundredths of a beat a minute, 40 to 300."""
    m = re.fullmatch(r'([0-9]{1,3})(?:\.([0-9]{1,2}))?', word)
    if not m:
        raise bad(line)
    value = int(m.group(1)) * 100 + int((m.group(2) or '').ljust(2, '0'))
    if not 4000 <= value <= 30000:
        raise bad(line)
    return value


def decimal(word, low, high, line):
    """The effects target's number: the nearest f64, as digits / 10^places."""
    try:
        return effects.decimal(word, low, high, line)
    except effects.ChainError:
        raise bad(line)


def effect_line(words, line):
    """`effect NAME KIND ...`'s KIND and the rest, read as a chain line."""
    try:
        chain = effects.parse(' '.join(words))
    except effects.ChainError:
        raise bad(line)
    if len(chain) != 1:  # a KIND starting with `#` would read as a comment
        raise bad(line)
    return chain[0]


class Track:
    def __init__(self, name, kind):
        self.name, self.kind = name, kind
        self.samples = {}  # pitch: (FILE, line)
        self.choke = {}    # pitch: the pitches of its choke, itself included
        self.notes = []    # (start, length, pitch, velocity, line), beats in thousandths
        self.chain = []    # effects.parse's tuples
        self.volume, self.pan = 0.0, 0.0
        self.sends = {'space': 0.0, 'echo': 0.0}
        self.points = {what: [] for what in SETTINGS}  # (beat, line, value)


class Song:
    def __init__(self):
        self.tempo = self.bars = self.bounce = None  # hundredths; bars; (first, last, line)
        self.tracks, self.by_name = [], {}

    def frame(self, beat):
        """The frame a beat starts at, the beat in thousandths: exactly
        floor(beat / 1000 * 2880000 / (tempo / 100))."""
        return beat * 288000 // self.tempo

    def length(self):
        return self.frame(4000 * self.bars)

    def bounced(self):
        """The first frame the outputs hold, and the frame after the last."""
        first, last = (self.bounce[0], self.bounce[1]) if self.bounce else (1, self.bars)
        return self.frame(4000 * (first - 1)), self.frame(4000 * last)


def parse(text):
    """The song, or ProjectError. Every line is read on its own first, in
    order; then whether tempo and bars are there; then the notes and the
    bounce against the song's length, in the order of their lines."""
    song = Song()
    notes = points = 0
    for k, raw in enumerate(text.split('\n'), 1):
        words = [w for w in raw.split(' ') if w != '']
        if not words or words[0].startswith('#'):
            continue
        head, n = words[0], len(words)
        if head == 'tempo' and n == 2:
            song.tempo = hundredths(words[1], k)
        elif head == 'bars' and n == 2:
            song.bars = whole(words[1], 1, 128, k)
        elif head == 'bounce' and n == 3:
            first, last = whole(words[1], 1, 128, k), whole(words[2], 1, 128, k)
            if first > last:
                raise bad(k)
            song.bounce = (first, last, k)
        elif head == 'track' and n == 3:
            name, kind = words[1], words[2]
            if not NAME.fullmatch(name) or name in ('space', 'echo') or name in song.by_name or \
                    kind not in ('kit', 'synth') or len(song.tracks) == MAX_TRACKS:
                raise bad(k)
            track = Track(name, kind)
            song.tracks.append(track)
            song.by_name[name] = track
        elif n >= 2 and words[1] in song.by_name:
            track = song.by_name[words[1]]
            if head == 'sample' and n == 4 and track.kind == 'kit':
                pitch = whole(words[2], 0, 127, k)
                if pitch in track.samples:
                    raise bad(k)
                track.samples[pitch] = (words[3], k)
            elif head == 'choke' and 4 <= n <= 10 and track.kind == 'kit':
                group = tuple(whole(w, 0, 127, k) for w in words[2:])
                if len(set(group)) != len(group) or any(p in track.choke for p in group):
                    raise bad(k)
                for p in group:
                    track.choke[p] = group
            elif head == 'note' and n == 6:
                start, length = thousandths(words[2], k), thousandths(words[3], k)
                pitch, velocity = whole(words[4], 0, 127, k), whole(words[5], 1, 127, k)
                if length == 0 or notes == MAX_NOTES:
                    raise bad(k)
                notes += 1
                track.notes.append((start, length, pitch, velocity, k))
            elif head == 'effect' and n >= 3:
                effect = effect_line(words[2:], k)
                if len(track.chain) == MAX_EFFECTS:
                    raise bad(k)
                track.chain.append(effect)
            elif head == 'volume' and n == 3:
                track.volume = decimal(words[2], -70, 6, k)
            elif head == 'pan' and n == 3:
                track.pan = decimal(words[2], -1, 1, k)
            elif head == 'send' and n == 4 and words[2] in ('space', 'echo'):
                track.sends[words[2]] = decimal(words[3], 0, 1, k)
            elif head == 'automate' and n == 5 and words[2] in SETTINGS and \
                    (words[2] != 'cutoff' or track.kind == 'synth'):
                beat = thousandths(words[3], k)
                value = decimal(words[4], *RANGES[words[2]], k)
                if points == MAX_POINTS:
                    raise bad(k)
                points += 1
                track.points[words[2]].append((beat, k, value))
            else:
                raise bad(k)
        else:
            raise bad(k)
    if song.tempo is None:
        raise ProjectError('bad project: no tempo')
    if song.bars is None:
        raise ProjectError('bad project: no bars')
    late = [line for t in song.tracks for (start, _, _, _, line) in t.notes if start >= 4000 * song.bars]
    if song.bounce and song.bounce[1] > song.bars:
        late.append(song.bounce[2])
    if late:
        raise bad(min(late))
    return song


def load_samples(song, folder, project):
    """Every sample line's file, in the order of the lines: {line: (left,
    right)}, the same list twice for a mono file. FILE is read at PROJECT's
    path up to its last `/`, then FILE."""
    prefix = os.fsencode(project[:project.rfind('/') + 1])
    sounds = {}
    for line, word in sorted((line, word) for t in song.tracks for word, line in t.samples.values()):
        path = prefix + word.encode('latin-1')  # the line's own bytes
        if not path.startswith(b'/'):
            path = os.path.join(os.fsencode(folder), path)
        try:
            w = bs1770.read_wav(path)
        except (OSError, bs1770.WavError):
            raise ProjectError('bad sample at line %d' % line)
        if w.rate != RATE:
            raise ProjectError('bad sample at line %d' % line)
        sounds[line] = (w.samples[0], w.samples[-1])
    return sounds


# ---------------------------------------------------------------- rendering

class Automation:
    """An automation line: its points by beat, points on one beat in the
    order of their lines, as frames and values."""

    def __init__(self, song, points):
        points = sorted(points, key=lambda p: (p[0], p[1]))
        self.frames = [song.frame(beat) for beat, _, _ in points]
        self.values = [value for _, _, value in points]

    def at(self, n):
        i = bisect.bisect_right(self.frames, n) - 1
        if i < 0:
            return self.values[0]
        if i == len(self.frames) - 1:
            return self.values[i]
        a, b = self.values[i], self.values[i + 1]
        return a + (b - a) * (float(n - self.frames[i]) / float(self.frames[i + 1] - self.frames[i]))


def automation(song, track, what):
    return Automation(song, track.points[what]) if track.points[what] else None


def kit(song, track, sounds, end):
    """A kit's frames 0 to end - 1. Each pitch has a playing sound and a
    fading one; the frame adds them up by pitch, the fading sound first."""
    left, right = [0.0] * end, [0.0] * end
    events = sorted((song.frame(start), line, pitch, velocity) for start, _, pitch, velocity, line in track.notes)
    files = {pitch: sounds[line] for pitch, (_, line) in track.samples.items()}
    slots = {}  # 2 * pitch (fading) or 2 * pitch + 1 (playing): [left, right, position, gain, fade]
    order = []
    e = 0
    for n in range(end):
        if e < len(events) and events[e][0] == n:
            while e < len(events) and events[e][0] == n:
                _, _, pitch, velocity = events[e]
                for p in track.choke.get(pitch, (pitch,)):
                    sound = slots.pop(2 * p + 1, None)
                    if sound is not None:  # it replaces any sound already fading
                        sound[4] = FADE
                        slots[2 * p] = sound
                if pitch in files and len(files[pitch][0]) > 0:
                    slots[2 * pitch + 1] = [files[pitch][0], files[pitch][1], 0, velocity / 127.0, 0]
                e += 1
            order = sorted(slots)
        if not order:
            continue
        l = r = 0.0
        done = []
        for key in order:
            sound = slots[key]
            at, gain = sound[2], sound[3]
            a = sound[0][at] * gain
            b = sound[1][at] * gain
            if sound[4]:
                f = sound[4] / 64.0
                a = a * f
                b = b * f
                sound[4] -= 1
                if sound[4] == 0:
                    done.append(key)
            l += a
            r += b
            sound[2] = at + 1
            if at + 1 == len(sound[0]) and key not in done:
                done.append(key)
        left[n], right[n] = l, r
        if done:
            for key in done:
                del slots[key]
            order = sorted(slots)
    return left, right


def synth(song, track, end):
    """A synth's frames 0 to end - 1: the realtime target's voices, without
    its echo and volume. At one frame the notes that end come first, then
    the notes that start, each in the order of their lines."""
    voices = polysynth.Synth()
    events = []
    for start, length, pitch, velocity, line in track.notes:
        events.append((song.frame(start), 1, line, pitch, velocity))
        events.append((song.frame(start + length), 0, line, pitch, 0))
    events.sort()
    cutoff = automation(song, track, 'cutoff')
    left, right = [0.0] * end, [0.0] * end
    e = 0
    for n in range(end):
        while e < len(events) and events[e][0] == n:
            _, on, _, pitch, velocity = events[e]
            if on:
                voices.note_on(pitch, velocity)
            else:
                voices.note_off(pitch)
            e += 1
        if n % CUTOFF_EVERY == 0:
            voices.cutoff(cutoff.at(n) if cutoff else DEFAULT_CUTOFF)
        left[n], right[n] = voices.voices_frame()
    return left, right


def render(song, sounds, end):
    """Frames 0 to end - 1: (stems, mix), a stem being a track's (left,
    right) after its fader and balance."""
    space_in = ([0.0] * end, [0.0] * end)
    echo_in = ([0.0] * end, [0.0] * end)
    stems = []
    for track in song.tracks:
        left, right = kit(song, track, sounds, end) if track.kind == 'kit' else synth(song, track, end)
        chain = [make_effect(e, RATE, 2) for e in track.chain]
        if chain:
            frame = [0.0, 0.0]
            for n in range(end):
                frame[0], frame[1] = left[n], right[n]
                for effect in chain:
                    effect.step(frame)
                left[n], right[n] = frame
        volume, pan = automation(song, track, 'volume'), automation(song, track, 'pan')
        gain = 0.0 if track.volume <= -70.0 else math.pow(10.0, track.volume / 20.0)
        p = track.pan
        for n in range(end):
            if volume:
                v = volume.at(n)
                gain = 0.0 if v <= -70.0 else math.pow(10.0, v / 20.0)
            if pan:
                p = pan.at(n)
            left[n] = left[n] * gain * min(1.0, 1.0 - p)
            right[n] = right[n] * gain * min(1.0, 1.0 + p)
        for what, into in (('space', space_in), ('echo', echo_in)):
            line, level = automation(song, track, what), track.sends[what]
            if not line and level == 0.0:
                continue
            for n in range(end):
                if line:
                    level = line.at(n)
                into[0][n] += left[n] * level
                into[1][n] += right[n] * level
        stems.append((left, right))
    mix = ([0.0] * end, [0.0] * end)
    for left, right in stems:
        for n in range(end):
            mix[0][n] += left[n]
            mix[1][n] += right[n]
    returns = (('space', space_in, Reverb(0.8, 0.5, 1.0, RATE, 2)),
               ('echo', echo_in, Delay(0.0, 0.4, 1.0, RATE, 2, size=song.frame(750))))
    for what, into, effect in returns:
        if not any(t.sends[what] != 0.0 or t.points[what] for t in song.tracks):
            continue  # it would add 0 to every frame
        frame = [0.0, 0.0]
        for n in range(end):
            frame[0], frame[1] = into[0][n], into[1][n]
            effect.step(frame)
            mix[0][n] += frame[0]
            mix[1][n] += frame[1]
    return stems, mix


def wav(channels, start, end):
    """A stereo 32-bit float WAV file of frames start to end - 1, each sample
    rounded to the nearest f32, with the plain 44-byte header."""
    data = array.array('f', [0.0]) * (2 * (end - start))
    data[0::2] = array.array('f', channels[0][start:end])
    data[1::2] = array.array('f', channels[1][start:end])
    if sys.byteorder == 'big':
        data.byteswap()
    body = data.tobytes()
    return bs1770.header(2, RATE, 'float', 32, len(body)) + body


# ---------------------------------------------------------------- the program

# The commands check.py runs, in this order, in a fresh copy of the fixtures.

# Too big to keep in git (1 MB): the checker writes it into its work
# folder before the commands run.
GENERATED = {'too_many_notes.txt': 'tempo 120\nbars 1\ntrack d kit\n' + 'note d 0 1 1 1\n' * 65537}

COMMANDS = [
    ['song.txt', 'song.wav', 'drums', 'song_drums.wav', 'bass', 'song_bass.wav', 'keys', 'song_keys.wav',
     'perc', 'song_perc.wav'],
    ['steal.txt', 'steal.wav'],
    ['edge/edges.txt', 'edges.wav', 'hats', 'edges_hats.wav', 'quiet', 'edges_quiet.wav'],
    ['plain.txt', 'plain.wav', 'beat', 'plain_beat.wav', 'beat', 'plain_beat_2.wav'],
    ['bad_word.txt', 'bad.wav'],
    ['bad_number.txt', 'bad.wav'],
    ['bad_range.txt', 'bad.wav'],
    ['bad_length.txt', 'bad.wav'],
    ['bad_order.txt', 'bad.wav'],
    ['bad_kind.txt', 'bad.wav'],
    ['bad_name.txt', 'bad.wav'],
    ['bad_twice.txt', 'bad.wav'],
    ['bad_tracks.txt', 'bad.wav'],
    ['bad_effect.txt', 'bad.wav'],
    ['bad_effects.txt', 'bad.wav'],
    ['bad_choke.txt', 'bad.wav'],
    ['bad_crlf.txt', 'bad.wav'],
    ['too_many_notes.txt', 'bad.wav'],
    ['past_end.txt', 'bad.wav'],
    ['bad_bounce.txt', 'bad.wav'],
    ['first_error.txt', 'bad.wav'],
    ['no_tempo.txt', 'bad.wav'],
    ['no_bars.txt', 'bad.wav'],
    ['past_end_sample.txt', 'bad.wav'],
    ['missing_sample.txt', 'bad.wav'],
    ['not_a_wav.txt', 'bad.wav'],
    ['low_rate.txt', 'bad.wav'],
    ['eight_bit.txt', 'bad.wav'],
    ['missing.txt', 'bad.wav'],
    ['plain.txt', 'bad.wav', 'guitar', 'bad_guitar.wav'],
    ['plain.txt', 'plain.txt'],
    ['plain.txt', 'bad.wav', 'beat', 'song.txt'],
    ['plain.txt', 'twice.wav', 'beat', 'twice.wav'],
    ['plain.txt', 'no_folder/bad.wav'],
    ['plain.txt'],
    ['plain.txt', 'bad.wav', 'beat'],
    ['song.txt', 'bad.wav', 'drums', 'a.wav', 'bass', 'b.wav', 'keys', 'c.wav', 'perc', 'd.wav', 'drums', 'e.wav'],
    [],
]

_renders = {}


def plan(folder, args):
    """What `engine ARGS` prints and its exit status, run in `folder`, and
    for a render (song, sounds, the stems' tracks, the outputs). Nothing is
    rendered here."""
    if len(args) < 2 or len(args) % 2 or len(args) > 2 + 2 * MAX_STEMS:
        return USAGE + '\n', 2, None
    try:
        with open(os.path.join(folder, args[0]), 'rb') as f:
            text = f.read().decode('latin-1')
    except OSError:
        return "can't open the project\n", 1, None
    try:
        song = parse(text)
        sounds = load_samples(song, folder, args[0])
    except ProjectError as e:
        return e.text + '\n', 1, None
    stems = []
    for name in args[2::2]:
        if name not in song.by_name:
            return 'no track %s\n' % name, 1, None
        stems.append(song.tracks.index(song.by_name[name]))
    outputs, taken = [args[1]] + args[3::2], []
    for out in outputs:
        path = os.path.normpath(os.path.join(folder, out))
        if os.path.lexists(path) or path in taken or not os.path.isdir(os.path.dirname(path)):
            return "can't write %s\n" % out, 1, None
        taken.append(path)
    start, end = song.bounced()
    return 'wrote %d frames\n' % (end - start), 0, (song, sounds, stems, outputs, text)


def expected(folder, args):
    """What the brief says `engine ARGS` prints and its exit status, and when
    it writes, {OUTPUT: the file's bytes}, MIX first."""
    out, status, job = plan(folder, args)
    if job is None:
        return out, status, None
    song, sounds, stems, outputs, text = job
    start, end = song.bounced()
    key = (os.path.abspath(os.path.join(folder, args[0])), text, end)
    if key not in _renders:
        _renders.clear()
        _renders[key] = render(song, sounds, end)
    tracks, mix = _renders[key]
    files = {outputs[0]: wav(mix, start, end)}
    for path, i in zip(outputs[1:], stems):
        files[path] = wav(tracks[i], start, end)
    return out, status, files


def main(argv):
    """Runs as the program would: prints one line, writes the outputs, and
    exits with the brief's status."""
    out, status, files = expected(os.getcwd(), argv)
    made = []
    if files is not None:
        for name, data in files.items():
            try:
                fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
            except OSError:
                for m in made:
                    os.remove(m)
                out, status = "can't write %s\n" % name, 1
                break
            made.append(name)
            with os.fdopen(fd, 'wb') as f:
                f.write(data)
    sys.stdout.write(out)
    sys.stdout.flush()
    sys.exit(status)


if __name__ == '__main__':
    main(sys.argv[1:])
