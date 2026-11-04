"""Regenerate ocaml/bin/nfc_data.ml from the Unicode data in unicode/.

    python3 -I ocaml/gen_nfc.py

SPEC.md section 2.1: each compiler builds its own NFC tables from
unicode/decompositions.txt, unicode/ccc.txt and unicode/compositions.txt.
The tables are sorted arrays, searched by bisection in ocaml/bin/nfc.ml.
"""
import os

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)


def rows(name):
    with open(os.path.join(ROOT, 'unicode', name), encoding='ascii') as f:
        return [line.rstrip('\n') for line in f if line.strip()]


def main():
    decomp = []
    for line in rows('decompositions.txt'):
        cp, _ccc, parts = line.split(';')
        decomp.append((int(cp, 16), [int(p, 16) for p in parts.split()]))
    ccc = []
    for line in rows('ccc.txt'):
        cp, cls = line.split(';')
        ccc.append((int(cp, 16), int(cls)))
    comp = []
    for line in rows('compositions.txt'):
        pair, composite = line.split(';')
        first, second = pair.split()
        comp.append((int(first, 16), int(second, 16), int(composite, 16)))
    decomp.sort()
    ccc.sort()
    comp.sort()
    out = ['(* Generated from unicode/*.txt by ocaml/gen_nfc.py. Do not edit by hand. *)', '',
           '(* (code point, one level of canonical decomposition), sorted *)',
           'let decompositions = [|']
    out += ['  (0x%X, [| %s |]);' % (cp, '; '.join('0x%X' % p for p in parts)) for cp, parts in decomp]
    out += ['|]', '', '(* (code point, canonical combining class), sorted *)', 'let ccc = [|']
    out += ['  (0x%X, %d);' % row for row in ccc]
    out += ['|]', '', '(* (first, second, composite), sorted by (first, second) *)', 'let compositions = [|']
    out += ['  (0x%X, 0x%X, 0x%X);' % row for row in comp]
    out.append('|]')
    with open(os.path.join(HERE, 'bin', 'nfc_data.ml'), 'w', encoding='ascii') as f:
        f.write('\n'.join(out) + '\n')
    print('%d decompositions, %d classes, %d compositions' % (len(decomp), len(ccc), len(comp)))


if __name__ == '__main__':
    main()
