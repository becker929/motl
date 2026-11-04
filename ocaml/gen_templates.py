"""Regenerate ocaml/bin/templates.ml from MESSAGES.md.

    python3 -I ocaml/gen_templates.py

Every [key] entry becomes (key, (name_rule, message, help)), with the text
after `M: ` and `H: ` copied byte for byte. The keyword help line of the
(name) rule is extracted too.
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)


def main():
    lines = open(os.path.join(ROOT, 'MESSAGES.md'), encoding='utf-8').read().split('\n')
    entries, key, message, keyword_help = [], None, None, None
    name_rule = False
    for line in lines:
        m = re.match(r'^\[([a-z0-9_.]+)\]( \(name\))?$', line)
        if m:
            key, name_rule, message = m.group(1), bool(m.group(2)), None
        elif line.startswith('M: ') and key:
            message = line[3:]
        elif line.startswith('H: '):
            if key and message is not None:
                entries.append((key, name_rule, message, line[3:]))
                key = None
            elif keyword_help is None and '${found} is a keyword' in line:
                keyword_help = line[3:]
    assert keyword_help, 'keyword help line not found'
    for e in entries:
        assert '|}' not in e[2] + e[3], e[0]

    def q(s):
        return '{|' + s + '|}'

    out = ['(* Generated from MESSAGES.md by ocaml/gen_templates.py:',
           '   [key, ((name) rule, message, help)]. Do not edit by hand. *)', '',
           'let keyword_help = ' + q(keyword_help), '', 'let table = [']
    out += ['  (%s, (%s, %s, %s));' % (q(k), 'true' if n else 'false', q(m), q(h))
            for k, n, m, h in entries]
    out.append(']')
    with open(os.path.join(HERE, 'bin', 'templates.ml'), 'w', encoding='utf-8') as f:
        f.write('\n'.join(out) + '\n')
    print('%d templates' % len(entries))


if __name__ == '__main__':
    main()
