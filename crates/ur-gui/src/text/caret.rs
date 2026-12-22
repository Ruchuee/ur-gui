//! Where the cursor goes in a line of text, and what is next to it.
//!
//! In text that runs in one direction, a place in the text is one on the screen. Where the direction
//! changes it is two: in "abc אבג", with the Hebrew letters in the order that they are read in from
//! right to left, the place between the space and the first of them is both next to the space and at
//! the right end. So a [`Caret`] also says which character it is next to.
//!
//! Upstream has no text that runs from right to left, and nothing of this.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::layout::{Paragraph, Part};
use super::{Fonts, TextRequest};
use crate::math::F26Dot6;

/// A place in a text for the cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Caret {
    /// In bytes.
    pub at: usize,
    /// It is next to the character before it, and not to the one after it. That makes a difference
    /// where the direction of the text changes.
    pub is_after: bool,
}

impl Caret {
    /// Next to the character that starts there.
    pub fn before(at: usize) -> Self {
        Self {
            at,
            is_after: false,
        }
    }

    /// Next to the character that ends there.
    pub fn after(at: usize) -> Self {
        Self { at, is_after: true }
    }
}

/// What is next to the cursor on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Neighbor {
    /// The whole line runs from left to right, so it is what is next in the text.
    Plain,
    Character {
        /// The part of the text that makes it up.
        text: Range<usize>,
        /// Whether it is one of those that are read from right to left.
        is_rtl: bool,
        /// The text around it that is all read in the same direction.
        around: Range<usize>,
    },
    /// The end of the line, and whether that is where the line starts.
    End { is_start: bool },
}

/// Glyphs that cannot be separated, usually one, and the text they stand for.
#[derive(Clone, Debug)]
struct Cluster {
    text: Range<usize>,
    /// From the left edge of the line.
    x: F26Dot6,
    width: F26Dot6,
    is_rtl: bool,
}

impl Cluster {
    /// Where a distance from the start of the cluster is. It starts at the right if it runs from
    /// there.
    fn at(&self, distance: F26Dot6) -> F26Dot6 {
        if self.is_rtl {
            self.x + self.width - distance
        } else {
            self.x + distance
        }
    }

    fn distance(&self, x: F26Dot6) -> F26Dot6 {
        if self.is_rtl {
            self.x + self.width - x
        } else {
            x - self.x
        }
    }

    /// Where a place inside of it is. The characters of a ligature are taken to be equally wide.
    fn inside(&self, text: &str, at: usize) -> F26Dot6 {
        let count = |range: Range<usize>| text[range].graphemes(true).count() as i32;
        let distance = if at <= self.text.start {
            F26Dot6::ZERO
        } else if at >= self.text.end {
            self.width
        } else {
            let part = count(self.text.start..at);
            let all = count(self.text.clone()).max(1);
            F26Dot6::from_bits(self.width.to_bits() * part / all)
        };
        self.at(distance)
    }
}

impl Paragraph {
    /// Looks at the first line from left to right, until `visit` returns something.
    fn find_cluster<T>(
        &self,
        text: &str,
        parts: &mut Vec<Part>,
        mut visit: impl FnMut(Cluster) -> Option<T>,
    ) -> Option<T> {
        self.visual_parts(0, parts);
        let mut x = F26Dot6::ZERO;
        for part in parts {
            let is_rtl = part.level % 2 == 1;
            let mut rest = part.glyphs.clone();
            while !rest.is_empty() {
                let first = if is_rtl { rest.end - 1 } else { rest.start };
                let start = self.glyphs[first].cluster;
                let is_same = |i: &usize| self.glyphs[*i].cluster == start;
                let glyphs = if is_rtl {
                    let count = rest.clone().rev().take_while(is_same).count();
                    let glyphs = rest.end - count..rest.end;
                    rest.end = glyphs.start;
                    glyphs
                } else {
                    let count = rest.clone().take_while(is_same).count();
                    let glyphs = rest.start..rest.start + count;
                    rest.start = glyphs.end;
                    glyphs
                };
                let next = self.glyphs.get(glyphs.end);
                let end = next.map_or(text.len(), |next| next.cluster as usize);
                let advances = self.glyphs[glyphs].iter().map(|glyph| glyph.advance);
                let width = advances.fold(F26Dot6::ZERO, |width, advance| width + advance);
                let cluster = Cluster {
                    text: start as usize..end,
                    x,
                    width,
                    is_rtl,
                };
                if let Some(found) = visit(cluster) {
                    return Some(found);
                }
                x += width;
            }
        }
        None
    }

    fn caret_x(&self, text: &str, caret: Caret, parts: &mut Vec<Part>) -> F26Dot6 {
        let at = caret.at;
        // Next to the other character is where it goes if there is none on this side.
        let mut other = None;
        let found = self.find_cluster(text, parts, |cluster| {
            let Range { start, end } = cluster.text;
            let is_before = start <= at && at < end;
            let is_after = start < at && at <= end;
            if !is_before && !is_after {
                return None;
            }
            let x = cluster.inside(text, at);
            if is_before && !caret.is_after || is_after && caret.is_after {
                return Some(x);
            }
            other = Some(x);
            None
        });
        let start = if self.is_rtl {
            self.width
        } else {
            F26Dot6::ZERO
        };
        found.or(other).unwrap_or(start)
    }

    fn caret_at(&self, text: &str, x: F26Dot6, parts: &mut Vec<Part>) -> Caret {
        let mut last = None;
        let found = self.find_cluster(text, parts, |cluster| {
            if x < cluster.x + cluster.width {
                return Some(cluster);
            }
            last = Some(cluster);
            None
        });
        let Some(cluster) = found.or(last) else {
            return Caret::default();
        };
        let distance = cluster.distance(x);
        let characters = &text[cluster.text.clone()];
        let count = characters.graphemes(true).count().max(1) as i32;
        for (i, (at, _)) in characters.grapheme_indices(true).enumerate() {
            let middle = cluster.width.to_bits() * (2 * i as i32 + 1) / (2 * count);
            if distance < F26Dot6::from_bits(middle) {
                return Caret {
                    at: cluster.text.start + at,
                    is_after: i > 0,
                };
            }
        }
        Caret::after(cluster.text.end)
    }

    fn neighbor(
        &self,
        text: &str,
        caret: Caret,
        to_right: bool,
        parts: &mut Vec<Part>,
    ) -> Neighbor {
        if self.is_plain() {
            return Neighbor::Plain;
        }
        // All characters as they are on the screen, and those that the cursor can be next to.
        let mut characters: Vec<(Range<usize>, bool)> = Vec::new();
        let (mut before, mut after) = (None, None);
        self.find_cluster(text, parts, |cluster| {
            let first = characters.len();
            let inside = text[cluster.text.clone()].grapheme_indices(true);
            characters.extend(inside.map(|(at, character)| {
                let start = cluster.text.start + at;
                (start..start + character.len(), cluster.is_rtl)
            }));
            if cluster.is_rtl {
                characters[first..].reverse();
            }
            for (i, (character, _)) in characters.iter().enumerate().skip(first) {
                if character.start == caret.at {
                    after = Some(i);
                }
                if character.end == caret.at {
                    before = Some(i);
                }
            }
            None::<()>
        });
        // On which side of a character the cursor is.
        let left_of = |i: usize| i;
        let right_of = |i: usize| i + 1;
        let place_before = before.map(|i| {
            let is_rtl = characters[i].1;
            if is_rtl { left_of(i) } else { right_of(i) }
        });
        let place_after = after.map(|i| {
            let is_rtl = characters[i].1;
            if is_rtl { right_of(i) } else { left_of(i) }
        });
        let place = if caret.is_after {
            place_before.or(place_after)
        } else {
            place_after.or(place_before)
        };
        let next = match place {
            Some(place) if to_right => Some(place),
            Some(place) => place.checked_sub(1),
            None => None,
        };
        match next.and_then(|next| characters.get(next)) {
            Some((text, is_rtl)) => {
                let (text, is_rtl) = (text.clone(), *is_rtl);
                characters.sort_unstable_by_key(|(text, _)| text.start);
                let around = characters
                    .chunk_by(|a, b| a.1 == b.1)
                    .map(|same| same[0].0.start..same[same.len() - 1].0.end)
                    .find(|around| around.contains(&text.start));
                Neighbor::Character {
                    around: around.unwrap_or(text.clone()),
                    text,
                    is_rtl,
                }
            }
            None => Neighbor::End {
                is_start: to_right == self.is_rtl,
            },
        }
    }
}

/// All of these are about text that is a single line. Distances are in logical pixels from its left
/// edge.
impl Fonts {
    fn with_line<T>(
        &mut self,
        request: &TextRequest<'_>,
        f: impl FnOnce(&Paragraph, &mut Vec<Part>) -> T,
    ) -> T {
        let index = self.find_paragraph(request, request.text);
        let mut parts = std::mem::take(&mut self.parts);
        let result = f(&self.cache[index], &mut parts);
        self.parts = parts;
        result
    }

    /// Whether a line starts at the right.
    pub(crate) fn is_rtl(&mut self, request: &TextRequest<'_>) -> bool {
        self.with_line(request, |line, _| line.is_rtl)
    }

    /// Whether all of a line runs from left to right.
    pub(crate) fn is_plain(&mut self, request: &TextRequest<'_>) -> bool {
        self.with_line(request, |line, _| line.is_plain())
    }

    /// Where the cursor is.
    pub(crate) fn caret_x(&mut self, request: &TextRequest<'_>, caret: Caret) -> f32 {
        let text = request.text;
        let x = self.with_line(request, |line, parts| line.caret_x(text, caret, parts));
        x.to_f32() / request.density
    }

    /// The place between two characters that is closest to `x`.
    pub(crate) fn caret_at(&mut self, request: &TextRequest<'_>, x: f32) -> Caret {
        let text = request.text;
        let x = F26Dot6::from_f32(x * request.density);
        self.with_line(request, |line, parts| line.caret_at(text, x, parts))
    }

    /// What the cursor goes over when it goes to the right or to the left.
    pub(crate) fn neighbor(
        &mut self,
        request: &TextRequest<'_>,
        caret: Caret,
        to_right: bool,
    ) -> Neighbor {
        let text = request.text;
        self.with_line(request, |line, parts| {
            line.neighbor(text, caret, to_right, parts)
        })
    }

    /// Where a part of the text is. That can be several places if the direction changes in it.
    pub(crate) fn spans(
        &mut self,
        request: &TextRequest<'_>,
        range: Range<usize>,
        mut add: impl FnMut(f32, f32),
    ) {
        if range.is_empty() {
            return;
        }
        let text = request.text;
        self.with_line(request, |line, parts| {
            let mut add = |span: Option<(F26Dot6, F26Dot6)>| {
                if let Some((from, to)) = span {
                    add(
                        from.to_f32() / request.density,
                        to.to_f32() / request.density,
                    );
                }
            };
            let mut span: Option<(F26Dot6, F26Dot6)> = None;
            line.find_cluster(text, parts, |cluster| {
                let start = range.start.max(cluster.text.start);
                let end = range.end.min(cluster.text.end);
                if start < end {
                    let a = cluster.inside(text, start);
                    let b = cluster.inside(text, end);
                    let (from, to) = (a.min(b), a.max(b));
                    match &mut span {
                        Some(span) if span.1 == from => span.1 = to,
                        _ => add(span.replace((from, to))),
                    }
                }
                None::<()>
            });
            add(span);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::{Run, ShapedGlyph};
    use super::*;

    /// A line whose characters are all 10 wide. Upper case letters stand for ones that are read from
    /// right to left, as is usual in texts about this.
    fn line(text: &str, is_rtl: bool) -> Paragraph {
        let mut line = Paragraph::default();
        for (i, c) in text.char_indices() {
            let level = match (c.is_uppercase(), is_rtl) {
                (true, _) => 1,
                (false, true) => 2,
                (false, false) => 0,
            };
            line.glyphs.push(ShapedGlyph {
                cluster: i as u32,
                id: Some(1),
                advance: F26Dot6::from_int(10),
                offset: [F26Dot6::ZERO; 2],
                is_blank: false,
                can_break: false,
            });
            match line.runs.last_mut().filter(|run| run.level == level) {
                Some(run) => run.glyphs.end += 1,
                None => line.runs.push(Run {
                    glyphs: i..i + 1,
                    face: 0,
                    size: F26Dot6::from_int(10),
                    level,
                }),
            }
        }
        line.reset(is_rtl);
        line.wrap(text, None);
        line
    }

    fn x(text: &str, is_rtl: bool, caret: Caret) -> i32 {
        let line = line(text, is_rtl);
        line.caret_x(text, caret, &mut Vec::new()).round()
    }

    #[test]
    fn a_place_can_be_two_on_the_screen() {
        // On the screen: a b c F E D g h
        let text = "abcDEFgh";
        let xs = |place: fn(usize) -> Caret| {
            (0..=8)
                .map(|at| x(text, false, place(at)))
                .collect::<Vec<_>>()
        };
        assert_eq!(xs(Caret::before), [0, 10, 20, 60, 50, 40, 60, 70, 80]);
        assert_eq!(xs(Caret::after), [0, 10, 20, 30, 50, 40, 30, 70, 80]);
        // On the screen: g h F E D a b c
        let xs = |place: fn(usize) -> Caret| {
            (0..=8)
                .map(|at| x(text, true, place(at)))
                .collect::<Vec<_>>()
        };
        assert_eq!(xs(Caret::before), [50, 60, 70, 50, 40, 30, 0, 10, 20]);
        assert_eq!(xs(Caret::after), [50, 60, 70, 80, 40, 30, 20, 10, 20]);
    }

    #[test]
    fn no_text_has_a_start() {
        assert_eq!(x("", false, Caret::before(0)), 0);
        assert_eq!(x("", true, Caret::before(0)), 0);
    }

    #[test]
    fn a_click_finds_the_place_that_is_shown_there() {
        for is_rtl in [false, true] {
            for text in ["abcDEFgh", "ABCdef", "abc", "ABC"] {
                let line = line(text, is_rtl);
                for x in 0..=text.len() as i32 {
                    let x = F26Dot6::from_int(x * 10);
                    let caret = line.caret_at(text, x, &mut Vec::new());
                    assert_eq!(
                        line.caret_x(text, caret, &mut Vec::new()),
                        x,
                        "{text} {caret:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_arrow_keys_go_through_all_of_the_line() {
        for is_rtl in [false, true] {
            for text in ["abcDEFgh", "ABCdef", "aBcD", "ABC"] {
                let line = line(text, is_rtl);
                let parts = &mut Vec::new();
                for to_right in [true, false] {
                    let step = if to_right { 10 } else { -10 };
                    let width = text.len() as i32 * 10;
                    let mut x = if to_right { 0 } else { width };
                    let mut caret = line.caret_at(text, F26Dot6::from_int(x), parts);
                    for _ in 0..text.len() {
                        let neighbor = line.neighbor(text, caret, to_right, parts);
                        let Neighbor::Character {
                            text: over, is_rtl, ..
                        } = neighbor
                        else {
                            panic!("{text}: nothing next to {caret:?}: {neighbor:?}");
                        };
                        caret = if is_rtl == to_right {
                            Caret::before(over.start)
                        } else {
                            Caret::after(over.end)
                        };
                        x += step;
                        assert_eq!(line.caret_x(text, caret, parts).round(), x, "{text}");
                    }
                    let end = line.neighbor(text, caret, to_right, parts);
                    let is_start = to_right == is_rtl;
                    assert_eq!(end, Neighbor::End { is_start }, "{text}");
                }
            }
        }
        let plain = line("abc", false);
        let next = plain.neighbor("abc", Caret::before(1), true, &mut Vec::new());
        assert_eq!(next, Neighbor::Plain);
    }
}
