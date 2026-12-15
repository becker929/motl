"""The MotL progress page at /progress/: a read-only page for the phone.

Reads ~/_agent_scratch/motl-phase2/state.json and log.txt, DECISIONS.md at
the ref state.json names (from this checkout with git, or from GitHub with
gh when the checkout doesn't have that ref), and the open pull requests.
GitHub answers are cached a minute.

    /progress/            the page, refreshing every 30 s
    /progress/data.json   the same data as JSON
"""
import html
import json
import os
import re
import subprocess
import time

HOME = os.path.expanduser('~')
STATE = os.path.join(HOME, '_agent_scratch/motl-phase2/state.json')
LOG = os.path.join(HOME, '_agent_scratch/motl-phase2/log.txt')
REPO = 'becker929/motl'
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_prs = {'at': 0, 'rows': []}
_doc = {'at': 0, 'ref': None, 'text': '', 'source': ''}


def prs():
    if time.time() - _prs['at'] > 60:
        try:
            out = subprocess.run(['gh', 'pr', 'list', '--repo', REPO, '--json', 'number,title,url'],
                                 capture_output=True, text=True, timeout=20).stdout
            _prs['rows'] = json.loads(out or '[]')
        except Exception as e:  # shown, not hidden
            _prs['rows'] = [{'number': '?', 'title': 'gh failed: %s' % e, 'url': ''}]
        _prs['at'] = time.time()
    return _prs['rows']


def decisions_text(ref):
    """DECISIONS.md at ref: the checkout's ref, then origin's, then GitHub's."""
    if ref == _doc['ref'] and time.time() - _doc['at'] < 60:
        return _doc['text'], _doc['source']
    for rev in (ref, 'origin/' + ref):
        r = subprocess.run(['git', 'show', '%s:DECISIONS.md' % rev], cwd=ROOT,
                           capture_output=True, text=True, timeout=20)
        if r.returncode == 0:
            _doc.update(at=time.time(), ref=ref, text=r.stdout, source='checkout ' + rev)
            return r.stdout, _doc['source']
    r = subprocess.run(['gh', 'api', '-H', 'Accept: application/vnd.github.raw',
                        'repos/%s/contents/DECISIONS.md?ref=%s' % (REPO, ref)],
                       capture_output=True, text=True, timeout=20)
    if r.returncode != 0:
        raise OSError(r.stderr.strip() or 'gh api failed')
    _doc.update(at=time.time(), ref=ref, text=r.stdout, source='GitHub')
    return r.stdout, 'GitHub'


def decisions(ref):
    """([(section, decision, lean, status)], source) for DECISIONS.md. A
    branch merged and deleted since state.json named it falls back to main."""
    rows, section, top = [], '', ''
    try:
        text, source = decisions_text(ref)
    except (OSError, subprocess.SubprocessError) as e:
        if ref == 'main':
            return [('', 'cannot read DECISIONS.md at %s: %s' % (ref, e), '', 'Error')], 'none'
        try:
            text, source = decisions_text('main')
            source = '%s not found, so main, %s' % (ref, source)
        except (OSError, subprocess.SubprocessError) as e2:
            return [('', 'cannot read DECISIONS.md at %s or main: %s' % (ref, e2), '', 'Error')], 'none'
    for line in text.split('\n'):
        if line.startswith('## '):
            section = top = line[3:]
        elif line.startswith('### '):
            section = '%s: %s' % (top.split(':')[0], line[4:])
        cells = [c.strip() for c in line.strip().strip('|').split('|')]
        if line.startswith('|') and len(cells) == 4 and cells[0] not in ('Decision', '---'):
            rows.append((section, cells[0], cells[2], cells[3]))
    return rows, source


def data():
    try:
        with open(STATE, encoding='utf-8') as f:
            state = json.load(f)
    except (OSError, ValueError) as e:
        state = {'now': 'state.json unreadable: %s' % e, 'steps': [], 'updated': '?'}
    try:
        with open(LOG, encoding='utf-8') as f:
            log = f.read().strip().split('\n')[-25:]
    except OSError:
        log = []
    ref = state.get('decisions_ref', 'main')
    rows, source = decisions(ref)
    return {'state': state, 'log': log, 'decisions_ref': ref, 'decisions_source': source,
            'decisions': [dict(zip(('section', 'decision', 'lean', 'status'), r)) for r in rows],
            'prs': prs()}


def esc(s):
    return html.escape(str(s))


def md(s):
    return re.sub(r'`([^`]+)`', r'<code>\1</code>', esc(s))


def page():
    d = data()
    state, ref = d['state'], d['decisions_ref']
    counts = {}
    for r in d['decisions']:
        counts[r['status']] = counts.get(r['status'], 0) + 1
    mark = {'done': '&#10003;', 'running': '&#9654;', 'failed': '&#10007;', 'waiting': '&#8987;', 'todo': '&middot;'}
    title = esc(state.get('title', 'MotL progress'))
    out = ['<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">',
           '<meta name=color-scheme content="light dark">',
           '<meta http-equiv=refresh content=30><title>%s</title><style>' % title,
           ':root{--bg:#f6f5f1;--ink:#1d1d1b;--muted:#6b6a64;--line:#e3e1da;--accent:#2f5bd3;--now:#e8eefc;--pre:#efeee8;',
           '--ok:#1f7a46;--warn:#a15c00;--bad:#b3261e}',
           '@media(prefers-color-scheme:dark){:root{--bg:#161614;--ink:#ecebe6;--muted:#9b9a93;--line:#34332f;--accent:#7c9cff;',
           '--now:#26304a;--pre:#1f1f1d;--ok:#6fd39a;--warn:#f0b660;--bad:#ff8a80}}',
           'body{font:16px/1.45 -apple-system,system-ui,sans-serif;margin:0 auto;max-width:44em;padding:1em;color:var(--ink);background:var(--bg)}',
           '.site{display:flex;gap:14px;font-size:13px;margin-bottom:.8em}.site a{color:var(--muted);text-decoration:none}.site a[aria-current]{color:var(--ink);font-weight:600}',
           'h1{font-size:1.3em;margin:.2em 0}h2{font-size:1.05em;margin:1.4em 0 .4em;color:var(--muted)}',
           '.now{background:var(--now);border-radius:8px;padding:.6em .8em}.step{display:flex;gap:.6em;padding:.3em 0;border-bottom:1px solid var(--line)}',
           '.s-running{color:var(--accent)}.s-failed{color:var(--bad)}.s-done{color:var(--ok)}.s-waiting{color:var(--warn)}.why{color:var(--muted);font-size:.9em}',
           'table{border-collapse:collapse;width:100%;font-size:.9em}td{padding:.3em .4em;border-bottom:1px solid var(--line);vertical-align:top}',
           '.st{white-space:nowrap;font-weight:600}.Decided{color:var(--ok)}.Dropped{color:var(--muted)}.Open,.Error{color:var(--bad)}.Leaning{color:var(--warn)}',
           'pre{white-space:pre-wrap;font-size:.8em;background:var(--pre);padding:.6em;border-radius:6px}code{font-size:.9em}a{color:var(--accent)}</style>',
           '<nav class=site aria-label="MotL pages"><a href="../">IDE</a><a href="../critique/">Critique</a>'
           '<a href="./" aria-current=page>Progress</a></nav>',
           '<h1>%s</h1><div class=why>updated %s &middot; refreshes every 30 s</div>' % (title, esc(state.get('updated', '?'))),
           '<p class=now><b>Now:</b> %s</p><h2>Steps</h2>' % md(state.get('now', ''))]
    for s in state.get('steps', []):
        st = s.get('state', 'todo')
        out.append('<div class="step s-%s"><span>%s</span><div>%s<div class=why>%s</div></div></div>'
                   % (esc(st), mark.get(st, '?'), md(s.get('name', '')), md(s.get('why', ''))))
    out.append('<h2>Decision log: %s</h2><div class=why>DECISIONS.md on <code>%s</code> (%s)</div><table>'
               % (esc(', '.join('%d %s' % (n, k) for k, n in sorted(counts.items()))), esc(ref), esc(d['decisions_source'])))
    section = None
    for r in d['decisions']:
        if r['section'] != section:
            out.append('<tr><td colspan=2><b>%s</b></td></tr>' % esc(r['section']))
            section = r['section']
        out.append('<tr><td>%s<div class=why>%s</div></td><td class="st %s">%s</td></tr>'
                   % (md(r['decision']), md(r['lean']), esc(r['status']), esc(r['status'])))
    out.append('</table><h2>Open pull requests</h2>')
    for p in d['prs'] or [{'number': '', 'title': 'none', 'url': ''}]:
        out.append('<div class=step><a href="%s">#%s</a> %s</div>' % (esc(p['url']), esc(p['number']), esc(p['title'])))
    out.append('<h2>Log</h2><pre>%s</pre>' % esc('\n'.join(d['log'])))
    return ''.join(out)
