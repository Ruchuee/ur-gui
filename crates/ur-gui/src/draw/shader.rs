//! The shader every renderer uses, so that they all produce the same pixels.
//!
//! Both variants have the entry points `vertex_main` and `fragment_main` and the same
//! bindings:
//!
//! | Group | Binding | Contents |
//! | --- | --- | --- |
//! | 0 | 0 | Uniform `Viewport`: `scale` and `offset`, two `vec2<f32>`, from logical pixels to clip space. |
//! | 0 | 1 | A bilinear sampler that clamps to the edge. |
//! | 1 | 0 | The texture. |
//! | 1 | 1 | Uniform `TextureInfo`: a `u32`, the texture's [`shader_kind`], padded to 16 bytes. |
//!
//! The vertex attributes are the fields of [`Vertex`](super::Vertex), in order.

use crate::texture::{TextureFormat, TextureKind};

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

/// The number by which the shader knows how to read a texture.
pub const fn shader_kind(format: TextureFormat, kind: TextureKind) -> u32 {
    match (kind, format) {
        (TextureKind::Coverage, TextureFormat::R8) => 0,
        (TextureKind::Coverage, TextureFormat::Rgba8) => 1,
        (TextureKind::Color, _) => 2,
    }
}
