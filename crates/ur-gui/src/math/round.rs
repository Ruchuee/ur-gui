//! Rounding that is not a function call.
//!
//! [`f32::floor`] and the like are one on processors that may lack an instruction for it, which are
//! all that a program is compiled for by default. Every widget needs several of them.

/// From here on there are no fractions.
const LARGE: f32 = (1 << 23) as f32;

#[inline]
fn has_no_fraction(v: f32) -> bool {
    // Also if it is not a number.
    v.abs() >= LARGE || v.is_nan()
}

#[inline]
pub(crate) fn floor(v: f32) -> f32 {
    if has_no_fraction(v) {
        return v;
    }
    let whole = v as i32 as f32;
    if whole > v { whole - 1.0 } else { whole }
}

#[inline]
pub(crate) fn ceil(v: f32) -> f32 {
    -floor(-v)
}

/// To the nearest whole number. Halves go away from zero.
#[inline]
pub(crate) fn round(v: f32) -> f32 {
    if has_no_fraction(v) {
        return v;
    }
    let whole = v as i32 as f32;
    // This is exact, which adding a half before would not be.
    let rest = v - whole;
    if rest >= 0.5 {
        whole + 1.0
    } else if rest <= -0.5 {
        whole - 1.0
    } else {
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_the_same_as_in_the_standard_library() {
        let values = [
            0.0,
            0.25,
            0.499_999_97,
            0.5,
            0.75,
            1.0,
            1.5,
            2.5,
            1e6 + 0.5,
            8_388_607.5,
            8_388_609.0,
            1e10,
            f32::MIN_POSITIVE,
            f32::INFINITY,
        ];
        for v in values.into_iter().flat_map(|v| [v, -v]) {
            assert_eq!(floor(v), v.floor(), "{v}");
            assert_eq!(ceil(v), v.ceil(), "{v}");
            assert_eq!(round(v), v.round(), "{v}");
        }
        assert!(floor(f32::NAN).is_nan() && round(f32::NAN).is_nan());
    }
}
