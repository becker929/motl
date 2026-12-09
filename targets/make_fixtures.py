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
import polysynth  # noqa: E402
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


parser_fixtures()
graph_fixtures()
game_fixtures()
http_fixtures()
wav_fixtures()
render_fixtures()
effects_fixtures()
realtime_fixtures()
print('wrote the fixtures')
