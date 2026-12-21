use super::list::{DrawCallback, Vertex};
use super::shapes::{
    BezierCubic, BezierQuadratic, Circle, ConcavePolygon, ConvexPolygon, Ellipse, Image, ImageQuad,
    Line, LineH, LineV, Ngon, Polyline, RectShape, Shape,
};
use super::splitter::Splitter;
use super::{DrawFlags, DrawList, DrawShared, Path, Text};
use crate::math::{Color, Rect, Vec2};
use crate::text::{Atlas, AtlasId, Fonts};
use crate::texture::TextureId;

/// Draws shapes into a [`DrawList`].
///
/// Naming a shape returns a builder. Set its options, then finish it with `stroke` or
/// `fill`:
///
/// ```
/// # use ur_gui::draw::{Corners, DrawList, DrawShared, Painter};
/// # use ur_gui::math::Color;
/// # let mut shared = DrawShared::new();
/// # let mut list = DrawList::new(&shared, 1.0);
/// # let mut p = Painter::new(&mut list, &mut shared);
/// p.rect(([0.0, 0.0], [80.0, 24.0])).rounding(6.0).corners(Corners::TOP).fill(Color::BLACK);
/// p.circle([40.0, 40.0], 10.0).outside().stroke(Color::WHITE, 2.0);
/// ```
///
/// Shapes are not culled: drawing outside of the clip rectangle costs as much as inside. Text
/// is.
#[derive(Debug)]
pub struct Painter<'a> {
    pub(super) list: &'a mut DrawList,
    pub(super) shared: &'a mut DrawShared,
}

impl<'a> Painter<'a> {
    pub fn new(list: &'a mut DrawList, shared: &'a mut DrawShared) -> Self {
        Self { list, shared }
    }

    fn shape<G>(&mut self, geometry: G) -> Shape<'_, 'a, G> {
        Shape::new(self, geometry)
    }

    /// A line, stroked centered by default. A horizontal line one pixel thick is only sharp
    /// when its `y` is at the center of a pixel; [`line_h`](Self::line_h) does not need that.
    pub fn line(&mut self, from: impl Into<Vec2>, to: impl Into<Vec2>) -> Shape<'_, 'a, Line> {
        self.shape(Line {
            from: from.into(),
            to: to.into(),
        })
    }

    /// A horizontal line, stroked inside by default, which means that it covers the pixels
    /// below `y`. Cheaper than [`line`](Self::line).
    pub fn line_h(&mut self, x0: f32, x1: f32, y: f32) -> Shape<'_, 'a, LineH> {
        self.shape(LineH { x: [x0, x1], y })
    }

    /// A vertical line, stroked inside by default, which means that it covers the pixels to
    /// the right of `x`. Cheaper than [`line`](Self::line).
    pub fn line_v(&mut self, x: f32, y0: f32, y1: f32) -> Shape<'_, 'a, LineV> {
        self.shape(LineV { x, y: [y0, y1] })
    }

    /// Several connected lines, stroked centered by default. The inside of an open line is
    /// on its right.
    pub fn polyline<'s>(&mut self, points: &'s [Vec2]) -> Shape<'_, 'a, Polyline<'s>> {
        self.shape(Polyline { points })
    }

    pub fn rect(&mut self, rect: impl Into<Rect>) -> Shape<'_, 'a, RectShape> {
        self.shape(RectShape::new(rect.into()))
    }

    pub fn triangle(
        &mut self,
        points: [impl Into<Vec2>; 3],
    ) -> Shape<'_, 'a, ConvexPolygon<[Vec2; 3]>> {
        self.shape(ConvexPolygon {
            points: points.map(Into::into),
        })
    }

    /// Any convex shape with four corners.
    pub fn quad(
        &mut self,
        points: [impl Into<Vec2>; 4],
    ) -> Shape<'_, 'a, ConvexPolygon<[Vec2; 4]>> {
        self.shape(ConvexPolygon {
            points: points.map(Into::into),
        })
    }

    pub fn convex_polygon<'s>(
        &mut self,
        points: &'s [Vec2],
    ) -> Shape<'_, 'a, ConvexPolygon<&'s [Vec2]>> {
        self.shape(ConvexPolygon { points })
    }

    /// A polygon that may be concave, but must not have holes or intersect itself. Filling it
    /// takes time quadratic in the number of points.
    pub fn concave_polygon<'s>(&mut self, points: &'s [Vec2]) -> Shape<'_, 'a, ConcavePolygon<'s>> {
        self.shape(ConcavePolygon { points })
    }

    /// A circle, tessellated as finely as its radius requires. Use [`ngon`](Self::ngon) for a
    /// certain number of sides.
    pub fn circle(&mut self, center: impl Into<Vec2>, radius: f32) -> Shape<'_, 'a, Circle> {
        self.shape(Circle {
            center: center.into(),
            radius,
        })
    }

    /// A regular polygon, with a corner on the right.
    pub fn ngon(
        &mut self,
        center: impl Into<Vec2>,
        radius: f32,
        sides: u32,
    ) -> Shape<'_, 'a, Ngon> {
        self.shape(Ngon {
            center: center.into(),
            radius,
            sides,
        })
    }

    pub fn ellipse(
        &mut self,
        center: impl Into<Vec2>,
        radii: impl Into<Vec2>,
    ) -> Shape<'_, 'a, Ellipse> {
        self.shape(Ellipse {
            center: center.into(),
            radii: radii.into(),
            rotation: 0.0,
            segments: 0,
        })
    }

    /// A cubic Bézier curve: start, two control points, end.
    pub fn bezier_cubic(&mut self, points: [impl Into<Vec2>; 4]) -> Shape<'_, 'a, BezierCubic> {
        self.shape(BezierCubic {
            points: points.map(Into::into),
            segments: 0,
        })
    }

    /// A quadratic Bézier curve: start, control point, end.
    pub fn bezier_quadratic(
        &mut self,
        points: [impl Into<Vec2>; 3],
    ) -> Shape<'_, 'a, BezierQuadratic> {
        self.shape(BezierQuadratic {
            points: points.map(Into::into),
            segments: 0,
        })
    }

    /// Starts an outline that is built point by point.
    pub fn path(&mut self) -> Path<'_, 'a> {
        Path::new(self)
    }

    /// A texture, stretched to a rectangle.
    pub fn image(&mut self, texture: TextureId, rect: impl Into<Rect>) -> Image<'_, 'a> {
        Image::new(self, texture, rect.into())
    }

    /// A rectangle of the atlas, stretched to another one. The coverage in it is drawn in the
    /// color of [`tint`](Image::tint), in the same draw call as shapes and text.
    pub fn atlas_image(&mut self, id: AtlasId, rect: impl Into<Rect>) -> Image<'_, 'a> {
        let place = self.shared.atlas.rect(id);
        self.image(place.texture, rect).uv(place.uv())
    }

    /// A texture, stretched to any convex shape with four corners.
    pub fn image_quad(
        &mut self,
        texture: TextureId,
        points: [impl Into<Vec2>; 4],
    ) -> ImageQuad<'_, 'a> {
        ImageQuad::new(self, texture, points.map(Into::into))
    }

    /// Text with the upper-left corner of its first line at `pos`. Unless told otherwise it has
    /// the font and the size of the text around it, or outside of a [`Ui`](crate::Ui) the
    /// default ones; see [`DrawShared::set_default_text`].
    ///
    /// ```
    /// # use ur_gui::draw::{DrawList, DrawShared, Painter};
    /// # use ur_gui::math::Color;
    /// # let mut shared = DrawShared::new();
    /// # let mut list = DrawList::new(&shared, 1.0);
    /// # let mut p = Painter::new(&mut list, &mut shared);
    /// let size = p.text([0.0, 0.0], "Title").size(20.0).measure();
    /// p.text([100.0 - size.x, 0.0], "Title").size(20.0).fill(Color::WHITE);
    /// ```
    pub fn text<'t>(&mut self, pos: impl Into<Vec2>, text: &'t str) -> Text<'_, 'a, 't> {
        Text::new(self, pos.into(), text)
    }

    /// Adds triangles as they are. `indices` refer to `vertices`, three per triangle.
    ///
    /// The vertices sample the current texture, which is normally the one for shapes: see
    /// [`white_uv`](Self::white_uv) for plain colors.
    ///
    /// # Panics
    ///
    /// If an index is out of range, or if the number of indices is not a multiple of 3.
    pub fn mesh(&mut self, vertices: &[Vertex], indices: &[u16]) {
        assert!(
            indices.len().is_multiple_of(3),
            "a mesh is made of triangles"
        );
        assert!(
            indices.iter().all(|&i| usize::from(i) < vertices.len()),
            "a mesh index is out of range"
        );
        let base = self.list.reserve(indices.len(), vertices.len());
        self.list.buffers.vertices.extend_from_slice(vertices);
        self.list
            .buffers
            .indices
            .extend(indices.iter().map(|&i| (base + u32::from(i)) as u16));
    }

    /// The fonts that [`text`](Self::text) can use.
    pub fn fonts(&mut self) -> &mut Fonts {
        &mut self.shared.fonts
    }

    /// The textures with glyphs, shapes and [reserved rectangles](Self::atlas_image).
    pub fn atlas(&self) -> &Atlas {
        &self.shared.atlas
    }

    /// Where the texture for shapes has full coverage.
    pub fn white_uv(&self) -> Vec2 {
        self.shared.white_uv()
    }

    /// Asks the renderer to do something at this point of the drawing order.
    pub fn callback(&mut self, callback: DrawCallback) {
        self.list.add_callback(callback);
    }

    /// Ends the current draw call, so that what follows is drawn by a new one.
    pub fn new_draw_call(&mut self) {
        self.list.push_cmd();
    }

    /// Physical pixels per logical pixel.
    pub fn pixel_density(&self) -> f32 {
        self.list.density
    }

    /// The part of the viewport that can be drawn to.
    pub fn clip_rect(&self) -> Rect {
        self.list.header.clip_rect
    }

    /// Restricts drawing to the part of `rect` inside of the current clip rectangle.
    pub fn with_clip_rect<R>(
        &mut self,
        rect: impl Into<Rect>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let rect = rect.into().intersect(self.clip_rect());
        self.with_absolute_clip_rect(rect, draw)
    }

    /// Restricts drawing to `rect`, even where that is outside of the current clip rectangle.
    pub fn with_absolute_clip_rect<R>(
        &mut self,
        rect: impl Into<Rect>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let mut rect = rect.into();
        // Empty instead of inverted, which renderers could not handle.
        rect.max = rect.max.max(rect.min);
        let previous = std::mem::replace(&mut self.list.header.clip_rect, rect);
        self.list.on_changed_header();
        let result = draw(self);
        self.list.set_clip_rect(previous);
        result
    }

    /// Draws with `texture` instead of the one for shapes. Only useful for
    /// [`mesh`](Self::mesh); images select their texture themselves.
    pub fn with_texture<R>(&mut self, texture: TextureId, draw: impl FnOnce(&mut Self) -> R) -> R {
        let previous = self.list.header.texture;
        self.list.set_texture(texture);
        let result = draw(self);
        self.list.set_texture(previous);
        result
    }

    /// Turns flags on or off.
    pub fn with_flags<R>(
        &mut self,
        flags: DrawFlags,
        enabled: bool,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.list.flags;
        self.list.flags.set(flags, enabled);
        let result = draw(self);
        self.list.flags = previous;
        result
    }

    /// Colors everything drawn inside with a linear gradient from `color0` at `p0` to
    /// `color1` at `p1`. The drawn alpha is kept; the alpha of the gradient is not used.
    ///
    /// Only vertices are colored, and between them colors are interpolated. That is exact for
    /// convex shapes.
    ///
    /// Ported from `ShadeVertsLinearColorGradientKeepAlpha`.
    pub fn with_gradient<R>(
        &mut self,
        (p0, color0): (impl Into<Vec2>, Color),
        (p1, color1): (impl Into<Vec2>, Color),
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let (start, p0) = (self.list.buffers.vertices.len(), p0.into());
        let result = draw(self);
        let extent = p1.into() - p0;
        let length_sq = extent.length_sq();
        for vertex in &mut self.list.buffers.vertices[start..] {
            let t = if length_sq > 0.0 {
                (vertex.pos - p0).dot(extent) / length_sq
            } else {
                0.0
            };
            let [r, g, b, _] = color0.lerp(color1, t.clamp(0.0, 1.0)).to_rgba8();
            vertex.color = [r, g, b, vertex.color[3]];
        }
        result
    }

    /// Turns everything drawn inside clockwise around `pivot`, by `angle` in radians, and
    /// then moves it by `offset`. The clip rectangle stays where it is.
    ///
    /// Ported from `ShadeVertsTransformPos`.
    pub fn with_transform<R>(
        &mut self,
        pivot: impl Into<Vec2>,
        angle: f32,
        offset: impl Into<Vec2>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let (pivot, offset) = (pivot.into(), offset.into());
        let start = self.list.buffers.vertices.len();
        // Shapes on the pixel grid have no smooth edges, but they would need them after being
        // moved off it.
        let keeps_grid = angle == 0.0 && self.list.is_aligned([offset.x, offset.y]);
        let previous = (self.list.transformed, self.list.in_transform);
        self.list.transformed |= !keeps_grid;
        self.list.in_transform = true;
        let result = draw(self);
        (self.list.transformed, self.list.in_transform) = previous;
        let (sin, cos) = angle.sin_cos();
        for vertex in &mut self.list.buffers.vertices[start..] {
            vertex.pos = (vertex.pos - pivot).rotate(cos, sin) + pivot + offset;
        }
        result
    }

    /// Splits drawing into layers that can be drawn in any order, and even alternately. When
    /// `draw` returns they are put on top of each other, channel 0 at the bottom.
    ///
    /// Besides drawing a background after its content, this saves draw calls when switching
    /// back and forth between clip rectangles, by giving each its own channel.
    ///
    /// ```
    /// # use ur_gui::draw::{DrawList, DrawShared, Painter};
    /// # use ur_gui::math::Color;
    /// # let mut shared = DrawShared::new();
    /// # let mut list = DrawList::new(&shared, 1.0);
    /// # let mut p = Painter::new(&mut list, &mut shared);
    /// p.with_channels(2, |channels| {
    ///     channels.channel(1).circle([20.0, 20.0], 10.0).fill(Color::WHITE);
    ///     channels.channel(0).rect(([0.0, 0.0], [40.0, 40.0])).fill(Color::BLACK);
    /// });
    /// ```
    pub fn with_channels<R>(
        &mut self,
        count: usize,
        draw: impl FnOnce(&mut Channels<'_, 'a>) -> R,
    ) -> R {
        let mut splitter = self.list.splitters.pop().unwrap_or_default();
        splitter.split(self.list, count);
        let mut channels = Channels {
            painter: self,
            splitter,
        };
        let result = draw(&mut channels);
        let mut splitter = channels.splitter;
        splitter.merge(self.list);
        self.list.splitters.push(splitter);
        result
    }
}

/// The layers of [`Painter::with_channels`].
#[derive(Debug)]
pub struct Channels<'p, 'a> {
    painter: &'p mut Painter<'a>,
    splitter: Splitter,
}

impl<'a> Channels<'_, 'a> {
    /// A painter that draws into the given channel.
    ///
    /// # Panics
    ///
    /// If there is no such channel.
    pub fn channel(&mut self, index: usize) -> &mut Painter<'a> {
        self.splitter.set_current(self.painter.list, index);
        self.painter
    }
}
