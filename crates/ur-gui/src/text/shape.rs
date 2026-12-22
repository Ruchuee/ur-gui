//! Turns text into glyphs with the shaper, and applies the options of a font to them.

use harfrust::{BufferFlags, Direction, Feature, Language, Script, Tag};

use super::itemize::{Cjk, Item};
use super::layout::{Run, ShapedGlyph};
use super::{FontId, Fonts, TextRequest};
use crate::math::F26Dot6;

/// A tab is as wide as this many spaces.
const TAB_SIZE: i32 = 4;

/// Memory that shaping needs.
#[derive(Default)]
pub(super) struct Shaper {
    buffer: harfrust::Buffer,
    items: Vec<Item>,
    features: Vec<Feature>,
}

/// Characters that a line does not need to have room for at its end.
fn is_blank(text: &str, cluster: u32) -> bool {
    let c = text[cluster as usize..].chars().next();
    matches!(
        c,
        Some(
            ' '
            | '\t'
            | '\u{1680}'
            | '\u{2000}'..='\u{2006}'
            | '\u{2008}'..='\u{200a}'
            | '\u{205f}'
            | '\u{3000}',
        )
    )
}

impl Fonts {
    /// Shapes a paragraph. The glyphs are in the order of the text, whatever its direction.
    /// Returns whether it runs from right to left as a whole.
    pub(super) fn shape(
        &mut self,
        request: &TextRequest<'_>,
        text: &str,
        glyphs: &mut Vec<ShapedGlyph>,
        runs: &mut Vec<Run>,
    ) -> bool {
        glyphs.clear();
        runs.clear();
        self.find_language();
        let font = request.font;
        let size = self.physical_size(font, request.size, request.density);
        let stack = self.stack(font, request.style);
        let mut shaper = std::mem::take(&mut self.shaper);
        let is_rtl = self.itemize(font, stack, text, request.is_rtl, &mut shaper.items);
        let Shaper {
            buffer,
            items,
            features,
        } = &mut shaper;
        for item in items.iter() {
            let candidates = &self.slots[font.0 as usize].stacks[stack].candidates;
            // There may be no font at all.
            let Some(&candidate) = candidates.get(item.candidate as usize) else {
                continue;
            };
            let entry = candidate.entry;
            let scale = entry.map_or(1.0, |i| self.font(font).entries[i].scale);
            let size = if scale == 1.0 {
                size
            } else {
                F26Dot6::from_f32(size.to_f32() * scale).max(F26Dot6::from_bits(1))
            };
            let face = self.at_optical_size(candidate.face, request.size * scale);
            let first = glyphs.len();
            if item.is_tab {
                let space = self.faces[face as usize].space_advance(size);
                glyphs.push(ShapedGlyph {
                    cluster: item.range.start as u32,
                    id: None,
                    advance: F26Dot6::from_bits(space.to_bits().saturating_mul(TAB_SIZE)),
                    offset: [F26Dot6::ZERO; 2],
                    is_blank: true,
                    can_break: false,
                });
            } else {
                self.shape_item(
                    font, text, item, entry, face, size, buffer, features, glyphs,
                );
            }
            self.adjust(font, entry, face, size, &mut glyphs[first..]);
            for glyph in &mut glyphs[first..] {
                glyph.is_blank = is_blank(text, glyph.cluster);
            }
            runs.push(Run {
                glyphs: first..glyphs.len(),
                face,
                size,
                level: item.level,
            });
        }
        self.shaper = shaper;
        is_rtl
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "parts of `self` that are borrowed"
    )]
    fn shape_item(
        &mut self,
        font: FontId,
        text: &str,
        item: &Item,
        entry: Option<usize>,
        face: u32,
        size: F26Dot6,
        buffer: &mut harfrust::Buffer,
        features: &mut Vec<Feature>,
        glyphs: &mut Vec<ShapedGlyph>,
    ) {
        let options = self.font(font);
        features.clear();
        if entry.is_some_and(|i| options.entries[i].letter_spacing != 0.0) {
            // Letters that are apart cannot be joined.
            features.extend([b"liga", b"clig"].map(|tag| Feature::new(Tag::new(tag), 0, ..)));
        }
        let chosen = options.features.iter();
        features.extend(chosen.map(|(tag, value)| Feature::new(Tag::new(tag), *value, ..)));

        let mut flags = BufferFlags::empty();
        flags.set(BufferFlags::BEGINNING_OF_TEXT, item.range.start == 0);
        flags.set(BufferFlags::END_OF_TEXT, item.range.end == text.len());
        buffer.clear();
        buffer.set_flags(flags);
        // Letters join also if another font follows.
        buffer.set_pre_context(&text[..item.range.start]);
        buffer.set_post_context(&text[item.range.end..]);
        for (i, c) in text[item.range.clone()].char_indices() {
            // Nothing to see, and no reason to take up space.
            if !c.is_control() {
                buffer.push(c.into(), (item.range.start + i) as u32);
            }
        }
        let is_rtl = item.level % 2 == 1;
        let direction = if is_rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        let script = item.script.unwrap_or(Script::LATIN);
        let language = match item.cjk {
            Cjk::Chosen => self.language(),
            cjk if script == Script::HAN => Some(self.cjk_language(cjk)),
            _ => self.language(),
        };
        let language = language.and_then(Language::new);
        let face = &mut self.faces[face as usize];
        face.shape(size, direction, script, language.as_ref(), features, buffer);

        let first = glyphs.len();
        let infos = buffer.glyph_infos().iter().zip(buffer.glyph_positions());
        glyphs.extend(infos.map(|(info, position)| ShapedGlyph {
            cluster: info.cluster,
            id: Some(info.glyph_id),
            advance: F26Dot6::from_bits(position.x_advance),
            // Up is positive for the shaper.
            offset: [position.x_offset, position.y_offset.saturating_neg()].map(F26Dot6::from_bits),
            is_blank: false,
            can_break: false,
        }));
        if is_rtl {
            glyphs[first..].reverse();
        }
    }

    /// Applies hinted widths and what the font asks for beyond that.
    fn adjust(
        &mut self,
        font: FontId,
        entry: Option<usize>,
        face: u32,
        size: F26Dot6,
        glyphs: &mut [ShapedGlyph],
    ) {
        let options = &self.slots[font.0 as usize].font;
        let is_full = options.hinting == super::Hinting::Full;
        let rounds = options.rounds_advances();
        let entry = entry.map(|entry| &options.entries[entry]);
        let em = |factor: f32| F26Dot6::from_f32(size.to_f32() * factor);
        let extra = self.faces[face as usize].extra_advance(size.to_f32());
        let [offset_x, offset_y] = entry.map_or([0.0; 2], |e| [e.offset.x, e.offset.y]);
        let [min, max] = entry.map_or([0.0, f32::INFINITY], |e| e.advance);
        let is_clamped = min > 0.0 || max.is_finite();
        let spacing = em(entry.map_or(0.0, |e| e.letter_spacing));
        let offset = [em(offset_x), em(offset_y)];

        // Horizontal hinting changes how wide glyphs are. How they are smoothed does not matter for
        // that, so take the one that they are probably drawn with.
        let smoothing = self.last_smoothing;
        let strike = is_full.then(|| self.strike(font, face, size, smoothing));
        for i in 0..glyphs.len() {
            let next = glyphs.get(i + 1).map(|glyph| glyph.cluster);
            let glyph = &mut glyphs[i];
            for (value, by) in glyph.offset.iter_mut().zip(offset) {
                *value += by;
            }
            // Marks on top of a letter do not move the pen, and should not begin to.
            if glyph.advance != F26Dot6::ZERO {
                if let (Some(strike), Some(id)) = (strike, glyph.id) {
                    let face = &self.faces[face as usize];
                    let hinted =
                        self.strikes[strike].hinted_advance(id.into(), face, &mut self.rasterizer);
                    if let Some(hinted) = hinted {
                        glyph.advance += hinted - face.shaper_advance(id, size);
                    }
                }
                glyph.advance += extra;
                if is_clamped {
                    let advance = glyph.advance.to_f32();
                    let clamped = em(min).to_f32().max(advance.min(max * size.to_f32()));
                    glyph.offset[0] += F26Dot6::from_f32((clamped - advance) * 0.5);
                    glyph.advance = F26Dot6::from_f32(clamped);
                }
            }
            if next != Some(glyph.cluster) {
                glyph.advance += spacing;
            }
            if rounds {
                glyph.advance = F26Dot6::from_int(glyph.advance.round());
                glyph.offset[0] = F26Dot6::from_int(glyph.offset[0].round());
            }
        }
    }

    /// The face to use for text of a size in logical pixels. Some fonts have different shapes for
    /// small and large text.
    fn at_optical_size(&mut self, face: u32, size: f32) -> u32 {
        let Some(optical_size) = self.faces[face as usize].optical_size(size) else {
            return face;
        };
        let key = (face, optical_size as u32);
        if let Some(&found) = self.optical_faces.get(&key) {
            return found;
        }
        let other = self.faces[face as usize].at_optical_size(optical_size);
        let found = other.map_or(face, |other| super::itemize::intern(&mut self.faces, other));
        self.optical_faces.insert(key, found);
        found
    }
}
