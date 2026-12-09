// A minimal WASI (preview 1) for running a command-line WebAssembly program
// once: its arguments, standard input as bytes, and standard output and
// standard error collected as bytes. There is no file system, no
// environment and no network. Both the IDE page and node use it
// (rust/README.md, "WebAssembly").
//
//   const r = await MotLWasi.run(module, { args: ['motlc_wasm', 'fmt'], stdin: bytes });
//   // r.status: the exit status; r.stdout, r.stderr: Uint8Array;
//   // r.trap: the error's text if the program trapped (r.status is then 134)
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.MotLWasi = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  'use strict';

  // WASI error numbers.
  const SUCCESS = 0;
  const EBADF = 8;
  const EINVAL = 28;
  const ENOENT = 44;
  const ENOSYS = 52;
  const CHARACTER_DEVICE = 2;

  // proc_exit throws this to stop the program.
  class Exit {
    constructor(status) { this.status = status; }
  }

  function chunks(parts) {
    let n = 0;
    for (const p of parts) n += p.length;
    const out = new Uint8Array(n);
    let at = 0;
    for (const p of parts) { out.set(p, at); at += p.length; }
    return out;
  }

  // The imports for one run. `state.memory` is set once the instance exists.
  function imports(state, args, stdin) {
    const encoder = new TextEncoder();
    const argv = args.map((a) => encoder.encode(a + '\0'));
    let read = 0;
    const out = { 1: state.stdout, 2: state.stderr };
    // The memory can grow, which detaches old views: make new ones each call.
    const view = () => new DataView(state.memory.buffer);
    const bytes = () => new Uint8Array(state.memory.buffer);

    const wasi = {
      args_sizes_get(countAt, sizeAt) {
        view().setUint32(countAt, argv.length, true);
        view().setUint32(sizeAt, argv.reduce((n, a) => n + a.length, 0), true);
        return SUCCESS;
      },
      args_get(pointersAt, bufferAt) {
        const v = view();
        const b = bytes();
        for (let i = 0; i < argv.length; i++) {
          v.setUint32(pointersAt + 4 * i, bufferAt, true);
          b.set(argv[i], bufferAt);
          bufferAt += argv[i].length;
        }
        return SUCCESS;
      },
      environ_sizes_get(countAt, sizeAt) {
        view().setUint32(countAt, 0, true);
        view().setUint32(sizeAt, 0, true);
        return SUCCESS;
      },
      environ_get() { return SUCCESS; },
      random_get(at, length) {
        const target = bytes().subarray(at, at + length);
        const c = typeof crypto !== 'undefined' ? crypto : null;
        if (c && c.getRandomValues) {
          for (let i = 0; i < length; i += 65536) c.getRandomValues(target.subarray(i, Math.min(length, i + 65536)));
        } else {
          for (let i = 0; i < length; i++) target[i] = Math.floor(Math.random() * 256);
        }
        return SUCCESS;
      },
      clock_time_get(id, precision, at) {
        // 0 is the real-time clock; the others count from an arbitrary start.
        const ms = id === 0 ? Date.now() : (typeof performance !== 'undefined' ? performance.now() : Date.now());
        view().setBigUint64(at, BigInt(Math.round(ms * 1e6)), true);
        return SUCCESS;
      },
      fd_read(fd, iovsAt, iovsLength, countAt) {
        if (fd !== 0) return EBADF;
        const v = view();
        const b = bytes();
        let n = 0;
        for (let i = 0; i < iovsLength; i++) {
          const at = v.getUint32(iovsAt + 8 * i, true);
          const length = v.getUint32(iovsAt + 8 * i + 4, true);
          const take = Math.min(length, stdin.length - read);
          b.set(stdin.subarray(read, read + take), at);
          read += take;
          n += take;
          if (take < length) break;
        }
        v.setUint32(countAt, n, true);
        return SUCCESS;
      },
      fd_write(fd, iovsAt, iovsLength, countAt) {
        if (!out[fd]) return EBADF;
        const v = view();
        const b = bytes();
        let n = 0;
        for (let i = 0; i < iovsLength; i++) {
          const at = v.getUint32(iovsAt + 8 * i, true);
          const length = v.getUint32(iovsAt + 8 * i + 4, true);
          out[fd].push(b.slice(at, at + length));
          n += length;
        }
        v.setUint32(countAt, n, true);
        return SUCCESS;
      },
      fd_fdstat_get(fd, at) {
        if (fd > 2) return EBADF;
        const v = view();
        v.setUint8(at, CHARACTER_DEVICE);
        v.setUint16(at + 2, 0, true);
        v.setBigUint64(at + 8, 0n, true);
        v.setBigUint64(at + 16, 0n, true);
        return SUCCESS;
      },
      fd_filestat_get(fd, at) {
        if (fd > 2) return EBADF;
        bytes().fill(0, at, at + 64);
        view().setUint8(at + 16, CHARACTER_DEVICE);
        return SUCCESS;
      },
      fd_close(fd) { return fd > 2 ? EBADF : SUCCESS; },
      // No directories are open to the program, so no path can be reached.
      fd_prestat_get() { return EBADF; },
      fd_prestat_dir_name() { return EBADF; },
      fd_readdir() { return EBADF; },
      path_open() { return ENOENT; },
      path_filestat_get() { return ENOENT; },
      fd_seek() { return EINVAL; },
      sched_yield() { return SUCCESS; },
      proc_exit(status) { throw new Exit(status); },
    };
    return wasi;
  }

  // Runs the program's `_start` once, on a new instance of `module`.
  async function run(module, options) {
    const args = (options && options.args) || ['program'];
    const stdin = (options && options.stdin) || new Uint8Array(0);
    const state = { memory: null, stdout: [], stderr: [] };
    const wasi = imports(state, args, stdin);
    // Anything else the program imports fails as "not supported".
    const table = {};
    for (const i of WebAssembly.Module.imports(module)) {
      if (i.kind !== 'function') continue;
      table[i.module] = table[i.module] || {};
      table[i.module][i.name] = (i.module === 'wasi_snapshot_preview1' && wasi[i.name]) || (() => ENOSYS);
    }
    const instance = await WebAssembly.instantiate(module, table);
    state.memory = instance.exports.memory;
    let status = 0;
    let trap = null;
    try {
      instance.exports._start();
    } catch (e) {
      if (e instanceof Exit) status = e.status;
      else { status = 134; trap = String(e && e.message ? e.message : e); }
    }
    return { status, stdout: chunks(state.stdout), stderr: chunks(state.stderr), trap };
  }

  return { run };
});
