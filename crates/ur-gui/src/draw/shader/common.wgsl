// The shader of ur-gui, as specified in docs/rendering.md. One of the bindings files comes
// before it, which defines `viewport()`, `texture_info()`, `texels` and `bilinear`. One of
// the two fragment stages follows, which differ in how they hand their result to the blend
// unit.

struct Viewport {
    // From logical pixels to clip space: position * scale + offset.
    scale: vec2<f32>,
    offset: vec2<f32>,
    // The correction of text.
    gamma: f32,
    contrast: f32,
    // Whether the stripes of a pixel are blue, green and red.
    is_bgr: u32,
    padding: f32,
}

struct TextureInfo {
    // One of the KIND constants.
    kind: u32,
    // Whether negated texture coordinates stand for text.
    has_text: u32,
    // From the texture coordinates of vertices to those of the texture unit.
    uv_scale: vec2<f32>,
}

// Coverage in the red channel only.
const KIND_COVERAGE: u32 = 0u;
// Coverage for each color channel.
const KIND_COVERAGE_RGB: u32 = 1u;
// Premultiplied color.
const KIND_COLOR: u32 = 2u;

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
    let view = viewport();
    var out: Varyings;
    out.position = vec4<f32>(position * view.scale + view.offset, 0.0, 1.0);
    out.uv = uv;
    out.color = color;
    return out;
}

// Adjusts the coverage of text so that blending it in the encoding of the target looks like
// blending in linear light. That depends on the color behind the text, which is not known
// here. Text is made to be read, so the opposite of its own color is a good guess.
fn correct(coverage: vec3<f32>, color: vec3<f32>) -> vec3<f32> {
    let view = viewport();
    let text = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    // Rounding can make it negative, which has no power.
    let behind = max(1.0 - text, 0.0);
    let linear = pow(vec2<f32>(text, behind), vec2<f32>(view.gamma));
    let c = coverage + coverage * (1.0 - coverage) * view.contrast * linear.y;
    let difference = text - behind;
    // With little contrast there is little to correct, and it cannot be calculated.
    if abs(difference) < 0.02 {
        return c;
    }
    let blended = pow(mix(linear.yyy, linear.xxx, c), vec3<f32>(1.0 / view.gamma));
    return clamp((blended - behind) / difference, vec3<f32>(0.0), vec3<f32>(1.0));
}

struct Shaded {
    // What to add to the target. The alpha is for the target's own alpha.
    source: vec4<f32>,
    // How much of the target to remove, per channel.
    mask: vec4<f32>,
}

fn shade(uv: vec2<f32>, color: vec4<f32>) -> Shaded {
    let info = texture_info();
    let is_text = info.has_text != 0u && uv.x < 0.0;
    let position = select(uv, -uv, is_text) * info.uv_scale;
    let texel = textureSample(texels, bilinear, position);
    var out: Shaded;
    if info.kind == KIND_COLOR {
        let alpha = texel.a * color.a;
        out.source = vec4<f32>(texel.rgb * color.rgb * color.a, alpha);
        out.mask = vec4<f32>(alpha);
    } else {
        var coverage = select(texel.rgb, texel.rrr, info.kind == KIND_COVERAGE);
        if is_text {
            // Glyphs are rasterized for the other order.
            coverage = select(coverage, coverage.bgr, viewport().is_bgr != 0u);
            coverage = correct(coverage, color.rgb);
        }
        let mask = coverage * color.a;
        out.source = vec4<f32>(color.rgb * mask, mask.g);
        out.mask = vec4<f32>(mask, mask.g);
    }
    return out;
}
