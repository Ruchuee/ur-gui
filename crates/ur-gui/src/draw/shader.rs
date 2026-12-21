//! The shader every renderer uses, so that they all produce the same pixels.
//!
//! Both variants have the entry points `vertex_main` and `fragment_main` and the same
//! bindings:
//!
//! | Group | Binding | Contents |
//! | --- | --- | --- |
//! | 0 | 0 | Uniform `Viewport`: `scale` and `offset`, two `vec2<f32>`, from logical pixels to clip space, then [`TextGamma`](super::TextGamma) as two `f32`, padded to 32 bytes. |
//! | 0 | 1 | A bilinear sampler that clamps to the edge. |
//! | 1 | 0 | The texture. |
//! | 1 | 1 | Uniform [`TextureInfo`]. |
//!
//! The vertex attributes are the fields of [`Vertex`](super::Vertex), in order.

use crate::texture::{TextureFormat, TextureId, TextureKind};

/// WGSL for devices with dual-source blending. Blend with the factors `One` and
/// `OneMinusSrc1` for color, and `One` and `OneMinusSrc1Alpha` for alpha.
pub const WGSL_DUAL_SOURCE: &str = concat!(
    "enable dual_source_blending;\n",
    include_str!("shader/common.wgsl"),
    include_str!("shader/dual_source.wgsl"),
);

/// WGSL for all other devices. Blend with the factors `One` and `OneMinusSrcAlpha`. Coverage
/// that differs between the color channels, as LCD text has, is not drawn correctly.
pub const WGSL_SINGLE_SOURCE: &str = concat!(
    include_str!("shader/common.wgsl"),
    include_str!("shader/single_source.wgsl"),
);

/// What the shader has to know about a texture: 16 bytes, without padding. With the feature
/// `bytemuck` it can be cast to bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytemuck", derive(bytemuck::Pod, bytemuck::Zeroable))]
pub struct TextureInfo {
    /// How to read the texels: 0 for coverage in the red channel, 1 for coverage per color
    /// channel, 2 for color.
    kind: u32,
    /// 1 if negated texture coordinates stand for text.
    has_text: u32,
    /// Turns the coordinates of vertices into those of the graphics API.
    uv_scale: [f32; 2],
}

impl TextureInfo {
    pub fn new(id: TextureId, size: [u32; 2], format: TextureFormat, kind: TextureKind) -> Self {
        let is_managed = matches!(id, TextureId::Managed(_));
        Self {
            kind: match (kind, format) {
                (TextureKind::Coverage, TextureFormat::R8) => 0,
                (TextureKind::Coverage, TextureFormat::Rgba8) => 1,
                (TextureKind::Color, _) => 2,
            },
            has_text: is_managed.into(),
            uv_scale: if is_managed {
                size.map(|side| 1.0 / side as f32)
            } else {
                [1.0; 2]
            },
        }
    }
}
