"""Write the fixtures and expected outputs for the target programs.

    python3 -I targets/make_fixtures.py

The expected outputs come from small reference implementations here, in
Python, written to the exact rules in each target's README; wav_tools's
is targets/bs1770.py. The MP3 fixtures are made separately with ffmpeg
(targets/mp3_to_wav/README.md).
"""
import math
import os
import random
import struct
import sys
import zlib
from collections import deque

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import bs1770  # noqa: E402
import effects  # noqa: E402
import engine  # noqa: E402
import polysynth  # noqa: E402
import song  # noqa: E402
import synth  # noqa: E402


def write(rel, data):
    path = os.path.join(HERE, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'wb' if isinstance(data, bytes) else 'w', **({} if isinstance(data, bytes) else {'newline': ''})) as f:
        f.write(data)


# ---------------------------------------------------------------- parser

class ParseError(Exception):
    def __init__(self, col, msg):
        Exception.__init__(self, msg)
        self.col, self.msg = col, msg


PREC = {'+': 1, '-': 1, '*': 2, '/': 2, '%': 2}


def tdiv(a, b):
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def evaluate(line):
    """The rules in targets/parser/README.md, by shunting-yard."""
    out = []          # postfix: ('num', value) | ('op', ch, col) | ('neg', col)
    ops = []          # ('(', col) | ('op', ch, col) | ('neg', col)
    expect_operand = True
    i = 0
    n = len(line)
    if not line.strip(' '):
        raise ParseError(1, 'empty expression')

    def pop_while(prec):
        while ops and ops[-1][0] != '(':
            top = ops[-1]
            p = 3 if top[0] == 'neg' else PREC[top[1]]
            if p >= prec:
                out.append(ops.pop())
            else:
                break

    while i < n:
        ch = line[i]
        col = i + 1
        if ch == ' ':
            i += 1
            continue
        if expect_operand:
            if ch.isdigit():
                j = i
                while j < n and line[j].isdigit():
                    j += 1
                out.append(('num', int(line[i:j])))
                i = j
                expect_operand = False
                continue
            if ch == '(':
                ops.append(('(', col))
            elif ch == '-':
                ops.append(('neg', col))
            elif ch in '+*/%)':
                raise ParseError(col, 'expected a number')
            else:
                raise ParseError(col, 'unexpected character')
            i += 1
            continue
        if ch in PREC:
            pop_while(PREC[ch])
            ops.append(('op', ch, col))
            expect_operand = True
        elif ch == ')':
            while ops and ops[-1][0] != '(':
                out.append(ops.pop())
            if not ops:
                raise ParseError(col, 'unexpected )')
            ops.pop()
        elif ch.isdigit() or ch == '(':
            raise ParseError(col, 'expected an operator')
        else:
            raise ParseError(col, 'unexpected character')
        i += 1
    if expect_operand:
        raise ParseError(n + 1, 'expected a number')
    while ops:
        top = ops.pop()
        if top[0] == '(':
            # The innermost unclosed parenthesis is the last one pushed.
            raise ParseError(top[1], 'unclosed parenthesis')
        out.append(top)
    stack = []
    for item in out:
        if item[0] == 'num':
            stack.append(item[1])
        elif item[0] == 'neg':
            stack.append(-stack.pop())
        else:
            b, a = stack.pop(), stack.pop()
            op = item[1]
            if op in '/%' and b == 0:
                raise ParseError(item[2], 'division by zero')
            stack.append({'+': a + b, '-': a - b, '*': a * b, '/': tdiv(a, b) if b else 0,
                          '%': (a - b * tdiv(a, b)) if b else 0}[op])
    return stack[0]


def parser_fixtures():
    lines = [
        '1 + 2', '2 * 3 + 4', '2 + 3 * 4', '(2 + 3) * 4', '7 / 2', '-7 / 2', '7 % 3', '-7 % 3', '7 % -3',
        '100 - 99 - 1', '2 * (3 + (4 - 1)) * 2', '-(5)', '- - 3', '-(2 + 3) * -2', '0', '  42  ',
        '12345 * 6789', '1000000000 * 1000000000', '(((1)))', '10 / 3 * 3 + 10 % 3',
        '1 +', '* 2', '(1 + 2', '1 + 2)', '1 2', '4 / (2 - 2)', '1 + a', '', '   ', '((1 + 2) * (3', '5 % 0 + 1 / 0',
        '3 (4)', ')', '9223372036854775807 - 1', '1 + -2', '2 * -(3 - 5)',
    ]
    out = []
    for line in lines:
        try:
            out.append('= %d' % evaluate(line))
        except ParseError as e:
            out.append('error at column %d: %s' % (e.col, e.msg))
    write('parser/fixtures/input.txt', '\n'.join(lines) + '\n')
    write('parser/fixtures/output.expected', '\n'.join(out) + '\n')


# ---------------------------------------------------------------- graph search

def solve_maze(rows):
    h, w = len(rows), len(rows[0])
    start = end = None
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch == 'S':
                start = (y, x)
            elif ch == 'E':
                end = (y, x)
    parent = {start: None}
    q = deque([start])
    while q:
        y, x = q.popleft()
        if (y, x) == end:
            break
        for dy, dx in ((-1, 0), (0, 1), (1, 0), (0, -1)):  # up, right, down, left
            ny, nx = y + dy, x + dx
            if 0 <= ny < h and 0 <= nx < w and rows[ny][nx] != '#' and (ny, nx) not in parent:
                parent[(ny, nx)] = (y, x)
                q.append((ny, nx))
    if end not in parent:
        return None, rows
    grid = [list(r) for r in rows]
    steps = 0
    cur = parent[end]
    while cur != start:
        grid[cur[0]][cur[1]] = '*'
        cur = parent[cur]
        steps += 1
    return steps + 1, [''.join(r) for r in grid]


def graph_fixtures():
    r = random.Random(7)
    mazes = [
        ['S..#....', '.#.#.##.', '.#...#..', '.####.#.', '......#E'],
        ['S.#', '##.', '..E'],
    ]
    w, h = 41, 21
    grid = [['#'] * w for _ in range(h)]

    def carve(y, x):
        stack = [(y, x)]
        grid[y][x] = '.'
        while stack:
            cy, cx = stack[-1]
            dirs = [(-2, 0), (0, 2), (2, 0), (0, -2)]
            r.shuffle(dirs)
            for dy, dx in dirs:
                ny, nx = cy + dy, cx + dx
                if 0 < ny < h - 1 and 0 < nx < w - 1 and grid[ny][nx] == '#':
                    grid[cy + dy // 2][cx + dx // 2] = '.'
                    grid[ny][nx] = '.'
                    stack.append((ny, nx))
                    break
            else:
                stack.pop()
    carve(1, 1)
    for _ in range(40):  # open some walls so there are several routes
        y, x = r.randrange(1, h - 1), r.randrange(1, w - 1)
        grid[y][x] = '.'
    grid[1][1] = 'S'
    grid[h - 2][w - 2] = 'E'
    mazes.append([''.join(row) for row in grid])
    mazes.append(['S', '.', 'E'])
    text, out = [], []
    for i, m in enumerate(mazes, 1):
        text.append('\n'.join(m))
        steps, solved = solve_maze(m)
        if steps is None:
            out.append('maze %d: no path\n' % i)
        else:
            out.append('maze %d: %d steps\n%s\n' % (i, steps, '\n'.join(solved)))
    write('graph_search/fixtures/maze.txt', '\n\n'.join(text) + '\n')
    write('graph_search/fixtures/output.expected', '\n'.join(out))


# ---------------------------------------------------------------- game loop

LIFE_W, LIFE_H = 40, 20


def life_step(g):
    new = [[False] * LIFE_W for _ in range(LIFE_H)]
    for y in range(LIFE_H):
        for x in range(LIFE_W):
            n = sum(g[(y + dy) % LIFE_H][(x + dx) % LIFE_W] for dy in (-1, 0, 1) for dx in (-1, 0, 1) if dy or dx)
            new[y][x] = n == 3 or (g[y][x] and n == 2)
    return new


def game_fixtures():
    r = random.Random(42)
    g = [[False] * LIFE_W for _ in range(LIFE_H)]
    for y, x in ((1, 2), (2, 3), (3, 1), (3, 2), (3, 3)):  # a glider
        g[y][x] = True
    for x in (30, 31, 32):  # a blinker
        g[5][x] = True
    for y, x in ((12, 21), (12, 22), (13, 20), (13, 21), (14, 21)):  # an R-pentomino
        g[y][x] = True
    for _ in range(60):
        g[r.randrange(LIFE_H)][r.randrange(LIFE_W)] = True
    write('game_loop/fixtures/start.txt', '\n'.join(''.join('#' if c else '.' for c in row) for row in g) + '\n')
    out = []
    for gen in range(61):
        if gen % 20 == 0:
            out.append('\n'.join(''.join('#' if c else '.' for c in row) for row in g))
            out.append('generation %d: %d alive\n' % (gen, sum(map(sum, g))))
        g = life_step(g)
    write('game_loop/fixtures/output.expected', '\n'.join(out))


# ---------------------------------------------------------------- http server

def png(width, height):
    raw = b''.join(b'\x00' + bytes((x * 7 + y * 3) % 256 for x in range(width * 3)) for y in range(height))
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)) + \
        chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')


def http_fixtures():
    write('http_server/fixtures/www/index.html', '<!doctype html>\n<title>MotL</title>\n<h1>Served by MotL</h1>\n<p><a href="/docs/notes.txt">notes</a></p>\n')
    write('http_server/fixtures/www/logo.png', png(24, 24))
    write('http_server/fixtures/www/docs/notes.txt', 'One connection at a time.\nEvery error handled where it happens.\n')
    write('http_server/fixtures/secret.txt', 'If you can read this over HTTP, the server let a path escape www.\n')


# ---------------------------------------------------------------- wav_tools

def scaled(samples, lufs, rate):
    """`samples` scaled to `lufs` integrated loudness."""
    w = bs1770.Wav(len(samples), rate, 'float', 32, samples)
    gain = math.pow(10.0, (lufs - bs1770.integrated(w)) / 20.0)
    return [[v * gain for v in ch] for ch in samples]


def voice(rate, seconds):
    """A voice-like tone: a 180 Hz harmonic series, syllables at about 4 Hz,
    the right channel a little different from the left."""
    n = rate * seconds
    left, right = [0.0] * n, [0.0] * n
    for i in range(n):
        t = i / rate
        f = 180.0 * (1.0 + 0.04 * math.sin(2 * math.pi * 0.7 * t))
        tone = sum(math.sin(2 * math.pi * f * h * t) / h for h in range(1, 9))
        envelope = max(0.0, math.sin(2 * math.pi * 3.7 * t)) ** 2 * (0.6 + 0.4 * math.sin(2 * math.pi * 0.3 * t))
        left[i] = tone * envelope
        right[i] = tone * envelope * (0.8 + 0.2 * math.sin(2 * math.pi * 0.5 * t))
    return [left, right]


def drums(rate, seconds):
    """A kick on every beat at 120 BPM, a short noise hat between. One frame
    over the whole seconds, so 24-bit mono data has an odd size."""
    rng = random.Random(1770)
    n = rate * seconds + 1
    out = [0.0] * n
    beat = rate // 2
    for i in range(n):
        t = (i % beat) / rate
        phase = 2 * math.pi * (50.0 * t + 100.0 * (1.0 - math.exp(-t * 30.0)) / 30.0)
        kick = math.sin(phase) * math.exp(-t * 9.0)
        u = ((i + beat // 2) % beat) / rate
        hat = rng.uniform(-1.0, 1.0) * math.exp(-u * 60.0) * 0.25
        out[i] = kick + hat
    return [out]


def pad(rate, seconds, gap):
    """A slow chord, with digital silence from gap[0] to gap[1] seconds."""
    n = rate * seconds
    left, right = [0.0] * n, [0.0] * n
    notes = (220.0, 277.18, 329.63, 440.0)
    for i in range(n):
        t = i / rate
        if gap[0] <= t < gap[1]:
            continue
        swell = min(1.0, (t % 3.0) * 2.0)
        left[i] = sum(math.sin(2 * math.pi * f * t) for f in notes) * swell / 4
        right[i] = sum(math.sin(2 * math.pi * f * 1.003 * t) for f in notes) * swell / 4
    return [left, right]


def quiet_tail(rate):
    """1 s of tone at about -20 LUFS, 2 s at -40, then 60 s of hiss near
    -85: the absolute gate decides whether the -40 part counts."""
    rng = random.Random(85)
    out = []
    for seconds, level in ((1, 0.1), (2, 0.01)):
        out += [level * math.sin(2 * math.pi * 1000.0 * i / rate) for i in range(rate * seconds)]
    out += [rng.gauss(0.0, 0.00006) for _ in range(rate * 60)]
    return [out]


def wav_bytes(w, fmt=None, before=b'', after=b''):
    """A WAV with `before` chunks ahead of fmt, `after` chunks between fmt
    and data, and `fmt` in place of the canonical fmt chunk's body."""
    body = bs1770.encode(w)
    align = w.channels * w.bits // 8
    if fmt is None:
        tag = bs1770.FLOAT if w.kind == 'float' else bs1770.PCM
        fmt = struct.pack('<HHIIHH', tag, w.channels, w.rate, w.rate * align, align, w.bits)
    chunks = before + b'fmt ' + struct.pack('<I', len(fmt)) + fmt + after + b'data' + struct.pack('<I', len(body)) + body
    if len(body) & 1:
        chunks += b'\x00'
    return b'RIFF' + struct.pack('<I', 4 + len(chunks)) + b'WAVE' + chunks


def chunk(cid, data):
    return cid + struct.pack('<I', len(data)) + data + (b'\x00' if len(data) & 1 else b'')


def wav_fixtures():
    d = 'wav_tools/fixtures/'
    voice16 = bs1770.Wav(2, 44100, 'int', 16, scaled(voice(44100, 6), -27.37, 44100))
    write(d + 'voice_16.wav', wav_bytes(voice16))
    kick = drums(48000, 4)
    top = max(abs(v) for v in kick[0])
    kick = [[v * math.pow(10.0, -3.41 / 20.0) / top for v in kick[0]]]  # peak at -3.41 dBFS
    drums24 = bs1770.Wav(1, 48000, 'int', 24, kick)
    # WAVE_FORMAT_EXTENSIBLE, as 24-bit files usually are
    extensible = struct.pack('<HHIIHHHHI', bs1770.EXTENSIBLE, 1, 48000, 48000 * 3, 3, 24, 22, 24, 4) + \
        struct.pack('<H', bs1770.PCM) + bs1770.GUID_TAIL
    write(d + 'drums_24.wav', wav_bytes(drums24, fmt=extensible))
    padf = bs1770.Wav(2, 48000, 'float', 32, scaled(pad(48000, 8, (3.0, 5.0)), -19.62, 48000))
    padf.samples = [[struct.unpack('<f', struct.pack('<f', v))[0] for v in ch] for ch in padf.samples]
    info = chunk(b'LIST', b'INFO' + chunk(b'ISFT', b'make_fixtures.py\x00'))
    write(d + 'pad_float.wav', wav_bytes(padf, before=chunk(b'junk', b'odd'),
                                         after=chunk(b'fact', struct.pack('<I', padf.frames())) + info))
    write(d + 'quiet_tail_16.wav', wav_bytes(bs1770.Wav(1, 8000, 'int', 16, quiet_tail(8000))))
    write(d + 'silence_16.wav', wav_bytes(bs1770.Wav(1, 48000, 'int', 16, [[0.0] * 48000])))
    short = [[0.1 * math.sin(2 * math.pi * 440.0 * i / 48000) for i in range(48000 * 3 // 10)]]
    write(d + 'short_16.wav', wav_bytes(bs1770.Wav(1, 48000, 'int', 16, short)))
    write(d + 'not_a_wav.wav', b'This is not a WAV file.\n')
    eight = struct.pack('<HHIIHH', bs1770.PCM, 1, 8000, 8000, 1, 8)
    write(d + 'eight_bit.wav', b'RIFF' + struct.pack('<I', 4 + 24 + 8 + 800) + b'WAVE' + b'fmt ' +
          struct.pack('<I', 16) + eight + b'data' + struct.pack('<I', 800) + bytes(128 for _ in range(800)))
    lines = []
    for args in bs1770.COMMANDS:
        out, status = bs1770.expected(os.path.join(HERE, d), args)
        lines.append('$ wav_tools %s\n%sexit %d\n' % (' '.join(args), out, status))
    write(d + 'output.expected', '\n'.join(lines))


def render_fixtures():
    """The golden renders of the scores in render/fixtures (written by hand),
    and output.expected."""
    d = 'render/fixtures/'
    for name in ('groove', 'slow'):
        rate, samples = synth.render(open(os.path.join(HERE, d, name + '.txt'), encoding='utf-8').read())
        synth.write(os.path.join(HERE, d, name + '.reference.wav'), rate, samples)
    lines = []
    for args in synth.COMMANDS:
        out, status, _ = synth.expected(os.path.join(HERE, d), args)
        lines.append('$ render %s\n%sexit %d\n' % (' '.join(args), out, status))
    write(d + 'output.expected', '\n'.join(lines))


def effects_fixtures():
    """Two stems, two inputs that fail, and output.expected. The chains in
    effects/fixtures are written by hand."""
    d = 'effects/fixtures/'
    left = synth.render('rate 48000\nlength 16\n0 kick 52 127\n4 kick 52 110\n8 kick 52 127\n12 kick 52 110\n'
                        + ''.join('%d hat %s %d\n' % (k, 'open' if k % 8 == 6 else 'closed', 70 + 4 * k) for k in range(2, 16, 2)))[1]
    right = synth.render('rate 48000\nlength 16\n0 kick 52 127\n4 kick 52 110\n8 kick 52 127\n12 kick 52 110\n'
                         '0 pad 45 8 110\n8 pad 48 8 110\n3 hat closed 60\n11 hat closed 60\n')[1]
    drums = bs1770.Wav(2, 48000, 'int', 24, scaled([left, right], -18.0, 48000))
    write(d + 'drums_24.wav', wav_bytes(drums))
    write(d + 'voice_16.wav', wav_bytes(bs1770.Wav(1, 44100, 'int', 16, scaled(voice(44100, 2)[:1], -20.0, 44100))))
    low = [0.25 * math.sin(2 * math.pi * 440.0 * i / 22050) for i in range(11025)]
    write(d + 'low_rate.wav', wav_bytes(bs1770.Wav(1, 22050, 'int', 16, [low])))
    write(d + 'not_a_wav.wav', b'RIFF, but not really.\n')
    lines = []
    for args in effects.COMMANDS:
        out, status, _ = effects.expected(os.path.join(HERE, d), args)
        lines.append('$ effects %s\n%sexit %d\n' % (' '.join(args), out, status))
    write(d + 'output.expected', '\n'.join(lines))


def realtime_fixtures():
    """The two scores check.py plays, long.txt and quiet.txt, and
    output.expected. The other scores in realtime/fixtures are written by
    hand."""
    d = 'realtime/fixtures/'
    lines = ['# Eight seconds at 120 beats a minute: a bass, four-note chords and a',
             '# fast arpeggio, so up to 16 voices sound at once and some are taken over.',
             'length 8.0', 'cutoff 0 400']
    roots = (45, 41, 48, 43, 45, 41, 50, 52)
    shapes = ((0, 7, 12, 16), (0, 7, 12, 15))
    for bar, root in enumerate(roots):
        at = bar * 1.0
        lines.append('note %g 0.9 %d 110' % (at, root - 12))
        for k, step in enumerate(shapes[bar % 2]):
            lines.append('note %g 0.95 %d %d' % (at, root + 12 + step, 70 + 6 * k))
        for i in range(8):
            key = root + 24 + shapes[bar % 2][i % 4] + 12 * (i // 4)
            lines.append('note %s 0.3 %d %d' % (('%.3f' % (at + i * 0.125)).rstrip('0').rstrip('.'), key, 60 + 5 * i))
        lines.append('cutoff %g %d' % (at + 0.5, 400 + 600 * bar))
    lines += ['volume 6.0 -3', 'volume 7.0 -9.5', '']
    write(d + 'long.txt', '\n'.join(lines))
    write(d + 'quiet.txt', '# No notes: what sounds comes from MIDI.\nlength 4.0\n')
    out = []
    for args in polysynth.COMMANDS:
        text, status, _ = polysynth.expected(os.path.join(HERE, d), args)
        out.append('$ realtime %s\n%sexit %d\n' % (' '.join(args), text, status))
    write(d + 'output.expected', '\n'.join(out))


def drum_sounds(rate):
    """Made-up drum sounds, from formulas, as {name: channels}: nothing
    from Live's library goes in the repo."""
    rng = random.Random(606)

    def noise(n):
        return [rng.uniform(-1.0, 1.0) for _ in range(n)]

    def bright(x):
        """White noise with its lows taken out: each sample less the last."""
        return [0.5 * (v - (x[i - 1] if i else 0.0)) for i, v in enumerate(x)]

    kick, n = [], int(0.3 * rate)
    for i in range(n):
        t = i / rate
        phase = 2.0 * math.pi * (45.0 * t + 110.0 * 0.035 * (1.0 - math.exp(-t / 0.035)))
        kick.append(0.9 * math.exp(-t / 0.08) * math.sin(phase) * min(1.0, i / 48.0))
    snare, n = [[], []], int(0.2 * rate)
    hiss = (noise(n), noise(n))
    for i in range(n):
        t = i / rate
        tone = 0.5 * math.exp(-t / 0.05) * (math.sin(2 * math.pi * 185.0 * t) + 0.5 * math.sin(2 * math.pi * 330.0 * t))
        for c in (0, 1):
            snare[c].append(0.6 * tone + 0.45 * math.exp(-t / 0.07) * hiss[c][i])
    n = int(0.06 * rate)
    closed = [0.7 * math.exp(-i / rate / 0.012) * v for i, v in enumerate(bright(noise(n)))]
    n = int(0.45 * rate)
    opened = [[0.6 * math.exp(-i / rate / 0.12) * v for i, v in enumerate(bright(noise(n)))] for _ in (0, 1)]
    clap, n = [], int(0.18 * rate)
    burst = noise(n)
    for i in range(n):
        t = i / rate
        hit = max((math.exp(-(t - at) / 0.004) for at in (0.0, 0.011, 0.022) if t >= at), default=0.0)
        clap.append(0.8 * max(hit, 0.5 * math.exp(-t / 0.05)) * burst[i])
    rim, n = [[], []], int(0.05 * rate)
    for i in range(n):
        t = i / rate
        v = math.exp(-t / 0.01) * (math.sin(2 * math.pi * 1000.0 * t) + 0.6 * math.sin(2 * math.pi * 1720.0 * t))
        rim[0].append(0.5 * v)
        rim[1].append(0.35 * v)
    return {'kick': [kick], 'snare': snare, 'closed': [closed], 'open': opened, 'clap': [clap], 'rim': rim}


def beat_word(b):
    """A beat as the shortest decimal with up to three places: 2, 0.5, 7.667."""
    return ('%.3f' % b).rstrip('0').rstrip('.')


ENGINE_SONG = '''# Two bars at 172.8 BPM: drums, percussion, a bass and keys, with
# every effect, both returns and every kind of automation.
# Only the second bar is bounced; the first still plays into it.
# At 172.8 BPM the echo's three sixteenths are exactly 12500 frames.
tempo 172.8
bars 2
bounce 2 2

track drums kit
sample drums 36 kit/kick.wav
sample drums 38 kit/snare.wav
sample drums 39 kit/clap.wav
sample drums 42 kit/closed.wav
sample drums 46 kit/open.wav
choke drums 42 46
effect drums eq high_pass 35 0 0.7
effect drums compress -16 4 3 90 2.5
send drums space 0.12
automate drums volume 4 -2
automate drums volume 7.5 -6.5

track perc kit
sample perc 37 kit/rim.wav
sample perc 39 kit/clap.wav
effect perc saturate 9 0.6
effect perc eq low_shelf 300 -4 0.7
send perc echo 0.35
automate perc pan 0 -0.6
automate perc pan 8 0.6

track bass synth
effect bass saturate 6 0.45
effect bass eq low_pass 900 0 0.8
volume bass -4.5
pan bass -0.1
automate bass cutoff 0 250
automate bass cutoff 6 2400

track keys synth
effect keys eq peak 2500 -3 1.5
effect keys delay 210 0.3 0.25
effect keys reverb 0.55 0.4 0.2
volume keys -3
# The echo line counts, not the plain send.
send keys echo 0.9
automate keys echo 5 0.3
automate keys space 4 0
automate keys space 8 0.45
automate keys cutoff 0 800
automate keys cutoff 4.25 3500
automate keys pan 2 0.3
'''

ENGINE_EDGES = '''# Edge cases, in one bar at 300 BPM. The samples are in ../kit, next to
# this project's folder.
tempo 300
bars 1

track hats kit
sample  hats 42 ../kit/closed.wav
sample hats 46   ../kit/open.wav
# 44 has no sample: it is silent, but it still chokes 42 and 46.
choke hats 42 44 46
effect hats eq low_shelf 200 -6 0.7
pan hats -1
volume hats -3
volume hats 2
note hats 0 1 46 127
note hats 0.5 0.25 44 100
note hats 1 0.25 46 120
note hats 1.004 0.25 42 90
# Retriggered within 64 frames: each fading sound gives way to the next.
note hats 2 0.1 42 80
note hats 2.001 0.1 42 81
note hats 2.002 0.1 42 82
# Twice on one frame.
note hats 2.5 0.1 46 100
note hats 2.5 0.1 46 100
# The last beat there is; the tail is cut at the end.
note hats 3.999 1 46 127
send hats echo 1

track kicks kit
sample kicks 36 ../kit/kick.wav
sample kicks 35 ../kit/empty.wav
note kicks 0 1 36 127
note kicks 1 1 35 127
note kicks 1.5 1 37 127
note kicks 2 1 36 100
note kicks 3.9 1 36 127
# Out of order, before the first point and after the last, down to -70.
automate kicks volume 3 6
automate kicks volume 1 -70
automate kicks volume 2 -70
automate kicks volume 0.5 0
automate kicks pan 1.5 -1
automate kicks pan 1.5 1
automate kicks pan 1.5 0.5
automate kicks pan 3 -1
send kicks space 0.3

track quiet synth
volume quiet -70
pan quiet 1
send quiet space 0.5
note quiet 0 4 48 127
note quiet 0 4 55 127

track lead synth
effect lead delay 1 0.95 0.5
effect lead compress -60 20 0.1 1 24
effect lead eq high_shelf 20000 24 10
pan lead 0.4
automate lead pan 1 1
automate lead pan 3 -1
automate lead cutoff 1 6000
automate lead cutoff 2.5 20
automate lead space 0 0.2
send lead echo 0.6
note lead 0 2 60 100
note lead 1.5 10 67 120
note lead 3.999 0.001 72 127'''

ENGINE_ERRORS = {
    # bad project at line N, each for its own reason
    'bad_word.txt': 'tempo 120\nbars 1\ntrack d kit\nswing d 0.5\n',
    'bad_number.txt': 'tempo 120\nbars 1\ntrack d kit\nnote d 0.1250 0.25 36 100\n',
    'bad_range.txt': 'tempo 120\nbars 1\ntrack d kit\nnote d 0 0.25 36 0\n',
    'bad_length.txt': 'tempo 120\nbars 1\ntrack d synth\nnote d 0 0 36 100\n',
    'bad_order.txt': 'tempo 120\nbars 1\nnote d 0 0.25 36 100\ntrack d kit\n',
    'bad_kind.txt': 'tempo 120\nbars 1\ntrack d kit\nautomate d cutoff 0 300\n',
    'bad_name.txt': 'tempo 120\nbars 1\ntrack space kit\n',
    'bad_twice.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 kit/kick.wav\nsample d 36 kit/snare.wav\n',
    'bad_tracks.txt': 'tempo 120\nbars 1\n' + ''.join('track t%d synth\n' % i for i in range(1, 10)),
    'bad_effect.txt': 'tempo 120\nbars 1\ntrack d synth\neffect d reverb 0.5 0.5\n',
    'bad_effects.txt': 'tempo 120\nbars 1\ntrack d synth\n' + 'effect d saturate 1 0.5\n' * 9,
    'bad_choke.txt': 'tempo 120\nbars 1\ntrack d kit\nchoke d 42 46\nchoke d 44 46\n',
    'bad_crlf.txt': '# Lines that end in a carriage return and a newline.\r\ntempo 120\r\nbars 1\r\n',
    # found once every line is read: past the song's end
    'past_end.txt': 'tempo 120\nbars 1\ntrack d kit\nnote d 3.999 1 36 100\nnote d 4 1 36 100\n',
    'bad_bounce.txt': 'tempo 120\nbars 1\nbounce 1 2\n',
    'first_error.txt': 'tempo 120\nbars 1\ntrack d kit\nnote d 4 1 36 100\nbars 2\nbars 1\nbars 0\n',
    'no_tempo.txt': '# No tempo.\nbars 1\ntrack d kit\n',
    'no_bars.txt': 'tempo 120\ntrack d kit\n',
    # bad sample at line N
    'missing_sample.txt': 'tempo 120\nbars 1\ntrack d kit\nnote d 3 1 36 100\nsample d 36 kit/kick.wav\n'
                          'sample d 37 kit/nothing.wav\nsample d 38 bad/not_a_wav.wav\n',
    'past_end_sample.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 37 kit/nothing.wav\nnote d 4 1 36 100\n',
    'not_a_wav.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 bad/not_a_wav.wav\n',
    'low_rate.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 bad/rate_44k.wav\n',
    'eight_bit.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 bad/eight_bit.wav\n',
}


def engine_fixtures():
    """The drum samples, the projects, and output.expected. Every project is
    written here, from the text above and a few loops of notes."""
    d = 'engine/fixtures/'
    rate = 48000
    sounds = drum_sounds(rate)

    def f32(channels):
        return [[struct.unpack('<f', struct.pack('<f', v))[0] for v in c] for c in channels]

    write(d + 'kit/kick.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 16, sounds['kick'])))
    write(d + 'kit/snare.wav', wav_bytes(bs1770.Wav(2, rate, 'int', 24, sounds['snare'])))
    write(d + 'kit/closed.wav', wav_bytes(bs1770.Wav(1, rate, 'float', 32, f32(sounds['closed']))))
    info = chunk(b'LIST', b'INFO' + chunk(b'ISFT', b'make_fixtures.py\x00'))
    write(d + 'kit/open.wav', wav_bytes(bs1770.Wav(2, rate, 'float', 32, f32(sounds['open'])), after=info))
    extensible = struct.pack('<HHIIHHHHI', bs1770.EXTENSIBLE, 1, rate, rate * 3, 3, 24, 22, 24, 4) + \
        struct.pack('<H', bs1770.PCM) + bs1770.GUID_TAIL
    write(d + 'kit/clap.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 24, sounds['clap']), fmt=extensible))
    write(d + 'kit/rim.wav', wav_bytes(bs1770.Wav(2, rate, 'int', 16, sounds['rim'])))
    write(d + 'kit/empty.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 16, [[]])))
    write(d + 'bad/not_a_wav.wav', b'RIFF, but not really.\n')
    write(d + 'bad/rate_44k.wav', wav_bytes(bs1770.Wav(1, 44100, 'int', 16, [sounds['kick'][0][:4410]])))
    eight = struct.pack('<HHIIHH', bs1770.PCM, 1, rate, rate, 1, 8)
    write(d + 'bad/eight_bit.wav', b'RIFF' + struct.pack('<I', 4 + 24 + 8 + 480) + b'WAVE' + b'fmt ' +
          struct.pack('<I', 16) + eight + b'data' + struct.pack('<I', 480) + bytes(128 for _ in range(480)))

    notes = []
    for b in range(8):
        notes.append((b, 'drums', 0.25, 36, 120 if b % 2 == 0 else 112))
        notes.append((b, 'drums', 0.25, 42, 70 + 3 * b))
        if b < 7:
            notes.append((b + 0.5, 'drums', 0.25, 46, 85))
        if b % 2:
            notes.append((b, 'drums', 0.25, 38, 104))
    # an open hat and a closed one on one frame: the later line chokes the earlier
    notes += [(7.5, 'drums', 0.25, 46, 85), (7.5, 'drums', 0.25, 42, 55), (7.667, 'drums', 0.167, 42, 60),
              (7.833, 'drums', 0.167, 42, 65), (6.75, 'drums', 0.25, 42, 60), (3, 'drums', 0.25, 39, 88),
              (7, 'drums', 0.25, 39, 88)]
    for k, b in enumerate((0.75, 1.5, 2.75, 3.25, 4.75, 5.5, 6.75, 7.25)):
        notes.append((b, 'perc', 0.25, 37, 80 + 5 * k))
    notes += [(2.333, 'perc', 0.25, 39, 70), (6.333, 'perc', 0.25, 39, 76)]
    for b, length, key, velocity in ((0, 1, 33, 115), (1, 0.5, 33, 100), (1.5, 0.5, 45, 90), (2, 1, 33, 110),
                                     (3, 0.5, 36, 100), (3.5, 0.5, 38, 100), (4, 0.75, 29, 115), (5, 0.5, 29, 100),
                                     (5.5, 0.5, 41, 90), (6, 1.5, 31, 110), (7.5, 0.5, 31, 100)):
        notes.append((b, 'bass', length, key, velocity))
    for b, chord in ((0, (57, 60, 64, 69)), (2, (55, 60, 64, 67)), (4, (53, 57, 60, 65)), (6, (55, 59, 62, 67))):
        for k, key in enumerate(chord):
            notes.append((b, 'keys', 2 if b == 6 else 1.75, key, 70 + 8 * k))
    lines = ['note %s %s %s %d %d' % (track, beat_word(b), beat_word(length), key, velocity)
             for b, track, length, key, velocity in notes]
    write(d + 'song.txt', ENGINE_SONG + '\n'.join(lines) + '\n')

    lines = ['# More than sixteen notes held on one synth: the oldest voices are taken over.',
             'tempo 200', 'bars 1', 'track pad synth', 'volume pad -8',
             'automate pad cutoff 0 1200', 'automate pad cutoff 2 1200', 'automate pad cutoff 2 4000']
    for i in range(20):
        lines.append('note pad %s %s %d %d' % (beat_word(i * 0.125), beat_word(3.75 - i * 0.125), 40 + 3 * i, 60 + 3 * i))
    lines += ['# Again, while it is held: the voice keeps its phases, filter and envelope.',
              'note pad 2.5 0.5 55 90',
              '# One note ends on the frame the next one starts.',
              'note pad 3 0.5 70 100', 'note pad 3.5 0.25 70 100', '']
    write(d + 'steal.txt', '\n'.join(lines))
    write(d + 'edge/edges.txt', ENGINE_EDGES)

    lines = ['# One bar of drums with nothing set: no bounce, no effects, the defaults.',
             'tempo 140', 'bars 1', 'track beat kit', 'sample beat 36 kit/kick.wav', 'sample beat 38 kit/snare.wav',
             'sample beat 42 kit/closed.wav']
    for k in range(8):
        lines.append('note beat %s 0.5 42 %d' % (beat_word(k * 0.5), 60 + 5 * k))
        if k % 2 == 0:
            lines.append('note beat %s 0.5 %d %d' % (beat_word(k * 0.5), 36 if k % 4 == 0 else 38, 127 - 5 * k))
    write(d + 'plain.txt', '\n'.join(lines))  # no newline at the end
    for name, text in ENGINE_ERRORS.items():
        write(d + name, text)

    out = []
    for name, text in engine.GENERATED.items():  # present only while the expected output is worked out
        write(d + name, text)
    for args in engine.COMMANDS:
        text, status, _ = engine.plan(os.path.join(HERE, d), args)
        out.append('$ engine %s\n%sexit %d\n' % (' '.join(args), text, status))
    for name in engine.GENERATED:
        os.remove(os.path.join(HERE, d, name))
    write(d + 'output.expected', '\n'.join(out))


def song_sounds(rate):
    """Made-up sounds for the song target's clips and its tom, from
    formulas, as {name: channels}: nothing from Live's library."""
    rng = random.Random(707)
    pad, n = [], int(0.75 * rate)
    for i in range(n):
        t = i / rate
        envelope = min(1.0, t / 0.15) * min(1.0, (0.75 - t) / 0.2)
        wobble = 1.0 + 0.004 * math.sin(2 * math.pi * 5.0 * t)
        pad.append(0.3 * envelope * sum(math.sin(2 * math.pi * f * wobble * t) / (k + 1)
                                       for k, f in enumerate((220.0, 261.63, 329.63, 440.0))))
    chop, n = [[], []], int(0.25 * rate)
    for i in range(n):
        t = i / rate
        envelope = min(1.0, t / 0.01) * math.exp(-t / 0.09)
        v = 0.0
        for h in range(1, 30):  # a buzz at 140 Hz, loudest near two formants
            f = 140.0 * h
            weight = math.exp(-((f - 700.0) / 180.0) ** 2) + 0.6 * math.exp(-((f - 1200.0) / 220.0) ** 2)
            v += weight * math.sin(2 * math.pi * f * t)
        chop[0].append(0.35 * envelope * v)
        chop[1].append(0.3 * envelope * v * (1.0 - 0.2 * math.sin(2 * math.pi * 3.0 * t)))
    riser, n = [], int(0.4 * rate)
    low = 0.0
    for i in range(n):
        t = i / rate
        a = 0.02 + 0.5 * (t / 0.4) ** 2  # a one-pole low-pass of noise, opening up
        low += a * (rng.uniform(-1.0, 1.0) - low)
        sweep = math.sin(2 * math.pi * (200.0 * t + 1500.0 * t * t))
        riser.append((0.2 + 0.6 * t / 0.4) * (0.6 * low + 0.25 * sweep))
    blip, n = [[], []], int(0.04 * rate)
    for i in range(n):
        v = math.sin(2 * math.pi * 1000.0 * i / rate) * math.sin(math.pi * i / n)
        blip[0].append(0.5 * v)
        blip[1].append(0.25 * v)
    tom, n = [], int(0.3 * rate)
    for i in range(n):
        t = i / rate
        phase = 2 * math.pi * (110.0 * t + 50.0 * 0.05 * (1.0 - math.exp(-t / 0.05)))
        tom.append(0.8 * math.exp(-t / 0.09) * math.sin(phase) * min(1.0, i / 24.0))
    return {'pad': [pad], 'chop': chop, 'riser': [riser], 'blip': blip, 'tom': [tom]}


SONG_SONG = '''# Two bars at 150 BPM: a kick, hats and a snare in nested groups, a bass
# that ducks under the kick, keys, a collage of clips, and a limited main.
tempo 150
bars 2

track beat group
track drums group
track kick kit
track hats kit
track snare kit
track bass synth
track keys synth
track collage audio
track music group

route drums beat
route kick drums
route hats drums
route snare beat
route bass music
route keys music
route collage music

sample kick 36 kit/kick.wav
# The kick's scooping EQ, automated: a dip that moves and deepens.
effect kick eq peak 300 -6 1.2
automate kick effect 1 1 0 200
automate kick effect 1 1 4 500
automate kick effect 1 2 0 -9
automate kick effect 1 2 8 -2

sample hats 42 kit/closed.wav
sample hats 44 kit/closed.wav
sample hats 46 kit/open.wav
choke hats 42 44 46
pad hats 42 pan -0.3
pad hats 44 tune 5
pad hats 44 pan 0.5
pad hats 46 tune -2.5
pad hats 46 volume -4
effect hats eq high_pass 4000 0 0.7

sample snare 38 kit/snare.wav
pad snare 38 tune -1
send snare space 0.2

effect drums compress -18 3 5 80 2
volume drums -1.5
effect beat saturate 4 0.3
pan beat 0.05

# The bass hears the kick after the kick's EQ and fader.
effect bass saturate 6 0.45
effect bass compress -30 8 0.5 120 0 key kick
volume bass -5

effect keys delay 180 0.25 0.3
send keys echo 0.4
automate keys cutoff 0 600
automate keys cutoff 6 3000

clip collage 0 audio/pad.wav -6
clip collage 2 audio/pad.wav -9
clip collage 1.5 audio/chop.wav 0
clip collage 1.75 audio/chop.wav -3
clip collage 5 audio/riser.wav 2
pan collage -0.25

effect music compress -24 2 10 200 1 key kick
volume music -2
automate music space 0 0
automate music space 8 0.3

effect main eq high_shelf 8000 1.5 0.7
effect main limit -1 60
automate main effect 2 1 4 -1
automate main effect 2 1 8 -3
'''

SONG_COLLAGE = '''# One bar at 120 BPM of clips: overlapping, at one beat, past the end,
# empty, silent, loud, mono and stereo, 16-bit, 24-bit and float.
tempo 120
bars 1
track layers audio
track chops audio
clip layers 0 audio/pad.wav 0
clip layers 0.5 audio/pad.wav -6
# Past the song's end: cut there.
clip layers 3.5 audio/pad.wav -3
clip layers 1 audio/riser.wav 24
clip layers 0.25 kit/empty.wav 0
clip layers 2 audio/blip.wav -70
# Lines, not beats, say the order they are added in.
clip chops 3 audio/chop.wav 0
clip chops 0.333 audio/chop.wav -1.5
clip chops 0.333 audio/blip.wav 6
clip chops 2.5 audio/chop.wav -12.25
clip chops 2.5 audio/chop.wav 0.001
effect chops reverb 0.3 0.5 0.25
volume chops -3
pan layers 0.5
send chops echo 0.5
'''

SONG_GROUPS = '''# One bar at 160 BPM: groups three deep, a group with nothing in it, and
# tracks declared before and after the groups they are routed to.
tempo 160
bars 1
track early synth
track outer group
track middle group
track inner group
track empty group
track hat kit
track bass synth
track pad audio
route inner middle
route middle outer
# A group sums its tracks in the order of the track lines: early, then hat.
route hat inner
route early inner
route bass middle
route pad outer
route empty middle
# A group sums its tracks after their balance.
pan bass -0.35
sample hat 42 kit/closed.wav
sample hat 46 kit/open.wav
choke hat 42 46
clip pad 0 audio/pad.wav -6
clip pad 2 audio/chop.wav -9
effect inner saturate 12 0.5
volume inner -2
automate inner echo 1 0
automate inner echo 3 0.6
effect middle eq low_shelf 200 3 0.7
automate middle volume 0 -6
automate middle volume 2 0
send middle space 0.3
effect outer compress -12 4 2 50 3
automate outer pan 0 -0.5
automate outer pan 4 0.5
effect empty reverb 0.5 0.5 1
volume empty 6
send empty space 1
volume early -8
'''

SONG_SIDECHAIN = '''# One bar at 128 BPM: a bass, a group and the main duck under a kick.
tempo 128
bars 1
# The bass is declared before the kick it hears.
track bass synth
track kick kit
track pads synth
track hats kit
track duck group
track lead synth
track silent kit
route pads duck
route hats duck
sample kick 36 kit/kick.wav
sample hats 42 kit/closed.wav
sample silent 36 kit/kick.wav
effect kick eq low_pass 2000 0 0.7
# The key is after the kick's fader, before its balance.
automate kick volume 0 -12
automate kick volume 3 0
pan kick 0.6
effect bass compress -36 10 0.3 150 2 key kick
effect bass saturate 3 1
effect duck compress -30 4 1 250 0 key kick
# Keyed by a group, whose balance turns down its louder side: the key is
# before that. And keyed by a track that never plays.
effect lead compress -20 6 1 100 0 key duck
pan duck -0.7
effect pads compress -40 20 0.1 10 6 key silent
effect main compress -10 2 5 100 0 key kick
volume lead -6
'''

SONG_LIMIT = '''# One bar at 150 BPM, too loud: limiters on a track, on a kit with its
# release automated, and on the main with its ceiling automated.
tempo 150
bars 1
track loud synth
track drums kit
sample drums 36 kit/kick.wav
sample drums 38 kit/snare.wav
effect loud saturate 24 1
effect loud limit -6 20
volume loud 6
send loud space 0.4
effect drums limit -12 1
automate drums effect 1 2 0 1
automate drums effect 1 2 4 400
volume drums 6
effect main eq low_shelf 100 6 0.7
effect main limit -0.5 80
automate main effect 2 1 0 0
automate main effect 2 1 2 -3
automate main effect 2 1 2 -9
'''

SONG_LINEUP = '''# Three bars at 240 BPM, only the second bounced. Two limiters on the
# main delay it 96 frames, and MIX is moved 96 frames earlier, so its
# hits line up with the unlimited hits stem. The hit that starts bar 3
# comes in those 96 frames: it pulls the main's gain down before the
# window ends. The synth's own limiter is not made up for.
tempo 240
bars 3
bounce 2 2
track hits kit
track bed audio
track crushed synth
sample hits 36 kit/kick.wav
sample hits 38 kit/snare.wav
volume hits 4
clip bed 0 audio/pad.wav 0
clip bed 4 audio/chop.wav -3
clip bed 6.5 audio/riser.wav 0
effect crushed saturate 12 1
effect crushed limit -12 30
volume crushed -3
effect main limit -3 40
effect main saturate 4 0.3
effect main limit -6 150
'''

SONG_PADS = '''# One bar at 120 BPM: pads tuned up and down, turned down and panned.
tempo 120
bars 1
track toms kit
sample toms 41 kit/tom.wav
sample toms 43 kit/tom.wav
sample toms 45 kit/tom.wav
sample toms 47 kit/tom.wav
sample toms 48 kit/snare.wav
sample toms 50 kit/empty.wav
choke toms 41 43
pad toms 41 tune -12
pad toms 41 volume -6
# The last line counts.
pad toms 41 volume -3
pad toms 43 tune -4.5
pad toms 43 pan -1
# A tune of 0 plays as engine plays.
pad toms 45 tune 0
pad toms 45 pan 0.75
pad toms 47 tune 7.123
pad toms 47 volume -70
# Sixteen times as fast.
pad toms 48 tune 48
pad toms 48 pan 1
pad toms 50 tune 3
track deep kit
sample deep 36 kit/kick.wav
# Sixteen times as slow: still playing at the song's end.
pad deep 36 tune -48
pad deep 36 volume 6
note deep 0 1 36 100
'''

SONG_AUTOMATION = '''# Two bars at 200 BPM, the second bounced: every number of every
# effect automated, the kick's scooping EQ among them.
tempo 200
bars 2
bounce 2 2
track spin synth
track scoop kit
effect spin eq peak 1000 0 1
effect spin compress -20 4 10 100 0
effect spin saturate 0 0.5
effect spin delay 100 0.5 0.5
effect spin reverb 0.5 0.5 0.3
effect spin limit -3 50
automate spin effect 1 1 0 200
automate spin effect 1 1 8 8000
automate spin effect 1 2 0 -24
automate spin effect 1 2 4 24
automate spin effect 1 3 0 0.1
automate spin effect 1 3 6 10
automate spin effect 2 1 0 -60
automate spin effect 2 1 8 0
automate spin effect 2 2 0 20
automate spin effect 2 2 7 1
automate spin effect 2 3 0 0.1
automate spin effect 2 3 5 500
automate spin effect 2 4 1 1
automate spin effect 2 4 6 5000
automate spin effect 2 5 2 0
automate spin effect 2 5 3 24
automate spin effect 2 5 4 6
automate spin effect 3 1 0 36
automate spin effect 3 1 8 0
automate spin effect 3 2 0 1
automate spin effect 3 2 8 0
# The delay's time, from 1 ms to 2000 and back.
automate spin effect 4 1 0 1
automate spin effect 4 1 3 2000
automate spin effect 4 1 6 350.5
automate spin effect 4 2 0 0.95
automate spin effect 4 2 8 0
automate spin effect 4 3 0 1
automate spin effect 4 3 8 0.2
# Out of order, two on one beat, and past the end.
automate spin effect 5 1 10 1
automate spin effect 5 1 2 0
automate spin effect 5 1 4 0.2
automate spin effect 5 1 4 0.9
automate spin effect 5 2 0 1
automate spin effect 5 3 0 0
automate spin effect 5 3 8 1
automate spin effect 6 1 0 -30
automate spin effect 6 1 8 0
automate spin effect 6 2 0 5000
automate spin effect 6 2 8 1
volume spin -6
sample scoop 36 kit/kick.wav
effect scoop eq peak 250 -8 2
effect scoop eq high_pass 30 0 0.7
automate scoop effect 1 1 0 120
automate scoop effect 1 1 8 400
automate scoop effect 1 2 4 0
automate scoop effect 1 3 6 0.5
automate scoop effect 2 1 0 20
automate scoop effect 2 1 8 120
'''

SONG_EDGES = '''# Edge cases, in one bar at 300 BPM. The files are in ../kit and
# ../audio, next to this project's folder.
tempo 300
bars 1
# While no track is named main, main is the main.
effect main limit -2 10
automate main effect 1 2 0 5
# engine takes a track named main, and so does song: from here on, main
# is that track.
track main kit
sample main 36 ../kit/kick.wav
effect main saturate 9 0.7
automate main effect 1 1 0 0
automate main effect 1 1 4 30
note main 0 1 36 127
note main 2 1 36 127
send main echo 0.5
# A group with nothing routed to it.
track hush group
effect hush reverb 1 0 1
send hush echo 1
track clips audio
clip clips 0 ../audio/blip.wav 24
clip clips 0 ../kit/empty.wav 0
# The last beat there is: cut at the end.
clip clips 3.999 ../audio/chop.wav 0
track solo kit
sample solo 50 ../kit/tom.wav
sample solo 52 ../kit/empty.wav
# Barely tuned: read between frames.
pad solo 50 tune 0.001
pad solo 52 tune -1
note solo 1 1 50 64
note solo 1.5 1 52 64
note solo 3.999 1 50 127
# Keyed by the track named main; then a key that is silent at the start.
effect solo compress -60 20 0.1 1 24 key main
effect solo compress -40 2 0.1 1 0 key clips
track both group
route solo both
route clips both
effect both limit 0 1
pan both -1
'''

SONG_ERRORS = {
    # bad project at line N, each for its own reason
    'bad_audio_note.txt': 'tempo 120\nbars 1\ntrack a audio\nnote a 0 1 36 100\n',
    'bad_clip_kind.txt': 'tempo 120\nbars 1\ntrack d kit\nclip d 0 audio/pad.wav 0\n',
    'bad_clip_gain.txt': 'tempo 120\nbars 1\ntrack a audio\nclip a 0 audio/pad.wav 24.001\n',
    'bad_group_note.txt': 'tempo 120\nbars 1\ntrack g group\nnote g 0 1 36 100\n',
    'bad_group_cutoff.txt': 'tempo 120\nbars 1\ntrack g group\nautomate g cutoff 0 300\n',
    'bad_route_kind.txt': 'tempo 120\nbars 1\ntrack a synth\ntrack b synth\nroute a b\n',
    'bad_route_self.txt': 'tempo 120\nbars 1\ntrack g group\nroute g g\n',
    'bad_route_twice.txt': 'tempo 120\nbars 1\ntrack g group\ntrack h group\ntrack a synth\nroute a g\nroute a h\n',
    'bad_route_cycle.txt': 'tempo 120\nbars 1\ntrack a group\ntrack b group\ntrack c group\nroute a b\nroute b c\n'
                           'route c a\n',
    'bad_route_key.txt': '# The group would need the bass, and the bass the group.\ntempo 120\nbars 1\ntrack g group\n'
                         'track b synth\neffect b compress -20 4 1 100 0 key g\nroute b g\n',
    'bad_key_effect.txt': 'tempo 120\nbars 1\ntrack k kit\ntrack a synth\neffect a saturate 3 0.5 key k\n',
    'bad_key_self.txt': 'tempo 120\nbars 1\ntrack a synth\neffect a compress -20 4 1 100 0 key a\n',
    'bad_key_cycle.txt': '# A track keyed by its own group.\ntempo 120\nbars 1\ntrack g group\ntrack a synth\nroute a g\n'
                         'effect a compress -20 4 1 100 0 key g\n',
    'bad_key_order.txt': 'tempo 120\nbars 1\ntrack a synth\neffect a compress -20 4 1 100 0 key k\ntrack k kit\n',
    'bad_key_return.txt': 'tempo 120\nbars 1\ntrack a synth\neffect a compress -20 4 1 100 0 key space\n',
    'bad_key_main.txt': 'tempo 120\nbars 1\ntrack a synth\neffect a compress -20 4 1 100 0 key main\n',
    'bad_main.txt': 'tempo 120\nbars 1\neffect main limit -1 50\nvolume main -3\n',
    'bad_main_effects.txt': 'tempo 120\nbars 1\n' + 'effect main saturate 1 0.5\n' * 9,
    'bad_limit.txt': 'tempo 120\nbars 1\neffect main limit 0.5 50\n',
    'bad_pad_pitch.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 kit/kick.wav\npad d 38 tune 2\n',
    'bad_pad_kind.txt': 'tempo 120\nbars 1\ntrack s synth\npad s 36 tune 2\n',
    'bad_pad_word.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 kit/kick.wav\npad d 36 pitch 2\n',
    'bad_pad_range.txt': 'tempo 120\nbars 1\ntrack d kit\nsample d 36 kit/kick.wav\npad d 36 tune 48.001\n',
    'bad_automate_index.txt': 'tempo 120\nbars 1\ntrack a synth\neffect a eq peak 100 0 1\nautomate a effect 2 1 0 100\n',
    'bad_automate_number.txt': '# An eq has three numbers; its type is not one.\ntempo 120\nbars 1\ntrack a synth\n'
                               'effect a eq peak 100 0 1\nautomate a effect 1 4 0 1\n',
    'bad_automate_order.txt': 'tempo 120\nbars 1\ntrack a synth\nautomate a effect 1 1 0 100\neffect a eq peak 100 0 1\n',
    'bad_automate_range.txt': 'tempo 120\nbars 1\ntrack a synth\neffect a saturate 3 0.5\nautomate a effect 1 2 0 1.5\n',
    'bad_automate_main.txt': 'tempo 120\nbars 1\nautomate main effect 1 1 0 0\neffect main limit -1 50\n',
    'bad_bars.txt': 'tempo 120\nbars 513\n',
    'too_many_tracks.txt': 'tempo 120\nbars 1\n' + ''.join('track t%d group\n' % i for i in range(1, 66)),
    # found once every line is read: past the song's end
    'past_end_clip.txt': 'tempo 120\nbars 1\ntrack a audio\ntrack d kit\nclip a 3.999 audio/blip.wav 0\n'
                         'clip a 4 audio/blip.wav 0\nnote d 4 1 36 100\n',
    # bad clip at line N
    'missing_clip.txt': 'tempo 120\nbars 1\ntrack a audio\nclip a 0 audio/pad.wav 0\nclip a 1 audio/nothing.wav 0\n',
    'clip_not_a_wav.txt': 'tempo 120\nbars 1\ntrack a audio\nclip a 0 bad/not_a_wav.wav 0\n',
    'clip_low_rate.txt': 'tempo 120\nbars 1\ntrack a audio\nclip a 0 bad/rate_44k.wav 0\n',
    'clip_first.txt': '# Samples and clips are read in the order of their lines.\ntempo 120\nbars 1\ntrack d kit\n'
                      'track a audio\nsample d 36 kit/kick.wav\nclip a 0 audio/nothing.wav 0\n'
                      'sample d 38 kit/nothing.wav\n',
    'long.txt': '# The longest song there is, and a file that is missing.\ntempo 300\nbars 512\nbounce 512 512\n'
                'track a audio\nclip a 2047.999 audio/blip.wav 0\nclip a 0 audio/missing.wav 0\n',
}


def song_fixtures():
    """The song target's sounds, projects and output.expected. Its kit is
    the engine's made-up drums, byte for byte, and a tom."""
    d = 'song/fixtures/'
    rate = 48000
    drums, sounds = drum_sounds(rate), song_sounds(rate)

    def f32(channels):
        return [[struct.unpack('<f', struct.pack('<f', v))[0] for v in c] for c in channels]

    write(d + 'kit/kick.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 16, drums['kick'])))
    write(d + 'kit/snare.wav', wav_bytes(bs1770.Wav(2, rate, 'int', 24, drums['snare'])))
    write(d + 'kit/closed.wav', wav_bytes(bs1770.Wav(1, rate, 'float', 32, f32(drums['closed']))))
    info = chunk(b'LIST', b'INFO' + chunk(b'ISFT', b'make_fixtures.py\x00'))
    write(d + 'kit/open.wav', wav_bytes(bs1770.Wav(2, rate, 'float', 32, f32(drums['open'])), after=info))
    write(d + 'kit/empty.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 16, [[]])))
    write(d + 'kit/tom.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 24, sounds['tom'])))
    write(d + 'audio/pad.wav', wav_bytes(bs1770.Wav(1, rate, 'int', 16, sounds['pad'])))
    extensible = struct.pack('<HHIIHHHHI', bs1770.EXTENSIBLE, 2, rate, rate * 6, 6, 24, 22, 24, 3) + \
        struct.pack('<H', bs1770.PCM) + bs1770.GUID_TAIL
    write(d + 'audio/chop.wav', wav_bytes(bs1770.Wav(2, rate, 'int', 24, sounds['chop']), fmt=extensible))
    write(d + 'audio/riser.wav', wav_bytes(bs1770.Wav(1, rate, 'float', 32, f32(sounds['riser']))))
    write(d + 'audio/blip.wav', wav_bytes(bs1770.Wav(2, rate, 'int', 16, sounds['blip'])))
    write(d + 'bad/not_a_wav.wav', b'RIFF, but not really.\n')
    write(d + 'bad/rate_44k.wav', wav_bytes(bs1770.Wav(1, 44100, 'int', 16, [drums['kick'][0][:4410]])))

    def notes(rows):
        return '\n'.join('note %s %s %s %d %d' % (track, beat_word(b), beat_word(length), key, velocity)
                         for track, b, length, key, velocity in rows) + '\n'

    rows = []
    for b in range(8):
        rows.append(('kick', b, 0.25, 36, 127 if b % 2 == 0 else 118))
        rows.append(('hats', b + 0.5, 0.25, 46 if b % 4 == 3 else 42, 80 + 4 * b))
        rows.append(('hats', b + 0.25, 0.125, 44, 60))
        if b % 2:
            rows.append(('snare', b, 0.25, 38, 110))
    rows += [('hats', 7.75, 0.25, 46, 90), ('hats', 7.75, 0.25, 42, 70), ('kick', 7.5, 0.25, 36, 90)]
    for b, length, key, velocity in ((0, 0.75, 33, 120), (1, 0.5, 33, 100), (1.5, 0.5, 40, 95), (2, 1, 31, 115),
                                     (3, 0.5, 36, 100), (3.5, 0.5, 38, 100), (4, 0.75, 29, 120), (5, 0.5, 29, 100),
                                     (5.5, 0.5, 41, 90), (6, 1.5, 31, 115), (7.5, 0.5, 33, 100)):
        rows.append(('bass', b, length, key, velocity))
    for b, chord in ((0, (57, 60, 64)), (2, (55, 59, 64)), (4, (53, 57, 60)), (6, (55, 59, 62))):
        for k, key in enumerate(chord):
            rows.append(('keys', b + 0.5, 1.5, key, 70 + 10 * k))
    write(d + 'song.txt', SONG_SONG + notes(rows))
    write(d + 'collage.txt', SONG_COLLAGE)

    rows = [('hat', b * 0.5, 0.25, 46 if b % 4 == 2 else 42, 70 + 5 * b) for b in range(8)]
    rows += [('early', 0, 3, 64, 90), ('early', 1, 2, 67, 80), ('bass', 0, 1.5, 36, 120), ('bass', 2, 1.5, 34, 110)]
    write(d + 'groups.txt', SONG_GROUPS + notes(rows))

    rows = [('kick', b, 0.25, 36, 127) for b in range(4)] + [('kick', 3.5, 0.25, 36, 100)]
    rows += [('hats', b * 0.5 + 0.25, 0.125, 42, 90) for b in range(8)]
    rows += [('bass', 0, 4, 33, 127), ('bass', 2, 2, 45, 100)]
    rows += [('pads', 0, 4, k, 100) for k in (57, 60, 64)]
    rows += [('lead', 0.5, 0.5, 72, 120), ('lead', 1.5, 1, 76, 120), ('lead', 3, 1, 79, 127)]
    write(d + 'sidechain.txt', SONG_SIDECHAIN + notes(rows))

    rows = [('loud', 0, 4, k, 127) for k in (45, 52, 57, 60, 64)]
    rows += [('drums', b, 0.25, 36, 127) for b in range(4)] + [('drums', b + 0.5, 0.25, 38, 120) for b in range(4)]
    write(d + 'limit.txt', SONG_LIMIT + notes(rows))

    rows = [('hits', b, 0.25, 36, 127) for b in range(12)] + [('hits', b + 0.5, 0.25, 38, 110) for b in range(11)]
    rows += [('crushed', b, 1.75, key, 120) for b, key in ((0, 45), (2, 48), (4, 52), (6, 50), (8, 45), (10, 57))]
    write(d + 'lineup.txt', SONG_LINEUP + notes(rows))

    rows = [('toms', 0, 0.5, 41, 120), ('toms', 0.5, 0.5, 43, 110), ('toms', 0.502, 0.5, 41, 100),
            ('toms', 1, 0.5, 45, 127), ('toms', 1.25, 0.5, 47, 127), ('toms', 1.5, 0.5, 48, 127),
            ('toms', 1.5, 0.5, 50, 127), ('toms', 2, 0.25, 43, 90), ('toms', 2.001, 0.25, 43, 95),
            ('toms', 2.75, 0.5, 48, 64), ('toms', 3, 1, 41, 127), ('toms', 3.25, 1, 47, 100)]
    write(d + 'pads.txt', SONG_PADS + notes(rows))

    rows = [('spin', b, 0.75, key, 100) for b, key in enumerate((48, 55, 60, 63, 67, 70, 72, 79))]
    rows += [('scoop', b, 0.25, 36, 127) for b in range(8)] + [('scoop', 6.5, 0.25, 36, 90)]
    write(d + 'automation.txt', SONG_AUTOMATION + notes(rows))
    write(d + 'edge/edges.txt', SONG_EDGES)

    lines = ['# 64 tracks, the most there may be: groups 63 deep, the outermost',
             '# declared first, and a kit at the bottom.', 'tempo 300', 'bars 1']
    lines += ['track g%d group' % i for i in range(1, 64)] + ['track t64 kit']
    lines += ['route g%d g%d' % (i + 1, i) for i in range(1, 63)] + ['route t64 g63']
    lines += ['sample t64 36 kit/kick.wav', 'sample t64 38 kit/snare.wav']
    lines += ['volume g%d %s' % (i, '-0.1' if i % 2 else '0.1') for i in range(1, 64)]
    lines += ['pan g32 0.5', 'effect g40 saturate 6 0.5', 'send g20 space 0.3']
    lines += ['note t64 %s 0.25 %d 120' % (beat_word(b * 0.5), 36 if b % 2 == 0 else 38) for b in range(8)]
    write(d + 'wide.txt', '\n'.join(lines) + '\n')
    for name, text in SONG_ERRORS.items():
        write(d + name, text)

    out = []
    for name, text in song.GENERATED.items():  # present only while the expected output is worked out
        write(d + name, text)
    for args in song.COMMANDS:
        text, status, _ = song.plan(os.path.join(HERE, d), args)
        out.append('$ song %s\n%sexit %d\n' % (' '.join(args), text, status))
    for name in song.GENERATED:
        os.remove(os.path.join(HERE, d, name))
    write(d + 'output.expected', '\n'.join(out))


parser_fixtures()
graph_fixtures()
game_fixtures()
http_fixtures()
wav_fixtures()
render_fixtures()
effects_fixtures()
realtime_fixtures()
engine_fixtures()
song_fixtures()
print('wrote the fixtures')
