"""Check MotL's grammar mechanically (SPEC.md section 4).

    python3 -I tools/grammar.py

grammar.ebnf holds the grammar, in the EBNF of SPEC.md section 4. This tool
checks three things, and exits 1 if any fails:

1. grammar.ebnf is the same text as the grammar block in SPEC.md.
2. Every rule used is defined, and every rule defined is reachable from
   `file`.
3. The grammar is LL(1): wherever the parser has a choice (between
   alternatives, or whether to enter an optional or repeated part), the
   next token decides it. For each choice, the tokens that can start one
   option are disjoint from the tokens that can start any other, including
   the tokens that can follow when an option is empty.

So "the parser never guesses" is a fact this tool proves, not a promise.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLASSES = {'IDENT', 'INT', 'CHAR', 'FLOAT', 'STRING'}
EOF = '$end'


# ------------------------------------------------------------------ reading

def tokens(text):
    text = re.sub(r'\(\*.*?\*\)', ' ', text, flags=re.S)
    out = []
    for m in re.finditer(r'"[^"]*"|[A-Za-z_][A-Za-z0-9_]*|[=;|{}\[\]()]|\S', text):
        out.append(m.group())
    return out


class Reader:
    """EBNF to a tree: ('alt', [...]), ('seq', [...]), ('rep', x), ('opt', x),
    ('t', terminal) or ('n', rule)."""

    def __init__(self, toks):
        self.toks, self.i = toks, 0

    def peek(self):
        return self.toks[self.i] if self.i < len(self.toks) else None

    def take(self, want=None):
        t = self.peek()
        if want is not None and t != want:
            raise SyntaxError('grammar.ebnf: expected %r, found %r' % (want, t))
        self.i += 1
        return t

    def rules(self):
        rules = {}
        order = []
        while self.peek() is not None:
            name = self.take()
            self.take('=')
            rules[name] = self.alt()
            order.append(name)
            self.take(';')
        return rules, order

    def alt(self):
        options = [self.seq()]
        while self.peek() == '|':
            self.take()
            options.append(self.seq())
        return options[0] if len(options) == 1 else ('alt', options)

    def seq(self):
        items = []
        while self.peek() not in ('|', ';', ')', ']', '}', None):
            items.append(self.atom())
        return items[0] if len(items) == 1 else ('seq', items)

    def atom(self):
        t = self.take()
        if t == '{':
            x = self.alt()
            self.take('}')
            return ('rep', x)
        if t == '[':
            x = self.alt()
            self.take(']')
            return ('opt', x)
        if t == '(':
            x = self.alt()
            self.take(')')
            return x
        if t.startswith('"'):
            return ('t', t[1:-1])
        if t in CLASSES:
            return ('t', t)
        return ('n', t)


# ------------------------------------------------------------------ analysis

class Grammar:
    def __init__(self, rules, order):
        self.rules, self.order = rules, order
        self.first = {r: set() for r in rules}
        self.null = {r: False for r in rules}
        self.follow = {r: set() for r in rules}
        self._fixpoint()

    def nullable(self, x):
        k = x[0]
        if k == 't':
            return False
        if k == 'n':
            return self.null[x[1]]
        if k in ('rep', 'opt'):
            return True
        if k == 'alt':
            return any(self.nullable(y) for y in x[1])
        return all(self.nullable(y) for y in x[1])

    def firsts(self, x):
        k = x[0]
        if k == 't':
            return {x[1]}
        if k == 'n':
            return set(self.first[x[1]])
        if k in ('rep', 'opt'):
            return self.firsts(x[1])
        if k == 'alt':
            return set().union(*(self.firsts(y) for y in x[1]))
        out = set()
        for y in x[1]:
            out |= self.firsts(y)
            if not self.nullable(y):
                break
        return out

    def _fixpoint(self):
        changed = True
        while changed:
            changed = False
            for r, body in self.rules.items():
                n, f = self.nullable(body), self.firsts(body)
                if n != self.null[r] or not f <= self.first[r]:
                    self.null[r] = n
                    self.first[r] |= f
                    changed = True
        self.follow[self.order[0]].add(EOF)
        changed = True
        while changed:
            changed = False
            for r, body in self.rules.items():
                if self._follow(body, set(self.follow[r])):
                    changed = True

    def _follow(self, x, after):
        """Push FOLLOW sets into rules inside x, which is followed by `after`.
        Returns whether anything grew."""
        k = x[0]
        grew = False
        if k == 'n':
            if not after <= self.follow[x[1]]:
                self.follow[x[1]] |= after
                grew = True
        elif k == 'rep':
            grew |= self._follow(x[1], after | self.firsts(x[1]))
        elif k == 'opt':
            grew |= self._follow(x[1], after)
        elif k == 'alt':
            for y in x[1]:
                grew |= self._follow(y, after)
        elif k == 'seq':
            rest = set(after)
            for y in reversed(x[1]):
                grew |= self._follow(y, rest)
                rest = self.firsts(y) | (rest if self.nullable(y) else set())
        return grew

    def conflicts(self):
        """Every choice whose next-token sets overlap."""
        found = []

        def show(x):
            k = x[0]
            if k == 't':
                return '"%s"' % x[1] if x[1] not in CLASSES else x[1]
            if k == 'n':
                return x[1]
            if k == 'rep':
                return '{ %s }' % show(x[1])
            if k == 'opt':
                return '[ %s ]' % show(x[1])
            if k == 'alt':
                return '( %s )' % ' | '.join(show(y) for y in x[1])
            return ' '.join(show(y) for y in x[1])

        def walk(rule, x, after):
            k = x[0]
            if k in ('rep', 'opt'):
                inner_after = after | self.firsts(x[1]) if k == 'rep' else after
                overlap = self.firsts(x[1]) & after
                if overlap:
                    found.append((rule, show(x), sorted(overlap)))
                walk(rule, x[1], inner_after)
            elif k == 'alt':
                sets = []
                for y in x[1]:
                    s = self.firsts(y) | (after if self.nullable(y) else set())
                    sets.append(s)
                for a in range(len(sets)):
                    for b in range(a + 1, len(sets)):
                        overlap = sets[a] & sets[b]
                        if overlap:
                            found.append((rule, show(x), sorted(overlap)))
                for y in x[1]:
                    walk(rule, y, after)
            elif k == 'seq':
                rest = set(after)
                tails = []
                for y in reversed(x[1]):
                    tails.append(rest)
                    rest = self.firsts(y) | (rest if self.nullable(y) else set())
                for y, tail in zip(x[1], reversed(tails)):
                    walk(rule, y, tail)

        for r in self.order:
            walk(r, self.rules[r], self.follow[r])
        return found


# ------------------------------------------------------------------ checks

def spec_block():
    text = open(os.path.join(ROOT, 'SPEC.md'), encoding='utf-8').read()
    start = text.index('```\nfile ') + 4
    return text[start:text.index('```', start)]


def main():
    problems = []
    ebnf = open(os.path.join(ROOT, 'grammar.ebnf'), encoding='utf-8').read()
    body = re.sub(r'^\(\*.*?\*\)\s*', '', ebnf, flags=re.S)
    if body.strip() != spec_block().strip():
        problems.append('grammar.ebnf differs from the grammar in SPEC.md section 4')
    rules, order = Reader(tokens(ebnf)).rules()

    used = set()

    def names(x):
        if x[0] == 'n':
            used.add(x[1])
        elif x[0] in ('rep', 'opt'):
            names(x[1])
        elif x[0] in ('alt', 'seq'):
            for y in x[1]:
                names(y)
    for body in rules.values():
        names(body)
    for n in sorted(used - set(rules)):
        problems.append('rule %s is used but not defined' % n)
    reach, todo = set(), [order[0]]
    while todo:
        r = todo.pop()
        if r in reach or r not in rules:
            continue
        reach.add(r)
        before = set(used)
        used.clear()
        names(rules[r])
        todo.extend(used)
        used |= before
    for r in order:
        if r not in reach:
            problems.append('rule %s is never reached from %s' % (r, order[0]))

    g = Grammar(rules, order)
    for rule, where, overlap in g.conflicts():
        problems.append('not LL(1): in %s, at %s, the next token %s could go either way'
                        % (rule, where, ', '.join(overlap)))
    for p in problems:
        print('grammar: ' + p)
    terminals = set()

    def terms(x):
        if x[0] == 't':
            terminals.add(x[1])
        elif x[0] in ('rep', 'opt'):
            terms(x[1])
        elif x[0] in ('alt', 'seq'):
            for y in x[1]:
                terms(y)
    for body in rules.values():
        terms(body)
    print('grammar: %d rules, %d tokens, %s' % (len(rules), len(terminals),
                                                 'LL(1)' if not problems else '%d problems' % len(problems)))
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main())
