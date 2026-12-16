"""The MotL driver (SPEC.md section 15): build, run and test programs.

    python3 -I tools/motl.py build DIR_OR_FILE [--compiler rust] [--debug] [-o PROGRAM]
    python3 -I tools/motl.py run   DIR_OR_FILE [--compiler ...] [--debug] [-- ARGUMENTS...]
    python3 -I tools/motl.py test  DIR_OR_FILE [--compiler ...] [--debug] [--one N]
    python3 -I tools/motl.py profile DIR_OR_FILE [--compiler ...] [--seconds N] [--interval MS]
                             [--report FILE] [-- ARGUMENTS...]
    python3 -I tools/motl.py check-c FILE.c

A build runs the compiler, the emitted-C checker, clang with the fixed
flags plus -fstack-usage, and the stack bound. A program that calls a
function of the audio device or MIDI (SPEC.md sections 9.8 and 9.9) also
links runtime/motl_audio.c and Apple's audio and MIDI frameworks (section
14.1). Build products go in `.build/` next to the program:
`PACKAGE/.build/` or `DIR/.build/STEM/`.

`profile` builds the program with -O2 -g and no sanitizers, as NAME-profile
beside the others, then runs and samples it (tools/profiler.py; section 15.3).

The IDE imports this file and calls build() directly.
"""
import hashlib
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_c  # noqa: E402
import messages  # noqa: E402
import motlkit  # noqa: E402

RESERVE = 16384           # SPEC.md 15.1: for the C library under the runtime
SINGLE_FILE_BUDGET = 1048576
LOOSE = 4                 # a budget at most four times the need (DECISIONS v0.13)
LOOSE_FLOOR = 65536       # a budget this small is never loose: the tutorial's own
OPT = {False: ['-O2'], True: ['-O0', '-g']}


def flags(debug, profile=False):
    """The fixed flags of SPEC.md 14.1, with -O0 -g in place of -O2 for a
    debug build. A profile build keeps -O2, adds -g and drops the
    sanitizers (section 15.3)."""
    if profile:
        return [f for f in motlkit.CFLAGS if f != '-O2' and not f.startswith(('-fsanitize', '-fno-sanitize'))] + [
            '-O2', '-g']
    return [f for f in motlkit.CFLAGS if f != '-O2'] + OPT[debug]


# Where -O2 merges instructions from several lines into one, clang's line
# table says line 0; this keeps one of the lines instead. It changes the
# debug information only, not the code (tools/test_profile.py checks).
# Compiling only: the linker doesn't take it.
PROFILE_LINES = ['-mllvm', '-pick-merged-source-locations']


def compiling(debug, profile=False):
    """flags() for compiling C, with PROFILE_LINES for a profile build."""
    return flags(debug, profile) + (PROFILE_LINES if profile else [])


def variant(debug, profile):
    """The suffix of a build's products and of its runtime's directory."""
    return '-profile' if profile else ('-debug' if debug else '')


# A profile build is signed with this one entitlement, which lets a process
# of the same user read the program's threads and memory: the sampler in
# tools/profiler.py. It changes the signature, not the code.
PROFILE_ENTITLEMENTS = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.get-task-allow</key>
    <true/>
</dict>
</plist>
"""


# The runtime's sources: each object's C file first, then what it includes.
RUNTIME_SOURCES = ('motl_rt.c', 'motl_rt.h', 'motl_ops.h')
AUDIO_SOURCES = ('motl_audio.c', 'motl_audio.h')


def runtime_build(debug, names=RUNTIME_SOURCES, profile=False):
    """A runtime object and its stack usage, built once per mode: motl_rt.c,
    or with AUDIO_SOURCES, motl_audio.c."""
    d = os.path.join(motlkit.BUILD, 'runtime' + variant(debug, profile))
    os.makedirs(d, exist_ok=True)
    obj = os.path.join(d, names[0][:-2] + '.o')
    srcs = [os.path.join(motlkit.RUNTIME, n) for n in names]
    if not os.path.exists(obj) or os.path.getmtime(obj) < max(os.path.getmtime(s) for s in srcs):
        subprocess.run(['clang', *compiling(debug, profile), '-fstack-usage', '-I', motlkit.RUNTIME, '-c', srcs[0],
                        '-o', obj], check=True, cwd=d)
    return obj, obj[:-2] + '.su'


def read_su(path):
    """{function: (bytes, dynamic)} from a clang .su file."""
    frames = {}
    if not os.path.exists(path):
        return frames
    for line in open(path, encoding='utf-8', errors='replace'):
        parts = line.rstrip('\n').split('\t')
        if len(parts) < 3:
            continue
        name = parts[0].rsplit(':', 1)[-1]
        frames[name] = (int(parts[1]), 'dynamic' in parts[2] and 'bounded' not in parts[2])
    return frames


def call_graph(src):
    """{function: set of called identifiers} for every function defined at
    file scope in a C source, by tokens."""
    try:
        toks = check_c.tokenize(src)
    except check_c.Reject:
        toks = check_c.tokenize('\n'.join(l for l in src.split('\n') if not l.lstrip().startswith('#')))
    graph = {}
    depth = 0
    current = None
    pending = None
    for i, t in enumerate(toks):
        if t.text == '{':
            if depth == 0 and pending:
                current = pending
                graph.setdefault(current, set())
            depth += 1
        elif t.text == '}':
            depth -= 1
            if depth == 0:
                current = None
        elif t.text == ';' and depth == 0:
            pending = None
        elif t.kind == 'ident' and i + 1 < len(toks) and toks[i + 1].text == '(':
            if depth == 0:
                pending = t.text
            elif current and t.text not in ('if', 'while', 'switch', 'return'):
                graph[current].add(t.text)
    return graph


def cycles_of(graph):
    """The cycles of a call graph: lists of functions that reach each
    other, and functions that call themselves. Tarjan's algorithm, on a
    stack of its own."""
    index, low, on_stack, stack, found = {}, {}, set(), [], []
    for start in graph:
        if start in index:
            continue
        work = [(start, iter(sorted(graph.get(start, ()))))]
        index[start] = low[start] = len(index)
        stack.append(start)
        on_stack.add(start)
        while work:
            fn, callees = work[-1]
            callee = next(callees, None)
            if callee is not None:
                if callee not in graph:
                    continue
                if callee not in index:
                    index[callee] = low[callee] = len(index)
                    stack.append(callee)
                    on_stack.add(callee)
                    work.append((callee, iter(sorted(graph.get(callee, ())))))
                elif callee in on_stack:
                    low[fn] = min(low[fn], index[callee])
                continue
            work.pop()
            if work:
                low[work[-1][0]] = min(low[work[-1][0]], low[fn])
            if low[fn] == index[fn]:
                members = []
                while True:
                    w = stack.pop()
                    on_stack.discard(w)
                    members.append(w)
                    if w == fn:
                        break
                if len(members) > 1 or fn in graph.get(fn, ()):
                    found.append(sorted(members))
    return found


def depth_limits(src):
    """{function: N} for each function of the emitted C whose body calls
    motl_depth_enter(t_0depth, UINT32_C(N)) (SPEC.md section 8.8)."""
    limits = {}
    for m in re.finditer(r'^static [^\n]*?\b([A-Za-z_][A-Za-z0-9_]*)\([^\n]*\) \{\n(.*?)^\}$', src, re.M | re.S):
        n = re.search(r'motl_depth_enter\(t_0depth, UINT32_C\(([0-9]+)\)\)', m.group(2))
        if n:
            limits[m.group(1)] = int(n.group(1))
    return limits


def stack_bound(c_path, su_path, rt_su, budget, roots, audio_su=None):
    """Returns None if within budget, else (need, path, dynamic_fn,
    cycle_fn)."""
    need, path, dynamic, cycle = stack_need(c_path, su_path, rt_su, roots, audio_su)
    if dynamic or cycle or need > budget:
        return need, path, dynamic, cycle
    return None


def stack_need(c_path, su_path, rt_su, roots, audio_su=None):
    """(need, path, dynamic_fn, cycle_fn): the stack the deepest path from
    the roots needs, reserve included, and that path; or the function whose
    frame isn't fixed, or that is in a cycle with no depth limit. With
    audio_su, motl_audio.c is linked too, and counts as the runtime does.
    Two static functions of one name in different files count as one, with
    the calls of both and the larger frame. A cycle of calls counts as one
    step (SPEC.md section 15.1)."""
    names = RUNTIME_SOURCES + (AUDIO_SOURCES if audio_su else ())
    graph = {}
    for src in [c_path] + [os.path.join(motlkit.RUNTIME, n) for n in names]:
        for fn, calls in call_graph(open(src, encoding='utf-8').read()).items():
            graph.setdefault(fn, set()).update(calls)
    frames = {}
    for su in (rt_su, audio_su, su_path):
        for fn, (size, dynamic) in (read_su(su) if su else {}).items():
            old = frames.get(fn, (0, False))
            frames[fn] = (max(size, old[0]), dynamic or old[1])
    for fn, (_, dynamic) in frames.items():
        if dynamic:
            return 0, [fn], fn, None
    limits = depth_limits(open(c_path, encoding='utf-8').read())
    cycle_of = {}
    for members in cycles_of(graph):
        for fn in members:
            if fn not in limits:
                return 0, [fn], None, fn
            cycle_of[fn] = members
    best = {}

    def worst(fn):
        if fn in best:
            return best[fn]
        members = cycle_of.get(fn, [fn])
        if fn in cycle_of:
            # a chain of at most `depth` calls in the cycle, each frame at
            # most the largest, then the deepest path out of it
            depth = max(limits[m] for m in members)
            own = depth * max(frames.get(m, (0, False))[0] for m in members)
            step = ['%s ×%d' % (' ↔ '.join(members), depth)]
        else:
            own = frames.get(fn, (0, False))[0]
            step = [fn]
        deepest, path = 0, []
        for m in members:
            for callee in sorted(graph.get(m, ())):
                if callee in members or not (callee in graph or callee in frames):
                    continue
                need, sub = worst(callee)
                if need > deepest:
                    deepest, path = need, sub
        for m in members:
            best[m] = (own + deepest, step + path)
        return best[fn]

    need, path = 0, []
    for root in roots:
        n, p = worst(root)
        if n > need:
            need, path = n, p
    return need + RESERVE, path, None, None


def loose_budget(target, need):
    """The error text when the budget of package target is more than LOOSE
    times need, else ''. A budget of 64 KiB or less, the tutorial's, is
    never loose, so a solution that needs little stack keeps it. Not a rule of the language, since the need depends
    on the C compiler: make check holds the compiler in MotL to it, and
    targets/check.py the target solutions (DECISIONS v0.13, "Loose stack
    budgets")."""
    budget = read_budget(target)
    if budget <= LOOSE_FLOOR or budget <= LOOSE * need:
        return ''
    return messages.error('stack_budget.loose', 'stack_budget', os.path.join(target, 'motl.toml'), need=need,
                          budget=budget, most=LOOSE * need)


def task_roots(c_path):
    """The task functions of the `together` blocks in the emitted C. Each
    runs on a thread of its own, so each is a root of the stack bound, and
    `main`'s path doesn't go into them: the call graph sees only calls, and
    `motl_together` reaches a task through a pointer (SPEC.md section 15.1)."""
    src = open(c_path, encoding='utf-8').read()
    return re.findall(r'^static void (t_0task[0-9]+)\(void \*t_0p\) \{$', src, re.M)


def read_budget(pkg):
    for line in open(os.path.join(pkg, 'motl.toml'), encoding='utf-8'):
        m = re.fullmatch(r'stack_budget = ([0-9]+)\n?', line)
        if m:
            return int(m.group(1))
    return SINGLE_FILE_BUDGET


_CLANG_VERSION = []


def build_key(c_text, commands, objects):
    """What decides a build's program (DECISIONS v0.6, incremental builds):
    the emitted C, clang's commands and version, and the runtime objects it
    links. motlc takes about 0.02 s, so the C is made every time and only
    clang, which takes the rest, is skipped when the key is unchanged."""
    if not _CLANG_VERSION:
        _CLANG_VERSION.append(subprocess.run(['clang', '--version'], capture_output=True, text=True).stdout)
    h = hashlib.sha256()
    for part in [c_text, _CLANG_VERSION[0], *('\0'.join(c) for c in commands)]:
        h.update(part.encode('utf-8'))
        h.update(b'\1')
    for path in objects:
        h.update(file_hash(path).encode('ascii'))
    return h.hexdigest()


def file_hash(path):
    with open(path, 'rb') as f:
        return hashlib.sha256(f.read()).hexdigest()


def read_text(path):
    try:
        with open(path, encoding='utf-8') as f:
            return f.read()
    except OSError:
        return ''


def build(target, compiler=motlkit.DEFAULT, mode='build', debug=False, exe=None, profile=False):
    """Build a file or package. mode is 'build' or 'test'. Returns a dict:
    ok, stage ('compile', 'check', 'clang', 'stack' or 'done'), error (text),
    c (emitted C path), exe, stack (bytes needed, when known). profile
    builds for tools/profiler.py instead (section 15.3): -O2 -g, no
    sanitizers, debug information gathered into PROGRAM.dSYM, and signed
    with PROFILE_ENTITLEMENTS."""
    target = os.path.abspath(target)
    is_pkg = os.path.isdir(target)
    name = os.path.basename(target.rstrip('/')) if is_pkg else os.path.splitext(os.path.basename(target))[0]
    out_dir = os.path.join(target, '.build') if is_pkg else os.path.join(os.path.dirname(target), '.build', name)
    os.makedirs(out_dir, exist_ok=True)
    suffix = ('-test' if mode == 'test' else '') + variant(debug, profile)
    c_path = os.path.join(out_dir, name + suffix + '.c')
    exe = exe or os.path.join(out_dir, name + suffix)
    result = {'ok': False, 'c': c_path, 'exe': exe, 'stage': 'compile', 'error': '', 'stack': None}
    cmode = 'test' if mode == 'test' else ('build' if is_pkg else None)
    ok, err = motlkit.compile_motl(compiler, target, c_path, cmode)
    if not ok:
        result['error'] = err[3]
        result['where'] = (err[4], err[1], err[2], err[0])
        return result
    result['stage'] = 'check'
    c_text = open(c_path, encoding='utf-8').read()
    try:
        check_c.check(c_text)
    except check_c.Reject as r:
        result['error'] = messages.error('emitted_c_rejected', 'emitted_c_rejected', '%d:%d' % (r.tok.line, r.tok.col),
                                         rule=r.rule, text=r.tok.text[:40])
        return result
    result['stage'] = 'clang'
    rt_obj, rt_su = runtime_build(debug, profile=profile)
    audio_obj, audio_su = (runtime_build(debug, AUDIO_SOURCES, profile) if motlkit.uses_audio(c_text)
                           else (None, None))
    audio = [audio_obj, *motlkit.AUDIO_FRAMEWORKS] if audio_obj else []
    obj = c_path[:-2] + '.o'
    compile_command = ['clang', *compiling(debug, profile), '-fstack-usage', '-I', motlkit.RUNTIME, '-c', c_path,
                       '-o', obj]
    link_command = ['clang', *flags(debug, profile), obj, rt_obj, *audio, '-o', exe]
    key = build_key(c_text, [compile_command, link_command], [o for o in (rt_obj, audio_obj) if o])
    key_path = exe + '.key'
    done = (os.path.exists(exe) and os.path.exists(obj[:-2] + '.su')
            and read_text(key_path) == key + '\n' + file_hash(exe) + '\n')
    result['cached'] = done
    if not done:
        if os.path.exists(key_path):
            os.remove(key_path)
        p = subprocess.run(compile_command, capture_output=True, text=True, cwd=out_dir)
        if p.returncode != 0:
            result['error'] = p.stderr
            return result
        p = subprocess.run(link_command, capture_output=True, text=True, cwd=out_dir)
        if p.returncode != 0:
            result['error'] = p.stderr
            return result
        if profile:
            error = profile_finish(exe)
            if error:
                result['error'] = error
                return result
        with open(key_path, 'w', encoding='utf-8') as f:
            f.write(key + '\n' + file_hash(exe) + '\n')
    result['stage'] = 'stack'
    budget = read_budget(target) if is_pkg else SINGLE_FILE_BUDGET
    need, path, dynamic, cycle = stack_need(c_path, obj[:-2] + '.su', rt_su, ['main'] + task_roots(c_path), audio_su)
    if dynamic or cycle or need > budget:
        if dynamic:
            result['error'] = messages.error('stack_budget.dynamic', 'stack_budget', exe, fn=dynamic)
        elif cycle:
            result['error'] = messages.error('stack_budget.cycle', 'stack_budget', exe, fn=cycle)
        else:
            shown = ' → '.join('`%s`' % f for f in path)
            result['error'] = messages.error('stack_budget', 'stack_budget', exe, need=need, budget=budget, path=shown)
        return result
    result['stack'] = need
    result['stage'] = 'done'
    result['ok'] = True
    return result


def profile_finish(exe):
    """Gather a profile build's debug information into PROGRAM.dSYM, so the
    line tables don't depend on the object files, and sign it with
    PROFILE_ENTITLEMENTS. Returns an error's text, or ''."""
    plist = exe + '.entitlements'
    with open(plist, 'w', encoding='utf-8') as f:
        f.write(PROFILE_ENTITLEMENTS)
    for command in (['dsymutil', exe, '-o', exe + '.dSYM'],
                    ['codesign', '--force', '--sign', '-', '--entitlements', plist, exe]):
        p = subprocess.run(command, capture_output=True, text=True)
        if p.returncode != 0:
            return '%s failed: %s' % (command[0], p.stderr or p.stdout)
    return ''


def program_dir(target):
    target = os.path.abspath(target)
    return target if os.path.isdir(target) else os.path.dirname(target)


def main(argv):
    if not argv:
        sys.stderr.write(__doc__)
        return 2
    cmd, rest = argv[0], argv[1:]
    if cmd == 'check-c':
        return check_c.main(rest)
    if cmd == 'profile':
        import profiler  # tools/profiler.py; it needs macOS
        return profiler.main(rest, __doc__)
    opts = {'compiler': motlkit.DEFAULT, 'debug': False, 'out': None, 'one': None}
    args = []
    i = 0
    while i < len(rest):
        a = rest[i]
        if a == '--compiler':
            opts['compiler'] = rest[i + 1]
            i += 2
        elif a == '--debug':
            opts['debug'] = True
            i += 1
        elif a == '-o':
            opts['out'] = rest[i + 1]
            i += 2
        elif a == '--one':
            opts['one'] = rest[i + 1]
            i += 2
        elif a == '--':
            opts['program_args'] = rest[i + 1:]
            break
        else:
            args.append(a)
            i += 1
    if cmd not in ('build', 'run', 'test') or len(args) != 1 or opts['compiler'] not in motlkit.COMPILERS:
        sys.stderr.write(__doc__)
        return 2
    r = build(args[0], opts['compiler'], 'test' if cmd == 'test' else 'build', opts['debug'], opts['out'])
    if not r['ok']:
        sys.stderr.write(r['error'])
        return 1
    if cmd == 'build':
        print(r['exe'])
        return 0
    run_args = ['--one', opts['one']] if opts['one'] is not None else opts.get('program_args', [])
    return subprocess.run([r['exe'], *run_args], cwd=program_dir(args[0])).returncode


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
