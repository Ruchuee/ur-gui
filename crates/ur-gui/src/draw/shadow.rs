//! Soft shadows. New in ur-gui.
//!
//! A shadow is a band of triangles around the edge of a shape that reaches as far inward and
//! outward as the shadow is blurred. It is drawn with a ramp in the atlas, which has the profile of
//! a Gaussian blur. So a few triangles are enough, and they are part of the same draw call as
//! everything around them.
//!
//! As in CSS, there is no shadow where the shape itself is. That matters if the shape is
//! translucent.

use super::Corners;
use super::arc::ARC_SAMPLES;
use super::cut::{Piece, Triangles};
use super::list::Vertex;
use super::painter::Painter;
use super::shape_cache::ShapeKind;
use super::shapes::{Circle, ConvexPolygon, RectShape, Shape};
use crate::math::{Color, Rect, Vec2, vec2};

/// Corners are made of this many segments. They are blurred, so that is enough for any size.
const CORNER_SEGMENTS: usize = 4;
const CIRCLE_SEGMENTS: usize = 24;

/// Clockwise from the upper left, like the corners of a [`Rect`].
const CORNERS: [Corners; 4] = [
    Corners::TOP_LEFT,
    Corners::TOP_RIGHT,
    Corners::BOTTOM_RIGHT,
    Corners::BOTTOM_LEFT,
];
const INWARD: [[f32; 2]; 4] = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];

/// Where the shadow is cut out at a round corner, that has this many sides.
const HOLE_SEGMENTS: usize = 3;
/// The directions that these face: 15, 45 and 75 degrees.
const NORMALS: [[f32; 2]; HOLE_SEGMENTS] = [
    [0.965_925_8, 0.258_819_05],
    [
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ],
    [0.258_819_05, 0.965_925_8],
];

/// A soft shadow behind something. The parameters are those of `box-shadow` in CSS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Black in most cases, with an opacity.
    pub color: Color,
    /// Where it is relative to the shape. Down looks like light from above.
    pub offset: Vec2,
    /// How far it takes the shadow to fade out, starting as far inside of its edge as outside.
    pub blur: f32,
    /// How much larger the shadow is than the shape, on each side. Can be negative.
    pub spread: f32,
}

impl Shadow {
    pub const NONE: Self = Self::new(Color::TRANSPARENT, 0.0);

    pub const fn new(color: Color, blur: f32) -> Self {
        Self {
            color,
            offset: Vec2::ZERO,
            blur,
            spread: 0.0,
        }
    }

    pub fn offset(mut self, offset: impl Into<Vec2>) -> Self {
        self.offset = offset.into();
        self
    }

    pub fn spread(mut self, spread: f32) -> Self {
        self.spread = spread;
        self
    }

    /// The same with all lengths multiplied.
    #[must_use]
    pub fn scaled(self, factor: f32) -> Self {
        Self {
            offset: self.offset * factor,
            blur: self.blur * factor,
            spread: self.spread * factor,
            ..self
        }
    }
}

impl Default for Shadow {
    fn default() -> Self {
        Self::NONE
    }
}

/// A shape that can have a shadow.
pub trait Shadowed {
    #[doc(hidden)]
    fn shadow(&self, args: ShadowArgs<'_, '_>);
}

/// The parameters of [`Shadowed::shadow`].
#[derive(Debug)]
pub struct ShadowArgs<'p, 'a> {
    painter: &'p mut Painter<'a>,
    shadow: Shadow,
}

impl<G: Shadowed> Shape<'_, '_, G> {
    /// Draws a shadow around the shape. Do it before the shape itself, which should cover its edge.
    ///
    /// ```
    /// # use ur_gui::draw::{DrawList, DrawShared, Painter, Shadow};
    /// # use ur_gui::math::Color;
    /// # let mut shared = DrawShared::new();
    /// # let mut list = DrawList::new(&shared, 1.0);
    /// # let mut p = Painter::new(&mut list, &mut shared);
    /// let mut card = p.rect(([20.0, 20.0], [120.0, 80.0])).rounding(6.0);
    /// card.shadow(Shadow::new(Color::BLACK.with_alpha(0.4), 16.0).offset([0.0, 6.0]));
    /// card.fill(Color::WHITE);
    /// ```
    pub fn shadow(&mut self, shadow: Shadow) {
        if shadow.color.is_invisible() {
            return;
        }
        let (geometry, painter) = self.parts();
        geometry.shadow(ShadowArgs { painter, shadow });
    }
}

/// A line that has the shape on one side.
#[derive(Clone, Copy)]
struct Side {
    /// Pointing outward.
    normal: Vec2,
    distance: f32,
}

impl Side {
    fn new(normal: Vec2, point: Vec2) -> Self {
        Self {
            normal,
            distance: normal.dot(point),
        }
    }

    fn outside(self, p: Vec2) -> f32 {
        self.normal.dot(p) - self.distance
    }
}

/// Collects the triangles of a shadow.
struct Band<'s> {
    triangles: &'s mut Triangles,
    uv: [Vec2; 2],
    color: [u8; 4],
    /// Where the ramp is at the inner edge, from 0 for no shadow to 1 for all of it.
    depth: f32,
    first: Option<u32>,
    count: u32,
}

impl Band<'_> {
    /// Adds a point of the inner edge and the one of the outer edge that it is connected to.
    fn push(&mut self, inner: Vec2, outer: Vec2) {
        self.first
            .get_or_insert(self.triangles.vertices.len() as u32);
        let mut push = |pos, at| {
            self.triangles.vertices.push(Vertex {
                pos,
                uv: self.uv[0].lerp(self.uv[1], at),
                color: self.color,
            });
        };
        push(inner, self.depth);
        push(outer, 0.0);
        self.count += 1;
    }

    /// Connects everything, and cuts out what is inside of all sides.
    fn finish(self, sides: impl Iterator<Item = Side> + Clone) {
        let Self {
            triangles,
            first,
            count,
            ..
        } = self;
        let Some(first) = first else {
            return;
        };
        let color = |vertex: &Vertex| vertex.color;
        let mut add = |corners: [u32; 3]| {
            let vertices = corners.map(|i| triangles.vertices[i as usize]);
            // Two in the same place, at a corner.
            if vertices[0].pos == vertices[1].pos || vertices[1].pos == vertices[2].pos {
                return;
            }
            let is_outside = |side: Side| {
                vertices
                    .iter()
                    .all(|vertex| side.outside(vertex.pos) >= 0.0)
            };
            if sides.clone().any(is_outside) {
                triangles.indices.extend(corners);
                return;
            }
            let mut rest = Piece::new(vertices);
            for side in sides.clone() {
                let (outside, inside) = rest.split(|p| side.outside(p));
                triangles.push(&outside, color);
                rest = inside;
                if rest.is_empty() {
                    break;
                }
            }
        };
        for i in 0..count {
            let (inner, next) = (first + i * 2, first + (i + 1) % count * 2);
            add([next, inner, inner + 1]);
            add([next, inner + 1, next + 1]);
        }
        for i in 2..count {
            add([first, first + (i - 1) * 2, first + i * 2]);
        }
    }
}

impl Painter<'_> {
    /// `half_side` is how far it is from the edge of the shadow to the middle. `build` adds points
    /// and gets the distances of the inner and the outer edge from that of the shadow.
    fn add_shadow(
        &mut self,
        shadow: Shadow,
        half_side: f32,
        sides: impl Iterator<Item = Side> + Clone,
        build: impl FnOnce(&mut Band<'_>, &[Vec2; ARC_SAMPLES], [f32; 2]),
    ) {
        if half_side <= 0.0 {
            return;
        }
        // Without blur, it still needs a smooth edge.
        let blur = shadow.blur.max(self.list.fringe * 0.5);
        let inner = blur.min(half_side);
        let mut triangles = std::mem::take(&mut self.shared.pieces);
        triangles.clear();
        let mut band = Band {
            triangles: &mut triangles,
            uv: self.shared.uvs.shadow,
            color: shadow.color.to_rgba8(),
            depth: 0.5 + 0.5 * inner / blur,
            first: None,
            count: 0,
        };
        build(&mut band, &self.shared.arc_points, [inner, blur]);
        band.finish(sides);
        self.list.add_triangles(&triangles);
        self.shared.pieces = triangles;
    }
}

/// Points along the horizontal to the vertical side of a corner.
const RAYS: usize = CORNER_SEGMENTS + 1;
const HOLE_POINTS: usize = HOLE_SEGMENTS + 1;
const POINTS: usize = RAYS + HOLE_POINTS;

/// The part of a shadow around one corner of a rectangle, relative to the point that lines of the same
/// darkness are arcs around.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ShadowCorner {
    /// The radius of the one at the edge of the shadow.
    radius: f32,
    /// How far the sides of the hole are from the center, horizontally and vertically.
    hole: Vec2,
    hole_rounding: f32,
}

/// The shadow that was drawn last. All windows have the same, apart from where their corners are.
#[derive(Clone, Debug, Default)]
pub(super) struct LastShadow {
    corners: [ShadowCorner; 4],
    blur: f32,
    /// For each corner clockwise around the rectangle, starting at the left: the inner and the outer
    /// end of each ray, relative to the center, and how dark it is at the inner one.
    rays: [[(Vec2, Vec2, f32); POINTS]; 4],
}

impl Painter<'_> {
    /// The shadow of a rectangle without what is in the hole, for when that is not smaller than the
    /// blur and the shadow is not moved further than that. That is so for nearly all shadows, and
    /// far cheaper than cutting out the hole. Returns whether it was possible.
    ///
    /// Rays from the center of each corner go from the edge of the hole to where the shadow ends.
    /// Along each of them, the shadow fades out evenly.
    fn add_shadow_around(
        &mut self,
        shadow: Shadow,
        rect: Rect,
        roundings: [f32; 4],
        hole: Rect,
        hole_roundings: [f32; 4],
    ) -> bool {
        let blur = shadow.blur;
        if blur < self.list.fringe || rect.width().min(rect.height()) < blur * 2.0 {
            return false;
        }
        let mut corners = [ShadowCorner::default(); 4];
        let mut centers = [Vec2::ZERO; 4];
        for (i, corner) in corners.iter_mut().enumerate() {
            let inward = Vec2::from(INWARD[i]);
            let radius = roundings[i].max(blur);
            let center = rect.corners()[i] + inward * radius;
            // Without the rounding errors that depend on where it is.
            let hole = (center - hole.corners()[i]) * inward;
            let hole = (hole * 256.0).round() / 256.0;
            let hole_rounding = hole_roundings[i];
            if roundings[i] > blur || hole.x.min(hole.y) < hole_rounding.max(1e-3) {
                return false;
            }
            centers[i] = center;
            *corner = ShadowCorner {
                radius,
                hole,
                hole_rounding,
            };
        }
        let last = &mut self.shared.last_shadow;
        if last.corners != corners || last.blur != blur {
            last.corners = corners;
            last.blur = blur;
            for (i, rays) in last.rays.iter_mut().enumerate() {
                *rays = corners[i].rays(i, blur, &self.shared.arc_points);
            }
        }

        let [clear, full] = self.shared.uvs.shadow;
        let color = shadow.color.to_rgba8();
        let list = &mut *self.list;
        const COUNT: usize = 4 * POINTS;
        let base = list.reserve(COUNT * 6, COUNT * 2);
        let places = list.new_vertices(COUNT * 2).as_chunks_mut::<2>().0;
        let corners = places.as_chunks_mut::<POINTS>().0.iter_mut();
        for ((places, center), rays) in corners.zip(centers).zip(&last.rays) {
            for (place, &(inner, outer, depth)) in places.iter_mut().zip(rays) {
                *place = [
                    Vertex {
                        pos: center + inner,
                        uv: clear.lerp(full, depth),
                        color,
                    },
                    Vertex {
                        pos: center + outer,
                        uv: clear,
                        color,
                    },
                ];
            }
        }
        for (i, place) in list.new_quad_indices(COUNT).iter_mut().enumerate() {
            let at = (base as usize + i * 2) as u16;
            let next = (base as usize + (i + 1) % COUNT * 2) as u16;
            *place = [at, at + 1, next + 1, at, next + 1, next];
        }
        true
    }
}

impl ShadowCorner {
    /// Rays from the center to where the shadow ends, for the corner with this number.
    fn rays(
        &self,
        number: usize,
        blur: f32,
        arc_points: &[Vec2; ARC_SAMPLES],
    ) -> [(Vec2, Vec2, f32); POINTS] {
        const QUARTER: usize = ARC_SAMPLES / 4;
        let Self {
            radius,
            hole,
            hole_rounding,
        } = *self;
        // From here on as if this was the lower right corner. The points are the ends of rays, from
        // the horizontal one to the vertical one.
        let arc_center = hole - Vec2::splat(hole_rounding);
        let mut points = [Vec2::ZERO; POINTS];
        let (mut ray, mut hole_point) = (0, 0);
        for point in &mut points {
            let direction = arc_points[ray * QUARTER / CORNER_SEGMENTS];
            let arc_step = hole_point * QUARTER / HOLE_SEGMENTS;
            let on_arc = arc_center + arc_points[arc_step] * hole_rounding;
            let takes_arc =
                hole_point < HOLE_POINTS && (ray == RAYS || on_arc.cross(direction) >= 0.0);
            if takes_arc && ray > 0 {
                hole_point += 1;
                *point = on_arc;
                continue;
            }
            ray += 1;
            let to_side = |distance: f32, along: f32| {
                if along > 1e-6 {
                    distance / along
                } else {
                    f32::INFINITY
                }
            };
            let length = to_side(hole.x, direction.x).min(to_side(hole.y, direction.y));
            *point = direction * length;
            if point.x > arc_center.x && point.y > arc_center.y {
                let along = direction.dot(arc_center);
                let rest = hole_rounding * hole_rounding - arc_center.length_sq();
                *point = direction * (along + (along * along + rest).max(0.0).sqrt());
            }
        }
        let outward = Vec2::from(INWARD[number]) * -1.0;
        if number % 2 == 1 {
            points.reverse();
        }
        let end = radius + blur;
        points.map(|point| {
            let distance = point.length();
            let outer = point * (end / distance.max(1e-3));
            let inner = if distance < end { point } else { outer };
            let depth = 0.5 + 0.5 * (radius - distance.min(end)) / blur;
            (inner * outward, outer * outward, depth)
        })
    }
}

impl Shadowed for RectShape {
    fn shadow(&self, ShadowArgs { painter, shadow }: ShadowArgs<'_, '_>) {
        let Self {
            rect,
            rounding,
            corners,
        } = *self;
        let rounding = painter.fit_rounding(rect, rounding, corners);
        let hole = if painter.list.is_rect_aligned(rect) {
            rect
        } else {
            rect.expand(Vec2::splat(painter.list.fringe * -0.5))
        };
        let whole = rect;
        let Rect { min, max } = hole;
        let sides = [
            Side::new(vec2(0.0, -1.0), min),
            Side::new(vec2(0.0, 1.0), max),
            Side::new(vec2(-1.0, 0.0), min),
            Side::new(vec2(1.0, 0.0), max),
        ];
        // A round corner is almost the same as a few sides whose ends are on the arc.
        let is_round = rounding > painter.list.fringe * 2.0;
        let middle = rounding * (std::f32::consts::FRAC_PI_4 / HOLE_SEGMENTS as f32).cos();
        let points = hole.corners();
        let round_corners = CORNERS.into_iter().enumerate();
        let round_corners = round_corners.filter(move |&(_, c)| is_round && corners.contains(c));
        let sides = sides
            .into_iter()
            .chain(round_corners.flat_map(move |(i, _)| {
                let center = points[i] + Vec2::from(INWARD[i]) * rounding;
                NORMALS.into_iter().map(move |[x, y]| {
                    let normal = vec2(-INWARD[i][0] * x, -INWARD[i][1] * y);
                    Side::new(normal, center + normal * middle)
                })
            }));

        let rect = rect
            .translate(shadow.offset)
            .expand(Vec2::splat(shadow.spread));
        let half_side = rect.width().min(rect.height()) * 0.5;
        let round = |corner: Corners| {
            if corners.contains(corner) {
                (rounding + shadow.spread).clamp(0.0, half_side)
            } else {
                0.0
            }
        };
        let roundings = CORNERS.map(round);
        let hole_roundings = CORNERS.map(|corner| {
            if is_round && corners.contains(corner) {
                rounding
            } else {
                0.0
            }
        });
        if painter.add_shadow_around(shadow, rect, roundings, hole, hole_roundings) {
            return;
        }
        let draw = |painter: &mut Painter<'_>| {
            painter.add_shadow(
                shadow,
                half_side,
                sides,
                |band, arc_points, [inner, outer]| {
                    const QUARTER: usize = ARC_SAMPLES / 4;
                    for (i, (corner, inward)) in rect.corners().into_iter().zip(INWARD).enumerate()
                    {
                        // Lines of the same darkness are arcs around this point. A corner that is not round
                        // gets lighter that way, as if it had been blurred in both directions.
                        let radius = roundings[i].max(inner);
                        let center = corner + Vec2::from(inward) * radius;
                        for segment in 0..=CORNER_SEGMENTS {
                            // The table starts at the right, and corners at the left.
                            let sample = (i + 2) * QUARTER + segment * QUARTER / CORNER_SEGMENTS;
                            let direction = arc_points[sample % ARC_SAMPLES];
                            band.push(
                                center + direction * (radius - inner),
                                center + direction * (radius + outer),
                            );
                        }
                    }
                },
            )
        };
        // This takes long, and is the same each time for a tooltip or a menu with a few entries.
        let size = hole.size();
        let (offset, blur, spread) = (shadow.offset, shadow.blur, shadow.spread);
        // Between pixels, the shape is a little larger than the hole.
        let is_larger = f32::from(u8::from(hole != whole));
        let sizes = [
            size.x, size.y, rounding, offset.x, offset.y, blur, spread, is_larger,
        ];
        let kind = ShapeKind::Shadow(corners);
        painter.repeated(kind, sizes, hole.min, shadow.color, draw);
    }
}

impl Shadowed for Circle {
    fn shadow(&self, ShadowArgs { painter, shadow }: ShadowArgs<'_, '_>) {
        let (center, radius) = (self.center, self.radius);
        const HOLE_SIDES: usize = 12;
        // The largest regular polygon inside.
        let hole = radius * (std::f32::consts::PI / HOLE_SIDES as f32).cos();
        let points = painter.shared.arc_points;
        let sides = points.into_iter().step_by(ARC_SAMPLES / HOLE_SIDES);
        let sides = sides.map(|normal| Side::new(normal, center + normal * hole));

        let (center, radius) = (center + shadow.offset, radius + shadow.spread);
        painter.add_shadow(shadow, radius, sides, |band, arc_points, [inner, outer]| {
            for direction in arc_points.iter().step_by(ARC_SAMPLES / CIRCLE_SEGMENTS) {
                band.push(
                    center + *direction * (radius - inner),
                    center + *direction * (radius + outer),
                );
            }
        });
    }
}

impl<P: AsRef<[Vec2]>> Shadowed for ConvexPolygon<P> {
    /// Inside of the shape, this is only an approximation, unless all sides are equally far from the
    /// middle.
    fn shadow(&self, ShadowArgs { painter, shadow }: ShadowArgs<'_, '_>) {
        let points = self.points.as_ref();
        if points.len() < 3 {
            return;
        }
        painter.compute_edges(points);
        let normals = std::mem::take(&mut painter.shared.normals);
        let center = points.iter().fold(Vec2::ZERO, |sum, &p| sum + p) / points.len() as f32;
        let sides = normals.iter().zip(points);
        let sides = sides.map(|(&normal, &point)| Side::new(normal, point));
        let to_side = sides.clone().map(|side| -side.outside(center));
        let to_side = to_side.fold(f32::INFINITY, f32::min);
        let spread = shadow.spread;
        painter.add_shadow(
            shadow,
            to_side + spread,
            sides,
            |band, _, [inner, outer]| {
                let scale = 1.0 - (inner - spread) / to_side.max(1e-3);
                for (i, &point) in points.iter().enumerate() {
                    let before = normals[(i + points.len() - 1) % points.len()];
                    let inside = center + (point - center) * scale + shadow.offset;
                    for step in 0..=2 {
                        let normal = before.lerp(normals[i], step as f32 * 0.5);
                        let outside = point + normal.normalize_or_zero() * (outer + spread);
                        band.push(inside, outside + shadow.offset);
                    }
                }
            },
        );
        painter.shared.normals = normals;
    }
}
