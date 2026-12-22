use super::changes::{self, Changes};
use super::list::{DrawCmd, Vertex};
use super::{DrawCallback, DrawList};
use crate::id::Id;
use crate::math::round::{ceil, floor};
use crate::math::{Rect, Vec2, vec2};
use crate::texture::TextureId;

/// The finished geometry of one draw list.
#[derive(Clone, Debug, Default)]
pub struct DrawBuffers {
    pub commands: Vec<DrawCmd>,
    pub indices: Vec<u16>,
    pub vertices: Vec<Vertex>,
    /// Whose it is, for the debug window.
    pub(crate) owner: ListOwner,
}

/// What a draw list is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ListOwner {
    /// One that the application made itself.
    #[default]
    Unknown,
    Window(Id),
    Background,
    Foreground,
    Dim,
}

impl DrawBuffers {
    pub(super) fn clear(&mut self) {
        self.commands.clear();
        self.indices.clear();
        self.vertices.clear();
    }
}

/// What a renderer can do, which decides what the core asks of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RendererCapabilities {
    /// The blend factors can differ between color channels, which LCD text needs.
    pub dual_source_blending: bool,
    /// The largest width and height of a texture.
    pub max_texture_size: u32,
}

/// In which order the red, green and blue stripes of a pixel are, from left to right. Knowing it lets
/// text have three times the horizontal resolution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Subpixels {
    /// They are not side by side, or in another order, or nobody knows. Text is smoothed without
    /// using them.
    #[default]
    Unknown,
    Rgb,
    Bgr,
}

/// How the coverage of text is adjusted to its color, so that it looks equally heavy in light
/// and dark. See `docs/text.md`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextGamma {
    /// The exponent of the display that is corrected for. 1 turns the correction off.
    pub gamma: f32,
    /// Extra weight for dark text, from 0 to 1.
    pub contrast: f32,
}

impl TextGamma {
    /// Uses coverage as it is.
    pub const OFF: Self = Self {
        gamma: 1.0,
        contrast: 0.0,
    };
}

impl Default for TextGamma {
    /// Text on a dark background gets a little heavier, and dark text stays as heavy as it is
    /// without correction.
    fn default() -> Self {
        Self {
            gamma: 1.4,
            contrast: 0.5,
        }
    }
}

/// A clip rectangle in physical pixels, relative to the render target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScissorRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl ScissorRect {
    /// The part of it that is in a target of this size, if there is any.
    pub fn within(self, [width, height]: [u32; 2]) -> Option<Self> {
        self.intersect(Self {
            x: 0,
            y: 0,
            width,
            height,
        })
    }

    /// What two of them have in common, if there is anything.
    pub fn intersect(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let end = |start: u32, len: u32| start.saturating_add(len);
        let right = end(self.x, self.width).min(end(other.x, other.width));
        let bottom = end(self.y, self.height).min(end(other.y, other.height));
        (x < right && y < bottom).then(|| Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

/// Everything a renderer needs to draw one viewport.
///
/// Ported from `ImDrawData`. Upstream points at the draw lists; this owns the geometry, so
/// that it can be sent to another thread. [`add_list`](Self::add_list) takes the buffers out
/// of a draw list and leaves it the ones from an earlier frame, which costs neither a copy
/// nor an allocation.
#[derive(Clone, Debug, Default)]
pub struct DrawData {
    /// Upper-left corner of the viewport, in logical pixels.
    pub pos: Vec2,
    /// Size of the viewport, in logical pixels.
    pub size: Vec2,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// Stays as it is from frame to frame.
    pub text_gamma: TextGamma,
    /// Of what is drawn to. Only the order matters here: whether text makes use of it has been
    /// decided when it was drawn.
    pub subpixels: Subpixels,
    /// Back to front.
    lists: Vec<DrawBuffers>,
    /// Buffers of earlier frames, the first list's on top.
    spare: Vec<DrawBuffers>,
    /// How many of `spare` are of the last frame, and have not been taken by the same list of this one.
    /// They are on top.
    previous: usize,
    tracks_changes: bool,
    changes: Changes,
    /// What the last picture was made with, if that is known.
    last_look: Option<(TextGamma, Subpixels)>,
}

impl DrawData {
    /// Lets everything count as changed in the next picture.
    pub fn forget_last(&mut self) {
        self.last_look = None;
    }

    /// Drops the previous frame's geometry and describes the viewport of the next.
    pub fn begin(&mut self, pos: impl Into<Vec2>, size: impl Into<Vec2>, scale: f32) {
        let (pos, size) = (pos.into(), size.into());
        let is_same = (self.pos, self.size, self.scale) == (pos, size, scale);
        (self.pos, self.size, self.scale) = (pos, size, scale);
        // Reversed, so that each list gets back buffers of the size it needed before.
        self.previous = self.lists.len();
        self.spare.extend(self.lists.drain(..).rev());
        self.changes = if self.tracks_changes && is_same && self.last_look.is_some() {
            Changes::NOTHING
        } else {
            Changes::EVERYTHING
        };
    }

    /// Whether to find out what is different in each picture. See [`changes`](Self::changes).
    pub fn track_changes(&mut self, track: bool) {
        if self.tracks_changes != track {
            self.tracks_changes = track;
            self.last_look = None;
        }
    }

    /// Takes a list's geometry and leaves the list empty. Lists are drawn in the order they
    /// are added.
    pub fn add_list(&mut self, list: &mut DrawList) {
        list.pop_unused_cmd();
        if !list.buffers.commands.is_empty() {
            let spare = if self.changes.is_everything() {
                self.previous = self.previous.saturating_sub(1);
                self.spare.pop().unwrap_or_default()
            } else {
                self.compare_with_last(&list.buffers)
            };
            self.lists.push(std::mem::replace(&mut list.buffers, spare));
        }
        list.clear_buffers();
    }

    /// Notes how a list is different from what it was in the last frame, and returns its buffers from
    /// then.
    fn compare_with_last(&mut self, list: &DrawBuffers) -> DrawBuffers {
        let previous = self.spare[self.spare.len() - self.previous..].iter();
        let depth = previous.rev().position(|old| old.owner == list.owner);
        let place = match depth {
            Some(depth) => {
                self.previous -= 1;
                Some(self.spare.len() - 1 - depth)
            }
            // Not one that another list may still have to be compared with.
            None => (self.spare.len() - self.previous).checked_sub(1),
        };
        let spare = place.map_or_else(DrawBuffers::default, |place| self.spare.remove(place));

        let mut found = std::mem::take(&mut self.changes);
        let mut add = |area| found.add_area(self.whole_pixels(area));
        match depth {
            Some(0) => changes::compare(&spare, list, &mut add),
            // It has been moved in front of others, or they are gone.
            Some(_) => {
                changes::add_all(&spare, &mut add);
                changes::add_all(list, &mut add);
            }
            None => changes::add_all(list, &mut add),
        }
        self.changes = found;
        spare
    }

    /// Has to be called once everything is there, for [`changes`](Self::changes) to be known. That is
    /// done for what a [`Context`](crate::Context) draws. `is_still` tells for a texture of the
    /// application whether its content is the same as in the last frame. If `has_new_textures`, there
    /// are requests to change others, so that nothing is known.
    pub fn finish(&mut self, has_new_textures: bool, is_still: impl Fn(TextureId) -> bool) {
        let look = (self.text_gamma, self.subpixels);
        if self.last_look != Some(look) || has_new_textures {
            self.changes = Changes::EVERYTHING;
        }
        self.last_look = self.tracks_changes.then_some(look);
        if self.changes.is_everything() {
            return;
        }
        let mut found = std::mem::take(&mut self.changes);
        let mut add = |area| found.add_area(self.whole_pixels(area));
        for gone in &self.spare[self.spare.len() - self.previous..] {
            changes::add_all(gone, &mut add);
        }
        let is_unknown = |cmd: &DrawCmd| match (&cmd.callback, cmd.texture) {
            (Some(DrawCallback::Custom(_)), _) => true,
            (Some(DrawCallback::ResetRenderState), _) => false,
            (None, texture @ TextureId::User(_)) => !is_still(texture),
            (None, TextureId::Managed(_)) => false,
        };
        for list in &self.lists {
            changes::add_unknown(list, is_unknown, &mut add);
        }
        self.changes = found;
    }

    /// Which parts are not the same as in the last picture. If that is [nothing](Changes::is_nothing),
    /// there is no need to draw it and to show it again, and a renderer that still has the last one
    /// can draw only what is different.
    ///
    /// It is always everything unless [`track_changes`](Self::track_changes) was called, which
    /// [`Config::track_changes`](crate::Config::track_changes) does. If a picture is not drawn, its
    /// changes are missing from the next one. [`Context::draw_everything`] takes care of that.
    ///
    /// [`Context::draw_everything`]: crate::Context::draw_everything
    pub fn changes(&self) -> &Changes {
        &self.changes
    }

    /// The physical pixels that a rectangle touches, cut off where the viewport ends.
    fn whole_pixels(&self, area: Rect) -> Rect {
        // The tolerance keeps rounding errors from adding a row of pixels.
        const TOLERANCE: f32 = 1.0 / 64.0;
        let area = area.intersect(Rect::from_min_size(self.pos, self.size));
        let min = (area.min - self.pos) * self.scale + Vec2::splat(TOLERANCE);
        let max = (area.max - self.pos) * self.scale - Vec2::splat(TOLERANCE);
        Rect {
            min: self.pos + vec2(floor(min.x), floor(min.y)) / self.scale,
            max: self.pos + vec2(ceil(max.x), ceil(max.y)) / self.scale,
        }
    }

    /// The geometry to draw, back to front.
    pub fn lists(&self) -> &[DrawBuffers] {
        &self.lists
    }

    pub fn total_vertices(&self) -> usize {
        self.lists.iter().map(|list| list.vertices.len()).sum()
    }

    pub fn total_indices(&self) -> usize {
        self.lists.iter().map(|list| list.indices.len()).sum()
    }

    /// The size of the render target in physical pixels.
    pub fn target_size(&self) -> [u32; 2] {
        let size = (self.size * self.scale).round();
        [size.x as u32, size.y as u32]
    }

    /// Converts a command's clip rectangle to the pixels it stands for, or `None` when
    /// there is nothing left to draw. Edges go to the nearest pixel boundary, and everything
    /// outside the target is cut off, as graphics APIs require.
    pub fn scissor(&self, clip_rect: Rect) -> Option<ScissorRect> {
        let [width, height] = self.target_size();
        let min = ((clip_rect.min - self.pos) * self.scale).round();
        let max = ((clip_rect.max - self.pos) * self.scale).round();
        // The casts saturate, which takes care of negative values.
        let (x0, y0) = (min.x as u32, min.y as u32);
        let (x1, y1) = ((max.x as u32).min(width), (max.y as u32).min(height));
        (x0 < x1 && y0 < y1).then(|| ScissorRect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scissor_is_cut_to_the_target() {
        let mut data = DrawData::default();
        data.begin([100.0, 0.0], [50.0, 40.0], 2.0);
        assert_eq!(data.target_size(), [100, 80]);
        assert_eq!(
            data.scissor(Rect::new([90.0, 10.0], [120.0, 20.2])),
            Some(ScissorRect {
                x: 0,
                y: 20,
                width: 40,
                height: 20
            })
        );
        assert_eq!(
            data.scissor(Rect::EVERYTHING),
            Some(ScissorRect {
                x: 0,
                y: 0,
                width: 100,
                height: 80
            })
        );
        assert_eq!(data.scissor(Rect::new([0.0, 0.0], [100.0, 40.0])), None);
        assert_eq!(data.scissor(Rect::NOTHING), None);
    }

    #[test]
    fn scissor_is_cut_to_a_smaller_target() {
        let rect = ScissorRect {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        };
        assert_eq!(rect.within([100, 100]), Some(rect));
        let cut = ScissorRect { width: 15, ..rect };
        assert_eq!(rect.within([25, 100]), Some(cut));
        assert_eq!(rect.within([10, 100]), None);
        assert_eq!(rect.within([100, 5]), None);
        let other = ScissorRect { x: 30, ..rect };
        assert_eq!(
            rect.intersect(other),
            Some(ScissorRect { width: 10, ..other })
        );
        assert_eq!(rect.intersect(ScissorRect { x: 40, ..rect }), None);
    }
}
