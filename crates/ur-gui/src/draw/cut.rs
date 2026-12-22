//! Cuts triangles that have been drawn into pieces, for gradients and for shadows with a hole where
//! the shape is.

use super::list::Vertex;
use crate::math::Vec2;

/// A triangle has 3 corners, and each cut adds one at most. Not nearly all of the cuts go through the
/// same one.
const MAX_CORNERS: usize = 24;

/// A convex piece of a triangle.
#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    corners: [Vertex; MAX_CORNERS],
    len: usize,
}

impl Piece {
    pub fn new(triangle: [Vertex; 3]) -> Self {
        let mut piece = Self::empty();
        triangle.into_iter().for_each(|corner| piece.push(corner));
        piece
    }

    fn empty() -> Self {
        Self {
            corners: [Vertex::default(); MAX_CORNERS],
            len: 0,
        }
    }

    fn push(&mut self, corner: Vertex) {
        if self.len < MAX_CORNERS {
            self.corners[self.len] = corner;
            self.len += 1;
        }
    }

    pub fn corners(&self) -> &[Vertex] {
        &self.corners[..self.len]
    }

    pub fn center(&self) -> Vec2 {
        let sum = self.corners().iter().fold(Vec2::ZERO, |sum, v| sum + v.pos);
        sum / self.len.max(1) as f32
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        self.len < 3
    }

    /// Cuts along a line. `distance` is that of a point from it, positive on one side and negative
    /// on the other. Returns what is on either side.
    pub fn split(&self, distance: impl Fn(Vec2) -> f32) -> (Self, Self) {
        let mut distances = [0.0; MAX_CORNERS];
        let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
        for (d, corner) in distances.iter_mut().zip(self.corners()) {
            *d = distance(corner.pos);
            min = min.min(*d);
            max = max.max(*d);
        }
        if min >= 0.0 {
            return (*self, Self::empty());
        }
        if max <= 0.0 {
            return (Self::empty(), *self);
        }
        let (mut positive, mut negative) = (Self::empty(), Self::empty());
        for i in 0..self.len {
            let next = (i + 1) % self.len;
            let (a, b) = (self.corners[i], self.corners[next]);
            let (da, db) = (distances[i], distances[next]);
            if da >= 0.0 {
                positive.push(a);
            }
            if da <= 0.0 {
                negative.push(a);
            }
            if da * db < 0.0 {
                let middle = between(a, da, b, db);
                positive.push(middle);
                negative.push(middle);
            }
        }
        (positive, negative)
    }
}

/// The point where the distance is zero. Two triangles that share an edge have to get exactly the
/// same one, or there would be gaps between them, so it does not depend on the direction.
fn between(a: Vertex, da: f32, b: Vertex, db: f32) -> Vertex {
    let is_swapped = (a.pos.x, a.pos.y) > (b.pos.x, b.pos.y);
    let (a, da, b, db) = if is_swapped {
        (b, db, a, da)
    } else {
        (a, da, b, db)
    };
    let t = da / (da - db);
    Vertex {
        pos: a.pos.lerp(b.pos, t),
        uv: a.uv.lerp(b.uv, t),
        color: std::array::from_fn(|c| {
            let (a, b) = (f32::from(a.color[c]), f32::from(b.color[c]));
            (a + (b - a) * t + 0.5) as u8
        }),
    }
}

/// Triangles that are not in a draw list yet.
#[derive(Debug, Default)]
pub(super) struct Triangles {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Triangles {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    pub fn push(&mut self, piece: &Piece, color: impl Fn(&Vertex) -> [u8; 4]) {
        if piece.is_empty() {
            return;
        }
        let first = self.vertices.len() as u32;
        let corners = piece.corners().iter();
        self.vertices.extend(corners.map(|corner| Vertex {
            color: color(corner),
            ..*corner
        }));
        for i in 2..piece.len as u32 {
            self.indices.extend([first, first + i - 1, first + i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::vec2;

    fn vertex(x: f32, y: f32) -> Vertex {
        Vertex {
            pos: vec2(x, y),
            uv: vec2(x * 2.0, y),
            color: [(x * 10.0) as u8; 4],
        }
    }

    fn area(piece: &Piece) -> f32 {
        let corners = piece.corners();
        let edges = (0..corners.len()).map(|i| (i, (i + 1) % corners.len()));
        edges
            .map(|(i, next)| corners[i].pos.cross(corners[next].pos))
            .sum::<f32>()
            .abs()
            / 2.0
    }

    #[test]
    fn pieces_make_up_the_whole() {
        let whole = Piece::new([vertex(0.0, 0.0), vertex(10.0, 0.0), vertex(0.0, 10.0)]);
        let (left, right) = whole.split(|p| 4.0 - p.x);
        assert_eq!((left.corners().len(), right.corners().len()), (4, 3));
        assert_eq!((area(&left), area(&right)), (32.0, 18.0));
        let cut = left.corners().iter().filter(|v| v.pos.x == 4.0);
        for vertex in cut {
            assert_eq!((vertex.uv.x, vertex.color), (8.0, [40; 4]));
        }
        // Not touched.
        let (all, nothing) = whole.split(|p| p.x + 1.0);
        assert!(nothing.is_empty());
        assert_eq!(all.corners(), whole.corners());
        // Through a corner.
        let (above, below) = whole.split(|p| p.x - p.y);
        assert_eq!((area(&above), area(&below)), (25.0, 25.0));
    }

    #[test]
    fn neighbors_are_cut_at_the_same_point() {
        let (a, b) = (vertex(0.1, 0.7), vertex(9.3, 5.9));
        let distance = |p: Vec2| p.x * 0.3 + p.y * 0.8 - 3.1;
        let (da, db) = (distance(a.pos), distance(b.pos));
        assert_eq!(between(a, da, b, db), between(b, db, a, da));
    }
}
