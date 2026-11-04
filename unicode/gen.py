"""Write the NFC data files from Python's Unicode database.

    python3 -I unicode/gen.py

The files are checked in. Regenerate only when changing the Unicode version,
which must stay 13.0.0 (SPEC.md section 2.1) unless the spec changes too.
"""
import os
import sys
import unicodedata

HERE = os.path.dirname(os.path.abspath(__file__))
if unicodedata.unidata_version != '13.0.0':
    sys.exit('need Unicode 13.0.0 data, this Python has ' + unicodedata.unidata_version)


def hangul(cp):
    return 0xAC00 <= cp <= 0xD7A3


decomp = []
ccc = []
comp = []
for cp in range(0x110000):
    if 0xD800 <= cp <= 0xDFFF:
        continue
    ch = chr(cp)
    cls = unicodedata.combining(ch)
    if cls:
        ccc.append('%04X;%d' % (cp, cls))
    d = unicodedata.decomposition(ch)
    if d and not d.startswith('<') and not hangul(cp):
        parts = [int(x, 16) for x in d.split()]
        decomp.append('%04X;%d;%s' % (cp, cls, ' '.join('%04X' % p for p in parts)))
        # A primary composite: a two-part decomposition that NFC recomposes.
        if len(parts) == 2 and unicodedata.normalize('NFC', chr(parts[0]) + chr(parts[1])) == ch:
            comp.append('%04X %04X;%04X' % (parts[0], parts[1], cp))

for name, lines in (('decompositions.txt', decomp), ('ccc.txt', ccc), ('compositions.txt', comp)):
    with open(os.path.join(HERE, name), 'w') as f:
        f.write('\n'.join(lines) + '\n')
    print(name, len(lines))
