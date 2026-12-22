//! The builders behind the drawing methods of [`Painter`].
//!
//! Ported from `imgui_draw.cpp`, the `Add*` functions. What takes a shape as parameters
//! there is a small struct here, and its trailing parameters are methods of [`Shape`].

use std::f32::consts::TAU;

use super::arc::{ARC_SAMPLES, MAX_SEGMENTS};
use super::circle_cache::{CircleKey, Lookup};
use super::painter::Painter;
use super::stroke::MIN_COVERAGE;
use super::{Corners, Fill, StrokeOptions, StrokePosition};
use crate::math::{Color, Rect, Vec2, vec2};
use crate::texture::TextureId;

/// A shape about to be drawn. Finish it with [`stroke`](Self::stroke) or
/// [`fill`](Self::fill); keep it in a variable to do both.
#[must_use = "a shape draws nothing until it is stroked or filled"]
#[derive(Debug)]
pub struct Shape<'p, 'a, G> {
    painter: &'p mut Painter<'a>,
    geometry: G,
    options: StrokeOptions,
}

impl<'p, 'a, G> Shape<'p, 'a, G> {
    pub(super) fn new(painter: &'p mut Painter<'a>, geometry: G) -> Self {
        Self {
            painter,
            geometry,
            options: StrokeOptions::default(),
        }
    }

    pub(super) fn parts(&mut self) -> (&G, &mut Painter<'a>) {
        (&self.geometry, self.painter)
    }
}

/// A shape with an outline.
pub trait Stroke {
    #[doc(hidden)]
    fn stroke(&self, stroke: StrokeArgs<'_, '_>);
}

/// A shape with an inside.
pub trait Filled {
    #[doc(hidden)]
    fn fill(&self, fill: FillArgs<'_, '_>);
}

/// A shape made of curves.
pub trait Curved {
    #[doc(hidden)]
    fn set_segments(&mut self, segments: u32);
}

/// A line with two ends.
pub trait Open {}

/// The parameters of [`Stroke::stroke`]. Opaque, which keeps the trait from being called or
/// implemented elsewhere.
#[derive(Debug)]
pub struct StrokeArgs<'p, 'a> {
    painter: &'p mut Painter<'a>,
    color: Color,
    thickness: f32,
    options: StrokeOptions,
}

/// The parameters of [`Filled::fill`].
#[derive(Debug)]
pub struct FillArgs<'p, 'a> {
    painter: &'p mut Painter<'a>,
    color: Color,
}

impl<G: Stroke> Shape<'_, '_, G> {
    /// Keep the stroke within the outline. The default for closed shapes.
    pub fn inside(self) -> Self {
        self.position(StrokePosition::Inside)
    }

    /// Put the middle of the stroke on the outline. The default for lines and curves.
    pub fn centered(self) -> Self {
        self.position(StrokePosition::Center)
    }

    /// Put the stroke around the outline.
    pub fn outside(self) -> Self {
        self.position(StrokePosition::Outside)
    }

    pub fn position(mut self, position: StrokePosition) -> Self {
        self.options.position = Some(position);
        self
    }

    /// Draws the outline. A stroke thinner than a physical pixel is drawn as wide as one, but
    /// fainter.
    pub fn stroke(&mut self, color: impl Into<Color>, thickness: f32) {
        self.geometry.stroke(StrokeArgs {
            painter: self.painter,
            color: color.into(),
            thickness,
            options: self.options,
        });
    }
}

impl<G: Filled> Shape<'_, '_, G> {
    /// Fills the inside.
    pub fn fill<'s>(&mut self, fill: impl Into<Fill<'s>>) {
        let Self {
            painter, geometry, ..
        } = self;
        painter.fill_with(fill.into(), |painter, color| {
            geometry.fill(FillArgs { painter, color });
        });
    }
}

impl<G: Open> Shape<'_, '_, G> {
    /// Extend both ends by half the thickness.
    pub fn square_caps(mut self) -> Self {
        self.options.square_caps = true;
        self
    }

    /// Smooth the ends, not just the sides. See
    /// [`DrawFlags::ANTI_ALIASED_LINE_ENDS`](super::DrawFlags::ANTI_ALIASED_LINE_ENDS).
    pub fn anti_aliased_ends(mut self) -> Self {
        self.options.anti_aliased_ends = true;
        self
    }
}

impl<G: Curved> Shape<'_, '_, G> {
    /// Use a fixed number of segments instead of as many as the size requires.
    pub fn segments(mut self, segments: u32) -> Self {
        self.geometry.set_segments(segments);
        self
    }
}

#[derive(Debug)]
pub struct Line {
    pub(super) from: Vec2,
    pub(super) to: Vec2,
}

impl Open for Line {}

impl Stroke for Line {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        s.painter
            .add_line(self.from, self.to, s.color, s.thickness, s.options);
    }
}

#[derive(Debug)]
pub struct LineH {
    pub(super) x: [f32; 2],
    pub(super) y: f32,
}

impl Open for LineH {}

impl Stroke for LineH {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        s.painter
            .add_line_h(self.x, self.y, s.color, s.thickness, s.options);
    }
}

#[derive(Debug)]
pub struct LineV {
    pub(super) x: f32,
    pub(super) y: [f32; 2],
}

impl Open for LineV {}

impl Stroke for LineV {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        s.painter
            .add_line_v(self.x, self.y, s.color, s.thickness, s.options);
    }
}

#[derive(Debug)]
pub struct Polyline<'s> {
    pub(super) points: &'s [Vec2],
}

impl Open for Polyline<'_> {}

impl Stroke for Polyline<'_> {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        s.painter
            .add_polyline(self.points, s.color, s.thickness, s.options, f32::MAX);
    }
}

impl Shape<'_, '_, Polyline<'_>> {
    /// Connect the last point to the first.
    pub fn closed(mut self) -> Self {
        self.options.closed = true;
        self
    }

    /// Skip the check for corners too sharp to be mitered. Slightly faster, for lines known
    /// to have none sharper than 90 degrees.
    pub fn miter_joins(mut self) -> Self {
        self.options.miter = true;
        self
    }
}

#[derive(Debug)]
pub struct RectShape {
    pub(super) rect: Rect,
    pub(super) rounding: f32,
    pub(super) corners: Corners,
}

impl RectShape {
    pub(super) fn new(rect: Rect) -> Self {
        Self {
            rect,
            rounding: 0.0,
            corners: Corners::ALL,
        }
    }
}

impl Stroke for RectShape {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        let Self {
            rect,
            rounding,
            corners,
        } = *self;
        s.painter
            .add_rect(rect, s.color, rounding, corners, s.thickness, s.options);
    }
}

impl Filled for RectShape {
    fn fill(&self, f: FillArgs<'_, '_>) {
        f.painter
            .add_rect_filled(self.rect, f.color, self.rounding, self.corners);
    }
}

impl Shape<'_, '_, RectShape> {
    /// Round the corners. The radius is limited to what the rectangle has room for.
    pub fn rounding(mut self, radius: f32) -> Self {
        self.geometry.rounding = radius;
        self
    }

    /// Choose the corners that [`rounding`](Self::rounding) applies to; the default is all.
    pub fn corners(mut self, corners: Corners) -> Self {
        self.geometry.corners = corners;
        self
    }

    /// Fills the rectangle with a color for each corner, clockwise from the upper left, and
    /// blends between them. Corners are never rounded, and edges off the pixel grid are not
    /// smoothed.
    pub fn fill_corners(&mut self, colors: [Color; 4]) {
        if colors.iter().all(|color| color.is_invisible()) {
            return;
        }
        let uv = self.painter.shared.uvs.white;
        let list = &mut *self.painter.list;
        let base = list.reserve(6, 4);
        list.quad_indices(base, base + 1, base + 2, base + 3);
        for (pos, color) in self.geometry.rect.corners().into_iter().zip(colors) {
            list.vertex(pos, uv, color.to_rgba8());
        }
    }
}

/// `P` is an array for shapes with a fixed number of corners, or a slice.
#[derive(Debug)]
pub struct ConvexPolygon<P> {
    pub(super) points: P,
}

impl<P: AsRef<[Vec2]>> Stroke for ConvexPolygon<P> {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        stroke_polygon(self.points.as_ref(), s);
    }
}

impl<P: AsRef<[Vec2]>> Filled for ConvexPolygon<P> {
    fn fill(&self, f: FillArgs<'_, '_>) {
        f.painter
            .add_convex_filled(self.points.as_ref(), f.color, false);
    }
}

#[derive(Debug)]
pub struct ConcavePolygon<'s> {
    pub(super) points: &'s [Vec2],
}

impl Stroke for ConcavePolygon<'_> {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        stroke_polygon(self.points, s);
    }
}

impl Filled for ConcavePolygon<'_> {
    fn fill(&self, f: FillArgs<'_, '_>) {
        f.painter.add_concave_filled(self.points, f.color);
    }
}

fn stroke_polygon(points: &[Vec2], s: StrokeArgs<'_, '_>) {
    let options = StrokeOptions {
        closed: true,
        ..s.options.or_position(StrokePosition::Inside)
    };
    s.painter
        .add_polyline(points, s.color, s.thickness, options, f32::MAX);
}

#[derive(Debug)]
pub struct Circle {
    pub(super) center: Vec2,
    pub(super) radius: f32,
}

impl Circle {
    /// Pushes the outline of a circle whose tessellation is chosen for `for_radius`.
    fn push_path(&self, painter: &mut Painter<'_>, radius: f32, for_radius: f32) {
        if painter.arc_table_suffices(for_radius) {
            let step = (ARC_SAMPLES as u32 / painter.circle_segments(for_radius)).max(1);
            for direction in painter.shared.arc_points.iter().step_by(step as usize) {
                painter.list.path.push(self.center + *direction * radius);
            }
        } else {
            let segments = painter.circle_segments(for_radius);
            push_ngon(painter, self.center, radius, segments);
        }
    }
}

impl Stroke for Circle {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        if s.color.is_invisible() {
            return;
        }
        let position = s.options.position.unwrap_or(StrokePosition::Inside);
        let radius = self.radius.max(0.01);
        let outer = radius + s.painter.outside_offset(position, s.thickness);
        if outer <= s.thickness {
            // The stroke reaches the center.
            fill_circle(s.painter, self.center, outer, s.color);
            return;
        }
        // Thinner ones are drawn with another color.
        let key = (s.thickness >= s.painter.list.fringe)
            .then(|| CircleKey::new(s.painter.list, radius, Some((s.thickness, position))));
        with_cache(s.painter, key, self.center, s.color, |painter| {
            self.stroke_uncached(painter, s.color, s.thickness, radius, outer, position);
        });
    }
}

/// Draws a circle, or does it as the last time.
fn with_cache(
    painter: &mut Painter<'_>,
    key: Option<CircleKey>,
    center: Vec2,
    color: Color,
    draw: impl FnOnce(&mut Painter<'_>),
) {
    let Some(key) = key else {
        draw(painter);
        return;
    };
    let color = color.to_rgba8();
    let circles = &mut painter.shared.circles;
    match circles.draw(painter.list, key, center, color) {
        Lookup::Done => {}
        Lookup::Draw => draw(painter),
        // Without a color, the inside could not be told from the edge.
        Lookup::Keep if color[3] == 0 => draw(painter),
        Lookup::Keep => {
            let buffers = &painter.list.buffers;
            let start = (buffers.vertices.len(), buffers.indices.len());
            draw(painter);
            painter
                .shared
                .circles
                .keep(painter.list, key, center, start);
        }
    }
}

impl Circle {
    fn stroke_uncached(
        &self,
        painter: &mut Painter<'_>,
        color: Color,
        thickness: f32,
        radius: f32,
        outer: f32,
        position: StrokePosition,
    ) {
        // Tessellated for the outer radius, to be consistent with rounded rectangles.
        self.push_path(painter, radius, outer);
        let points = painter.take_path();
        // Up to the middle of a side, beyond which the stroke would overlap itself.
        let max_inner = radius * apothem(points.len() as u32);
        let options = StrokeOptions::closed_miter(position);
        painter.add_polyline(&points, color, thickness, options, max_inner);
        painter.recycle_path(points);
    }
}

impl Filled for Circle {
    fn fill(&self, f: FillArgs<'_, '_>) {
        if !f.color.is_invisible() {
            fill_circle(f.painter, self.center, self.radius, f.color);
        }
    }
}

fn fill_circle(painter: &mut Painter<'_>, center: Vec2, radius: f32, color: Color) {
    // Below this, the smooth edges on opposite sides overlap.
    let min_radius = painter.list.fringe * std::f32::consts::FRAC_1_SQRT_2;
    let (radius, color) = if radius < min_radius {
        if radius < MIN_COVERAGE * min_radius {
            return;
        }
        (min_radius, color.multiply_alpha(radius / min_radius))
    } else {
        (radius, color)
    };
    let key = CircleKey::new(painter.list, radius, None);
    with_cache(painter, Some(key), center, color, |painter| {
        Circle { center, radius }.push_path(painter, radius, radius);
        let points = painter.take_path();
        painter.add_convex_filled(&points, color, true);
        painter.recycle_path(points);
    });
}

#[derive(Debug)]
pub struct Ngon {
    pub(super) center: Vec2,
    pub(super) radius: f32,
    pub(super) sides: u32,
}

impl Stroke for Ngon {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        if s.color.is_invisible() || self.sides < 3 {
            return;
        }
        let position = s.options.position.unwrap_or(StrokePosition::Inside);
        let radius = self.radius.max(0.01);
        let outer = radius + s.painter.outside_offset(position, s.thickness);
        let apothem = apothem(self.sides);
        if outer * apothem <= s.thickness {
            // The stroke reaches the center.
            let ngon = Self {
                radius: outer,
                ..*self
            };
            ngon.fill(FillArgs {
                painter: s.painter,
                color: s.color,
            });
            return;
        }
        push_ngon(s.painter, self.center, radius, self.sides);
        let points = s.painter.take_path();
        // A triangle's corners are sharp, but still within the miter limit.
        let options = StrokeOptions::closed_miter(position);
        s.painter
            .add_polyline(&points, s.color, s.thickness, options, radius * apothem);
        s.painter.recycle_path(points);
    }
}

impl Filled for Ngon {
    fn fill(&self, f: FillArgs<'_, '_>) {
        if f.color.is_invisible() || self.sides < 3 {
            return;
        }
        let Some((radius, color)) = visible_radius(f.painter, self.radius, f.color) else {
            return;
        };
        push_ngon(f.painter, self.center, radius, self.sides);
        let points = f.painter.take_path();
        f.painter.add_convex_filled(&points, color, true);
        f.painter.recycle_path(points);
    }
}

#[derive(Debug)]
pub struct Ellipse {
    pub(super) center: Vec2,
    pub(super) radii: Vec2,
    pub(super) rotation: f32,
    /// 0 for automatic.
    pub(super) segments: u32,
}

impl Ellipse {
    fn push_path(&self, painter: &mut Painter<'_>, radii: Vec2) {
        let segments = match self.segments {
            // A bit pessimistic where the ellipse is flat.
            0 => painter.circle_segments(radii.x.max(radii.y)),
            n => n.clamp(3, MAX_SEGMENTS),
        };
        // Without the last point, which is the first one again.
        let last = TAU * (segments - 1) as f32 / segments as f32;
        painter.path_elliptical_arc(self.center, radii, self.rotation, [0.0, last], segments - 1);
    }
}

impl Curved for Ellipse {
    fn set_segments(&mut self, segments: u32) {
        self.segments = segments;
    }
}

impl Shape<'_, '_, Ellipse> {
    /// Turn the ellipse clockwise, by an angle in radians.
    pub fn rotation(mut self, angle: f32) -> Self {
        self.geometry.rotation = angle;
        self
    }
}

impl Stroke for Ellipse {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        if s.color.is_invisible() {
            return;
        }
        let radii = self.radii.max(Vec2::splat(0.01));
        self.push_path(s.painter, radii);
        let points = s.painter.take_path();
        let position = s.options.position.unwrap_or(StrokePosition::Inside);
        // Beyond the center, the stroke would overlap itself.
        let max_inner = radii.x.min(radii.y);
        let options = StrokeOptions::closed_miter(position);
        s.painter
            .add_polyline(&points, s.color, s.thickness, options, max_inner);
        s.painter.recycle_path(points);
    }
}

impl Filled for Ellipse {
    fn fill(&self, f: FillArgs<'_, '_>) {
        if f.color.is_invisible() {
            return;
        }
        let Some((x, color)) = visible_radius(f.painter, self.radii.x, f.color) else {
            return;
        };
        let Some((y, color)) = visible_radius(f.painter, self.radii.y, color) else {
            return;
        };
        self.push_path(f.painter, vec2(x, y));
        let points = f.painter.take_path();
        f.painter.add_convex_filled(&points, color, false);
        f.painter.recycle_path(points);
    }
}

/// Makes a shape with this radius at least a pixel wide and proportionally fainter. `None`
/// when that makes it invisible.
fn visible_radius(painter: &Painter<'_>, radius: f32, color: Color) -> Option<(f32, Color)> {
    let coverage = radius * 2.0 * painter.list.density;
    if coverage < MIN_COVERAGE {
        None
    } else if coverage < 1.0 {
        Some((painter.list.fringe * 0.5, color.multiply_alpha(coverage)))
    } else {
        Some((radius, color))
    }
}

/// The distance from the center of a regular polygon with radius 1 to the middle of a side.
fn apothem(sides: u32) -> f32 {
    (std::f32::consts::PI / sides as f32).cos()
}

/// Pushes the corners of a regular polygon.
fn push_ngon(painter: &mut Painter<'_>, center: Vec2, radius: f32, sides: u32) {
    painter.list.path.extend(
        (0..sides).map(|i| center + Vec2::from_angle(i as f32 / sides as f32 * TAU) * radius),
    );
}

#[derive(Debug)]
pub struct BezierCubic {
    pub(super) points: [Vec2; 4],
    /// 0 for automatic.
    pub(super) segments: u32,
}

impl Open for BezierCubic {}

impl Curved for BezierCubic {
    fn set_segments(&mut self, segments: u32) {
        self.segments = segments;
    }
}

impl Stroke for BezierCubic {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        if s.color.is_invisible() {
            return;
        }
        s.painter.list.path.push(self.points[0]);
        s.painter.path_bezier_cubic(self.points, self.segments);
        stroke_path(s);
    }
}

#[derive(Debug)]
pub struct BezierQuadratic {
    pub(super) points: [Vec2; 3],
    /// 0 for automatic.
    pub(super) segments: u32,
}

impl Open for BezierQuadratic {}

impl Curved for BezierQuadratic {
    fn set_segments(&mut self, segments: u32) {
        self.segments = segments;
    }
}

impl Stroke for BezierQuadratic {
    fn stroke(&self, s: StrokeArgs<'_, '_>) {
        if s.color.is_invisible() {
            return;
        }
        s.painter.list.path.push(self.points[0]);
        s.painter.path_bezier_quadratic(self.points, self.segments);
        stroke_path(s);
    }
}

fn stroke_path(s: StrokeArgs<'_, '_>) {
    let points = s.painter.take_path();
    s.painter
        .add_polyline(&points, s.color, s.thickness, s.options, f32::MAX);
    s.painter.recycle_path(points);
}

/// The texture coordinates of an entire texture.
fn whole_texture(painter: &Painter<'_>, texture: TextureId) -> Rect {
    let max = match painter.shared.atlas.texture_size(texture) {
        Some([width, height]) => vec2(width as f32, height as f32),
        None => Vec2::ONE,
    };
    Rect {
        min: Vec2::ZERO,
        max,
    }
}

/// An image about to be drawn. Finish it with [`draw`](Self::draw).
#[must_use = "an image is not drawn until `draw` is called"]
#[derive(Debug)]
pub struct Image<'p, 'a> {
    painter: &'p mut Painter<'a>,
    texture: TextureId,
    rect: Rect,
    uv: Rect,
    tint: Color,
    rounding: f32,
    corners: Corners,
}

impl<'p, 'a> Image<'p, 'a> {
    pub(super) fn new(painter: &'p mut Painter<'a>, texture: TextureId, rect: Rect) -> Self {
        let uv = whole_texture(painter, texture);
        Self {
            painter,
            texture,
            rect,
            uv,
            tint: Color::WHITE,
            rounding: 0.0,
            corners: Corners::ALL,
        }
    }

    /// The part of the texture to show. `(0, 0)` is its upper-left corner, `(1, 1)` its
    /// lower-right; swapped coordinates flip the image. In textures of the
    /// [`Atlas`](crate::text::Atlas), coordinates are counted in texels.
    pub fn uv(mut self, uv: impl Into<Rect>) -> Self {
        self.uv = uv.into();
        self
    }

    /// Multiplies the texture's colors.
    pub fn tint(mut self, color: impl Into<Color>) -> Self {
        self.tint = color.into();
        self
    }

    /// Round the corners. The radius is limited to what the rectangle has room for.
    pub fn rounding(mut self, radius: f32) -> Self {
        self.rounding = radius;
        self
    }

    /// Choose the corners that [`rounding`](Self::rounding) applies to; the default is all.
    pub fn corners(mut self, corners: Corners) -> Self {
        self.corners = corners;
        self
    }

    pub fn draw(self) {
        let Self {
            painter,
            texture,
            rect,
            uv,
            tint,
            rounding,
            corners,
        } = self;
        if tint.is_invisible() {
            return;
        }
        painter.with_texture(texture, |painter| {
            let rounding = painter.fit_rounding(rect, rounding, corners);
            if !painter.list.has_rounding(rounding) {
                painter.list.prim_rect_uv(rect, uv, tint.to_rgba8());
                return;
            }
            let start = painter.list.buffers.vertices.len();
            painter.path_rounded_rect(rect, rounding, corners);
            let points = painter.take_path();
            painter.add_convex_filled(&points, tint, true);
            painter.recycle_path(points);
            let end = painter.list.buffers.vertices.len();
            painter.list.shade_uv(start..end, rect, uv);
        });
    }
}

/// An image with freely placed corners, about to be drawn. Finish it with
/// [`draw`](Self::draw).
///
/// The texture is mapped onto two triangles, so it only looks undistorted on parallelograms.
/// The edges are not smoothed.
#[must_use = "an image is not drawn until `draw` is called"]
#[derive(Debug)]
pub struct ImageQuad<'p, 'a> {
    painter: &'p mut Painter<'a>,
    texture: TextureId,
    points: [Vec2; 4],
    uvs: [Vec2; 4],
    tint: Color,
}

impl<'p, 'a> ImageQuad<'p, 'a> {
    pub(super) fn new(painter: &'p mut Painter<'a>, texture: TextureId, points: [Vec2; 4]) -> Self {
        let uvs = whole_texture(painter, texture).corners();
        Self {
            painter,
            texture,
            points,
            uvs,
            tint: Color::WHITE,
        }
    }

    /// The point of the texture to show at each corner. The default is the whole texture,
    /// clockwise from its upper left.
    pub fn uvs(mut self, uvs: [impl Into<Vec2>; 4]) -> Self {
        self.uvs = uvs.map(Into::into);
        self
    }

    /// Multiplies the texture's colors.
    pub fn tint(mut self, color: impl Into<Color>) -> Self {
        self.tint = color.into();
        self
    }

    pub fn draw(self) {
        if self.tint.is_invisible() {
            return;
        }
        self.painter.with_texture(self.texture, |painter| {
            painter
                .list
                .prim_quad(self.points, self.uvs, self.tint.to_rgba8());
        });
    }
}
