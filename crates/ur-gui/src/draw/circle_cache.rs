//! Finished circles, to be drawn again somewhere else.
//!
//! A user interface has the same few circles over and over: radio buttons, bullets, the knobs of
//! sliders. Finding out where their edges go takes much longer than copying them. Upstream computes
//! them each time.

use std::hash::Hasher;

use super::list::Vertex;
use super::{DrawFlags, DrawList, StrokePosition};
use crate::math::Vec2;
use crate::text::FastHasher;

/// How many circles are kept. If two have the same place, they take turns.
const PLACES: usize = 64;

/// What the triangles of a circle depend on, apart from its color and where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CircleKey {
    radius: u32,
    /// `None` if it is filled.
    stroke: Option<(u32, StrokePosition)>,
    density: u32,
    flags: DrawFlags,
}

impl CircleKey {
    pub fn new(list: &DrawList, radius: f32, stroke: Option<(f32, StrokePosition)>) -> Self {
        Self {
            radius: radius.to_bits(),
            stroke: stroke.map(|(thickness, position)| (thickness.to_bits(), position)),
            density: list.density.to_bits(),
            flags: list.flags,
        }
    }

    fn place(&self) -> usize {
        let mut hasher = FastHasher::default();
        let (thickness, position) = self.stroke.map_or((0, 0), |(thickness, position)| {
            (thickness, position as u32 + 1)
        });
        hasher.write_u64(u64::from(self.radius) << 32 | u64::from(thickness));
        hasher.write_u64(u64::from(self.density) << 32 | u64::from(position));
        hasher.finish() as usize % PLACES
    }
}

#[derive(Clone, Debug)]
struct Circle {
    key: CircleKey,
    /// Copied when it was asked for a second time. A radius that is just growing comes only once.
    is_kept: bool,
    /// Relative to the center. The color is white, or nothing at the smooth edge.
    vertices: Vec<Vertex>,
    indices: Vec<u16>,
}

/// What to do about a circle that is about to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lookup {
    /// It has been drawn.
    Done,
    /// Draw it, and then [keep](CircleCache::keep) it.
    Keep,
    /// Just draw it.
    Draw,
}

#[derive(Clone, Debug)]
pub(super) struct CircleCache {
    circles: [Option<Circle>; PLACES],
}

impl CircleCache {
    pub fn new() -> Self {
        Self {
            circles: [const { None }; PLACES],
        }
    }

    /// For when circles are made of other triangles from now on.
    pub fn clear(&mut self) {
        self.circles.fill(None);
    }

    /// Draws a circle if it is known.
    pub fn draw(
        &mut self,
        list: &mut DrawList,
        key: CircleKey,
        center: Vec2,
        color: [u8; 4],
    ) -> Lookup {
        let place = &mut self.circles[key.place()];
        let circle = match place {
            Some(circle) if circle.key == key => circle,
            Some(other) => {
                // Its buffers are used again.
                other.key = key;
                other.is_kept = false;
                return Lookup::Draw;
            }
            None => {
                *place = Some(Circle {
                    key,
                    is_kept: false,
                    vertices: Vec::new(),
                    indices: Vec::new(),
                });
                return Lookup::Draw;
            }
        };
        if !circle.is_kept {
            return Lookup::Keep;
        }
        let base = list.reserve(circle.indices.len(), circle.vertices.len()) as u16;
        let [r, g, b, a] = color;
        let indices = circle.indices.iter().map(|index| base + index);
        list.buffers.indices.extend(indices);
        let vertices = circle.vertices.iter().map(|vertex| Vertex {
            pos: vertex.pos + center,
            uv: vertex.uv,
            color: [r, g, b, if vertex.color[3] == 0 { 0 } else { a }],
        });
        list.buffers.vertices.extend(vertices);
        Lookup::Done
    }

    /// Copies what was drawn since there were as many vertices and indices as given.
    pub fn keep(&mut self, list: &DrawList, key: CircleKey, center: Vec2, start: (usize, usize)) {
        let Some(circle) = self.circles[key.place()].as_mut().filter(|c| c.key == key) else {
            return;
        };
        let (first_vertex, first_index) = start;
        // Counted from here on, unless the list has started to count anew.
        let Some(base) = first_vertex.checked_sub(list.header.base_vertex as usize) else {
            return;
        };
        circle.vertices.clear();
        let vertices = list.buffers.vertices[first_vertex..].iter();
        circle.vertices.extend(vertices.map(|vertex| Vertex {
            pos: vertex.pos - center,
            uv: vertex.uv,
            color: [255, 255, 255, if vertex.color[3] == 0 { 0 } else { 255 }],
        }));
        circle.indices.clear();
        let indices = list.buffers.indices[first_index..].iter();
        circle
            .indices
            .extend(indices.map(|index| index - base as u16));
        circle.is_kept = true;
    }
}
