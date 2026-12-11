// The sun's shadow cascades: depth only.

struct Object {
    model: mat4x4<f32>,
    normal: mat4x4<f32>,
    color: vec4<f32>,
    material: vec4<f32>,
    emissive: vec4<f32>,
}

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@group(1) @binding(0) var<uniform> object: Object;

struct Cascade {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> cascade: Cascade;

@vertex
fn vs_depth(v: MeshIn) -> @builtin(position) vec4<f32> {
    return cascade.view_proj * object.model * vec4<f32>(v.pos, 1.0);
}

