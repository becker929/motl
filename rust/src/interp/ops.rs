//! The operations of SPEC.md section 6 and the conversions of section 5.1,
//! on values. Integers trap where the spec's table says they do; floats
//! follow IEEE 754 in their own width, with one rounding per operation.
//!
//! Integer values are exact (`i128`), so every result is computed exactly
//! first and then checked against its type's range.

use std::rc::Rc;

use super::float::{self, Math};
use super::value::Value;
use crate::ast::Conversion;
use crate::types::{IntK, Type};

/// Why an operation gave no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A trap, by its kind (SPEC.md section 10).
    Trap(&'static str),
    /// Values of types the checker would never let through: a bug in the
    /// interpreter.
    Bug,
}

pub type Op<T> = Result<T, Fault>;

const OVERFLOW: Fault = Fault::Trap("overflow");
const DIVIDE_BY_ZERO: Fault = Fault::Trap("divide_by_zero");
const SHIFT_RANGE: Fault = Fault::Trap("shift_range");
const CONVERSION: Fault = Fault::Trap("conversion");

fn int(v: &Value) -> Op<i128> {
    v.int().ok_or(Fault::Bug)
}

fn f32_of(v: &Value) -> Op<f32> {
    v.f32().ok_or(Fault::Bug)
}

fn f64_of(v: &Value) -> Op<f64> {
    v.f64().ok_or(Fault::Bug)
}

/// `v` if it is in the range of `k`, else the trap `fault`.
fn fit(k: IntK, v: i128, fault: Fault) -> Op<i128> {
    if v < k.min_value() || v > k.max_value() {
        Err(fault)
    } else {
        Ok(v)
    }
}

/// The low bits of `v` as a value of `k`, in two's complement.
pub fn wrap(k: IntK, v: i128) -> i128 {
    let bits = k.bits();
    let low = (v as u128) & (u128::MAX >> (128 - bits));
    if k.signed() && low >> (bits - 1) == 1 {
        (low as i128) - (1i128 << bits)
    } else {
        low as i128
    }
}

/// An operation on two integers of type `k`.
fn int_binary(name: &str, k: IntK, a: i128, b: i128) -> Op<i128> {
    match name {
        "add" => fit(k, a.checked_add(b).ok_or(OVERFLOW)?, OVERFLOW),
        "subtract" => fit(k, a.checked_sub(b).ok_or(OVERFLOW)?, OVERFLOW),
        "multiply" => fit(k, a.checked_mul(b).ok_or(OVERFLOW)?, OVERFLOW),
        "divide_truncate" | "divide_floor" | "remainder" | "modulo" if b == 0 => Err(DIVIDE_BY_ZERO),
        // i128 division truncates toward zero, as C's does.
        "divide_truncate" => fit(k, a.checked_div(b).ok_or(OVERFLOW)?, OVERFLOW),
        "divide_floor" => {
            let q = a.checked_div(b).ok_or(OVERFLOW)?;
            let r = a.checked_rem(b).ok_or(OVERFLOW)?;
            let q = if r != 0 && ((r < 0) != (b < 0)) { q.checked_sub(1).ok_or(OVERFLOW)? } else { q };
            fit(k, q, OVERFLOW)
        }
        // The sign of the dividend; the minimum value and -1 give 0.
        "remainder" => a.checked_rem(b).ok_or(OVERFLOW),
        // The sign of the divisor.
        "modulo" => {
            let r = a.checked_rem(b).ok_or(OVERFLOW)?;
            if r != 0 && ((r < 0) != (b < 0)) {
                r.checked_add(b).ok_or(OVERFLOW)
            } else {
                Ok(r)
            }
        }
        "wrap_add" => Ok(wrap(k, a.wrapping_add(b))),
        "wrap_subtract" => Ok(wrap(k, a.wrapping_sub(b))),
        "wrap_multiply" => Ok(wrap(k, a.wrapping_mul(b))),
        "minimum" => Ok(a.min(b)),
        "maximum" => Ok(a.max(b)),
        "bit_and" => Ok(a & b),
        "bit_or" => Ok(a | b),
        "bit_exclusive_or" => Ok(a ^ b),
        "shift_left" | "shift_right" if b < 0 || b >= i128::from(k.bits()) => Err(SHIFT_RANGE),
        // Shifted as a u128, so the bits shifted out of the type drop.
        "shift_left" => Ok(wrap(k, ((a as u128) << b) as i128)),
        "shift_right" => Ok(a >> b),
        _ => Err(Fault::Bug),
    }
}

macro_rules! float_ops {
    ($name:ident, $t:ty, $get:ident, $make:path) => {
        /// An operation on floats of one width, rounded once, or a math
        /// operation, as the C library gives it.
        fn $name(name: &str, args: &[Value]) -> Op<Value> {
            let x = |i: usize| args.get(i).ok_or(Fault::Bug).and_then($get);
            let v: $t = match name {
                "add" => x(0)? + x(1)?,
                "subtract" => x(0)? - x(1)?,
                "multiply" => x(0)? * x(1)?,
                "divide" => x(0)? / x(1)?,
                "negate" => -x(0)?,
                "fused_multiply_add" => x(0)?.mul_add(x(1)?, x(2)?),
                "power" => x(0)?.power(x(1)?),
                "minimum" => float::minimum(x(0)?, x(1)?),
                "maximum" => float::maximum(x(0)?, x(1)?),
                _ => match args {
                    [a] => $get(a)?.unary(name).ok_or(Fault::Bug)?,
                    _ => return compare(name, args),
                },
            };
            Ok($make(v))
        }
    };
}

float_ops!(f32_op, f32, f32_of, Value::F32);
float_ops!(f64_op, f64, f64_of, Value::F64);

/// `equal` and the comparisons, on any two values of one type.
fn compare(name: &str, args: &[Value]) -> Op<Value> {
    let (Some(a), Some(b)) = (args.first(), args.get(1)) else { return Err(Fault::Bug) };
    let ordering = match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.partial_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.partial_cmp(y),
        (Value::Choice(x, _), Value::Choice(y, _)) => x.partial_cmp(y),
        // Floats compare by IEEE: NaN is unordered, even with itself.
        // Widening to f64 changes no order.
        _ => f64_of(a)?.partial_cmp(&f64_of(b)?),
    };
    use std::cmp::Ordering::{Equal, Greater, Less};
    let result = match name {
        "equal" => ordering == Some(Equal),
        "not_equal" => ordering != Some(Equal),
        "less" => ordering == Some(Less),
        "less_or_equal" => matches!(ordering, Some(Less | Equal)),
        "greater" => ordering == Some(Greater),
        "greater_or_equal" => matches!(ordering, Some(Greater | Equal)),
        _ => return Err(Fault::Bug),
    };
    Ok(Value::Bool(result))
}

/// An operation whose arguments share the type `t` (SPEC.md section 6),
/// other than `and`, `or`, `not` and `expect_equal`.
pub fn shared(name: &str, t: &Type, args: &[Value]) -> Op<Value> {
    match t {
        Type::Int(k) | Type::Number(_, k) => match (name, args) {
            ("negate", [a]) => Ok(Value::Int(fit(*k, int(a)?.checked_neg().ok_or(OVERFLOW)?, OVERFLOW)?)),
            ("absolute", [a]) => Ok(Value::Int(fit(*k, int(a)?.checked_abs().ok_or(OVERFLOW)?, OVERFLOW)?)),
            ("bit_not", [a]) => Ok(Value::Int(wrap(*k, !int(a)?))),
            ("equal" | "not_equal" | "less" | "less_or_equal" | "greater" | "greater_or_equal", _) => {
                compare(name, args)
            }
            (_, [a, b]) => Ok(Value::Int(int_binary(name, *k, int(a)?, int(b)?)?)),
            _ => Err(Fault::Bug),
        },
        Type::F32 => f32_op(name, args),
        Type::F64 => f64_op(name, args),
        Type::Bool | Type::Enum(_) => compare(name, args),
        Type::Array(..)
        | Type::Slice(_)
        | Type::Optional(_)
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
        | Type::Unknown => Err(Fault::Bug),
    }
}

/// A float, rounded toward zero, as an integer of `k`; NaN, the
/// infinities and results that don't fit trap `conversion`.
fn float_to_int(k: IntK, x: f64) -> Op<i128> {
    if !x.is_finite() {
        return Err(CONVERSION);
    }
    // Exact: the value is a whole number, and anything outside i128
    // saturates to a value no integer type holds.
    fit(k, x.trunc() as i128, CONVERSION)
}

/// `convert`, `truncate` or `bitcast` of `v` from `from` to `to` (SPEC.md
/// section 5.1). `variants` is the number of variants of `to`, for a choice.
pub fn convert(kind: Conversion, from: &Type, to: &Type, v: &Value, variants: usize) -> Op<Value> {
    use Conversion::{As, Bitcast, Truncate};
    let out = match (kind, from, to) {
        (As, Type::Enum(_), Type::Int(k)) => Value::Int(fit(*k, i128::from(v.choice().ok_or(Fault::Bug)?), CONVERSION)?),
        (As, Type::Int(_), Type::Enum(_)) => {
            let i = int(v)?;
            if i < 0 || usize::try_from(i).map_or(true, |i| i >= variants) {
                return Err(CONVERSION);
            }
            Value::Choice(u32::try_from(i).map_err(|_| CONVERSION)?, None)
        }
        (As, Type::Int(_), Type::Int(k)) => Value::Int(fit(*k, int(v)?, CONVERSION)?),
        (Truncate | Bitcast, Type::Int(_), Type::Int(k)) => Value::Int(wrap(*k, int(v)?)),
        // Integer to float: the nearest float, ties to even; `convert`
        // traps unless that float is the integer itself.
        (As | Truncate, Type::Int(_), Type::F32) => {
            let i = int(v)?;
            let x = match (i64::try_from(i), u64::try_from(i)) {
                (Ok(s), _) => s as f32,
                (_, Ok(u)) => u as f32,
                (Err(_), Err(_)) => return Err(Fault::Bug),
            };
            if kind == As && x as i128 != i {
                return Err(CONVERSION);
            }
            Value::F32(x)
        }
        (As | Truncate, Type::Int(_), Type::F64) => {
            let i = int(v)?;
            let x = match (i64::try_from(i), u64::try_from(i)) {
                (Ok(s), _) => s as f64,
                (_, Ok(u)) => u as f64,
                (Err(_), Err(_)) => return Err(Fault::Bug),
            };
            if kind == As && x as i128 != i {
                return Err(CONVERSION);
            }
            Value::F64(x)
        }
        (As | Truncate, Type::F32 | Type::F64, Type::Int(k)) => {
            let x = f64_of(v)?;
            let i = float_to_int(*k, x)?;
            if kind == As && x.trunc() != x {
                return Err(CONVERSION);
            }
            Value::Int(i)
        }
        (As, Type::F32, Type::F64) => Value::F64(f64_of(v)?),
        // f64 to f32: the nearest, ties to even, an infinity past the
        // largest. `convert` traps unless the value is unchanged; NaN
        // converts to NaN.
        (As | Truncate, Type::F64, Type::F32) => {
            let x = f64_of(v)?;
            let r = x as f32;
            if kind == As && !x.is_nan() && f64::from(r) != x {
                return Err(CONVERSION);
            }
            Value::F32(r)
        }
        (Bitcast, Type::F32, Type::Int(k)) => Value::Int(wrap(*k, i128::from(f32_of(v)?.to_bits()))),
        (Bitcast, Type::F64, Type::Int(k)) => Value::Int(wrap(*k, i128::from(f64_of(v)?.to_bits()))),
        (Bitcast, Type::Int(_), Type::F32) => Value::F32(f32::from_bits(wrap(IntK::U32, int(v)?) as u32)),
        (Bitcast, Type::Int(_), Type::F64) => Value::F64(f64::from_bits(wrap(IntK::U64, int(v)?) as u64)),
        _ => return Err(Fault::Bug),
    };
    Ok(out)
}

/// `count` copies of `value`, as `fill` makes them.
pub fn fill(value: Value, count: usize) -> Value {
    Value::Array(Rc::new(vec![value; count]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::IntK::*;

    fn op(name: &str, k: IntK, a: i128, b: i128) -> Op<i128> {
        shared(name, &Type::Int(k), &[Value::Int(a), Value::Int(b)]).map(|v| v.int().unwrap())
    }

    #[test]
    fn checked_arithmetic_traps_at_the_edges() {
        assert_eq!(op("add", I8, 127, 1), Err(OVERFLOW));
        assert_eq!(op("add", I8, 126, 1), Ok(127));
        assert_eq!(op("subtract", U8, 0, 1), Err(OVERFLOW));
        assert_eq!(op("multiply", I64, i128::from(i64::MAX), 2), Err(OVERFLOW));
        assert_eq!(op("multiply", U64, i128::from(u64::MAX), i128::from(u64::MAX)), Err(OVERFLOW));
        assert_eq!(op("multiply", I64, i128::from(i64::MIN), 1), Ok(i128::from(i64::MIN)));
        let neg = |k, a| shared("negate", &Type::Int(k), &[Value::Int(a)]).map(|v| v.int().unwrap());
        assert_eq!(neg(I32, i128::from(i32::MIN)), Err(OVERFLOW));
        assert_eq!(neg(I32, 5), Ok(-5));
    }

    #[test]
    fn division_traps_and_rounds() {
        assert_eq!(op("divide_truncate", I64, 7, 0), Err(DIVIDE_BY_ZERO));
        assert_eq!(op("modulo", U8, 7, 0), Err(DIVIDE_BY_ZERO));
        assert_eq!(op("divide_truncate", I8, -128, -1), Err(OVERFLOW));
        assert_eq!(op("divide_floor", I64, i128::from(i64::MIN), -1), Err(OVERFLOW));
        assert_eq!(op("divide_truncate", I64, -7, 2), Ok(-3));
        assert_eq!(op("divide_floor", I64, -7, 2), Ok(-4));
        assert_eq!(op("divide_floor", I64, 7, -2), Ok(-4));
        assert_eq!(op("divide_floor", I64, -8, 2), Ok(-4));
        assert_eq!(op("remainder", I64, -7, 2), Ok(-1));
        assert_eq!(op("modulo", I64, -7, 2), Ok(1));
        assert_eq!(op("modulo", I64, 7, -2), Ok(-1));
        assert_eq!(op("remainder", I8, -128, -1), Ok(0));
        assert_eq!(op("modulo", I64, i128::from(i64::MIN), -1), Ok(0));
    }

    #[test]
    fn wrapping_bits_and_shifts() {
        assert_eq!(op("wrap_add", I8, 127, 1), Ok(-128));
        assert_eq!(op("wrap_subtract", U16, 0, 1), Ok(65535));
        assert_eq!(op("wrap_multiply", U64, i128::from(u64::MAX), i128::from(u64::MAX)), Ok(1));
        assert_eq!(op("wrap_multiply", I64, i128::from(i64::MIN), -1), Ok(i128::from(i64::MIN)));
        assert_eq!(op("shift_left", U8, 0xff, 4), Ok(0xf0));
        assert_eq!(op("shift_left", U64, 1, 63), Ok(1i128 << 63));
        assert_eq!(op("shift_left", U8, 1, 8), Err(SHIFT_RANGE));
        assert_eq!(op("shift_right", U32, 1, 32), Err(SHIFT_RANGE));
        assert_eq!(op("shift_right", U32, 0x80, 7), Ok(1));
        let not = shared("bit_not", &Type::Int(U16), &[Value::Int(1)]).map(|v| v.int().unwrap());
        assert_eq!(not, Ok(0xfffe));
        assert_eq!(op("bit_exclusive_or", U8, 0b1100, 0b1010), Ok(0b0110));
    }

    #[test]
    fn floats_round_once_in_their_width() {
        let f = |name, a: f32, b: f32| shared(name, &Type::F32, &[Value::F32(a), Value::F32(b)]).unwrap().f32().unwrap();
        assert_eq!(f("add", 0.1, 0.2), 0.1f32 + 0.2f32);
        assert!(f("divide", 0.0, 0.0).is_nan());
        assert_eq!(f("divide", 1.0, 0.0), f32::INFINITY);
        let fma = shared("fused_multiply_add", &Type::F64, &[Value::F64(0.1), Value::F64(10.0), Value::F64(-1.0)]);
        assert_eq!(fma.unwrap().f64(), Some(0.1f64.mul_add(10.0, -1.0)));
        assert_ne!(0.1f64.mul_add(10.0, -1.0), 0.1f64 * 10.0 - 1.0, "one rounding, not two");
        let lt = shared("less", &Type::F64, &[Value::F64(f64::NAN), Value::F64(1.0)]).unwrap();
        assert_eq!(lt.boolean(), Some(false));
        let ne = shared("not_equal", &Type::F64, &[Value::F64(f64::NAN), Value::F64(f64::NAN)]).unwrap();
        assert_eq!(ne.boolean(), Some(true));
    }

    fn conv(kind: Conversion, from: Type, to: Type, v: Value) -> Op<Value> {
        convert(kind, &from, &to, &v, 3)
    }

    #[test]
    fn integer_conversions() {
        use Conversion::*;
        let i = |r: Op<Value>| r.map(|v| v.int().unwrap());
        assert_eq!(i(conv(As, Type::Int(I64), Type::Int(U8), Value::Int(256))), Err(CONVERSION));
        assert_eq!(i(conv(As, Type::Int(I64), Type::Int(U8), Value::Int(-1))), Err(CONVERSION));
        assert_eq!(i(conv(As, Type::Int(I64), Type::Int(U8), Value::Int(255))), Ok(255));
        assert_eq!(i(conv(Truncate, Type::Int(I64), Type::Int(U8), Value::Int(-1))), Ok(255));
        assert_eq!(i(conv(Truncate, Type::Int(U16), Type::Int(I8), Value::Int(0x80))), Ok(-128));
        assert_eq!(i(conv(Bitcast, Type::Int(U32), Type::Int(I32), Value::Int(0xffff_ffff))), Ok(-1));
        assert_eq!(i(conv(As, Type::Int(I64), Type::Enum(9), Value::Int(3))).ok(), None);
        assert_eq!(conv(As, Type::Int(I64), Type::Enum(9), Value::Int(3)).err(), Some(CONVERSION));
        assert_eq!(conv(As, Type::Int(I64), Type::Enum(9), Value::Int(2)).unwrap().choice(), Some(2));
        assert_eq!(i(conv(As, Type::Enum(9), Type::Int(U8), Value::Choice(2, None))), Ok(2));
    }

    #[test]
    fn float_conversions() {
        use Conversion::*;
        let i = |r: Op<Value>| r.map(|v| v.int().unwrap());
        // float to integer
        assert_eq!(i(conv(As, Type::F64, Type::Int(I64), Value::F64(2.5))), Err(CONVERSION));
        assert_eq!(i(conv(Truncate, Type::F64, Type::Int(I64), Value::F64(-2.5))), Ok(-2));
        assert_eq!(i(conv(Truncate, Type::F64, Type::Int(U8), Value::F64(-0.5))), Ok(0));
        assert_eq!(i(conv(Truncate, Type::F64, Type::Int(U8), Value::F64(256.0))), Err(CONVERSION));
        assert_eq!(i(conv(Truncate, Type::F64, Type::Int(I64), Value::F64(9_223_372_036_854_775_808.0))), Err(CONVERSION));
        assert_eq!(i(conv(Truncate, Type::F64, Type::Int(I64), Value::F64(-9_223_372_036_854_775_808.0))), Ok(i128::from(i64::MIN)));
        assert_eq!(i(conv(Truncate, Type::F32, Type::Int(I32), Value::F32(f32::NAN))), Err(CONVERSION));
        assert_eq!(i(conv(As, Type::F32, Type::Int(U64), Value::F32(f32::INFINITY))), Err(CONVERSION));
        // integer to float
        let big = (1i128 << 24) + 1;
        assert_eq!(conv(As, Type::Int(I64), Type::F32, Value::Int(big)).err(), Some(CONVERSION));
        assert_eq!(conv(Truncate, Type::Int(I64), Type::F32, Value::Int(big)).unwrap().f32(), Some(16_777_216.0));
        assert_eq!(conv(As, Type::Int(U64), Type::F64, Value::Int(i128::from(u64::MAX))).err(), Some(CONVERSION));
        assert_eq!(conv(As, Type::Int(I64), Type::F64, Value::Int(-3)).unwrap().f64(), Some(-3.0));
        // between floats
        assert_eq!(conv(As, Type::F64, Type::F32, Value::F64(0.1)).err(), Some(CONVERSION));
        assert_eq!(conv(As, Type::F64, Type::F32, Value::F64(1e39)).err(), Some(CONVERSION));
        assert_eq!(conv(Truncate, Type::F64, Type::F32, Value::F64(1e39)).unwrap().f32(), Some(f32::INFINITY));
        assert!(conv(As, Type::F64, Type::F32, Value::F64(f64::NAN)).unwrap().f32().unwrap().is_nan());
        assert_eq!(conv(As, Type::F32, Type::F64, Value::F32(0.1)).unwrap().f64(), Some(f64::from(0.1f32)));
        // bits
        assert_eq!(i(conv(Bitcast, Type::F32, Type::Int(U32), Value::F32(1.0))), Ok(0x3f80_0000));
        assert_eq!(i(conv(Bitcast, Type::F64, Type::Int(I64), Value::F64(-0.0))), Ok(i128::from(i64::MIN)));
        let nan = conv(Bitcast, Type::Int(U32), Type::F32, Value::Int(0x7f80_0001)).unwrap();
        assert_eq!(nan.f32().map(f32::to_bits), Some(0x7f80_0001), "a signaling NaN keeps its bits");
    }
}
