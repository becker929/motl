"""Convert MotL v0.1 source to MotL v0.2 (SPEC.md section 4).

    python3 -I tools/upgrade.py FILE.motl ...        rewrite files in place
    python3 -I tools/upgrade.py --package DIR        rewrite every file of a package
    python3 -I tools/upgrade.py --check FILE.motl    print the result, change nothing

The converter parses v0.1, so the input must be a program v0.1 could parse.
Calls get their parameter names as labels, which needs every signature: a
single file's own functions, a package's functions across its modules, and
the built-ins. The output is in the canonical v0.2 layout.

It also maps positions: every v0.1 token that has a v0.2 counterpart is
recorded, so `// expect: error CODE LINE:COL` headers and package `expect`
files can be moved to where the same token now stands.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import format as motl_format  # noqa: E402

# ---------------------------------------------------------------- v0.1 lexing

TOKEN = re.compile(r'''
    (?P<space>[ \n]+)
  | (?P<comment>//[^\n]*)
  | (?P<float>(?:0|[1-9][0-9]*)\.[0-9]+)
  | (?P<int>0x[0-9a-f]+|0o[0-7]+|0b[01]+|[0-9]+)
  | (?P<ident>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<string>"(?:[^"\\\n]|\\.)*")
  | (?P<punct>\.\.|[()\[\]{},:;.?=])
''', re.X)

KEYWORDS01 = set('''function let mutable if else while for in match when break continue return fail fails
true false none some public use struct choice constant inout sink test as truncate bitcast'''.split())


class Tok:
    __slots__ = ('kind', 'text', 'line', 'col', 'idx')

    def __init__(self, kind, text, line, col, idx):
        self.kind, self.text, self.line, self.col, self.idx = kind, text, line, col, idx

    def __repr__(self):
        return '%s@%d:%d' % (self.text, self.line, self.col)


class ParseError(Exception):
    pass


def lex(src):
    toks, comments = [], []
    pos, line, col = 0, 1, 1
    while pos < len(src):
        m = TOKEN.match(src, pos)
        if not m:
            raise ParseError('cannot lex %r at %d:%d' % (src[pos], line, col))
        kind, text = m.lastgroup, m.group()
        if kind == 'comment':
            comments.append((len(toks), line, col, text))
        elif kind != 'space':
            if kind == 'ident' and text in KEYWORDS01:
                kind = 'kw'
            if kind == 'ident' and text == '_':
                kind = 'punct'
            toks.append(Tok(kind, text, line, col, len(toks)))
        for ch in text:
            if ch == '\n':
                line, col = line + 1, 1
            else:
                col += 1
        pos = m.end()
    toks.append(Tok('eof', '', line, col, len(toks)))
    return toks, comments


# ---------------------------------------------------------------- v0.1 parsing

class Parser:
    def __init__(self, toks):
        self.toks, self.i = toks, 0

    def peek(self, k=0):
        return self.toks[min(self.i + k, len(self.toks) - 1)]

    def at(self, text):
        t = self.peek()
        return t.kind in ('kw', 'punct') and t.text == text

    def next(self):
        t = self.toks[self.i]
        self.i += 1
        return t

    def expect(self, text):
        if not self.at(text):
            raise ParseError('expected %s, found %r' % (text, self.peek()))
        return self.next()

    def ident(self):
        t = self.peek()
        if t.kind != 'ident':
            raise ParseError('expected a name, found %r' % t)
        return self.next()

    # file
    def file(self):
        uses, items = [], []
        while self.at('use'):
            kw = self.next()
            parts = [self.ident()]
            dots = []
            while self.at('.'):
                dots.append(self.next())
                parts.append(self.ident())
            uses.append(('use', kw, parts, dots, self.expect(';')))
        while self.peek().kind != 'eof':
            items.append(self.item())
        return uses, items

    def item(self):
        pub = self.next() if self.at('public') else None
        if self.at('function'):
            return self.function(pub)
        if self.at('struct'):
            kw = self.next()
            name = self.ident()
            lb = self.expect('{')
            fields = []
            while True:
                fn = self.ident()
                colon = self.expect(':')
                fields.append((fn, colon, self.type()))
                if self.at(','):
                    self.next()
                    continue
                break
            return ('struct', pub, kw, name, lb, fields, self.expect('}'))
        if self.at('choice'):
            kw = self.next()
            name = self.ident()
            lb = self.expect('{')
            vs = [self.ident()]
            while self.at(','):
                self.next()
                vs.append(self.ident())
            return ('choice', pub, kw, name, lb, vs, self.expect('}'))
        if self.at('constant'):
            kw = self.next()
            name = self.ident()
            colon = self.expect(':')
            ty = self.type()
            eq = self.expect('=')
            val = self.expr()
            return ('constant', pub, kw, name, colon, ty, eq, val, self.expect(';'))
        if self.at('test') and pub is None:
            kw = self.next()
            desc = self.next()
            if desc.kind != 'string':
                raise ParseError('test description')
            return ('test', kw, desc, self.block())
        raise ParseError('item at %r' % self.peek())

    def function(self, pub):
        kw = self.next()
        name = self.ident()
        lp = self.expect('(')
        params = []
        if not self.at(')'):
            while True:
                mode = self.next() if self.at('inout') or self.at('sink') else None
                pn = self.ident()
                colon = self.expect(':')
                params.append((mode, pn, colon, self.type()))
                if self.at(','):
                    self.next()
                    continue
                break
        rp = self.expect(')')
        ret = fails = None
        if self.at(':'):
            self.next()
            ret = self.type()
        if self.at('fails'):
            fails = (self.next(), self.type())
        return ('function', pub, kw, name, lp, params, rp, ret, fails, self.block())

    def type(self):
        if self.at('['):
            lb = self.next()
            if self.at(']'):
                rb = self.next()
                return ('slice', lb, rb, self.type())
            size = self.next()
            if size.kind != 'int':
                raise ParseError('array size')
            rb = self.expect(']')
            return ('array', lb, size, rb, self.type())
        if self.at('?'):
            q = self.next()
            return ('optional', q, self.type())
        name = self.ident()
        if self.at('.'):
            dot = self.next()
            return ('name', name, dot, self.ident())
        return ('name', name, None, None)

    def block(self):
        lb = self.expect('{')
        stmts = []
        while not self.at('}'):
            if self.peek().kind == 'eof':
                raise ParseError('eof in block')
            stmts.append(self.statement())
        return ('block', lb, stmts, self.next())

    def else_clause(self):
        kw = self.expect('else')
        binding = None
        if self.peek().kind == 'ident' or self.at('_'):
            binding = self.next()
        return ('else', kw, binding, self.block())

    def statement(self):
        t = self.peek()
        if self.at('let') or self.at('mutable'):
            kw = self.next()
            name = self.ident()
            colon = self.expect(':')
            ty = self.type()
            eq = self.expect('=')
            val = self.expr()
            if self.at('else'):
                return ('decl', kw, name, colon, ty, eq, val, None, self.else_clause())
            return ('decl', kw, name, colon, ty, eq, val, self.expect(';'), None)
        if self.at('_'):
            u = self.next()
            eq = self.expect('=')
            val = self.expr()
            return ('discard', u, eq, val, self.expect(';'))
        if self.at('if'):
            return self.if_stmt()
        if self.at('while'):
            kw = self.next()
            cond = self.expr()
            return ('while', kw, cond, self.block())
        if self.at('for'):
            kw = self.next()
            name = self.ident()
            kin = self.expect('in')
            lo = self.expr()
            dd = self.expect('..')
            hi = self.expr()
            return ('for', kw, name, kin, lo, dd, hi, self.block())
        if self.at('match'):
            kw = self.next()
            val = self.expr()
            lb = self.expect('{')
            arms = []
            while self.at('when'):
                w = self.next()
                vals = [self.expr()]
                while self.at(','):
                    self.next()
                    vals.append(self.expr())
                arms.append((w, vals, self.block()))
            els = None
            if self.at('else'):
                els = (self.next(), self.block())
            return ('match', kw, val, lb, arms, els, self.expect('}'))
        if self.at('return'):
            kw = self.next()
            val = None if self.at(';') else self.expr()
            return ('return', kw, val, self.expect(';'))
        if self.at('fail'):
            kw = self.next()
            val = self.expr()
            return ('fail', kw, val, self.expect(';'))
        if self.at('break') or self.at('continue'):
            kw = self.next()
            return ('jump', kw, self.expect(';'))
        if t.kind == 'ident':
            path = self.path()
            if self.at('='):
                eq = self.next()
                val = self.expr()
                return ('assign', path, eq, val, self.expect(';'))
            call = self.call_rest(path)
            if self.at('else'):
                return ('callstmt', call, None, self.else_clause())
            return ('callstmt', call, self.expect(';'), None)
        raise ParseError('statement at %r' % t)

    def if_stmt(self):
        kw = self.next()
        cond = self.expr()
        then = self.block()
        els = None
        if self.at('else'):
            ek = self.next()
            if self.at('if'):
                els = ('elif', ek, self.if_stmt())
            else:
                els = ('else', ek, self.block())
        return ('if', kw, cond, then, els)

    def path(self):
        first = self.ident()
        segs = []
        while True:
            if self.at('.'):
                dot = self.next()
                segs.append(('field', dot, self.ident()))
            elif self.at('['):
                lb = self.next()
                lo = self.expr()
                if self.at('..'):
                    dd = self.next()
                    hi = self.expr()
                    segs.append(('slice', lb, lo, dd, hi, self.expect(']')))
                else:
                    segs.append(('index', lb, lo, self.expect(']')))
            else:
                return ('path', first, segs)

    def call_rest(self, path):
        lp = self.expect('(')
        args = []
        if not self.at(')'):
            while True:
                mode = self.next() if self.at('inout') or self.at('sink') else None
                args.append((mode, self.expr()))
                if self.at(','):
                    self.next()
                    continue
                break
        return ('call', path, lp, args, self.expect(')'))

    def expr(self):
        t = self.peek()
        if t.kind in ('int', 'float', 'string'):
            return (t.kind, self.next())
        if self.at('true') or self.at('false'):
            return ('bool', self.next())
        if self.at('none'):
            return ('none', self.next())
        if self.at('some'):
            kw = self.next()
            lp = self.expect('(')
            val = self.expr()
            return ('some', kw, lp, val, self.expect(')'))
        if self.at('as') or self.at('truncate') or self.at('bitcast'):
            kw = self.next()
            lp = self.expect('(')
            ty = self.type()
            comma = self.expect(',')
            val = self.expr()
            return ('conv', kw, lp, ty, comma, val, self.expect(')'))
        if self.at('['):
            lb = self.next()
            elems = [self.expr()]
            while self.at(','):
                self.next()
                elems.append(self.expr())
            return ('array', lb, elems, self.expect(']'))
        if t.kind == 'ident':
            path = self.path()
            if self.at('('):
                return self.call_rest(path)
            if self.at('{') and self.peek(1).kind == 'ident' and self.peek(2).text == ':':
                lb = self.next()
                fields = []
                while True:
                    fn = self.ident()
                    colon = self.expect(':')
                    fields.append((fn, colon, self.expr()))
                    if self.at(','):
                        self.next()
                        continue
                    break
                return ('structlit', path, lb, fields, self.expect('}'))
            return path
        raise ParseError('value at %r' % t)


# ---------------------------------------------------------------- signatures

# Operations take their arguments without labels (SPEC.md section 8.1,
# wrong_label.operation); every other built-in labels each argument.
BUILTIN_LABELS = {name: [None] * 3 for name in motl_format.OPERATIONS}
BUILTIN_LABELS.update({
    'expect_equal': ['got', 'expected'],
    'length': ['values'], 'fill': ['value'], 'bytes_of': ['text'], 'is_some': ['value'],
    'swap_elements': ['values', 'first', 'second'],
    'copy_bytes': ['destination', 'position', 'source'],
    'print': ['text'], 'print_i64': ['value'], 'print_u64': ['value'], 'print_bool': ['value'],
    'print_bytes': ['bytes'], 'exit': ['code'], 'expect': ['condition'],
    'write_standard_output': ['bytes'], 'file_open_read': ['path'], 'file_create': ['path'],
    'file_read': ['handle', 'buffer'], 'file_write': ['handle', 'bytes'], 'file_close': ['handle'],
    'file_open_under': ['root', 'path'], 'file_size': ['handle'],
    'tcp_listen': ['address', 'port', 'backlog'], 'tcp_accept': ['server'],
    'connection_read': ['peer', 'buffer', 'timeout_milliseconds'],
    'connection_write': ['peer', 'bytes', 'timeout_milliseconds'],
    'connection_close': ['peer', 'linger_milliseconds'], 'connection_abort': ['peer'], 'listener_close': ['server'],
    'clock_monotonic_nanoseconds': [], 'sleep_milliseconds': ['milliseconds'],
    'format_u64': ['buffer', 'position', 'value'],
})
FALLBACK = ['first', 'second', 'third', 'fourth', 'fifth', 'sixth', 'seventh', 'eighth']


def signatures(items):
    sigs, structs = {}, set()
    for it in items:
        if it[0] == 'function':
            sigs[it[3].text] = [p[1].text for p in it[5]]
        elif it[0] == 'struct':
            structs.add(it[3].text)
    return sigs, structs


# ---------------------------------------------------------------- v0.2 printing

class Out:
    """Lines of v0.2 tokens. Each token is (text, old token index or None)."""

    def __init__(self):
        self.lines = []

    def line(self, depth, toks, first_old=None):
        self.lines.append((depth, toks))


def gap(a, b):
    if b in (',', ';', ':', ')', '.') or a in ('(', '.'):
        return 0
    if b == '(' and (re.match(r'[a-z_][a-z0-9_]*$', a)):
        return 0
    return 1


class Printer:
    def __init__(self, toks, comments, sigs, structs, modules, uses):
        self.toks = toks
        self.sigs, self.structs = sigs, structs
        self.modules, self.uses = modules, uses   # module path -> (sigs, structs); use name -> path
        self.out = Out()
        self.comments = comments

    # helpers
    @staticmethod
    def t(tok, text=None):
        return (text if text is not None else tok.text, tok.idx)

    @staticmethod
    def w(text):
        return (text, None)

    def type(self, ty):
        k = ty[0]
        if k == 'name':
            r = [self.t(ty[1])]
            if ty[2]:
                r += [self.t(ty[2]), self.t(ty[3])]
            return r
        if k == 'slice':
            return [self.t(ty[1], 'slice'), self.w('of')] + self.type(ty[3])
        if k == 'array':
            return [self.t(ty[1], 'array'), self.t(ty[2]), self.t(ty[3], 'of')] + self.type(ty[4])
        if k == 'optional':
            return [self.t(ty[1], 'optional')] + self.type(ty[2])
        raise ValueError(k)

    def labels_for(self, path, nargs):
        first, segs = path[1], path[2]
        names = None
        if not segs:
            if first.text in self.sigs:
                names = self.sigs[first.text]
            elif first.text in BUILTIN_LABELS:
                names = BUILTIN_LABELS[first.text]
        elif len(segs) == 1 and segs[0][0] == 'field' and first.text in self.uses:
            mod = self.modules.get(self.uses[first.text])
            if mod and segs[0][2].text in mod[0]:
                names = mod[0][segs[0][2].text]
        if names is None:
            names = FALLBACK
        labels = list(names[:nargs])
        while len(labels) < nargs:
            labels.append(None if None in names else 'extra' if names is not FALLBACK else FALLBACK[len(labels)])
        return labels

    def is_struct(self, path):
        first, segs = path[1], path[2]
        if not segs:
            return first.text in self.structs
        if len(segs) == 1 and segs[0][0] == 'field' and first.text in self.uses:
            mod = self.modules.get(self.uses[first.text])
            return bool(mod and segs[0][2].text in mod[1])
        return False

    def index(self, e):
        """An index after `at`: an integer, a name, or a call on a name."""
        if e[0] == 'int':
            return self.expr(e)
        if e[0] == 'path' and not e[2]:
            return self.expr(e)
        if e[0] == 'call' and not e[1][2]:
            return self.expr(e)
        raise ParseError('index %r cannot follow `at`' % (e,))

    def path(self, p):
        r = [self.t(p[1])]
        for seg in p[2]:
            if seg[0] == 'field':
                r += [self.t(seg[1]), self.t(seg[2])]
            elif seg[0] == 'index':
                r += [self.t(seg[1], 'at')] + self.index(seg[2])
            else:
                r += [self.t(seg[1], 'from')] + self.expr(seg[2]) + [self.t(seg[3], 'to')] + self.expr(seg[4])
        return r

    def args(self, lp, labels, args, rp):
        r = [self.t(lp)]
        for k, ((mode, e), label) in enumerate(zip(args, labels)):
            if k:
                r.append(self.w(','))
            if label is not None:
                r += [self.w(label), self.w(':')]
            if mode:
                r.append(self.t(mode))
            r += self.expr(e)
        return r + [self.t(rp)]

    def expr(self, e):
        k = e[0]
        if k in ('int', 'float', 'string', 'bool', 'none'):
            return [self.t(e[1])]
        if k == 'some':
            return [self.t(e[1])] + self.expr(e[3])
        if k == 'conv':
            kw = {'as': 'convert'}.get(e[1].text, e[1].text)
            return [self.t(e[1], kw)] + self.expr(e[5]) + [self.t(e[4], 'to')] + self.type(e[3])
        if k == 'array':
            r = [self.t(e[1], 'array'), self.w('(')]
            for n, el in enumerate(e[2]):
                if n:
                    r.append(self.w(','))
                r += self.expr(el)
            return r + [self.t(e[3], ')')]
        if k == 'path':
            return self.path(e)
        if k == 'call':
            labels = self.labels_for(e[1], len(e[3]))
            return self.path(e[1]) + self.args(e[2], labels, e[3], e[4])
        if k == 'structlit':
            r = self.path(e[1]) + [self.t(e[2], '(')]
            for n, (fn, colon, val) in enumerate(e[3]):
                if n:
                    r.append(self.w(','))
                r += [self.t(fn), self.t(colon)] + self.expr(val)
            return r + [self.t(e[4], ')')]
        raise ValueError(k)

    # statements
    def body(self, depth, block):
        for s in block[2]:
            self.statement(depth, s)

    def end(self, depth, close, word):
        self.out.line(depth, [self.t(close, 'end'), self.w(word)])

    def else_clause(self, depth, head, ec):
        _, kw, binding, block = ec
        head = head + [self.t(kw)]
        if binding is not None and binding.text != '_':
            head += [self.w('as'), self.t(binding)]
        self.out.line(depth, head)
        self.body(depth + 1, block)
        self.end(depth, block[3], 'else')

    def statement(self, d, s):
        k = s[0]
        o = self.out
        if k == 'decl':
            _, kw, name, colon, ty, eq, val, semi, ec = s
            head = [self.t(kw), self.t(name), self.t(colon)] + self.type(ty) + [self.t(eq)] + self.expr(val)
            if ec:
                self.else_clause(d, head, ec)
            else:
                o.line(d, head + [self.t(semi)])
        elif k == 'discard':
            o.line(d, [self.t(s[1]), self.t(s[2])] + self.expr(s[3]) + [self.t(s[4])])
        elif k == 'assign':
            o.line(d, [self.w('set')] + self.path(s[1]) + [self.t(s[2], 'to')] + self.expr(s[3]) + [self.t(s[4])])
        elif k == 'callstmt':
            head = self.expr(s[1])
            if s[3]:
                self.else_clause(d, head, s[3])
            else:
                o.line(d, head + [self.t(s[2])])
        elif k == 'if':
            self.if_stmt(d, s, [self.t(s[1])])
        elif k == 'while':
            block = s[3]
            o.line(d, [self.t(s[1])] + self.expr(s[2]) + [self.t(block[1], 'do')])
            self.body(d + 1, block)
            self.end(d, block[3], 'while')
        elif k == 'for':
            _, kw, name, kin, lo, dd, hi, block = s
            o.line(d, [self.t(kw), self.t(name), self.t(kin)] + self.expr(lo) + [self.t(dd, 'to')]
                   + self.expr(hi) + [self.t(block[1], 'do')])
            self.body(d + 1, block)
            self.end(d, block[3], 'for')
        elif k == 'match':
            _, kw, val, lb, arms, els, rb = s
            o.line(d, [self.t(kw)] + self.expr(val))
            for w, vals, block in arms:
                head = [self.t(w)]
                for n, v in enumerate(vals):
                    if n:
                        head.append(self.w(','))
                    head += self.expr(v)
                o.line(d + 1, head + [self.t(block[1], 'then')])
                self.body(d + 2, block)
            if els:
                o.line(d + 1, [self.t(els[0])])
                self.body(d + 2, els[1])
            self.end(d, rb, 'match')
        elif k == 'return':
            o.line(d, [self.t(s[1])] + (self.expr(s[2]) if s[2] else []) + [self.t(s[3])])
        elif k == 'fail':
            o.line(d, [self.t(s[1])] + self.expr(s[2]) + [self.t(s[3])])
        elif k == 'jump':
            o.line(d, [self.t(s[1]), self.t(s[2])])
        else:
            raise ValueError(k)

    def if_stmt(self, d, s, head):
        _, kw, cond, then, els = s
        self.out.line(d, head + self.expr(cond) + [self.t(then[1], 'then')])
        self.body(d + 1, then)
        close = then[3]
        while els is not None:
            if els[0] == 'elif':
                inner = els[2]
                self.out.line(d, [self.t(els[1], 'else if')] + self.expr(inner[2]) + [self.t(inner[3][1], 'then')])
                self.body(d + 1, inner[3])
                close = inner[3][3]
                els = inner[4]
            else:
                self.out.line(d, [self.t(els[1])])
                self.body(d + 1, els[2])
                close = els[2][3]
                els = None
        self.end(d, close, 'if')

    def item(self, it):
        k = it[0]
        o = self.out
        pub = [self.t(it[1])] if k != 'test' and it[1] else []
        if k == 'function':
            _, _, kw, name, lp, params, rp, ret, fails, block = it
            head = pub + [self.t(kw), self.t(name)]
            if params:
                head.append(self.t(lp, 'takes'))
                for n, (mode, pn, colon, ty) in enumerate(params):
                    if n:
                        head.append(self.w(','))
                    if mode:
                        head.append(self.t(mode))
                    head += [self.t(pn), self.t(colon)] + self.type(ty)
            if ret:
                head += [self.w('returns')] + self.type(ret)
            if fails:
                head += [self.t(fails[0])] + self.type(fails[1])
            o.line(0, head)
            self.body(1, block)
            self.end(0, block[3], 'function')
        elif k == 'struct':
            _, _, kw, name, lb, fields, rb = it
            o.line(0, pub + [self.t(kw), self.t(name)])
            for fn, colon, ty in fields:
                o.line(1, [self.t(fn), self.t(colon)] + self.type(ty))
            self.end(0, rb, 'struct')
        elif k == 'choice':
            _, _, kw, name, lb, vs, rb = it
            o.line(0, pub + [self.t(kw), self.t(name)])
            for v in vs:
                o.line(1, [self.t(v)])
            self.end(0, rb, 'choice')
        elif k == 'constant':
            _, _, kw, name, colon, ty, eq, val, semi = it
            o.line(0, pub + [self.t(kw), self.t(name), self.t(colon)] + self.type(ty) + [self.t(eq)]
                   + self.expr(val) + [self.t(semi)])
        elif k == 'test':
            _, kw, desc, block = it
            o.line(0, [self.t(kw), self.t(desc)])
            self.body(1, block)
            self.end(0, block[3], 'test')

    def render(self, uses, items):
        for u in uses:
            _, kw, parts, dots, semi = u
            r = [self.t(kw), self.t(parts[0])]
            for dot, part in zip(dots, parts[1:]):
                r += [self.t(dot), self.t(part)]
            self.out.line(0, r + [self.t(semi)])
        for n, it in enumerate(items):
            if n or uses:
                self.out.lines.append(None)   # a blank line between items
            self.item(it)
        return self.layout()

    def layout(self):
        """Join lines, place comments, and map old token index -> new (line, col)."""
        text, pos = [], {}
        pending = list(self.comments)   # (next token index, line, col, text)
        # comments on their own line go before the line holding their next token;
        # comments after code go at the end of the line holding the token before them.
        own = [c for c in pending if c[0] == 0 or self.toks[c[0] - 1].line != c[1]]
        trailing = {}
        for c in pending:
            if c not in own:
                trailing.setdefault(c[0] - 1, []).append(c[3])
        own.sort()
        oi = 0
        for entry in self.lines_with_blank():
            if entry is None:
                if text and text[-1] != '':
                    text.append('')
                continue
            depth, toks = entry
            first_old = min([t[1] for t in toks if t[1] is not None], default=None)
            while oi < len(own) and first_old is not None and own[oi][0] <= first_old:
                text.append('    ' * depth + own[oi][3])
                oi += 1
            line, col = len(text) + 1, 1 + 4 * depth
            s = '    ' * depth
            prev = None
            trail = []
            for txt, old in toks:
                if prev is not None:
                    g = gap(prev, txt)
                    s += ' ' * g
                    col += g
                if old is not None:
                    pos[old] = (line, col)
                    trail += trailing.pop(old, [])
                s += txt
                col += len(txt)
                prev = txt
            for c in trail:
                s += ' ' + c
            text.append(s)
        while oi < len(own):
            text.append(own[oi][3])
            oi += 1
        for cs in trailing.values():
            text.extend(cs)
        while text and text[-1] == '':
            text.pop()
        return '\n'.join(text) + '\n', pos

    def lines_with_blank(self):
        return self.out.lines


NEW_KEYWORDS = motl_format.KEYWORDS - KEYWORDS01


def keyword_names(path):
    """The names in a v0.1 file that are keywords in v0.2, as error lines."""
    toks, _ = lex(open(path, encoding='utf-8').read())
    return ['%s:%d:%d: `%s` is a keyword in v0.2, so it can\'t stay a name. Rename it in the v0.1 source, then run again.'
            % (path, t.line, t.col, t.text) for t in toks if t.kind == 'ident' and t.text in NEW_KEYWORDS]


def check_names(paths):
    found = [line for path in paths for line in keyword_names(path)]
    for line in found:
        sys.stderr.write(line + '\n')
    return not found


def convert(src, modules=None, module=None):
    """Return (v0.2 text, position map {(line, col): (line, col)})."""
    toks, comments = lex(src)
    p = Parser(toks)
    uses, items = p.file()
    sigs, structs = signatures(items)
    modules = modules or {}
    use_names = {}
    for u in uses:
        parts = [t.text for t in u[2]]
        use_names[parts[-1]] = '.'.join(parts)
    pr = Printer(toks, comments, sigs, structs, modules, use_names)
    text, pos = pr.render(uses, items)
    posmap = {(toks[i].line, toks[i].col): v for i, v in pos.items()}
    return text, posmap


def package_modules(src_dir):
    modules = {}
    for root, _, files in os.walk(src_dir):
        for f in files:
            if f.endswith('.motl'):
                path = os.path.join(root, f)
                rel = os.path.relpath(path, src_dir)[:-5].replace(os.sep, '.')
                try:
                    toks, _ = lex(open(path, encoding='utf-8').read())
                    _, items = Parser(toks).file()
                    modules[rel] = signatures(items)
                except ParseError:
                    pass
    return modules


EXPECT = re.compile(r'^// expect: error (\S+) (\d+)(?::(\d+))?$')


def convert_file(path, modules=None, module=None, write=True):
    src = open(path, encoding='utf-8').read()
    text, posmap = convert(src, modules, module)
    lines = text.split('\n')
    m = EXPECT.match(lines[0])
    if m and m.group(3):
        old = (int(m.group(2)), int(m.group(3)))
        if old not in posmap:
            raise ParseError('expected position %d:%d has no token' % old)
        new = posmap[old]
        lines[0] = '// expect: error %s %d:%d' % (m.group(1), new[0], new[1])
        text = '\n'.join(lines)
    # then the stored form (SPEC.md section 4.1), when the result parses
    try:
        text = motl_format.format_text(text)
    except motl_format.Unparsed:
        pass
    if write:
        with open(path, 'w', encoding='utf-8') as f:
            f.write(text)
    return text, posmap


def main(argv):
    if argv[:1] == ['--check']:
        if not check_names(argv[1:]):
            return 1
        for path in argv[1:]:
            sys.stdout.write(convert_file(path, write=False)[0])
        return 0
    if argv[:1] == ['--package']:
        pkg = argv[1]
        src_dir = os.path.join(pkg, 'src')
        paths = sorted(os.path.join(root, f) for root, _, files in os.walk(src_dir) for f in files if f.endswith('.motl'))
        if not check_names(paths):
            return 1
        modules = package_modules(src_dir)
        maps = {}
        for root, _, files in os.walk(src_dir):
            for f in sorted(files):
                if f.endswith('.motl'):
                    path = os.path.join(root, f)
                    rel = os.path.relpath(path, pkg).replace(os.sep, '/')
                    maps[rel] = convert_file(path, modules)[1]
        exp = os.path.join(pkg, 'expect')
        if os.path.exists(exp):
            e = open(exp).read().strip().split()
            if e[0] == 'error' and e[2].count(':') == 2:
                f, l, c = e[2].split(':')
                if f in maps:
                    if (int(l), int(c)) not in maps[f]:
                        raise ParseError('package position has no token')
                    nl, nc = maps[f][(int(l), int(c))]
                    with open(exp, 'w') as out:
                        out.write('error %s %s:%d:%d\n' % (e[1], f, nl, nc))
        return 0
    if not check_names(argv):
        return 1
    for path in argv:
        convert_file(path)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
