//! What `region_take` needs (SPEC.md section 9.6). A take charges the
//! region `count` times the element's size in C, so it fails with `no_room`
//! exactly when the compiled program's does only if the interpreter knows
//! each type's C size: as the emitter lays the type out, with C's padding.
//! And taken memory starts at zero, so each type has a zero value.
//!
//! Types can nest as deep as a program likes (structs in structs), so both
//! are worked out from a work list, innermost first, not by recursion, and
//! kept for the next take.

use std::collections::HashMap;
use std::rc::Rc;

use super::eval::{bug, Eval};
use super::value::Value;
use crate::check::Program;
use crate::error::{At, Pos};
use crate::types::{HandleK, Type};

/// A type's size and alignment in C, in bytes, and the weight of its zero
/// value in the interpreter (`Value::weight`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: u64,
    pub align: u64,
    pub weight: u64,
}

/// The layouts and zero values worked out so far.
#[derive(Default)]
pub struct Layouts {
    /// `None` for a type too large for C to lay out: its size overflows.
    known: HashMap<Type, Option<Layout>>,
    zeros: HashMap<Type, Value>,
}

/// `n` rounded up to a multiple of `align`, which is a power of two.
fn round_up(n: u64, align: u64) -> Option<u64> {
    let mask = align.checked_sub(1)?;
    Some(n.checked_add(mask)? & !mask)
}

/// The size and alignment of a C struct with these fields, in order: each
/// field at the next multiple of its alignment, and the whole padded to a
/// multiple of the largest. As the emitter's structs (`struct t_0a1 {
/// int64_t e[2]; }`, `{ bool has; T value; }`, `{ uint32_t tag; ... }`).
fn c_struct(fields: &[Layout]) -> Option<(u64, u64)> {
    let mut size = 0u64;
    let mut align = 1u64;
    for f in fields {
        size = round_up(size, f.align)?.checked_add(f.size)?;
        align = align.max(f.align);
    }
    Some((round_up(size, align)?, align))
}

/// A scalar: its size is its alignment, and its zero is one value.
fn scalar(size: u64) -> Layout {
    Layout { size, align: size, weight: 1 }
}

/// The types `t`'s C definition is made of.
fn parts(p: &Program, t: &Type, pos: Pos) -> Eval<Vec<Type>> {
    Ok(match t {
        Type::Array(_, e) | Type::Optional(e) => vec![(**e).clone()],
        Type::Struct(id) => p.structs.at(*id)?.fields.iter().map(|(_, ft)| ft.clone()).collect(),
        Type::Enum(id) => p.enums.at(*id)?.data.iter().flatten().map(|&sid| Type::Struct(sid)).collect(),
        Type::Int(_) | Type::Number(..) | Type::F32 | Type::F64 | Type::Bool | Type::Slice(_) | Type::Handle(_) | Type::Queue(_) | Type::Table(_) | Type::List(_) => Vec::new(),
        Type::Void | Type::Str | Type::IntLit | Type::FloatLit | Type::NoneLit | Type::FillLit | Type::Unknown => {
            return Err(bug(pos))
        }
    })
}

/// The types whose zero values `t`'s zero is made of: an optional's zero
/// is `none`, whatever it holds, and a choice's is its first variant, so
/// only that variant's data counts.
fn zero_parts(p: &Program, t: &Type, pos: Pos) -> Eval<Vec<Type>> {
    match t {
        Type::Optional(_) => Ok(Vec::new()),
        Type::Enum(id) => Ok(p.enums.at(*id)?.data.first().copied().flatten().map(Type::Struct).into_iter().collect()),
        Type::Int(_) | Type::Number(..)
        | Type::F32
        | Type::F64
        | Type::Bool
        | Type::Array(..)
        | Type::Slice(_)
        | Type::Struct(_)
        | Type::Handle(_)
        | Type::Queue(_)
        | Type::Table(_)
        | Type::List(_)
        | Type::Void
        | Type::Str
        | Type::IntLit
        | Type::FloatLit
        | Type::NoneLit
        | Type::FillLit
        | Type::Unknown => parts(p, t, pos),
    }
}

impl Layouts {
    /// `t`'s layout; `None` if its size doesn't fit in 64 bits, so C can't
    /// have it.
    pub fn layout(&mut self, p: &Program, t: &Type, pos: Pos) -> Eval<Option<Layout>> {
        let mut work = vec![(t.clone(), false)];
        while let Some((t, parts_done)) = work.pop() {
            if self.known.contains_key(&t) {
                continue;
            }
            let inner = parts(p, &t, pos)?;
            if !parts_done {
                work.push((t, true));
                work.extend(inner.into_iter().map(|part| (part, false)));
                continue;
            }
            let mut layouts = Vec::with_capacity(inner.len());
            for part in &inner {
                layouts.push(*self.known.get(part).ok_or_else(|| bug(pos))?);
            }
            let layout = match layouts.into_iter().collect::<Option<Vec<Layout>>>() {
                Some(layouts) => self.combine(p, &t, &layouts, pos)?,
                None => None,
            };
            self.known.insert(t, layout);
        }
        self.known.get(t).copied().ok_or_else(|| bug(pos))
    }

    /// `t`'s layout from those of its parts.
    fn combine(&self, p: &Program, t: &Type, parts: &[Layout], pos: Pos) -> Eval<Option<Layout>> {
        let first = parts.first().copied();
        Ok(match t {
            Type::Int(k) | Type::Number(_, k) => Some(scalar(u64::from(k.bits() / 8))),
            Type::F32 => Some(scalar(4)),
            Type::F64 => Some(scalar(8)),
            Type::Bool => Some(scalar(1)),
            // `struct { const T *p; uint64_t n; }`
            Type::Slice(_) => Some(Layout { size: 16, align: 8, weight: 1 }),
            // a pointer to the list's struct (SPEC.md section 14.2)
            Type::List(_) => Some(Layout { size: 8, align: 8, weight: 1 }),
            Type::Handle(HandleK::File | HandleK::Listener | HandleK::Conn) => Some(scalar(4)),
            // `struct { motl_file *files; uint64_t count, capacity; }`
            Type::Handle(HandleK::FileTable) => Some(Layout { size: 24, align: 8, weight: 1 }),
            // `struct { uint8_t *block; uint64_t size, used, first, total; }`
            Type::Handle(HandleK::Region) => Some(Layout { size: 40, align: 8, weight: 1 }),
            // `struct { motl_queue_state *state; }`, and the same for an
            // audio device and MIDI input
            Type::Queue(_) | Type::Table(_) | Type::Handle(HandleK::Audio | HandleK::Midi) => Some(scalar(8)),
            // `struct { T e[N]; }`
            Type::Array(n, _) => {
                let e = first.ok_or_else(|| bug(pos))?;
                e.size.checked_mul(*n).map(|size| Layout { size, align: e.align, weight: e.weight.saturating_mul(*n) })
            }
            // `struct { bool has; T value; }`, and zero is `none`
            Type::Optional(_) => {
                let e = first.ok_or_else(|| bug(pos))?;
                c_struct(&[scalar(1), e]).map(|(size, align)| Layout { size, align, weight: 1 })
            }
            Type::Struct(_) => {
                let weight = parts.iter().map(|l| l.weight).fold(1, u64::saturating_add);
                c_struct(parts).map(|(size, align)| Layout { size, align, weight })
            }
            Type::Enum(id) => {
                let info = p.enums.at(*id)?;
                if !info.has_data() {
                    // `uint32_t`, the ordinal
                    return Ok(Some(scalar(4)));
                }
                // `struct { uint32_t tag; struct choice_0variant d_variant; ... }`,
                // and zero is the first variant with its data zero
                let mut fields = vec![scalar(4)];
                fields.extend_from_slice(parts);
                let weight = match info.data.first().copied().flatten() {
                    Some(_) => first.ok_or_else(|| bug(pos))?.weight,
                    None => 1,
                };
                c_struct(&fields).map(|(size, align)| Layout { size, align, weight })
            }
            Type::Void | Type::Str | Type::IntLit | Type::FloatLit | Type::NoneLit | Type::FillLit | Type::Unknown => {
                return Err(bug(pos))
            }
        })
    }

    /// `t`'s zero value: integers 0, floats 0.0, `false`, `none`, a
    /// choice's first variant with its data zero, and so on inside arrays
    /// and structs. The caller checked that its weight is one the
    /// interpreter makes (`Machine::room_for`).
    pub fn zero(&mut self, p: &Program, t: &Type, pos: Pos) -> Eval<Value> {
        let mut work = vec![(t.clone(), false)];
        while let Some((t, parts_done)) = work.pop() {
            if self.zeros.contains_key(&t) {
                continue;
            }
            let inner = zero_parts(p, &t, pos)?;
            if !parts_done {
                work.push((t, true));
                work.extend(inner.into_iter().map(|part| (part, false)));
                continue;
            }
            let mut zeros = Vec::with_capacity(inner.len());
            for part in &inner {
                zeros.push(self.zeros.get(part).cloned().ok_or_else(|| bug(pos))?);
            }
            let zero = match &t {
                Type::Int(_) | Type::Number(..) => Value::Int(0),
                Type::F32 => Value::F32(0.0),
                Type::F64 => Value::F64(0.0),
                Type::Bool => Value::Bool(false),
                Type::Optional(_) => Value::Optional(None),
                Type::Array(n, _) => {
                    let e = zeros.into_iter().next().ok_or_else(|| bug(pos))?;
                    Value::Array(Rc::new(vec![e; usize::try_from(*n).map_err(|_| bug(pos))?]))
                }
                Type::Struct(id) => Value::Struct(*id, Rc::new(zeros)),
                Type::Enum(id) => match p.enums.at(*id)?.data.first().copied().flatten() {
                    Some(sid) => match self.zeros.get(&Type::Struct(sid)) {
                        Some(Value::Struct(_, fields)) => Value::Choice(0, Some(Rc::clone(fields))),
                        Some(_) | None => return Err(bug(pos)),
                    },
                    None => Value::Choice(0, None),
                },
                // Not value types: never in a region.
                Type::Slice(_)
                | Type::Handle(_)
                | Type::Queue(_)
                | Type::Table(_)
                | Type::List(_)
                | Type::Void
                | Type::Str
                | Type::IntLit
                | Type::FloatLit
                | Type::NoneLit
                | Type::FillLit
                | Type::Unknown => return Err(bug(pos)),
            };
            self.zeros.insert(t, zero);
        }
        self.zeros.get(t).cloned().ok_or_else(|| bug(pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(src: &str) -> Program {
        crate::check_file(src.as_bytes(), "t.motl", false).expect("checks")
    }

    fn sized(p: &Program, t: &Type) -> (u64, u64) {
        let l = Layouts::default().layout(p, t, Pos::START).unwrap().unwrap();
        (l.size, l.align)
    }

    #[test]
    fn scalars_arrays_and_optionals_as_in_c() {
        let p = program("function main\nend function\n");
        use crate::types::IntK::*;
        assert_eq!(sized(&p, &Type::Int(U8)), (1, 1));
        assert_eq!(sized(&p, &Type::Int(I16)), (2, 2));
        assert_eq!(sized(&p, &Type::F32), (4, 4));
        assert_eq!(sized(&p, &Type::Array(3, Rc::new(Type::Int(U16)))), (6, 2));
        // `struct { bool has; double value; }`
        assert_eq!(sized(&p, &Type::Optional(Rc::new(Type::F64))), (16, 8));
        assert_eq!(sized(&p, &Type::Optional(Rc::new(Type::Bool))), (2, 1));
        assert_eq!(Layouts::default().layout(&p, &Type::Array(u64::MAX, Rc::new(Type::F64)), Pos::START).unwrap(), None);
    }

    #[test]
    fn structs_and_choices_are_padded() {
        let p = program(
            "struct step\n beat: u8\n gain: f64\n loud: bool\nend struct\n\n\
             choice sound\n rest\n kick with pitch: f32, decay: u8\n hat with open: bool\nend choice\n\n\
             function main\nend function\n",
        );
        // u8 at 0, f64 at 8, bool at 16, padded to 24
        let step = p.structs.iter().position(|s| s.name == "step").unwrap();
        assert_eq!(sized(&p, &Type::Struct(step)), (24, 8));
        // the built-in midi_message: three u8, as motl_midi_message
        assert_eq!(sized(&p, &Type::Struct(crate::types::MIDI_MESSAGE)), (3, 1));
        // tag at 0; kick { f32, u8 } (8 bytes, align 4) at 4; hat { bool } at 12
        let sound = p.modules.iter().find_map(|m| m.items.get("sound")).copied();
        let Some(crate::check::ItemRef::Enum(e)) = sound else { panic!("no sound") };
        assert_eq!(sized(&p, &Type::Enum(e)), (16, 4));
        let zero = Layouts::default().zero(&p, &Type::Enum(e), Pos::START).unwrap();
        assert!(matches!(zero, Value::Choice(0, None)));
    }
}
