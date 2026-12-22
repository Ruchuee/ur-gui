use super::round;
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

/// A 2D vector: a position, a size or an offset in logical pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "bytemuck", derive(bytemuck::Pod, bytemuck::Zeroable))]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

/// Shorthand for [`Vec2::new`].
#[inline]
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Vec2 {
    pub const ZERO: Self = vec2(0.0, 0.0);
    pub const ONE: Self = vec2(1.0, 1.0);

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// A vector with both components set to `v`.
    #[inline]
    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }

    /// The unit vector at `angle` radians: 0 points right, and since y points down,
    /// growing angles turn clockwise on screen.
    #[inline]
    pub fn from_angle(angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        vec2(cos, sin)
    }

    #[inline]
    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y
    }

    /// The z component of the 3D cross product. Positive when `rhs` is clockwise from
    /// `self` on screen.
    #[inline]
    pub fn cross(self, rhs: Self) -> f32 {
        self.x * rhs.y - self.y * rhs.x
    }

    #[inline]
    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    /// The vector scaled to length 1, or zero when it has no length.
    #[inline]
    pub fn normalize_or_zero(self) -> Self {
        let d2 = self.length_sq();
        if d2 > 0.0 {
            self * (1.0 / d2.sqrt())
        } else {
            Self::ZERO
        }
    }

    #[inline]
    pub fn min(self, rhs: Self) -> Self {
        vec2(self.x.min(rhs.x), self.y.min(rhs.y))
    }

    #[inline]
    pub fn max(self, rhs: Self) -> Self {
        vec2(self.x.max(rhs.x), self.y.max(rhs.y))
    }

    /// Clamps each component. Where `min > max`, `max` wins.
    #[inline]
    pub fn clamp(self, min: Self, max: Self) -> Self {
        self.max(min).min(max)
    }

    #[inline]
    pub fn floor(self) -> Self {
        vec2(round::floor(self.x), round::floor(self.y))
    }

    #[inline]
    pub fn ceil(self) -> Self {
        vec2(round::ceil(self.x), round::ceil(self.y))
    }

    #[inline]
    pub fn round(self) -> Self {
        vec2(round::round(self.x), round::round(self.y))
    }

    #[inline]
    pub fn trunc(self) -> Self {
        vec2(self.x.trunc(), self.y.trunc())
    }

    #[inline]
    pub fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }

    /// Rotates by the angle whose cosine and sine are given.
    #[inline]
    pub fn rotate(self, cos: f32, sin: f32) -> Self {
        vec2(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }
}

macro_rules! binary_ops {
    ($($op:ident $method:ident $assign:ident $assign_method:ident $token:tt;)*) => {$(
        impl $op for Vec2 {
            type Output = Self;
            #[inline]
            fn $method(self, rhs: Self) -> Self {
                vec2(self.x $token rhs.x, self.y $token rhs.y)
            }
        }
        impl $assign for Vec2 {
            #[inline]
            fn $assign_method(&mut self, rhs: Self) {
                *self = *self $token rhs;
            }
        }
    )*};
}

macro_rules! scalar_ops {
    ($($op:ident $method:ident $assign:ident $assign_method:ident $token:tt;)*) => {$(
        impl $op<f32> for Vec2 {
            type Output = Self;
            #[inline]
            fn $method(self, rhs: f32) -> Self {
                vec2(self.x $token rhs, self.y $token rhs)
            }
        }
        impl $assign<f32> for Vec2 {
            #[inline]
            fn $assign_method(&mut self, rhs: f32) {
                *self = *self $token rhs;
            }
        }
    )*};
}

binary_ops! {
    Add add AddAssign add_assign +;
    Sub sub SubAssign sub_assign -;
    Mul mul MulAssign mul_assign *;
    Div div DivAssign div_assign /;
}

scalar_ops! {
    Mul mul MulAssign mul_assign *;
    Div div DivAssign div_assign /;
}

impl Neg for Vec2 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        vec2(-self.x, -self.y)
    }
}

impl From<[f32; 2]> for Vec2 {
    #[inline]
    fn from([x, y]: [f32; 2]) -> Self {
        vec2(x, y)
    }
}

impl From<(f32, f32)> for Vec2 {
    #[inline]
    fn from((x, y): (f32, f32)) -> Self {
        vec2(x, y)
    }
}

#[cfg(feature = "mint")]
mod mint_conversions {
    use mint::{Point2, Vector2};

    use super::{Vec2, vec2};

    macro_rules! convert {
        ($($other:ident),*) => {
            $(
                impl From<$other<f32>> for Vec2 {
                    fn from(v: $other<f32>) -> Self {
                        vec2(v.x, v.y)
                    }
                }

                impl From<Vec2> for $other<f32> {
                    fn from(v: Vec2) -> Self {
                        Self { x: v.x, y: v.y }
                    }
                }
            )*
        };
    }

    convert!(Point2, Vector2);

    impl mint::IntoMint for Vec2 {
        type MintType = Vector2<f32>;
    }
}

impl From<Vec2> for [f32; 2] {
    #[inline]
    fn from(v: Vec2) -> Self {
        [v.x, v.y]
    }
}
