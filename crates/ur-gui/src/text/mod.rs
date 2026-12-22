//! Fonts, glyphs and the textures they are kept in. The design is described in
//! `docs/text.md`.
//!
//! - [`Fonts`] finds and loads fonts. A [`Font`] describes one: families in order of
//!   preference, their style, and how to rasterize them.
//! - The [`Atlas`] holds rasterized glyphs, and whatever else the application puts there.
//! - [`Painter::text`](crate::draw::Painter::text) draws.
//!
//! Nothing has to be prepared: a glyph is rasterized when it is first drawn, in exactly the
//! size it is needed. Sizes are the em size of a font in logical pixels, as in CSS.
//!
//! Text goes through these steps, and the result is kept for as long as the text is shown:
//!
//! 1. `itemize` splits it into parts with one font, script and direction each.
//! 2. `shape` turns these into glyphs.
//! 3. `layout` breaks lines and puts the glyphs in order.
//! 4. `raster` draws glyphs that are not in the atlas yet.
//!
//! Takes the place of "ImFontAtlas" and "ImFont" in `imgui_draw.cpp`.

mod atlas;
mod bitmap;
mod cache;
mod caret;
mod color;
mod describe;
mod face;
mod font;
mod hash;
mod itemize;
mod layout;
mod library;
mod raster;
mod shape;
mod skyline;
mod table;

use std::path::Path;

pub use atlas::{Atlas, AtlasId, AtlasRect};
pub(crate) use caret::{Caret, Neighbor};
pub(crate) use describe::describe_glyph;
pub(crate) use font::TextStyle;
pub use font::{
    Antialiasing, DEFAULT_FONT_SIZE, Family, Font, FontEntry, FontError, FontId, HintEngine,
    Hinting, Weight,
};
pub(crate) use hash::{FastHasher, FastMap};
pub(crate) use layout::{GlyphQuad, TextRequest};

use crate::math::F26Dot6;
use cache::ParagraphCache;
use face::Face;
use itemize::{Cjk, Stack};
use layout::{LineMetrics, Part};
use library::Library;
pub(crate) use raster::Smoothing;
use raster::{MAX_SIZE, Rasterizer, Strike, StrikeKey};
use shape::Shaper;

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
    /// The faces for each style that has been used.
    stacks: Vec<Stack>,
}

impl Slot {
    fn new(font: Font) -> Self {
        Self {
            font,
            stacks: Vec::new(),
        }
    }
}

/// What to draw for a glyph, in physical pixels.
#[derive(Clone, Copy, Debug)]
struct GlyphImage {
    pub place: AtlasRect,
    pub left: f32,
    /// Relative to the baseline.
    pub top: f32,
    /// How much to enlarge what is in the atlas.
    pub stretch: f32,
    /// It has colors of its own.
    pub is_color: bool,
}

/// All fonts, and the glyphs of them that are in the [`Atlas`].
pub struct Fonts {
    library: Library,
    slots: Vec<Slot>,
    faces: Vec<Face>,
    /// By face and optical size, the faces with the shapes for that.
    optical_faces: FastMap<(u32, u32), u32>,
    /// The language of the user, once somebody has asked.
    language: Option<Option<String>>,
    strikes: Vec<Strike>,
    strike_index: FastMap<StrikeKey, usize>,
    /// The one asked for last, which is nearly always the next one too.
    last_strike: Option<(StrikeKey, usize)>,
    rasterizer: Rasterizer,
    /// How the last text was drawn.
    last_smoothing: Smoothing,
    /// What was asked for last, which is nearly always the font of the whole user interface.
    last_metrics: Option<((FontId, f32, f32), LineMetrics)>,
    shaper: Shaper,
    cache: ParagraphCache,
    /// For putting text in order without allocating.
    parts: Vec<Part>,
    /// Changes when glyphs move in the atlas or are dropped from it.
    epoch: u64,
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
            optical_faces: FastMap::default(),
            language: None,
            strikes: Vec::new(),
            strike_index: FastMap::default(),
            last_strike: None,
            rasterizer: Rasterizer::default(),
            last_smoothing: Smoothing::default(),
            last_metrics: None,
            shaper: Shaper::default(),
            cache: ParagraphCache::default(),
            parts: Vec::new(),
            epoch: 0,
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
        self.look_again();
        Ok(families)
    }

    /// Finds the faces of all fonts anew when they are needed next.
    fn look_again(&mut self) {
        self.cache.clear();
        self.last_metrics = None;
        for slot in &mut self.slots {
            slot.stacks.clear();
        }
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
        self.cache.clear();
        self.last_metrics = None;
        self.slots[id.0 as usize] = Slot::new(font);
    }

    /// Whether the fonts that are installed may be used, which is so to begin with. Without them,
    /// text looks the same on all computers, and characters that the fonts of the application do
    /// not have are replaced by a placeholder.
    pub fn use_system_fonts(&mut self, allow: bool) {
        self.library.use_system_fonts = allow;
        self.look_again();
    }

    /// Tells which language text is in, for example `"ja"` or `"zh-TW"`. Unless this is called, it
    /// is the language of the system.
    ///
    /// It decides between the forms that a character has in different languages. That matters
    /// most for Chinese characters, which are also used in Japanese and Korean.
    pub fn set_language(&mut self, language: &str) {
        self.language = Some(Some(language.to_owned()).filter(|language| !language.is_empty()));
        self.look_again();
    }

    fn language(&self) -> Option<&str> {
        self.language.as_ref()?.as_deref()
    }

    /// The description of a font.
    pub fn font(&self, id: FontId) -> &Font {
        &self.slots[id.0 as usize].font
    }

    /// Whether there is a glyph for a character in a font, or in one that takes its place.
    /// Without one, a placeholder is drawn.
    pub fn has_glyph(&mut self, font: FontId, c: char) -> bool {
        self.find_language();
        let stack = self.stack(font, TextStyle::default());
        let script = itemize::script_of(c);
        self.find_candidate(font, stack, c, script, Cjk::default())
            .is_some()
    }

    /// The metrics of a font at a size in logical pixels, on a display with `density`
    /// physical pixels per logical one.
    pub fn metrics(&mut self, font: FontId, size: f32, density: f32) -> FontMetrics {
        let metrics = self.line_metrics(font, size, density);
        FontMetrics {
            ascent: metrics.ascent as f32 / density,
            descent: metrics.descent as f32 / density,
            line_height: metrics.height as f32 / density,
        }
    }

    /// Converts a size to physical pixels per em.
    fn physical_size(&self, font: FontId, size: f32, density: f32) -> F26Dot6 {
        let size = F26Dot6::from_f32(size * density);
        if self.font(font).round_size {
            F26Dot6::from_int(size.round().max(1))
        } else {
            // Not nothing, which nobody could divide by.
            size.max(F26Dot6::from_bits(1))
        }
    }

    /// The distances between lines. They are the same for all styles and languages, so that lines
    /// do not move apart when something in them is bold.
    #[inline]
    pub(crate) fn line_metrics(&mut self, font: FontId, size: f32, density: f32) -> LineMetrics {
        let key = (font, size, density);
        match self.last_metrics {
            Some((last, metrics)) if last == key => metrics,
            _ => {
                let metrics = self.find_line_metrics(font, size, density);
                self.last_metrics = Some((key, metrics));
                metrics
            }
        }
    }

    fn find_line_metrics(&mut self, font: FontId, size: f32, density: f32) -> LineMetrics {
        let size = self.physical_size(font, size, density);
        let stack = self.stack(font, TextStyle::default());
        // Typical proportions keep a layout intact when there is no font.
        let first = self.slots[font.0 as usize].stacks[stack].candidates.first();
        let (ascent, descent, leading) = match first {
            Some(candidate) => {
                let face = &self.faces[candidate.face as usize];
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

    /// Asks the system for the language of the user, if nobody has said what it is.
    fn find_language(&mut self) {
        self.language.get_or_insert_with(sys_locale::get_locale);
    }

    /// What it comes down to for a font, if this is asked for around it. `has_stripes` tells
    /// whether anything is known about the color stripes of the pixels.
    pub(crate) fn smoothing(
        &self,
        font: FontId,
        antialiasing: Antialiasing,
        has_stripes: bool,
    ) -> Smoothing {
        match self.font(font).antialiasing.min(antialiasing) {
            Antialiasing::None => Smoothing::None,
            Antialiasing::Auto if has_stripes => Smoothing::Lcd,
            _ => Smoothing::Greyscale,
        }
    }

    /// The glyphs of a face for a font at a physical size. The index stays the same until the
    /// next frame.
    fn strike(
        &mut self,
        font: FontId,
        face: u32,
        size: F26Dot6,
        mut smoothing: Smoothing,
    ) -> usize {
        if smoothing == Smoothing::Lcd && size > MAX_SIZE {
            // Stripes that are stretched are as wide as pixels.
            smoothing = Smoothing::Greyscale;
        }
        let font = self.font(font);
        let key = StrikeKey {
            face,
            size,
            hinting: font.hinting,
            engine: font.hint_engine,
            is_sharp: font.antialiasing == Antialiasing::None,
            smoothing,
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
    fn glyph(
        &mut self,
        strike: usize,
        id: u32,
        x: F26Dot6,
        atlas: &mut Atlas,
    ) -> Option<GlyphImage> {
        let strike = &mut self.strikes[strike];
        let bins = strike.key.smoothing.bins();
        // To the nearest bin.
        let x = x + F26Dot6::from_bits(32 / bins);
        let bin = x.fract().to_bits() * bins / 64;
        let face = &self.faces[strike.key.face as usize];
        let glyph = strike.glyph(id.into(), bin as u32, face, &mut self.rasterizer, atlas)?;
        let stretch = strike.stretch;
        Some(GlyphImage {
            place: atlas.rect(glyph.id),
            left: x.floor() as f32 + glyph.left as f32 * stretch,
            top: glyph.top as f32 * stretch,
            stretch,
            is_color: glyph.is_color,
        })
    }

    /// Starts a frame. If the atlas is filling up, sizes that are no longer in use are
    /// dropped and the rest is packed anew.
    pub(crate) fn begin_frame(&mut self, atlas: &mut Atlas) {
        self.frame += 1;
        // The next use has to be noted as one of this frame.
        self.last_strike = None;
        self.cache.begin_frame(self.frame);
        if !atlas.is_tight() {
            return;
        }
        self.mark_strikes();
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
        self.epoch += 1;
    }
}
