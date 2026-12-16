//! The built-ins (SPEC.md sections 6 and 9): one arm for each, by name.
//! The operations' arithmetic is in `ops.rs`; the OS calls are in
//! `system.rs`.

use std::fs::File;
use std::net::{TcpListener, TcpStream};

use std::rc::Rc;

use super::eval::{bug, fault, place_mut, trap, Eval, FileTable, Frame, Machine, Queue, Region, Resource, Stop, Table};
use super::float;
use super::ops;
use super::system;
use super::value::{byte_array, Value};
use crate::ast::{Arg, Expr, ExprKind, Mode, PathPart};
use crate::builtins::{builtin, Builtin};
use crate::error::Pos;
use crate::types::{IntK, Type};

/// A call of the built-in `name`: its value, or the error it failed with.
pub fn call<'p>(
    m: &mut Machine<'p>,
    f: &mut Frame<'p>,
    e: &'p Expr,
    name: &str,
    args: &'p [Arg],
) -> Eval<Result<Value, Value>> {
    let pos = e.pos;
    let value = match name {
        "and" | "or" => {
            let [left, right] = args else { return Err(bug(pos)) };
            let first = boolean(&m.expr(f, &left.expr)?, pos)?;
            // The second only when the first doesn't decide (SPEC.md section 6).
            if first == (name == "or") {
                Value::Bool(first)
            } else {
                Value::Bool(boolean(&m.expr(f, &right.expr)?, pos)?)
            }
        }
        "not" => {
            let [value] = args else { return Err(bug(pos)) };
            Value::Bool(!boolean(&m.expr(f, &value.expr)?, pos)?)
        }
        "expect" => {
            let [condition] = args else { return Err(bug(pos)) };
            if !boolean(&m.expr(f, &condition.expr)?, pos)? {
                return Err(Stop::Trap(format!("expect at {}", m.location(pos, Some(f.module)))));
            }
            Value::Void
        }
        "expect_equal" => {
            let [got, expected] = args else { return Err(bug(pos)) };
            let got = m.expr(f, &got.expr)?;
            let expected = m.expr(f, &expected.expr)?;
            let (got, expected) = (shown(&got, pos)?, shown(&expected, pos)?);
            if got != expected {
                let at = m.location(pos, Some(f.module));
                return Err(Stop::Trap(format!("expect_equal at {at}: got {got}, expected {expected}")));
            }
            Value::Void
        }
        "trap" => {
            let reason = string(args, pos)?;
            let at = m.location(pos, Some(f.module));
            return Err(Stop::Trap(format!("trap at {at}: {reason}")));
        }
        "print" => {
            print(m, string(args, pos)?.as_bytes())?;
            Value::Void
        }
        "bytes_of" => byte_array(string(args, pos)?.as_bytes()),
        "length" => {
            let [values] = args else { return Err(bug(pos)) };
            let v = m.expr(f, &values.expr)?;
            Value::Int(v.elems().ok_or_else(|| bug(pos))?.len() as i128)
        }
        "is_some" => {
            let [value] = args else { return Err(bug(pos)) };
            match m.expr(f, &value.expr)? {
                Value::Optional(v) => Value::Bool(v.is_some()),
                Value::Int(_)
                | Value::F32(_)
                | Value::F64(_)
                | Value::Bool(_)
                | Value::Choice(..)
                | Value::Array(_)
                | Value::Slice(..)
                | Value::List(..)
                | Value::Struct(..)
                | Value::Handle(_)
                | Value::Void => return Err(bug(pos)),
            }
        }
        "fill" => {
            let [value] = args else { return Err(bug(pos)) };
            let Type::Array(n, _) = m.ty(e)? else { return Err(bug(pos)) };
            let value = m.expr(f, &value.expr)?;
            let count = m.room_for(n, value.weight(), pos)?;
            ops::fill(value, count)
        }
        "swap_elements" => {
            swap(m, f, args, pos)?;
            Value::Void
        }
        "region_take" => return region_take(m, f, e, args),
        "list_create" => {
            let [memory] = args else { return Err(bug(pos)) };
            let ExprKind::Path(path) = &memory.expr.kind else { return Err(bug(pos)) };
            let place = m.place(f, path, path.parts.len())?;
            let h = m.get(f, &place, pos)?.handle().ok_or_else(|| bug(pos))?;
            Value::List(Rc::new(Vec::new()), 0, h)
        }
        "list_add" => return list_add(m, f, args, pos),
        "list_length" => {
            let [items] = args else { return Err(bug(pos)) };
            let ExprKind::Path(path) = &items.expr.kind else { return Err(bug(pos)) };
            let place = m.place(f, path, path.parts.len())?;
            Value::Int(m.length(f, &place, pos)? as i128)
        }
        "list_shorten" => {
            let [items, length] = args else { return Err(bug(pos)) };
            let ExprKind::Path(path) = &items.expr.kind else { return Err(bug(pos)) };
            let place = m.place(f, path, path.parts.len())?;
            let length = m.expr(f, &length.expr)?.int().ok_or_else(|| bug(pos))?;
            let Value::List(all, ..) = place_mut(m.p, f, &place, pos)? else { return Err(bug(pos)) };
            match usize::try_from(length) {
                Ok(keep) if keep <= all.len() => Rc::make_mut(all).truncate(keep),
                Ok(_) | Err(_) => return Err(trap("bounds")),
            }
            Value::Void
        }
        "queue_create" => return queue_create(m, f, e, args),
        "queue_send" | "queue_receive" | "queue_release" => return queue_use(m, f, e, name, args),
        "table_create" => return table_create(m, f, e, args),
        "table_put" | "table_find" | "table_release" => return table_use(m, f, e, name, args),
        _ => match builtin(name) {
            Some(Builtin::Shared(_)) => {
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(m.expr(f, &arg.expr)?);
                }
                let operand = match m.p.annot.operand.get(e.id) {
                    Some(Type::IntLit) => Type::Int(IntK::I64),
                    Some(Type::FloatLit) => Type::F64,
                    Some(t) => t.clone(),
                    None => m.ty(e)?,
                };
                ops::shared(name, &operand, &values).map_err(|x| fault(x, pos))?
            }
            Some(Builtin::Fixed(fixed)) => {
                let params: Vec<(Mode, &Type)> = fixed.params.iter().map(|(mode, t)| (*mode, t)).collect();
                let pending = m.pending(f, args, &params)?;
                let (mut values, lent) = m.bind(f, pending, pos)?;
                let result = runtime(m, name, &mut values, pos, f.module)?;
                m.give_back(f, values, lent, pos)?;
                return Ok(result);
            }
            Some(Builtin::Special(_)) | None => return Err(bug(pos)),
        },
    };
    Ok(Ok(value))
}

fn boolean(v: &Value, pos: Pos) -> Eval<bool> {
    v.boolean().ok_or_else(|| bug(pos))
}

/// A value as `expect_equal` shows it: as `print_i64`, `print_u64` or
/// `print_bool` would.
fn shown(v: &Value, pos: Pos) -> Eval<String> {
    match (v.int(), v.boolean()) {
        (Some(i), _) => Ok(i.to_string()),
        (None, Some(b)) => Ok(b.to_string()),
        (None, None) => Err(bug(pos)),
    }
}

/// The string literal that is a call's only argument.
fn string(args: &[Arg], pos: Pos) -> Eval<&str> {
    match args {
        [Arg { expr: Expr { kind: ExprKind::Str(text), .. }, .. }] => Ok(text),
        _ => Err(bug(pos)),
    }
}

/// Adds to the print buffer; traps `io` if writing it out failed.
fn print(m: &mut Machine<'_>, bytes: &[u8]) -> Eval<()> {
    if m.out.print(bytes) {
        Ok(())
    } else {
        Err(trap("io"))
    }
}

/// `swap_elements(edit values, first, second)`: both indexes are checked
/// before anything moves.
fn swap<'p>(m: &mut Machine<'p>, f: &mut Frame<'p>, args: &'p [Arg], pos: Pos) -> Eval<()> {
    let [values, first, second] = args else { return Err(bug(pos)) };
    let ExprKind::Path(path) = &values.expr.kind else { return Err(bug(pos)) };
    let (place, lo, hi) = if matches!(path.parts.last(), Some(PathPart::Slice { .. })) {
        m.slice_range(f, path)?
    } else {
        let place = m.place(f, path, path.parts.len())?;
        let len = m.length(f, &place, pos)?;
        (place, 0, len)
    };
    let i = m.expr(f, &first.expr)?.int().ok_or_else(|| bug(pos))?;
    let j = m.expr(f, &second.expr)?.int().ok_or_else(|| bug(pos))?;
    let count = hi.saturating_sub(lo);
    let (Ok(i), Ok(j)) = (usize::try_from(i), usize::try_from(j)) else { return Err(trap("bounds")) };
    if i >= count || j >= count {
        return Err(trap("bounds"));
    }
    let elems = place_mut(m.p, f, &place, pos)?.elems_mut().ok_or_else(|| bug(pos))?;
    let (a, b) = (lo + i, lo + j);
    if a >= elems.len() || b >= elems.len() {
        return Err(bug(pos));
    }
    elems.swap(a, b);
    Ok(())
}

/// The most bytes a region may have (SPEC.md section 9.6): 1 TiB.
const MOST_REGION_BYTES: u64 = 1 << 40;

/// `region_take(edit memory, count: n)` for the `slice of T` its
/// `mutable` declares: `n` elements of T, every one zero. The region is
/// charged as the runtime charges it, `n` times T's size in C from the next
/// multiple of 16 bytes of its newest block, or from the start of a new
/// block as big as the first or the take. So it grows, and fails with
/// `no_room` past 1 TiB in all, exactly when it does there.
fn region_take<'p>(m: &mut Machine<'p>, f: &mut Frame<'p>, e: &'p Expr, args: &'p [Arg]) -> Eval<Result<Value, Value>> {
    let pos = e.pos;
    let (Type::Slice(elem), [memory, count]) = (m.ty(e)?, args) else { return Err(bug(pos)) };
    let ExprKind::Path(path) = &memory.expr.kind else { return Err(bug(pos)) };
    let place = m.place(f, path, path.parts.len())?;
    let count = u64::try_from(m.expr(f, &count.expr)?.int().ok_or_else(|| bug(pos))?).map_err(|_| bug(pos))?;
    let h = m.get(f, &place, pos)?.handle().ok_or_else(|| bug(pos))?;
    let Some(layout) = m.layouts.layout(m.p, &elem, pos)? else {
        return Err(Stop::Unsupported(format!(
            "the element type of the region_take at {} is too large for C to lay out",
            m.location(pos, Some(f.module))
        )));
    };
    let no_room = Ok(Err(Value::Choice(system::MEMORY_NO_ROOM, None)));
    let Some(grown) = taken(*region(m, h, pos)?, count, layout.size) else { return no_room };
    let n = m.room_for(count, layout.weight, pos)?;
    let values = if n == 0 { Vec::new() } else { vec![m.layouts.zero(m.p, &elem, pos)?; n] };
    *region(m, h, pos)? = grown;
    Ok(Ok(Value::Slice(Rc::new(values), 0, n)))
}

/// A region after `count` values of `size` bytes are taken from it, as
/// motl_region_take takes them: the bytes, then the start in the newest
/// block, aligned to 16, or a new block. `None` is `no_room`.
fn taken(r: Region, count: u64, size: u64) -> Option<Region> {
    let Region { size: block, used, first, total } = r;
    let bytes = count.checked_mul(size)?;
    let start = used.div_ceil(16).saturating_mul(16);
    if bytes == 0 {
        Some(r)
    } else if block > 0 && start <= block && bytes <= block - start {
        Some(Region { size: block, used: start + bytes, first, total })
    } else {
        let grow = bytes.max(first);
        if grow > MOST_REGION_BYTES - total {
            return None;
        }
        Some(Region { size: grow, used: bytes, first, total: total + grow })
    }
}

/// `list_add(edit items, value)`: when the list is full, it takes room for
/// twice as many values from its region (8 for an empty list), as
/// motl_list_add does, and fails with `no_room`, changing nothing, when
/// the region can't give it (SPEC.md section 9.11).
fn list_add<'p>(m: &mut Machine<'p>, f: &mut Frame<'p>, args: &'p [Arg], pos: Pos) -> Eval<Result<Value, Value>> {
    let [items, value] = args else { return Err(bug(pos)) };
    let ExprKind::Path(path) = &items.expr.kind else { return Err(bug(pos)) };
    let Type::List(elem) = m.ty(&items.expr)? else { return Err(bug(pos)) };
    let place = m.place(f, path, path.parts.len())?;
    let v = m.expr(f, &value.expr)?;
    let Value::List(all, room, h) = m.get(f, &place, pos)? else { return Err(bug(pos)) };
    let (count, room, h) = (all.len() as u64, *room, *h);
    let mut more = room;
    if count >= room {
        let Some(layout) = m.layouts.layout(m.p, &elem, pos)? else {
            return Err(Stop::Unsupported(format!(
                "the value type of the list_add at {} is too large for C to lay out",
                m.location(pos, Some(f.module))
            )));
        };
        more = if room == 0 { 8 } else { room.saturating_mul(2) };
        let grown = if room > u64::MAX / 2 { None } else { taken(*region(m, h, pos)?, more, layout.size) };
        let Some(grown) = grown else { return Ok(Err(Value::Choice(system::MEMORY_NO_ROOM, None))) };
        *region(m, h, pos)? = grown;
    }
    m.room_for(count + 1, v.weight(), pos)?;
    let Value::List(all, room, _) = place_mut(m.p, f, &place, pos)? else { return Err(bug(pos)) };
    Rc::make_mut(all).push(v);
    *room = more;
    Ok(Ok(Value::Void))
}

/// The most files a file table may hold (SPEC.md section 9.2).
const MOST_TABLE_FILES: u64 = 65_536;

/// The most messages a queue may hold (SPEC.md section 9.7).
const MOST_QUEUE_MESSAGES: u64 = 16_777_216;

/// `queue_create(capacity: n)` for the `queue of T` expected. It fails as
/// motl_queue_create does: `no_room` outside 1 to 16777216 messages, and
/// `no_memory` past 1 TiB, counting each of its power-of-two cells as 8
/// bytes and the message's C size rounded up to 8.
fn queue_create<'p>(m: &mut Machine<'p>, f: &mut Frame<'p>, e: &'p Expr, args: &'p [Arg]) -> Eval<Result<Value, Value>> {
    let pos = e.pos;
    let (Type::Queue(message), [capacity]) = (m.ty(e)?, args) else { return Err(bug(pos)) };
    let capacity = u64::try_from(m.expr(f, &capacity.expr)?.int().ok_or_else(|| bug(pos))?).map_err(|_| bug(pos))?;
    if !(1..=MOST_QUEUE_MESSAGES).contains(&capacity) {
        return Ok(Err(Value::Choice(system::MEMORY_NO_ROOM, None)));
    }
    let Some(layout) = m.layouts.layout(m.p, &message, pos)? else {
        return Err(Stop::Unsupported(format!(
            "the message type of the queue_create at {} is too large for C to lay out",
            m.location(pos, Some(f.module))
        )));
    };
    let slots = capacity.next_power_of_two();
    let stride = layout.size.div_ceil(8).saturating_mul(8).saturating_add(8);
    if layout.size > MOST_REGION_BYTES || stride > MOST_REGION_BYTES / slots {
        return Ok(Err(Value::Choice(system::MEMORY_NO_MEMORY, None)));
    }
    Ok(Ok(open(m, Resource::Queue(Queue { capacity, messages: std::collections::VecDeque::new() }))))
}

/// `queue_send`, `queue_receive` and `queue_release`, on the queue that the
/// first argument names.
fn queue_use<'p>(
    m: &mut Machine<'p>,
    f: &mut Frame<'p>,
    e: &'p Expr,
    name: &str,
    args: &'p [Arg],
) -> Eval<Result<Value, Value>> {
    let pos = e.pos;
    let Some(ExprKind::Path(path)) = args.first().map(|a| &a.expr.kind) else { return Err(bug(pos)) };
    let place = m.place(f, path, path.parts.len())?;
    if name == "queue_release" {
        // `sink messages`: the handle leaves its variable and the table
        let h = m.take(f, &place, pos)?.handle().ok_or_else(|| bug(pos))?;
        close(m, h, pos)?;
        return Ok(Ok(Value::Void));
    }
    let h = m.get(f, &place, pos)?.handle().ok_or_else(|| bug(pos))?;
    if name == "queue_receive" {
        let got = queue(m, h, pos)?.messages.pop_front();
        return Ok(Ok(Value::Optional(got.map(Rc::new))));
    }
    let Some(message) = args.get(1) else { return Err(bug(pos)) };
    let v = m.expr(f, &message.expr)?;
    let q = queue(m, h, pos)?;
    if q.messages.len() as u64 >= q.capacity {
        return Ok(Err(Value::Choice(system::QUEUE_FULL, None)));
    }
    q.messages.push_back(v);
    Ok(Ok(Value::Void))
}

/// `table_create(capacity: n)` for the `table of T` expected. It fails as
/// motl_table_create does: `no_room` outside 1 to 16777216 keys, and
/// `no_memory` past 1 TiB, counting each of its power-of-two slots, at
/// least twice the capacity, as 24 bytes and the value's C size rounded up
/// to 8.
fn table_create<'p>(m: &mut Machine<'p>, f: &mut Frame<'p>, e: &'p Expr, args: &'p [Arg]) -> Eval<Result<Value, Value>> {
    let pos = e.pos;
    let (Type::Table(value), [capacity]) = (m.ty(e)?, args) else { return Err(bug(pos)) };
    let capacity = u64::try_from(m.expr(f, &capacity.expr)?.int().ok_or_else(|| bug(pos))?).map_err(|_| bug(pos))?;
    if !(1..=MOST_QUEUE_MESSAGES).contains(&capacity) {
        return Ok(Err(Value::Choice(system::MEMORY_NO_ROOM, None)));
    }
    let Some(layout) = m.layouts.layout(m.p, &value, pos)? else {
        return Err(Stop::Unsupported(format!(
            "the value type of the table_create at {} is too large for C to lay out",
            m.location(pos, Some(f.module))
        )));
    };
    let slots = capacity.saturating_mul(2).next_power_of_two();
    let stride = layout.size.div_ceil(8).saturating_mul(8).saturating_add(24);
    if layout.size > MOST_REGION_BYTES || stride > MOST_REGION_BYTES / slots {
        return Ok(Err(Value::Choice(system::MEMORY_NO_MEMORY, None)));
    }
    Ok(Ok(open(m, Resource::Table(Table { capacity, values: std::collections::HashMap::new() }))))
}

/// `table_put`, `table_find` and `table_release`, on the table that the
/// first argument names.
fn table_use<'p>(
    m: &mut Machine<'p>,
    f: &mut Frame<'p>,
    e: &'p Expr,
    name: &str,
    args: &'p [Arg],
) -> Eval<Result<Value, Value>> {
    let pos = e.pos;
    let Some(ExprKind::Path(path)) = args.first().map(|a| &a.expr.kind) else { return Err(bug(pos)) };
    let place = m.place(f, path, path.parts.len())?;
    if name == "table_release" {
        // `sink entries`: the handle leaves its variable and the table
        let h = m.take(f, &place, pos)?.handle().ok_or_else(|| bug(pos))?;
        close(m, h, pos)?;
        return Ok(Ok(Value::Void));
    }
    let h = m.get(f, &place, pos)?.handle().ok_or_else(|| bug(pos))?;
    let Some(key) = args.get(1) else { return Err(bug(pos)) };
    let key = m.expr(f, &key.expr)?.bytes().ok_or_else(|| bug(pos))?;
    if name == "table_find" {
        let got = table(m, h, pos)?.values.get(&key).cloned();
        return Ok(Ok(Value::Optional(got.map(Rc::new))));
    }
    let Some(value) = args.get(2) else { return Err(bug(pos)) };
    let v = m.expr(f, &value.expr)?;
    let t = table(m, h, pos)?;
    if !t.values.contains_key(&key) && t.values.len() as u64 >= t.capacity {
        return Ok(Err(Value::Choice(system::MEMORY_NO_ROOM, None)));
    }
    t.values.insert(key, v);
    Ok(Ok(Value::Void))
}

fn table<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut Table> {
    match resource(m, h, pos)? {
        Resource::Table(t) => Ok(t),
        Resource::File(_)
        | Resource::Listener(_)
        | Resource::Conn(_)
        | Resource::Region(_)
        | Resource::FileTable(_)
        | Resource::Queue(_) => Err(bug(pos)),
    }
}

fn queue<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut Queue> {
    match resource(m, h, pos)? {
        Resource::Queue(q) => Ok(q),
        Resource::File(_)
        | Resource::Listener(_)
        | Resource::Conn(_)
        | Resource::Region(_)
        | Resource::FileTable(_)
        | Resource::Table(_) => Err(bug(pos)),
    }
}

fn region<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut Region> {
    match resource(m, h, pos)? {
        Resource::Region(region) => Ok(region),
        Resource::File(_) | Resource::Listener(_) | Resource::Conn(_) | Resource::Queue(_) | Resource::Table(_) | Resource::FileTable(_) => Err(bug(pos)),
    }
}

// ----- the runtime functions (SPEC.md section 9) -----

fn int(values: &[Value], k: usize, pos: Pos) -> Eval<i128> {
    values.get(k).and_then(Value::int).ok_or_else(|| bug(pos))
}

/// An integer argument of a type no wider than u64.
fn u64_arg(values: &[Value], k: usize, pos: Pos) -> Eval<u64> {
    u64::try_from(int(values, k, pos)?).map_err(|_| bug(pos))
}

fn u32_arg(values: &[Value], k: usize, pos: Pos) -> Eval<u32> {
    u32::try_from(int(values, k, pos)?).map_err(|_| bug(pos))
}

fn bytes(values: &[Value], k: usize, pos: Pos) -> Eval<Vec<u8>> {
    values.get(k).and_then(Value::bytes).ok_or_else(|| bug(pos))
}

fn buffer(values: &mut [Value], k: usize, pos: Pos) -> Eval<&mut [Value]> {
    values.get_mut(k).and_then(Value::elems_mut).ok_or_else(|| bug(pos))
}

/// Writes `bytes` at the start of a buffer argument.
fn fill_buffer(values: &mut [Value], k: usize, bytes: &[u8], pos: Pos) -> Eval<()> {
    let buffer = buffer(values, k, pos)?;
    for (slot, b) in buffer.iter_mut().zip(bytes) {
        *slot = Value::Int(i128::from(*b));
    }
    Ok(())
}

fn handle(values: &[Value], k: usize, pos: Pos) -> Eval<usize> {
    values.get(k).and_then(Value::handle).ok_or_else(|| bug(pos))
}

fn count(n: usize) -> Value {
    Value::Int(n as i128)
}

/// A new handle for an open resource.
fn open(m: &mut Machine<'_>, r: Resource) -> Value {
    m.handles.push(Some(r));
    Value::Handle(m.handles.len().saturating_sub(1))
}

fn resource<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut Resource> {
    m.handles.get_mut(h).and_then(Option::as_mut).ok_or_else(|| bug(pos))
}

fn file<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut File> {
    match resource(m, h, pos)? {
        Resource::File(file) => Ok(file),
        Resource::Listener(_) | Resource::Conn(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_) | Resource::FileTable(_) => Err(bug(pos)),
    }
}

/// The file in `place` of the file table `h`; a place that holds no file
/// traps `bounds` (SPEC.md section 9.2).
fn table_file<'a>(m: &'a mut Machine<'_>, h: usize, place: u64, pos: Pos) -> Eval<&'a mut File> {
    match resource(m, h, pos)? {
        Resource::FileTable(table) => {
            usize::try_from(place).ok().and_then(|i| table.files.get_mut(i)).ok_or_else(|| trap("bounds"))
        }
        Resource::File(_) | Resource::Listener(_) | Resource::Conn(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_) => {
            Err(bug(pos))
        }
    }
}

fn listener<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut TcpListener> {
    match resource(m, h, pos)? {
        Resource::Listener(server) => Ok(server),
        Resource::File(_) | Resource::Conn(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_) | Resource::FileTable(_) => Err(bug(pos)),
    }
}

fn conn<'a>(m: &'a mut Machine<'_>, h: usize, pos: Pos) -> Eval<&'a mut TcpStream> {
    match resource(m, h, pos)? {
        Resource::Conn(peer) => Ok(peer),
        Resource::File(_) | Resource::Listener(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_) | Resource::FileTable(_) => Err(bug(pos)),
    }
}

/// A handle passed with `sink`: the resource leaves the table.
fn close(m: &mut Machine<'_>, h: usize, pos: Pos) -> Eval<Resource> {
    m.handles.get_mut(h).and_then(Option::take).ok_or_else(|| bug(pos))
}

/// In the fuzzer's sandbox, a runtime function that reaches the OS stops
/// the run.
fn outside(m: &Machine<'_>, name: &str) -> Eval<()> {
    if m.sandbox {
        return Err(Stop::Unsupported(format!("{name} reaches the OS, which the sandbox doesn't allow")));
    }
    Ok(())
}

/// A runtime function with plain parameters, on its arguments' values.
/// `edit` arguments are changed in place and given back by the caller.
fn runtime(m: &mut Machine<'_>, name: &str, values: &mut [Value], pos: Pos, module: usize) -> Eval<Result<Value, Value>> {
    let ok = |v: Value| Ok(Ok(v));
    // A runtime function's error is a variant of a choice with no data.
    let either = |r: Result<Value, u32>| Ok(r.map_err(|code| Value::Choice(code, None)));
    match name {
        "print_i64" | "print_u64" => {
            print(m, int(values, 0, pos)?.to_string().as_bytes())?;
            ok(Value::Void)
        }
        "print_bool" => {
            let b = values.first().and_then(Value::boolean).ok_or_else(|| bug(pos))?;
            print(m, if b { b"true" } else { b"false" })?;
            ok(Value::Void)
        }
        "print_bytes" => {
            print(m, &bytes(values, 0, pos)?)?;
            ok(Value::Void)
        }
        "print_error" => {
            if !m.out.print_error(&bytes(values, 0, pos)?) {
                return Err(trap("io"));
            }
            ok(Value::Void)
        }
        "print_f32" => {
            let x = values.first().and_then(Value::f32).ok_or_else(|| bug(pos))?;
            print(m, float::text(f64::from(x), true).as_bytes())?;
            ok(Value::Void)
        }
        "print_f64" => {
            let x = values.first().and_then(Value::f64).ok_or_else(|| bug(pos))?;
            print(m, float::text(x, false).as_bytes())?;
            ok(Value::Void)
        }
        "argument_count" => ok(count(m.arguments.len())),
        "argument_length" => {
            let index = u64_arg(values, 0, pos)?;
            match usize::try_from(index).ok().and_then(|i| m.arguments.get(i)) {
                Some(argument) => ok(count(argument.len())),
                None => either(Err(system::ARGUMENT_MISSING)),
            }
        }
        "argument_copy" => {
            let index = u64_arg(values, 0, pos)?;
            let len = buffer(values, 1, pos)?.len();
            let argument = usize::try_from(index).ok().and_then(|i| m.arguments.get(i)).cloned();
            match argument {
                None => either(Err(system::ARGUMENT_MISSING)),
                Some(argument) if argument.len() > len => either(Err(system::ARGUMENT_NO_ROOM)),
                Some(argument) => {
                    fill_buffer(values, 1, &argument, pos)?;
                    ok(count(argument.len()))
                }
            }
        }
        "region_create" => {
            let size = u64_arg(values, 0, pos)?;
            // The memory is made as it is taken, so only the limit can fail.
            if size > MOST_REGION_BYTES {
                return either(Err(system::MEMORY_NO_MEMORY));
            }
            ok(open(m, Resource::Region(Region { size, used: 0, first: size, total: size })))
        }
        "region_release" => {
            close(m, handle(values, 0, pos)?, pos)?;
            ok(Value::Void)
        }
        "exit" => match u8::try_from(int(values, 0, pos)?) {
            Ok(code) => Err(Stop::Exit(code)),
            Err(_) => Err(trap("exit_range")),
        },
        "copy_bytes" => {
            let at = u64_arg(values, 1, pos)?;
            let source = bytes(values, 2, pos)?;
            let len = buffer(values, 0, pos)?.len();
            match usize::try_from(at) {
                Ok(at) if at <= len && source.len() <= len - at => {
                    let destination = buffer(values, 0, pos)?.get_mut(at..).ok_or_else(|| bug(pos))?;
                    for (slot, b) in destination.iter_mut().zip(&source) {
                        *slot = Value::Int(i128::from(*b));
                    }
                    ok(count(source.len()))
                }
                Ok(_) | Err(_) => either(Err(system::FORMAT_NO_ROOM)),
            }
        }
        "format_u64" => {
            let at = u64_arg(values, 1, pos)?;
            let digits = system::digits(u64_arg(values, 2, pos)?);
            let len = buffer(values, 0, pos)?.len();
            match usize::try_from(at) {
                Ok(at) if at <= len && digits.len() <= len - at => {
                    let destination = buffer(values, 0, pos)?.get_mut(at..).ok_or_else(|| bug(pos))?;
                    for (slot, b) in destination.iter_mut().zip(&digits) {
                        *slot = Value::Int(i128::from(*b));
                    }
                    ok(count(digits.len()))
                }
                Ok(_) | Err(_) => either(Err(system::FORMAT_NO_ROOM)),
            }
        }
        "write_standard_output" => {
            let b = bytes(values, 0, pos)?;
            either(m.out.write_now(&b).map(|()| count(b.len())))
        }
        "read_standard_input" => {
            outside(m, name)?;
            let len = buffer(values, 0, pos)?.len();
            let wait = u32_arg(values, 1, pos)?;
            match m.input.read(len, wait) {
                Ok(data) => {
                    fill_buffer(values, 0, &data, pos)?;
                    ok(count(data.len()))
                }
                Err(code) => either(Err(code)),
            }
        }
        "clock_monotonic_nanoseconds" => {
            outside(m, name)?;
            ok(Value::Int(i128::from(system::clock_nanoseconds(m.start))))
        }
        "sleep_milliseconds" => {
            outside(m, name)?;
            system::sleep_milliseconds(u32_arg(values, 0, pos)?);
            ok(Value::Void)
        }
        "file_open_read" | "file_create" => {
            outside(m, name)?;
            let path = bytes(values, 0, pos)?;
            let opened = if name == "file_create" { system::file_create(&path) } else { system::file_open_read(&path) };
            either(opened.map(|file| open(m, Resource::File(file))))
        }
        "file_open_under" => {
            outside(m, name)?;
            let opened = system::file_open_under(&bytes(values, 0, pos)?, &bytes(values, 1, pos)?);
            either(opened.map(|file| open(m, Resource::File(file))))
        }
        "file_read" => {
            outside(m, name)?;
            let len = buffer(values, 1, pos)?.len();
            let h = handle(values, 0, pos)?;
            match system::file_read(file(m, h, pos)?, len) {
                Ok(data) => {
                    fill_buffer(values, 1, &data, pos)?;
                    ok(count(data.len()))
                }
                Err(code) => either(Err(code)),
            }
        }
        "file_write" => {
            outside(m, name)?;
            let b = bytes(values, 1, pos)?;
            let h = handle(values, 0, pos)?;
            either(system::file_write(file(m, h, pos)?, &b).map(|()| count(b.len())))
        }
        "file_size" => {
            outside(m, name)?;
            let h = handle(values, 0, pos)?;
            either(system::file_size(file(m, h, pos)?).map(|size| Value::Int(i128::from(size))))
        }
        "folder_list" => {
            outside(m, name)?;
            let room = buffer(values, 1, pos)?.len();
            match system::folder_list(&bytes(values, 0, pos)?, room) {
                Ok(list) => {
                    fill_buffer(values, 1, &list, pos)?;
                    ok(count(list.len()))
                }
                Err(code) => either(Err(code)),
            }
        }
        "path_kind_of" => {
            outside(m, name)?;
            either(system::path_kind_of(&bytes(values, 0, pos)?).map(|kind| Value::Choice(kind, None)))
        }
        "file_remove" => {
            outside(m, name)?;
            either(system::file_remove(&bytes(values, 0, pos)?).map(|()| Value::Void))
        }
        "file_table_create" => {
            let capacity = u64_arg(values, 0, pos)?;
            // As motl_file_table_create: 1 to 65536 places.
            if !(1..=MOST_TABLE_FILES).contains(&capacity) {
                return either(Err(system::MEMORY_NO_ROOM));
            }
            ok(open(m, Resource::FileTable(FileTable { files: Vec::new(), capacity })))
        }
        "file_table_create_file" | "file_table_open_read" => {
            outside(m, name)?;
            let path = bytes(values, 1, pos)?;
            let h = handle(values, 0, pos)?;
            let (held, capacity) = match resource(m, h, pos)? {
                Resource::FileTable(table) => (table.files.len(), table.capacity),
                Resource::File(_) | Resource::Listener(_) | Resource::Conn(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_) => {
                    return Err(bug(pos))
                }
            };
            if held as u64 >= capacity {
                return either(Err(system::FILE_TOO_MANY_OPEN));
            }
            let opened =
                if name == "file_table_create_file" { system::file_create(&path) } else { system::file_open_read(&path) };
            match (opened, resource(m, h, pos)?) {
                (Ok(file), Resource::FileTable(table)) => {
                    table.files.push(file);
                    ok(count(held))
                }
                (Err(code), _) => either(Err(code)),
                (
                    Ok(_),
                    Resource::File(_) | Resource::Listener(_) | Resource::Conn(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_),
                ) => Err(bug(pos)),
            }
        }
        "file_table_write" => {
            outside(m, name)?;
            let b = bytes(values, 2, pos)?;
            let (h, place) = (handle(values, 0, pos)?, u64_arg(values, 1, pos)?);
            either(system::file_write(table_file(m, h, place, pos)?, &b).map(|()| count(b.len())))
        }
        "file_table_read" => {
            outside(m, name)?;
            let len = buffer(values, 2, pos)?.len();
            let (h, place) = (handle(values, 0, pos)?, u64_arg(values, 1, pos)?);
            match system::file_read(table_file(m, h, place, pos)?, len) {
                Ok(data) => {
                    fill_buffer(values, 2, &data, pos)?;
                    ok(count(data.len()))
                }
                Err(code) => either(Err(code)),
            }
        }
        "file_close" | "listener_close" | "file_table_close" => {
            // std closes without saying whether the close failed.
            close(m, handle(values, 0, pos)?, pos)?;
            ok(Value::Void)
        }
        "tcp_listen" => {
            outside(m, name)?;
            let address = bytes(values, 0, pos)?;
            let [a, b, c, d] = address.as_slice() else { return Err(bug(pos)) };
            let port = u16::try_from(int(values, 1, pos)?).map_err(|_| bug(pos))?;
            // std listens with a backlog of its own choosing.
            either(system::tcp_listen([*a, *b, *c, *d], port).map(|server| open(m, Resource::Listener(server))))
        }
        "tcp_accept" => {
            outside(m, name)?;
            let h = handle(values, 0, pos)?;
            let accepted = system::tcp_accept(listener(m, h, pos)?);
            either(accepted.map(|peer| open(m, Resource::Conn(peer))))
        }
        "connection_read" => {
            outside(m, name)?;
            let len = buffer(values, 1, pos)?.len();
            let h = handle(values, 0, pos)?;
            let wait = u32_arg(values, 2, pos)?;
            match system::connection_read(conn(m, h, pos)?, len, wait) {
                Ok(data) => {
                    fill_buffer(values, 1, &data, pos)?;
                    ok(count(data.len()))
                }
                Err(code) => either(Err(code)),
            }
        }
        "connection_write" => {
            outside(m, name)?;
            let b = bytes(values, 1, pos)?;
            let h = handle(values, 0, pos)?;
            let wait = u32_arg(values, 2, pos)?;
            either(system::connection_write(conn(m, h, pos)?, &b, wait).map(|()| count(b.len())))
        }
        "connection_close" => {
            let linger = u32_arg(values, 1, pos)?;
            match close(m, handle(values, 0, pos)?, pos)? {
                Resource::Conn(peer) => either(system::connection_close(peer, linger).map(|()| Value::Void)),
                Resource::File(_) | Resource::Listener(_) | Resource::Region(_) | Resource::Queue(_) | Resource::Table(_) | Resource::FileTable(_) => Err(bug(pos)),
            }
        }
        // Resetting a connection needs SO_LINGER with a zero time, which
        // Rust's standard library doesn't offer on a stable toolchain.
        "connection_abort" => Err(Stop::Unsupported(format!(
            "connection_abort, at {}, needs SO_LINGER, which the interpreter can't set; use the compiled program",
            m.location(pos, Some(module))
        ))),
        // The audio device and MIDI (SPEC.md sections 1, 9.8 and 9.9).
        _ if crate::builtins_data::AUDIO_RUNTIME.contains(&name) => {
            let what = if name.starts_with("midi_") { "MIDI" } else { "an audio device" };
            Err(Stop::Unsupported(format!(
                "{name}, at {}, needs {what}, which the interpreter doesn't have; use the compiled program",
                m.location(pos, Some(module))
            )))
        }
        _ => Err(bug(pos)),
    }
}
