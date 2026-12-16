"""How flat the corpus is (SPEC.md section 17): a report; --nested --check is a check.

For each program it counts:

- wrapped: statements the stored form had to wrap past 40 characters;
- deep calls: statements with a call inside a call inside a call;
- deep blocks: lines more than three blocks in;
- wide: lines still wider than 40 characters.

    python3 -I tools/flatness.py              # the totals, and the 20 least flat files
    python3 -I tools/flatness.py FILE...      # those files, line by line
    python3 -I tools/flatness.py --nested     # nested calls in selfhost/
    python3 -I tools/flatness.py --nested --each     # and where each one is
    python3 -I tools/flatness.py --nested --check    # fails if there are any

Programs that test the nesting limit are left out: they are deep on purpose.

--nested holds the compiler in MotL to the house rule of the stored form:
at most one call inside another (SPEC.md section 17). It counts each
expression with a call two or more deep, `and(and(not(failing), x),
not(y))`: the calls inside a `make`'s fields count from the `make`, which
is not a call. With --check it fails if there are any; make check runs it so.
"""
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motlkit  # noqa: E402

WIDTH = 40


def depth_of_calls(text):
    """The deepest `(` in a line, outside strings and characters."""
    deepest = depth = 0
    quote = None
    for i, ch in enumerate(text):
        if quote:
            if ch == quote and text[i - 1] != '\\':
                quote = None
        elif ch in '"\'':
            quote = ch
        elif ch == '/' and text[i:i + 2] == '//':
            break
        elif ch == '(':
            depth += 1
            deepest = max(deepest, depth)
        elif ch == ')':
            depth -= 1
    return deepest


def nested_calls(text):
    """How many outermost calls in text hold a call that holds a call,
    outside strings and characters. A `make`'s parentheses are not a
    call's, so they add no depth."""
    count = depth = deepest = 0
    kinds = []
    quote = None
    for i, ch in enumerate(text):
        if quote:
            if ch == quote and text[i - 1] != '\\':
                quote = None
        elif ch in '"\'':
            quote = ch
        elif ch == '/' and text[i:i + 2] == '//':
            break
        elif ch == '(':
            before = text[:i].rstrip()
            made = before.split(' ')[-2:-1] == ['make'] or before.endswith(' make')
            kinds.append(not made)
            depth += 0 if made else 1
            deepest = max(deepest, depth)
        elif ch == ')' and kinds:
            if kinds.pop():
                depth -= 1
            if depth == 0 and not kinds:
                if deepest >= 3:
                    count += 1
                deepest = 0
        elif ch == ',' and depth == 0:
            # the next field of a make starts a new expression
            if deepest >= 3:
                count += 1
            deepest = 0
    return count


def selfhost_files():
    root = os.path.join(motlkit.ROOT, 'selfhost')
    for d, _, names in sorted(os.walk(root)):
        if '.build' in d:
            continue
        for name in sorted(names):
            if name.endswith('.motl'):
                yield os.path.join(d, name)


def nested(argv):
    """Each expression of selfhost/ with a call two or more deep."""
    paths = list(selfhost_files())
    found = [stored_statements(path) for path in paths]
    total = 0
    for path, each in zip(paths, found):
        for n, rows in each:
            count = nested_calls(' '.join(r.strip() for r in rows))
            if count:
                total += count
                if '--each' in argv or '--check' in argv:
                    print('%s:%d: %s' % (os.path.relpath(path, motlkit.ROOT), n, rows[0].strip()))
    print('selfhost: %d expressions with a call two or more deep' % total)
    if total and '--check' in argv:
        print('Name the inner results with `let`, so no call holds a call that holds a call.')
        return 1
    return 0


def stored_statements(path):
    """Each statement of a file already in the stored form, as statements()
    gives them, without running motlc fmt: a row two spaces further in than
    the row that starts its statement goes on that statement. make
    selfhost-fmt keeps selfhost/ in the stored form."""
    found = []
    start = 0
    with open(path) as f:
        for n, row in enumerate(f.read().split('\n'), start=1):
            code = row.strip()
            if not code or code.startswith('//'):
                continue
            indent = len(row) - len(row.lstrip(' '))
            if found and indent >= start + 2:
                found[-1][1].append(row)
            else:
                start = indent
                found.append((n, [row]))
    return found


def statements(path):
    """Each statement of the stored form: (first line number, its rows)."""
    motlc = os.path.join(motlkit.ROOT, 'rust', 'target', 'release', 'motlc')
    run = subprocess.run([motlc, 'fmt', '--indent', '1', '--width', str(WIDTH), '--origins', path],
                         capture_output=True, text=True)
    if run.returncode != 0:
        return []
    lines = run.stdout.split('\n')
    origins = lines[0].split()
    rows = lines[1:]
    found = []
    for n, (origin, row) in enumerate(zip(origins, rows), start=1):
        code = row.strip()
        if not code or code.startswith('//'):
            continue
        if origin == '0' and found:
            found[-1][1].append(row)
        else:
            found.append((n, [row]))
    return found


def measure(path):
    counts = {'wrapped': [], 'deep calls': [], 'deep blocks': [], 'wide': []}
    for n, rows in statements(path):
        if len(rows) > 1:
            counts['wrapped'].append(n)
        if depth_of_calls(' '.join(r.strip() for r in rows)) >= 3:
            counts['deep calls'].append(n)
        first = rows[0]
        if len(first) - len(first.lstrip(' ')) > 3:
            counts['deep blocks'].append(n)
        if any(len(r) > WIDTH for r in rows):
            counts['wide'].append(n)
    return counts


def corpus_files():
    root = os.path.join(motlkit.ROOT, 'corpus')
    for d, _, names in sorted(os.walk(root)):
        for name in sorted(names):
            if name.endswith('.motl') and 'nesting' not in name:
                yield os.path.join(d, name)


def main(argv):
    if argv and argv[0] == '--nested':
        return nested(argv[1:])
    if argv:
        for path in argv:
            for kind, lines in measure(path).items():
                if lines:
                    print('%s: %s at lines %s' % (path, kind, ', '.join(map(str, lines))))
        return 0
    totals = {}
    files = []
    for path in corpus_files():
        counts = measure(path)
        score = sum(len(v) for v in counts.values())
        files.append((score, os.path.relpath(path, motlkit.ROOT), counts))
        for kind, lines in counts.items():
            totals[kind] = totals.get(kind, 0) + len(lines)
    print('%d programs: %s' % (len(files), ', '.join('%s %d' % kv for kv in totals.items())))
    for score, path, counts in sorted(files, key=lambda f: -f[0])[:20]:
        if score:
            print('  %-50s %s' % (path, ' '.join('%d' % len(v) for v in counts.values())))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
