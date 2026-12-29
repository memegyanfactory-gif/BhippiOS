// The sun's shadow cascades: depth only.

struct Object {
    model: mat4x4<f32>,
    normal: mat4x4<f32>,
    color: vec4<f32>,
    material: vec4<f32>,
    emissive: vec4<f32>,
    skin: vec4<u32>,
    soft: vec4<f32>,
    coat: vec4<f32>,
    worn: vec4<f32>,
    core: vec4<u32>,
    lamp: vec4<f32>,
    maps: vec4<f32>,
    clean: vec4<f32>,
}

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@group(1) @binding(0) var<storage, read> objects: array<Object>;
@group(1) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;
// Which objects are drawn, one after the other. The upper bits say how the
// edges are coloured.
@group(1) @binding(2) var<storage, read> order: array<u32>;
const OBJECT: u32 = 0x1fffffffu;

struct Cascade {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> cascade: Cascade;

fn bent(v: MeshIn, joints: vec4<u32>, weights: vec4<f32>, id: u32) -> vec4<f32> {
    let object = order[id] & OBJECT;
    let b = objects[object].skin.x;
    let skin = bones[b + joints.x] * weights.x + bones[b + joints.y] * weights.y
        + bones[b + joints.z] * weights.z + bones[b + joints.w] * weights.w;
    return cascade.view_proj * objects[object].model * skin * vec4<f32>(v.pos, 1.0);
}

fn placed(v: MeshIn, id: u32) -> vec4<f32> {
    return cascade.view_proj * objects[order[id] & OBJECT].model * vec4<f32>(v.pos, 1.0);
}

// The same with the dents of the wear map (dents.wgsl).
@vertex
fn vs_dented(v: MeshIn, @builtin(instance_index) id: u32) -> @builtin(position) vec4<f32> {
    let push = pushed_in(v.pos, v.uv, order[id] & OBJECT);
    return placed(v, id) + cascade.view_proj * vec4<f32>(push, 0.0);
}

@vertex
fn vs_dented_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> @builtin(position) vec4<f32> {
    let push = pushed_in(v.pos, v.uv, order[id] & OBJECT);
    return bent(v, joints, weights, id) + cascade.view_proj * vec4<f32>(push, 0.0);
}

@vertex
fn vs_depth_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> @builtin(position) vec4<f32> {
    return bent(v, joints, weights, id);
}

@vertex
fn vs_depth(v: MeshIn, @builtin(instance_index) id: u32) -> @builtin(position) vec4<f32> {
    return placed(v, id);
}

// Leaves and hair, cut out by their pictures.

@group(2) @binding(0) var base_tex: texture_2d<f32>;
@group(2) @binding(1) var base_sampler: sampler;
@group(2) @binding(6) var wear_tex: texture_2d<f32>;

struct Cut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) object: u32,
}

@vertex
fn vs_cut(v: MeshIn, @builtin(instance_index) id: u32) -> Cut {
    return Cut(placed(v, id), v.uv, order[id] & OBJECT);
}

@vertex
fn vs_cut_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> Cut {
    return Cut(bent(v, joints, weights, id), v.uv, order[id] & OBJECT);
}

@fragment
fn fs_cut(in: Cut) {
    let object = objects[in.object];
    let at = in.uv * object.material.z;
    if textureSample(base_tex, base_sampler, at).a * object.color.a < object.soft.w { discard; }
}
