// The line around what is selected, from where it is seen: red what leads,
// green the rest.

struct Outline {
    // The colour of what leads, linear.
    lead: vec4<f32>,
}

@group(0) @binding(0) var<uniform> outline: Outline;
@group(0) @binding(1) var seen: texture_2d<f32>;

@vertex
fn vs_whole(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// 0 not selected, 1 the lead, 2 the rest; beside the picture nothing is.
fn kind(p: vec2<i32>) -> u32 {
    let size = vec2<i32>(textureDimensions(seen));
    if any(p < vec2<i32>(0)) || any(p >= size) { return 0u; }
    let s = textureLoad(seen, p, 0).rg;
    if s.r + s.g < 0.5 { return 0u; }
    return select(2u, 1u, s.r >= s.g);
}

@fragment
fn fs_outline(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(at.xy);
    let own = kind(p);
    if own == 0u { discard; }
    for (var d = 1; d <= 2; d++) {
        if kind(p + vec2<i32>(d, 0)) != own || kind(p - vec2<i32>(d, 0)) != own
            || kind(p + vec2<i32>(0, d)) != own || kind(p - vec2<i32>(0, d)) != own {
            return select(vec4<f32>(1.0), outline.lead, own == 1u);
        }
    }
    discard;
    return vec4<f32>(0.0);
}
