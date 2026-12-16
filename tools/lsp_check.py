"""Check the language server end to end (ROADMAP.md, step 9).

    python3 -I tools/lsp_check.py

Starts rust/target/release/motlc lsp, talks to it as an editor would, and
checks its answers:

1. A corpus program with an error gets that error as a diagnostic, and a
   fix-it whose edit is the text the help gives.
2. A corpus program without an error gets no diagnostic. Hover on a name
   and on an operation, go to definition, and formatting answer.
3. A package from corpus/pkg is checked as one: a definition in another
   file is found, and an unsaved error in one file is published on it.
4. A message that isn't JSON, and a method the server doesn't know, get
   the JSON-RPC errors for them. Then `shutdown` and `exit` end the server
   with status 0.

Exits 1 if any check fails.
"""
import json
import os
import queue
import subprocess
import sys
import threading

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MOTLC = os.path.join(ROOT, 'rust', 'target', 'release', 'motlc')
WAIT = 10.0


def uri(path):
    return 'file://' + os.path.abspath(path)


def position(text, needle, nth=0):
    """The protocol's position of the nth place needle starts in text."""
    at = -1
    for _ in range(nth + 1):
        at = text.index(needle, at + 1)
    before = text[:at]
    return {'line': before.count('\n'), 'character': at - (before.rfind('\n') + 1)}


class Server:
    def __init__(self):
        self.proc = subprocess.Popen([MOTLC, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.inbox = queue.Queue()
        self.next_id = 0
        self.notes = []
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        out = self.proc.stdout
        while True:
            headers = {}
            while True:
                line = out.readline()
                if not line:
                    self.inbox.put(None)
                    return
                line = line.decode('ascii').strip()
                if not line:
                    break
                name, _, value = line.partition(':')
                headers[name.strip().lower()] = value.strip()
            body = out.read(int(headers['content-length']))
            self.inbox.put(json.loads(body))

    def send_raw(self, body):
        self.proc.stdin.write(b'Content-Length: %d\r\n\r\n' % len(body) + body)
        self.proc.stdin.flush()

    def send(self, message):
        message['jsonrpc'] = '2.0'
        self.send_raw(json.dumps(message).encode())

    def notify(self, method, params):
        self.send({'method': method, 'params': params})

    def take(self):
        message = self.inbox.get(timeout=WAIT)
        if message is None:
            raise EOFError('the server closed its output')
        return message

    def answer(self, id_):
        """The response to request id_; notifications before it are kept."""
        while True:
            message = self.take()
            if 'method' in message:
                self.notes.append(message)
            elif message.get('id') == id_:
                return message

    def request(self, method, params):
        self.next_id += 1
        self.send({'id': self.next_id, 'method': method, 'params': params})
        return self.answer(self.next_id)

    def diagnostics(self, doc):
        """The diagnostics last published for doc, waiting for them if none came yet."""
        while True:
            found = [n['params']['diagnostics'] for n in self.notes
                     if n['method'] == 'textDocument/publishDiagnostics' and n['params']['uri'] == doc]
            if found:
                return found[-1]
            message = self.take()
            if 'method' in message:
                self.notes.append(message)

    def open(self, path, text=None):
        if text is None:
            with open(path, encoding='utf-8') as f:
                text = f.read()
        self.notify('textDocument/didOpen', {'textDocument': {
            'uri': uri(path), 'languageId': 'motl', 'version': 1, 'text': text}})
        return text


def at(doc, text, needle, nth=0, skip=0):
    p = position(text, needle, nth)
    p['character'] += skip
    return {'textDocument': {'uri': doc}, 'position': p}


def main():
    if not os.path.exists(MOTLC):
        print('lsp_check: build the compiler first (make rust)')
        return 1
    problems = []
    checks = 0

    def check(ok, what):
        nonlocal checks
        checks += 1
        if not ok:
            problems.append(what)

    server = Server()
    try:
        started = server.request('initialize', {'processId': None, 'rootUri': None, 'capabilities': {}})
        caps = started.get('result', {}).get('capabilities', {})
        check(caps.get('positionEncoding') == 'utf-16', 'initialize: positionEncoding utf-16')
        check(all(caps.get(k) for k in ('hoverProvider', 'definitionProvider', 'documentFormattingProvider',
                                         'codeActionProvider')), 'initialize: the four features')
        server.notify('initialized', {})

        # 1. A program with an error, and its fix-it.
        broken = os.path.join(ROOT, 'corpus', 'fail', 'v3_struct_needs_make.motl')
        text = server.open(broken)
        found = server.diagnostics(uri(broken))
        check(len(found) == 1 and found[0].get('code') == 'struct_needs_make', 'error: struct_needs_make published')
        if found:
            want = position(text, 'point(east: 0')
            check(found[0]['range']['start'] == want, 'error: range starts at the struct name')
            check(found[0]['range']['end']['character'] == want['character'] + len('point'), 'error: range covers it')
        line = position(text, 'point(east: 0')['line']
        actions = server.request('textDocument/codeAction', {
            'textDocument': {'uri': uri(broken)},
            'range': {'start': {'line': line, 'character': 0}, 'end': {'line': line, 'character': 0}},
            'context': {'diagnostics': found}}).get('result') or []
        edits = actions[0]['edit']['changes'][uri(broken)] if actions else []
        check(len(actions) == 1 and actions[0].get('kind') == 'quickfix', 'fix-it: one quick fix')
        check([e['newText'] for e in edits] == ['make '], 'fix-it: inserts `make `')

        # 2. A program without an error.
        good = os.path.join(ROOT, 'corpus', 'run', 'v1_error_unions.motl')
        doc = uri(good)
        text = server.open(good)
        check(server.diagnostics(doc) == [], 'no error: no diagnostic')
        hovers = [
            (at(doc, text, 'value', 1), 'mutable value: u64'),
            (at(doc, text, 'text', 0), 'view text: slice of u8'),
            (at(doc, text, 'parse_digits(text)'), 'parse_digits takes view text: slice of u8 returns u64 fails parse_error'),
            (at(doc, text, 'less('), 'letter < 48'),
            (at(doc, text, 'add('), 'base + digit'),
            (at(doc, text, 'failure'), 'failure: parse_error'),
            (at(doc, text, 'print_u64'), 'print_u64 takes view value: u64'),
        ]
        for params, want in hovers:
            got = server.request('textDocument/hover', params).get('result') or {}
            value = got.get('contents', {}).get('value', '')
            check('```motl\n%s\n```' % want in value, 'hover: %s (got %r)' % (want, value))
        definitions = [
            (at(doc, text, 'letter', 1), position(text, 'letter')),
            (at(doc, text, 'parse_error.bad_digit', 0, len('parse_error.')), position(text, 'bad_digit')),
            (at(doc, text, 'show(text: good'), position(text, 'show\n')),
            (at(doc, text, 'good from'), position(text, 'good: array')),
        ]
        for params, want in definitions:
            got = server.request('textDocument/definition', params).get('result') or {}
            check(got.get('uri') == doc and got.get('range', {}).get('start') == want,
                  'definition at %s (got %r)' % (params['position'], got))
        server.notify('textDocument/didChange', {'textDocument': {'uri': doc, 'version': 2},
                                                  'contentChanges': [{'text': text.replace('\n mutable', '\n   mutable')}]})
        edits = server.request('textDocument/formatting', {'textDocument': {'uri': doc}, 'options': {}}).get('result')
        check(isinstance(edits, list) and len(edits) == 1 and edits[0]['newText'] == text,
              'formatting: one edit back to the stored form')

        # 2b. The built-in struct midi_message (SPEC.md section 9.9).
        messages = os.path.join(ROOT, 'corpus', 'run', 'v5_midi_message.motl')
        doc = uri(messages)
        text = server.open(messages)
        check(server.diagnostics(doc) == [], 'midi_message: no error')
        got = server.request('textDocument/hover', at(doc, text, 'midi_message', 1)).get('result') or {}
        value = got.get('contents', {}).get('value', '')
        check('Built-in struct: status: u8, first: u8, second: u8.' in value, 'hover: midi_message (got %r)' % value)
        got = server.request('textDocument/hover', at(doc, text, 'note.status', 0, len('note.'))).get('result') or {}
        value = got.get('contents', {}).get('value', '')
        check('```motl\nstatus: u8\n```' in value and '`midi_message`' in value, 'hover: a built-in field (got %r)' % value)
        got = server.request('textDocument/definition', at(doc, text, 'note.status', 0, len('note.')))
        check(got.get('result') is None, 'definition: a built-in field has none (got %r)' % got)

        # 2c. A field of an element, before `of` (SPEC.md section 7.3).
        fields = os.path.join(ROOT, 'corpus', 'run', 'v13_field_of_array.motl')
        doc = uri(fields)
        text = server.open(fields)
        check(server.diagnostics(doc) == [], 'field of an element: no error')
        got = server.request('textDocument/hover', at(doc, text, 'line.first of', 0, len('line.'))).get('result') or {}
        value = got.get('contents', {}).get('value', '')
        check('```motl\nfirst: u64\n```' in value, 'hover: a field before `of` (got %r)' % value)
        got = server.request('textDocument/hover', at(doc, text, 'count of rows')).get('result') or {}
        value = got.get('contents', {}).get('value', '')
        check('```motl\ncount: u64\n```' in value, 'hover: a field before `of` (got %r)' % value)
        got = server.request('textDocument/definition', at(doc, text, 'line.first of', 0, len('line.'))).get('result') or {}
        check(got.get('uri') == doc and got.get('range', {}).get('start') == position(text, 'first: u64'),
              'definition: a field before `of` (got %r)' % got)

        # 3. A package.
        package = os.path.join(ROOT, 'corpus', 'pkg', 'two_modules')
        main_path = os.path.join(package, 'src', 'main.motl')
        geometry_path = os.path.join(package, 'src', 'geometry.motl')
        text = server.open(main_path)
        check(server.diagnostics(uri(main_path)) == [], 'package: no error')
        got = server.request('textDocument/definition', at(uri(main_path), text, 'area')).get('result') or {}
        with open(geometry_path, encoding='utf-8') as f:
            geometry = f.read()
        check(got.get('uri') == uri(geometry_path) and got['range']['start'] == position(geometry, 'area'),
              'package: definition in another file (got %r)' % got)
        got = server.request('textDocument/hover', at(uri(main_path), text, 'point')).get('result') or {}
        check('public struct point' in got.get('contents', {}).get('value', ''), 'package: hover on geometry.point')
        server.notes.clear()
        server.open(geometry_path, geometry.replace('multiply(left, right)', 'multiply(left, wrong)'))
        found = server.diagnostics(uri(geometry_path))
        check(len(found) == 1 and found[0].get('code') == 'unknown_name', 'package: unsaved error on its file')

        # 4. Bad messages, then the end.
        server.send_raw(b'{"jsonrpc": "2.0", "id": 50, "method"')
        reply = server.answer(None)
        check(reply.get('error', {}).get('code') == -32700, 'malformed JSON: parse error')
        got = server.request('textDocument/rename', {})
        check(got.get('error', {}).get('code') == -32601, 'unknown method: method not found')
        server.notify('$/unknownNotification', {})
        got = server.request('shutdown', None)
        check('result' in got and got['result'] is None, 'shutdown')
        server.notify('exit', None)
        check(server.proc.wait(timeout=WAIT) == 0, 'exit: status 0')
    except (EOFError, queue.Empty, KeyError, ValueError, subprocess.TimeoutExpired) as e:
        problems.append('the server stopped answering: %r' % e)
    finally:
        if server.proc.poll() is None:
            server.proc.kill()
    for p in problems:
        print('lsp_check: ' + p)
    print('lsp_check: %d of %d checks passed' % (checks - len(problems), checks))
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main())
