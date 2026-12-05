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


def pkg(name, files, expect, out='', err=None):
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
    if err is not None:
        write(os.path.join(d, 'err'), err)


def main_fn(*lines):
    return 'function main() {\n' + ''.join('    ' + l + '\n' for l in lines) + '}\n'


TOML = 'name = "%s"\nkind = "%s"\nstack_budget = 262144\nlexicons = []\n'
TOML_WITH = 'name = "%s"\nkind = "%s"\nstack_budget = 262144\nlexicons = [%s]\n'

# ---------------------------------------------------------------- run: numbers

run('int_types', main_fn(
    'let small: u8 = 200;',
    'let wide: u32 = small;',
    'let sum: u32 = add(wide, 100);',
    'print_u64(sum);',
    'print("\\n");',
    'let low: i8 = negate(128);',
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
    'let tiny: i16 = subtract(negate(32767), 1);',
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
    'print_u64(bit_exclusive_or(bits, 0xff));',
    'print(" ");',
    'print_u64(bit_not(bits));',
    'print(" ");',
    'print_u64(shift_left(bits, 1));',
    'print(" ");',
    'print_u64(shift_right(bits, 4));',
    'print("\\n");',
    'let word: u32 = 0xdeadbeef;',
    'print_u64(shift_right(word, 16));',
    'print("\\n");',
), '6 183 73 73 108 11\n57005\n')

run('wrapping_small', main_fn(
    'let left: u8 = 250;',
    'print_u64(wrap_add(left, 10));',
    'print(" ");',
    'print_u64(wrap_multiply(as(u8, 16), 16));',
    'print(" ");',
    'print_u64(wrap_subtract(as(u8, 0), 1));',
    'print(" ");',
    'let right: i8 = 127;',
    'print_i64(wrap_add(right, 1));',
    'print("\\n");',
), '4 0 255 -128\n')

run('division_kinds', main_fn(
    'let left: i32 = negate(7);',
    'print_i64(divide_truncate(left, 2));',
    'print(" ");',
    'print_i64(divide_floor(left, 2));',
    'print(" ");',
    'print_i64(remainder(left, 2));',
    'print(" ");',
    'print_i64(modulo(left, 2));',
    'print(" ");',
    'let right: u16 = 17;',
    'print_u64(divide_floor(right, 5));',
    'print(" ");',
    'print_u64(modulo(right, 5));',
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
    'print_i64(truncate(i32, negate(2.7)));',
    'print(" ");',
    'let seven: f64 = as(f64, 7);',
    'print_i64(truncate(i64, multiply(seven, 1.5)));',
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
    'let third: f64 = divide(1.0, 3.0);',
    'print_i64(truncate(i64, multiply(third, 1000000.0)));',
    'print(" ");',
    'print_bool(equal(add(0.1, 0.2), 0.3));',
    'print(" ");',
    'print_i64(truncate(i64, multiply(fused_multiply_add(0.1, 10.0, negate(1.0)), 100000000000000000000.0)));',
    'print(" ");',
    'print_i64(truncate(i64, subtract(multiply(0.1, 10.0), 1.0)));',
    'print(" ");',
    'let tenth: f32 = 0.1;',
    'let widened: f64 = tenth;',
    'print_bool(equal(widened, 0.1));',
    'print(" ");',
    'print_u64(bitcast(u32, tenth));',
    'print(" ");',
    'let nan: f64 = divide(0.0, 0.0);',
    'print_bool(not_equal(nan, nan));',
    'print(" ");',
    'print_bool(less(negate(0.5), 0.25));',
    'print("\\n");',
), '333333 false 5551 0 false 1036831949 true true\n')

run('f32_math', main_fn(
    'let left: f32 = 1.5;',
    'let right: f32 = 2.25;',
    'print_i64(truncate(i64, multiply(add(left, right), 100.0)));',
    'print(" ");',
    'let narrowed: f32 = truncate(f32, 0.1);',
    'print_u64(bitcast(u32, narrowed));',
    'print(" ");',
    'print_i64(as(i64, as(f64, left)));',
    'print("\\n");',
).replace('print_i64(as(i64, as(f64, left)));', 'print_i64(truncate(i64, as(f64, left)));'), '375 1036831949 1\n')

# ---------------------------------------------------------------- run: arrays, structs, enums

run('arrays', main_fn(
    'let digits: [4]i64 = [3, 1, 4, 1];',
    'mutable total: i64 = 0;',
    'for index in 0..length(digits) {',
    '    total = add(total, digits[index]);',
    '}',
    'print_i64(total);',
    'print(" ");',
    'mutable buffer: [8]u8 = fill(0);',
    'buffer[2] = 7;',
    'print_u64(buffer[2]);',
    'print(" ");',
    'print_u64(length(buffer));',
    'print(" ");',
    'let first: [3]i64 = [1, 2, 3];',
    'mutable copy: [3]i64 = first;',
    'copy[0] = 9;',
    'print_i64(first[0]);',
    'print_i64(copy[0]);',
    'print(" ");',
    'mutable grid: [3][3]bool = fill(fill(false));',
    'grid[1][2] = true;',
    'print_bool(grid[1][2]);',
    'print_bool(grid[2][1]);',
    'print("\\n");',
), '9 7 8 19 truefalse\n')

STRUCTS = '''struct point {
    east: i64,
    north: i64
}

struct shape {
    corner: point,
    sizes: [2]i64,
    filled: bool
}

function length_squared(location: point): i64 {
    return add(multiply(location.east, location.east), multiply(location.north, location.north));
}

function main() {
    let location: point = point { east: 3, north: 4 };
    print_i64(length_squared(location));
    print(" ");
    mutable box: shape = shape { corner: location, sizes: [10, 20], filled: false };
    box.corner.east = 7;
    box.sizes[1] = 25;
    box.filled = true;
    print_i64(box.corner.east);
    print(" ");
    print_i64(location.east);
    print(" ");
    print_i64(box.sizes[1]);
    print(" ");
    print_bool(box.filled);
    print("\\n");
}
'''
run('structs', STRUCTS, '25 7 3 25 true\n')

ENUMS = '''choice color {
    red,
    green,
    blue
}

function describe(shade: color) {
    match shade {
        when color.red {
            print("red");
        }
        when color.green, color.blue {
            print("cool");
        }
    }
}

function main() {
    describe(color.red);
    print(" ");
    describe(color.blue);
    print(" ");
    print_u64(as(u8, color.blue));
    print(" ");
    let picked: color = as(color, 1);
    print_bool(equal(picked, color.green));
    print_bool(not_equal(picked, color.red));
    print("\\n");
}
'''
run('enums', ENUMS, 'red cool 2 truetrue\n')

run('match_numbers', '''function kind(number: u8) {
    match number {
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

function sign(number: i32) {
    match number {
        when negate(1) {
            print("minus one");
        }
        else {
            print("other");
        }
    }
}

function main() {
    kind(0);
    print(" ");
    kind(2);
    print(" ");
    kind(200);
    print(" ");
    sign(negate(1));
    print("\\n");
}
''', 'zero small big minus one\n')

run('for_loops', main_fn(
    'mutable total: u32 = 0;',
    'for index in 0..10 {',
    '    total = add(total, index);',
    '}',
    'print_u64(total);',
    'print(" ");',
    'for place in 5..5 {',
    '    print_i64(place);',
    '}',
    'for factor in 0..100 {',
    '    if equal(factor, 3) {',
    '        break;',
    '    }',
    '    if equal(remainder(factor, 2), 1) {',
    '        continue;',
    '    }',
    '    print_i64(factor);',
    '}',
    'print(" ");',
    'let low: u8 = 250;',
    'for number in low..255 {',
    '    print_u64(number);',
    '    print(",");',
    '}',
    'print("\\n");',
).replace('total = add(total, index);', 'total = add(total, as(u32, index));'), '45 02 250,251,252,253,254,\n')

run('while_break_continue', main_fn(
    'mutable number: i64 = 0;',
    'while true {',
    '    number = add(number, 1);',
    '    if less(number, 3) {',
    '        continue;',
    '    }',
    '    if greater(number, 5) {',
    '        break;',
    '    }',
    '    print_i64(number);',
    '}',
    'print("\\n");',
), '345\n')

# ---------------------------------------------------------------- run: optionals and errors

run('optionals', '''function find(items: []i64, target: i64): ?u64 {
    for index in 0..length(items) {
        if equal(items[index], target) {
            return some(index);
        }
    }
    return none;
}

function main() {
    let values: [5]i64 = [5, 3, 4, 1, 9];
    let spot: u64 = find(values[0..5], 4) else {
        print("missing\\n");
        return;
    };
    print_u64(spot);
    print(" ");
    print_bool(is_some(find(values[0..5], 7)));
    print(" ");
    mutable maybe: ?i64 = none;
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
    print_u64(spot);''', '''        return;
    }
    print_u64(spot);'''), '2 false false 5\n')

PARSE = '''choice parse_error {
    empty,
    bad_digit,
    too_big
}

function parse_digits(text: []u8): u64 fails parse_error {
    if equal(length(text), 0) {
        fail parse_error.empty;
    }
    mutable value: u64 = 0;
    for index in 0..length(text) {
        let character: u8 = text[index];
        if or(less(character, 48), greater(character, 57)) {
            fail parse_error.bad_digit;
        }
        if greater(value, 1000000) {
            fail parse_error.too_big;
        }
        let digit: u64 = subtract(character, 48);
        value = add(multiply(value, 10), digit);
    }
    return value;
}

function show(text: []u8) {
    let value: u64 = parse_digits(text) else failure {
        match failure {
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

constant good: [4]u8 = bytes_of("1234");
constant bad: [3]u8 = bytes_of("1x3");

function main() {
    show(good[0..4]);
    show(bad[0..3]);
    show(good[0..0]);
    show(good[1..3]);
}
'''
run('error_unions', PARSE, '1234\nbad digit\nempty\n23\n')

run('fails_without_value', '''choice check_error {
    negative
}

function require_positive(number: i64) fails check_error {
    if less(number, 0) {
        fail check_error.negative;
    }
}

function main() {
    require_positive(5) else _ {
        print("five failed\\n");
        return;
    }
    print("five ok\\n");
    require_positive(negate(5)) else failure {
        print_bool(equal(failure, check_error.negative));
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

function bump(inout count: i64) {
    count = add(count, 1);
}

function zero_first(inout buffer: []u8) {
    buffer[0] = 0;
}

function main() {
    mutable number: i64 = 0;
    bump(inout number);
    bump(inout number);
    print_i64(number);
    print(" ");
    mutable stats: counter = counter { hits: 0, misses: 10 };
    bump(inout stats.misses);
    print_i64(stats.misses);
    print_i64(stats.hits);
    print(" ");
    mutable bytes: [4]u8 = [9, 9, 9, 9];
    zero_first(inout bytes[2..4]);
    print_u64(bytes[2]);
    print_u64(bytes[3]);
    print("\\n");
}
''', '2 110 09\n')

run('swap_sort', main_fn(
    'mutable values: [5]i64 = [5, 2, 9, 1, 7];',
    'for pass in 0..5 {',
    '    for index in 0..subtract(length(values), 1) {',
    '        if greater(values[index], values[add(index, 1)]) {',
    '            swap_elements(inout values, index, add(index, 1));',
    '        }',
    '    }',
    '    _ = pass;',
    '}',
    'for place in 0..length(values) {',
    '    print_i64(values[place]);',
    '    print(" ");',
    '}',
    'print("\\n");',
), '1 2 5 7 9 \n')

run('slices', '''function sum(items: []i64): i64 {
    mutable total: i64 = 0;
    for index in 0..length(items) {
        total = add(total, items[index]);
    }
    return total;
}

function sum_again(items: []i64): i64 {
    return sum(items);
}

function main() {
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

run('bytes', '''constant greeting: [5]u8 = bytes_of("hello");
constant label: [2]u8 = bytes_of("n=");

function main() {
    print_bytes(greeting[0..5]);
    print(" ");
    print_bytes(greeting[1..3]);
    print("\\n");
    mutable buffer: [16]u8 = fill(0);
    mutable position: u64 = 0;
    let copied: u64 = copy_bytes(inout buffer[0..16], position, label[0..2]) else _ {
        return;
    }
    position = add(position, copied);
    let digits: u64 = format_u64(inout buffer[0..16], position, 42) else _ {
        return;
    }
    position = add(position, digits);
    buffer[position] = 10;
    print_bytes(buffer[0..add(position, 1)]);
    let tiny: [2]u8 = [0, 0];
    mutable room: [2]u8 = tiny;
    let wrote: u64 = format_u64(inout room[0..2], 0, 12345) else failure {
        print_bool(equal(failure, format_error.no_room));
        print("\\n");
        return;
    }
    print_u64(wrote);
}
''', 'hello el\nn=42\ntrue\n')

run('constants', '''struct point {
    east: i64,
    north: i64
}

choice color {
    red,
    green
}

constant powers: [5]u16 = [1, 2, 4, 8, 16];
constant origin: point = point { east: 0, north: negate(3) };
constant favorite: color = color.green;
constant pi: f64 = 3.14159;
constant flags: [2]bool = [true, false];

function main() {
    print_u64(powers[4]);
    print(" ");
    print_i64(origin.north);
    print(" ");
    print_bool(equal(favorite, color.green));
    print(" ");
    print_i64(truncate(i64, multiply(pi, 100.0)));
    print(" ");
    print_bool(flags[1]);
    print("\\n");
}
''', '16 -3 true 314 false\n')

run('widening_arguments', '''function show(value: i64) {
    print_i64(value);
    print(" ");
}

function wide(value: u64): u64 {
    return value;
}

function main() {
    let small: u32 = 4000000000;
    show(small);
    let byte: u8 = 255;
    print_u64(wide(byte));
    let half: i16 = negate(7);
    show(half);
    print("\\n");
}
''', '4000000000 255-7 \n')

run('names_free_as_fields', '''struct entry {
    length: u64,
    match_count: u8
}

choice level {
    low,
    print
}

function main() {
    let record: entry = entry { length: 3, match_count: 1 };
    print_u64(record.length);
    print_u64(record.match_count);
    print_bool(equal(level.print, level.print));
    print("\\n");
}
''', '31true\n')

run('var_changed_by_inout_only', '''function fill_in(inout slot: i64) {
    slot = 42;
}

function main() {
    mutable answer: i64 = 0;
    fill_in(inout answer);
    print_i64(answer);
    print("\\n");
}
''', '42\n')

run('exit_status', main_fn('print("bye\\n");', 'let code: u8 = 3;', 'exit(code);'), 'bye\n', status=3)

# ---------------------------------------------------------------- run: runtime

run('files', '''constant path: [9]u8 = bytes_of("notes.txt");
constant text: [6]u8 = bytes_of("hello\\n");

function main() {
    mutable out: file = file_create(path[0..9]) else failure {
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
    mutable input: file = file_open_read(path[0..9]) else _ {
        print("open failed\\n");
        return;
    }
    mutable buffer: [64]u8 = fill(0);
    let got: u64 = file_read(inout input, inout buffer[0..64]) else _ {
        file_close(sink input) else _ {
            return;
        }
        return;
    }
    file_close(sink input) else _ {
        return;
    }
    print_bytes(buffer[0..got]);
    mutable again: file = file_create(path[0..9]) else failure {
        print_bool(equal(failure, file_error.already_exists));
        print("\\n");
        return;
    }
    file_close(sink again) else _ {
        return;
    }
}
'''.replace('''    mutable out: file = file_create(path[0..9]) else failure {
        print("create failed\\n");''', '''    mutable out: file = file_create(path[0..9]) else _ {
        print("create failed\\n");'''), '6\nhello\ntrue\n')

run('missing_file', '''constant path: [11]u8 = bytes_of("missing.txt");

function main() {
    mutable input: file = file_open_read(path[0..11]) else failure {
        match failure {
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
    'let start: u64 = clock_monotonic_nanoseconds();',
    'sleep_milliseconds(20);',
    'let elapsed: u64 = subtract(clock_monotonic_nanoseconds(), start);',
    'print_bool(greater_or_equal(elapsed, 20000000));',
    'print("\\n");',
), 'true\n')

run('write_standard_output', '''constant tail: [2]u8 = bytes_of("b\\n");

function main() {
    print("a");
    let wrote: u64 = write_standard_output(tail[0..2]) else _ {
        return;
    }
    print_u64(wrote);
    print("\\n");
}
''', 'ab\n2\n')

# ---------------------------------------------------------------- trap

trap('u8_overflow', 'overflow', main_fn('let left: u8 = 200;', 'print_u64(add(left, 100));'))
trap('i8_neg', 'overflow', main_fn('let left: i8 = negate(128);', 'print_i64(negate(left));'))
trap('index_bounds', 'bounds', main_fn('let values: [4]i64 = [1, 2, 3, 4];', 'mutable index: u64 = 0;', 'while true {', '    print_i64(values[index]);', '    index = add(index, 1);', '}'), out='1234')
trap('slice_bounds', 'bounds', '''function total(items: []i64): i64 {
    return items[0];
}

function main() {
    let values: [4]i64 = [1, 2, 3, 4];
    print_i64(total(values[2..5]));
}
''')
trap('shift_range', 'shift_range', main_fn('let one: u8 = 1;', 'mutable distance: u8 = 7;', 'distance = add(distance, 1);', 'print_u64(shift_left(one, distance));'))
trap('as_out_of_range', 'conversion', main_fn('let big: i64 = 300;', 'print_u64(as(u8, big));'))
trap('as_fraction', 'conversion', main_fn('let half: f64 = 2.5;', 'print_i64(as(i64, half));'))
trap('truncate_nan', 'conversion', main_fn('let nan: f64 = divide(0.0, 0.0);', 'print_i64(truncate(i64, nan));'))
trap('enum_from_int', 'conversion', 'choice color {\n    red,\n    green\n}\n\n' + main_fn('let code: u8 = 7;', 'let shade: color = as(color, code);', 'print_bool(equal(shade, color.red));'))
trap('u32_divide_by_zero', 'divide_by_zero', main_fn('let left: u32 = 10;', 'mutable right: u32 = 1;', 'right = subtract(right, 1);', 'print_u64(divide_truncate(left, right));'))
trap('swap_bounds', 'bounds', main_fn('mutable values: [3]i64 = [1, 2, 3];', 'swap_elements(inout values, 0, 3);', 'print_i64(values[0]);'))
trap('expect_false', 'expect', main_fn('print("before\\n");', 'expect(equal(1, 2));', 'print("after\\n");'), out='before\n', err='trap: expect at 4:5\n')
trap('expect_eq_values', 'expect_equal', main_fn('let got: u32 = 4;', 'expect_equal(got, 5);'), err='trap: expect_equal at 4:5: got 4, expected 5\n')
trap('expect_eq_signed', 'expect_equal', main_fn('expect_equal(negate(3), 3);'), err='trap: expect_equal at 3:5: got -3, expected 3\n')

# ---------------------------------------------------------------- test builds

test('tests_pass', '''function double(number: i64): i64 {
    return multiply(number, 2);
}

test "doubles" {
    expect_equal(double(4), 8);
}

test "compares" {
    expect(less(double(1), double(2)));
}
''', 'ok   main: doubles\nok   main: compares\n2 tests: 2 passed, 0 failed\n', 0)

test('tests_mixed', '''function add_one(number: i64): i64 {
    return add(number, 1);
}

test "first" {
    print("output from first\\n");
    expect_equal(add_one(1), 2);
}

test "second" {
    expect_equal(add_one(2), 4);
}

test "third" {
    let big: u8 = 255;
    _ = add(big, 1);
}

function main() {
    print("main does not run in a test build\\n");
}
''', 'output from first\nok   main: first\nFAIL main: second\n     trap: expect_equal at 12:5: got 3, expected 4\nFAIL main: third\n     trap: overflow\n3 tests: 1 passed, 2 failed\n', 1)

test('one_test', 'test "alone" {\n    expect(true);\n}\n', 'ok   main: alone\n1 test: 1 passed, 0 failed\n', 0)
test('no_tests', 'function main() {\n    print("hi\\n");\n}\n', '0 tests: 0 passed, 0 failed\n', 0)

# ---------------------------------------------------------------- fail: types and declarations

fail('bad_array_size', 'bad_array_size', main_fn('let numbers: [@@0]u8 = fill(0);', 'print_u64(length(numbers));'))
fail('slice_type_local', 'slice_position', main_fn('let numbers: @@[]u8 = fill(0);', 'print_u64(length(numbers));'))
fail('handle_in_struct', 'handle_in_value', 'struct holder {\n    document: @@file\n}\n\nfunction main() {\n}\n')
fail('handle_in_let', 'handle_in_value', 'constant path: [1]u8 = bytes_of("x");\n\n' + main_fn('let document: @@file = file_open_read(path[0..1]) else _ {', '    return;', '}', 'file_close(sink document) else _ {', '    return;', '}'))
fail('recursive_struct', 'recursive_type', 'struct node {\n    value: i64,\n    next: @@node\n}\n\nfunction main() {\n}\n')
fail('recursive_through_array', 'recursive_type', 'struct outer {\n    inner: @@middle\n}\n\nstruct middle {\n    items: [2]outer\n}\n\nfunction main() {\n}\n')
fail('duplicate_field_decl', 'duplicate_field', 'struct point {\n    east: i64,\n    @@east: i64\n}\n\nfunction main() {\n}\n')
fail('duplicate_variant', 'duplicate_variant', 'choice color {\n    red,\n    @@red\n}\n\nfunction main() {\n}\n')
fail('duplicate_struct_name', 'duplicate_name', 'struct point {\n    east: i64\n}\n\nchoice @@point {\n    one\n}\n\nfunction main() {\n}\n')
fail('function_named_like_struct', 'duplicate_name', 'struct point {\n    east: i64\n}\n\nfunction @@point() {\n}\n\nfunction main() {\n}\n')
fail('unknown_type_suggest', 'unknown_type', main_fn('let amount: @@u63 = 1;', 'print_u64(amount);'))
fail('unknown_type_foreign', 'unknown_type', 'function show(value: @@int) {\n    _ = value;\n}\n\nfunction main() {\n}\n')
fail('reserved_builtin_local', 'reserved_name', main_fn('let @@length: u64 = 1;', 'print_u64(length);'))
fail('reserved_runtime_fn', 'reserved_name', 'function @@file_read() {\n}\n\nfunction main() {\n}\n')
fail('reserved_type_struct', 'reserved_name', 'struct @@file {\n    east: i64\n}\n\nfunction main() {\n}\n')
fail('keyword_as_variable', 'syntax_error', main_fn('let @@in: i64 = 1;'))
fail('keyword_struct_name', 'syntax_error', 'struct @@test {\n    east: i64\n}\n\nfunction main() {\n}\n')

# ---------------------------------------------------------------- fail: literals and numbers

fail('literal_range_u8', 'literal_range', main_fn('let amount: u8 = @@256;', 'print_u64(amount);'))
fail('literal_range_neg_unsigned', 'literal_range', main_fn('let amount: u8 = @@negate(1);', 'print_u64(amount);'))
fail('literal_range_i8', 'literal_range', main_fn('let amount: i8 = @@negate(129);', 'print_i64(amount);'))
fail('literal_too_big_for_any', 'literal_overflow', main_fn('print_u64(@@18446744073709551616);'))
fail('float_literal_range', 'literal_range', main_fn('let document: f32 = @@1000000000000000000000000000000000000000.0;', '_ = document;'))
fail('int_for_float', 'type_mismatch', main_fn('let document: f64 = @@1;', '_ = document;'))
fail('float_for_int_arg', 'type_mismatch', main_fn('print_i64(@@2.5);'))
fail('operands_differ', 'type_mismatch', main_fn('let left: u8 = 1;', 'let right: u32 = 2;', 'print_u64(add(left, @@right));'))
fail('narrowing_implicit', 'type_mismatch', main_fn('let big: u32 = 1;', 'let small: u8 = @@big;', 'print_u64(small);'))
fail('signed_to_unsigned', 'type_mismatch', main_fn('let index: i64 = 1;', 'let natural: u64 = @@index;', 'print_u64(natural);'))
fail('unsigned_to_same_signed', 'type_mismatch', main_fn('let natural: u32 = 1;', 'let index: i32 = @@natural;', 'print_i64(index);'))
fail('signed_index', 'type_mismatch', main_fn('let values: [2]i64 = [1, 2];', 'let index: i64 = 0;', 'print_i64(values[@@index]);'))
fail('compare_arrays', 'type_mismatch', main_fn('let left: [2]i64 = [1, 2];', 'let right: [2]i64 = [1, 2];', 'print_bool(equal(@@left, right));'))
fail('bit_and_signed', 'type_mismatch', main_fn('let left: i32 = 1;', 'print_i64(bit_and(@@left, left));'))
fail('div_on_integers', 'type_mismatch', main_fn('let left: i64 = 6;', 'print_i64(divide(@@left, 2));'))
fail('neg_unsigned', 'type_mismatch', main_fn('let left: u8 = 1;', 'print_u64(negate(@@left));'))
fail('shift_signed', 'type_mismatch', main_fn('let left: i64 = 1;', 'print_i64(shift_left(@@left, 2));'))

# ---------------------------------------------------------------- fail: conversions

fail('convert_same_type', 'bad_conversion', main_fn('let left: i64 = 1;', 'print_i64(@@as(i64, left));'))
fail('truncate_widening', 'bad_conversion', main_fn('let left: u8 = 1;', 'print_u64(@@truncate(u64, left));'))
fail('bitcast_width', 'bad_conversion', main_fn('let left: f64 = 1.0;', 'print_u64(@@bitcast(u32, left));'))
fail('convert_bool', 'bad_conversion', main_fn('let flag: bool = true;', 'print_u64(@@as(u8, flag));'))
fail('truncate_enum', 'bad_conversion', 'choice color {\n    red\n}\n\n' + main_fn('print_u64(@@truncate(u8, color.red));'))

# ---------------------------------------------------------------- fail: struct and array literals

POINT = 'struct point {\n    east: i64,\n    north: i64\n}\n\n'
fail('missing_field', 'missing_field', POINT + main_fn('let location: point = point { east: 1 @@};', 'print_i64(location.east);'))
fail('field_order', 'field_order', POINT + main_fn('let location: point = point { @@north: 2, east: 1 };', 'print_i64(location.east);'))
fail('unknown_field_literal', 'unknown_field', POINT + main_fn('let location: point = point { east: 1, @@altitude: 2 };', 'print_i64(location.east);'))
fail('duplicate_field_literal', 'duplicate_field', POINT + main_fn('let location: point = point { east: 1, @@east: 2 };', 'print_i64(location.east);'))
fail('unknown_field_access', 'unknown_field', POINT + main_fn('let location: point = point { east: 1, north: 2 };', 'print_i64(location.@@altitude);'))
fail('array_length', 'array_length', main_fn('let numbers: [3]i64 = @@[1, 2];', 'print_i64(numbers[0]);'))
fail('fill_without_type', 'no_type_context', main_fn('_ = @@fill(0);'))
fail('none_without_type', 'no_type_context', main_fn('_ = @@none;'))
fail('string_as_bytes', 'type_mismatch', main_fn('let word: [2]u8 = @@"hi";', 'print_u64(word[0]);'))
fail('bytes_of_empty', 'bad_array_size', 'constant empty: [1]u8 = bytes_of(@@"");\n\nfunction main() {\n    print_u64(empty[0]);\n}\n')
fail('not_indexable', 'not_indexable', main_fn('let amount: i64 = 5;', 'print_i64(amount@@[0]);'))
fail('not_callable', 'not_callable', main_fn('let values: [1]i64 = [1];', 'print_i64(values[0]@@(1));'))

# ---------------------------------------------------------------- fail: enums and match

COLOR = 'choice color {\n    red,\n    green,\n    blue\n}\n\n'
fail('unknown_variant', 'unknown_variant', COLOR + main_fn('let shade: color = color.@@purple;', 'print_bool(equal(shade, color.red));'))
fail('missing_arm', 'missing_arm', COLOR + 'function show(shade: color) {\n    match shade {\n        when color.red {\n            print("r");\n        }\n        when color.green {\n            print("g");\n        }\n    @@}\n}\n\nfunction main() {\n    show(color.red);\n}\n')
fail('duplicate_arm', 'duplicate_arm', COLOR + 'function show(shade: color) {\n    match shade {\n        when color.red, color.green {\n            print("rg");\n        }\n        when color.blue, @@color.red {\n            print("b");\n        }\n    }\n}\n\nfunction main() {\n    show(color.red);\n}\n')
fail('match_else_on_enum', 'match_else', COLOR + 'function show(shade: color) {\n    match shade {\n        when color.red {\n            print("r");\n        }\n        @@else {\n            print("other");\n        }\n    }\n}\n\nfunction main() {\n    show(color.red);\n}\n')
fail('match_number_needs_else', 'match_else', 'function show(number: u8) {\n    match number {\n        when 1 {\n            print("one");\n        }\n    @@}\n}\n\nfunction main() {\n    show(1);\n}\n')
fail('match_bool', 'type_mismatch', 'function show(flag: bool) {\n    match @@flag {\n        when true {\n            print("yes");\n        }\n    }\n}\n\nfunction main() {\n    show(true);\n}\n')
fail('arm_wrong_type', 'type_mismatch', COLOR + 'function show(shade: color) {\n    match shade {\n        when @@1 {\n            print("one");\n        }\n    }\n}\n\nfunction main() {\n    show(color.red);\n}\n')

# ---------------------------------------------------------------- fail: flow

fail('break_outside', 'break_outside', main_fn('@@break;'))
fail('continue_outside', 'break_outside', 'function helper() {\n    @@continue;\n}\n\nfunction main() {\n    helper();\n}\n')
fail('after_break', 'unreachable_code', main_fn('while true {', '    break;', '    @@print("x");', '}'))
fail('after_exit', 'unreachable_code', main_fn('exit(0);', '@@print("x");'))
fail('for_range_types', 'type_mismatch', main_fn('let low: u8 = 0;', 'let high: u16 = 3;', 'for index in low..@@high {', '    print_u64(index);', '}'))
fail('assign_for_variable', 'not_assignable', main_fn('for index in 0..3 {', '    @@index = 5;', '}'))
fail('assign_constant', 'not_assignable', 'constant limit: i64 = 3;\n\n' + main_fn('@@limit = 4;'))
fail('assign_let_field', 'not_assignable', POINT + main_fn('let location: point = point { east: 1, north: 2 };', '@@location.east = 3;', 'print_i64(location.east);'))
fail('assign_let_element', 'not_assignable', main_fn('let values: [2]i64 = [1, 2];', '@@values[0] = 3;', 'print_i64(values[0]);'))
fail('shadow_for_variable', 'shadowing', main_fn('let index: u64 = 0;', 'for @@index in 0..3 {', '    print_u64(index);', '}'))
fail('shadow_item', 'shadowing', POINT + main_fn('let @@point: i64 = 1;', 'print_i64(point);'))
fail('missing_return_after_match', 'missing_return', COLOR + 'function code(shade: color): u8 {\n    match shade {\n        when color.red {\n            return 1;\n        }\n        when color.green {\n            return 2;\n        }\n        when color.blue {\n            print("b");\n        }\n    }\n@@}\n\nfunction main() {\n    print_u64(code(color.red));\n}\n')

# ---------------------------------------------------------------- fail: modes

BUMP = 'function bump(inout count: i64) {\n    count = add(count, 1);\n}\n\n'
SHOW = 'function show(value: i64) {\n    print_i64(value);\n}\n\n'
fail('inout_missing_at_call', 'mode_mismatch', BUMP + main_fn('mutable number: i64 = 0;', 'bump(@@number);', 'print_i64(number);'))
fail('inout_extra_at_call', 'mode_mismatch', SHOW + main_fn('mutable number: i64 = 0;', 'show(@@inout number);', 'number = 1;'))
fail('inout_literal', 'not_a_place', BUMP + main_fn('bump(inout @@5);'))
fail('inout_let', 'not_a_place', BUMP + main_fn('let number: i64 = 0;', 'bump(inout @@number);'))
fail('sink_non_handle_param', 'mode_mismatch', 'function take(sink @@value: i64) {\n    _ = value;\n}\n\nfunction main() {\n}\n')
fail('handle_param_without_mode', 'mode_mismatch', 'function take(@@handle: file) {\n    _ = handle;\n}\n\nfunction main() {\n}\n')
fail('exclusive_access', 'exclusive_access', 'function pair(inout left: [2]i64, right: [2]i64) {\n    left[0] = right[1];\n}\n\n' + main_fn('mutable values: [2]i64 = [1, 2];', 'pair(inout values, @@values);', 'print_i64(values[0]);'))
fail('slice_as_value', 'slice_position', main_fn('let values: [4]u8 = [1, 2, 3, 4];', 'let part: [2]u8 = values[0@@..2];', 'print_u64(part[0]);'))

# ---------------------------------------------------------------- fail: errors and optionals

PARSE_ERR = 'choice parse_error {\n    bad\n}\n\nfunction parse(number: i64): u64 fails parse_error {\n    if less(number, 0) {\n        fail parse_error.bad;\n    }\n    return 1;\n}\n\n'
fail('unhandled_error', 'unhandled_error', PARSE_ERR + main_fn('let value: u64 = @@parse(1);', 'print_u64(value);'))
fail('unhandled_nested', 'unhandled_error', PARSE_ERR + main_fn('print_u64(@@parse(1));'))
fail('unhandled_discard', 'unhandled_error', PARSE_ERR + main_fn('_ = @@parse(1);'))
fail('else_not_ending', 'else_not_ending', PARSE_ERR + main_fn('let value: u64 = parse(1) else _ {', '    print("failed\\n");', '@@}', 'print_u64(value);'))
fail('else_on_plain_value', 'bad_else', main_fn('let value: i64 = add(1, 2) @@else _ {', '    return;', '}', 'print_i64(value);'))
fail('else_binding_on_optional', 'bad_else', main_fn('let maybe: ?i64 = some(1);', 'let value: i64 = maybe @@else failure {', '    return;', '}', 'print_i64(value);'))
fail('else_missing_binding', 'bad_else', PARSE_ERR + main_fn('let value: u64 = parse(1) @@else {', '    return;', '}', 'print_u64(value);'))
fail('fail_outside', 'type_mismatch', 'choice oops {\n    bad\n}\n\nfunction helper() {\n    @@fail oops.bad;\n}\n\nfunction main() {\n    helper();\n}\n')
fail('fail_wrong_type', 'type_mismatch', 'choice oops {\n    bad\n}\n\nchoice other {\n    worse\n}\n\nfunction helper() fails oops {\n    fail @@other.worse;\n}\n\nfunction main() {\n    helper() else _ {\n        return;\n    }\n}\n')
fail('fails_not_enum', 'type_mismatch', 'function helper() fails @@i64 {\n}\n\nfunction main() {\n}\n')

# ---------------------------------------------------------------- fail: handles

PATH = 'constant path: [5]u8 = bytes_of("a.txt");\n\n'
fail('handle_not_closed', 'handle_not_closed', PATH + main_fn('mutable document: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'mutable buffer: [4]u8 = fill(0);', 'let got: u64 = file_read(inout document, inout buffer[0..4]) else _ {', '    @@return;', '}', 'print_u64(got);', 'file_close(sink document) else _ {', '    return;', '}'))
fail('handle_never_closed', 'handle_not_closed', PATH + 'function main() {\n    mutable document: file = file_open_read(path[0..5]) else _ {\n        return;\n    }\n    mutable buffer: [4]u8 = fill(0);\n    let got: u64 = file_read(inout document, inout buffer[0..4]) else _ {\n        exit(1);\n    }\n    print_u64(got);\n@@}\n')
fail('handle_closed_twice', 'handle_used_after_close', PATH + main_fn('mutable document: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'file_close(sink document) else _ {', '    return;', '}', 'file_close(sink @@document) else _ {', '    return;', '}'))
fail('handle_maybe_closed', 'handle_maybe_closed', PATH + main_fn('mutable document: file = file_open_read(path[0..5]) else _ {', '    return;', '}', '@@if true {', '    file_close(sink document) else _ {', '        return;', '    }', '}'))
fail('handle_closed_in_loop', 'handle_closed_in_loop', PATH + main_fn('mutable document: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'for index in 0..2 {', '    _ = index;', '    file_close(sink document) else _ {', '        return;', '    }', '@@}'))
fail('handle_copy_var', 'handle_copy', PATH + main_fn('mutable document: file = file_open_read(path[0..5]) else _ {', '    return;', '}', 'mutable duplicate: file = @@document;', 'file_close(sink duplicate) else _ {', '    return;', '}'))
fail('handle_discard', 'handle_copy', PATH + main_fn('mutable document: file = file_open_read(path[0..5]) else _ {', '    return;', '}', '_ = @@document;', 'file_close(sink document) else _ {', '    return;', '}'))

# ---------------------------------------------------------------- fail: constants, modules, misc

fail('const_computed', 'not_constant', 'constant total: i64 = @@add(1, 2);\n\nfunction main() {\n    print_i64(total);\n}\n')
fail('const_from_const', 'not_constant', 'constant base: i64 = 1;\nconstant other: i64 = @@base;\n\nfunction main() {\n    print_i64(other);\n}\n')
fail('use_in_single_file', 'unknown_module', 'use @@helpers;\n\nfunction main() {\n}\n')
fail('use_after_item', 'syntax_error', 'function helper() {\n}\n\n@@use other;\n\nfunction main() {\n}\n')
fail('duplicate_test', 'duplicate_test', 'test "same" {\n    expect(true);\n}\n\ntest @@"same" {\n    expect(true);\n}\n')
fail('void_runtime_value', 'void_value', main_fn('let nothing: i64 = @@sleep_milliseconds(1);', '_ = nothing;'))
fail('runtime_arity', 'wrong_arity', main_fn('@@sleep_milliseconds();'))
fail('const_inside_function', 'syntax_error', main_fn('@@constant limit: i64 = 3;'))
fail('main_fails', 'bad_main', 'choice oops {\n    bad\n}\n\nfunction @@main() fails oops {\n}\n')

# ---------------------------------------------------------------- packages

pkg('hello_package', {
    'motl.toml': TOML % ('hello_package', 'program'),
    'src/main.motl': 'function main() {\n    print("hello from a package\\n");\n}\n',
}, 'exit 0', 'hello from a package\n')

pkg('two_modules', {
    'motl.toml': TOML_WITH % ('two_modules', 'program', '"math"'),
    'src/main.motl': 'use geometry;\n\nfunction main() {\n    let location: geometry.point = geometry.point { east: 3, north: 4 };\n    print_i64(geometry.area(location));\n    print("\\n");\n}\n',
    'src/geometry.motl': 'public struct point {\n    east: i64,\n    north: i64\n}\n\nfunction product(left: i64, right: i64): i64 {\n    return multiply(left, right);\n}\n\npublic function area(location: point): i64 {\n    return product(location.east, location.north);\n}\n',
}, 'exit 0', '12\n')

pkg('nested_module', {
    'motl.toml': TOML_WITH % ('nested_module', 'program', '"net"'),
    'src/main.motl': 'use net.http;\n\nfunction main() {\n    match http.status_class(404) {\n        when http.class.ok {\n            print("ok\\n");\n        }\n        when http.class.client_error {\n            print("client error\\n");\n        }\n        when http.class.other {\n            print("other\\n");\n        }\n    }\n}\n',
    'src/net/http.motl': 'public choice class {\n    ok,\n    client_error,\n    other\n}\n\npublic function status_class(code: u16): class {\n    if and(greater_or_equal(code, 200), less(code, 300)) {\n        return class.ok;\n    }\n    if and(greater_or_equal(code, 400), less(code, 500)) {\n        return class.client_error;\n    }\n    return class.other;\n}\n',
}, 'exit 0', 'client error\n')

pkg('library_tests', {
    'motl.toml': TOML_WITH % ('library_tests', 'library', '"math"'),
    'src/main.motl': 'use arithmetic;\n\ntest "uses arithmetic" {\n    expect_equal(arithmetic.square(3), 9);\n}\n',
    'src/arithmetic.motl': 'public function square(number: i64): i64 {\n    return multiply(number, number);\n}\n\nfunction cube(number: i64): i64 {\n    return multiply(number, square(number));\n}\n\ntest "squares" {\n    expect_equal(square(4), 16);\n}\n\ntest "cubes" {\n    expect_equal(cube(2), 9);\n}\n',
}, 'test 1', 'ok   arithmetic: squares\nFAIL arithmetic: cubes\n     trap: expect_equal at src/arithmetic.motl:14:5: got 8, expected 9\nok   main: uses arithmetic\n3 tests: 2 passed, 1 failed\n')

pkg('error_in_module', {
    'motl.toml': TOML % ('error_in_module', 'program'),
    'src/main.motl': 'use helpers;\n\nfunction main() {\n    helpers.greet();\n}\n',
    'src/helpers.motl': 'public function greet() {\n    print(@@42);\n}\n',
}, 'error type_mismatch')

pkg('not_public', {
    'motl.toml': TOML % ('not_public', 'program'),
    'src/main.motl': 'use helpers;\n\nfunction main() {\n    helpers.@@secret();\n}\n',
    'src/helpers.motl': 'function secret() {\n    print("hidden\\n");\n}\n',
}, 'error not_public')

pkg('unknown_module', {
    'motl.toml': TOML % ('unknown_module', 'program'),
    'src/main.motl': 'use @@helpres;\n\nfunction main() {\n}\n',
    'src/helpers.motl': 'public function greet() {\n}\n',
}, 'error unknown_module')

pkg('module_cycle', {
    'motl.toml': TOML % ('module_cycle', 'program'),
    'src/main.motl': 'use alpha;\n\nfunction main() {\n    alpha.one();\n}\n',
    'src/alpha.motl': 'use @@beta;\n\npublic function one() {\n    beta.two();\n}\n',
    'src/beta.motl': 'use alpha;\n\npublic function two() {\n    alpha.three();\n}\n',
}, 'error module_cycle')

pkg('unused_use', {
    'motl.toml': TOML % ('unused_use', 'program'),
    'src/main.motl': 'use @@helpers;\n\nfunction main() {\n}\n',
    'src/helpers.motl': 'public function greet() {\n}\n',
}, 'error unused_use')

pkg('duplicate_use', {
    'motl.toml': TOML_WITH % ('duplicate_use', 'program', '"net"'),
    'src/main.motl': 'use net.http;\nuse @@web.http;\n\nfunction main() {\n    http.one();\n}\n',
    'src/net/http.motl': 'public function one() {\n}\n',
    'src/web/http.motl': 'public function one() {\n}\n',
}, 'error duplicate_use')

pkg('bad_module_name', {
    'motl.toml': TOML % ('bad_module_name', 'program'),
    'src/main.motl': 'function main() {\n}\n',
    'src/Helpers.motl': '@@public function greet() {\n}\n',
}, 'error bad_module_name')

pkg('no_main_file', {
    'motl.toml': '@@' + TOML % ('no_main_file', 'program'),
    'src/helpers.motl': 'public function greet() {\n}\n',
}, 'error missing_main')

pkg('bad_kind', {
    'motl.toml': 'name = "bad_kind"\nkind = @@"app"\nstack_budget = 262144\nlexicons = []\n',
    'src/main.motl': 'function main() {\n}\n',
}, 'error bad_config')

pkg('missing_key', {
    'motl.toml': 'name = "missing_key"\nkind = "program"@@\n',
    'src/main.motl': 'function main() {\n}\n',
}, 'error bad_config')

pkg('library_build', {
    'motl.toml': 'name = "library_build"\nkind = @@"library"\nstack_budget = 262144\nlexicons = []\n',
    'src/main.motl': 'function helper() {\n}\n',
}, 'error bad_config')


# ---- words (SPEC.md section 7.5) ------------------------------------------

run('number_parts', main_fn('let http_10: i64 = 10;', 'let version_2: i64 = 2;', 'print_i64(add(http_10, version_2));', 'print("\\n");'), '12\n')
run('domain_words_in_single_file', main_fn('let sample_rate: u32 = 44100;', 'let maze_width: u32 = 41;', 'print_u64(add(sample_rate, maze_width));', 'print("\\n");'), '44141\n')
fail('word_repeated', 'unknown_word', main_fn('let @@xx: i64 = 1;', 'print_i64(xx);'))
fail('word_unknown', 'unknown_word', main_fn('let @@gizmo_count: i64 = 1;', 'print_i64(gizmo_count);'))
fail('word_unknown_later_part', 'unknown_word', main_fn('let @@total_gizmo: i64 = 1;', 'print_i64(total_gizmo);'))
fail('word_function', 'unknown_word', 'function @@frobnicate() {\n}\n\nfunction main() {\n    frobnicate();\n}\n')
fail('word_parameter', 'unknown_word', 'function show(@@qq: i64) {\n    print_i64(qq);\n}\n\nfunction main() {\n    show(1);\n}\n')
fail('word_struct', 'unknown_word', 'struct @@gadget {\n    count: i64\n}\n\nfunction main() {\n}\n')
fail('word_field', 'unknown_word', 'struct box {\n    count: i64,\n    @@zz: i64\n}\n\nfunction main() {\n}\n')
fail('word_field_before_duplicate', 'unknown_word', 'struct box {\n    @@zz: i64,\n    zz: i64\n}\n\nfunction main() {\n}\n')
fail('word_enum', 'unknown_word', 'choice @@hue {\n    red\n}\n\nfunction main() {\n}\n')
fail('word_variant', 'unknown_word', 'choice color {\n    red,\n    @@teal\n}\n\nfunction main() {\n}\n')
fail('word_constant', 'unknown_word', 'constant @@kk: i64 = 1;\n\nfunction main() {\n}\n')
fail('word_for_variable', 'unknown_word', main_fn('for @@ii in 0..3 {', '    print_i64(ii);', '}'))
fail('word_else_binding', 'unknown_word', 'choice check_error {\n    bad\n}\n\nfunction check(value: i64): i64 fails check_error {\n    if less(value, 0) {\n        fail check_error.bad;\n    }\n    return value;\n}\n\nfunction main() {\n    let result: i64 = check(1) else @@oops_err {\n        return;\n    }\n    print_i64(result);\n}\n')
fail('reserved_before_word', 'reserved_name', main_fn('let @@elif: i64 = 1;', 'print_i64(elif);'))
fail('word_before_unused', 'unknown_word', main_fn('let @@gizmo: i64 = 1;'))

HELLO = 'function main() {\n    print("hello\\n");\n}\n'
pkg('lexicon_listed', {
    'motl.toml': TOML_WITH % ('hello_world', 'program', '"net", "time"'),
    'src/main.motl': main_fn('let request_count: i64 = 2;', 'let tick: i64 = 3;', 'print_i64(add(request_count, tick));', 'print("\\n");'),
}, 'exit 0', '5\n')
pkg('lexicon_not_listed', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'src/main.motl': main_fn('let @@request_count: i64 = 2;', 'print_i64(request_count);'),
}, 'error unknown_word', err='error: unknown_word at src/main.motl:2:9: `request` is a word of the `net` lexicon, which this package doesn\'t use.\n  help: Add it to `lexicons` in `motl.toml`, like `lexicons = ["net"]`.\n')
pkg('word_unknown_in_package', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'src/main.motl': main_fn('let @@gizmo: i64 = 2;', 'print_i64(gizmo);'),
}, 'error unknown_word', err='error: unknown_word at src/main.motl:2:9: `gizmo` is not a word in MotL\'s lexicon or this package\'s glossary.\n  help: Names are made of words from the files in `lexicon/`, joined by `_`. To add a word, define it in `glossary.txt`: `gizmo: what it means`.\n')
pkg('glossary', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'glossary.txt': '# words of this package\n\ngizmo: a small device in this test\nwidget: another device\n',
    'src/main.motl': main_fn('let gizmo_count: i64 = 2;', 'let widget: i64 = 3;', 'print_i64(add(gizmo_count, widget));', 'print("\\n");'),
}, 'exit 0', '5\n')
pkg('glossary_known_word', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'glossary.txt': 'gizmo: a small device\n@@request: what a client sends\n',
    'src/main.motl': HELLO,
}, 'error bad_config', err='error: bad_config at glossary.txt:2:1: `request` is already a word of the `net` lexicon.\n  help: A word has one meaning in MotL. Use the lexicon\'s word, or pick another word for this meaning.\n')
pkg('glossary_duplicate', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'glossary.txt': 'gizmo: a small device\n@@gizmo: a large device\n',
    'src/main.motl': HELLO,
}, 'error bad_config', err='error: bad_config at glossary.txt:2:1: `gizmo` is already defined on line 1.\n  help: A word has one meaning. Keep one definition.\n')
pkg('glossary_bad_line', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'glossary.txt': 'gizmo: a small device\n@@Widget: a device\n',
    'src/main.motl': HELLO,
}, 'error bad_config', err='error: bad_config at glossary.txt:2:1: This line isn\'t a glossary entry.\n  help: Each line is `word: what it means`. A word is a lowercase letter followed by lowercase letters and digits.\n')
pkg('glossary_tab', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'glossary.txt': 'gizmo:@@\ta small device\n',
    'src/main.motl': HELLO,
}, 'error bad_whitespace')
pkg('lexicons_bad_shape', {
    'motl.toml': 'name = "hello_world"\nkind = "program"\nstack_budget = 262144\nlexicons = @@["net","time"]\n',
    'src/main.motl': HELLO,
}, 'error bad_config', err='error: bad_config at motl.toml:4:12: `lexicons` must be a list of lexicon names in quotes.\n  help: Write `lexicons = []` to use only the core words, or name lexicons from `lexicon/`, like `lexicons = ["net", "time"]`.\n')
pkg('lexicons_unknown', {
    'motl.toml': 'name = "hello_world"\nkind = "program"\nstack_budget = 262144\nlexicons = ["net", @@"sound"]\n',
    'src/main.motl': HELLO,
}, 'error bad_config', err='error: bad_config at motl.toml:4:20: There is no lexicon named `sound` to add.\n  help: The lexicons are the files in `lexicon/`. `core` is always used, so it isn\'t listed.\n')
pkg('lexicons_core', {
    'motl.toml': 'name = "hello_world"\nkind = "program"\nstack_budget = 262144\nlexicons = [@@"core"]\n',
    'src/main.motl': HELLO,
}, 'error bad_config')
pkg('lexicons_duplicate', {
    'motl.toml': 'name = "hello_world"\nkind = "program"\nstack_budget = 262144\nlexicons = ["net", @@"net"]\n',
    'src/main.motl': HELLO,
}, 'error bad_config', err='error: bad_config at motl.toml:4:20: `net` is listed twice.\n  help: List each lexicon once.\n')
pkg('lexicons_missing', {
    'motl.toml': 'name = "hello_world"\nkind = "program"\nstack_budget = 262144@@\n',
    'src/main.motl': HELLO,
}, 'error bad_config')
pkg('package_name_word', {
    'motl.toml': 'name = "@@gizmo_app"\nkind = "program"\nstack_budget = 262144\nlexicons = []\n',
    'src/main.motl': HELLO,
}, 'error unknown_word')
pkg('module_name_word', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'src/main.motl': HELLO,
    'src/gizmo.motl': '@@public function helper() {\n}\n',
}, 'error unknown_word')
pkg('module_name_lexicon', {
    'motl.toml': TOML % ('hello_world', 'program'),
    'src/main.motl': HELLO,
    'src/maze.motl': '@@public function helper() {\n}\n',
}, 'error unknown_word', err='error: unknown_word at src/maze.motl:1:1: `maze` is a word of the `graph` lexicon, which this package doesn\'t use.\n  help: Add it to `lexicons` in `motl.toml`, like `lexicons = ["graph"]`.\n')
pkg('glossary_before_names', {
    'motl.toml': 'name = "gizmo_app"\nkind = "program"\nstack_budget = 262144\nlexicons = []\n',
    'glossary.txt': '@@bad line\n',
    'src/main.motl': HELLO,
}, 'error bad_config')


# ---- keywords are whole words ---------------------------------------------

fail('old_keyword_fn', 'syntax_error', '@@fn main() {\n}\n')
fail('old_keyword_pub', 'syntax_error', '@@pub function helper() {\n}\n\nfunction main() {\n}\n')
fail('old_keyword_enum', 'syntax_error', '@@enum color {\n    red\n}\n\nfunction main() {\n}\n')
fail('old_keyword_const', 'syntax_error', '@@const limit: i64 = 1;\n\nfunction main() {\n}\n')
fail('old_keyword_var', 'syntax_error', main_fn('@@var count: i64 = 0;', 'count = 1;'))
fail('old_keyword_const_in_function', 'syntax_error', main_fn('@@const limit: i64 = 1;'))
fail('old_builtin_suggested', 'unknown_name', main_fn('let values: [2]i64 = [1, 2];', 'print_u64(@@len(values));'))
fail('old_type_name', 'unknown_type', 'function show(inout peer: @@conn) {\n    _ = peer;\n}\n\nfunction main() {\n}\n')
run('choice_and_mutable', """choice color {
    red,
    green
}

constant start: i64 = 2;

public function next(current: color): color {
    match current {
        when color.red {
            return color.green;
        }
        when color.green {
            return color.red;
        }
    }
}

function main() {
    mutable count: i64 = start;
    mutable shade: color = color.red;
    while greater(count, 0) {
        shade = next(shade);
        count = subtract(count, 1);
    }
    print_bool(equal(shade, color.red));
    print("\\n");
}
""", 'true\n')


# ---- spec gaps found by tools/differential.py ------------------------------

POINT_TWO = 'struct point {\n    east: i64,\n    north: i64\n}\n\n'
fail('field_order_ignores_missing', 'unknown_field', POINT_TWO + main_fn('let location: point = point { north: 7, @@print: 1 };', 'print_i64(location.east);'))
fail('field_missing_not_order', 'missing_field', POINT_TWO + main_fn('let location: point = point { north: 2 @@};', 'print_i64(location.east);'))
fail('field_order_after_unknown', 'unknown_field', POINT_TWO + main_fn('let location: point = point { @@gizmo: 1, north: 2, east: 1 };', 'print_i64(location.east);'))
fail('untyped_nested_takes_default', 'type_mismatch', main_fn('print_bool(less(2.5, add(@@2, 3)));'))
fail('untyped_nested_first_literal', 'type_mismatch', main_fn('print_i64(truncate(i32, add(2, multiply(@@1.0, 4))));'))
fail('untyped_failure_keeps_type', 'bad_conversion', main_fn('print_i64(@@truncate(i64, multiply(fused_multiply_add(2, 1.0, 1.0), 3)));'))
fail('untyped_default_not_accepted', 'type_mismatch', main_fn('print_i64(truncate(i64, fused_multiply_add(@@2, 1.0, 1.0)));'))


# ---- more gaps found by tools/differential.py ------------------------------

fail('optional_of_optional', 'unknown_type', main_fn('let maybe: ? @@?i64 = some(1);', '_ = maybe;'))
fail('none_as_later_argument', 'type_mismatch', main_fn('let number: i64 = 1;', 'if less(number, @@none) {', '    print("x");', '}'))
fail('none_as_first_argument', 'type_mismatch', main_fn('let number: i64 = 1;', 'if less(@@none, number) {', '    print("x");', '}'))
fail('unused_result_with_else', 'unused_result', 'constant name: [5]u8 = bytes_of("x.txt");\n\n' + main_fn('mutable document: file = file_open_read(name[0..5]) else _ {', '    return;', '}', '@@length(sink document) else _ {', '    return;', '}'))
fail('struct_literal_builtin_type', 'unknown_type', main_fn('let flag: bool = @@bool { east: 1 };', '_ = flag;'))
fail('struct_literal_choice', 'unknown_type', 'choice color {\n    red\n}\n\n' + main_fn('let shade: color = @@color { red: 1 };', '_ = shade;'))
fail('struct_literal_local', 'unknown_type', main_fn('let count: i64 = 1;', 'let total: i64 = @@count { red: 1 };', '_ = total;'))
fail('struct_literal_on_index', 'not_callable', main_fn('let values: [2]i64 = [1, 2];', 'let total: i64 = values[0] @@{ red: 1 };', '_ = total;'))
fail('string_second_argument', 'type_mismatch', main_fn('let small: u8 = 1;', 'print_u64(bit_or(small, @@"x"));'))
fail('string_after_literal', 'type_mismatch', main_fn('print_u64(add(1, @@"x"));'))
fail('string_only_argument_arity', 'wrong_arity', main_fn('@@expect_equal("other");'))
fail('string_first_then_float', 'type_mismatch', main_fn('expect_equal(@@"x", 1.5);'))


# ---- argument context (SPEC.md sections 5.2 and 6) -------------------------

fail('array_literal_for_slice', 'type_mismatch', 'function show(path: []u8) {\n    print_bytes(path);\n}\n\n' + main_fn('show(@@[255]);'))
fail('array_literal_for_runtime_slice', 'type_mismatch', main_fn('mutable document: file = file_open_read(@@[255]) else _ {', '    return;', '}', 'file_close(sink document) else _ {', '    return;', '}'))
fail('fill_for_number', 'type_mismatch', main_fn('mutable values: [8]i64 = fill(0);', 'values[0] = 1;', 'print_i64(@@fill(values[5..6]));'))
fail('none_sets_shared_type', 'type_mismatch', main_fn('print_u64(add(1, @@none));'))
fail('fill_sets_shared_type', 'type_mismatch', main_fn('print_bool(less(@@fill(1), 3));'))
fail('array_sets_shared_type', 'type_mismatch', main_fn('print_bool(less(@@[1, 2], 3));'))
fail('wrong_group_at_typed_argument', 'type_mismatch', main_fn('let left: i64 = 1;', 'print_i64(divide(2, @@left));'))
fail('literal_range_before_group', 'literal_range', main_fn('print_i64(truncate(i64, fused_multiply_add(@@9223372036854775808, 1.0, 0x10)));'))
fail('field_on_number', 'unknown_field', main_fn('let index: u64 = 1;', 'print_u64(index.@@size);'))
fail('field_on_choice_value', 'unknown_field', 'choice color {\n    red\n}\n\n' + main_fn('let shade: color = color.red;', 'print_bool(shade.@@red);'))

fail('rejected_comparison_has_no_type', 'type_mismatch', main_fn('print(less(@@[1, 2], 3));'))
fail('rejected_comparison_in_let', 'type_mismatch', main_fn('let flag: i64 = less(@@true, 1);', '_ = flag;'))
fail('wrong_arity_keeps_result_type', 'wrong_arity', main_fn('print(@@less(3));'))
fail('match_on_string', 'type_mismatch', main_fn('match @@"one" {', '    when 1 {', '        print("x");', '    }', '    else {', '        print("y");', '    }', '}'))

fail('none_printed', 'type_mismatch', main_fn('print(@@none);'))
fail('none_as_bytes', 'type_mismatch', main_fn('let bytes: [2]u8 = bytes_of(@@none);', '_ = bytes;'))
fail('broken_element_keeps_result', 'type_mismatch', main_fn('print(@@less([print_u64, 2], 3));'))

fail('no_shared_type_no_literal_check', 'unknown_name', main_fn('print_i64(truncate(i64, fused_multiply_add(9223372036854775808, @@fill, 0x10)));'))
fail('assignment_names_target_as_written', 'type_mismatch', main_fn('mutable values: [2]i64 = [1, 2];', 'values[0] = @@true;'))

# ---- kernel contracts (SPEC.md sections 9.2 and 9.3) ------------------------
# Symbolic links, FIFOs and sockets need a prepared directory or a peer, so
# runtime/test/test_kernel.c covers those; here are the parts a program can set
# up for itself.

run('close_in_both_branches', '''constant path: [9]u8 = bytes_of("notes.txt");

function main() {
    mutable output: file = file_create(path[0..9]) else _ {
        return;
    }
    let flag: bool = equal(length(path), 9);
    if flag {
        file_close(sink output) else _ {
            return;
        }
        print("then\\n");
    } else {
        print("else\\n");
        file_close(sink output) else _ {
            return;
        }
    }
}
''', 'then\n')

run('open_under', '''constant root: [1]u8 = bytes_of(".");
constant name: [9]u8 = bytes_of("notes.txt");
constant loud_name: [9]u8 = bytes_of("NOTES.TXT");
constant dot_first: [11]u8 = bytes_of("./notes.txt");
constant slash_first: [10]u8 = bytes_of("/notes.txt");
constant slash_last: [10]u8 = bytes_of("notes.txt/");
constant missing: [7]u8 = bytes_of("missing");
constant text: [6]u8 = bytes_of("hello\\n");

function show(failure: file_error) {
    match failure {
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

function open_file(folder: []u8, path: []u8) {
    mutable input: file = file_open_under(folder, path) else failure {
        show(failure);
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

function main() {
    mutable output: file = file_create(name[0..9]) else _ {
        return;
    }
    let wrote: u64 = file_write(inout output, text[0..6]) else _ {
        file_close(sink output) else _ {
            return;
        }
        return;
    }
    _ = wrote;
    file_close(sink output) else _ {
        return;
    }
    open_file(root[0..1], name[0..9]);
    open_file(root[0..1], loud_name[0..9]);
    open_file(root[0..1], dot_first[0..11]);
    open_file(root[0..1], slash_first[0..10]);
    open_file(root[0..1], slash_last[0..10]);
    open_file(root[0..1], missing[0..7]);
    open_file(name[0..9], name[0..9]);
}
''', '6\nnot_found\nbad_path\nbad_path\nbad_path\nnot_found\nnot_directory\n')

ACCEPT = '''constant localhost: [4]u8 = [127, 0, 0, 1];

function main() {
    mutable server: listener = tcp_listen(localhost, 8090, 4) else _ {
        return;
    }
    mutable peer: connection = tcp_accept(inout server) else _ {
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

fail('connection_close_needs_linger', 'wrong_arity', ACCEPT + '''    @@connection_close(sink peer) else _ {
        listener_close(sink server) else _ {
            return;
        }
        return;
    }
''' + LISTENER_END)

fail('connection_abort_cannot_fail', 'bad_else', ACCEPT + '''    connection_abort(sink peer) @@else _ {
        listener_close(sink server) else _ {
            return;
        }
        return;
    }
''' + LISTENER_END)

fail('connection_abort_consumes', 'handle_used_after_close', ACCEPT + '''    connection_abort(sink peer);
    connection_abort(sink @@peer);
''' + LISTENER_END)

fail('connection_not_closed_help', 'handle_not_closed', ACCEPT + '''    listener_close(sink server) else _ {
        @@return;
    }
}
''')


# Each built-in's signature, as the wrong_arity help writes it. Rust once
# wrote `conn` for tcp_accept's result, and lost file_open_under's text.
fail('arity_tcp_accept', 'wrong_arity', main_fn('@@tcp_accept();'))
fail('arity_file_open_under', 'wrong_arity', main_fn('@@file_open_under();'))
fail('arity_file_size', 'wrong_arity', main_fn('@@file_size();'))
fail('arity_connection_abort', 'wrong_arity', main_fn('@@connection_abort();'))

# unused_result's help shows a way that compiles (SPEC.md section 6).
CHECK_FN = 'choice check_error {\n    bad\n}\n\nfunction check(value: i64): i64 fails check_error {\n    if less(value, 0) {\n        fail check_error.bad;\n    }\n    return value;\n}\n\n'
fail('unused_result_fallible', 'unused_result', CHECK_FN + main_fn('@@check(1) else _ {', '    return;', '}'))
fail('unused_result_fallible_bad_argument', 'unused_result', CHECK_FN + main_fn('@@check(true) else _ {', '    return;', '}'))
run('unused_result_fallible_followed', CHECK_FN + main_fn('let value: i64 = check(1) else _ {', '    return;', '}', '_ = value;', 'print("kept\\n");'), 'kept\n')
fail('unused_result_builtin_fallible', 'unused_result', 'constant name: [5]u8 = bytes_of("x.txt");\n\n' + main_fn('mutable document: file = file_create(name[0..5]) else _ {', '    return;', '}', '@@file_size(inout document) else _ {', '    file_close(sink document) else _ {', '        return;', '    }', '    return;', '}', 'file_close(sink document) else _ {', '    return;', '}'))
fail('unused_result_handle', 'unused_result', 'constant localhost: [4]u8 = [127, 0, 0, 1];\n\n' + main_fn('mutable server: listener = tcp_listen(localhost, 8090, 4) else _ {', '    return;', '}', '@@tcp_accept(inout server) else _ {', '    listener_close(sink server) else _ {', '        return;', '    }', '    return;', '}', 'listener_close(sink server) else _ {', '    return;', '}'))
fail('unused_handle_parameter', 'unused_variable', 'function show(inout @@document: file) {\n}\n\nfunction main() {\n}\n')
fail('nested_failing_void_call', 'unhandled_error', 'constant name: [5]u8 = bytes_of("x.txt");\n\n' + main_fn('mutable document: file = file_create(name[0..5]) else _ {', '    return;', '}', 'print_u64(@@file_close(sink document));'))

print('wrote the v0.1 corpus')
