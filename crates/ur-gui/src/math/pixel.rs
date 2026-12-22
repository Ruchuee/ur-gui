use super::round::{floor, round};
use super::{Vec2, vec2};

/// The grid of physical pixels, for coordinates in logical ones.
///
/// Upstream rounds to whole logical pixels, which leaves edges between physical pixels on
/// displays with a fractional scale. Sharp edges need the real grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PixelGrid {
    density: f32,
}

/// Keeps a coordinate that is on the grid, except for a rounding error, from being moved by a
/// whole pixel.
const TOLERANCE: f32 = 1.0 / 64.0;

impl PixelGrid {
    pub fn new(density: f32) -> Self {
        Self { density }
    }

    /// Physical pixels per logical pixel.
    #[inline]
    pub fn density(self) -> f32 {
        self.density
    }

    /// The size of a physical pixel.
    #[inline]
    pub fn pixel(self) -> f32 {
        1.0 / self.density
    }

    #[inline]
    pub fn floor1(self, v: f32) -> f32 {
        floor(v * self.density + TOLERANCE) / self.density
    }

    #[inline]
    pub fn round1(self, v: f32) -> f32 {
        floor(v * self.density + 0.5) / self.density
    }

    #[inline]
    pub fn floor(self, v: Vec2) -> Vec2 {
        vec2(self.floor1(v.x), self.floor1(v.y))
    }

    #[inline]
    pub fn round(self, v: Vec2) -> Vec2 {
        vec2(self.round1(v.x), self.round1(v.y))
    }

    /// Rounds a length, but does not let it vanish.
    #[inline]
    pub fn length(self, v: f32) -> f32 {
        if v > 0.0 {
            round(v * self.density).max(1.0) / self.density
        } else {
            v
        }
    }

    /// Whether `a` is larger than `b` by more than a rounding error.
    #[inline]
    pub fn exceeds(self, a: f32, b: f32) -> bool {
        (a - b) * self.density > 0.25
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_on_the_grid_stay() {
        let grid = PixelGrid::new(1.25);
        for i in 0..2000 {
            let v = i as f32 / 1.25;
            assert_eq!((grid.floor1(v) * 1.25).round() as i32, i);
        }
        assert_eq!(grid.floor1(1.0), 0.8);
        assert_eq!(grid.length(0.1), 0.8);
        assert_eq!(grid.length(0.0), 0.0);
        assert!(!grid.exceeds(100.00001, 100.0));
        assert!(grid.exceeds(100.8, 100.0));
    }
}
