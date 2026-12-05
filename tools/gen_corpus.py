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
run('hello', '''fn main() {
    print("hello, world\\n");
}
''', 'hello, world\n')

run('arithmetic', '''fn main() {
    print_i64(add(2, mul(3, 4)));
    print("\\n");
}
''', '14\n')

run('negatives', '''fn main() {
    print_i64(neg(5));
    print(" ");
    print_i64(sub(3, 10));
    print("\\n");
}
''', '-5 -7\n')

run('radix_literals', '''fn main() {
    print_i64(add(0x1f, add(0o17, 0b101)));
    print("\\n");
}
''', '51\n')

run('division', '''fn show(value: i64) {
    print_i64(value);
    print(" ");
}

fn main() {
    show(div_trunc(neg(7), 2));
    show(div_floor(neg(7), 2));
    show(rem(neg(7), 2));
    show(mod(neg(7), 2));
    print("| ");
    show(div_trunc(7, neg(2)));
    show(div_floor(7, neg(2)));
    show(rem(7, neg(2)));
    show(mod(7, neg(2)));
    print("\\n");
}
''', '-3 -4 -1 1 | -3 -4 1 -1 \n')

run('min_remainder', '''fn main() {
    let smallest: i64 = sub(neg(9223372036854775807), 1);
    print_i64(smallest);
    print(" ");
    print_i64(rem(smallest, neg(1)));
    print(" ");
    print_i64(mod(smallest, neg(1)));
    print("\\n");
}
''', '-9223372036854775808 0 0\n')

run('wrapping', '''fn main() {
    print_i64(wrap_add(9223372036854775807, 1));
    print(" ");
    print_i64(wrap_mul(4611686018427387904, 2));
    print(" ");
    print_i64(wrap_sub(neg(9223372036854775807), 2));
    print("\\n");
}
''', '-9223372036854775808 -9223372036854775808 9223372036854775807\n')

run('comparisons', '''fn main() {
    print_bool(lt(1, 2));
    print(" ");
    print_bool(eq(3, 3));
    print(" ");
    print_bool(ge(2, 5));
    print(" ");
    print_bool(ne(1, 1));
    print(" ");
    print_bool(le(4, 4));
    print(" ");
    print_bool(gt(neg(1), neg(2)));
    print("\\n");
}
''', 'true true false false true true\n')

run('logic', '''fn main() {
    print_bool(and(true, false));
    print(" ");
    print_bool(or(true, false));
    print(" ");
    print_bool(not(false));
    print("\\n");
}
''', 'false true true\n')

run('no_short_circuit', '''fn loud(): bool {
    print("loud ");
    return true;
}

fn main() {
    print_bool(or(true, loud()));
    print(" ");
    print_bool(and(false, loud()));
    print("\\n");
}
''', 'loud true loud false\n')

run('eval_order', '''fn tag(number: i64): i64 {
    print_i64(number);
    print(" ");
    return number;
}

fn main() {
    print_i64(add(tag(1), mul(tag(2), tag(3))));
    print("\\n");
}
''', '1 2 3 7\n')

run('while_sum', '''fn main() {
    var index: i64 = 1;
    var total: i64 = 0;
    while le(index, 10) {
        total = add(total, index);
        index = add(index, 1);
    }
    print_i64(total);
    print("\\n");
}
''', '55\n')

run('else_if', '''fn sign(value: i64): i64 {
    if lt(value, 0) {
        return neg(1);
    } else if eq(value, 0) {
        return 0;
    } else {
        return 1;
    }
}

fn main() {
    print_i64(sign(neg(4)));
    print(" ");
    print_i64(sign(0));
    print(" ");
    print_i64(sign(9));
    print("\\n");
}
''', '-1 0 1\n')

run('call_before_definition', '''fn main() {
    print_i64(twice(21));
    print("\\n");
}

fn twice(value: i64): i64 {
    return mul(value, 2);
}
''', '42\n')

def fib(n):
    a, b = 0, 1
    for _ in range(n): a, b = b, a + b
    return a
run('fibonacci', '''fn fibonacci(count: i64): i64 {
    var previous: i64 = 0;
    var current: i64 = 1;
    var step: i64 = 0;
    while lt(step, count) {
        let next: i64 = add(previous, current);
        previous = current;
        current = next;
        step = add(step, 1);
    }
    return previous;
}

fn main() {
    print_i64(fibonacci(30));
    print(" ");
    print_i64(fibonacci(90));
    print("\\n");
}
''', f'{fib(30)} {fib(90)}\n')

run('factorial', '''fn factorial(number: i64): i64 {
    var running: i64 = 1;
    var factor: i64 = 2;
    while le(factor, number) {
        running = mul(running, factor);
        factor = add(factor, 1);
    }
    return running;
}

fn main() {
    print_i64(factorial(20));
    print("\\n");
}
''', f'{math.factorial(20)}\n')

run('greatest_common_divisor', '''fn greatest_common_divisor(first: i64, second: i64): i64 {
    var left: i64 = first;
    var right: i64 = second;
    while ne(right, 0) {
        let remainder: i64 = rem(left, right);
        left = right;
        right = remainder;
    }
    return left;
}

fn main() {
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
run('collatz', '''fn steps(start: i64): i64 {
    var number: i64 = start;
    var count: i64 = 0;
    while ne(number, 1) {
        if eq(rem(number, 2), 0) {
            number = div_trunc(number, 2);
        } else {
            number = add(mul(number, 3), 1);
        }
        count = add(count, 1);
    }
    return count;
}

fn main() {
    print_i64(steps(27));
    print("\\n");
}
''', f'{collatz(27)}\n')

primes = [p for p in range(2, 50) if all(p % d for d in range(2, p))]
run('primes', '''fn is_prime(number: i64): bool {
    var divisor: i64 = 2;
    var prime: bool = ge(number, 2);
    while and(prime, le(mul(divisor, divisor), number)) {
        if eq(rem(number, divisor), 0) {
            prime = false;
        }
        divisor = add(divisor, 1);
    }
    return prime;
}

fn main() {
    var number: i64 = 2;
    while lt(number, 50) {
        if is_prime(number) {
            print_i64(number);
            print(" ");
        }
        number = add(number, 1);
    }
    print("\\n");
}
''', ' '.join(map(str, primes)) + ' \n')

run('exit_code', '''fn main() {
    print("bye\\n");
    exit(3);
}
''', 'bye\n', header='// expect: exit 3')

run('string_escapes', '''fn main() {
    print("tab\\there \\"quoted\\" back\\\\slash \\u{e9}\\n");
}
''', 'tab\there "quoted" back\\slash é\n')

run('nul_byte', '''fn main() {
    print("a\\u{0}b\\u{7f}\\n");
}
''', b'a\x00b\x7f\n')

run('discard', '''fn noisy(value: i64): i64 {
    print("noisy ");
    return value;
}

fn main() {
    _ = noisy(1);
    _ = add(1, 2);
    print("\\n");
}
''', 'noisy \n')

run('bool_vars', '''fn main() {
    let bigger: bool = gt(3, 2);
    var flipped: bool = bigger;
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

run('nested_blocks', '''fn main() {
    var outer: i64 = 0;
    var row: i64 = 0;
    while lt(row, 3) {
        var column: i64 = 0;
        while lt(column, 3) {
            if eq(row, column) {
                let diagonal: i64 = mul(row, 10);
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
fn main() {
    // print a number
    print_i64(7); // trailing comment
    print("\\n");
}
''', '7\n')

run('extremes', '''fn main() {
    print_i64(9223372036854775807);
    print(" ");
    print_i64(0x7fffffffffffffff);
    print(" ");
    print_i64(sub(neg(9223372036854775807), 1));
    print("\\n");
}
''', f'{MAX} {MAX} {-MAX-1}\n')

run('power_of_two', '''fn power_of_two(exponent: i64): i64 {
    var result: i64 = 1;
    var done: i64 = 0;
    while lt(done, exponent) {
        result = mul(result, 2);
        done = add(done, 1);
    }
    return result;
}

fn main() {
    print_i64(power_of_two(62));
    print("\\n");
}
''', f'{2**62}\n')

run('void_return', '''fn maybe(flag: bool) {
    if flag {
        print("early\\n");
        return;
    }
    print("late\\n");
}

fn main() {
    maybe(true);
    maybe(false);
}
''', 'early\nlate\n')

# ---------------- trap ----------------
trap('add_overflow', 'overflow', '''fn main() {
    print("before\\n");
    print_i64(add(9223372036854775807, 1));
}
''', 'before\n')

trap('sub_overflow', 'overflow', '''fn main() {
    print_i64(sub(neg(9223372036854775807), 2));
}
''')

trap('mul_overflow', 'overflow', '''fn main() {
    print_i64(mul(4611686018427387904, 2));
}
''')

trap('neg_min', 'overflow', '''fn main() {
    print_i64(neg(sub(neg(9223372036854775807), 1)));
}
''')

trap('div_by_zero', 'divide_by_zero', '''fn main() {
    print_i64(div_trunc(1, 0));
}
''')

trap('mod_by_zero', 'divide_by_zero', '''fn main() {
    print_i64(mod(5, 0));
}
''')

trap('div_min_by_minus_one', 'overflow', '''fn main() {
    print_i64(div_floor(sub(neg(9223372036854775807), 1), neg(1)));
}
''')

trap('exit_too_big', 'exit_range', '''fn main() {
    exit(256);
}
''')

trap('exit_negative', 'exit_range', '''fn main() {
    exit(neg(1));
}
''')

trap('factorial_overflow', 'overflow', '''fn main() {
    var running: i64 = 1;
    var factor: i64 = 1;
    while true {
        running = mul(running, factor);
        print_i64(running);
        print("\\n");
        factor = add(factor, 1);
    }
}
''', ''.join(f'{math.factorial(k)}\n' for k in range(1, 21)))

# ---------------- fail ----------------
fail('ascii_plus', 'ascii_operator', 3, '''fn main() {
    print_i64(1 + 2);
}
''')
fail('ascii_eqeq', 'ascii_operator', 3, '''fn main() {
    if 1 == 2 {
        print("no\\n");
    }
}
''')
fail('ascii_at', 'ascii_operator', 3, '''fn main() {
    print_i64(@);
}
''')
fail('non_ascii_name', 'illegal_character', 3, '''fn main() {
    let café: i64 = 1;
    print_i64(café);
}
''')
fail('non_ascii_in_string', 'bad_string', 3, '''fn main() {
    print("café\\n");
}
''')
fail('tab_indent', 'bad_whitespace', 3, '''fn main() {
\tprint("x\\n");
}
''')
fail('trailing_space', 'bad_whitespace', 3, 'fn main() {\n    print("x\\n"); \n}\n')
w('fail', 'no_final_newline', None, raw=b'// expect: error bad_whitespace 4\nfn main() {\n    print("x\\n");\n}')
fail('carriage_return', 'bad_whitespace', 2, 'fn main() {\r\n    print("x\\n");\n}\n')
fail('leading_zero', 'bad_number', 3, '''fn main() {
    print_i64(010);
}
''')
fail('uppercase_hex', 'bad_number', 3, '''fn main() {
    print_i64(0xFF);
}
''')
fail('number_then_letter', 'bad_number', 3, '''fn main() {
    print_i64(12ab);
}
''')
fail('uppercase_name', 'bad_identifier', 3, '''fn main() {
    let Count: i64 = 1;
    print_i64(Count);
}
''')
fail('one_letter_name', 'bad_identifier', 4, '''fn main() {
    let left: i64 = 1;
    let b: i64 = left;
    print_i64(b);
}
''')
fail('double_underscore', 'bad_identifier', 3, '''fn main() {
    let aa__bb: i64 = 1;
    print_i64(aa__bb);
}
''')
fail('trailing_underscore', 'bad_identifier', 3, '''fn main() {
    let aa_: i64 = 1;
    print_i64(aa_);
}
''')
fail('name_too_long', 'bad_identifier', 3, '''fn main() {
    let %s: i64 = 1;
    print_i64(1);
}
''' % ('a' * 32))
fail('bad_escape', 'bad_string', 3, '''fn main() {
    print("bad \\q");
}
''')
fail('string_not_nfc', 'bad_string', 3, '''fn main() {
    print("e\\u{301}");
}
''')
fail('escaped_ascii', 'bad_string', 3, '''fn main() {
    print("\\u{61}");
}
''')
fail('missing_semicolon', 'syntax_error', 4, '''fn main() {
    print_i64(1)
}
''')
fail('float_literal', 'type_mismatch', '3:21', '''fn main() {
    let half: i64 = 1.5;
    print_i64(half);
}
''')
fail('keyword_as_name', 'syntax_error', 3, '''fn main() {
    let while: i64 = 1;
}
''')
fail('if_without_braces', 'syntax_error', 3, '''fn main() {
    if true print("x\\n");
}
''')
fail('literal_too_big', 'literal_range', '3:15', '''fn main() {
    print_i64(9223372036854775808);
}
''')
fail('unknown_type', 'unknown_type', 3, '''fn main() {
    let amount: whole = 1;
    print_i64(amount);
}
''')
fail('str_type', 'unknown_type', 3, '''fn main() {
    let message: str = "x";
    print(message);
}
''')
fail('reserved_function', 'reserved_name', 2, '''fn add(first: i64, second: i64): i64 {
    return sub(first, neg(second));
}

fn main() {
}
''')
fail('reserved_local', 'reserved_name', 3, '''fn main() {
    let print: i64 = 1;
}
''')
fail('duplicate_function', 'duplicate_function', 6, '''fn helper() {
    print("a\\n");
}

fn helper() {
    print("b\\n");
}

fn main() {
    helper();
}
''')
fail('shadow_param', 'shadowing', 3, '''fn show(count: i64) {
    let count: i64 = 2;
    print_i64(count);
}

fn main() {
    show(1);
}
''')
fail('shadow_sibling_blocks', 'shadowing', 8, '''fn main() {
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
fail('shadow_function_name', 'shadowing', 8, '''fn helper(): i64 {
    return 1;
}

fn main() {
    print_i64(helper());
    let helper: i64 = 2;
    print_i64(helper);
}
''')
fail('unknown_variable', 'unknown_name', 3, '''fn main() {
    print_i64(missing);
}
''')
fail('unknown_function', 'unknown_name', 3, '''fn main() {
    missing();
}
''')
fail('out_of_scope', 'unknown_name', 7, '''fn main() {
    if true {
        let inner: i64 = 1;
        print_i64(inner);
    }
    print_i64(inner);
}
''')
fail('use_before_declaration', 'unknown_name', 3, '''fn main() {
    print_i64(later);
    let later: i64 = 1;
    print_i64(later);
}
''')
fail('unused_local', 'unused_variable', 3, '''fn main() {
    let amount: i64 = 1;
}
''')
fail('unused_param', 'unused_variable', 2, '''fn helper(number: i64) {
    print("x\\n");
}

fn main() {
    helper(1);
}
''')
fail('assigned_not_read', 'unused_variable', 3, '''fn main() {
    var amount: i64 = 1;
    amount = 2;
}
''')
fail('var_never_assigned', 'var_never_assigned', 3, '''fn main() {
    var amount: i64 = 1;
    print_i64(amount);
}
''')
fail('assign_to_let', 'not_assignable', 5, '''fn main() {
    let amount: i64 = 1;
    print_i64(amount);
    amount = 2;
}
''')
fail('assign_to_param', 'not_assignable', 3, '''fn helper(number: i64) {
    number = 2;
    print_i64(number);
}

fn main() {
    helper(1);
}
''')
fail('wrong_arity', 'wrong_arity', 3, '''fn main() {
    print_i64(add(1));
}
''')
fail('bool_to_add', 'type_mismatch', 3, '''fn main() {
    print_i64(add(true, 1));
}
''')
fail('int_condition', 'type_mismatch', 3, '''fn main() {
    if 1 {
        print("x\\n");
    }
}
''')
fail('string_as_number', 'type_mismatch', 3, '''fn main() {
    print_i64("hi");
}
''')
fail('let_type_mismatch', 'type_mismatch', 3, '''fn main() {
    let flag: bool = 1;
    print_bool(flag);
}
''')
fail('return_wrong_type', 'type_mismatch', 3, '''fn value(): i64 {
    return true;
}

fn main() {
    print_i64(value());
}
''')
fail('bare_return_in_value_fn', 'type_mismatch', 3, '''fn value(): i64 {
    return;
}

fn main() {
    print_i64(value());
}
''')
fail('void_initializer', 'void_value', 3, '''fn main() {
    let amount: i64 = print("x");
    print_i64(amount);
}
''')
fail('discard_void', 'void_value', 3, '''fn main() {
    _ = print("x");
}
''')
fail('exit_as_value', 'void_value', 3, '''fn main() {
    let code: i64 = exit(0);
    print_i64(code);
}
''')
fail('unused_result', 'unused_result', 3, '''fn main() {
    add(1, 2);
}
''')
fail('unreachable_after_return', 'unreachable_code', 4, '''fn main() {
    return;
    print("never\\n");
}
''')
fail('unreachable_after_if_else', 'unreachable_code', 8, '''fn pick(flag: bool): i64 {
    if flag {
        return 1;
    } else {
        return 2;
    }
    return 3;
}

fn main() {
    print_i64(pick(true));
}
''')
fail('missing_return', 'missing_return', 7, '''fn pick(flag: bool): i64 {
    if flag {
        return 1;
    }
    print("none\\n");
}

fn main() {
    print_i64(pick(true));
}
''')
fail('missing_main', 'missing_main', 4, '''fn helper() {
    print("x\\n");
}
''')
fail('main_with_result', 'bad_main', 2, '''fn main(): i64 {
    return 0;
}
''')
fail('self_recursion', 'recursion', 3, '''fn forever(number: i64): i64 {
    return forever(number);
}

fn main() {
    print_i64(forever(1));
}
''')
fail('mutual_recursion', 'recursion', 8, '''fn main() {
    print_i64(ping(3));
}

fn ping(number: i64): i64 {
    if gt(number, 0) {
        return pong(sub(number, 1));
    }
    return 0;
}

fn pong(number: i64): i64 {
    return ping(number);
}
''')
w('fail', 'not_utf8', None, raw=b'// expect: error not_utf8 1\nfn main() {\n    // \xff\n}\n')
w('fail', 'not_nfc', None, raw='// expect: error not_nfc 1\nfn main() {\n    // é\n}\n'.encode('utf-8'))
print('ok')

# ---- added after the first OCaml/Rust comparison: error order inside one statement ----
fail('void_before_bad_argument', 'void_value', '3:23', '''fn main() {
    let amount: i64 = print(missing);
    print_i64(amount);
}
''')
fail('unused_result_before_bad_argument', 'unused_result', '3:5', '''fn main() {
    add(missing, 1);
}
''')
fail('initializer_type_before_argument_type', 'type_mismatch', '3:26', '''fn main() {
    let flag: bool = add(true, 1);
    print_bool(flag);
}
''')
fail('function_as_value', 'unknown_name', '7:9', '''fn helper(): i64 {
    return 1;
}

fn main() {
    _ = helper;
}
''')
fail('assign_to_function', 'not_assignable', '3:5', '''fn main() {
    helper = 1;
}

fn helper() {
}
''')
fail('unknown_type_in_later_signature', 'unknown_type', '2:14', '''fn helper(): numeric {
    return 1;
}

fn main() {
    print_i64(helper());
}
''')
run('trigraph_and_uncalled_function', '''fn main() {
    print("??= ??/ ??(\\n");
}

fn never_called() {
    print("x\\n");
}
''', '??= ??/ ??(\n')
run('self_comparison', '''fn main() {
    let number: i64 = 4;
    print_bool(eq(number, number));
    print_bool(lt(number, number));
    print("\\n");
}
''', 'truefalse\n')
run('while_call_condition', '''fn below(number: i64, limit: i64): bool {
    print("?");
    return lt(number, limit);
}

fn main() {
    var index: i64 = 0;
    while below(index, 3) {
        index = add(index, 1);
    }
    print_i64(index);
    print("\\n");
}
''', '????3\n')
print('ok, with additions')
fail('unknown_result_type_as_statement', 'unused_result', '3:5', '''fn main() {
    later();
}

fn later(): xyz {
    return 1;
}
''')
fail('string_to_unknown_param_type', 'type_mismatch', '3:11', '''fn main() {
    later("hi");
}

fn later(number: xyz) {
    _ = number;
}
''')
fail('void_to_unknown_param_type', 'void_value', '3:11', '''fn main() {
    later(print("x"));
}

fn later(number: xyz) {
    _ = number;
}
''')

# ---- one test per message situation (MESSAGES.md) ----
M = 'fn main() {\n%s\n}\n'
def body(*lines): return M % '\n'.join('    ' + l for l in lines)

fail('syn_code_outside_function', 'syntax_error', '2:1', 'print("hi\\n");\n')
fail('syn_keyword_as_function_name', 'syntax_error', '2:4', 'fn while() {\n}\n')
fail('syn_missing_parens', 'syntax_error', '2:9', 'fn main {\n}\n')
fail('syn_param_first', 'syntax_error', '2:9', 'fn show(5) {\n}\n\nfn main() {\n}\n')
fail('syn_param_missing_colon', 'syntax_error', '2:16', 'fn show(number i64) {\n}\n\nfn main() {\n}\n')
fail('syn_param_missing_comma', 'syntax_error', '2:21', 'fn show(number: i64 flag: bool) {\n}\n\nfn main() {\n}\n')
fail('syn_param_after_comma', 'syntax_error', '2:20', 'fn show(left: i64, ) {\n}\n\nfn main() {\n}\n')
fail('syn_missing_type', 'syntax_error', '3:17', body('let amount: = 1;'))
fail('syn_missing_body', 'syntax_error', '2:11', 'fn main() print("x");\n')
fail('syn_missing_body_after_type', 'syntax_error', '2:17', 'fn value(): i64 return 1;\n')
fail('syn_unclosed_block', 'syntax_error', '3', 'fn main() {\n    print("x\\n");\n')
fail('syn_fn_inside_block', 'syntax_error', '5:1', 'fn main() {\n    print("x\\n");\n\nfn helper() {\n}\n')
fail('syn_number_as_statement', 'syntax_error', '3:5', body('42;'))
fail('syn_call_without_parens', 'syntax_error', '3:11', body('print "hi\\n";'))
fail('syn_let_without_name', 'syntax_error', '3:9', body('let = 1;'))
fail('syn_let_without_type', 'syntax_error', '3:15', body('let count = 1;'))
fail('syn_let_without_value', 'syntax_error', '3:19', body('let count: i64;'))
fail('syn_discard_without_equals', 'syntax_error', '3:7', body('_ add(1, 2);'))
fail('syn_condition_in_parens', 'syntax_error', '3:8', 'fn main() {\n    if (true) {\n    }\n}\n')
fail('syn_empty_argument', 'syntax_error', '3:15', body('print_i64(,);'))
fail('syn_missing_argument_comma', 'syntax_error', '3:17', body('print_i64(1 2);'))
fail('syn_while_without_braces', 'syntax_error', '3:16', body('while true print("x");'))
fail('syn_else_without_braces', 'syntax_error', '4:12', 'fn main() {\n    if true {\n    } else print("x");\n}\n')
fail('syn_return_then_brace', 'syntax_error', '4:1', 'fn main() {\n    return\n}\n')

for name, ch in [('minus', '-'), ('star', '*'), ('slash', '/'), ('percent', '%'), ('less', '<'),
                 ('greater', '>'), ('bang', '!'), ('ampersand', '&'), ('bar', '|'), ('caret', '^'), ('dollar', '$')]:
    fail('ascii_' + name, 'ascii_operator', '3:17', body('print_i64(5 %s 3);' % ch))
fail('ascii_single_quote', 'ascii_operator', '3:11', body("print('hi');"))
fail('ascii_hash_comment', 'ascii_operator', '2:1', '# hello\nfn main() {\n}\n')
fail('control_character', 'illegal_character', '3:5', 'fn main() {\n    \x07\n}\n')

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
fail('reserved_parameter', 'reserved_name', '2:9', 'fn show(print: i64) {\n    print_i64(print);\n}\n\nfn main() {\n    show(1);\n}\n')
fail('print_a_number', 'type_mismatch', '3:11', body('print(42);'))
fail('string_as_value', 'type_mismatch', '3:24', body('let message: i64 = "x";'))
fail('assign_wrong_type', 'type_mismatch', '4:13', body('var count: i64 = 0;', 'count = true;', 'print_i64(count);'))
fail('return_value_from_void', 'type_mismatch', '3:5', 'fn helper() {\n    return 1;\n}\n\nfn main() {\n    helper();\n}\n')
fail('main_with_parameters', 'bad_main', '2:4', 'fn main(left: i64) {\n    _ = left;\n}\n')
fail('arity_user_function', 'wrong_arity', '7:15', 'fn area(width: i64, height: i64): i64 {\n    return mul(width, height);\n}\n\nfn main() {\n    print_i64(area(3));\n}\n')
w('fail', 'empty_program', None, raw=b'// expect: error missing_main 1\n')
print('ok, with message tests')
fail('name_mixed_case', 'bad_identifier', '3:9', body('let abC: i64 = 1;'))
fail('number_into_uppercase', 'bad_number', '3:15', body('print_i64(12AB);'))
fail('own_declaration', 'unknown_name', '3:23', body('let amount: i64 = amount;'))
fail('string_backslash_at_end', 'bad_string', '3:11', 'fn main() {\n    print("x\\\n}\n')
fail('foreign_for_loop', 'syntax_error', '3:21', body('for index in 10 {', '}'))
fail('foreign_const', 'syntax_error', '3:5', body('const limit: i64 = 10;'))
fail('foreign_type_first', 'syntax_error', '3:5', body('int count = 0;'))
fail('foreign_elif', 'syntax_error', '5:5', 'fn main() {\n    if true {\n        print("a\\n");\n    elif false {\n    }\n}\n')
fail('foreign_def', 'syntax_error', '2:1', 'def main():\n    print("hi\\n")\n')
fail('foreign_switch', 'syntax_error', '3:5', body('switch count {', '}'))
fail('backslash_then_tab', 'bad_string', '3:11', body('print("a\\\tb");'))
fail('foreign_for_with_parens', 'syntax_error', '3:9', body('for (count in items) {', '}'))
fail('reserved_future_word', 'reserved_name', '3:9', body('let repeat: i64 = 1;', 'print_i64(repeat);'))
fail('loop_counter_never_changes', 'var_never_assigned', '4:9', body('var total: i64 = 0;', 'var index: i64 = 1;', 'while le(index, 10) {', '    total = add(total, index);', '}', 'print_i64(total);'))
