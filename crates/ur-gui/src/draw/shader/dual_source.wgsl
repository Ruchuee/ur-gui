
struct Fragment {
    @location(0) @blend_src(0) source: vec4<f32>,
    @location(0) @blend_src(1) mask: vec4<f32>,
}

@fragment
fn fragment_main(in: Varyings) -> Fragment {
    let shaded = shade(in.uv, in.color);
    return Fragment(shaded.source, shaded.mask);
}
