//! Vectors, rectangles, colors, fixed-point numbers and plane geometry.
//!
//! Ported from `imgui_internal.h` ("Generic helpers") and `imgui.cpp` ("MISC
//! HELPERS/UTILITIES", geometry and color functions).

mod color;
mod dir;
mod fixed;
pub mod geometry;
mod pixel;
mod rect;
pub(crate) mod round;
mod vec2;

pub use color::Color;
pub use dir::Dir;
pub use fixed::F26Dot6;
pub(crate) use pixel::PixelGrid;
pub use rect::Rect;
pub use vec2::{Vec2, vec2};
