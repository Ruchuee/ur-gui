//! Lines and outlines.
//!
//! Ported from `imgui_draw.cpp`: `_AddPolyline`, `_AddLine`, `AddLineH`, `AddLineV` and the
//! helpers around them. A stroke is a strip whose cross section is mapped onto a
//! prerendered antialiased line, so its sides need no triangles of their own.

use super::list::MAX_VERTICES_PER_CMD;
use super::painter::Painter;
use super::{DrawFlags, StrokeOptions, StrokePosition};
use crate::math::{Color, Rect, Vec2, vec2};

/// How far a mitered corner may stick out, in multiples of the thickness, before it is cut
/// off (beveled). Corresponds to a corner of about 29 degrees.
pub(super) const MITER_LIMIT: f32 = 4.0;
/// Keeps the miter calculation from dividing by zero. cos(179.5 degrees).
pub(super) const MITER_ANGLE_LIMIT: f32 = -0.999_961_9;

/// Strokes thinner than a pixel are drawn one pixel wide and proportionally fainter. Below
/// this they vanish.
pub(super) const MIN_COVERAGE: f32 = 1.0 / 255.0;

/// The offset, in multiples of the distance from the outline, of a mitered corner between
/// segments with the given normals.
///
/// The formula is derived at <https://www.angusj.com/clipper2/Docs/Trigonometry.htm>.
#[inline]
pub(super) fn miter_offset(n0: Vec2, n1: Vec2) -> Vec2 {
    let cos_theta = n0.dot(n1).max(MITER_ANGLE_LIMIT);
    (n0 + n1) * (1.0 / (1.0 + cos_theta)).min(1000.0)
}

/// Merges points that are practically in the same place, such as where two arcs of a rounded
/// rectangle meet. They would each be half a corner, and the halves would overlap.
///
/// Returns `points` itself when there are none, and otherwise the rest of them in `buffer`.
pub(super) fn merge_duplicates<'s>(
    points: &'s [Vec2],
    buffer: &'s mut Vec<Vec2>,
    closed: bool,
    fringe: f32,
) -> &'s [Vec2] {
    let min_distance = fringe / 64.0;
    let is_same = |a: Vec2, b: Vec2| (b - a).length_sq() < min_distance * min_distance;
    let ends_meet = match points {
        [first, .., last] => closed && is_same(*first, *last),
        _ => false,
    };
    if !ends_meet && !points.windows(2).any(|pair| is_same(pair[0], pair[1])) {
        return points;
    }
    buffer.clear();
    for &p in points {
        // Compared with the last point that was kept: many tiny steps still add up.
        if buffer.last().is_none_or(|&last| !is_same(last, p)) {
            buffer.push(p);
        }
    }
    while closed && buffer.len() > 1 && is_same(buffer[0], buffer[buffer.len() - 1]) {
        buffer.pop();
    }
    buffer
}

/// How a stroke's cross section is textured, and how far it reaches from the outline.
#[derive(Clone, Copy)]
pub(super) struct Profile {
    pub uv_outer: Vec2,
    pub uv_inner: Vec2,
    pub outer: f32,
    pub inner: f32,
}

impl Profile {
    /// The texture coordinate on the outline itself.
    fn uv_center(&self) -> Vec2 {
        self.uv_outer
            .lerp(self.uv_inner, self.outer / (self.outer + self.inner))
    }
}

/// The color and thickness to draw a stroke with, or `None` when it is too thin to be seen.
fn visible_stroke(fringe: f32, color: Color, thickness: f32) -> Option<(Color, f32)> {
    let coverage = thickness / fringe;
    if coverage < MIN_COVERAGE {
        None
    } else if coverage < 1.0 {
        Some((color.multiply_alpha(coverage), fringe))
    } else {
        Some((color, thickness))
    }
}

impl Painter<'_> {
    /// How much of a stroke lies outside of the outline.
    pub(super) fn outside_offset(&self, position: StrokePosition, thickness: f32) -> f32 {
        match position {
            StrokePosition::Inside => 0.0,
            StrokePosition::Center => thickness * 0.5,
            StrokePosition::CenterBiased => {
                // Whole pixels, so that a side is always on a pixel boundary. With a whole
                // thickness both are.
                let physical = thickness * self.list.density;
                let whole = physical.trunc();
                let odd = whole % 2.0;
                ((whole / 2.0).trunc() + odd * (physical - whole)) * self.list.fringe
            }
            StrokePosition::Outside => thickness,
        }
    }

    /// `thickness` has to be at least a pixel.
    pub(super) fn stroke_profile(&self, position: StrokePosition, thickness: f32) -> Profile {
        // Without antialiasing the strip is opaque and exactly as wide as the line. With it,
        // the strip is wider by the width of the texture's transparent margin.
        let (uv_outer, uv_inner, margin) =
            if self.list.flags.contains(DrawFlags::ANTI_ALIASED_LINES) {
                let line = self.shared.uvs.line(thickness * self.list.density);
                // Scaled so that the opaque part matches the thickness.
                let [u0, u1] = line.u;
                (
                    vec2(u0, line.v),
                    vec2(u1, line.v),
                    thickness * line.inv_width,
                )
            } else {
                (self.shared.uvs.white, self.shared.uvs.white, 0.0)
            };
        let outer = self.outside_offset(position, thickness) + margin * 0.5;
        Profile {
            uv_outer,
            uv_inner,
            outer,
            inner: thickness + margin - outer,
        }
    }

    fn has_smooth_ends(&self, options: StrokeOptions) -> bool {
        self.list.flags.contains(DrawFlags::ANTI_ALIASED_LINES)
            && (options.anti_aliased_ends
                || self.list.flags.contains(DrawFlags::ANTI_ALIASED_LINE_ENDS))
    }

    /// Draws a line through `points`. A stroke reaches at most `max_inner` inside of the
    /// outline, to keep thick strokes from folding over in the middle of a shape.
    pub(super) fn add_polyline(
        &mut self,
        points: &[Vec2],
        color: Color,
        thickness: f32,
        options: StrokeOptions,
        max_inner: f32,
    ) {
        let mut buffer = std::mem::take(&mut self.shared.merged_points);
        let points = merge_duplicates(points, &mut buffer, options.closed, self.list.fringe);
        self.add_distinct_polyline(points, color, thickness, options, max_inner);
        self.shared.merged_points = buffer;
    }

    fn add_distinct_polyline(
        &mut self,
        points: &[Vec2],
        color: Color,
        thickness: f32,
        options: StrokeOptions,
        max_inner: f32,
    ) {
        let count = points.len();
        if count < 2 || color.is_invisible() {
            return;
        }
        let Some((color, thickness)) = visible_stroke(self.list.fringe, color, thickness) else {
            return;
        };
        let position = options.position.unwrap_or(StrokePosition::Center);
        let mut profile = self.stroke_profile(position, thickness);
        let smooth_ends = self.has_smooth_ends(options);
        let half_fringe = self.list.fringe * 0.5;
        let transparent = color.with_alpha(0.0).to_rgba8();
        let color = color.to_rgba8();

        let list = &mut *self.list;
        let normals = &mut self.shared.normals;
        let lengths_sq = &mut self.shared.lengths_sq;

        // The normal and length of the segment starting at each point.
        normals.clear();
        lengths_sq.clear();
        let mut doubled_area = 0.0;
        for i in 0..count {
            let (p0, p1) = (points[i], points[if i + 1 < count { i + 1 } else { 0 }]);
            let d = p1 - p0;
            let normal = d.normalize_or_zero();
            normals.push(vec2(-normal.y, normal.x));
            lengths_sq.push(d.length_sq());
            // Relative to the first point, for precision.
            doubled_area += (p0 - points[0]).cross(p1 - points[0]);
        }
        if !options.closed {
            // There is no segment after the last point. It takes on the one before.
            normals[count - 1] = normals[count - 2];
            lengths_sq[count - 1] = 0.0;
        } else if doubled_area < 0.0 {
            // Normals point inside for clockwise shapes. Swap sides for the others, so that
            // "inside" means the same for both.
            std::mem::swap(&mut profile.outer, &mut profile.inner);
        }

        // The texture coordinate for points on the outline itself.
        let uv_center = profile.uv_center();
        if profile.inner > max_inner {
            let shown = (profile.outer + max_inner) / (profile.outer + profile.inner);
            profile.uv_inner = profile.uv_outer.lerp(profile.uv_inner, shown);
            profile.inner = max_inner;
        }
        let Profile {
            uv_outer,
            uv_inner,
            outer,
            inner,
        } = profile;

        // Upper bounds: a mitered corner takes 2 vertices and 2 triangles, a beveled one 4
        // and 5. An end takes up to 4 vertices, 2 triangles, and 2 to connect it.
        let (corner_vertices, corner_triangles) = if options.miter { (2, 2) } else { (4, 5) };
        let vertices = count * corner_vertices + if options.closed { 2 } else { 8 };
        // Only the start has to fit into the current command. A line that is too long for it
        // continues in another, below.
        list.reserve((count * corner_triangles + 6) * 3, 16);
        list.buffers.vertices.reserve(vertices);

        // `base` is the first of the last two vertices, one on each side, which the next
        // segment is attached to.
        let first = list.buffers.vertices.len();
        let mut base = list.next_index();
        let connect = |list: &mut super::DrawList, from: u32, to: u32| {
            list.triangle(from, to, to + 1);
            list.triangle(from, to + 1, from + 1);
        };
        let pair = |list: &mut super::DrawList, p: Vec2, n: Vec2, color: [u8; 4]| -> u32 {
            let index = list.next_index();
            list.vertex(p - n * outer, uv_outer, color);
            list.vertex(p + n * inner, uv_inner, color);
            index
        };

        let (mut n1, mut length_sq1);
        let corners = if options.closed {
            // The first pair equals the last one. It is filled in at the end.
            n1 = normals[count - 1];
            length_sq1 = lengths_sq[count - 1];
            pair(list, Vec2::ZERO, Vec2::ZERO, color);
            0..count
        } else {
            n1 = normals[0];
            length_sq1 = lengths_sq[0];
            let dir = vec2(n1.y, -n1.x);
            let mut p = points[0];
            if options.square_caps {
                p -= dir * (thickness * 0.5);
            }
            if smooth_ends {
                let edge = pair(list, p - dir * half_fringe, n1, transparent);
                base = pair(list, p + dir * half_fringe, n1, color);
                connect(list, edge, base);
            } else {
                pair(list, p, n1, color);
            }
            1..count - 1
        };

        for i in corners {
            // Leaves room for this corner and the end.
            if list.next_index() as usize + 8 > MAX_VERTICES_PER_CMD {
                let last = [*list.vertex_mut(base), *list.vertex_mut(base + 1)];
                list.start_base_vertex();
                list.buffers.vertices.extend(last);
                base = 0;
            }

            let p = points[i];
            let (n0, length_sq0) = (n1, length_sq1);
            (n1, length_sq1) = (normals[i], lengths_sq[i]);

            if options.miter {
                let next = pair(list, p, miter_offset(n0, n1), color);
                connect(list, base, next);
                base = next;
                continue;
            }

            let sum = n0 + n1;
            if sum.length_sq() < 1e-6 {
                // The line turns back on itself, so there is no corner to cut and no
                // direction for it to point in. End the line and start it again. Upstream
                // pinches it to a point here.
                let end = pair(list, p, n0, color);
                connect(list, base, end);
                base = pair(list, p, n1, color);
                continue;
            }
            let mut miter = miter_offset(n0, n1);
            let miter_length_sq = miter.length_sq();
            if miter_length_sq <= MITER_LIMIT * MITER_LIMIT {
                let next = pair(list, p, miter, color);
                connect(list, base, next);
                base = next;
                continue;
            }

            // Too sharp for a miter: cut the corner off on the side it points to. On the
            // other side, keep it from overshooting the segments.
            let points_out = n0.cross(n1) > 0.0;
            let reach = if points_out { inner } else { outer };
            let limit_sq = length_sq0.max(length_sq1).max(reach * reach);
            let reach_sq = miter_length_sq * reach * reach;
            if reach_sq > limit_sq {
                miter *= (limit_sq / reach_sq).sqrt();
            }

            // From the middle of the cut to its ends.
            let middle = sum.normalize_or_zero();
            let half_cut = vec2(middle.y, -middle.x) * ((n0.dot(middle) - 1.0) / middle.cross(n0));

            if points_out {
                let next = list.next_index() + 2;
                list.vertex(p - (middle + half_cut) * outer, uv_outer, color);
                list.vertex(p, uv_center, color);
                list.vertex(p - (middle - half_cut) * outer, uv_outer, color);
                list.vertex(p + miter * inner, uv_inner, color);
                let (cut, center) = (next - 2, next - 1);
                // Connect to the previous segment, then fill the corner.
                list.triangle(base, cut, next + 1);
                list.triangle(base, next + 1, base + 1);
                list.triangle(center, next + 1, cut);
                list.triangle(center, cut, next);
                list.triangle(center, next, next + 1);
                base = next;
            } else {
                let next = list.next_index() + 2;
                list.vertex(p + (middle + half_cut) * inner, uv_inner, color);
                list.vertex(p, uv_center, color);
                list.vertex(p - miter * outer, uv_outer, color);
                list.vertex(p + (middle - half_cut) * inner, uv_inner, color);
                let (cut, center) = (next - 2, next - 1);
                list.triangle(base, next, cut);
                list.triangle(base, cut, base + 1);
                list.triangle(center, cut, next);
                list.triangle(center, next, next + 1);
                list.triangle(center, next + 1, cut);
                base = next;
            }
        }

        if options.closed {
            list.buffers.vertices[first] = *list.vertex_mut(base);
            list.buffers.vertices[first + 1] = *list.vertex_mut(base + 1);
        } else {
            let n = normals[count - 1];
            let dir = vec2(n.y, -n.x);
            let mut p = points[count - 1];
            if options.square_caps {
                p += dir * (thickness * 0.5);
            }
            if smooth_ends {
                let next = pair(list, p - dir * half_fringe, n, color);
                connect(list, base, next);
                let edge = pair(list, p + dir * half_fringe, n, transparent);
                connect(list, next, edge);
            } else {
                let next = pair(list, p, n, color);
                connect(list, base, next);
            }
        }
    }

    /// [`add_polyline`](Self::add_polyline) for two points, which are common enough to be
    /// worth their own function.
    pub(super) fn add_line(
        &mut self,
        p1: Vec2,
        p2: Vec2,
        color: Color,
        thickness: f32,
        options: StrokeOptions,
    ) {
        if color.is_invisible() {
            return;
        }
        let Some((color, thickness)) = visible_stroke(self.list.fringe, color, thickness) else {
            return;
        };
        let position = options.position.unwrap_or(StrokePosition::Center);
        let Profile {
            uv_outer,
            uv_inner,
            outer,
            inner,
        } = self.stroke_profile(position, thickness);
        let smooth_ends = self.has_smooth_ends(options);

        let dir = (p2 - p1).normalize_or_zero();
        let normal = vec2(-dir.y, dir.x);
        let cap = if options.square_caps {
            dir * (thickness * 0.5)
        } else {
            Vec2::ZERO
        };
        let (p1, p2) = (p1 - cap, p2 + cap);

        let opaque = color.to_rgba8();
        if smooth_ends {
            let half_fringe = dir * (self.list.fringe * 0.5);
            let transparent = color.with_alpha(0.0).to_rgba8();
            let base = self.list.reserve(18, 8);
            let list = &mut *self.list;
            for (p, color) in [
                (p1 - half_fringe, transparent),
                (p1 + half_fringe, opaque),
                (p2 - half_fringe, opaque),
                (p2 + half_fringe, transparent),
            ] {
                list.vertex(p - normal * outer, uv_outer, color);
                list.vertex(p + normal * inner, uv_inner, color);
            }
            for i in [base, base + 2, base + 4] {
                list.quad_indices(i, i + 2, i + 3, i + 1);
            }
        } else {
            let base = self.list.reserve(6, 4);
            let list = &mut *self.list;
            list.quad_indices(base, base + 2, base + 3, base + 1);
            for p in [p1, p2] {
                list.vertex(p - normal * outer, uv_outer, opaque);
                list.vertex(p + normal * inner, uv_inner, opaque);
            }
        }
    }

    /// A horizontal line, reaching down from `y` unless positioned otherwise.
    pub(super) fn add_line_h(
        &mut self,
        [x0, x1]: [f32; 2],
        y: f32,
        color: Color,
        thickness: f32,
        options: StrokeOptions,
    ) {
        let position = options.position.unwrap_or(StrokePosition::Inside);
        let top = y - self.outside_offset(position, thickness);
        let rect = Rect::new([x0, top], [x1, top + thickness]);
        if !self.add_aligned_line(rect, thickness, color, options) {
            let options = options.or_position(StrokePosition::Inside);
            self.add_line(vec2(x0, y), vec2(x1, y), color, thickness, options);
        }
    }

    /// A vertical line, reaching right from `x` unless positioned otherwise.
    pub(super) fn add_line_v(
        &mut self,
        x: f32,
        [y0, y1]: [f32; 2],
        color: Color,
        thickness: f32,
        options: StrokeOptions,
    ) {
        let position = options.position.unwrap_or(StrokePosition::Inside);
        let left = x - self.outside_offset(position, thickness);
        let rect = Rect::new([left, y0], [left + thickness, y1]);
        if !self.add_aligned_line(rect, thickness, color, options) {
            // From bottom to top, so that "inside" is to the right.
            let options = options.or_position(StrokePosition::Inside);
            self.add_line(vec2(x, y1), vec2(x, y0), color, thickness, options);
        }
    }

    /// Draws a line as a plain rectangle, if it is on the pixel grid. Otherwise a line takes
    /// fewer triangles than an antialiased rectangle.
    fn add_aligned_line(
        &mut self,
        rect: Rect,
        thickness: f32,
        color: Color,
        options: StrokeOptions,
    ) -> bool {
        let aligned = self.list.is_rect_aligned(rect) && !options.square_caps;
        if aligned && thickness > 0.0 && !color.is_invisible() {
            self.list
                .prim_rect(rect, self.shared.uvs.white, color.to_rgba8());
        }
        aligned
    }
}
