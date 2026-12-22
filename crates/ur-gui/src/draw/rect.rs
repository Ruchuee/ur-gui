//! Rectangles, with and without rounded corners.
//!
//! Ported from `imgui_draw.cpp`: `AddRect`, `AddRectFilled` and their helpers. Most of a UI
//! is rectangles on the pixel grid, so those are drawn without antialiased edges, and their
//! corners come from the prerendered texture.

use super::arc::{ARC_SAMPLES, quarter_steps};
use super::baked::{MAX_CORNER_RADIUS, MAX_CORNER_THICKNESS, corner_size};
use super::list::Vertex;
use super::painter::Painter;
use super::stroke::MIN_COVERAGE;
use super::{Corners, DrawFlags, StrokeOptions, StrokePosition};
use crate::math::round::round;
use crate::math::{Color, Rect, Vec2, vec2};

/// The corners clockwise from the upper left, as in [`Rect::corners`], each with the
/// direction from it to the inside.
const CORNERS: [(Corners, Vec2); 4] = [
    (Corners::TOP_LEFT, vec2(1.0, 1.0)),
    (Corners::TOP_RIGHT, vec2(-1.0, 1.0)),
    (Corners::BOTTOM_RIGHT, vec2(-1.0, -1.0)),
    (Corners::BOTTOM_LEFT, vec2(1.0, -1.0)),
];

/// How many pixels of a prerendered filled corner fit twice next to each other on a side. All of it has
/// one more than the radius, which the space between two of them needs. Where they touch there is none,
/// as at the ends of a scrollbar.
fn baked_size(side: usize, radius: usize) -> Option<usize> {
    let whole = corner_size(radius, 0);
    if whole * 2 < side {
        Some(whole)
    } else {
        (radius * 2 == side).then_some(radius)
    }
}

impl Painter<'_> {
    /// Limits a corner radius to what the rectangle has room for: half a side where both of
    /// its corners are rounded, else all of it. 0 when no corner is rounded.
    ///
    /// Upstream leaves a pixel of straight edge, so its fully rounded ends are not quite
    /// round. The tessellation has no trouble with edges of length zero.
    pub(super) fn fit_rounding(&self, rect: Rect, rounding: f32, corners: Corners) -> f32 {
        if corners.is_empty() || !self.list.has_rounding(rounding) {
            return 0.0;
        }
        let share = |a: Corners, b: Corners| {
            if corners.contains(a) || corners.contains(b) {
                0.5
            } else {
                1.0
            }
        };
        let width = rect.width() * share(Corners::TOP, Corners::BOTTOM);
        let height = rect.height() * share(Corners::LEFT, Corners::RIGHT);
        rounding.min(width).min(height).max(0.0)
    }

    pub(super) fn add_rect_filled(
        &mut self,
        rect: Rect,
        color: Color,
        rounding: f32,
        corners: Corners,
    ) {
        if color.is_invisible() {
            return;
        }
        let fringe = self.list.fringe;
        let (mut color, mut rect) = (color, rect);
        let min_side = rect.width().min(rect.height());
        if min_side < fringe {
            // Thinner than a pixel: draw it a pixel wide, but fainter.
            if min_side < MIN_COVERAGE * fringe {
                return;
            }
            if rect.width() < fringe {
                color = color.multiply_alpha(rect.width() / fringe);
                rect.max.x = rect.min.x + fringe;
            }
            if rect.height() < fringe {
                color = color.multiply_alpha(rect.height() / fringe);
                rect.max.y = rect.min.y + fringe;
            }
            self.add_convex_filled(&rect.corners(), color, true);
            return;
        }

        let rounding = self.fit_rounding(rect, rounding, corners);
        let rounded = self.list.has_rounding(rounding);
        if self.list.is_rect_aligned(rect) {
            if !rounded {
                self.list
                    .prim_rect(rect, self.shared.uvs.white, color.to_rgba8());
                return;
            }
            // The prerendered corners are smooth.
            let baked = DrawFlags::ANTI_ALIASED_FILL | DrawFlags::BAKED_CORNERS;
            if self.list.is_aligned([rounding]) && self.list.flags.contains(baked) {
                let radius = round(rounding * self.list.density) as usize;
                let sides = rect.size() * self.list.density;
                let sizes = [sides.x, sides.y].map(|side| baked_size(round(side) as usize, radius));
                if (1..=MAX_CORNER_RADIUS).contains(&radius)
                    && let [Some(x), Some(y)] = sizes
                {
                    self.add_rect_filled_baked(rect, color, [x, y], radius, corners);
                    return;
                }
            }
        }

        if rounded {
            self.path_rounded_rect(rect, rounding, corners);
            let points = self.take_path();
            self.add_convex_filled(&points, color, true);
            self.recycle_path(points);
        } else {
            self.add_convex_filled(&rect.corners(), color, true);
        }
    }

    /// A 9-slice with the same corner mirrored into all four places. `size` is how much of it is used
    /// along both axes, in physical pixels.
    fn add_rect_filled_baked(
        &mut self,
        rect: Rect,
        color: Color,
        size: [usize; 2],
        radius: usize,
        corners: Corners,
    ) {
        let mut uv = self.shared.uvs.corner(radius, 0);
        let whole = corner_size(radius, 0);
        // One texel for each pixel, whichever way it is.
        let [cut_x, cut_y] = size.map(|size| (whole - size) as f32 / whole as f32);
        uv.max -= uv.size() * vec2(cut_x, cut_y);
        let color = color.to_rgba8();
        let [size_x, size_y] = size.map(|size| size as f32 * self.list.fringe);
        let has = CORNERS.map(|(corner, _)| if corners.contains(corner) { 1.0 } else { 0.0 });
        let [tl, tr, br, bl] = has.map(|has| has * size_x);
        let [down_tl, down_tr, down_br, down_bl] = has.map(|has| has * size_y);
        let Rect { min, max } = rect;

        let list = &mut *self.list;
        let base = list.reserve(9 * 6, 16);
        // Texture coordinates grow from the outside in, on every side.
        let rows = [
            (min.y, min.y, uv.min.y, tl, tr),
            (min.y + down_tl, min.y + down_tr, uv.max.y, tl, tr),
            (max.y - down_bl, max.y - down_br, uv.max.y, bl, br),
            (max.y, max.y, uv.min.y, bl, br),
        ];
        let places = list.new_vertices(16).as_chunks_mut::<4>().0;
        for (place, (y_left, y_right, v, left, right)) in places.iter_mut().zip(rows) {
            let vertex = |x: f32, y: f32, u: f32| Vertex {
                pos: vec2(x, y),
                uv: vec2(u, v),
                color,
            };
            *place = [
                vertex(min.x, y_left, uv.min.x),
                vertex(min.x + left, y_left, uv.max.x),
                vertex(max.x - right, y_right, uv.max.x),
                vertex(max.x, y_right, uv.min.x),
            ];
        }
        for (i, place) in list.new_quad_indices(9).iter_mut().enumerate() {
            let i = (base as usize + i / 3 * 4 + i % 3) as u16;
            *place = [i + 4, i, i + 1, i + 4, i + 1, i + 5];
        }
    }

    pub(super) fn add_rect(
        &mut self,
        rect: Rect,
        color: Color,
        rounding: f32,
        corners: Corners,
        thickness: f32,
        options: StrokeOptions,
    ) {
        if color.is_invisible() {
            return;
        }
        // From here on, `rect` is the outer edge of the stroke.
        let position = options.position.unwrap_or(StrokePosition::Inside);
        let offset = self.outside_offset(position, thickness);
        let rect = rect.expand(Vec2::splat(offset));
        let rounded = !corners.is_empty() && self.list.has_rounding(rounding);
        let rounding = if rounded { rounding + offset } else { 0.0 };

        let half_side = rect.width().min(rect.height()) * 0.5;
        if half_side <= thickness {
            // The stroke fills the whole rectangle.
            self.add_rect_filled(rect, color, rounding, corners);
            return;
        }
        let rounding = self.fit_rounding(rect, rounding, corners);
        let rounded = self.list.has_rounding(rounding);

        let list = &mut *self.list;
        if list.is_rect_aligned(rect) && list.is_aligned([rounding, thickness]) {
            let radius = round(rounding * list.density) as usize;
            let pixels = round(thickness * list.density) as usize;
            if pixels == 0 {
                return;
            }
            if radius == 0 {
                // Outer and inner corners alternate.
                let (uv, color) = (self.shared.uvs.white, color.to_rgba8());
                let base = list.reserve(24, 8);
                let outer = rect.corners();
                let places = list.new_vertices(8).as_chunks_mut::<2>().0;
                for (i, place) in places.iter_mut().enumerate() {
                    let inner = outer[i] + CORNERS[i].1 * thickness;
                    *place = [outer[i], inner].map(|pos| Vertex { pos, uv, color });
                }
                for (side, place) in list.new_quad_indices(4).iter_mut().enumerate() {
                    let i = (base as usize + side * 2) as u16;
                    let next = (base as usize + (side + 1) % 4 * 2) as u16;
                    *place = [i, next, next + 1, i, next + 1, i + 1];
                }
                return;
            }
            // The prerendered corners are smooth.
            let baked = DrawFlags::ANTI_ALIASED_LINES | DrawFlags::BAKED_CORNERS;
            if radius <= MAX_CORNER_RADIUS
                && pixels <= MAX_CORNER_THICKNESS
                && list.flags.contains(baked)
            {
                self.add_rect_baked(rect, color, radius, pixels, corners);
                return;
            }
        }

        let options = StrokeOptions::closed_miter(StrokePosition::Inside);
        if !rounded {
            self.add_polyline(&rect.corners(), color, thickness, options, half_side);
        } else if thickness + 0.75 * self.list.fringe > rounding {
            // The inside of the corner has no arc. A strip would fold over there, which shows
            // when it is translucent. Switched to slightly early, to avoid any overlap.
            self.add_rect_small_rounding(rect, color, rounding, corners, thickness);
        } else {
            self.path_rounded_rect(rect, rounding, corners);
            let points = self.take_path();
            self.add_polyline(&points, color, thickness, options, half_side);
            self.recycle_path(points);
        }
    }

    /// Four prerendered corners joined by plain rectangles. `rect` is the outer edge;
    /// `radius` and `pixels`, the thickness, are in physical pixels.
    fn add_rect_baked(
        &mut self,
        rect: Rect,
        color: Color,
        radius: usize,
        pixels: usize,
        corners: Corners,
    ) {
        let uv = self.shared.uvs.corner(radius, pixels);
        let white = self.shared.uvs.white;
        let color = color.to_rgba8();
        let fringe = self.list.fringe;
        let size = corner_size(radius, pixels) as f32 * fringe;
        let thickness = pixels as f32 * fringe;

        if corners == Corners::ALL {
            self.add_round_rect_baked(rect, uv, color, size, thickness);
            return;
        }
        for (outer, (corner, inward)) in rect.corners().into_iter().zip(CORNERS) {
            if corners.contains(corner) {
                // Mirroring turns the corners around, which does not matter: renderers draw
                // both sides of a triangle.
                let square = Rect::new(outer, outer + inward * size);
                self.list.prim_rect_uv(square, uv, color);
            }
        }

        let [tl, tr, br, bl] =
            CORNERS.map(|(corner, _)| if corners.contains(corner) { size } else { 0.0 });
        let Rect { min, max } = rect;
        let mut edge = |x0: f32, y0: f32, x1: f32, y1: f32| {
            if x0 < x1 && y0 < y1 {
                self.list
                    .prim_rect(Rect::new([x0, y0], [x1, y1]), white, color);
            }
        };
        edge(min.x + tl, min.y, max.x - tr, min.y + thickness);
        edge(min.x + bl, max.y - thickness, max.x - br, max.y);
        // Unrounded corners belong to the horizontal edges.
        let (top_left, top_right) = (tl.max(thickness), tr.max(thickness));
        let (bottom_left, bottom_right) = (bl.max(thickness), br.max(thickness));
        edge(
            min.x,
            min.y + top_left,
            min.x + thickness,
            max.y - bottom_left,
        );
        edge(
            max.x - thickness,
            min.y + top_right,
            max.x,
            max.y - bottom_right,
        );
    }

    /// The same with all corners round, as nearly all outlines are. The four corners and the four
    /// edges between them are added at once.
    fn add_round_rect_baked(
        &mut self,
        rect: Rect,
        uv: Rect,
        color: [u8; 4],
        size: f32,
        thickness: f32,
    ) {
        let white = self.shared.uvs.white;
        let Rect { min, max } = rect;
        // Where the corners end.
        let (start, end) = (min + Vec2::splat(size), max - Vec2::splat(size));
        let outer = uv.min;
        let inner = uv.max;
        let edge = [white; 2];
        let quads = [
            ([min, start], [outer, inner]),
            ([vec2(max.x, min.y), vec2(end.x, start.y)], [outer, inner]),
            ([max, end], [outer, inner]),
            ([vec2(min.x, max.y), vec2(start.x, end.y)], [outer, inner]),
            ([vec2(start.x, min.y), vec2(end.x, min.y + thickness)], edge),
            ([vec2(start.x, max.y - thickness), vec2(end.x, max.y)], edge),
            ([vec2(min.x, start.y), vec2(min.x + thickness, end.y)], edge),
            ([vec2(max.x - thickness, start.y), vec2(max.x, end.y)], edge),
        ];
        let list = &mut *self.list;
        let base = list.reserve(8 * 6, 8 * 4);
        let places = list.new_vertices(8 * 4).as_chunks_mut::<4>().0;
        for (place, ([a, c], [uv_a, uv_c])) in places.iter_mut().zip(quads) {
            let vertex = |pos: Vec2, uv: Vec2| Vertex { pos, uv, color };
            *place = [
                vertex(a, uv_a),
                vertex(vec2(c.x, a.y), vec2(uv_c.x, uv_a.y)),
                vertex(c, uv_c),
                vertex(vec2(a.x, c.y), vec2(uv_a.x, uv_c.y)),
            ];
        }
        for (i, place) in list.new_quad_indices(8).iter_mut().enumerate() {
            let i = (base as usize + i * 4) as u16;
            *place = [i, i + 1, i + 2, i, i + 2, i + 3];
        }
    }

    /// A rounded outline that is thicker than its corners are round, so that its inside has
    /// sharp corners. `rect` is the outer edge.
    fn add_rect_small_rounding(
        &mut self,
        rect: Rect,
        color: Color,
        rounding: f32,
        corners: Corners,
        thickness: f32,
    ) {
        let fringe = self.list.fringe;
        let coverage = thickness / fringe;
        if coverage < MIN_COVERAGE {
            return;
        }
        let (color, thickness) = if coverage < 1.0 {
            (color.multiply_alpha(coverage), fringe)
        } else {
            (color, thickness)
        };
        let profile = self.stroke_profile(StrokePosition::Inside, thickness);
        // The textured strip is wider than the stroke by a transparent margin.
        let margin = profile.outer;
        let rect = rect.expand(Vec2::splat(margin));
        let width = profile.outer + profile.inner;
        let rounding = rounding + margin;

        // Around each corner there are the points of the arc, then one on the diagonal which
        // the arc is a fan around ("stem"), then the inner corner. The rounding may be
        // slightly larger than the width, but the stem has to stay within the stroke.
        let stem_offset = rounding.min(width);
        let uv_stem = profile.uv_outer.lerp(profile.uv_inner, stem_offset / width);

        let (step, steps) = quarter_steps(self.circle_segments(rounding - margin));
        let color = color.to_rgba8();
        let (list, arc_points) = (&mut *self.list, &self.shared.arc_points);
        let base = list.reserve((steps + 4) * 4 * 3, (steps + 3) * 4);
        // The last arc point, the stem and the inner corner of the previous corner.
        let mut previous: Option<[u32; 3]> = None;
        let mut first = [base; 3];
        let connect = |list: &mut super::DrawList, from: [u32; 3], to: [u32; 3]| {
            list.quad_indices(from[0], to[0], to[1], from[1]);
            list.quad_indices(from[1], to[1], to[2], from[2]);
        };
        for (i, (outer, (corner, inward))) in rect.corners().into_iter().zip(CORNERS).enumerate() {
            let arc_start = list.next_index();
            if corners.contains(corner) {
                let center = outer + inward * rounding;
                for s in 0..=steps {
                    // The table starts at the right; the opposite direction is the left, where
                    // the upper-left corner starts.
                    let direction = arc_points[(i * ARC_SAMPLES / 4 + s * step) % ARC_SAMPLES];
                    list.vertex(center - direction * rounding, profile.uv_outer, color);
                }
            } else {
                list.vertex(outer, profile.uv_outer, color);
            }
            let stem = list.next_index();
            list.vertex(outer + inward * stem_offset, uv_stem, color);
            list.vertex(outer + inward * width, profile.uv_inner, color);

            for point in arc_start..stem - 1 {
                list.triangle(stem, point, point + 1);
            }
            let start = [arc_start, stem, stem + 1];
            match previous {
                Some(previous) => connect(list, previous, start),
                None => first = start,
            }
            previous = Some([stem - 1, stem, stem + 1]);
        }
        if let Some(previous) = previous {
            connect(list, previous, first);
        }
    }
}
