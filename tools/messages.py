"""Read MESSAGES.md and format errors from it, for the tools written in
Python (the emitted-C checker and the driver). The compilers have their own
generated tables."""
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_cache = None


def entries():
    """{key: (message template, help template)} from every [key] block."""
    global _cache
    if _cache is None:
        _cache = {}
        key = msg = None
        with open(os.path.join(ROOT, 'MESSAGES.md'), encoding='utf-8') as f:
            for line in f:
                line = line.rstrip('\n')
                m = re.match(r'^\[([a-z_.]+)\]', line)
                if m:
                    key, msg = m.group(1), None
                elif key and line.startswith('M: '):
                    msg = line[3:]
                elif key and line.startswith('H: ') and msg is not None:
                    _cache[key] = (msg, line[3:])
                    key = None
    return _cache


def fill(template, values):
    return re.sub(r'\$\{([a-z_]+)\}', lambda m: str(values[m.group(1)]), template)


def error(key, code, where, **values):
    """The two-line error text."""
    msg, help_ = entries()[key]
    return 'error: %s at %s: %s\n  help: %s\n' % (code, where, fill(msg, values), fill(help_, values))
