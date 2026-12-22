//! Turns shapes into indexed triangles.
//!
//! Ported from `imgui_draw.cpp` ("ImDrawList", "ImTriangulator", "ImDrawListSplitter",
//! "ImDrawData", "Helpers ShadeVertsXXX functions" and the baked textures of
//! "ImFontAtlasBuilder"). The design is described in `docs/rendering.md`.
//!
//! - A [`DrawList`] is what a renderer consumes: vertices, indices and draw commands.
//! - [`DrawShared`] holds what all lists have in common: lookup tables, tolerances, the fonts
//!   and the atlas with glyphs and prerendered lines and corners.
//! - A [`Painter`] borrows one of each and has the drawing methods.
//! - [`DrawData`] collects the finished lists of a viewport.
//!
//! ```
//! use ur_gui::draw::{DrawData, DrawList, DrawShared, Painter};
//! use ur_gui::math::{Color, Rect};
//!
//! let mut shared = DrawShared::new();
//! let mut list = DrawList::new(&shared, 1.0);
//!
//! let mut p = Painter::new(&mut list, &mut shared);
//! let rect = Rect::new([10.0, 10.0], [110.0, 40.0]);
//! p.rect(rect).rounding(4.0).fill(Color::hex(0x4296FA));
//! p.rect(rect).rounding(4.0).stroke(Color::WHITE, 1.0);
//! p.line([10.0, 60.0], [110.0, 60.0]).stroke(Color::WHITE, 2.0);
//! p.text([16.0, 12.0], "Hello").size(16.0).fill(Color::WHITE);
//!
//! let mut data = DrawData::default();
//! data.begin([0.0, 0.0], [200.0, 100.0], 1.0);
//! data.add_list(&mut list);
//! ```

mod arc;
mod baked;
mod data;
mod fill;
mod helpers;
mod list;
mod painter;
mod path;
mod rect;
pub mod shader;
mod shapes;
mod shared;
mod splitter;
mod stroke;
mod text;
mod triangulate;

pub use data::{DrawBuffers, DrawData, RendererCapabilities, ScissorRect, TextGamma};
pub use helpers::ArrowShape;
pub use list::{DrawCallback, DrawCmd, DrawList, Vertex};
pub use painter::{Channels, Painter};
pub use path::Path;
pub use shapes::{Image, ImageQuad, Shape};
pub use shared::DrawShared;
pub(crate) use splitter::Splitter;
pub use text::Text;

use crate::math::Color;

bitflags::bitflags! {
    /// How shapes are drawn, for a whole list or a scope of it. See [`Painter::with_flags`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct DrawFlags: u8 {
        /// Smooth the edges of filled shapes.
        const ANTI_ALIASED_FILL = 1 << 0;
        /// Smooth the sides of lines and outlines.
        const ANTI_ALIASED_LINES = 1 << 1;
        /// Smooth the ends of lines too. Only matters for lines that are not axis-aligned or
        /// not on pixel boundaries, and costs extra vertices. Needs `ANTI_ALIASED_LINES`.
        const ANTI_ALIASED_LINE_ENDS = 1 << 2;
        /// Draw small rounded corners from prerendered textures, which takes fewer triangles
        /// than tessellating them.
        const BAKED_CORNERS = 1 << 3;
    }
}

impl Default for DrawFlags {
    fn default() -> Self {
        Self::ANTI_ALIASED_FILL | Self::ANTI_ALIASED_LINES | Self::BAKED_CORNERS
    }
}

bitflags::bitflags! {
    /// Corners of a rectangle.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Corners: u8 {
        const TOP_LEFT = 1 << 0;
        const TOP_RIGHT = 1 << 1;
        const BOTTOM_RIGHT = 1 << 2;
        const BOTTOM_LEFT = 1 << 3;
        const TOP = Self::TOP_LEFT.bits() | Self::TOP_RIGHT.bits();
        const BOTTOM = Self::BOTTOM_LEFT.bits() | Self::BOTTOM_RIGHT.bits();
        const LEFT = Self::TOP_LEFT.bits() | Self::BOTTOM_LEFT.bits();
        const RIGHT = Self::TOP_RIGHT.bits() | Self::BOTTOM_RIGHT.bits();
        const ALL = Self::TOP.bits() | Self::BOTTOM.bits();
    }
}

/// What the inside of a shape is filled with.
///
/// Gradients will be further variants; `Color` converts into the only one there is so far.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    Solid(Color),
}

impl From<Color> for Fill {
    #[inline]
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

/// Where a stroke lies relative to the outline it follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrokePosition {
    /// Entirely inside. The default for closed shapes and for horizontal and vertical lines,
    /// where "inside" is below and to the right.
    Inside,
    /// Half inside, half outside. The default for lines, curves and paths.
    Center,
    /// Like `Center`, with an odd pixel going inside instead of being split. An
    /// axis-aligned outline on pixel boundaries stays sharp at any whole thickness.
    CenterBiased,
    /// Entirely outside.
    Outside,
}

/// The options of a stroke besides its color and thickness.
#[derive(Clone, Copy, Debug, Default)]
struct StrokeOptions {
    /// `None` takes the default of the shape.
    position: Option<StrokePosition>,
    closed: bool,
    /// Mitered corners only, without checking for ones too sharp for it.
    miter: bool,
    /// Extend the ends by half the thickness.
    square_caps: bool,
    anti_aliased_ends: bool,
}

impl StrokeOptions {
    fn closed_miter(position: StrokePosition) -> Self {
        Self {
            position: Some(position),
            closed: true,
            miter: true,
            ..Self::default()
        }
    }

    fn or_position(self, default: StrokePosition) -> Self {
        Self {
            position: Some(self.position.unwrap_or(default)),
            ..self
        }
    }
}
