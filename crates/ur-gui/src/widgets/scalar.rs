//! Numbers of all types, and how they become text and back.
//!
//! Ported from `imgui_widgets.cpp`, "Data Type and Data Formatting Helpers". Upstream passes
//! pointers along with the type of what they point to. Here [`Scalar`] converts each type to a
//! [`Number`], which the widgets calculate with.

use std::fmt::Write;
use std::ops::{Bound, RangeBounds};

mod sealed {
    pub trait Sealed {}
}

/// A number of any type, without loss.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(crate) enum Number {
    Int(i128),
    Float(f64),
}

impl Number {
    pub fn to_f64(self) -> f64 {
        match self {
            Self::Int(v) => v as f64,
            Self::Float(v) => v,
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, Self::Float(_))
    }

    /// The sum with the type of this one, rounded towards zero if necessary.
    pub fn add(self, other: Self) -> Self {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Self::Int(a.saturating_add(b)),
            (Self::Int(a), Self::Float(b)) => Self::Int(a.saturating_add(b as i128)),
            (Self::Float(a), b) => Self::Float(a + b.to_f64()),
        }
    }

    pub fn negate(self) -> Self {
        match self {
            Self::Int(v) => Self::Int(-v),
            Self::Float(v) => Self::Float(-v),
        }
    }
}

/// A type of number that sliders and the like can change: all integers up to 64 bits, `f32` and
/// `f64`.
pub trait Scalar:
    sealed::Sealed + Copy + PartialEq + PartialOrd + Default + Send + 'static
{
    /// How values are shown unless a widget is told otherwise.
    const FORMAT: &'static str;
    #[doc(hidden)]
    const IS_FLOAT: bool;
    #[doc(hidden)]
    const LOWEST: Self;
    #[doc(hidden)]
    const HIGHEST: Self;
    /// What the buttons of an [`InputNumber`](crate::InputNumber) change it by, and what if Ctrl is held.
    #[doc(hidden)]
    const STEPS: Option<(Self, Self)>;

    #[doc(hidden)]
    fn to_float(self) -> f64;
    /// Only for integers.
    #[doc(hidden)]
    fn to_int(self) -> i128;
    #[doc(hidden)]
    fn from_float(v: f64) -> Self;
    /// The closest possible value.
    #[doc(hidden)]
    fn from_int(v: i128) -> Self;
}

macro_rules! integers {
    ($($ty:ty)*) => {$(
        impl sealed::Sealed for $ty {}
        impl Scalar for $ty {
            const FORMAT: &'static str = "%d";
            const IS_FLOAT: bool = false;
            const LOWEST: Self = <$ty>::MIN;
            const HIGHEST: Self = <$ty>::MAX;
            const STEPS: Option<(Self, Self)> = Some((1, 100));

            fn to_float(self) -> f64 {
                self as f64
            }
            fn to_int(self) -> i128 {
                self as i128
            }
            fn from_float(v: f64) -> Self {
                v as $ty
            }
            fn from_int(v: i128) -> Self {
                v.clamp(<$ty>::MIN as i128, <$ty>::MAX as i128) as $ty
            }
        }
    )*};
}

macro_rules! floats {
    ($($ty:ty, $format:literal;)*) => {$(
        impl sealed::Sealed for $ty {}
        impl Scalar for $ty {
            const FORMAT: &'static str = $format;
            const IS_FLOAT: bool = true;
            const LOWEST: Self = <$ty>::MIN;
            const HIGHEST: Self = <$ty>::MAX;
            const STEPS: Option<(Self, Self)> = None;

            fn to_float(self) -> f64 {
                self as f64
            }
            fn to_int(self) -> i128 {
                self as i128
            }
            fn from_float(v: f64) -> Self {
                v as $ty
            }
            fn from_int(v: i128) -> Self {
                v as $ty
            }
        }
    )*};
}

integers!(i8 u8 i16 u16 i32 u32 i64 u64 isize usize);
floats! {
    f32, "%.3f";
    f64, "%.6f";
}

pub(crate) fn to_number<T: Scalar>(v: T) -> Number {
    if T::IS_FLOAT {
        Number::Float(v.to_float())
    } else {
        Number::Int(v.to_int())
    }
}

pub(crate) fn from_number<T: Scalar>(v: Number) -> T {
    match v {
        Number::Int(v) => T::from_int(v),
        Number::Float(v) => T::from_float(v),
    }
}

/// What a widget for numbers can edit: a [`Scalar`], or an array of them, which are shown next to
/// each other.
pub trait ScalarValue: sealed::Sealed {
    type Item: Scalar;

    #[doc(hidden)]
    fn components(&mut self) -> &mut [Self::Item];
}

impl<T: Scalar> ScalarValue for T {
    type Item = T;

    fn components(&mut self) -> &mut [T] {
        std::slice::from_mut(self)
    }
}

impl<T: Scalar, const N: usize> sealed::Sealed for [T; N] {}

impl<T: Scalar, const N: usize> ScalarValue for [T; N] {
    type Item = T;

    fn components(&mut self) -> &mut [T] {
        self
    }
}

/// The ends of a range that includes them, as far as it has any.
pub(crate) fn limits_of<T: Scalar>(range: &impl RangeBounds<T>) -> (Option<T>, Option<T>) {
    let get = |bound: Bound<&T>| match bound {
        Bound::Included(v) | Bound::Excluded(v) => Some(*v),
        Bound::Unbounded => None,
    };
    (get(range.start_bound()), get(range.end_bound()))
}

/// How a number is written: `printf`'s `"%.3f"` with any text before and after it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NumberFormat<'a> {
    prefix: &'a str,
    suffix: &'a str,
    /// `None` if the format shows no number at all.
    spec: Option<Spec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    zero: bool,
    alternate: bool,
    width: usize,
    precision: Option<usize>,
    conversion: u8,
}

impl<'a> NumberFormat<'a> {
    pub fn parse(format: &'a str) -> Self {
        let none = Self {
            prefix: format,
            suffix: "",
            spec: None,
        };
        let bytes = format.as_bytes();
        let mut start = 0;
        loop {
            match bytes[start..].iter().position(|b| *b == b'%') {
                None => return none,
                Some(at) if bytes.get(start + at + 1) == Some(&b'%') => start += at + 2,
                Some(at) => {
                    start += at;
                    break;
                }
            }
        }
        let mut spec = Spec {
            left: false,
            plus: false,
            space: false,
            zero: false,
            alternate: false,
            width: 0,
            precision: None,
            conversion: b'd',
        };
        let mut i = start + 1;
        while let Some(byte) = bytes.get(i) {
            match byte {
                b'-' => spec.left = true,
                b'+' => spec.plus = true,
                b' ' => spec.space = true,
                b'0' => spec.zero = true,
                b'#' => spec.alternate = true,
                _ => break,
            }
            i += 1;
        }
        let number = |i: &mut usize| {
            let mut value = 0;
            while let Some(digit) = bytes.get(*i).filter(|b| b.is_ascii_digit()) {
                value = (value * 10 + usize::from(digit - b'0')).min(99);
                *i += 1;
            }
            value
        };
        spec.width = number(&mut i);
        if bytes.get(i) == Some(&b'.') {
            i += 1;
            spec.precision = Some(number(&mut i));
        }
        // How long the type is, which is known.
        while matches!(
            bytes.get(i),
            Some(b'h' | b'l' | b'j' | b'z' | b't' | b'L' | b'I')
        ) {
            i += 1;
        }
        let Some(conversion) = bytes.get(i).filter(|b| b"diuxXeEfFgG".contains(b)) else {
            return none;
        };
        spec.conversion = *conversion;
        Self {
            prefix: &format[..start],
            suffix: &format[i + 1..],
            spec: Some(spec),
        }
    }

    /// The same number without the text around it.
    pub fn without_text(self) -> Self {
        Self {
            prefix: "",
            suffix: "",
            spec: self.spec,
        }
    }

    pub fn is_hexadecimal(&self) -> bool {
        self.spec
            .is_some_and(|spec| matches!(spec.conversion, b'x' | b'X'))
    }

    /// The number of decimal places. `None` if that depends on the number.
    pub fn precision(&self) -> Option<usize> {
        let spec = self.spec?;
        match spec.conversion {
            b'e' | b'E' | b'g' | b'G' if spec.precision.is_none() => None,
            b'e' | b'E' => None,
            _ => Some(spec.precision.unwrap_or(3)),
        }
    }

    /// Adds the number to `out`.
    pub fn write(&self, v: Number, out: &mut String) {
        push_text(self.prefix, out);
        if let Some(spec) = &self.spec {
            spec.write(v, out);
        }
        push_text(self.suffix, out);
    }

    /// The number as it is after writing and reading it.
    pub fn round(&self, v: f64, buffer: &mut String) -> f64 {
        let Some(spec) = &self.spec else {
            return v;
        };
        buffer.clear();
        spec.write(Number::Float(v), buffer);
        let rounded = buffer.trim().parse().unwrap_or(v);
        // No negative zero.
        if rounded == 0.0 { 0.0 } else { rounded }
    }

    /// Reads what someone has typed. What comes after the number is ignored, such as a unit.
    pub fn read(&self, text: &str, is_float: bool) -> Option<Number> {
        let text = text.trim_start();
        // In case the text before the number is there as well.
        let text = text.strip_prefix(self.prefix.trim()).unwrap_or(text);
        let text = text.trim_start();
        if is_float {
            let end = float_length(text);
            return text[..end].parse().ok().map(Number::Float);
        }
        let (negative, digits) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let radix = if self.is_hexadecimal() { 16 } else { 10 };
        let digits = if radix == 16 {
            let prefix = digits.strip_prefix("0x").or(digits.strip_prefix("0X"));
            prefix.unwrap_or(digits)
        } else {
            digits
        };
        let end = digits
            .find(|c: char| !c.is_digit(radix))
            .unwrap_or(digits.len());
        if end == 0 {
            return None;
        }
        // More digits than any type has are as good as its limit.
        let value = i128::from_str_radix(&digits[..end], radix).unwrap_or(i128::MAX);
        Some(Number::Int(if negative { -value } else { value }))
    }
}

/// `%%` stands for a percent sign.
fn push_text(text: &str, out: &mut String) {
    let mut rest = text;
    if !rest.as_bytes().contains(&b'%') {
        out.push_str(rest);
        return;
    }
    while let Some(at) = rest.find("%%") {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
}

/// How many bytes at the start of a text are a number.
fn float_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        let rest = &bytes[from.min(bytes.len())..];
        rest.iter().take_while(|b| b.is_ascii_digit()).count()
    };
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(i);
    i += whole;
    let mut fraction = 0;
    if bytes.get(i) == Some(&b'.') {
        fraction = digits(i + 1);
        i += 1 + fraction;
    }
    if whole + fraction == 0 {
        return 0;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(i + 1), Some(b'+' | b'-')));
        let exponent = digits(i + 1 + sign);
        if exponent > 0 {
            i += 1 + sign + exponent;
        }
    }
    i
}

/// Adds a number with at least this many digits. The formatting of the standard library can do more,
/// and takes several times as long.
fn push_number(v: u64, digits: usize, out: &mut String) {
    let mut buffer = [b'0'; 20];
    let mut start = buffer.len();
    let mut rest = v;
    while rest > 0 {
        start -= 1;
        buffer[start] = b'0' + (rest % 10) as u8;
        rest /= 10;
    }
    let start = start.min(buffer.len() - digits.min(buffer.len()));
    // These are digits.
    out.push_str(std::str::from_utf8(&buffer[start..]).unwrap_or_default());
}

/// Adds a positive number with this many digits after the point, if that can be done with whole
/// numbers and is exact. Otherwise it returns false and does nothing.
///
/// That is the case for all that was an `f32`: it has 24 bits, and 8 decimals add no more than 27.
fn push_fixed(v: f64, decimals: usize, out: &mut String) -> bool {
    const POWERS: [f64; 9] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8];
    let Some(&power) = POWERS.get(decimals) else {
        return false;
    };
    if v >= 1e9 || f64::from(v as f32) != v {
        return false;
    }
    // Rounds halves to the even number, as the standard library does.
    let scaled = v * power;
    let whole = scaled as u64;
    let rest = scaled - whole as f64;
    let up = rest > 0.5 || rest == 0.5 && whole % 2 == 1;
    let scaled = whole + u64::from(up);
    let power = power as u64;
    push_number(scaled / power, 1, out);
    if decimals > 0 {
        out.push('.');
        push_number(scaled % power, decimals, out);
    }
    true
}

impl Spec {
    fn write(&self, v: Number, out: &mut String) {
        let start = out.len();
        let is_integer = matches!(self.conversion, b'd' | b'i' | b'u' | b'x' | b'X');
        // Writing to a string does not fail.
        let _ = if is_integer {
            let v = match v {
                Number::Int(v) => v,
                Number::Float(v) => v as i128,
            };
            self.sign(v < 0, out);
            let v = v.unsigned_abs();
            let digits = self.precision.unwrap_or(1);
            match self.conversion {
                b'x' | b'X' if self.alternate => out.write_str("0x"),
                _ => Ok(()),
            }
            .and_then(|()| match self.conversion {
                b'd' | b'i' | b'u' if digits <= 1 && u64::try_from(v).is_ok() => {
                    push_number(v as u64, 1, out);
                    Ok(())
                }
                b'x' => write!(out, "{v:0digits$x}"),
                b'X' => write!(out, "{v:0digits$X}"),
                _ => write!(out, "{v:0digits$}"),
            })
        } else {
            let v = v.to_f64();
            self.sign(v.is_sign_negative() && !v.is_nan(), out);
            self.write_float(v.abs(), out)
        };

        let count = out[start..].chars().count();
        if count >= self.width {
            return;
        }
        let missing = self.width - count;
        if self.left {
            (0..missing).for_each(|_| out.push(' '));
        } else if self.zero && !(is_integer && self.precision.is_some()) {
            // Between the sign and the digits.
            let has_sign = out[start..].starts_with(['+', '-', ' ']);
            let at = start + usize::from(has_sign);
            (0..missing).for_each(|_| out.insert(at, '0'));
        } else {
            (0..missing).for_each(|_| out.insert(start, ' '));
        }
    }

    fn sign(&self, is_negative: bool, out: &mut String) {
        if is_negative {
            out.push('-');
        } else if self.plus {
            out.push('+');
        } else if self.space {
            out.push(' ');
        }
    }

    fn write_float(&self, v: f64, out: &mut String) -> std::fmt::Result {
        if !v.is_finite() {
            return out.write_str(if v.is_nan() { "nan" } else { "inf" });
        }
        let precision = self.precision.unwrap_or(6);
        match self.conversion {
            b'e' | b'E' => {
                self.write_exponential(v, precision, out);
                Ok(())
            }
            b'g' | b'G' => {
                // Whichever is shorter, without zeros at the end.
                let precision = precision.max(1);
                let start = out.len();
                let digits = precision - 1;
                write!(out, "{v:.digits$e}")?;
                let exponent = out[start..]
                    .rsplit('e')
                    .next()
                    .and_then(|text| text.parse::<i32>().ok())
                    .unwrap_or(0);
                out.truncate(start);
                if exponent < -4 || exponent >= precision as i32 {
                    self.write_exponential(v, digits, out);
                    if !self.alternate
                        && let Some(e) = out[start..].find(['e', 'E'])
                    {
                        let mantissa = &out[start..start + e];
                        if mantissa.contains('.') {
                            let end = mantissa.trim_end_matches('0').trim_end_matches('.').len();
                            out.replace_range(start + end..start + e, "");
                        }
                    }
                } else {
                    let decimals = (precision as i32 - 1 - exponent).max(0) as usize;
                    write!(out, "{v:.decimals$}")?;
                    if !self.alternate && out[start..].contains('.') {
                        let end = out.trim_end_matches('0').trim_end_matches('.').len();
                        out.truncate(end);
                    }
                }
                Ok(())
            }
            _ if push_fixed(v, precision, out) => Ok(()),
            _ => write!(out, "{v:.precision$}"),
        }
    }

    /// With at least two digits in the exponent, unlike Rust.
    fn write_exponential(&self, v: f64, precision: usize, out: &mut String) {
        let start = out.len();
        let _ = write!(out, "{v:.precision$e}");
        let Some(at) = out[start..].find('e') else {
            return;
        };
        let exponent: i32 = out[start + at + 1..].parse().unwrap_or(0);
        out.truncate(start + at);
        out.push(if self.conversion.is_ascii_uppercase() {
            'E'
        } else {
            'e'
        });
        let sign = if exponent < 0 { '-' } else { '+' };
        let _ = write!(out, "{sign}{:02}", exponent.abs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(format: &str, v: impl Scalar) -> String {
        let mut out = String::new();
        NumberFormat::parse(format).write(to_number(v), &mut out);
        out
    }

    #[test]
    fn numbers_are_written_like_printf_does() {
        assert_eq!(show("%.3f", 1.5_f32), "1.500");
        assert_eq!(show("%d", -12), "-12");
        assert_eq!(show("%5d|", 42), "   42|");
        assert_eq!(show("%-5d|", 42), "42   |");
        assert_eq!(show("%05d", -42), "-0042");
        assert_eq!(show("%+.1f m/s", 2.25_f64), "+2.2 m/s");
        assert_eq!(show("%08X", 0xBEEF_u32), "0000BEEF");
        assert_eq!(show("%#x", 255), "0xff");
        assert_eq!(show("%.0f %%", 50.0_f32), "50 %");
        assert_eq!(show("%lld", i64::MIN), i64::MIN.to_string());
        assert_eq!(show("%u", u64::MAX), u64::MAX.to_string());
        assert_eq!(show("no number", 3), "no number");
        assert_eq!(show("100%% sure", 3), "100% sure");
        assert_eq!(show("%", 3), "%");
    }

    #[test]
    fn the_fast_way_writes_the_same() {
        let mut state = 1_u32;
        let mut texts = (String::new(), String::new());
        for i in 0..20_000 {
            state = state.wrapping_mul(0x9E37_79B1).wrapping_add(i);
            // All kinds of numbers, and those that people have to do with.
            for v in [f32::from_bits(state).abs(), (state >> 12) as f32 / 1024.0] {
                let decimals = i as usize % 9;
                texts.0.clear();
                texts.1.clear();
                let v = f64::from(v);
                if push_fixed(v, decimals, &mut texts.0) {
                    let _ = write!(texts.1, "{v:.decimals$}");
                    assert_eq!(texts.0, texts.1, "{v:?} with {decimals}");
                }
            }
        }
        let mut out = String::new();
        assert!(!push_fixed(0.1, 3, &mut out), "it is not an f32");
        push_number(7, 3, &mut out);
        push_number(u64::MAX, 1, &mut out);
        assert_eq!(out, format!("007{}", u64::MAX));
    }

    #[test]
    fn exponents() {
        assert_eq!(show("%e", 1234.5_f64), "1.234500e+03");
        assert_eq!(show("%.2E", 0.00012_f64), "1.20E-04");
        assert_eq!(show("%g", 0.0001_f64), "0.0001");
        assert_eq!(show("%g", 0.00001_f64), "1e-05");
        assert_eq!(show("%g", 100000.0_f64), "100000");
        assert_eq!(show("%g", 1000000.0_f64), "1e+06");
        assert_eq!(show("%.3g", 2.0_f64), "2");
        assert_eq!(show("%.3g", 9.996_f64), "10");
        assert_eq!(show("%f", f64::NAN), "nan");
        assert_eq!(show("%.1f", f64::NEG_INFINITY), "-inf");
    }

    #[test]
    fn typed_text_becomes_a_number() {
        let read =
            |format: &str, text: &str, is_float| NumberFormat::parse(format).read(text, is_float);
        assert_eq!(read("%d", " 42 apples", false), Some(Number::Int(42)));
        assert_eq!(read("%d", "-7", false), Some(Number::Int(-7)));
        assert_eq!(read("%d", "3.7", false), Some(Number::Int(3)));
        assert_eq!(read("%d", "x", false), None);
        assert_eq!(read("%d", "", false), None);
        assert_eq!(read("%X", "0xFf", false), Some(Number::Int(255)));
        assert_eq!(read("%.2f m", "1.25 m", true), Some(Number::Float(1.25)));
        assert_eq!(read("%f", "-.5e2x", true), Some(Number::Float(-50.0)));
        assert_eq!(read("%f", "1e", true), Some(Number::Float(1.0)));
        assert_eq!(read("%f", "-", true), None);
        assert_eq!(read("$%.2f", "$3.5", true), Some(Number::Float(3.5)));
        let huge = "9".repeat(60);
        let limit = read("%d", &huge, false).unwrap();
        assert_eq!(from_number::<i32>(limit), i32::MAX);
    }

    #[test]
    fn values_are_rounded_to_what_is_shown() {
        let mut buffer = String::new();
        let format = NumberFormat::parse("%.2f");
        assert_eq!(format.round(1.2345, &mut buffer), 1.23);
        assert_eq!(format.round(-0.001, &mut buffer).to_bits(), 0);
        assert_eq!(
            NumberFormat::parse("fixed").round(1.2345, &mut buffer),
            1.2345
        );
        assert_eq!(format.precision(), Some(2));
        assert_eq!(NumberFormat::parse("%g").precision(), None);
    }

    #[test]
    fn integers_do_not_overflow() {
        assert_eq!(from_number::<u8>(Number::Int(300)), 255);
        assert_eq!(from_number::<u64>(Number::Int(-1)), 0);
        assert_eq!(from_number::<i64>(to_number(i64::MIN)), i64::MIN);
        let sum = to_number(u64::MAX).add(Number::Int(1));
        assert_eq!(from_number::<u64>(sum), u64::MAX);
    }
}
