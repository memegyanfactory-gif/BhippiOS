// A mesh whose pictures all lie by the same UVs, as most do. tiled.wgsl is
// what stands here for the others.

struct MeshOut {
    @location(3) @interpolate(flat) id: u32,
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Its place in the model in metres and its normal there, before bones
    // move it: what lies on a surface goes with it.
    @location(4) own: vec3<f32>,
    @location(5) own_n: vec3<f32>,
}

// Where its colour, roughness and relief lie.
fn tiles(in: MeshOut) -> vec2<f32> {
    return in.uv;
}

// Its colour with what weather left on it.
fn stained(base: vec4<f32>, uv: vec2<f32>, clean: f32) -> vec4<f32> {
    return base;
}
