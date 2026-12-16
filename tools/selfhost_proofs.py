"""Every check written in MotL (selfhost/front, selfhost/names,
selfhost/types) against motlc, through the proofs of stage 4: the first
error of every program, in full, as the hidden `motlc check INPUT` prints
it, byte for byte, or nothing when every check passes.

    python3 -I tools/selfhost_proofs.py              # build, compare, report
    python3 -I tools/selfhost_proofs.py --codes      # and the count of each key
    python3 -I tools/selfhost_proofs.py --seed N     # other mutated inputs

It builds `motlnames` (selfhost/namer) and runs `motlnames --check`, which
reads, names and types the input, then makes the proofs (SPEC.md sections
5.4, 7.2, 7.3 and 8.6): index proofs, handles, `realtime`, `together` and
exclusive access. A single file is checked as a build checks it, so it
needs `main`.

The gate of stage 4 is the first count: every `.err` file in the corpus
matches. Then every program and package, and mutated copies of each, are
compared in full, except where motlc's first error is a proof not built
yet (a key outside PROOFS): those are counted by key, not compared.
"""
import concurrent.futures
import os
import random
import re
import shutil
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402
import selfhost_fmt  # noqa: E402
import selfhost_front  # noqa: E402
import selfhost_names  # noqa: E402
import selfhost_types  # noqa: E402

ROOT = motlkit.ROOT
MOTLC = selfhost_names.MOTLC
SEED = 7

PROOF_CODES = selfhost_names.PROOF_CODES

# The proofs built so far, by key, and the type error that waits for them.
PROOFS = ('not_realtime', 'not_realtime.function', 'not_realtime.memory', 'not_realtime.device',
          'not_realtime.recurses', 'not_realtime.together', 'exclusive_access', 'exclusive_access.together',
          'together_call.result', 'together_call.builtin', 'handle_copy', 'handle_copy.source',
          'unproven_index', 'unproven_index.changeable', 'unproven_index.constant', 'unproven_index.expression',
          'unhandled_error.set_index', 'exclusive_access.holder', 'exclusive_access.lent',
          'handle_not_closed', 'handle_used_after_close', 'handle_used_after_close.slice',
          'handle_used_after_close.holder', 'handle_maybe_closed', 'handle_maybe_closed.short_circuit',
          'handle_closed_in_loop')


def is_proof(key):
    return key.split('.')[0] in PROOF_CODES or key == 'unhandled_error.set_index'


def proof_mutants(path, index, seed, out):
    """Copies of the program at path with a proof broken, in out."""
    with open(path, 'rb') as f:
        data = f.read()
    try:
        text = data.decode('utf-8')
    except UnicodeDecodeError:
        return []
    rng = random.Random('proofs %d %d' % (seed, index))
    made = []

    def keep(kind, new):
        if new == text:
            return
        name = os.path.join(out, '%04d-proof-%s.motl' % (index, kind))
        with open(name, 'w', encoding='utf-8', newline='') as f:
            f.write(new)
        made.append(name)

    def swap(kind, pattern, change, flags=re.M):
        found = list(re.finditer(pattern, text, flags))
        if found:
            m = rng.choice(found)
            keep(kind, text[:m.start()] + change(m) + text[m.end():])

    # a guard that no longer proves: `less` becomes `less_or_equal`
    swap('guard', r'\bless\(', lambda m: 'less_or_equal(')
    # a loop over one more
    swap('bound', r'until length\(', lambda m: 'until add(1, length(')
    # an index that can change
    swap('index', r'^( +)let ([a-z][a-z0-9_]*): u64 =', lambda m: '%smutable %s: u64 =' % m.groups())
    # a handle never closed
    swap('close', r'^ +(?:file_close|region_release|connection_close|listener_close)[a-z_]*\(sink [^\n]*\);\n',
         lambda m: '')
    # a function made real-time
    swap('realtime', r'^function ([a-z][a-z0-9_]*)$', lambda m: 'realtime function %s' % m.group(1))
    # an argument named twice, one changed
    swap('twice', r'\(edit ([a-z][a-z0-9_]*), ([a-z][a-z0-9_]*)\)', lambda m: '(edit %s, %s)' % (m.group(1),
                                                                                              m.group(1)))
    return made


def check(args):
    done = selfhost_names.run(args)
    return done


def compare(motlnames, path):
    """What motlc found at path, and None if motlnames agrees, else what
    differs. Found is ('clean', None), ('error', KEY) when compared in
    full, and ('beyond', KEY) for a proof not built yet."""
    theirs = check([MOTLC, 'check', path])
    if theirs[2] == 1:
        key = selfhost_types.key_of(theirs[1])
        if is_proof(key) and key not in PROOFS:
            return ('beyond', key), None
        found = ('error', key)
    elif theirs[2] == 0:
        found = ('clean', None)
    else:
        found = ('error', 'status %d' % theirs[2])
    mine = check([motlnames, '--check', path])
    stopped = re.match(rb'not a name error: ([a-z_]+)', mine[0])
    if mine[2] == 3 and stopped:
        # A parse or package error, which motlnames leaves to the front
        # packages' own harnesses: only its code is compared.
        code = stopped.group(1).decode()
        same = theirs[2] == 1 and selfhost_names.code_of(theirs[1]) == code
        return ('stopped', code), None if same else (path, 'code', mine[0], theirs[1])
    return found, selfhost_names.differs(mine, theirs, path)


def err_files():
    """Each `.err` file of corpus/fail with its program: the gate."""
    d = os.path.join(ROOT, 'corpus', 'fail')
    pairs = []
    for name in sorted(os.listdir(d)):
        if name.endswith('.err'):
            program = os.path.join(d, name[:-4] + '.motl')
            if os.path.exists(program):
                pairs.append((program, os.path.join(d, name)))
    return pairs


def err_matches(motlnames, pair):
    program, err = pair
    with open(err, 'rb') as f:
        want = f.read()
    mine = check([motlnames, '--check', program])
    return mine[1] == want and mine[2] == 1


def main(argv):
    seed = int(argv[argv.index('--seed') + 1]) if '--seed' in argv else SEED
    motlnames = selfhost_names.build()
    files = [f for f in selfhost_front.programs() if f.endswith('.motl')]
    corpus = [f for f in files if f.startswith(os.path.join(ROOT, 'corpus'))]
    folders = selfhost_names.packages()
    scratch = tempfile.mkdtemp(prefix='selfhost-proofs-')
    made = []
    for index, folder in enumerate(folders):
        made += selfhost_names.package_mutants(folder, index, seed, scratch)
    for index, path in enumerate(corpus):
        made += selfhost_fmt.mutants(path, index, seed, scratch)
        made += selfhost_names.name_mutants(path, index, seed, scratch)
        made += selfhost_types.type_mutants(path, index, seed, scratch)
        made += proof_mutants(path, index, seed, scratch)
    start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        pairs = err_files()
        gate = list(pool.map(lambda p: err_matches(motlnames, p), pairs))
        results = list(pool.map(lambda p: compare(motlnames, p), files + folders + made))
    seconds = time.perf_counter() - start
    missed = [program for (program, _), ok in zip(pairs, gate) if not ok]
    wrong = [w for _, w in results if w]
    for program in missed[:20]:
        print('.err differs: %s' % program)
    for path, name, a, b in wrong[:40]:
        mine, theirs = selfhost_front.first_difference(a, b)
        print('differs (%s): %s\n  motlnames %s\n  motlc     %s' % (name, path, mine, theirs))
    if '--codes' in argv:
        counts = {}
        for (kind, key), _ in results:
            if key:
                counts.setdefault((kind, key), 0)
                counts[(kind, key)] += 1
        for (kind, key) in sorted(counts, key=lambda k: (k[0], -counts[k])):
            print('  %-8s %-34s %5d' % (kind, key, counts[(kind, key)]))
    beyond = sum(1 for (k, _), _ in results if k == 'beyond')
    total = len(results)
    print('the gate: %d of %d .err files match' % (len(pairs) - len(missed), len(pairs)))
    print('motlnames --check: %d programs, %d packages and %d mutated copies: compared in full %d of %d (%d%%);'
          ' %d stop first at a proof not built yet; %d differ from motlc check (%.1f s)'
          % (len(files), len(folders), len(made), total - beyond, total, round(100 * (total - beyond) / max(total, 1)), beyond,
             len(wrong), seconds))
    if not os.environ.get('KEEP'):
        shutil.rmtree(scratch, ignore_errors=True)
    return 1 if wrong or missed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
