
@fragment
fn fragment_main(in: Varyings) -> @location(0) vec4<f32> {
    // The alpha of the source is the mask's green channel.
    return shade(in.uv, in.color).source;
}
