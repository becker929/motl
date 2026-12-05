import os, sys, math
root = sys.argv[1]
MAX = 9223372036854775807

def w(kind, name, src, out=None, raw=None):
    d = os.path.join(root, 'corpus', kind)
    path = os.path.join(d, name + '.motl')
    if raw is not None:
        open(path, 'wb').write(raw)
    else:
        assert src.endswith('\n')
        open(path, 'w', newline='').write(src)
    if out is not None:
        open(os.path.join(d, name + '.out'), 'wb').write(out.encode('utf-8') if isinstance(out, str) else out)

def run(name, body, out, header='// expect: exit 0'):
    w('run', name, header + '\n' + body, out)

def trap(name, kind, body, out=''):
    w('trap', name, f'// expect: trap {kind}\n' + body, out)

def fail(name, code, line, body):
    src = f'// expect: error {code} {line}\n' + body
    # sanity: the named line exists
    assert int(str(line).split(':')[0]) <= len(src.split('\n')), name
    w('fail', name, src)

# ---------------- run ----------------
run('hello', '''function main() {
    print("hello, world\\n");
}
''', 'hello, world\n')

run('arithmetic', '''function main() {
    print_i64(add(2, multiply(3, 4)));
    print("\\n");
}
''', '14\n')

run('negatives', '''function main() {
    print_i64(negate(5));
    print(" ");
    print_i64(subtract(3, 10));
    print("\\n");
}
''', '-5 -7\n')

run('radix_literals', '''function main() {
    print_i64(add(0x1f, add(0o17, 0b101)));
    print("\\n");
}
''', '51\n')

run('division', '''function show(value: i64) {
    print_i64(value);
    print(" ");
}

function main() {
    show(divide_truncate(negate(7), 2));
    show(divide_floor(negate(7), 2));
    show(remainder(negate(7), 2));
    show(modulo(negate(7), 2));
    print("| ");
    show(divide_truncate(7, negate(2)));
    show(divide_floor(7, negate(2)));
    show(remainder(7, negate(2)));
    show(modulo(7, negate(2)));
    print("\\n");
}
''', '-3 -4 -1 1 | -3 -4 1 -1 \n')

run('min_remainder', '''function main() {
    let smallest: i64 = subtract(negate(9223372036854775807), 1);
    print_i64(smallest);
    print(" ");
    print_i64(remainder(smallest, negate(1)));
    print(" ");
    print_i64(modulo(smallest, negate(1)));
    print("\\n");
}
''', '-9223372036854775808 0 0\n')

run('wrapping', '''function main() {
    print_i64(wrap_add(9223372036854775807, 1));
    print(" ");
    print_i64(wrap_multiply(4611686018427387904, 2));
    print(" ");
    print_i64(wrap_subtract(negate(9223372036854775807), 2));
    print("\\n");
}
''', '-9223372036854775808 -9223372036854775808 9223372036854775807\n')

run('comparisons', '''function main() {
    print_bool(less(1, 2));
    print(" ");
    print_bool(equal(3, 3));
    print(" ");
    print_bool(greater_or_equal(2, 5));
    print(" ");
    print_bool(not_equal(1, 1));
    print(" ");
    print_bool(less_or_equal(4, 4));
    print(" ");
    print_bool(greater(negate(1), negate(2)));
    print("\\n");
}
''', 'true true false false true true\n')

run('logic', '''function main() {
    print_bool(and(true, false));
    print(" ");
    print_bool(or(true, false));
    print(" ");
    print_bool(not(false));
    print("\\n");
}
''', 'false true true\n')

run('no_short_circuit', '''function loud(): bool {
    print("loud ");
    return true;
}

function main() {
    print_bool(or(true, loud()));
    print(" ");
    print_bool(and(false, loud()));
    print("\\n");
}
''', 'loud true loud false\n')

run('eval_order', '''function tag(number: i64): i64 {
    print_i64(number);
    print(" ");
    return number;
}

function main() {
    print_i64(add(tag(1), multiply(tag(2), tag(3))));
    print("\\n");
}
''', '1 2 3 7\n')

run('while_sum', '''function main() {
    mutable index: i64 = 1;
    mutable total: i64 = 0;
    while less_or_equal(index, 10) {
        total = add(total, index);
        index = add(index, 1);
    }
    print_i64(total);
    print("\\n");
}
''', '55\n')

run('else_if', '''function sign(value: i64): i64 {
    if less(value, 0) {
        return negate(1);
    } else if equal(value, 0) {
        return 0;
    } else {
        return 1;
    }
}

function main() {
    print_i64(sign(negate(4)));
    print(" ");
    print_i64(sign(0));
    print(" ");
    print_i64(sign(9));
    print("\\n");
}
''', '-1 0 1\n')

run('call_before_definition', '''function main() {
    print_i64(twice(21));
    print("\\n");
}

function twice(value: i64): i64 {
    return multiply(value, 2);
}
''', '42\n')

def fib(n):
    a, b = 0, 1
    for _ in range(n): a, b = b, a + b
    return a
run('fibonacci', '''function fibonacci(count: i64): i64 {
    mutable previous: i64 = 0;
    mutable current: i64 = 1;
    mutable step: i64 = 0;
    while less(step, count) {
        let next: i64 = add(previous, current);
        previous = current;
        current = next;
        step = add(step, 1);
    }
    return previous;
}

function main() {
    print_i64(fibonacci(30));
    print(" ");
    print_i64(fibonacci(90));
    print("\\n");
}
''', f'{fib(30)} {fib(90)}\n')

run('factorial', '''function factorial(number: i64): i64 {
    mutable running: i64 = 1;
    mutable factor: i64 = 2;
    while less_or_equal(factor, number) {
        running = multiply(running, factor);
        factor = add(factor, 1);
    }
    return running;
}

function main() {
    print_i64(factorial(20));
    print("\\n");
}
''', f'{math.factorial(20)}\n')

run('greatest_common_divisor', '''function greatest_common_divisor(first: i64, second: i64): i64 {
    mutable left: i64 = first;
    mutable right: i64 = second;
    while not_equal(right, 0) {
        let rest: i64 = remainder(left, right);
        left = right;
        right = rest;
    }
    return left;
}

function main() {
    print_i64(greatest_common_divisor(1071, 462));
    print("\\n");
}
''', f'{math.gcd(1071, 462)}\n')

def collatz(n):
    s = 0
    while n != 1:
        n = n // 2 if n % 2 == 0 else 3 * n + 1
        s += 1
    return s
run('collatz', '''function steps(start: i64): i64 {
    mutable number: i64 = start;
    mutable count: i64 = 0;
    while not_equal(number, 1) {
        if equal(remainder(number, 2), 0) {
            number = divide_truncate(number, 2);
        } else {
            number = add(multiply(number, 3), 1);
        }
        count = add(count, 1);
    }
    return count;
}

function main() {
    print_i64(steps(27));
    print("\\n");
}
''', f'{collatz(27)}\n')

primes = [p for p in range(2, 50) if all(p % d for d in range(2, p))]
run('primes', '''function is_prime(number: i64): bool {
    mutable divisor: i64 = 2;
    mutable prime: bool = greater_or_equal(number, 2);
    while and(prime, less_or_equal(multiply(divisor, divisor), number)) {
        if equal(remainder(number, divisor), 0) {
            prime = false;
        }
        divisor = add(divisor, 1);
    }
    return prime;
}

function main() {
    mutable number: i64 = 2;
    while less(number, 50) {
        if is_prime(number) {
            print_i64(number);
            print(" ");
        }
        number = add(number, 1);
    }
    print("\\n");
}
''', ' '.join(map(str, primes)) + ' \n')

run('exit_code', '''function main() {
    print("bye\\n");
    exit(3);
}
''', 'bye\n', header='// expect: exit 3')

run('string_escapes', '''function main() {
    print("tab\\there \\"quoted\\" back\\\\slash \\u{e9}\\n");
}
''', 'tab\there "quoted" back\\slash é\n')

run('nul_byte', '''function main() {
    print("a\\u{0}b\\u{7f}\\n");
}
''', b'a\x00b\x7f\n')

run('discard', '''function noisy(value: i64): i64 {
    print("noisy ");
    return value;
}

function main() {
    _ = noisy(1);
    _ = add(1, 2);
    print("\\n");
}
''', 'noisy \n')

run('bool_vars', '''function main() {
    let bigger: bool = greater(3, 2);
    mutable flipped: bool = bigger;
    flipped = not(flipped);
    if bigger {
        print("bigger ");
    } else {
        print("smaller ");
    }
    print_bool(flipped);
    print("\\n");
}
''', 'bigger false\n')

run('nested_blocks', '''function main() {
    mutable outer: i64 = 0;
    mutable row: i64 = 0;
    while less(row, 3) {
        mutable column: i64 = 0;
        while less(column, 3) {
            if equal(row, column) {
                let diagonal: i64 = multiply(row, 10);
                outer = add(outer, diagonal);
            }
            column = add(column, 1);
        }
        row = add(row, 1);
    }
    print_i64(outer);
    print("\\n");
}
''', '30\n')

run('comments', '''// A program with comments everywhere.
function main() {
    // print a number
    print_i64(7); // trailing comment
    print("\\n");
}
''', '7\n')

run('extremes', '''function main() {
    print_i64(9223372036854775807);
    print(" ");
    print_i64(0x7fffffffffffffff);
    print(" ");
    print_i64(subtract(negate(9223372036854775807), 1));
    print("\\n");
}
''', f'{MAX} {MAX} {-MAX-1}\n')

run('power_of_two', '''function power_of_two(exponent: i64): i64 {
    mutable result: i64 = 1;
    mutable done: i64 = 0;
    while less(done, exponent) {
        result = multiply(result, 2);
        done = add(done, 1);
    }
    return result;
}

function main() {
    print_i64(power_of_two(62));
    print("\\n");
}
''', f'{2**62}\n')

run('void_return', '''function maybe(flag: bool) {
    if flag {
        print("early\\n");
        return;
    }
    print("late\\n");
}

function main() {
    maybe(true);
    maybe(false);
}
''', 'early\nlate\n')

# ---------------- trap ----------------
trap('add_overflow', 'overflow', '''function main() {
    print("before\\n");
    print_i64(add(9223372036854775807, 1));
}
''', 'before\n')

trap('sub_overflow', 'overflow', '''function main() {
    print_i64(subtract(negate(9223372036854775807), 2));
}
''')

trap('mul_overflow', 'overflow', '''function main() {
    print_i64(multiply(4611686018427387904, 2));
}
''')

trap('neg_min', 'overflow', '''function main() {
    print_i64(negate(subtract(negate(9223372036854775807), 1)));
}
''')

trap('div_by_zero', 'divide_by_zero', '''function main() {
    print_i64(divide_truncate(1, 0));
}
''')

trap('mod_by_zero', 'divide_by_zero', '''function main() {
    print_i64(modulo(5, 0));
}
''')

trap('div_min_by_minus_one', 'overflow', '''function main() {
    print_i64(divide_floor(subtract(negate(9223372036854775807), 1), negate(1)));
}
''')

trap('exit_too_big', 'exit_range', '''function main() {
    exit(256);
}
''')

trap('exit_negative', 'exit_range', '''function main() {
    exit(negate(1));
}
''')

trap('factorial_overflow', 'overflow', '''function main() {
    mutable running: i64 = 1;
    mutable factor: i64 = 1;
    while true {
        running = multiply(running, factor);
        print_i64(running);
        print("\\n");
        factor = add(factor, 1);
    }
}
''', ''.join(f'{math.factorial(k)}\n' for k in range(1, 21)))

# ---------------- fail ----------------
fail('ascii_plus', 'ascii_operator', 3, '''function main() {
    print_i64(1 + 2);
}
''')
fail('ascii_eqeq', 'ascii_operator', 3, '''function main() {
    if 1 == 2 {
        print("no\\n");
    }
}
''')
fail('ascii_at', 'ascii_operator', 3, '''function main() {
    print_i64(@);
}
''')
fail('non_ascii_name', 'illegal_character', 3, '''function main() {
    let café: i64 = 1;
    print_i64(café);
}
''')
fail('non_ascii_in_string', 'bad_string', 3, '''function main() {
    print("café\\n");
}
''')
fail('tab_indent', 'bad_whitespace', 3, '''function main() {
\tprint("x\\n");
}
''')
fail('trailing_space', 'bad_whitespace', 3, 'function main() {\n    print("x\\n"); \n}\n')
w('fail', 'no_final_newline', None, raw=b'// expect: error bad_whitespace 4\nfn main() {\n    print("x\\n");\n}')
fail('carriage_return', 'bad_whitespace', 2, 'function main() {\r\n    print("x\\n");\n}\n')
fail('leading_zero', 'bad_number', 3, '''function main() {
    print_i64(010);
}
''')
fail('uppercase_hex', 'bad_number', 3, '''function main() {
    print_i64(0xFF);
}
''')
fail('number_then_letter', 'bad_number', 3, '''function main() {
    print_i64(12ab);
}
''')
fail('uppercase_name', 'bad_identifier', 3, '''function main() {
    let Count: i64 = 1;
    print_i64(Count);
}
''')
fail('one_letter_name', 'bad_identifier', 4, '''function main() {
    let left: i64 = 1;
    let b: i64 = left;
    print_i64(b);
}
''')
fail('double_underscore', 'bad_identifier', 3, '''function main() {
    let aa__bb: i64 = 1;
    print_i64(aa__bb);
}
''')
fail('trailing_underscore', 'bad_identifier', 3, '''function main() {
    let aa_: i64 = 1;
    print_i64(aa_);
}
''')
fail('name_too_long', 'bad_identifier', 3, '''function main() {
    let %s: i64 = 1;
    print_i64(1);
}
''' % ('a' * 32))
fail('bad_escape', 'bad_string', 3, '''function main() {
    print("bad \\q");
}
''')
fail('string_not_nfc', 'bad_string', 3, '''function main() {
    print("e\\u{301}");
}
''')
fail('escaped_ascii', 'bad_string', 3, '''function main() {
    print("\\u{61}");
}
''')
fail('missing_semicolon', 'syntax_error', 4, '''function main() {
    print_i64(1)
}
''')
fail('float_literal', 'type_mismatch', '3:21', '''function main() {
    let half: i64 = 1.5;
    print_i64(half);
}
''')
fail('keyword_as_name', 'syntax_error', 3, '''function main() {
    let while: i64 = 1;
}
''')
fail('if_without_braces', 'syntax_error', 3, '''function main() {
    if true print("x\\n");
}
''')
fail('literal_too_big', 'literal_range', '3:15', '''function main() {
    print_i64(9223372036854775808);
}
''')
fail('unknown_type', 'unknown_type', 3, '''function main() {
    let amount: whole = 1;
    print_i64(amount);
}
''')
fail('str_type', 'unknown_type', 3, '''function main() {
    let message: str = "x";
    print(message);
}
''')
fail('reserved_function', 'reserved_name', 2, '''function add(first: i64, second: i64): i64 {
    return subtract(first, negate(second));
}

function main() {
}
''')
fail('reserved_local', 'reserved_name', 3, '''function main() {
    let print: i64 = 1;
}
''')
fail('duplicate_function', 'duplicate_function', 6, '''function helper() {
    print("a\\n");
}

function helper() {
    print("b\\n");
}

function main() {
    helper();
}
''')
fail('shadow_param', 'shadowing', 3, '''function show(count: i64) {
    let count: i64 = 2;
    print_i64(count);
}

function main() {
    show(1);
}
''')
fail('shadow_sibling_blocks', 'shadowing', 8, '''function main() {
    if true {
        let scratch: i64 = 1;
        print_i64(scratch);
    }
    if true {
        let scratch: i64 = 2;
        print_i64(scratch);
    }
}
''')
fail('shadow_function_name', 'shadowing', 8, '''function helper(): i64 {
    return 1;
}

function main() {
    print_i64(helper());
    let helper: i64 = 2;
    print_i64(helper);
}
''')
fail('unknown_variable', 'unknown_name', 3, '''function main() {
    print_i64(missing);
}
''')
fail('unknown_function', 'unknown_name', 3, '''function main() {
    missing();
}
''')
fail('out_of_scope', 'unknown_name', 7, '''function main() {
    if true {
        let inner: i64 = 1;
        print_i64(inner);
    }
    print_i64(inner);
}
''')
fail('use_before_declaration', 'unknown_name', 3, '''function main() {
    print_i64(later);
    let later: i64 = 1;
    print_i64(later);
}
''')
fail('unused_local', 'unused_variable', 3, '''function main() {
    let amount: i64 = 1;
}
''')
fail('unused_param', 'unused_variable', 2, '''function helper(number: i64) {
    print("x\\n");
}

function main() {
    helper(1);
}
''')
fail('assigned_not_read', 'unused_variable', 3, '''function main() {
    mutable amount: i64 = 1;
    amount = 2;
}
''')
fail('var_never_assigned', 'var_never_assigned', 3, '''function main() {
    mutable amount: i64 = 1;
    print_i64(amount);
}
''')
fail('assign_to_let', 'not_assignable', 5, '''function main() {
    let amount: i64 = 1;
    print_i64(amount);
    amount = 2;
}
''')
fail('assign_to_param', 'not_assignable', 3, '''function helper(number: i64) {
    number = 2;
    print_i64(number);
}

function main() {
    helper(1);
}
''')
fail('wrong_arity', 'wrong_arity', 3, '''function main() {
    print_i64(add(1));
}
''')
fail('bool_to_add', 'type_mismatch', 3, '''function main() {
    print_i64(add(true, 1));
}
''')
fail('int_condition', 'type_mismatch', 3, '''function main() {
    if 1 {
        print("x\\n");
    }
}
''')
fail('string_as_number', 'type_mismatch', 3, '''function main() {
    print_i64("hi");
}
''')
fail('let_type_mismatch', 'type_mismatch', 3, '''function main() {
    let flag: bool = 1;
    print_bool(flag);
}
''')
fail('return_wrong_type', 'type_mismatch', 3, '''function value(): i64 {
    return true;
}

function main() {
    print_i64(value());
}
''')
fail('bare_return_in_value_fn', 'type_mismatch', 3, '''function value(): i64 {
    return;
}

function main() {
    print_i64(value());
}
''')
fail('void_initializer', 'void_value', 3, '''function main() {
    let amount: i64 = print("x");
    print_i64(amount);
}
''')
fail('discard_void', 'void_value', 3, '''function main() {
    _ = print("x");
}
''')
fail('exit_as_value', 'void_value', 3, '''function main() {
    let code: i64 = exit(0);
    print_i64(code);
}
''')
fail('unused_result', 'unused_result', 3, '''function main() {
    add(1, 2);
}
''')
fail('unreachable_after_return', 'unreachable_code', 4, '''function main() {
    return;
    print("never\\n");
}
''')
fail('unreachable_after_if_else', 'unreachable_code', 8, '''function pick(flag: bool): i64 {
    if flag {
        return 1;
    } else {
        return 2;
    }
    return 3;
}

function main() {
    print_i64(pick(true));
}
''')
fail('missing_return', 'missing_return', 7, '''function pick(flag: bool): i64 {
    if flag {
        return 1;
    }
    print("none\\n");
}

function main() {
    print_i64(pick(true));
}
''')
fail('missing_main', 'missing_main', 4, '''function helper() {
    print("x\\n");
}
''')
fail('main_with_result', 'bad_main', 2, '''function main(): i64 {
    return 0;
}
''')
fail('self_recursion', 'recursion', 3, '''function forever(number: i64): i64 {
    return forever(number);
}

function main() {
    print_i64(forever(1));
}
''')
fail('mutual_recursion', 'recursion', 8, '''function main() {
    print_i64(ping(3));
}

function ping(number: i64): i64 {
    if greater(number, 0) {
        return pong(subtract(number, 1));
    }
    return 0;
}

function pong(number: i64): i64 {
    return ping(number);
}
''')
w('fail', 'not_utf8', None, raw=b'// expect: error not_utf8 1\nfn main() {\n    // \xff\n}\n')
w('fail', 'not_nfc', None, raw='// expect: error not_nfc 1\nfn main() {\n    // é\n}\n'.encode('utf-8'))
print('ok')

# ---- added after the first OCaml/Rust comparison: error order inside one statement ----
fail('void_before_bad_argument', 'void_value', '3:23', '''function main() {
    let amount: i64 = print(missing);
    print_i64(amount);
}
''')
fail('unused_result_before_bad_argument', 'unused_result', '3:5', '''function main() {
    add(missing, 1);
}
''')
fail('initializer_type_before_argument_type', 'type_mismatch', '3:26', '''function main() {
    let flag: bool = add(true, 1);
    print_bool(flag);
}
''')
fail('function_as_value', 'unknown_name', '7:9', '''function helper(): i64 {
    return 1;
}

function main() {
    _ = helper;
}
''')
fail('assign_to_function', 'not_assignable', '3:5', '''function main() {
    helper = 1;
}

function helper() {
}
''')
fail('unknown_type_in_later_signature', 'unknown_type', '2:20', '''function helper(): numeric {
    return 1;
}

function main() {
    print_i64(helper());
}
''')
run('trigraph_and_uncalled_function', '''function main() {
    print("??= ??/ ??(\\n");
}

function never_called() {
    print("x\\n");
}
''', '??= ??/ ??(\n')
run('self_comparison', '''function main() {
    let number: i64 = 4;
    print_bool(equal(number, number));
    print_bool(less(number, number));
    print("\\n");
}
''', 'truefalse\n')
run('while_call_condition', '''function below(number: i64, limit: i64): bool {
    print("?");
    return less(number, limit);
}

function main() {
    mutable index: i64 = 0;
    while below(index, 3) {
        index = add(index, 1);
    }
    print_i64(index);
    print("\\n");
}
''', '????3\n')
print('ok, with additions')
fail('unknown_result_type_as_statement', 'unused_result', '3:5', '''function main() {
    later();
}

function later(): xyz {
    return 1;
}
''')
fail('string_to_unknown_param_type', 'type_mismatch', '3:11', '''function main() {
    later("hi");
}

function later(number: xyz) {
    _ = number;
}
''')
fail('void_to_unknown_param_type', 'void_value', '3:11', '''function main() {
    later(print("x"));
}

function later(number: xyz) {
    _ = number;
}
''')

# ---- one test per message situation (MESSAGES.md) ----
M = 'function main() {\n%s\n}\n'
def body(*lines): return M % '\n'.join('    ' + l for l in lines)

fail('syn_code_outside_function', 'syntax_error', '2:1', 'print("hi\\n");\n')
fail('syn_keyword_as_function_name', 'syntax_error', '2:10', 'function while() {\n}\n')
fail('syn_missing_parens', 'syntax_error', '2:15', 'function main {\n}\n')
fail('syn_param_first', 'syntax_error', '2:15', 'function show(5) {\n}\n\nfunction main() {\n}\n')
fail('syn_param_missing_colon', 'syntax_error', '2:22', 'function show(number i64) {\n}\n\nfunction main() {\n}\n')
fail('syn_param_missing_comma', 'syntax_error', '2:27', 'function show(number: i64 flag: bool) {\n}\n\nfunction main() {\n}\n')
fail('syn_param_after_comma', 'syntax_error', '2:26', 'function show(left: i64, ) {\n}\n\nfunction main() {\n}\n')
fail('syn_missing_type', 'syntax_error', '3:17', body('let amount: = 1;'))
fail('syn_missing_body', 'syntax_error', '2:17', 'function main() print("x");\n')
fail('syn_missing_body_after_type', 'syntax_error', '2:23', 'function value(): i64 return 1;\n')
fail('syn_unclosed_block', 'syntax_error', '3', 'function main() {\n    print("x\\n");\n')
fail('syn_fn_inside_block', 'syntax_error', '5:1', 'function main() {\n    print("x\\n");\n\nfunction helper() {\n}\n')
fail('syn_number_as_statement', 'syntax_error', '3:5', body('42;'))
fail('syn_call_without_parens', 'syntax_error', '3:11', body('print "hi\\n";'))
fail('syn_let_without_name', 'syntax_error', '3:9', body('let = 1;'))
fail('syn_let_without_type', 'syntax_error', '3:15', body('let count = 1;'))
fail('syn_let_without_value', 'syntax_error', '3:19', body('let count: i64;'))
fail('syn_discard_without_equals', 'syntax_error', '3:7', body('_ add(1, 2);'))
fail('syn_condition_in_parens', 'syntax_error', '3:8', 'function main() {\n    if (true) {\n    }\n}\n')
fail('syn_empty_argument', 'syntax_error', '3:15', body('print_i64(,);'))
fail('syn_missing_argument_comma', 'syntax_error', '3:17', body('print_i64(1 2);'))
fail('syn_while_without_braces', 'syntax_error', '3:16', body('while true print("x");'))
fail('syn_else_without_braces', 'syntax_error', '4:12', 'function main() {\n    if true {\n    } else print("x");\n}\n')
fail('syn_return_then_brace', 'syntax_error', '4:1', 'function main() {\n    return\n}\n')

for name, ch in [('minus', '-'), ('star', '*'), ('slash', '/'), ('percent', '%'), ('less', '<'),
                 ('greater', '>'), ('bang', '!'), ('ampersand', '&'), ('bar', '|'), ('caret', '^'), ('dollar', '$')]:
    fail('ascii_' + name, 'ascii_operator', '3:17', body('print_i64(5 %s 3);' % ch))
fail('ascii_single_quote', 'ascii_operator', '3:11', body("print('hi');"))
fail('ascii_hash_comment', 'ascii_operator', '2:1', '# hello\nfunction main() {\n}\n')
fail('control_character', 'illegal_character', '3:5', 'function main() {\n    \x07\n}\n')

fail('number_uppercase_prefix', 'bad_number', '3:15', body('print_i64(0X1f);'))
fail('number_bad_octal', 'bad_number', '3:15', body('print_i64(0o9);'))
fail('number_bad_binary', 'bad_number', '3:15', body('print_i64(0b12);'))
fail('number_bad_hex', 'bad_number', '3:15', body('print_i64(0xg);'))
fail('number_trailing_dot', 'bad_number', '3:15', body('print_i64(1.);'))
fail('name_leading_underscore', 'bad_identifier', '3:9', body('let _count: i64 = 1;'))
fail('name_only_underscores', 'bad_identifier', '3:5', body('__ = 1;'))

fail('string_unclosed', 'bad_string', '3:11', body('print("hi);'))
fail('string_tab', 'bad_string', '3:11', body('print("a\tb");'))
fail('string_control', 'bad_string', '3:11', body('print("a\x01b");'))
for name, esc in [('no_brace', '\\\\u61'), ('no_digits', '\\\\u{}'), ('uppercase', '\\\\u{E9}'),
                  ('leading_zero', '\\\\u{0e9}'), ('quote', '\\\\u{22}'), ('backslash', '\\\\u{5c}'),
                  ('tab', '\\\\u{9}'), ('newline', '\\\\u{a}'), ('surrogate', '\\\\u{d800}'), ('too_big', '\\\\u{110000}')]:
    fail('escape_' + name, 'bad_string', '3:11', body('print("x%s");' % esc.replace('\\\\', '\\')))

fail('suggest_variable', 'unknown_name', '4:15', body('let count: i64 = 1;', 'print_i64(cout);'))
fail('suggest_alias', 'unknown_name', '3:5', body('println("hi\\n");'))
fail('suggest_close_spelling', 'unknown_name', '3:5', body('print_i46(1);'))
fail('call_unknown_function', 'unknown_name', '3:5', body('launch_rocket();'))
fail('call_a_variable', 'unknown_name', '4:5', body('let count: i64 = 1;', 'count(1);'))
fail('assign_undeclared', 'unknown_name', '3:5', body('total = 1;'))
fail('reserved_type_name', 'reserved_name', '3:9', body('let bool: i64 = 1;'))
fail('reserved_parameter', 'reserved_name', '2:15', 'function show(print: i64) {\n    print_i64(print);\n}\n\nfunction main() {\n    show(1);\n}\n')
fail('print_a_number', 'type_mismatch', '3:11', body('print(42);'))
fail('string_as_value', 'type_mismatch', '3:24', body('let message: i64 = "x";'))
fail('assign_wrong_type', 'type_mismatch', '4:13', body('mutable count: i64 = 0;', 'count = true;', 'print_i64(count);'))
fail('return_value_from_void', 'type_mismatch', '3:5', 'function helper() {\n    return 1;\n}\n\nfunction main() {\n    helper();\n}\n')
fail('main_with_parameters', 'bad_main', '2:10', 'function main(left: i64) {\n    _ = left;\n}\n')
fail('arity_user_function', 'wrong_arity', '7:15', 'function area(width: i64, height: i64): i64 {\n    return multiply(width, height);\n}\n\nfunction main() {\n    print_i64(area(3));\n}\n')
w('fail', 'empty_program', None, raw=b'// expect: error missing_main 1\n')
print('ok, with message tests')
fail('name_mixed_case', 'bad_identifier', '3:9', body('let abC: i64 = 1;'))
fail('number_into_uppercase', 'bad_number', '3:15', body('print_i64(12AB);'))
fail('own_declaration', 'unknown_name', '3:23', body('let amount: i64 = amount;'))
fail('string_backslash_at_end', 'bad_string', '3:11', 'function main() {\n    print("x\\\n}\n')
fail('foreign_for_loop', 'syntax_error', '3:21', body('for index in 10 {', '}'))
fail('foreign_const', 'syntax_error', '3:5', body('constant limit: i64 = 10;'))
fail('foreign_type_first', 'syntax_error', '3:5', body('int count = 0;'))
fail('foreign_elif', 'syntax_error', '5:5', 'function main() {\n    if true {\n        print("a\\n");\n    elif false {\n    }\n}\n')
fail('foreign_def', 'syntax_error', '2:1', 'def main():\n    print("hi\\n")\n')
fail('foreign_switch', 'syntax_error', '3:5', body('switch count {', '}'))
fail('backslash_then_tab', 'bad_string', '3:11', body('print("a\\\tb");'))
fail('foreign_for_with_parens', 'syntax_error', '3:9', body('for (count in items) {', '}'))
fail('reserved_future_word', 'reserved_name', '3:9', body('let repeat: i64 = 1;', 'print_i64(repeat);'))
fail('loop_counter_never_changes', 'var_never_assigned', '4:13', body('mutable total: i64 = 0;', 'mutable index: i64 = 1;', 'while less_or_equal(index, 10) {', '    total = add(total, index);', '}', 'print_i64(total);'))
