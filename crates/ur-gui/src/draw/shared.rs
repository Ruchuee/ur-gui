use super::arc::{ARC_SAMPLES, auto_segment_count, radius_for_segment_count};
use super::baked::{self, BakedUvs};
use super::cut::Triangles;
use super::shadow::LastShadow;
use super::shape_cache::ShapeCache;
use super::triangulate::Triangulator;
use super::{DrawFlags, RendererCapabilities, Subpixels};
use crate::math::round::ceil;
use crate::math::{Rect, Vec2};
use crate::text::{Antialiasing, Atlas, DEFAULT_FONT_SIZE, FontId, Fonts, TextStyle};
use crate::texture::{TextureId, TextureRequest};

/// Radii below this have their segment count precomputed.
const CACHED_RADII: usize = 64;

/// What all draw lists of a context have in common: lookup tables, tessellation tolerances,
/// scratch buffers, the fonts, and the atlas with glyphs and prerendered lines and corners.
///
/// Ported from `ImDrawListSharedData`.
#[derive(Debug)]
pub struct DrawShared {
    pub(super) fonts: Fonts,
    pub(super) atlas: Atlas,
    pub(super) uvs: BakedUvs,
    pub(super) initial_flags: DrawFlags,
    /// The clip rectangle of a list before any is pushed.
    pub(super) full_clip_rect: Rect,
    /// What [`Painter::text`](super::Painter::text) uses unless told otherwise.
    pub(super) default_text: (FontId, TextStyle, f32),
    pub(super) antialiasing: Antialiasing,
    /// What is drawn goes to pixels with stripes in a known order.
    pub(super) has_stripes: bool,
    /// The renderer can use another coverage for each of them.
    can_use_stripes: bool,

    /// In physical pixels.
    pub(super) curve_max_error: f32,
    /// In physical pixels.
    circle_max_error: f32,
    /// Points on the unit circle, clockwise on screen from the right.
    pub(super) arc_points: [Vec2; ARC_SAMPLES],
    /// The largest radius, in physical pixels, that `arc_points` is dense enough for.
    pub(super) arc_radius_cutoff: f32,
    /// Segment count of a full circle by radius in physical pixels.
    segment_counts: [u16; CACHED_RADII],

    pub(super) shapes: ShapeCache,
    pub(super) last_shadow: LastShadow,

    // Scratch buffers, kept so that drawing does not allocate.
    pub(super) merged_points: Vec<Vec2>,
    pub(super) normals: Vec<Vec2>,
    pub(super) lengths_sq: Vec<f32>,
    pub(super) triangulator: Triangulator,
    pub(super) pieces: Triangles,
}

impl Default for DrawShared {
    fn default() -> Self {
        Self::new()
    }
}

impl DrawShared {
    pub fn new() -> Self {
        let mut atlas = Atlas::new();
        // The first rectangle always stays where it is, and with it the coordinates.
        let [width, height] = baked::SIZE;
        let place = atlas.insert(width, height).map(|id| atlas.rect(id).rect);
        let origin = place.map_or([0, 0], |rect| [rect.x, rect.y]);
        let uvs = baked::bake(atlas.page_mut(0), origin);
        let mut shared = Self {
            fonts: Fonts::new(),
            atlas,
            uvs,
            initial_flags: DrawFlags::default(),
            full_clip_rect: Rect::new([-8192.0, -8192.0], [8192.0, 8192.0]),
            default_text: (FontId::DEFAULT, TextStyle::default(), DEFAULT_FONT_SIZE),
            antialiasing: Antialiasing::Auto,
            has_stripes: false,
            can_use_stripes: false,
            curve_max_error: 1.12,
            circle_max_error: 0.0,
            arc_points: std::array::from_fn(|i| {
                Vec2::from_angle(i as f32 * std::f32::consts::TAU / ARC_SAMPLES as f32)
            }),
            arc_radius_cutoff: 0.0,
            segment_counts: [0; CACHED_RADII],
            merged_points: Vec::new(),
            normals: Vec::new(),
            lengths_sq: Vec::new(),
            shapes: ShapeCache::new(),
            last_shadow: LastShadow::default(),
            triangulator: Triangulator::default(),
            pieces: Triangles::default(),
        };
        shared.set_circle_tessellation_max_error(baked::CIRCLE_MAX_ERROR);
        shared
    }

    /// Tells what the renderer can do. Without it, nothing is asked of it that only some can.
    pub fn set_renderer(&mut self, capabilities: RendererCapabilities) {
        self.atlas
            .set_max_texture_size(capabilities.max_texture_size);
        self.can_use_stripes = capabilities.dual_source_blending;
    }

    /// Starts a frame, before anything is drawn: the atlas may be rearranged, after which draw
    /// lists of earlier frames can no longer be drawn or added to.
    pub fn begin_frame(&mut self) {
        self.fonts.begin_frame(&mut self.atlas);
        self.shapes.begin_frame();
    }

    /// Appends what the renderer has to do to its textures before it draws what has been drawn
    /// up to now.
    pub fn take_texture_requests(&mut self, out: &mut Vec<TextureRequest>) {
        self.atlas.take_requests(out);
    }

    pub fn fonts(&self) -> &Fonts {
        &self.fonts
    }

    pub fn fonts_mut(&mut self) -> &mut Fonts {
        &mut self.fonts
    }

    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    /// For adding images of coverage that are drawn along with shapes and text.
    pub fn atlas_mut(&mut self) -> &mut Atlas {
        &mut self.atlas
    }

    /// The texture shapes are drawn with.
    pub(super) fn shape_texture(&self) -> TextureId {
        self.atlas.page(0).id()
    }

    /// Where in the first page of the [`atlas`](Self::atlas) to find full coverage, for custom
    /// geometry.
    pub fn white_uv(&self) -> Vec2 {
        self.uvs.white
    }

    /// The flags draw lists start out with.
    pub fn initial_flags(&self) -> DrawFlags {
        self.initial_flags
    }

    pub fn set_initial_flags(&mut self, flags: DrawFlags) {
        self.initial_flags = flags;
    }

    /// The clip rectangle draw lists start out with, normally the whole viewport.
    pub fn set_full_clip_rect(&mut self, rect: Rect) {
        self.full_clip_rect = rect;
    }

    /// Tells how the pixels are made up that draw lists are for, starting with their next
    /// [`reset`](super::DrawList::reset). It has to be [`Subpixels::Unknown`] if anything happens to
    /// what is drawn before it is on the screen, in particular if the target is transparent.
    ///
    /// The order also has to be in the [`DrawData`](super::DrawData).
    pub fn set_subpixels(&mut self, subpixels: Subpixels) {
        self.has_stripes = self.usable(subpixels) != Subpixels::Unknown;
    }

    /// The same, unless the renderer has no use for it.
    pub(crate) fn usable(&self, subpixels: Subpixels) -> Subpixels {
        if self.can_use_stripes {
            subpixels
        } else {
            Subpixels::Unknown
        }
    }

    /// Chooses how text is smoothed unless a font or a text wants less.
    pub fn set_antialiasing(&mut self, antialiasing: Antialiasing) {
        self.antialiasing = antialiasing;
    }

    pub(crate) fn antialiasing(&self) -> Antialiasing {
        self.antialiasing
    }

    /// Chooses the font and the size of text for which none are given. In a
    /// [`Ui`](crate::Ui), these are the current ones.
    pub fn set_default_text(&mut self, font: FontId, size: f32) {
        self.default_text = (font, TextStyle::default(), size);
    }

    pub(crate) fn set_default_style(&mut self, style: TextStyle) {
        self.default_text.1 = style;
    }

    /// How far a tessellated curve may be from the real one, in physical pixels.
    ///
    /// # Panics
    ///
    /// Unless `max_error` is positive.
    pub fn set_curve_tessellation_max_error(&mut self, max_error: f32) {
        assert!(
            max_error > 0.0,
            "the curve tessellation error must be positive"
        );
        self.curve_max_error = max_error;
    }

    /// How far a tessellated circle may be from the real one, in physical pixels.
    ///
    /// # Panics
    ///
    /// Unless `max_error` is positive.
    pub fn set_circle_tessellation_max_error(&mut self, max_error: f32) {
        assert!(
            max_error > 0.0,
            "the circle tessellation error must be positive"
        );
        if self.circle_max_error == max_error {
            return;
        }
        self.shapes.clear();
        self.circle_max_error = max_error;
        for (radius, count) in self.segment_counts.iter_mut().enumerate() {
            *count = auto_segment_count(radius as f32, max_error) as u16;
        }
        self.arc_radius_cutoff = radius_for_segment_count(ARC_SAMPLES as u32, max_error);
    }

    /// The segments a full circle needs, by its radius in physical pixels.
    pub(super) fn circle_segment_count(&self, radius: f32) -> u32 {
        // Rounded up, to never reduce accuracy.
        match self.segment_counts.get(ceil(radius) as usize) {
            Some(&count) => u32::from(count),
            None => auto_segment_count(radius, self.circle_max_error),
        }
    }
}
