// Bindings for APIs where small constants come from uniform buffers.

@group(0) @binding(0) var<uniform> viewport_uniform: Viewport;
@group(0) @binding(1) var bilinear: sampler;
@group(1) @binding(0) var texels: texture_2d<f32>;
@group(1) @binding(1) var<uniform> texture_info_uniform: TextureInfo;

fn viewport() -> Viewport {
    return viewport_uniform;
}

fn texture_info() -> TextureInfo {
    return texture_info_uniform;
}

