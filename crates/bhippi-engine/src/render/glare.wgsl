// The glare around lamps one looks into: squares that face the camera, added
// to the finished picture.

struct QuadView {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> quad_view: QuadView;
@group(1) @binding(0) var depths: texture_depth_multisampled_2d;

struct Glare {
    // The lamp's place, and half the width of the square, in metres.
    @location(0) at: vec4<f32>,
    // Its light in the middle, and how far from there half of it is left.
    @location(1) light: vec4<f32>,
}

struct GlareOut {
    @builtin(position) pos: vec4<f32>,
    // Metres from the middle.
    @location(0) from_lamp: vec2<f32>,
    @location(1) @interpolate(flat) light: vec4<f32>,
    @location(2) @interpolate(flat) half_width: f32,
}

// Places to look at, over the whole lamp.
const LOOKS: i32 = 12;

// How much of the lamp nothing hides, from the depths of the picture. Its own
// glass, rim and reflector do not count: only what is `clear` metres nearer.
fn seen(at: vec3<f32>, middle: vec4<f32>, across: vec2<f32>, radius: f32) -> f32 {
    let m = quad_view.view_proj;
    let ahead = vec3<f32>(m[0].w, m[1].w, m[2].w);
    let clear = 0.05 + 1.5 * radius + 0.003 * middle.w;
    let near = m * vec4<f32>(at - ahead * clear, 1.0);
    let limit = select(0.0, near.z / near.w, near.w > 0.0);
    let size = vec2<f32>(textureDimensions(depths));
    let half_size = vec2<f32>(0.5, -0.5) * size;
    let pixel = middle.xy / middle.w * half_size + 0.5 * size;
    let wide = clamp(abs(half_size) * across * radius / middle.w, vec2<f32>(0.7), vec2<f32>(64.0));
    var open = 0.0;
    for (var i = 0; i < LOOKS; i++) {
        let angle = f32(i) * 2.399963;
        let far = sqrt((f32(i) + 0.5) / f32(LOOKS));
        let p = pixel + far * wide * vec2<f32>(cos(angle), sin(angle));
        // Beside the picture nobody knows: as at its edge.
        let own = vec2<i32>(clamp(p, vec2<f32>(0.0), size - 1.0));
        open += select(0.0, 1.0, textureLoad(depths, own, i % 4) >= limit);
    }
    return open / f32(LOOKS);
}

@vertex
fn vs_glare(v: Glare, @builtin(vertex_index) i: u32) -> GlareOut {
    let corner = vec2<f32>(
        select(-1.0, 1.0, i == 1u || i == 2u || i == 4u),
        select(-1.0, 1.0, i == 2u || i == 4u || i == 5u),
    );
    let m = quad_view.view_proj;
    let middle = m * vec4<f32>(v.at.xyz, 1.0);
    var o: GlareOut;
    o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    o.from_lamp = corner * v.at.w;
    o.light = v.light;
    o.half_width = v.at.w;
    if middle.w > 0.0 {
        // How wide one metre is, one metre ahead.
        let across = vec2<f32>(
            length(vec3<f32>(m[0].x, m[1].x, m[2].x)),
            length(vec3<f32>(m[0].y, m[1].y, m[2].y)),
        );
        let open = seen(v.at.xyz, middle, across, v.light.w);
        if open > 0.0 {
            o.light = vec4<f32>(v.light.rgb * open, v.light.w);
            o.pos = vec4<f32>(middle.xy + o.from_lamp * across, 0.0, middle.w);
        }
    }
    return o;
}

@fragment
fn fs_glare(in: GlareOut) -> @location(0) vec4<f32> {
    let far = dot(in.from_lamp, in.from_lamp);
    let edge = 1.0 - far / (in.half_width * in.half_width);
    if edge <= 0.0 { discard; }
    let light = in.light.rgb * edge * edge / (1.0 + far / (in.light.w * in.light.w));
    // What is too bright for its colour gets paler, as in a camera.
    let over = max(light.r, max(light.g, light.b)) - 1.0;
    return vec4<f32>(light + max(over, 0.0) * 0.2, 0.0);
}
