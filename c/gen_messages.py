"""Generate messages_table.c from MESSAGES.md.

    python3 -I gen_messages.py ../MESSAGES.md messages_table.c   (or: make messages)

Each [key] entry's M: and H: lines become one Template; the keyword rule's
lone H: line becomes KEYWORD_NAME_HELP. Text is copied byte for byte."""
import re, sys
src = open(sys.argv[1], encoding='utf-8').read()
entries = []; in_block = False; cur = None; kwhelp = None
for line in src.split('\n'):
    if line.startswith('```'):
        in_block = not in_block; continue
    if not in_block: continue
    m = re.match(r'^\[([a-z0-9_.]+)\]( \(name\))?$', line)
    if m:
        cur = {'key': m.group(1), 'name': bool(m.group(2))}; entries.append(cur); continue
    if line.startswith('M: '): cur['M'] = line[3:]
    elif line.startswith('H: '):
        if cur is None or 'H' in cur: kwhelp = line[3:]
        else: cur['H'] = line[3:]
def cstr(s):
    r = '"'
    for b in s.encode('utf-8'):
        ch = chr(b)
        if b >= 0x80 or b < 0x20: r += '\\%03o' % b
        elif ch in '\\"': r += '\\' + ch
        elif ch == '?': r += '\\?'
        else: r += ch
    return r + '"'
entries = [e for e in entries if e['key'] != 'key']
# Entries marked unused in MESSAGES.md have no text.
entries = [e for e in entries if 'M' in e or 'H' in e]
for e in entries: assert 'M' in e and 'H' in e, e
out = ['/* Message templates, transcribed mechanically from MESSAGES.md (sections 4',
       ' * to 7). Text is literal except ${name} placeholders. */',
       '#include "messages.h"', '', '#include <stddef.h>', '',
       'const Template TEMPLATES[] = {']
for e in entries:
    out.append('    {%s,\n     %s,\n     %s},' % (cstr(e['key']), cstr(e['M']), cstr(e['H'])))
out += ['    {NULL, NULL, NULL},', '};', '',
        '/* The keyword rule of section 6, for the entries marked (name). */',
        'const char *const KEYWORD_NAME_HELP =\n    %s;' % cstr(kwhelp)]
open(sys.argv[2], 'w').write('\n'.join(out) + '\n')
print(len(entries), [e['key'] for e in entries if e['name']], kwhelp)
