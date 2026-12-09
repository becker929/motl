"""The reference for the song target (targets/song/README.md): the engine
target's projects, plus audio clips, groups, sidechains, effects on the
main with a limiter, each kit pad's tune, volume and pan, and automation of
any effect's numbers, rendered to a stereo mix and stems.

Standard library only. check.py runs the commands below against a program
and computes what each should write with this file; make_fixtures.py writes
output.expected with it.

    python3 -I targets/song.py PROJECT MIX [NAME STEM]...

Every engine project renders here to the same bytes as engine.py renders
it. What engine.py already does is used from it: the number formats, the
effects target's effects streamed one frame at a time, the realtime
target's synthesizer, automation lines, the returns and the WAV writer.
"""
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # siblings, under python3 -I
import bs1770  # noqa: E402
import effects  # noqa: E402
import engine  # noqa: E402

RATE = engine.RATE
USAGE = 'usage: song PROJECT MIX [NAME STEM]...'
MAX_TRACKS, MAX_BARS, MAX_EFFECTS = 64, 512, 8
MAX_NOTES, MAX_CLIPS, MAX_POINTS = 65536, 65536, 65536
EVERY = 128        # automated effect numbers, like a synth's cutoff, are read at frames 0, 128, 256, ...
LOOKAHEAD = 48     # frames a limiter looks ahead, and delays its signal by
LONGEST = 96000    # frames of a delay's line when its time is automated: 2000 ms
FADE = engine.FADE
KINDS = ('kit', 'synth', 'audio', 'group')
RETURNS = ('space', 'echo')
SETTINGS = engine.SETTINGS
PADS = {'tune': (-48, 48), 'volume': (-70, 6), 'pan': (-1, 1)}
# Each effect's numbers in the order of its line, with their ranges: the
# effects target's (effects.parse), and the limiter's. An eq's type isn't one.
NUMBERS = {
    'eq': ((20, 20000), (-24, 24), (0.1, 10)),
    'compress': ((-60, 0), (1, 20), (0.1, 500), (1, 5000), (0, 24)),
    'saturate': ((0, 36), (0, 1)),
    'delay': ((1, 2000), (0, 0.95), (0, 1)),
    'reverb': ((0, 1), (0, 1), (0, 1)),
    'limit': ((-30, 0), (1, 5000)),
}

ProjectError = engine.ProjectError
bad, whole, thousandths, hundredths, decimal = engine.bad, engine.whole, engine.thousandths, engine.hundredths, engine.decimal


def gain_of(decibels):
    """A fader's, a pad's or a clip's gain: 10^(dB/20), or 0 at -70."""
    return 0.0 if decibels <= -70.0 else math.pow(10.0, decibels / 20.0)


# ---------------------------------------------------------------- the effects, streamed and retuned
#
# engine.py's streaming effects, each with update(numbers...), which works
# out what the effect keeps from its numbers exactly as its constructor
# does. An automated effect is updated every 128 frames.

class Eq(engine.Eq):
    def __init__(self, kind, frequency, gain, q, rate, channels):
        super().__init__(kind, frequency, gain, q, rate, channels)
        self.kind, self.rate = kind, rate

    def update(self, frequency, gain, q):
        self.coefficients = effects.eq_coefficients(self.kind, frequency, gain, q, self.rate)


class Compress(engine.Compress):
    """With `listen`, a sidechain: the detector hears the key's frames in
    place of its own input, one a step, from frame 0."""
    key = None

    def __init__(self, threshold, ratio, attack, release, makeup, rate, channels):
        super().__init__(threshold, ratio, attack, release, makeup, rate, channels)
        self.rate = rate

    def update(self, threshold, ratio, attack, release, makeup):
        self.up = math.exp(-1.0 / (attack * self.rate / 1000.0))
        self.down = math.exp(-1.0 / (release * self.rate / 1000.0))
        self.slope = 1.0 - 1.0 / ratio
        self.threshold, self.makeup = threshold, makeup

    def listen(self, left, right):
        self.key, self.n = (left, right), 0

    def step(self, frame):
        if self.key is None:
            engine.Compress.step(self, frame)
            return
        n = self.n
        self.n = n + 1
        peak = 0.0
        for v in (self.key[0][n], self.key[1][n]):
            peak = max(peak, abs(v))
        level = 20.0 * math.log10(peak) if peak > 0.00001 else -100.0
        want = max(0.0, level - self.threshold) * self.slope
        coefficient = self.up if want > self.reduction else self.down
        self.reduction = coefficient * self.reduction + (1.0 - coefficient) * want
        gain = math.pow(10.0, (self.makeup - self.reduction) / 20.0)
        for c in range(len(frame)):
            frame[c] = frame[c] * gain


class Saturate(engine.Saturate):
    def update(self, drive, mix):
        self.g = math.pow(10.0, drive / 20.0)
        self.top = math.tanh(self.g)
        self.mix = mix


class Delay(engine.Delay):
    """A delay whose time is automated (`moving`) keeps 96000 frames a
    channel and reads `size` frames back; with `size` frames of line, that
    is engine.Delay's arithmetic, frame for frame."""

    def __init__(self, time, feedback, mix, rate, channels, moving=False):
        super().__init__(time, feedback, mix, rate, channels)
        self.rate, self.room = rate, None
        if moving:
            self.room = LONGEST
            self.lines = [[0.0] * LONGEST for _ in range(channels)]

    def update(self, time, feedback, mix):
        self.size = math.floor(time * self.rate / 1000.0)
        self.feedback, self.mix = feedback, mix

    def step(self, frame):
        if self.room is None:
            engine.Delay.step(self, frame)
            return
        at, feedback, mix = self.at, self.feedback, self.mix
        back = (at - self.size) % self.room
        for c, line in enumerate(self.lines):
            v = frame[c]
            late = line[back]
            line[at] = v + feedback * late
            frame[c] = (1.0 - mix) * v + mix * late
        self.at = (at + 1) % self.room


class Reverb(engine.Reverb):
    def update(self, size, damping, mix):
        self.feedback = size * 0.28 + 0.7
        self.damp = damping * 0.4
        self.mix = mix


class Limit:
    """A lookahead peak limiter. Its output is its input 48 frames late,
    times a gain that is never above the smallest of the last 49 frames'
    targets, so the frame it lets out is never above the ceiling (but for
    the rounding of the last multiplication)."""

    def __init__(self, ceiling, release, rate, channels):
        self.rate = rate
        self.update(ceiling, release)
        self.lines = [[0.0] * LOOKAHEAD for _ in range(channels)]
        self.at = 0
        self.targets = [1.0] * (LOOKAHEAD + 1)
        self.t = 0
        self.gain = 1.0

    def update(self, ceiling, release):
        self.ceiling = math.pow(10.0, ceiling / 20.0)
        self.release = math.exp(-1.0 / (release * self.rate / 1000.0))

    def step(self, frame):
        peak = 0.0
        for v in frame:
            peak = max(peak, abs(v))
        self.targets[self.t] = self.ceiling / peak if peak > self.ceiling else 1.0
        self.t = (self.t + 1) % (LOOKAHEAD + 1)
        want = min(self.targets)
        self.gain = min(want, self.release * self.gain + (1.0 - self.release) * want)
        at, gain = self.at, self.gain
        for c, line in enumerate(self.lines):
            late = line[at]
            line[at] = frame[c]
            frame[c] = late * gain
        self.at = (at + 1) % LOOKAHEAD


def numbers(effect):
    """An effect's numbers, from its line's tuple (an eq's type left out)."""
    return effect[2:] if effect[0] == 'eq' else effect[1:]


def make_effect(effect, rate=RATE, channels=2, moving=False):
    kind, args = effect[0], effect[1:]
    if kind == 'eq':
        return Eq(*args, rate, channels)
    if kind == 'compress':
        return Compress(*args, rate, channels)
    if kind == 'saturate':
        return Saturate(*args, rate, channels)
    if kind == 'delay':
        return Delay(*args, rate, channels, moving=moving)
    if kind == 'reverb':
        return Reverb(*args, rate, channels)
    return Limit(*args, rate, channels)


def stream(chain, w, retune=False):
    """effects.run, one frame at a time with song.py's effects: what
    check.py compares with it. With retune, every effect is worked out again
    from its own numbers every 128 frames, and a delay keeps 96000 frames as
    an automated one does; that must change nothing."""
    channels = [list(x) for x in w.samples]
    chain = [(make_effect(e, w.rate, w.channels, moving=retune and e[0] == 'delay'), numbers(e)) for e in chain]
    frame = [0.0] * w.channels
    for n in range(w.frames()):
        if retune and n % EVERY == 0:
            for e, values in chain:
                e.update(*values)
        for c, x in enumerate(channels):
            frame[c] = x[n]
        for e, _ in chain:
            e.step(frame)
        for c, x in enumerate(channels):
            x[n] = frame[c]
    return channels


# ---------------------------------------------------------------- the project

def effect_line(words, line):
    """`effect NAME KIND ...`'s KIND and the rest: (the effect's tuple, the
    key's name or None). `limit` is new; `compress` may end in `key SOURCE`;
    every other line is read as a chain line, as engine reads it."""
    if words[0] == 'limit' and len(words) == 3:
        return ('limit', decimal(words[1], -30, 0, line), decimal(words[2], 1, 5000, line)), None
    if words[0] == 'compress' and len(words) == 8 and words[6] == 'key':
        return engine.effect_line(words[:6], line), words[7]
    return engine.effect_line(words, line), None


class Track(engine.Track):
    def __init__(self, name, kind, index):
        super().__init__(name, kind)
        self.index = index      # its place among the track lines
        self.pads = {}          # pitch: {'tune': semitones, 'volume': dB, 'pan': pan}
        self.clips = []         # (start, FILE, gain in dB, line), start in thousandths
        self.route = None       # the group it is routed to
        self.members = []       # a group's tracks
        self.keys = []          # for each effect in the chain, its key's track or None
        self.effect_points = {}  # (effect, number), both from 1: [(beat, line, value)]


class Main:
    """The main: a chain of effects, and their automation, and nothing else."""

    def __init__(self):
        self.name, self.kind = 'main', 'main'
        self.chain, self.keys, self.effect_points = [], [], {}


class Song(engine.Song):
    def __init__(self):
        super().__init__()
        self.main = Main()


def needs(track):
    """What a track needs worked out before it, each frame: a group's
    tracks, and its keys."""
    return track.members + [k for k in track.keys if k is not None]


def depends(a, b):
    """Whether a needs b, through any number of steps."""
    seen, todo = set(), list(needs(a))
    while todo:
        t = todo.pop()
        if t is b:
            return True
        if t.index not in seen:
            seen.add(t.index)
            todo.extend(needs(t))
    return False


def parse(text):
    """The song, or ProjectError, in engine.parse's order: every line on
    its own first, in order; then tempo and bars; then the notes, clips and
    the bounce against the song's length, in the order of their lines."""
    song = Song()
    notes = clips = points = 0
    for k, raw in enumerate(text.split('\n'), 1):
        words = [w for w in raw.split(' ') if w != '']
        if not words or words[0].startswith('#'):
            continue
        head, n = words[0], len(words)
        if head == 'tempo' and n == 2:
            song.tempo = hundredths(words[1], k)
        elif head == 'bars' and n == 2:
            song.bars = whole(words[1], 1, MAX_BARS, k)
        elif head == 'bounce' and n == 3:
            first, last = whole(words[1], 1, MAX_BARS, k), whole(words[2], 1, MAX_BARS, k)
            if first > last:
                raise bad(k)
            song.bounce = (first, last, k)
        elif head == 'track' and n == 3:
            name, kind = words[1], words[2]
            if not engine.NAME.fullmatch(name) or name in RETURNS or name in song.by_name or \
                    kind not in KINDS or len(song.tracks) == MAX_TRACKS:
                raise bad(k)
            track = Track(name, kind, len(song.tracks))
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
            elif head == 'pad' and n == 5 and track.kind == 'kit' and words[3] in PADS:
                pitch = whole(words[2], 0, 127, k)
                value = decimal(words[4], *PADS[words[3]], k)
                if pitch not in track.samples:
                    raise bad(k)
                track.pads.setdefault(pitch, {})[words[3]] = value
            elif head == 'note' and n == 6 and track.kind in ('kit', 'synth'):
                start, length = thousandths(words[2], k), thousandths(words[3], k)
                pitch, velocity = whole(words[4], 0, 127, k), whole(words[5], 1, 127, k)
                if length == 0 or notes == MAX_NOTES:
                    raise bad(k)
                notes += 1
                track.notes.append((start, length, pitch, velocity, k))
            elif head == 'clip' and n == 5 and track.kind == 'audio':
                start, gain = thousandths(words[2], k), decimal(words[4], -70, 24, k)
                if clips == MAX_CLIPS:
                    raise bad(k)
                clips += 1
                track.clips.append((start, words[3], gain, k))
            elif head == 'route' and n == 3:
                group = song.by_name.get(words[2])
                if group is None or group.kind != 'group' or group is track or track.route is not None or \
                        depends(track, group):
                    raise bad(k)
                track.route = group
                group.members.append(track)
            elif head == 'effect' and n >= 3:
                add_effect(song, track, words[2:], k)
            elif head == 'volume' and n == 3:
                track.volume = decimal(words[2], -70, 6, k)
            elif head == 'pan' and n == 3:
                track.pan = decimal(words[2], -1, 1, k)
            elif head == 'send' and n == 4 and words[2] in RETURNS:
                track.sends[words[2]] = decimal(words[3], 0, 1, k)
            elif head == 'automate' and n == 5 and words[2] in SETTINGS and \
                    (words[2] != 'cutoff' or track.kind == 'synth'):
                beat = thousandths(words[3], k)
                value = decimal(words[4], *engine.RANGES[words[2]], k)
                if points == MAX_POINTS:
                    raise bad(k)
                points += 1
                track.points[words[2]].append((beat, k, value))
            elif head == 'automate' and n == 7 and words[2] == 'effect':
                automate_effect(track, words[3:], k, points)
                points += 1
            else:
                raise bad(k)
        elif n >= 2 and words[1] == 'main':  # no track is named main: the main
            if head == 'effect' and n >= 3:
                add_effect(song, song.main, words[2:], k)
            elif head == 'automate' and n == 7 and words[2] == 'effect':
                automate_effect(song.main, words[3:], k, points)
                points += 1
            else:
                raise bad(k)
        else:
            raise bad(k)
    if song.tempo is None:
        raise ProjectError('bad project: no tempo')
    if song.bars is None:
        raise ProjectError('bad project: no bars')
    end = 4000 * song.bars
    late = [line for t in song.tracks for (start, _, _, _, line) in t.notes if start >= end]
    late += [line for t in song.tracks for (start, _, _, line) in t.clips if start >= end]
    if song.bounce and song.bounce[1] > song.bars:
        late.append(song.bounce[2])
    if late:
        raise bad(min(late))
    return song


def add_effect(song, owner, words, k):
    """The next effect in owner's chain (a track or the main), and its key."""
    effect, key = effect_line(words, k)
    if len(owner.chain) == MAX_EFFECTS:
        raise bad(k)
    source = None
    if key is not None:
        source = song.by_name.get(key)
        if source is None or source is owner or (owner is not song.main and depends(source, owner)):
            raise bad(k)
    owner.chain.append(effect)
    owner.keys.append(source)


def automate_effect(owner, words, k, points):
    """`automate NAME effect INDEX NUMBER BEAT VALUE`'s last four words."""
    index, number = whole(words[0], 1, MAX_EFFECTS, k), whole(words[1], 1, 5, k)
    beat = thousandths(words[2], k)
    if index > len(owner.chain):
        raise bad(k)
    ranges = NUMBERS[owner.chain[index - 1][0]]
    if number > len(ranges):
        raise bad(k)
    value = decimal(words[3], *ranges[number - 1], k)
    if points == MAX_POINTS:
        raise bad(k)
    owner.effect_points.setdefault((index, number), []).append((beat, k, value))


def load_files(song, folder, project):
    """Every sample and clip line's file, in the order of the lines:
    {line: (left, right)}, the same list twice for a mono file, read as
    engine reads a sample: at PROJECT's path up to its last `/`, then FILE."""
    prefix = os.fsencode(project[:project.rfind('/') + 1])
    wanted = [(line, word, 'sample') for t in song.tracks for word, line in t.samples.values()]
    wanted += [(line, word, 'clip') for t in song.tracks for _, word, _, line in t.clips]
    sounds, read = {}, {}
    for line, word, what in sorted(wanted):
        path = prefix + word.encode('latin-1')  # the line's own bytes
        if not path.startswith(b'/'):
            path = os.path.join(os.fsencode(folder), path)
        if path not in read:
            try:
                w = bs1770.read_wav(path)
                read[path] = (w.samples[0], w.samples[-1]) if w.rate == RATE else None
            except (OSError, bs1770.WavError):
                read[path] = None
        if read[path] is None:
            raise ProjectError('bad %s at line %d' % (what, line))
        sounds[line] = read[path]
    return sounds


# ---------------------------------------------------------------- rendering

def kit(song, track, sounds, end):
    """A kit's frames 0 to end - 1, as engine.kit makes them, with each
    pad's tune, volume and pan. A pad's volume is in each sound's gain, its
    pan in two more factors. A tuned pad reads its sample at k x ratio for
    the sound's k-th frame, between two frames in a straight line."""
    left, right = [0.0] * end, [0.0] * end
    events = sorted((song.frame(start), line, pitch, velocity) for start, _, pitch, velocity, line in track.notes)
    files = {pitch: sounds[line] for pitch, (_, line) in track.samples.items()}
    pads = {}
    for pitch in files:
        pad = track.pads.get(pitch, {})
        tune, pan = pad.get('tune', 0.0), pad.get('pan', 0.0)
        ratio = math.pow(2.0, tune / 12.0) if tune != 0.0 else None
        pads[pitch] = (ratio, gain_of(pad.get('volume', 0.0)), min(1.0, 1.0 - pan), min(1.0, 1.0 + pan))
    # 2 * pitch (fading) or 2 * pitch + 1 (playing): [left, right, k, gain, fade, ratio, pan left, pan right]
    slots = {}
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
                    ratio, volume, pan_left, pan_right = pads[pitch]
                    slots[2 * pitch + 1] = [files[pitch][0], files[pitch][1], 0, velocity / 127.0 * volume, 0,
                                            ratio, pan_left, pan_right]
                e += 1
            order = sorted(slots)
        if not order:
            continue
        l = r = 0.0
        done = []
        for key in order:
            sound = slots[key]
            at, gain, ratio = sound[2], sound[3], sound[5]
            length = len(sound[0])
            if ratio is None:
                a = sound[0][at] * gain
                b = sound[1][at] * gain
                over = at + 1 >= length
            else:
                place = at * ratio
                i = math.floor(place)
                f = place - i
                x, y = sound[0][i], (sound[0][i + 1] if i + 1 < length else 0.0)
                a = (x + (y - x) * f) * gain
                x, y = sound[1][i], (sound[1][i + 1] if i + 1 < length else 0.0)
                b = (x + (y - x) * f) * gain
                over = (at + 1) * ratio >= length
            a = a * sound[6]
            b = b * sound[7]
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
            if over and key not in done:
                done.append(key)
        left[n], right[n] = l, r
        if done:
            for key in done:
                del slots[key]
            order = sorted(slots)
    return left, right


def audio(song, track, sounds, end):
    """An audio track's frames 0 to end - 1: each clip's file from the frame
    of its beat, times its gain, added in the order of the clip lines."""
    left, right = [0.0] * end, [0.0] * end
    for start, _, decibels, line in track.clips:
        first, g = song.frame(start), gain_of(decibels)
        file_left, file_right = sounds[line]
        for k in range(min(len(file_left), end - first)):
            left[first + k] += file_left[k] * g
            right[first + k] += file_right[k] * g
    return left, right


def order(song):
    """The tracks in an order where each comes after what it needs: the
    first track in line order whose needs are all worked out, again and
    again. Any such order gives the same frames."""
    done, out = set(), []
    while len(out) < len(song.tracks):
        for t in song.tracks:
            if t.index not in done and all(d.index in done for d in needs(t)):
                done.add(t.index)
                out.append(t)
                break
    return out


def run_chain(song, owner, left, right, end, heard):
    """owner's effects over its frames, in place: keys hear `heard`, and
    automated numbers are read every 128 frames, before the frame."""
    if not owner.chain:
        return
    chain, tuned = [], []
    for i, (effect, source) in enumerate(zip(owner.chain, owner.keys), 1):
        lines = sorted((number, engine.Automation(song, pts)) for (index, number), pts in owner.effect_points.items()
                       if index == i)
        e = make_effect(effect, moving=effect[0] == 'delay' and any(number == 1 for number, _ in lines))
        if source is not None:
            e.listen(*heard[source.index])
        chain.append(e)
        if lines:
            tuned.append((e, numbers(effect), lines))
    frame = [0.0, 0.0]
    for n in range(end):
        if tuned and n % EVERY == 0:
            for e, values, lines in tuned:
                values = list(values)
                for number, line in lines:
                    values[number - 1] = line.at(n)
                e.update(*values)
        frame[0], frame[1] = left[n], right[n]
        for e in chain:
            e.step(frame)
        left[n], right[n] = frame


def compensation(song):
    """The frames MIX is moved earlier by: 48 for each limiter on the main,
    so that a limited mix lines up with its stems. A limiter anywhere else
    is not made up for."""
    return LOOKAHEAD * sum(1 for effect in song.main.chain if effect[0] == 'limit')


def render(song, sounds, end):
    """Frames 0 to end - 1: (stems, returns, mix). A track's stem is its
    frames after its fader and balance; a return's, what it adds to the mix."""
    heard = {}  # a key's track: its frames after its chain and fader
    keyed = {k.index for t in song.tracks + [song.main] for k in t.keys if k is not None}
    stems = [None] * len(song.tracks)
    for track in order(song):
        if track.kind == 'kit':
            left, right = kit(song, track, sounds, end)
        elif track.kind == 'synth':
            left, right = engine.synth(song, track, end)
        elif track.kind == 'audio':
            left, right = audio(song, track, sounds, end)
        else:  # a group sums its tracks' stems, in the order of the track lines
            left, right = [0.0] * end, [0.0] * end
            for member in sorted(track.members, key=lambda t: t.index):
                member_left, member_right = stems[member.index]
                for n in range(end):
                    left[n] += member_left[n]
                    right[n] += member_right[n]
        run_chain(song, track, left, right, end, heard)
        volume, pan = engine.automation(song, track, 'volume'), engine.automation(song, track, 'pan')
        gain, p = gain_of(track.volume), track.pan
        faded = ([0.0] * end, [0.0] * end) if track.index in keyed else None
        for n in range(end):
            if volume:
                gain = gain_of(volume.at(n))
            if pan:
                p = pan.at(n)
            a, b = left[n] * gain, right[n] * gain
            if faded:
                faded[0][n], faded[1][n] = a, b
            left[n] = a * min(1.0, 1.0 - p)
            right[n] = b * min(1.0, 1.0 + p)
        if faded:
            heard[track.index] = faded
        stems[track.index] = (left, right)
    inputs = {what: ([0.0] * end, [0.0] * end) for what in RETURNS}
    for track in song.tracks:  # the sends, in the order of the track lines
        left, right = stems[track.index]
        for what in RETURNS:
            line, level, into = engine.automation(song, track, what), track.sends[what], inputs[what]
            if not line and level == 0.0:
                continue
            for n in range(end):
                if line:
                    level = line.at(n)
                into[0][n] += left[n] * level
                into[1][n] += right[n] * level
    returns = {}
    for what, effect in (('space', engine.Reverb(0.8, 0.5, 1.0, RATE, 2)),
                         ('echo', engine.Delay(0.0, 0.4, 1.0, RATE, 2, size=song.frame(750)))):
        left, right = inputs[what]
        if any(t.sends[what] != 0.0 or t.points[what] for t in song.tracks):
            frame = [0.0, 0.0]
            for n in range(end):
                frame[0], frame[1] = left[n], right[n]
                effect.step(frame)
                left[n], right[n] = frame
        # else its input is 0 throughout, and so is what it makes
        returns[what] = (left, right)
    mix = ([0.0] * end, [0.0] * end)
    for left, right in [stems[t.index] for t in song.tracks if t.route is None] + [returns['space'], returns['echo']]:
        for n in range(end):
            mix[0][n] += left[n]
            mix[1][n] += right[n]
    run_chain(song, song.main, mix[0], mix[1], end, heard)
    return stems, returns, mix


# ---------------------------------------------------------------- the program

# Too big to keep in git: the checker writes them into its work folder
# before the commands run.
GENERATED = {
    'too_many_clips.txt': '# 65537 clips.\ntempo 120\nbars 1\ntrack a audio\n' + 'clip a 0 audio/pad.wav 0\n' * 65537,
    'too_many_points.txt': '# 65537 points, the effects\' among them.\ntempo 120\nbars 1\ntrack a audio\n'
                           'effect a saturate 3 1\n' + 'automate a volume 0 -3\n' * 32768 +
                           'automate a effect 1 1 0 6\n' * 32769,
}

# The commands check.py runs, in this order, in a fresh copy of the fixtures.
COMMANDS = [
    ['song.txt', 'song.wav', 'kick', 'song_kick.wav', 'drums', 'song_drums.wav', 'beat', 'song_beat.wav',
     'bass', 'song_bass.wav', 'collage', 'song_collage.wav', 'space', 'song_space.wav', 'echo', 'song_echo.wav'],
    ['collage.txt', 'collage.wav', 'layers', 'collage_layers.wav', 'chops', 'collage_chops.wav'],
    ['groups.txt', 'groups.wav', 'inner', 'groups_inner.wav', 'middle', 'groups_middle.wav', 'outer',
     'groups_outer.wav', 'empty', 'groups_empty.wav', 'space', 'groups_space.wav'],
    ['sidechain.txt', 'sidechain.wav', 'bass', 'sidechain_bass.wav', 'pads', 'sidechain_pads.wav'],
    ['limit.txt', 'limit.wav', 'loud', 'limit_loud.wav'],
    ['lineup.txt', 'lineup.wav', 'hits', 'lineup_hits.wav', 'crushed', 'lineup_crushed.wav'],
    ['pads.txt', 'pads.wav', 'toms', 'pads_toms.wav'],
    ['automation.txt', 'automation.wav', 'scoop', 'automation_scoop.wav', 'spin', 'automation_spin.wav'],
    ['edge/edges.txt', 'edges.wav', 'main', 'edges_main.wav', 'hush', 'edges_hush.wav', 'echo', 'edges_echo.wav'],
    ['wide.txt', 'wide.wav', 'g1', 'wide_g1.wav', 't64', 'wide_t64.wav'],
    ['bad_audio_note.txt', 'bad.wav'],
    ['bad_clip_kind.txt', 'bad.wav'],
    ['bad_clip_gain.txt', 'bad.wav'],
    ['bad_group_note.txt', 'bad.wav'],
    ['bad_group_cutoff.txt', 'bad.wav'],
    ['bad_route_kind.txt', 'bad.wav'],
    ['bad_route_self.txt', 'bad.wav'],
    ['bad_route_twice.txt', 'bad.wav'],
    ['bad_route_cycle.txt', 'bad.wav'],
    ['bad_route_key.txt', 'bad.wav'],
    ['bad_key_effect.txt', 'bad.wav'],
    ['bad_key_self.txt', 'bad.wav'],
    ['bad_key_cycle.txt', 'bad.wav'],
    ['bad_key_order.txt', 'bad.wav'],
    ['bad_key_return.txt', 'bad.wav'],
    ['bad_key_main.txt', 'bad.wav'],
    ['bad_main.txt', 'bad.wav'],
    ['bad_main_effects.txt', 'bad.wav'],
    ['bad_limit.txt', 'bad.wav'],
    ['bad_pad_pitch.txt', 'bad.wav'],
    ['bad_pad_kind.txt', 'bad.wav'],
    ['bad_pad_word.txt', 'bad.wav'],
    ['bad_pad_range.txt', 'bad.wav'],
    ['bad_automate_index.txt', 'bad.wav'],
    ['bad_automate_number.txt', 'bad.wav'],
    ['bad_automate_order.txt', 'bad.wav'],
    ['bad_automate_range.txt', 'bad.wav'],
    ['bad_automate_main.txt', 'bad.wav'],
    ['bad_bars.txt', 'bad.wav'],
    ['too_many_tracks.txt', 'bad.wav'],
    ['too_many_clips.txt', 'bad.wav'],
    ['too_many_points.txt', 'bad.wav'],
    ['past_end_clip.txt', 'bad.wav'],
    ['missing_clip.txt', 'bad.wav'],
    ['clip_not_a_wav.txt', 'bad.wav'],
    ['clip_low_rate.txt', 'bad.wav'],
    ['clip_first.txt', 'bad.wav'],
    ['long.txt', 'bad.wav'],
    ['song.txt', 'bad.wav', 'main', 'bad_main.wav'],
    ['song.txt', 'bad.wav', 'kick', 'a.wav', 'kick', 'a.wav'],
    ['song.txt', 'bad.wav', 'kick', 'song.txt'],
    ['song.txt'],
    ['song.txt', 'bad.wav', 'kick'],
    [],
]

# engine's commands whose results song changes on purpose: song takes 64
# tracks and any number of stems. Their usage line names song, too.
ENGINE_CHANGES = {
    ('bad_tracks.txt', 'bad.wav'): 'song takes 64 tracks',
    ('song.txt', 'bad.wav', 'drums', 'a.wav', 'bass', 'b.wav', 'keys', 'c.wav', 'perc', 'd.wav', 'drums', 'e.wav'):
        'song takes any number of stems',
}

_renders = {}


def plan(folder, args):
    """What `song ARGS` prints and its exit status, run in `folder`, and
    for a render (song, sounds, the stems' names, the outputs, the text).
    Nothing is rendered here."""
    if len(args) < 2 or len(args) % 2:
        return USAGE + '\n', 2, None
    try:
        with open(os.path.join(folder, args[0]), 'rb') as f:
            text = f.read().decode('latin-1')
    except OSError:
        return "can't open the project\n", 1, None
    try:
        song = parse(text)
        sounds = load_files(song, folder, args[0])
    except ProjectError as e:
        return e.text + '\n', 1, None
    for name in args[2::2]:
        if name not in song.by_name and name not in RETURNS:
            return 'no track %s\n' % name, 1, None
    outputs, taken = [args[1]] + args[3::2], []
    for out in outputs:
        path = os.path.normpath(os.path.join(folder, out))
        if os.path.lexists(path) or path in taken or not os.path.isdir(os.path.dirname(path)):
            return "can't write %s\n" % out, 1, None
        taken.append(path)
    start, end = song.bounced()
    return 'wrote %d frames\n' % (end - start), 0, (song, sounds, args[2::2], outputs, text)


def expected(folder, args):
    """What the brief says `song ARGS` prints and its exit status, and when
    it writes, {OUTPUT: the file's bytes}, MIX first."""
    out, status, job = plan(folder, args)
    if job is None:
        return out, status, None
    song, sounds, names, outputs, text = job
    start, end = song.bounced()
    late = compensation(song)  # the render runs on past the window by it
    key = (os.path.abspath(os.path.join(folder, args[0])), text, end + late)
    if key not in _renders:
        _renders.clear()
        _renders[key] = render(song, sounds, end + late)
    stems, returns, mix = _renders[key]
    files = {outputs[0]: engine.wav(mix, start + late, end + late)}
    for path, name in zip(outputs[1:], names):
        files[path] = engine.wav(returns[name] if name in RETURNS else stems[song.by_name[name].index], start, end)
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
