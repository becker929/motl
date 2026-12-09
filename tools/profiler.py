"""`motl.py profile`: where a compiled MotL program spends its time, by
MotL function and line (SPEC.md section 15.3; DECISIONS.md v0.6, "A
profiler").

    python3 -I tools/motl.py profile DIR_OR_FILE [--compiler rust] [--seconds N]
                             [--interval MS] [--report FILE] [-- ARGUMENTS...]

The program is built as it ships, at -O2, plus -g and minus the sanitizers
(motl.build with profile=True). It runs with ARGUMENTS in the current
directory, with this process's standard input, output and error, and this
module samples it from outside until it exits, or for N seconds, after
which it is stopped. Nothing is added to its code.

The sampler is the one `/usr/bin/sample` uses, done here because `sample`
merges the addresses of a function and so loses lines. About a thousand
times a second it suspends the program's task, reads each thread's
registers, walks the frame-pointer chain, and resumes it. That needs the
program's task port, which macOS gives a process of the same user only for
a program signed with get-task-allow and only in Developer Mode, the same
as lldb needs (`DevToolsSecurity -status`). The profile build is signed so.
No root, no prompt.

A thread that isn't running when its turn comes (it sleeps, or waits on
a queue, a file or the system) gives no sample: the report is of time on
a CPU, on every thread.

The program's addresses become MotL functions and lines through the line
tables that the emitted C's `#line` directives make: `atos` reads them,
with inlined functions, from the build's dSYM. System libraries live in
the shared cache, which is at the same address in every process, so atos
names those addresses in this process. The report goes to standard error,
after the program's own output, or with --report to a file. The exit
status is the program's.
"""
import collections
import ctypes
import os
import re
import signal
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import motl  # noqa: E402
import motlkit  # noqa: E402

INTERVAL_MS = 1.0  # between samples; the program runs about 97% of the time
TOP = 15           # rows in each table
TEXT_WIDTH = 60    # characters of a line's source text
NAME_WIDTH = 48    # characters of a function's name
MAX_DEPTH = 512    # frames in one stack
MASK = (1 << 47) - 1  # an address without pointer-authentication bits

# The emitted C's own glue, which starts MotL code: C's main, a thread's
# start in the runtime, and the task functions of `together` (SPEC.md 14.2).
GLUE = re.compile(r'main|task_main|t_0task[0-9]+')


# ---------------------------------------------------------------- Mach

class Mach:
    """The Mach calls the sampler makes, through ctypes."""

    def __init__(self):
        from ctypes import POINTER, c_int, c_uint, c_uint64, c_void_p
        lib = ctypes.CDLL('/usr/lib/libSystem.B.dylib')
        self.lib = lib
        self.self_task = c_uint.in_dll(lib, 'mach_task_self_').value
        sig = {
            'task_for_pid': [c_uint, c_int, POINTER(c_uint)],
            'task_suspend2': [c_uint, POINTER(c_uint)],
            'task_resume2': [c_uint],
            'task_threads': [c_uint, POINTER(POINTER(c_uint)), POINTER(c_uint)],
            'task_info': [c_uint, c_int, c_void_p, POINTER(c_uint)],
            'thread_get_state': [c_uint, c_int, c_void_p, POINTER(c_uint)],
            'thread_info': [c_uint, c_int, c_void_p, POINTER(c_uint)],
            'mach_vm_read_overwrite': [c_uint, c_uint64, c_uint64, c_void_p, POINTER(c_uint64)],
            'mach_port_deallocate': [c_uint, c_uint],
            'mach_vm_deallocate': [c_uint, c_uint64, c_uint64],
            'dladdr': [c_void_p, c_void_p],
        }
        for name, args in sig.items():
            getattr(lib, name).argtypes = args
            getattr(lib, name).restype = c_int


class DlInfo(ctypes.Structure):
    _fields_ = [('fname', ctypes.c_char_p), ('fbase', ctypes.c_void_p), ('sname', ctypes.c_char_p),
                ('saddr', ctypes.c_void_p)]


ARM_THREAD_STATE64, STATE_WORDS = 6, 68   # x0..x28, fp, lr, sp, pc, cpsr, flags
THREAD_BASIC_INFO, BASIC_WORDS = 3, 10
TASK_DYLD_INFO, DYLD_WORDS = 17, 5


class Sampler:
    """Samples one process: its threads' stacks, and its images."""

    def __init__(self, mach, pid):
        self.m = mach
        self.task = ctypes.c_uint(0)
        kr = mach.lib.task_for_pid(mach.self_task, pid, ctypes.byref(self.task))
        if kr != 0:
            raise OSError('task_for_pid failed (%d): is Developer Mode on? See `DevToolsSecurity -status`' % kr)
        self.state = (ctypes.c_uint64 * (STATE_WORDS // 2))()
        self.basic = (ctypes.c_int * BASIC_WORDS)()
        self.count = ctypes.c_uint(0)
        self.pair = (ctypes.c_uint64 * 2)()
        self.got = ctypes.c_uint64(0)
        self.images = []    # (start, end, path, is the main executable), sorted
        self.cache_base = None
        self.dyld_info = None  # where dyld keeps its list of images
        self.image_count = -1

    def read(self, address, size):
        buf = ctypes.create_string_buffer(size)
        if self.m.lib.mach_vm_read_overwrite(self.task, address, size, buf, ctypes.byref(self.got)) != 0:
            return None
        return buf.raw[:self.got.value]

    def tick(self, out):
        """Take the stack of every thread that is running: suspend the task,
        read them, resume it. Adds (pc, lr, chain) to the Counter `out` for
        each. Returns (threads, threads waiting, seconds suspended), or None
        if the task is gone. A waiting thread is blocked, sleeping or
        waiting on a queue or a file, and its sample would only say where."""
        lib = self.m.lib
        ports = ctypes.POINTER(ctypes.c_uint)()
        n = ctypes.c_uint(0)
        if lib.task_threads(self.task, ctypes.byref(ports), ctypes.byref(n)) != 0:
            return None
        try:
            running = [ports[i] for i in range(n.value) if self.running(ports[i])]
            held = 0.0
            if running:
                token = ctypes.c_uint(0)
                if lib.task_suspend2(self.task, ctypes.byref(token)) != 0:
                    return None
                start = time.monotonic()
                try:
                    for port in running:
                        stack = self.stack(port)
                        if stack:
                            out[stack] += 1
                finally:
                    lib.task_resume2(token)
                    held = time.monotonic() - start
            return n.value, n.value - len(running), held
        finally:
            for i in range(n.value):
                lib.mach_port_deallocate(self.m.self_task, ports[i])
            lib.mach_vm_deallocate(self.m.self_task, ctypes.cast(ports, ctypes.c_void_p).value, n.value * 4)

    def running(self, port):
        """Whether a thread is on a CPU or ready for one (TH_STATE_RUNNING)."""
        self.count.value = BASIC_WORDS
        if self.m.lib.thread_info(port, THREAD_BASIC_INFO, self.basic, ctypes.byref(self.count)) != 0:
            return False
        return self.basic[6] == 1

    def stack(self, port):
        """(pc, lr, return addresses from the frame-pointer chain)."""
        self.count.value = STATE_WORDS
        if self.m.lib.thread_get_state(port, ARM_THREAD_STATE64, self.state, ctypes.byref(self.count)) != 0:
            return None
        s = self.state
        pc, fp, lr = s[32] & MASK, s[29] & MASK, s[30] & MASK
        chain = []
        while fp and not fp & 7 and len(chain) < MAX_DEPTH:
            if self.m.lib.mach_vm_read_overwrite(self.task, fp, 16, self.pair, ctypes.byref(self.got)) != 0:
                break
            up, ret = self.pair[0] & MASK, self.pair[1] & MASK
            if not ret:
                break
            chain.append(ret)
            if up <= fp:
                break
            fp = up
        return pc, lr, tuple(chain)

    def images_changed(self):
        """Whether dyld's list of images has a new length: dyld fills it in
        as the program starts, and dlopen adds to it."""
        info = (ctypes.c_uint64 * 3)()
        self.count.value = DYLD_WORDS
        if self.m.lib.task_info(self.task, TASK_DYLD_INFO, info, ctypes.byref(self.count)) != 0 or not info[0]:
            return False
        self.dyld_info = info[0]  # dyld says where once it starts
        head = self.read(self.dyld_info, 8)
        return bool(head) and len(head) == 8 and struct.unpack_from('<I', head, 4)[0] != self.image_count

    def load_images(self):
        """Read the program's image list from dyld: each image's __TEXT range
        and path. Returns whether the main executable is among them."""
        if not self.images_changed():
            return any(i[3] for i in self.images)
        raw = self.read(self.dyld_info, 184)
        if not raw or len(raw) < 184:
            return False
        version, count, array = struct.unpack_from('<IIQ', raw, 0)
        if not array:  # dyld is changing it
            return False
        dyld = struct.unpack_from('<Q', raw, 32)[0]
        if version >= 15:
            self.cache_base = struct.unpack_from('<Q', raw, 176)[0]
        entries = self.read(array, 24 * count) if array and count else b''
        found = []
        main = False
        for i in range(len(entries or b'') // 24):
            load, path_at, _ = struct.unpack_from('<QQQ', entries, 24 * i)
            text = self.text(load)
            if text:
                path = (self.read(path_at, 1024) or b'').split(b'\0')[0].decode('utf-8', 'replace')
                found.append((load, load + text[0], path, text[1]))
                main = main or text[1]
        if dyld:
            text = self.text(dyld)
            if text:
                found.append((dyld, dyld + text[0], '/usr/lib/dyld', False))
        if found:
            self.images = sorted(found)
            self.image_count = count
        return main

    def text(self, load):
        """(size of __TEXT, is the main executable) for a Mach-O image at
        `load`, or None."""
        head = self.read(load, 32)
        if not head or len(head) < 32:
            return None
        magic, _, _, filetype, ncmds, size = struct.unpack_from('<IiiIII', head, 0)
        if magic != 0xfeedfacf:
            return None
        cmds = self.read(load + 32, size) or b''
        at = 0
        for _ in range(ncmds):
            if at + 8 > len(cmds):
                break
            cmd, cmdsize = struct.unpack_from('<II', cmds, at)
            if cmd == 0x19 and cmds[at + 8:at + 24].split(b'\0')[0] == b'__TEXT':  # LC_SEGMENT_64
                return struct.unpack_from('<Q', cmds, at + 32)[0], filetype == 2  # MH_EXECUTE
            at += cmdsize or 8
        return None

    def own_cache_base(self):
        """This process's shared-cache base, to check that the program's
        system addresses can be named here."""
        info = (ctypes.c_uint64 * 3)()
        self.count.value = DYLD_WORDS
        if self.m.lib.task_info(self.m.self_task, TASK_DYLD_INFO, info, ctypes.byref(self.count)) != 0:
            return None
        raw = ctypes.string_at(info[0], 184)
        return struct.unpack_from('<Q', raw, 176)[0]

    def close(self):
        self.m.lib.mach_port_deallocate(self.m.self_task, self.task.value)


# ---------------------------------------------------------------- running

class Run:
    def __init__(self):
        self.stacks = collections.Counter()  # (pc, lr, chain) -> samples
        self.ticks = 0
        self.waiting = 0      # samples of threads that hadn't used the CPU
        self.threads = 0      # most threads seen at once
        self.held = 0.0       # seconds the program was suspended
        self.wall = 0.0
        self.status = None
        self.stopped = False  # by --seconds
        self.images = []
        self.same_cache = False
        self.error = ''


def run(exe, args, seconds=None, interval_ms=INTERVAL_MS, stdout=None):
    """Run exe and sample it. Returns a Run. stdout is the program's
    standard output, a file or None for this process's."""
    r = Run()
    mach = Mach()
    interval = interval_ms / 1000.0
    start = time.monotonic()
    p = subprocess.Popen([exe, *args], stdout=stdout)
    try:
        sampler = Sampler(mach, p.pid)
    except OSError as e:
        r.error = str(e) if p.poll() is None else ''  # or it had already ended
        r.status = p.wait()
        r.wall = time.monotonic() - start
        return r
    have_main = sampler.load_images()
    next_tick = time.monotonic() + interval
    try:
        while p.poll() is None:
            now = time.monotonic()
            if seconds is not None and now - start >= seconds:
                r.stopped = True
                break
            if next_tick > now:
                time.sleep(next_tick - now)
            next_tick = max(next_tick + interval, time.monotonic())
            got = sampler.tick(r.stacks)
            if got is None:
                continue
            r.ticks += 1
            r.threads = max(r.threads, got[0])
            r.waiting += got[1]
            r.held += got[2]
            if not have_main or r.ticks % 64 == 0:  # until dyld has the program, then for dlopen
                have_main = sampler.load_images()
    except KeyboardInterrupt:
        r.stopped = True
    r.wall = time.monotonic() - start
    if p.poll() is None:
        sampler.load_images()  # anything loaded since launch
        p.send_signal(signal.SIGTERM)
        try:
            p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            p.kill()
    r.status = p.wait()
    r.images = sampler.images
    own = sampler.own_cache_base()
    r.same_cache = bool(own and own == sampler.cache_base)
    sampler.close()
    return r


# ---------------------------------------------------------------- symbols

FRAME = re.compile(r'(?P<name>\S+) \(in (?P<image>[^)]*)\)(?: \((?P<file>.*):(?P<line>[0-9]+)\)| \+ [0-9]+)?')


class Frame:
    """One function on a stack: kind is 'motl', 'runtime' or 'system'."""
    __slots__ = ('kind', 'c_name', 'file', 'line')

    def __init__(self, kind, c_name, file='', line=0):
        self.kind, self.c_name, self.file, self.line = kind, c_name, file, line


def atos(options, addresses):
    """atos's output for a list of addresses, which it reads from a file."""
    with tempfile.NamedTemporaryFile('w', suffix='.txt', delete=False) as f:
        f.write(''.join('0x%x\n' % a for a in addresses))
        listing = f.name
    try:
        return subprocess.run(['atos', *options, '-f', listing], capture_output=True, text=True).stdout
    finally:
        os.unlink(listing)


def exe_frames(exe, load, addresses):
    """{address: [Frame], innermost first} for addresses in the program,
    from atos over the build's dSYM. Inlined functions are frames too."""
    out = {}
    if not addresses:
        return out
    addresses = sorted(addresses)
    dwarf = os.path.join(exe + '.dSYM', 'Contents', 'Resources', 'DWARF', os.path.basename(exe))
    text = atos(['-o', dwarf if os.path.exists(dwarf) else exe, '-l', '0x%x' % load, '-i', '--fullPath', '-d', '#'],
                addresses)
    groups = text.split('\n#\n')
    for a, group in zip(addresses, groups):
        frames = []
        for text in group.split('\n'):
            m = FRAME.fullmatch(text.strip())
            if not m:
                continue
            name = m.group('name')
            kind = 'motl' if name.startswith('m_') or re.fullmatch(r't_[0-9]+', name) else 'runtime'
            frames.append(Frame(kind, name, m.group('file') or '', int(m.group('line') or 0)))
        out[a] = frames
    return out


class Symbols:
    """Names every address the samples hold."""

    def __init__(self, exe, run_):
        self.exe = exe
        self.images = run_.images
        self.main = next(((s, e) for s, e, _, is_main in run_.images if is_main), None)
        self.lib = Mach().lib if run_.same_cache else None
        self.system = {}
        self.exe_map = {}

    def in_exe(self, a):
        return self.main is not None and self.main[0] <= a < self.main[1]

    def resolve(self, addresses):
        self.exe_map = exe_frames(self.exe, self.main[0], {a for a in addresses if self.in_exe(a)}) if self.main else {}
        images = {}
        for a in addresses:
            if not self.in_exe(a):
                image = self.image(a)
                if image:
                    images[a] = image
        names = self.shared_names([a for a, (start, _) in images.items() if start == self.loaded(a)])
        for a, (_, path) in images.items():
            self.system[a] = names.get(a) or os.path.basename(path)

    def image(self, a):
        """(load address, path) of the program's image holding a."""
        for start, end, path, _ in self.images:
            if start <= a < end:
                return start, path
        return None

    def loaded(self, a):
        """The load address of the image holding a in this process, if this
        process has loaded it (dladdr). Only then can atos name it here."""
        if self.lib is None:
            return None
        info = DlInfo()
        if not self.lib.dladdr(ctypes.c_void_p(a), ctypes.byref(info)):
            return None
        return info.fbase

    def shared_names(self, addresses):
        """{address: function} for system addresses, named by atos in this
        process: its shared cache is at the program's address, and atos
        knows where each function ends, as dladdr doesn't. A function with
        no name gets none."""
        if not addresses:
            return {}
        p = atos(['-p', str(os.getpid())], addresses)
        out = {}
        for a, text in zip(addresses, p.split('\n')):
            m = re.fullmatch(r'(.+?) \(in [^()]*\)(?: \+ [0-9]+)?', text.strip())
            if m and not m.group(1).startswith('0x'):
                out[a] = m.group(1)
        return out

    def frames(self, a):
        """[Frame] for one address, innermost first: MotL functions, and
        the one function the code is compiled into. Runtime helpers
        inlined into it (the checked operations of motl_ops.h) are part of
        the MotL line that uses them, so they make no frame of their own."""
        if self.in_exe(a):
            got = self.exe_map.get(a) or []
            return [f for i, f in enumerate(got) if f.kind == 'motl' or i == len(got) - 1]
        name = self.system.get(a)
        return [Frame('system', name)] if name else []

    def function(self, a):
        """What identifies the function an address is in."""
        if self.in_exe(a):
            got = self.exe_map.get(a)
            return ('exe', got[-1].c_name) if got else None
        name = self.system.get(a)
        return ('system', name) if name else None


# ---------------------------------------------------------------- MotL

class Source:
    """The MotL side: names, files, lines and their text."""

    def __init__(self, target):
        self.target = os.path.abspath(target)
        self.single = not os.path.isdir(self.target)
        self.base = os.path.dirname(self.target) if self.single else self.target
        self.spans = {}
        self.lines = {}

    def name(self, frame):
        """A frame's name in the report: `module.function` for MotL (no module
        in a single file), `[runtime] C name` or `[system] C name`."""
        c = frame.c_name
        if frame.kind == 'system':
            return '[system] ' + c
        if frame.kind == 'runtime':
            return '[runtime] ' + c
        if c.startswith('t_'):
            return 'test ' + c[2:]
        parts = c[2:].split('__')
        if len(parts) == 1 and not self.single:
            parts = ['main'] + parts
        return '.'.join(parts)

    def module_file(self, c_name):
        if self.single:
            return self.target
        parts = c_name[2:].split('__')[:-1] or ['main']
        return os.path.join(self.target, 'src', *parts) + '.motl'

    def text(self, path):
        if path not in self.lines:
            try:
                with open(path, encoding='utf-8', errors='replace') as f:
                    self.lines[path] = f.read().split('\n')
            except OSError:
                self.lines[path] = []
        return self.lines[path]

    def span(self, path, fn):
        """(first, last) line of `function fn` ... `end function` in path."""
        if path not in self.spans:
            spans = {}
            current = None
            for i, text in enumerate(self.text(path), 1):
                m = re.match(r'\s*(?:public\s+)?(?:realtime\s+)?function\s+([a-z0-9_]+)', text)
                if m:
                    current = (m.group(1), i)
                elif current and re.match(r'\s*end function\b', text):
                    spans[current[0]] = (current[1], i)
                    current = None
            self.spans[path] = spans
        return self.spans[path].get(fn)

    def place(self, frame):
        """(path, line, function) of a MotL frame; function is '' unless the
        line is 0, which the line table gives code that belongs to no one
        line. The C a function starts with (its prologue) comes before its
        first #line, so the line table puts it after the previous
        function's last line, maybe in another file. Code outside the
        function's own lines counts at its header line."""
        if not frame.c_name.startswith('m_'):
            return frame.file, frame.line, self.name(frame) if not frame.line else ''
        path = self.module_file(frame.c_name)
        if not frame.line:
            return path, 0, self.name(frame)
        span = self.span(path, frame.c_name[2:].split('__')[-1])
        if span is None:
            return frame.file, frame.line, ''
        if not same_file(frame.file, path) or not span[0] <= frame.line <= span[1]:
            return path, span[0], ''
        return path, frame.line, ''

    def show(self, path, line):
        rel = os.path.relpath(os.path.realpath(path), os.path.realpath(self.base))
        if rel.startswith('..'):
            rel = path
        return '%s:%s' % (rel, line or '?')

    def source(self, path, line, function=''):
        if not line:
            return 'no one line, in %s' % function
        lines = self.text(path)
        text = lines[line - 1].strip() if 0 < line <= len(lines) else ''
        return text if len(text) <= TEXT_WIDTH else text[:TEXT_WIDTH - 3] + '...'


def same_file(a, b):
    try:
        return os.path.samefile(a, b)
    except OSError:
        return os.path.realpath(a) == os.path.realpath(b)


# ---------------------------------------------------------------- the report

class Profile:
    def __init__(self):
        self.samples = 0
        self.self_fn = collections.Counter()
        self.total_fn = collections.Counter()
        self.self_line = collections.Counter()


def analyze(run_, symbols, source):
    """Count each sample for its leaf function (self), every function on
    its stack (total), and its innermost MotL line."""
    addresses = set()
    for (pc, lr, chain) in run_.stacks:
        addresses.add(pc)
        addresses.update(r - 4 for r in chain)  # a return address's call instruction
        if lr:
            addresses.add(lr - 4)
    symbols.resolve(addresses)
    prof = Profile()
    for (pc, lr, chain), n in run_.stacks.items():
        returns = list(chain)
        # A function that saved no frame (a leaf, or one in its prologue)
        # has its caller only in lr: the chain starts one caller further.
        if lr and (not returns or lr != returns[0]):
            here, there = symbols.function(pc), symbols.function(lr - 4)
            if there is not None and here != there:
                returns.insert(0, lr)
        frames = symbols.frames(pc)
        for r in returns:
            frames += symbols.frames(r - 4)
        # Stop at the program's entry: what calls C's main is the system's.
        last = max((i for i, f in enumerate(frames) if f.kind != 'system'), default=len(frames) - 1)
        frames = [f for f in frames[:last + 1] if not (f.kind == 'runtime' and GLUE.fullmatch(f.c_name))]
        if not frames:
            frames = [Frame('system', '?')]
        prof.samples += n
        prof.self_fn[source.name(frames[0])] += n
        for name in {source.name(f) for f in frames}:
            prof.total_fn[name] += n
        motl_frame = next((f for f in frames if f.kind == 'motl'), None)
        if motl_frame is not None:
            prof.self_line[source.place(motl_frame)] += n
    return prof


def table(title, head, rows, total):
    out = ['', title, '    %%  samples  %s' % head]
    for key, n in rows:
        key = key if len(key) <= NAME_WIDTH else key[:NAME_WIDTH - 3] + '...'
        out.append('%5.1f %8d  %s' % (100.0 * n / total, n, key))
    return out


def report(name, run_, prof, source, seconds):
    rate = run_.ticks / run_.wall if run_.wall else 0
    out = ['motl profile: %s' % name,
           '%d sample%s in %.1f s, %.0f a second' % (prof.samples, '' if prof.samples == 1 else 's', run_.wall,
                                                      rate),
           '%d thread%s; the sampler held it %.1f%% of the time' % (
               run_.threads, '' if run_.threads == 1 else 's', 100.0 * run_.held / run_.wall if run_.wall else 0)]
    if run_.waiting:
        out.append('%d samples of waiting threads left out' % run_.waiting)
    if run_.stopped:
        out.append('stopped after %g s, as asked' % seconds if seconds is not None else 'stopped')
    elif run_.status is not None and run_.status < 0:
        out.append('ended by signal %d' % -run_.status)
    else:
        out.append('exit status %s' % run_.status)
    if run_.error:
        out.append(run_.error)
    if not prof.samples:
        out.append('no samples: it ended before the first one')
        return '\n'.join(out) + '\n'
    out += table('Self time by function', 'function', prof.self_fn.most_common(TOP), prof.samples)
    out += table('Total time by function', 'function', prof.total_fn.most_common(TOP), prof.samples)
    lines = ['', 'Self time by line', '    %  samples  line']
    if not prof.self_line:
        lines.append('    none: no sample was in MotL code')
    for (path, line, function), n in prof.self_line.most_common(TOP):
        lines.append('%5.1f %8d  %s' % (100.0 * n / prof.samples, n, source.show(path, line)))
        text = source.source(path, line, function)
        if text:
            lines.append('                %s' % text)
    return '\n'.join(out + lines) + '\n'


# ---------------------------------------------------------------- the command

def profile(target, args=(), compiler=motlkit.DEFAULT, seconds=None, interval_ms=INTERVAL_MS, stdout=None):
    """Build, run and sample a program. Returns (build result, Run,
    Profile, report text); the last three are None if the build failed."""
    b = motl.build(target, compiler, 'build', profile=True)
    if not b['ok']:
        return b, None, None, None
    r = run(b['exe'], list(args), seconds, interval_ms, stdout)
    source = Source(target)
    prof = analyze(r, Symbols(b['exe'], r), source)
    name = os.path.basename(source.target.rstrip('/'))
    return b, r, prof, report(name, r, prof, source, seconds)


def main(argv, usage):
    opts = {'compiler': motlkit.DEFAULT, 'seconds': None, 'interval': INTERVAL_MS, 'report': None}
    args, program_args = [], []
    i = 0
    try:
        while i < len(argv):
            a = argv[i]
            if a == '--':
                program_args = argv[i + 1:]
                break
            if a in ('--compiler', '--report'):
                opts[a[2:]] = argv[i + 1]
                i += 2
            elif a in ('--seconds', '--interval'):
                opts[a[2:]] = float(argv[i + 1])
                i += 2
            else:
                args.append(a)
                i += 1
    except (IndexError, ValueError):
        args = []
    if len(args) != 1 or opts['compiler'] not in motlkit.COMPILERS or opts['interval'] <= 0:
        sys.stderr.write(usage)
        return 2
    b, r, _, text = profile(args[0], program_args, opts['compiler'], opts['seconds'], opts['interval'])
    if r is None:
        sys.stderr.write(b['error'])
        return 1
    sys.stdout.flush()
    if opts['report']:
        with open(opts['report'], 'w', encoding='utf-8') as f:
            f.write(text)
        sys.stderr.write('profile written to %s\n' % opts['report'])
    else:
        sys.stderr.write(text)
    if r.status is None:
        return 1
    return r.status if r.status >= 0 else 128 - r.status
