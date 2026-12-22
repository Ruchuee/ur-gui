//! What an application says about the fonts it wants.

use std::fmt;
use std::ops::RangeInclusive;

use crate::math::Vec2;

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
    /// The system's preferred font for emoji. They come from it without asking for it, unless
    /// another family in front of it has them in color, too.
    Emoji,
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

/// How heavy letters are, from 1 to 1000. Wherever one is expected, a number will do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Weight(u16);

impl Weight {
    pub const THIN: Self = Self(100);
    pub const EXTRA_LIGHT: Self = Self(200);
    pub const LIGHT: Self = Self(300);
    pub const NORMAL: Self = Self(400);
    pub const MEDIUM: Self = Self(500);
    pub const SEMI_BOLD: Self = Self(600);
    pub const BOLD: Self = Self(700);
    pub const EXTRA_BOLD: Self = Self(800);
    pub const BLACK: Self = Self(900);

    pub fn new(weight: u16) -> Self {
        Self(weight.clamp(1, 1000))
    }

    pub fn get(self) -> u16 {
        self.0
    }
}

impl Default for Weight {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl From<u16> for Weight {
    fn from(weight: u16) -> Self {
        Self::new(weight)
    }
}

/// What is different from the font as it was described, such as in bold text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct TextStyle {
    pub weight: Option<Weight>,
    pub italic: Option<bool>,
}

/// A family in a [`Font`], with changes to its glyphs. Those are mainly for fonts of icons, which
/// have to be made to go with the letters around them.
///
/// ```
/// # use ur_gui::text::{Family, Font, FontEntry, Fonts};
/// # let mut fonts = Fonts::new();
/// let icons = FontEntry::new("My Icons")
///     .range('\u{e000}'..='\u{f8ff}')
///     .scale(1.2)
///     .offset([0.0, 0.15]);
/// let font = fonts.add(Font::new([Family::SystemUi]).or(icons));
/// ```
#[must_use = "an entry has to be made part of a `Font`"]
#[derive(Clone, Debug, PartialEq)]
pub struct FontEntry {
    pub(super) family: Family,
    pub(super) ranges: Vec<RangeInclusive<char>>,
    pub(super) scale: f32,
    pub(super) offset: Vec2,
    pub(super) advance: [f32; 2],
    pub(super) letter_spacing: f32,
}

impl FontEntry {
    pub fn new(family: impl Into<Family>) -> Self {
        Self {
            family: family.into(),
            ranges: Vec::new(),
            scale: 1.0,
            offset: Vec2::ZERO,
            advance: [0.0, f32::INFINITY],
            letter_spacing: 0.0,
        }
    }

    /// Uses the family for these characters only. Can be called several times to add more.
    pub fn range(mut self, characters: RangeInclusive<char>) -> Self {
        self.ranges.push(characters);
        self
    }

    /// Makes glyphs larger or smaller than those of the other families.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Moves glyphs to the right and down, by a multiple of the font size.
    pub fn offset(mut self, offset: impl Into<Vec2>) -> Self {
        self.offset = offset.into();
        self
    }

    /// Makes all characters at least this wide, and centers those that are not. A multiple of the
    /// font size.
    pub fn min_advance(mut self, advance: f32) -> Self {
        self.advance[0] = advance;
        self
    }

    /// Lets no character take up more space than this. A multiple of the font size.
    pub fn max_advance(mut self, advance: f32) -> Self {
        self.advance[1] = advance;
        self
    }

    /// Adds space after each character, a multiple of the font size. There are no ligatures
    /// then.
    pub fn letter_spacing(mut self, spacing: f32) -> Self {
        self.letter_spacing = spacing;
        self
    }

    pub(super) fn has(&self, c: char) -> bool {
        self.ranges.is_empty() || self.ranges.iter().any(|range| range.contains(&c))
    }
}

impl<F: Into<Family>> From<F> for FontEntry {
    fn from(family: F) -> Self {
        Self::new(family)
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

/// How the edges of letters are smoothed. It can be set for a [font](Font::antialiasing), for a
/// [part of the user interface](crate::Ui::with_text_antialiasing) and for a
/// [single text](crate::draw::Text::antialiasing). If they disagree, the one with the least
/// smoothing wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Antialiasing {
    /// Not at all: each pixel is either part of a letter or not. Goes well with
    /// [`Font::crisp`].
    None,
    /// By how much of each pixel is covered.
    Greyscale,
    /// By how much of each color stripe of a pixel is covered, where the screen has stripes and
    /// what is drawn goes there directly. Otherwise like `Greyscale`.
    #[default]
    Auto,
}

/// A description of a font: families in order of preference, their style, and how to rasterize
/// them.
///
/// Each character comes from the first family that has it. If none does, the fonts of the system
/// are searched, so any language can be shown without preparing for it.
///
/// The size is not part of a font but chosen whenever text is drawn. The same goes for
/// [bold](crate::Ui::with_bold) and [italic](crate::Ui::with_italic) text, although a font can
/// be bold to begin with. A family without a bold or italic font gets one made from what it has.
///
/// ```
/// # use ur_gui::text::{Family, Font, Fonts, Hinting};
/// # let mut fonts = Fonts::new();
/// let body = fonts.add(Font::new(["Inter", "Segoe UI"]).or(Family::SystemUi));
/// let code = fonts.add(Font::new([Family::Monospace]).crisp());
/// let title = fonts.add(Font::new([Family::SystemUi]).weight(600));
/// ```
#[must_use = "a font has to be added to `Fonts`"]
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub(super) entries: Vec<FontEntry>,
    pub(super) weight: Weight,
    pub(super) italic: bool,
    pub(super) width: f32,
    pub(super) axes: Vec<([u8; 4], f32)>,
    pub(super) features: Vec<([u8; 4], u32)>,
    pub(super) hinting: Hinting,
    pub(super) hint_engine: HintEngine,
    pub(super) round_size: bool,
    pub(super) round_advances: bool,
    pub(super) antialiasing: Antialiasing,
}

impl Font {
    /// Smooth text: hinted vertically, and spaced as designed.
    pub fn new<F: Into<FontEntry>>(families: impl IntoIterator<Item = F>) -> Self {
        Self {
            entries: families.into_iter().map(Into::into).collect(),
            weight: Weight::NORMAL,
            italic: false,
            width: 100.0,
            axes: Vec::new(),
            features: Vec::new(),
            hinting: Hinting::default(),
            hint_engine: HintEngine::default(),
            round_size: false,
            round_advances: false,
            antialiasing: Antialiasing::Auto,
        }
    }

    /// Adds another family, for characters that those before do not have.
    pub fn or(mut self, family: impl Into<FontEntry>) -> Self {
        self.entries.push(family.into());
        self
    }

    /// How heavy text is unless something else is asked for.
    pub fn weight(mut self, weight: impl Into<Weight>) -> Self {
        self.weight = weight.into();
        self
    }

    /// Makes text italic unless something else is asked for.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Prefers a condensed or an expanded font, in percent of the normal width. Only for families
    /// that have one.
    pub fn width(mut self, percent: f32) -> Self {
        self.width = percent;
        self
    }

    /// Sets an axis of variable fonts by its tag, for example `b"GRAD"`. Weight, width, slant and
    /// optical size are taken care of without this.
    pub fn axis(mut self, tag: &[u8; 4], value: f32) -> Self {
        self.axes.push((*tag, value));
        self
    }

    /// Turns an OpenType feature on or off, for example `b"tnum"` for digits of equal width.
    pub fn feature(mut self, tag: &[u8; 4], value: u32) -> Self {
        self.features.push((*tag, value));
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

    pub fn antialiasing(mut self, antialiasing: Antialiasing) -> Self {
        self.antialiasing = antialiasing;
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
