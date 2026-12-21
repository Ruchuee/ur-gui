// The shader of ur-gui, as specified in docs/rendering.md. It is followed by one of the two
// fragment stages, which differ in how they hand their result to the blend unit.

struct Viewport {
    // From logical pixels to clip space: position * scale + offset.
    scale: vec2<f32>,
    offset: vec2<f32>,
}

struct TextureInfo {
    // One of the KIND constants.
    kind: u32,
    padding_0: u32,
    padding_1: u32,
    padding_2: u32,
}

// Coverage in the red channel only.
const KIND_COVERAGE: u32 = 0u;
// Coverage for each color channel.
const KIND_COVERAGE_RGB: u32 = 1u;
// Premultiplied color.
const KIND_COLOR: u32 = 2u;

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(0) @binding(1) var bilinear: sampler;
@group(1) @binding(0) var texels: texture_2d<f32>;
@group(1) @binding(1) var<uniform> info: TextureInfo;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vertex_main(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> Varyings {
    var out: Varyings;
    out.position = vec4<f32>(position * viewport.scale + viewport.offset, 0.0, 1.0);
    out.uv = uv;
    out.color = color;
    return out;
}

// The gamma correction of coverage. It arrives with text; until then coverage is used as it
// is.
fn correct(coverage: vec3<f32>) -> vec3<f32> {
    return coverage;
}

struct Shaded {
    // What to add to the target. The alpha is for the target's own alpha.
    source: vec4<f32>,
    // How much of the target to remove, per channel.
    mask: vec4<f32>,
}

fn shade(uv: vec2<f32>, color: vec4<f32>) -> Shaded {
    let texel = textureSample(texels, bilinear, uv);
    var out: Shaded;
    if info.kind == KIND_COLOR {
        let alpha = texel.a * color.a;
        out.source = vec4<f32>(texel.rgb * color.rgb * color.a, alpha);
        out.mask = vec4<f32>(alpha);
    } else {
        let coverage = select(texel.rgb, texel.rrr, info.kind == KIND_COVERAGE);
        let mask = correct(coverage) * color.a;
        out.source = vec4<f32>(color.rgb * mask, mask.g);
        out.mask = vec4<f32>(mask, mask.g);
    }
    return out;
}
