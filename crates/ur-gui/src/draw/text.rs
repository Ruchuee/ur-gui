use super::{Fill, Painter};
use crate::math::{F26Dot6, Rect, Vec2, vec2};
use crate::text::{FontId, TextRequest};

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
    size: f32,
    wrap_width: Option<f32>,
    clip_rect: Option<Rect>,
}

impl<'p, 'a, 't> Text<'p, 'a, 't> {
    pub(super) fn new(painter: &'p mut Painter<'a>, pos: Vec2, text: &'t str) -> Self {
        let (font, size) = painter.shared.default_text;
        Self {
            painter,
            pos,
            text,
            font,
            size,
            wrap_width: None,
            clip_rect: None,
        }
    }

    pub fn font(mut self, font: FontId) -> Self {
        self.font = font;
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

    fn request(&self) -> TextRequest<'t> {
        TextRequest {
            text: self.text,
            font: self.font,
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

    pub fn fill(self, fill: impl Into<Fill>) {
        let Fill::Solid(color) = fill.into();
        if color.is_invisible() || self.text.is_empty() || self.size <= 0.0 {
            return;
        }
        let color = color.to_rgba8();
        let request = self.request();
        let Painter { list, shared } = self.painter;
        let (fonts, atlas) = (&mut shared.fonts, &mut shared.atlas);
        let (density, pixel) = (list.density, list.fringe);

        // From here on in physical pixels. The baseline is always on the pixel grid, which is
        // what hinting assumes; horizontally there are finer steps.
        let origin = self.pos * density;
        let (left, top) = (F26Dot6::from_f32(origin.x), origin.y.round() as i32);
        let size = fonts.physical_size(self.font, self.size, density);
        let metrics = fonts.line_metrics(self.font, size);

        // What is out of sight can be skipped, unless it is about to be moved.
        let clip = if list.in_transform {
            Rect::EVERYTHING
        } else {
            list.header.clip_rect
        };
        let line_at = |y: f32| (y * density - top as f32) / metrics.height as f32;
        // One more on either side, as glyphs may be higher than their line.
        let first = (line_at(clip.min.y).floor() - 1.0).max(0.0) as usize;
        let end = (line_at(clip.max.y).ceil() + 1.0).max(0.0) as usize;
        if first >= end {
            return;
        }

        let mut layout = std::mem::take(&mut fonts.layout);
        fonts.layout(&request, first..end, &mut layout);
        // No glyph is wider than this, apart from ornaments.
        let reach = 4.0 * size.to_f32() * pixel;
        let texture = list.header.texture;
        let mut current = None;
        for line in &layout.lines {
            if line.number < first || line.number >= end {
                continue;
            }
            let baseline = top + line.number as i32 * metrics.height + metrics.ascent;
            let mut x = left;
            for glyph in &layout.glyphs[line.glyphs.clone()] {
                let pen = x;
                x += glyph.advance;
                let Some(id) = glyph.id else {
                    continue;
                };
                let strike = match current {
                    Some((face, strike)) if face == glyph.face => strike,
                    _ => {
                        let strike = fonts.strike(self.font, glyph.face, size);
                        current = Some((glyph.face, strike));
                        strike
                    }
                };
                let pen_x = pen.to_f32() * pixel;
                if pen_x - reach > clip.max.x || pen_x + reach < clip.min.x {
                    continue;
                }
                let Some(image) = fonts.glyph(strike, id, pen, atlas) else {
                    continue;
                };
                let min = vec2(image.left, baseline as f32 + image.top);
                let uv = image.place.uv();
                let extent = uv.size() * image.stretch;
                let mut rect = Rect {
                    min: min * pixel,
                    max: (min + extent) * pixel,
                };
                if !rect.overlaps(clip) {
                    continue;
                }
                // Negative coordinates tell the shader that this is text.
                let mut uv = Rect {
                    min: -uv.min,
                    max: -uv.max,
                };
                if let Some(clip) = self.clip_rect
                    && !cut(&mut rect, &mut uv, clip)
                {
                    continue;
                }
                if image.place.texture != list.header.texture {
                    list.set_texture(image.place.texture);
                }
                list.prim_rect_uv(rect, uv, color);
            }
        }
        if list.header.texture != texture {
            list.set_texture(texture);
        }
        fonts.layout = layout;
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
