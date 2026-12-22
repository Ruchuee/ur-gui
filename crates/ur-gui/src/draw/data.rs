use super::DrawList;
use super::list::{DrawCmd, Vertex};
use crate::id::Id;
use crate::math::{Rect, Vec2};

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
        let width = self.width.min(width.saturating_sub(self.x));
        let height = self.height.min(height.saturating_sub(self.y));
        (width > 0 && height > 0).then_some(Self {
            width,
            height,
            ..self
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
}

impl DrawData {
    /// Drops the previous frame's geometry and describes the viewport of the next.
    pub fn begin(&mut self, pos: impl Into<Vec2>, size: impl Into<Vec2>, scale: f32) {
        self.pos = pos.into();
        self.size = size.into();
        self.scale = scale;
        // Reversed, so that each list gets back buffers of the size it needed before.
        self.spare.extend(self.lists.drain(..).rev());
    }

    /// Takes a list's geometry and leaves the list empty. Lists are drawn in the order they
    /// are added.
    pub fn add_list(&mut self, list: &mut DrawList) {
        list.pop_unused_cmd();
        if !list.buffers.commands.is_empty() {
            let spare = self.spare.pop().unwrap_or_default();
            self.lists.push(std::mem::replace(&mut list.buffers, spare));
        }
        list.clear_buffers();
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
    }
}
