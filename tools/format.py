"""Print a MotL program in its stored form, or in any view of it.

    python3 -I tools/format.py FILE.motl ...           rewrite files in the stored form
    python3 -I tools/format.py --check FILE|DIR ...    list files not in the stored form; exit 1 if any
    python3 -I tools/format.py --print FILE            print the stored form
    python3 -I tools/format.py --indent N --width W FILE   print a view: N spaces a block, lines up to W
    python3 -I tools/format.py --markdown FILE.md ...  put the ```motl blocks of documents in the stored form

Whitespace means nothing to the compilers (SPEC.md section 4.1). What a
program's files hold is the stored form this tool prints from the syntax
tree: one space of indentation a block, one statement per line, the
spacing of SPEC.md section 4.2, a blank line between items, comments where
they were, and no labels section 8.1 leaves out. An editor shows the same
tree another way with --indent and --width, and saving goes back through
this tool, so the files always hold the stored form.

A file that doesn't parse is left as it is: there is no tree to print.
`--check` reports such files only with --strict. So is a file with a line
`// format: off`, like a test that whitespace means nothing, and a test
that expects an error the stored form would remove (FIXED_BY_FORMAT).
"""
import os
import re
import sys

# ---------------------------------------------------------------- lexing

TOKEN = re.compile(r'''
    (?P<space>[ \n]+)
  | (?P<comment>//[^\n]*)
  | (?P<float>(?:0|[1-9][0-9]*)\.[0-9]+(?![A-Za-z0-9_.]))
  | (?P<int>(?:0x[0-9a-f]+|0o[0-7]+|0b[01]+|0|[1-9][0-9]*)(?![A-Za-z0-9_]))
  | (?P<ident>[a-z][a-z0-9_]*(?![A-Za-z0-9_]))
  | (?P<string>"(?:[^"\\\n]|\\.)*")
  | (?P<punct>[(),:;.=]|_(?![A-Za-z0-9_]))
''', re.X)

KEYWORDS = set('''function takes returns fails let mutable set to if then else while do for in match when end break
continue return fail true false none some public use struct choice constant inout sink test convert truncate bitcast
as array slice optional of at from'''.split())

OPERATIONS = set('''add subtract multiply divide divide_truncate divide_floor remainder modulo wrap_add wrap_subtract
wrap_multiply negate bit_and bit_or bit_exclusive_or bit_not shift_left shift_right fused_multiply_add equal not_equal
less less_or_equal greater greater_or_equal and or not'''.split())


class Tok:
    __slots__ = ('kind', 'text', 'line', 'col', 'idx')

    def __init__(self, kind, text, line, col, idx):
        self.kind, self.text, self.line, self.col, self.idx = kind, text, line, col, idx


class Unparsed(Exception):
    pass


def lex(src):
    toks, comments = [], []
    pos, line, col = 0, 1, 1
    while pos < len(src):
        m = TOKEN.match(src, pos)
        if not m:
            raise Unparsed('cannot lex %r at %d:%d' % (src[pos], line, col))
        kind, text = m.lastgroup, m.group()
        if kind == 'comment':
            comments.append((len(toks), line, text))
        elif kind != 'space':
            if kind == 'ident' and text in KEYWORDS:
                kind = 'kw'
            toks.append(Tok(kind, text, line, col, len(toks)))
        for ch in text:
            if ch == '\n':
                line, col = line + 1, 1
            else:
                col += 1
        pos = m.end()
    toks.append(Tok('eof', '', line, col, len(toks)))
    return toks, comments


# ---------------------------------------------------------------- parsing to lines

class Parser:
    """Parses the grammar of SPEC.md section 4 into lines: (depth, kind,
    tokens), where a token is (text, index of the source token or None).
    kind is 'line', or 'blank' between items."""

    def __init__(self, toks):
        self.toks, self.i = toks, 0
        self.lines = []

    # tokens
    def peek(self, k=0):
        return self.toks[min(self.i + k, len(self.toks) - 1)]

    def at(self, text):
        t = self.peek()
        return t.kind in ('kw', 'punct') and t.text == text

    def take(self, text=None):
        t = self.peek()
        if t.kind == 'eof' or (text is not None and not (t.kind in ('kw', 'punct') and t.text == text)):
            raise Unparsed('expected %s at %d:%d, found %r' % (text, t.line, t.col, t.text))
        self.i += 1
        return (t.text, t.idx)

    def name(self):
        t = self.peek()
        if t.kind != 'ident':
            raise Unparsed('expected a name at %d:%d, found %r' % (t.line, t.col, t.text))
        self.i += 1
        return (t.text, t.idx)

    def line(self, depth, toks):
        self.lines.append((depth, 'line', toks))

    # file
    def file(self):
        while self.at('use'):
            r = [self.take(), self.name()]
            while self.at('.'):
                r += [self.take(), self.name()]
            self.line(0, r + [self.take(';')])
        first = True
        while self.peek().kind != 'eof':
            if self.lines and (first or True):
                self.lines.append((0, 'blank', []))
            first = False
            self.item()

    def item(self):
        r = [self.take()] if self.at('public') else []
        if self.at('function'):
            r += [self.take(), self.name()]
            if self.at('takes'):
                r.append(self.take())
                while True:
                    if self.at('inout') or self.at('sink'):
                        r.append(self.take())
                    r += [self.name(), self.take(':')] + self.type()
                    if not self.at(','):
                        break
                    r.append(self.take())
            if self.at('returns'):
                r += [self.take()] + self.type()
            if self.at('fails'):
                r += [self.take()] + self.type()
            self.line(0, r)
            self.body(1)
            self.end(0, 'function')
        elif self.at('struct') or self.at('choice'):
            word = self.peek().text
            r += [self.take(), self.name()]
            self.line(0, r)
            while not self.at('end'):
                if word == 'struct':
                    self.line(1, [self.name(), self.take(':')] + self.type())
                else:
                    self.line(1, [self.name()])
            self.end(0, word)
        elif self.at('constant'):
            r += [self.take(), self.name(), self.take(':')] + self.type() + [self.take('=')] + self.expr()
            self.line(0, r + [self.take(';')])
        elif self.at('test') and not r:
            t = self.take()
            if self.peek().kind != 'string':
                raise Unparsed('test description')
            self.i += 1
            self.line(0, [t, (self.toks[self.i - 1].text, self.i - 1)])
            self.body(1)
            self.end(0, 'test')
        else:
            t = self.peek()
            raise Unparsed('item at %d:%d' % (t.line, t.col))

    def type(self):
        if self.at('array'):
            r = [self.take()]
            t = self.peek()
            if t.kind != 'int':
                raise Unparsed('array size')
            self.i += 1
            return r + [(t.text, t.idx), self.take('of')] + self.type()
        if self.at('slice'):
            return [self.take(), self.take('of')] + self.type()
        if self.at('optional'):
            return [self.take()] + self.type()
        r = [self.name()]
        if self.at('.'):
            r += [self.take(), self.name()]
        return r

    def body(self, depth, stops=()):
        while not self.at('end') and not any(self.at(s) for s in stops):
            if self.peek().kind == 'eof':
                raise Unparsed('end of file inside a block')
            self.statement(depth)

    def end(self, depth, word):
        self.line(depth, [self.take('end'), self.take(word)])

    def else_clause(self, depth, head):
        head = head + [self.take('else')]
        if self.at('as'):
            head += [self.take(), self.name()]
        self.line(depth, head)
        self.body(depth + 1)
        self.end(depth, 'else')

    def statement(self, d):
        t = self.peek()
        if self.at('let') or self.at('mutable'):
            r = [self.take(), self.name(), self.take(':')] + self.type() + [self.take('=')] + self.expr()
            if self.at('else'):
                self.else_clause(d, r)
            else:
                self.line(d, r + [self.take(';')])
        elif self.at('set'):
            r = [self.take()] + self.place() + [self.take('to')] + self.expr()
            self.line(d, r + [self.take(';')])
        elif self.at('_'):
            self.line(d, [self.take(), self.take('=')] + self.expr() + [self.take(';')])
        elif self.at('if'):
            head = [self.take()]
            while True:
                self.line(d, head + self.expr() + [self.take('then')])
                self.body(d + 1, ('else',))
                if not self.at('else'):
                    break
                if self.peek(1).kind == 'kw' and self.peek(1).text == 'if':
                    head = [self.take(), self.take()]
                    continue
                self.line(d, [self.take()])
                self.body(d + 1)
                break
            self.end(d, 'if')
        elif self.at('while'):
            self.line(d, [self.take()] + self.expr() + [self.take('do')])
            self.body(d + 1)
            self.end(d, 'while')
        elif self.at('for'):
            r = [self.take(), self.name(), self.take('in')] + self.expr() + [self.take('to')] + self.expr()
            self.line(d, r + [self.take('do')])
            self.body(d + 1)
            self.end(d, 'for')
        elif self.at('match'):
            self.line(d, [self.take()] + self.expr())
            while self.at('when'):
                r = [self.take()] + self.expr()
                while self.at(','):
                    r += [self.take()] + self.expr()
                self.line(d + 1, r + [self.take('then')])
                self.body(d + 2, ('when', 'else'))
            if self.at('else'):
                self.line(d + 1, [self.take()])
                self.body(d + 2)
            self.end(d, 'match')
        elif self.at('return'):
            r = [self.take()]
            if not self.at(';'):
                r += self.expr()
            self.line(d, r + [self.take(';')])
        elif self.at('fail'):
            self.line(d, [self.take()] + self.expr() + [self.take(';')])
        elif self.at('break') or self.at('continue'):
            self.line(d, [self.take(), self.take(';')])
        elif t.kind == 'ident':
            names = [self.name()]
            while self.at('.'):
                names += [self.take(), self.name()]
            r = names + self.args(names)
            if self.at('else'):
                self.else_clause(d, r)
            else:
                self.line(d, r + [self.take(';')])
        else:
            raise Unparsed('statement at %d:%d' % (t.line, t.col))

    # expressions
    def place(self):
        r = [self.name()]
        while self.at('.'):
            r += [self.take(), self.name()]
        return r + self.place_rest()

    def place_rest(self):
        r = []
        while self.at('at'):
            r += [self.take()] + self.index()
            while self.at('.'):
                r += [self.take(), self.name()]
        if self.at('from'):
            r += [self.take()] + self.expr() + [self.take('to')] + self.expr()
        return r

    def index(self):
        t = self.peek()
        if t.kind == 'int':
            self.i += 1
            return [(t.text, t.idx)]
        r = [self.name()]
        if self.at('('):
            r += self.args(r)
        return r

    def name_tail(self, first):
        names = [first]
        while self.at('.'):
            names += [self.take(), self.name()]
        if self.at('('):
            return names + self.args(names)
        return names + self.place_rest()

    def expr(self):
        t = self.peek()
        if t.kind == 'ident':
            return self.name_tail(self.name())
        return self.value()

    def value(self):
        t = self.peek()
        if t.kind in ('int', 'float', 'string'):
            self.i += 1
            return [(t.text, t.idx)]
        if self.at('true') or self.at('false') or self.at('none'):
            return [self.take()]
        if self.at('some'):
            return [self.take()] + self.expr()
        if self.at('convert') or self.at('truncate') or self.at('bitcast'):
            return [self.take()] + self.expr() + [self.take('to')] + self.type()
        if self.at('array'):
            r = [self.take(), self.take('(')] + self.expr()
            while self.at(','):
                r += [self.take()] + self.expr()
            return r + [self.take(')')]
        raise Unparsed('value at %d:%d, found %r' % (t.line, t.col, t.text))

    def args(self, callee):
        """( args ), with the labels SPEC.md section 8.1 leaves out removed:
        every label of an operation, and a label whose value is a variable of
        the same name."""
        operation = len(callee) == 1 and callee[0][0] in OPERATIONS
        r = [self.take('(')]
        if self.at(')'):
            return r + [self.take()]
        while True:
            label = None
            if self.peek().kind == 'ident' and self.peek(1).kind == 'punct' and self.peek(1).text == ':':
                label = [self.name(), self.take(':')]
            mode = [self.take()] if self.at('inout') or self.at('sink') else []
            value = self.expr()
            if label and (operation or (len(value) == 1 and value[0][0] == label[0][0])):
                label = None
            r += (label or []) + mode + value
            if self.at(')'):
                return r + [self.take()]
            r.append(self.take(','))


# ---------------------------------------------------------------- printing

def gap(a, b):
    """The spaces between tokens a and b on one line (SPEC.md section 4.2)."""
    if b in (',', ';', ':', ')', '.') or a in ('(', '.'):
        return 0
    if b == '(' and (a == 'array' or (re.match(r'[a-z][a-z0-9_]*$', a) and a not in KEYWORDS)):
        return 0
    return 1


# Where a long line may break in a view: after these tokens, or before these words.
BREAK_AFTER = {'(', ',', '='}
BREAK_BEFORE = {'then', 'do', 'else', 'returns', 'fails', 'takes'}


def span(row):
    return sum(len(t) for t, _ in row) + sum(gap(row[j - 1][0], row[j][0]) for j in range(1, len(row)))


def wrap(items, lead, cont, width):
    """Split one line's tokens into rows no wider than width where it can.
    A row may end after `(`, `,` or `=`, or before then, do, else, returns,
    fails or takes. If breaking after a top-level `=` lets the value fit on
    one row, that is the break. Otherwise it is, of the breaks that fit, the
    one least deep inside parentheses, and of those the latest; a break
    before a word is the last resort, and if none fits, the earliest."""
    rows, rest, col = [], list(items), lead
    while rest and col + span(rest) > width:
        depth, marks, words, equals = 0, [], [], []
        for k, (txt, _) in enumerate(rest[:-1]):
            if txt == '(':
                depth += 1
            elif txt == ')':
                depth -= 1
            if txt in BREAK_AFTER:
                marks.append((depth, k))
                if txt == '=' and depth == 0:
                    equals.append(k)
            elif rest[k + 1][0] in BREAK_BEFORE:
                words.append(k)
        fits = lambda k: col + span(rest[:k + 1]) <= width
        pick = None
        for k in equals:
            if fits(k) and cont + span(rest[k + 1:]) <= width:
                pick = k
        if pick is None:
            ok = [(d, k) for d, k in marks if fits(k)]
            if ok:
                least = min(d for d, _ in ok)
                pick = max(k for d, k in ok if d == least)
            else:
                ok = [k for k in words if fits(k)]
                pick = max(ok) if ok else min([k for _, k in marks] + words, default=None)
        if pick is None:
            break
        rows.append(rest[:pick + 1])
        rest = rest[pick + 1:]
        col = cont
    rows.append(rest)
    return rows


def render(toks, comments, lines, indent=1, width=None):
    """The text; a map from source token index to its (line, col) there; and
    for each line of the text, the source line it begins, or 0 for a blank
    line or one that continues a wrapped line."""
    out, origin, pos = [], [], {}

    def put(text, line):
        out.append(text)
        origin.append(line)

    own = sorted(c for c in comments if c[0] == 0 or toks[c[0] - 1].line != c[1])
    trailing = {}
    for c in comments:
        if c not in own:
            trailing.setdefault(c[0] - 1, []).append(c[2])
    oi = 0
    for depth, kind, items in lines:
        if kind == 'blank':
            if out and out[-1] != '':
                put('', 0)
            continue
        first = min((o for _, o in items if o is not None), default=None)
        while oi < len(own) and first is not None and own[oi][0] <= first:
            put(' ' * (indent * depth) + own[oi][2], own[oi][1])
            oi += 1
        lead = indent * depth
        cont = lead + 2 * max(indent, 1)
        rows = wrap(items, lead, cont, width) if width else [list(items)]
        trail = []
        for r, row in enumerate(rows):
            line_no = len(out) + 1
            col = lead if r == 0 else cont
            s = ' ' * col
            for j, (txt, old) in enumerate(row):
                if j:
                    g = gap(row[j - 1][0], txt)
                    s += ' ' * g
                    col += g
                if old is not None:
                    pos[old] = (line_no, col + 1)
                    trail += trailing.pop(old, [])
                s += txt
                col += len(txt)
            put(s, toks[row[0][1]].line if r == 0 and row and row[0][1] is not None else 0)
        for c in trail:
            out[-1] += ' ' + c
    while oi < len(own):
        put(own[oi][2], own[oi][1])
        oi += 1
    for cs in trailing.values():
        for c in cs:
            put(c, 0)
    while out and out[-1] == '':
        out.pop()
        origin.pop()
    return '\n'.join(out) + '\n', pos, origin


def parse(src):
    toks, comments = lex(src)
    p = Parser(toks)
    p.file()
    return toks, comments, p.lines


def stored(src):
    """The stored form of a program, and the map from (line, col) of each
    source token to its place in that form."""
    toks, comments, lines = parse(src)
    text, pos, _ = render(toks, comments, lines)
    return text, {(toks[i].line, toks[i].col): v for i, v in pos.items()}


def view(src, indent, width):
    """A view of a program: its text, and for each of its lines the line of
    src that line begins (0 for a blank or continued line)."""
    toks, comments, lines = parse(src)
    text, _, origin = render(toks, comments, lines, indent, width)
    return text, origin


# ---------------------------------------------------------------- files

# Errors that printing the stored form removes: a corpus test expecting one
# is kept as written.
FIXED_BY_FORMAT = {'bad_whitespace', 'wrong_label'}

EXPECT = re.compile(r'^// expect: error (\S+) (\d+)(?::(\d+))?$')


def format_text(src):
    """The stored form of a file's text, with its `// expect: error` header
    moved to where the same token now stands."""
    text, posmap = stored(src)
    first = src.split('\n', 1)[0]
    m = EXPECT.match(first)
    if m and m.group(3):
        old = (int(m.group(2)), int(m.group(3)))
        if old in posmap:
            new = posmap[old]
            lines = text.split('\n')
            lines[0] = '// expect: error %s %d:%d' % (m.group(1), new[0], new[1])
            text = '\n'.join(lines)
    return text


def format_block(code):
    """A code block in a document: a whole program, or statements. None if
    it is neither, or is meant to show an error."""
    try:
        return stored(code)[0]
    except Unparsed:
        pass
    try:
        text = stored('function main\n' + code + 'end function\n')[0]
        lines = text.split('\n')[1:-2]
        return '\n'.join(line[1:] for line in lines) + '\n'
    except Unparsed:
        pass
    try:  # a function's first line alone
        text = stored(code + 'end function\n')[0]
        return text[:-len('end function\n')]
    except Unparsed:
        return None


FENCE = re.compile(r'^```motl\n(.*?)^```$', re.S | re.M)


def format_markdown(src):
    return FENCE.sub(lambda m: '```motl\n' + (format_block(m.group(1)) or m.group(1)) + '```', src)


def files(paths):
    for p in paths:
        if os.path.isdir(p):
            for root, _, names in os.walk(p):
                for n in sorted(names):
                    if n.endswith('.motl'):
                        yield os.path.join(root, n)
        else:
            yield p


def main(argv):
    indent = width = None
    args = []
    check = show = strict = markdown = False
    it = iter(argv)
    for a in it:
        if a == '--indent':
            indent = int(next(it))
        elif a == '--width':
            width = int(next(it))
        elif a == '--check':
            check = True
        elif a == '--print':
            show = True
        elif a == '--strict':
            strict = True
        elif a == '--markdown':
            markdown = True
        else:
            args.append(a)
    if indent is not None or width is not None:
        for path in args:
            sys.stdout.write(view(open(path, encoding='utf-8').read(), indent or 1, width)[0])
        return 0
    if markdown:
        bad = 0
        for path in args:
            src = open(path, encoding='utf-8').read()
            text = format_markdown(src)
            if check and text != src:
                print('%s: a code block is not in the stored form' % path)
                bad += 1
            elif not check and text != src:
                with open(path, 'w', encoding='utf-8') as f:
                    f.write(text)
        return 1 if bad else 0
    bad = 0
    for path in files(args):
        try:
            src = open(path, encoding='utf-8').read()
        except UnicodeDecodeError:
            continue
        m = EXPECT.match(src.split('\n', 1)[0])
        if '\n// format: off\n' in src or (m and m.group(1) in FIXED_BY_FORMAT):
            continue
        try:
            text = format_text(src)
        except Unparsed as e:
            if strict:
                print('%s: does not parse: %s' % (path, e))
                bad += 1
            continue
        if show:
            sys.stdout.write(text)
        elif check:
            if text != src:
                print('%s: not in the stored form' % path)
                bad += 1
        elif text != src:
            with open(path, 'w', encoding='utf-8') as f:
                f.write(text)
    if check:
        print('format: %s' % ('every file is in the stored form' if not bad else '%d files to format' % bad))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
