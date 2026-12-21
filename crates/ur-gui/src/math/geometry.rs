//! Points, segments, triangles and Bézier curves.
//!
//! Ported from `imgui.cpp`, "MISC HELPERS/UTILITIES (Geometry functions)", and the curve
//! code of `imgui_draw.cpp`.

use super::Vec2;

/// The deepest subdivision of a curve: up to 1024 segments.
const MAX_CURVE_DEPTH: u32 = 10;

/// The point on the segment `a`..`b` closest to `p`.
pub fn line_closest_point(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    let ab = b - a;
    let dot = (p - a).dot(ab);
    let length_sq = ab.length_sq();
    // `<=` also covers a segment without length.
    if dot <= 0.0 {
        a
    } else if dot >= length_sq {
        b
    } else {
        a + ab * (dot / length_sq)
    }
}

/// Whether `p` is inside the triangle, whatever its winding.
pub fn triangle_contains_point(a: Vec2, b: Vec2, c: Vec2, p: Vec2) -> bool {
    let b1 = (p - b).cross(a - b) < 0.0;
    let b2 = (p - c).cross(b - c) < 0.0;
    let b3 = (p - a).cross(c - a) < 0.0;
    b1 == b2 && b2 == b3
}

/// The weights of `a`, `b` and `c` that add up to `p`.
pub fn triangle_barycentric_coords(a: Vec2, b: Vec2, c: Vec2, p: Vec2) -> [f32; 3] {
    let (v0, v1, v2) = (b - a, c - a, p - a);
    let denom = v0.cross(v1);
    let v = v2.cross(v1) / denom;
    let w = v0.cross(v2) / denom;
    [1.0 - v - w, v, w]
}

/// The point on the triangle's outline closest to `p`.
pub fn triangle_closest_point(a: Vec2, b: Vec2, c: Vec2, p: Vec2) -> Vec2 {
    let candidates = [
        line_closest_point(a, b, p),
        line_closest_point(b, c, p),
        line_closest_point(c, a, p),
    ];
    let mut best = candidates[0];
    for q in candidates {
        if (p - q).length_sq() < (p - best).length_sq() {
            best = q;
        }
    }
    best
}

pub fn triangle_area(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (b - a).cross(c - a).abs() * 0.5
}

/// Whether the corners run clockwise on screen (y pointing down).
pub fn triangle_is_clockwise(a: Vec2, b: Vec2, c: Vec2) -> bool {
    (b - a).cross(c - b) > 0.0
}

/// The point at `t` in 0..=1 on the cubic Bézier curve with these control points.
pub fn bezier_cubic([p1, p2, p3, p4]: [Vec2; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    p1 * (u * u * u) + p2 * (3.0 * u * u * t) + p3 * (3.0 * u * t * t) + p4 * (t * t * t)
}

/// The point at `t` in 0..=1 on the quadratic Bézier curve with these control points.
pub fn bezier_quadratic([p1, p2, p3]: [Vec2; 3], t: f32) -> Vec2 {
    let u = 1.0 - t;
    p1 * (u * u) + p2 * (2.0 * u * t) + p3 * (t * t)
}

/// Splits a cubic Bézier curve into segments that stay within `max_error` of it, passing
/// each segment's end to `emit`. The curve's first point is not emitted; its last always is.
pub fn flatten_bezier_cubic(points: [Vec2; 4], max_error: f32, emit: &mut impl FnMut(Vec2)) {
    flatten_cubic_step(points, max_error * max_error, 0, emit);
}

fn flatten_cubic_step(
    [p1, p2, p3, p4]: [Vec2; 4],
    max_error_sq: f32,
    depth: u32,
    emit: &mut impl FnMut(Vec2),
) {
    let d = p4 - p1;
    let d2 = (p2 - p4).cross(d).abs();
    let d3 = (p3 - p4).cross(d).abs();
    // Upstream drops the end point when it runs out of depth. It is needed either way.
    if (d2 + d3) * (d2 + d3) < max_error_sq * d.length_sq() || depth >= MAX_CURVE_DEPTH {
        emit(p4);
        return;
    }
    let mid = |a: Vec2, b: Vec2| (a + b) * 0.5;
    let (p12, p23, p34) = (mid(p1, p2), mid(p2, p3), mid(p3, p4));
    let (p123, p234) = (mid(p12, p23), mid(p23, p34));
    let p1234 = mid(p123, p234);
    flatten_cubic_step([p1, p12, p123, p1234], max_error_sq, depth + 1, emit);
    flatten_cubic_step([p1234, p234, p34, p4], max_error_sq, depth + 1, emit);
}

/// [`flatten_bezier_cubic`] for a quadratic curve.
pub fn flatten_bezier_quadratic(points: [Vec2; 3], max_error: f32, emit: &mut impl FnMut(Vec2)) {
    flatten_quadratic_step(points, max_error * max_error, 0, emit);
}

fn flatten_quadratic_step(
    [p1, p2, p3]: [Vec2; 3],
    max_error_sq: f32,
    depth: u32,
    emit: &mut impl FnMut(Vec2),
) {
    let d = p3 - p1;
    let det = (p2 - p3).cross(d);
    if det * det * 4.0 < max_error_sq * d.length_sq() || depth >= MAX_CURVE_DEPTH {
        emit(p3);
        return;
    }
    let mid = |a: Vec2, b: Vec2| (a + b) * 0.5;
    let (p12, p23) = (mid(p1, p2), mid(p2, p3));
    let p123 = mid(p12, p23);
    flatten_quadratic_step([p1, p12, p123], max_error_sq, depth + 1, emit);
    flatten_quadratic_step([p123, p23, p3], max_error_sq, depth + 1, emit);
}

/// The point closest to `p` on a cubic Bézier curve, flattened to within `max_error`.
pub fn bezier_cubic_closest_point(points: [Vec2; 4], p: Vec2, max_error: f32) -> Vec2 {
    let mut last = points[0];
    let mut closest = last;
    flatten_bezier_cubic(points, max_error, &mut |end| {
        let candidate = line_closest_point(last, end, p);
        if (p - candidate).length_sq() < (p - closest).length_sq() {
            closest = candidate;
        }
        last = end;
    });
    closest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::vec2;

    #[test]
    fn closest_point_on_line() {
        let (a, b) = (vec2(0.0, 0.0), vec2(10.0, 0.0));
        assert_eq!(line_closest_point(a, b, vec2(3.0, 5.0)), vec2(3.0, 0.0));
        assert_eq!(line_closest_point(a, b, vec2(-3.0, 5.0)), a);
        assert_eq!(line_closest_point(a, b, vec2(13.0, 5.0)), b);
        assert_eq!(line_closest_point(a, a, vec2(13.0, 5.0)), a);
    }

    #[test]
    fn triangle_queries() {
        let (a, b, c) = (vec2(0.0, 0.0), vec2(10.0, 0.0), vec2(0.0, 10.0));
        assert!(triangle_contains_point(a, b, c, vec2(2.0, 2.0)));
        assert!(triangle_contains_point(a, c, b, vec2(2.0, 2.0)));
        assert!(!triangle_contains_point(a, b, c, vec2(8.0, 8.0)));
        assert!(triangle_is_clockwise(a, b, c));
        assert_eq!(triangle_area(a, b, c), 50.0);
        assert_eq!(
            triangle_barycentric_coords(a, b, c, vec2(5.0, 2.5)),
            [0.25, 0.5, 0.25]
        );
        assert_eq!(
            triangle_closest_point(a, b, c, vec2(4.0, -3.0)),
            vec2(4.0, 0.0)
        );
    }

    #[test]
    fn flattened_curve_stays_close() {
        let curve = [
            vec2(0.0, 0.0),
            vec2(0.0, 80.0),
            vec2(100.0, -60.0),
            vec2(100.0, 50.0),
        ];
        let mut points = vec![curve[0]];
        flatten_bezier_cubic(curve, 0.25, &mut |p| points.push(p));
        assert_eq!(*points.last().unwrap(), curve[3]);
        for i in 0..=100 {
            let p = bezier_cubic(curve, i as f32 / 100.0);
            let distance = points
                .windows(2)
                .map(|s| (p - line_closest_point(s[0], s[1], p)).length())
                .fold(f32::MAX, f32::min);
            assert!(distance < 0.3, "{distance} at {i}");
        }
    }

    #[test]
    fn curve_reaches_its_end_when_depth_runs_out() {
        let curve = [
            vec2(0.0, 0.0),
            vec2(1e6, 1e6),
            vec2(-1e6, 1e6),
            vec2(5.0, 0.0),
        ];
        let mut last = curve[0];
        flatten_bezier_cubic(curve, 1e-3, &mut |p| last = p);
        assert_eq!(last, curve[3]);
    }
}
