"""Write the v0.1 part of the corpus: programs for everything beyond slice 1.

    python3 -I tools/gen_corpus_v01.py

tools/gen_corpus.py writes the slice 1 part. This file adds run/, trap/,
fail/ and test/ files whose names start with `v1_`, and the packages in
pkg/. It overwrites only those.

In a failing program, `@@` marks where the error is: it is removed, and its
line and column become the expectation. In a package, `@@` may be in any
one file, and the expectation names that file.
"""
import os
import shutil

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CORPUS = os.path.join(ROOT, 'corpus')


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w', newline='') as f:
        f.write(text)


def locate(src):
    """Remove the @@ marker; return (source, line, col)."""
    i = src.index('@@')
    before = src[:i]
    line = before.count('\n') + 1
    col = i - (before.rfind('\n') + 1) + 1
    return src[:i] + src[i + 2:], line, col


def run(name, src, out, status=0):
    header = '// expect: exit %d\n' % status
    write(os.path.join(CORPUS, 'run', 'v1_' + name + '.motl'), header + src)
    write(os.path.join(CORPUS, 'run', 'v1_' + name + '.out'), out)


def trap(name, kind, src, out='', err=None):
    write(os.path.join(CORPUS, 'trap', 'v1_' + name + '.motl'), '// expect: trap %s\n' % kind + src)
    write(os.path.join(CORPUS, 'trap', 'v1_' + name + '.out'), out)
    if err is not None:
        write(os.path.join(CORPUS, 'trap', 'v1_' + name + '.err'), err)


def fail(name, code, src):
    body, line, col = locate(src)
    # The header adds one line above the source.
    write(os.path.join(CORPUS, 'fail', 'v1_' + name + '.motl'), '// expect: error %s %d:%d\n' % (code, line + 1, col) + body)


def test(name, src, out, status):
    write(os.path.join(CORPUS, 'test', 'v1_' + name + '.motl'), '// expect: test %d\n' % status + src)
    write(os.path.join(CORPUS, 'test', 'v1_' + name + '.out'), out)


def pkg(name, files, expect, out=''):
    """files: {relative path: text}. expect: 'exit 0', 'test 1', 'trap KIND', or
    'error CODE' (the position comes from the @@ marker)."""
    d = os.path.join(CORPUS, 'pkg', name)
    if os.path.isdir(d):
        shutil.rmtree(d)
    where = None
    for rel, text in files.items():
        if '@@' in text:
            text, line, col = locate(text)
            where = '%s:%d:%d' % (rel, line, col)
        write(os.path.join(d, rel), text)
    if expect.startswith('error'):
        assert where, name
        expect = '%s %s' % (expect, where)
    write(os.path.join(d, 'expect'), expect + '\n')
    write(os.path.join(d, 'out'), out)


def main_fn(*lines):
    return 'fn main() {\n' + ''.join('    ' + l + '\n' for l in lines) + '}\n'


TOML = 'name = "%s"\nkind = "%s"\nstack_budget = 262144\n'

# ---------------------------------------------------------------- run: numbers

run('int_types', main_fn(
    'let small: u8 = 200;',
    'let wide: u32 = small;',
    'let sum: u32 = add(wide, 100);',
    'print_u64(sum);',
    'print("\\n");',
    'let low: i8 = neg(128);',
    'print_i64(low);',
    'print("\\n");',
    'let mixed: i64 = small;',
    'print_i64(mixed);',
    'print("\\n");',
    'let big: u64 = 18446744073709551615;',
    'print_u64(big);',
    'print("\\n");',
), '300\n-128\n200\n18446744073709551615\n')

run('literal_typing', main_fn(
    'let top: u16 = 65535;',
    'print_u64(add(top, 0));',
    'print("\\n");',
    'let tiny: i16 = sub(neg(32767), 1);',
    'print_i64(tiny);',
    'print("\\n");',
    'print_i64(add(2, 3));',
    'print("\\n");',
), '65535\n-32768\n5\n')

run('unsigned_bits', main_fn(
    'let bits: u8 = 0b10110110;',
    'print_u64(bit_and(bits, 0x0f));',
    'print(" ");',
    'print_u64(bit_or(bits, 1));',
    'print(" ");',
    'print_u64(bit_xor(bits, 0xff));',
    'print(" ");',
    'print_u64(bit_not(bits));',
    'print(" ");',
    'print_u64(shl(bits, 1));',
    'print(" ");',
    'print_u64(shr(bits, 4));',
    'print("\\n");',
    'let word: u32 = 0xdeadbeef;',
    'print_u64(shr(word, 16));',
    'print("\\n");',
), '6 183 73 73 108 11\n57005\n')

run('wrapping_small', main_fn(
    'let aa: u8 = 250;',
    'print_u64(wrap_add(aa, 10));',
    'print(" ");',
    'print_u64(wrap_mul(as(u8, 16), 16));',
    'print(" ");',
    'print_u64(wrap_sub(as(u8, 0), 1));',
    'print(" ");',
    'let bb: i8 = 127;',
    'print_i64(wrap_add(bb, 1));',
    'print("\\n");',
), '4 0 255 -128\n')

run('division_kinds', main_fn(
    'let aa: i32 = neg(7);',
    'print_i64(div_trunc(aa, 2));',
    'print(" ");',
    'print_i64(div_floor(aa, 2));',
    'print(" ");',
    'print_i64(rem(aa, 2));',
    'print(" ");',
    'print_i64(mod(aa, 2));',
    'print(" ");',
    'let bb: u16 = 17;',
    'print_u64(div_floor(bb, 5));',
    'print(" ");',
    'print_u64(mod(bb, 5));',
    'print("\\n");',
), '-3 -4 -1 1 3 2\n')

run('conversions', main_fn(
    'let count: i64 = 255;',
    'print_u64(as(u8, count));',
    'print(" ");',
    'let wide: u32 = 300;',
    'print_u64(truncate(u8, wide));',
    'print(" ");',
    'let raw: u8 = 255;',
    'print_i64(bitcast(i8, raw));',
    'print(" ");',
    'print_i64(as(i64, 3.0));',
    'print(" ");',
    'print_i64(truncate(i32, neg(2.7)));',
    'print(" ");',
    'let seven: f64 = as(f64, 7);',
    'print_i64(truncate(i64, mul(seven, 1.5)));',
    'print(" ");',
    'print_u64(bitcast(u64, 1.0));',
    'print(" ");',
    'let one: f32 = as(f32, 1.0);',
    'print_u64(bitcast(u32, one));',
    'print(" ");',
    'print_i64(as(i16, as(u8, 200)));',
    'print("\\n");',
), '255 44 -1 3 -2 10 4607182418800017408 1065353216 200\n')

run('floats', main_fn(
    'let third: f64 = div(1.0, 3.0);',
    'print_i64(truncate(i64, mul(third, 1000000.0)));',
    'print(" ");',
    'print_bool(eq(add(0.1, 0.2), 0.3));',
    'print(" ");',
    'print_i64(truncate(i64, mul(fma(0.1, 10.0, neg(1.0)), 100000000000000000000.0)));',
    'print(" ");',
    'print_i64(truncate(i64, sub(mul(0.1, 10.0), 1.0)));',
    'print(" ");',
    'let tenth: f32 = 0.1;',
    'let widened: f64 = tenth;',
    'print_bool(eq(widened, 0.1));',
    'print(" ");',
    'print_u64(bitcast(u32, tenth));',
    'print(" ");',
    'let nan: f64 = div(0.0, 0.0);',
    'print_bool(ne(nan, nan));',
    'print(" ");',
    'print_bool(lt(neg(0.5), 0.25));',
    'print("\\n");',
), '333333 false 5551 0 false 1036831949 true true\n')

run('f32_math', main_fn(
    'let aa: f32 = 1.5;',
    'let bb: f32 = 2.25;',
    'print_i64(truncate(i64, mul(add(aa, bb), 100.0)));',
    'print(" ");',
    'let narrowed: f32 = truncate(f32, 0.1);',
    'print_u64(bitcast(u32, narrowed));',
    'print(" ");',
    'print_i64(as(i64, as(f64, aa)));',
    'print("\\n");',
).replace('print_i64(as(i64, as(f64, aa)));', 'print_i64(truncate(i64, as(f64, aa)));'), '375 1036831949 1\n')

# ---------------------------------------------------------------- run: arrays, structs, enums

run('arrays', main_fn(
    'let digits: [4]i64 = [3, 1, 4, 1];',
    'var total: i64 = 0;',
    'for ii in 0..len(digits) {',
    '    total = add(total, digits[ii]);',
    '}',
    'print_i64(total);',
    'print(" ");',
    'var buf: [8]u8 = fill(0);',
    'buf[2] = 7;',
    'print_u64(buf[2]);',
    'print(" ");',
    'print_u64(len(buf));',
    'print(" ");',
    'let first: [3]i64 = [1, 2, 3];',
    'var copy: [3]i64 = first;',
    'copy[0] = 9;',
    'print_i64(first[0]);',
    'print_i64(copy[0]);',
    'print(" ");',
    'var grid: [3][3]bool = fill(fill(false));',
    'grid[1][2] = true;',
    'print_bool(grid[1][2]);',
    'print_bool(grid[2][1]);',
    'print("\\n");',
), '9 7 8 19 truefalse\n')

STRUCTS = '''struct point {
    xx: i64,
    yy: i64
}

struct shape {
    corner: point,
    sizes: [2]i64,
    filled: bool
}

fn length_squared(pp: point): i64 {
    return add(mul(pp.xx, pp.xx), mul(pp.yy, pp.yy));
}

fn main() {
    let pp: point = point { xx: 3, yy: 4 };
    print_i64(length_squared(pp));
    print(" ");
    var box: shape = shape { corner: pp, sizes: [10, 20], filled: false };
    box.corner.xx = 7;
    box.sizes[1] = 25;
    box.filled = true;
    print_i64(box.corner.xx);
    print(" ");
    print_i64(pp.xx);
    print(" ");
    print_i64(box.sizes[1]);
    print(" ");
    print_bool(box.filled);
    print("\\n");
}
'''
run('structs', STRUCTS, '25 7 3 25 true\n')

ENUMS = '''enum color {
    red,
    green,
    blue
}

fn describe(cc: color) {
    match cc {
        when color.red {
            print("red");
        }
        when color.green, color.blue {
            print("cool");
        }
    }
}

fn main() {
    describe(color.red);
    print(" ");
    describe(color.blue);
    print(" ");
    print_u64(as(u8, color.blue));
    print(" ");
    let picked: color = as(color, 1);
    print_bool(eq(picked, color.green));
    print_bool(ne(picked, color.red));
    print("\\n");
}
'''
run('enums', ENUMS, 'red cool 2 truetrue\n')

run('match_numbers', '''fn kind(nn: u8) {
    match nn {
        when 0 {
            print("zero");
        }
        when 1, 2, 3 {
            print("small");
        }
        else {
            print("big");
        }
    }
}

fn sign(nn: i32) {
    match nn {
        when neg(1) {
            print("minus one");
        }
        else {
            print("other");
        }
    }
}

fn main() {
    kind(0);
    print(" ");
    kind(2);
    print(" ");
    kind(200);
    print(" ");
    sign(neg(1));
    print("\\n");
}
''', 'zero small big minus one\n')

run('for_loops', main_fn(
    'var total: u32 = 0;',
    'for ii in 0..10 {',
    '    total = add(total, ii);',
    '}',
    'print_u64(total);',
    'print(" ");',
    'for jj in 5..5 {',
    '    print_i64(jj);',
    '}',
    'for kk in 0..100 {',
    '    if eq(kk, 3) {',
    '        break;',
    '    }',
    '    if eq(rem(kk, 2), 1) {',
    '        continue;',
    '    }',
    '    print_i64(kk);',
    '}',
    'print(" ");',
    'let low: u8 = 250;',
    'for nn in low..255 {',
    '    print_u64(nn);',
    '    print(",");',
    '}',
    'print("\\n");',
).replace('total = add(total, ii);', 'total = add(total, as(u32, ii));'), '45 02 250,251,252,253,254,\n')

run('while_break_continue', main_fn(
    'var nn: i64 = 0;',
    'while true {',
    '    nn = add(nn, 1);',
    '    if lt(nn, 3) {',
    '        continue;',
    '    }',
    '    if gt(nn, 5) {',
    '        break;',
    '    }',
    '    print_i64(nn);',
    '}',
    'print("\\n");',
), '345\n')

# ---------------------------------------------------------------- run: optionals and errors

run('optionals', '''fn find(items: []i64, target: i64): ?u64 {
    for ii in 0..len(items) {
        if eq(items[ii], target) {
            return some(ii);
        }
    }
    return none;
}

fn main() {
    let values: [5]i64 = [5, 3, 4, 1, 9];
    let at: u64 = find(values[0..5], 4) else {
        print("missing\\n");
        return;
    };
    print_u64(at);
    print(" ");
    print_bool(is_some(find(values[0..5], 7)));
    print(" ");
    var maybe: ?i64 = none;
    print_bool(is_some(maybe));
    print(" ");
    maybe = some(5);
    let inside: i64 = maybe else {
        return;
    }
    print_i64(inside);
    print("\\n");
}
'''.replace('''        return;
    };
    print_u64(at);''', '''        return;
    }
    print_u64(at);'''), '2 false false 5\n')

PARSE = '''enum parse_error {
    empty,
    bad_digit,
    too_big
}

fn parse_digits(text: []u8): u64 fails parse_error {
    if eq(len(text), 0) {
        fail parse_error.empty;
    }
    var value: u64 = 0;
    for ii in 0..len(text) {
        let ch: u8 = text[ii];
        if or(lt(ch, 48), gt(ch, 57)) {
            fail parse_error.bad_digit;
        }
        if gt(value, 1000000) {
            fail parse_error.too_big;
        }
        let digit: u64 = sub(ch, 48);
        value = add(mul(value, 10), digit);
    }
    return value;
}

fn show(text: []u8) {
    let value: u64 = parse_digits(text) else err {
        match err {
            when parse_error.empty {
                print("empty");
            }
            when parse_error.bad_digit {
                print("bad digit");
            }
            when parse_error.too_big {
                print("too big");
            }
        }
        print("\\n");
        return;
    }
    print_u64(value);
    print("\\n");
}

const good: [4]u8 = bytes_of("1234");
const bad: [3]u8 = bytes_of("1x3");

fn main() {
    show(good[0..4]);
    show(bad[0..3]);
    show(good[0..0]);
    show(good[1..3]);
}
'''
run('error_unions', PARSE, '1234\nbad digit\nempty\n23\n')

run('fails_without_value', '''enum check_error {
    negative
}

fn require_positive(nn: i64) fails check_error {
    if lt(nn, 0) {
        fail check_error.negative;
    }
}

fn main() {
    require_positive(5) else _ {
        print("five failed\\n");
        return;
    }
    print("five ok\\n");
    require_positive(neg(5)) else err {
        print_bool(eq(err, check_error.negative));
        print("\\n");
        exit(3);
    }
    print("not reached\\n");
}
''', 'five ok\ntrue\n', status=3)

# ---------------------------------------------------------------- run: modes and slices

run('inout', '''struct counter {
    hits: i64,
    misses: i64
}

fn bump(inout count: i64) {
    count = add(count, 1);
}

fn zero_first(inout buf: []u8) {
    buf[0] = 0;
}

fn main() {
    var nn: i64 = 0;
    bump(inout nn);
    bump(inout nn);
    print_i64(nn);
    print(" ");
    var stats: counter = counter { hits: 0, misses: 10 };
    bump(inout stats.misses);
    print_i64(stats.misses);
    print_i64(stats.hits);
    print(" ");
    var bytes: [4]u8 = [9, 9, 9, 9];
    zero_first(inout bytes[2..4]);
    print_u64(bytes[2]);
    print_u64(bytes[3]);
    print("\\n");
}
''', '2 110 09\n')

run('swap_sort', main_fn(
    'var values: [5]i64 = [5, 2, 9, 1, 7];',
    'for pass in 0..5 {',
    '    for ii in 0..sub(len(values), 1) {',
    '        if gt(values[ii], values[add(ii, 1)]) {',
    '            swap_elems(inout values, ii, add(ii, 1));',
    '        }',
    '    }',
    '    _ = pass;',
    '}',
    'for jj in 0..len(values) {',
    '    print_i64(values[jj]);',
    '    print(" ");',
    '}',
    'print("\\n");',
), '1 2 5 7 9 \n')

run('slices', '''fn sum(items: []i64): i64 {
    var total: i64 = 0;
    for ii in 0..len(items) {
        total = add(total, items[ii]);
    }
    return total;
}

fn sum_again(items: []i64): i64 {
    return sum(items);
}

fn main() {
    let values: [6]i64 = [1, 2, 3, 4, 5, 6];
    print_i64(sum(values[0..6]));
    print(" ");
    print_i64(sum(values[2..4]));
    print(" ");
    print_i64(sum_again(values[5..6]));
    print(" ");
    print_i64(sum(values[3..3]));
    print("\\n");
}
''', '21 7 6 0\n')

run('bytes', '''const greeting: [5]u8 = bytes_of("hello");
const label: [2]u8 = bytes_of("n=");

fn main() {
    print_bytes(greeting[0..5]);
    print(" ");
    print_bytes(greeting[1..3]);
    print("\\n");
    var buf: [16]u8 = fill(0);
    var pos: u64 = 0;
    let copied: u64 = copy_bytes(inout buf[0..16], pos, label[0..2]) else _ {
        return;
    }
    pos = add(pos, copied);
    let digits: u64 = format_u64(inout buf[0..16], pos, 42) else _ {
        return;
    }
    pos = add(pos, digits);
    buf[pos] = 10;
    print_bytes(buf[0..add(pos, 1)]);
    let tiny: [2]u8 = [0, 0];
    var room: [2]u8 = tiny;
    let wrote: u64 = format_u64(inout room[0..2], 0, 12345) else err {
        print_bool(eq(err, format_error.no_room));
        print("\\n");
        return;
    }
    print_u64(wrote);
}
''', 'hello el\nn=42\ntrue\n')

run('constants', '''struct point {
    xx: i64,
    yy: i64
}

enum color {
    red,
    green
}

const powers: [5]u16 = [1, 2, 4, 8, 16];
const origin: point = point { xx: 0, yy: neg(3) };
const favorite: color = color.green;
const pi: f64 = 3.14159;
const flags: [2]bool = [true, false];

fn main() {
    print_u64(powers[4]);
    print(" ");
    print_i64(origin.yy);
    print(" ");
    print_bool(eq(favorite, color.green));
    print(" ");
    print_i64(truncate(i64, mul(pi, 100.0)));
    print(" ");
    print_bool(flags[1]);
    print("\\n");
}
''', '16 -3 true 314 false\n')

run('widening_arguments', '''fn show(value: i64) {
    print_i64(value);
    print(" ");
}

fn wide(value: u64): u64 {
    return value;
}

fn main() {
    let small: u32 = 4000000000;
    show(small);
    let byte: u8 = 255;
    print_u64(wide(byte));
    let half: i16 = neg(7);
    show(half);
    print("\\n");
}
''', '4000000000 255-7 \n')

run('names_free_as_fields', '''struct entry {
    len: u64,
    match_count: u8
}

enum level {
    low,
    print
}

fn main() {
    let ee: entry = entry { len: 3, match_count: 1 };
    print_u64(ee.len);
    print_u64(ee.match_count);
    print_bool(eq(level.print, level.print));
    print("\\n");
}
''', '31true\n')

run('var_changed_by_inout_only', '''fn fill_in(inout slot: i64) {
    slot = 42;
}

fn main() {
    var answer: i64 = 0;
    fill_in(inout answer);
    print_i64(answer);
    print("\\n");
}
''', '42\n')

run('exit_status', main_fn('print("bye\\n");', 'let code: u8 = 3;', 'exit(code);'), 'bye\n', status=3)

# ---------------------------------------------------------------- run: runtime

run('files', '''const path: [9]u8 = bytes_of("notes.txt");
const text: [6]u8 = bytes_of("hello\\n");

fn main() {
    var out: file = file_create(path[0..9]) else err {
        print("create failed\\n");
        return;
    }
    let wrote: u64 = file_write(inout out, text[0..6]) else _ {
        file_close(sink out) else _ {
            return;
        }
        return;
    }
    file_close(sink out) else _ {
        return;
    }
    print_u64(wrote);
    print("\\n");
    var input: file = file_open_read(path[0..9]) else _ {
        print("open failed\\n");
        return;
    }
    var buf: [64]u8 = fill(0);
    let got: u64 = file_read(inout input, inout buf[0..64]) else _ {
        file_close(sink input) else _ {
            return;
        }
        return;
    }
    file_close(sink input) else _ {
        return;
    }
    print_bytes(buf[0..got]);
    var again: file = file_create(path[0..9]) else err {
        print_bool(eq(err, file_error.already_exists));
        print("\\n");
        return;
    }
    file_close(sink again) else _ {
        return;
    }
}
'''.replace('''    var out: file = file_create(path[0..9]) else err {
        print("create failed\\n");''', '''    var out: file = file_create(path[0..9]) else _ {
        print("create failed\\n");'''), '6\nhello\ntrue\n')

run('missing_file', '''const path: [11]u8 = bytes_of("missing.txt");

fn main() {
    var input: file = file_open_read(path[0..11]) else err {
        match err {
            when file_error.not_found {
                print("not found\\n");
            }
            when file_error.permission_denied, file_error.already_exists, file_error.is_directory, file_error.not_directory, file_error.no_space, file_error.too_many_open, file_error.bad_path, file_error.is_link, file_error.not_regular, file_error.io, file_error.unexpected {
                print("other\\n");
            }
        }
        return;
    }
    file_close(sink input) else _ {
        return;
    }
}
''', 'not found\n')

run('clock_and_sleep', main_fn(
    'let start: u64 = clock_mono_ns();',
    'sleep_ms(20);',
    'let elapsed: u64 = sub(clock_mono_ns(), start);',
    'print_bool(ge(elapsed, 20000000));',
    'print("\\n");',
), 'true\n')

run('write_stdout', '''const tail: [2]u8 = bytes_of("b\\n");

fn main() {
    print("a");
    let wrote: u64 = write_stdout(tail[0..2]) else _ {
        return;
    }
    print_u64(wrote);
    print("\\n");
}
''', 'ab\n2\n')

# ---------------------------------------------------------------- trap

trap('u8_overflow', 'overflow', main_fn('let aa: u8 = 200;', 'print_u64(add(aa, 100));'))
trap('i8_neg', 'overflow', main_fn('let aa: i8 = neg(128);', 'print_i64(neg(aa));'))
trap('index_bounds', 'bounds', main_fn('let values: [4]i64 = [1, 2, 3, 4];', 'var ii: u64 = 0;', 'while true {', '    print_i64(values[ii]);', '    ii = add(ii, 1);', '}'), out='1234')
trap('slice_bounds', 'bounds', '''fn total(items: []i64): i64 {
    return items[0];
}

fn main() {
    let values: [4]i64 = [1, 2, 3, 4];
    print_i64(total(values[2..5]));
}
''')
trap('shift_range', 'shift_range', main_fn('let one: u8 = 1;', 'var by: u8 = 7;', 'by = add(by, 1);', 'print_u64(shl(one, by));'))
trap('as_out_of_range', 'conversion', main_fn('let big: i64 = 300;', 'print_u64(as(u8, big));'))
trap('as_fraction', 'conversion', main_fn('let half: f64 = 2.5;', 'print_i64(as(i64, half));'))
trap('truncate_nan', 'conversion', main_fn('let nan: f64 = div(0.0, 0.0);', 'print_i64(truncate(i64, nan));'))
trap('enum_from_int', 'conversion', 'enum color {\n    red,\n    green\n}\n\n' + main_fn('let code: u8 = 7;', 'let cc: color = as(color, code);', 'print_bool(eq(cc, color.red));'))
trap('u32_divide_by_zero', 'divide_by_zero', main_fn('let aa: u32 = 10;', 'var bb: u32 = 1;', 'bb = sub(bb, 1);', 'print_u64(div_trunc(aa, bb));'))
trap('swap_bounds', 'bounds', main_fn('var values: [3]i64 = [1, 2, 3];', 'swap_elems(inout values, 0, 3);', 'print_i64(values[0]);'))
trap('expect_false', 'expect', main_fn('print("before\\n");', 'expect(eq(1, 2));', 'print("after\\n");'), out='before\n', err='trap: expect at 4:5\n')
trap('expect_eq_values', 'expect_eq', main_fn('let got: u32 = 4;', 'expect_eq(got, 5);'), err='trap: expect_eq at 4:5: got 4, expected 5\n')
trap('expect_eq_signed', 'expect_eq', main_fn('expect_eq(neg(3), 3);'), err='trap: expect_eq at 3:5: got -3, expected 3\n')

# ---------------------------------------------------------------- test builds

test('tests_pass', '''fn double(nn: i64): i64 {
    return mul(nn, 2);
}

test "doubles" {
    expect_eq(double(4), 8);
}

test "compares" {
    expect(lt(double(1), double(2)));
}
''', 'ok   main: doubles\nok   main: compares\n2 tests: 2 passed, 0 failed\n', 0)

test('tests_mixed', '''fn add_one(nn: i64): i64 {
    return add(nn, 1);
}

test "first" {
    print("output from first\\n");
    expect_eq(add_one(1), 2);
}

test "second" {
    expect_eq(add_one(2), 4);
}

test "third" {
    let big: u8 = 255;
    _ = add(big, 1);
}

fn main() {
    print("main does not run in a test build\\n");
}
''', 'output from first\nok   main: first\nFAIL main: second\n     trap: expect_eq at 12:5: got 3, expected 4\nFAIL main: third\n     trap: overflow\n3 tests: 1 passed, 2 failed\n', 1)

test('one_test', 'test "alone" {\n    expect(true);\n}\n', 'ok   main: alone\n1 test: 1 passed, 0 failed\n', 0)
test('no_tests', 'fn main() {\n    print("hi\\n");\n}\n', '0 tests: 0 passed, 0 failed\n', 0)

# ---------------------------------------------------------------- fail: types and declarations

fail('bad_array_size', 'bad_array_size', main_fn('let xs: [@@0]u8 = fill(0);', 'print_u64(len(xs));'))
fail('slice_type_local', 'slice_position', main_fn('let xs: @@[]u8 = fill(0);', 'print_u64(len(xs));'))
fail('handle_in_struct', 'handle_in_value', 'struct holder {\n    ff: @@file\n}\n\nfn main() {\n}\n')
fail('handle_in_let', 'handle_in_value', 'const path: [1]u8 = bytes_of("x");\n\n' + main_fn('let ff: @@file = file_open_read(path[0..1]) else _ {', '    return;', '}', 'file_close(sink ff) else _ {', '    return;', '}'))
fail('recursive_struct', 'recursive_type', 'struct node {\n    value: i64,\n    next: @@node\n}\n\nfn main() {\n}\n')
fail('recursive_through_array', 'recursive_type', 'struct outer {\n    inner: @@middle\n}\n\nstruct middle {\n    items: [2]outer\n}\n\nfn main() {\n}\n')
fail('duplicate_field_decl', 'duplicate_field', 'struct point {\n    xx: i64,\n    @@xx: i64\n}\n\nfn main() {\n}\n')
fail('duplicate_variant', 'duplicate_variant', 'enum color {\n    red,\n    @@red\n}\n\nfn main() {\n}\n')
fail('duplicate_struct_name', 'duplicate_name', 'struct point {\n    xx: i64\n}\n\nenum @@point {\n    one\n}\n\nfn main() {\n}\n')
fail('function_named_like_struct', 'duplicate_name', 'struct point {\n    xx: i64\n}\n\nfn @@point() {\n}\n\nfn main() {\n}\n')
fail('unknown_type_suggest', 'unknown_type', main_fn('let xx: @@u63 = 1;', 'print_u64(xx);'))
fail('unknown_type_foreign', 'unknown_type', 'fn show(value: @@int) {\n    _ = value;\n}\n\nfn main() {\n}\n')
fail('reserved_builtin_local', 'reserved_name', main_fn('let @@len: u64 = 1;', 'print_u64(len);'))
fail('reserved_runtime_fn', 'reserved_name', 'fn @@file_read() {\n}\n\nfn main() {\n}\n')
fail('reserved_type_struct', 'reserved_name', 'struct @@file {\n    xx: i64\n}\n\nfn main() {\n}\n')
fail('keyword_as_variable', 'syntax_error', main_fn('let @@in: i64 = 1;'))
fail('keyword_struct_name', 'syntax_error', 'struct @@test {\n    xx: i64\n}\n\nfn main() {\n}\n')

# ---------------------------------------------------------------- fail: literals and numbers

fail('literal_range_u8', 'literal_range', main_fn('let xx: u8 = @@256;', 'print_u64(xx);'))
fail('literal_range_neg_unsigned', 'literal_range', main_fn('let xx: u8 = @@neg(1);', 'print_u64(xx);'))
fail('literal_range_i8', 'literal_range', main_fn('let xx: i8 = @@neg(129);', 'print_i64(xx);'))
fail('literal_too_big_for_any', 'literal_overflow', main_fn('print_u64(@@18446744073709551616);'))
fail('float_literal_range', 'literal_range', main_fn('let ff: f32 = @@1000000000000000000000000000000000000000.0;', '_ = ff;'))
fail('int_for_float', 'type_mismatch', main_fn('let ff: f64 = @@1;', '_ = ff;'))
fail('float_for_int_arg', 'type_mismatch', main_fn('print_i64(@@2.5);'))
fail('operands_differ', 'type_mismatch', main_fn('let aa: u8 = 1;', 'let bb: u32 = 2;', 'print_u64(add(aa, @@bb));'))
fail('narrowing_implicit', 'type_mismatch', main_fn('let big: u32 = 1;', 'let small: u8 = @@big;', 'print_u64(small);'))
fail('signed_to_unsigned', 'type_mismatch', main_fn('let ii: i64 = 1;', 'let uu: u64 = @@ii;', 'print_u64(uu);'))
fail('unsigned_to_same_signed', 'type_mismatch', main_fn('let uu: u32 = 1;', 'let ii: i32 = @@uu;', 'print_i64(ii);'))
fail('signed_index', 'type_mismatch', main_fn('let values: [2]i64 = [1, 2];', 'let ii: i64 = 0;', 'print_i64(values[@@ii]);'))
fail('compare_arrays', 'type_mismatch', main_fn('let aa: [2]i64 = [1, 2];', 'let bb: [2]i64 = [1, 2];', 'print_bool(eq(@@aa, bb));'))
fail('bit_and_signed', 'type_mismatch', main_fn('let aa: i32 = 1;', 'print_i64(bit_and(@@aa, aa));'))
fail('div_on_integers', 'type_mismatch', main_fn('let aa: i64 = 6;', 'print_i64(div(@@aa, 2));'))
fail('neg_unsigned', 'type_mismatch', main_fn('let aa: u8 = 1;', 'print_u64(neg(@@aa));'))
fail('shift_signed', 'type_mismatch', main_fn('let aa: i64 = 1;', 'print_i64(shl(@@aa, 2));'))

# ---------------------------------------------------------------- fail: conversions

fail('convert_same_type', 'bad_conversion', main_fn('let aa: i64 = 1;', 'print_i64(@@as(i64, aa));'))
fail('truncate_widening', 'bad_conversion', main_fn('let aa: u8 = 1;', 'print_u64(@@truncate(u64, aa));'))
fail('bitcast_width', 'bad_conversion', main_fn('let aa: f64 = 1.0;', 'print_u64(@@bitcast(u32, aa));'))
fail('convert_bool', 'bad_conversion', main_fn('let flag: bool = true;', 'print_u64(@@as(u8, flag));'))
fail('truncate_enum', 'bad_conversion', 'enum color {\n    red\n}\n\n' + main_fn('print_u64(@@truncate(u8, color.red));'))

# ---------------------------------------------------------------- fail: struct and array literals

POINT = 'struct point {\n    xx: i64,\n    yy: i64\n}\n\n'
fail('missing_field', 'missing_field', POINT + main_fn('let pp: point = point { xx: 1 @@};', 'print_i64(pp.xx);'))
fail('field_order', 'field_order', POINT + main_fn('let pp: point = point { @@yy: 2, xx: 1 };', 'print_i64(pp.xx);'))
fail('unknown_field_literal', 'unknown_field', POINT + main_fn('let pp: point = point { xx: 1, @@zz: 2 };', 'print_i64(pp.xx);'))
fail('duplicate_field_literal', 'duplicate_field', POINT + main_fn('let pp: point = point { xx: 1, @@xx: 2 };', 'print_i64(pp.xx);'))
fail('unknown_field_access', 'unknown_field', POINT + main_fn('let pp: point = point { xx: 1, yy: 2 };', 'print_i64(pp.@@zz);'))
fail('array_length', 'array_length', main_fn('let xs: [3]i64 = @@[1, 2];', 'print_i64(xs[0]);'))
fail('fill_without_type', 'no_type_context', main_fn('_ = @@fill(0);'))
fail('none_without_type', 'no_type_context', main_fn('_ = @@none;'))
fail('string_as_bytes', 'type_mismatch', main_fn('let word: [2]u8 = @@"hi";', 'print_u64(word[0]);'))
fail('bytes_of_empty', 'bad_array_size', 'const empty: [1]u8 = bytes_of(@@"");\n\nfn main() {\n    print_u64(empty[0]);\n}\n')
fail('not_indexable', 'not_indexable', main_fn('let xx: i64 = 5;', 'print_i64(xx@@[0]);'))
fail('not_callable', 'not_callable', main_fn('let values: [1]i64 = [1];', 'print_i64(values[0]@@(1));'))

# ---------------------------------------------------------------- fail: enums and match

COLOR = 'enum color {\n    red,\n    green,\n    blue\n}\n\n'
fail('unknown_variant', 'unknown_variant', COLOR + main_fn('let cc: color = color.@@purple;', 'print_bool(eq(cc, color.red));'))
fail('missing_arm', 'missing_arm', COLOR + 'fn show(cc: color) {\n    match cc {\n        when color.red {\n            print("r");\n        }\n        when color.green {\n            print("g");\n        }\n    @@}\n}\n\nfn main() {\n    show(color.red);\n}\n')
fail('duplicate_arm', 'duplicate_arm', COLOR + 'fn show(cc: color) {\n    match cc {\n        when color.red, color.green {\n            print("rg");\n        }\n        when color.blue, @@color.red {\n            print("b");\n        }\n    }\n}\n\nfn main() {\n    show(color.red);\n}\n')
fail('match_else_on_enum', 'match_else', COLOR + 'fn show(cc: color) {\n    match cc {\n        when color.red {\n            print("r");\n        }\n        @@else {\n            print("other");\n        }\n    }\n}\n\nfn main() {\n    show(color.red);\n}\n')
fail('match_number_needs_else', 'match_else', 'fn show(nn: u8) {\n    match nn {\n        when 1 {\n            print("one");\n        }\n    @@}\n}\n\nfn main() {\n    show(1);\n}\n')
fail('match_bool', 'type_mismatch', 'fn show(flag: bool) {\n    match @@flag {\n        when true {\n            print("yes");\n        }\n    }\n}\n\nfn main() {\n    show(true);\n}\n')
fail('arm_wrong_type', 'type_mismatch', COLOR + 'fn show(cc: color) {\n    match cc {\n        when @@1 {\n            print("one");\n        }\n    }\n}\n\nfn main() {\n    show(color.red);\n}\n')

# ---------------------------------------------------------------- fail: flow

fail('break_outside', 'break_outside', main_fn('@@break;'))
fail('continue_outside', 'break_outside', 'fn helper() {\n    @@continue;\n}\n\nfn main() {\n    helper();\n}\n')
fail('after_break', 'unreachable_code', main_fn('while true {', '    break;', '    @@print("x");', '}'))
fail('after_exit', 'unreachable_code', main_fn('exit(0);', '@@print("x");'))
fail('for_range_types', 'type_mismatch', main_fn('let low: u8 = 0;', 'let high: u16 = 3;', 'for ii in low..@@high {', '    print_u64(ii);', '}'))
fail('assign_for_variable', 'not_assignable', main_fn('for ii in 0..3 {', '    @@ii = 5;', '}'))
fail('assign_constant', 'not_assignable', 'const limit: i64 = 3;\n\n' + main_fn('@@limit = 4;'))
fail('assign_let_field', 'not_assignable', POINT + main_fn('let pp: point = point { xx: 1, yy: 2 };', '@@pp.xx = 3;', 'print_i64(pp.xx);'))
fail('assign_let_element', 'not_assignable', main_fn('let values: [2]i64 = [1, 2];', '@@values[0] = 3;', 'print_i64(values[0]);'))
fail('shadow_for_variable', 'shadowing', main_fn('let ii: u64 = 0;', 'for @@ii in 0..3 {', '    print_u64(ii);', '}'))
fail('shadow_item', 'shadowing', POINT + main_fn('let @@point: i64 = 1;', 'print_i64(point);'))
fail('missing_return_after_match', 'missing_return', COLOR + 'fn code(cc: color): u8 {\n    match cc {\n        when color.red {\n            return 1;\n        }\n        when color.green {\n            return 2;\n        }\n        when color.blue {\n            print("b");\n        }\n    }\n@@}\n\nfn main() {\n    print_u64(code(color.red));\n}\n')

# ---------------------------------------------------------------- fail: modes

BUMP = 'fn bump(inout count: i64) {\n    count = add(count, 1);\n}\n\n'
SHOW = 'fn show(value: i64) {\n    print_i64(value);\n}\n\n'
fail('inout_missing_at_call', 'mode_mismatch', BUMP + main_fn('var nn: i64 = 0;', 'bump(@@nn);', 'print_i64(nn);'))
fail('inout_extra_at_call', 'mode_mismatch', SHOW + main_fn('var nn: i64 = 0;', 'show(@@inout nn);', 'nn = 1;'))
fail('inout_literal', 'not_a_place', BUMP + main_fn('bump(inout @@5);'))
fail('inout_let', 'not_a_place', BUMP + main_fn('let nn: i64 = 0;', 'bump(inout @@nn);'))
fail('sink_non_handle_param', 'mode_mismatch', 'fn take(sink @@value: i64) {\n    _ = value;\n}\n\nfn main() {\n}\n')
fail('handle_param_without_mode', 'mode_mismatch', 'fn take(@@handle: file) {\n    _ = handle;\n}\n\nfn main() {\n}\n')
fail('exclusive_access', 'exclusive_access', 'fn pair(inout aa: [2]i64, bb: [2]i64) {\n    aa[0] = bb[1];\n}\n\n' + main_fn('var values: [2]i64 = [1, 2];', 'pair(inout values, @@values);', 'print_i64(values[0]);'))
fail('slice_as_value', 'slice_position', main_fn('let values: [4]u8 = [1, 2, 3, 4];', 'let part: [2]u8 = values[0@@..2];', 'print_u64(part[0]);'))

# ---------------------------------------------------------------- fail: errors and optionals

PARSE_ERR = 'enum parse_error {\n    bad\n}\n\nfn parse(nn: i64): u64 fails parse_error {\n    if lt(nn, 0) {\n        fail parse_error.bad;\n    }\n    return 1;\n}\n\n'
fail('unhandled_error', 'unhandled_error', PARSE_ERR + main_fn('let value: u64 = @@parse(1);', 'print_u64(value);'))
fail('unhandled_nested', 'unhandled_error', PARSE_ERR + main_fn('print_u64(@@parse(1));'))
fail('unhandled_discard', 'unhandled_error', PARSE_ERR + main_fn('_ = @@parse(1);'))
fail('else_not_ending', 'else_not_ending', PARSE_ERR + main_fn('let value: u64 = parse(1) else _ {', '    print("failed\\n");', '@@}', 'print_u64(value);'))
fail('else_on_plain_value', 'bad_else', main_fn('let value: i64 = add(1, 2) @@else _ {', '    return;', '}', 'print_i64(value);'))
fail('else_binding_on_optional', 'bad_else', main_fn('let maybe: ?i64 = some(1);', 'let value: i64 = maybe @@else err {', '    return;', '}', 'print_i64(value);'))
fail('else_missing_binding', 'bad_else', PARSE_ERR + main_fn('let value: u64 = parse(1) @@else {', '    return;', '}', 'print_u64(value);'))
fail('fail_outside', 'type_mismatch', 'enum oops {\n    bad\n}\n\nfn helper() {\n    @@fail oops.bad;\n}\n\nfn main() {\n    helper();\n}\n')
fail('fail_wrong_type', 'type_mismatch', 'enum oops {\n    bad\n}\n\nenum other {\n    worse\n}\n\nfn helper() fails oops {\n    fail @@other.worse;\n}\n\nfn main() {\n    helper() else _ {\n        return;\n    }\n}\n')
fail('fails_not_enum', 'type_mismatch', 'fn helper() fails @@i64 {\n}\n\nfn main() {\n}\n')

# ---------------------------------------------------------------- fail: handles

PATH = 'const path: [5]u8 = bytes_of("a.txt");\n\n'
fail('handle_not_closed', 'handle_not_closed', PATH + main_fn('var ff: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'var buf: [4]u8 = fill(0);', 'let got: u64 = file_read(inout ff, inout buf[0..4]) else _ {', '    @@return;', '}', 'print_u64(got);', 'file_close(sink ff) else _ {', '    return;', '}'))
fail('handle_never_closed', 'handle_not_closed', PATH + 'fn main() {\n    var ff: file = file_open_read(path[0..5]) else _ {\n        return;\n    }\n    var buf: [4]u8 = fill(0);\n    let got: u64 = file_read(inout ff, inout buf[0..4]) else _ {\n        exit(1);\n    }\n    print_u64(got);\n@@}\n')
fail('handle_closed_twice', 'handle_used_after_close', PATH + main_fn('var ff: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'file_close(sink ff) else _ {', '    return;', '}', 'file_close(sink @@ff) else _ {', '    return;', '}'))
fail('handle_maybe_closed', 'handle_maybe_closed', PATH + main_fn('var ff: file = file_open_read(path[0..5]) else _ {', '    return;', '}', '@@if true {', '    file_close(sink ff) else _ {', '        return;', '    }', '}'))
fail('handle_closed_in_loop', 'handle_closed_in_loop', PATH + main_fn('var ff: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'for ii in 0..2 {', '    _ = ii;', '    file_close(sink ff) else _ {', '        return;', '    }', '@@}'))
fail('handle_copy_var', 'handle_copy', PATH + main_fn('var ff: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'var gg: file = @@ff;', 'file_close(sink gg) else _ {', '    return;', '}'))
fail('handle_discard', 'handle_copy', PATH + main_fn('var ff: file = file_open_read(path[0..5]) else _ {', '    return;', '}', '_ = @@ff;', 'file_close(sink ff) else _ {', '    return;', '}'))

# ---------------------------------------------------------------- fail: constants, modules, misc

fail('const_computed', 'not_constant', 'const total: i64 = @@add(1, 2);\n\nfn main() {\n    print_i64(total);\n}\n')
fail('const_from_const', 'not_constant', 'const base: i64 = 1;\nconst other: i64 = @@base;\n\nfn main() {\n    print_i64(other);\n}\n')
fail('use_in_single_file', 'unknown_module', 'use @@helpers;\n\nfn main() {\n}\n')
fail('use_after_item', 'syntax_error', 'fn helper() {\n}\n\n@@use other;\n\nfn main() {\n}\n')
fail('duplicate_test', 'duplicate_test', 'test "same" {\n    expect(true);\n}\n\ntest @@"same" {\n    expect(true);\n}\n')
fail('void_runtime_value', 'void_value', main_fn('let nothing: i64 = @@sleep_ms(1);', '_ = nothing;'))
fail('runtime_arity', 'wrong_arity', main_fn('@@sleep_ms();'))
fail('const_inside_function', 'syntax_error', main_fn('@@const limit: i64 = 3;'))
fail('main_fails', 'bad_main', 'enum oops {\n    bad\n}\n\nfn @@main() fails oops {\n}\n')

# ---------------------------------------------------------------- packages

pkg('hello_pkg', {
    'motl.toml': TOML % ('hello_pkg', 'program'),
    'src/main.motl': 'fn main() {\n    print("hello from a package\\n");\n}\n',
}, 'exit 0', 'hello from a package\n')

pkg('two_modules', {
    'motl.toml': TOML % ('two_modules', 'program'),
    'src/main.motl': 'use geometry;\n\nfn main() {\n    let pp: geometry.point = geometry.point { xx: 3, yy: 4 };\n    print_i64(geometry.area(pp));\n    print("\\n");\n}\n',
    'src/geometry.motl': 'pub struct point {\n    xx: i64,\n    yy: i64\n}\n\nfn product(aa: i64, bb: i64): i64 {\n    return mul(aa, bb);\n}\n\npub fn area(pp: point): i64 {\n    return product(pp.xx, pp.yy);\n}\n',
}, 'exit 0', '12\n')

pkg('nested_module', {
    'motl.toml': TOML % ('nested_module', 'program'),
    'src/main.motl': 'use net.http;\n\nfn main() {\n    match http.status_class(404) {\n        when http.class.ok {\n            print("ok\\n");\n        }\n        when http.class.client_error {\n            print("client error\\n");\n        }\n        when http.class.other {\n            print("other\\n");\n        }\n    }\n}\n',
    'src/net/http.motl': 'pub enum class {\n    ok,\n    client_error,\n    other\n}\n\npub fn status_class(code: u16): class {\n    if and(ge(code, 200), lt(code, 300)) {\n        return class.ok;\n    }\n    if and(ge(code, 400), lt(code, 500)) {\n        return class.client_error;\n    }\n    return class.other;\n}\n',
}, 'exit 0', 'client error\n')

pkg('library_tests', {
    'motl.toml': TOML % ('library_tests', 'library'),
    'src/main.motl': 'use mathx;\n\ntest "uses mathx" {\n    expect_eq(mathx.square(3), 9);\n}\n',
    'src/mathx.motl': 'pub fn square(nn: i64): i64 {\n    return mul(nn, nn);\n}\n\nfn cube(nn: i64): i64 {\n    return mul(nn, square(nn));\n}\n\ntest "squares" {\n    expect_eq(square(4), 16);\n}\n\ntest "cubes" {\n    expect_eq(cube(2), 9);\n}\n',
}, 'test 1', 'ok   main: uses mathx\nok   mathx: squares\nFAIL mathx: cubes\n     trap: expect_eq at src/mathx.motl:14:5: got 8, expected 9\n3 tests: 2 passed, 1 failed\n')

pkg('error_in_module', {
    'motl.toml': TOML % ('error_in_module', 'program'),
    'src/main.motl': 'use helpers;\n\nfn main() {\n    helpers.greet();\n}\n',
    'src/helpers.motl': 'pub fn greet() {\n    print(@@42);\n}\n',
}, 'error type_mismatch')

pkg('not_public', {
    'motl.toml': TOML % ('not_public', 'program'),
    'src/main.motl': 'use helpers;\n\nfn main() {\n    helpers.@@secret();\n}\n',
    'src/helpers.motl': 'fn secret() {\n    print("hidden\\n");\n}\n',
}, 'error not_public')

pkg('unknown_module', {
    'motl.toml': TOML % ('unknown_module', 'program'),
    'src/main.motl': 'use @@helpres;\n\nfn main() {\n}\n',
    'src/helpers.motl': 'pub fn greet() {\n}\n',
}, 'error unknown_module')

pkg('module_cycle', {
    'motl.toml': TOML % ('module_cycle', 'program'),
    'src/main.motl': 'use alpha;\n\nfn main() {\n    alpha.one();\n}\n',
    'src/alpha.motl': 'use @@beta;\n\npub fn one() {\n    beta.two();\n}\n',
    'src/beta.motl': 'use alpha;\n\npub fn two() {\n    alpha.three();\n}\n',
}, 'error module_cycle')

pkg('unused_use', {
    'motl.toml': TOML % ('unused_use', 'program'),
    'src/main.motl': 'use @@helpers;\n\nfn main() {\n}\n',
    'src/helpers.motl': 'pub fn greet() {\n}\n',
}, 'error unused_use')

pkg('duplicate_use', {
    'motl.toml': TOML % ('duplicate_use', 'program'),
    'src/main.motl': 'use net.http;\nuse @@web.http;\n\nfn main() {\n    http.one();\n}\n',
    'src/net/http.motl': 'pub fn one() {\n}\n',
    'src/web/http.motl': 'pub fn one() {\n}\n',
}, 'error duplicate_use')

pkg('bad_module_name', {
    'motl.toml': TOML % ('bad_module_name', 'program'),
    'src/main.motl': 'fn main() {\n}\n',
    'src/Helpers.motl': '@@pub fn greet() {\n}\n',
}, 'error bad_module_name')

pkg('no_main_file', {
    'motl.toml': '@@' + TOML % ('no_main_file', 'program'),
    'src/helpers.motl': 'pub fn greet() {\n}\n',
}, 'error missing_main')

pkg('bad_kind', {
    'motl.toml': 'name = "bad_kind"\nkind = @@"app"\nstack_budget = 262144\n',
    'src/main.motl': 'fn main() {\n}\n',
}, 'error bad_config')

pkg('missing_key', {
    'motl.toml': 'name = "missing_key"\nkind = "program"@@\n',
    'src/main.motl': 'fn main() {\n}\n',
}, 'error bad_config')

pkg('library_build', {
    'motl.toml': 'name = "library_build"\nkind = @@"library"\nstack_budget = 262144\n',
    'src/main.motl': 'fn helper() {\n}\n',
}, 'error bad_config')

# Kernel contracts (SPEC.md sections 9.2 and 9.3). Symbolic links, FIFOs and
# sockets need a prepared directory or a peer, so runtime/test/test_kernel.c
# covers those; here are the parts a program can set up for itself.

run('close_in_both_branches', '''const path: [9]u8 = bytes_of("notes.txt");

fn main() {
    var out: file = file_create(path[0..9]) else _ {
        return;
    }
    let flag: bool = eq(len(path), 9);
    if flag {
        file_close(sink out) else _ {
            return;
        }
        print("then\\n");
    } else {
        print("else\\n");
        file_close(sink out) else _ {
            return;
        }
    }
}
''', 'then\n')

run('open_under', '''const root: [1]u8 = bytes_of(".");
const name: [9]u8 = bytes_of("notes.txt");
const upper: [9]u8 = bytes_of("NOTES.TXT");
const dotted: [11]u8 = bytes_of("./notes.txt");
const rooted: [10]u8 = bytes_of("/notes.txt");
const trailing: [10]u8 = bytes_of("notes.txt/");
const missing: [7]u8 = bytes_of("missing");
const text: [6]u8 = bytes_of("hello\\n");

fn show(err: file_error) {
    match err {
        when file_error.not_found {
            print("not_found\\n");
        }
        when file_error.bad_path {
            print("bad_path\\n");
        }
        when file_error.not_directory {
            print("not_directory\\n");
        }
        when file_error.permission_denied, file_error.already_exists, file_error.is_directory, file_error.no_space, file_error.too_many_open, file_error.is_link, file_error.not_regular, file_error.io, file_error.unexpected {
            print("other\\n");
        }
    }
}

fn try_open(dir: []u8, path: []u8) {
    var input: file = file_open_under(dir, path) else err {
        show(err);
        return;
    }
    let size: u64 = file_size(inout input) else _ {
        file_close(sink input) else _ {
            return;
        }
        return;
    }
    print_u64(size);
    print("\\n");
    file_close(sink input) else _ {
        return;
    }
}

fn main() {
    var out: file = file_create(name[0..9]) else _ {
        return;
    }
    let wrote: u64 = file_write(inout out, text[0..6]) else _ {
        file_close(sink out) else _ {
            return;
        }
        return;
    }
    _ = wrote;
    file_close(sink out) else _ {
        return;
    }
    try_open(root[0..1], name[0..9]);
    try_open(root[0..1], upper[0..9]);
    try_open(root[0..1], dotted[0..11]);
    try_open(root[0..1], rooted[0..10]);
    try_open(root[0..1], trailing[0..10]);
    try_open(root[0..1], missing[0..7]);
    try_open(name[0..9], name[0..9]);
}
''', '6\nnot_found\nbad_path\nbad_path\nbad_path\nnot_found\nnot_directory\n')

ACCEPT = '''const localhost: [4]u8 = [127, 0, 0, 1];

fn main() {
    var server: listener = tcp_listen(localhost, 8090, 4) else _ {
        return;
    }
    var peer: conn = tcp_accept(inout server) else _ {
        listener_close(sink server) else _ {
            return;
        }
        return;
    }
'''
LISTENER_END = '''    listener_close(sink server) else _ {
        return;
    }
}
'''

fail('conn_close_needs_linger', 'wrong_arity', ACCEPT + '''    @@conn_close(sink peer) else _ {
        listener_close(sink server) else _ {
            return;
        }
        return;
    }
''' + LISTENER_END)

fail('conn_abort_cannot_fail', 'bad_else', ACCEPT + '''    conn_abort(sink peer) @@else _ {
        listener_close(sink server) else _ {
            return;
        }
        return;
    }
''' + LISTENER_END)

fail('conn_abort_consumes', 'handle_used_after_close', ACCEPT + '''    conn_abort(sink peer);
    conn_abort(sink @@peer);
''' + LISTENER_END)

fail('conn_not_closed_help', 'handle_not_closed', ACCEPT + '''    listener_close(sink server) else _ {
        @@return;
    }
}
''')

print('wrote the v0.1 corpus')
