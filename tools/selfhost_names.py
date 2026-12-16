"""Name checks written in MotL (selfhost/names) against motlc: what every
name means in every program and package, and the first name error, as
the hidden `motlc names INPUT` (rust/src/names.rs) prints them, byte for
byte.

    python3 -I tools/selfhost_names.py              # build, compare, report
    python3 -I tools/selfhost_names.py --codes      # and the count of each code
    python3 -I tools/selfhost_names.py --seed N     # other mutated inputs
    python3 -I tools/selfhost_names.py --texts      # print selfhost/names/src/texts.motl
    python3 -I tools/selfhost_names.py --language   # print selfhost/names/src/language.motl
    python3 -I tools/selfhost_names.py --lexicon    # print selfhost/names/src/lexicon.motl

It builds `motlnames` (selfhost/namer). Given a file or a package folder,
both load it as motlc does (motl.toml, glossary.txt, the modules under
src, the packages it `uses`), run the name checks of SPEC.md section 11.1
steps 1 to 8 in order, and print the table of what each name means, or
the first name error as motlc reports it. When the first error is
another kind, both print `not a name error: CODE` with status 3: for a
parse or package error the codes are compared. For a later error (a type
error, say) motlnames finds no name error and the two can't be compared
in full; then `--declarations` (steps 3 to 5 only) is compared instead,
and inputs where even that stops are counted, not compared.

The inputs are every file under corpus/, targets/ and selfhost/ (a module
of a package is checked as a single file, so its `use` lines are errors),
every package folder in corpus/pkg, selfhost and targets, the mutated
copies tools/selfhost_fmt.py makes of each corpus program, and copies
made to break a name: an item named with a reserved name or a word that
isn't one, two items or fields or variants or tests given one name, a
field's type misspelled or foreign, an optional of an optional, a `use`
line; in a body, a local misspelled, declared twice, never read, never
set or no longer declared, and a field or variant misspelled; in a
package, a `use` line unknown, unused, twice or making a cycle, an item
made non-public or removed, a module named with a keyword, the package's
name misspelled, and a module's body broken as above; and a glossary
changed to hold a synonym, a word that clashes with a used package's, or
one shared with the same meanings.
"""
import concurrent.futures
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lexicon  # noqa: E402
import motlkit  # noqa: E402
import selfhost_fmt  # noqa: E402
import selfhost_front  # noqa: E402

ROOT = motlkit.ROOT
MOTLC = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc')
PACKAGE = os.path.join(ROOT, 'selfhost', 'namer')
SEED = 6

# The codes of name errors: rust/src/names.rs.
CODES = ('unknown_word', 'unknown_type', 'unknown_name', 'unknown_field', 'unknown_variant', 'shadowing',
         'unused_variable', 'var_never_assigned', 'not_assignable', 'unknown_module', 'duplicate_use',
         'module_cycle', 'unused_use', 'not_public', 'reserved_name', 'duplicate_function', 'duplicate_name',
         'duplicate_test', 'duplicate_field', 'duplicate_variant')


# The codes of the proofs of stage 4, which selfhost/types reports too.
PROOF_CODES = ('unproven_index', 'not_realtime', 'exclusive_access', 'handle_not_closed',
               'handle_used_after_close', 'handle_maybe_closed', 'handle_closed_in_loop', 'handle_copy',
               'together_call')


def formatted(text):
    run = subprocess.run([MOTLC, 'fmt', '--fill', '--print', '-'], input=text.encode(), capture_output=True,
                         check=True)
    return run.stdout.decode()


def header(name, what, flag):
    return ('// %s: %s\n// tools/selfhost_names.py %s makes it.\n// Do not change it by hand.\n\n'
            % (name, what, flag))


def words_constant(comment, name, words):
    return ('// %s\npublic constant %s: array of u8 = bytes_of(text: %s);\n\n'
            % (comment, name, selfhost_front.quoted(' '.join(words))))


def ranks():
    """The codes of SPEC.md section 11.1 step 7.2, in rank order."""
    data = open(os.path.join(ROOT, 'rust', 'src', 'check.rs'), encoding='utf-8').read()
    found = re.search(r'const RANKS: &\[&str\] = &\[(.*?)\];', data, re.S)
    return re.findall(r'"([a-z_]+)"', found.group(1))


def texts():
    """selfhost/names/src/texts.motl: the messages of the name errors
    and of the type errors (rust/src/typed.rs), which selfhost/types
    reports through the same errors module."""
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
    codes = CODES + tuple(rust_list('typed.rs', 'TYPE_CODES')) + PROOF_CODES
    kept = [e for e in found if e[1] is not None and e[0].split('.')[0] in codes]
    parts, starts = [], [0]
    for _, message, help_text in kept:
        for part in (message, help_text):
            parts.append(part)
            starts.append(starts[-1] + len(part.encode('utf-8')))
    text = header('texts', 'the message and help of every\n// name error, type error and proof,\n// from MESSAGES.md.', '--texts')
    text += words_constant('Each key.', 'keys', [e[0] for e in kept])
    text += ("// Each key's message, then its help.\n"
             'public constant texts: array of u8 = bytes_of(text: %s);\n\n' % selfhost_front.quoted(''.join(parts)))
    text += ('// Where each text starts in texts, and where the last one ends.\n'
             'public constant starts: array of u32 = array(%s);\n\n' % ', '.join(map(str, starts)))
    text += words_constant('The codes of SPEC.md section 11.1 step 7.2: among errors at one place, the first in '
                           'this list is reported.', 'ranks', ranks())
    return formatted(text)


def rust_list(path, constant):
    data = open(os.path.join(ROOT, 'rust', 'src', path), encoding='utf-8').read()
    found = re.search(r'pub const %s: &\[&str\] = &\[(.*?)\];' % constant, data, re.S)
    return re.findall(r'"([a-z0-9_]+)"', found.group(1))


def language():
    """selfhost/names/src/language.motl: the names the language gives."""
    types = open(os.path.join(ROOT, 'rust', 'src', 'types.rs'), encoding='utf-8').read()
    enums = re.search(r'pub const BUILTIN_ENUMS: &\[\(&str, &\[&str\]\)\] = &\[(.*?)\n\];', types, re.S).group(1)
    choices = re.findall(r'\(\s*"([a-z_]+)",\s*&\[(.*?)\],?\s*\)', enums, re.S)
    builtins = open(os.path.join(ROOT, 'rust', 'src', 'builtins.rs'), encoding='utf-8').read()
    future = re.findall(r'"([a-z]+)"', re.search(r'fn is_future_word.*?\{(.*?)\}', builtins, re.S).group(1))
    body = open(os.path.join(ROOT, 'rust', 'src', 'body.rs'), encoding='utf-8').read()
    alias = re.search(r'fn alias\(name: &str\).*?\{(.*?)\n\}', body, re.S).group(1)
    pairs = []
    for left, right in re.findall(r'((?:"[a-z0-9_]+" \| )*"[a-z0-9_]+") => "([a-z0-9_]+)"', alias):
        for word in re.findall(r'"([a-z0-9_]+)"', left):
            pairs.append((word, right))
    data = open(os.path.join(ROOT, 'rust', 'src', 'builtins_data.rs'), encoding='utf-8').read()
    signatures = re.findall(r'\("([a-z0-9_]+)", "([^"]*)"\)', re.search(r'pub const SIGNATURES.*?\n\];', data,
                                                                         re.S).group(0))
    failing = [(name, re.search(r' fails ([a-z_]+)', sig).group(1)) for name, sig in signatures if ' fails ' in sig]
    if 'region_take' not in [n for n, _ in failing]:
        failing.append(('region_take', 'memory_error'))
    text = header('language', 'the names MotL gives: built-ins,\n// types, choices, and more.', '--language')
    text += words_constant('The built-in operations and runtime functions.', 'built_in_names',
                           rust_list('builtins_data.rs', 'BUILTIN_NAMES'))
    text += words_constant('The words reserved for later (SPEC.md section 7.1).', 'future_names', future)
    text += words_constant('The built-in types.', 'type_names', rust_list('types.rs', 'BUILTIN_TYPE_NAMES'))
    text += words_constant('The handle types among them.', 'handle_names',
                           ['file', 'file_table', 'listener', 'connection', 'region', 'audio', 'midi'])
    text += words_constant('The built-in choices: the error choices (SPEC.md section 9.4), then path_kind.', 'choice_names',
                           [name for name, _ in choices])
    groups = [re.findall(r'"([a-z_]+)"', v) for _, v in choices]
    text += words_constant("Their variants, one choice's after another.", 'variant_names',
                           [v for group in groups for v in group])
    text += ("// How many variants each choice has.\n"
             'public constant variant_counts: array of u64 = array(%s);\n\n' % ', '.join(str(len(g)) for g in groups))
    text += words_constant('The fields of midi_message, the built-in struct.', 'message_fields',
                           ['status', 'first', 'second'])
    text += words_constant('Names other languages give, for a call.', 'alias_names', [a for a, _ in pairs])
    text += words_constant("Each one's built-in.", 'alias_targets', [b for _, b in pairs])
    text += words_constant('The built-ins that can fail.', 'failing_names', [n for n, _ in failing])
    text += words_constant("The choice each one fails with.", 'failing_choices', [c for _, c in failing])
    return formatted(text)


def lexicon_text():
    """selfhost/names/src/lexicon.motl: the words of lexicon/."""
    words = lexicon.load()
    names = lexicon.names()
    ordered = sorted(words)
    text = header('lexicon', 'the words of the files in\n// lexicon/ (SPEC.md section 7.5).', '--lexicon')
    text += words_constant('The lexicons: core first.', 'lexicon_names', names)
    text += words_constant('Every word, in byte order.', 'words', ordered)
    text += ('// The lexicon of each word, by its place in lexicon_names.\n'
             'public constant lexicon_of: array of u8 = array(%s);\n\n'
             % ', '.join(str(names.index(words[w][0])) for w in ordered))
    meanings = lexicon.meanings()
    joined = ''.join(d + '\n' for _, _, _, d in meanings)
    text += ('// What each word means: a line for each\n// meaning, by word, for the synonyms\n'
             '// of glossaries (SPEC.md section 12.3).\n'
             'public constant meanings: array of u8 = bytes_of(text: %s);\n\n'
             % selfhost_front.quoted(joined).replace('\\u{a}', '\\n'))
    text += ('// The word of each line of meanings, by\n// its place in words.\n'
             'public constant meaning_words: array of u16 = array(%s);\n'
             % ', '.join(str(ordered.index(w)) for w, _, _, _ in meanings))
    return formatted(text)


def build():
    run = subprocess.run([sys.executable, '-I', os.path.join(ROOT, 'tools', 'motl.py'), 'build', PACKAGE],
                         capture_output=True, text=True)
    if run.returncode != 0:
        sys.stderr.write(run.stdout + run.stderr)
        sys.exit(1)
    return run.stdout.strip().split('\n')[-1]


ITEM = re.compile(r'^((?:public )?(?:realtime )?(?:function|struct|choice|constant|number) )([a-z][a-z0-9_]*)',
                  re.M)
FIELD = re.compile(r'^( (?:edit )?)([a-z][a-z0-9_]*)(: )(.+)$', re.M)
VARIANT = re.compile(r'^ ([a-z][a-z0-9_]*)( with .*)?$', re.M)
TEST = re.compile(r'^test "([^"\\]*)"', re.M)
NAMED = re.compile(r'[a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*)?$')


def blocks(text, kind):
    """The (start, end) of the body of each struct or choice in text."""
    found = []
    for m in re.finditer(r'^(?:public )?%s [a-z][a-z0-9_]*\n' % kind, text, re.M):
        end = text.find('\nend %s' % kind, m.end())
        if end > 0:
            found.append((m.end(), end + 1))
    return found


def name_mutants(path, index, seed, out):
    """Copies of the program at path with a declared name broken, in out."""
    with open(path, 'rb') as f:
        data = f.read()
    try:
        text = data.decode('utf-8')
    except UnicodeDecodeError:
        return []
    rng = random.Random('names %d %d' % (seed, index))
    made = []

    def keep(kind, new):
        name = os.path.join(out, '%04d-name-%s.motl' % (index, kind))
        with open(name, 'w', encoding='utf-8', newline='') as f:
            f.write(new)
        made.append(name)

    def put(m, group, value):
        return text[:m.start(group)] + value + text[m.end(group):]
    items = [m for m in ITEM.finditer(text) if m.group(2) != 'main']
    if items:
        m = rng.choice(items)
        keep('reserved', put(m, 2, rng.choice(('add', 'loop', 'u32', 'print', 'elif', 'file', 'str'))))
        m = rng.choice(items)
        keep('word', put(m, 2, rng.choice(('qzx', 'zz', 'frobnicate', 'count_qq', 'graph_xx', 'pixel'))))
    if len(items) > 1:
        k = rng.randrange(1, len(items))
        j = rng.randrange(0, k)
        keep('twin', put(items[k], 2, items[j].group(2)))
    fields = [m for a, b in blocks(text, 'struct') for m in FIELD.finditer(text, a, b)]
    if fields:
        m = rng.choice(fields)
        keep('field_word', put(m, 2, rng.choice(('qzx', 'aa', 'u8_xx'))))
        m = rng.choice(fields)
        typed = m.group(4)
        named = NAMED.search(typed)
        if named and len(named.group()) > 2:
            word = named.group()
            k = rng.randrange(0, len(word))
            typo = word[:k] + word[k + 1:] if rng.random() < 0.5 else word[:k] + 'x' + word[k:]
            keep('type_typo', text[:m.start(4) + named.start()] + typo + text[m.start(4) + named.end():])
        keep('type_foreign', put(m, 4, rng.choice(('int', 'string', 'qzx', 'optional optional u8'))))
        keep('nested', put(m, 4, 'optional optional ' + typed))
    for a, b in blocks(text, 'struct'):
        inside = list(FIELD.finditer(text, a, b))
        if len(inside) > 1:
            keep('field_twin', put(inside[1], 2, inside[0].group(2)))
            break
    for a, b in blocks(text, 'choice'):
        inside = list(VARIANT.finditer(text, a, b))
        if len(inside) > 1:
            keep('variant_twin', put(inside[-1], 1, inside[0].group(1)))
            break
    tests = list(TEST.finditer(text))
    if len(tests) > 1:
        keep('test_twin', put(tests[-1], 1, tests[0].group(1)))
    if rng.random() < 0.2:
        keep('use', 'use tools.parts;\n' + text)
    body_mutants(text, rng, keep)
    return made


LET = re.compile(r'^( +)(?:let|mutable) ([a-z][a-z0-9_]*): .*;\n', re.M)
FIELD_USE = re.compile(r'(?<=[a-z0-9_])\.([a-z][a-z0-9_]*)')


def body_mutants(text, rng, keep):
    """Copies with a name in a function's body broken: a local
    misspelled, declared twice, never read or never declared, a field or
    a variant misspelled."""
    lets = list(LET.finditer(text))
    if lets:
        m = rng.choice(lets)
        name = m.group(2)
        later = [u for u in re.finditer(r'(?<![.\w])%s(?![\w:])' % name, text[m.end():])]
        if later:
            u = rng.choice(later)
            at = m.end() + u.start()
            typo = name[:-1] if rng.random() < 0.5 else name.rsplit('_', 1)[0] + ('_count' if '_' in name else 's')
            keep('local_typo', text[:at] + typo + text[at + len(name):])
        m = rng.choice(lets)
        keep('local_twin', text[:m.end()] + m.group(0) + text[m.end():])
        m = rng.choice(lets)
        keep('local_gone', text[:m.start()] + text[m.end():])
        fixed = [m for m in lets if m.group(0).lstrip().startswith('let ')]
        if fixed:
            m = rng.choice(fixed)
            at = m.start() + len(m.group(1))
            keep('never_set', text[:at] + 'mutable' + text[at + 3:])
    main = re.search(r'^function main\n', text, re.M)
    if main:
        keep('unread', text[:main.end()] + ' let extra_count: u64 = 1;\n' + text[main.end():])
    uses = [u for u in FIELD_USE.finditer(text)
            if not text[text.rfind('\n', 0, u.start()) + 1:].startswith(('use ', '//'))]
    if uses:
        u = rng.choice(uses)
        keep('field_typo', text[:u.end()] + 's' + text[u.end():])


ITEM_LINE = re.compile(r'^public ((?:function|struct|choice|constant) ([a-z][a-z0-9_]*))', re.M)


def packages():
    """Every package folder: corpus/pkg, selfhost and targets."""
    found = []
    for top in ('corpus/pkg', 'selfhost', 'targets'):
        base = os.path.join(ROOT, top)
        for name in sorted(os.listdir(base)):
            if os.path.isfile(os.path.join(base, name, 'motl.toml')):
                found.append(os.path.join(base, name))
    return found


def package_mutants(path, index, seed, out):
    """Copies of the package at path, in out, with a module or a `use`
    line broken: a module made non-public, a `use` line unused, unknown,
    twice or making a cycle, a module named with a keyword, the
    package's name misspelled, and a module's body broken as
    body_mutants breaks a program. Only packages that use no package
    outside their folder are copied."""
    with open(os.path.join(path, 'motl.toml'), encoding='utf-8') as f:
        toml = f.read()
    src = os.path.join(path, 'src')
    if '"../' in toml or not os.path.isdir(src):
        return []
    modules = sorted(os.path.relpath(os.path.join(d, n), src)[:-5].replace(os.sep, '.')
                     for d, _, ns in os.walk(src) for n in ns if n.endswith('.motl'))
    if not modules:
        return []
    rng = random.Random('package %d %d' % (seed, index))
    made = []

    def file_of(module):
        return os.path.join(module.replace('.', os.sep) + '.motl')

    def read(module):
        with open(os.path.join(src, file_of(module)), encoding='utf-8') as f:
            return f.read()

    def keep(kind, changes, toml_text=toml, moved=None):
        copy = os.path.join(out, '%04d-package-%s' % (index, kind))
        shutil.copytree(path, copy)
        if moved:
            os.rename(os.path.join(copy, 'src', file_of(moved[0])), os.path.join(copy, 'src', file_of(moved[1])))
        for module, text in changes.items():
            with open(os.path.join(copy, 'src', file_of(module)), 'w', encoding='utf-8', newline='') as f:
                f.write(text)
        with open(os.path.join(copy, 'motl.toml'), 'w', encoding='utf-8', newline='') as f:
            f.write(toml_text)
        made.append(copy)
    main = rng.choice(modules)
    text = read(main)
    keep('use_unknown', {main: 'use nowhere_known;\n' + text})
    others = [m for m in modules if m != main]
    if others:
        other = rng.choice(others)
        keep('use_unused', {main: 'use %s;\n' % other + text})
        keep('use_cycle', {main: 'use %s;\n' % other + text, other: 'use %s;\n' % main + read(other)})
    uses = re.findall(r'^use [a-z0-9_.]+;\n', text, re.M)
    if uses:
        keep('use_twice', {main: rng.choice(uses) + text})
    publics = [(m, item) for m in modules for item in ITEM_LINE.finditer(read(m))]
    if publics:
        module, item = rng.choice(publics)
        source = read(module)
        keep('not_public', {module: source[:item.start()] + source[item.start() + 7:]})
        keep('item_gone', {module: source[:item.start()] + 'function unused_extra\nend function\n'
                           + source[source.find('\nend ', item.end()) + 1:].split('\n', 1)[1]})
    if len(modules) > 1:
        keep('module_keyword', {}, moved=(others[0], 'loop') if '.' not in others[0] else None)
    keep('package_word', {}, toml_text=re.sub(r'^name = "', 'name = "qzx_', toml, flags=re.M))
    body_mutants(text, rng, lambda kind, new: keep('body_' + kind, {main: new}))
    return made


GLOSSARY_ENTRY = re.compile(r'^([a-z][a-z0-9]*): (.+)$', re.M)


def glossary_mutants(path, index, seed, out):
    """Copies of the package at path, in out, with its glossary changed
    (SPEC.md section 12.3): a meaning made a word of core, another
    entry's meaning or a core word's meaning; an entry added for a plural
    with its word's meaning; and, in selfhost, a word of a used package
    added with another meaning or with the same ones. A package that uses
    others is copied with the folder it is in."""
    gloss = os.path.join(path, 'glossary.txt')
    if not os.path.isfile(gloss):
        return []
    with open(gloss, encoding='utf-8') as f:
        text = f.read()
    entries = GLOSSARY_ENTRY.findall(text)
    if not entries:
        return []
    with open(os.path.join(path, 'motl.toml'), encoding='utf-8') as f:
        toml = f.read()
    uses = re.findall(r'"(\.\./[a-z0-9_/]+)"', toml)
    rng = random.Random('glossary %d %d' % (seed, index))
    core = [(w, d) for w, name, _, d in lexicon.meanings() if name == 'core']
    made = []

    def keep(kind, new):
        copy = os.path.join(out, '%04d-glossary-%s' % (index, kind))
        if uses:
            shutil.copytree(os.path.dirname(path), copy)
            target = os.path.join(copy, os.path.basename(path))
        else:
            shutil.copytree(path, copy)
            target = copy
        with open(os.path.join(target, 'glossary.txt'), 'w', encoding='utf-8', newline='') as f:
            f.write(new)
        made.append(target)

    def with_meaning(word, meaning):
        return re.sub(r'^%s: .*$' % word, lambda _: '%s: %s' % (word, meaning), text, count=1, flags=re.M)
    word, _ = rng.choice(entries)
    keep('word', with_meaning(word, rng.choice(core)[0]))
    other = rng.choice(entries)
    keep('same', with_meaning(word, other[1]))
    keep('lexicon', with_meaning(word, rng.choice(core)[1]))
    plural, meaning = rng.choice(entries)
    keep('plural', text + '%ss: %s\n' % (plural, meaning))
    for folder in uses:
        used = os.path.join(path, folder, 'glossary.txt')
        if not os.path.isfile(used):
            continue
        with open(used, encoding='utf-8') as f:
            theirs = GLOSSARY_ENTRY.findall(f.read())
        if theirs:
            shared, _ = rng.choice(theirs)
            same = ''.join('%s: %s\n' % e for e in theirs if e[0] == shared)
            keep('clash', text + '%s: %s\n' % (shared, 'a meaning of its own here'))
            keep('shared', text + same)
            break
    return made


def run(args):
    done = subprocess.run(args, capture_output=True)
    return done.stdout, done.stderr, done.returncode


def compare(motlnames, path):
    """What motlc found at path and None if motlnames agrees, else what
    differs. Found is ('table', None) or ('error', CODE) when motlc's
    full check stops at a name error or passes; when it stops first at
    another kind of error, ('listing', None), ('declared', CODE) or
    ('other', None), from steps 3 to 5 alone."""
    theirs = run([MOTLC, 'names', path])
    if theirs[2] in (0, 1):
        found = ('table', None) if theirs[2] == 0 else ('error', code_of(theirs[1]))
        return found, differs(run([motlnames, path]), theirs, path)
    theirs = run([MOTLC, 'names', '--declarations', path])
    if theirs[2] == 3:
        mine = run([motlnames, '--declarations', path])
        if mine[2] != 3:
            return ('other', None), None
        return ('stopped', stop_code(theirs[0])), differs(mine, theirs, path)
    if theirs[2] not in (0, 1):
        return ('other', None), None
    found = ('listing', None) if theirs[2] == 0 else ('declared', code_of(theirs[1]))
    return found, differs(run([motlnames, '--declarations', path]), theirs, path)


def stop_code(output):
    found = re.match(rb'not a name error: ([a-z_]+)', output)
    return found.group(1).decode() if found else '?'


def code_of(error):
    found = re.match(rb'error: ([a-z_]+)', error)
    return found.group(1).decode() if found else '?'


def differs(mine, theirs, path):
    for name, a, b in zip(('output', 'error', 'status'), mine, theirs):
        if a != b:
            return path, name, a, b
    return None


def main(argv):
    for flag, make in (('--texts', texts), ('--language', language), ('--lexicon', lexicon_text)):
        if flag in argv:
            sys.stdout.write(make())
            return 0
    seed = int(argv[argv.index('--seed') + 1]) if '--seed' in argv else SEED
    motlnames = build()
    files = selfhost_front.programs()
    corpus = [f for f in files if f.startswith(os.path.join(ROOT, 'corpus'))]
    scratch = tempfile.mkdtemp(prefix='selfhost-names-')
    made = []
    for index, path in enumerate(corpus):
        made += selfhost_fmt.mutants(path, index, seed, scratch)
        made += name_mutants(path, index, seed, scratch)
    folders = packages()
    for index, path in enumerate(folders):
        made += package_mutants(path, index, seed, scratch)
        made += glossary_mutants(path, index, seed, scratch)
    files += folders
    start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        results = list(pool.map(lambda p: compare(motlnames, p), files + made))
    seconds = time.perf_counter() - start
    wrong = [w for _, w in results if w]
    kinds = {kind: sum(1 for (k, _), _ in results if k == kind)
             for kind in ('table', 'error', 'listing', 'declared', 'stopped', 'other')}
    for path, name, a, b in wrong[:40]:
        mine, theirs = selfhost_front.first_difference(a, b)
        print('differs (%s): %s\n  motlnames %s\n  motlc     %s' % (name, path, mine, theirs))
    if '--codes' in argv:
        codes = {}
        for (kind, code), _ in results:
            if code:
                codes.setdefault(code, [0, 0, 0])[('error', 'declared', 'stopped').index(kind)] += 1
        for code in sorted(codes, key=lambda c: -sum(codes[c])):
            print('  %-22s %5d full  %5d steps 3-5 only  %5d stops before the names' % ((code,) + tuple(codes[code])))
    total = len(results)
    full = kinds['table'] + kinds['error']
    print('motlnames: %d programs and packages (%d packages) and %d mutated copies: %d tables and %d name'
          ' errors compared in full (%d%%); %d stop first at another kind of error, of which %d listings'
          ' and %d name errors of steps 3 to 5 compared, %d codes of a parse or package error compared'
          ' and %d not compared; %d differ from motlc names (%.1f s)'
          % (len(files), len(folders), len(made), kinds['table'], kinds['error'], round(100 * full / max(total, 1)),
             total - full, kinds['listing'], kinds['declared'], kinds['stopped'], kinds['other'],
             len(wrong), seconds))
    shutil.rmtree(scratch, ignore_errors=True)
    return 1 if wrong else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
