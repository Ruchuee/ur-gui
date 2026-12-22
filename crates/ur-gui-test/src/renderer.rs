use std::collections::HashMap;

use ur_gui::draw::{DrawData, ScissorRect, Subpixels, TextGamma, Vertex};
use ur_gui::math::{Vec2, vec2};
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRequest};

use crate::Image;

/// Vertex positions are rounded to this fraction of a pixel, like GPUs do. Whether a pixel is
/// covered is then decided in integers, so that triangles sharing an edge never leave a gap
/// or draw a pixel twice.
const SUBPIXELS: f32 = 256.0;

struct Texture {
    size: [u32; 2],
    format: TextureFormat,
    kind: TextureKind,
    pixels: Vec<u8>,
    /// Belongs to ur-gui: texture coordinates are in texels, and negated for text.
    managed: bool,
}

/// Draws [`DrawData`] on the CPU, as specified in `docs/rendering.md`.
#[derive(Default)]
pub struct SoftwareRenderer {
    textures: HashMap<TextureId, Texture>,
}

impl std::fmt::Debug for SoftwareRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftwareRenderer")
            .field("textures", &self.textures.len())
            .finish()
    }
}

impl SoftwareRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates, updates and destroys textures.
    ///
    /// # Panics
    ///
    /// If a request breaks the contract: it refers to a texture that does not exist, creates
    /// one that does, or carries the wrong number of pixels.
    pub fn apply(&mut self, request: &TextureRequest) {
        match request {
            TextureRequest::Create {
                id,
                size,
                format,
                kind,
                pixels,
            } => {
                assert_eq!(
                    pixels.len(),
                    size[0] as usize * size[1] as usize * format.bytes_per_pixel()
                );
                let texture = Texture {
                    size: *size,
                    format: *format,
                    kind: *kind,
                    pixels: pixels.to_vec(),
                    managed: matches!(id, TextureId::Managed(_)),
                };
                let previous = self.textures.insert(*id, texture);
                assert!(previous.is_none(), "{id:?} already exists");
            }
            TextureRequest::Update { id, rect, pixels } => {
                let texture = self
                    .textures
                    .get_mut(id)
                    .unwrap_or_else(|| panic!("no {id:?}"));
                assert!(
                    rect.x + rect.width <= texture.size[0]
                        && rect.y + rect.height <= texture.size[1]
                );
                let bpp = texture.format.bytes_per_pixel();
                let row_len = rect.width as usize * bpp;
                assert_eq!(pixels.len(), row_len * rect.height as usize);
                for (row, source) in pixels.chunks_exact(row_len).enumerate() {
                    let start = ((rect.y as usize + row) * texture.size[0] as usize
                        + rect.x as usize)
                        * bpp;
                    texture.pixels[start..start + row_len].copy_from_slice(source);
                }
            }
            TextureRequest::Destroy { id } => {
                assert!(self.textures.remove(id).is_some(), "no {id:?}");
            }
        }
    }

    /// Draws on top of `target`, which has to have the size that the data asks for.
    ///
    /// # Panics
    ///
    /// If the data breaks the contract, or if it uses a callback, which this renderer has no
    /// use for.
    pub fn render(&self, data: &DrawData, target: &mut Image) {
        assert_eq!([target.width, target.height], data.target_size());
        for list in data.lists() {
            let mut next_index = 0;
            for cmd in &list.commands {
                assert!(cmd.callback.is_none(), "callbacks are not supported");
                assert_eq!(cmd.first_index, next_index, "commands have to be in order");
                assert!(cmd.index_count.is_multiple_of(3));
                next_index += cmd.index_count;

                let texture = self
                    .textures
                    .get(&cmd.texture)
                    .unwrap_or_else(|| panic!("no {:?}", cmd.texture));
                let Some(scissor) = data.scissor(cmd.clip_rect) else {
                    continue;
                };
                let indices = &list.indices[cmd.first_index as usize..next_index as usize];
                for triangle in indices.as_chunks::<3>().0 {
                    let vertices = triangle
                        .map(|i| list.vertices[cmd.base_vertex as usize + usize::from(i)])
                        .map(|v| Vertex {
                            pos: (v.pos - data.pos) * data.scale,
                            ..v
                        });
                    let text = (data.text_gamma, data.subpixels == Subpixels::Bgr);
                    draw_triangle(target, scissor, texture, vertices, text);
                }
            }
            assert_eq!(
                next_index as usize,
                list.indices.len(),
                "indices without a command"
            );
        }
    }
}

fn draw_triangle(
    target: &mut Image,
    scissor: ScissorRect,
    texture: &Texture,
    v: [Vertex; 3],
    text: (TextGamma, bool),
) {
    let mut v = v;
    assert!(
        v.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()),
        "{v:?}"
    );
    let to_fixed = |p: Vec2| [p.x, p.y].map(|c| (c * SUBPIXELS).round() as i64);
    let mut p = v.map(|v| to_fixed(v.pos));
    let edge = |a: [i64; 2], b: [i64; 2], c: [i64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    // Both sides of a triangle are drawn.
    let mut area = edge(p[0], p[1], p[2]);
    if area == 0 {
        return;
    }
    if area < 0 {
        v.swap(1, 2);
        p.swap(1, 2);
        area = -area;
    }

    // A pixel is covered when its center is inside. A center exactly on an edge belongs to
    // the triangle whose left or top edge it is.
    let sides = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let bias = sides.map(|(a, b)| {
        let top_left = b[1] < a[1] || (a[1] == b[1] && b[0] > a[0]);
        if top_left { 0 } else { -1 }
    });

    let subpixels = SUBPIXELS as i64;
    let range = |axis: usize, start: u32, len: u32| {
        let min = p
            .iter()
            .map(|p| p[axis])
            .min()
            .unwrap_or(0)
            .div_euclid(subpixels);
        let max = p
            .iter()
            .map(|p| p[axis])
            .max()
            .unwrap_or(0)
            .div_euclid(subpixels)
            + 1;
        let (start, end) = (i64::from(start), i64::from(start + len));
        min.clamp(start, end) as u32..max.clamp(start, end) as u32
    };
    let (columns, rows) = (
        range(0, scissor.x, scissor.width),
        range(1, scissor.y, scissor.height),
    );
    for y in rows {
        for x in columns.clone() {
            let center = [x, y].map(|c| i64::from(c) * subpixels + subpixels / 2);
            let weights = sides.map(|(a, b)| edge(a, b, center));
            if (0..3).any(|i| weights[i] + bias[i] < 0) {
                continue;
            }
            let weights = weights.map(|w| w as f32 / area as f32);
            let mix = |value: fn(&Vertex) -> f32| -> f32 {
                (0..3).map(|i| weights[i] * value(&v[i])).sum()
            };
            let uv = vec2(mix(|v| v.uv.x), mix(|v| v.uv.y));
            let color = [
                mix(|v| f32::from(v.color[0])),
                mix(|v| f32::from(v.color[1])),
                mix(|v| f32::from(v.color[2])),
                mix(|v| f32::from(v.color[3])),
            ]
            .map(|c| c / 255.0);
            let (source, mask) = shade(texture, uv, color, text);
            target.set(x, y, blend(target.get(x, y), source, mask));
        }
    }
}

/// The fragment shader: what to add to the target, and how much of the target to remove, per
/// channel. The fourth component is for the target's alpha.
fn shade(
    texture: &Texture,
    uv: Vec2,
    [r, g, b, a]: [f32; 4],
    (gamma, is_bgr): (TextGamma, bool),
) -> ([f32; 4], [f32; 4]) {
    let is_text = texture.managed && uv.x < 0.0;
    let texel = sample(texture, if is_text { -uv } else { uv });
    match texture.kind {
        TextureKind::Coverage => {
            let mut coverage = [texel[0], texel[1], texel[2]];
            if is_text {
                // Glyphs are rasterized for the other order.
                if is_bgr {
                    coverage.reverse();
                }
                coverage = coverage.map(|c| correct(c, [r, g, b], gamma));
            }
            let mask = coverage.map(|c| c * a);
            let alpha = mask[1];
            (
                [r * mask[0], g * mask[1], b * mask[2], alpha],
                [mask[0], mask[1], mask[2], alpha],
            )
        }
        TextureKind::Color => {
            let alpha = texel[3] * a;
            (
                [texel[0] * r * a, texel[1] * g * a, texel[2] * b * a, alpha],
                [alpha; 4],
            )
        }
    }
}

/// Adjusts the coverage of text so that blending it in the encoding of the target looks like
/// blending in linear light, on a background that is the opposite of the text.
fn correct(coverage: f32, [r, g, b]: [f32; 3], TextGamma { gamma, contrast }: TextGamma) -> f32 {
    let text = r * 0.2126 + g * 0.7152 + b * 0.0722;
    let behind = (1.0 - text).max(0.0);
    let (linear_text, linear_behind) = (text.powf(gamma), behind.powf(gamma));
    let c = coverage + coverage * (1.0 - coverage) * contrast * linear_behind;
    let difference = text - behind;
    if difference.abs() < 0.02 {
        return c;
    }
    let blended = (linear_behind + (linear_text - linear_behind) * c).powf(1.0 / gamma);
    ((blended - behind) / difference).clamp(0.0, 1.0)
}

fn blend(target: [u8; 4], source: [f32; 4], mask: [f32; 4]) -> [u8; 4] {
    std::array::from_fn(|i| {
        let value = source[i] + f32::from(target[i]) / 255.0 * (1.0 - mask[i]);
        (value * 255.0 + 0.5) as u8
    })
}

/// Bilinear filtering, with coordinates outside the texture clamped to its edge.
fn sample(texture: &Texture, uv: Vec2) -> [f32; 4] {
    let size = vec2(texture.size[0] as f32, texture.size[1] as f32);
    let p = if texture.managed { uv } else { uv * size } - Vec2::splat(0.5);
    let (base, t) = (p.floor(), p - p.floor());
    let texel = |dx: f32, dy: f32| -> [f32; 4] {
        let x = (base.x + dx).clamp(0.0, size.x - 1.0) as usize;
        let y = (base.y + dy).clamp(0.0, size.y - 1.0) as usize;
        let at = y * texture.size[0] as usize + x;
        match texture.format {
            TextureFormat::R8 => {
                let c = f32::from(texture.pixels[at]) / 255.0;
                [c, c, c, c]
            }
            TextureFormat::Rgba8 => {
                std::array::from_fn(|i| f32::from(texture.pixels[at * 4 + i]) / 255.0)
            }
        }
    };
    let (tl, tr, bl, br) = (
        texel(0.0, 0.0),
        texel(1.0, 0.0),
        texel(0.0, 1.0),
        texel(1.0, 1.0),
    );
    std::array::from_fn(|i| {
        let top = tl[i] + (tr[i] - tl[i]) * t.x;
        let bottom = bl[i] + (br[i] - bl[i]) * t.x;
        top + (bottom - top) * t.y
    })
}
