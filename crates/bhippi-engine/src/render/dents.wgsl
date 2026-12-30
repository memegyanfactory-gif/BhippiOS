// Dents, for every shader that draws meshes: game.wgsl and depth.wgsl with
// what follows them.

// Bits of `Object::worn.z`.
const HAS_MAP: u32 = 1u;    // marks were made on it: it has a wear map
const HAS_DENTS: u32 = 2u;  // and dents in that
const TURNS: u32 = 4u;      // it may turn on its own, as a wheel does
const HAS_GUIDE: u32 = 8u;  // its occlusion map also says where wear goes first
const IS_COPY: u32 = 16u;   // an earlier mesh of its model once more: `bones` has where

// How deep the deepest dent is, in the model's metres.
const DENT: f32 = 0.06;

// How far dents move a vertex in the world. They push towards the core of the
// model and not along the normal, so that panels that meet stay together.
fn pushed_in(at: vec3<f32>, uv: vec2<f32>, id: u32) -> vec3<f32> {
    let deep = DENT * textureSampleLevel(wear_tex, base_sampler, uv * objects[id].worn.x, 1.0).a;
    let core = objects[id].core;
    let a = unpack2x16float(core.x);
    let b = unpack2x16float(core.y);
    let c = unpack2x16float(core.z);
    let middle = vec3<f32>(a, b.x);
    let reach = vec3<f32>(b.y, c);
    let inward = clamp(at, middle - reach, middle + reach) - at;
    let far = length(inward);
    return (objects[id].model * vec4<f32>(inward * (min(deep, far) / max(far, 1e-5)), 0.0)).xyz;
}
