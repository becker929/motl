//! The program's view of the OS (SPEC.md section 9), written with Rust's
//! standard library only: standard input, buffered standard output, files,
//! sockets and time. Each fallible function gives the error variant's ordinal, mapped
//! from errno as section 9.4 says.
//!
//! What std can't do as the spec says is listed in rust/README.md
//! ("The interpreter").

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// errno values, which differ between systems.
#[cfg(target_vendor = "apple")]
mod errno {
    pub const EPERM: i32 = 1;
    pub const ENOENT: i32 = 2;
    pub const EIO: i32 = 5;
    pub const EACCES: i32 = 13;
    pub const EEXIST: i32 = 17;
    pub const ENOTDIR: i32 = 20;
    pub const EISDIR: i32 = 21;
    pub const ENFILE: i32 = 23;
    pub const EMFILE: i32 = 24;
    pub const ENOSPC: i32 = 28;
    pub const EPIPE: i32 = 32;
    pub const EAGAIN: i32 = 35;
    pub const EADDRINUSE: i32 = 48;
    pub const EADDRNOTAVAIL: i32 = 49;
    pub const ECONNABORTED: i32 = 53;
    pub const ECONNRESET: i32 = 54;
    pub const ENOTCONN: i32 = 57;
    pub const ETIMEDOUT: i32 = 60;
    pub const ELOOP: i32 = 62;
    pub const ENAMETOOLONG: i32 = 63;
    pub const EDQUOT: i32 = 69;
    pub const O_NONBLOCK: i32 = 0x0004;
    pub const O_NOFOLLOW: i32 = 0x0100;
}

/// errno values on Linux.
#[cfg(not(target_vendor = "apple"))]
mod errno {
    pub const EPERM: i32 = 1;
    pub const ENOENT: i32 = 2;
    pub const EIO: i32 = 5;
    pub const EACCES: i32 = 13;
    pub const EEXIST: i32 = 17;
    pub const ENOTDIR: i32 = 20;
    pub const EISDIR: i32 = 21;
    pub const ENFILE: i32 = 23;
    pub const EMFILE: i32 = 24;
    pub const ENOSPC: i32 = 28;
    pub const EPIPE: i32 = 32;
    pub const EAGAIN: i32 = 11;
    pub const EADDRINUSE: i32 = 98;
    pub const EADDRNOTAVAIL: i32 = 99;
    pub const ECONNABORTED: i32 = 103;
    pub const ECONNRESET: i32 = 104;
    pub const ENOTCONN: i32 = 107;
    pub const ETIMEDOUT: i32 = 110;
    pub const ELOOP: i32 = 40;
    pub const ENAMETOOLONG: i32 = 36;
    pub const EDQUOT: i32 = 122;
    pub const O_NONBLOCK: i32 = 0o4000;
    #[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
    pub const O_NOFOLLOW: i32 = 0o100000;
    #[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
    pub const O_NOFOLLOW: i32 = 0o400000;
}

use errno::*;

// The error variants' ordinals (SPEC.md section 9.4).
const IO_BROKEN_PIPE: u32 = 0;
const IO_NO_SPACE: u32 = 1;
const IO_IO: u32 = 2;
const IO_UNEXPECTED: u32 = 3;

const FILE_NOT_FOUND: u32 = 0;
const FILE_PERMISSION_DENIED: u32 = 1;
const FILE_ALREADY_EXISTS: u32 = 2;
const FILE_IS_DIRECTORY: u32 = 3;
const FILE_NOT_DIRECTORY: u32 = 4;
const FILE_NO_SPACE: u32 = 5;
pub const FILE_TOO_MANY_OPEN: u32 = 6;
const FILE_BAD_PATH: u32 = 7;
const FILE_IS_LINK: u32 = 8;
const FILE_NOT_REGULAR: u32 = 9;
const FILE_NO_ROOM: u32 = 10;
const FILE_IO: u32 = 11;
const FILE_UNEXPECTED: u32 = 12;

const NET_ADDRESS_IN_USE: u32 = 0;
const NET_ADDRESS_UNAVAILABLE: u32 = 1;
const NET_PERMISSION_DENIED: u32 = 2;
const NET_CONNECTION_RESET: u32 = 3;
const NET_TIMED_OUT: u32 = 4;
const NET_TOO_MANY_OPEN: u32 = 5;
const NET_UNEXPECTED: u32 = 6;

pub const FORMAT_NO_ROOM: u32 = 0;

pub const ARGUMENT_MISSING: u32 = 0;
pub const ARGUMENT_NO_ROOM: u32 = 1;

pub const MEMORY_NO_MEMORY: u32 = 0;
pub const MEMORY_NO_ROOM: u32 = 1;
/// queue_error's one variant.
pub const QUEUE_FULL: u32 = 0;

const INPUT_TIMED_OUT: u32 = 0;
const INPUT_IO: u32 = 1;
const INPUT_UNEXPECTED: u32 = 2;

fn io_error(e: &std::io::Error) -> u32 {
    match e.raw_os_error() {
        Some(EPIPE) => IO_BROKEN_PIPE,
        Some(ENOSPC | EDQUOT) => IO_NO_SPACE,
        Some(EIO) => IO_IO,
        _ => IO_UNEXPECTED,
    }
}

fn file_error(e: &std::io::Error) -> u32 {
    match e.raw_os_error() {
        Some(ENOENT) => FILE_NOT_FOUND,
        Some(EACCES | EPERM) => FILE_PERMISSION_DENIED,
        Some(EEXIST) => FILE_ALREADY_EXISTS,
        Some(EISDIR) => FILE_IS_DIRECTORY,
        Some(ENOTDIR) => FILE_NOT_DIRECTORY,
        Some(ENOSPC | EDQUOT) => FILE_NO_SPACE,
        Some(EMFILE | ENFILE) => FILE_TOO_MANY_OPEN,
        Some(ENAMETOOLONG) => FILE_BAD_PATH,
        Some(EIO) => FILE_IO,
        _ => FILE_UNEXPECTED,
    }
}

fn net_error(e: &std::io::Error) -> u32 {
    match e.raw_os_error() {
        Some(EADDRINUSE) => NET_ADDRESS_IN_USE,
        Some(EADDRNOTAVAIL) => NET_ADDRESS_UNAVAILABLE,
        Some(EACCES | EPERM) => NET_PERMISSION_DENIED,
        Some(ECONNRESET | EPIPE | ECONNABORTED) => NET_CONNECTION_RESET,
        Some(ETIMEDOUT | EAGAIN) => NET_TIMED_OUT,
        Some(EMFILE | ENFILE) => NET_TOO_MANY_OPEN,
        Some(_) => NET_UNEXPECTED,
        // std's own errors carry no errno: a timeout it measured itself.
        None if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => NET_TIMED_OUT,
        None => NET_UNEXPECTED,
    }
}

// ----- standard output -----

/// The runtime's print buffer (SPEC.md section 10): written out when
/// full, at the end, at `exit`, before `write_standard_output`, and at a
/// trap.
pub struct Output {
    buffer: Vec<u8>,
    sink: Sink,
    /// Standard error kept while a test runs, as the C harness keeps its
    /// child's (SPEC.md section 13).
    test_errors: Option<Vec<u8>>,
}

enum Sink {
    /// The process's standard output and error. `None` when standard
    /// output is closed: every write to it fails, as in C.
    Process(Option<File>),
    /// Kept in memory, for tests and the fuzzer.
    Memory { out: Vec<u8>, err: Vec<u8> },
}

/// The size of the C runtime's buffer.
const BUFFER: usize = 65536;

/// How much of a test's standard error the C harness keeps.
const TEST_ERRORS: usize = 16384;

/// Writes every byte: what C's `write` loop does. A write of nothing
/// fails as `io`.
fn write_all(file: &mut File, mut bytes: &[u8]) -> Result<(), u32> {
    while !bytes.is_empty() {
        match file.write(bytes) {
            Ok(0) => return Err(IO_IO),
            Ok(n) => bytes = bytes.get(n..).unwrap_or_default(),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(io_error(&e)),
        }
    }
    Ok(())
}

impl Output {
    /// Writes to this process's standard output and error.
    pub fn process() -> Output {
        // A copy of descriptor 1, written without Rust's own buffering.
        let out = std::io::stdout().as_fd().try_clone_to_owned().ok().map(File::from);
        Output { buffer: Vec::with_capacity(BUFFER), sink: Sink::Process(out), test_errors: None }
    }

    /// Keeps standard output and error in memory.
    pub fn memory() -> Output {
        Output { buffer: Vec::new(), sink: Sink::Memory { out: Vec::new(), err: Vec::new() }, test_errors: None }
    }

    /// Adds `bytes` to the buffer. False if writing out a full buffer
    /// failed: the caller traps `io`.
    pub fn print(&mut self, mut bytes: &[u8]) -> bool {
        while !bytes.is_empty() {
            let room = BUFFER.saturating_sub(self.buffer.len());
            let (now, later) = bytes.split_at_checked(room.min(bytes.len())).unwrap_or((bytes, &[]));
            self.buffer.extend_from_slice(now);
            bytes = later;
            if self.buffer.len() >= BUFFER && self.flush().is_err() {
                return false;
            }
        }
        true
    }

    /// Writes the buffer out. It is empty afterwards, whether or not the
    /// write worked.
    pub fn flush(&mut self) -> Result<(), u32> {
        let bytes = std::mem::take(&mut self.buffer);
        let r = self.write_out(&bytes);
        self.buffer = bytes;
        self.buffer.clear();
        r
    }

    fn write_out(&mut self, bytes: &[u8]) -> Result<(), u32> {
        if bytes.is_empty() {
            return Ok(());
        }
        match &mut self.sink {
            Sink::Process(Some(file)) => write_all(file, bytes),
            Sink::Process(None) => Err(IO_UNEXPECTED),
            Sink::Memory { out, .. } => {
                out.extend_from_slice(bytes);
                Ok(())
            }
        }
    }

    /// `write_standard_output`: the buffer, then `bytes`, written now.
    pub fn write_now(&mut self, bytes: &[u8]) -> Result<(), u32> {
        self.flush()?;
        self.write_out(bytes)
    }

    /// Writes to standard error. If that fails, there is no one left to
    /// tell, as in C.
    pub fn error(&mut self, bytes: &[u8]) {
        if let Some(kept) = &mut self.test_errors {
            // The harness reads at most this much of a test's errors.
            let room = TEST_ERRORS.saturating_sub(kept.len());
            kept.extend_from_slice(bytes.get(..room.min(bytes.len())).unwrap_or_default());
            return;
        }
        match &mut self.sink {
            Sink::Process(_) => {
                let _ = std::io::stderr().write_all(bytes);
            }
            Sink::Memory { err, .. } => err.extend_from_slice(bytes),
        }
    }

    /// `print_error` (SPEC.md section 9.1): the buffer, then `bytes` to
    /// standard error, now. False if either write failed: the caller traps
    /// `io`.
    pub fn print_error(&mut self, bytes: &[u8]) -> bool {
        if self.flush().is_err() {
            return false;
        }
        if self.test_errors.is_none() {
            if let Sink::Process(_) = self.sink {
                return std::io::stderr().write_all(bytes).is_ok();
            }
        }
        self.error(bytes);
        true
    }

    /// Keeps what is written to standard error from now on.
    pub fn keep_errors(&mut self) {
        self.test_errors = Some(Vec::new());
    }

    /// What was kept since `keep_errors`; standard error is written again.
    pub fn kept_errors(&mut self) -> Vec<u8> {
        self.test_errors.take().unwrap_or_default()
    }

    /// What was kept in memory: standard output and standard error.
    pub fn kept(self) -> (Vec<u8>, Vec<u8>) {
        match self.sink {
            Sink::Process(_) => (Vec::new(), Vec::new()),
            Sink::Memory { out, err } => (out, err),
        }
    }
}

// ----- standard input -----

/// What `read_standard_input` reads (SPEC.md section 9.1). The process's
/// standard input is read by a thread of its own, started at the first
/// read: std can't wait for a descriptor with a timeout, but a channel can.
/// The thread reads ahead, so bytes may arrive in other pieces than the
/// compiled program's, as the spec allows of a pipe.
pub struct Input {
    source: Source,
    /// Bytes read and not yet given to the program, oldest first.
    waiting: std::collections::VecDeque<u8>,
    /// The input has ended: every later read gives 0 bytes.
    ended: bool,
    /// A read failed with this ordinal, and the reader stopped: every later
    /// read fails the same way.
    failed: Option<u32>,
}

enum Source {
    /// The process's, not read yet.
    Idle,
    /// The reader thread sends what each read got: bytes, none at the end,
    /// or an error's ordinal.
    Reader(std::sync::mpsc::Receiver<Result<Vec<u8>, u32>>),
    /// All of it is in `waiting`, for tests.
    Memory,
}

/// How much the reader thread reads at once.
const READ_CHUNK: usize = 65536;

fn input_error(e: &std::io::Error) -> u32 {
    match e.raw_os_error() {
        Some(EIO) => INPUT_IO,
        _ => INPUT_UNEXPECTED,
    }
}

/// Reads standard input until it ends or fails, sending each piece.
fn read_input(to: &std::sync::mpsc::Sender<Result<Vec<u8>, u32>>) {
    let mut buffer = vec![0u8; READ_CHUNK];
    let stdin = std::io::stdin();
    loop {
        let piece = match stdin.lock().read(&mut buffer) {
            Ok(n) => Ok(buffer.get(..n).unwrap_or_default().to_vec()),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => Err(input_error(&e)),
        };
        let last = !matches!(&piece, Ok(bytes) if !bytes.is_empty());
        if to.send(piece).is_err() || last {
            return;
        }
    }
}

impl Input {
    /// This process's standard input.
    pub fn process() -> Input {
        Input { source: Source::Idle, waiting: std::collections::VecDeque::new(), ended: false, failed: None }
    }

    /// Input given in memory: these bytes, then the end.
    pub fn memory(bytes: &[u8]) -> Input {
        Input { source: Source::Memory, waiting: bytes.iter().copied().collect(), ended: true, failed: None }
    }

    /// Keeps one piece the reader sent.
    fn keep(&mut self, piece: Result<Vec<u8>, u32>) {
        match piece {
            Ok(bytes) if bytes.is_empty() => self.ended = true,
            Ok(bytes) => self.waiting.extend(bytes),
            Err(code) => self.failed = Some(code),
        }
    }

    /// `read_standard_input`: at most `len` bytes of what is waiting, after
    /// waiting at most `timeout_ms` for something (0: no limit). No bytes
    /// means the end of the input.
    pub fn read(&mut self, len: usize, timeout_ms: u32) -> Result<Vec<u8>, u32> {
        if matches!(self.source, Source::Idle) {
            let (to, from) = std::sync::mpsc::channel();
            let started = std::thread::Builder::new().name("standard input".into()).spawn(move || read_input(&to));
            if started.is_err() {
                return Err(INPUT_UNEXPECTED);
            }
            self.source = Source::Reader(from);
        }
        if let Source::Reader(from) = &self.source {
            // What has come already, without waiting.
            let mut come = Vec::new();
            while let Ok(piece) = from.try_recv() {
                come.push(piece);
            }
            if come.is_empty() && self.waiting.is_empty() && !self.ended && self.failed.is_none() {
                let piece = if timeout_ms == 0 {
                    from.recv().map_err(|_| INPUT_UNEXPECTED)
                } else {
                    match from.recv_timeout(Duration::from_millis(u64::from(timeout_ms))) {
                        Ok(piece) => Ok(piece),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Err(INPUT_TIMED_OUT),
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(INPUT_UNEXPECTED),
                    }
                };
                come.push(piece.unwrap_or(Err(INPUT_UNEXPECTED)));
            }
            for piece in come {
                self.keep(piece);
            }
        }
        if self.waiting.is_empty() {
            if let Some(code) = self.failed {
                return Err(code);
            }
        }
        let n = len.min(self.waiting.len());
        Ok(self.waiting.drain(..n).collect())
    }
}

// ----- files -----

/// A path the runtime accepts: 1 to 1023 bytes, no zero byte.
fn path_of(bytes: &[u8]) -> Result<&OsStr, u32> {
    if bytes.is_empty() || bytes.len() > 1023 || bytes.contains(&0) {
        return Err(FILE_BAD_PATH);
    }
    Ok(OsStr::from_bytes(bytes))
}

pub fn file_open_read(path: &[u8]) -> Result<File, u32> {
    let file = File::open(path_of(path)?).map_err(|e| file_error(&e))?;
    if file.metadata().is_ok_and(|m| m.is_dir()) {
        return Err(FILE_IS_DIRECTORY);
    }
    Ok(file)
}

pub fn file_create(path: &[u8]) -> Result<File, u32> {
    OpenOptions::new().write(true).create_new(true).mode(0o644).open(path_of(path)?).map_err(|e| file_error(&e))
}

/// One read of at most `len` bytes: none at the end of the file.
pub fn file_read(file: &mut File, len: usize) -> Result<Vec<u8>, u32> {
    let mut buffer = vec![0u8; len];
    loop {
        match file.read(&mut buffer) {
            Ok(n) => {
                buffer.truncate(n);
                return Ok(buffer);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(file_error(&e)),
        }
    }
}

pub fn file_write(file: &mut File, mut bytes: &[u8]) -> Result<(), u32> {
    while !bytes.is_empty() {
        match file.write(bytes) {
            Ok(0) => return Err(FILE_IO),
            Ok(n) => bytes = bytes.get(n..).unwrap_or_default(),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(file_error(&e)),
        }
    }
    Ok(())
}

pub fn file_size(file: &File) -> Result<u64, u32> {
    file.metadata().map(|m| m.len()).map_err(|e| file_error(&e))
}

/// `file_remove` (SPEC.md section 9.2): removes the entry, a file or a
/// symbolic link itself, never a directory.
pub fn file_remove(path: &[u8]) -> Result<(), u32> {
    let path = path_of(path)?;
    std::fs::remove_file(path).map_err(|e| {
        // unlink refuses a directory with EPERM on macOS and EISDIR on Linux.
        let directory = matches!(e.raw_os_error(), Some(EPERM | EISDIR))
            && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
        if directory {
            FILE_IS_DIRECTORY
        } else {
            file_error(&e)
        }
    })
}

/// `folder_list` (SPEC.md section 9.2): every name in the folder but `.`
/// and `..`, sorted by bytes, each followed by a zero byte. `no_room` when
/// they take more than `room` bytes.
pub fn folder_list(path: &[u8], room: usize) -> Result<Vec<u8>, u32> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(path_of(path)?).map_err(|e| file_error(&e))? {
        let entry = entry.map_err(|e| file_error(&e))?;
        names.push(entry.file_name().as_bytes().to_vec());
    }
    // Byte order: the start of a name comes before the name.
    names.sort();
    let total: usize = names.iter().map(|n| n.len().saturating_add(1)).fold(0, usize::saturating_add);
    if total > room {
        return Err(FILE_NO_ROOM);
    }
    let mut out = Vec::with_capacity(total);
    for name in names {
        out.extend_from_slice(&name);
        out.push(0);
    }
    Ok(out)
}

/// `path_kind_of` (SPEC.md section 9.2): 0 a file, 1 a folder, 2 nothing,
/// following links. ENOENT and ENOTDIR are nothing.
pub fn path_kind_of(path: &[u8]) -> Result<u32, u32> {
    match std::fs::metadata(path_of(path)?) {
        Ok(m) if m.is_dir() => Ok(1),
        Ok(_) => Ok(0),
        Err(e) if matches!(e.raw_os_error(), Some(ENOENT | ENOTDIR)) => Ok(2),
        Err(e) => Err(file_error(&e)),
    }
}

/// `file_open_under`'s rules for `path` (SPEC.md section 9.2): names
/// joined by single `/`, none empty, `.` or `..`, each 1 to 255 bytes.
fn under_path_ok(path: &[u8]) -> bool {
    !path.is_empty()
        && path.len() <= 1023
        && !path.contains(&0)
        && path.split(|b| *b == b'/').all(|name| !name.is_empty() && name.len() <= 255 && name != b"." && name != b"..")
}

/// Whether `dir` has an entry named exactly `name`, byte for byte. On a
/// volume that folds case or Unicode, opening the path would also find
/// other spellings; a directory listing gives the names as stored.
fn exact_entry(dir: &PathBuf, name: &[u8]) -> Result<(), u32> {
    for entry in std::fs::read_dir(dir).map_err(|e| file_error(&e))? {
        let entry = entry.map_err(|e| file_error(&e))?;
        if entry.file_name().as_bytes() == name {
            return Ok(());
        }
    }
    Err(FILE_NOT_FOUND)
}

/// A regular file inside the directory `root` (SPEC.md section 9.2).
pub fn file_open_under(root: &[u8], path: &[u8]) -> Result<File, u32> {
    let root = path_of(root)?;
    if !under_path_ok(path) {
        return Err(FILE_BAD_PATH);
    }
    // The root must be a directory: listing it says so, or fails as
    // opening it would.
    std::fs::read_dir(root).map_err(|e| file_error(&e))?;
    let mut dir = PathBuf::from(root);
    let mut names = path.split(|b| *b == b'/').peekable();
    while let Some(name) = names.next() {
        exact_entry(&dir, name)?;
        let next = dir.join(OsStr::from_bytes(name));
        let kind = std::fs::symlink_metadata(&next).map_err(|e| file_error(&e))?.file_type();
        if kind.is_symlink() {
            return Err(FILE_IS_LINK);
        }
        if names.peek().is_some() {
            if !kind.is_dir() {
                return Err(FILE_NOT_DIRECTORY);
            }
            dir = next;
            continue;
        }
        if kind.is_dir() {
            return Err(FILE_IS_DIRECTORY);
        }
        if !kind.is_file() {
            return Err(FILE_NOT_REGULAR);
        }
        // No links followed, and a FIFO swapped in since can't block.
        let opened = OpenOptions::new().read(true).custom_flags(O_NOFOLLOW | O_NONBLOCK).open(&next);
        let file = opened.map_err(|e| if e.raw_os_error() == Some(ELOOP) { FILE_IS_LINK } else { file_error(&e) })?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(FILE_NOT_REGULAR);
        }
        return Ok(file);
    }
    Err(FILE_BAD_PATH)
}

// ----- sockets -----

pub fn tcp_listen(address: [u8; 4], port: u16) -> Result<TcpListener, u32> {
    let [a, b, c, d] = address;
    // std sets SO_REUSEADDR, and on Apple systems SO_NOSIGPIPE.
    TcpListener::bind(SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port)).map_err(|e| net_error(&e))
}

pub fn tcp_accept(server: &TcpListener) -> Result<TcpStream, u32> {
    loop {
        match server.accept() {
            Ok((peer, _)) => return Ok(peer),
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => {}
            Err(e) => return Err(net_error(&e)),
        }
    }
}

/// A timeout in milliseconds, where 0 means none.
fn timeout(milliseconds: u32) -> Option<Duration> {
    (milliseconds != 0).then(|| Duration::from_millis(u64::from(milliseconds)))
}

/// Sets how long a read waits. XNU refuses socket options once both
/// directions are shut (the peer closed, and so did we, or it reset): then
/// the read returns at once, with the end or the error, and the timeout
/// doesn't matter. So a failure here is not the call's failure.
fn read_timeout(peer: &TcpStream, wait: Option<Duration>) {
    let _ = peer.set_read_timeout(wait);
}

/// One read of at most `len` bytes, waiting at most `milliseconds`: none
/// when the peer closed.
pub fn connection_read(peer: &mut TcpStream, len: usize, milliseconds: u32) -> Result<Vec<u8>, u32> {
    read_timeout(peer, timeout(milliseconds));
    let mut buffer = vec![0u8; len];
    loop {
        // An empty buffer still waits until the peer has sent something.
        let got = if len == 0 { peer.peek(&mut [0u8]).map(|_| 0) } else { peer.read(&mut buffer) };
        match got {
            Ok(n) => {
                buffer.truncate(n);
                return Ok(buffer);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(net_error(&e)),
        }
    }
}

/// Writes every byte, each wait at most `milliseconds`.
pub fn connection_write(peer: &mut TcpStream, mut bytes: &[u8], milliseconds: u32) -> Result<(), u32> {
    // As for reads: a socket that refuses the option fails the write itself.
    let _ = peer.set_write_timeout(timeout(milliseconds));
    while !bytes.is_empty() {
        match peer.write(bytes) {
            Ok(0) => return Err(NET_UNEXPECTED),
            Ok(n) => bytes = bytes.get(n..).unwrap_or_default(),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(net_error(&e)),
        }
    }
    Ok(())
}

/// SPEC.md section 9.3: the end of data, then read and drop until the
/// peer closes, waiting at most `linger` milliseconds in all (0: no
/// limit), then close. Nothing is left unread, so the close can't become a
/// reset. The socket is closed in every case.
pub fn connection_close(mut peer: TcpStream, linger: u32) -> Result<(), u32> {
    let deadline = Instant::now().checked_add(Duration::from_millis(u64::from(linger)));
    // Before the end of data goes: after it, XNU may refuse the option.
    read_timeout(&peer, timeout(linger));
    let mut failed = match peer.shutdown(Shutdown::Write) {
        Err(e) if e.raw_os_error() != Some(ENOTCONN) => Some(net_error(&e)),
        Ok(()) | Err(_) => None,
    };
    let mut scrap = [0u8; 4096];
    while failed.is_none() {
        if linger != 0 {
            let left = deadline.and_then(|d| d.checked_duration_since(Instant::now())).filter(|l| !l.is_zero());
            match left {
                Some(left) => read_timeout(&peer, Some(left)),
                None => {
                    failed = Some(NET_TIMED_OUT);
                    break;
                }
            }
        }
        match peer.read(&mut scrap) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => failed = Some(net_error(&e)),
        }
    }
    drop(peer);
    failed.map_or(Ok(()), Err)
}

// ----- time and formatting -----

/// A monotonic clock in nanoseconds. Its origin is an hour before `start`,
/// so a program can subtract a little from it without going below zero,
/// as it can from a clock that counts from boot.
pub fn clock_nanoseconds(start: Instant) -> u64 {
    let since = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    since.saturating_add(3_600_000_000_000)
}

pub fn sleep_milliseconds(milliseconds: u32) {
    std::thread::sleep(Duration::from_millis(u64::from(milliseconds)));
}

/// The decimal digits of `value`.
pub fn digits(value: u64) -> Vec<u8> {
    value.to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_buffered_until_flushed() {
        let mut out = Output::memory();
        assert!(out.print(b"hello "));
        assert!(out.write_now(b"now").is_ok());
        assert!(out.print(b"later"));
        out.error(b"trap: io\n");
        assert!(out.flush().is_ok());
        let (stdout, stderr) = out.kept();
        assert_eq!(stdout, b"hello nowlater");
        assert_eq!(stderr, b"trap: io\n");
    }

    #[test]
    fn standard_input_in_memory_comes_in_pieces_then_ends() {
        let mut input = Input::memory(b"cutoff 400\nquit\n");
        assert_eq!(input.read(7, 50), Ok(b"cutoff ".to_vec()));
        assert_eq!(input.read(0, 0), Ok(Vec::new()), "an empty buffer reads nothing");
        assert_eq!(input.read(64, 0), Ok(b"400\nquit\n".to_vec()));
        assert_eq!(input.read(64, 50), Ok(Vec::new()), "the end");
        assert_eq!(input.read(64, 0), Ok(Vec::new()), "and again");
    }

    #[test]
    fn a_failed_read_fails_again_once_the_bytes_are_given() {
        let mut input = Input::memory(b"ab");
        input.failed = Some(INPUT_IO);
        assert_eq!(input.read(1, 0), Ok(b"a".to_vec()));
        assert_eq!(input.read(4, 0), Ok(b"b".to_vec()));
        assert_eq!(input.read(4, 0), Err(INPUT_IO));
        assert_eq!(input_error(&std::io::Error::from_raw_os_error(EIO)), INPUT_IO);
        assert_eq!(input_error(&std::io::Error::from_raw_os_error(EACCES)), INPUT_UNEXPECTED);
        assert_eq!(INPUT_TIMED_OUT, 0, "the ordinals of SPEC.md section 9.4");
    }

    #[test]
    fn a_full_buffer_is_written_out() {
        let mut out = Output::memory();
        let big = vec![b'x'; BUFFER + 10];
        assert!(out.print(&big));
        assert_eq!(out.buffer.len(), 10);
        assert!(out.flush().is_ok());
        assert_eq!(out.kept().0.len(), BUFFER + 10);
    }

    #[test]
    fn paths_follow_the_rules() {
        assert_eq!(path_of(b"").err(), Some(FILE_BAD_PATH));
        assert_eq!(path_of(b"a\0b").err(), Some(FILE_BAD_PATH));
        assert_eq!(path_of(&[b'a'; 1024]).err(), Some(FILE_BAD_PATH));
        assert!(path_of(&[b'a'; 1023]).is_ok());
        assert!(under_path_ok(b"a/b.txt"));
        for bad in [&b"/a"[..], b"a/", b"a//b", b"./a", b"a/..", b""] {
            assert!(!under_path_ok(bad), "{bad:?}");
        }
        assert!(!under_path_ok(&[b'a'; 256]));
        assert!(under_path_ok(&[b'a'; 255]));
    }

    #[test]
    fn errors_map_as_the_spec_says() {
        let e = |n| std::io::Error::from_raw_os_error(n);
        assert_eq!(file_error(&e(ENOENT)), FILE_NOT_FOUND);
        assert_eq!(file_error(&e(EDQUOT)), FILE_NO_SPACE);
        assert_eq!(file_error(&e(ELOOP)), FILE_UNEXPECTED);
        assert_eq!(net_error(&e(EAGAIN)), NET_TIMED_OUT);
        assert_eq!(net_error(&e(EPIPE)), NET_CONNECTION_RESET);
        assert_eq!(io_error(&e(EPIPE)), IO_BROKEN_PIPE);
        assert_eq!(net_error(&std::io::Error::from(ErrorKind::WouldBlock)), NET_TIMED_OUT);
    }

    #[test]
    fn the_clock_moves_forward() {
        let start = Instant::now();
        let a = clock_nanoseconds(start);
        let b = clock_nanoseconds(start);
        assert!(b >= a && a >= 3_600_000_000_000);
        assert_eq!(digits(1_234), b"1234");
        assert_eq!(digits(0), b"0");
    }
}
