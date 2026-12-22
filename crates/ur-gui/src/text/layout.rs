//! Places the glyphs of a paragraph in lines.
//!
//! Ported from `imgui_draw.cpp`: `ImFontCalcTextSizeEx`, `ImFontCalcWordWrapPositionEx` and
//! the part of `ImFont::RenderText` that finds the visible lines. Upstream walks over the
//! characters once to measure, again to wrap and again to draw. Here they become shaped glyphs
//! first, and the rest works on those.

use std::ops::Range;

use super::font::TextStyle;
use super::raster::Smoothing;
use super::{Atlas, FontId, Fonts};
use crate::draw::Vertex;
use crate::math::{F26Dot6, Rect, Vec2, vec2};
use crate::texture::TextureId;

/// Text and all that affects where its glyphs go.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextRequest<'t> {
    pub text: &'t str,
    pub font: FontId,
    pub style: TextStyle,
    /// In logical pixels.
    pub size: f32,
    /// Physical pixels per logical pixel.
    pub density: f32,
    /// In logical pixels.
    pub wrap_width: Option<f32>,
    /// Whether the text starts at the right. Without it, the first letter with a direction decides,
    /// as is right for all but a line that was taken out of a paragraph.
    pub is_rtl: Option<bool>,
}

impl<'t> TextRequest<'t> {
    /// The text between line breaks. One at the end does not start another line.
    pub fn paragraphs(&self) -> impl Iterator<Item = &'t str> + use<'t> {
        let text = self.text.strip_suffix('\n').unwrap_or(self.text);
        text.split('\n')
    }
}

/// A glyph and the text it stands for. Distances are in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct ShapedGlyph {
    /// Where its text begins, in bytes. Glyphs that cannot be separated have the same.
    pub cluster: u32,
    /// `None` for something that only takes up space.
    pub id: Option<u32>,
    pub advance: F26Dot6,
    /// Where it is drawn relative to the pen, to the right and down.
    pub offset: [F26Dot6; 2],
    /// It is a space or the like, which does not count at the end of a line.
    pub is_blank: bool,
    /// A line may end before it.
    pub can_break: bool,
}

/// Neighboring glyphs of the same kind.
#[derive(Clone, Debug)]
pub(super) struct Run {
    /// The part of [`Paragraph::glyphs`].
    pub glyphs: Range<usize>,
    pub face: u32,
    /// In physical pixels per em.
    pub size: F26Dot6,
    /// How deeply directions are nested. Odd is right to left.
    pub level: u8,
}

#[derive(Clone, Debug)]
pub(crate) struct Line {
    /// The part of [`Paragraph::glyphs`] that is in this line.
    glyphs: Range<usize>,
    pub width: F26Dot6,
    /// The part of [`Paragraph::quads`] that is in this line.
    pub quads: Range<usize>,
    /// The space that these take up.
    pub bounds: Rect,
}

/// A glyph ready to be drawn. Positions are in physical pixels, relative to the whole pixel that the
/// line starts at, and to its baseline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlyphQuad {
    pub rect: Rect,
    /// Negative, which tells the shader that this is text, unless it has colors of its own.
    pub uv: Rect,
    pub texture: TextureId,
    pub is_color: bool,
}

/// The distances between lines, in whole physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineMetrics {
    pub ascent: i32,
    pub descent: i32,
    pub height: i32,
}

/// Text without line breaks, shaped and laid out. It can be used again for another one, which
/// saves allocating it.
#[derive(Debug, Default)]
pub(crate) struct Paragraph {
    pub(super) glyphs: Vec<ShapedGlyph>,
    pub(super) runs: Vec<Run>,
    /// It starts at the right.
    pub is_rtl: bool,
    /// Where lines may end is only looked for when that matters.
    has_breaks: bool,
    /// The width that `lines` are for. The outer one is `None` if there are none yet.
    wrap_width: Option<Option<F26Dot6>>,
    pub lines: Vec<Line>,
    /// Of the widest line.
    pub width: F26Dot6,
    /// In logical pixels. Only known if it is one line that has been measured.
    pub(super) size: Option<Vec2>,
    pub quads: Vec<GlyphQuad>,
    /// Four for each of `quads`, in logical pixels. Copying them is all that is left to do for text
    /// that can be seen as a whole.
    pub vertices: Vec<Vertex>,
    /// If all of it is a single line with glyphs from one texture, as nearly all text is.
    pub simple: Option<SimpleLine>,
    /// The position within a pixel that `quads` are for, how they are smoothed, and the state of
    /// the atlas.
    quads_for: Option<(F26Dot6, Smoothing, u64)>,
    /// What `quads` are from.
    strikes: Vec<usize>,
}

/// More of them need several draw calls, which is not simple.
const MAX_SIMPLE_GLYPHS: usize = 1 << 12;

/// A line that can be drawn without looking at each of its glyphs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SimpleLine {
    /// In logical pixels, as the vertices are.
    pub bounds: Rect,
    pub texture: TextureId,
}

impl Paragraph {
    /// With room for a word or two, which most text is. So it does not matter which one is used
    /// again for which text.
    pub(super) fn for_label() -> Self {
        Self {
            glyphs: Vec::with_capacity(16),
            runs: Vec::with_capacity(2),
            lines: Vec::with_capacity(2),
            quads: Vec::with_capacity(16),
            vertices: Vec::with_capacity(64),
            strikes: Vec::with_capacity(2),
            ..Self::default()
        }
    }

    fn fill_vertices(&mut self, pixel: f32) {
        self.vertices.clear();
        for quad in &self.quads {
            let (points, uvs) = (quad.rect.corners(), quad.uv.corners());
            self.vertices
                .extend_from_slice(&std::array::from_fn::<_, 4, _>(|i| Vertex {
                    pos: points[i] * pixel,
                    uv: uvs[i],
                    color: [0; 4],
                }));
        }
        self.simple = None;
        if let ([line], [first, ..]) = (&self.lines[..], &self.quads[..])
            && !self.quads.iter().any(|quad| quad.is_color)
            && self.quads.iter().all(|quad| quad.texture == first.texture)
            && self.quads.len() <= MAX_SIMPLE_GLYPHS
        {
            self.simple = Some(SimpleLine {
                bounds: Rect::new(line.bounds.min * pixel, line.bounds.max * pixel),
                texture: first.texture,
            });
        }
    }

    /// Starts over with other glyphs, after the shaper has replaced them.
    pub(super) fn reset(&mut self, is_rtl: bool) {
        self.is_rtl = is_rtl;
        self.has_breaks = false;
        self.wrap_width = None;
        self.quads_for = None;
    }

    /// Breaks the text into lines that are no wider than this.
    pub(super) fn wrap(&mut self, text: &str, width: Option<F26Dot6>) {
        if self.wrap_width == Some(width) {
            return;
        }
        self.wrap_width = Some(width);
        self.size = None;
        self.quads_for = None;
        self.lines.clear();
        self.width = F26Dot6::ZERO;
        match width {
            Some(width) => {
                if !self.has_breaks {
                    self.has_breaks = true;
                    find_breaks(text, &mut self.glyphs);
                }
                let mut start = 0;
                loop {
                    let (end, line_width) = line_end(&self.glyphs, start, width);
                    self.add_line(start..end, line_width);
                    start = end;
                    // Blanks at the end of the text do not make for another line.
                    if self.glyphs[start..].iter().all(|glyph| glyph.is_blank) {
                        return;
                    }
                }
            }
            None => {
                let advances = self.glyphs.iter().map(|glyph| glyph.advance);
                let width = advances.fold(F26Dot6::ZERO, |width, advance| width + advance);
                self.add_line(0..self.glyphs.len(), width);
            }
        }
    }

    fn add_line(&mut self, glyphs: Range<usize>, width: F26Dot6) {
        self.width = self.width.max(width);
        self.lines.push(Line {
            glyphs,
            width,
            quads: 0..0,
            bounds: Rect::default(),
        });
    }

    /// Finds the parts of a line that run in one direction, in the order they are seen in from left
    /// to right.
    pub(super) fn visual_parts(&self, line: usize, parts: &mut Vec<Part>) {
        parts.clear();
        let line = self.lines[line].glyphs.clone();
        let base_level = u8::from(self.is_rtl);
        // Blanks at the end stay there, even if they come after text in the other direction. When
        // wrapping, they are not part of the line's width.
        let blanks = self.glyphs[line.clone()].iter().rev();
        let blanks = blanks.take_while(|glyph| glyph.is_blank).count();
        let text_end = line.end - blanks;
        let is_wrapped = self.wrap_width.flatten().is_some();
        let end = if is_wrapped { text_end } else { line.end };
        for (index, run) in self.runs.iter().enumerate() {
            for (range, level) in [
                (line.start..text_end, run.level),
                (text_end..end, base_level),
            ] {
                let start = run.glyphs.start.max(range.start);
                let end = run.glyphs.end.min(range.end);
                if start < end {
                    parts.push(Part {
                        glyphs: start..end,
                        run: index,
                        level,
                    });
                }
            }
        }
        if !self.is_plain() {
            reorder(parts, |part| part.level);
        }
    }

    /// Whether all of it runs from left to right, so that it is seen in the order of the text.
    pub(super) fn is_plain(&self) -> bool {
        !self.is_rtl && self.runs.iter().all(|run| run.level == 0)
    }

    /// How much of the text fits into a width, in bytes. `None` if all of it does.
    pub(super) fn fit(&self, max: F26Dot6) -> Option<usize> {
        let mut used = F26Dot6::ZERO;
        let mut end = 0;
        for glyph in &self.glyphs {
            if glyph.cluster as usize != end && used <= max {
                end = glyph.cluster as usize;
            }
            used += glyph.advance;
            if used > max {
                return Some(end);
            }
        }
        None
    }
}

/// Marks the glyphs that a line can end before.
fn find_breaks(text: &str, glyphs: &mut [ShapedGlyph]) {
    let mut breaks = unicode_linebreak::linebreaks(text)
        .map(|(at, _)| at)
        .peekable();
    let mut previous = None;
    for glyph in glyphs {
        let cluster = glyph.cluster as usize;
        if previous == Some(cluster) {
            continue;
        }
        previous = Some(cluster);
        // Those inside of a ligature are of no use.
        while breaks.next_if(|&at| at < cluster).is_some() {}
        glyph.can_break = breaks.peek() == Some(&cluster);
    }
}

/// Where a line that begins at `start` ends, and how wide it is without the blanks at its end.
///
/// Unlike `ImFontCalcWordWrapPositionEx`, which breaks at spaces and after some punctuation, this
/// goes by the rules of Unicode for all languages. For example, a line can end after a hyphen and
/// between most Chinese characters, but not inside of "1,234.5" or "file.txt".
fn line_end(glyphs: &[ShapedGlyph], start: usize, max: F26Dot6) -> (usize, F26Dot6) {
    let mut width = F26Dot6::ZERO;
    let mut width_with_blanks = F26Dot6::ZERO;
    // The last place to break, and where the current character begins.
    let mut last_break = None;
    let mut cluster = (start, F26Dot6::ZERO);
    for (i, glyph) in glyphs.iter().enumerate().skip(start) {
        if i > start {
            if glyph.can_break {
                last_break = Some((i, width));
            }
            if glyph.cluster != glyphs[i - 1].cluster {
                cluster = (i, width);
            }
        }
        width_with_blanks += glyph.advance;
        if glyph.is_blank {
            continue;
        }
        width = width_with_blanks;
        if width > max {
            // A word that does not fit into a line by itself is cut. At least one character goes
            // into each line, however narrow it is.
            if let Some(end) = last_break.or((cluster.0 > start).then_some(cluster)) {
                return end;
            }
        }
    }
    (glyphs.len(), width)
}

/// Puts what is in a line into the order it is seen in, from left to right.
///
/// This is rule L2 of the Unicode bidirectional algorithm.
fn reorder<T>(parts: &mut [T], level: impl Fn(&T) -> u8) {
    let highest = parts.iter().map(&level).max().unwrap_or(0);
    for current in (1..=highest).rev() {
        let mut start = 0;
        while start < parts.len() {
            let rest = &parts[start..];
            let skipped = rest.iter().take_while(|part| level(part) < current).count();
            let count = rest[skipped..]
                .iter()
                .take_while(|part| level(part) >= current)
                .count();
            parts[start + skipped..start + skipped + count].reverse();
            start += skipped + count;
        }
    }
}

/// A part of a run that is in some line.
#[derive(Clone, Debug)]
pub(super) struct Part {
    pub glyphs: Range<usize>,
    run: usize,
    pub level: u8,
}

impl Fonts {
    /// The size in logical pixels, rounded up to whole physical ones.
    #[inline]
    pub(crate) fn measure(&mut self, request: &TextRequest<'_>) -> Vec2 {
        // Nearly all text is a single line that has been measured before.
        if request.wrap_width.is_none()
            && let Some(paragraph) = self.cache.whole(request, self.frame)
            && paragraph.wrap_width == Some(None)
            && let Some(size) = paragraph.size
        {
            return size;
        }
        self.measure_paragraphs(request)
    }

    fn measure_paragraphs(&mut self, request: &TextRequest<'_>) -> Vec2 {
        let metrics = self.line_metrics(request.font, request.size, request.density);
        let mut width = F26Dot6::ZERO;
        let mut lines = 0;
        for text in request.paragraphs() {
            let paragraph = self.paragraph(request, text);
            width = width.max(paragraph.width);
            lines += paragraph.lines.len();
        }
        let height = lines as f32 * metrics.height as f32;
        let size = vec2(width.ceil() as f32, height) / request.density;
        if lines == 1 {
            self.cache.set_size(size);
        }
        size
    }

    /// How much of the first line fits into a width in logical pixels, in bytes.
    pub(crate) fn fit(&mut self, request: &TextRequest<'_>, width: f32) -> usize {
        let line = request.text.split('\n').next().unwrap_or_default();
        let max = F26Dot6::from_f32(width * request.density);
        self.paragraph(request, line).fit(max).unwrap_or(line.len())
    }

    /// Where the lines of a text start that is wrapped at the width of the request. The first one
    /// always starts at 0. The text must not have line breaks.
    ///
    /// Also returns the direction that a line should be laid out for by itself, if it would not find
    /// out by its own text.
    pub(crate) fn line_starts(
        &mut self,
        request: &TextRequest<'_>,
        mut add: impl FnMut(usize),
    ) -> Option<bool> {
        let paragraph = self.paragraph(request, request.text);
        for line in &paragraph.lines {
            let first = paragraph.glyphs.get(line.glyphs.start);
            add(first.map_or(0, |glyph| glyph.cluster as usize));
        }
        (paragraph.lines.len() > 1 && !paragraph.is_plain()).then_some(paragraph.is_rtl)
    }

    /// A line that has been drawn in the same way before, and its vertices. `None` does not mean that
    /// there is anything special about it, only that it takes [`drawable_paragraph`] to find out.
    ///
    /// [`drawable_paragraph`]: Self::drawable_paragraph
    #[inline]
    pub(crate) fn simple_line(
        &mut self,
        request: &TextRequest<'_>,
        x: F26Dot6,
        smoothing: Smoothing,
    ) -> Option<(SimpleLine, &[Vertex])> {
        self.last_smoothing = smoothing;
        let wanted = (x, smoothing, self.epoch);
        let paragraph = self.cache.whole(request, self.frame)?;
        if paragraph.wrap_width != Some(None) || paragraph.quads_for != Some(wanted) {
            return None;
        }
        Some((paragraph.simple?, &paragraph.vertices))
    }

    /// Notes that everything is in use that text is drawn with. That is not done each time that it is
    /// drawn, as it only matters when the atlas is full.
    pub(super) fn mark_strikes(&mut self) {
        for (last_used, paragraph) in self.cache.iter() {
            // Those of an earlier epoch may be gone.
            if paragraph
                .quads_for
                .is_none_or(|(.., epoch)| epoch != self.epoch)
            {
                continue;
            }
            for &strike in &paragraph.strikes {
                let strike = &mut self.strikes[strike];
                strike.last_used = strike.last_used.max(last_used);
            }
        }
    }

    /// A paragraph ready to be drawn, with the pen at a position within a pixel.
    pub(crate) fn drawable_paragraph(
        &mut self,
        request: &TextRequest<'_>,
        text: &str,
        x: F26Dot6,
        smoothing: Smoothing,
        atlas: &mut Atlas,
    ) -> &Paragraph {
        self.last_smoothing = smoothing;
        let index = self.find_paragraph(request, text);
        let wanted = (x, smoothing, self.epoch);
        if self.cache[index].quads_for != Some(wanted) {
            let mut paragraph = std::mem::take(&mut self.cache[index]);
            self.place(request.font, &mut paragraph, x, smoothing, atlas);
            paragraph.fill_vertices(1.0 / request.density);
            paragraph.quads_for = Some(wanted);
            self.cache[index] = paragraph;
        }
        &self.cache[index]
    }

    /// Finds the images for all glyphs, and where they go.
    fn place(
        &mut self,
        font: FontId,
        paragraph: &mut Paragraph,
        x: F26Dot6,
        smoothing: Smoothing,
        atlas: &mut Atlas,
    ) {
        let mut quads = std::mem::take(&mut paragraph.quads);
        let mut strikes = std::mem::take(&mut paragraph.strikes);
        let mut parts = std::mem::take(&mut self.parts);
        quads.clear();
        strikes.clear();
        for index in 0..paragraph.lines.len() {
            paragraph.visual_parts(index, &mut parts);
            let first = quads.len();
            let mut pen = x;
            let mut bounds: Option<Rect> = None;
            for part in &parts {
                let run = &paragraph.runs[part.run];
                let strike = self.strike(font, run.face, run.size, smoothing);
                if !strikes.contains(&strike) {
                    strikes.push(strike);
                }
                let part_glyphs = &paragraph.glyphs[part.glyphs.clone()];
                for i in 0..part_glyphs.len() {
                    let glyph = if part.level % 2 == 0 {
                        &part_glyphs[i]
                    } else {
                        &part_glyphs[part_glyphs.len() - 1 - i]
                    };
                    let at = pen + glyph.offset[0];
                    pen += glyph.advance;
                    let Some(id) = glyph.id else {
                        continue;
                    };
                    let Some(image) = self.glyph(strike, id, at, atlas) else {
                        continue;
                    };
                    // Always whole pixels, which hinting counts on.
                    let y = image.top + glyph.offset[1].round() as f32;
                    let uv = image.place.uv();
                    let rect = Rect::from_min_size([image.left, y], uv.size() * image.stretch);
                    bounds = Some(bounds.map_or(rect, |bounds| bounds.union(rect)));
                    let uv = if image.is_color {
                        uv
                    } else {
                        Rect {
                            min: -uv.min,
                            max: -uv.max,
                        }
                    };
                    quads.push(GlyphQuad {
                        rect,
                        uv,
                        texture: image.place.texture,
                        is_color: image.is_color,
                    });
                }
            }
            let line = &mut paragraph.lines[index];
            line.quads = first..quads.len();
            line.bounds = bounds.unwrap_or_default();
        }
        paragraph.quads = quads;
        paragraph.strikes = strikes;
        self.parts = parts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of text whose characters are all 10 wide.
    fn lines(text: &str, width: i32) -> Vec<&str> {
        let mut paragraph = Paragraph {
            glyphs: text
                .char_indices()
                .map(|(i, c)| ShapedGlyph {
                    cluster: i as u32,
                    id: Some(1),
                    advance: F26Dot6::from_int(10),
                    offset: [F26Dot6::ZERO; 2],
                    is_blank: c == ' ',
                    can_break: false,
                })
                .collect(),
            ..Paragraph::default()
        };
        paragraph.wrap(text, Some(F26Dot6::from_int(width)));
        let start = |i: usize| {
            let glyph = paragraph.glyphs.get(i);
            glyph.map_or(text.len(), |glyph| glyph.cluster as usize)
        };
        for line in &paragraph.lines {
            let text = text[start(line.glyphs.start)..start(line.glyphs.end)].trim_end();
            assert_eq!(line.width.round() as usize, text.chars().count() * 10);
        }
        let lines = paragraph.lines.iter();
        lines
            .map(|line| text[start(line.glyphs.start)..start(line.glyphs.end)].trim_end())
            .collect()
    }

    #[test]
    fn breaks_between_words() {
        assert_eq!(lines("aaa bbb ccc", 200), ["aaa bbb ccc"]);
        assert_eq!(lines("aaa bbb ccc", 70), ["aaa bbb", "ccc"]);
        assert_eq!(lines("aaa bbb ccc", 69), ["aaa", "bbb", "ccc"]);
        assert_eq!(lines("aaa    bbb", 50), ["aaa", "bbb"]);
        assert_eq!(lines("", 50), [""]);
    }

    #[test]
    fn breaks_where_unicode_allows_it() {
        assert_eq!(lines("well-known", 60), ["well-", "known"]);
        assert_eq!(lines("see file.txt", 80), ["see", "file.txt"]);
        assert_eq!(lines("a 1,234.5", 80), ["a", "1,234.5"]);
        assert_eq!(lines("what?! no", 60), ["what?!", "no"]);
        assert_eq!(lines("no\u{a0}break here", 100), ["no\u{a0}break", "here"]);
        // Not before a full stop.
        assert_eq!(lines("日本語。日本", 30), ["日本", "語。日", "本"]);
    }

    #[test]
    fn cuts_long_words() {
        assert_eq!(lines("a bcdefgh", 50), ["a", "bcdef", "gh"]);
        assert_eq!(lines("äöü", 5), ["ä", "ö", "ü"]);
    }

    #[test]
    fn blanks_at_the_end_take_no_line() {
        assert_eq!(lines("aaa      ", 30), ["aaa"]);
        assert_eq!(lines("aaa  bbb  ", 30), ["aaa", "bbb"]);
    }

    #[test]
    fn characters_are_not_taken_apart() {
        let glyph = |cluster| ShapedGlyph {
            cluster,
            id: Some(1),
            advance: F26Dot6::from_int(10),
            offset: [F26Dot6::ZERO; 2],
            is_blank: false,
            can_break: false,
        };
        // Two glyphs each for the first and the last.
        let glyphs = [0, 0, 1, 2, 2].map(glyph);
        let end = |start, max| line_end(&glyphs, start, F26Dot6::from_int(max)).0;
        assert_eq!(
            [end(0, 5), end(0, 25), end(0, 45), end(0, 50)],
            [2, 2, 3, 5]
        );
        assert_eq!([end(2, 25), end(3, 5)], [3, 5]);
    }

    #[test]
    fn directions_are_nested() {
        let order = |levels: &[u8]| {
            let mut parts: Vec<_> = levels.iter().copied().enumerate().collect();
            reorder(&mut parts, |part| part.1);
            parts.into_iter().map(|part| part.0).collect::<Vec<_>>()
        };
        assert_eq!(order(&[0, 0]), [0, 1]);
        assert_eq!(order(&[0, 1, 1, 0]), [0, 2, 1, 3]);
        // A number in Hebrew text, and that in an English sentence.
        assert_eq!(order(&[1, 2, 1]), [2, 1, 0]);
        assert_eq!(order(&[0, 1, 2, 1, 0]), [0, 3, 2, 1, 4]);
        assert_eq!(order(&[1, 2, 2, 1, 1]), [4, 3, 1, 2, 0]);
    }
}
