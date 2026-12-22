//! Places the glyphs of a paragraph in lines.
//!
//! Ported from `imgui_draw.cpp`: `ImFontCalcTextSizeEx`, `ImFontCalcWordWrapPositionEx` and
//! the part of `ImFont::RenderText` that finds the visible lines. Upstream walks over the
//! characters once to measure, again to wrap and again to draw. Here they become shaped glyphs
//! first, and the rest works on those.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::font::TextStyle;
use super::raster::Smoothing;
use super::{Atlas, FontId, Fonts};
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
    /// The position within a pixel that `quads` are for, how they are smoothed, and the state of
    /// the atlas.
    quads_for: Option<(F26Dot6, Smoothing, u64)>,
    /// What `quads` are from.
    strikes: Vec<usize>,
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
            strikes: Vec::with_capacity(2),
            ..Self::default()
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

    /// Where the cursor goes that is in front of the byte `at`.
    ///
    /// Glyphs are looked at in the order of the text. In text that runs from right to left, the
    /// cursor is not where it should be yet.
    fn caret(&self, text: &str, at: usize) -> F26Dot6 {
        let mut x = F26Dot6::ZERO;
        let mut glyphs = self.glyphs.iter().peekable();
        while let Some(glyph) = glyphs.next() {
            let start = glyph.cluster as usize;
            if start >= at {
                break;
            }
            let mut width = glyph.advance;
            while let Some(next) = glyphs.next_if(|next| next.cluster == glyph.cluster) {
                width += next.advance;
            }
            let end = glyphs
                .peek()
                .map_or(text.len(), |next| next.cluster as usize);
            if at < end {
                // Inside of a ligature, whose parts are taken to be equally wide.
                let count = |text: &str| text.graphemes(true).count() as i32;
                let part = count(&text[start..at]);
                let all = count(&text[start..end]).max(1);
                return x + F26Dot6::from_bits(width.to_bits() * part / all);
            }
            x += width;
        }
        x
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
    glyphs: Range<usize>,
    run: usize,
    level: u8,
}

impl Fonts {
    /// The size in logical pixels, rounded up to whole physical ones.
    #[inline]
    pub(crate) fn measure(&mut self, request: &TextRequest<'_>) -> Vec2 {
        // The same as the last one, which is common for labels. Nothing with line breaks is.
        if request.wrap_width.is_none()
            && let Some(paragraph) = self.cache.last(request, self.frame)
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

    /// How far the cursor in front of the byte `at` is from the left edge, in logical pixels. The
    /// text has to be a single line.
    pub(crate) fn caret_x(&mut self, request: &TextRequest<'_>, at: usize) -> f32 {
        if at == 0 {
            return 0.0;
        }
        let paragraph = self.paragraph(request, request.text);
        paragraph.caret(request.text, at).to_f32() / request.density
    }

    /// The place between two characters that is closest to `x`, in logical pixels from the left
    /// edge. The text has to be a single line.
    pub(crate) fn caret_at(&mut self, request: &TextRequest<'_>, x: f32) -> usize {
        let text = request.text;
        let x = F26Dot6::from_f32(x * request.density);
        let paragraph = self.paragraph(request, text);
        // The character that the position is in, and then the parts of that.
        let mut pen = F26Dot6::ZERO;
        let mut glyphs = paragraph.glyphs.iter().peekable();
        while let Some(glyph) = glyphs.next() {
            let mut width = glyph.advance;
            while let Some(next) = glyphs.next_if(|next| next.cluster == glyph.cluster) {
                width += next.advance;
            }
            let start = glyph.cluster as usize;
            let end = glyphs
                .peek()
                .map_or(text.len(), |next| next.cluster as usize);
            if pen + width <= x && end < text.len() {
                pen += width;
                continue;
            }
            let count = text[start..end].graphemes(true).count().max(1) as i32;
            for (i, (at, _)) in text[start..end].grapheme_indices(true).enumerate() {
                let middle = width.to_bits() * (2 * i as i32 + 1) / (2 * count);
                if x < pen + F26Dot6::from_bits(middle) {
                    return start + at;
                }
            }
            return end;
        }
        text.len()
    }

    /// Where the lines of a text start that is wrapped at the width of the request. The first one
    /// always starts at 0. The text must not have line breaks.
    pub(crate) fn line_starts(&mut self, request: &TextRequest<'_>, mut add: impl FnMut(usize)) {
        let paragraph = self.paragraph(request, request.text);
        for line in &paragraph.lines {
            let first = paragraph.glyphs.get(line.glyphs.start);
            add(first.map_or(0, |glyph| glyph.cluster as usize));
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
        if self.cache[index].quads_for == Some(wanted) {
            // Keeps them in the atlas.
            for &strike in &self.cache[index].strikes {
                self.strikes[strike].last_used = self.frame;
            }
        } else {
            let mut paragraph = std::mem::take(&mut self.cache[index]);
            self.place(request.font, &mut paragraph, x, smoothing, atlas);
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
        let Paragraph {
            glyphs,
            runs,
            lines,
            quads,
            strikes,
            ..
        } = paragraph;
        quads.clear();
        strikes.clear();
        let mut parts = std::mem::take(&mut self.parts);
        let base_level = u8::from(paragraph.is_rtl);
        let is_wrapped = paragraph.wrap_width.flatten().is_some();
        let is_ltr = runs.iter().all(|run| run.level == 0);
        for line in lines {
            parts.clear();
            // Blanks at the end stay there, even if they come after text in the other direction.
            // When wrapping, they are not part of the line's width.
            let blanks = glyphs[line.glyphs.clone()].iter().rev();
            let blanks = blanks.take_while(|glyph| glyph.is_blank).count();
            let text_end = line.glyphs.end - blanks;
            let end = if is_wrapped {
                text_end
            } else {
                line.glyphs.end
            };
            for (index, run) in runs.iter().enumerate() {
                for (range, level) in [
                    (line.glyphs.start..text_end, run.level),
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
            if !is_ltr {
                reorder(&mut parts, |part| part.level);
            }

            let first = quads.len();
            let mut pen = x;
            let mut bounds: Option<Rect> = None;
            for part in &parts {
                let run = &runs[part.run];
                let strike = self.strike(font, run.face, run.size, smoothing);
                if !strikes.contains(&strike) {
                    strikes.push(strike);
                }
                let part_glyphs = &glyphs[part.glyphs.clone()];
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
            line.quads = first..quads.len();
            line.bounds = bounds.unwrap_or_default();
        }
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
