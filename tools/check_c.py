"""The emitted-C checker (SPEC.md section 15.2).

    python3 -I tools/check_c.py FILE.c

Reads C written by a MotL compiler and rejects anything outside the allowed
subset. It works on tokens, not a full parse: the allowed subset is small
and regular enough that local patterns decide every rule. Exit status 0
means the file is accepted; 1 prints the first rejection in the driver's
error format (MESSAGES.md, `emitted_c_rejected`).
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import messages  # noqa: E402

INT_TYPES = {'int8_t', 'int16_t', 'int32_t', 'int64_t', 'uint8_t', 'uint16_t', 'uint32_t', 'uint64_t'}
BASE_TYPES = INT_TYPES | {'void', 'bool', 'float', 'double'}
# The runtime's types: motl_rt.h's, then motl_audio.h's (SPEC.md section 14.3).
RUNTIME_TYPES = {'motl_file', 'motl_file_table', 'motl_listener', 'motl_conn', 'motl_region', 'motl_queue', 'motl_table', 'motl_task',
                 'motl_audio', 'motl_midi', 'motl_midi_message'}
# The headers emitted C may include (SPEC.md section 15.2).
INCLUDES = ('#include "motl_rt.h"', '#include "motl_audio.h"')
BANNED_WORDS = {
    'goto': 'no_goto', 'union': 'no_union', 'sizeof': 'no_sizeof', 'volatile': 'no_volatile',
    'register': 'no_register', 'extern': 'no_extern', 'asm': 'no_asm', '__asm__': 'no_asm',
    'alloca': 'no_alloca', 'for': 'loops_are_while_1', 'do': 'loops_are_while_1', 'enum': 'no_c_enum',
    'short': 'fixed_width_types', 'long': 'fixed_width_types', 'signed': 'fixed_width_types',
    'unsigned': 'fixed_width_types', '_Alignas': 'no_alignment', 'auto': 'no_auto', 'restrict': 'no_restrict',
    '_Bool': 'fixed_width_types', '_Complex': 'no_complex', '_Generic': 'no_generic', 'setjmp': 'no_setjmp',
    'longjmp': 'no_setjmp',
}
# C library type names. MotL names may end in _t too (v_my_t), so only these are refused.
LIBC_TYPES = {'size_t', 'ssize_t', 'ptrdiff_t', 'wchar_t', 'off_t', 'pid_t', 'time_t', 'clock_t', 'FILE', 'va_list',
              'jmp_buf', 'sig_atomic_t', 'max_align_t', 'intptr_t', 'uintptr_t', 'intmax_t', 'uintmax_t'}
STDINT_MACROS = {'INT8_C', 'INT16_C', 'INT32_C', 'INT64_C', 'UINT8_C', 'UINT16_C', 'UINT32_C', 'UINT64_C'}
KEYWORDS_BEFORE_PAREN = {'if', 'while', 'switch', 'return'}
STATEMENT_KEYWORDS = {'if', 'else', 'while', 'break', 'continue', 'return', 'switch', 'case', 'default', 'static',
                      'const', 'struct', 'typedef', 'inline', 'int', 'char'}

TOKEN = re.compile(r'''
    (?P<ws>[ \t\n]+)
  | (?P<comment>/\*.*?\*/|//[^\n]*)
  | (?P<string>"(?:[^"\\\n]|\\.)*")
  | (?P<char>'(?:[^'\\\n]|\\.)+')
  | (?P<number>(?:0[xX][0-9a-fA-F.pP+-]+|[0-9]+(?:\.[0-9]*)?(?:[eE][+-]?[0-9]+)?|\.[0-9]+(?:[eE][+-]?[0-9]+)?)[uUlLfF]*)
  | (?P<ident>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<punct>->|\+\+|--|<<=|>>=|<<|>>|<=|>=|==|!=|&&|\|\||[-+*/%&|^]=|\.\.\.|[{}()\[\];,.:?~!<>=+\-*/%&|^#])
''', re.X | re.S)


# The runtime functions that take an element's size, and which argument it
# is, counting from 0 (SPEC.md sections 9.6, 9.7, 14.2 and 15.2).
SIZE_ARGUMENT = {'motl_region_take': 2, 'motl_queue_create': 1, 'motl_table_create': 1, 'motl_list_add': 5}


def element_size(toks, i):
    """Whether the `sizeof` at toks[i] is one allowed: `sizeof(TYPE)` as the
    third argument of `motl_region_take` or the second of
    `motl_queue_create`, where TYPE is a type's name (SPEC.md section
    15.2)."""
    def text(k):
        return toks[k].text if 0 <= k < len(toks) else None
    if text(i + 1) != '(':
        return False
    # the type: a name, or `struct` and a name, then `)` and `,`
    k = i + 2
    if text(k) == 'struct':
        k += 1
    if k >= len(toks) or toks[k].kind != 'ident' or text(k + 1) != ')' or text(k + 2) != ',':
        return False
    # the call it is an argument of, and that it is the size argument
    depth, commas, j = 0, 0, i - 1
    while j >= 0:
        if text(j) == ')':
            depth += 1
        elif text(j) == '(':
            if depth == 0:
                break
            depth -= 1
        elif text(j) == ',' and depth == 0:
            commas += 1
        j -= 1
    return j > 0 and SIZE_ARGUMENT.get(text(j - 1)) == commas


def task_functions(toks):
    """The names of the functions shaped as a `together` task (SPEC.md
    section 15.2): `static void NAME(void *P)`, declared or defined at file
    scope."""
    names = set()
    for i in range(len(toks) - 7):
        seq = [toks[i + k].text for k in range(8)]
        if seq[0:2] == ['static', 'void'] and toks[i + 2].kind == 'ident' and seq[3:6] == ['(', 'void', '*'] \
                and toks[i + 6].kind == 'ident' and seq[7] == ')':
            names.add(seq[2])
    return names


def task_list(toks, i, tasks):
    """At `motl_task` toks[i]: the only declaration allowed with that type,
    `motl_task NAME[N] = { { TASK, &ARGS }, ... };` with N entries, each
    TASK a task function. Returns the indexes of the TASK names, or None."""
    def text(k):
        return toks[k].text if k < len(toks) else None
    if not (i + 6 < len(toks) and toks[i + 1].kind == 'ident' and text(i + 2) == '[' and toks[i + 3].kind == 'number'
            and text(i + 4) == ']' and text(i + 5) == '=' and text(i + 6) == '{'):
        return None
    refs, k = [], i + 7
    while True:
        if not (text(k) == '{' and text(k + 1) in tasks and text(k + 2) == ',' and text(k + 3) == '&'
                and k + 4 < len(toks) and toks[k + 4].kind == 'ident' and text(k + 5) == '}'):
            return None
        refs.append(k + 1)
        k += 6
        if text(k) == ',':
            k += 1
        elif text(k) == '}' and text(k + 1) == ';':
            break
        else:
            return None
    return refs if toks[i + 3].text == str(len(refs)) else None


def function_pointer(toks, i):
    """Whether toks[i] starts `(*NAME)(`: a function pointer's type, or a
    call through one."""
    seq = [toks[k] if k < len(toks) else None for k in range(i, i + 5)]
    return None not in seq and [t.text for t in seq] == ['(', '*', seq[2].text, ')', '('] and seq[2].kind == 'ident'


class Reject(Exception):
    def __init__(self, rule, tok):
        Exception.__init__(self, rule)
        self.rule = rule
        self.tok = tok


class Tok:
    __slots__ = ('kind', 'text', 'line', 'col')

    def __init__(self, kind, text, line, col):
        self.kind, self.text, self.line, self.col = kind, text, line, col


def tokenize(src):
    """Tokens, skipping comments and the allowed preprocessor lines."""
    toks = []
    lines = src.split('\n')
    for i, line in enumerate(lines, 1):
        stripped = line.lstrip()
        if stripped.startswith('#'):
            if stripped in INCLUDES or re.fullmatch(r'#line [1-9][0-9]* "(?:[^"\\]|\\.)*"', stripped):
                lines[i - 1] = ''
            else:
                raise Reject('preprocessor', Tok('punct', stripped, i, len(line) - len(stripped) + 1))
    text = '\n'.join(lines)
    pos, line, line_start = 0, 1, 0
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m:
            raise Reject('unknown_token', Tok('punct', text[pos], line, pos - line_start + 1))
        kind = m.lastgroup
        value = m.group()
        if kind not in ('ws', 'comment'):
            toks.append(Tok(kind, value, line, pos - line_start + 1))
        nl = value.count('\n')
        if nl:
            line += nl
            line_start = pos + value.rindex('\n') + 1
        pos = m.end()
    return toks


def check(src):
    toks = tokenize(src)
    struct_tags = set()
    typedef_names = set()
    # First pass: struct tags and typedef names, so they count as types.
    for i, t in enumerate(toks):
        if t.text == 'struct' and i + 1 < len(toks) and toks[i + 1].kind == 'ident':
            struct_tags.add(toks[i + 1].text)
        if t.text == 'typedef':
            if i + 1 >= len(toks) or toks[i + 1].text != 'struct':
                raise Reject('typedef_struct_only', t)
            depth, j = 0, i + 1
            while j < len(toks):
                if toks[j].text == '{':
                    depth += 1
                elif toks[j].text == '}':
                    depth -= 1
                elif toks[j].text == ';' and depth == 0:
                    break
                j += 1
            if j - 1 > i and toks[j - 1].kind == 'ident':
                typedef_names.add(toks[j - 1].text)
    types = BASE_TYPES | RUNTIME_TYPES | typedef_names
    # The functions of the file: names followed by `(` at file scope after a
    # type. A function's name is only ever called, except a task function's
    # in a `motl_task` list (SPEC.md section 15.2).
    functions = set()
    depth = 0
    for i, t in enumerate(toks):
        if t.text in ('{', '('):
            depth += 1
        elif t.text in ('}', ')'):
            depth -= 1
        elif depth == 0 and t.kind == 'ident' and i + 1 < len(toks) and toks[i + 1].text == '(' and i >= 1 \
                and (toks[i - 1].text in types or toks[i - 1].text == '*' or toks[i - 2].text == 'struct'):
            functions.add(t.text)
    tasks = task_functions(toks)
    task_refs = set()

    def is_type(t):
        return t.kind == 'ident' and (t.text in types or t.text in struct_tags)

    # Bracket stack entries: (kind, token) where kind is 'call', 'group', 'params',
    # 'block', 'init', 'index', 'struct_body'.
    stack = []
    fn_depth = 0  # brace depth inside function bodies
    in_main = False
    switch_stack = []  # brace depths of open switch bodies, with whether default was seen
    prev = None
    last_closed = None
    last_closed_switch = False
    opener_prev = {}
    cast_like = False
    for i, t in enumerate(toks):
        nxt = toks[i + 1] if i + 1 < len(toks) else None
        top = stack[-1][0] if stack else None
        x = t.text
        if t.kind == 'ident':
            if function_pointer(toks, i + 1):
                raise Reject('no_function_pointers', nxt)
            if x in BANNED_WORDS and not (x == 'sizeof' and element_size(toks, i)):
                raise Reject(BANNED_WORDS[x], t)
            if x == 'motl_task':
                refs = task_list(toks, i, tasks) if fn_depth > 0 else None
                if refs is None:
                    raise Reject('task_list_only', t)
                task_refs.update(refs)
            if (x in functions or x.startswith('motl_') and x not in RUNTIME_TYPES) and not (nxt and nxt.text == '(') \
                    and i not in task_refs:
                raise Reject('functions_called_only', t)
            if x.startswith('__builtin') or x.startswith('__'):
                raise Reject('no_builtins', t)
            if x in LIBC_TYPES or re.fullmatch(r'u?int(?:_least|_fast)?[0-9]+_t|u?int(?:max|ptr)_t', x) and x not in INT_TYPES:
                raise Reject('fixed_width_types', t)
            if x == 'int':
                ok = (nxt and nxt.text == 'main' and fn_depth == 0) or \
                    (in_main and stack and stack[-1][0] == 'params')
                if not ok:
                    raise Reject('int_only_in_main', t)
            if x == 'char':
                # const char *const NAMES[] at file scope, or char **argv in main.
                ok = (prev and prev.text == 'const' and fn_depth == 0 and not stack) or \
                    (in_main and stack and stack[-1][0] == 'params')
                if not ok:
                    raise Reject('char_only_for_names', t)
            if x == 'static' and fn_depth > 0:
                raise Reject('no_static_locals', t)
            if x == 'while':
                if not (nxt and nxt.text == '(' and i + 3 < len(toks) and toks[i + 2].text == '1' and toks[i + 3].text == ')'):
                    raise Reject('loops_are_while_1', t)
            if x == 'main' and nxt and nxt.text == '(' and prev and prev.text == 'int' and fn_depth == 0:
                in_main = True
            if nxt and nxt.text == '(' and x not in KEYWORDS_BEFORE_PAREN and x != 'main':
                if not (x.startswith('m_') or x.startswith('t_') or x.startswith('motl_') or x in STDINT_MACROS
                        or x == 'sizeof'):
                    raise Reject('calls_to_motl_only', t)
            if nxt and nxt.text == ':' and prev and prev.text in (';', '{', '}') and x not in ('default',):
                raise Reject('no_labels', t)
            if x == 'default':
                if not switch_stack:
                    raise Reject('switch_default_traps', t)
                seq = [toks[k].text for k in range(i + 1, min(i + 6, len(toks)))]
                if seq[:5] != [':', 'motl_trap_internal', '(', ')', ';']:
                    raise Reject('switch_default_traps', t)
                switch_stack[-1][1] = True
            if x == 'case' and switch_stack and switch_stack[-1][1]:
                raise Reject('switch_default_traps', t)
        elif t.kind == 'string':
            in_call = any(k == 'call' for k, _ in stack[-1:])
            in_names = top == 'init' and fn_depth == 0
            if not (in_call or in_names):
                raise Reject('strings_as_arguments', t)
        elif t.kind == 'char':
            raise Reject('no_char_literals', t)
        elif t.kind == 'punct':
            if x in ('++', '--'):
                raise Reject('no_increment', t)
            if len(x) >= 2 and x.endswith('=') and x not in ('==', '!=', '<=', '>='):
                raise Reject('no_compound_assignment', t)
            if x == '?':
                raise Reject('no_conditional_operator', t)
            if x == '...':
                raise Reject('no_varargs', t)
            if x == ',':
                if top not in ('call', 'params', 'init'):
                    raise Reject('no_comma_operator', t)
            if x == '(':
                if function_pointer(toks, i):
                    raise Reject('no_function_pointers', t)
                if prev and prev.kind == 'ident' and prev.text not in KEYWORDS_BEFORE_PAREN:
                    declares = i >= 2 and (is_type(toks[i - 2]) or toks[i - 2].text in ('*', 'int'))
                    kind = 'params' if declares and fn_depth == 0 else 'call'
                    if fn_depth > 0 and i >= 2 and is_type(toks[i - 2]):
                        raise Reject('no_nested_functions', t)
                    cast_like = False
                else:
                    kind = 'group'
                    cast_like = False
                    # A cast to a pointer type: ( type [const] * ... ) followed by an operand.
                    j = i + 1
                    if j < len(toks) and (is_type(toks[j]) or toks[j].text in ('struct', 'const')):
                        k = j
                        while k < len(toks) and toks[k].text not in (')',) and (is_type(toks[k]) or toks[k].text in ('struct', 'const', '*') or (toks[k - 1].text == 'struct')):
                            k += 1
                        if k < len(toks) and toks[k].text == ')':
                            cast_like = True
                        if k < len(toks) and toks[k].text == ')' and any(toks[m].text == '*' for m in range(j, k)):
                            after = toks[k + 1] if k + 1 < len(toks) else None
                            if after and (after.kind in ('ident', 'number', 'string') or after.text in ('(', '&', '*', '-', '!', '~')):
                                raise Reject('no_pointer_casts', toks[j])
                if kind == 'group' and cast_like:
                    kind = 'cast'
                opener_prev[id(t)] = prev.text if prev else None
                stack.append((kind, t))
            elif x == ')':
                if not stack or stack[-1][1].text != '(':
                    raise Reject('unbalanced', t)
                kind, opener = stack.pop()
                last_closed = kind
                last_closed_switch = kind == 'group' and opener_prev.get(id(opener)) == 'switch'
            elif x == '[':
                # A declarator's size must be an integer literal: TYPE name [ N ].
                if i >= 2 and prev.kind == 'ident' and (is_type(toks[i - 2]) or toks[i - 2].text in ('*', 'const')):
                    size = toks[i + 1] if i + 1 < len(toks) else None
                    if not (size and size.kind == 'number' and re.fullmatch(r'[0-9]+[uU]?', size.text) and toks[i + 2].text == ']'):
                        if not (size and size.text == ']' and fn_depth == 0):
                            raise Reject('fixed_size_arrays', t)
                stack.append(('index', t))
            elif x == ']':
                if not stack or stack[-1][1].text != '[':
                    raise Reject('unbalanced', t)
                stack.pop()
            elif x == '{':
                if prev and prev.text == '=':
                    kind = 'init'
                elif top == 'init' and prev and prev.text in ('{', ','):
                    kind = 'init'
                elif prev and (prev.text == 'struct' or (prev.kind == 'ident' and i >= 2 and toks[i - 2].text == 'struct')):
                    kind = 'struct_body'
                elif prev and prev.text == ')' and last_closed == 'cast':
                    kind = 'init'  # a compound literal: (struct name){ ... }
                else:
                    kind = 'block'
                if kind == 'block':
                    fn_depth += 1
                    if last_closed_switch and prev and prev.text == ')':
                        switch_stack.append([fn_depth, False])
                stack.append((kind, t))
            elif x == '}':
                if not stack or stack[-1][1].text != '{':
                    raise Reject('unbalanced', t)
                kind, _ = stack.pop()
                if kind == 'block':
                    if switch_stack and switch_stack[-1][0] == fn_depth:
                        if not switch_stack[-1][1]:
                            raise Reject('switch_default_traps', t)
                        switch_stack.pop()
                    fn_depth -= 1
                    if fn_depth == 0:
                        in_main = False
        prev = t
    if stack:
        raise Reject('unbalanced', stack[-1][1])


def main(argv):
    if len(argv) != 1:
        sys.stderr.write('usage: python3 -I tools/check_c.py FILE.c\n')
        return 2
    try:
        src = open(argv[0], encoding='utf-8').read()
    except (OSError, UnicodeDecodeError) as e:
        sys.stderr.write('check_c: %s\n' % e)
        return 2
    try:
        check(src)
    except Reject as r:
        text = r.tok.text if len(r.tok.text) <= 40 else r.tok.text[:37] + '...'
        sys.stderr.write(messages.error('emitted_c_rejected', 'emitted_c_rejected', '%d:%d' % (r.tok.line, r.tok.col),
                                        rule=r.rule, text=text))
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
