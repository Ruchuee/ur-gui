// Bindings for Vulkan, where small constants are recorded with the commands.

struct PushConstants {
    viewport: Viewport,
    texture_info: TextureInfo,
}

var<immediate> push_constants: PushConstants;
@group(0) @binding(0) var texels: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;

fn viewport() -> Viewport {
    return push_constants.viewport;
}

fn texture_info() -> TextureInfo {
    return push_constants.texture_info;
}

