// Checks the WebAssembly build against the native compiler (rust/README.md,
// "WebAssembly").
//
//     node tools/wasm_check.js [build/motlc.wasm]
//
// It runs build/motlc.wasm under node, through the IDE's own ide/wasi.js and
// ide/motlc.js, and rust/target/release/motlc as a process, on the same
// inputs. Both must give the same bytes and the same exit status:
//
// 1. Checks. Every program in corpus/fail, run, trap and test, as
//    `motlc FILE -o OUT.c` (`motlc test` for test/), and every package in
//    corpus/pkg, as `motlc build` or `motlc test` as its expect file says.
//    The package goes in as its files, read here, as the IDE sends them.
// 2. The stored form of every corpus program (`motlc fmt --print -`), and a
//    view of each (`motlc fmt --indent 4 --width 40 --origins -`).
// 3. Every Markdown file in the repo, with its ```motl blocks in the stored
//    form (`motlc fmt --markdown --print -`).
//
// Exits 1 if any differ, naming each.
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');

const ROOT = path.dirname(__dirname);
const MOTLC = path.join(ROOT, 'rust', 'target', 'release', 'motlc');
const WASM = process.argv[2] || path.join(ROOT, 'build', 'motlc.wasm');
const MotLC = require(path.join(ROOT, 'ide', 'motlc.js'));
const Wasi = require(path.join(ROOT, 'ide', 'wasi.js'));
const SKIP = new Set(['.git', 'target', 'build', 'workspace', 'node_modules', '.ide-trash', '__pycache__']);

// The native compiler as a process: {status, stdout, stderr}, as bytes.
const slots = { free: os.cpus().length, waiting: [] };
async function native(args, input) {
  if (slots.free === 0) await new Promise((go) => slots.waiting.push(go));
  else slots.free--;
  try {
    return await new Promise((done, fail) => {
      const p = spawn(MOTLC, args, { stdio: ['pipe', 'pipe', 'pipe'] });
      const out = [], err = [];
      p.stdout.on('data', (d) => out.push(d));
      p.stderr.on('data', (d) => err.push(d));
      p.on('error', fail);
      p.on('close', (status) => done({ status, stdout: Buffer.concat(out), stderr: Buffer.concat(err) }));
      p.stdin.on('error', () => {});
      p.stdin.end(input || Buffer.alloc(0));
    });
  } finally {
    const next = slots.waiting.shift();
    if (next) next(); else slots.free++;
  }
}

function walk(dir, keep, out) {
  for (const name of fs.readdirSync(dir).sort()) {
    if (SKIP.has(name)) continue;
    const full = path.join(dir, name);
    if (fs.statSync(full).isDirectory()) walk(full, keep, out);
    else if (keep(name)) out.push(full);
  }
  return out;
}

// The folders a list setting of motl.toml names, `uses` or `data`.
function listed(toml, key) {
  const m = toml && new RegExp('^' + key + ' = \\[(.*)\\]$', 'm').exec(toml.toString('utf8'));
  return m && m[1] ? m[1].split(', ').map((e) => e.replace(/^"|"$/g, '')) : [];
}

// A package's files as the IDE sends them: motl.toml, glossary.txt and
// every .motl file under src, by path in the package, and every file of
// the folders its `data` lists (SPEC.md section 12.5); then the files of
// the packages it uses, and of those they use, by path from it:
// '../front/src/parser.motl' (SPEC.md section 12.4).
function packageFiles(dir, from = dir, files = {}, seen = new Set([path.resolve(dir)])) {
  const rel = (f) => path.relative(from, f).split(path.sep).join('/');
  for (const name of ['motl.toml', 'glossary.txt']) {
    if (fs.existsSync(path.join(dir, name))) files[rel(path.join(dir, name))] = fs.readFileSync(path.join(dir, name));
  }
  const src = path.join(dir, 'src');
  if (fs.existsSync(src) && fs.statSync(src).isDirectory()) {
    for (const f of walk(src, (n) => n.endsWith('.motl'), [])) files[rel(f)] = fs.readFileSync(f);
  }
  const toml = files[rel(path.join(dir, 'motl.toml'))];
  for (const folder of listed(toml, 'data')) {
    const full = path.resolve(dir, folder);
    if (!fs.existsSync(full)) continue;
    // a file listed as a folder goes too, so the check can say it is one
    if (!fs.statSync(full).isDirectory()) files[rel(full)] = fs.readFileSync(full);
    else for (const f of walk(full, () => true, [])) files[rel(f)] = fs.readFileSync(f);
  }
  for (const entry of listed(toml, 'uses')) {
    const used = path.resolve(dir, entry);
    if (seen.has(used) || !fs.existsSync(path.join(used, 'motl.toml'))) continue;
    seen.add(used);
    packageFiles(used, from, files, seen);
  }
  return files;
}

const show = (b) => JSON.stringify(Buffer.from(b).toString('utf8').slice(0, 300));

(async function main() {
  if (!fs.existsSync(WASM)) {
    console.error('wasm_check: no ' + path.relative(ROOT, WASM) + ': run make wasm');
    process.exit(2);
  }
  const started = Date.now();
  const motlc = await MotLC.load(fs.readFileSync(WASM));
  // The page's shim, run directly, to compare bytes rather than text.
  const bytes = (args, input) => Wasi.run(motlc.module, { args: ['motlc_wasm', ...args], stdin: input });
  const differences = [];
  const counts = { check: 0, package: 0, stored: 0, view: 0, markdown: 0 };

  // Compares one input both ways. `outputs` names what must match.
  async function compare(kind, name, nativeRun, wasmRun, outputs) {
    const [n, w] = await Promise.all([nativeRun, wasmRun]);
    counts[kind]++;
    if (w.trap) differences.push(kind + ' ' + name + ': the WebAssembly build trapped: ' + w.trap);
    else if (n.status !== w.status) differences.push(kind + ' ' + name + ': status ' + n.status + ' natively, ' + w.status + ' in WebAssembly ' + show(w.stderr));
    else {
      for (const o of outputs) {
        if (Buffer.compare(Buffer.from(n[o]), Buffer.from(w[o])) !== 0) differences.push(kind + ' ' + name + ': ' + o + ' differs:\n  native ' + show(n[o]) + '\n  wasm   ' + show(w[o]));
      }
    }
  }
  const jobs = [];
  const corpus = path.join(ROOT, 'corpus');
  for (const dir of ['fail', 'run', 'trap', 'test']) {
    for (const f of walk(path.join(corpus, dir), (n) => n.endsWith('.motl'), [])) {
      const name = path.relative(ROOT, f);
      const text = fs.readFileSync(f);
      const testing = dir === 'test';
      jobs.push(compare('check', name, native([...(testing ? ['test'] : []), f, '-o', '/dev/null']),
        bytes(['check', ...(testing ? ['--test'] : [])], text), ['stderr']));
    }
  }
  for (const name of fs.readdirSync(path.join(corpus, 'pkg')).sort()) {
    const dir = path.join(corpus, 'pkg', name);
    if (!fs.statSync(dir).isDirectory()) continue;
    const expect = fs.existsSync(path.join(dir, 'expect')) ? fs.readFileSync(path.join(dir, 'expect'), 'utf8') : '';
    const testing = expect.startsWith('test');
    jobs.push(compare('package', path.relative(ROOT, dir), native([testing ? 'test' : 'build', dir, '-o', '/dev/null']),
      bytes(['check', ...(testing ? ['--test'] : []), '--package'], MotLC.frame(packageFiles(dir))), ['stderr']));
  }
  for (const f of walk(corpus, (n) => n.endsWith('.motl'), [])) {
    const name = path.relative(ROOT, f);
    const text = fs.readFileSync(f);
    const stored = ['fmt', '--print', '-'];
    const view = ['fmt', '--indent', '4', '--width', '40', '--origins', '-'];
    jobs.push(compare('stored', name, native(stored, text), bytes(stored, text), ['stdout', 'stderr']));
    jobs.push(compare('view', name, native(view, text), bytes(view, text), ['stdout', 'stderr']));
  }
  for (const f of walk(ROOT, (n) => n.endsWith('.md'), [])) {
    const text = fs.readFileSync(f);
    const args = ['fmt', '--markdown', '--print', '-'];
    jobs.push(compare('markdown', path.relative(ROOT, f), native(args, text), bytes(args, text), ['stdout', 'stderr']));
  }
  await Promise.all(jobs);

  const seconds = ((Date.now() - started) / 1000).toFixed(1);
  const total = Object.values(counts).reduce((a, b) => a + b, 0);
  console.log('wasm: ' + counts.check + ' programs and ' + counts.package + ' packages checked, ' + counts.stored + ' stored forms, ' +
    counts.view + ' views and ' + counts.markdown + ' documents formatted, both ways, in ' + seconds + ' s');
  if (differences.length) {
    for (const d of differences.slice(0, 20)) console.log('FAIL ' + d);
    console.log('wasm: ' + differences.length + ' of ' + total + ' differ');
    process.exit(1);
  }
  console.log('wasm: all ' + total + ' agree with the native compiler');
})().catch((e) => {
  console.error('wasm_check: ' + (e && e.stack ? e.stack : e));
  process.exit(2);
});
