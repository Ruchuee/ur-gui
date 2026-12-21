use std::fmt;
use std::sync::Arc;

use fontique::{
    Blob, Collection, CollectionOptions, FamilyId, GenericFamily, QueryStatus, SourceCache,
};
use skrifa::charmap::MappingIndex;
use skrifa::outline::GlyphStyles;
use skrifa::prelude::{FontRef, LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::{GlyphId, MetadataProvider};

/// The size of text when none is chosen, in logical pixels.
pub const DEFAULT_FONT_SIZE: f32 = 14.0;

/// Identifies a font that was added to [`Fonts`](super::Fonts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub(super) u32);

impl FontId {
    /// The font used when none is chosen. It is the user interface font of the system, until
    /// [`Fonts::set`](super::Fonts::set) replaces it.
    pub const DEFAULT: Self = Self(0);
}

impl Default for FontId {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Where glyphs come from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Family {
    /// A family by its name, such as `"Segoe UI"`: one that the application has loaded, or
    /// else one that is installed.
    Named(String),
    /// What the system uses for its own interface.
    SystemUi,
    /// The system's preferred font with characters of equal width.
    Monospace,
}

impl From<&str> for Family {
    fn from(name: &str) -> Self {
        Self::Named(name.to_owned())
    }
}

impl From<String> for Family {
    fn from(name: String) -> Self {
        Self::Named(name)
    }
}

/// How outlines are fitted to the pixel grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hinting {
    /// Only vertically: horizontal strokes and the height of letters become sharp, while
    /// shapes keep their width and spacing.
    #[default]
    Vertical,
    /// In both directions, which makes vertical strokes sharp too, at the cost of uneven
    /// spacing. Advances are whole pixels, as with [`Font::round_advances`].
    Full,
    /// Not at all: shapes are as designed.
    None,
}

/// What does the fitting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HintEngine {
    /// The instructions of the font if it has some, else the automatic hinter.
    #[default]
    Auto,
    /// The instructions of the font. Without any, outlines stay as they are.
    Font,
    /// The automatic hinter, which looks at the shapes.
    Autohinter,
}

/// A description of a font: families in order of preference, and how to rasterize them.
///
/// Each character comes from the first family that has it. The size is not part of it but
/// chosen whenever text is drawn.
///
/// ```
/// # use ur_gui::text::{Family, Font, Fonts, Hinting};
/// # let mut fonts = Fonts::new();
/// let body = fonts.add(Font::new(["Inter", "Segoe UI"]).or(Family::SystemUi));
/// let code = fonts.add(Font::new([Family::Monospace]).crisp());
/// ```
#[must_use = "a font has to be added to `Fonts`"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    pub(super) families: Vec<Family>,
    pub(super) hinting: Hinting,
    pub(super) hint_engine: HintEngine,
    pub(super) round_size: bool,
    pub(super) round_advances: bool,
}

impl Font {
    /// Smooth text: hinted vertically, and spaced as designed.
    pub fn new<F: Into<Family>>(families: impl IntoIterator<Item = F>) -> Self {
        Self {
            families: families.into_iter().map(Into::into).collect(),
            hinting: Hinting::default(),
            hint_engine: HintEngine::default(),
            round_size: false,
            round_advances: false,
        }
    }

    /// Adds another family, for characters that those before do not have.
    pub fn or(mut self, family: impl Into<Family>) -> Self {
        self.families.push(family.into());
        self
    }

    /// The classic look of pixel-aligned text: hinted in both directions, with whole-pixel
    /// sizes and advances.
    pub fn crisp(self) -> Self {
        self.hinting(Hinting::Full)
            .round_size(true)
            .round_advances(true)
    }

    pub fn hinting(mut self, hinting: Hinting) -> Self {
        self.hinting = hinting;
        self
    }

    pub fn hint_engine(mut self, engine: HintEngine) -> Self {
        self.hint_engine = engine;
        self
    }

    /// Rounds the size to whole physical pixels, which is what hinting instructions are
    /// designed for.
    pub fn round_size(mut self, round: bool) -> Self {
        self.round_size = round;
        self
    }

    /// Rounds the width of each character to whole physical pixels, so that all glyphs of a
    /// kind look exactly the same.
    pub fn round_advances(mut self, round: bool) -> Self {
        self.round_advances = round;
        self
    }

    pub(super) fn rounds_advances(&self) -> bool {
        self.round_advances || self.hinting == Hinting::Full
    }
}

/// Why font data could not be used.
#[derive(Debug)]
#[non_exhaustive]
pub enum FontError {
    /// The file could not be read.
    Io(std::io::Error),
    /// There is no font in the data that could be understood.
    NoFont,
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "could not read the font file: {error}"),
            Self::NoFont => f.write_str("the data does not contain a usable font"),
        }
    }
}

impl std::error::Error for FontError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::NoFont => None,
        }
    }
}

impl From<std::io::Error> for FontError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// The fonts of the application and of the system.
pub(super) struct Library {
    collection: Collection,
    sources: SourceCache,
    /// Looking for the system's fonts takes a while, so that is only done when needed.
    has_system_fonts: bool,
}

impl Library {
    pub fn new() -> Self {
        Self {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            sources: SourceCache::default(),
            has_system_fonts: false,
        }
    }

    /// Adds the application's own fonts and returns the names of their families.
    pub fn load(
        &mut self,
        data: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Result<Vec<String>, FontError> {
        let families = self
            .collection
            .register_fonts(Blob::new(Arc::new(data)), None);
        let names: Vec<String> = families
            .iter()
            .filter_map(|&(id, _)| self.collection.family_name(id).map(str::to_owned))
            .collect();
        if names.is_empty() {
            return Err(FontError::NoFont);
        }
        Ok(names)
    }

    /// Finds the regular face of a family. Large fonts can be split into several, with
    /// different characters each.
    pub fn find(&mut self, family: &Family) -> Vec<Face> {
        let generic = match family {
            Family::Named(name) => {
                if !self.has_system_fonts && self.collection.family_id(name).is_none() {
                    self.load_system_fonts();
                }
                let id = self.collection.family_id(name);
                return id.map_or_else(Vec::new, |id| self.regular_faces(id));
            }
            // fontconfig knows a "system-ui" too, but not many systems configure it, and then
            // it can be a font for any script. The font that users choose is "sans-serif".
            Family::SystemUi if cfg!(not(any(windows, target_vendor = "apple"))) => {
                GenericFamily::SansSerif
            }
            Family::SystemUi => GenericFamily::SystemUi,
            Family::Monospace => GenericFamily::Monospace,
        };
        if !self.has_system_fonts {
            self.load_system_fonts();
        }
        // There can be a hundred candidates, best first.
        let families: Vec<_> = self.collection.generic_families(generic).collect();
        families
            .into_iter()
            .map(|id| self.regular_faces(id))
            .find(|faces| !faces.is_empty())
            .unwrap_or_default()
    }

    fn regular_faces(&mut self, family: FamilyId) -> Vec<Face> {
        let mut faces = Vec::new();
        let mut query = self.collection.query(&mut self.sources);
        query.set_families([family]);
        query.matches_with(|font| {
            faces.extend(Face::new(font.blob.clone(), font.index));
            QueryStatus::Continue
        });
        faces
    }

    fn load_system_fonts(&mut self) {
        self.collection.load_system_fonts();
        self.has_system_fonts = true;
    }
}

/// One font of a file, ready to be used.
pub(super) struct Face {
    data: Blob<u8>,
    index: u32,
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
    /// What the automatic hinter needs to know about each glyph. It takes a while to find
    /// out, so it is kept.
    styles: Option<GlyphStyles>,
}

impl Face {
    /// `None` if the data cannot be used.
    fn new(data: Blob<u8>, index: u32) -> Option<Self> {
        let font = FontRef::from_index(data.data(), index).ok()?;
        if font.head().ok()?.units_per_em() == 0 {
            return None;
        }
        let metrics = font.metrics(Size::new(1.0), LocationRef::default());
        let outlines = font.outline_glyphs();
        Some(Self {
            charmap: MappingIndex::new(&font),
            ascent: metrics.ascent,
            descent: -metrics.descent,
            leading: metrics.leading.max(0.0),
            has_instructions: outlines.prefer_interpreter(),
            hints_any_size: outlines.fractional_size_hinting(),
            styles: None,
            data,
            index,
        })
    }

    pub fn is_same(&self, other: &Self) -> bool {
        self.data.id() == other.data.id() && self.index == other.index
    }

    pub fn font(&self) -> FontRef<'_> {
        // It has been parsed successfully before.
        FontRef::from_index(self.data.data(), self.index).expect("the font data is valid")
    }

    pub fn glyph(&self, c: char) -> Option<GlyphId> {
        self.charmap
            .charmap(&self.font())
            .map(c)
            .filter(|&id| id != GlyphId::NOTDEF)
    }

    /// See [`styles`](Self#structfield.styles).
    pub fn glyph_styles(&mut self) -> GlyphStyles {
        if let Some(styles) = &self.styles {
            return styles.clone();
        }
        let styles = GlyphStyles::new(&self.font().outline_glyphs());
        self.styles.insert(styles).clone()
    }
}
