"""Generate and run runtime/test/test_ops.c: every operation in motl_ops.h
against exact results computed here in Python.

    python3 -I runtime/test/gen_tests.py

8-bit operations are tested on every pair of inputs; wider types on
boundary values plus seeded random values. A case expects either a value
or a trap. The C side replaces motl_trap with a longjmp, so a trap is just
an outcome. It builds with UBSan and ASan, recovery off.
"""
import math
import os
import random
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
RT = os.path.dirname(HERE)

TYPES = {}
for bits in (8, 16, 32, 64):
    TYPES['i%d' % bits] = (True, bits)
    TYPES['u%d' % bits] = (False, bits)
CT = {'i8': 'int8_t', 'i16': 'int16_t', 'i32': 'int32_t', 'i64': 'int64_t',
      'u8': 'uint8_t', 'u16': 'uint16_t', 'u32': 'uint32_t', 'u64': 'uint64_t',
      'f32': 'float', 'f64': 'double'}
TRAP = {'overflow': 0, 'divide_by_zero': 1, 'bounds': 3, 'shift_range': 4, 'conversion': 5}


def rng(t):
    s, b = TYPES[t]
    return (-(1 << (b - 1)), (1 << (b - 1)) - 1) if s else (0, (1 << b) - 1)


def fits(t, v):
    lo, hi = rng(t)
    return lo <= v <= hi


def wrap(t, v):
    s, b = TYPES[t]
    v &= (1 << b) - 1
    if s and v >= 1 << (b - 1):
        v -= 1 << b
    return v


def tdiv(a, b):
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def op_result(op, t, a, b):
    """Returns ('v', value) or ('t', trap name)."""
    s, bits = TYPES[t]
    def checked(v):
        return ('v', v) if fits(t, v) else ('t', 'overflow')
    if op == 'add': return checked(a + b)
    if op == 'sub': return checked(a - b)
    if op == 'mul': return checked(a * b)
    if op == 'neg': return checked(-a)
    if op == 'abs': return checked(abs(a))
    if op == 'min': return ('v', min(a, b))
    if op == 'max': return ('v', max(a, b))
    if op in ('div_trunc', 'div_floor', 'rem', 'mod'):
        if b == 0: return ('t', 'divide_by_zero')
        if op == 'div_trunc': return checked(tdiv(a, b))
        if op == 'div_floor': return checked(a // b)
        if op == 'rem': return ('v', a - b * tdiv(a, b))
        return ('v', a - b * (a // b))
    if op == 'wrap_add': return ('v', wrap(t, a + b))
    if op == 'wrap_sub': return ('v', wrap(t, a - b))
    if op == 'wrap_mul': return ('v', wrap(t, a * b))
    if op == 'bit_and': return ('v', a & b)
    if op == 'bit_or': return ('v', a | b)
    if op == 'bit_xor': return ('v', a ^ b)
    if op == 'bit_not': return ('v', wrap(t, ~a))
    if op in ('shl', 'shr'):
        if b >= bits: return ('t', 'shift_range')
        return ('v', wrap(t, a << b) if op == 'shl' else a >> b)
    raise ValueError(op)


def ops_for(t):
    s, _ = TYPES[t]
    ops = ['add', 'sub', 'mul', 'div_trunc', 'div_floor', 'rem', 'mod', 'wrap_add', 'wrap_sub', 'wrap_mul', 'min', 'max']
    if s:
        ops += ['neg', 'abs']
    else:
        ops += ['bit_and', 'bit_or', 'bit_xor', 'bit_not', 'shl', 'shr']
    return ops


def samples(t, r):
    lo, hi = rng(t)
    s, bits = TYPES[t]
    vals = {lo, lo + 1, hi, hi - 1, 0, 1, 2, 3, bits - 1, bits, bits + 1}
    if s:
        vals |= {-1, -2, -3}
    for k in range(0, bits):
        for v in (1 << k, (1 << k) - 1, -(1 << k)):
            vals.add(v)
    for _ in range(200):
        vals.add(r.randint(lo, hi))
    return sorted(v for v in vals if lo <= v <= hi)


def c_lit(t, v):
    if t in ('i64',) and v == -(1 << 63):
        return '(-9223372036854775807LL - 1)'
    if t == 'u64':
        return '%dULL' % v
    if t == 'i64':
        return '%dLL' % v
    return str(v)


def f32_round(x):
    """Round a Python float (a double) to the nearest f32, ties to even; None on overflow."""
    try:
        return struct.unpack('<f', struct.pack('<f', x))[0]
    except OverflowError:
        return None


def float_cases(r):
    out = []  # (func, from, to, input C literal, expected)
    specials = [0.0, -0.0, 0.5, -0.5, 1.0, -1.0, 1.5, -1.5, 2.0 ** 31, -2.0 ** 31, 2.0 ** 31 - 1, 2.0 ** 32, 2.0 ** 63,
                -2.0 ** 63, 2.0 ** 64, 2.0 ** 53 + 1.0, 127.0, 127.9, 128.0, -128.0, -128.9, -129.0, 255.0, 255.5, 256.0,
                -1.0e300, 1.0e300, math.inf, -math.inf, math.nan, 65535.5, 4294967295.0, 4294967295.5, 9.2e18, 1.8e19]
    for x in specials:
        for it in TYPES:
            for fn in ('f32', 'f64'):
                xv = x if fn == 'f64' else f32_round(x)
                if xv is None:
                    continue
                for kind in ('truncate', 'as'):
                    if math.isnan(xv) or math.isinf(xv):
                        exp = ('t', 'conversion')
                    else:
                        tv = math.trunc(xv)
                        if not fits(it, tv) or (kind == 'as' and tv != xv):
                            exp = ('t', 'conversion')
                        else:
                            exp = ('v', tv)
                    out.append(('motl_%s_%s_%s' % (kind, fn, it), fn, it, xv, exp))
    # int -> float
    for it in TYPES:
        for v in samples(it, r)[:60] + [rng(it)[0], rng(it)[1]]:
            for fn in ('f32', 'f64'):
                d = float(v)  # nearest double, ties even
                if fn == 'f32':
                    # Round the exact integer to f32 directly (not via double).
                    rounded = f32_round_int(v)
                else:
                    rounded = d
                out.append(('motl_truncate_%s_%s' % (it, fn), it, fn, v, ('v', rounded)))
                exact = rounded == v and abs(v) < 2.0 ** 128
                out.append(('motl_as_%s_%s' % (it, fn), it, fn, v, ('v', rounded) if exact else ('t', 'conversion')))
    # f64 -> f32
    for x in [0.1, 1.0 / 3, 3.4028234663852886e38, 3.4028235677973366e38, 3.4028235677973362e38, 1e39, -1e39,
              1.0e-46, 1.4e-45, 0.5, -2.5, math.inf, -math.inf, math.nan] + [r.uniform(-1e6, 1e6) for _ in range(40)]:
        y = f32_round(x)
        if y is None:
            y = math.copysign(math.inf, x)
        out.append(('motl_truncate_f64_f32', 'f64', 'f32', x, ('v', y)))
        exact = (y == x) or math.isnan(x)
        out.append(('motl_as_f64_f32', 'f64', 'f32', x, ('v', y) if exact else ('t', 'conversion')))
    return out


def f32_round_int(v):
    """Nearest f32 to the integer v, ties to even, as a Python float."""
    if v == 0:
        return 0.0
    q, exp = abs(v), 0
    while q >= 1 << 24:
        q >>= 1
        exp += 1
    scale = 1 << exp
    lower = (abs(v) // scale) * scale
    upper = lower + scale
    if upper - abs(v) < abs(v) - lower:
        res = upper
    elif upper - abs(v) > abs(v) - lower:
        res = lower
    else:
        res = lower if (lower // scale) % 2 == 0 else upper
    return math.copysign(float(res), v)


def fmt_float(fn, x):
    if math.isnan(x):
        return 'NAN' if fn == 'f64' else 'NAN'
    if math.isinf(x):
        return ('HUGE_VAL' if fn == 'f64' else 'HUGE_VALF') if x > 0 else ('-HUGE_VAL' if fn == 'f64' else '-HUGE_VALF')
    return float.hex(x) + ('f' if fn == 'f32' else '')


def main():
    r = random.Random(20261103)
    # Cases are grouped by function: (function, argument C type, arity, result C type) -> rows.
    # A row is (arguments as C literals, kind, expected), where kind is 'v' (a value),
    # 'nan' (a NaN result) or a trap number.
    groups = {}

    def add(func, argt, arity, rett, args, exp):
        rows = groups.setdefault((func, argt, arity, rett), [])
        if exp[0] == 't':
            rows.append((args, TRAP[exp[1]], '0'))
        else:
            rows.append((args, exp[0], exp[1]))

    for t in TYPES:
        s, bits = TYPES[t]
        vals = list(range(rng(t)[0], rng(t)[1] + 1)) if bits == 8 else samples(t, r)
        for op in ops_for(t):
            unary = op in ('neg', 'abs', 'bit_not')
            pairs = [(a, 0) for a in vals] if unary else [(a, b) for a in vals for b in vals]
            if bits > 8 and not unary and len(pairs) > 6000:
                pairs = r.sample(pairs, 6000)
            for a, b in pairs:
                res = op_result(op, t, a, b)
                args = [c_lit(t, a)] if unary else [c_lit(t, a), c_lit(t, b)]
                exp = ('v', c_lit(t, res[1])) if res[0] == 'v' else res
                add('motl_%s_%s' % (op, t), CT[t], len(args), CT[t], args, exp)
    for src in TYPES:
        for dst in TYPES:
            if src == dst:
                continue
            sb, db = TYPES[src][1], TYPES[dst][1]
            for v in samples(src, r)[:80]:
                add('motl_as_%s_%s' % (src, dst), CT[src], 1, CT[dst], [c_lit(src, v)],
                    ('v', c_lit(dst, v)) if fits(dst, v) else ('t', 'conversion'))
                if db < sb:
                    add('motl_truncate_%s_%s' % (src, dst), CT[src], 1, CT[dst], [c_lit(src, v)], ('v', c_lit(dst, wrap(dst, v))))
                if db == sb:
                    add('motl_bitcast_%s_%s' % (src, dst), CT[src], 1, CT[dst], [c_lit(src, v)], ('v', c_lit(dst, wrap(dst, v))))
    for func, fr, to, x, exp in float_cases(r):
        arg = fmt_float(fr, x) if fr in ('f32', 'f64') else c_lit(fr, x)
        if exp[0] == 't':
            e = exp
        elif to in ('f32', 'f64'):
            v = float(exp[1])
            e = ('nan', '0') if math.isnan(v) else ('v', fmt_float(to, v))
        else:
            e = ('v', c_lit(to, exp[1]))
        add(func, CT[fr], 1, CT[to], [arg], e)
    for i, n, ok in ((0, 1, True), (1, 1, False), (5, 10, True), (10, 10, False), (2 ** 64 - 1, 2 ** 64 - 1, False)):
        add('motl_check_index', 'uint64_t', 2, 'uint64_t', ['%dULL' % i, '%dULL' % n], ('v', '%dULL' % i) if ok else ('t', 'bounds'))
    for lo, hi, n, ok in ((0, 0, 0, True), (0, 3, 3, True), (2, 1, 5, False), (0, 4, 3, False), (3, 3, 3, True)):
        add('motl_check_slice', 'uint64_t', 3, 'uint64_t', ['%dULL' % lo, '%dULL' % hi, '%dULL' % n], ('v', '%dULL' % lo) if ok else ('t', 'bounds'))

    lines = []
    w = lines.append
    w('#include <setjmp.h>')
    w('#include <stdio.h>')
    w('#include "motl_rt.h"')
    w('static jmp_buf jb;')
    w('static volatile int trapped = -1;')
    w('void motl_trap(int kind) { trapped = kind; longjmp(jb, 1); }')
    w('void motl_trap_internal(void) { trapped = 99; longjmp(jb, 1); }')
    w('static long failures = 0, cases = 0;')
    w('static void fail_case(const char *func, size_t row, const char *why) {')
    w('    failures++;')
    w('    if (failures < 40) fprintf(stderr, "FAIL %s row %zu: %s\\n", func, row, why);')
    w('}')
    names = []
    for gi, ((func, argt, arity, rett), rows) in enumerate(groups.items()):
        fields = ' '.join('%s a%d;' % (argt, k) for k in range(arity))
        w('static const struct { %s int kind; %s e; } g%d[] = {' % (fields, rett, gi))
        for args, kind, e in rows:
            k = {'v': -1, 'nan': -2}.get(kind, kind)
            w('    {%s, %d, %s},' % (', '.join(args), k, e))
        w('};')
        call_args = ', '.join('g%d[k].a%d' % (gi, j) for j in range(arity))
        w('static void run%d(void) {' % gi)
        w('    size_t i;')
        w('    for (i = 0; i < sizeof g%d / sizeof g%d[0]; i++) {' % (gi, gi))
        w('        volatile size_t k = i;')
        w('        cases++;')
        w('        trapped = -1;')
        w('        if (setjmp(jb) == 0) {')
        w('            volatile %s got = %s(%s);' % (rett, func, call_args))
        w('            if (g%d[k].kind >= 0) fail_case("%s", k, "expected a trap");' % (gi, func))
        if rett in ('float', 'double'):
            w('            else if (g%d[k].kind == -2) { if (!isnan(got)) fail_case("%s", k, "expected NaN"); }' % (gi, func))
        w('            else if (!(got == g%d[k].e)) fail_case("%s", k, "wrong value");' % (gi, func))
        w('        } else if (trapped != g%d[k].kind) {' % gi)
        w('            fail_case("%s", k, "unexpected or wrong trap");' % func)
        w('        }')
        w('    }')
        w('}')
        names.append('run%d' % gi)
    w('int main(void) {')
    for n in names:
        w('    %s();' % n)
    w('    printf("%ld cases, %ld failures\\n", cases, failures);')
    w('    return failures == 0 ? 0 : 1;')
    w('}')
    src = os.path.join(HERE, 'test_ops.c')
    with open(src, 'w') as f:
        f.write('\n'.join(lines) + '\n')
    exe = os.path.join(HERE, 'test_ops')
    flags = ['-std=c99', '-O1', '-ffp-contract=off', '-Wall', '-Wextra', '-Werror', '-Wno-unused-function',
             '-fsanitize=undefined,address', '-fno-sanitize-recover=all', '-I', RT]
    r1 = subprocess.run(['clang'] + flags + [src, '-o', exe])
    if r1.returncode != 0:
        return 1
    return subprocess.run([exe]).returncode


if __name__ == '__main__':
    sys.exit(main())
