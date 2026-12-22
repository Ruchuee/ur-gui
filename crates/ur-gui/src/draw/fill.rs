//! Filled polygons.
//!
//! Ported from `imgui_draw.cpp`: `AddConvexPolyFilled` and `AddConcavePolyFilled`. Smooth
//! edges are a one-pixel band of triangles around the shape that fades to transparent.

use super::DrawFlags;
use super::painter::Painter;
use super::stroke::{MITER_LIMIT, merge_duplicates, miter_offset};
use crate::math::{Color, Vec2, vec2};

/// How many corners of a convex polygon can be sharp enough to exceed the miter limit.
///
/// Each corner turns the outline by at least the angle at the limit, and the turns add up to
/// a full circle: `floor(360 / (180 - 2 * acos(1 / limit)))` for the limit of 4.
const MAX_BEVELS: usize = 2;

impl Painter<'_> {
    /// Computes the outward normal and the squared length of the edge starting at each
    /// point, for either winding order.
    ///
    /// Upstream requires clockwise polygons and smooths others inward.
    pub(super) fn compute_edges(&mut self, points: &[Vec2]) {
        let normals = &mut self.shared.normals;
        let lengths_sq = &mut self.shared.lengths_sq;
        normals.clear();
        lengths_sq.clear();
        let mut doubled_area = 0.0;
        for (i, &p0) in points.iter().enumerate() {
            let p1 = points[if i + 1 < points.len() { i + 1 } else { 0 }];
            let d = p1 - p0;
            let dir = d.normalize_or_zero();
            normals.push(vec2(dir.y, -dir.x));
            lengths_sq.push(d.length_sq());
            // Relative to the first point, for precision.
            doubled_area += (p0 - points[0]).cross(p1 - points[0]);
        }
        if doubled_area < 0.0 {
            for normal in normals {
                *normal = -*normal;
            }
        }
    }

    /// Fills a convex polygon. With `miter`, the caller promises that no corner is sharper
    /// than the miter limit.
    pub(super) fn add_convex_filled(&mut self, points: &[Vec2], color: Color, miter: bool) {
        let mut buffer = std::mem::take(&mut self.shared.merged_points);
        let points = merge_duplicates(points, &mut buffer, true, self.list.fringe);
        self.add_distinct_convex(points, color, miter);
        self.shared.merged_points = buffer;
    }

    fn add_distinct_convex(&mut self, points: &[Vec2], color: Color, miter: bool) {
        let count = points.len();
        if count < 3 || color.is_invisible() {
            return;
        }
        let uv = self.shared.uvs.white;
        let opaque = color.to_rgba8();
        if !self.list.flags.contains(DrawFlags::ANTI_ALIASED_FILL) {
            let base = self.list.reserve((count - 2) * 3, count);
            for &p in points {
                self.list.vertex(p, uv, opaque);
            }
            for i in 2..count as u32 {
                self.list.triangle(base, base + i - 1, base + i);
            }
            return;
        }

        self.compute_edges(points);
        let transparent = color.with_alpha(0.0).to_rgba8();
        let half_fringe = self.list.fringe * 0.5;
        let list = &mut *self.list;
        let (normals, lengths_sq) = (&self.shared.normals, &self.shared.lengths_sq);

        // For each corner an inner vertex followed by an outer one, or two at a bevel. The
        // corner before the current one is always `previous`; the first is attached to the
        // last at the end.
        let base = list.reserve(
            ((count - 2) + count * 2 + MAX_BEVELS) * 3,
            count * 2 + MAX_BEVELS,
        );
        let mut bevels = 0;
        // Inner and outer vertex.
        let mut first = (0, 0);
        let mut previous: Option<(u32, u32)> = None;
        let mut previous_inner = base;
        let connect = |list: &mut super::DrawList, from: (u32, u32), to: (u32, u32)| {
            list.triangle(from.1, to.1, to.0);
            list.triangle(from.1, to.0, from.0);
        };
        for i in 0..count {
            let before = if i > 0 { i - 1 } else { count - 1 };
            let (p, n0, n1) = (points[i], normals[before], normals[i]);
            let mut offset = miter_offset(n0, n1);
            let length_sq = offset.length_sq();
            let bevel = !miter && length_sq > MITER_LIMIT * MITER_LIMIT && bevels < MAX_BEVELS;
            if bevel {
                // Keep the inner vertex from shooting out of the polygon. The larger length
                // is intentional: the smaller one limits too much where a short edge is next
                // to a long one. This only has to keep the worst case within the shape.
                let limit_sq = lengths_sq[before].max(lengths_sq[i]);
                let reach_sq = length_sq * half_fringe * half_fringe;
                if reach_sq > limit_sq {
                    offset *= (limit_sq / reach_sq).sqrt();
                }
            }
            offset *= half_fringe;

            let inner = list.next_index();
            list.vertex(p - offset, uv, opaque);
            // What the edge before and the edge after are attached to.
            let (mut start, end) = ((inner, inner + 1), (inner, inner + 1 + u32::from(bevel)));
            if bevel {
                bevels += 1;
                list.vertex(p + n0 * half_fringe, uv, transparent);
                list.vertex(p + n1 * half_fringe, uv, transparent);
                list.triangle(start.1, end.1, inner);
            } else {
                list.vertex(p + offset, uv, transparent);
                start = end;
            }
            match previous {
                Some(previous) => connect(list, previous, start),
                None => first = start,
            }
            previous = Some(end);

            // The inside is a fan around the first corner.
            if i >= 2 {
                list.triangle(base, previous_inner, inner);
            }
            previous_inner = inner;
        }
        if let Some(previous) = previous {
            connect(list, previous, first);
        }
    }

    /// Fills any polygon without holes or self-intersections. Takes O(n²) time.
    pub(super) fn add_concave_filled(&mut self, points: &[Vec2], color: Color) {
        let mut buffer = std::mem::take(&mut self.shared.merged_points);
        let points = merge_duplicates(points, &mut buffer, true, self.list.fringe);
        self.add_distinct_concave(points, color);
        self.shared.merged_points = buffer;
    }

    fn add_distinct_concave(&mut self, points: &[Vec2], color: Color) {
        let count = points.len();
        if count < 3 || color.is_invisible() {
            return;
        }
        let uv = self.shared.uvs.white;
        let opaque = color.to_rgba8();
        let smooth = self.list.flags.contains(DrawFlags::ANTI_ALIASED_FILL);
        // With smooth edges, inner and outer vertices alternate.
        let stride = if smooth { 2 } else { 1 };
        if smooth {
            self.compute_edges(points);
        }
        let list = &mut *self.list;
        let base = list.reserve(((count - 2) + count * 2) * 3, count * 2);
        self.shared.triangulator.run(points, |[a, b, c]| {
            list.triangle(base + a * stride, base + b * stride, base + c * stride);
        });
        if !smooth {
            for &p in points {
                list.vertex(p, uv, opaque);
            }
            return;
        }

        let transparent = color.with_alpha(0.0).to_rgba8();
        let half_fringe = list.fringe * 0.5;
        let normals = &self.shared.normals;
        for i in 0..count {
            let before = if i > 0 { i - 1 } else { count - 1 };
            // Sharp corners point inward as well as outward here, so instead of beveling
            // them the offset is limited.
            let mut offset = miter_offset(normals[before], normals[i]);
            let length_sq = offset.length_sq();
            if length_sq > MITER_LIMIT * MITER_LIMIT {
                offset *= MITER_LIMIT / length_sq.sqrt();
            }
            offset *= half_fringe;
            list.vertex(points[i] - offset, uv, opaque);
            list.vertex(points[i] + offset, uv, transparent);

            let (inner, outer) = (base + i as u32 * 2, base + i as u32 * 2 + 1);
            let (inner_before, outer_before) =
                (base + before as u32 * 2, base + before as u32 * 2 + 1);
            list.triangle(inner, inner_before, outer_before);
            list.triangle(outer_before, outer, inner);
        }
    }
}
