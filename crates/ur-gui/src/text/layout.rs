//! Places the glyphs of a text in lines.
//!
//! Ported from `imgui_draw.cpp`: `ImFontCalcTextSizeEx`, `ImFontCalcWordWrapPositionEx` and
//! the part of `ImFont::RenderText` that finds the visible lines. Upstream walks over the
//! characters once to measure, again to wrap and again to draw. Here they become shaped glyphs
//! first, and the rest works on those.

use std::ops::Range;

use super::{FontId, Fonts};
use crate::math::{F26Dot6, Vec2, vec2};

/// A tab is as wide as this many spaces.
const TAB_SIZE: i32 = 4;

/// Text and all that affects where its glyphs go.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextRequest<'t> {
    pub text: &'t str,
    pub font: FontId,
    /// In logical pixels.
    pub size: f32,
    /// Physical pixels per logical pixel.
    pub density: f32,
    /// In logical pixels.
    pub wrap_width: Option<f32>,
}

/// A glyph and the text it stands for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
    /// Where its text begins, in bytes.
    pub cluster: u32,
    pub face: u32,
    /// `None` for something that only takes up space.
    pub id: Option<u32>,
    pub advance: F26Dot6,
}

#[derive(Clone, Debug)]
pub(crate) struct Line {
    /// Counted from the first line of the text.
    pub number: usize,
    /// The part of [`Layout::glyphs`] that is in this line.
    pub glyphs: Range<usize>,
}

/// The distances between lines, in whole physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineMetrics {
    pub ascent: i32,
    pub descent: i32,
    pub height: i32,
}

/// The glyphs of a text in lines. It can be used again, which saves allocating it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    pub glyphs: Vec<ShapedGlyph>,
    /// Only those that were asked for.
    pub lines: Vec<Line>,
    line_count: usize,
    width: F26Dot6,
    metrics: LineMetrics,
    density: f32,
    /// What this is the layout of, if it has all lines.
    made_for: Option<LayoutKey>,
    /// The text that goes with `made_for`.
    text: String,
}

/// All of a [`TextRequest`] apart from the text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LayoutKey {
    font: FontId,
    size: f32,
    density: f32,
    wrap_width: Option<f32>,
}

impl LayoutKey {
    fn new(request: &TextRequest<'_>) -> Self {
        Self {
            font: request.font,
            size: request.size,
            density: request.density,
            wrap_width: request.wrap_width,
        }
    }
}

impl Layout {
    /// The size in logical pixels, rounded up to whole physical ones.
    pub fn size(&self) -> Vec2 {
        let height = self.line_count as i32 * self.metrics.height;
        vec2(self.width.ceil() as f32, height as f32) / self.density
    }

    /// Whether this is the layout of a text, with all lines.
    pub fn is_of(&self, request: &TextRequest<'_>) -> bool {
        self.made_for == Some(LayoutKey::new(request)) && self.text == request.text
    }

    /// Makes the next text get a new layout, even if it is the same one.
    pub fn forget(&mut self) {
        self.made_for = None;
    }

    fn add_line(&mut self, glyphs: Range<usize>, visible: &Range<usize>) {
        let width = self.glyphs[glyphs.clone()]
            .iter()
            .fold(F26Dot6::ZERO, |width, glyph| width + glyph.advance);
        self.width = self.width.max(width);
        let number = self.line_count;
        self.line_count += 1;
        if visible.contains(&number) {
            self.lines.push(Line { number, glyphs });
        }
    }
}

impl Fonts {
    /// Lays out the lines in `visible`. The others are only counted, and none after them are
    /// looked at. If `out` already is the layout of this text, it stays as it is, with all
    /// lines.
    pub(crate) fn layout(
        &mut self,
        request: &TextRequest<'_>,
        visible: Range<usize>,
        out: &mut Layout,
    ) {
        if out.is_of(request) {
            return;
        }
        out.made_for = None;
        let size = self.physical_size(request.font, request.size, request.density);
        out.glyphs.clear();
        out.lines.clear();
        out.line_count = 0;
        out.width = F26Dot6::ZERO;
        out.metrics = self.line_metrics(request.font, size);
        out.density = request.density;

        // A line break at the end does not start another line.
        let text = request.text.strip_suffix('\n').unwrap_or(request.text);
        let mut start = 0;
        for paragraph in text.split('\n') {
            if out.line_count >= visible.end {
                break;
            }
            let first = out.glyphs.len();
            match request.wrap_width {
                None => {
                    if visible.contains(&out.line_count) {
                        self.shape(request.font, size, paragraph, start, &mut out.glyphs);
                    }
                    out.add_line(first..out.glyphs.len(), &visible);
                }
                Some(width) => {
                    self.shape(request.font, size, paragraph, start, &mut out.glyphs);
                    let width = F26Dot6::from_f32(width * request.density);
                    wrap(request.text, first, width, out, &visible);
                    if out.line_count <= visible.start {
                        out.glyphs.truncate(first);
                    }
                }
            }
            start += paragraph.len() + 1;
        }
        if visible == (0..usize::MAX) {
            out.made_for = Some(LayoutKey::new(request));
            out.text.clear();
            out.text.push_str(request.text);
        }
    }

    /// How much of the first line fits into a width: where it ends, in bytes, and how wide it is
    /// in logical pixels.
    pub(crate) fn fit(&mut self, request: &TextRequest<'_>, width: f32) -> (usize, f32) {
        let mut layout = std::mem::take(&mut self.layout);
        self.layout(request, 0..1, &mut layout);
        let max = F26Dot6::from_f32(width * request.density);
        let mut used = F26Dot6::ZERO;
        let line = request.text.find('\n').unwrap_or(request.text.len());
        let mut end = line;
        for glyph in &layout.glyphs {
            if used + glyph.advance > max {
                end = glyph.cluster as usize;
                break;
            }
            used += glyph.advance;
        }
        self.layout = layout;
        (end, used.to_f32() / request.density)
    }

    /// Turns a line of text into glyphs: one for each character, until there is a real shaper.
    /// `start` is where the line begins in the whole text.
    fn shape(
        &mut self,
        font: FontId,
        size: F26Dot6,
        text: &str,
        start: usize,
        out: &mut Vec<ShapedGlyph>,
    ) {
        let round = self.font(font).rounds_advances();
        // Neighboring characters nearly always come from the same face.
        let mut current = None;
        for (i, c) in text.char_indices() {
            let (c, repeat) = match c {
                '\t' => (' ', TAB_SIZE),
                // Nothing to see, and no reason to take up space.
                c if c.is_control() => continue,
                c => (c, 1),
            };
            let Some((face, id)) = self.find_glyph(font, c) else {
                continue;
            };
            let strike = match current {
                Some((strike_face, strike)) if strike_face == face => strike,
                _ => {
                    let strike = self.strike(font, face, size);
                    current = Some((face, strike));
                    strike
                }
            };
            let mut advance = self.strikes[strike].advance(
                id.into(),
                &self.faces[face as usize],
                &mut self.rasterizer,
            );
            if round {
                advance = F26Dot6::from_int(advance.round());
            }
            out.push(ShapedGlyph {
                cluster: (start + i) as u32,
                face,
                id: (repeat == 1).then_some(id),
                advance: F26Dot6::from_bits(advance.to_bits().saturating_mul(repeat)),
            });
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Blank,
    Punctuation,
    Other,
}

fn classify(c: char) -> CharClass {
    match c {
        ' ' | '\t' | '\u{3000}' => CharClass::Blank,
        '.' | ',' | ';' | '!' | '?' | '"' | '\u{3001}' | '\u{3002}' => CharClass::Punctuation,
        _ => CharClass::Other,
    }
}

fn char_at(text: &str, glyph: ShapedGlyph) -> char {
    text[glyph.cluster as usize..].chars().next().unwrap_or(' ')
}

/// Breaks the glyphs from `first` on into lines.
fn wrap(text: &str, first: usize, width: F26Dot6, out: &mut Layout, visible: &Range<usize>) {
    let mut start = first;
    loop {
        let end = start + line_end(text, &out.glyphs[start..], width);
        out.add_line(start..end, visible);
        // The blanks that the line was broken at do not start the next one.
        start = end;
        if start == out.glyphs.len() {
            return;
        }
        while start < out.glyphs.len() && matches!(char_at(text, out.glyphs[start]), ' ' | '\t') {
            start += 1;
        }
        if start == out.glyphs.len() || out.line_count >= visible.end {
            return;
        }
    }
}

/// How many glyphs go into the first line.
///
/// Ported from `ImFontCalcWordWrapPositionEx`. Simple wrapping for languages with spaces.
/// Possible places to break are marked with ^:
///
/// ```text
/// "aaa bbb, ccc,ddd. eee   fff. ggg!"
///     ^    ^    ^   ^   ^__    ^    ^
/// ```
fn line_end(text: &str, glyphs: &[ShapedGlyph], wrap_width: F26Dot6) -> usize {
    let mut line_width = F26Dot6::ZERO;
    let mut blank_width = F26Dot6::ZERO;
    // What comes after the last place to break.
    let mut span_width = F26Dot6::ZERO;
    let mut span_end = 0;
    let mut previous = CharClass::Other;

    for (i, &glyph) in glyphs.iter().enumerate() {
        let c = char_at(text, glyph);
        let class = classify(c);
        if class == CharClass::Blank {
            // End of a span: "A " or ". ".
            if previous != CharClass::Blank {
                span_end = i;
                line_width += span_width;
                span_width = F26Dot6::ZERO;
            }
            blank_width += glyph.advance;
        } else {
            // End of a span: ".X", unless X is a digit.
            if previous == CharClass::Punctuation
                && class != CharClass::Punctuation
                && !c.is_ascii_digit()
            {
                span_end = i;
                line_width += span_width + blank_width;
                span_width = F26Dot6::ZERO;
                blank_width = F26Dot6::ZERO;
            }
            span_width += glyph.advance;
        }

        if span_width + blank_width + line_width > wrap_width {
            if span_width + blank_width > wrap_width {
                // A word that does not fit into a line by itself is cut. At least one glyph
                // goes into each line, however narrow it is.
                return i.max(1);
            }
            return span_end;
        }
        previous = class;
    }
    glyphs.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of text whose characters are all 10 wide.
    fn lines(text: &str, width: i32) -> Vec<&str> {
        let mut layout = Layout {
            glyphs: text
                .char_indices()
                .map(|(i, _)| ShapedGlyph {
                    cluster: i as u32,
                    face: 0,
                    id: Some(1),
                    advance: F26Dot6::from_int(10),
                })
                .collect(),
            ..Layout::default()
        };
        wrap(
            text,
            0,
            F26Dot6::from_int(width),
            &mut layout,
            &(0..usize::MAX),
        );
        let start = |i: usize| {
            layout
                .glyphs
                .get(i)
                .map_or(text.len(), |g| g.cluster as usize)
        };
        layout
            .lines
            .iter()
            .map(|line| &text[start(line.glyphs.start)..start(line.glyphs.end)])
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
    fn breaks_after_punctuation_but_not_in_numbers() {
        assert_eq!(lines("ccc,ddd.", 60), ["ccc,", "ddd."]);
        assert_eq!(lines("a 1,234.5", 80), ["a", "1,234.5"]);
        assert_eq!(lines("what?! no", 60), ["what?!", "no"]);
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
}
