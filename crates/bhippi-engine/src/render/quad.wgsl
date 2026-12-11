// Textured quads: sprites, tiles, particles and HUD boxes.

struct QuadView {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> quad_view: QuadView;
@group(1) @binding(0) var base_tex: texture_2d<f32>;
@group(1) @binding(1) var base_sampler: sampler;

struct QuadIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
}

struct QuadOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vs_quad(v: QuadIn) -> QuadOut {
    var o: QuadOut;
    o.pos = quad_view.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

@fragment
fn fs_quad(in: QuadOut) -> @location(0) vec4<f32> {
    let t = textureSample(base_tex, base_sampler, in.uv);
    let c = t * in.color;
    if c.a < 0.004 {
        discard;
    }
    return c;
}
