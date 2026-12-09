"""Generate runtime/motl_ops.h: checked, wrapping and bitwise integer
operations for every integer type, and every numeric conversion.

    python3 -I runtime/gen_ops.py

Every function is defined for every input: a result that can't be
represented traps instead of reaching undefined or implementation-defined
behavior. Narrow types compute in 64 bits, where nothing can overflow.
"""
import os

INTS = [
    ('i8', 'int8_t', True, 8, 'INT8_MIN', 'INT8_MAX'),
    ('i16', 'int16_t', True, 16, 'INT16_MIN', 'INT16_MAX'),
    ('i32', 'int32_t', True, 32, 'INT32_MIN', 'INT32_MAX'),
    ('i64', 'int64_t', True, 64, 'INT64_MIN', 'INT64_MAX'),
    ('u8', 'uint8_t', False, 8, '0', 'UINT8_MAX'),
    ('u16', 'uint16_t', False, 16, '0', 'UINT16_MAX'),
    ('u32', 'uint32_t', False, 32, '0', 'UINT32_MAX'),
    ('u64', 'uint64_t', False, 64, '0', 'UINT64_MAX'),
]
FLOATS = [('f32', 'float'), ('f64', 'double')]
UNSIGNED_OF = {8: 'uint8_t', 16: 'uint16_t', 32: 'uint32_t', 64: 'uint64_t'}

out = []
w = out.append


def from_u64_bits(t):
    """C expression turning the uint64_t `r` into type t, keeping the low bits."""
    name, ct, signed, bits, _, _ = t
    if not signed:
        return '(%s)r' % ct
    return 'motl_bits_%s((%s)r)' % (name, UNSIGNED_OF[bits])


def gen_bits_helpers():
    for name, ct, signed, bits, _, _ in INTS:
        if signed:
            ut = UNSIGNED_OF[bits]
            w('static inline %s motl_bits_%s(%s u) { %s r; memcpy(&r, &u, sizeof r); return r; }' % (ct, name, ut, ct))
    w('')


def gen_int_ops(t):
    name, ct, signed, bits, lo, hi = t
    ov = 'motl_trap(MOTL_TRAP_OVERFLOW)'
    dz = 'motl_trap(MOTL_TRAP_DIVIDE_BY_ZERO)'
    f = 'static inline %s motl_%%s_%s(%s a, %s b)' % (ct, name, ct, ct)
    f1 = 'static inline %s motl_%%s_%s(%s a)' % (ct, name, ct)
    w((f % 'min') + ' { return a < b ? a : b; }')
    w((f % 'max') + ' { return a > b ? a : b; }')
    if bits < 64:
        for op, sym in (('add', '+'), ('sub', '-'), ('mul', '*')):
            w((f % op) + ' {')
            if op == 'mul' and name == 'u32':
                # (2^32 - 1)^2 doesn't fit in int64_t, but does in uint64_t.
                w('    uint64_t r = (uint64_t)a * (uint64_t)b;')
                w('    if (r > %s) %s;' % (hi, ov))
            else:
                w('    int64_t r = (int64_t)a %s (int64_t)b;' % sym)
                w('    if (r < %s || r > %s) %s;' % (lo, hi, ov))
            w('    return (%s)r;' % ct)
            w('}')
    elif signed:
        w((f % 'add') + ' {')
        w('    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) %s;' % ov)
        w('    return a + b;')
        w('}')
        w((f % 'sub') + ' {')
        w('    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) %s;' % ov)
        w('    return a - b;')
        w('}')
        w((f % 'mul') + ' {')
        w('    if (a > 0) {')
        w('        if (b > 0) { if (a > INT64_MAX / b) %s; }' % ov)
        w('        else { if (b < INT64_MIN / a) %s; }' % ov)
        w('    } else {')
        w('        if (b > 0) { if (a < INT64_MIN / b) %s; }' % ov)
        w('        else { if (a != 0 && b < INT64_MAX / a) %s; }' % ov)
        w('    }')
        w('    return a * b;')
        w('}')
    else:
        w((f % 'add') + ' {')
        w('    if (a > UINT64_MAX - b) %s;' % ov)
        w('    return a + b;')
        w('}')
        w((f % 'sub') + ' {')
        w('    if (b > a) %s;' % ov)
        w('    return a - b;')
        w('}')
        w((f % 'mul') + ' {')
        w('    if (a != 0 && b > UINT64_MAX / a) %s;' % ov)
        w('    return a * b;')
        w('}')

    if signed:
        w((f1 % 'neg') + ' {')
        w('    if (a == %s) %s;' % (lo, ov))
        w('    return (%s)(-a);' % ct)
        w('}')
        w((f1 % 'abs') + ' {')
        w('    if (a == %s) %s;' % (lo, ov))
        w('    return a < 0 ? (%s)(-a) : a;' % ct)
        w('}')

    if signed:
        w((f % 'div_trunc') + ' {')
        w('    if (b == 0) %s;' % dz)
        w('    if (a == %s && b == -1) %s;' % (lo, ov))
        w('    return (%s)(a / b);' % ct)
        w('}')
        w((f % 'div_floor') + ' {')
        w('    %s q;' % ct)
        w('    if (b == 0) %s;' % dz)
        w('    if (a == %s && b == -1) %s;' % (lo, ov))
        w('    q = (%s)(a / b);' % ct)
        w('    if (a %% b != 0 && ((a < 0) != (b < 0))) q = (%s)(q - 1);' % ct)
        w('    return q;')
        w('}')
        w((f % 'rem') + ' {')
        w('    if (b == 0) %s;' % dz)
        w('    if (b == -1) return 0;')
        w('    return (%s)(a %% b);' % ct)
        w('}')
        w((f % 'mod') + ' {')
        w('    %s r;' % ct)
        w('    if (b == 0) %s;' % dz)
        w('    if (b == -1) return 0;')
        w('    r = (%s)(a %% b);' % ct)
        w('    if (r != 0 && ((r < 0) != (b < 0))) r = (%s)(r + b);' % ct)
        w('    return r;')
        w('}')
    else:
        for op in ('div_trunc', 'div_floor'):
            w((f % op) + ' {')
            w('    if (b == 0) %s;' % dz)
            w('    return (%s)(a / b);' % ct)
            w('}')
        for op in ('rem', 'mod'):
            w((f % op) + ' {')
            w('    if (b == 0) %s;' % dz)
            w('    return (%s)(a %% b);' % ct)
            w('}')

    for op, sym in (('wrap_add', '+'), ('wrap_sub', '-'), ('wrap_mul', '*')):
        w((f % op) + ' {')
        w('    uint64_t r = (uint64_t)a %s (uint64_t)b;' % sym)
        w('    return %s;' % from_u64_bits(t))
        w('}')

    if not signed:
        for op, sym in (('bit_and', '&'), ('bit_or', '|'), ('bit_xor', '^')):
            w((f % op) + ' { return (%s)((uint64_t)a %s (uint64_t)b); }' % (ct, sym))
        w((f1 % 'bit_not') + ' { return (%s)(~(uint64_t)a); }' % ct)
        w((f % 'shl') + ' {')
        w('    if (b >= %d) motl_trap(MOTL_TRAP_SHIFT_RANGE);' % bits)
        w('    return (%s)((uint64_t)a << b);' % ct)
        w('}')
        w((f % 'shr') + ' {')
        w('    if (b >= %d) motl_trap(MOTL_TRAP_SHIFT_RANGE);' % bits)
        w('    return (%s)((uint64_t)a >> b);' % ct)
        w('}')
    w('')


def int_fits(src, dst, x='x'):
    """C condition: the value x of integer type src fits integer type dst."""
    _, _, ss, sb, _, _ = src
    _, _, ds, db, dlo, dhi = dst
    if ss and ds:
        if db >= sb:
            return '1'
        return '%s >= %s && %s <= %s' % (x, dlo, x, dhi)
    if not ss and not ds:
        if db >= sb:
            return '1'
        return '%s <= %s' % (x, dhi)
    if ss and not ds:
        if db >= sb:
            return '%s >= 0' % x
        return '%s >= 0 && (uint64_t)%s <= %s' % (x, x, dhi)
    # unsigned to signed
    if db > sb:
        return '1'
    return '(uint64_t)%s <= (uint64_t)%s' % (x, dhi)


def gen_int_conversions():
    for src in INTS:
        for dst in INTS:
            if src is dst:
                continue
            sn, sct, ss, sb, _, _ = src
            dn, dct, ds, db, _, _ = dst
            cond = int_fits(src, dst)
            w('static inline %s motl_as_%s_%s(%s x) {' % (dct, sn, dn, sct))
            if cond != '1':
                w('    if (!(%s)) motl_trap(MOTL_TRAP_CONVERSION);' % cond)
            w('    return (%s)x;' % dct)
            w('}')
            if db < sb:
                w('static inline %s motl_truncate_%s_%s(%s x) {' % (dct, sn, dn, sct))
                w('    uint64_t r = (uint64_t)x;')
                w('    return %s;' % from_u64_bits(dst))
                w('}')
            if db == sb:
                w('static inline %s motl_bitcast_%s_%s(%s x) { %s r; memcpy(&r, &x, sizeof r); return r; }' % (dct, sn, dn, sct, dct))
    w('')


def gen_float_conversions():
    for fn, fct in FLOATS:
        for it in INTS:
            n, ct, signed, bits, lo, hi = it
            # float -> int. Bounds are powers of two, exact in a double.
            if signed:
                upper = '%d.0' % (2 ** (bits - 1))
                lower_ok = 'd > %d.0' % (-(2 ** (bits - 1)) - 1) if bits < 64 else 'd >= -9223372036854775808.0'
            else:
                upper = '%d.0' % (2 ** bits)
                lower_ok = 'd > -1.0'
            w('static inline %s motl_truncate_%s_%s(%s x) {' % (ct, fn, n, fct))
            w('    double d = (double)x;')
            w('    if (!(%s && d < %s)) motl_trap(MOTL_TRAP_CONVERSION);' % (lower_ok, upper))
            w('    return (%s)d;' % ct)
            w('}')
            w('static inline %s motl_as_%s_%s(%s x) {' % (ct, fn, n, fct))
            w('    %s r = motl_truncate_%s_%s(x);' % (ct, fn, n))
            w('    if ((double)r != (double)x) motl_trap(MOTL_TRAP_CONVERSION);')
            w('    return r;')
            w('}')
            # int -> float
            w('static inline %s motl_truncate_%s_%s(%s x) { return (%s)x; }' % (fct, n, fn, ct, fct))
            w('static inline %s motl_as_%s_%s(%s x) {' % (fct, n, fn, ct))
            w('    %s r = (%s)x;' % (fct, fct))
            limit = '%d.0' % (2 ** (bits - 1) if signed else 2 ** bits)
            w('    if ((double)r >= %s || (%s)r != x) motl_trap(MOTL_TRAP_CONVERSION);' % (limit, ct))
            w('    return r;')
            w('}')
            if (fn == 'f32' and bits == 32) or (fn == 'f64' and bits == 64):
                w('static inline %s motl_bitcast_%s_%s(%s x) { %s r; memcpy(&r, &x, sizeof r); return r; }' % (ct, fn, n, fct, ct))
                w('static inline %s motl_bitcast_%s_%s(%s x) { %s r; memcpy(&r, &x, sizeof r); return r; }' % (fct, n, fn, ct, fct))
    # f64 -> f32 and back. Out-of-range double -> float is undefined in C,
    # so the rounding at the top of the float range is done by hand.
    w('static inline float motl_truncate_f64_f32(double x) {')
    w('    if (x != x) return (float)x;')
    w('    if (x >= 0x1.ffffffp127) return HUGE_VALF;')
    w('    if (x <= -0x1.ffffffp127) return -HUGE_VALF;')
    w('    if (x > (double)FLT_MAX) return FLT_MAX;')
    w('    if (x < -(double)FLT_MAX) return -FLT_MAX;')
    w('    return (float)x;')
    w('}')
    w('static inline float motl_as_f64_f32(double x) {')
    w('    float r = motl_truncate_f64_f32(x);')
    w('    if (x == x && (double)r != x) motl_trap(MOTL_TRAP_CONVERSION);')
    w('    return r;')
    w('}')
    w('static inline double motl_as_f32_f64(float x) { return (double)x; }')
    w('static inline float motl_fma_f32(float a, float b, float c) { return fmaf(a, b, c); }')
    w('static inline double motl_fma_f64(double a, double b, double c) { return fma(a, b, c); }')
    w('')


def gen_float_math():
    """The math operations on floats (SPEC.md section 6). The C library's
    functions, except minimum and maximum: NaN wins, and -0.0 < 0.0."""
    for fn, fct in FLOATS:
        f = 'f' if fn == 'f32' else ''
        for name, c in (('sqrt', 'sqrt'), ('sin', 'sin'), ('cos', 'cos'), ('tan', 'tan'), ('tanh', 'tanh'),
                        ('exp', 'exp'), ('log', 'log'), ('log10', 'log10'), ('floor', 'floor'), ('ceil', 'ceil'),
                        ('round', 'rint'), ('abs', 'fabs')):
            w('static inline %s motl_%s_%s(%s a) { return %s%s(a); }' % (fct, name, fn, fct, c, f))
        w('static inline %s motl_pow_%s(%s a, %s b) { return pow%s(a, b); }' % (fct, fn, fct, fct, f))
        w('static inline %s motl_min_%s(%s a, %s b) {' % (fct, fn, fct, fct))
        w('    if (a != a) return a;')
        w('    if (b != b) return b;')
        w('    if (a == b) return signbit(a) ? a : b;')
        w('    return a < b ? a : b;')
        w('}')
        w('static inline %s motl_max_%s(%s a, %s b) {' % (fct, fn, fct, fct))
        w('    if (a != a) return a;')
        w('    if (b != b) return b;')
        w('    if (a == b) return signbit(a) ? b : a;')
        w('    return a > b ? a : b;')
        w('}')
    w('')


def main():
    w('/* Generated by runtime/gen_ops.py. Do not edit. */')
    w('#ifndef MOTL_OPS_H')
    w('#define MOTL_OPS_H')
    w('')
    gen_bits_helpers()
    for t in INTS:
        gen_int_ops(t)
    gen_int_conversions()
    gen_float_conversions()
    gen_float_math()
    w('#endif')
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'motl_ops.h')
    with open(path, 'w') as f:
        f.write('\n'.join(out) + '\n')


main()
