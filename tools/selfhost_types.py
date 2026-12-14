"""Type checks written in MotL (selfhost/types) against motlc: the types
written in every program and package, and the first error, as the hidden
`motlc types INPUT` (rust/src/typed.rs) prints them, byte for byte.

    python3 -I tools/selfhost_types.py              # build, compare, report
    python3 -I tools/selfhost_types.py --codes      # and the count of each key
    python3 -I tools/selfhost_types.py --seed N     # other mutated inputs
    python3 -I tools/selfhost_types.py --built-ins  # print selfhost/types/src/built_ins.motl

It builds `motlnames` (selfhost/namer) and runs `motlnames --types`, which
runs the name checks of selfhost/names and the type checks of
selfhost/types together, in the order of SPEC.md section 11.1, and prints
each type written in the program (by position, resolved, as messages show
types) or the first error.

selfhost/types is the first part of stage 3: the types written. It checks
where each type may be written and what a header says, not yet the values
of a body. So an input is compared in full when motlc's first error is a
name error, one of the keys in SLICE, a parse or package error (both print
its code with status 3), or there is none. When motlc's first error is
another type error (a value's type, a call, a mode, `otherwise`, flow,
`match`) or one of the proofs of stage 4, the MotL side can't find it yet:
the input is counted by that key, not compared.

The inputs are every file under corpus/, targets/ and selfhost/, every
package folder, the mutated copies tools/selfhost_fmt.py and
tools/selfhost_names.py make of each corpus program, and copies made to
break a type: in the slice, an array of length 0, a `sink` that isn't a
handle, a `view` handle, `fails` with a number, `recurses 0`, `main` with
a parameter, a `mutable` slice that takes no memory, a number type on a
float, an `edit` field that isn't a slice, a handle field; beyond it, an
argument of the wrong type, a missing label, a wrong mode mark, a missing
match arm, a choice with a variant no match handles, a wrong result type
and an unhandled failure.
"""
import concurrent.futures
import os
import random
import re
import subprocess
import shutil
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402
import selfhost_fmt  # noqa: E402
import selfhost_front  # noqa: E402
import selfhost_names  # noqa: E402

ROOT = motlkit.ROOT
MOTLC = selfhost_names.MOTLC
SEED = 7

# The type errors selfhost/types finds: the keys of MESSAGES.md.
SLICE = ('bad_array_size', 'bad_array_size.missing', 'slice_position.type', 'slice_position.holder',
         'handle_in_value', 'mode_mismatch.field_edit', 'number_base', 'mode_mismatch.sink_param',
         'mode_mismatch.handle_param', 'type_mismatch.fails_type', 'bad_depth', 'bad_depth.constant',
         'bad_depth.name', 'bad_depth.type', 'bad_main.parameters', 'bad_main.result', 'bad_main.fails', 'break_outside',
         'unreachable_code', 'else_not_ending', 'missing_return', 'wrong_arity', 'wrong_label',
         'wrong_label.missing', 'wrong_label.operation', 'mode_mismatch.missing', 'mode_mismatch.extra',
         'mode_mismatch.wrong', 'not_a_place.edit', 'not_a_place.sink', 'type_mismatch.argument',
         'type_mismatch.string_argument', 'type_mismatch.operands', 'type_mismatch.not_comparable',
         'type_mismatch.print_argument', 'no_type_context.queue', 'no_type_context.table',
         'type_mismatch.declaration', 'type_mismatch.assignment', 'type_mismatch.return_value',
         'type_mismatch.condition', 'type_mismatch.fail_value', 'type_mismatch.return_missing',
         'type_mismatch.return_extra', 'type_mismatch.fail_outside', 'type_mismatch.widening',
         'type_mismatch.number', 'type_mismatch.int_for_float', 'type_mismatch.float_for_int',
         'literal_range', 'type_mismatch.string', 'array_length', 'no_type_context', 'wrong_label.field',
         'mode_mismatch.field', 'mode_mismatch.field_missing', 'not_a_place.field', 'field_order',
         'missing_field', 'unhandled_error', 'unhandled_error.nested', 'unhandled_error.nested_void',
         'void_value', 'void_value.discard', 'unused_result', 'unused_result.fallible',
         'unused_result.handle', 'struct_needs_make', 'missing_arm', 'duplicate_arm',
         'type_mismatch.arm_value', 'type_mismatch.match_value', 'match_else.missing', 'match_else.enum',
         'arm_binding.no_data', 'arm_binding.several', 'arm_binding.not_choice', 'bad_conversion',
         'type_mismatch.index', 'not_indexable', 'type_mismatch.for_values', 'type_mismatch.for_range',
         'bad_else.not_fallible', 'bad_else.binding_on_optional', 'bad_else.binding_on_index',
         'not_constant', 'bad_array_size.not_inferred', 'variant_data.none', 'variant_data.missing',
         'make_not_struct', 'recursive_type', 'recursion.self', 'recursion.cycle', 'recursion.unneeded',
         'slice_position.value', 'slice_position.take', 'slice_position.make', 'slice_position.holder_copy',
         'slice_position.result')


def templates():
    """Each MESSAGES.md key with patterns for its message and help."""
    lines = open(os.path.join(ROOT, 'MESSAGES.md'), encoding='utf-8').read().split('\n')
    found, current = [], None
    for line in lines:
        head = re.match(r'^\[([a-z0-9_.]+)\]( \(name\))?$', line)
        if head:
            current = [head.group(1), None, None]
            found.append(current)
        elif current and line.startswith('M: ') and current[1] is None:
            current[1] = line[3:]
        elif current and line.startswith('H: ') and current[2] is None:
            current[2] = line[3:]

    def pattern(text):
        parts = re.split(r'\$\{[a-z_]+\}', text)
        return re.compile('.*'.join(re.escape(p) for p in parts) + r'\Z', re.S)
    return [(key, pattern(m), pattern(h)) for key, m, h in found if m is not None and h is not None]


TEMPLATES = templates()


def key_of(error):
    """The MESSAGES.md key of an error motlc printed."""
    text = error.decode('utf-8', 'replace').rstrip('\n')
    found = re.match(r'error: ([a-z_]+) at [^ ]+: (.*)\n  help: (.*)\Z', text, re.S)
    if not found:
        return '?'
    code, message, help_text = found.groups()
    for key, m, h in TEMPLATES:
        code_of = 'syntax_error' if key.startswith('syntax') else key.split('.')[0]
        if code_of == code and m.match(message) and h.match(help_text):
            return key
    return code + '.?'


def type_mutants(path, index, seed, out):
    """Copies of the program at path with a type broken, in out."""
    with open(path, 'rb') as f:
        data = f.read()
    try:
        text = data.decode('utf-8')
    except UnicodeDecodeError:
        return []
    rng = random.Random('types %d %d' % (seed, index))
    made = []

    def keep(kind, new):
        if new == text:
            return
        name = os.path.join(out, '%04d-type-%s.motl' % (index, kind))
        with open(name, 'w', encoding='utf-8', newline='') as f:
            f.write(new)
        made.append(name)

    def swap(kind, pattern, change, flags=re.M):
        found = list(re.finditer(pattern, text, flags))
        if found:
            m = rng.choice(found)
            keep(kind, text[:m.start()] + change(m) + text[m.end():])

    # in the slice
    swap('size', r'array \d[0-9_]* of', lambda m: 'array 0 of')
    swap('sink', r'view ([a-z][a-z0-9_]*): (u64|i64|u8|bool)\b', lambda m: 'sink %s: %s' % m.groups())
    swap('handle', r'(?:edit|sink) ([a-z][a-z0-9_]*): (file|region|connection|listener)\b',
         lambda m: 'view %s: %s' % m.groups())
    swap('fails', r'fails [a-z][a-z0-9_.]*', lambda m: 'fails u64')
    swap('depth', r'recurses [0-9][0-9_]*', lambda m: 'recurses 0')
    swap('main', r'^function main$', lambda m: 'function main takes view count: u64')
    swap('slice', r'\blet ([a-z][a-z0-9_]*): slice of', lambda m: 'mutable %s: slice of' % m.group(1))
    swap('number', r'^((?:public )?number [a-z][a-z0-9_]* is )[a-z0-9]+', lambda m: m.group(1) + 'f32')
    swap('break', r'^(function [a-z][a-z0-9_]*\n)', lambda m: m.group(1) + ' break;\n')
    swap('edit', r'^ ([a-z][a-z0-9_]*): (u|i|f|bool)', lambda m: ' edit %s: %s' % m.groups())
    swap('field', r'^( (?:edit )?[a-z][a-z0-9_]*): [a-z][a-z0-9_ ]*$', lambda m: m.group(1) + ': file')
    swap('unreachable', r'^( +)(return|break|continue|fail)\b([^\n]*);\n', lambda m: m.group(0) + m.group(1)
         + 'print(text: "never");\n')
    swap('leave', r'^( +)(return|break|continue|fail)\b[^\n]*;\n( +end otherwise)', lambda m: m.group(3))
    swap('return', r'^ return [^\n]*;\n(end function)', lambda m: m.group(1))
    # beyond it
    swap('argument', r'\b([a-z][a-z0-9_]*): [0-9][0-9_]*\)', lambda m: '%s: true)' % m.group(1))
    swap('label', r'\(([a-z][a-z0-9_]*): ', lambda m: '(')
    swap('mode', r'\((edit|view) ', lambda m: '(' if m.group(1) == 'edit' else '(edit ')
    swap('arm', r'^( +)when [^\n]* then\n', lambda m: '')
    swap('variant', r'^((?:public )?choice [a-z][a-z0-9_]*\n)', lambda m: m.group(1) + ' extra\n')
    swap('result', r'returns (u64|i64|u8|u32|bool|f64)\b', lambda m: 'returns ' + ('bool' if m.group(1) != 'bool'
                                                                               else 'u64'))
    handlers = list(re.finditer(r' otherwise\n(?:.*\n)*? *end otherwise\n', text))
    if handlers:
        m = rng.choice(handlers)
        keep('unhandled', text[:m.start()] + ';\n' + text[m.end():])
    return made


def compare(motlnames, path):
    """What motlc found at path, and None if motlnames agrees, else what
    differs. Found is ('table', None), ('name', CODE) or ('type', KEY)
    when compared in full, ('stopped', CODE) for a parse or package error,
    and ('beyond', KEY) when motlc's first error is outside the slice."""
    theirs = selfhost_names.run([MOTLC, 'types', path])
    if theirs[2] == 0:
        return ('table', None), differs(motlnames, path, theirs)
    if theirs[2] == 1:
        code = selfhost_names.code_of(theirs[1])
        if code in selfhost_names.CODES:
            return ('name', code), differs(motlnames, path, theirs)
        key = key_of(theirs[1])
        if key in SLICE:
            return ('type', key), differs(motlnames, path, theirs)
        return ('beyond', key), None
    found = re.match(rb'not a type error: ([a-z_]+)', theirs[0])
    code = found.group(1).decode() if found else '?'
    mine = selfhost_names.run([motlnames, '--types', path])
    if mine[2] != 3:
        return ('beyond', code), None
    return ('stopped', code), selfhost_names.differs(mine, theirs, path)


def differs(motlnames, path, theirs):
    return selfhost_names.differs(selfhost_names.run([motlnames, '--types', path]), theirs, path)


def built_ins():
    """selfhost/types/src/built_ins.motl: what each built-in takes and gives.

    One entry a built-in, each ended by `;`: its name, then `shared`, the
    group its arguments are of, how many it takes and what it gives
    (`same`, `bool` or `void`); or `fixed`, what it gives, the choice it
    fails with (or `none`), and a mode and a type for each parameter; or
    `special`. A type is one word: `slice_u8` for `slice of u8`."""
    code = open(os.path.join(ROOT, 'rust', 'src', 'builtins.rs'), encoding='utf-8').read()
    data = open(os.path.join(ROOT, 'rust', 'src', 'builtins_data.rs'), encoding='utf-8').read()
    names = re.findall(r'"([a-z0-9_]+)"', re.search(r'pub const BUILTIN_NAMES.*?\n\];', data, re.S).group(0))
    signatures = dict(re.findall(r'\("([a-z0-9_]+)", "([^"]*)"\)',
                                 re.search(r'pub const SIGNATURES.*?\n\];', data, re.S).group(0)))
    groups = {'Num': 'number', 'Int': 'integer', 'Uint': 'unsigned', 'SignedOrFloat': 'signed_or_float',
              'Float': 'float', 'Equatable': 'equatable', 'IntOrBool': 'integer_or_bool'}
    shared = {}
    for left, group, arity, result in re.findall(r'((?:"[a-z0-9_]+"\s*\|\s*)*"[a-z0-9_]+") => shared\((\w+), (\d), (\w+)\)', code):
        for name in re.findall(r'"([a-z0-9_]+)"', left):
            shared[name] = '%s %s %s' % (groups[group], arity, result.lower())
    special = set(re.findall(r'"([a-z_]+)" => Some\(Builtin::Special', code))

    def one_word(text):
        return text.strip().replace(' of ', '_').replace(' ', '_')
    entries = []
    for name in names:
        if name in shared:
            entries.append('%s shared %s' % (name, shared[name]))
            continue
        if name in special:
            entries.append('%s special' % name)
            continue
        sig = signatures.get(name, name)
        if name in ('and', 'or'):
            sig = '%s takes view left: bool, view right: bool returns bool' % name
        if name == 'not':
            sig = 'not takes view value: bool returns bool'
        found = re.match(r'[a-z0-9_]+(?: takes (.*?))?(?: returns (.*?))?(?: fails ([a-z_]+))?$', sig)
        params = []
        for part in (found.group(1) or '').split(', '):
            if part:
                mode, rest = part.split(' ', 1)
                params.append('%s %s' % (mode, one_word(rest.split(': ', 1)[1])))
        result = one_word(found.group(2)) if found.group(2) else 'void'
        fails = found.group(3) or 'none'
        entries.append(' '.join(['%s fixed %s %s' % (name, result, fails)] + params))
    text = ('// built_ins: what each built-in takes\n// and gives. tools/selfhost_types.py\n'
            '// --built-ins makes it. Do not change\n// it by hand.\n\n')
    text += ('// One entry a built-in, ended by `;`:\n'
             '// its name, then `shared`, its\n// arguments\' group, how many it\n'
             '// takes and what it gives; or `fixed`,\n// what it gives, the choice it fails\n'
             '// with or `none`, and each\n// parameter\'s mode and type; or\n'
             '// `special`. A type is one word.\n')
    text += 'public constant built_in_forms: array of u8 = bytes_of(text: %s);\n' % selfhost_front.quoted(
        ' ; '.join(entries) + ' ;')
    lines = subprocess.run([MOTLC, 'built-ins'], capture_output=True, text=True, check=True).stdout.split('\n')
    calls = ''.join(line + ';' for line in lines if line)
    text += ('\n// One entry a built-in, ended by `;`:\n// its name, `|`, `operation` or `call`,\n'
             '// `|`, its arguments\' labels joined by\n// `,`, `|`, and its signature as\n'
             '// messages write it. From the hidden\n// `motlc built-ins`.\n')
    text += 'public constant built_in_calls: array of u8 = bytes_of(text: %s);\n' % selfhost_front.quoted(calls)
    text += ('\n// The built-ins a realtime function may\n// call (SPEC.md section 8.6). From\n'
             '// rust/src/builtins_data.rs REALTIME.\n')
    text += 'public constant realtime_names: array of u8 = bytes_of(text: %s);\n' % selfhost_front.quoted(
        ' '.join(selfhost_names.rust_list('builtins_data.rs', 'REALTIME')))
    text += ('\n// The built-ins of the audio device and\n// MIDI (SPEC.md sections 9.8 and\n'
             '// 9.9). From AUDIO_RUNTIME.\n')
    text += 'public constant device_names: array of u8 = bytes_of(text: %s);\n' % selfhost_front.quoted(
        ' '.join(selfhost_names.rust_list('builtins_data.rs', 'AUDIO_RUNTIME')))
    return selfhost_names.formatted(text)


def main(argv):
    if '--built-ins' in argv:
        sys.stdout.write(built_ins())
        return 0
    seed = int(argv[argv.index('--seed') + 1]) if '--seed' in argv else SEED
    motlnames = selfhost_names.build()
    files = selfhost_front.programs()
    corpus = [f for f in files if f.startswith(os.path.join(ROOT, 'corpus'))]
    scratch = tempfile.mkdtemp(prefix='selfhost-types-')
    made = []
    for index, path in enumerate(corpus):
        made += selfhost_fmt.mutants(path, index, seed, scratch)
        made += selfhost_names.name_mutants(path, index, seed, scratch)
        made += type_mutants(path, index, seed, scratch)
    folders = selfhost_names.packages()
    files += folders
    start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        results = list(pool.map(lambda p: compare(motlnames, p), files + made))
    seconds = time.perf_counter() - start
    wrong = [w for _, w in results if w]
    kinds = {kind: sum(1 for (k, _), _ in results if k == kind)
             for kind in ('table', 'name', 'type', 'stopped', 'beyond')}
    for path, name, a, b in wrong[:40]:
        mine, theirs = selfhost_front.first_difference(a, b)
        print('differs (%s): %s\n  motlnames %s\n  motlc     %s' % (name, path, mine, theirs))
    if '--codes' in argv:
        counts = {}
        for (kind, key), _ in results:
            if key:
                counts.setdefault((kind, key), 0)
                counts[(kind, key)] += 1
        for (kind, key) in sorted(counts, key=lambda k: (k[0] != 'type', k[0], -counts[k])):
            print('  %-8s %-34s %5d' % (kind, key, counts[(kind, key)]))
    total = len(results)
    compared = total - kinds['beyond']
    print('motlnames --types: %d programs and packages (%d packages) and %d mutated copies: %d tables, %d name errors,'
          ' %d type errors and %d parse or package errors compared in full (%d of %d, %d%%); %d stop first at'
          ' a type error or proof beyond the slice, not compared; %d differ from motlc types (%.1f s)'
          % (len(files), len(folders), len(made), kinds['table'], kinds['name'], kinds['type'], kinds['stopped'],
             compared, total, round(100 * compared / max(total, 1)), kinds['beyond'], len(wrong), seconds))
    shutil.rmtree(scratch, ignore_errors=True)
    return 1 if wrong else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
