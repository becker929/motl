// The compiler's checks and stored form, run in the page with no server:
// motlc_wasm (rust/src/bin/motlc_wasm.rs) built for WebAssembly, on the WASI
// of wasi.js. Each call runs a fresh instance, as a command line runs a
// fresh process. Both the IDE page and node use it (rust/README.md,
// "WebAssembly").
//
//   const motlc = await MotLC.load(fetch('/motlc.wasm'));   // or the bytes
//   await motlc.checkFile(text)       // {ok: true} or {ok: false, error}
//   await motlc.checkPackage(files)   // files: {'motl.toml': text, 'src/main.motl': text, ...}
//   await motlc.format(text)          // {parsed, text}: the stored form
//   await motlc.view(text, 4, 40)     // {parsed, text, lines}: a view, as `motlc fmt --indent`
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory(require('./wasi.js'));
  else root.MotLC = factory(root.MotLWasi);
})(typeof self !== 'undefined' ? self : this, function (Wasi) {
  'use strict';

  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  const toBytes = (x) => (typeof x === 'string' ? encoder.encode(x) : x);

  // The two lines of SPEC.md section 1, as the IDE server reads them.
  function parseError(raw) {
    const lines = raw.replace(/\n+$/, '').split('\n');
    const error = { raw, message: lines[0], help: '', code: '', path: '', line: 0, col: 0 };
    const m = /^error: ([a-z_]+) at (?:(.+):)?([0-9]+):([0-9]+): (.*)$/.exec(lines[0]);
    if (m) Object.assign(error, { code: m[1], path: m[2] || '', line: +m[3], col: +m[4], message: m[5] });
    for (const l of lines.slice(1)) if (l.trim().startsWith('help: ')) error.help = l.trim().slice('help: '.length);
    return error;
  }

  // A package's files as motlc_wasm reads them: each its path, a newline,
  // its length in bytes, a newline, then its bytes.
  function frame(files) {
    const parts = [];
    for (const [path, content] of Object.entries(files)) {
      const b = toBytes(content);
      parts.push(encoder.encode(path + '\n' + b.length + '\n'), b);
    }
    let n = 0;
    for (const p of parts) n += p.length;
    const out = new Uint8Array(n);
    let at = 0;
    for (const p of parts) { out.set(p, at); at += p.length; }
    return out;
  }

  async function load(source) {
    let module;
    if (source instanceof WebAssembly.Module) module = source;
    else if (source && typeof source.then === 'function') {
      const res = await source;
      if (!res.ok) throw new Error('motlc.wasm: ' + res.status + ' ' + res.statusText);
      module = await WebAssembly.compile(await res.arrayBuffer());
    } else module = await WebAssembly.compile(source);

    // One run: {status, stdout, stderr} as text, and `trap` if it trapped.
    async function run(args, stdin) {
      const r = await Wasi.run(module, { args: ['motlc_wasm', ...args], stdin: toBytes(stdin) });
      return { status: r.status, stdout: decoder.decode(r.stdout), stderr: decoder.decode(r.stderr), trap: r.trap };
    }

    function checked(r) {
      if (r.status === 0) return { ok: true };
      // A panic traps right after its hook prints the internal_error.
      if ((r.status === 1 || r.trap) && r.stderr.startsWith('error: ')) return { ok: false, error: parseError(r.stderr) };
      // A request it can't read, or a trap with nothing said, such as a stack that ran out.
      throw new Error('motlc_wasm stopped with status ' + r.status + ': ' + (r.trap || r.stderr.trim()));
    }

    return {
      module,
      run,
      parseError,
      // One file, the module main: as `motlc INPUT.motl -o OUTPUT.c`, or
      // with {test: true} as `motlc test`.
      async checkFile(text, options) {
        return checked(await run(['check', ...(options && options.test ? ['--test'] : [])], text));
      },
      // A package: as `motlc build`, or with {test: true} as `motlc test`.
      async checkPackage(files, options) {
        return checked(await run(['check', ...(options && options.test ? ['--test'] : []), '--package'], frame(files)));
      },
      // The stored form (SPEC.md section 4.1). A text that doesn't parse, or
      // says `// format: off`, comes back as it is, with `parsed` false.
      async format(text) {
        if (text.includes('\n// format: off\n')) return { parsed: false, text };
        const r = await run(['fmt', '--print', '-'], text);
        return r.status === 0 && r.stdout ? { parsed: true, text: r.stdout } : { parsed: false, text };
      },
      // A view: `indent` spaces a block, lines wrapped at `width` (0 for
      // none), and for each line of the view the line of `text` it begins.
      async view(text, indent, width) {
        if (text.includes('\n// format: off\n')) return { parsed: false, text };
        const args = ['fmt', '--indent', String(Math.min(Math.max(indent || 1, 1), 8)), '--origins', '-'];
        if (width >= 20) args.push('--width', String(width));
        const r = await run(args, text);
        if (r.status !== 0 || !r.stdout) return { parsed: false, text };
        const cut = r.stdout.indexOf('\n');
        const origins = r.stdout.slice(0, cut).split(' ').filter(Boolean).map(Number);
        return { parsed: true, text: r.stdout.slice(cut + 1), lines: origins };
      },
    };
  }

  return { load, parseError, frame };
});
