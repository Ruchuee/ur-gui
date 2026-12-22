//! Colors that change across a shape. New in ur-gui; upstream only has
//! `AddRectFilledMultiColor`.
//!
//! Renderers blend the colors of the three corners of a triangle, which is what a gradient between
//! two colors looks like along a straight line. So a shape is drawn in one color first. Then its
//! triangles are cut where the gradient changes, and their corners get their colors.

use super::cut::{Piece, Triangles};
use super::list::Vertex;
use super::painter::Painter;
use super::{DrawList, DrawShared};
use crate::math::{Color, Vec2};

/// What the inside of a shape is filled with: a [`Color`] or a [`Gradient`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill<'s> {
    Solid(Color),
    Gradient(Gradient<'s>),
}

impl From<Color> for Fill<'_> {
    #[inline]
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

impl<'s> From<Gradient<'s>> for Fill<'s> {
    fn from(gradient: Gradient<'s>) -> Self {
        Self::Gradient(gradient)
    }
}

/// Colors that blend into each other along a line or around a point.
///
/// ```
/// # use ur_gui::draw::{DrawList, DrawShared, Gradient, Painter};
/// # use ur_gui::math::Color;
/// # let mut shared = DrawShared::new();
/// # let mut list = DrawList::new(&shared, 1.0);
/// # let mut p = Painter::new(&mut list, &mut shared);
/// let (top, bottom) = ([0.0, 10.0], [0.0, 40.0]);
/// p.rect(([10.0, 10.0], [110.0, 40.0]))
///     .rounding(6.0)
///     .fill(Gradient::linear(top, bottom, [Color::WHITE, Color::BLACK]));
///
/// let rainbow = [(0.0, Color::hex(0xff0000)), (0.3, Color::hex(0xffff00)), (1.0, Color::BLACK)];
/// p.circle([60.0, 80.0], 30.0).fill(Gradient::radial([60.0, 80.0], 30.0, &rainbow));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient<'s> {
    form: Form,
    stops: GradientStops<'s>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Linear { from: Vec2, to: Vec2 },
    Radial { center: Vec2, radius: f32 },
}

/// The colors of a [`Gradient`]: two of them, or any number with the position of each. Positions go
/// from 0 at the start of the gradient to 1 at its end, and must not decrease. If two are the same,
/// the color changes abruptly there. Before the first and after the last, their colors go on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStops<'s>(Stops<'s>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stops<'s> {
    Two([(f32, Color); 2]),
    Many(&'s [(f32, Color)]),
}

impl From<[Color; 2]> for GradientStops<'_> {
    fn from([start, end]: [Color; 2]) -> Self {
        Self(Stops::Two([(0.0, start), (1.0, end)]))
    }
}

impl<'s> From<&'s [(f32, Color)]> for GradientStops<'s> {
    fn from(stops: &'s [(f32, Color)]) -> Self {
        Self(Stops::Many(stops))
    }
}

impl<'s, const N: usize> From<&'s [(f32, Color); N]> for GradientStops<'s> {
    fn from(stops: &'s [(f32, Color); N]) -> Self {
        Self(Stops::Many(stops))
    }
}

impl<'s> Gradient<'s> {
    /// From one point to another. Lines across that direction have the same color.
    pub fn linear(
        from: impl Into<Vec2>,
        to: impl Into<Vec2>,
        stops: impl Into<GradientStops<'s>>,
    ) -> Self {
        let form = Form::Linear {
            from: from.into(),
            to: to.into(),
        };
        let stops = stops.into();
        Self { form, stops }
    }

    /// From a point outward to a circle around it.
    pub fn radial(
        center: impl Into<Vec2>,
        radius: f32,
        stops: impl Into<GradientStops<'s>>,
    ) -> Self {
        let form = Form::Radial {
            center: center.into(),
            radius,
        };
        let stops = stops.into();
        Self { form, stops }
    }

    fn stops(&self) -> &[(f32, Color)] {
        match &self.stops.0 {
            Stops::Two(stops) => stops,
            Stops::Many(stops) => stops,
        }
    }

    /// In how many directions it is a straight one. Between two of them, a circle is almost a
    /// straight line.
    pub(super) fn sectors(&self, shared: &DrawShared, density: f32) -> usize {
        match self.form {
            Form::Linear { .. } => 1,
            Form::Radial { radius, .. } => {
                let count = shared.circle_segment_count(radius.max(0.0) * density);
                (count.div_ceil(2) as usize).clamp(4, 24) * 2
            }
        }
    }

    /// Whether filling something with it leaves no trace.
    pub(super) fn is_invisible(&self) -> bool {
        self.stops().iter().all(|(_, color)| color.is_invisible())
    }
}

/// The color at a position, seen from the part of the gradient that `inside` is in. Where the color
/// changes abruptly, there are two.
fn color_at(stops: &[(f32, Color)], at: f32, inside: f32) -> Color {
    let next = stops.partition_point(|&(stop, _)| stop <= inside);
    match (next.checked_sub(1).map(|i| stops[i]), stops.get(next)) {
        (Some((from, a)), Some(&(to, b))) => a.lerp(b, ((at - from) / (to - from)).clamp(0.0, 1.0)),
        (Some((_, color)), None) | (None, Some(&(_, color))) => color,
        (None, None) => Color::TRANSPARENT,
    }
}

/// Colors a piece that is in one part of the gradient. The opacity that it has already stays.
fn colored(
    stops: &[(f32, Color)],
    position: impl Fn(Vec2) -> f32,
    inside: f32,
) -> impl Fn(&Vertex) -> [u8; 4] {
    move |vertex| {
        let color = color_at(stops, position(vertex.pos), inside);
        let opacity = f32::from(vertex.color[3]) / 255.0;
        color.multiply_alpha(opacity).to_rgba8()
    }
}

impl Painter<'_> {
    /// Fills a shape that `draw` draws in the color that it is given, with a single primitive.
    pub(super) fn fill_with(&mut self, fill: Fill<'_>, draw: impl FnOnce(&mut Self, Color)) {
        let gradient = match fill {
            Fill::Solid(color) => return draw(self, color),
            Fill::Gradient(gradient) if gradient.is_invisible() => return,
            Fill::Gradient(gradient) => gradient,
        };
        let first_vertex = self.list.buffers.vertices.len();
        let first_index = self.list.buffers.indices.len();
        draw(self, Color::WHITE);
        let sectors = gradient.sectors(self.shared, self.list.density);
        let pieces = &mut self.shared.pieces;
        (self.list).apply_gradient(gradient, sectors, first_vertex, first_index, pieces);
    }
}

impl DrawList {
    /// Replaces the last triangles, which are all white and in the same draw call. `sectors` is that
    /// of the gradient, and `scratch` can be anything.
    pub(super) fn apply_gradient(
        &mut self,
        gradient: Gradient<'_>,
        sectors: usize,
        first_vertex: usize,
        first_index: usize,
        scratch: &mut Triangles,
    ) {
        scratch.clear();
        let stops = gradient.stops();
        let base = self.header.base_vertex as usize;
        let vertices = &mut self.buffers.vertices;
        let triangles = self.buffers.indices[first_index..].as_chunks::<3>().0;
        let triangles = triangles.iter().map(|triangle| {
            let corner = |i: u16| vertices[base + usize::from(i)];
            triangle.map(corner)
        });
        match gradient.form {
            Form::Linear { from, to } => {
                let direction = to - from;
                let length_sq = direction.length_sq();
                let position = |p: Vec2| {
                    if length_sq > 0.0 {
                        (p - from).dot(direction) / length_sq
                    } else {
                        // Everything is after the end.
                        f32::INFINITY
                    }
                };
                // Most of the time nothing has to be cut.
                let needs_cuts = triangles.clone().any(|triangle| {
                    let at = triangle.map(|corner| position(corner.pos));
                    let min = at[0].min(at[1]).min(at[2]);
                    let max = at[0].max(at[1]).max(at[2]);
                    stops.iter().any(|&(stop, _)| stop > min && stop < max)
                        || stops
                            .windows(2)
                            .any(|s| s[0].0 == s[1].0 && s[0].0 >= min && s[0].0 <= max)
                });
                if !needs_cuts {
                    for vertex in &mut vertices[first_vertex..] {
                        let at = position(vertex.pos);
                        vertex.color = colored(stops, position, at)(vertex);
                    }
                    return;
                }
                for triangle in triangles {
                    slice(Piece::new(triangle), stops, position, scratch);
                }
            }
            Form::Radial { center, radius } => {
                let half = sectors / 2;
                let step = std::f32::consts::PI / half as f32;
                let scale = 1.0 / (radius.max(1e-3) * (step * 0.5).cos());
                for triangle in triangles {
                    let whole = Piece::new(triangle);
                    let mut left = [whole; 2];
                    // What is on either side of the first line, going around.
                    let across = Vec2::new(0.0, 1.0);
                    (left[0], left[1]) = whole.split(|p| (p - center).dot(across));
                    for (side, rest) in left.into_iter().enumerate() {
                        let mut rest = rest;
                        for i in 0..half {
                            if rest.is_empty() {
                                break;
                            }
                            let start = (i + side * half) as f32 * step;
                            let piece = if i + 1 < half {
                                let end = Vec2::from_angle(start + step);
                                let (after, before) = rest.split(|p| end.cross(p - center));
                                rest = after;
                                before
                            } else {
                                rest
                            };
                            let middle = Vec2::from_angle(start + step * 0.5) * scale;
                            slice(piece, stops, |p| (p - center).dot(middle), scratch);
                        }
                    }
                }
            }
        }
        vertices.truncate(first_vertex);
        self.buffers.indices.truncate(first_index);
        self.add_triangles(scratch);
    }

    /// Adds triangles that go with the current texture.
    pub(super) fn add_triangles(&mut self, triangles: &Triangles) {
        let Triangles { vertices, indices } = triangles;
        let base = self.reserve(indices.len(), vertices.len());
        self.buffers.vertices.extend_from_slice(vertices);
        let indices = indices.iter().map(|&i| (base + i) as u16);
        self.buffers.indices.extend(indices);
    }
}

/// Cuts a piece at each stop, and colors what is in between.
fn slice(
    piece: Piece,
    stops: &[(f32, Color)],
    position: impl Fn(Vec2) -> f32 + Copy,
    out: &mut Triangles,
) {
    let mut rest = piece;
    for &(stop, _) in stops {
        if rest.is_empty() {
            return;
        }
        let (after, before) = rest.split(|p| position(p) - stop);
        if !before.is_empty() {
            let inside = position(before.center()).min(stop.next_down());
            out.push(&before, colored(stops, position, inside));
        }
        rest = after;
    }
    if !rest.is_empty() {
        let inside = position(rest.center());
        out.push(&rest, colored(stops, position, inside));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOPS: [(f32, Color); 4] = [
        (0.2, Color::BLACK),
        (0.5, Color::WHITE),
        (0.5, Color::BLACK),
        (1.0, Color::WHITE),
    ];

    #[test]
    fn colors_blend_between_stops() {
        let at = |at, inside| color_at(&STOPS, at, inside).r;
        assert_eq!(at(0.0, 0.0), 0.0);
        assert!((at(0.35, 0.35) - 0.5).abs() < 1e-6);
        // Both sides of a hard edge.
        assert_eq!(at(0.5, 0.4), 1.0);
        assert_eq!(at(0.5, 0.6), 0.0);
        assert_eq!(at(2.0, 2.0), 1.0);
        assert_eq!(color_at(&[], 0.5, 0.5), Color::TRANSPARENT);
    }
}
