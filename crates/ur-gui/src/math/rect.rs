use super::{Vec2, vec2};

/// An axis-aligned rectangle: `min` is the upper-left corner, `max` the lower-right.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    /// Covers the whole plane.
    pub const EVERYTHING: Self = Self {
        min: Vec2::splat(f32::NEG_INFINITY),
        max: Vec2::splat(f32::INFINITY),
    };

    /// Contains no point. Extending it with a point gives exactly that point, which makes
    /// it the starting value for a bounding box.
    pub const NOTHING: Self = Self {
        min: Vec2::splat(f32::INFINITY),
        max: Vec2::splat(f32::NEG_INFINITY),
    };

    #[inline]
    pub fn new(min: impl Into<Vec2>, max: impl Into<Vec2>) -> Self {
        Self {
            min: min.into(),
            max: max.into(),
        }
    }

    #[inline]
    pub fn from_min_size(min: impl Into<Vec2>, size: impl Into<Vec2>) -> Self {
        let min = min.into();
        Self {
            min,
            max: min + size.into(),
        }
    }

    #[inline]
    pub fn from_center_size(center: impl Into<Vec2>, size: impl Into<Vec2>) -> Self {
        let (center, half) = (center.into(), size.into() * 0.5);
        Self {
            min: center - half,
            max: center + half,
        }
    }

    /// The smallest rectangle around a set of points.
    pub fn bounding(points: &[Vec2]) -> Self {
        points
            .iter()
            .fold(Self::NOTHING, |rect, &p| rect.including(p))
    }

    #[inline]
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    #[inline]
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    #[inline]
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    #[inline]
    pub fn area(&self) -> f32 {
        self.width() * self.height()
    }

    #[inline]
    pub fn top_right(&self) -> Vec2 {
        vec2(self.max.x, self.min.y)
    }

    #[inline]
    pub fn bottom_left(&self) -> Vec2 {
        vec2(self.min.x, self.max.y)
    }

    /// The four corners, clockwise from the upper left.
    #[inline]
    pub fn corners(&self) -> [Vec2; 4] {
        [self.min, self.top_right(), self.max, self.bottom_left()]
    }

    /// Whether `p` is inside. The right and bottom edges are outside, so rectangles that
    /// share an edge never both contain a point.
    #[inline]
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.y >= self.min.y && p.x < self.max.x && p.y < self.max.y
    }

    #[inline]
    pub fn contains_rect(&self, r: Rect) -> bool {
        r.min.x >= self.min.x
            && r.min.y >= self.min.y
            && r.max.x <= self.max.x
            && r.max.y <= self.max.y
    }

    #[inline]
    pub fn overlaps(&self, r: Rect) -> bool {
        r.min.y < self.max.y && r.max.y > self.min.y && r.min.x < self.max.x && r.max.x > self.min.x
    }

    /// Whether an edge pair is swapped, as after intersecting two disjoint rectangles.
    #[inline]
    pub fn is_inverted(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y
    }

    /// The smallest rectangle containing both this one and `p`.
    #[inline]
    #[must_use]
    pub fn including(&self, p: Vec2) -> Self {
        Self {
            min: self.min.min(p),
            max: self.max.max(p),
        }
    }

    /// The smallest rectangle containing both.
    #[inline]
    #[must_use]
    pub fn union(&self, r: Rect) -> Self {
        Self {
            min: self.min.min(r.min),
            max: self.max.max(r.max),
        }
    }

    /// The overlap of both. Inverted when they are disjoint, which `contains` and
    /// `overlaps` handle correctly; use [`clamped_to`](Self::clamped_to) where an inverted
    /// rectangle is a problem.
    #[inline]
    #[must_use]
    pub fn intersect(&self, r: Rect) -> Self {
        Self {
            min: self.min.max(r.min),
            max: self.max.min(r.max),
        }
    }

    /// Moves both corners inside `r`. Never inverted, but empty when they are disjoint.
    #[inline]
    #[must_use]
    pub fn clamped_to(&self, r: Rect) -> Self {
        Self {
            min: self.min.clamp(r.min, r.max),
            max: self.max.clamp(r.min, r.max),
        }
    }

    /// Grows every side outward; negative amounts shrink.
    #[inline]
    #[must_use]
    pub fn expand(&self, amount: impl Into<Vec2>) -> Self {
        let amount = amount.into();
        Self {
            min: self.min - amount,
            max: self.max + amount,
        }
    }

    #[inline]
    #[must_use]
    pub fn translate(&self, offset: impl Into<Vec2>) -> Self {
        let offset = offset.into();
        Self {
            min: self.min + offset,
            max: self.max + offset,
        }
    }
}

impl<A: Into<Vec2>, B: Into<Vec2>> From<(A, B)> for Rect {
    /// From the upper-left and lower-right corners.
    #[inline]
    fn from((min, max): (A, B)) -> Self {
        Self::new(min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_half_open() {
        let r = Rect::new([0.0, 0.0], [10.0, 10.0]);
        assert!(r.contains(vec2(0.0, 0.0)));
        assert!(!r.contains(vec2(10.0, 5.0)));
        assert!(!r.overlaps(Rect::new([10.0, 0.0], [20.0, 10.0])));
    }

    #[test]
    fn disjoint_rects_intersect_inverted_and_clamp_empty() {
        let a = Rect::new([0.0, 0.0], [10.0, 10.0]);
        let b = Rect::new([20.0, 0.0], [30.0, 10.0]);
        assert!(a.intersect(b).is_inverted());
        assert!(!a.clamped_to(b).is_inverted());
        assert_eq!(a.clamped_to(b).area(), 0.0);
    }

    #[test]
    fn bounding_box_of_points() {
        let r = Rect::bounding(&[vec2(3.0, 9.0), vec2(-1.0, 4.0)]);
        assert_eq!(r, Rect::new([-1.0, 4.0], [3.0, 9.0]));
        assert!(Rect::bounding(&[]).is_inverted());
    }
}
