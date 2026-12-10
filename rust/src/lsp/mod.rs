//! `motlc lsp`: the language server (ROADMAP.md, step 9).
//!
//! It speaks the Language Server Protocol 3.17 on standard input and
//! output: JSON-RPC messages, each after a `Content-Length` header. It
//! offers what the compiler knows:
//!
//! - the error, as a diagnostic, as the text changes;
//! - hover: what a name is and its type, an operation with its symbol;
//! - go to definition, across a package's files;
//! - formatting to the stored form;
//! - fix-its, for errors whose help gives the exact text.
//!
//! A file in a package's `src` is checked with its package, with the open
//! files' unsaved text in place of what is on disk. Any other file is
//! module `main` on its own.
//!
//! The server never panics on what it reads: a message it can't read gets
//! the JSON-RPC error for it, and each request runs inside `catch_unwind`
//! in case of a compiler bug.

mod fixes;
mod hover;
mod json;
mod names;
mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use crate::check::Program;
use crate::error::{CompileError, Pos};
use json::Json;

/// The largest message read. A larger one is skipped.
const MAX_BODY: usize = 64 << 20;
/// The longest header line read.
const MAX_HEADER: u64 = 8 << 10;

// JSON-RPC 2.0 and LSP error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
const SERVER_NOT_INITIALIZED: i64 = -32002;

/// Runs the server until the client says `exit` or closes the input.
/// Returns the exit status: 0 after `shutdown`, else 1.
pub fn serve(input: impl Read, output: impl Write) -> u8 {
    let mut input = BufReader::with_capacity(64 << 10, input);
    let mut server = Server::new(output);
    loop {
        // analyze once no more messages are waiting: typing sends many
        if input.buffer().is_empty() {
            server.analyze_dirty();
        }
        match read_frame(&mut input) {
            Frame::Message(body) => {
                if let Some(status) = server.message(&body) {
                    return status;
                }
            }
            Frame::Unreadable(why) => server.error(Json::Null, INVALID_REQUEST, &why),
            Frame::End => return u8::from(!server.shut_down),
        }
    }
}

enum Frame {
    Message(Vec<u8>),
    /// A message that can't be read, and why. It has been skipped.
    Unreadable(String),
    End,
}

/// Reads one message: its headers, then its body.
fn read_frame(input: &mut impl BufRead) -> Frame {
    let mut length: Option<usize> = None;
    let mut bad = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.by_ref().take(MAX_HEADER).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return Frame::End,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            if length.is_some() || bad.is_some() {
                break;
            }
            continue;
        }
        match text.split_once(':') {
            Some((name, value)) if name.trim().eq_ignore_ascii_case("content-length") => match value.trim().parse::<usize>() {
                Ok(n) => length = Some(n),
                Err(_) => bad = Some(format!("a bad Content-Length: {}", value.trim())),
            },
            Some(_) => {}
            None => bad = Some(format!("a bad header line: {text}")),
        }
    }
    let Some(length) = length else {
        return Frame::Unreadable(bad.unwrap_or_else(|| "a message with no Content-Length".to_string()));
    };
    if length > MAX_BODY {
        let skipped = std::io::copy(&mut input.by_ref().take(u64::try_from(length).unwrap_or(u64::MAX)), &mut std::io::sink());
        return match skipped {
            Ok(n) if n == u64::try_from(length).unwrap_or(u64::MAX) => Frame::Unreadable(format!("a message of {length} bytes is too long")),
            Ok(_) | Err(_) => Frame::End,
        };
    }
    let mut body = vec![0; length];
    match input.read_exact(&mut body) {
        Ok(()) => Frame::Message(body),
        Err(_) => Frame::End,
    }
}

/// What the server checks together: one file, or a package by its directory.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    File(String),
    Package(PathBuf),
}

/// An open document.
struct Doc {
    path: Option<PathBuf>,
    text: String,
    version: Option<Json>,
    /// Whether it is MotL source, which the server checks.
    motl: bool,
}

/// An error, with the file it is in.
struct Located {
    uri: String,
    /// The file's text when it was checked.
    text: String,
    error: CompileError,
}

/// A checked program, kept for hover and definition.
struct Analysis {
    program: Program,
    /// A package's directory.
    root: Option<PathBuf>,
    /// Each module's text as checked.
    texts: Vec<String>,
}

#[derive(Default)]
struct UnitState {
    dirty: bool,
    error: Option<Located>,
    analysis: Option<Analysis>,
    /// The documents it last published errors on.
    published: BTreeSet<String>,
}

struct Server<W: Write> {
    out: W,
    docs: BTreeMap<String, Doc>,
    units: BTreeMap<Unit, UnitState>,
    initialized: bool,
    shut_down: bool,
}

/// A request's failure: its error code and message.
type Failed = (i64, String);

fn invalid(what: &str) -> Failed {
    (INVALID_PARAMS, format!("the params need {what}"))
}

/// The package a source file is in: the nearest directory above it with a
/// `motl.toml`, when the file is in its `src`.
fn package_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|dir| path.starts_with(dir.join("src")) && dir.join("motl.toml").is_file())
        .map(Path::to_path_buf)
}

fn read_text(path: &Path) -> String {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// The protocol's range from `start` for `width` columns.
fn range(text: &str, start: Pos, width: u32) -> Json {
    let end = Pos { line: start.line, col: start.col.saturating_add(width) };
    range_between(text, start, end)
}

fn range_between(text: &str, start: Pos, end: Pos) -> Json {
    let point = |(line, character): (u64, u64)| Json::obj(vec![("line", Json::num(line)), ("character", Json::num(character))]);
    Json::obj(vec![("start", point(text::to_lsp(text, start))), ("end", point(text::to_lsp(text, end)))])
}

/// The diagnostic for an error: its message, then its help.
fn diagnostic(located: &Located) -> Json {
    let e = &located.error;
    let width = text::error_width(&located.text, e.pos);
    let message = if e.help.is_empty() { e.message.clone() } else { format!("{}\n{}", e.message, e.help) };
    Json::obj(vec![
        ("range", range(&located.text, e.pos, width)),
        ("severity", Json::num(1)),
        ("code", Json::str(&e.code)),
        ("source", Json::str("motlc")),
        ("message", Json::str(&message)),
    ])
}

/// A position in a request's params: the document and its (line, character).
fn position(params: &Json) -> Result<(String, u64, u64), Failed> {
    let uri = params.at(&["textDocument", "uri"]).and_then(Json::as_str).ok_or_else(|| invalid("textDocument.uri"))?;
    let line = params.at(&["position", "line"]).and_then(Json::as_u64).ok_or_else(|| invalid("position.line"))?;
    let character = params.at(&["position", "character"]).and_then(Json::as_u64).ok_or_else(|| invalid("position.character"))?;
    Ok((uri.to_string(), line, character))
}

impl<W: Write> Server<W> {
    fn new(out: W) -> Self {
        Server { out, docs: BTreeMap::new(), units: BTreeMap::new(), initialized: false, shut_down: false }
    }

    fn send(&mut self, message: &Json) {
        let body = message.to_string();
        // a client that has gone away: the input ends next
        let _ = write!(self.out, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = self.out.flush();
    }

    fn error(&mut self, id: Json, code: i64, message: &str) {
        let error = Json::obj(vec![("code", Json::int(code)), ("message", Json::str(message))]);
        self.send(&Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", id), ("error", error)]));
    }

    fn notify(&mut self, method: &str, params: Json) {
        self.send(&Json::obj(vec![("jsonrpc", Json::str("2.0")), ("method", Json::str(method)), ("params", params)]));
    }

    /// Handles one message. Returns the exit status once the client says `exit`.
    fn message(&mut self, body: &[u8]) -> Option<u8> {
        let Ok(text) = std::str::from_utf8(body) else {
            self.error(Json::Null, PARSE_ERROR, "the message is not UTF-8");
            return None;
        };
        let message = match json::parse(text) {
            Ok(message) => message,
            Err(why) => {
                self.error(Json::Null, PARSE_ERROR, &why);
                return None;
            }
        };
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Json::as_str).map(str::to_string);
        let params = message.get("params").cloned().unwrap_or(Json::Null);
        let rpc = message.get("jsonrpc").and_then(Json::as_str) == Some("2.0");
        match (method, id) {
            (Some(method), None) if rpc => {
                if method == "exit" {
                    return Some(u8::from(!self.shut_down));
                }
                // a bug while handling a notification loses only that notification
                let _ = catch_unwind(AssertUnwindSafe(|| self.notification(&method, &params)));
            }
            (Some(method), Some(id)) if rpc && matches!(id, Json::Number(_) | Json::String(_)) => {
                let answer = catch_unwind(AssertUnwindSafe(|| self.request(&method, &params)));
                let reply = match answer {
                    Ok(Ok(result)) => Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", id), ("result", result)]),
                    Ok(Err((code, why))) => {
                        let error = Json::obj(vec![("code", Json::int(code)), ("message", Json::str(&why))]);
                        Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", id), ("error", error)])
                    }
                    Err(_) => {
                        let error = Json::obj(vec![
                            ("code", Json::int(INTERNAL_ERROR)),
                            ("message", Json::str(&format!("motlc failed while answering {method}: a compiler bug"))),
                        ]);
                        Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", id), ("error", error)])
                    }
                };
                self.send(&reply);
            }
            // a response to a request: the server sends none
            (None, Some(_)) if rpc && (message.get("result").is_some() || message.get("error").is_some()) => {}
            (Some(_) | None, id) => {
                let id = id.filter(|id| matches!(id, Json::Number(_) | Json::String(_))).unwrap_or(Json::Null);
                self.error(id, INVALID_REQUEST, "not a JSON-RPC 2.0 request or notification");
            }
        }
        None
    }

    fn request(&mut self, method: &str, params: &Json) -> Result<Json, Failed> {
        if self.shut_down {
            return Err((INVALID_REQUEST, "the server has shut down".to_string()));
        }
        if !self.initialized && method != "initialize" {
            return Err((SERVER_NOT_INITIALIZED, "the server is not initialized yet".to_string()));
        }
        self.analyze_dirty();
        match method {
            "initialize" => {
                if self.initialized {
                    return Err((INVALID_REQUEST, "the server is already initialized".to_string()));
                }
                self.initialized = true;
                Ok(capabilities())
            }
            "shutdown" => {
                self.shut_down = true;
                Ok(Json::Null)
            }
            "textDocument/hover" => self.hover(params),
            "textDocument/definition" => self.definition(params),
            "textDocument/formatting" => self.formatting(params),
            "textDocument/codeAction" => self.code_action(params),
            _ => Err((METHOD_NOT_FOUND, format!("no method {method}"))),
        }
    }

    fn notification(&mut self, method: &str, params: &Json) {
        if !self.initialized || self.shut_down {
            return;
        }
        let uri = params.at(&["textDocument", "uri"]).and_then(Json::as_str).map(str::to_string);
        let version = params.at(&["textDocument", "version"]).filter(|v| matches!(v, Json::Number(_))).cloned();
        match (method, uri) {
            ("textDocument/didOpen", Some(uri)) => {
                let Some(text) = params.at(&["textDocument", "text"]).and_then(Json::as_str) else { return };
                let language = params.at(&["textDocument", "languageId"]).and_then(Json::as_str).unwrap_or_default();
                let path = text::uri_path(&uri);
                let motl = language == "motl" || uri.ends_with(".motl");
                self.docs.insert(uri.clone(), Doc { path, text: text.to_string(), version, motl });
                self.changed(&uri);
            }
            ("textDocument/didChange", Some(uri)) => {
                let Some(changes) = params.get("contentChanges").and_then(Json::as_array) else { return };
                let Some(doc) = self.docs.get_mut(&uri) else { return };
                for change in changes {
                    let Some(new) = change.get("text").and_then(Json::as_str) else { continue };
                    let place = |key: &str| {
                        let line = change.at(&["range", key, "line"]).and_then(Json::as_u64)?;
                        let character = change.at(&["range", key, "character"]).and_then(Json::as_u64)?;
                        Some(text::offset(&doc.text, line, character))
                    };
                    doc.text = match (place("start"), place("end")) {
                        (Some(a), Some(b)) => {
                            let (a, b) = (a.min(b), a.max(b));
                            format!("{}{new}{}", doc.text.get(..a).unwrap_or_default(), doc.text.get(b..).unwrap_or_default())
                        }
                        (Some(_) | None, _) => new.to_string(),
                    };
                }
                doc.version = version;
                self.changed(&uri);
            }
            ("textDocument/didSave", Some(uri)) => {
                if let (Some(doc), Some(text)) = (self.docs.get_mut(&uri), params.get("text").and_then(Json::as_str)) {
                    doc.text = text.to_string();
                }
                self.changed(&uri);
            }
            ("textDocument/didClose", Some(uri)) => {
                let unit = self.unit_of(&uri);
                let path = self.docs.remove(&uri).and_then(|d| d.path);
                // a package checks what is on disk again; a lone file is gone
                if let Some(unit) = unit {
                    let open = self.docs.keys().any(|u| self.unit_of(u).as_ref() == Some(&unit));
                    if open {
                        self.mark(&unit);
                    } else if let Some(state) = self.units.remove(&unit) {
                        for uri in state.published {
                            self.publish_on(&uri, Vec::new());
                        }
                    }
                }
                if let Some(path) = path {
                    self.mark_packages_under(&path);
                }
                self.publish_on(&uri, Vec::new());
            }
            ("workspace/didChangeWatchedFiles", _) => {
                for state in self.units.values_mut() {
                    state.dirty = true;
                }
            }
            _ => {}
        }
    }

    /// The unit a document is checked in, if it is MotL source.
    fn unit_of(&self, uri: &str) -> Option<Unit> {
        let doc = self.docs.get(uri).filter(|d| d.motl)?;
        match doc.path.as_deref().and_then(package_of) {
            Some(dir) => Some(Unit::Package(dir)),
            None => Some(Unit::File(uri.to_string())),
        }
    }

    fn mark(&mut self, unit: &Unit) {
        self.units.entry(unit.clone()).or_default().dirty = true;
    }

    /// Marks the packages that a changed file may belong to: its
    /// `motl.toml`, its glossary, or one of its sources.
    fn mark_packages_under(&mut self, path: &Path) {
        for (unit, state) in &mut self.units {
            if let Unit::Package(dir) = unit {
                if path.starts_with(dir) {
                    state.dirty = true;
                }
            }
        }
    }

    fn changed(&mut self, uri: &str) {
        if let Some(unit) = self.unit_of(uri) {
            self.mark(&unit);
        }
        if let Some(path) = self.docs.get(uri).and_then(|d| d.path.clone()) {
            self.mark_packages_under(&path);
        }
    }

    fn analyze_dirty(&mut self) {
        let dirty: Vec<Unit> = self.units.iter().filter(|(_, s)| s.dirty).map(|(u, _)| u.clone()).collect();
        for unit in dirty {
            let _ = catch_unwind(AssertUnwindSafe(|| self.analyze(&unit)));
            if let Some(state) = self.units.get_mut(&unit) {
                state.dirty = false;
            }
            self.publish(&unit);
        }
    }

    /// The URI of a file: the open document's, or one made from its path.
    fn uri_of(&self, path: &Path) -> String {
        let path = &tidy(path);
        self.docs.iter().find(|(_, d)| d.path.as_deref() == Some(path)).map_or_else(|| text::path_uri(path), |(u, _)| u.clone())
    }

    /// A file's text: the open document's, or what is on disk.
    fn text_of(&self, path: &Path) -> String {
        self.docs.values().find(|d| d.path.as_deref() == Some(path)).map_or_else(|| read_text(path), |d| d.text.clone())
    }

    /// Checks a unit, keeping its error and its program.
    fn analyze(&mut self, unit: &Unit) {
        let (error, analysis) = match unit {
            Unit::File(uri) => {
                let Some(doc) = self.docs.get(uri) else { return };
                crate::words::reset();
                crate::words::single_file();
                let line_path = doc.path.as_ref().map_or_else(|| uri.clone(), |p| p.to_string_lossy().into_owned());
                let parsed = crate::package::module(doc.text.as_bytes(), "main".to_string(), None, line_path, crate::ast::Ids::default());
                let located = |error| Located { uri: uri.clone(), text: doc.text.clone(), error };
                match parsed {
                    Err(e) => (Some(located(e)), None),
                    Ok(module) => {
                        let (program, checked) = crate::check::check_keeping(vec![module], true, true, false);
                        let analysis = Analysis { program, root: None, texts: vec![doc.text.clone()] };
                        (checked.err().map(located), Some(analysis))
                    }
                }
            }
            Unit::Package(dir) => {
                let overlay: crate::package::Overlay = self
                    .docs
                    .values()
                    .filter_map(|d| d.path.as_ref().filter(|p| p.starts_with(dir)).map(|p| (p.clone(), d.text.clone().into_bytes())))
                    .collect();
                crate::words::reset();
                let located = |e: CompileError| {
                    let path = tidy(&dir.join(e.path.as_deref().unwrap_or("motl.toml")));
                    Located { uri: self.uri_of(&path), text: self.text_of(&path), error: e }
                };
                match crate::package::load_overlaid(&dir.to_string_lossy(), false, &overlay) {
                    Err(e) => (Some(located(e)), None),
                    Ok((cfg, modules)) => {
                        let texts =
                            modules.iter().map(|md| self.text_of(&tidy(&dir.join(md.file.as_deref().unwrap_or_default())))).collect();
                        let (program, checked) = crate::check::check_keeping(modules, false, cfg.program, false);
                        let analysis = Analysis { program, root: Some(dir.clone()), texts };
                        (checked.err().map(located), Some(analysis))
                    }
                }
            }
        };
        let state = self.units.entry(unit.clone()).or_default();
        state.error = error;
        if analysis.is_some() {
            state.analysis = analysis;
        }
    }

    fn publish_on(&mut self, uri: &str, diagnostics: Vec<Json>) {
        let mut params = vec![("uri", Json::str(uri))];
        if let Some(version) = self.docs.get(uri).and_then(|d| d.version.clone()) {
            params.push(("version", version));
        }
        params.push(("diagnostics", Json::Array(diagnostics)));
        self.notify("textDocument/publishDiagnostics", Json::obj(params));
    }

    /// Publishes a unit's error, and clears the errors it published before.
    fn publish(&mut self, unit: &Unit) {
        let Some(state) = self.units.get(unit) else { return };
        let mut now: BTreeMap<String, Vec<Json>> = BTreeMap::new();
        for uri in self.docs.keys() {
            if self.unit_of(uri).as_ref() == Some(unit) {
                now.insert(uri.clone(), Vec::new());
            }
        }
        if let Some(located) = &state.error {
            now.entry(located.uri.clone()).or_default().push(diagnostic(located));
        }
        for uri in &state.published {
            now.entry(uri.clone()).or_default();
        }
        let published = now.iter().filter(|(_, d)| !d.is_empty()).map(|(u, _)| u.clone()).collect();
        if let Some(state) = self.units.get_mut(unit) {
            state.published = published;
        }
        for (uri, diagnostics) in now {
            self.publish_on(&uri, diagnostics);
        }
    }

    /// The checked program a document is in, its module, and the text,
    /// when the document's text is what was checked.
    fn module_of(&self, uri: &str) -> Option<(&Analysis, usize, &str)> {
        let doc = self.docs.get(uri)?;
        let analysis = self.units.get(&self.unit_of(uri)?)?.analysis.as_ref()?;
        let m = match &analysis.root {
            None => 0,
            Some(dir) => {
                let path = doc.path.as_deref()?;
                analysis.program.modules.iter().position(|md| md.file.as_deref().is_some_and(|f| dir.join(f) == path))?
            }
        };
        let text = analysis.texts.get(m)?;
        (*text == doc.text).then_some((analysis, m, text.as_str()))
    }

    /// The URI and text of module `m` of a checked program.
    fn module_file(&self, analysis: &Analysis, m: usize, uri: &str) -> Option<(String, String)> {
        let text = analysis.texts.get(m)?.clone();
        match &analysis.root {
            None => Some((uri.to_string(), text)),
            Some(dir) => {
                let file = analysis.program.modules.get(m)?.file.as_deref()?;
                Some((self.uri_of(&dir.join(file)), text))
            }
        }
    }

    fn hover(&self, params: &Json) -> Result<Json, Failed> {
        let (uri, line, character) = position(params)?;
        let Some((analysis, m, text)) = self.module_of(&uri) else { return Ok(Json::Null) };
        let Some(token) = text::name_at(text, text::from_lsp(text, line, character)) else { return Ok(Json::Null) };
        let Some(hit) = names::find(&analysis.program, m, token.pos) else { return Ok(Json::Null) };
        let Some(value) = hover::text(&analysis.program, m, &hit) else { return Ok(Json::Null) };
        let width = u32::try_from(hit.len).unwrap_or(u32::MAX);
        let contents = Json::obj(vec![("kind", Json::str("markdown")), ("value", Json::str(&value))]);
        Ok(Json::obj(vec![("contents", contents), ("range", range(text, hit.pos, width))]))
    }

    fn definition(&self, params: &Json) -> Result<Json, Failed> {
        let (uri, line, character) = position(params)?;
        let Some((analysis, m, text)) = self.module_of(&uri) else { return Ok(Json::Null) };
        let Some(token) = text::name_at(text, text::from_lsp(text, line, character)) else { return Ok(Json::Null) };
        let Some(hit) = names::find(&analysis.program, m, token.pos) else { return Ok(Json::Null) };
        let Some((dm, pos, len)) = names::declaration(&analysis.program, m, &hit.thing) else { return Ok(Json::Null) };
        let Some((target, target_text)) = self.module_file(analysis, dm, &uri) else { return Ok(Json::Null) };
        let width = u32::try_from(len).unwrap_or(u32::MAX);
        Ok(Json::obj(vec![("uri", Json::str(&target)), ("range", range(&target_text, pos, width))]))
    }

    fn formatting(&self, params: &Json) -> Result<Json, Failed> {
        let uri = params.at(&["textDocument", "uri"]).and_then(Json::as_str).ok_or_else(|| invalid("textDocument.uri"))?;
        let Some(doc) = self.docs.get(uri) else { return Ok(Json::Array(Vec::new())) };
        match crate::format::stored_form(&doc.text) {
            Some(stored) if doc.motl && stored != doc.text => {
                let (line, character) = text::end_of_text(&doc.text);
                let end = Json::obj(vec![("line", Json::num(line)), ("character", Json::num(character))]);
                let start = Json::obj(vec![("line", Json::num(0)), ("character", Json::num(0))]);
                let range = Json::obj(vec![("start", start), ("end", end)]);
                Ok(Json::Array(vec![Json::obj(vec![("range", range), ("newText", Json::str(&stored))])]))
            }
            Some(_) | None => Ok(Json::Array(Vec::new())),
        }
    }

    fn code_action(&self, params: &Json) -> Result<Json, Failed> {
        let uri = params.at(&["textDocument", "uri"]).and_then(Json::as_str).ok_or_else(|| invalid("textDocument.uri"))?;
        let first = params.at(&["range", "start", "line"]).and_then(Json::as_u64).ok_or_else(|| invalid("range.start.line"))?;
        let last = params.at(&["range", "end", "line"]).and_then(Json::as_u64).ok_or_else(|| invalid("range.end.line"))?;
        let only = params.at(&["context", "only"]).and_then(Json::as_array);
        let wanted = only.is_none_or(|kinds| kinds.iter().any(|k| k.as_str().is_some_and(|k| "quickfix".starts_with(k) && !k.is_empty())));
        let Some(doc) = self.docs.get(uri) else { return Ok(Json::Array(Vec::new())) };
        let Some(unit) = self.unit_of(uri) else { return Ok(Json::Array(Vec::new())) };
        let located = self.units.get(&unit).and_then(|s| s.error.as_ref()).filter(|l| l.uri == uri && l.text == doc.text);
        let Some(located) = located.filter(|_| wanted) else { return Ok(Json::Array(Vec::new())) };
        let line = u64::from(located.error.pos.line.saturating_sub(1));
        if line < first.min(last) || line > first.max(last) {
            return Ok(Json::Array(Vec::new()));
        }
        let actions = fixes::fixes(&doc.text, &located.error)
            .into_iter()
            .map(|fix| {
                let edits = fix
                    .edits
                    .iter()
                    .map(|e| Json::obj(vec![("range", range_between(&doc.text, e.start, e.end)), ("newText", Json::str(&e.text))]))
                    .collect();
                let changes = Json::Object(vec![(uri.to_string(), Json::Array(edits))]);
                Json::obj(vec![
                    ("title", Json::str(&fix.title)),
                    ("kind", Json::str("quickfix")),
                    ("diagnostics", Json::Array(vec![diagnostic(located)])),
                    ("isPreferred", Json::Bool(fix.preferred)),
                    ("edit", Json::obj(vec![("changes", changes)])),
                ])
            })
            .collect();
        Ok(Json::Array(actions))
    }
}

/// What the server offers, for `initialize`.
fn capabilities() -> Json {
    let sync = Json::obj(vec![
        ("openClose", Json::Bool(true)),
        ("change", Json::num(1)),
        ("save", Json::obj(vec![("includeText", Json::Bool(false))])),
    ]);
    let capabilities = Json::obj(vec![
        ("positionEncoding", Json::str("utf-16")),
        ("textDocumentSync", sync),
        ("hoverProvider", Json::Bool(true)),
        ("definitionProvider", Json::Bool(true)),
        ("documentFormattingProvider", Json::Bool(true)),
        ("codeActionProvider", Json::obj(vec![("codeActionKinds", Json::Array(vec![Json::str("quickfix")]))])),
    ]);
    let info = Json::obj(vec![("name", Json::str("motlc")), ("version", Json::str(env!("CARGO_PKG_VERSION")))]);
    Json::obj(vec![("capabilities", capabilities), ("serverInfo", info)])
}

/// `path` with each `name/..` taken out: a used package's file, named from
/// the first package (`pkg/../front/src/parser.motl`), as the editor names
/// it (SPEC.md section 12.4).
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        let back = part == std::path::Component::ParentDir
            && out.components().next_back().is_some_and(|c| matches!(c, std::path::Component::Normal(_)));
        if back {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: u64, method: &str, params: Json) -> String {
        Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", Json::num(id)), ("method", Json::str(method)), ("params", params)]).to_string()
    }

    fn notification(method: &str, params: Json) -> String {
        Json::obj(vec![("jsonrpc", Json::str("2.0")), ("method", Json::str(method)), ("params", params)]).to_string()
    }

    fn framed(bodies: &[String]) -> Vec<u8> {
        bodies.iter().flat_map(|b| format!("Content-Length: {}\r\n\r\n{b}", b.len()).into_bytes()).collect()
    }

    /// The messages a server sent.
    fn messages(mut out: &[u8]) -> Vec<Json> {
        let mut found = Vec::new();
        while !out.is_empty() {
            let Frame::Message(body) = read_frame(&mut out) else { panic!("a bad frame") };
            found.push(json::parse(std::str::from_utf8(&body).unwrap()).unwrap());
        }
        found
    }

    /// Runs a server on raw input: what it sent, and its exit status.
    fn serve_bytes(input: &[u8]) -> (Vec<Json>, u8) {
        let mut out = Vec::new();
        let status = serve(input, &mut out);
        (messages(&out), status)
    }

    /// Runs a server on messages, after `initialize`.
    fn session(bodies: &[String]) -> (Vec<Json>, u8) {
        let mut all = vec![request(0, "initialize", Json::obj(vec![("capabilities", Json::obj(vec![]))]))];
        all.push(notification("initialized", Json::obj(vec![])));
        all.extend(bodies.iter().cloned());
        serve_bytes(&framed(&all))
    }

    fn answer(sent: &[Json], id: u64) -> Json {
        sent.iter().find(|m| m.get("id") == Some(&Json::num(id))).cloned().unwrap_or_else(|| panic!("no answer {id}"))
    }

    fn error_code(sent: &[Json], id: Json) -> Option<String> {
        let m = sent.iter().find(|m| m.get("id") == Some(&id) && m.get("error").is_some())?;
        m.at(&["error", "code"]).map(Json::to_string)
    }

    fn open(uri: &str, text: &str) -> String {
        let doc = vec![("uri", Json::str(uri)), ("languageId", Json::str("motl")), ("version", Json::num(1)), ("text", Json::str(text))];
        notification("textDocument/didOpen", Json::obj(vec![("textDocument", Json::obj(doc))]))
    }

    fn change(uri: &str, version: u64, text: &str) -> String {
        let doc = Json::obj(vec![("uri", Json::str(uri)), ("version", Json::num(version))]);
        let changes = Json::Array(vec![Json::obj(vec![("text", Json::str(text))])]);
        notification("textDocument/didChange", Json::obj(vec![("textDocument", doc), ("contentChanges", changes)]))
    }

    /// Params for a position: the `nth` place `needle` starts, plus `skip` characters.
    fn place(uri: &str, text: &str, needle: &str, nth: usize, skip: u64) -> Json {
        let at = text.match_indices(needle).nth(nth).map(|(i, _)| i).unwrap();
        let before = text.get(..at).unwrap();
        let line = before.matches('\n').count();
        let character = before.len() - before.rfind('\n').map_or(0, |i| i + 1);
        Json::obj(vec![
            ("textDocument", Json::obj(vec![("uri", Json::str(uri))])),
            ("position", Json::obj(vec![("line", Json::num(line as u64)), ("character", Json::num(character as u64 + skip))])),
        ])
    }

    fn diagnostics_for(sent: &[Json], uri: &str) -> Vec<Json> {
        let published: Vec<&Json> = sent
            .iter()
            .filter(|m| m.get("method").and_then(Json::as_str) == Some("textDocument/publishDiagnostics"))
            .filter(|m| m.at(&["params", "uri"]).and_then(Json::as_str) == Some(uri))
            .collect();
        published.last().and_then(|m| m.at(&["params", "diagnostics"])).and_then(Json::as_array).unwrap_or_else(|| panic!("nothing for {uri}")).to_vec()
    }

    fn range_of(j: &Json) -> (u64, u64, u64, u64) {
        let n = |keys: &[&str]| j.at(keys).and_then(Json::as_u64).unwrap();
        (n(&["range", "start", "line"]), n(&["range", "start", "character"]), n(&["range", "end", "line"]), n(&["range", "end", "character"]))
    }

    const URI: &str = "file:///nowhere/sample.motl";

    const SAMPLE: &str = "\
struct point
 east: i64
 north: i64
end struct

choice color
 red
 green
end choice

constant limit: u32 = 100;

function shift takes edit place: point, view amount: i64
 set place.east to add(place.east, amount);
end function

function main
 mutable spot: point = make point(east: 1, north: 2);
 shift(edit place: spot, amount: 3);
 for index in 0 until 3 do
  print_u64(value: index);
 end for
 let shade: color = color.green;
 let count: i64 = 7;
 print_i64(value: remainder(count, 2));
 print_bool(value: less(spot.east, spot.north));
 print_u64(value: limit);
 match shade
  when color.red then
   print(text: \"red\");
  when color.green then
   print(text: \"green\");
 end match
end function
";

    #[test]
    fn starts_answers_and_exits() {
        let (sent, status) = session(&[request(1, "shutdown", Json::Null), notification("exit", Json::Null)]);
        assert_eq!(status, 0);
        let init = answer(&sent, 0);
        let caps = init.at(&["result", "capabilities"]).unwrap();
        assert_eq!(caps.get("positionEncoding"), Some(&Json::str("utf-16")));
        assert_eq!(caps.at(&["textDocumentSync", "change"]), Some(&Json::num(1)));
        for key in ["hoverProvider", "definitionProvider", "documentFormattingProvider"] {
            assert_eq!(caps.get(key), Some(&Json::Bool(true)), "{key}");
        }
        assert_eq!(answer(&sent, 1).get("result"), Some(&Json::Null));
        let (_, status) = session(&[notification("exit", Json::Null)]);
        assert_eq!(status, 1, "exit without shutdown");
        let (_, status) = session(&[]);
        assert_eq!(status, 1, "the input ends");
    }

    #[test]
    fn answers_bad_messages_with_errors() {
        let before = framed(&[request(1, "textDocument/hover", Json::Null)]);
        let (sent, _) = serve_bytes(&before);
        assert_eq!(error_code(&sent, Json::num(1)).as_deref(), Some("-32002"), "before initialize");
        let (sent, status) = session(&[
            "{\"jsonrpc\": \"2.0\", \"id\": 2, \"method\": ".to_string(),
            "[1, 2]".to_string(),
            "{\"id\": 3, \"method\": \"shutdown\"}".to_string(),
            request(4, "workspace/symbol", Json::obj(vec![])),
            notification("$/somethingNew", Json::obj(vec![])),
            request(5, "textDocument/hover", Json::obj(vec![])),
            "{\"jsonrpc\": \"2.0\", \"id\": 99, \"result\": null}".to_string(),
            "{\"jsonrpc\": \"2.0\", \"id\": [1], \"method\": \"shutdown\"}".to_string(),
            request(6, "shutdown", Json::Null),
            request(7, "textDocument/hover", Json::obj(vec![])),
            notification("exit", Json::Null),
        ]);
        assert_eq!(status, 0);
        let nulls: Vec<String> = sent.iter().filter(|m| m.get("id") == Some(&Json::Null)).filter_map(|m| m.at(&["error", "code"])).map(Json::to_string).collect();
        assert_eq!(nulls, ["-32700", "-32600", "-32600"], "bad JSON, a batch, a bad id");
        assert_eq!(error_code(&sent, Json::num(3)).as_deref(), Some("-32600"), "no jsonrpc");
        assert_eq!(error_code(&sent, Json::num(4)).as_deref(), Some("-32601"));
        assert_eq!(error_code(&sent, Json::num(5)).as_deref(), Some("-32602"));
        assert_eq!(error_code(&sent, Json::num(7)).as_deref(), Some("-32600"), "after shutdown");
        assert!(sent.iter().all(|m| m.get("id") != Some(&Json::num(99))));
        assert_eq!(sent.len(), 1 + 4 + 4, "nothing for notifications");
    }

    #[test]
    fn survives_bad_frames() {
        let mut input = framed(&[request(0, "initialize", Json::obj(vec![]))]);
        input.extend(b"Content-Length: lots\r\n\r\n");
        input.extend(b"no colon here\r\n\r\n");
        input.extend(b"Content-Length: 4\r\n\r\n\xff\xfe\xfd\xfc");
        input.extend(framed(&[request(1, "shutdown", Json::Null), notification("exit", Json::Null)]));
        let (sent, status) = serve_bytes(&input);
        assert_eq!(status, 0);
        assert_eq!(error_code(&sent, Json::Null).as_deref(), Some("-32600"));
        assert!(sent.iter().any(|m| m.at(&["error", "code"]) == Some(&Json::int(PARSE_ERROR))), "not UTF-8");
        assert!(answer(&sent, 1).get("result").is_some());
        let (_, status) = serve_bytes(b"Content-Length: 100\r\n\r\n{\"short\"");
        assert_eq!(status, 1, "the input ends inside a message");
        let (sent, _) = serve_bytes(format!("Content-Length: {}\r\n\r\n", MAX_BODY + 1).as_bytes());
        assert!(sent.is_empty(), "the input ends inside a long message");
    }

    #[test]
    fn publishes_the_error_as_you_type() {
        let broken = SAMPLE.replace("let count: i64 = 7;", "let count: i64 = 7 + 1;");
        let (sent, _) = session(&[open(URI, &broken)]);
        let found = diagnostics_for(&sent, URI);
        assert_eq!(found.len(), 1);
        let d = &found[0];
        assert_eq!(d.get("code"), Some(&Json::str("ascii_operator")));
        assert_eq!(d.get("source"), Some(&Json::str("motlc")));
        let message = d.get("message").and_then(Json::as_str).unwrap();
        assert!(message.contains("add(") && message.contains('\n'), "the message, then the help: {message}");
        let line = u64::try_from(SAMPLE.lines().position(|l| l.contains("let count")).unwrap()).unwrap();
        assert_eq!(range_of(d), (line, 20, line, 21));
        let (sent, _) = session(&[open(URI, &broken), change(URI, 2, SAMPLE)]);
        assert!(diagnostics_for(&sent, URI).is_empty(), "fixed");
        let last = sent.iter().rev().find(|m| m.get("method").is_some()).unwrap();
        assert_eq!(last.at(&["params", "version"]), Some(&Json::num(2)));
    }

    #[test]
    fn ranges_count_utf16_units() {
        let text = "function main\n // \u{1f600} x\nend function\n";
        let (sent, _) = session(&[open(URI, text)]);
        let found = diagnostics_for(&sent, URI);
        assert_eq!(found[0].get("code"), Some(&Json::str("illegal_character")));
        assert_eq!(range_of(&found[0]), (1, 4, 1, 6), "one character, two UTF-16 units");
    }

    fn hover_text(sent: &[Json], id: u64) -> String {
        answer(sent, id).at(&["result", "contents", "value"]).and_then(Json::as_str).unwrap_or_default().to_string()
    }

    #[test]
    fn hover_says_what_a_name_is() {
        let asks = [
            ("place.east", 1, 0, "edit place: point", "Parameter of `shift`"),
            ("spot", 1, 0, "mutable spot: point", "Local"),
            ("index", 1, 0, "index: u64", "`for` loop"),
            ("shade", 1, 0, "let shade: color", "Local"),
            ("east", 1, 0, "east: i64", "Field of `point`"),
            ("green", 1, 0, "color.green", "Variant 1"),
            ("limit", 1, 0, "constant limit: u32 = 100", "Constant"),
            ("shift(", 0, 0, "shift takes edit place: point, view amount: i64", "Function"),
            ("point", 2, 0, "struct point\n east: i64\n north: i64\nend struct", "Struct"),
            ("color", 3, 0, "choice color\n red\n green\nend choice", "Choice"),
            ("i64", 0, 0, "i64", "-9223372036854775808 to 9223372036854775807"),
            ("print_u64", 0, 0, "print_u64 takes view value: u64", "Built-in"),
            ("remainder", 0, 0, "count % 2", "the sign of the dividend, `count`"),
            ("less", 0, 0, "spot.east < spot.north", "`less` on `i64`"),
            ("add", 0, 2, "place.east + amount", "`add` on `i64`"),
            ("amount: 3", 0, 0, "view amount: i64", "Parameter of `shift`"),
        ];
        let mut bodies = vec![open(URI, SAMPLE)];
        for (k, (needle, nth, skip, _, _)) in asks.iter().enumerate() {
            bodies.push(request(k as u64 + 1, "textDocument/hover", place(URI, SAMPLE, needle, *nth, *skip)));
        }
        let (sent, _) = session(&bodies);
        for (k, (needle, _, _, code, note)) in asks.iter().enumerate() {
            let text = hover_text(&sent, k as u64 + 1);
            assert!(text.contains(&format!("```motl\n{code}\n```")), "{needle}: {text}");
            assert!(text.contains(note), "{needle}: {text}");
        }
        let hover = answer(&sent, 1);
        let line = u64::try_from(SAMPLE.lines().position(|l| l.contains("set place.east")).unwrap()).unwrap();
        assert_eq!(range_of(hover.get("result").unwrap()), (line, 23, line, 28), "the name's range");
    }

    #[test]
    fn hover_on_nothing_is_null() {
        let (sent, _) = session(&[
            open(URI, SAMPLE),
            request(1, "textDocument/hover", place(URI, SAMPLE, "100", 0, 0)),
            request(2, "textDocument/hover", place(URI, SAMPLE, "end function", 0, 0)),
            request(3, "textDocument/hover", place("file:///not/open.motl", SAMPLE, "100", 0, 0)),
        ]);
        for id in 1..=3 {
            assert_eq!(answer(&sent, id).get("result"), Some(&Json::Null), "{id}");
        }
    }

    #[test]
    fn goes_to_definitions() {
        let asks = [
            ("place.east", 1, "place: point", 0),
            ("spot", 1, "spot: point", 0),
            ("index", 1, "index in", 0),
            ("east", 1, "east: i64", 0),
            ("green", 1, "green\n", 0),
            ("limit", 1, "limit: u32", 0),
            ("shift(", 0, "shift takes", 0),
            ("point", 2, "point\n east", 0),
            ("color", 3, "color\n red", 0),
            ("amount: 3", 0, "amount: i64", 0),
            ("north: 2", 0, "north: i64", 0),
        ];
        let mut bodies = vec![open(URI, SAMPLE)];
        for (k, (needle, nth, _, _)) in asks.iter().enumerate() {
            bodies.push(request(k as u64 + 1, "textDocument/definition", place(URI, SAMPLE, needle, *nth, 0)));
        }
        bodies.push(request(99, "textDocument/definition", place(URI, SAMPLE, "print_u64", 0, 0)));
        let (sent, _) = session(&bodies);
        for (k, (needle, _, target, nth)) in asks.iter().enumerate() {
            let found = answer(&sent, k as u64 + 1);
            let result = found.get("result").unwrap();
            assert_eq!(result.get("uri"), Some(&Json::str(URI)), "{needle}");
            let want = place(URI, SAMPLE, target, *nth, 0);
            let got = range_of(result);
            assert_eq!((got.0, got.1), (want.at(&["position", "line"]).unwrap().as_u64().unwrap(), want.at(&["position", "character"]).unwrap().as_u64().unwrap()), "{needle}");
        }
        assert_eq!(answer(&sent, 99).get("result"), Some(&Json::Null), "a built-in");
    }

    const CHOICES: &str = "\
choice sound
 kick with pitch: f64, gain: f32
 rest
end choice

function loudness takes view value: sound returns f32
 match value
  when sound.kick as beat then
   return beat.gain;
  when sound.rest then
   return 0.0;
 end match
end function

function main
 let first: sound = make sound.kick(pitch: 40.0, gain: 0.5);
 print_f32(value: loudness(value: first));
end function
";

    #[test]
    fn hover_and_definition_for_choices_with_data() {
        let hovers = [
            ("kick with", 0, 0, "sound.kick with pitch: f64, gain: f32", "Variant 0 of the choice `sound`"),
            ("gain: f32", 0, 0, "gain: f32", "Data of the variant `sound.kick`"),
            ("beat then", 0, 0, "beat: sound.kick", "The data of the variant this arm matches"),
            ("beat.gain", 0, 5, "gain: f32", "Data of the variant `sound.kick`"),
            ("gain: 0.5", 0, 0, "gain: f32", "Data of the variant `sound.kick`"),
            ("kick(", 0, 0, "sound.kick with pitch: f64, gain: f32", "Variant 0"),
            ("sound\n", 0, 0, "choice sound\n kick with pitch: f64, gain: f32\n rest\nend choice", "Choice"),
        ];
        let definitions = [("beat.gain", 0, "beat then"), ("beat.gain", 5, "gain: f32"), ("gain: 0.5", 0, "gain: f32"), ("kick as", 0, "kick with")];
        let mut bodies = vec![open(URI, CHOICES)];
        for (k, (needle, nth, skip, _, _)) in hovers.iter().enumerate() {
            bodies.push(request(k as u64 + 1, "textDocument/hover", place(URI, CHOICES, needle, *nth, *skip)));
        }
        for (k, (needle, skip, _)) in definitions.iter().enumerate() {
            bodies.push(request(k as u64 + 50, "textDocument/definition", place(URI, CHOICES, needle, 0, *skip)));
        }
        let (sent, _) = session(&bodies);
        for (k, (needle, _, _, code, note)) in hovers.iter().enumerate() {
            let text = hover_text(&sent, k as u64 + 1);
            assert!(text.contains(&format!("```motl\n{code}\n```")), "{needle}: {text}");
            assert!(text.contains(note), "{needle}: {text}");
        }
        for (k, (needle, _, target)) in definitions.iter().enumerate() {
            let found = answer(&sent, k as u64 + 50);
            let got = range_of(found.get("result").unwrap());
            let want = place(URI, CHOICES, target, 0, 0);
            let want = (want.at(&["position", "line"]).unwrap().as_u64().unwrap(), want.at(&["position", "character"]).unwrap().as_u64().unwrap());
            assert_eq!((got.0, got.1), want, "{needle}");
        }
    }

    #[test]
    fn goes_to_the_handler_of_failure() {
        let text = "\
choice count_error
 empty
end choice

function check takes view count: i64 fails count_error
 if equal(count, 0) then
  fail count_error.empty;
 end if
end function

function main
 check(count: 1) otherwise
  match failure
   when count_error.empty then
    print(text: \"empty\");
  end match
 end otherwise
end function
";
        let (sent, _) = session(&[
            open(URI, text),
            request(1, "textDocument/definition", place(URI, text, "failure", 0, 0)),
            request(2, "textDocument/hover", place(URI, text, "failure", 0, 0)),
        ]);
        let found = answer(&sent, 1);
        let (line, character, _, end) = range_of(found.get("result").unwrap());
        assert_eq!((line, character, end), (11, 17, 26), "the `otherwise`");
        let shown = hover_text(&sent, 2);
        assert!(shown.contains("failure: count_error"), "{shown}");

        // an error before `main`: the checker never reaches it
        let unreached = text.replace("  fail count_error.empty;\n end if\n", "  fail count_error.empty;\n end if\n print_i64(value: missing);\n");
        let (sent, _) = session(&[
            open(URI, &unreached),
            request(1, "textDocument/hover", place(URI, &unreached, "failure", 0, 0)),
            request(2, "textDocument/definition", place(URI, &unreached, "failure", 0, 0)),
        ]);
        assert_eq!(diagnostics_for(&sent, URI)[0].get("code"), Some(&Json::str("unknown_name")));
        let shown = hover_text(&sent, 1);
        assert!(shown.contains("failure: count_error"), "{shown}");
        assert!(answer(&sent, 2).get("result").is_some_and(|r| r.get("uri").is_some()));
    }

    #[test]
    fn formats_to_the_stored_form() {
        let messy = "function main\n    let count: i64 = 1;\n print_i64(value:count);\nend function\n";
        let stored = crate::format::stored_form(messy).unwrap();
        assert_ne!(stored, messy);
        let format = |uri: &str| Json::obj(vec![("textDocument", Json::obj(vec![("uri", Json::str(uri))])), ("options", Json::obj(vec![]))]);
        let (sent, _) = session(&[
            open(URI, messy),
            request(1, "textDocument/formatting", format(URI)),
            change(URI, 2, &stored),
            request(2, "textDocument/formatting", format(URI)),
            change(URI, 3, "function main\n let count: i64 = ;\nend function\n"),
            request(3, "textDocument/formatting", format(URI)),
        ]);
        let edits = answer(&sent, 1).get("result").and_then(Json::as_array).unwrap().to_vec();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].get("newText"), Some(&Json::str(&stored)));
        assert_eq!(range_of(&edits[0]), (0, 0, 4, 0), "the whole document");
        assert_eq!(answer(&sent, 2).get("result"), Some(&Json::Array(vec![])), "already stored");
        assert_eq!(answer(&sent, 3).get("result"), Some(&Json::Array(vec![])), "doesn't parse");
    }

    fn actions(uri: &str, line: u64, only: Option<&str>) -> Json {
        let point = Json::obj(vec![("line", Json::num(line)), ("character", Json::num(0))]);
        let mut context = vec![("diagnostics", Json::Array(vec![]))];
        if let Some(kind) = only {
            context.push(("only", Json::Array(vec![Json::str(kind)])));
        }
        Json::obj(vec![
            ("textDocument", Json::obj(vec![("uri", Json::str(uri))])),
            ("range", Json::obj(vec![("start", point.clone()), ("end", point)])),
            ("context", Json::obj(context)),
        ])
    }

    #[test]
    fn offers_fixes_for_the_error() {
        let broken = SAMPLE.replace("let count: i64 = 7;", "let count: i64 = 7 + 1;");
        let line = u64::try_from(SAMPLE.lines().position(|l| l.contains("let count")).unwrap()).unwrap();
        let (sent, _) = session(&[
            open(URI, &broken),
            request(1, "textDocument/codeAction", actions(URI, line, None)),
            request(2, "textDocument/codeAction", actions(URI, line - 1, None)),
            request(3, "textDocument/codeAction", actions(URI, line, Some("refactor"))),
            request(4, "textDocument/codeAction", actions(URI, line, Some("quickfix"))),
        ]);
        let found = answer(&sent, 1).get("result").and_then(Json::as_array).unwrap().to_vec();
        assert_eq!(found.len(), 1);
        let action = &found[0];
        assert_eq!(action.get("title"), Some(&Json::str("Write `add(7, 1)`")));
        assert_eq!(action.get("kind"), Some(&Json::str("quickfix")));
        assert_eq!(action.get("isPreferred"), Some(&Json::Bool(true)));
        let edits = action.at(&["edit", "changes", URI]).and_then(Json::as_array).unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].get("newText"), Some(&Json::str("add(7, 1)")));
        assert_eq!(range_of(&edits[0]), (line, 18, line, 23));
        assert_eq!(answer(&sent, 2).get("result"), Some(&Json::Array(vec![])), "another line");
        assert_eq!(answer(&sent, 3).get("result"), Some(&Json::Array(vec![])), "not a quick fix");
        assert_eq!(answer(&sent, 4).get("result").and_then(Json::as_array).map(<[Json]>::len), Some(1));
    }

    fn two_modules() -> (PathBuf, String, String) {
        let dir = std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/pkg/two_modules")).unwrap();
        let main = text::path_uri(&dir.join("src/main.motl"));
        let geometry = text::path_uri(&dir.join("src/geometry.motl"));
        (dir, main, geometry)
    }

    #[test]
    fn checks_a_package_with_its_unsaved_text() {
        let (dir, main, geometry) = two_modules();
        let main_text = std::fs::read_to_string(dir.join("src/main.motl")).unwrap();
        let geometry_text = std::fs::read_to_string(dir.join("src/geometry.motl")).unwrap();
        let (sent, _) = session(&[
            open(&main, &main_text),
            request(1, "textDocument/definition", place(&main, &main_text, "area", 0, 0)),
            request(2, "textDocument/hover", place(&main, &main_text, "area", 0, 0)),
            request(3, "textDocument/definition", place(&main, &main_text, "east", 0, 0)),
            request(4, "textDocument/definition", place(&main, &main_text, "geometry", 0, 0)),
        ]);
        assert!(diagnostics_for(&sent, &main).is_empty());
        let found = answer(&sent, 1);
        assert_eq!(found.at(&["result", "uri"]), Some(&Json::str(&geometry)));
        let line = geometry_text.lines().position(|l| l == "public function area").unwrap() as u64;
        assert_eq!(range_of(found.get("result").unwrap()), (line, 16, line, 20));
        assert!(hover_text(&sent, 2).contains("geometry.area takes view location: geometry.point returns i64"));
        assert_eq!(answer(&sent, 3).at(&["result", "uri"]), Some(&Json::str(&geometry)));
        assert_eq!(range_of(answer(&sent, 4).get("result").unwrap()), (0, 0, 0, 0), "the module's file");

        // an unsaved error in one file of the package, seen from another
        let broken = geometry_text.replace("multiply(left, right)", "multiply(left, wrong)");
        let (sent, _) = session(&[open(&main, &main_text), open(&geometry, &broken)]);
        let found = diagnostics_for(&sent, &geometry);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].get("code"), Some(&Json::str("unknown_name")));
        assert!(diagnostics_for(&sent, &main).is_empty());

        // a call to a function that isn't public
        let (sent, _) = session(&[open(&main, &main_text), change(&main, 2, &main_text.replace("geometry.area", "geometry.product"))]);
        let found = diagnostics_for(&sent, &main);
        assert_eq!(found[0].get("code"), Some(&Json::str("not_public")), "{found:?}");
    }

    #[test]
    fn publishes_an_error_in_a_closed_file_on_its_uri() {
        let dir = std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/pkg/error_in_module")).unwrap();
        let main = text::path_uri(&dir.join("src/main.motl"));
        let helpers = text::path_uri(&dir.join("src/helpers.motl"));
        let main_text = std::fs::read_to_string(dir.join("src/main.motl")).unwrap();
        let fixed = std::fs::read_to_string(dir.join("src/helpers.motl")).unwrap().replace("42", "\"42\"");
        let close = notification("textDocument/didClose", Json::obj(vec![("textDocument", Json::obj(vec![("uri", Json::str(&helpers))]))]));
        let (sent, _) = session(&[open(&main, &main_text)]);
        assert!(diagnostics_for(&sent, &main).is_empty());
        let found = diagnostics_for(&sent, &helpers);
        assert_eq!(found[0].get("code"), Some(&Json::str("type_mismatch")));
        assert_eq!(range_of(&found[0]), (1, 13, 1, 15));
        // its unsaved text fixes it; closing it brings back what is on disk
        let (sent, _) = session(&[open(&main, &main_text), open(&helpers, &fixed)]);
        assert!(diagnostics_for(&sent, &helpers).is_empty());
        let (sent, _) = session(&[open(&main, &main_text), open(&helpers, &fixed), close, request(1, "shutdown", Json::Null)]);
        assert_eq!(diagnostics_for(&sent, &helpers).len(), 1, "closed: the text on disk again");
    }
}
