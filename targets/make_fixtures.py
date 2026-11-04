"""Write the fixtures and expected outputs for the target programs.

    python3 -I targets/make_fixtures.py

The expected outputs come from small reference implementations here, in
Python, written to the exact rules in each target's README. The MP3
fixtures are made separately with ffmpeg (targets/mp3_to_wav/README.md).
"""
import os
import random
import struct
import zlib
from collections import deque

HERE = os.path.dirname(os.path.abspath(__file__))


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


parser_fixtures()
graph_fixtures()
game_fixtures()
http_fixtures()
print('wrote the fixtures')
