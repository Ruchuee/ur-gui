//! Fonts, glyphs and the textures they are kept in. The design is described in
//! `docs/text.md`.
//!
//! - [`Fonts`] finds and loads fonts. A [`Font`] describes one: families in order of
//!   preference, and how to rasterize them.
//! - The [`Atlas`] holds rasterized glyphs, and whatever else the application puts there.
//! - [`Painter::text`](crate::draw::Painter::text) draws.
//!
//! Nothing has to be prepared: a glyph is rasterized when it is first drawn, in exactly the
//! size it is needed. Sizes are the em size of a font in logical pixels, as in CSS.
//!
//! Takes the place of "ImFontAtlas" and "ImFont" in `imgui_draw.cpp`.

mod atlas;
mod font;
mod hash;
mod layout;
mod raster;
mod skyline;
mod table;

use std::path::Path;

pub use atlas::{Atlas, AtlasId, AtlasRect};
pub use font::{DEFAULT_FONT_SIZE, Family, Font, FontError, FontId, HintEngine, Hinting};
use layout::Layout;
pub(crate) use layout::TextRequest;

use crate::math::{F26Dot6, Vec2};
use font::{Face, Library};
pub(crate) use hash::FastMap;
use layout::LineMetrics;
use raster::{Rasterizer, SUBPIXEL_BINS, Strike, StrikeKey};
use table::Table;

/// Sizes that have not been used for this many frames may be dropped.
const UNUSED_FRAMES: u64 = 2;

/// Vertical distances of a font at some size, in logical pixels. They are whole numbers of
/// physical pixels, so that all lines look the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    /// From the top of a line down to the baseline.
    pub ascent: f32,
    /// From the baseline down to the lowest letters.
    pub descent: f32,
    /// From one line to the next, at least `ascent + descent`.
    pub line_height: f32,
}

/// A font as the application described it, and what became of it.
struct Slot {
    font: Font,
    /// Which of [`Fonts::faces`] it uses. `None` until that is needed.
    faces: Option<Vec<u32>>,
    /// Where characters that have been used come from.
    glyphs: Table<(u32, u32)>,
}

impl Slot {
    fn new(font: Font) -> Self {
        Self {
            font,
            faces: None,
            glyphs: Table::default(),
        }
    }
}

/// What to draw for a glyph, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlyphImage {
    pub place: AtlasRect,
    pub left: f32,
    /// Relative to the baseline.
    pub top: f32,
    /// How much to enlarge what is in the atlas.
    pub stretch: f32,
}

/// All fonts, and the glyphs of them that are in the [`Atlas`].
pub struct Fonts {
    library: Library,
    slots: Vec<Slot>,
    faces: Vec<Face>,
    strikes: Vec<Strike>,
    strike_index: FastMap<StrikeKey, usize>,
    /// The one asked for last, which is nearly always the next one too.
    last_strike: Option<(StrikeKey, usize)>,
    rasterizer: Rasterizer,
    /// The text laid out last. Text is often measured right before it is drawn.
    pub(crate) layout: Layout,
    frame: u64,
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fonts")
            .field("fonts", &self.slots.len())
            .field("faces", &self.faces.len())
            .field("strikes", &self.strikes.len())
            .finish_non_exhaustive()
    }
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

impl Fonts {
    /// Just [`FontId::DEFAULT`], for the font of the system. It is not loaded before it is
    /// used.
    pub fn new() -> Self {
        Self {
            library: Library::new(),
            slots: vec![Slot::new(Font::new([Family::SystemUi]))],
            faces: Vec::new(),
            strikes: Vec::new(),
            strike_index: FastMap::default(),
            last_strike: None,
            rasterizer: Rasterizer::default(),
            layout: Layout::default(),
            frame: 0,
        }
    }

    /// Makes the fonts in the data of a TrueType or OpenType file available, and returns the
    /// names of their families for use in a [`Font`].
    ///
    /// ```no_run
    /// # use ur_gui::text::{Font, FontError, Fonts};
    /// # fn main() -> Result<(), FontError> {
    /// # let mut fonts = Fonts::new();
    /// let families = fonts.load_file("assets/MyFont.ttf")?;
    /// let font = fonts.add(Font::new(families));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// Data that is part of the program does not get copied: `load(include_bytes!("..."))`.
    pub fn load(
        &mut self,
        data: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Result<Vec<String>, FontError> {
        let families = self.library.load(data)?;
        // Fonts may have been waiting for these.
        self.layout.forget();
        for slot in &mut self.slots {
            slot.faces = None;
            slot.glyphs.clear();
        }
        Ok(families)
    }

    /// Like [`load`](Self::load), for a file.
    pub fn load_file(&mut self, path: impl AsRef<Path>) -> Result<Vec<String>, FontError> {
        self.load(std::fs::read(path)?)
    }

    pub fn add(&mut self, font: Font) -> FontId {
        self.slots.push(Slot::new(font));
        FontId(self.slots.len() as u32 - 1)
    }

    /// Changes a font. Use it with [`FontId::DEFAULT`] to choose the font of the whole user
    /// interface.
    pub fn set(&mut self, id: FontId, font: Font) {
        self.layout.forget();
        self.slots[id.0 as usize] = Slot::new(font);
    }

    /// The description of a font.
    pub fn font(&self, id: FontId) -> &Font {
        &self.slots[id.0 as usize].font
    }

    /// Whether a font has a glyph for a character. Without one, a placeholder is drawn.
    pub fn has_glyph(&mut self, font: FontId, c: char) -> bool {
        self.find_glyph(font, c)
            .is_some_and(|(_, id)| id != skrifa::GlyphId::NOTDEF.to_u32())
    }

    /// The metrics of a font at a size in logical pixels, on a display with `density`
    /// physical pixels per logical one.
    pub fn metrics(&mut self, font: FontId, size: f32, density: f32) -> FontMetrics {
        let size = self.physical_size(font, size, density);
        let metrics = self.line_metrics(font, size);
        FontMetrics {
            ascent: metrics.ascent as f32 / density,
            descent: metrics.descent as f32 / density,
            line_height: metrics.height as f32 / density,
        }
    }

    pub(crate) fn measure(&mut self, request: &TextRequest<'_>) -> Vec2 {
        if self.layout.is_of(request) {
            return self.layout.size();
        }
        let mut layout = std::mem::take(&mut self.layout);
        self.layout(request, 0..usize::MAX, &mut layout);
        let size = layout.size();
        self.layout = layout;
        size
    }

    /// Converts a size to physical pixels per em.
    pub(crate) fn physical_size(&self, font: FontId, size: f32, density: f32) -> F26Dot6 {
        let size = F26Dot6::from_f32(size * density);
        if self.font(font).round_size {
            F26Dot6::from_int(size.round().max(1))
        } else {
            // Not nothing, which nobody could divide by.
            size.max(F26Dot6::from_bits(1))
        }
    }

    /// The faces a font consists of, best first. Empty only if there is no font at all.
    fn resolve(&mut self, font: FontId) -> &[u32] {
        let slot = &mut self.slots[font.0 as usize];
        let faces = slot.faces.take().unwrap_or_else(|| {
            let mut found: Vec<Face> = slot
                .font
                .families
                .iter()
                .flat_map(|family| self.library.find(family))
                .collect();
            if found.is_empty() {
                // Text in the wrong font is better than none.
                found = self.library.find(&Family::SystemUi);
            }
            let mut faces = Vec::new();
            for face in found {
                let known = self.faces.iter().position(|other| other.is_same(&face));
                let index = known.unwrap_or_else(|| {
                    self.faces.push(face);
                    self.faces.len() - 1
                }) as u32;
                if !faces.contains(&index) {
                    faces.push(index);
                }
            }
            faces
        });
        slot.faces.insert(faces)
    }

    pub(crate) fn line_metrics(&mut self, font: FontId, size: F26Dot6) -> LineMetrics {
        // Typical proportions keep a layout intact when there is no font.
        let (ascent, descent, leading) = match self.resolve(font).first() {
            Some(&face) => {
                let face = &self.faces[face as usize];
                (face.ascent, face.descent, face.leading)
            }
            None => (0.95, 0.25, 0.0),
        };
        let [ascent, descent, leading] =
            [ascent, descent, leading].map(|v| (v * size.to_f32()).round() as i32);
        LineMetrics {
            ascent,
            descent,
            height: (ascent + descent + leading).max(1),
        }
    }

    /// The face and the glyph for a character. Falls back to the placeholder of the first
    /// face, and to nothing only if there is no font.
    #[inline]
    fn find_glyph(&mut self, font: FontId, c: char) -> Option<(u32, u32)> {
        match self.slots[font.0 as usize].glyphs.get(c.into()) {
            Some(found) => Some(found),
            None => self.look_for_glyph(font, c),
        }
    }

    #[cold]
    fn look_for_glyph(&mut self, font: FontId, c: char) -> Option<(u32, u32)> {
        let first = *self.resolve(font).first()?;
        let slot = &mut self.slots[font.0 as usize];
        let found = slot
            .faces
            .iter()
            .flatten()
            .find_map(|&face| Some((face, self.faces[face as usize].glyph(c)?.to_u32())))
            .unwrap_or((first, skrifa::GlyphId::NOTDEF.to_u32()));
        slot.glyphs.insert(c.into(), found);
        Some(found)
    }

    /// The glyphs of a face for a font at a physical size. The index stays the same until the
    /// next frame.
    pub(crate) fn strike(&mut self, font: FontId, face: u32, size: F26Dot6) -> usize {
        let font = self.font(font);
        let key = StrikeKey {
            face,
            size,
            hinting: font.hinting,
            engine: font.hint_engine,
        };
        if let Some((last, index)) = self.last_strike
            && last == key
        {
            return index;
        }
        let index = *self.strike_index.entry(key).or_insert_with(|| {
            let face = &mut self.faces[key.face as usize];
            self.strikes.push(Strike::new(key, face));
            self.strikes.len() - 1
        });
        self.strikes[index].last_used = self.frame;
        self.last_strike = Some((key, index));
        index
    }

    /// The glyph to draw with the pen at `x`. `None` if there is nothing to see.
    #[inline]
    pub(crate) fn glyph(
        &mut self,
        strike: usize,
        id: u32,
        x: F26Dot6,
        atlas: &mut Atlas,
    ) -> Option<GlyphImage> {
        const BIN: i32 = 64 / SUBPIXEL_BINS;
        // To the nearest bin.
        let x = x + F26Dot6::from_bits(BIN / 2);
        let bin = x.fract().to_bits() / BIN;
        let strike = &mut self.strikes[strike];
        let face = &self.faces[strike.key.face as usize];
        let glyph = strike.glyph(id.into(), bin as u32, face, &mut self.rasterizer, atlas)?;
        let stretch = strike.stretch;
        Some(GlyphImage {
            place: atlas.rect(glyph.id),
            left: x.floor() as f32 + glyph.left as f32 * stretch,
            top: glyph.top as f32 * stretch,
            stretch,
        })
    }

    /// Starts a frame. If the atlas is filling up, sizes that are no longer in use are
    /// dropped and the rest is packed anew.
    pub(crate) fn begin_frame(&mut self, atlas: &mut Atlas) {
        self.frame += 1;
        // The next use has to be noted as one of this frame.
        self.last_strike = None;
        if !atlas.is_tight() {
            return;
        }
        let oldest = self.frame.saturating_sub(UNUSED_FRAMES);
        let is_unused = |strike: &Strike| strike.last_used <= oldest;
        let unused = self.strikes.iter().filter(|s| is_unused(s));
        if !atlas.would_shrink(unused.map(|s| s.atlas_area(atlas)).sum()) {
            return;
        }
        self.strikes.retain(|strike| {
            let keep = !is_unused(strike);
            if !keep {
                strike.atlas_ids().for_each(|id| atlas.remove(id));
            }
            keep
        });
        self.strike_index.clear();
        self.strike_index
            .extend(self.strikes.iter().enumerate().map(|(i, s)| (s.key, i)));
        atlas.repack();
    }
}
