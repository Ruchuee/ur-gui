//! How many segments circles and arcs are made of.
//!
//! Ported from `imgui_internal.h`, "ImDrawList support".

use std::f32::consts::PI;

/// Points in the lookup table for arcs. Divisible by 4, so that each quarter starts at one,
/// and by 12, for angles given as clock positions.
pub(super) const ARC_SAMPLES: usize = 48;

const MIN_SEGMENTS: f32 = 4.0;
pub(super) const MAX_SEGMENTS: u32 = 512;

/// The number of segments that keeps a circle's polygon within `max_error` of it.
///
/// From <https://stackoverflow.com/a/2244088/15194693>: `n = ceil(pi / acos(1 - error / r))`.
/// Odd counts would be just as accurate but look asymmetrical on the pixel grid, so the
/// result is rounded up to an even one.
pub(super) fn auto_segment_count(radius: f32, max_error: f32) -> u32 {
    let n = (PI / (1.0 - max_error.min(radius) / radius).acos()).ceil();
    // `max` also turns the NaN of a zero radius into the minimum.
    (n.max(MIN_SEGMENTS).min(MAX_SEGMENTS as f32) as u32).next_multiple_of(2)
}

/// The inverse of [`auto_segment_count`]: the radius up to which `count` segments do.
pub(super) fn radius_for_segment_count(count: u32, max_error: f32) -> f32 {
    max_error / (1.0 - (PI / (count as f32).max(PI)).cos())
}

/// For a circle of `segment_count` segments, the distance between the table entries to use,
/// and how many such steps make a quarter. Quarters always come out whole.
pub(super) fn quarter_steps(segment_count: u32) -> (usize, usize) {
    const QUARTER: usize = ARC_SAMPLES / 4;
    let step = (ARC_SAMPLES / segment_count as usize).clamp(1, QUARTER);
    let count = QUARTER / step;
    (QUARTER / count, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_counts() {
        assert_eq!(auto_segment_count(0.0, 0.3), 4);
        assert_eq!(auto_segment_count(f32::INFINITY, 0.3), 512);
        for radius in 1..500 {
            let radius = radius as f32;
            let count = auto_segment_count(radius, 0.3);
            assert_eq!(count % 2, 0);
            let sagitta = radius * (1.0 - (PI / count as f32).cos());
            assert!(sagitta <= 0.3 + 1e-3, "radius {radius}: off by {sagitta}");
        }
    }

    #[test]
    fn quarters_are_whole() {
        for count in 1..=MAX_SEGMENTS {
            let (step, steps) = quarter_steps(count);
            assert_eq!(step * steps, ARC_SAMPLES / 4);
        }
    }
}
