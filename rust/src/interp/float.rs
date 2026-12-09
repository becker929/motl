//! Floats beyond plain arithmetic: the math operations of SPEC.md section
//! 6, and the text `print_f32` and `print_f64` write.
//!
//! The math operations that aren't exactly rounded (`sine` and the rest)
//! give what the platform's C library gives. Rust's `f64::sin`, `f32::sin`
//! and the others call the same functions the runtime does (`sin`, `sinf`,
//! ...), so the interpreter and the compiled C agree bit for bit. (The
//! runtime calls them out of line, in `motl_rt.c`, so that clang can't fold
//! them or merge a sine and a cosine into one `sincos`.)

/// A float type's math operations, as the runtime writes them.
pub trait Math: Copy + PartialEq + PartialOrd {
    fn is_nan(self) -> bool;
    fn is_sign_negative(self) -> bool;
    /// A math operation of one argument, by its MotL name.
    fn unary(self, name: &str) -> Option<Self>;
    fn power(self, exponent: Self) -> Self;
}

macro_rules! math {
    ($t:ty) => {
        impl Math for $t {
            fn is_nan(self) -> bool {
                <$t>::is_nan(self)
            }
            fn is_sign_negative(self) -> bool {
                <$t>::is_sign_negative(self)
            }
            fn unary(self, name: &str) -> Option<Self> {
                Some(match name {
                    "square_root" => self.sqrt(),
                    "sine" => self.sin(),
                    "cosine" => self.cos(),
                    "tangent" => self.tan(),
                    "hyperbolic_tangent" => self.tanh(),
                    "exponential" => self.exp(),
                    "logarithm" => self.ln(),
                    "logarithm_10" => self.log10(),
                    "floor" => self.floor(),
                    "ceiling" => self.ceil(),
                    // C's `rint`: to nearest, ties to even
                    "round" => self.round_ties_even(),
                    "absolute" => self.abs(),
                    _ => return None,
                })
            }
            fn power(self, exponent: Self) -> Self {
                self.powf(exponent)
            }
        }
    };
}

math!(f32);
math!(f64);

/// `minimum(a, b)`: a NaN argument gives NaN (the first, if both are), and
/// −0.0 is less than 0.0.
pub fn minimum<T: Math>(a: T, b: T) -> T {
    if a.is_nan() {
        return a;
    }
    if b.is_nan() {
        return b;
    }
    if a == b {
        return if a.is_sign_negative() { a } else { b };
    }
    if a < b {
        a
    } else {
        b
    }
}

/// `maximum(a, b)`: as `minimum`, the other way.
pub fn maximum<T: Math>(a: T, b: T) -> T {
    if a.is_nan() {
        return a;
    }
    if b.is_nan() {
        return b;
    }
    if a == b {
        return if a.is_sign_negative() { b } else { a };
    }
    if a > b {
        a
    } else {
        b
    }
}

/// The fewest significant digits, 1 to 17 (1 to 9 when `single`), whose
/// correctly rounded value reads back as `x`, which is finite and
/// positive: the digits, and the power of ten of the first. As the
/// runtime's `shortest_digits`, which tries `%.*e` with each precision:
/// Rust's `{:.*e}` rounds the same way, to nearest with ties to even.
fn shortest_digits(x: f64, single: bool) -> (Vec<u8>, i32) {
    let most = if single { 9 } else { 17 };
    let mut text = String::new();
    for p in 0..most {
        text = format!("{x:.p$e}");
        let back = if single { text.parse::<f32>().ok().map(f64::from) } else { text.parse::<f64>().ok() };
        // `x` came from an `f32` when `single`, so it is exactly one.
        if back == Some(x) {
            break;
        }
    }
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text.as_str(), "0"));
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    (digits, exponent.parse().unwrap_or(0))
}

/// What `print_f64` writes for `x`, or with `single`, what `print_f32`
/// writes for the `f32` that widened to `x` (SPEC.md section 6, "Printing
/// floats").
pub fn text(x: f64, single: bool) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    let mut out = String::new();
    if x.is_sign_negative() {
        out.push('-');
    }
    let x = x.abs();
    if x == f64::INFINITY {
        out.push_str("infinity");
        return out;
    }
    if x == 0.0 {
        out.push_str("0.0");
        return out;
    }
    let (digits, e) = shortest_digits(x, single);
    let digit = |i: i32| usize::try_from(i).ok().and_then(|i| digits.get(i)).map_or('0', |d| char::from(*d));
    let n = i32::try_from(digits.len()).unwrap_or(0);
    if e > -7 && e < 21 {
        if e >= 0 {
            // the digits before the point, padded with zeros
            out.extend((0..=e).map(digit));
            out.push('.');
            if n > e + 1 {
                out.extend((e + 1..n).map(digit));
            } else {
                out.push('0');
            }
        } else {
            out.push_str("0.");
            out.extend((0..-e - 1).map(|_| '0'));
            out.extend((0..n).map(digit));
        }
        return out;
    }
    out.push(digit(0));
    if n > 1 {
        out.push('.');
        out.extend((1..n).map(digit));
    }
    out.push('e');
    out.push_str(&e.to_string());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_as_the_spec_says() {
        let f64s: &[(f64, &str)] = &[
            (1.0, "1.0"),
            (0.5, "0.5"),
            (-12.25, "-12.25"),
            (0.000001, "0.000001"),
            (1e20, "100000000000000000000.0"),
            (1e21, "1e21"),
            (1.5e-7, "1.5e-7"),
            (-2.5e300, "-2.5e300"),
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (f64::NAN, "nan"),
            (-f64::NAN, "nan"),
            (f64::INFINITY, "infinity"),
            (f64::NEG_INFINITY, "-infinity"),
            (0.1, "0.1"),
            (1.0 / 3.0, "0.3333333333333333"),
            (f64::MAX, "1.7976931348623157e308"),
            (5e-324, "5e-324"),
            (123456.0, "123456.0"),
        ];
        for (x, want) in f64s {
            assert_eq!(text(*x, false), *want, "{x:e}");
        }
        assert_eq!(text(f64::from(0.1f32), true), "0.1");
        assert_eq!(text(f64::from(16_777_216.0f32), true), "16777216.0");
        assert_eq!(text(f64::from(f32::MAX), true), "3.4028235e38");
        // A tie at 8 digits: the runtime's printf breaks it to even.
        assert_eq!(text(2_097_152.25, true), "2097152.2");
    }

    #[test]
    fn minimum_and_maximum_on_nan_and_zeros() {
        let nan = f64::from_bits(0x7ff8_0000_0000_0001);
        assert_eq!(minimum(nan, 1.0).to_bits(), nan.to_bits());
        assert_eq!(maximum(1.0, nan).to_bits(), nan.to_bits());
        assert_eq!(minimum(0.0f64, -0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(maximum(-0.0f64, 0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(minimum(2.0f32, 1.0), 1.0);
        assert_eq!(maximum(2.0f32, 1.0), 2.0);
    }

    #[test]
    fn round_is_ties_to_even() {
        assert_eq!(2.5f64.unary("round"), Some(2.0));
        assert_eq!(3.5f32.unary("round"), Some(4.0));
        assert_eq!((-0.5f64).unary("round").map(f64::to_bits), Some((-0.0f64).to_bits()));
    }
}
