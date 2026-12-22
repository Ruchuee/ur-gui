use super::list::untinted;
use super::{Fill, Painter};
use crate::math::{Color, F26Dot6, Rect, Vec2, vec2};
use crate::text::{Antialiasing, FontId, TextRequest, TextStyle, Weight};

/// Text about to be drawn. Finish it with [`fill`](Self::fill), or ask for its size with
/// [`measure`](Self::measure).
///
/// Ported from `ImDrawList::AddText` and `ImFont::RenderText`.
#[must_use = "text is not drawn until `fill` is called"]
#[derive(Debug)]
pub struct Text<'p, 'a, 't> {
    painter: &'p mut Painter<'a>,
    pos: Vec2,
    text: &'t str,
    font: FontId,
    style: TextStyle,
    size: f32,
    wrap_width: Option<f32>,
    clip_rect: Option<Rect>,
    antialiasing: Antialiasing,
}

impl<'p, 'a, 't> Text<'p, 'a, 't> {
    pub(super) fn new(painter: &'p mut Painter<'a>, pos: Vec2, text: &'t str) -> Self {
        let (font, style, size) = painter.shared.default_text;
        let antialiasing = painter.shared.antialiasing;
        Self {
            painter,
            pos,
            text,
            font,
            style,
            size,
            wrap_width: None,
            clip_rect: None,
            antialiasing,
        }
    }

    pub fn font(mut self, font: FontId) -> Self {
        self.font = font;
        self
    }

    /// How heavy the letters are, for example [`Weight::BOLD`] or 600.
    pub fn weight(mut self, weight: impl Into<Weight>) -> Self {
        self.style.weight = Some(weight.into());
        self
    }

    pub fn italic(mut self, italic: bool) -> Self {
        self.style.italic = Some(italic);
        self
    }

    /// The em size in logical pixels.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Breaks lines between words so that they get no wider than this.
    pub fn wrap_width(mut self, width: f32) -> Self {
        self.wrap_width = Some(width);
        self
    }

    /// Cuts off what is outside of a rectangle. For a few glyphs this is cheaper than
    /// [`Painter::with_clip_rect`], because it does not take a draw call of its own.
    pub fn clip_rect(mut self, rect: impl Into<Rect>) -> Self {
        self.clip_rect = Some(rect.into());
        self
    }

    /// How the edges of letters are smoothed. Its size does not depend on it.
    pub fn antialiasing(mut self, antialiasing: Antialiasing) -> Self {
        self.antialiasing = antialiasing;
        self
    }

    fn request(&self) -> TextRequest<'t> {
        TextRequest {
            text: self.text,
            font: self.font,
            style: self.style,
            size: self.size,
            density: self.painter.list.density,
            wrap_width: self.wrap_width,
        }
    }

    /// The size of the text, without drawing it.
    pub fn measure(self) -> Vec2 {
        let request = self.request();
        self.painter.shared.fonts.measure(&request)
    }

    pub fn fill<'s>(self, fill: impl Into<Fill<'s>>) {
        let (color, gradient) = match fill.into() {
            Fill::Solid(color) => (color, None),
            Fill::Gradient(gradient) if gradient.is_invisible() => return,
            Fill::Gradient(gradient) => (Color::WHITE, Some(gradient)),
        };
        if color.is_invisible() || self.text.is_empty() || self.size <= 0.0 {
            return;
        }
        let color = color.to_rgba8();
        let request = self.request();
        let Painter { list, shared } = self.painter;
        let gradient = gradient.map(|gradient| {
            let sectors = gradient.sectors(shared, list.density);
            (gradient, sectors)
        });
        let (fonts, atlas) = (&mut shared.fonts, &mut shared.atlas);
        let (density, pixel) = (list.density, list.fringe);

        // From here on in physical pixels. The baseline is always on the pixel grid, which is
        // what hinting assumes; horizontally there are finer steps.
        let origin = self.pos * density;
        let (left, top) = (F26Dot6::from_f32(origin.x), origin.y.round() as i32);
        let metrics = fonts.line_metrics(self.font, self.size, density);

        // What is out of sight can be skipped, unless it is about to be moved.
        let clip = if list.in_transform {
            Rect::EVERYTHING
        } else {
            list.header.clip_rect
        };
        // One more on either side, as glyphs may be higher than their line.
        let line_at = |y: f32| (y * density - top as f32) / metrics.height as f32;
        let first = (line_at(clip.min.y).floor() - 1.0).max(0.0) as usize;
        let end = (line_at(clip.max.y).ceil() + 1.0).max(0.0) as usize;

        // The stripes are somewhere else once it is turned.
        let has_stripes = list.has_stripes && !list.transformed;
        let smoothing = fonts.smoothing(self.font, self.antialiasing, has_stripes);
        let texture = list.header.texture;
        let mut number = 0;
        // Of the whole text. Lines that start at the right need to know.
        let mut width = None;
        for text in request.paragraphs() {
            if number >= end {
                break;
            }
            if number < first {
                // Without wrapping, there is no need to look at a line to know that it is one.
                let lines = match request.wrap_width {
                    Some(_) => fonts.paragraph(&request, text).lines.len(),
                    None => 1,
                };
                if number + lines <= first {
                    number += lines;
                    continue;
                }
            }
            let x = left.fract();
            let mut paragraph = fonts.drawable_paragraph(&request, text, x, smoothing, atlas);
            if paragraph.is_rtl && width.is_none() {
                width = Some((fonts.measure(&request).x * density).round() as i32);
                paragraph = fonts.drawable_paragraph(&request, text, x, smoothing, atlas);
            }
            for line in &paragraph.lines {
                let baseline = top + number as i32 * metrics.height + metrics.ascent;
                let mut x = left.floor();
                if let (true, Some(width)) = (paragraph.is_rtl, width) {
                    x += width - line.width.ceil();
                }
                number += 1;
                let offset = vec2(x as f32, baseline as f32);
                let to_logical = |rect: Rect| Rect {
                    min: (rect.min + offset) * pixel,
                    max: (rect.max + offset) * pixel,
                };
                let bounds = to_logical(line.bounds);
                let quads = &paragraph.quads[line.quads.clone()];
                if quads.is_empty() || !bounds.overlaps(clip) {
                    continue;
                }
                let is_cut = self
                    .clip_rect
                    .is_some_and(|clip| !clip.contains_rect(bounds));
                if !is_cut && gradient.is_none() && clip.contains_rect(bounds) {
                    list.prim_glyphs(quads, offset, color);
                    continue;
                }
                for quad in quads {
                    let mut rect = to_logical(quad.rect);
                    let mut uv = quad.uv;
                    if !rect.overlaps(clip) {
                        continue;
                    }
                    if let Some(clip) = self.clip_rect
                        && !cut(&mut rect, &mut uv, clip)
                    {
                        continue;
                    }
                    if quad.texture != list.header.texture {
                        list.set_texture(quad.texture);
                    }
                    let color = if quad.is_color {
                        untinted(color)
                    } else {
                        color
                    };
                    match gradient {
                        // Emoji keep their colors.
                        Some((gradient, sectors)) if !quad.is_color => {
                            let first = (list.buffers.vertices.len(), list.buffers.indices.len());
                            list.prim_rect_uv(rect, uv, color);
                            let pieces = &mut shared.pieces;
                            list.apply_gradient(gradient, sectors, first.0, first.1, pieces);
                        }
                        _ => list.prim_rect_uv(rect, uv, color),
                    }
                }
            }
        }
        if list.header.texture != texture {
            list.set_texture(texture);
        }
    }
}

/// Reduces a glyph to the part inside of `clip`. Returns whether anything is left.
fn cut(rect: &mut Rect, uv: &mut Rect, clip: Rect) -> bool {
    let inside = rect.intersect(clip);
    if inside.min.x >= inside.max.x || inside.min.y >= inside.max.y {
        return false;
    }
    let scale = uv.size() / rect.size();
    let uv_at = |p: Vec2| uv.min + (p - rect.min) * scale;
    let cut_uv = Rect {
        min: uv_at(inside.min),
        max: uv_at(inside.max),
    };
    *uv = cut_uv;
    *rect = inside;
    true
}
