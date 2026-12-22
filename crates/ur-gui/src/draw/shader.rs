//! The shader every renderer uses, so that they all produce the same pixels.
//!
//! It is written once, in WGSL, and comes with two ways to pass what it needs. All variants
//! have the entry points `vertex_main` and `fragment_main`, and their vertex attributes are
//! the fields of [`Vertex`](super::Vertex), in order.
//!
//! The WGSL variants use uniforms:
//!
//! | Group | Binding | Contents |
//! | --- | --- | --- |
//! | 0 | 0 | Uniform [`ViewportInfo`]. |
//! | 0 | 1 | A bilinear sampler that clamps to the edge. |
//! | 1 | 0 | The texture. |
//! | 1 | 1 | Uniform [`TextureInfo`]. |
//!
//! The SPIR-V variants, compiled from the same source for Vulkan 1.0, use push constants in
//! both stages: [`ViewportInfo`] at offset 0 and [`TextureInfo`] at [`TEXTURE_INFO_OFFSET`].
//!
//! | Set | Binding | Contents |
//! | --- | --- | --- |
//! | 0 | 0 | The texture, as a sampled image. |
//! | 0 | 1 | A bilinear sampler that clamps to the edge. |
//!
//! There are two variants of each, for devices with and without dual-source blending.

use super::{DrawData, Subpixels};
use crate::texture::{TextureFormat, TextureId, TextureKind};

macro_rules! dual_source {
    ($bindings:literal) => {
        concat!(
            "enable dual_source_blending;\n",
            include_str!($bindings),
            include_str!("shader/common.wgsl"),
            include_str!("shader/dual_source.wgsl"),
        )
    };
}

macro_rules! single_source {
    ($bindings:literal) => {
        concat!(
            include_str!($bindings),
            include_str!("shader/common.wgsl"),
            include_str!("shader/single_source.wgsl"),
        )
    };
}

/// WGSL for devices with dual-source blending. Blend with the factors `One` and
/// `OneMinusSrc1` for color, and `One` and `OneMinusSrc1Alpha` for alpha.
pub const WGSL_DUAL_SOURCE: &str = dual_source!("shader/bindings_uniform.wgsl");

/// WGSL for all other devices. Blend with the factors `One` and `OneMinusSrcAlpha`. Coverage
/// that differs between the color channels, as LCD text has, is not drawn correctly.
pub const WGSL_SINGLE_SOURCE: &str = single_source!("shader/bindings_uniform.wgsl");

/// SPIR-V for devices with dual-source blending. Blend like [`WGSL_DUAL_SOURCE`].
pub const SPIRV_DUAL_SOURCE: &[u32] = &words::<{ DUAL_SOURCE_BYTES.len() / 4 }>(DUAL_SOURCE_BYTES);

/// SPIR-V for all other devices. Blend like [`WGSL_SINGLE_SOURCE`].
pub const SPIRV_SINGLE_SOURCE: &[u32] =
    &words::<{ SINGLE_SOURCE_BYTES.len() / 4 }>(SINGLE_SOURCE_BYTES);

/// Where [`TextureInfo`] is in the push constants of the SPIR-V variants, in bytes.
pub const TEXTURE_INFO_OFFSET: u32 = size_of::<ViewportInfo>() as u32;

const DUAL_SOURCE_BYTES: &[u8] = include_bytes!("shader/dual_source.spv");
const SINGLE_SOURCE_BYTES: &[u8] = include_bytes!("shader/single_source.spv");

/// SPIR-V consists of 32-bit words, while included files are bytes without alignment.
const fn words<const LEN: usize>(bytes: &[u8]) -> [u32; LEN] {
    let (chunks, rest) = bytes.as_chunks::<4>();
    assert!(rest.is_empty());
    let mut words = [0; LEN];
    let mut i = 0;
    while i < LEN {
        words[i] = u32::from_le_bytes(chunks[i]);
        i += 1;
    }
    words
}

/// What the shader has to know about the viewport: 32 bytes, with explicit padding. With the
/// feature `bytemuck` it can be cast to bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytemuck", derive(bytemuck::Pod, bytemuck::Zeroable))]
pub struct ViewportInfo {
    /// From logical pixels to clip space: `position * scale + offset`.
    scale: [f32; 2],
    offset: [f32; 2],
    /// [`TextGamma`](super::TextGamma).
    gamma: f32,
    contrast: f32,
    /// 1 if the stripes of a pixel are blue, green and red.
    is_bgr: u32,
    padding: f32,
}

impl ViewportInfo {
    /// For APIs where the Y axis of clip space points up: WebGPU, Direct3D, Metal and OpenGL.
    pub fn y_up(data: &DrawData) -> Self {
        let mut info = Self::y_down(data);
        info.scale[1] = -info.scale[1];
        info.offset[1] = -info.offset[1];
        info
    }

    /// For Vulkan, where it points down.
    pub fn y_down(data: &DrawData) -> Self {
        // From the rounded size, so that a logical pixel is exactly `scale` physical ones.
        let [width, height] = data.target_size().map(|side| side as f32);
        let scale = [2.0 * data.scale / width, 2.0 * data.scale / height];
        Self {
            scale,
            offset: [-1.0 - data.pos.x * scale[0], -1.0 - data.pos.y * scale[1]],
            gamma: data.text_gamma.gamma,
            contrast: data.text_gamma.contrast,
            is_bgr: (data.subpixels == Subpixels::Bgr).into(),
            padding: 0.0,
        }
    }
}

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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use naga::back::spv;
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    use super::*;

    fn compile(source: &str) -> Vec<u8> {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
        let capabilities = Capabilities::IMMEDIATES | Capabilities::DUAL_SOURCE_BLENDING;
        let info = Validator::new(ValidationFlags::all(), capabilities)
            .validate(&module)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
        let options = spv::Options {
            lang_version: (1, 0),
            // No names, which differ between debug and release builds, and no flipped Y axis.
            flags: spv::WriterFlags::empty(),
            ..Default::default()
        };
        let words = spv::write_vec(&module, &info, &options, None).unwrap();
        words.into_iter().flat_map(u32::to_le_bytes).collect()
    }

    /// The SPIR-V is checked in, so that no application has to compile it.
    /// `UPDATE_SPIRV=1 cargo test -p ur-gui spirv` writes it anew.
    #[test]
    fn spirv_is_up_to_date() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/draw/shader");
        for (name, source, current) in [
            (
                "dual_source.spv",
                dual_source!("shader/bindings_push_constant.wgsl"),
                DUAL_SOURCE_BYTES,
            ),
            (
                "single_source.spv",
                single_source!("shader/bindings_push_constant.wgsl"),
                SINGLE_SOURCE_BYTES,
            ),
        ] {
            let compiled = compile(source);
            if std::env::var_os("UPDATE_SPIRV").is_some() {
                std::fs::write(directory.join(name), compiled).unwrap();
            } else {
                assert!(
                    compiled == current,
                    "{name} is not what the WGSL compiles to. Run with UPDATE_SPIRV=1"
                );
            }
        }
    }

    #[test]
    fn viewport_maps_corners_to_clip_space() {
        let mut data = DrawData::default();
        data.begin([300.0, -200.0], [60.0, 40.0], 1.5);
        let map = |info: ViewportInfo, pos: [f32; 2]| {
            [0, 1].map(|i| (pos[i] * info.scale[i] + info.offset[i]).round())
        };
        let (down, up) = (ViewportInfo::y_down(&data), ViewportInfo::y_up(&data));
        assert_eq!(map(down, [300.0, -200.0]), [-1.0, -1.0]);
        assert_eq!(map(down, [360.0, -160.0]), [1.0, 1.0]);
        assert_eq!(map(up, [300.0, -200.0]), [-1.0, 1.0]);
        assert_eq!(map(up, [360.0, -160.0]), [1.0, -1.0]);
    }
}
