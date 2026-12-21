//! Splits concave polygons into triangles.
//!
//! Ported from `imgui_draw.cpp`, "ImTriangulator". Based on "Triangulation by Ear Clipping":
//! <https://www.geometrictools.com/Documentation/TriangulationByEarClipping.pdf>. Takes
//! O(n²) time.

use crate::math::Vec2;
use crate::math::geometry::{triangle_contains_point, triangle_is_clockwise};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Corner {
    Convex,
    /// Convex, and its triangle contains no other point: it can be cut off.
    Ear,
    Reflex,
}

/// A point of the polygon that is left, linked to its neighbors.
#[derive(Clone, Copy, Debug)]
struct Node {
    corner: Corner,
    next: u32,
    prev: u32,
}

/// Keeps its buffers between runs.
#[derive(Debug, Default)]
pub(super) struct Triangulator {
    nodes: Vec<Node>,
    ears: Vec<u32>,
    reflexes: Vec<u32>,
}

impl Triangulator {
    /// Passes the `points.len() - 2` triangles of a polygon to `emit`, as indices into
    /// `points`. The polygon must not have holes or intersect itself; then the triangles
    /// are still in range but do not match the shape.
    pub fn run(&mut self, points: &[Vec2], mut emit: impl FnMut([u32; 3])) {
        let count = points.len() as u32;
        if count < 3 {
            return;
        }
        // Ears are only recognized when walking clockwise. Upstream turns around when it
        // runs out of ears, but by then it may have cut off a corner that was not one.
        let doubled_area: f32 = (0..points.len())
            .map(|i| {
                let next = if i + 1 < points.len() { i + 1 } else { 0 };
                (points[i] - points[0]).cross(points[next] - points[0])
            })
            .sum();
        self.nodes.clear();
        self.nodes.extend((0..count).map(|i| {
            let (next, prev) = ((i + 1) % count, (i + count - 1) % count);
            let (next, prev) = if doubled_area < 0.0 {
                (prev, next)
            } else {
                (next, prev)
            };
            Node {
                corner: Corner::Convex,
                next,
                prev,
            }
        }));

        let mut start = 0;
        self.classify_all(points, count);
        for _ in 0..count - 2 {
            // Without an ear the polygon is degenerate. Take any corner, as filling it like a
            // convex polygon would.
            let ear = self.ears.pop().unwrap_or(start);
            let Node { next, prev, .. } = self.nodes[ear as usize];
            emit([prev, ear, next]);

            self.nodes[prev as usize].next = next;
            self.nodes[next as usize].prev = prev;
            if self.nodes[ear as usize].corner == Corner::Reflex {
                remove(&mut self.reflexes, ear);
            }
            if ear == start {
                start = next;
            }
            self.reclassify(points, prev);
            self.reclassify(points, next);
        }
    }

    fn classify_all(&mut self, points: &[Vec2], count: u32) {
        self.ears.clear();
        self.reflexes.clear();
        for i in 0..count {
            let [a, b, c] = self.triangle(i).map(|i| points[i as usize]);
            if !triangle_is_clockwise(a, b, c) {
                self.nodes[i as usize].corner = Corner::Reflex;
                self.reflexes.push(i);
            }
        }
        // Finding ears takes all of the reflex corners.
        for i in 0..count {
            if self.nodes[i as usize].corner == Corner::Convex && self.is_ear(points, i) {
                self.nodes[i as usize].corner = Corner::Ear;
                self.ears.push(i);
            }
        }
    }

    fn triangle(&self, i: u32) -> [u32; 3] {
        let node = self.nodes[i as usize];
        [node.prev, i, node.next]
    }

    /// Whether a convex corner's triangle is free of other points. Only reflex corners can
    /// be inside of it.
    fn is_ear(&self, points: &[Vec2], i: u32) -> bool {
        let corners = self.triangle(i);
        let [a, b, c] = corners.map(|i| points[i as usize]);
        !self.reflexes.iter().any(|&reflex| {
            !corners.contains(&reflex) && triangle_contains_point(a, b, c, points[reflex as usize])
        })
    }

    /// Updates a corner after one of its neighbors was cut off.
    fn reclassify(&mut self, points: &[Vec2], i: u32) {
        let [a, b, c] = self.triangle(i).map(|i| points[i as usize]);
        let corner = if !triangle_is_clockwise(a, b, c) {
            Corner::Reflex
        } else if self.is_ear(points, i) {
            Corner::Ear
        } else {
            Corner::Convex
        };
        let before = std::mem::replace(&mut self.nodes[i as usize].corner, corner);
        if before == corner {
            return;
        }
        match before {
            Corner::Reflex => remove(&mut self.reflexes, i),
            Corner::Ear => remove(&mut self.ears, i),
            Corner::Convex => {}
        }
        match corner {
            Corner::Reflex => self.reflexes.push(i),
            Corner::Ear => self.ears.push(i),
            Corner::Convex => {}
        }
    }
}

fn remove(list: &mut Vec<u32>, value: u32) {
    if let Some(at) = list.iter().position(|&v| v == value) {
        list.swap_remove(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::geometry::triangle_area;
    use crate::math::vec2;

    fn triangulate(points: &[Vec2]) -> Vec<[u32; 3]> {
        let mut triangles = Vec::new();
        Triangulator::default().run(points, |t| triangles.push(t));
        triangles
    }

    fn polygon_area(points: &[Vec2]) -> f32 {
        let doubled: f32 = (0..points.len())
            .map(|i| points[i].cross(points[(i + 1) % points.len()]))
            .sum();
        doubled.abs() * 0.5
    }

    fn check(points: &[Vec2]) {
        let triangles = triangulate(points);
        assert_eq!(triangles.len(), points.len() - 2);
        let area: f32 = triangles
            .iter()
            .map(|t| t.map(|i| points[i as usize]))
            .map(|[a, b, c]| triangle_area(a, b, c))
            .sum();
        let expected = polygon_area(points);
        assert!(
            (area - expected).abs() < expected * 1e-3,
            "{area} instead of {expected}"
        );
    }

    fn star(tips: usize) -> Vec<Vec2> {
        (0..tips * 2)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::PI / tips as f32;
                Vec2::from_angle(angle) * if i % 2 == 0 { 50.0 } else { 15.0 }
            })
            .collect()
    }

    #[test]
    fn covers_concave_polygons_in_either_direction() {
        let l_shape = vec![
            vec2(0.0, 0.0),
            vec2(30.0, 0.0),
            vec2(30.0, 10.0),
            vec2(10.0, 10.0),
            vec2(10.0, 40.0),
            vec2(0.0, 40.0),
        ];
        for mut points in [l_shape, star(5), star(24)] {
            check(&points);
            points.reverse();
            check(&points);
        }
    }

    #[test]
    fn degenerate_polygons_do_not_panic() {
        assert_eq!(triangulate(&[]).len(), 0);
        assert_eq!(triangulate(&[Vec2::ZERO; 2]).len(), 0);
        assert_eq!(triangulate(&[Vec2::ZERO; 6]).len(), 4);
        // Self-intersecting.
        let bow = [
            vec2(0.0, 0.0),
            vec2(10.0, 10.0),
            vec2(10.0, 0.0),
            vec2(0.0, 10.0),
        ];
        assert_eq!(triangulate(&bow).len(), 2);
    }
}
