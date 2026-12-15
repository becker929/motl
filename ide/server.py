"""MotL IDE server.

    python3 -I ide/server.py [PORT]      # default 8850, binds 127.0.0.1

Two file roots:
    workspace   ~/Desktop/motl/workspace, your packages (not in git)
    motl        the MotL repo itself: spec, compilers, runtime, tools, corpus

Endpoints (JSON):
    GET  /api/tree?root=R                 the root's files and folders
    GET  /api/file?root=R&path=P          {text} or {error}
    PUT  /api/file {root, path, text}     save
    POST /api/new {root, path, kind}      kind: file | folder | package (workspace)
    POST /api/rename {root, path, to}     workspace only
    POST /api/delete {root, path}         workspace only
    POST /api/format {text, stored | indent, width}  the stored form, or a view
    POST /api/check {files, package, test}  a file's or a package's first error
    POST /api/run {root, path, compilers} build and run a file or package with each compiler
    POST /api/test {root, path, compiler} build and run its tests
    POST /api/debug {action, ...}         start, command and stop debug sessions
    POST /api/job {kind}                  start a repo job (make all, make test ...)
    GET  /api/job?id=N                    its output so far

Two more pages share the server, linked from the IDE's file drawer:
    /critique/             the v0.2 design critique, ide/pages/critique/
    /progress/             epoch progress, ide/progress.py (and data.json)

The page checks and formats code itself, with build/motlc.wasm (`make wasm`;
rust/README.md, "WebAssembly"), served at /motlc.wasm. /api/check and
/api/format do the same work here, for a browser that can't run it.

Anyone who can reach the server can edit these files and run programs, so it
binds 127.0.0.1 only; `tailscale serve` publishes it to your own tailnet.
"""
import gzip
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, 'tools'))
sys.path.insert(0, HERE)
import motl  # noqa: E402
import motlkit  # noqa: E402
import progress  # noqa: E402

ROOTS = {'workspace': os.path.join(ROOT, 'workspace'), 'motl': ROOT}
HIDDEN = {'.git', '.build', '_build', 'target', 'build', '__pycache__', '.DS_Store', 'workspace', 'node_modules'}
MAX_FILE = 2 * 1024 * 1024
MAX_OUTPUT = 256 * 1024
RUN_TIMEOUT = 10
TEST_TIMEOUT = 60
busy = threading.BoundedSemaphore(3)

STATIC = {'/': ('index.html', 'text/html; charset=utf-8'),
          '/ide.js': ('ide.js', 'text/javascript; charset=utf-8'),
          '/highlight.js': ('highlight.js', 'text/javascript; charset=utf-8'),
          '/wasi.js': ('wasi.js', 'text/javascript; charset=utf-8'),
          '/motlc.js': ('motlc.js', 'text/javascript; charset=utf-8'),
          '/ide.css': ('ide.css', 'text/css; charset=utf-8'),
          '/critique/': ('pages/critique/index.html', 'text/html; charset=utf-8')}
# Pages without their trailing slash, so relative links in them work.
SLASH = {'/critique', '/progress'}
# The compiler for the page, as `make wasm` builds it, and the same program
# built for this Mac, for /api/check.
WASM = os.path.join(ROOT, 'build', 'motlc.wasm')
MOTLC_WASM = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc_wasm')


class Bad(Exception):
    pass


def resolve(root, path, must_exist=True):
    """An absolute path inside a root, or Bad. Refuses .. and symlinks out."""
    if root not in ROOTS:
        raise Bad('unknown root')
    base = os.path.realpath(ROOTS[root])
    path = (path or '').strip('/')
    if any(part in ('..', '') for part in path.split('/')) and path:
        raise Bad('bad path')
    full = os.path.realpath(os.path.join(base, path)) if path else base
    if full != base and not full.startswith(base + os.sep):
        raise Bad('outside the root')
    if must_exist and not os.path.exists(full):
        raise Bad('no such file')
    return full


def tree(root):
    base = ROOTS[root]
    os.makedirs(base, exist_ok=True)

    def walk(d, rel):
        items = []
        try:
            names = sorted(os.listdir(d), key=lambda n: (not os.path.isdir(os.path.join(d, n)), n.lower()))
        except OSError:
            return items
        for n in names:
            if n in HIDDEN or (n.startswith('.') and n not in ('.gitignore',)):
                continue
            full = os.path.join(d, n)
            r = rel + '/' + n if rel else n
            if os.path.isdir(full):
                node = {'name': n, 'path': r, 'dir': True, 'children': walk(full, r)}
                if os.path.exists(os.path.join(full, 'motl.toml')):
                    node['package'] = True
                items.append(node)
            else:
                items.append({'name': n, 'path': r, 'size': os.path.getsize(full)})
        return items
    return walk(base, '')


def read_text(full):
    if os.path.getsize(full) > MAX_FILE:
        return {'error': 'This file is over 2 MB, too big to open here.'}
    raw = open(full, 'rb').read()
    try:
        return {'text': raw.decode('utf-8')}
    except UnicodeDecodeError:
        return {'error': 'This file isn\'t UTF-8 text.'}


TOML = 'name = "%s"\nkind = "%s"\nstack_budget = 262144\nlexicons = [%s]\n'
# A package named after a target program starts with that target's lexicons.
TARGET_LEXICONS = {'http_server': ['net'], 'graph_search': ['graph'], 'game_loop': ['time'],
                   'mp3_to_wav': ['audio'], 'wav_tools': ['audio', 'math'],
                   'render': ['audio', 'math'], 'effects': ['audio', 'math', 'time'], 'parser': ['parse'],
                   'realtime': ['audio', 'math', 'time'], 'engine': ['audio', 'math', 'time'],
                   'song': ['audio', 'math', 'time']}
MAIN = ('function main\n print(text: "hello\\n");\nend function\n\n'
        'test "hello runs"\n expect(condition: true);\nend test\n')
LIB = ('public function double takes view value: i64 returns i64\n return multiply(value, 2);\nend function\n\n'
       'test "doubles"\n expect_equal(got: double(value: 21), expected: 42);\nend test\n')


def new_item(root, path, kind):
    full = resolve(root, path, must_exist=False)
    if os.path.exists(full):
        raise Bad('That name is taken.')
    if kind == 'folder':
        os.makedirs(full)
    elif kind == 'file':
        os.makedirs(os.path.dirname(full), exist_ok=True)
        text = ''
        if full.endswith('.motl'):
            text = 'public function hello\n print(text: "hello\\n");\nend function\n'
        open(full, 'w').write(text)
    elif kind in ('program', 'library'):
        if root != 'workspace':
            raise Bad('Packages go in the workspace.')
        name = os.path.basename(full)
        if not re.fullmatch(r'(?=[a-z0-9_]{2,31}$)[a-z][a-z0-9]*(?:_[a-z0-9]+)*', name):
            raise Bad('A package name follows the rules for names: lowercase letters, digits and single underscores, 2 to 31 characters.')
        os.makedirs(os.path.join(full, 'src'))
        lexicons = ', '.join('"%s"' % n for n in TARGET_LEXICONS.get(name, []))
        open(os.path.join(full, 'motl.toml'), 'w').write(TOML % (name, kind, lexicons))
        open(os.path.join(full, 'src', 'main.motl'), 'w').write(MAIN if kind == 'program' else LIB)
    else:
        raise Bad('unknown kind')


def package_of(full):
    """The package directory containing a file, or None."""
    d = full if os.path.isdir(full) else os.path.dirname(full)
    while True:
        if os.path.exists(os.path.join(d, 'motl.toml')):
            return d
        parent = os.path.dirname(d)
        if parent == d or not parent.startswith(ROOT):
            return None
        d = parent


def target_of(root, path):
    """What to build for a path: its package, or the single .motl file."""
    full = resolve(root, path)
    pkg = package_of(full)
    if pkg:
        return pkg
    if full.endswith('.motl'):
        return full
    raise Bad('Open a .motl file or a package to run it.')


def assembly(c_file):
    """ARM64 assembly for the emitted C, without sanitizers so it stays readable."""
    p = subprocess.run(['clang', '-std=c99', '-O2', '-ffp-contract=off', '-I', motlkit.RUNTIME,
                        '-S', '-o', '-', c_file], capture_output=True, timeout=30)
    if p.returncode != 0:
        return ''
    lines = p.stdout.decode('utf-8', 'replace').split('\n')
    keep = [ln for ln in lines if not ln.lstrip().startswith(('.cfi_', '.loh', '; -- ', '.build_version'))]
    return '\n'.join(keep)


def parse_error(text, target):
    """{code, file, line, col, message, help, raw} from a two-line error."""
    lines = text.rstrip('\n').split('\n')
    out = {'raw': text, 'message': lines[0], 'help': '', 'code': '', 'file': '', 'line': 0, 'col': 0}
    m = re.match(r'error: ([a-z_]+) at (?:(.+):)?([0-9]+):([0-9]+): (.*)$', lines[0])
    if m:
        out.update(code=m.group(1), line=int(m.group(3)), col=int(m.group(4)), message=m.group(5))
        rel = m.group(2)
        if rel and os.path.isdir(target):
            out['file'] = os.path.join(target, rel)
        elif os.path.isfile(target) and not rel:
            out['file'] = target
    for ln in lines[1:]:
        if ln.strip().startswith('help: '):
            out['help'] = ln.strip()[len('help: '):]
    return out


def rel_to_roots(full):
    """(root, path) for an absolute path, preferring the workspace."""
    for root in ('workspace', 'motl'):
        base = os.path.realpath(ROOTS[root])
        f = os.path.realpath(full)
        if f.startswith(base + os.sep):
            return root, f[len(base) + 1:]
    return None, full


def run_one(compiler, target, debug=False):
    result = {'compiler': compiler}
    r = motl.build(target, compiler, 'build', debug)
    if os.path.exists(r['c']):
        result['c'] = open(r['c'], encoding='utf-8', errors='replace').read()
    if not r['ok']:
        if r['stage'] == 'compile' and r['error'].startswith('error: '):
            e = parse_error(r['error'], target)
            e['root'], e['path'] = rel_to_roots(e['file']) if e['file'] else (None, '')
            result.update(outcome='error', **e)
        else:
            result.update(outcome='build_failed', stage=r['stage'], message=r['error'][:6000])
        return result
    result['asm'] = assembly(r['c'])
    status, out, errtext = motlkit.run_exe(r['exe'], timeout=RUN_TIMEOUT, cwd=motl.program_dir(target))
    result['stdout'] = out[:MAX_OUTPUT].decode('utf-8', 'replace')
    result['truncated'] = len(out) > MAX_OUTPUT
    result['stderr'] = errtext[:8000]
    if status is None:
        result.update(outcome='timeout', message='stopped after %d s' % RUN_TIMEOUT)
    elif status == 101 and errtext.startswith('trap: '):
        result.update(outcome='trap', trap=errtext.split('\n')[0][len('trap: '):])
    elif errtext.strip() and status not in range(0, 256):
        result.update(outcome='crash', status=status, message=errtext[:4000])
    else:
        result.update(outcome='exit', status=status)
    return result


def summary(r):
    """The part of a result that all compilers must agree on."""
    if r['outcome'] == 'error':
        return ('error', r['raw'])
    return (r['outcome'], r.get('status'), r.get('trap'), r.get('stdout'))


def run_all(target, compilers):
    with busy:
        compilers = [c for c in compilers if c in motlkit.available()] or motlkit.available()
        results = {}
        threads = [threading.Thread(target=lambda c=c: results.__setitem__(c, run_one(c, target))) for c in compilers]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        ordered = [results[c] for c in compilers]
        return {'results': ordered, 'agree': len({summary(r) for r in ordered}) <= 1,
                'missing': [c for c in motlkit.ORDER if c not in motlkit.available()], 'target': target}


TEST_LINE = re.compile(r'^(ok  |FAIL) (.*)$')
WHERE = re.compile(r' at (?:(.+?):)?([0-9]+):([0-9]+)')


def run_tests(target, compiler):
    with busy:
        r = motl.build(target, compiler, 'test')
        if not r['ok']:
            if r['stage'] == 'compile' and r['error'].startswith('error: '):
                e = parse_error(r['error'], target)
                e['root'], e['path'] = rel_to_roots(e['file']) if e['file'] else (None, '')
                return {'outcome': 'error', **e}
            return {'outcome': 'build_failed', 'stage': r['stage'], 'message': r['error'][:6000]}
        status, out, errtext = motlkit.run_exe(r['exe'], timeout=TEST_TIMEOUT, cwd=motl.program_dir(target))
        text = out.decode('utf-8', 'replace')
        tests, current = [], None
        for line in text.split('\n'):
            m = TEST_LINE.match(line)
            if m:
                current = {'ok': m.group(1) == 'ok  ', 'name': m.group(2), 'detail': '', 'index': len(tests)}
                tests.append(current)
            elif line.startswith('     ') and current and not current['ok']:
                current['detail'] += line[5:] + '\n'
                w = WHERE.search(line)
                if w and 'file' not in current:
                    rel = w.group(1)
                    full = os.path.join(target, rel) if rel else target
                    current['root'], current['path'] = rel_to_roots(full)
                    current['line'] = int(w.group(2))
        if status is None:
            return {'outcome': 'timeout', 'output': text, 'tests': tests}
        return {'outcome': 'tests', 'status': status, 'output': text, 'tests': tests, 'stderr': errtext[:4000],
                'exe': r['exe']}


# ---------------------------------------------------------------- debugging

class Debug:
    """One lldb helper process (ide/debugger.py) per session."""
    LLDB_PATH = None

    def __init__(self, exe, args, cwd, breakpoints):
        if Debug.LLDB_PATH is None:
            Debug.LLDB_PATH = subprocess.run(['lldb', '-P'], capture_output=True, text=True).stdout.strip()
        env = dict(os.environ, MOTL_LLDB_PATH=Debug.LLDB_PATH)
        self.out = tempfile.NamedTemporaryFile(prefix='motl-debug-', suffix='.out', delete=False).name
        # macOS won't let lldb launch a program stored under ~/Desktop (its
        # privacy protection holds the launch forever), so debug a copy.
        self.copy_dir = tempfile.mkdtemp(prefix='motl-debug-')
        copy = os.path.join(self.copy_dir, os.path.basename(exe))
        shutil.copy2(exe, copy)
        exe = copy
        self.proc = subprocess.Popen(['/usr/bin/python3', '-I', os.path.join(HERE, 'debugger.py')],
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env, text=True)
        self.lock = threading.Lock()
        self.last = time.time()
        self.first = self.send({'cmd': 'launch', 'exe': exe, 'args': args, 'cwd': cwd, 'output': self.out,
                                'breakpoints': breakpoints, 'stop_at_main': True})

    def send(self, cmd):
        with self.lock:
            self.last = time.time()
            if self.proc.poll() is not None:
                return {'status': 'exited', 'message': 'the debugger has ended'}
            self.proc.stdin.write(json.dumps(cmd) + '\n')
            self.proc.stdin.flush()
            line = self.proc.stdout.readline()
            state = json.loads(line) if line else {'status': 'error', 'message': 'the debugger stopped answering'}
        try:
            state['output'] = open(self.out, encoding='utf-8', errors='replace').read()[-MAX_OUTPUT:]
        except OSError:
            state['output'] = ''
        for f in state.get('frames', []):
            f['root'], f['path'] = rel_to_roots(f['file'])
        if state.get('file'):
            state['root'], state['path'] = rel_to_roots(state['file'])
        return state

    def close(self):
        try:
            self.send({'cmd': 'stop'})
        except (OSError, ValueError):
            pass
        self.proc.kill()
        try:
            os.unlink(self.out)
        except OSError:
            pass
        shutil.rmtree(self.copy_dir, ignore_errors=True)


sessions = {}
session_ids = iter(range(1, 1 << 30))


def breakpoint_paths(bps):
    out = []
    for bp in bps or []:
        try:
            out.append([resolve(bp['root'], bp['path']), int(bp['line'])])
        except (Bad, KeyError, ValueError, TypeError):
            pass
    return out


def debug(req):
    action = req.get('action')
    if action == 'start':
        target = target_of(req['root'], req['path'])
        compiler = req.get('compiler', motlkit.DEFAULT)
        mode = 'test' if req.get('test') is not None else 'build'
        r = motl.build(target, compiler, mode, debug=True)
        if not r['ok']:
            if r['stage'] == 'compile' and r['error'].startswith('error: '):
                e = parse_error(r['error'], target)
                e['root'], e['path'] = rel_to_roots(e['file']) if e['file'] else (None, '')
                return {'status': 'error', 'build_error': e}
            return {'status': 'error', 'message': r['error'][:6000]}
        args = ['--one', str(int(req['test']))] if mode == 'test' else []
        for sid, s in list(sessions.items()):  # one session at a time
            s.close()
            del sessions[sid]
        s = Debug(r['exe'], args, motl.program_dir(target), breakpoint_paths(req.get('breakpoints')))
        sid = next(session_ids)
        sessions[sid] = s
        return dict(s.first, id=sid)
    sid = int(req.get('id', 0))
    s = sessions.get(sid)
    if not s:
        return {'status': 'exited', 'message': 'This debug session has ended.'}
    if action == 'stop':
        s.close()
        del sessions[sid]
        return {'status': 'exited', 'message': 'stopped', 'id': sid}
    if action == 'breakpoints':
        return dict(s.send({'cmd': 'breakpoints', 'breakpoints': breakpoint_paths(req.get('breakpoints'))}), id=sid)
    if action in ('continue', 'next', 'step', 'out', 'pause', 'state'):
        return dict(s.send({'cmd': action}), id=sid)
    raise Bad('unknown debug action')


def reap_sessions():
    while True:
        time.sleep(60)
        for sid, s in list(sessions.items()):
            if time.time() - s.last > 1800:
                s.close()
                sessions.pop(sid, None)


# ---------------------------------------------------------------- repo jobs

JOBS = {
    'build': ['make', 'all'],
    'test': ['make', 'test'],
    'rust': ['make', 'rust'],
    'runtime_test': ['python3', '-I', 'runtime/test/gen_tests.py'],
    'checker_test': ['python3', '-I', 'tools/test_check_c.py'],
    'kernel_test': ['make', 'kernel'],
    'check_targets': ['python3', '-I', '-u', 'targets/check.py', 'all', ROOTS['workspace']],
}
jobs = {}
job_ids = iter(range(1, 1 << 30))


def start_job(kind):
    if kind not in JOBS:
        raise Bad('unknown job')
    for j in jobs.values():
        if j['kind'] == kind and j['status'] == 'running':
            return j['id']
    jid = next(job_ids)
    job = {'id': jid, 'kind': kind, 'status': 'running', 'output': '', 'command': ' '.join(JOBS[kind])}
    jobs[jid] = job

    def work():
        p = subprocess.Popen(JOBS[kind], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        for line in p.stdout:
            job['output'] = (job['output'] + line)[-MAX_OUTPUT:]
        job['status'] = 'done'
        job['exit'] = p.wait()
    threading.Thread(target=work, daemon=True).start()
    return jid


# ---------------------------------------------------------------- format

def format_text(req):
    """SPEC.md section 4.1. With `stored`, the stored form of `text`, which
    is what a file holds. Otherwise a view of it: `indent` spaces a block,
    lines wrapped at `width` (0 for none), and `lines`, for each line of the
    view the line of `text` it begins (0 for a blank or continued line).
    A text that doesn't parse comes back as it is, with `parsed` false."""
    text = req.get('text')
    if not isinstance(text, str) or len(text) > MAX_FILE:
        raise Bad('expected text')
    if '\n// format: off\n' in text:
        return {'parsed': False, 'text': text}
    try:
        if req.get('stored'):
            args = ['--print', '-']
        else:
            indent = min(max(int(req.get('indent') or 1), 1), 8)
            width = int(req.get('width') or 0)
            args = ['--indent', str(indent), '--origins', '-'] + (['--width', str(width)] if width >= 20 else [])
    except (TypeError, ValueError):
        raise Bad('expected numbers for indent and width')
    p = subprocess.run([motlkit.COMPILERS['rust'], 'fmt', *args], input=text, capture_output=True, text=True,
                       timeout=30)
    if p.returncode != 0 or not p.stdout:
        return {'parsed': False, 'text': text}
    if req.get('stored'):
        return {'parsed': True, 'text': p.stdout}
    origins, out = p.stdout.split('\n', 1)
    return {'parsed': True, 'text': out, 'lines': [int(n) for n in origins.split()]}


def check(req):
    """What the page's own check gives, for a browser that can't run it: the
    native motlc_wasm on the same files. `files` maps paths to text: one
    .motl file, or with `package` a package's motl.toml, glossary.txt and
    src/ files. `test` checks as `motlc test` does. Returns {status, stderr}:
    0, or 1 with the two lines of SPEC.md section 1."""
    files = req.get('files')
    if not isinstance(files, dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in files.items()):
        raise Bad('expected files')
    if sum(len(v) for v in files.values()) > MAX_FILE:
        raise Bad('request too large')
    args = ['check'] + (['--test'] if req.get('test') else [])
    if req.get('package'):
        args.append('--package')
        data = b''
        for path, text in files.items():
            body = text.encode('utf-8')
            data += path.encode('utf-8') + b'\n' + str(len(body)).encode() + b'\n' + body
    elif len(files) == 1:
        data = next(iter(files.values())).encode('utf-8')
    else:
        raise Bad('expected one file, or a package')
    if not os.path.exists(MOTLC_WASM):
        raise Bad('The compiler is not built yet. Use Build compilers under MotL source.')
    p = subprocess.run([MOTLC_WASM, *args], input=data, capture_output=True, timeout=30)
    return {'status': p.returncode, 'stderr': p.stderr.decode('utf-8', 'replace')}


# ---------------------------------------------------------------- HTTP

class Handler(http.server.BaseHTTPRequestHandler):
    def send(self, code, body, kind='application/json'):
        data = body if isinstance(body, bytes) else json.dumps(body).encode('utf-8')
        self.send_response(code)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        length = int(self.headers.get('Content-Length') or 0)
        if length > MAX_FILE + 4096:
            raise Bad('request too large')
        try:
            return json.loads(self.rfile.read(length) or b'{}')
        except ValueError:
            raise Bad('expected JSON')

    def handle_api(self, method):
        url = urllib.parse.urlparse(self.path)
        q = {k: v[0] for k, v in urllib.parse.parse_qs(url.query).items()}
        p = url.path
        if method == 'GET' and p == '/api/tree':
            return {'tree': tree(q.get('root', 'workspace'))}
        if method == 'GET' and p == '/api/file':
            return read_text(resolve(q.get('root'), q.get('path')))
        if method == 'GET' and p == '/api/job':
            j = jobs.get(int(q.get('id', 0)))
            if not j:
                raise Bad('no such job')
            return j
        req = self.body()
        if method == 'PUT' and p == '/api/file':
            full = resolve(req.get('root'), req.get('path'), must_exist=False)
            if os.path.isdir(full):
                raise Bad('That is a folder.')
            text = req.get('text')
            if not isinstance(text, str):
                raise Bad('expected text')
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, 'w', encoding='utf-8', newline='') as f:
                f.write(text)
            return {'saved': True}
        if method == 'POST' and p == '/api/format':
            return format_text(req)
        if method == 'POST' and p == '/api/check':
            return check(req)
        if method == 'POST' and p == '/api/new':
            new_item(req.get('root'), req.get('path'), req.get('kind'))
            return {'tree': tree(req.get('root'))}
        if method == 'POST' and p == '/api/rename':
            if req.get('root') != 'workspace':
                raise Bad('Only workspace files can be renamed here.')
            src = resolve('workspace', req.get('path'))
            dst = resolve('workspace', req.get('to'), must_exist=False)
            if os.path.exists(dst):
                raise Bad('That name is taken.')
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            os.rename(src, dst)
            return {'tree': tree('workspace')}
        if method == 'POST' and p == '/api/delete':
            if req.get('root') != 'workspace':
                raise Bad('Only workspace files can be deleted here.')
            full = resolve('workspace', req.get('path'))
            if full == os.path.realpath(ROOTS['workspace']):
                raise Bad('refusing to delete the workspace')
            # Into a trash folder beside the workspace, not gone for good.
            trash = os.path.join(ROOT, '.ide-trash', time.strftime('%Y%m%d-%H%M%S'))
            os.makedirs(trash, exist_ok=True)
            shutil.move(full, os.path.join(trash, os.path.basename(full)))
            return {'tree': tree('workspace')}
        if method == 'POST' and p == '/api/run':
            return run_all(target_of(req.get('root'), req.get('path')), req.get('compilers') or motlkit.ORDER)
        if method == 'POST' and p == '/api/test':
            return run_tests(target_of(req.get('root'), req.get('path')), req.get('compiler', motlkit.DEFAULT))
        if method == 'POST' and p == '/api/debug':
            return debug(req)
        if method == 'POST' and p == '/api/job':
            return {'id': start_job(req.get('kind'))}
        raise Bad('not found')

    def send_wasm(self):
        """build/motlc.wasm, gzipped when the browser takes it, and cached by
        the browser until `make wasm` changes it."""
        try:
            st = os.stat(WASM)
        except OSError:
            return self.send(404, {'error': 'build/motlc.wasm is not built: make wasm'})
        tag = '"%d-%d"' % (st.st_mtime_ns, st.st_size)
        if self.headers.get('If-None-Match') == tag:
            self.send_response(304)
            self.send_header('ETag', tag)
            self.end_headers()
            return
        with open(WASM, 'rb') as f:
            data = f.read()
        zipped = 'gzip' in (self.headers.get('Accept-Encoding') or '')
        if zipped:
            data = gzip.compress(data, 6)
        self.send_response(200)
        self.send_header('Content-Type', 'application/wasm')
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Cache-Control', 'no-cache')
        self.send_header('ETag', tag)
        self.send_header('Vary', 'Accept-Encoding')
        if zipped:
            self.send_header('Content-Encoding', 'gzip')
        self.end_headers()
        self.wfile.write(data)

    def dispatch(self, method):
        path = urllib.parse.urlparse(self.path).path
        if method == 'GET' and path == '/motlc.wasm':
            return self.send_wasm()
        if method == 'GET' and path in STATIC:
            name, kind = STATIC[path]
            with open(os.path.join(HERE, name), 'rb') as f:
                return self.send(200, f.read(), kind)
        if method == 'GET' and path in SLASH:
            self.send_response(301)
            self.send_header('Location', path + '/')
            self.send_header('Content-Length', '0')
            self.end_headers()
            return
        if method == 'GET' and path == '/progress/':
            return self.send(200, progress.page().encode('utf-8'), 'text/html; charset=utf-8')
        if method == 'GET' and path == '/progress/data.json':
            return self.send(200, progress.data())
        if not self.path.startswith('/api/'):
            return self.send(404, {'error': 'not found'})
        try:
            self.send(200, self.handle_api(method))
        except Bad as e:
            self.send(400, {'error': str(e)})
        except Exception as e:  # keep serving; say what broke
            self.send(500, {'error': '%s: %s' % (type(e).__name__, e)})

    def do_GET(self):
        self.dispatch('GET')

    def do_POST(self):
        self.dispatch('POST')

    def do_PUT(self):
        self.dispatch('PUT')

    def log_message(self, fmt, *args):
        sys.stderr.write('%s %s\n' % (self.log_date_time_string(), fmt % args))


def seed_workspace():
    """A first package, so a new workspace isn't empty."""
    ws = ROOTS['workspace']
    if os.path.isdir(ws) and os.listdir(ws):
        return
    os.makedirs(ws, exist_ok=True)
    new_item('workspace', 'scratch', 'program')


if __name__ == '__main__':
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8850
    seed_workspace()
    threading.Thread(target=reap_sessions, daemon=True).start()
    server = http.server.ThreadingHTTPServer(('127.0.0.1', port), Handler)
    print('MotL IDE on http://127.0.0.1:%d/' % port, flush=True)
    server.serve_forever()
