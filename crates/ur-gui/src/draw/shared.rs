use super::DrawFlags;
use super::arc::{ARC_SAMPLES, auto_segment_count, radius_for_segment_count};
use super::baked::{self, BakedUvs};
use super::triangulate::Triangulator;
use crate::math::{Rect, Vec2};
use crate::texture::{TextureData, TextureFormat, TextureId, TextureKind};

/// Radii below this have their segment count precomputed.
const CACHED_RADII: usize = 64;

/// What all draw lists of a context have in common: lookup tables, tessellation tolerances,
/// scratch buffers and the texture with prerendered lines and corners.
///
/// Ported from `ImDrawListSharedData`.
#[derive(Debug)]
pub struct DrawShared {
    pub(super) texture: TextureData,
    pub(super) uvs: BakedUvs,
    pub(super) initial_flags: DrawFlags,
    /// The clip rectangle of a list before any is pushed.
    pub(super) full_clip_rect: Rect,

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

    // Scratch buffers, kept so that drawing does not allocate.
    pub(super) merged_points: Vec<Vec2>,
    pub(super) normals: Vec<Vec2>,
    pub(super) lengths_sq: Vec<f32>,
    pub(super) triangulator: Triangulator,
}

impl Default for DrawShared {
    fn default() -> Self {
        Self::new()
    }
}

impl DrawShared {
    pub fn new() -> Self {
        let mut texture = TextureData::new(
            TextureId::Managed(0),
            baked::SIZE,
            TextureFormat::R8,
            TextureKind::Coverage,
        );
        let uvs = baked::bake(&mut texture, [0, 0]);
        let mut shared = Self {
            texture,
            uvs,
            initial_flags: DrawFlags::default(),
            full_clip_rect: Rect::new([-8192.0, -8192.0], [8192.0, 8192.0]),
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
            triangulator: Triangulator::default(),
        };
        shared.set_circle_tessellation_max_error(baked::CIRCLE_MAX_ERROR);
        shared
    }

    /// The texture shapes are drawn with. Its requests have to reach the renderer.
    pub fn texture(&mut self) -> &mut TextureData {
        &mut self.texture
    }

    /// Where in [`texture`](Self::texture) to find full coverage, for custom geometry.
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
        self.circle_max_error = max_error;
        for (radius, count) in self.segment_counts.iter_mut().enumerate() {
            *count = auto_segment_count(radius as f32, max_error) as u16;
        }
        self.arc_radius_cutoff = radius_for_segment_count(ARC_SAMPLES as u32, max_error);
    }

    /// The segments a full circle needs, by its radius in physical pixels.
    pub(super) fn circle_segment_count(&self, radius: f32) -> u32 {
        // Rounded up, to never reduce accuracy.
        match self.segment_counts.get(radius.ceil() as usize) {
            Some(&count) => u32::from(count),
            None => auto_segment_count(radius, self.circle_max_error),
        }
    }
}
