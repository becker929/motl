//! The handle walk (SPEC.md section 11.3): every handle is consumed exactly
//! once on every path.

use std::collections::HashMap;

use crate::ast::*;
use crate::body::{Fx, LocalKind};
use crate::error::{CompileError, Pos, Result};
use crate::types::Type;

#[derive(Clone)]
struct Handle {
    name: String,
    /// Owned handles (`var`s and `sink` parameters) must be consumed.
    owned: bool,
    kind: &'static str,
    /// `None` while live; the position where it was consumed.
    consumed: Option<Pos>,
}

/// The handles in scope, in declaration order.
type State = Vec<Handle>;

struct Loop {
    /// Handles declared before the loop.
    outer: usize,
    start: State,
}

struct Walk<'a> {
    /// Handle variables by name: (owned, type name).
    handles: HashMap<String, (bool, &'static str)>,
    /// Slices taken from a region, by name, and structs holding one:
    /// the regions' variables (SPEC.md sections 5.4 and 9.6).
    slices: HashMap<String, Vec<String>>,
    /// The names in `slices` that are structs.
    holders: std::collections::HashSet<String>,
    /// The names in `slices` that are lists (SPEC.md section 9.11).
    lists: std::collections::HashSet<String>,
    loops: Vec<Loop>,
    _fx: &'a Fx<'a>,
}

fn close_text(name: &str, kind: &str) -> String {
    match kind {
        // the label is left out when the handle is named like the parameter (SPEC.md section 8.1)
        "file" => format!("`file_close({}) otherwise ...`", close_arg("handle", name)),
        "file_table" => format!("`file_table_close({}) otherwise ...`", close_arg("files", name)),
        "connection" => format!("`connection_close({}, linger_milliseconds: 1000) ...`", close_arg("peer", name)),
        "region" => format!("`region_release({});`", close_arg("memory", name)),
        "queue" => format!("`queue_release({});`", close_arg("messages", name)),
        "table" => format!("`table_release({});`", close_arg("entries", name)),
        "audio" => format!("`audio_close({}) otherwise ...`", close_arg("device", name)),
        "midi" => format!("`midi_close({});`", close_arg("input", name)),
        _ => format!("`listener_close({}) ...`", close_arg("server", name)),
    }
}

fn not_closed(h: &Handle, pos: Pos) -> CompileError {
    CompileError::new("handle_not_closed", pos, &[("name", &h.name), ("close", &close_text(&h.name, h.kind))])
}

/// The path an expression is, if it is one: what a slice argument or
/// field names.
fn view_root(e: &Expr) -> Option<&Path> {
    if let ExprKind::Path(p) = &e.kind {
        return Some(p);
    }
    None
}

fn same(a: &State, b: &State, upto: usize) -> Option<String> {
    a.iter().zip(b).take(upto).find(|(x, y)| x.consumed.is_some() != y.consumed.is_some()).map(|(x, _)| x.name.clone())
}

impl Walk<'_> {
    /// The key for a use of `name` after its region is gone: a slice's,
    /// or a struct's that holds one.
    fn slice_key(&self, name: &str) -> &'static str {
        if self.holders.contains(name) {
            "handle_used_after_close.holder"
        } else if self.lists.contains(name) {
            "handle_used_after_close.list"
        } else {
            "handle_used_after_close.slice"
        }
    }

    /// The innermost handle named `name`.
    fn find<'s>(state: &'s mut State, name: &str) -> Option<&'s mut Handle> {
        state.iter_mut().rev().find(|h| h.name == name)
    }

    /// Visits an expression's arguments: `sink` consumes, `edit` uses.
    fn expr(&self, e: &Expr, state: &mut State) -> Result<()> {
        match &e.kind {
            ExprKind::Call { callee, args, .. } if callee.parts.is_empty() && matches!(callee.root.as_str(), "and" | "or") => {
                // The second argument may not run (SPEC.md section 6), so it
                // must leave every handle as it found it.
                let mut parts = args.iter();
                if let Some(first) = parts.next() {
                    self.expr(&first.expr, state)?;
                }
                let before = state.clone();
                for a in parts {
                    self.expr(&a.expr, state)?;
                }
                if let Some(name) = same(&before, state, before.len()) {
                    return Err(CompileError::new(
                        "handle_maybe_closed.short_circuit",
                        callee.root_pos,
                        &[("name", &name), ("op", &callee.root)],
                    ));
                }
                Ok(())
            }
            ExprKind::Call { callee, args, .. } => {
                self.path(callee, state)?;
                let before = state.clone();
                for a in args {
                    if let (Mode::Sink | Mode::Edit, ExprKind::Path(p)) = (a.mode, &a.expr.kind) {
                        if p.parts.is_empty() && self.handles.contains_key(&p.root) {
                            if let Some(handle) = Self::find(state, &p.root) {
                                if let Some(at) = handle.consumed {
                                    let line = at.line.to_string();
                                    return Err(CompileError::new(
                                        "handle_used_after_close",
                                        p.root_pos,
                                        &[("name", &p.root), ("line", &line)],
                                    ));
                                }
                                if a.mode == Mode::Sink {
                                    handle.consumed = Some(p.root_pos);
                                }
                            }
                            continue;
                        }
                    }
                    self.expr(&a.expr, state)?;
                }
                // A region given up by this call takes its slices with it,
                // whichever argument comes first: the callee could release
                // it, then use them.
                for a in args {
                    let Some(root) = view_root(&a.expr) else { continue };
                    for region in self.slices.get(&root.root).into_iter().flatten() {
                        let now = state.iter().rev().find(|h| &h.name == region).and_then(|h| h.consumed);
                        let was = before.iter().rev().find(|h| &h.name == region).and_then(|h| h.consumed);
                        if let (Some(at), None) = (now, was) {
                            let line = at.line.to_string();
                            return Err(CompileError::new(
                                self.slice_key(&root.root),
                                root.root_pos,
                                &[("name", &root.root), ("region", region), ("line", &line)],
                            ));
                        }
                    }
                }
                Ok(())
            }
            ExprKind::Some(inner) => self.expr(inner, state),
            ExprKind::Convert { value, .. } => self.expr(value, state),
            ExprKind::Array(elems) => {
                for el in elems {
                    self.expr(el, state)?;
                }
                Ok(())
            }
            ExprKind::Path(p) => self.path(p, state),
            ExprKind::Struct { fields, .. } => {
                for (_, _, v) in fields {
                    self.expr(v, state)?;
                }
                Ok(())
            }
            ExprKind::Int(_) | ExprKind::Float | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None => Ok(()),
        }
    }

    fn path(&self, p: &Path, state: &mut State) -> Result<()> {
        // a slice from a region dies with it
        for region in self.slices.get(&p.root).into_iter().flatten() {
            if let Some(at) = Self::find(state, region).and_then(|h| h.consumed) {
                let line = at.line.to_string();
                return Err(CompileError::new(
                    self.slice_key(&p.root),
                    p.root_pos,
                    &[("name", &p.root), ("region", region), ("line", &line)],
                ));
            }
        }
        for part in &p.parts {
            match part {
                PathPart::Index { index, .. } => self.expr(index, state)?,
                PathPart::Slice { lo, hi, .. } => {
                    self.expr(lo, state)?;
                    self.expr(hi, state)?;
                }
                PathPart::Field { .. } => {}
            }
        }
        Ok(())
    }

    /// Walks a block; returns the state at its end, or `None` if it ends.
    fn block(&mut self, b: &Block, mut state: State) -> Result<Option<State>> {
        let depth = state.len();
        for s in &b.statements {
            match self.statement(s, state)? {
                Some(next) => state = next,
                None => return Ok(None),
            }
        }
        if let Some(h) = state.iter().skip(depth).find(|h| h.owned && h.consumed.is_none()) {
            return Err(not_closed(h, b.close));
        }
        state.truncate(depth);
        Ok(Some(state))
    }

    fn leave(&self, state: &State, from: usize, pos: Pos) -> Result<()> {
        if let Some(h) = state.iter().skip(from).find(|h| h.owned && h.consumed.is_none()) {
            return Err(not_closed(h, pos));
        }
        Ok(())
    }

    fn loop_check(&self, state: &State, pos: Pos) -> Result<()> {
        let Some(lp) = self.loops.last() else {
            // Only called inside a loop.
            return Err(CompileError::bug(pos));
        };
        if let Some(name) = same(state, &lp.start, lp.outer) {
            return Err(CompileError::new("handle_closed_in_loop", pos, &[("name", &name)]));
        }
        Ok(())
    }

    /// Merges branch results: they must agree on every handle from before.
    fn merge(&self, results: Vec<Option<State>>, upto: usize, pos: Pos) -> Result<Option<State>> {
        let mut live = results.into_iter().flatten();
        let Some(first) = live.next() else { return Ok(None) };
        for other in live {
            if let Some(name) = same(&first, &other, upto) {
                return Err(CompileError::new("handle_maybe_closed", pos, &[("name", &name)]));
            }
        }
        Ok(Some(first))
    }

    fn else_clause(&mut self, oc: &Option<ElseClause>, state: &State) -> Result<()> {
        if let Some(oc) = oc {
            self.block(&oc.block, state.clone())?;
        }
        Ok(())
    }

    fn statement(&mut self, s: &Statement, mut state: State) -> Result<Option<State>> {
        match &s.kind {
            StatementKind::Declare { name, init, otherwise, mutable, .. } => {
                self.expr(init, &mut state)?;
                self.else_clause(otherwise, &state)?;
                self.lists.remove(name);
                if let ExprKind::Call { callee, args, .. } = &init.kind {
                    // a list is its region's, as a slice taken from it is
                    // (SPEC.md section 9.11)
                    if callee.parts.is_empty() && matches!(callee.root.as_str(), "region_take" | "list_create") {
                        if let Some(ExprKind::Path(region)) = args.first().map(|a| &a.expr.kind) {
                            self.slices.insert(name.clone(), vec![region.root.clone()]);
                            if callee.root == "list_create" {
                                self.lists.insert(name.clone());
                            }
                        }
                    }
                }
                // a `let` slice of a region's slice is that region's too
                // (SPEC.md section 7.3)
                if let ExprKind::Path(viewed) = &init.kind {
                    if !*mutable {
                        if let Some(regions) = self.slices.get(&viewed.root).cloned() {
                            self.slices.insert(name.clone(), regions);
                        }
                    }
                }
                // a struct holding a region's slice is that region's too
                // (SPEC.md section 5.4)
                if let ExprKind::Struct { fields, .. } = &init.kind {
                    let mut regions: Vec<String> = Vec::new();
                    for (_, _, v) in fields {
                        let Some(root) = view_root(v) else { continue };
                        for region in self.slices.get(&root.root).into_iter().flatten() {
                            if !regions.contains(region) {
                                regions.push(region.clone());
                            }
                        }
                    }
                    if regions.is_empty() {
                        self.slices.remove(name);
                        self.holders.remove(name);
                    } else {
                        self.slices.insert(name.clone(), regions);
                        self.holders.insert(name.clone());
                    }
                }
                if *mutable {
                    if let Some(&(owned, kind)) = self.handles.get(name) {
                        state.push(Handle { name: name.clone(), owned, kind, consumed: None });
                    }
                }
                Ok(Some(state))
            }
            StatementKind::Assign { target, value, otherwise, .. } => {
                self.path(target, &mut state)?;
                self.expr(value, &mut state)?;
                self.else_clause(otherwise, &state)?;
                Ok(Some(state))
            }
            StatementKind::Discard { value, otherwise } => {
                self.expr(value, &mut state)?;
                self.else_clause(otherwise, &state)?;
                Ok(Some(state))
            }
            StatementKind::Call { call, otherwise } => {
                if otherwise.is_none() && crate::builtins::is_leaving_call(call) {
                    return Ok(None);
                }
                self.expr(call, &mut state)?;
                self.else_clause(otherwise, &state)?;
                Ok(Some(state))
            }
            // its calls, as call statements one after another (SPEC.md section 11.3)
            StatementKind::Together(calls) => {
                for c in &calls.statements {
                    if let StatementKind::Call { call, .. } = &c.kind {
                        self.expr(call, &mut state)?;
                    }
                }
                Ok(Some(state))
            }
            StatementKind::If { cond, then, otherwise } => {
                self.expr(cond, &mut state)?;
                let upto = state.len();
                let a = self.block(then, state.clone())?;
                let b = match otherwise {
                    None => Some(state.clone()),
                    Some(Else::Block(b)) => self.block(b, state.clone())?,
                    Some(Else::If(nested)) => self.statement(nested, state.clone())?,
                };
                self.merge(vec![a, b], upto, s.pos)
            }
            StatementKind::Match { value, arms, else_arm, .. } => {
                self.expr(value, &mut state)?;
                let upto = state.len();
                let mut results = Vec::new();
                for arm in arms {
                    results.push(self.block(&arm.block, state.clone())?);
                }
                if let Some((_, b)) = else_arm {
                    results.push(self.block(b, state.clone())?);
                }
                self.merge(results, upto, s.pos)
            }
            StatementKind::While { cond, body } => {
                self.expr(cond, &mut state)?;
                self.loop_body(body, state)
            }
            StatementKind::For { lo, hi, body, .. } => {
                self.expr(lo, &mut state)?;
                if let Some(hi) = hi {
                    self.expr(hi, &mut state)?;
                }
                self.loop_body(body, state)
            }
            StatementKind::Return { value, otherwise } => {
                if let Some(v) = value {
                    match &v.kind {
                        ExprKind::Path(p) if p.parts.is_empty() && self.handles.contains_key(&p.root) => {
                            if let Some(handle) = Self::find(&mut state, &p.root) {
                                if let Some(at) = handle.consumed {
                                    let line = at.line.to_string();
                                    return Err(CompileError::new(
                                        "handle_used_after_close",
                                        p.root_pos,
                                        &[("name", &p.root), ("line", &line)],
                                    ));
                                }
                                handle.consumed = Some(p.root_pos);
                            }
                        }
                        ExprKind::Int(_)
                        | ExprKind::Float
                        | ExprKind::Str(_)
                        | ExprKind::Bool(_)
                        | ExprKind::None
                        | ExprKind::Some(_)
                        | ExprKind::Convert { .. }
                        | ExprKind::Array(_)
                        | ExprKind::Path(_)
                        | ExprKind::Call { .. }
                        | ExprKind::Struct { .. } => self.expr(v, &mut state)?,
                    }
                }
                self.else_clause(otherwise, &state)?;
                self.leave(&state, 0, s.pos)?;
                Ok(None)
            }
            StatementKind::Fail(v) => {
                self.expr(v, &mut state)?;
                self.leave(&state, 0, s.pos)?;
                Ok(None)
            }
            StatementKind::Break | StatementKind::Continue => {
                if !self.loops.is_empty() {
                    self.loop_check(&state, s.pos)?;
                    let outer = self.loops.last().map_or(0, |l| l.outer);
                    self.leave(&state, outer, s.pos)?;
                }
                Ok(None)
            }
        }
    }

    fn loop_body(&mut self, body: &Block, state: State) -> Result<Option<State>> {
        self.loops.push(Loop { outer: state.len(), start: state.clone() });
        let r = self.block(body, state.clone());
        let end = match r {
            Ok(end) => end,
            Err(e) => {
                self.loops.pop();
                return Err(e);
            }
        };
        if let Some(end) = &end {
            let r = self.loop_check(end, body.close);
            if r.is_err() {
                self.loops.pop();
                return r.map(|_| None);
            }
        }
        self.loops.pop();
        Ok(Some(state))
    }
}

pub fn walk(fx: &Fx, body: &Block) -> Result<()> {
    let mut handles = HashMap::new();
    let mut state = State::new();
    for local in &fx.locals {
        let kind = if let Type::Handle(h) = &local.ty {
            h.name()
        } else if let Type::Queue(_) = &local.ty {
            "queue"
        } else if let Type::Table(_) = &local.ty {
            "table"
        } else {
            continue;
        };
        let owned = match local.kind {
            LocalKind::Var | LocalKind::Param(Mode::Sink) => true,
            LocalKind::Param(Mode::Edit) => false,
            LocalKind::Param(_) | LocalKind::Let | LocalKind::For | LocalKind::Binding | LocalKind::Arm => continue,
        };
        handles.insert(local.name.clone(), (owned, kind));
        if let LocalKind::Param(_) = local.kind {
            state.push(Handle { name: local.name.clone(), owned, kind, consumed: None });
        }
    }
    if handles.is_empty() {
        return Ok(());
    }
    let mut w = Walk { handles, slices: HashMap::new(), holders: std::collections::HashSet::new(), lists: std::collections::HashSet::new(), loops: Vec::new(), _fx: fx };
    // Parameters belong to the body's scope: the body's `}` checks them.
    let depth = 0;
    let mut st = state;
    for s in &body.statements {
        match w.statement(s, st)? {
            Some(next) => st = next,
            None => return Ok(()),
        }
    }
    if let Some(h) = st.iter().skip(depth).find(|h| h.owned && h.consumed.is_none()) {
        return Err(not_closed(h, body.close));
    }
    Ok(())
}

fn close_arg(label: &str, name: &str) -> String {
    if name == label { format!("sink {name}") } else { format!("sink {label}: {name}") }
}

#[cfg(test)]
mod tests {
    fn check(src: &str) -> String {
        match crate::compile_file(src.as_bytes(), "t.motl", false) {
            Ok(_) => "ok".to_string(),
            Err(e) => format!("{} {}:{}", e.code, e.pos.line, e.pos.col),
        }
    }

    const OPEN: &str = "constant path: array 5 of u8 = bytes_of(text: \"a.txt\");\n\nfunction main\n mutable document: file = file_open_read(path: path from 0 until 5) otherwise\n  return;\n end otherwise\n";

    #[test]
    fn a_handle_is_closed_once_on_every_path() {
        let closed = format!("{OPEN} file_close(sink handle: document) otherwise\n  return;\n end otherwise\nend function\n");
        assert_eq!(check(&closed), "ok");
        let open = format!("{OPEN} print(text: \"x\");\nend function\n");
        assert_eq!(check(&open), "handle_not_closed 8:1");
        let twice = format!(
            "{OPEN} file_close(sink handle: document) otherwise\n  return;\n end otherwise\n file_close(sink handle: document) otherwise\n  return;\n end otherwise\nend function\n"
        );
        assert_eq!(check(&twice), "handle_used_after_close 10:26");
    }

    #[test]
    fn branches_must_agree() {
        let maybe = format!(
            "{OPEN} if true then\n  file_close(sink handle: document) otherwise\n   return;\n  end otherwise\n end if\n file_close(sink handle: document) otherwise\n  return;\n end otherwise\nend function\n"
        );
        assert_eq!(check(&maybe), "handle_maybe_closed 7:2");
    }
}
