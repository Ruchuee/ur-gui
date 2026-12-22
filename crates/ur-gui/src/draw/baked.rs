//! Prerendered antialiased lines and rounded corners.
//!
//! Ported from `imgui_draw.cpp`, `ImFontAtlasBuildUpdateTexDataLines` and
//! `ImFontAtlasBuildUpdateTexDataCorners`. Everything is laid out in one block of fixed
//! size, so the font atlas only has to find room for a single rectangle.

use std::f32::consts::{PI, TAU};

use super::arc::{ARC_SAMPLES, auto_segment_count, quarter_steps};
use crate::math::{Rect, Vec2, vec2};
use crate::texture::{TextureData, TextureRect};

/// Lines up to this thickness get one texture per quarter pixel, to make the transition
/// between them smooth. Thicker ones get one per pixel.
const DETAILED_WIDTH: usize = 4;
const SAMPLES_PER_PIXEL: usize = 4;
const DETAILED_LINES: usize = (DETAILED_WIDTH - 1) * SAMPLES_PER_PIXEL + 1;
/// Thicker lines stretch the texture of this thickness, and their fringe with it.
const MAX_LINE_WIDTH: usize = 31;
const WIDE_LINES: usize = MAX_LINE_WIDTH - DETAILED_WIDTH;
/// One texel of padding on both sides of the widest line.
const LINES_SIZE: [u32; 2] = [
    MAX_LINE_WIDTH as u32 + 2,
    (DETAILED_LINES + WIDE_LINES) as u32,
];

/// The largest corner radius that is prerendered, in physical pixels.
pub(super) const MAX_CORNER_RADIUS: usize = 16;
/// The largest stroke thickness that corners are prerendered for, in physical pixels.
pub(super) const MAX_CORNER_THICKNESS: usize = 3;

/// The tolerance corners are prerendered with: the default of the style. Changing that one
/// does not render them again.
pub(super) const CIRCLE_MAX_ERROR: f32 = 0.30;

const WHITE_SIZE: u32 = 3;

/// The profile of a blurred edge, with this many steps. It only depends on the horizontal position,
/// and has three rows so that filtering does not reach what is above and below.
const SHADOW_SIZE: [u32; 2] = [128, 3];

/// The size of the whole block. Corners are on top, with lines and the white square below.
pub(super) const SIZE: [u32; 2] = {
    let mut size = [LINES_SIZE[0] + WHITE_SIZE, LINES_SIZE[1]];
    let mut thickness = 0;
    while thickness <= MAX_CORNER_THICKNESS {
        let (mut width, mut height, mut radius) = (0, 0, 1);
        while radius <= MAX_CORNER_RADIUS {
            height = corner_size(radius, thickness) as u32 + 2;
            width += height;
            radius += 1;
        }
        if width > size[0] {
            size[0] = width;
        }
        size[1] += height;
        thickness += 1;
    }
    size[1] += SHADOW_SIZE[1];
    size
};

/// Texture coordinates of a prerendered line's cross section. Like all others here, they are
/// in texels.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LineUv {
    /// The transparent edge on either side.
    pub u: [f32; 2],
    pub v: f32,
    /// 1 / thickness in physical pixels.
    pub inv_width: f32,
}

/// Where in the texture everything is.
#[derive(Clone, Debug)]
pub(super) struct BakedUvs {
    pub white: Vec2,
    lines: [LineUv; DETAILED_LINES + WIDE_LINES],
    /// By thickness, 0 being filled, then by radius - 1.
    corners: [[Rect; MAX_CORNER_RADIUS]; MAX_CORNER_THICKNESS + 1],
    /// From no shadow to all of it.
    pub shadow: [Vec2; 2],
}

impl BakedUvs {
    /// The texture for a line of the given thickness in physical pixels, at least 1.
    pub fn line(&self, thickness: f32) -> LineUv {
        let index = if thickness <= DETAILED_WIDTH as f32 {
            ((thickness - 1.0) * SAMPLES_PER_PIXEL as f32 + 0.5) as usize
        } else if thickness < MAX_LINE_WIDTH as f32 {
            // The nearest whole width. The last detailed line is the first of these.
            DETAILED_LINES - 1 + (thickness + 0.5) as usize - DETAILED_WIDTH
        } else {
            // Also catches infinity and NaN.
            self.lines.len() - 1
        };
        self.lines[index]
    }

    /// The upper-left corner with the given radius and thickness in physical pixels, both
    /// within the prerendered range. Thickness 0 is a filled corner. `min` is the outer
    /// corner of the square, `max` the inner one, and it is `corner_size` pixels large.
    pub fn corner(&self, radius: usize, thickness: usize) -> Rect {
        self.corners[thickness][radius - 1]
    }
}

/// The side length of a prerendered corner. Filled corners get an extra pixel on the inside,
/// to keep the smooth edge of the corner from bleeding into the rectangle's edges.
pub(super) const fn corner_size(radius: usize, thickness: usize) -> usize {
    if thickness == 0 {
        radius + 1
    } else if radius > thickness {
        radius
    } else {
        thickness
    }
}

/// Renders the block at `origin` into a single-channel texture.
pub(super) fn bake(texture: &mut TextureData, origin: [u32; 2]) -> BakedUvs {
    let mut uvs = BakedUvs {
        white: Vec2::ZERO,
        lines: [LineUv::default(); DETAILED_LINES + WIDE_LINES],
        corners: [[Rect::default(); MAX_CORNER_RADIUS]; MAX_CORNER_THICKNESS + 1],
        shadow: [Vec2::ZERO; 2],
    };

    let [left, mut y] = origin;
    for (thickness, corners) in uvs.corners.iter_mut().enumerate() {
        let mut x = left;
        let mut row_height = 0;
        for (i, corner) in corners.iter_mut().enumerate() {
            let radius = i + 1;
            let size = corner_size(radius, thickness) as u32;
            // One texel of padding all around.
            let cell = TextureRect {
                x,
                y,
                width: size + 2,
                height: size + 2,
            };
            let shape = CornerShape::new(radius as f32);
            texture.write_rows(cell, |row, texels| {
                for (column, texel) in texels.iter_mut().enumerate() {
                    // Relative to the corner of the square, which is one texel in.
                    let p = vec2(column as f32 - 0.5, row as f32 - 0.5);
                    *texel = (shape.coverage(p, thickness as f32) * 255.0) as u8;
                }
            });
            let min = vec2((x + 1) as f32, (y + 1) as f32);
            *corner = Rect::new(min, min + Vec2::splat(size as f32));
            x += cell.width;
            row_height = cell.height;
        }
        y += row_height;
    }

    let white = TextureRect {
        x: left,
        y,
        width: WHITE_SIZE,
        height: WHITE_SIZE,
    };
    texture.write_rows(white, |_, texels| texels.fill(255));
    uvs.white = vec2(white.x as f32, white.y as f32) + Vec2::splat(WHITE_SIZE as f32 * 0.5);

    let area = TextureRect {
        x: left + WHITE_SIZE,
        y,
        width: LINES_SIZE[0],
        height: LINES_SIZE[1],
    };
    texture.write_rows(area, |row, texels| {
        let row = row as usize;
        texels.fill(0);
        let (u, inv_width);
        if row < DETAILED_LINES {
            // The one pixel line texture is
            //   [  0  |  1  |  0  ]
            //      :...........:
            // Samples are at the center of a texel, so only the marked range is used. With
            // bilinear filtering it reads as a triangle. Sampling that signal twice as often
            // gives
            //   [  0  |  .5 |  1  |  .5 |  0  ]
            //      :.......................:
            // where one might expect two opaque texels in the middle, but it is still the
            // triangle that is being sampled. The same goes for any other sample count.
            let solid = row + 1;
            for i in 0..SAMPLES_PER_PIXEL {
                let ramp = (i * 255 / SAMPLES_PER_PIXEL) as u8;
                texels[i] = ramp;
                texels[2 * SAMPLES_PER_PIXEL + solid - 1 - i] = ramp;
            }
            texels[SAMPLES_PER_PIXEL..SAMPLES_PER_PIXEL + solid].fill(255);
            u = [0.5, (2 * SAMPLES_PER_PIXEL + solid) as f32 - 0.5];
            inv_width = 1.0 / (1.0 + row as f32 / SAMPLES_PER_PIXEL as f32);
        } else {
            let line_width = DETAILED_WIDTH + 1 + row - DETAILED_LINES;
            texels[1..=line_width].fill(255);
            u = [0.5, line_width as f32 + 1.5];
            inv_width = 1.0 / line_width as f32;
        }
        uvs.lines[row] = LineUv {
            u: u.map(|u| area.x as f32 + u),
            // The middle of the row, so that neighboring rows are never sampled.
            v: area.y as f32 + row as f32 + 0.5,
            inv_width,
        };
    });
    y += area.height;

    let ramp = TextureRect {
        x: left,
        y,
        width: SHADOW_SIZE[0],
        height: SHADOW_SIZE[1],
    };
    let last = (ramp.width - 1) as f32;
    texture.write_rows(ramp, |_, texels| {
        for (i, texel) in texels.iter_mut().enumerate() {
            *texel = (blurred_edge(i as f32 / last) * 255.0 + 0.5) as u8;
        }
    });
    // The centers of the first and the last texel.
    let start = vec2(left as f32 + 0.5, y as f32 + SHADOW_SIZE[1] as f32 * 0.5);
    uvs.shadow = [start, start + vec2(last, 0.0)];
    uvs
}

/// How dark the blurred edge of a shadow is, from 0 at its outer end to 1 at its inner end. This is
/// a Gaussian blur whose standard deviation is a quarter of the way, as for shadows in CSS.
fn blurred_edge(at: f32) -> f32 {
    // Integrates the bell curve from the outer end up to here.
    const STEPS: usize = 64;
    let sum = |to: f32| -> f32 {
        let step = to / STEPS as f32;
        (0..STEPS)
            .map(|i| {
                let x = ((i as f32 + 0.5) * step - 0.5) * 4.0;
                (-x * x * 0.5).exp() * step
            })
            .sum()
    };
    sum(at) / sum(1.0)
}

/// The outline of an upper-left corner as the half planes left of its segments.
///
/// It reproduces the tessellated corner rather than a perfect circle, because the two
/// methods are used side by side and a difference between them is clearly visible.
struct CornerShape {
    /// Outward normals and distances.
    edges: [(Vec2, f32); ARC_SAMPLES / 4 + 2],
    len: usize,
}

impl CornerShape {
    fn new(radius: f32) -> Self {
        let (step, steps) = quarter_steps(auto_segment_count(radius, CIRCLE_MAX_ERROR));
        let center = Vec2::splat(radius);
        let mut shape = Self {
            edges: [(Vec2::ZERO, 0.0); ARC_SAMPLES / 4 + 2],
            len: 0,
        };

        // An arc with a straight edge on either end:
        //
        //      .  [n-2]..[n-1]
        //    .`
        //   .
        //  [1]     x center
        //   :
        //  [0]
        let mut last = center + vec2(-radius, 1.0);
        for i in 0..=steps {
            let angle = PI + (i * step) as f32 / ARC_SAMPLES as f32 * TAU;
            shape.add_edge(&mut last, center + Vec2::from_angle(angle) * radius);
        }
        shape.add_edge(&mut last, center + vec2(1.0, -radius));
        shape
    }

    fn add_edge(&mut self, last: &mut Vec2, next: Vec2) {
        let d = (next - *last).normalize_or_zero();
        let normal = vec2(d.y, -d.x);
        self.edges[self.len] = (normal, -last.dot(normal));
        self.len += 1;
        *last = next;
    }

    /// The signed distance to the outline, negative inside.
    fn distance(&self, p: Vec2) -> f32 {
        self.edges[..self.len]
            .iter()
            .map(|&(normal, distance)| normal.dot(p) + distance)
            .fold(f32::MIN, f32::max)
    }

    fn coverage(&self, p: Vec2, thickness: f32) -> f32 {
        let d = self.distance(p);
        let outer = 0.5 - d;
        let inner = if thickness == 0.0 {
            1.0
        } else {
            d + thickness + 0.5
        };
        outer.min(inner).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::{TextureFormat, TextureId, TextureKind};

    fn baked() -> (TextureData, BakedUvs) {
        let mut texture = TextureData::new(
            TextureId::Managed(0),
            [SIZE[0] + 5, SIZE[1] + 7],
            TextureFormat::R8,
            TextureKind::Coverage,
        );
        let uvs = bake(&mut texture, [5, 7]);
        (texture, uvs)
    }

    /// The texel containing a texture coordinate.
    fn texel(texture: &TextureData, u: f32, v: f32) -> u8 {
        texture.pixels()[v as usize * texture.size()[0] as usize + u as usize]
    }

    #[test]
    fn white_is_white() {
        let (texture, uvs) = baked();
        assert_eq!(texel(&texture, uvs.white.x, uvs.white.y), 255);
    }

    #[test]
    fn lines_are_opaque_inside_and_transparent_at_the_edge() {
        let (texture, uvs) = baked();
        for i in 0..400 {
            let thickness = 1.0 + i as f32 / 10.0;
            let line = uvs.line(thickness);
            assert_eq!(
                texel(&texture, line.u[0], line.v),
                0,
                "thickness {thickness}"
            );
            let middle = (line.u[0] + line.u[1]) * 0.5;
            assert_eq!(
                texel(&texture, middle, line.v),
                255,
                "thickness {thickness}"
            );
            if thickness <= MAX_LINE_WIDTH as f32 {
                let error = (1.0 / line.inv_width - thickness).abs();
                assert!(error <= 0.501, "thickness {thickness} is off by {error}");
            }
        }
        assert_eq!(uvs.line(f32::NAN).inv_width, 1.0 / MAX_LINE_WIDTH as f32);
    }

    #[test]
    fn corners_are_covered_where_they_meet_the_edges() {
        let (texture, uvs) = baked();
        let half = Vec2::splat(0.5);
        for radius in 1..=MAX_CORNER_RADIUS {
            let filled = uvs.corner(radius, 0);
            let inner = filled.max - half;
            assert_eq!(texel(&texture, inner.x, inner.y), 255);
            // The outer row and column join the rectangle's straight edges.
            assert_eq!(texel(&texture, inner.x, filled.min.y + half.y), 255);
            assert_eq!(texel(&texture, filled.min.x + half.x, inner.y), 255);
            for thickness in 1..=MAX_CORNER_THICKNESS {
                let stroke = uvs.corner(radius, thickness);
                if radius > thickness + 1 {
                    let inner = stroke.max - half;
                    assert_eq!(texel(&texture, inner.x, inner.y), 0);
                }
            }
        }
    }
}
