// MotL IDE: files, tabs, a highlighted editor that checks as you type, and a
// dock that runs, tests and debugs the open package.
(function () {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const H = window.MotLHighlight;
  const NAMES = { c: 'C', ocaml: 'OCaml', rust: 'Rust' };
  const ICON = {
    folder: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
    file: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 2h8l6 6v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm7 1.5V9h5.5z"/></svg>',
    chev: '<svg class="chev" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 9.5l5 5 5-5z"/></svg>',
    x: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6.4 5 12 10.6 17.6 5 19 6.4 13.4 12l5.6 5.6-1.4 1.4-5.6-5.6L6.4 19 5 17.6l5.6-5.6L5 6.4z"/></svg>',
  };

  // ---------------------------------------------------------------- state

  const state = {
    trees: { workspace: [], motl: [] },
    tabs: [],            // {root, path, text, saved, lang, stored, lines}
    display: load('display', { indent: 1, width: 0, choice: '1/0' }), // how MotL code is shown
    active: -1,
    collapsed: new Set(),
    breakpoints: {},     // "root:path" -> [lines]
    errorAt: null,       // {root, path, line, view}: view if line is a row of the tab's view
    debugAt: null,       // {root, path, line}
    panel: 'output',
    check: null,         // the open file's last check: {name, error, ms, where}
    results: null, tests: null, debug: null, jobs: {}, view: 'output', resultCompiler: null,
  };

  function store(key, value) { try { localStorage.setItem('motl.ide.' + key, JSON.stringify(value)); } catch (e) {} }
  function load(key, fallback) {
    try { const v = localStorage.getItem('motl.ide.' + key); return v === null ? fallback : JSON.parse(v); } catch (e) { return fallback; }
  }

  async function api(method, url, body) {
    const res = await fetch(url, { method, headers: body ? { 'Content-Type': 'application/json' } : {}, body: body ? JSON.stringify(body) : undefined });
    const data = await res.json().catch(() => ({ error: res.statusText }));
    if (!res.ok) throw new Error(data.error || res.statusText);
    return data;
  }

  // ---------------------------------------------------------------- compiler
  // Checking and formatting run in this page, on the compiler built for
  // WebAssembly (/motlc.wasm, run by motlc.js and wasi.js). Until it has
  // loaded, or if it can't, the server does them (/api/check, /api/format).

  const compiler = { local: null };
  if (window.MotLC && window.WebAssembly) {
    MotLC.load(fetch('/motlc.wasm')).then((m) => { compiler.local = m; scheduleCheck(0); },
      (e) => console.info('motlc.wasm did not load, so the server checks and formats: ' + e.message));
  }
  const parseError = window.MotLC ? MotLC.parseError : (raw) => ({ raw, message: raw.split('\n')[0], help: '', code: '', path: '', line: 0, col: 0 });

  // The stored form of `text`, or with `display` a view of it: {parsed, text, lines}.
  async function formatText(text, display) {
    if (compiler.local) {
      try { return display ? await compiler.local.view(text, display.indent, display.width) : await compiler.local.format(text); } catch (e) { /* the server's turn */ }
    }
    return api('POST', '/api/format', display ? { text, indent: display.indent, width: display.width } : { text, stored: true });
  }

  // The first error in one file, or in a package's files: {ok, error, where}.
  async function checkFiles(files, isPackage, test) {
    if (compiler.local) {
      try {
        const r = isPackage ? await compiler.local.checkPackage(files, { test }) : await compiler.local.checkFile(Object.values(files)[0], { test });
        return Object.assign(r, { where: 'browser' });
      } catch (e) { /* the server's turn */ }
    }
    const r = await api('POST', '/api/check', { files, package: isPackage, test });
    if (r.status === 0) return { ok: true, where: 'server' };
    if (r.status === 1 && r.stderr.startsWith('error: ')) return { ok: false, error: parseError(r.stderr), where: 'server' };
    throw new Error(r.stderr.trim() || 'The check failed.');
  }

  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const fmt = (text) => esc(text).replace(/`([^`]+)`/g, '<code>$1</code>');
  const key = (root, path) => root + ':' + path;
  const tab = () => state.tabs[state.active];

  // ---------------------------------------------------------------- files

  async function loadTree(root) {
    state.trees[root] = (await api('GET', '/api/tree?root=' + root)).tree;
    for (const k of Object.keys(savedTexts)) if (k.startsWith(root + ':')) delete savedTexts[k];
    renderTree(root);
  }

  function renderTree(root) {
    const t = tab();
    function items(nodes) {
      return nodes.map((n) => {
        const k = key(root, n.path);
        if (n.dir) {
          const collapsed = state.collapsed.has(k) || (!state.collapsed.has('open:' + k) && root === 'motl' && n.path.includes('/'));
          return '<li><button class="node' + (collapsed ? ' collapsed' : '') + '" data-dir="' + esc(k) + '">' + ICON.chev + ICON.folder +
            '<span>' + esc(n.name) + '</span>' + (n.package ? '<span class="pkg">package</span>' : '') + '</button>' +
            '<ul class="tree">' + items(n.children) + '</ul></li>';
        }
        const act = t && t.root === root && t.path === n.path ? ' active' : '';
        return '<li><button class="node' + act + '" data-file="' + esc(k) + '">' + ICON.file + '<span>' + esc(n.name) + '</span></button></li>';
      }).join('');
    }
    $('tree-' + root).innerHTML = items(state.trees[root]);
  }

  async function openFile(root, path, line) {
    let i = state.tabs.findIndex((x) => x.root === root && x.path === path);
    if (i < 0) {
      let data;
      try { data = await api('GET', '/api/file?root=' + root + '&path=' + encodeURIComponent(path)); } catch (e) { return toast(e.message); }
      if (data.error) return toast(data.error);
      const t = { root, path, text: data.text, saved: data.text, lang: H.languageOf(path) };
      await present(t, data.text);
      state.tabs.push(t);
      i = state.tabs.length - 1;
    }
    activate(i);
    if (line) goToLine(line);
    document.body.classList.remove('drawer');
  }

  function activate(i) {
    if (state.active >= 0 && state.tabs[state.active]) state.tabs[state.active].text = $('source').value;
    state.active = i;
    const t = tab();
    $('welcome').hidden = !!t;
    $('editor').hidden = !t;
    if (t) {
      $('source').value = t.text;
      $('source').scrollLeft = 0;
    }
    renderTabs();
    renderEditor();
    renderTree('workspace');
    renderTree('motl');
    store('tabs', state.tabs.map((x) => [x.root, x.path]));
    store('active', state.active);
    scheduleCheck(0);
  }

  function closeTab(i) {
    const t = state.tabs[i];
    if (t.text !== t.saved && !confirm('Close ' + t.path + ' without saving?')) return;
    state.tabs.splice(i, 1);
    if (state.active >= state.tabs.length) state.active = state.tabs.length - 1;
    else if (i < state.active) state.active -= 1;
    const a = state.active;
    state.active = -1;
    activate(a);
  }

  function renderTabs() {
    $('tabs').innerHTML = state.tabs.map((t, i) =>
      '<button class="ftab' + (t.text !== t.saved ? ' dirty' : '') + '" role="tab" aria-selected="' + (i === state.active) + '" data-tab="' + i + '" title="' + esc(t.root + '/' + t.path) + '">' +
      '<span class="name">' + esc(t.path.split('/').pop()) + '</span><span class="x" data-close="' + i + '" aria-label="Close">' + ICON.x + '</span></button>').join('');
    const t = tab();
    $('saveBtn').disabled = !t || t.text === t.saved;
  }

  // MotL files must end with a newline and have no trailing spaces (SPEC.md
  // section 2). Saving and checking both tidy them; neither moves a token.
  function tidy(t) {
    if (!t.path.endsWith('.motl') && !t.path.endsWith('motl.toml')) return t.text;
    const trimmed = t.text.split('\n').map((l) => l.replace(/ +$/, '')).join('\n').replace(/\n*$/, '');
    return trimmed ? trimmed + '\n' : '';
  }

  // ---------------------------------------------------------------- views
  // A MotL file holds its stored form (SPEC.md section 4.1). The editor shows
  // a view of it, at the indent and width chosen here, and saving turns the
  // view back into the stored form. t.lines gives, for each line of the
  // view, the file's line it begins (0 for a blank or continued line), so
  // messages, breakpoints and the debugger keep the file's line numbers.

  const isMotl = (t) => t.path.endsWith('.motl');

  async function present(t, stored) {
    t.stored = stored;
    t.lines = null;
    if (!isMotl(t)) return;
    let v;
    try { v = await formatText(stored, state.display); } catch (e) { return; }
    if (!v.parsed) return;
    t.text = t.saved = v.text;
    t.lines = v.lines;
  }

  // The row of the view where file line `line` begins.
  function viewRow(t, line) {
    if (!t || !t.lines || !line) return line;
    const i = t.lines.findIndex((l) => l >= line);
    return i < 0 ? t.lines.length : i + 1;
  }

  // How many characters fit across the editor: for the "fit" choices.
  function fitWidth() {
    const probe = document.createElement('span');
    probe.textContent = 'x'.repeat(40);
    probe.style.cssText = 'position:absolute;visibility:hidden;white-space:pre;font:' + getComputedStyle(src).font;
    document.body.appendChild(probe);
    const ch = probe.getBoundingClientRect().width / 40 || 8;
    probe.remove();
    const box = $('editor').hidden ? $('main') : document.querySelector('#editor .code');
    return Math.max(20, Math.floor((box.clientWidth - 12) / ch));
  }

  async function setView(choice) {
    const [indent, w] = choice.split('/');
    state.display = { indent: +indent, width: w === 'fit' ? fitWidth() : +w, choice };
    store('display', state.display);
    if (tab()) tab().text = $('source').value;
    for (const t of state.tabs) {
      if (isMotl(t) && t.text === t.saved) await present(t, t.stored);
    }
    if (tab()) $('source').value = tab().text;
    renderEditor();
    scheduleCheck(0);
  }

  async function save(t) {
    t = t || tab();
    if (!t) return;
    if (t === tab()) t.text = $('source').value;
    let text = tidy(t);
    if (isMotl(t)) {
      const r = await formatText(t.text);
      if (r.parsed) text = r.text;
    }
    await api('PUT', '/api/file', { root: t.root, path: t.path, text });
    savedTexts[key(t.root, t.path)] = text;
    t.text = t.saved = text;
    await present(t, text);
    if (t === tab() && $('source').value !== t.text) {
      const pos = $('source').selectionStart;
      $('source').value = t.text;
      $('source').setSelectionRange(Math.min(pos, t.text.length), Math.min(pos, t.text.length));
    }
    renderTabs();
    renderEditor();
  }

  async function saveAll() {
    if (tab()) tab().text = $('source').value;
    for (const t of state.tabs) if (t.text !== t.saved) await save(t);
  }

  // ---------------------------------------------------------------- editor

  const src = $('source');
  let pending = 0;

  function lineHeight() { return parseFloat(getComputedStyle(src).lineHeight) || 21; }

  function renderEditor() {
    const t = tab();
    if (!t) return;
    const text = src.value;
    const n = text.split('\n').length;
    const k = key(t.root, t.path);
    const bps = new Set(state.breakpoints[k] || []);
    // a view's line numbers are the file's, once the view is edited its own
    if (t.lines && t.lines.length !== n - (text.endsWith('\n') ? 1 : 0)) t.lines = null;
    const at = state.errorAt && key(state.errorAt.root, state.errorAt.path) === k ? state.errorAt : null;
    const err = at ? (at.view ? at.line : viewRow(t, at.line)) : 0;
    const cur = viewRow(t, state.debugAt && key(state.debugAt.root, state.debugAt.path) === k ? state.debugAt.line : 0);
    let g = '';
    for (let i = 1; i <= n; i++) {
      const line = t.lines ? t.lines[i - 1] : i;
      const cls = line && bps.has(line) ? 'bp' : i === err ? 'err' : i === cur ? 'cur' : '';
      g += '<span' + (cls ? ' class="' + cls + '"' : '') + (line ? ' data-line="' + line + '">' + line : '>&nbsp;') + '</span>';
    }
    $('gutter').innerHTML = g;
    $('hl').innerHTML = H.highlight(text, t.lang, isMotl(t) ? state.display.indent : 4) + ' ';
    src.rows = Math.max(n + 1, 6);
    const lh = lineHeight();
    for (const [id, line] of [['errMarker', err], ['curMarker', cur]]) {
      const m = $(id);
      m.style.display = line ? 'block' : 'none';
      m.style.top = ((line - 1) * lh) + 'px';
      m.style.height = lh + 'px';
    }
    t.text = text;
    renderTabs();
  }

  src.addEventListener('input', () => {
    // A run's error is gone once its line changes; the next check marks the text as it is now.
    const at = state.errorAt;
    if (at && !at.view && tab() && key(at.root, at.path) === key(tab().root, tab().path)) state.errorAt = null;
    cancelAnimationFrame(pending);
    pending = requestAnimationFrame(renderEditor);
    scheduleCheck();
  });
  src.addEventListener('scroll', () => { $('hl').scrollLeft = src.scrollLeft; });
  src.addEventListener('keydown', (e) => {
    const t = tab();
    if (e.key === 'Tab' && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      const motl = t && isMotl(t);
      document.execCommand('insertText', false, t && t.lang === 'makefile' ? '\t' : ' '.repeat(motl ? state.display.indent : 4));
    }
  });
  document.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === 's') { e.preventDefault(); save().catch((x) => toast(x.message)); }
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { e.preventDefault(); run(); }
  });

  // Select the view row where file line `line` begins.
  function goToLine(line) {
    line = viewRow(tab(), line);
    const lines = src.value.split('\n');
    let pos = 0;
    for (let i = 0; i < line - 1 && i < lines.length; i++) pos += lines[i].length + 1;
    src.focus({ preventScroll: true });
    src.setSelectionRange(pos, pos + (lines[line - 1] || '').length);
    const top = $('editor').getBoundingClientRect().top + window.scrollY + (line - 1) * lineHeight();
    window.scrollTo({ top: Math.max(0, top - window.innerHeight / 3), behavior: 'smooth' });
  }

  // Tap a line number to set or clear a breakpoint.
  $('gutter').addEventListener('click', (e) => {
    const s = e.target.closest('[data-line]');
    const t = tab();
    if (!s || !t) return;
    const k = key(t.root, t.path);
    const set = new Set(state.breakpoints[k] || []);
    const line = +s.dataset.line;
    if (set.has(line)) set.delete(line); else set.add(line);
    state.breakpoints[k] = [...set].sort((a, b) => a - b);
    if (!state.breakpoints[k].length) delete state.breakpoints[k];
    store('breakpoints', state.breakpoints);
    renderEditor();
    if (state.debug && state.debug.id && state.debug.status === 'stopped') debugCmd('breakpoints');
  });

  // ---------------------------------------------------------------- dock

  function setDock(open) {
    $('dock').classList.toggle('open', open);
    $('dockToggle').setAttribute('aria-expanded', open);
    store('dock', open);
    fitDock();
  }
  function fitDock() { $('dockSpace').style.height = $('dock').offsetHeight + 'px'; }
  new ResizeObserver(fitDock).observe($('dock'));

  // The one-line status. `panel` is the dock panel that says more about it:
  // the one showing, unless a check set it.
  function setSummary(kind, text, panel) {
    $('summary').className = kind || '';
    $('summary').textContent = text;
    state.summaryPanel = panel || state.panel;
  }

  function showPanel(name) {
    state.panel = name;
    $('dockTitle').textContent = { check: 'Check', output: 'Output', tests: 'Tests', debug: 'Debug', jobs: 'Jobs' }[name];
    document.querySelectorAll('[data-panel]').forEach((b) => b.setAttribute('aria-selected', b.dataset.panel === name));
    renderPanel();
    fitDock();
  }

  function renderPanel() {
    const p = $('panel');
    if (state.panel === 'check') p.innerHTML = checkHtml();
    else if (state.panel === 'output') p.innerHTML = outputHtml();
    else if (state.panel === 'tests') p.innerHTML = testsHtml();
    else if (state.panel === 'debug') p.innerHTML = debugHtml();
    else p.innerHTML = jobsHtml();
    fitDock();
  }

  // An error's line as the gutter numbers it: the file's. A check's error
  // in an open tab is at a row of its view (e.view).
  function fileLine(e) {
    const t = e.view && state.tabs.find((x) => x.root === e.root && x.path === e.path);
    if (!t || !t.lines) return e.line;
    for (let i = Math.min(e.line, t.lines.length) - 1; i >= 0; i--) if (t.lines[i]) return t.lines[i];
    return e.line;
  }

  function where(e) {
    if (!e.path) return esc('line ' + fileLine(e) + ', column ' + e.col);
    return esc(e.path.split('/').slice(-2).join('/') + ':' + fileLine(e) + ':' + e.col);
  }

  function errorCard(e) {
    let snippet = '';
    const t = e.root && state.tabs.find((x) => x.root === e.root && x.path === e.path);
    const text = t ? t.text.split('\n')[(e.view ? e.line : viewRow(t, e.line)) - 1] : undefined;
    if (text !== undefined && e.line) {
      const num = String(fileLine(e));
      snippet = '<pre class="snippet">' + esc(num + ' | ' + text) + '\n' + ' '.repeat(num.length) + ' | ' + ' '.repeat(Math.max(0, e.col - 1)) + '^</pre>';
    }
    const link = e.root ? '<a href="#" data-goto="' + esc(e.root + ':' + e.path + ':' + fileLine(e)) + '">' + where(e) + '</a>' : where(e);
    return '<div class="errcard"><div class="what">' + fmt(e.message) + '</div><div class="where">' + link + ' · ' + esc(e.code) + '</div>' +
      snippet + (e.help ? '<div class="help"><b>Help</b>' + fmt(e.help) + '</div>' : '') + '</div>';
  }

  function outcomeHtml(r) {
    switch (r.outcome) {
      case 'exit': return '<div class="outcome exit">Exited with status ' + r.status + '</div>';
      case 'trap': return '<div class="outcome trap">Trapped: <code>' + esc(r.trap) + '</code></div>';
      case 'error': return errorCard(r);
      case 'timeout': return '<div class="outcome timeout">' + esc(r.message) + '</div>';
      case 'build_failed': return '<div class="outcome bad">The build failed at the ' + esc(r.stage) + ' step.</div><pre class="box">' + esc(r.message) + '</pre>';
      default: return '<div class="outcome bad">' + esc(r.outcome) + '</div>' + (r.message ? '<pre class="box">' + esc(r.message) + '</pre>' : '');
    }
  }

  function checkHtml() {
    const c = state.check;
    if (!c) return '<p class="hint">A MotL file is checked as you type, with the rest of its package.</p>';
    if (c.failed) return '<div class="outcome bad">The check could not run: ' + esc(c.failed) + '</div>';
    const how = '<p class="hint">Checked ' + (c.where === 'browser' ? 'in this browser' : 'on the server') + ' in ' + c.ms + ' ms.</p>';
    if (!c.error) return '<div class="strip ok">No errors in ' + esc(c.name) + '.</div>' + how;
    return errorCard(c.error) + how;
  }

  function outputHtml() {
    const d = state.results;
    if (!d) return '<p class="hint">Run builds the open file\'s package (or the file itself) and runs it. With "All three", every compiler runs it and their results are compared.</p>';
    if (!d.results.length) return '<div class="strip warn">No compiler is built yet. Use Build compilers under MotL source.</div>';
    const n = d.results.length;
    let html = '<div class="strip ' + (d.agree ? 'ok' : 'warn') + '">' +
      (d.agree ? (n === 1 ? 'One compiler ran.' : 'All ' + n + ' compilers agree.') : 'The compilers disagree. That points at a gap in the spec.') +
      (d.missing.length ? ' Not built: ' + d.missing.map((c) => NAMES[c]).join(', ') + '.' : '') + '</div>';
    if (!state.resultCompiler || !d.results.some((r) => r.compiler === state.resultCompiler)) state.resultCompiler = d.results[0].compiler;
    html += '<div class="dtabs">' + d.results.map((r) => '<button class="tab" data-rc="' + r.compiler + '" aria-selected="' + (r.compiler === state.resultCompiler) + '"><span class="dot ' + r.outcome + '"></span>' + NAMES[r.compiler] + '</button>').join('') + '</div>';
    const r = d.results.find((x) => x.compiler === state.resultCompiler);
    const views = [['output', 'Output']];
    if (r.c) views.push(['c', 'Emitted C']);
    if (r.asm) views.push(['asm', 'ARM64']);
    if (!views.some((v) => v[0] === state.view)) state.view = 'output';
    html += '<div class="dtabs views">' + views.map(([k, l]) => '<button class="tab" data-view="' + k + '" aria-selected="' + (k === state.view) + '">' + l + '</button>').join('') + '</div><div class="res">';
    if (state.view === 'output') {
      html += outcomeHtml(r);
      if (r.outcome !== 'error' && r.outcome !== 'build_failed') {
        html += r.stdout ? '<pre>' + esc(r.stdout) + (r.truncated ? '\n[output cut at 256 KB]' : '') + '</pre>' : '<pre class="empty">No output.</pre>';
        if (r.stderr && r.outcome !== 'trap') html += '<pre>' + esc(r.stderr) + '</pre>';
      }
    } else {
      html += '<pre class="hlbox">' + H.highlight(r[state.view] || '', state.view === 'c' ? 'c' : 'asm') + '</pre>';
    }
    return html + '</div>';
  }

  function testsHtml() {
    const d = state.tests;
    if (!d) return '<p class="hint">Test builds the package\'s tests (every <code>test "..."</code> block, closed by <code>end test</code>) and runs each one in its own process. A test passes if it returns, and fails if it traps, as <code>expect</code> and <code>expect_equal</code> do.</p>';
    if (d.outcome === 'error') return errorCard(d);
    if (d.outcome === 'build_failed') return outcomeHtml(d);
    let html = '';
    if (!d.tests.length) html += '<p class="hint">No tests yet. Add one: <code>test "adds"</code>, then <code>expect_equal(got: add(left: 1, right: 2), expected: 3);</code>, then <code>end test</code></p>';
    else {
      const failed = d.tests.filter((t) => !t.ok).length;
      html += '<div class="strip ' + (failed ? 'bad' : 'ok') + '">' + (failed ? failed + ' of ' + d.tests.length + ' failed.' : 'All ' + d.tests.length + ' passed.') + '</div>';
      html += '<ul class="tests">' + d.tests.map((t) => '<li class="' + (t.ok ? 'pass' : 'fail') + '"><span class="mark">' + (t.ok ? 'ok' : 'FAIL') + '</span>' +
        (t.root ? '<a href="#" data-goto="' + esc(t.root + ':' + t.path + ':' + t.line) + '">' + esc(t.name) + '</a>' : esc(t.name)) +
        (t.detail ? '<pre>' + esc(t.detail.trimEnd()) + '</pre>' : '') +
        '<div class="acts"><button type="button" data-debugtest="' + t.index + '">Debug this test</button></div></li>').join('') + '</ul>';
    }
    const other = d.output.split('\n').filter((l) => l && !/^(ok  |FAIL|     |[0-9]+ tests?:)/.test(l)).join('\n');
    if (other) html += '<div class="dbgsec"><h3>Printed by the tests</h3></div><div class="res"><pre>' + esc(other) + '</pre></div>';
    return html;
  }

  function varsHtml(vars) {
    return '<ul class="vars">' + vars.map((v) => {
      const head = '<span class="vn">' + esc(v.name) + '</span> = ';
      if (v.children) {
        return '<li><details><summary>' + head + '<span class="vt">' + esc(v.type) + '</span></summary>' + varsHtml(v.children) + '</details></li>';
      }
      return '<li>' + head + esc(v.value) + '<span class="vt">' + esc(v.type) + '</span></li>';
    }).join('') + '</ul>';
  }

  function debugHtml() {
    const d = state.debug;
    if (!d) return '<p class="hint">Debug builds the package without optimization and stops at the start of <code>main</code>. Tap a line number to set a breakpoint; then Continue runs to it. Step over runs one MotL line, Step into enters a call, Step out finishes the function.</p>';
    if (d.build_error) return errorCard(d.build_error);
    const stopped = d.status === 'stopped';
    const btn = (cmd, label, primary) => '<button type="button" data-dbg="' + cmd + '"' + (primary ? ' class="primary"' : '') + (stopped || cmd === 'stop' ? '' : ' disabled') + '>' + label + '</button>';
    let html = '<div class="dbgbar">' + btn('continue', 'Continue', true) + btn('next', 'Step over') + btn('step', 'Step into') + btn('out', 'Step out') +
      (d.status === 'running' ? '<button type="button" data-dbg="pause">Pause</button>' : '') + btn('stop', 'Stop') + '</div>';
    if (d.status === 'stopped') {
      const at = d.path ? d.path.split('/').pop() + ':' + d.line : 'line ' + d.line;
      html += '<div class="dbgsec"><h3>Stopped</h3>' + esc(d.reason === 'signal' || d.reason === 'exception' ? 'The program trapped or crashed at ' + at + '. ' + (d.detail || '') : 'At ' + at + (d.reason === 'breakpoint' ? ', a breakpoint.' : '.')) + '</div>';
      html += '<div class="dbgsec"><h3>Call stack</h3><ul class="frames">' + (d.frames || []).map((f, i) => '<li' + (i === 0 ? ' class="top"' : '') + '>' +
        (f.root ? '<a href="#" data-goto="' + esc(f.root + ':' + f.path + ':' + f.line) + '">' + esc(f.fn) + '</a>' : esc(f.fn)) + ' <span class="muted">line ' + f.line + '</span></li>').join('') + '</ul></div>';
      html += '<div class="dbgsec"><h3>Variables</h3>' + ((d.vars || []).length ? varsHtml(d.vars) : '<span class="muted">none in scope</span>') + '</div>';
    } else if (d.status === 'running') {
      html += '<div class="dbgsec">Running. Pause stops it where it is.</div>';
    } else if (d.status === 'exited') {
      html += '<div class="dbgsec">' + (d.exit_status === null || d.exit_status === undefined ? 'The session has ended.' : 'The program exited with status ' + d.exit_status + (d.exit_status === 101 ? ' (a trap)' : '') + '.') + '</div>';
    } else {
      html += '<div class="outcome bad">' + esc(d.message || 'The debugger hit a problem.') + '</div>';
    }
    if (d.output) html += '<div class="dbgsec"><h3>Program output</h3></div><div class="res"><pre>' + esc(d.output) + '</pre></div>';
    return html;
  }

  function jobsHtml() {
    const ids = Object.keys(state.jobs).sort((a, b) => b - a);
    if (!ids.length) return '<p class="hint">Jobs build and test MotL itself. Start one from MotL source in the file list: Build compilers runs <code>make all</code>, Run corpus runs <code>make test</code>.</p>';
    return ids.map((id) => {
      const j = state.jobs[id];
      const st = j.status === 'running' ? 'running' : (j.exit === 0 ? 'done' : 'failed with status ' + j.exit);
      return '<div class="dbgsec"><h3>' + esc(j.command) + ' · ' + esc(st) + '</h3></div><div class="res"><pre>' + esc(j.output.slice(-20000) || ' ') + '</pre></div>';
    }).join('');
  }

  // ---------------------------------------------------------------- checking
  // The open file is checked as you type: a file in a package's src, its
  // motl.toml or its glossary.txt with the whole package, any other .motl
  // file on its own. Open tabs give their unsaved text; the rest of the
  // package comes from the server once, then from memory.

  const savedTexts = {}; // "root:path" -> the file's text on disk
  let checkTimer = 0;
  let checkCount = 0;

  function scheduleCheck(delay) {
    clearTimeout(checkTimer);
    checkTimer = setTimeout(() => checkNow().catch((e) => {
      // Say so in the Check panel only: the status line keeps the last run.
      state.check = { failed: e.message };
      if (state.panel === 'check') renderPanel();
    }), delay === undefined ? 250 : delay);
  }

  // The package folder holding root:path, and its tree node, or null.
  function packageOf(root, path) {
    const parts = path.split('/');
    let nodes = state.trees[root];
    let found = null;
    for (let i = 0; i < parts.length - 1 && nodes; i++) {
      const n = nodes.find((x) => x.dir && x.name === parts[i]);
      if (!n) break;
      if (n.package) found = { dir: parts.slice(0, i + 1).join('/'), node: n };
      nodes = n.children;
    }
    return found;
  }

  // A package's files, by path in the package, as the compiler reads them.
  function packagePaths(node) {
    const out = [];
    const walk = (n, rel) => {
      for (const c of n.children) {
        if (c.dir) walk(c, rel + '/' + c.name);
        else if (c.name.endsWith('.motl')) out.push(rel + '/' + c.name);
      }
    };
    for (const c of node.children) {
      if (!c.dir && (c.name === 'motl.toml' || c.name === 'glossary.txt')) out.push(c.name);
      else if (c.dir && c.name === 'src') walk(c, 'src');
    }
    return out;
  }

  // A path with each `name/..` taken out: 'a/../b' is 'b', '../x' stays.
  function tidyPath(path) {
    const out = [];
    for (const part of path.split('/')) {
      if (part === '' || part === '.') continue;
      if (part === '..' && out.length && out[out.length - 1] !== '..') out.pop();
      else out.push(part);
    }
    return out.join('/');
  }

  // The tree node of the folder root:dir, or null.
  function folderAt(root, dir) {
    let node = null;
    let nodes = state.trees[root];
    for (const part of dir.split('/')) {
      node = (nodes || []).find((x) => x.dir && x.name === part) || null;
      if (!node) return null;
      nodes = node.children;
    }
    return node;
  }

  // Adds the files of the packages a package uses (SPEC.md section 12.4),
  // and of those they use, by their paths from the first package:
  // '../front/src/parser.motl'. `dir` is the package's folder in the tree,
  // `from` its path from the first package.
  async function addUsed(root, dir, from, files, seen) {
    const toml = files[from ? from + '/motl.toml' : 'motl.toml'] || '';
    for (const folder of listedIn(toml, 'uses')) {
      const full = tidyPath(dir + '/' + folder);
      if (!folder || seen.has(full)) continue;
      seen.add(full);
      const node = folderAt(root, full);
      if (!node) continue;
      const rel = tidyPath((from ? from + '/' : '') + folder);
      await Promise.all(packagePaths(node).map(async (p) => {
        const got = await textFor(root, full + '/' + p);
        if (got) files[rel + '/' + p] = got.text;
      }));
      await addData(root, full, rel, files);
      await addUsed(root, full, rel, files, seen);
    }
  }

  // The folders a list setting of motl.toml names, `uses` or `data`.
  function listedIn(toml, key) {
    const m = new RegExp('^' + key + ' = \\[(.*)\\]$', 'm').exec(toml || '');
    return m && m[1] ? m[1].split(', ').map((e) => e.replace(/^"|"$/g, '')) : [];
  }

  // Adds the files of the folders a package's `data` lists (SPEC.md
  // section 12.5), by their paths from the first package. `dir` is the
  // package's folder in the tree, `from` its path from the first package.
  async function addData(root, dir, from, files) {
    const toml = files[from ? from + '/motl.toml' : 'motl.toml'];
    for (const folder of listedIn(toml, 'data')) {
      const full = tidyPath(dir + '/' + folder);
      const rel = tidyPath((from ? from + '/' : '') + folder);
      const node = folderAt(root, full);
      if (!node) {
        // a file listed as a folder goes too, so the check can say it is one
        const got = await textFor(root, full);
        if (got) files[rel] = got.text;
        continue;
      }
      const paths = [];
      const walk = (n, at) => n.children.forEach((c) => (c.dir ? walk(c, at + '/' + c.name) : paths.push(at + '/' + c.name)));
      walk(node, '');
      await Promise.all(paths.map(async (p) => {
        const got = await textFor(root, full + p);
        if (got) files[rel + p] = got.text;
      }));
    }
  }

  // What a check reads for root:path: an open tab's text, tidied as saving
  // would, or the saved file's; {text, view} or null.
  async function textFor(root, path) {
    const t = state.tabs.find((x) => x.root === root && x.path === path);
    if (t) {
      if (t === tab()) t.text = src.value;
      return { text: tidy(t), view: true };
    }
    const k = key(root, path);
    if (!(k in savedTexts)) {
      const data = await api('GET', '/api/file?root=' + root + '&path=' + encodeURIComponent(path)).catch(() => ({}));
      savedTexts[k] = typeof data.text === 'string' ? data.text : null;
    }
    return savedTexts[k] === null ? null : { text: savedTexts[k], view: false };
  }

  async function checkNow() {
    const t = tab();
    if (!t) return;
    const pkg = packageOf(t.root, t.path);
    const rel = pkg ? t.path.slice(pkg.dir.length + 1) : '';
    const inPackage = pkg && (rel === 'motl.toml' || rel === 'glossary.txt' || (rel.startsWith('src/') && rel.endsWith('.motl')));
    if (!inPackage && !isMotl(t)) return;
    const n = ++checkCount;
    const files = {};
    const views = {};
    const paths = inPackage ? packagePaths(pkg.node) : [t.path.split('/').pop()];
    await Promise.all(paths.map(async (p) => {
      const full = inPackage ? pkg.dir + '/' + p : t.path;
      const got = await textFor(t.root, full);
      if (got) { files[p] = got.text; views[p] = got.view; }
    }));
    if (inPackage) {
      await addData(t.root, pkg.dir, '', files);
      await addUsed(t.root, pkg.dir, '', files, new Set([pkg.dir]));
    }
    // A library has no main, and can't be built: check it as its tests are.
    const test = !!inPackage && /^kind = "library"$/m.test(files['motl.toml'] || '');
    const started = performance.now();
    const r = await checkFiles(files, !!inPackage, test);
    if (n !== checkCount) return; // a newer check has started
    const ms = Math.max(1, Math.round(performance.now() - started));
    let error = null;
    if (!r.ok) {
      const p = inPackage ? r.error.path || 'motl.toml' : paths[0];
      const path = inPackage ? pkg.dir + '/' + p : t.path;
      error = Object.assign({}, r.error, { root: t.root, path, view: !!views[p] });
    }
    state.check = { name: inPackage ? pkg.dir.split('/').pop() : t.path.split('/').pop(), error, ms, where: r.where };
    if (error) {
      state.errorAt = { root: error.root, path: error.path, line: error.line, view: error.view };
      setSummary('bad', (inPackage ? error.path.split('/').pop() + ':' : 'line ') + fileLine(error) + ': ' + error.message.replace(/`/g, ''), 'check');
    } else {
      state.errorAt = null;
      setSummary('ok', 'No errors', 'check');
    }
    renderEditor();
    if (state.panel === 'check') renderPanel();
  }

  // ---------------------------------------------------------------- actions

  function compilerChoice() { return $('compiler').value; }
  function oneCompiler() { const c = compilerChoice(); return c === 'all' ? 'rust' : c; }

  function requireTab() {
    const t = tab();
    if (!t) { toast('Open a file first.'); return null; }
    return t;
  }

  function markError(e) {
    state.errorAt = e && e.root ? { root: e.root, path: e.path, line: e.line } : null;
    renderEditor();
  }

  async function run() {
    const t = requireTab();
    if (!t) return;
    try { await saveAll(); } catch (e) { return toast(e.message); }
    setDock(true);
    showPanel('output');
    setSummary('', 'Building and running…');
    $('runBtn').disabled = true;
    try {
      const c = compilerChoice();
      const d = await api('POST', '/api/run', { root: t.root, path: t.path, compilers: c === 'all' ? ['rust'] : [c] });
      state.results = d;
      const err = d.results.find((x) => x.outcome === 'error');
      markError(err);
      const r = d.results[0];
      if (!r) setSummary('warn', 'No compiler is built');
      else if (err) setSummary('bad', (err.path ? err.path.split('/').pop() + ':' : 'line ') + err.line + ': ' + err.message.replace(/`/g, ''));
      else if (r.outcome === 'exit') setSummary(d.agree ? 'ok' : 'warn', ((r.stdout || '').trim().split('\n')[0] || 'No output') + (r.status ? ' · status ' + r.status : '') + (d.agree ? '' : ' · compilers disagree'));
      else if (r.outcome === 'trap') setSummary('warn', 'Trapped: ' + r.trap);
      else setSummary('bad', r.outcome.replace('_', ' '));
      if (err && err.root && (err.root !== t.root || err.path !== t.path)) openFile(err.root, err.path, err.line);
    } catch (e) {
      setSummary('warn', e.message);
    } finally {
      $('runBtn').disabled = false;
      renderPanel();
    }
  }

  async function test() {
    const t = requireTab();
    if (!t) return;
    try { await saveAll(); } catch (e) { return toast(e.message); }
    setDock(true);
    showPanel('tests');
    setSummary('', 'Building and running the tests…');
    $('testBtn').disabled = true;
    try {
      const d = await api('POST', '/api/test', { root: t.root, path: t.path, compiler: oneCompiler() });
      state.tests = d;
      markError(d.outcome === 'error' ? d : null);
      if (d.outcome === 'error') setSummary('bad', d.message.replace(/`/g, ''));
      else if (d.outcome === 'build_failed') setSummary('bad', 'The test build failed');
      else {
        const failed = d.tests.filter((x) => !x.ok).length;
        setSummary(failed ? 'bad' : 'ok', d.tests.length + ' tests: ' + (d.tests.length - failed) + ' passed, ' + failed + ' failed');
      }
    } catch (e) {
      setSummary('warn', e.message);
    } finally {
      $('testBtn').disabled = false;
      renderPanel();
    }
  }

  function allBreakpoints() {
    const out = [];
    for (const [k, lines] of Object.entries(state.breakpoints)) {
      const i = k.indexOf(':');
      for (const line of lines) out.push({ root: k.slice(0, i), path: k.slice(i + 1), line });
    }
    return out;
  }

  async function applyDebug(d) {
    state.debug = d;
    if (d.status === 'stopped' && d.root) {
      state.debugAt = { root: d.root, path: d.path, line: d.line };
      if (!tab() || tab().root !== d.root || tab().path !== d.path) await openFile(d.root, d.path);
      renderEditor();
      goToLine(d.line);
      setSummary('', 'Stopped at ' + d.path.split('/').pop() + ':' + d.line);
    } else {
      state.debugAt = null;
      renderEditor();
      if (d.build_error) { markError(d.build_error); setSummary('bad', d.build_error.message.replace(/`/g, '')); }
      else if (d.status === 'exited') setSummary(d.exit_status === 0 ? 'ok' : 'warn', d.exit_status === undefined || d.exit_status === null ? 'Debug session ended' : 'Exited with status ' + d.exit_status);
      else if (d.status === 'running') setSummary('', 'Running…');
      else setSummary('bad', d.message || 'Debugger error');
    }
    renderPanel();
  }

  async function debugStart(testIndex) {
    const t = requireTab();
    if (!t) return;
    try { await saveAll(); } catch (e) { return toast(e.message); }
    setDock(true);
    showPanel('debug');
    setSummary('', 'Building for the debugger…');
    try {
      const body = { action: 'start', root: t.root, path: t.path, compiler: oneCompiler(), breakpoints: allBreakpoints() };
      if (testIndex !== undefined) body.test = testIndex;
      await applyDebug(await api('POST', '/api/debug', body));
    } catch (e) {
      setSummary('warn', e.message);
    }
  }

  async function debugCmd(action) {
    if (!state.debug || !state.debug.id) return;
    try {
      const d = await api('POST', '/api/debug', { action, id: state.debug.id, breakpoints: allBreakpoints() });
      if (action === 'breakpoints') { state.debug = Object.assign(state.debug, { output: d.output }); return; }
      await applyDebug(d);
    } catch (e) {
      setSummary('warn', e.message);
    }
  }

  async function startJob(kind) {
    setDock(true);
    showPanel('jobs');
    try {
      const { id } = await api('POST', '/api/job', { kind });
      const poll = async () => {
        const j = await api('GET', '/api/job?id=' + id);
        state.jobs[id] = j;
        setSummary(j.status === 'running' ? '' : j.exit === 0 ? 'ok' : 'bad', j.command + ': ' + (j.status === 'running' ? 'running…' : j.exit === 0 ? 'done' : 'failed'));
        if (state.panel === 'jobs') renderPanel();
        if (j.status === 'running') setTimeout(poll, 1000);
        else loadTree('motl');
      };
      poll();
    } catch (e) {
      toast(e.message);
    }
  }

  // The folder new files go in: the open file's folder, or its package's src.
  function currentFolder() {
    const t = tab();
    if (!t || t.root !== 'workspace') return '';
    const parts = t.path.split('/');
    parts.pop();
    return parts.join('/');
  }

  async function fileAction(act) {
    try {
      if (act === 'new-program' || act === 'new-library') {
        const name = prompt('Package name (lowercase, like my_app):');
        if (!name) return;
        await api('POST', '/api/new', { root: 'workspace', path: name, kind: act === 'new-program' ? 'program' : 'library' });
        await loadTree('workspace');
        await openFile('workspace', name + '/src/main.motl');
      } else if (act === 'new-module' || act === 'new-folder') {
        const base = currentFolder();
        const hint = act === 'new-module' ? 'Module path, like parse or net/http (in ' + (base || 'the workspace') + '):' : 'Folder name (in ' + (base || 'the workspace') + '):';
        let name = prompt(hint);
        if (!name) return;
        if (act === 'new-module' && !name.endsWith('.motl')) name += '.motl';
        const path = (base ? base + '/' : '') + name;
        await api('POST', '/api/new', { root: 'workspace', path, kind: act === 'new-module' ? 'file' : 'folder' });
        await loadTree('workspace');
        if (act === 'new-module') await openFile('workspace', path);
      } else if (act === 'rename') {
        const t = tab();
        if (!t || t.root !== 'workspace') return toast('Open a workspace file to rename it.');
        const to = prompt('New path:', t.path);
        if (!to || to === t.path) return;
        await api('POST', '/api/rename', { root: 'workspace', path: t.path, to });
        t.path = to;
        t.lang = H.languageOf(to);
        await loadTree('workspace');
        activate(state.active);
      } else if (act === 'delete') {
        const t = tab();
        if (!t || t.root !== 'workspace') return toast('Open a workspace file to delete it.');
        if (!confirm('Move ' + t.path + ' to the trash folder (.ide-trash)?')) return;
        await api('POST', '/api/delete', { root: 'workspace', path: t.path });
        t.saved = t.text;
        closeTab(state.active);
        await loadTree('workspace');
      }
    } catch (e) {
      toast(e.message);
    }
  }

  let toastTimer = 0;
  function toast(msg) {
    setSummary('warn', msg);
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {}, 4000);
  }

  // ---------------------------------------------------------------- events

  document.addEventListener('click', (e) => {
    const el = e.target.closest('[data-close],[data-tab],[data-file],[data-dir],[data-goto],[data-open],[data-act],[data-job],[data-panel],[data-rc],[data-view],[data-dbg],[data-debugtest]');
    if (!el) return;
    const d = el.dataset;
    if (d.close !== undefined) { e.stopPropagation(); closeTab(+d.close); return; }
    if (d.tab !== undefined) return activate(+d.tab);
    if (d.file) { const i = d.file.indexOf(':'); return openFile(d.file.slice(0, i), d.file.slice(i + 1)); }
    if (d.dir) {
      const k = d.dir;
      const isCollapsed = el.classList.contains('collapsed');
      if (isCollapsed) { state.collapsed.delete(k); state.collapsed.add('open:' + k); } else { state.collapsed.add(k); state.collapsed.delete('open:' + k); }
      el.classList.toggle('collapsed');
      store('collapsed', [...state.collapsed]);
      return;
    }
    if (d.goto) {
      e.preventDefault();
      const [root, ...rest] = d.goto.split(':');
      const line = +rest.pop();
      return openFile(root, rest.join(':'), line);
    }
    if (d.open) { const i = d.open.indexOf(':'); return openFile(d.open.slice(0, i), d.open.slice(i + 1)); }
    if (d.act) return fileAction(d.act);
    if (d.job) return startJob(d.job);
    if (d.panel) return showPanel(d.panel);
    if (d.rc) { state.resultCompiler = d.rc; return renderPanel(); }
    if (d.view) { state.view = d.view; return renderPanel(); }
    if (d.dbg) return debugCmd(d.dbg);
    if (d.debugtest !== undefined) return debugStart(+d.debugtest);
  });

  $('menuBtn').addEventListener('click', () => document.body.classList.toggle('drawer'));
  $('scrim').addEventListener('click', () => document.body.classList.remove('drawer'));
  $('saveBtn').addEventListener('click', () => save().catch((x) => toast(x.message)));
  $('display').value = state.display.choice || '1/0';
  $('display').addEventListener('change', () => setView($('display').value).catch((x) => toast(x.message)));
  $('dockToggle').addEventListener('click', () => setDock(!$('dock').classList.contains('open')));
  $('summary').addEventListener('click', () => {
    setDock(true);
    if (state.summaryPanel) showPanel(state.summaryPanel);
  });
  $('runBtn').addEventListener('click', run);
  $('testBtn').addEventListener('click', test);
  $('debugBtn').addEventListener('click', () => debugStart());
  $('compiler').addEventListener('change', () => store('compiler', $('compiler').value));
  window.addEventListener('beforeunload', (e) => {
    if (state.tabs.some((t) => t.text !== t.saved)) { e.preventDefault(); e.returnValue = ''; }
  });

  // ---------------------------------------------------------------- start

  (async function start() {
    state.collapsed = new Set(load('collapsed', []));
    state.breakpoints = load('breakpoints', {});
    $('compiler').value = load('compiler', 'rust');
    setDock(load('dock', false));
    showPanel('output');
    if ((state.display.choice || '').endsWith('/fit')) state.display.width = fitWidth();
    await Promise.all([loadTree('workspace'), loadTree('motl')]).catch((e) => toast(e.message));
    const tabs = load('tabs', []);
    for (const [root, path] of tabs) {
      try {
        const data = await api('GET', '/api/file?root=' + root + '&path=' + encodeURIComponent(path));
        if (data.error) continue;
        const t = { root, path, text: data.text, saved: data.text, lang: H.languageOf(path) };
        await present(t, data.text);
        state.tabs.push(t);
      } catch (e) { /* the file is gone */ }
    }
    const a = Math.min(load('active', 0), state.tabs.length - 1);
    if (state.tabs.length) activate(Math.max(a, 0));
    else if (window.innerWidth >= 960) openFile('workspace', 'scratch/src/main.motl');
  })();
})();
