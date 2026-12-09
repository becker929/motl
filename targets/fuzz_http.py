"""Fuzz an http_server package against a model of targets/http_server/README.md.

    python3 -I targets/fuzz_http.py PACKAGE_DIR [-n CASES] [--seed N] [--compiler rust|c|ocaml] [--slow]

The fuzzer builds the package, starts it in a fresh copy of the fixtures
(plus some extra files: empty, large, odd names), and sends generated and
mutated requests. Each request's response must match the model exactly,
the connection must close, and the server must never exit. Requests are
delivered whole, split into small timed pieces, in bursts of several
connections, and by clients that hang up or reset mid-request.

--slow adds clients that trickle a request one byte at a time; the server
must drop them about 5 seconds after they connect, with no response, and
at once: a dropped client that keeps its socket open must not delay the
next one.

On a mismatch it prints the case, writes the request to
fuzz-http-failure.bin in the current directory, and exits 1.
"""
import os
import random
import select
import shutil
import socket
import stat
import struct
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), 'tools'))
import motl  # noqa: E402
import motlkit  # noqa: E402

PORT = 8089
LIMIT = 4096
REASONS = {200: 'OK', 400: 'Bad Request', 404: 'Not Found', 405: 'Method Not Allowed'}
NO_REPLY = b''


# ---------------------------------------------------------------- the model

def error(code):
    body = ('%d %s\n' % (code, REASONS[code])).encode()
    return ('HTTP/1.0 %d %s\r\nContent-Type: text/plain\r\nContent-Length: %d\r\n\r\n' % (
        code, REASONS[code], len(body))).encode() + body


def content_type(path):
    for ext, kind in ((b'.html', b'text/html'), (b'.txt', b'text/plain'), (b'.png', b'image/png')):
        if path.endswith(ext):
            return kind
    return b'application/octet-stream'


def model(work, data, closed):
    """The set of acceptable responses to data, sent at once. closed: the
    client shut down its side after sending."""
    end = data[:LIMIT].find(b'\r\n\r\n')
    if end < 0 or end + 4 > LIMIT:
        if len(data) >= LIMIT:
            return {error(400)}
        # The client closed before the blank line. The README doesn't say;
        # a 400 or no reply are both fine.
        return {error(400), NO_REPLY} if closed else {NO_REPLY}
    line = data[:data.find(b'\r\n')]
    first = line.find(b' ')
    second = line.find(b' ', first + 1) if first >= 0 else -1
    if first <= 0 or second < 0 or line[second + 1:] not in (b'HTTP/1.0', b'HTTP/1.1'):
        return {error(400)}
    path = line[first + 1:second]
    if not path.startswith(b'/'):
        return {error(400)}
    if b'..' in path:
        return {error(400)}
    if line[:first] != b'GET':
        return {error(405)}
    name = b'index.html' if path == b'/' else path[1:]
    body = resolve(os.path.join(work.encode(), b'www'), name)
    if body is None:
        return {error(404)}
    return {b'HTTP/1.0 200 OK\r\nContent-Type: ' + content_type(name) + b'\r\nContent-Length: ' +
            str(len(body)).encode() + b'\r\n\r\n' + body}


def resolve(root, name):
    """The file's bytes if name names a regular file under root by the rules
    of the README: names joined by single slashes, each matching an entry on
    disk byte for byte, none a symbolic link. Otherwise None."""
    if not name or len(name) > 1023 or b'\0' in name:
        return None
    parts = name.split(b'/')
    if any(p in (b'', b'.', b'..') or len(p) > 255 for p in parts):
        return None
    d = root
    for i, p in enumerate(parts):
        if p not in os.listdir(d):
            return None
        full = os.path.join(d, p)
        st = os.lstat(full)
        if stat.S_ISLNK(st.st_mode):
            return None
        if i < len(parts) - 1:
            if not stat.S_ISDIR(st.st_mode):
                return None
            d = full
        elif not stat.S_ISREG(st.st_mode):
            return None
    with open(full, 'rb') as f:
        return f.read()


# ---------------------------------------------------------------- requests

def extra_files(work, rnd):
    www = os.path.join(work, 'www')
    files = {
        'empty.txt': b'',
        'big.bin': rnd.randbytes(300000),
        'exact.txt': rnd.randbytes(4096),
        'over.txt': rnd.randbytes(4097),
        '.html': b'<p>only an extension</p>\n',
        'x.html.txt': b'text, not html\n',
        'UPPER.HTML': b'<p>upper</p>\n',
        'dots..txt': b'has two dots\n',
        'noext': b'no extension\n',
        'deep/er/still/leaf.png': rnd.randbytes(5000),
        'q?x.txt': b'a question mark\n',
        'caf\u00e9.txt': 'caf\u00e9\n'.encode(),
    }
    for name, body in files.items():
        p = os.path.join(www, name)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, 'wb') as f:
            f.write(body)
    os.makedirs(os.path.join(www, 'emptydir'), exist_ok=True)
    os.symlink('index.html', os.path.join(www, 'link.html'))
    os.symlink('../secret.txt', os.path.join(www, 'escape.txt'))
    os.symlink('docs', os.path.join(www, 'linkdir'))
    os.mkfifo(os.path.join(www, 'pipe.txt'))
    paths = [b'/link.html', b'/escape.txt', b'/linkdir/notes.txt', b'/pipe.txt', b'/INDEX.HTML', b'/Index.html',
             b'/docs/./notes.txt', b'/docs//notes.txt', b'/docs/notes.txt/', b'/cafe\xcc\x81.txt', b'/upper.html']
    for root, dirs, names in os.walk(www):
        rel = root[len(www):]
        paths.append((rel or '') + '/')
        paths.append(rel)
        paths.extend(rel + '/' + n for n in names)
    return [p if isinstance(p, bytes) else p.encode() for p in paths if p]


def gen_path(rnd, known):
    r = rnd.random()
    if r < 0.45:
        p = rnd.choice(known)
        if rnd.random() < 0.1:
            # Flip one letter's case: on a volume that ignores case, the
            # same file, which the README says must not be served.
            k = rnd.randrange(len(p))
            p = p[:k] + p[k:k + 1].swapcase() + p[k + 1:]
    elif r < 0.55:
        p = b'/' + rnd.choice([b'', b'nope', b'nope.html', b'index.htm', b'INDEX.HTML', b'docs/', b'docs//notes.txt',
                               b'/', b'index.html/', b'index.html?x=1', b'%2e%2e/secret.txt', b'caf\xc3\xa9.txt',
                               b'cafe\xcc\x81.txt', b'\xff\xfe', b'a\0b', b'a\rb', b'a\nb', b'a\tb'])
    elif r < 0.7:
        base = rnd.choice(known)
        cut = rnd.randrange(len(base) + 1)
        p = base[:cut] + rnd.choice([b'..', b'/..', b'../', b'.', b'./', b'...', b'.%2e']) + base[cut:]
    elif r < 0.8:
        n = rnd.choice([1019, 1020, 1021, 1022, 1023, 1024, 1025, rnd.randrange(1, 4090)])
        p = b'/' + bytes(rnd.choice(b'abc/') for _ in range(n - 1))
    else:
        p = bytes(rnd.randrange(256) for _ in range(rnd.randrange(0, 20)))
    return p


def gen_request(rnd, known):
    if rnd.random() < 0.3:
        # A plain good request, so the 200 paths get as much traffic as the errors.
        return b'GET ' + rnd.choice(known) + rnd.choice([b' HTTP/1.0', b' HTTP/1.1']) + b'\r\nHost: x\r\n\r\n'
    method = b'GET' if rnd.random() < 0.75 else rnd.choice(
        [b'POST', b'HEAD', b'get', b'GETT', b'GE', b'', b'G\0T', b'PUT', b'GET\r', bytes([rnd.randrange(33, 127)])])
    version = b'HTTP/1.0' if rnd.random() < 0.5 else b'HTTP/1.1' if rnd.random() < 0.8 else rnd.choice(
        [b'HTTP/1.2', b'http/1.0', b'HTTP/1.10', b'', b'HTTP/1.0 ', b'HTTP/1', b'HTTP/2.0'])
    sep1 = b' ' if rnd.random() < 0.9 else rnd.choice([b'  ', b'\t', b''])
    sep2 = b' ' if rnd.random() < 0.9 else rnd.choice([b'  ', b'\t', b''])
    head = method + sep1 + gen_path(rnd, known) + sep2 + version + b'\r\n'
    for _ in range(rnd.choice([0, 0, 1, 2, 5])):
        head += rnd.choice([b'Host: x', b'User-Agent: fuzz', b'X: ' + b'y' * rnd.randrange(200), b'', b':',
                            b'Connection: keep-alive']) + b'\r\n'
    r = rnd.random()
    if r < 0.08:
        # Pad with a header so the blank line lands near the 4096-byte limit.
        target = rnd.randrange(LIMIT - 6, LIMIT + 4)
        pad = target - len(head) - len(b'X: \r\n\r\n')
        if pad >= 0:
            head += b'X: ' + b'p' * pad + b'\r\n'
    end = b'\r\n' if rnd.random() < 0.9 else rnd.choice([b'', b'\n', b'\r', b'\n\r\n'])
    data = head + end
    if rnd.random() < 0.1:
        data += rnd.randbytes(rnd.choice([1, 10, 500, 5000, 20000]))
    if rnd.random() < 0.15:
        data = mutate(rnd, data)
    return data


def mutate(rnd, data):
    data = bytearray(data)
    for _ in range(rnd.randrange(1, 4)):
        k = rnd.random()
        i = rnd.randrange(len(data) + 1)
        if k < 0.4 and data:
            data[min(i, len(data) - 1)] = rnd.randrange(256)
        elif k < 0.7:
            data[i:i] = bytes([rnd.choice(b' \r\n/.\0')])
        elif data:
            del data[min(i, len(data) - 1)]
    return bytes(data)


# ---------------------------------------------------------------- delivery

def connect():
    return socket.create_connection(('127.0.0.1', PORT), timeout=10)


def read_all(s):
    out = b''
    while True:
        chunk = s.recv(65536)
        if not chunk:
            return out
        out += chunk


def send_whole(data):
    s = connect()
    try:
        s.sendall(data)
        s.shutdown(socket.SHUT_WR)
        return read_all(s)
    finally:
        s.close()


def send_split(rnd, data):
    s = connect()
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    try:
        i = 0
        least = len(data) // 40 + 1  # at most about 40 pieces, well inside the 5 s limit
        while i < len(data):
            n = max(least, rnd.choice([1, 1, 2, 3, 4, 7, 50, 1000]))
            try:
                s.sendall(data[i:i + n])
            except OSError:
                break  # the server already answered and closed
            i += n
            time.sleep(rnd.choice([0, 0, 0.001, 0.01, 0.03]))
        try:
            s.shutdown(socket.SHUT_WR)
        except OSError:
            pass
        return read_all(s)
    finally:
        s.close()


def send_rude(rnd, data):
    """Hang up or reset at some point. Nothing is checked but survival."""
    s = connect()
    try:
        s.sendall(data[:rnd.randrange(len(data) + 1)])
        if rnd.random() < 0.5:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack('ii', 1, 0))
    except OSError:
        pass
    s.close()


def send_burst(rnd, cases):
    socks = []
    for data in cases:
        s = connect()
        s.sendall(data)
        s.shutdown(socket.SHUT_WR)
        socks.append(s)
    out = []
    for s in socks:
        try:
            out.append(read_all(s))
        finally:
            s.close()
    return out


def send_slow(data):
    s = connect()
    start = time.monotonic()
    got = b''
    try:
        for i in range(len(data)):
            s.sendall(data[i:i + 1])
            # Wait on the socket, not the clock, so the close is seen when it happens.
            ready, _, _ = select.select([s], [], [], 1.2)
            if ready:
                got = read_all(s)
                break
            if time.monotonic() - start > 9:
                break
    except OSError:
        pass
    took = time.monotonic() - start
    # Hold the socket open, ignoring the server's end of data, and time the
    # next client. A server still lingering on this one makes it wait.
    start = time.monotonic()
    next_reply = send_whole(b'GET / HTTP/1.0\r\n\r\n')
    waited = time.monotonic() - start
    s.close()
    return got, took, next_reply, waited


# ---------------------------------------------------------------- main

def show(b, n=160):
    return repr(b[:n]) + (' ... (%d bytes)' % len(b) if len(b) > n else '')


def tally(stats, got):
    key = got[9:12].decode('ascii', 'replace') if got.startswith(b'HTTP/1.0 ') else 'no reply'
    stats[key] = stats.get(key, 0) + 1


def fail(proc, what, data, got=None, want=None):
    print('FAIL: %s' % what)
    print('  request: %s' % show(data))
    if got is not None:
        print('  got:     %s' % show(got))
        print('  want:    %s' % ' or '.join(show(w) for w in want))
    with open('fuzz-http-failure.bin', 'wb') as f:
        f.write(data)
    print('  the request is in fuzz-http-failure.bin')
    if proc.poll() is not None:
        print('  the server exited with status %d:\n%s' % (proc.returncode, proc.stderr.read().decode('utf-8', 'replace')))
    sys.exit(1)


def main(argv):
    opts = {'n': 2000, 'seed': None, 'compiler': motlkit.DEFAULT, 'slow': False}
    args = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a in ('-n', '--seed', '--compiler'):
            opts[a.lstrip('-')] = argv[i + 1]
            i += 2
        elif a == '--slow':
            opts['slow'] = True
            i += 1
        elif a in ('-h', '--help'):
            sys.stdout.write(__doc__)
            return 0
        elif a.startswith('-'):
            sys.stderr.write('fuzz_http.py: unknown option %s\n%s' % (a, __doc__))
            return 2
        else:
            args.append(a)
            i += 1
    if len(args) != 1:
        sys.stderr.write(__doc__)
        return 2
    if opts['compiler'] not in motlkit.ORDER:
        sys.stderr.write('Unknown compiler %r. Use rust, c or ocaml; run once per compiler.\n' % opts['compiler'])
        return 2
    n = int(opts['n'])
    seed = int(opts['seed']) if opts['seed'] is not None else random.randrange(1 << 30)
    rnd = random.Random(seed)
    r = motl.build(os.path.abspath(args[0]), opts['compiler'], 'build')
    if not r['ok']:
        sys.stderr.write(r['error'])
        return 1
    print('seed %d, %d cases, %s compiler' % (seed, n, opts['compiler']))
    with tempfile.TemporaryDirectory() as work:
        src = os.path.join(HERE, 'http_server', 'fixtures')
        for f in os.listdir(src):
            p = os.path.join(src, f)
            (shutil.copytree if os.path.isdir(p) else shutil.copy)(p, os.path.join(work, f))
        known = extra_files(work, rnd)
        proc = subprocess.Popen([r['exe']], cwd=work, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        try:
            for _ in range(50):
                try:
                    connect().close()
                    break
                except OSError:
                    time.sleep(0.1)
            else:
                print('FAIL: nothing is listening on 127.0.0.1:%d.' % PORT)
                return 1
            counts = {}
            stats = {}
            start = time.monotonic()
            for k in range(n):
                mode = rnd.choices(['whole', 'split', 'burst', 'rude'], [60, 25, 8, 7])[0]
                counts[mode] = counts.get(mode, 0) + 1
                if mode == 'burst':
                    cases = [gen_request(rnd, known) for _ in range(rnd.randrange(2, 8))]
                    for data, got in zip(cases, send_burst(rnd, cases)):
                        want = model(work, data, True)
                        if got not in want:
                            fail(proc, 'case %d (burst)' % k, data, got, want)
                        tally(stats, got)
                else:
                    data = gen_request(rnd, known)
                    try:
                        if mode == 'rude':
                            send_rude(rnd, data)
                            got = None
                        elif mode == 'split':
                            got = send_split(rnd, data)
                        else:
                            got = send_whole(data)
                    except OSError as e:
                        fail(proc, 'case %d (%s): %s' % (k, mode, e), data)
                    if got is not None:
                        want = model(work, data, True)
                        if got not in want:
                            fail(proc, 'case %d (%s)' % (k, mode), data, got, want)
                        tally(stats, got)
                if proc.poll() is not None:
                    fail(proc, 'case %d (%s): the server exited' % (k, mode), data)
                if (k + 1) % 500 == 0:
                    print('  %d cases, %.0f s' % (k + 1, time.monotonic() - start))
                    sys.stdout.flush()
            if opts['slow']:
                for data in (b'GET / HTTP/1.0\r\n\r\n', b'GET /big.bin HTTP/1.1\r\nHost: x\r\n\r\n'):
                    got, took, next_reply, waited = send_slow(data)
                    if got != NO_REPLY or not 4.5 <= took <= 6.5:
                        fail(proc, 'a client sending a byte every 1.2 s got %d bytes after %.1f s; it should be '
                             'dropped at about 5 s with no reply' % (len(got), took), data)
                    if next_reply not in model(work, b'GET / HTTP/1.0\r\n\r\n', True) or waited > 1.0:
                        fail(proc, 'after dropping a trickling client that keeps its socket open, the next client '
                             'waited %.1f s; the server should drop it at once (connection_abort), not linger' % waited, data)
                    print('  a trickling client was dropped after %.1f s, and the next client waited %.2f s' % (took, waited))
            print('PASS: %d cases (%s), no mismatches, the server is still up.' % (
                n, ', '.join('%s %d' % kv for kv in sorted(counts.items()))))
            print('  responses checked: %s' % ', '.join('%s %d' % kv for kv in sorted(stats.items())))
            return 0
        finally:
            proc.kill()
            proc.wait()


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
