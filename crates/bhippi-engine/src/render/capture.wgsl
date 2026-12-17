// The picture so far as something surfaces can look into (render/screen.rs):
// its light, undoing the filmic curve, with how far ahead each place is, then
// ever smaller copies for blurred reflections and frosted glass.
// After `uncurve` in one module.

@group(0) @binding(0) var<uniform> lens: vec4<f32>; // near, far, 1 for a flat view
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var depths: texture_depth_multisampled_2d;
@group(0) @binding(3) var larger: texture_2d<f32>;
@group(0) @binding(4) var larger_sampler: sampler;

@vertex
fn vs_whole(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4<f32>(xy, 0.0, 1.0);
}

@fragment
fn fs_copy(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(pos.xy);
    // The nearest of the pixel's four: an edge belongs to what is in front.
    let z = min(min(textureLoad(depths, at, 0), textureLoad(depths, at, 1)),
                min(textureLoad(depths, at, 2), textureLoad(depths, at, 3)));
    // Nothing there: the sky, as far as a half float goes.
    var ahead = 60000.0;
    if z < 1.0 {
        if lens.z > 0.5 {
            ahead = lens.x + z * (lens.y - lens.x);
        } else {
            ahead = lens.x * lens.y / (lens.y - z * (lens.y - lens.x));
        }
    }
    return vec4<f32>(uncurve(textureLoad(picture, at, 0).rgb), min(ahead, 60000.0));
}

@fragment
fn fs_smaller(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(larger));
    let uv = pos.xy / max(floor(size * 0.5), vec2<f32>(1.0));
    let d = 1.0 / size;
    return 0.25 * (textureSampleLevel(larger, larger_sampler, uv + d * vec2<f32>(-1.0, -1.0), 0.0)
        + textureSampleLevel(larger, larger_sampler, uv + d * vec2<f32>(1.0, -1.0), 0.0)
        + textureSampleLevel(larger, larger_sampler, uv + d * vec2<f32>(-1.0, 1.0), 0.0)
        + textureSampleLevel(larger, larger_sampler, uv + d * vec2<f32>(1.0, 1.0), 0.0));
}
