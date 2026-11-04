"""MotL playground server: compiles and runs a program with every built
compiler and returns what each one did.

    python3 -I playground/server.py [PORT]      # default 8850, binds 127.0.0.1

Endpoints:
    GET  /               the page
    GET  /api/examples   corpus programs to start from
    POST /api/run        {"source": "..."} -> one result per compiler
"""
import http.server
import json
import os
import subprocess
import sys
import tempfile
import threading

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), 'tools'))
import motlkit  # noqa: E402

MAX_SOURCE = 64 * 1024
MAX_OUTPUT = 64 * 1024
RUN_TIMEOUT = 5
busy = threading.BoundedSemaphore(2)  # at most two programs build at once


def assembly(c_file):
    """ARM64 assembly for the emitted C, without sanitizers so it stays readable."""
    p = subprocess.run(['clang', '-std=c99', '-O2', '-ffp-contract=off', '-I', motlkit.RUNTIME,
                        '-S', '-o', '-', c_file], capture_output=True, timeout=30)
    if p.returncode != 0:
        return ''
    lines = p.stdout.decode('utf-8', 'replace').split('\n')
    keep = [ln for ln in lines if not ln.lstrip().startswith(('.cfi_', '.loh', '; -- ', '.build_version'))]
    return '\n'.join(keep)


def run_one(compiler, src, work):
    stem = os.path.join(work, compiler)
    result = {'compiler': compiler}
    ok, err = motlkit.compile_motl(compiler, src, stem + '.c')
    if not ok and err[0] in ('compiler_crash', 'compiler_timeout'):
        result.update(outcome='crash', message=err[3])
        return result
    if not ok:
        code, line, col, text = err
        lines = text.rstrip('\n').split('\n')
        message = lines[0].split(': ', 2)[-1] if lines[0].startswith('error: ') else lines[0]
        helps = [ln.strip()[len('help: '):] for ln in lines[1:] if ln.strip().startswith('help: ')]
        result.update(outcome='error', code=code, line=line, col=col, message=message,
                      help=helps[0] if helps else '', raw=text)
        return result
    with open(stem + '.c', encoding='utf-8', errors='replace') as f:
        result['c'] = f.read()
    result['asm'] = assembly(stem + '.c')
    built, log = motlkit.build_c(stem + '.c', stem)
    if not built:
        result.update(outcome='clang_failed', message=log[:4000])
        return result
    status, out, errtext = motlkit.run_exe(stem, timeout=RUN_TIMEOUT)
    result['stdout'] = out[:MAX_OUTPUT].decode('utf-8', 'replace')
    result['truncated'] = len(out) > MAX_OUTPUT
    if status is None:
        result.update(outcome='timeout', message='stopped after %d s' % RUN_TIMEOUT)
    elif status == 101 and errtext.startswith('trap: '):
        result.update(outcome='trap', trap=errtext.split()[1])
    elif errtext.strip():
        result.update(outcome='crash', status=status, message=errtext[:4000])
    else:
        result.update(outcome='exit', status=status)
    return result


def summary(r):
    """The part of a result that all compilers must agree on."""
    if r['outcome'] == 'error':
        return ('error', r['raw'])
    return (r['outcome'], r.get('status'), r.get('trap'), r.get('stdout'))


def run_all(source):
    with busy, tempfile.TemporaryDirectory() as work:
        src = os.path.join(work, 'program.motl')
        with open(src, 'wb') as f:
            f.write(source.encode('utf-8'))
        compilers = motlkit.available()
        threads, results = [], {}
        for c in compilers:
            t = threading.Thread(target=lambda c=c: results.__setitem__(c, run_one(c, src, work)))
            t.start()
            threads.append(t)
        for t in threads:
            t.join()
        ordered = [results[c] for c in compilers]
        agree = len({summary(r) for r in ordered}) <= 1
        return {'results': ordered, 'agree': agree, 'missing': [c for c in motlkit.ORDER if c not in compilers]}


def examples():
    out = []
    for kind in ('run', 'trap', 'fail'):
        d = os.path.join(motlkit.ROOT, 'corpus', kind)
        for name in sorted(os.listdir(d)):
            if not name.endswith('.motl'):
                continue
            raw = open(os.path.join(d, name), 'rb').read()
            try:
                text = raw.decode('utf-8')
            except UnicodeDecodeError:
                continue
            body = text.split('\n', 1)[1] if text.startswith('// expect:') else text
            out.append({'kind': kind, 'name': name[:-5], 'source': body, 'expect': text.split('\n', 1)[0][len('// expect: '):]})
    return out


class Handler(http.server.BaseHTTPRequestHandler):
    def send(self, code, body, kind='application/json'):
        data = body if isinstance(body, bytes) else json.dumps(body).encode('utf-8')
        self.send_response(code)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path in ('/', '/index.html'):
            with open(os.path.join(HERE, 'index.html'), 'rb') as f:
                self.send(200, f.read(), 'text/html; charset=utf-8')
        elif self.path == '/api/examples':
            self.send(200, examples())
        else:
            self.send(404, {'error': 'not found'})

    def do_POST(self):
        if self.path != '/api/run':
            return self.send(404, {'error': 'not found'})
        length = int(self.headers.get('Content-Length') or 0)
        if length > MAX_SOURCE + 1024:
            return self.send(413, {'error': 'program too large'})
        try:
            source = json.loads(self.rfile.read(length))['source']
        except (ValueError, KeyError, TypeError):
            return self.send(400, {'error': 'expected {"source": "..."}'})
        if not isinstance(source, str) or len(source.encode('utf-8')) > MAX_SOURCE:
            return self.send(413, {'error': 'program too large'})
        self.send(200, run_all(source))

    def log_message(self, fmt, *args):
        sys.stderr.write('%s %s\n' % (self.log_date_time_string(), fmt % args))


if __name__ == '__main__':
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8850
    motlkit.runtime_object()
    server = http.server.ThreadingHTTPServer(('127.0.0.1', port), Handler)
    print('MotL playground on http://127.0.0.1:%d/' % port, flush=True)
    server.serve_forever()
