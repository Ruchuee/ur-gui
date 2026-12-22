//! Draws glyphs that have colors of their own, from the `COLR` table of a font.
//!
//! Such a glyph is a small painting: outlines of other glyphs filled with colors and gradients,
//! some of them combined in layers. skrifa walks through it and says what to do, and this does it,
//! with the same rasterizer for coverage that outlines use. Parts that take their color from the
//! text around them are gray, because a glyph is only rasterized once for all colors.

use skrifa::color::{
    Brush, Color, ColorGlyph, ColorPainter, ColorStop, CompositeMode, Extend, Transform,
};
use skrifa::outline::DrawSettings;
use skrifa::prelude::Size;
use skrifa::raw::TableProvider;
use skrifa::raw::types::{BoundingBox, Point};
use skrifa::{GlyphId, MetadataProvider};
use zeno::{Command, Mask, Scratch, Vector};

use super::face::Face;
use super::raster::{Path, points_of};
use crate::math::{Rect, Vec2, vec2};

/// Stands for the color of the text.
const FOREGROUND: u16 = 0xffff;

/// Premultiplied red, green, blue and alpha.
pub(super) type Pixel = [f32; 4];

const NOTHING: Pixel = [0.0; 4];

/// An image in color.
pub(super) struct ColorImage {
    /// Where its upper left corner is relative to the origin of the glyph, with y pointing down.
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// Row by row.
    pub pixels: Vec<Pixel>,
}

/// Paints a glyph at a size in pixels. `None` if there is nothing to see or something is wrong
/// with it.
pub(super) fn paint(glyph: &ColorGlyph<'_>, face: &Face, size: f32) -> Option<ColorImage> {
    let font = face.font();
    let units = font.head().ok()?.units_per_em();
    let scale = size / f32::from(units);
    let to_pixels = Affine([scale, 0.0, 0.0, -scale, 0.0, 0.0]);

    let mut bounds = Bounds {
        outlines: Outlines::new(face),
        transforms: vec![to_pixels],
        // Whatever is further out than this is a mistake.
        clips: vec![Rect::new([-size, -2.0 * size], [3.0 * size, size])],
        result: None,
    };
    glyph.paint(face.location(), &mut bounds).ok()?;
    let bounds = bounds.result?;
    let (min, max) = (bounds.min.floor(), bounds.max.ceil());
    let extent = max - min;
    if extent.x < 1.0 || extent.y < 1.0 {
        return None;
    }

    let palettes = font.color_palettes();
    let palette = palettes.get(0);
    let mut canvas = Canvas {
        outlines: Outlines::new(face),
        transforms: vec![to_pixels.then(Affine([1.0, 0.0, 0.0, 1.0, -min.x, -min.y]))],
        palette: palette.as_ref().map_or(&[], |palette| palette.colors()),
        width: extent.x as usize,
        height: extent.y as usize,
        layers: Vec::new(),
        scratch: Scratch::new(),
    };
    canvas.push_layer(CompositeMode::SrcOver);
    glyph.paint(face.location(), &mut canvas).ok()?;
    Some(ColorImage {
        left: min.x as i32,
        top: min.y as i32,
        width: extent.x as u32,
        height: extent.y as u32,
        pixels: canvas.layers.into_iter().next()?.pixels,
    })
}

/// `x' = a x + c y + e` and `y' = b x + d y + f`.
#[derive(Clone, Copy, Debug)]
struct Affine([f32; 6]);

impl Affine {
    fn new(t: Transform) -> Self {
        Self([t.xx, t.yx, t.xy, t.yy, t.dx, t.dy])
    }

    fn apply(self, p: Vec2) -> Vec2 {
        let [a, b, c, d, e, f] = self.0;
        vec2(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }

    /// First this one and then another.
    fn then(self, other: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let origin = other.apply(vec2(e, f));
        let x = other.apply(vec2(a, b)) - other.apply(Vec2::ZERO);
        let y = other.apply(vec2(c, d)) - other.apply(Vec2::ZERO);
        Self([x.x, x.y, y.x, y.y, origin.x, origin.y])
    }

    fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let determinant = a * d - b * c;
        if determinant == 0.0 || !determinant.is_finite() {
            return None;
        }
        let [a, b, c, d] = [d, -b, -c, a].map(|v| v / determinant);
        Some(Self([a, b, c, d, -(a * e + c * f), -(b * e + d * f)]))
    }
}

fn to_vec2(point: Point<f32>) -> Vec2 {
    vec2(point.x, point.y)
}

/// The shapes that paintings are made of.
struct Outlines<'a> {
    face: &'a Face,
    path: Path,
}

impl<'a> Outlines<'a> {
    fn new(face: &'a Face) -> Self {
        Self {
            face,
            path: Path::default(),
        }
    }

    /// The outline of a glyph, moved to where it belongs.
    fn glyph(&mut self, id: GlyphId, transform: Affine) -> &mut Vec<Command> {
        let commands = &mut self.path.commands;
        commands.clear();
        let font = self.face.font();
        if let Some(outline) = font.outline_glyphs().get(id) {
            let settings = DrawSettings::unhinted(Size::unscaled(), self.face.location());
            // What cannot be drawn covers nothing.
            if outline.draw(settings, &mut self.path).is_err() {
                self.path.commands.clear();
            }
        }
        let commands = &mut self.path.commands;
        for point in commands.iter_mut().flat_map(points_of) {
            // The path has turned it upside down already.
            let moved = transform.apply(vec2(point.x, -point.y));
            *point = Vector::new(moved.x, moved.y);
        }
        commands
    }

    fn rect(&mut self, rect: BoundingBox<f32>, transform: Affine) -> &mut Vec<Command> {
        let [a, b, c, d] = corners(rect, transform).map(|p| Vector::new(p.x, p.y));
        let commands = &mut self.path.commands;
        commands.clear();
        commands.extend([
            Command::MoveTo(a),
            Command::LineTo(b),
            Command::LineTo(c),
            Command::LineTo(d),
            Command::Close,
        ]);
        commands
    }
}

fn corners(rect: BoundingBox<f32>, transform: Affine) -> [Vec2; 4] {
    [
        [rect.x_min, rect.y_min],
        [rect.x_max, rect.y_min],
        [rect.x_max, rect.y_max],
        [rect.x_min, rect.y_max],
    ]
    .map(|[x, y]| transform.apply(vec2(x, y)))
}

/// Finds out how much space a painting needs.
struct Bounds<'a> {
    outlines: Outlines<'a>,
    transforms: Vec<Affine>,
    clips: Vec<Rect>,
    result: Option<Rect>,
}

impl Bounds<'_> {
    fn transform(&self) -> Affine {
        *self.transforms.last().expect("there always is a first one")
    }

    fn clip(&self) -> Rect {
        *self.clips.last().expect("there always is a first one")
    }

    fn push_clip(&mut self, points: impl Iterator<Item = Vec2>) {
        let bounds = points.fold(Rect::NOTHING, |bounds, p| Rect {
            min: bounds.min.min(p),
            max: bounds.max.max(p),
        });
        self.clips.push(self.clip().intersect(bounds));
    }
}

impl ColorPainter for Bounds<'_> {
    fn push_transform(&mut self, transform: Transform) {
        let transform = Affine::new(transform).then(self.transform());
        self.transforms.push(transform);
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, id: GlyphId) {
        let transform = self.transform();
        let empty = Outlines::new(self.outlines.face);
        let mut outlines = std::mem::replace(&mut self.outlines, empty);
        let points = outlines.glyph(id, transform).iter_mut();
        self.push_clip(points.flat_map(points_of).map(|p| vec2(p.x, p.y)));
        self.outlines = outlines;
    }

    fn push_clip_box(&mut self, rect: BoundingBox<f32>) {
        self.push_clip(corners(rect, self.transform()).into_iter());
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, _: Brush<'_>) {
        let clip = self.clip();
        if clip.min.x < clip.max.x && clip.min.y < clip.max.y {
            self.result = Some(self.result.map_or(clip, |result| result.union(clip)));
        }
    }

    fn push_layer(&mut self, _: CompositeMode) {}
}

struct Layer {
    /// How it is put on top of the one below.
    mode: CompositeMode,
    pixels: Vec<Pixel>,
    /// How much of each pixel can be painted, for each clip that is inside of the one before.
    /// Those of the layer below apply once this one is put on top of it.
    clips: Vec<Vec<u8>>,
}

struct Canvas<'a> {
    outlines: Outlines<'a>,
    transforms: Vec<Affine>,
    palette: &'a [Color],
    width: usize,
    height: usize,
    layers: Vec<Layer>,
    scratch: Scratch,
}

impl Canvas<'_> {
    fn transform(&self) -> Affine {
        *self.transforms.last().expect("there always is a first one")
    }

    /// Restricts painting to what is in the path of `self.outlines`.
    fn push_clip(&mut self) {
        let mut mask = vec![0; self.width * self.height];
        let commands = &self.outlines.path.commands;
        Mask::with_scratch(&commands[..], &mut self.scratch)
            .size(self.width as u32, self.height as u32)
            .render_into(&mut mask, None);
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        if let Some(outer) = layer.clips.last() {
            for (inner, outer) in mask.iter_mut().zip(outer) {
                *inner = (u32::from(*inner) * u32::from(*outer) / 255) as u8;
            }
        }
        layer.clips.push(mask);
    }

    fn color(&self, index: u16, alpha: f32) -> Pixel {
        let color = self.palette.get(usize::from(index));
        let [r, g, b, a] = match color {
            Some(color) => [color.red, color.green, color.blue, color.alpha]
                .map(|channel| f32::from(channel) / 255.0),
            None if index == FOREGROUND => [0.5, 0.5, 0.5, 1.0],
            None => NOTHING,
        };
        let a = a * alpha.clamp(0.0, 1.0);
        [r * a, g * a, b * a, a]
    }

    /// Paints everything within the clip.
    fn paint(&mut self, color_at: impl Fn(Vec2) -> Pixel) {
        let Some(Layer { pixels, clips, .. }) = self.layers.last_mut() else {
            return;
        };
        let clip = clips.last();
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let coverage = clip.map_or(255, |clip| clip[i]);
            if coverage == 0 {
                continue;
            }
            let (x, y) = (i % self.width, i / self.width);
            let color = color_at(vec2(x as f32 + 0.5, y as f32 + 0.5));
            let coverage = f32::from(coverage) / 255.0;
            let source = color.map(|channel| channel * coverage);
            *pixel = std::array::from_fn(|c| source[c] + pixel[c] * (1.0 - source[3]));
        }
    }

    /// Paints with a gradient. `position` tells how far along it a point is, in the coordinates of
    /// the painting.
    fn paint_gradient(
        &mut self,
        stops: &[ColorStop],
        extend: Extend,
        position: impl Fn(Vec2) -> Option<f32>,
    ) {
        let Some(inverse) = self.transform().inverse() else {
            return;
        };
        let stops: Vec<(f32, Pixel)> = stops
            .iter()
            .map(|stop| (stop.offset, self.color(stop.palette_index, stop.alpha)))
            .collect();
        self.paint(|p| match position(inverse.apply(p)) {
            Some(at) if at.is_finite() => color_at(&stops, extended(at, extend)),
            _ => NOTHING,
        });
    }
}

/// Where to look for a color outside of the range from 0 to 1.
fn extended(at: f32, extend: Extend) -> f32 {
    match extend {
        Extend::Repeat => at.rem_euclid(1.0),
        Extend::Reflect => 1.0 - (at.rem_euclid(2.0) - 1.0).abs(),
        _ => at.clamp(0.0, 1.0),
    }
}

fn color_at(stops: &[(f32, Pixel)], at: f32) -> Pixel {
    // Of several in the same place, the last one counts for what comes after them.
    let next = stops.partition_point(|&(offset, _)| offset <= at);
    match (next.checked_sub(1).map(|i| stops[i]), stops.get(next)) {
        (Some((from, a)), Some(&(to, b))) => {
            let t = (at - from) / (to - from);
            std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
        }
        (Some((_, color)), None) => color,
        (None, Some(&(_, color))) => color,
        (None, None) => NOTHING,
    }
}

/// How far a point is along a gradient between two circles.
///
/// It is on infinitely many circles in between, of which the last one is in front.
fn radial_position(p: Vec2, c0: Vec2, r0: f32, c1: Vec2, r1: f32) -> Option<f32> {
    let (p, d, dr) = (p - c0, c1 - c0, r1 - r0);
    // |p - t d| = r0 + t dr
    let a = d.dot(d) - dr * dr;
    let b = p.dot(d) + r0 * dr;
    let c = p.dot(p) - r0 * r0;
    let is_circle = |t: &f32| r0 + t * dr >= 0.0;
    if a.abs() < 1e-6 {
        return (b != 0.0).then(|| c / (2.0 * b)).filter(is_circle);
    }
    let discriminant = b * b - a * c;
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    let (t0, t1) = ((b + root) / a, (b - root) / a);
    [t0.max(t1), t0.min(t1)].into_iter().find(is_circle)
}

impl ColorPainter for Canvas<'_> {
    fn push_transform(&mut self, transform: Transform) {
        let transform = Affine::new(transform).then(self.transform());
        self.transforms.push(transform);
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, id: GlyphId) {
        let transform = self.transform();
        self.outlines.glyph(id, transform);
        self.push_clip();
    }

    fn push_clip_box(&mut self, rect: BoundingBox<f32>) {
        let transform = self.transform();
        self.outlines.rect(rect, transform);
        self.push_clip();
    }

    fn pop_clip(&mut self) {
        if let Some(layer) = self.layers.last_mut() {
            layer.clips.pop();
        }
    }

    fn fill(&mut self, brush: Brush<'_>) {
        match brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => {
                let color = self.color(palette_index, alpha);
                self.paint(|_| color);
            }
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => {
                let (p0, direction) = (to_vec2(p0), to_vec2(p1) - to_vec2(p0));
                let length_sq = direction.length_sq();
                self.paint_gradient(color_stops, extend, |p| {
                    (length_sq > 0.0).then(|| (p - p0).dot(direction) / length_sq)
                });
            }
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => {
                let (c0, c1) = (to_vec2(c0), to_vec2(c1));
                self.paint_gradient(color_stops, extend, |p| radial_position(p, c0, r0, c1, r1));
            }
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => {
                let c0 = to_vec2(c0);
                self.paint_gradient(color_stops, extend, |p| {
                    // Clockwise, while y points up here.
                    let d = p - c0;
                    let angle = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
                    let range = end_angle - start_angle;
                    (range != 0.0).then(|| (angle - start_angle) / range)
                });
            }
        }
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        self.layers.push(Layer {
            mode,
            pixels: vec![NOTHING; self.width * self.height],
            clips: Vec::new(),
        });
    }

    fn pop_layer(&mut self) {
        // The first one is the result.
        if self.layers.len() < 2 {
            return;
        }
        let Some(source) = self.layers.pop() else {
            return;
        };
        let Some(Layer { pixels, clips, .. }) = self.layers.last_mut() else {
            return;
        };
        let clip = clips.last();
        for (i, (pixel, source_pixel)) in pixels.iter_mut().zip(source.pixels).enumerate() {
            let coverage = clip.map_or(1.0, |clip| f32::from(clip[i]) / 255.0);
            if coverage > 0.0 {
                let result = composite(source.mode, source_pixel, *pixel);
                *pixel = std::array::from_fn(|c| pixel[c] + (result[c] - pixel[c]) * coverage);
            }
        }
    }
}

/// Combines two colors as specified in "Compositing and Blending Level 1" of the W3C.
fn composite(mode: CompositeMode, source: Pixel, backdrop: Pixel) -> Pixel {
    use CompositeMode as M;
    let (source_alpha, backdrop_alpha) = (source[3], backdrop[3]);
    let mix = |s: f32, b: f32| std::array::from_fn(|c| source[c] * s + backdrop[c] * b);
    let (s_out, b_out) = (1.0 - source_alpha, 1.0 - backdrop_alpha);
    match mode {
        M::Clear => return NOTHING,
        M::Src => return source,
        M::Dest => return backdrop,
        M::SrcOver => return mix(1.0, s_out),
        M::DestOver => return mix(b_out, 1.0),
        M::SrcIn => return mix(backdrop_alpha, 0.0),
        M::DestIn => return mix(0.0, source_alpha),
        M::SrcOut => return mix(b_out, 0.0),
        M::DestOut => return mix(0.0, s_out),
        M::SrcAtop => return mix(backdrop_alpha, s_out),
        M::DestAtop => return mix(b_out, source_alpha),
        M::Xor => return mix(b_out, s_out),
        M::Plus => return std::array::from_fn(|c| (source[c] + backdrop[c]).min(1.0)),
        _ => {}
    }
    // The others work on colors that are not premultiplied.
    let straight = |[r, g, b, a]: Pixel| {
        if a > 0.0 {
            [r / a, g / a, b / a]
        } else {
            [0.0; 3]
        }
    };
    let blended = blend(mode, straight(source), straight(backdrop));
    let both = source_alpha * backdrop_alpha;
    let plain = mix(b_out, s_out);
    let [r, g, b] = std::array::from_fn(|c| plain[c] + blended[c] * both);
    [r, g, b, source_alpha + backdrop_alpha - both]
}

fn blend(mode: CompositeMode, source: [f32; 3], backdrop: [f32; 3]) -> [f32; 3] {
    use CompositeMode as M;
    let luminosity = |[r, g, b]: [f32; 3]| 0.3 * r + 0.59 * g + 0.11 * b;
    let saturation = |[r, g, b]: [f32; 3]| r.max(g).max(b) - r.min(g).min(b);
    let with_luminosity = |color: [f32; 3], target: f32| {
        let difference = target - luminosity(color);
        let color = color.map(|c| c + difference);
        let (l, [r, g, b]) = (luminosity(color), color);
        let (min, max) = (r.min(g).min(b), r.max(g).max(b));
        color.map(|c| {
            let c = if min < 0.0 {
                l + (c - l) * l / (l - min)
            } else {
                c
            };
            if max > 1.0 {
                l + (c - l) * (1.0 - l) / (max - l)
            } else {
                c
            }
        })
    };
    let with_saturation = |color: [f32; 3], target: f32| {
        let [r, g, b] = color;
        let (min, range) = (r.min(g).min(b), saturation(color));
        color.map(|c| {
            if range > 0.0 {
                (c - min) * target / range
            } else {
                0.0
            }
        })
    };
    match mode {
        M::HslHue => with_luminosity(
            with_saturation(source, saturation(backdrop)),
            luminosity(backdrop),
        ),
        M::HslSaturation => with_luminosity(
            with_saturation(backdrop, saturation(source)),
            luminosity(backdrop),
        ),
        M::HslColor => with_luminosity(source, luminosity(backdrop)),
        M::HslLuminosity => with_luminosity(backdrop, luminosity(source)),
        _ => std::array::from_fn(|c| blend_channel(mode, source[c], backdrop[c])),
    }
}

fn blend_channel(mode: CompositeMode, s: f32, b: f32) -> f32 {
    use CompositeMode as M;
    let hard_light = |s: f32, b: f32| {
        if s <= 0.5 {
            b * 2.0 * s
        } else {
            let s = 2.0 * s - 1.0;
            b + s - b * s
        }
    };
    match mode {
        M::Multiply => s * b,
        M::Screen => s + b - s * b,
        M::Overlay => hard_light(b, s),
        M::HardLight => hard_light(s, b),
        M::Darken => s.min(b),
        M::Lighten => s.max(b),
        M::Difference => (s - b).abs(),
        M::Exclusion => s + b - 2.0 * s * b,
        M::ColorDodge if b <= 0.0 => 0.0,
        M::ColorDodge if s >= 1.0 => 1.0,
        M::ColorDodge => (b / (1.0 - s)).min(1.0),
        M::ColorBurn if b >= 1.0 => 1.0,
        M::ColorBurn if s <= 0.0 => 0.0,
        M::ColorBurn => 1.0 - ((1.0 - b) / s).min(1.0),
        M::SoftLight if s <= 0.5 => b - (1.0 - 2.0 * s) * b * (1.0 - b),
        M::SoftLight => {
            let d = if b <= 0.25 {
                ((16.0 * b - 12.0) * b + 4.0) * b
            } else {
                b.sqrt()
            };
            b + (2.0 * s - 1.0) * (d - b)
        }
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_close(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn transforms_are_applied_from_the_inside_out() {
        let double = Affine([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
        let shift = Affine([1.0, 0.0, 0.0, 1.0, 5.0, 1.0]);
        let both = double.then(shift);
        assert_eq!(both.apply(vec2(1.0, 1.0)), vec2(7.0, 3.0));
        let inverse = both.inverse().unwrap();
        assert_eq!(inverse.apply(vec2(7.0, 3.0)), vec2(1.0, 1.0));
        assert!(Affine([1.0, 1.0, 1.0, 1.0, 0.0, 0.0]).inverse().is_none());
    }

    #[test]
    fn gradients_go_on_beyond_their_ends() {
        let stops = [
            (0.0, [0.0; 4]),
            (0.5, [1.0; 4]),
            (0.5, [0.0; 4]),
            (1.0, [1.0; 4]),
        ];
        let at = |at, extend| color_at(&stops, extended(at, extend))[0];
        assert_eq!(at(0.25, Extend::Pad), 0.5);
        assert_eq!(at(0.5, Extend::Pad), 0.0);
        assert_eq!(at(-3.0, Extend::Pad), 0.0);
        assert_eq!(at(7.0, Extend::Pad), 1.0);
        assert_eq!(at(1.25, Extend::Repeat), 0.5);
        assert_eq!(at(-0.125, Extend::Repeat), 0.75);
        assert_eq!(at(1.125, Extend::Reflect), 0.75);
        assert_eq!(at(-0.125, Extend::Reflect), 0.25);
    }

    #[test]
    fn a_point_is_on_the_outermost_circle() {
        let center = vec2(3.0, 4.0);
        let at = |x: f32| radial_position(center + vec2(x, 0.0), center, 0.0, center, 10.0);
        assert_eq!(at(5.0), Some(0.5));
        assert_eq!(at(20.0), Some(2.0));
        // A cone, and next to it.
        let cone = |p| radial_position(p, vec2(0.0, 0.0), 0.0, vec2(10.0, 0.0), 5.0);
        assert_eq!(cone(vec2(15.0, 0.0)), Some(3.0));
        assert_eq!(cone(vec2(0.0, 5.0)), None);
    }

    #[test]
    fn colors_are_combined() {
        use CompositeMode as M;
        let red = [0.5, 0.0, 0.0, 0.5];
        let blue = [0.0, 0.0, 1.0, 1.0];
        assert!(is_close(
            &composite(M::SrcOver, red, blue),
            &[0.5, 0.0, 0.5, 1.0]
        ));
        assert!(is_close(&composite(M::SrcOut, red, blue), &[0.0; 4]));
        assert!(is_close(
            &composite(M::DestOut, red, blue),
            &[0.0, 0.0, 0.5, 0.5]
        ));
        assert!(is_close(
            &composite(M::Plus, red, blue),
            &[0.5, 0.0, 1.0, 1.0]
        ));
        // Half of it is the product, which is black, and half is what was there.
        assert!(is_close(
            &composite(M::Multiply, red, blue),
            &[0.0, 0.0, 0.5, 1.0]
        ));
        // Nothing to combine with leaves a color as it is, in all modes that show it at all.
        for mode in [
            M::Screen,
            M::Overlay,
            M::SoftLight,
            M::HslHue,
            M::ColorBurn,
            M::Xor,
        ] {
            assert!(is_close(&composite(mode, red, NOTHING), &red), "{mode:?}");
            assert!(is_close(&composite(mode, NOTHING, blue), &blue), "{mode:?}");
        }
        // The brightness of the one and the hue of the other.
        let [r, g, b, _] = composite(M::HslLuminosity, [0.5, 0.5, 0.5, 1.0], blue);
        assert!((0.3 * r + 0.59 * g + 0.11 * b - 0.5).abs() < 1e-5);
        assert!(b > r && (r - g).abs() < 1e-5);
    }
}
