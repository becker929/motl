"""Regenerate rust/src/builtins_data.rs from SPEC.md's tables of built-ins.

    python3 -I rust/tools/gen_builtins.py [OUTPUT]

SPEC.md is the one source. This reads:

- section 6: the sentence naming the operations, and the table of the other
  built-ins' signatures;
- section 8.6: which built-ins may be called in a realtime function;
- section 9: the runtime functions' signatures, and which of them are the
  audio device's and MIDI's (sections 9.8 and 9.9);
- section 14.2: the C names that differ from the built-in's name.

It writes every built-in's name, its signature as messages show it, its
labels, its C name and, where every parameter has a plain type, the types
the checker uses. It fails if a runtime function's C name is not declared
in runtime/motl_rt.h, or for sections 9.8 and 9.9 in runtime/motl_audio.h.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# Built-ins checked like operations, by rules in rust/src/builtins.rs: their
# arguments share a type. `expect_equal` is the one that takes labels.
SHARED_LABELS = {'expect_equal': ['got', 'expected']}

# The built-in error choices, in the order of the enum table (BUILTIN_ENUMS
# in rust/src/types.rs).
ERRORS = ['io_error', 'file_error', 'net_error', 'format_error', 'argument_error', 'memory_error', 'queue_error',
          'input_error', 'audio_error', 'midi_error']


def section(spec, number):
    m = re.search(r'^## %s\. .*?$(.*?)(?=^## \d)' % re.escape(number), spec, re.S | re.M)
    if not m:
        sys.exit('gen_builtins: no section %s in SPEC.md' % number)
    return m.group(1)


def table(text, head):
    """The rows of every table whose header's first cell is `head`: lists
    of cells with their backticks removed."""
    rows, inside = [], False
    for line in text.split('\n'):
        line = line.strip()
        if line.startswith('| %s |' % head):
            inside = True
            continue
        if inside and line.startswith('|---'):
            continue
        if inside and line.startswith('|'):
            cells = [c.strip() for c in line.strip('|').split('|')]
            rows.append([c[1:-1] if c.count('`') == 2 and c.startswith('`') and c.endswith('`') else c for c in cells])
        elif inside:
            inside = False
    if not rows:
        sys.exit('gen_builtins: no table headed %r in SPEC.md' % head)
    return rows


def signature_text(cell):
    """`takes ... returns ...` from a cell, without the remark after ` — `."""
    m = re.match(r'`([^`]*)`', cell)
    return m.group(1) if m else cell


def params(sig):
    """[(mode, name, type or None)] and the result and failure types."""
    m = re.match(r'(?:takes (.*?))?(?: ?returns (optional \S+|\S+(?: \d+ of \S+| of \S+)?))?(?: ?fails (\S+))?$', sig)
    if not m:
        sys.exit('gen_builtins: cannot read the signature %r' % sig)
    out = []
    for part in (m.group(1) or '').split(', ') if m.group(1) else []:
        mode = 'View'
        for word, name in (('view ', 'View'), ('edit ', 'Edit'), ('sink ', 'Sink')):
            if part.startswith(word):
                mode, part = name, part[len(word):]
        name, _, ty = part.partition(': ')
        out.append((mode, name, ty or None))
    return out, m.group(2), m.group(3)


def rust_type(ty):
    """The checker's type for a written type, or None if it is not one."""
    simple = {'u8': 'Type::Int(IntK::U8)', 'u16': 'Type::Int(IntK::U16)', 'u32': 'Type::Int(IntK::U32)',
              'u64': 'Type::Int(IntK::U64)', 'i64': 'Type::Int(IntK::I64)', 'bool': 'Type::Bool',
              'f32': 'Type::F32', 'f64': 'Type::F64',
              'file': 'Type::Handle(HandleK::File)', 'file_table': 'Type::Handle(HandleK::FileTable)',
              'listener': 'Type::Handle(HandleK::Listener)',
              'connection': 'Type::Handle(HandleK::Conn)', 'region': 'Type::Handle(HandleK::Region)',
              'audio': 'Type::Handle(HandleK::Audio)', 'midi': 'Type::Handle(HandleK::Midi)',
              'midi_message': 'Type::Struct(MIDI_MESSAGE)', 'path_kind': 'Type::Enum(PATH_KIND)'}
    if ty is None:
        return None
    if ty in simple:
        return simple[ty]
    m = re.match(r'optional (\S+)$', ty)
    if m and rust_type(m.group(1)):
        return 'Type::Optional(Rc::new(%s))' % rust_type(m.group(1))
    m = re.match(r'slice of (\S+)$', ty)
    if m and rust_type(m.group(1)):
        return 'Type::Slice(Rc::new(%s))' % rust_type(m.group(1))
    m = re.match(r'array (\d+) of (\S+)$', ty)
    if m and rust_type(m.group(2)):
        return 'Type::Array(%s, Rc::new(%s))' % (m.group(1), rust_type(m.group(2)))
    return None


def load(spec):
    s6, s9, s14 = section(spec, '6'), section(spec, '9'), section(spec, '14')
    ops = re.search(r'The \*\*operations\*\* are (.*?)\. ', s6, re.S)
    if not ops:
        sys.exit('gen_builtins: no list of operations in SPEC.md section 6')
    operations = re.findall(r'`([a-z_0-9]+)`', ops.group(1))
    sigs = [(r[0], signature_text(r[1])) for r in table(s6, 'Built-in')]
    runtime = [(r[0], signature_text(r[1])) for r in table(s9, 'Function')]
    c_names = {r[0]: r[1] for r in table(s14, 'Built-in')}
    return operations, sigs, runtime, c_names


def realtime(spec, operations, sigs, runtime):
    """The built-ins a realtime function may call (SPEC.md section 8.6)."""
    m = re.search(r'^### 8\.6 .*?$(.*?)(?=^##)', spec, re.S | re.M)
    if not m:
        sys.exit('gen_builtins: no section 8.6 in SPEC.md')
    text = m.group(1)
    left_out = re.search(r'a built-in of section 6, except [^:]*: (.*?);', text, re.S)
    listed = re.search(r'\*\*real-time runtime functions\*\*: (.*?)\.\n', text, re.S)
    if not left_out or not listed:
        sys.exit('gen_builtins: SPEC.md section 8.6 lists no built-ins')
    left_out = re.findall(r'`([a-z_0-9]+)`', left_out.group(1))
    listed = re.findall(r'`([a-z_0-9]+)`', listed.group(1))
    section6 = operations + list(SHARED_LABELS) + [n for n, _ in sigs]
    for name in left_out:
        if name not in section6:
            sys.exit('gen_builtins: section 8.6 leaves out `%s`, which is not a built-in of section 6' % name)
    for name in listed:
        if name not in [n for n, _ in runtime]:
            sys.exit('gen_builtins: section 8.6 lists `%s`, which is not a runtime function of section 9' % name)
    return [n for n in section6 if n not in left_out] + listed


def audio_runtime(spec):
    """The runtime functions of sections 9.8 and 9.9: the audio device's and
    MIDI's, in runtime/motl_audio.c."""
    names = []
    for number in ('9.8', '9.9'):
        m = re.search(r'^### %s .*?$(.*?)(?=^##)' % re.escape(number), spec, re.S | re.M)
        if not m:
            sys.exit('gen_builtins: no section %s in SPEC.md' % number)
        names += [r[0] for r in table(m.group(1), 'Function')]
    return names


def check_header(runtime, c_names, audio):
    for name, _ in runtime:
        header = 'motl_audio.h' if name in audio else 'motl_rt.h'
        text = open(os.path.join(ROOT, 'runtime', header), encoding='utf-8').read()
        c = c_names.get(name, name)
        if not re.search(r'\bmotl_%s\(' % re.escape(c), text):
            sys.exit('gen_builtins: SPEC.md section 9 has `%s`, but runtime/%s declares no motl_%s'
                     % (name, header, c))


def rust_str(s):
    return '"%s"' % s.replace('\\', '\\\\').replace('"', '\\"')


def generate(spec):
    operations, sigs, runtime, c_names = load(spec)
    audio = audio_runtime(spec)
    check_header(runtime, c_names, audio)
    real_time = realtime(spec, operations, sigs, runtime)
    others = sigs + runtime
    names = operations + [n for n in SHARED_LABELS] + [n for n, _ in others]
    if len(set(names)) != len(names):
        sys.exit('gen_builtins: a built-in is listed twice in SPEC.md')
    unknown = sorted(set(c_names) - set(names))
    if unknown:
        sys.exit('gen_builtins: section 14.2 names a C name for %s, which is not a built-in' % ', '.join(unknown))
    out = ['//! Generated by rust/tools/gen_builtins.py from SPEC.md; do not edit by hand.',
           '//! Sections 6 and 9 list the built-ins; section 14.2 their C names.',
           '',
           'use std::rc::Rc;',
           '',
           'use crate::ast::Mode;',
           'use crate::builtins::Fixed;',
           'use crate::types::{HandleK, IntK, Type, MIDI_MESSAGE, PATH_KIND};',
           '',
           '/// The operations, which take no labels (SPEC.md section 6).',
           'pub const OPERATIONS: &[&str] = &[']
    out += ['    %s,' % rust_str(n) for n in operations]
    out += ['];', '', '/// Every built-in operation\'s and runtime function\'s name.', 'pub const BUILTIN_NAMES: &[&str] = &[']
    out += ['    %s,' % rust_str(n) for n in names]
    out += ['];', '', '/// The built-ins a realtime function may call (SPEC.md section 8.6).', 'pub const REALTIME: &[&str] = &[']
    out += ['    %s,' % rust_str(n) for n in real_time]
    out += ['];', '', '/// The runtime functions of the audio device and MIDI (SPEC.md sections 9.8',
            '/// and 9.9), in runtime/motl_audio.c.', 'pub const AUDIO_RUNTIME: &[&str] = &[']
    out += ['    %s,' % rust_str(n) for n in audio]
    out += ['];', '', '/// A built-in\'s signature as messages write it, without backticks.',
            'pub const SIGNATURES: &[(&str, &str)] = &[']
    out += ['    (%s, %s),' % (rust_str(n), rust_str('%s %s' % (n, sig))) for n, sig in others]
    out += ['];', '', '/// The labels of a built-in\'s arguments: its parameters\' names.',
            'pub const LABELS: &[(&str, &[&str])] = &[']
    for n, labels in SHARED_LABELS.items():
        out.append('    (%s, &[%s]),' % (rust_str(n), ', '.join(rust_str(x) for x in labels)))
    for n, sig in others:
        ps, _, _ = params(sig)
        out.append('    (%s, &[%s]),' % (rust_str(n), ', '.join(rust_str(p[1]) for p in ps)))
    out += ['];', '', '/// The C names that differ from the built-in\'s name (SPEC.md section 14.2).',
            'pub const C_NAMES: &[(&str, &str)] = &[']
    out += ['    (%s, %s),' % (rust_str(n), rust_str(c)) for n, c in c_names.items()]
    out += ['];', '',
            '/// A built-in whose parameters all have plain types: the types, the',
            '/// result, and the error choice\'s index in SPEC.md section 9.4.',
            'pub fn fixed(name: &str) -> Option<Fixed> {',
            '    match name {']
    for n, sig in others:
        ps, result, fails = params(sig)
        types = [rust_type(t) for _, _, t in ps]
        res = rust_type(result) if result else 'Type::Void'
        if None in types or res is None:
            continue
        if fails is not None and fails not in ERRORS:
            sys.exit('gen_builtins: `%s` fails %s, which is not an error choice of section 9.4' % (n, fails))
        fail = 'Some(%d)' % ERRORS.index(fails) if fails else 'None'
        ptxt = ', '.join('(Mode::%s, %s)' % (m, t) for (m, _, _), t in zip(ps, types))
        out.append('        %s => Some(Fixed { params: vec![%s], result: %s, fails: %s }),' % (rust_str(n), ptxt, res, fail))
    out += ['        _ => None,', '    }', '}', '']
    return '\n'.join(out)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'rust', 'src', 'builtins_data.rs')
    spec = open(os.path.join(ROOT, 'SPEC.md'), encoding='utf-8').read()
    text = generate(spec)
    with open(out, 'w', encoding='utf-8') as f:
        f.write(text)


if __name__ == '__main__':
    main()
