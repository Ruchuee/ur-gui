//! One font of a file, at one place on its axes, ready to be used.

use fontique::Blob;
use harfrust::{
    Direction, Feature, Language, Script, ShapePlan, ShapePlanKey, ShaperFont, unicode,
};
use skrifa::bitmap::BitmapFormat;
use skrifa::charmap::MappingIndex;
use skrifa::instance::Location;
use skrifa::outline::{DrawSettings, GlyphStyles, OutlinePen};
use skrifa::prelude::{FontRef, LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::{GlyphId, MetadataProvider, Tag};

use super::library::Found;
use crate::math::F26Dot6;

/// The axis for how large a font will be on screen.
const OPTICAL_SIZE: [u8; 4] = *b"opsz";

/// What tells one face from another.
#[derive(Clone, Debug, PartialEq)]
struct Identity {
    data: u64,
    index: u32,
    variations: Vec<([u8; 4], f32)>,
    embolden: bool,
    skew: f32,
}

pub(super) struct Face {
    data: Blob<u8>,
    identity: Identity,
    /// The same font as the shaper sees it.
    shaper_font: harfrust::Font,
    location: Location,
    charmap: MappingIndex,
    /// Distances from the baseline and the gap between lines, relative to the font size and
    /// all positive.
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    /// Whether the font's own instructions are good enough to be preferred.
    pub has_instructions: bool,
    /// Whether those instructions work at sizes that are not whole numbers.
    pub hints_any_size: bool,
    /// All characters have the same width.
    is_monospace: bool,
    /// Some glyphs are paintings or images. Those may have no outline.
    has_images: bool,
    /// The range of sizes that the font has different shapes for.
    optical_sizes: Option<[f32; 2]>,
    /// What the automatic hinter needs to know about each glyph. It takes a while to find
    /// out, so it is kept.
    styles: Option<GlyphStyles>,
    /// How to shape each script that has been used.
    plans: Vec<ShapePlan>,
}

impl Face {
    /// `None` if the data cannot be used. `axes` go before what has been found.
    pub fn new(found: Found, axes: &[([u8; 4], f32)]) -> Option<Self> {
        let Found {
            data,
            index,
            mut variations,
            embolden,
            skew,
        } = found;
        variations.retain(|(tag, _)| !axes.iter().any(|(other, _)| other == tag));
        variations.extend_from_slice(axes);
        Self::with_identity(
            data.clone(),
            Identity {
                data: data.id(),
                index,
                variations,
                embolden,
                skew,
            },
        )
    }

    fn with_identity(data: Blob<u8>, mut identity: Identity) -> Option<Self> {
        let font = FontRef::from_index(data.data(), identity.index).ok()?;
        if font.head().ok()?.units_per_em() == 0 {
            return None;
        }
        // Those it does not have make no difference.
        let axes = font.axes();
        identity
            .variations
            .retain(|(tag, _)| axes.get_by_tag(Tag::new(tag)).is_some());
        let settings = identity.variations.iter();
        let location = axes.location(settings.map(|(tag, value)| (Tag::new(tag), *value)));
        let optical_sizes = axes
            .get_by_tag(Tag::new(&OPTICAL_SIZE))
            .map(|axis| [axis.min_value(), axis.max_value()]);

        let (source, _) = data.clone().into_raw_parts();
        let shaper_font =
            harfrust::Font::new(harfrust::font::Blob::Shared(source), identity.index)?;
        let shaper_font = shaper_font
            .instance_builder()
            .normalized_coords(location.coords().iter().copied())
            .build();

        let metrics = font.metrics(Size::new(1.0), &location);
        let outlines = font.outline_glyphs();
        let has_table = |tag: &[u8; 4]| font.table_data(Tag::new(tag)).is_some();
        Some(Self {
            shaper_font,
            charmap: MappingIndex::new(&font),
            ascent: metrics.ascent,
            descent: -metrics.descent,
            leading: metrics.leading.max(0.0),
            has_instructions: outlines.prefer_interpreter(),
            hints_any_size: outlines.fractional_size_hinting(),
            is_monospace: metrics.is_monospace,
            has_images: [b"COLR", b"sbix", b"CBDT", b"EBDT", b"SVG "]
                .into_iter()
                .any(has_table),
            optical_sizes,
            styles: None,
            plans: Vec::new(),
            location,
            data,
            identity,
        })
    }

    pub fn is_same(&self, other: &Self) -> bool {
        self.identity == other.identity
    }

    /// The value for the optical size axis at a size in logical pixels, if there is one and
    /// nobody has set it. Whole numbers, because each is a face of its own.
    pub fn optical_size(&self, size: f32) -> Option<f32> {
        let [min, max] = self.optical_sizes?;
        let variations = &self.identity.variations;
        if variations.iter().any(|(tag, _)| *tag == OPTICAL_SIZE) {
            return None;
        }
        Some(size.round().clamp(min, max))
    }

    /// The same face for another optical size.
    pub fn at_optical_size(&self, size: f32) -> Option<Self> {
        let mut identity = self.identity.clone();
        identity.variations.push((OPTICAL_SIZE, size));
        Self::with_identity(self.data.clone(), identity)
    }

    pub fn font(&self) -> FontRef<'_> {
        // It has been parsed successfully before.
        FontRef::from_index(self.data.data(), self.identity.index).expect("the font data is valid")
    }

    pub fn location(&self) -> LocationRef<'_> {
        (&self.location).into()
    }

    fn glyph(&self, c: char) -> Option<GlyphId> {
        self.charmap
            .charmap(&self.font())
            .map(c)
            .filter(|&id| id != GlyphId::NOTDEF)
            .filter(|&id| {
                // Paintings in SVG cannot be drawn.
                !self.has_images || c.is_whitespace() || self.has_outline(id) || self.has_image(id)
            })
    }

    /// Whether glyphs may look different from their outline.
    pub fn has_images(&self) -> bool {
        self.has_images
    }

    fn has_image(&self, id: GlyphId) -> bool {
        let font = self.font();
        font.color_glyphs().get(id).is_some()
            || font
                .bitmap_strikes()
                .glyph_for_size(Size::new(16.0), id)
                .is_some()
    }

    /// Whether it has a character in color.
    pub fn has_in_color(&self, c: char) -> bool {
        self.has_images
            && self.glyph(c).is_some_and(|id| {
                let font = self.font();
                let strikes = font.bitmap_strikes();
                font.color_glyphs().get(id).is_some()
                    || (strikes.format() != Some(BitmapFormat::Ebdt)
                        && strikes.glyph_for_size(Size::new(16.0), id).is_some())
            })
    }

    /// Whether it has a glyph for a character that can be drawn, or for its parts.
    pub fn has(&self, c: char) -> bool {
        self.glyph(c).is_some()
            || match unicode::decompose(c.into()) {
                Some(unicode::Decomposed::Pair(a, b)) => [a, b]
                    .into_iter()
                    .all(|part| char::from_u32(part).is_some_and(|part| self.has(part))),
                Some(unicode::Decomposed::Singleton(a)) => {
                    char::from_u32(a).is_some_and(|part| self.has(part))
                }
                None => false,
            }
    }

    /// Whether it has a character, but not as an outline.
    pub fn is_only_in_color(&self, c: char) -> bool {
        self.has_in_color(c) && self.glyph(c).is_some_and(|id| !self.has_outline(id))
    }

    pub fn has_outline(&self, id: GlyphId) -> bool {
        let mut pen = AnyOutline(false);
        if let Some(outline) = self.font().outline_glyphs().get(id) {
            let settings = DrawSettings::unhinted(Size::new(16.0), self.location());
            // What cannot be drawn is not there.
            let _ = outline.draw(settings, &mut pen);
        }
        pen.0
    }

    /// See [`styles`](Self#structfield.styles).
    pub fn glyph_styles(&mut self) -> GlyphStyles {
        if let Some(styles) = &self.styles {
            return styles.clone();
        }
        let styles = GlyphStyles::new(&self.font().outline_glyphs());
        self.styles.insert(styles).clone()
    }

    /// How much thicker to make glyphs at a size in pixels, to pass for bold. Zero if they are as
    /// they should be.
    pub fn extra_weight(&self, size: f32) -> f32 {
        if !self.identity.embolden {
            return 0.0;
        }
        // Small letters need more of it to be noticed.
        let t = ((size - 9.0) / (36.0 - 9.0)).clamp(0.0, 1.0);
        size * (1.0 / 24.0 + (1.0 / 32.0 - 1.0 / 24.0) * t)
    }

    /// How much wider that makes glyphs. Not at all if they all have to have the same width, also
    /// next to those that are not bold.
    pub fn extra_advance(&self, size: f32) -> F26Dot6 {
        if self.is_monospace {
            F26Dot6::ZERO
        } else {
            F26Dot6::from_f32(self.extra_weight(size))
        }
    }

    /// How far glyphs lean to the right, per unit of height.
    pub fn slope(&self) -> f32 {
        self.identity.skew.to_radians().tan()
    }

    /// Runs the shaper on what is in the buffer. Results are in 1/64 of a pixel.
    pub fn shape(
        &mut self,
        size: F26Dot6,
        direction: Direction,
        script: Script,
        language: Option<&Language>,
        features: &[Feature],
        buffer: &mut harfrust::Buffer,
    ) {
        buffer.set_direction(direction);
        buffer.set_script(Some(script));
        buffer.set_language(language.cloned());
        let key = ShapePlanKey::new(&self.shaper_font, Some(script), direction)
            .language(language)
            .features(features);
        let known = self.plans.iter().position(|plan| key.matches(plan));
        let index = known.unwrap_or_else(|| {
            let font = &self.shaper_font;
            let plan = ShapePlan::new(font, direction, Some(script), language, features);
            self.plans.push(plan);
            self.plans.len() - 1
        });
        let font = ShaperFont::new(&self.shaper_font).with_scale(size.to_bits());
        let options = harfrust::ShapeOptions::new()
            .plan(Some(&self.plans[index]))
            .features(features);
        harfrust::shape(&font, buffer, options).expect("the plan was made for the buffer");
    }

    /// The width of a space.
    pub fn space_advance(&self, size: F26Dot6) -> F26Dot6 {
        let id = self.glyph(' ').unwrap_or(GlyphId::NOTDEF);
        self.shaper_advance(id.to_u32(), size)
    }

    /// The width of a glyph as the shaper sees it.
    pub fn shaper_advance(&self, id: u32, size: F26Dot6) -> F26Dot6 {
        let font = ShaperFont::new(&self.shaper_font).with_scale(size.to_bits());
        F26Dot6::from_bits(font.glyph_h_advance(id.into()))
    }
}

/// Notices whether anything is drawn.
struct AnyOutline(bool);

impl OutlinePen for AnyOutline {
    fn move_to(&mut self, _: f32, _: f32) {}

    fn line_to(&mut self, _: f32, _: f32) {
        self.0 = true;
    }

    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }

    fn close(&mut self) {}
}
