//! The interpreter's values: one variant for each kind of MotL value
//! (SPEC.md section 5).
//!
//! Arrays and structs share their elements until one copy is written
//! (`Rc::make_mut`). So assigning and passing copy, as MotL says, but a copy
//! costs nothing until it changes.

use std::rc::Rc;

use crate::check::StructInfo;

#[derive(Clone, Debug)]
pub enum Value {
    /// Any integer type. The exact value, always in its type's range, so
    /// widening (SPEC.md section 5.1) changes nothing.
    Int(i128),
    F32(f32),
    /// An `f64`. A value of static type `f64` may also be held as `F32`
    /// after widening; every reader takes either (`Value::f64`).
    F64(f64),
    Bool(bool),
    /// A choice's variant, by its ordinal, and the fields of its data in
    /// declaration order when the variant carries data (SPEC.md section 5,
    /// choices with data).
    Choice(u32, Option<Rc<Vec<Value>>>),
    /// An array's elements.
    Array(Rc<Vec<Value>>),
    /// A slice: the elements from `lo` up to `hi` of an array.
    Slice(Rc<Vec<Value>>, usize, usize),
    /// A list (SPEC.md section 9.11): its values, its room, and the handle
    /// of the region it takes memory from.
    List(Rc<Vec<Value>>, u64, usize),
    /// A struct: its index in the program's struct table, and its fields
    /// in declaration order.
    Struct(usize, Rc<Vec<Value>>),
    Optional(Option<Rc<Value>>),
    /// A handle: its index in the table of open resources.
    Handle(usize),
    /// What a void call gives, and what a variable holds while its value
    /// is lent to a call or after it was moved.
    Void,
}

impl Value {
    pub fn int(&self) -> Option<i128> {
        match self {
            Value::Int(v) => Some(*v),
            Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Array(_)
            | Value::Slice(..)
            | Value::List(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    pub fn boolean(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Choice(..)
            | Value::Array(_)
            | Value::Slice(..)
            | Value::List(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    pub fn choice(&self) -> Option<u32> {
        match self {
            Value::Choice(o, _) => Some(*o),
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Array(_)
            | Value::Slice(..)
            | Value::List(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    pub fn handle(&self) -> Option<usize> {
        match self {
            Value::Handle(h) => Some(*h),
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Array(_)
            | Value::Slice(..)
            | Value::List(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Void => None,
        }
    }

    /// An `f32`.
    pub fn f32(&self) -> Option<f32> {
        match self {
            Value::F32(x) => Some(*x),
            Value::Int(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Array(_)
            | Value::Slice(..)
            | Value::List(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    /// An `f64`, or an `f32` widened to one (exactly, SPEC.md section 5.1).
    pub fn f64(&self) -> Option<f64> {
        match self {
            Value::F64(x) => Some(*x),
            Value::F32(x) => Some(f64::from(*x)),
            Value::Int(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Array(_)
            | Value::Slice(..)
            | Value::List(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    /// The elements of an array or slice.
    pub fn elems(&self) -> Option<&[Value]> {
        match self {
            Value::Array(all) | Value::List(all, ..) => Some(all.as_slice()),
            Value::Slice(all, lo, hi) => all.get(*lo..*hi),
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    /// The elements of an array or slice, to change. The array is copied
    /// first if another value shares it.
    pub fn elems_mut(&mut self) -> Option<&mut [Value]> {
        match self {
            Value::Array(all) | Value::List(all, ..) => Some(Rc::make_mut(all).as_mut_slice()),
            Value::Slice(all, lo, hi) => Rc::make_mut(all).get_mut(*lo..*hi),
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }

    /// A struct's field, by name.
    pub fn field(&self, structs: &[StructInfo], name: &str) -> Option<&Value> {
        let Value::Struct(id, fields) = self else { return None };
        let k = structs.get(*id)?.fields.iter().position(|(n, _)| n == name)?;
        fields.get(k)
    }

    /// A struct's field, to change. The struct is copied first if another
    /// value shares it.
    pub fn field_mut(&mut self, structs: &[StructInfo], name: &str) -> Option<&mut Value> {
        let Value::Struct(id, fields) = self else { return None };
        let k = structs.get(*id)?.fields.iter().position(|(n, _)| n == name)?;
        Rc::make_mut(fields).get_mut(k)
    }

    /// The bytes of an array or slice of `u8`.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        self.elems()?.iter().map(|v| v.int().and_then(|b| u8::try_from(b).ok())).collect()
    }

    /// A view of elements `lo` up to `hi` of this array or slice, sharing
    /// its elements. The caller checked the range against the length.
    pub fn view(&self, lo: usize, hi: usize) -> Option<Value> {
        match self {
            Value::Array(all) | Value::List(all, ..) => Some(Value::Slice(Rc::clone(all), lo, hi)),
            Value::Slice(all, start, _) => {
                Some(Value::Slice(Rc::clone(all), start.checked_add(lo)?, start.checked_add(hi)?))
            }
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(..)
            | Value::Struct(..)
            | Value::Optional(_)
            | Value::Handle(_)
            | Value::Void => None,
        }
    }
}

impl Value {
    /// How many plain values this is made of, counting every element of
    /// every array in it: what it takes in memory once no copy shares it.
    /// An array's elements all have its type, so its first stands for all.
    pub fn weight(&self) -> u64 {
        match self {
            Value::Array(all) | Value::Slice(all, ..) | Value::List(all, ..) => {
                let each = all.first().map_or(1, Value::weight);
                each.saturating_mul(all.len() as u64)
            }
            Value::Struct(_, fields) | Value::Choice(_, Some(fields)) => {
                fields.iter().map(Value::weight).fold(1, u64::saturating_add)
            }
            Value::Optional(Some(v)) => v.weight(),
            Value::Int(_)
            | Value::F32(_)
            | Value::F64(_)
            | Value::Bool(_)
            | Value::Choice(_, None)
            | Value::Optional(None)
            | Value::Handle(_)
            | Value::Void => 1,
        }
    }
}

/// An array of bytes, as `bytes_of` makes.
pub fn byte_array(bytes: &[u8]) -> Value {
    Value::Array(Rc::new(bytes.iter().map(|b| Value::Int(i128::from(*b))).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_share_until_written() {
        let a = byte_array(b"abc");
        let mut b = a.clone();
        if let Some(e) = b.elems_mut().and_then(|e| e.get_mut(0)) {
            *e = Value::Int(122);
        }
        assert_eq!(a.bytes(), Some(b"abc".to_vec()));
        assert_eq!(b.bytes(), Some(b"zbc".to_vec()));
    }

    #[test]
    fn views_see_part_of_an_array() {
        let a = byte_array(b"hello");
        let v = a.view(1, 4).unwrap();
        assert_eq!(v.bytes(), Some(b"ell".to_vec()));
        let w = v.view(1, 2).unwrap();
        assert_eq!(w.bytes(), Some(b"l".to_vec()));
        assert_eq!(Value::Int(1).view(0, 0).map(|_| ()), None);
    }

    #[test]
    fn a_value_is_32_bytes() {
        // rust/README.md counts the array limit in bytes with this.
        assert_eq!(std::mem::size_of::<Value>(), 32);
    }

    #[test]
    fn weight_counts_nested_elements() {
        let row = byte_array(&[0; 8]);
        let grid = Value::Array(Rc::new(vec![row; 4]));
        assert_eq!(grid.weight(), 32);
        assert_eq!(Value::Int(1).weight(), 1);
    }

    #[test]
    fn widened_floats_read_as_f64() {
        assert_eq!(Value::F32(0.1).f64(), Some(f64::from(0.1f32)));
        assert_eq!(Value::F64(0.5).f32(), None);
    }
}
