"""Shared pieces for the corpus runner and the playground: where each
compiler lives, how to compile MotL to C, how to build and run the C."""
import os
import re
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, 'build')
RUNTIME = os.path.join(ROOT, 'runtime')

COMPILERS = {
    'rust': os.path.join(ROOT, 'rust', 'target', 'release', 'motlc'),
}
# Rust is the one compiler (ROADMAP.md, phase 2). The C and OCaml
# compilers, frozen at v0.2, live in git history.
ORDER = ['rust']
DEFAULT = 'rust'

# Not a compiler: the reference interpreter, `motlc run` (ROADMAP.md step 8).
# It checks a program as the compiler does, then runs it in-process, with no
# clang. The corpus runner calls it `interp`.
INTERPRETER = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc')

# SPEC.md section 14.1: the one fixed set of flags.
CFLAGS = ['-std=c99', '-O2', '-ffp-contract=off', '-Wall', '-Wextra', '-Werror',
          '-fsanitize=undefined,address', '-fno-sanitize-recover=all',
          '-fsanitize-address-use-after-return=never']

# SPEC.md section 14.1: what a program that uses the audio device or MIDI
# (sections 9.8 and 9.9) also links, after runtime/motl_audio.c.
AUDIO_FRAMEWORKS = ['-framework', 'AudioToolbox', '-framework', 'CoreAudio', '-framework', 'CoreMIDI',
                    '-framework', 'CoreFoundation']

TIMEOUT = 10


def available():
    return [name for name in ORDER if os.path.exists(COMPILERS[name])]


def runtime_object():
    """Build runtime/motl_rt.c once with the fixed flags; rebuild when it changes."""
    os.makedirs(BUILD, exist_ok=True)
    obj = os.path.join(BUILD, 'motl_rt.o')
    srcs = [os.path.join(RUNTIME, 'motl_rt.c'), os.path.join(RUNTIME, 'motl_rt.h')]
    if not os.path.exists(obj) or os.path.getmtime(obj) < max(os.path.getmtime(s) for s in srcs):
        subprocess.run(['clang', *CFLAGS, '-I', RUNTIME, '-c', srcs[0], '-o', obj], check=True)
    return obj


def audio_object():
    """Build runtime/motl_audio.c once with the fixed flags, as runtime_object
    does motl_rt.c."""
    os.makedirs(BUILD, exist_ok=True)
    obj = os.path.join(BUILD, 'motl_audio.o')
    srcs = [os.path.join(RUNTIME, 'motl_audio.c'), os.path.join(RUNTIME, 'motl_audio.h')]
    if not os.path.exists(obj) or os.path.getmtime(obj) < max(os.path.getmtime(s) for s in srcs):
        subprocess.run(['clang', *CFLAGS, '-I', RUNTIME, '-c', srcs[0], '-o', obj], check=True)
    return obj


def audio_functions():
    """The C functions runtime/motl_audio.h declares."""
    with open(os.path.join(RUNTIME, 'motl_audio.h'), encoding='utf-8') as f:
        return set(re.findall(r'\b(motl_[a-z0-9_]+)\(', f.read()))


def uses_audio(c_text):
    """Whether emitted C calls a function of the audio device or MIDI
    (SPEC.md sections 9.8 and 9.9), and so links runtime/motl_audio.c and
    AUDIO_FRAMEWORKS (section 14.1). Using only the type `midi_message`
    links nothing."""
    names = audio_functions()
    return any(n in names for n in re.findall(r'\b(motl_[a-z0-9_]+)\s*\(', c_text))


def compile_motl(compiler, src, out_c, mode=None):
    """Compile a file or package. mode is None (a single file), 'build' or
    'test'. Returns (ok, error) where error is (code, line, col, full stderr
    text, path) or None; path is '' for a single file."""
    args = [src, '-o', out_c] if mode is None else [mode, src, '-o', out_c]
    try:
        p = subprocess.run([COMPILERS[compiler], *args], capture_output=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return False, ('compiler_timeout', 0, 0, 'compiler took longer than %d s' % TIMEOUT, '')
    if p.returncode == 0:
        return True, None
    text = p.stderr.decode('utf-8', 'replace')
    first = text.split('\n')[0] if text else ''
    if p.returncode == 1 and first.startswith('error: ') and ' at ' in first:
        code, rest = first[len('error: '):].split(' at ', 1)
        where = rest.split(': ', 1)[0].split(':')
        path = ':'.join(where[:-2]) if len(where) > 2 else ''
        try:
            return False, (code, int(where[-2]), int(where[-1]), text, path)
        except (ValueError, IndexError):
            pass
    return False, ('compiler_crash', 0, 0, 'status %d: %s' % (p.returncode, text[:500]), '')


def parse_error(text):
    """The (code, line, col, text, path) of a two-line compile error, or None."""
    first = text.split('\n')[0] if text else ''
    if first.startswith('error: ') and ' at ' in first:
        code, rest = first[len('error: '):].split(' at ', 1)
        where = rest.split(': ', 1)[0].split(':')
        path = ':'.join(where[:-2]) if len(where) > 2 else ''
        try:
            return (code, int(where[-2]), int(where[-1]), text, path)
        except (ValueError, IndexError):
            pass
    return None


def stdin_args(given):
    """subprocess.run's arguments for standard input: the bytes given, or
    nothing at all."""
    return {'stdin': subprocess.DEVNULL} if given is None else {'input': given}


def interpret(src, mode=None, timeout=TIMEOUT, cwd=None, args=(), given=None):
    """Check and run a file or package in the interpreter, `motlc run`;
    mode 'test' runs its tests. Standard input is `given` (bytes), or
    empty. Returns (status, stdout_bytes, stderr_text); status None means
    timeout."""
    command = ['run', '--test', src] if mode == 'test' else ['run', src, *args]
    try:
        p = subprocess.run([INTERPRETER, *command], capture_output=True, timeout=timeout, cwd=cwd,
                           **stdin_args(given))
    except subprocess.TimeoutExpired as e:
        return None, e.stdout or b'', 'timed out after %d s' % timeout
    return p.returncode, p.stdout, p.stderr.decode('utf-8', 'replace')


def build_c(c_file, exe):
    """Returns (ok, clang_output)."""
    with open(c_file, encoding='utf-8', errors='replace') as f:
        audio = [audio_object(), *AUDIO_FRAMEWORKS] if uses_audio(f.read()) else []
    p = subprocess.run(['clang', *CFLAGS, '-I', RUNTIME, c_file, runtime_object(), *audio, '-o', exe],
                       capture_output=True, timeout=60)
    return p.returncode == 0, p.stderr.decode('utf-8', 'replace')


def run_exe(exe, timeout=TIMEOUT, cwd=None, args=(), given=None):
    """Standard input is `given` (bytes), or empty. Returns (status,
    stdout_bytes, stderr_text). status None means timeout."""
    try:
        p = subprocess.run([exe, *args], capture_output=True, timeout=timeout, cwd=cwd, **stdin_args(given))
    except subprocess.TimeoutExpired as e:
        return None, e.stdout or b'', 'timed out after %d s' % timeout
    return p.returncode, p.stdout, p.stderr.decode('utf-8', 'replace')


def arguments(src):
    """A single file's program arguments: its second line, if that is
    `// arguments: A B ...` (words split at spaces). Packages have none."""
    if os.path.isdir(src):
        return []
    with open(src, 'rb') as f:
        f.readline()
        second = f.readline().decode('ascii', 'replace').strip()
    prefix = '// arguments: '
    return second[len(prefix):].split() if second.startswith(prefix) else []


def standard_input(src):
    """A single file's standard input: the bytes of NAME.in beside it, or
    None for none (empty). Packages have none."""
    path = src[:-5] + '.in'
    if os.path.isdir(src) or not os.path.exists(path):
        return None
    with open(path, 'rb') as f:
        return f.read()


def expectation(src):
    """Parse a corpus file's first line, or a package's `expect` file:
    ('exit', n) | ('error', code, line, col, path) | ('trap', kind) | ('test', status) | None."""
    with open(src, 'rb') as f:
        first = f.readline().decode('ascii', 'replace').strip()
    if os.path.basename(src) == 'expect':
        first = '// expect: ' + first
    if not first.startswith('// expect: '):
        return None
    parts = first[len('// expect: '):].split()
    if parts[0] == 'error' and parts[2].count(':') == 2:
        path, line, col = parts[2].split(':')
        return ('error', parts[1], int(line), int(col), path)
    if parts[0] == 'exit':
        return ('exit', int(parts[1]))
    if parts[0] == 'error':
        line, _, col = parts[2].partition(':')
        return ('error', parts[1], int(line), int(col) if col else None, '')
    if parts[0] == 'trap':
        return ('trap', parts[1])
    if parts[0] == 'test':
        return ('test', int(parts[1]))
    return None
