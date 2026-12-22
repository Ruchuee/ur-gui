//! What the debug window shows of fonts, and of a text.
//!
//! Ported from `DebugNodeFont` and `DebugTextEncoding` in `imgui.cpp`.

use skrifa::MetadataProvider;
use skrifa::string::StringId;

use super::face::Face;
use super::{Fonts, TextRequest};
use crate::debug::{Entry, shown_rect};
use crate::math::{F26Dot6, Rect, Vec2};
use crate::texture::TextureId;

/// What became of a part of a text.
#[derive(Clone, Debug)]
pub(crate) struct DescribedGlyph {
    /// The part of the text, in bytes.
    pub text: std::ops::Range<usize>,
    /// The number of the glyph in its font. `None` for something that only takes up space.
    pub id: Option<u32>,
    pub face: String,
    /// In physical pixels.
    pub advance: f32,
    pub is_rtl: bool,
}

/// A glyph as it is in the atlas.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StoredGlyph {
    pub id: u32,
    pub texture: TextureId,
    /// In texels.
    pub rect: Rect,
}

impl Face {
    fn name(&self) -> String {
        let font = self.font();
        let full = font.localized_strings(StringId::FULL_NAME);
        let family = font.localized_strings(StringId::FAMILY_NAME);
        let name = full.english_or_first().or(family.english_or_first());
        name.map_or_else(|| "without a name".into(), |name| name.to_string())
    }
}

impl Fonts {
    /// The fonts, and what they are made of.
    pub(crate) fn describe(&self) -> Vec<Entry> {
        let fonts = self.slots.iter().enumerate().map(|(i, slot)| {
            let font = &slot.font;
            let families: Vec<_> = font
                .entries
                .iter()
                .map(|entry| format!("{:?}", entry.family))
                .collect();
            let mut entry = Entry::new(format!("Font {i}: {}", families.join(", ")));
            entry.line(format!(
                "Hinting: {:?} by {:?}, smoothed: {:?}, whole sizes: {}, whole advances: {}",
                font.hinting,
                font.hint_engine,
                font.antialiasing,
                font.round_size,
                font.rounds_advances()
            ));
            for stack in &slot.stacks {
                let faces = stack.candidates.iter().map(|candidate| {
                    let origin = match candidate.entry {
                        Some(_) => "",
                        None => ", takes the place of others",
                    };
                    let face = &self.faces[candidate.face as usize];
                    Entry::new(format!("{}{origin}", face.name()))
                });
                let style = match (stack.style.weight, stack.style.italic) {
                    (None, None) => "Normal".to_owned(),
                    (weight, italic) => {
                        let weight = weight.map_or(400, |weight| weight.get());
                        let slant = if italic == Some(true) { ", italic" } else { "" };
                        format!("Weight {weight}{slant}")
                    }
                };
                entry.group(&style, faces);
            }
            entry
        });
        let mut all = Entry::default();
        all.group("Fonts", fonts);
        let sizes = self.strikes.iter().map(|strike| {
            let key = strike.key;
            Entry::new(format!(
                "{} at {:.2} px, {} glyphs, {:?}, {:?}",
                self.faces[key.face as usize].name(),
                key.size.to_f32(),
                strike.atlas_ids().count(),
                key.hinting,
                key.smoothing
            ))
            .dimmed(strike.last_used + 1 < self.frame)
        });
        all.group("Sizes in the atlas", sizes);
        let (used, kept) = self.cache.counts(self.frame);
        all.line(format!(
            "{used} texts in the last frame, {kept} remembered, {} shaped anew",
            self.cache.shaped_previous
        ));
        all.into_children()
    }

    /// How many sizes there are in the atlas.
    pub(crate) fn size_count(&self) -> usize {
        self.strikes.len()
    }

    /// All glyphs of a size that are in the atlas.
    pub(crate) fn stored_glyphs(
        &self,
        size: usize,
        atlas: &super::Atlas,
    ) -> (String, Vec<StoredGlyph>) {
        let Some(strike) = self.strikes.get(size) else {
            return (String::new(), Vec::new());
        };
        let name = format!(
            "{} at {:.2} px",
            self.faces[strike.key.face as usize].name(),
            strike.key.size.to_f32()
        );
        let glyphs = strike.stored().map(|(id, cell)| {
            let place = atlas.rect(cell);
            let rect = place.rect;
            StoredGlyph {
                id,
                texture: place.texture,
                rect: Rect::from_min_size(
                    [rect.x as f32, rect.y as f32],
                    Vec2::new(rect.width as f32, rect.height as f32),
                ),
            }
        });
        (name, glyphs.collect())
    }

    /// The glyphs of a text, in its order.
    pub(crate) fn describe_text(&mut self, request: &TextRequest<'_>) -> Vec<DescribedGlyph> {
        let text = request.text;
        let index = self.find_paragraph(request, text);
        let paragraph = &self.cache[index];
        let mut described = Vec::new();
        for run in &paragraph.runs {
            let face = self.faces[run.face as usize].name();
            for i in run.glyphs.clone() {
                let glyph = &paragraph.glyphs[i];
                let start = glyph.cluster as usize;
                let mut later = paragraph.glyphs[i..].iter();
                let next = later.find(|other| other.cluster != glyph.cluster);
                let end = next.map_or(text.len(), |next| next.cluster as usize);
                described.push(DescribedGlyph {
                    text: start..end,
                    id: glyph.id,
                    face: face.clone(),
                    advance: F26Dot6::to_f32(glyph.advance),
                    is_rtl: run.level % 2 == 1,
                });
            }
        }
        described
    }

    /// The names of all faces that were needed so far.
    pub(crate) fn face_names(&self) -> Vec<String> {
        self.faces.iter().map(Face::name).collect()
    }
}

impl super::Atlas {
    /// The textures, and how full they are.
    pub(crate) fn describe(&self) -> Vec<Entry> {
        (0..self.page_count())
            .map(|i| {
                let page = self.page(i);
                let [width, height] = page.size();
                let area = f64::from(width) * f64::from(height);
                Entry::new(format!(
                    "{:?}, {width} x {height}, {:?}, {:?}, {:.0}% in use",
                    page.id(),
                    page.kind(),
                    page.format(),
                    self.page_area(i) as f64 / area * 100.0
                ))
            })
            .collect()
    }
}

/// What was looked at, for the title of a glyph.
pub(crate) fn describe_glyph(glyph: &StoredGlyph) -> String {
    format!("Glyph {}\n{}", glyph.id, shown_rect(glyph.rect))
}
