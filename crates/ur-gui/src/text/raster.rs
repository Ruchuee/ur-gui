//! Turns outlines into coverage.

use skrifa::GlyphId;
use skrifa::MetadataProvider;
use skrifa::outline::{
    DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target,
};
use skrifa::prelude::Size;
use skrifa::raw::TableProvider;
use zeno::{Command, Mask, Placement, Scratch, Vector};

use super::bitmap::{self, Bitmap};
use super::color::{self, ColorImage};
use super::face::Face;
use super::font::{HintEngine, Hinting};
use super::table::Table;
use super::{Atlas, AtlasId};
use crate::math::F26Dot6;

/// How much of each pixel a glyph covers, and in which detail that is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Smoothing {
    /// All or nothing.
    None,
    #[default]
    Greyscale,
    /// For each of the three color stripes of a pixel.
    Lcd,
}

/// No more than this many [`bins`](Smoothing::bins).
const MAX_BINS: u32 = 4;

impl Smoothing {
    /// Positions of a glyph within a pixel that get a rasterization of their own.
    pub fn bins(self) -> i32 {
        match self {
            // Without partly covered pixels, they would only differ in their mistakes.
            Self::None => 1,
            Self::Greyscale => MAX_BINS as i32,
            // One for each stripe.
            Self::Lcd => 3,
        }
    }
}

/// Spreads the coverage of a stripe over its neighbors, so that the colors of letters are not as
/// visible. This is the default filter of FreeType. Its sum is 256.
const LCD_FILTER: [u32; 5] = [0x08, 0x4d, 0x56, 0x4d, 0x08];

/// Larger glyphs than this many physical pixels per em are stretched, which keeps huge text
/// from filling the atlas.
pub(super) const MAX_SIZE: F26Dot6 = F26Dot6::from_int(512);

/// All that decides what a glyph looks like, except for its position within a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct StrikeKey {
    pub face: u32,
    /// In physical pixels per em.
    pub size: F26Dot6,
    pub hinting: Hinting,
    pub engine: HintEngine,
    /// The font is never smoothed, so its instructions can be told.
    pub is_sharp: bool,
    pub smoothing: Smoothing,
}

/// A rasterized glyph.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glyph {
    pub id: AtlasId,
    /// The upper-left corner relative to the pixel that the glyph's origin is in.
    pub left: i32,
    pub top: i32,
    /// It has colors of its own.
    pub is_color: bool,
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
    /// By glyph ID, the widths after hinting.
    advances: Table<Option<F26Dot6>>,
    /// By glyph ID times [`MAX_BINS`], plus the bin. `None` for glyphs without a shape, such as
    /// spaces.
    glyphs: Table<Option<Glyph>>,
    /// What these take up in the atlas.
    atlas_ids: Vec<AtlasId>,
}

impl Strike {
    pub fn new(key: StrikeKey, face: &mut Face) -> Self {
        let size = key.size.min(MAX_SIZE);
        let ppem = Size::new(size.to_f32());
        let options = hinting_options(key, size, face);
        let hinter = options.and_then(|options| {
            let outlines = face.font();
            // Broken instructions are no reason to not show any text.
            HintingInstance::new(&outlines.outline_glyphs(), ppem, face.location(), options).ok()
        });
        Self {
            key,
            last_used: 0,
            stretch: key.size.to_f32() / size.to_f32(),
            size: ppem,
            hinter,
            advances: Table::default(),
            glyphs: Table::default(),
            atlas_ids: Vec::new(),
        }
    }

    /// How far a glyph moves the pen after hinting, in physical pixels. `None` if hinting has
    /// nothing to say about it.
    pub fn hinted_advance(
        &mut self,
        id: GlyphId,
        face: &Face,
        rasterizer: &mut Rasterizer,
    ) -> Option<F26Dot6> {
        if let Some(advance) = self.advances.get(id.to_u32()) {
            return advance;
        }
        let hinter = self.hinter.as_ref()?;
        let font = face.font();
        let advance = font.outline_glyphs().get(id).and_then(|outline| {
            rasterizer.path.commands.clear();
            let metrics = outline.draw(hinter, &mut rasterizer.path).ok()?;
            metrics.advance_width
        });
        let advance = advance.map(|advance| F26Dot6::from_f32(advance * self.stretch));
        self.advances.insert(id.to_u32(), advance);
        advance
    }

    /// The glyph in one of the [`bins`](Smoothing::bins), rasterized if it is not in the atlas
    /// yet.
    #[inline]
    pub fn glyph(
        &mut self,
        id: GlyphId,
        bin: u32,
        face: &Face,
        rasterizer: &mut Rasterizer,
        atlas: &mut Atlas,
    ) -> Option<Glyph> {
        let index = id.to_u32() * MAX_BINS + bin;
        if let Some(glyph) = self.glyphs.get(index) {
            return glyph;
        }
        self.add_glyph(id, bin, face, rasterizer, atlas)
    }

    #[cold]
    fn add_glyph(
        &mut self,
        id: GlyphId,
        bin: u32,
        face: &Face,
        rasterizer: &mut Rasterizer,
        atlas: &mut Atlas,
    ) -> Option<Glyph> {
        let index = id.to_u32() * MAX_BINS;
        let image = if face.has_images() {
            self.image(id, face, atlas)
        } else {
            None
        };
        let Some(image) = image else {
            let glyph = self.rasterize(id, bin, face, rasterizer, atlas);
            self.atlas_ids.extend(glyph.map(|glyph| glyph.id));
            self.glyphs.insert(index + bin, glyph);
            return glyph;
        };
        self.atlas_ids.push(image.id);
        // Always on whole pixels. The same one does for all positions, some of which are closer to
        // the next pixel.
        let bins = self.key.smoothing.bins() as u32;
        for bin in 0..bins {
            let left = image.left + i32::from(bin * 2 >= bins);
            self.glyphs
                .insert(index + bin, Some(Glyph { left, ..image }));
        }
        self.glyphs.get(index + bin).flatten()
    }

    /// The glyph as a painting or an image, if the font has it as one of these and it should be
    /// used.
    fn image(&self, id: GlyphId, face: &Face, atlas: &mut Atlas) -> Option<Glyph> {
        let font = face.font();
        let size = self.size.ppem().unwrap_or_default();
        let units = font.head().ok()?.units_per_em();
        let color = font.color_glyphs().get(id);
        let color = color.and_then(|glyph| color::paint(&glyph, face, size));
        let bitmap = match color {
            Some(image) => Bitmap::Color(image),
            None => bitmap::draw(&font.bitmap_strikes(), id, size, units)?,
        };
        let is_color = matches!(bitmap, Bitmap::Color(_));
        let ColorImage {
            left,
            top,
            width,
            height,
            pixels,
        } = match bitmap {
            Bitmap::Color(image) => image,
            // Those are for screens from a time without smooth letters.
            Bitmap::Coverage(_) if face.has_outline(id) => return None,
            Bitmap::Coverage(image) => image,
        };
        let pack = |channel: f32| (channel * 255.0 + 0.5) as u8;
        let row_of = |row: u32| pixels.chunks_exact(width as usize).nth(row as usize);
        let id = if is_color {
            let id = atlas.insert_color(width, height)?;
            atlas.write_rows(id, |row, texels| {
                let texels = texels.as_chunks_mut::<4>().0.iter_mut();
                for (texel, pixel) in texels.zip(row_of(row).unwrap_or_default()) {
                    *texel = pixel.map(pack);
                }
            });
            id
        } else {
            let id = atlas.insert(width, height)?;
            atlas.write_rows(id, |row, texels| {
                for (texel, pixel) in texels.iter_mut().zip(row_of(row).unwrap_or_default()) {
                    *texel = pack(pixel[3]);
                }
            });
            id
        };
        Some(Glyph {
            id,
            left,
            top,
            is_color,
        })
    }

    fn rasterize(
        &self,
        id: GlyphId,
        bin: u32,
        face: &Face,
        rasterizer: &mut Rasterizer,
        atlas: &mut Atlas,
    ) -> Option<Glyph> {
        let outline = face.font().outline_glyphs().get(id)?;
        let unhinted = DrawSettings::unhinted(self.size, face.location());
        let path = &mut rasterizer.path;
        path.commands.clear();
        let hinted = self
            .hinter
            .as_ref()
            .is_some_and(|hinter| outline.draw(hinter, path).is_ok());
        if !hinted {
            path.commands.clear();
            outline.draw(unhinted, path).ok()?;
        }
        path.slant(face.slope());
        let extra = face.extra_weight(self.size.ppem().unwrap_or_default());
        if extra > 0.0 {
            path.embolden(extra, hinted);
        }

        let smoothing = self.key.smoothing;
        let mut offset = Vector::new(bin as f32 / smoothing.bins() as f32, 0.0);
        if smoothing == Smoothing::Lcd {
            // Each stripe is like a pixel of its own.
            offset.x *= 3.0;
            for point in path.commands.iter_mut().flat_map(points_of) {
                point.x *= 3.0;
            }
        }
        let Rasterizer {
            path,
            scratch,
            mask,
        } = rasterizer;
        let mut size = [0; 2];
        let mut builder = Mask::with_scratch(&path.commands[..], scratch);
        // The first moves the bounds and the second what is drawn into them.
        builder
            .offset(offset)
            .render_offset(offset)
            .inspect(|_, width, height| {
                size = [width, height];
            });
        let [width, height] = size;
        if width == 0 || height == 0 {
            return None;
        }
        mask.clear();
        mask.resize(width as usize * height as usize, 0);
        let Placement { mut left, top, .. } = builder.render_into(mask, None);
        let row_of = |row: u32| {
            let start = row as usize * width as usize;
            &mask[start..start + width as usize]
        };
        let id = match smoothing {
            Smoothing::None => {
                let id = atlas.insert(width, height)?;
                atlas.write_rows(id, |row, texels| {
                    for (texel, coverage) in texels.iter_mut().zip(row_of(row)) {
                        *texel = if *coverage >= 128 { 255 } else { 0 };
                    }
                });
                id
            }
            Smoothing::Greyscale => {
                let id = atlas.insert(width, height)?;
                atlas.write_rows(id, |row, texels| texels.copy_from_slice(row_of(row)));
                id
            }
            Smoothing::Lcd => {
                // The filter reaches two stripes further on either side.
                let first = (left - 2).div_euclid(3);
                let last = (left + width as i32 + 1).div_euclid(3);
                let id = atlas.insert((last - first + 1) as u32, height)?;
                atlas.write_rows_per_channel(id, |row, texels| {
                    filter_lcd(row_of(row), first * 3 - left, texels);
                });
                left = first;
                id
            }
        };
        Some(Glyph {
            id,
            left,
            top,
            is_color: false,
        })
    }

    /// The space the glyphs take up in the atlas.
    pub fn atlas_area(&self, atlas: &Atlas) -> u64 {
        self.atlas_ids.iter().map(|&id| atlas.area(id)).sum()
    }

    /// The glyphs by their numbers, and where they are in the atlas.
    pub fn stored(&self) -> impl Iterator<Item = (u32, AtlasId)> {
        let mut last = None;
        let glyphs = self.glyphs.entries();
        glyphs.filter_map(move |(index, glyph)| {
            // The same image can be there for several positions.
            let place = glyph?.id;
            let is_new = last.replace(place) != Some(place);
            is_new.then_some((index / MAX_BINS, place))
        })
    }

    pub fn atlas_ids(&self) -> impl Iterator<Item = AtlasId> {
        self.atlas_ids.iter().copied()
    }
}

/// Turns coverage per stripe into texels with one value for each of red, green and blue. The first
/// texel starts at `start` in the coverage, which can be outside of it.
fn filter_lcd(coverage: &[u8], start: i32, texels: &mut [u8]) {
    let at = |stripe: i32| {
        let coverage = usize::try_from(stripe).ok().and_then(|i| coverage.get(i));
        coverage.map_or(0, |&coverage| u32::from(coverage))
    };
    for (texel, stripe) in texels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip((start..).step_by(3))
    {
        let filtered = |channel: i32| {
            let taps = (stripe + channel - 2..).zip(LCD_FILTER);
            let sum: u32 = taps.map(|(stripe, weight)| at(stripe) * weight).sum();
            (sum >> 8) as u8
        };
        let [r, g, b] = [0, 1, 2].map(filtered);
        *texel = [r, g, b, g];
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
    if key.is_sharp && key.hinting == Hinting::Full {
        let target = Target::Mono;
        return Some(HintingOptions { engine, target });
    }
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
pub(super) struct Path {
    pub commands: Vec<Command>,
    /// The points of one contour, for making it bold.
    points: Vec<Vector>,
}

impl Path {
    /// Makes an italic font from an upright one. `slope` is how far it leans to the right per unit
    /// of height.
    fn slant(&mut self, slope: f32) {
        if slope != 0.0 {
            for point in self.commands.iter_mut().flat_map(points_of) {
                point.x -= point.y * slope;
            }
        }
    }

    /// Makes a bold font from a normal one, by moving all edges outward by half of `extra`. Then
    /// letters begin where they did before, and are wider by `extra`.
    fn embolden(&mut self, extra: f32, is_hinted: bool) {
        // Horizontal edges are on the pixel grid if there was hinting, and have to stay there.
        // Letters grow upward from the baseline.
        let extra = Vector::new(extra, if is_hinted { extra.floor() } else { extra });
        let half = extra * 0.5;
        let shift = Vector::new(half.x, -half.y);
        let Self { commands, points } = self;

        // Outer contours turn one way and holes the other, but which it is depends on the format.
        let mut area = 0.0;
        let contours = || commands.split_inclusive(|c| matches!(c, Command::Close));
        for contour in contours() {
            let mut previous = None;
            let mut first = None;
            for &command in contour {
                let mut command = command;
                for &mut point in points_of(&mut command) {
                    first.get_or_insert(point);
                    if let Some(previous) = previous.replace(point) {
                        area += cross(previous, point);
                    }
                }
            }
            if let (Some(last), Some(first)) = (previous, first) {
                area += cross(last, first);
            }
        }
        let outward = if area >= 0.0 { 1.0 } else { -1.0 };

        for contour in commands.split_inclusive_mut(|c| matches!(c, Command::Close)) {
            points.clear();
            points.extend(contour.iter_mut().flat_map(points_of).map(|point| *point));
            let count = points.len();
            let mut moved = contour.iter_mut().flat_map(points_of);
            for (i, &point) in points.iter().enumerate() {
                // The directions of the edges at this point, without those of no length.
                let edge = |steps: &mut dyn Iterator<Item = usize>| {
                    steps
                        .map(|step| points[(i + step) % count] - point)
                        .find(|edge| edge.length() > 1e-3)
                        .map(|edge| edge * (1.0 / edge.length()))
                };
                let next = edge(&mut (1..count));
                let previous = edge(&mut (1..count).rev());
                let Some(target) = moved.next() else {
                    break;
                };
                let (Some(next), Some(previous)) = (next, previous) else {
                    *target = point + shift;
                    continue;
                };
                let previous = previous * -1.0;
                // Both edges move by the same distance. Where they meet is further out the sharper
                // the corner is, which must not get out of hand.
                let normals = Vector::new(previous.y + next.y, -previous.x - next.x) * outward;
                let scale = 1.0 / (1.0 + previous.dot(next)).max(0.25);
                let offset = normals * scale;
                *target = point + Vector::new(offset.x * half.x, offset.y * half.y) + shift;
            }
        }
    }
}

pub(super) fn points_of(command: &mut Command) -> impl Iterator<Item = &mut Vector> {
    let points = match command {
        Command::MoveTo(a) | Command::LineTo(a) => [Some(a), None, None],
        Command::QuadTo(a, b) => [Some(a), Some(b), None],
        Command::CurveTo(a, b, c) => [Some(a), Some(b), Some(c)],
        Command::Close => [None, None, None],
    };
    points.into_iter().flatten()
}

fn cross(a: Vector, b: Vector) -> f32 {
    a.x * b.y - a.y * b.x
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::MoveTo(Vector::new(x, -y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::LineTo(Vector::new(x, -y)));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.commands
            .push(Command::QuadTo(Vector::new(cx, -cy), Vector::new(x, -y)));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.commands.push(Command::CurveTo(
            Vector::new(cx0, -cy0),
            Vector::new(cx1, -cy1),
            Vector::new(x, -y),
        ));
    }

    fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring with a square hole. `turn` goes around the outer edge in the other direction.
    fn ring(turn: bool) -> Path {
        let mut path = Path::default();
        for (min, max, turn) in [(0.0, 10.0, turn), (3.0, 7.0, !turn)] {
            let mut points = [[min, min], [min, max], [max, max], [max, min]];
            if turn {
                points.reverse();
            }
            path.move_to(points[0][0], points[0][1]);
            points[1..].iter().for_each(|p| path.line_to(p[0], p[1]));
            path.close();
        }
        path
    }

    /// Left, right, top and bottom of a contour.
    fn bounds(path: &mut Path, contour: usize) -> [f32; 4] {
        let points = path.commands.iter_mut().flat_map(points_of);
        let points: Vec<_> = points.skip(contour * 4).take(4).collect();
        let xs = || points.iter().map(|p| p.x);
        let ys = || points.iter().map(|p| p.y);
        [
            xs().fold(f32::MAX, f32::min),
            xs().fold(f32::MIN, f32::max),
            ys().fold(f32::MAX, f32::min),
            ys().fold(f32::MIN, f32::max),
        ]
    }

    #[test]
    fn bold_shapes_grow_and_their_holes_shrink() {
        for turn in [false, true] {
            let mut path = ring(turn);
            path.embolden(1.0, false);
            assert_eq!(bounds(&mut path, 0), [0.0, 11.0, -11.0, 0.0]);
            assert_eq!(bounds(&mut path, 1), [4.0, 7.0, -7.0, -4.0]);
            // Horizontal edges stay on the pixel grid.
            let mut path = ring(turn);
            path.embolden(0.5, true);
            assert_eq!(bounds(&mut path, 0), [0.0, 10.5, -10.0, 0.0]);
            assert_eq!(bounds(&mut path, 1), [3.5, 7.0, -7.0, -3.0]);
        }
    }

    #[test]
    fn coverage_is_spread_over_neighboring_stripes() {
        // A pixel that is covered completely, from its second stripe on.
        let mut texels = [0; 12];
        filter_lcd(&[255; 3], -4, &mut texels);
        let channels: Vec<u8> = texels.chunks(4).flat_map(|t| [t[0], t[1], t[2]]).collect();
        let sum: u32 = channels.iter().map(|&c| u32::from(c)).sum();
        // All of it, but for rounding down.
        assert!((3 * 250..=3 * 255).contains(&sum), "{sum}");
        assert_eq!(channels[..2], [0, 0]);
        let covered = &channels[2..9];
        // The same from both sides.
        assert!(covered.iter().eq(covered.iter().rev()));
        assert_eq!(covered.iter().max(), Some(&covered[3]));
        assert!(covered[0] > 0);
    }

    #[test]
    fn slanted_shapes_lean_to_the_right() {
        let mut path = ring(false);
        path.slant(0.5);
        assert_eq!(bounds(&mut path, 0), [0.0, 15.0, -10.0, 0.0]);
    }
}
