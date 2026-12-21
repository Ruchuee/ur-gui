//! Turns outlines into coverage.

use skrifa::GlyphId;
use skrifa::MetadataProvider;
use skrifa::outline::{
    DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target,
};
use skrifa::prelude::{LocationRef, Size};
use zeno::{Command, Mask, Placement, Scratch, Vector};

use super::font::{Face, HintEngine, Hinting};
use super::table::Table;
use super::{Atlas, AtlasId};
use crate::math::F26Dot6;

/// Positions of a glyph within a pixel that get a rasterization of their own.
pub(super) const SUBPIXEL_BINS: i32 = 4;

/// Larger glyphs than this many physical pixels per em are stretched, which keeps huge text
/// from filling the atlas.
const MAX_SIZE: F26Dot6 = F26Dot6::from_int(512);

/// All that decides what a glyph looks like, except for its position within a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct StrikeKey {
    pub face: u32,
    /// In physical pixels per em.
    pub size: F26Dot6,
    pub hinting: Hinting,
    pub engine: HintEngine,
}

/// A rasterized glyph.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glyph {
    pub id: AtlasId,
    /// The upper-left corner relative to the pixel that the glyph's origin is in.
    pub left: i32,
    pub top: i32,
}

/// The glyphs of one face at one size.
///
/// Ported from `ImFontBaked`, with glyph IDs in the place of characters.
pub(super) struct Strike {
    pub key: StrikeKey,
    pub last_used: u64,
    /// How much larger glyphs are drawn than they are rasterized.
    pub stretch: f32,
    size: Size,
    hinter: Option<HintingInstance>,
    /// By glyph ID.
    advances: Table<F26Dot6>,
    /// By glyph ID times [`SUBPIXEL_BINS`], plus the bin. `None` for glyphs without a shape,
    /// such as spaces.
    glyphs: Table<Option<Glyph>>,
}

impl Strike {
    pub fn new(key: StrikeKey, face: &mut Face) -> Self {
        let size = key.size.min(MAX_SIZE);
        let ppem = Size::new(size.to_f32());
        let options = hinting_options(key, size, face);
        let hinter = options.and_then(|options| {
            let outlines = face.font();
            // Broken instructions are no reason to not show any text.
            HintingInstance::new(
                &outlines.outline_glyphs(),
                ppem,
                LocationRef::default(),
                options,
            )
            .ok()
        });
        Self {
            key,
            last_used: 0,
            stretch: key.size.to_f32() / size.to_f32(),
            size: ppem,
            hinter,
            advances: Table::default(),
            glyphs: Table::default(),
        }
    }

    /// How far a glyph moves the pen, in physical pixels.
    #[inline]
    pub fn advance(&mut self, id: GlyphId, face: &Face, rasterizer: &mut Rasterizer) -> F26Dot6 {
        match self.advances.get(id.to_u32()) {
            Some(advance) => advance,
            None => self.find_advance(id, face, rasterizer),
        }
    }

    #[cold]
    fn find_advance(&mut self, id: GlyphId, face: &Face, rasterizer: &mut Rasterizer) -> F26Dot6 {
        let font = face.font();
        let hinted = match &self.hinter {
            // Horizontal hinting changes how wide glyphs are.
            Some(hinter) if self.key.hinting == Hinting::Full => {
                font.outline_glyphs().get(id).and_then(|outline| {
                    rasterizer.path.0.clear();
                    let metrics = outline.draw(hinter, &mut rasterizer.path).ok()?;
                    metrics.advance_width
                })
            }
            _ => None,
        };
        let advance = hinted
            .or_else(|| {
                font.glyph_metrics(self.size, LocationRef::default())
                    .advance_width(id)
            })
            .unwrap_or(0.0);
        let advance = F26Dot6::from_f32(advance * self.stretch);
        self.advances.insert(id.to_u32(), advance);
        advance
    }

    /// The glyph in one of the [`SUBPIXEL_BINS`], rasterized if it is not in the atlas yet.
    #[inline]
    pub fn glyph(
        &mut self,
        id: GlyphId,
        bin: u32,
        face: &Face,
        rasterizer: &mut Rasterizer,
        atlas: &mut Atlas,
    ) -> Option<Glyph> {
        let index = id.to_u32() * SUBPIXEL_BINS as u32 + bin;
        if let Some(glyph) = self.glyphs.get(index) {
            return glyph;
        }
        let glyph = self.rasterize(id, bin, face, rasterizer, atlas);
        self.glyphs.insert(index, glyph);
        glyph
    }

    #[cold]
    fn rasterize(
        &self,
        id: GlyphId,
        bin: u32,
        face: &Face,
        rasterizer: &mut Rasterizer,
        atlas: &mut Atlas,
    ) -> Option<Glyph> {
        let outline = face.font().outline_glyphs().get(id)?;
        let unhinted = DrawSettings::unhinted(self.size, LocationRef::default());
        let path = &mut rasterizer.path;
        path.0.clear();
        let hinted = self
            .hinter
            .as_ref()
            .is_some_and(|hinter| outline.draw(hinter, path).is_ok());
        if !hinted {
            path.0.clear();
            outline.draw(unhinted, path).ok()?;
        }

        let offset = Vector::new(bin as f32 / SUBPIXEL_BINS as f32, 0.0);
        let Rasterizer {
            path,
            scratch,
            mask,
        } = rasterizer;
        let mut size = [0; 2];
        let mut builder = Mask::with_scratch(&path.0[..], scratch);
        // The first moves the bounds and the second what is drawn into them.
        builder
            .offset(offset)
            .render_offset(offset)
            .inspect(|_, width, height| {
                size = [width, height];
            });
        let [width, height] = size;
        let id = atlas.insert(width, height)?;
        mask.clear();
        mask.resize(width as usize * height as usize, 0);
        let Placement { left, top, .. } = builder.render_into(mask, None);
        atlas.write_rows(id, |row, texels| {
            let start = row as usize * width as usize;
            texels.copy_from_slice(&mask[start..start + width as usize]);
        });
        Some(Glyph { id, left, top })
    }

    /// The space the glyphs take up in the atlas.
    pub fn atlas_area(&self, atlas: &Atlas) -> u64 {
        self.atlas_ids().map(|id| atlas.area(id)).sum()
    }

    pub fn atlas_ids(&self) -> impl Iterator<Item = AtlasId> {
        self.glyphs.values().flatten().map(|glyph| glyph.id)
    }
}

/// Decides who hints and how. `None` leaves the outlines alone.
fn hinting_options(key: StrikeKey, size: F26Dot6, face: &mut Face) -> Option<HintingOptions> {
    let mode = match key.hinting {
        Hinting::None => return None,
        Hinting::Vertical => SmoothMode::Light,
        Hinting::Full => SmoothMode::Normal,
    };
    let use_font = match key.engine {
        HintEngine::Font => true,
        HintEngine::Autohinter => false,
        // Many fonts can only be hinted at whole sizes. Their glyphs would come out in the
        // nearest one, too large or too small for the space they have.
        HintEngine::Auto => {
            face.has_instructions && (face.hints_any_size || size.fract() == F26Dot6::ZERO)
        }
    };
    let engine = if use_font {
        Engine::Interpreter
    } else {
        Engine::Auto(Some(face.glyph_styles()))
    };
    let target = Target::Smooth {
        mode,
        // Fonts take this as permission to make horizontal strokes a fraction of a pixel
        // thick, counting on a filter that this rasterizer does not have.
        symmetric_rendering: false,
        preserve_linear_metrics: key.hinting == Hinting::Vertical,
    };
    Some(HintingOptions { engine, target })
}

/// Memory that rasterizing a glyph needs.
#[derive(Default)]
pub(super) struct Rasterizer {
    path: Path,
    scratch: Scratch,
    mask: Vec<u8>,
}

/// An outline with y pointing down.
#[derive(Default)]
struct Path(Vec<Command>);

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(Vector::new(x, -y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(Vector::new(x, -y)));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0
            .push(Command::QuadTo(Vector::new(cx, -cy), Vector::new(x, -y)));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.push(Command::CurveTo(
            Vector::new(cx0, -cy0),
            Vector::new(cx1, -cy1),
            Vector::new(x, -y),
        ));
    }

    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}
