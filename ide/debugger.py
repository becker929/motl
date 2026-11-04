"""A MotL-level debugger over lldb, one process per debug session.

The IDE server starts this with the system Python and lldb's module path:

    PYTHONPATH=$(lldb -P) /usr/bin/python3 -I ide/debugger.py

and talks to it in JSON lines: one command per line on stdin, one state per
line on stdout. Commands:

    {"cmd": "launch", "exe": PATH, "args": [...], "cwd": DIR, "output": FILE,
     "breakpoints": [[FILE, LINE], ...], "stop_at_main": true}
    {"cmd": "continue"} {"cmd": "next"} {"cmd": "step"} {"cmd": "out"}
    {"cmd": "pause"} {"cmd": "breakpoints", "breakpoints": [...]} {"cmd": "stop"}

Every reply is a state: {"status": "stopped" | "running" | "exited" | "error",
"file", "line", "frames": [...], "vars": [...], "exit_status", "message"}.

Stepping is by MotL line, not C line: the emitted C has a #line directive
before each statement, so lldb's line table already speaks .motl, but one
MotL line becomes several C statements. "next" steps over until the MotL
line or the frame changes; "step" also enters MotL functions and skips the
runtime; "out" finishes the current function.
"""
import json
import os
import sys

if sys.flags.isolated:
    # -I drops PYTHONPATH; take lldb's path from the environment ourselves.
    for p in os.environ.get('MOTL_LLDB_PATH', '').split(':'):
        if p:
            sys.path.insert(0, p)

import lldb  # noqa: E402

WAIT = 10          # seconds a continue may run before we report "running"
MAX_STEPS = 2000   # C steps per MotL step, so a step can't spin forever
MAX_CHILDREN = 64
MAX_DEPTH = 3


def motl_name(c_name):
    """m_main -> main, m_net__http__parse -> net.http.parse, t_3 -> test 3."""
    if c_name.startswith('m_'):
        return c_name[2:].replace('__', '.')
    if c_name.startswith('t_') and c_name[2:].isdigit():
        return 'test %s' % c_name[2:]
    return c_name


class Session:
    def __init__(self):
        self.dbg = lldb.SBDebugger.Create()
        self.dbg.SetAsync(True)
        self.dbg.HandleCommand('settings set target.process.thread.step-avoid-regexp ^motl_')
        self.target = None
        self.process = None
        self.listener = self.dbg.GetListener()
        self.bps = []

    # ---- state

    def frame_info(self, frame):
        le = frame.GetLineEntry()
        spec = le.GetFileSpec()
        path = spec.fullpath if spec and spec.IsValid() else ''
        c_fn = frame.GetFunctionName() or '?'
        return {'fn': motl_name(c_fn), 'c_fn': c_fn, 'file': path or '', 'line': le.GetLine(),
                'motl': bool(path and path.endswith('.motl') and c_fn[:2] in ('m_', 't_'))}

    def value(self, v, depth):
        # An inout parameter is a pointer in C; show what it points at, as MotL does.
        if v.GetType().IsPointerType() and depth == 0:
            name = v.GetName()
            v = v.Dereference()
            out = self.value(v, depth)
            out['name'] = name or out['name']
            return out
        t = v.GetType()
        tn = t.GetName() or ''
        out = {'name': v.GetName() or '', 'type': tn}
        n = v.GetNumChildren()
        if n == 0 or tn.endswith('*') and depth > 0:
            if tn in ('int8_t', 'uint8_t', 'signed char', 'unsigned char', 'char'):
                v.SetFormat(lldb.eFormatDecimal)
            out['value'] = v.GetValue() or v.GetSummary() or ''
            return out
        if depth >= MAX_DEPTH:
            out['value'] = '{…}'
            return out
        # A MotL slice is a C struct of a pointer and a length: show the elements it views.
        if n == 2 and v.GetChildAtIndex(0).GetType().IsPointerType() and v.GetChildAtIndex(1).GetType().GetBasicType() in (
                lldb.eBasicTypeUnsignedLong, lldb.eBasicTypeUnsignedLongLong):
            ptr, length = v.GetChildAtIndex(0), v.GetChildAtIndex(1).GetValueAsUnsigned()
            elem = ptr.GetType().GetPointeeType()
            shown = min(length, MAX_CHILDREN)
            out['type'] = '[]' + (elem.GetName() or '')
            kids = []
            if shown:
                target = v.GetTarget()
                arr = target.CreateValueFromAddress('slice', lldb.SBAddress(ptr.GetValueAsUnsigned(), target), elem.GetArrayType(shown))
                for i in range(shown):
                    kids.append(self.value(arr.GetChildAtIndex(i), depth + 1))
            if length > shown:
                kids.append({'name': '…', 'type': '', 'value': '%d more' % (length - shown)})
            out['children'] = kids
            out['value'] = 'length %d' % length
            return out
        # A MotL array is a C struct around one C array: show the elements.
        if n == 1 and '[' in (v.GetChildAtIndex(0).GetType().GetName() or ''):
            inner = v.GetChildAtIndex(0)
            out['type'] = inner.GetType().GetName() or tn
            v, n = inner, inner.GetNumChildren()
        kids = []
        for i in range(min(n, MAX_CHILDREN)):
            kid = self.value(v.GetChildAtIndex(i), depth + 1)
            if kid['name'].startswith('v_'):
                kid['name'] = kid['name'][2:]  # a struct field's MotL name
            kids.append(kid)
        if n > MAX_CHILDREN:
            kids.append({'name': '…', 'type': '', 'value': '%d more' % (n - MAX_CHILDREN)})
        out['children'] = kids
        return out

    def variables(self, frame):
        out = []
        vals = frame.GetVariables(True, True, False, True)
        for i in range(vals.GetSize()):
            v = vals.GetValueAtIndex(i)
            name = v.GetName() or ''
            if not name.startswith('v_'):
                continue  # temporaries and the compiler's own names
            item = self.value(v, 0)
            item['name'] = name[2:]
            out.append(item)
        return out

    def state(self, message=''):
        p = self.process
        if p is None:
            return {'status': 'error', 'message': message or 'not running'}
        st = p.GetState()
        if st == lldb.eStateExited:
            return {'status': 'exited', 'exit_status': p.GetExitStatus(), 'message': message}
        if st in (lldb.eStateRunning, lldb.eStateStepping):
            return {'status': 'running', 'message': message}
        if st != lldb.eStateStopped:
            return {'status': 'error', 'message': message or 'process state %d' % st}
        thread = p.GetSelectedThread()
        frames = [self.frame_info(thread.GetFrameAtIndex(i)) for i in range(thread.GetNumFrames())]
        # Report the innermost MotL frame; a trap stops inside the runtime.
        top = next((i for i, f in enumerate(frames) if f['motl']), 0)
        frame = thread.GetFrameAtIndex(top)
        reason = thread.GetStopReason()
        why = {lldb.eStopReasonBreakpoint: 'breakpoint', lldb.eStopReasonPlanComplete: 'step',
               lldb.eStopReasonSignal: 'signal', lldb.eStopReasonException: 'exception'}.get(reason, 'stopped')
        desc = thread.GetStopDescription(200) or ''
        # MotL's own functions only: C's main and the runtime carry .motl
        # lines too (they come after the last #line), but aren't MotL code.
        motl_frames = [f for f in frames if f['motl'] and f['c_fn'][:2] in ('m_', 't_')]
        return {'status': 'stopped', 'reason': why, 'detail': desc, 'file': frames[top]['file'] if frames else '',
                'line': frames[top]['line'] if frames else 0, 'frames': motl_frames,
                'vars': self.variables(frame), 'message': message}

    # ---- control

    def drain(self):
        """Drop events and thread plans left over from earlier commands. A
        step that a breakpoint interrupted leaves its plan behind, and the
        next continue would finish that plan and stop early."""
        if self.process and self.process.GetState() == lldb.eStateStopped:
            ret = lldb.SBCommandReturnObject()
            self.dbg.GetCommandInterpreter().HandleCommand('thread plan discard 1', ret)
        ev = lldb.SBEvent()
        while self.listener.PeekAtNextEvent(ev):
            self.listener.GetNextEvent(ev)

    def wait(self, timeout=WAIT):
        """Wait for the process to stop or exit after a command; returns the state.
        Only events count: right after a command the process may not have
        started running yet, so its current state says nothing."""
        ev = lldb.SBEvent()
        waited = 0
        while waited < timeout:
            if self.listener.WaitForEvent(1, ev):
                if not lldb.SBProcess.EventIsProcessEvent(ev):
                    continue
                st = lldb.SBProcess.GetStateFromEvent(ev)
                if st == lldb.eStateStopped and lldb.SBProcess.GetRestartedFromEvent(ev):
                    continue
                if st in (lldb.eStateStopped, lldb.eStateExited, lldb.eStateCrashed, lldb.eStateDetached):
                    break
            else:
                waited += 1
        return self.state()

    def set_breakpoints(self, bps):
        for b in self.bps:
            self.target.BreakpointDelete(b.GetID())
        self.bps = []
        for path, line in bps:
            self.bps.append(self.target.BreakpointCreateByLocation(str(path), int(line)))

    def launch(self, c):
        self.target = self.dbg.CreateTarget(c['exe'])
        if not self.target or not self.target.IsValid():
            return {'status': 'error', 'message': 'could not load ' + c['exe']}
        self.set_breakpoints(c.get('breakpoints', []))
        if c.get('stop_at_main', True):
            self.bps.append(self.target.BreakpointCreateByName('m_main'))
            for name in c.get('entry', []):
                self.bps.append(self.target.BreakpointCreateByName(name))
        info = lldb.SBLaunchInfo(c.get('args', []))
        info.SetWorkingDirectory(c.get('cwd', os.path.dirname(c['exe'])))
        out = c.get('output', os.devnull)
        info.AddOpenFileAction(0, os.devnull, True, False)
        info.AddOpenFileAction(1, out, False, True)
        info.AddOpenFileAction(2, out, False, True)
        # ASan reserves a huge shadow region; lldb handles it, but say so to it.
        env = ['ASAN_OPTIONS=detect_leaks=0:symbolize=0']
        info.SetEnvironmentEntries(env, True)
        err = lldb.SBError()
        self.process = self.target.Launch(info, err)
        if not err.Success() or not self.process or not self.process.IsValid():
            return {'status': 'error', 'message': err.GetCString() or 'launch failed'}
        return self.wait()

    def where(self):
        thread = self.process.GetSelectedThread()
        f = self.frame_info(thread.GetFrameAtIndex(0))
        return f['file'], f['line'], thread.GetNumFrames()

    def step(self, kind):
        if self.process.GetState() != lldb.eStateStopped:
            return self.state('not stopped')
        thread = self.process.GetSelectedThread()
        start_file, start_line, start_depth = self.where()
        for _ in range(MAX_STEPS):
            self.drain()
            if kind == 'next':
                thread.StepOver()
            elif kind == 'step':
                thread.StepInto()
            else:
                thread.StepOut()
            st = self.wait(5)
            if st['status'] != 'stopped':
                return st
            if st.get('reason') == 'breakpoint':
                return st
            f, line, depth = self.where()
            in_motl = f.endswith('.motl')
            if kind == 'out':
                if in_motl and depth < start_depth:
                    return st
                kind = 'next'  # finish the caller's current line
                start_file, start_line, start_depth = f, line, depth
                continue
            if not in_motl:
                # Inside the runtime or C startup: leave it.
                self.drain()
                thread.StepOut()
                st = self.wait(5)
                if st['status'] != 'stopped':
                    return st
                continue
            if (f, line) != (start_file, start_line) or depth != start_depth:
                if kind == 'next' and depth > start_depth:
                    continue  # stepped into a call; keep going
                return st
        return self.state('stepped %d C lines without reaching a new MotL line' % MAX_STEPS)

    def handle(self, c):
        cmd = c.get('cmd')
        if cmd == 'launch':
            return self.launch(c)
        if self.process is None:
            return {'status': 'error', 'message': 'no program running'}
        self.drain()
        if cmd == 'continue':
            self.process.Continue()
            return self.wait()
        if cmd in ('next', 'step', 'out'):
            return self.step(cmd)
        if cmd == 'pause':
            self.process.Stop()
            return self.wait(3)
        if cmd == 'state':
            return self.state()
        if cmd == 'breakpoints':
            self.set_breakpoints(c.get('breakpoints', []))
            return self.state()
        if cmd == 'stop':
            self.process.Kill()
            return {'status': 'exited', 'exit_status': None, 'message': 'stopped'}
        return {'status': 'error', 'message': 'unknown command %r' % cmd}


def main():
    s = Session()
    for line in sys.stdin:
        try:
            reply = s.handle(json.loads(line))
        except Exception as e:  # report, keep the session alive
            reply = {'status': 'error', 'message': '%s: %s' % (type(e).__name__, e)}
        sys.stdout.write(json.dumps(reply) + '\n')
        sys.stdout.flush()
        if reply.get('status') == 'exited' and reply.get('message') == 'stopped':
            break
    lldb.SBDebugger.Terminate()


if __name__ == '__main__':
    main()
