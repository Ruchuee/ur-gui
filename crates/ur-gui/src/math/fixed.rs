use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use super::round::round;

/// A 26.6 fixed-point number: a count of 1/64 px.
///
/// Font sizes, glyph advances and pen positions use it, so that equal sizes compare equal
/// and advances add up without drift. Results that are too large stay at the limit, 33 million
/// pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct F26Dot6(i32);

impl F26Dot6 {
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(64);

    /// From a count of 1/64 px.
    #[inline]
    pub const fn from_bits(bits: i32) -> Self {
        Self(bits)
    }

    #[inline]
    pub const fn to_bits(self) -> i32 {
        self.0
    }

    #[inline]
    pub const fn from_int(v: i32) -> Self {
        Self(v.saturating_mul(64))
    }

    /// Rounds to the nearest 1/64 px.
    #[inline]
    pub fn from_f32(v: f32) -> Self {
        Self(round(v * 64.0) as i32)
    }

    #[inline]
    pub fn to_f32(self) -> f32 {
        self.0 as f32 / 64.0
    }

    /// The whole part, rounded down.
    #[inline]
    pub const fn floor(self) -> i32 {
        self.0 >> 6
    }

    #[inline]
    pub const fn ceil(self) -> i32 {
        self.0.saturating_add(63) >> 6
    }

    /// The nearest whole number; halves round up.
    #[inline]
    pub const fn round(self) -> i32 {
        self.0.saturating_add(32) >> 6
    }

    /// What is left after [`floor`](Self::floor), in 0..64 bits.
    #[inline]
    pub const fn fract(self) -> Self {
        Self(self.0 & 63)
    }
}

impl Add for F26Dot6 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl Sub for F26Dot6 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl AddAssign for F26Dot6 {
    #[inline]
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl SubAssign for F26Dot6 {
    #[inline]
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for F26Dot6 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saturates() {
        let max = F26Dot6::from_f32(f32::INFINITY);
        assert_eq!(max + F26Dot6::ONE, max);
        assert_eq!((max.round(), max.ceil()), (max.floor(), max.floor()));
    }

    #[test]
    fn rounding() {
        let v = F26Dot6::from_f32(-1.25);
        assert_eq!((v.floor(), v.round(), v.ceil()), (-2, -1, -1));
        assert_eq!(v.fract().to_f32(), 0.75);
        assert_eq!(F26Dot6::from_f32(13.0 + 1.0 / 200.0), F26Dot6::from_int(13));
    }
}
