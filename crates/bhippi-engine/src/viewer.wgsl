// The 3D file viewer's shading: metallic-roughness PBR lit by a studio
// HDRI. Diffuse light comes from the HDRI's spherical harmonics; specular
// from its mip chain (blurrier for rougher surfaces) with an analytic
// split-sum approximation. In matte mode (the viewer's default) specular is
// off, so textures read clearly. A second pass draws a soft contact shadow.

struct Frame {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,     // the up-axis turn (rotation only)
    camera: vec4<f32>,      // xyz position
    sh: array<vec4<f32>, 9>,
    params: vec4<f32>,      // x exposure, y env rotation (radians), z matte (1/0), w max env lod
    shadow: vec4<f32>,      // xyz centre, w radius
    flags: vec4<f32>,       // x UV checker (1/0), y show normals (1/0)
    light_view_proj: mat4x4<f32>, // the key light's shadow-map projection
    key: vec4<f32>,         // xyz towards the key light, w shadow strength
};

struct Material {
    base_color: vec4<f32>,
    params: vec4<f32>,      // x metallic, y roughness, z how often the colour picture is laid down (0: there is none), w strength of the normal map
    emissive: vec4<f32>,    // rgb glow, w how far the shine runs along V, as on hair
    soft: vec4<f32>,        // rgb how far light bleeds through, as in skin; w where a cut-out ends
    maps: vec4<f32>,        // x how often the picture of metal and roughness is laid down, y the glow lies with the tiles (1/0), z one over what a clean place in the stain picture is
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var env_tex: texture_2d<f32>;
@group(0) @binding(2) var env_smp: sampler;
@group(0) @binding(3) var shadow_map: texture_depth_2d;
@group(0) @binding(4) var shadow_smp: sampler_comparison;
@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var base_tex: texture_2d<f32>;
@group(1) @binding(2) var base_smp: sampler;
@group(1) @binding(3) var metal_rough_tex: texture_2d<f32>;
@group(1) @binding(4) var occlusion_tex: texture_2d<f32>;
@group(1) @binding(5) var normal_tex: texture_2d<f32>;
@group(1) @binding(6) var emissive_tex: texture_2d<f32>;
@group(1) @binding(7) var stain_tex: texture_2d<f32>;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tile: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Where colour, roughness and relief lie: tiles of true size have UVs of
    // their own.
    @location(3) tile: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    let world = (frame.model * vec4<f32>(v.pos, 1.0)).xyz;
    o.clip = frame.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.normal = (frame.model * vec4<f32>(v.normal, 0.0)).xyz;
    o.uv = v.uv;
    o.tile = v.tile;
    return o;
}

fn sh_irradiance(n: vec3<f32>) -> vec3<f32> {
    let x = n.x; let y = n.y; let z = n.z;
    var r = frame.sh[0].xyz * 0.282095;
    r += frame.sh[1].xyz * (0.488603 * y);
    r += frame.sh[2].xyz * (0.488603 * z);
    r += frame.sh[3].xyz * (0.488603 * x);
    r += frame.sh[4].xyz * (1.092548 * x * y);
    r += frame.sh[5].xyz * (1.092548 * y * z);
    r += frame.sh[6].xyz * (0.315392 * (3.0 * z * z - 1.0));
    r += frame.sh[7].xyz * (1.092548 * x * z);
    r += frame.sh[8].xyz * (0.546274 * (x * x - y * y));
    return max(r, vec3<f32>(0.0));
}

fn rotate_y(d: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a); let s = sin(a);
    return vec3<f32>(c * d.x - s * d.z, d.y, s * d.x + c * d.z);
}

fn env_sample(d: vec3<f32>, lod: f32) -> vec3<f32> {
    let dir = normalize(d);
    let phi = atan2(dir.z, dir.x);
    let theta = acos(clamp(dir.y, -1.0, 1.0));
    let uv = vec2<f32>(fract(phi / 6.2831853 + 1.0), theta / 3.1415927);
    return textureSampleLevel(env_tex, env_smp, uv, lod).rgb;
}

// Karis, "Physically based shading on mobile": analytic environment BRDF.
fn env_brdf(f0: vec3<f32>, roughness: f32, n_dot_v: f32) -> vec3<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * n_dot_v)) * r.x + r.y;
    let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

// The key light's shadow on this point: 1 lit, down to 1 - strength in
// shadow (3×3 filtered lookups, offset along the normal against acne).
fn key_shadow(world: vec3<f32>, n: vec3<f32>) -> f32 {
    if (frame.key.w <= 0.0) {
        return 1.0;
    }
    let facing = dot(n, frame.key.xyz);
    let offset = world + n * 0.002 * length(world - frame.camera.xyz) * (1.0 - max(facing, 0.0));
    let p = frame.light_view_proj * vec4<f32>(offset, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || p.z > 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 2048.0;
    var lit = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            lit += textureSampleCompareLevel(shadow_map, shadow_smp, uv + vec2<f32>(f32(dx), f32(dy)) * texel, p.z);
        }
    }
    lit = lit / 9.0;
    // Faces turned from the light are already dark in the ambient light.
    lit = min(lit, smoothstep(-0.1, 0.25, facing) * 0.5 + 0.5);
    return mix(1.0 - frame.key.w, 1.0, lit);
}

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    // ACES filmic fit (Narkowicz).
    let a = 2.51; let b = 0.03; let cc = 2.43; let d = 0.59; let e = 0.14;
    return clamp((c * (a * c + b)) / (c * (cc * c + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

// The surface's normal with a tangent-space normal map on it. The mesh has
// no tangents: they come from how the UVs run across the picture.
fn bumped(n: vec3<f32>, p: vec3<f32>, uv: vec2<f32>, texel: vec3<f32>, strength: f32) -> vec3<f32> {
    let p1 = dpdx(p); let p2 = dpdy(p);
    let t1 = dpdx(uv); let t2 = dpdy(uv);
    let a = cross(p2, n); let b = cross(n, p1);
    let turn = sign(dot(p1, a));
    let t = (a * t1.x + b * t2.x) * turn;
    let down = (a * t1.y + b * t2.y) * turn;
    let size = max(dot(t, t), dot(down, down));
    if (size < 1e-24) { return n; }
    let s = inverseSqrt(size);
    let m = texel * 2.0 - 1.0;
    // Green is up, V runs down.
    return normalize((t * m.x - down * m.y) * s * strength + n * max(m.z, 0.001));
}

// Which way V runs over the surface.
fn down_uv(n: vec3<f32>, p: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let p1 = dpdx(p); let p2 = dpdy(p);
    let t1 = dpdx(uv); let t2 = dpdy(uv);
    let down = cross(p2, n) * t1.y + cross(n, p1) * t2.y;
    let size = dot(down, down);
    return select(vec3<f32>(0.0, -1.0, 0.0), down * inverseSqrt(size), size > 1e-24);
}

// How bright a strand along `t` shines at the half-way direction `h`.
fn along_strand(t: vec3<f32>, h: vec3<f32>, power: f32) -> f32 {
    let c = dot(t, h);
    return pow(sqrt(max(1.0 - c * c, 0.0)), power);
}

@fragment
fn fs_main(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return surface(i, front);
}

fn surface(i: VsOut, front: bool) -> vec4<f32> {
    var albedo = material.base_color.rgb;
    if (material.params.z > 0.0) {
        albedo *= textureSample(base_tex, base_smp, i.tile * material.params.z).rgb;
    }
    albedo *= textureSample(stain_tex, base_smp, i.uv).rgb * material.maps.z;
    let checker = frame.flags.x > 0.5;
    if (checker) {
        // UV checker: 8 squares per unit, with a tint that shows direction.
        let cell = floor(i.uv * 8.0);
        let odd = (i32(cell.x) + i32(cell.y)) & 1;
        let base = select(vec3<f32>(0.18), vec3<f32>(0.75), odd == 1);
        albedo = base * mix(vec3<f32>(1.0), vec3<f32>(fract(i.uv.x), 0.6, fract(i.uv.y)), 0.35);
    }
    var n = normalize(i.normal);
    // Hair is lit as one body, whichever side of a card is seen.
    let strands = material.emissive.w;
    if (!front && strands == 0.0) { n = -n; }
    let mr = textureSample(metal_rough_tex, base_smp, i.tile * material.maps.x);
    let occlusion = textureSample(occlusion_tex, base_smp, i.uv).r;
    let glow = textureSample(emissive_tex, base_smp, select(i.uv, i.tile, material.maps.y > 0.5)).rgb * material.emissive.rgb;
    let smooth_n = n;
    if (material.params.w > 0.0 && (frame.params.z < 0.5 || frame.flags.y > 0.5) && !checker) {
        n = bumped(n, i.world, i.tile, textureSample(normal_tex, base_smp, i.tile).xyz, material.params.w);
    }
    if (frame.flags.y > 0.5) {
        // Seen from the camera: its right and up are rows of the projection.
        let m = frame.view_proj;
        let right = normalize(vec3<f32>(m[0].x, m[1].x, m[2].x));
        let up = normalize(vec3<f32>(m[0].y, m[1].y, m[2].y));
        let c = vec3<f32>(dot(n, right), dot(n, up), dot(n, cross(right, up))) * 0.5 + 0.5;
        // The target stores sRGB; a normal map is plain numbers.
        let low = c / 12.92;
        let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
        return vec4<f32>(select(high, low, c <= vec3<f32>(0.04045)), 1.0);
    }
    let v = normalize(frame.camera.xyz - i.world);
    let rot = frame.params.y;
    let soft = material.soft.rgb;
    var diffuse_light = sh_irradiance(rotate_y(n, -rot));
    var reached = vec3<f32>(occlusion);
    var shadow = vec3<f32>(key_shadow(i.world, smooth_n));
    if (soft.r > 0.0) {
        // Light spreads inside: red the farthest, so bumps, shadows and
        // folds are softer and warmer in it.
        let even = sh_irradiance(rotate_y(smooth_n, -rot));
        diffuse_light = mix(diffuse_light, even, clamp(soft * 1.8, vec3<f32>(0.0), vec3<f32>(1.0)));
        shadow = pow(shadow, 1.0 / (1.0 + soft * 2.0));
        reached = pow(reached, 1.0 / (1.0 + soft * 1.4));
    }
    diffuse_light *= shadow;
    var color: vec3<f32>;
    if (frame.params.z > 0.5 || checker) {
        // Matte: the textures and shape read without any shine.
        color = albedo * diffuse_light;
    } else {
        let metallic = clamp(material.params.x * mr.b, 0.0, 1.0);
        let roughness = clamp(material.params.y * mr.g, 0.04, 1.0);
        // Hair has no flat side to glare at the edge.
        let n_dot_v = max(dot(n, v), select(1e-4, 0.45, strands > 0.0));
        let f0 = mix(vec3<f32>(select(0.04, 0.028, soft.r > 0.0)), albedo, metallic);
        var mirror = n;
        if (strands > 0.0) {
            // A round hair mirrors light all round itself: only the slope
            // along it moves the shine.
            let t = down_uv(smooth_n, i.world, i.tile);
            mirror = normalize(mix(n, normalize(v - t * dot(t, v) + n * 0.02), strands * 0.7));
        }
        let r = reflect(-v, mirror);
        let spec_light = env_sample(rotate_y(r, -rot), roughness * frame.params.w);
        var spec = spec_light * env_brdf(f0, roughness, n_dot_v);
        if (strands > 0.0) {
            // The key light's two shines: one its own colour at the surface,
            // one tinted, from inside the hair.
            let t = down_uv(smooth_n, i.world, i.tile);
            let h = normalize(frame.key.xyz + v);
            let facing = clamp(dot(smooth_n, frame.key.xyz) * 0.75 + 0.25, 0.0, 1.0);
            let first = along_strand(normalize(t + n * 0.08), h, 90.0) * 0.05;
            let second = along_strand(normalize(t - n * 0.12), h, 18.0) * 0.55;
            spec += (vec3<f32>(first) + albedo * second) * facing * shadow * strands;
        }
        color = albedo * (1.0 - metallic) * diffuse_light * reached + spec * occlusion + glow;
    }
    return vec4<f32>(tonemap(color * frame.params.x), 1.0);
}


// How much of a pixel a cut-out picture covers. Smaller copies of a picture
// lose their thin parts, so alpha counts for more in them.
fn covered(alpha: f32, uv: vec2<f32>, cutoff: f32) -> f32 {
    let size = vec2<f32>(textureDimensions(base_tex));
    let a = dpdx(uv * size); let b = dpdy(uv * size);
    let mip = max(0.5 * log2(max(max(dot(a, a), dot(b, b)), 1e-8)), 0.0);
    let much = alpha * (1.0 + mip * 0.25);
    return clamp((much - cutoff) / max(fwidth(much), 0.0001) + 0.5, 0.0, 1.0);
}

// That share of a pixel's four samples.
fn samples(much: f32) -> u32 {
    var masks = array<u32, 5>(0u, 1u, 9u, 11u, 15u);
    return masks[u32(much * 4.0 + 0.5)];
}

struct CutOut {
    @location(0) color: vec4<f32>,
    @builtin(sample_mask) mask: u32,
}

@fragment
fn fs_cut(i: VsOut, @builtin(front_facing) front: bool) -> CutOut {
    let at = i.tile * material.params.z;
    let alpha = textureSample(base_tex, base_smp, at).a * material.base_color.a;
    let mask = samples(covered(alpha, at, material.soft.w));
    let color = surface(i, front);
    if (mask == 0u) { discard; }
    return CutOut(color, mask);
}

struct CutDepth {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_depth_cut(@location(0) pos: vec3<f32>, @location(3) uv: vec2<f32>) -> CutDepth {
    return CutDepth(line_frame.view_proj * (line_frame.model * vec4<f32>(pos, 1.0)), uv);
}

@fragment
fn fs_depth_cut(i: CutDepth) {
    let at = i.uv * material.params.z;
    if (textureSample(base_tex, base_smp, at).a * material.base_color.a < material.soft.w) { discard; }
}

// Contact shadow: a disc under the model, darkest at the centre.
struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
};

@vertex
fn vs_shadow(@builtin(vertex_index) idx: u32) -> ShadowOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let c = corners[idx];
    let p = frame.shadow.xyz + vec3<f32>(c.x, 0.0, c.y) * frame.shadow.w;
    var o: ShadowOut;
    o.clip = frame.view_proj * vec4<f32>(p, 1.0);
    o.local = c;
    return o;
}

@fragment
fn fs_shadow(i: ShadowOut) -> @location(0) vec4<f32> {
    let r = length(i.local);
    let a = 0.45 * pow(1.0 - smoothstep(0.0, 1.0, r), 2.0);
    return vec4<f32>(0.0, 0.0, 0.0, a);
}

// Overlay lines (wireframe, normals, skeleton, bounds, the axis gizmo).
struct LineFrame {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    params: vec4<f32>,      // x pull towards the camera (clip depth)
};

@group(0) @binding(0) var<uniform> line_frame: LineFrame;

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>) -> LineOut {
    var o: LineOut;
    var c = line_frame.view_proj * (line_frame.model * vec4<f32>(pos, 1.0));
    c.z = c.z - line_frame.params.x * c.w;
    o.clip = c;
    o.color = color;
    return o;
}

@fragment
fn fs_line(i: LineOut) -> @location(0) vec4<f32> {
    return i.color;
}
// The key light's depth pass (its shadow map).
@vertex
fn vs_depth(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) uv: vec2<f32>) -> @builtin(position) vec4<f32> {
    return line_frame.view_proj * (line_frame.model * vec4<f32>(pos, 1.0));
}
