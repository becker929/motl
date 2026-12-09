"""How flat the corpus is (SPEC.md section 17): a report, not a check.

For each program it counts:

- wrapped: statements the stored form had to wrap past 40 characters;
- deep calls: statements with a call inside a call inside a call;
- deep blocks: lines more than three blocks in;
- wide: lines still wider than 40 characters.

    python3 -I tools/flatness.py              # the totals, and the 20 least flat files
    python3 -I tools/flatness.py FILE...      # those files, line by line

Programs that test the nesting limit are left out: they are deep on purpose.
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
