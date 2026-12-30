// A mesh with tiles of true size (docs/vehicles/CONTRACT.md): its colour,
// roughness and relief lie by its second UVs, brick after brick; sky light,
// stain and wear lie by the first ones, once.

struct MeshOut {
    @location(3) @interpolate(flat) id: u32,
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) own: vec3<f32>,
    @location(5) own_n: vec3<f32>,
    @location(6) tile: vec2<f32>,
}

// What weather left on its colour.
@group(2) @binding(8) var stain_tex: texture_2d<f32>;

fn tiles(in: MeshOut) -> vec2<f32> {
    return in.tile;
}

// `clean`: one over what a clean place in the picture is.
fn stained(base: vec4<f32>, uv: vec2<f32>, clean: f32) -> vec4<f32> {
    return vec4<f32>(base.rgb * textureSample(stain_tex, base_sampler, uv).rgb * clean, base.a);
}

@vertex
fn vs_tiled(
    v: MeshIn,
    @location(5) tile: vec2<f32>,
    @builtin(instance_index) id: u32,
) -> MeshOut {
    var o = placed(v, order[id]);
    o.tile = tile;
    return o;
}

@vertex
fn vs_tiled_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @location(5) tile: vec2<f32>,
    @builtin(instance_index) id: u32,
) -> MeshOut {
    var o = bent(v, joints, weights, order[id]);
    o.tile = tile;
    return o;
}
