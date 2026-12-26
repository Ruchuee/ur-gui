//! Finished shapes, to be drawn again somewhere else.
//!
//! A user interface has the same few shapes over and over: radio buttons, the arrows of combo boxes and
//! tree nodes, the corners that windows are resized by. Finding out where their edges go takes much
//! longer than copying them. Upstream computes them each time.

use super::list::Vertex;
use super::{Corners, DrawFlags, DrawList, Painter, StrokePosition};
use crate::math::{Color, Dir, Vec2};
use crate::text::FastHasher;
use std::hash::Hasher;

/// How many shapes are kept.
const PLACES: usize = 128;

/// In how many places next to each other a shape can be. If others are in use in all of them, it is not
/// kept. Taking turns would draw some shapes in a slightly different way in each frame.
const NEAR: usize = 4;

/// How many numbers a shape can depend on.
const MOST_SIZES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    Circle,
    CircleStroke(StrokePosition),
    Arrow(Dir),
    MenuArrow,
    CheckMark,
    Cross,
    /// What a window is resized by, at the corner with this number.
    ResizeGrip(u8),
    /// Around a rectangle with these round corners.
    Shadow(Corners),
}

impl ShapeKind {
    fn number(self) -> u32 {
        match self {
            Self::Circle => 0,
            Self::MenuArrow => 1,
            Self::CheckMark => 2,
            Self::Cross => 3,
            Self::CircleStroke(position) => 4 + position as u32,
            Self::Arrow(dir) => 8 + dir as u32,
            Self::ResizeGrip(corner) => 12 + u32::from(corner),
            Self::Shadow(corners) => 16 + u32::from(corners.bits()),
        }
    }
}

/// What the triangles of a shape depend on, apart from its color and where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ShapeKey {
    kind: ShapeKind,
    /// The bits of its measures. Those that it does not have are 0.
    sizes: [u32; MOST_SIZES],
    density: u32,
    flags: DrawFlags,
}

impl ShapeKey {
    fn new<const N: usize>(list: &DrawList, kind: ShapeKind, sizes: [f32; N]) -> Self {
        const { assert!(N <= MOST_SIZES) };
        let mut all = [0; MOST_SIZES];
        for (place, size) in all.iter_mut().zip(sizes) {
            *place = size.to_bits();
        }
        Self {
            kind,
            sizes: all,
            density: list.density.to_bits(),
            flags: list.flags,
        }
    }

    fn place(&self) -> usize {
        let mut hasher = FastHasher::default();
        let mut write = |a: u32, b: u32| hasher.write_u64(u64::from(a) << 32 | u64::from(b));
        write(self.density, self.kind.number());
        for &[a, b] in self.sizes.as_chunks::<2>().0 {
            write(a, b);
        }
        hasher.finish() as usize % PLACES
    }
}

#[derive(Clone, Debug)]
struct Finished {
    key: ShapeKey,
    /// Copied when it was asked for a second time. A size that is just growing comes only once.
    is_kept: bool,
    /// The last frame that it was asked for in.
    used: u64,
    /// Relative to its origin. The color is white, or nothing at the smooth edge.
    vertices: Vec<Vertex>,
    indices: Vec<u16>,
}

/// What to do about a shape that is about to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lookup {
    /// It has been drawn.
    Done,
    /// Draw it, and then [keep](ShapeCache::keep) it.
    Keep,
    /// Just draw it.
    Draw,
}

#[derive(Clone, Debug)]
pub(super) struct ShapeCache {
    shapes: [Option<Finished>; PLACES],
    /// Counts the frames.
    frame: u64,
}

impl ShapeCache {
    pub fn new() -> Self {
        Self {
            shapes: [const { None }; PLACES],
            frame: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    fn near(key: &ShapeKey) -> impl Iterator<Item = usize> + Clone + use<> {
        let first = key.place();
        (0..NEAR).map(move |i| (first + i) % PLACES)
    }

    fn find(&self, key: &ShapeKey) -> Option<usize> {
        Self::near(key).find(|&i| self.shapes[i].as_ref().is_some_and(|it| it.key == *key))
    }

    /// Where a shape can go that is not known: to a free place, or to that of the one that has not been
    /// used for the longest time. There is none if all of them were used in this frame or the last.
    fn place_for(&self, key: &ShapeKey) -> Option<usize> {
        let used = |i: usize| self.shapes[i].as_ref().map(|it| it.used);
        let oldest = Self::near(key).min_by_key(|&i| used(i))?;
        used(oldest)
            .is_none_or(|used| used + 1 < self.frame)
            .then_some(oldest)
    }

    /// For when shapes are made of other triangles from now on.
    pub fn clear(&mut self) {
        self.shapes.fill(None);
    }

    /// Draws a shape if it is known.
    fn draw(&mut self, list: &mut DrawList, key: ShapeKey, origin: Vec2, color: [u8; 4]) -> Lookup {
        let Some(place) = self.find(&key) else {
            if let Some(place) = self.place_for(&key) {
                // The buffers of the one before are used again.
                let old = self.shapes[place].take();
                let (vertices, indices) =
                    old.map_or_else(Default::default, |old| (old.vertices, old.indices));
                self.shapes[place] = Some(Finished {
                    key,
                    is_kept: false,
                    used: self.frame,
                    vertices,
                    indices,
                });
            }
            return Lookup::Draw;
        };
        let Some(shape) = &mut self.shapes[place] else {
            return Lookup::Draw;
        };
        shape.used = self.frame;
        if !shape.is_kept {
            return Lookup::Keep;
        }
        let base = list.reserve(shape.indices.len(), shape.vertices.len()) as u16;
        let [r, g, b, a] = color;
        let indices = shape.indices.iter().map(|index| base + index);
        list.buffers.indices.extend(indices);
        let vertices = shape.vertices.iter().map(|vertex| Vertex {
            pos: vertex.pos + origin,
            uv: vertex.uv,
            color: [r, g, b, if vertex.color[3] == 0 { 0 } else { a }],
        });
        list.buffers.vertices.extend(vertices);
        Lookup::Done
    }

    /// Copies what was drawn since there were as many vertices and indices as given.
    fn keep(&mut self, list: &DrawList, key: ShapeKey, origin: Vec2, start: (usize, usize)) {
        let Some(shape) = self
            .find(&key)
            .and_then(|place| self.shapes[place].as_mut())
        else {
            return;
        };
        let (first_vertex, first_index) = start;
        // Counted from here on, unless the list has started to count anew.
        let Some(base) = first_vertex.checked_sub(list.header.base_vertex as usize) else {
            return;
        };
        shape.vertices.clear();
        let vertices = list.buffers.vertices[first_vertex..].iter();
        shape.vertices.extend(vertices.map(|vertex| Vertex {
            pos: vertex.pos - origin,
            uv: vertex.uv,
            color: [255, 255, 255, if vertex.color[3] == 0 { 0 } else { 255 }],
        }));
        shape.indices.clear();
        let indices = list.buffers.indices[first_index..].iter();
        shape
            .indices
            .extend(indices.map(|index| index - base as u16));
        shape.is_kept = true;
    }
}

impl Painter<'_> {
    /// Draws a shape, or does it as the last time. `sizes` is everything that it depends on apart from
    /// `kind`, the color, and `origin`, which it moves along with. If it is rounded to pixels, that is
    /// only so for an `origin` that [is on them](Self::is_on_pixels).
    ///
    /// All of it has the color, with nothing in between that and invisible.
    pub(crate) fn repeated<const N: usize>(
        &mut self,
        kind: ShapeKind,
        sizes: [f32; N],
        origin: Vec2,
        color: Color,
        draw: impl FnOnce(&mut Self),
    ) {
        let key = ShapeKey::new(self.list, kind, sizes);
        let color = color.to_rgba8();
        match self.shared.shapes.draw(self.list, key, origin, color) {
            Lookup::Done => {}
            Lookup::Draw => draw(self),
            // Without a color, the inside could not be told from the edge.
            Lookup::Keep if color[3] == 0 => draw(self),
            Lookup::Keep => {
                let buffers = &self.list.buffers;
                let start = (buffers.vertices.len(), buffers.indices.len());
                draw(self);
                self.shared.shapes.keep(self.list, key, origin, start);
            }
        }
    }

    pub(crate) fn is_on_pixels(&self, p: Vec2) -> bool {
        self.list.is_aligned([p.x, p.y])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::DrawShared;

    fn circle(radius: u32) -> ShapeKey {
        ShapeKey {
            kind: ShapeKind::Circle,
            sizes: [radius, 0, 0, 0, 0, 0, 0, 0],
            density: 1,
            flags: DrawFlags::empty(),
        }
    }

    /// Asks for shapes, and returns what to do about each.
    fn frame(cache: &mut ShapeCache, keys: &[ShapeKey]) -> Vec<Lookup> {
        let mut shared = DrawShared::new();
        let mut list = DrawList::new(&shared, 1.0);
        cache.begin_frame();
        let mut ask = |&key: &ShapeKey| {
            let lookup = cache.draw(&mut list, key, Vec2::ZERO, [255; 4]);
            if lookup == Lookup::Keep {
                let start = (list.buffers.vertices.len(), list.buffers.indices.len());
                Painter::new(&mut list, &mut shared)
                    .rect(([0.0, 0.0], [9.0, 9.0]))
                    .fill(Color::WHITE);
                cache.keep(&list, key, Vec2::ZERO, start);
            }
            lookup
        };
        keys.iter().map(&mut ask).collect()
    }

    /// One more than there is room for.
    fn with_the_same_place() -> Vec<ShapeKey> {
        let first = circle(0);
        let same = (0..).map(circle).filter(|key| key.place() == first.place());
        same.take(NEAR + 1).collect()
    }

    #[test]
    fn shapes_with_the_same_place_do_not_push_each_other_out() {
        let keys = with_the_same_place();
        let mut cache = ShapeCache::new();
        assert_eq!(frame(&mut cache, &keys), [Lookup::Draw; NEAR + 1]);
        let mut expected = [Lookup::Keep; NEAR + 1];
        expected[NEAR] = Lookup::Draw;
        assert_eq!(frame(&mut cache, &keys), expected);
        // The one too many is never kept, and it is the same one each time.
        expected[..NEAR].fill(Lookup::Done);
        for _ in 0..10 {
            assert_eq!(frame(&mut cache, &keys), expected);
        }
    }

    #[test]
    fn shapes_that_are_no_longer_used_make_room() {
        let keys = with_the_same_place();
        let (last, others) = keys.split_last().unwrap();
        let mut cache = ShapeCache::new();
        for _ in 0..3 {
            frame(&mut cache, others);
        }
        // The first one is gone from now on.
        let rest = [&others[1..], &[*last]].concat();
        let lookups: Vec<_> = (0..4).map(|_| frame(&mut cache, &rest)[NEAR - 1]).collect();
        assert_eq!(
            lookups,
            [Lookup::Draw, Lookup::Draw, Lookup::Keep, Lookup::Done]
        );
        assert_eq!(frame(&mut cache, &rest), [Lookup::Done; NEAR]);
    }
}
