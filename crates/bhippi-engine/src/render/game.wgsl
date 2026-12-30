// The game renderer (engine plan G2.15): sky, lit meshes with a cascaded
// sun shadow and up to 16 point/spot lights, and textured quads (sprites,
// tiles, particles, HUD).

const MAX_LIGHTS: u32 = 16u;
const CASCADES: u32 = 3u;
const PI: f32 = 3.14159265;

struct GpuLight {
    pos_range: vec4<f32>,  // xyz position, w range
    color: vec4<f32>,      // rgb × intensity, w kind: 0 a point, 1 a spot, else a lamp's (2 dipped beam, 3 full beam, 4 a glow; render/lamps.rs)
    dir_outer: vec4<f32>,  // xyz direction the spot points, w cos(outer)
    inner: vec4<f32>,      // cos(inner), first tile + 1 or zero (a bulb has six), cone width at unit depth, emitter radius
}

struct Frame {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,     // xyz towards the sun, w 1 when there is a sun
    sun_color: vec4<f32>,   // rgb × intensity, w 1 when it casts shadows
    sky_top: vec4<f32>,     // rgb linear, w ambient strength
    sky_horizon: vec4<f32>, // rgb linear, w sun disc on/off
    sky_ground: vec4<f32>, // linear ground colour, w is the atmospheric visibility distance, zero when disabled
    splits: vec4<f32>,      // view-space distances where cascades end, w widest sun penumbra in texels
    cascades: array<mat4x4<f32>, 3>,
    light_count: vec4<u32>,
    lights: array<GpuLight, 16>,
    background: vec4<f32>,  // rgb linear, w 1 when the sky is shown instead
    grid_min: vec4<f32>,    // the baked grid's corner, w 0 live, 1 baked, 2 no soft light
    grid_size: vec4<f32>,   // its size, w how far off a surface it is read
    studio: vec4<f32>,      // for studio.wgsl: x 1 in a flat view, y how much nearer edges are there, z the grid's axis
    sun_texels: vec4<f32>, // xyz cascade texel widths in metres, w tan(sun angular radius)
    spot_views: array<mat4x4<f32>, 16>,
    weather: vec4<f32>,     // x how hard it rains, y how much of it is night, z seconds, all 0 without a `day`
}

struct Object {
    model: mat4x4<f32>,
    normal: mat4x4<f32>,
    color: vec4<f32>,       // linear RGBA
    material: vec4<f32>,    // x metallic, y roughness, z how often the colour picture is laid down (0: there is none), w strength of the normal map (0 none)
    emissive: vec4<f32>, // rgb glow, w over 0 the optional ground grid, below 0 how far the shine runs along V, as on hair
    skin: vec4<u32>,        // x where its bones start in the palette, y its number in the ID picture, zw for glass (screen.wgsl)
    soft: vec4<f32>,        // rgb how far light bleeds through, as in skin; w where a cut-out ends
    coat: vec4<f32>,        // the lacquer over it and its roughness, the metal flakes in it and the size of one in metres
    worn: vec4<f32>,        // its UVs times x are its place in the wear map; y what it is and z what it has (dents.wgsl); w how much lacquer mirrors head on
    core: vec4<u32>,        // six half floats: the middle of its model and how far its core reaches; four bytes: mud, dust, scratches, water
    lamp: vec4<f32>,        // the light of what flashes in it, and which part of that is lit (`shining` in paint.wgsl)
    maps: vec4<f32>,        // x how often the picture of metal and roughness is laid down, y 1 when its red says how much of the lacquer is left
    clean: vec4<f32>,       // what the colour picture shows of clean paint, w 1 when that is painted anew
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<storage, read> objects: array<Object>;
@group(1) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;
// Which objects are drawn, one after the other. The upper bits say how the
// edges are coloured.
@group(1) @binding(2) var<storage, read> order: array<u32>;
const OBJECT: u32 = 0x1fffffffu;
@group(2) @binding(0) var base_tex: texture_2d<f32>;
@group(2) @binding(1) var base_sampler: sampler;
@group(2) @binding(2) var metal_rough_tex: texture_2d<f32>;
@group(2) @binding(3) var occlusion_tex: texture_2d<f32>;
@group(2) @binding(4) var normal_tex: texture_2d<f32>;
@group(2) @binding(5) var emissive_tex: texture_2d<f32>;
// Red mud, green dust, blue scratches, alpha dents (render/wear.rs).
@group(2) @binding(6) var wear_tex: texture_2d<f32>;
// Red mud clumps, green grain, blue scratches, alpha drops (render/paint.rs).
@group(2) @binding(7) var detail_tex: texture_2d<f32>;

@group(3) @binding(0) var grid_mean: texture_3d<f32>;
@group(3) @binding(1) var grid_x: texture_3d<f32>;
@group(3) @binding(2) var grid_y: texture_3d<f32>;
@group(3) @binding(3) var grid_z: texture_3d<f32>;

// ---- sky ----------------------------------------------------------------

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var o: SkyOut;
    o.pos = vec4<f32>(xy, 0.0, 1.0);
    o.ndc = xy;
    return o;
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let y = dir.y;
    var c: vec3<f32>;
    if y >= 0.0 {
        c = mix(frame.sky_horizon.rgb, frame.sky_top.rgb, smoothstep(0.0, 0.6, y));
    } else {
        c = mix(frame.sky_horizon.rgb, frame.sky_ground.rgb, smoothstep(0.0, 0.25, -y));
    }
    return c;
}

// A stationary layer projected onto the sky. Rotating the camera reveals
// different cloud banks without scrolling a texture across the viewport.
fn cloud_hash(cell: vec2<f32>) -> f32 {
    var q = fract(cell.xyx * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += vec3<f32>(dot(q, q.yzx + vec3<f32>(33.33)));
    return fract((q.x + q.y) * q.z);
}

fn cloud_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(cloud_hash(cell), cloud_hash(cell + vec2<f32>(1.0, 0.0)), u.x);
    let b = mix(cloud_hash(cell + vec2<f32>(0.0, 1.0)), cloud_hash(cell + vec2<f32>(1.0)), u.x);
    return mix(a, b, u.y);
}

fn cloud_bank(p: vec2<f32>) -> f32 {
    let turn = mat2x2<f32>(vec2<f32>(1.72, 1.23), vec2<f32>(-1.23, 1.72));
    var uv = p;
    var density = 0.0;
    var weight = 0.52;
    for (var i = 0; i < 5; i++) {
        density += cloud_noise(uv) * weight;
        uv = turn * uv + vec2<f32>(3.2, 9.1);
        weight *= 0.5;
    }
    return density;
}

fn daylight_sky(dir: vec3<f32>) -> vec3<f32> {
    let y = max(dir.y, 0.0);
    let horizon = frame.sky_horizon.rgb;
    let zenith = frame.sky_top.rgb;
    let middle = mix(zenith, horizon, vec3<f32>(0.27, 0.46, 0.95));
    var sky = mix(horizon, middle, smoothstep(0.0, 0.23, y));
    sky = mix(sky, zenith, smoothstep(0.16, 0.61, y));
    let d = clamp(dot(dir, frame.sun_dir.xyz), 0.0, 1.0);
    let sun = frame.sun_color.rgb * (frame.sun_dir.w * frame.sky_horizon.w);
    let aureole = sun * (0.115 * pow(d, 19.0) + 0.24 * pow(d, 128.0));
    sky += aureole;
    if y > 0.015 {
        let uv = dir.xz / (y + 0.065) * vec2<f32>(0.86, 1.32);
        let bank = cloud_bank(uv + vec2<f32>(12.3, 2.6));
        let wisps = cloud_noise(uv * vec2<f32>(2.1, 6.0) + vec2<f32>(4.7));
        let cover = smoothstep(0.45, 0.72, bank + (wisps - 0.5) * 0.095);
        // At night only the moon and the town below light them.
        let white = mix(vec3<f32>(1.0), horizon * 2.2 + 0.004, frame.weather.y);
        let rim = mix(horizon, white, 0.55) + aureole * 0.55;
        let base = mix(middle, horizon, 0.38) * 0.86;
        let cloud = mix(rim, base, smoothstep(0.56, 0.85, bank) * 0.8);
        sky = mix(sky, cloud, cover * smoothstep(0.015, 0.105, y) * 0.83);
        if frame.weather.x > 0.0 {
            // Rain falls from one low cloud that covers all of the sky.
            let low = cloud_bank(uv * 0.55 + vec2<f32>(3.1, 8.4) + frame.weather.z * 0.004);
            let grey = mix(horizon, zenith, 0.35) * mix(0.70, 1.12, smoothstep(0.25, 0.8, low));
            sky = mix(sky, grey, smoothstep(0.0, 0.7, frame.weather.x) * smoothstep(0.0, 0.12, y));
        }
    }
    sky += sun * (0.42 * pow(d, 720.0) + 1.8 * smoothstep(0.99974, 0.99984, d));
    return mix(sky, frame.sky_ground.rgb, smoothstep(0.0, 0.34, -dir.y));
}

// The light a spot throws into the air, summed along the ray as far as the
// first surface. The beam is a cone that starts a hand wide; the samples lie
// closest where the ray passes the lamp, so none of it shows as a shape.
fn shafts(ray: vec3<f32>, far_t: f32) -> vec3<f32> {
    let start = 0.14;
    var result = vec3<f32>(0.0);
    for (var i = 0u; i < min(frame.light_count.x, MAX_LIGHTS); i++) {
        let li = frame.lights[i];
        if li.color.w < 0.5 || li.color.w > 3.5 { continue; }
        let axis = normalize(li.dir_outer.xyz);
        let offset = li.pos_range.xyz - frame.camera_pos.xyz;
        let range = li.pos_range.w;
        let cosine = max(0.01, li.dir_outer.w);
        let slope = sqrt(max(0.0, 1.0 - cosine * cosine)) / cosine;
        let k = dot(ray, axis);
        let along = dot(offset, axis);
        // Between the lamp and the end of its reach: 0 <= k t - along <= range.
        var t0 = 0.0;
        var t1 = far_t;
        if abs(k) > 1e-4 {
            let a = along / k;
            let b = (along + range) / k;
            t0 = max(t0, min(a, b));
            t1 = min(t1, max(a, b));
        } else if along > 0.0 || along < -range {
            continue;
        }
        // Inside the cone: qa t^2 + 2 qb t + qc <= 0.
        let c0 = start - slope * along;
        let near = dot(offset, ray);
        let qa = 1.0 - k * k * (1.0 + slope * slope);
        let qb = k * along - near - slope * k * c0;
        let qc = dot(offset, offset) - along * along - c0 * c0;
        let disc = qb * qb - qa * qc;
        if qa > 1e-5 {
            if disc <= 0.0 { continue; }
            let root = sqrt(disc);
            t0 = max(t0, (-qb - root) / qa);
            t1 = min(t1, (-qb + root) / qa);
        } else if qa < -1e-5 && disc > 0.0 {
            // The ray enters the cone and stays in, or leaves it for good.
            let root = sqrt(disc);
            if k > 0.0 { t0 = max(t0, (-qb - root) / qa); } else { t1 = min(t1, (-qb + root) / qa); }
        }
        if t1 <= t0 { continue; }
        let miss = max(0.3, sqrt(max(0.0, dot(offset, offset) - near * near)));
        let from_a = atan((t0 - near) / miss);
        let to_a = atan((t1 - near) / miss);
        var sum = 0.0;
        for (var n = 0; n < 8; n++) {
            let u = tan(mix(from_a, to_a, (f32(n) + 0.5) / 8.0)) * miss;
            let delta = (near + u) * ray - offset;
            let z = clamp(dot(delta, axis), 0.0, range);
            let width = start + z * slope;
            let r = (delta - axis * z) / width;
            let s = max(0.0, 1.0 - dot(r, r));
            let fade = 1.0 - z / range;
            sum += s * s * fade * fade / (1.0 + 0.35 * z * z) * (miss * miss + u * u);
        }
        // Air sends little light back to who looks along the beam.
        let back = 1.0 - 0.7 * max(k, 0.0);
        // Headlamps are far brighter than the lights of a scene, for the road.
        let lamp = select(1.0, 0.00015, li.color.w > 1.5);
        result += li.color.rgb * (0.1 * back * lamp * sum * (to_a - from_a) / (8.0 * miss));
    }
    return result;
}

// The moon, and stars between the clouds.
fn lights_of_night(dir: vec3<f32>) -> vec3<f32> {
    let night = smoothstep(0.35, 1.0, frame.weather.y) * (1.0 - smoothstep(0.1, 0.5, frame.weather.x));
    if night <= 0.0 || dir.y <= 0.0 { return vec3<f32>(0.0); }
    let clear = 1.0 - smoothstep(0.42, 0.60, cloud_bank(dir.xz / (dir.y + 0.065) * vec2<f32>(0.86, 1.32) + vec2<f32>(12.3, 2.6)));
    // Even over the sky: cells on the sides of a cube.
    let a = abs(dir);
    let most = max(a.x, max(a.y, a.z));
    let side = select(select(vec2<f32>(dir.x, dir.y), vec2<f32>(dir.y, dir.z), a.x == most), vec2<f32>(dir.x, dir.z) + 5.0, a.y == most);
    let q = side / most * 95.0;
    let cell = floor(q);
    let own = cloud_hash(cell + 0.5);
    let at = vec2<f32>(cloud_hash(cell + 11.1), cloud_hash(cell + 23.7)) * 0.6 + 0.2;
    let point = smoothstep(0.11, 0.0, length(fract(q) - at));
    let star = point * pow(smoothstep(0.86, 1.0, own), 2.0) * smoothstep(0.02, 0.25, dir.y) * 0.9;
    let d = dot(dir, frame.sun_dir.xyz);
    let r = acos(clamp(d, -1.0, 1.0)) / 0.0105;
    let spots = mix(0.72, 1.0, cloud_noise(side / most * 260.0));
    let moon = smoothstep(1.0, 0.93, r) * spots * 0.85 * mix(0.25, 1.0, clear) + 0.055 * exp(-r * 0.20);
    return (vec3<f32>(0.80, 0.88, 1.0) * star * clear + vec3<f32>(0.94, 0.95, 0.90) * moon) * night;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    if frame.background.w < 0.5 {
        return vec4<f32>(frame.background.rgb, 1.0);
    }
    let far = frame.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - frame.camera_pos.xyz);
    if frame.sky_ground.w > 0.5 {
        return vec4<f32>(daylight_sky(dir) + shafts(dir, 10000.0) + lights_of_night(dir), 1.0);
    }
    var c = sky_color(dir);
    if frame.sun_dir.w > 0.5 && frame.sky_horizon.w > 0.5 {
        let d = dot(dir, frame.sun_dir.xyz);
        c += frame.sun_color.rgb * (smoothstep(0.9995, 0.9998, d) * 4.0 + pow(max(d, 0.0), 300.0) * 0.4);
    }
    return vec4<f32>(c, 1.0);
}

// ---- meshes -------------------------------------------------------------

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@vertex
fn vs_mesh(v: MeshIn, @builtin(instance_index) id: u32) -> MeshOut {
    return placed(v, order[id]);
}

// A vertex its bones move (up to four, blended).
@vertex
fn vs_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> MeshOut {
    return bent(v, joints, weights, order[id]);
}

fn bent(v: MeshIn, joints: vec4<u32>, weights: vec4<f32>, entry: u32) -> MeshOut {
    let b = objects[entry & OBJECT].skin.x;
    let skin = bones[b + joints.x] * weights.x + bones[b + joints.y] * weights.y
        + bones[b + joints.z] * weights.z + bones[b + joints.w] * weights.w;
    var posed = v;
    posed.pos = (skin * vec4<f32>(v.pos, 1.0)).xyz;
    posed.normal = normalize((skin * vec4<f32>(v.normal, 0.0)).xyz);
    return moved(posed, v, entry);
}

fn placed(v: MeshIn, entry: u32) -> MeshOut {
    return moved(v, v, entry);
}

// `rest` is the vertex before its bones moved it.
fn moved(v: MeshIn, rest: MeshIn, entry: u32) -> MeshOut {
    let id = entry & OBJECT;
    var world = objects[id].model * vec4<f32>(v.pos, 1.0);
    let has = u32(objects[id].worn.z);
    if (has & HAS_DENTS) != 0u {
        world += vec4<f32>(pushed_in(v.pos, v.uv, id), 0.0);
    }
    var own = vec4<f32>(rest.pos, 1.0);
    if (has & IS_COPY) != 0u {
        own = bones[objects[id].skin.x] * own;
    }
    var o: MeshOut;
    o.id = entry;
    o.pos = frame.view_proj * world;
    o.world = world.xyz;
    o.normal = (objects[id].normal * vec4<f32>(v.normal, 0.0)).xyz;
    o.uv = v.uv;
    let m = objects[id].model;
    let size = vec3<f32>(length(m[0].xyz), length(m[1].xyz), length(m[2].xyz));
    o.own = own.xyz * size;
    o.own_n = rest.normal / max(size, vec3<f32>(1e-6));
    return o;
}

// The surface a shadow falls on: the mesh's own normal (no normal map), and
// how far this pixel turns its disk of taps, so steps between them turn into
// fine grain.
struct Facing {
    plane: vec3<f32>,
    turn: f32,
}

// Even in every part of the picture, with neighbours far apart.
fn grain(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

// `count` places evenly over a disk of radius 1.
fn spiral(i: u32, count: u32, turn: f32) -> vec2<f32> {
    let angle = f32(i) * 2.3999632 + turn;
    return sqrt((f32(i) + 0.5) / f32(count)) * vec2<f32>(cos(angle), sin(angle));
}

struct Emitter {
    // Orthographic: metres per unit depth in x. A spot: the depth where its
    // distance becomes endless in y.
    projection: vec2<f32>,
    // The penumbra's radius in texels for each unit of gap.
    scale: f32,
    // How far blockers are looked for, and the widest penumbra, in texels.
    reach: f32,
    widest: f32,
    // How the surface's depth changes from texel to texel.
    slope: vec2<f32>,
    turn: f32,
}

// Contact hardening (Fernando 2005): how far off the blockers are says how
// wide the penumbra is. What blocks lies before both the place itself and
// the plane of its surface, so a wide disk does not find the surface.
fn visibility(pixel: vec2<f32>, z: f32, layer: i32, origin: vec2<f32>, side: f32, e: Emitter) -> f32 {
    let size = f32(textureDimensions(shadow_map).x);
    let lo = origin + 0.5;
    let hi = origin + side - 0.5;
    // Orthographic: metres. A spot: (receiver - blocker) / blocker, by
    // similar triangles.
    var unit = e.projection.x;
    if layer == i32(CASCADES) { unit = 1.0 / max(e.projection.y - z, 1e-6); }
    var gap = 0.0;
    var blockers = 0.0;
    if e.reach <= 3.0 {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let tap = clamp(pixel + vec2<f32>(f32(x), f32(y)) * 3.0, lo, hi);
                let d = textureLoad(shadow_map, vec2<i32>(tap), layer, 0);
                if d < z {
                    gap += (z - d) * unit;
                    blockers += 1.0;
                }
            }
        }
    } else {
        for (var i = 0u; i < 16u; i++) {
            let tap = clamp(pixel + spiral(i, 16u, e.turn) * e.reach, lo, hi);
            let d = textureLoad(shadow_map, vec2<i32>(tap), layer, 0);
            let before = z + min(dot(e.slope, tap - pixel), 0.0);
            if d < before {
                gap += (before - d) * unit;
                blockers += 1.0;
            }
        }
        // No part of the light is seen from here.
        if blockers > 15.5 { return 0.0; }
    }
    if blockers == 0.0 { return 1.0; }
    let radius = clamp(gap * e.scale / blockers, 1.15, e.widest);
    var sum = 0.0;
    var weight = 0.0;
    if radius <= 4.5 {
        // Centre-weighted disk. Clamp bilinear footprints inside the current tile.
        for (var y = -2; y <= 2; y++) {
            for (var x = -2; x <= 2; x++) {
                let delta = vec2<f32>(f32(x), f32(y)) * 0.5;
                let w = max(0.0, 1.2 - dot(delta, delta));
                if w > 0.0 {
                    let tap = clamp(pixel + delta * radius, lo, hi);
                    sum += w * textureSampleCompareLevel(shadow_map, shadow_sampler, tap / size, layer, z);
                    weight += w;
                }
            }
        }
        return sum / weight;
    }
    // The same disk, with more taps the wider it is.
    let count = clamp(u32(radius * 2.5), 16u, 48u);
    for (var i = 0u; i < count; i++) {
        let delta = spiral(i, count, e.turn) * 1.0954;
        let w = max(0.0, 1.2 - dot(delta, delta));
        let tap = clamp(pixel + delta * radius, lo, hi);
        let before = z + min(dot(e.slope, tap - pixel), 0.0);
        sum += w * textureSampleCompareLevel(shadow_map, shadow_sampler, tap / size, layer, before);
        weight += w;
    }
    return sum / weight;
}

// The sun's shadow: 1 lit, 0 in shadow.
fn sun_shadow(world: vec3<f32>, n: vec3<f32>, on: Facing) -> f32 {
    if frame.sun_color.w < 0.5 {
        return 1.0;
    }
    let depth = -(frame.view * vec4<f32>(world, 1.0)).z;
    var c = 0u;
    if depth > frame.splits.x { c = 1u; }
    if depth > frame.splits.y { c = 2u; }
    if depth > frame.splits.z { return 1.0; }
    // The depth pass already applies slope bias. A fixed fraction of its
    // depth range can remove the entire shadow of a small object.
    let bias = 0.45 * frame.sun_texels[c];
    let p = frame.cascades[c] * vec4<f32>(world + n * bias, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || p.z > 1.0 {
        return 1.0;
    }
    let side = f32(textureDimensions(shadow_map).x);
    let m = frame.cascades[c];
    let span = 1.0 / length(vec3<f32>(m[0].z,m[1].z,m[2].z));
    var e: Emitter;
    e.projection = vec2<f32>(span, 0.0);
    e.scale = frame.sun_texels.w / frame.sun_texels[c];
    e.widest = frame.splits.w;
    e.reach = 3.0;
    e.turn = on.turn;
    if e.widest > 4.5 {
        // Blockers up to 12 m off are looked for over all of the sun.
        e.reach = clamp(e.scale * 12.0, 3.0, e.widest);
        let x = dot(on.plane, normalize(vec3<f32>(m[0].x, m[1].x, m[2].x)));
        let y = dot(on.plane, normalize(vec3<f32>(m[0].y, m[1].y, m[2].y)));
        let towards = min(dot(on.plane, vec3<f32>(m[0].z, m[1].z, m[2].z)) * span, -0.17);
        e.slope = vec2<f32>(-x, y) * (frame.sun_texels[c] / (span * towards));
    }
    return visibility(uv * side, p.z, i32(c), vec2<f32>(0.), side, e);
}

// The shadow of a spot, or of a bulb: six tiles, a side of the cube each
// (+X, -X, +Y, -Y, +Z, -Z).
fn lamp_shadow(world: vec3<f32>, n: vec3<f32>, li: GpuLight, on: Facing) -> f32 {
    var index = u32(li.inner.y) - 1u;
    var axis = li.dir_outer.xyz;
    let ray = world - li.pos_range.xyz;
    if li.color.w < 0.5 {
        let a = abs(ray);
        if a.x >= a.y && a.x >= a.z {
            axis = vec3<f32>(select(-1.0, 1.0, ray.x >= 0.0), 0.0, 0.0);
        } else if a.y >= a.z {
            axis = vec3<f32>(0.0, select(-1.0, 1.0, ray.y >= 0.0), 0.0);
            index += 2u;
        } else {
            axis = vec3<f32>(0.0, 0.0, select(-1.0, 1.0, ray.z >= 0.0));
            index += 4u;
        }
        if axis.x + axis.y + axis.z < 0.0 { index += 1u; }
    }
    let tiles = frame.light_count.y;
    let side = f32(textureDimensions(shadow_map).x / tiles);
    let depth = dot(ray, axis);
    let bias = 0.45 * depth * li.inner.z / side;
    let m = frame.spot_views[index];
    let clip = m * vec4<f32>(world + n * bias, 1.0);
    if clip.w <= 0.0 || clip.z <= 0.0 || clip.z >= clip.w { return 1.0; }
    let p = clip.xyz / clip.w;
    let pixel = (p.xy * vec2<f32>(0.5, -0.5) + 0.5) * side;
    let origin = vec2<f32>(f32(index % tiles), f32(index / tiles)) * side;
    let near = min(li.pos_range.w * 0.005, 0.02);
    let depth_scale = li.pos_range.w / (li.pos_range.w - near);
    var e: Emitter;
    e.projection = vec2<f32>(0.0, depth_scale);
    e.scale = li.inner.w * side / (depth * li.inner.z);
    e.widest = clamp(side / 32.0, 4.5, 48.0);
    // All of the light, for blockers from a third of the way on.
    e.reach = clamp(e.scale * 2.0, 3.0, e.widest);
    e.turn = on.turn;
    // One over the distance is even across a plane as the light sees it.
    let x = dot(on.plane, normalize(vec3<f32>(m[0].x, m[1].x, m[2].x)));
    let y = dot(on.plane, normalize(vec3<f32>(m[0].y, m[1].y, m[2].y)));
    let towards = min(dot(on.plane, ray), -0.17 * depth);
    e.slope = vec2<f32>(-x, y) * (depth_scale * near * li.inner.z / (side * towards));
    return visibility(origin + pixel, p.z, i32(CASCADES), origin, side, e);
}

fn ggx(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32, f0: vec3<f32>) -> vec3<f32> {
    let h = normalize(v + l);
    let a = max(rough * rough, 0.002);
    let nh = max(dot(n, h), 0.0);
    let nv = max(dot(n, v), 1e-4);
    let nl = max(dot(n, l), 1e-4);
    let d = a * a / (PI * pow(nh * nh * (a * a - 1.0) + 1.0, 2.0));
    let k = a / 2.0;
    let g = (nv / (nv * (1.0 - k) + k)) * (nl / (nl * (1.0 - k) + k));
    let f = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
    return d * g * f / (4.0 * nv * nl);
}

fn shade(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, radiance: vec3<f32>, albedo: vec3<f32>, metallic: f32, rough: f32) -> vec3<f32> {
    let nl = max(dot(n, l), 0.0);
    if nl <= 0.0 {
        return vec3<f32>(0.0);
    }
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let diffuse = albedo * (1.0 - metallic) / PI;
    return (diffuse + ggx(n, v, l, rough, f0)) * radiance * nl;
}

// What light inside a soft surface adds to `shade`: it goes on past the edge
// of the lit side and of a shadow, red the farthest.
fn bleed(n: vec3<f32>, l: vec3<f32>, radiance: vec3<f32>, albedo: vec3<f32>, soft: vec3<f32>, shadow: f32) -> vec3<f32> {
    let facing = dot(n, l);
    let round = max((facing + soft) / (1.0 + soft), vec3<f32>(0.0));
    let open = max(pow(vec3<f32>(shadow), 1.0 / (1.0 + soft * 2.0)), soft * (1.0 - smoothstep(0.0, 0.35, facing)));
    return albedo / PI * radiance * max(round * open - max(facing, 0.0) * shadow, vec3<f32>(0.0));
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

// `falling` in render/probes.rs, for the three colours at once.
fn falling(mean: vec3<f32>, x: vec3<f32>, y: vec3<f32>, z: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let long = sqrt(x * x + y * y + z * z);
    let r = min(long / max(3.0 * mean, vec3<f32>(1e-6)), vec3<f32>(1.0));
    let q = max(0.5 + 0.5 * (x * n.x + y * n.y + z * n.z) / max(long, vec3<f32>(1e-6)), vec3<f32>(1e-4));
    let a = (1.0 - r) / (1.0 + r);
    let p = 1.0 + 2.0 * r;
    return mean * (a + (1.0 - a) * (p + 1.0) * pow(q, p));
}

// Baked light at a place (`LightGrid::at`): the 8 probes round it, those
// behind the surface counting for little.
fn baked_light(world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let dims = vec3<i32>(textureDimensions(grid_mean));
    let step = frame.grid_size.xyz / vec3<f32>(dims);
    let p = world + n * frame.grid_size.w;
    let f = clamp((p - frame.grid_min.xyz) / step - 0.5, vec3<f32>(0.0), vec3<f32>(dims - 1));
    let lo = vec3<i32>(floor(f));
    let t = f - floor(f);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var k = 0; k < 8; k++) {
        let up = vec3<i32>(k & 1, (k >> 1u) & 1, (k >> 2u) & 1);
        let i = min(lo + up, dims - 1);
        let near = mix(1.0 - t, t, vec3<f32>(up));
        let at = frame.grid_min.xyz + (vec3<f32>(i) + 0.5) * step;
        let to = at - p;
        let facing = dot(to / max(length(to), 1e-6), n) * 0.5 + 0.5;
        let w = near.x * near.y * near.z * (facing * facing + 0.15);
        if w <= 0.0 {
            continue;
        }
        total += w;
        sum += w * falling(textureLoad(grid_mean, i, 0).rgb, textureLoad(grid_x, i, 0).rgb,
            textureLoad(grid_y, i, 0).rgb, textureLoad(grid_z, i, 0).rgb, n);
    }
    return sum / max(total, 1e-6);
}

// The soft light on a surface: white under an even white sky.
fn soft_light(world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if frame.grid_min.w > 1.5 {
        return vec3<f32>(0.0);
    }
    if frame.grid_min.w > 0.5 {
        return baked_light(world, n);
    }
    // The sky colours, by which way the surface faces. Overhead it is half
    // horizon, half zenith (less blue).
    let overhead = mix(frame.sky_horizon.rgb, frame.sky_top.rgb, 0.5);
    return mix(frame.sky_ground.rgb, overhead, n.y * 0.5 + 0.5) * frame.sky_top.w;
}

// Measure line width in pixels. Fade each axis separately before its
// projected cells get small enough to shimmer near the horizon.
fn grid_line(p: vec2<f32>) -> f32 {
    let footprint = max(fwidth(p), vec2<f32>(0.00001));
    let pixels = abs(fract(p + 0.5) - 0.5) / footprint;
    let lines = (1.0 - smoothstep(vec2<f32>(0.05), vec2<f32>(1.05), pixels))
              * (1.0 - smoothstep(vec2<f32>(0.08), vec2<f32>(0.35), footprint));
    return max(lines.x, lines.y);
}

// A place on a mesh, with its material's maps.
struct Place {
    n: vec3<f32>,
    v: vec3<f32>,           // towards the camera
    base: vec4<f32>,
    albedo: vec3<f32>,      // the base colour with the ground grid on it
    metallic: f32,
    rough: f32,
    occlusion: f32,
    glow: vec3<f32>,
    soft: vec3<f32>,
    reached: vec3<f32>,     // the occlusion as soft surfaces have it
    left: f32,              // how much of the lacquer is left
    on: Facing,
    strands: f32,           // how far its shine runs along `along`
    along: vec3<f32>,
    paint: Paint,           // lacquer and flakes, in paint.wgsl; nothing without
}

fn point_at(in: MeshOut, front: bool) -> Place {
    let object = objects[in.id & OBJECT];
    var s: Place;
    s.n = normalize(in.normal);
    s.strands = max(-object.emissive.w, 0.0);
    // Hair is lit as one body, whichever side of a card is seen.
    if !front && s.strands == 0.0 { s.n = -s.n; }
    s.on = Facing(s.n, grain(in.pos.xy) * 2.0 * PI);
    s.v = normalize(frame.camera_pos.xyz - in.world);
    s.base = object.color;
    let tile = tiles(in);
    let mr = textureSample(metal_rough_tex, base_sampler, tile * object.maps.x);
    s.left = select(1.0, mr.r, object.maps.y > 0.5);
    if object.material.z > 0.0 {
        let seen = textureSample(base_tex, base_sampler, tile * object.material.z);
        s.base = coloured(s.base, seen, object.clean, select(-1.0, 1.0 - mr.r, object.maps.y > 0.5));
    }
    s.base = stained(s.base, in.uv, object.maps.w);
    s.albedo = s.base.rgb;
    if object.emissive.w > 0.5 {
        let minor = grid_line(in.world.xz);
        let major = grid_line(in.world.xz * 0.2);
        let fade = 1.0 - smoothstep(12.0, 42.0, distance(frame.camera_pos.xyz, in.world));
        s.albedo *= 1.0 - fade * max(0.20 * minor, 0.36 * major);
    }
    s.occlusion = textureSample(occlusion_tex, base_sampler, in.uv).r;
    s.soft = object.soft.rgb;
    s.reached = pow(vec3<f32>(s.occlusion), 1.0 / (1.0 + s.soft * 1.4));
    s.glow = shining(object.emissive.rgb, object.lamp, in.uv) * textureSample(emissive_tex, base_sampler, select(in.uv, tile, object.maps.z > 0.5)).rgb;
    s.metallic = object.material.x * mr.b;
    s.rough = clamp(object.material.y * mr.g, 0.04, 1.0);
    s.along = down_uv(s.n, in.world, tile);
    if object.material.w > 0.0 {
        s.n = bumped(s.n, in.world, tile, textureSample(normal_tex, base_sampler, tile).xyz, object.material.w);
    }
    s = finished(in, s);
    // A lacquer has its own drops (`water` in paint.wgsl).
    if frame.weather.x > 0.0 && object.coat.x <= 0.0 { s = rained(s, in.world, 0.0); }
    return s;
}

// ---- rain on what lies open to the sky --------------------------------------

// How the rings of drops tilt the water of a puddle.
fn rings(p: vec2<f32>) -> vec2<f32> {
    var tilt = vec2<f32>(0.0);
    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let q = p * (3.1 + k * 1.7) + k * 17.3;
        let cell = floor(q);
        let age = fract(frame.weather.z * (0.9 + 0.2 * k) + cloud_hash(cell + k));
        let at = (vec2<f32>(cloud_hash(cell + 3.1), cloud_hash(cell + 7.7)) - 0.5) * 0.45;
        let d = fract(q) - 0.5 - at;
        let r = length(d);
        let front = r - age * 0.34;
        tilt += d / max(r, 1e-3) * sin(front * 70.0) * exp(-abs(front) * 30.0) * (1.0 - age);
    }
    return tilt;
}

// Wet it is darker where water soaks in, and smooth; in the hollows of what
// is level puddles stand. `loose`: soil, where most of it drains away.
fn rained(dry: Place, world: vec3<f32>, loose: f32) -> Place {
    var s = dry;
    let up = s.on.plane.y;
    // Rooms and what lies under something get none.
    let open = smoothstep(0.30, 0.75, s.occlusion);
    let wet = frame.weather.x * open * smoothstep(-0.35, 0.30, up) * (1.0 - s.metallic);
    let soaks = smoothstep(0.35, 0.8, s.rough);
    let darker = mix(1.0, mix(0.58, 0.50, loose), wet * soaks);
    s.rough = mix(s.rough, max(s.rough * mix(0.38, 0.92, loose), 0.14), wet);
    let far = distance(frame.camera_pos.xyz, world);
    let pool = smoothstep(0.53, 0.63, cloud_bank(world.xz * 0.31)) * smoothstep(0.990, 0.9985, up)
        * frame.weather.x * open * (1.0 - loose * 0.75);
    if pool > 0.0 {
        var level = vec3<f32>(0.0, 1.0, 0.0);
        if far < 22.0 {
            let t = rings(world.xz) * 0.11 * (1.0 - smoothstep(5.0, 22.0, far));
            level = normalize(vec3<f32>(t.x, 1.0, t.y));
        }
        s.n = normalize(mix(s.n, level, pool));
        s.rough = mix(s.rough, 0.05, pool);
    }
    let shade = darker * (1.0 - 0.30 * pool);
    s.base = vec4<f32>(s.base.rgb * shade, s.base.a);
    s.albedo *= shade;
    return s;
}

// The light from all around: soft, with a broad shine outdoors.
fn indirect(s: Place, world: vec3<f32>) -> vec3<f32> {
    let ambient = soft_light(world, s.n);
    if frame.sky_ground.w > 0.5 {
        // Approximate the broad sky reflection with the three sky colours.
        // Rough surfaces see a wider, dimmer reflection. No cloud sampling
        // or extra textures are needed in the object pass.
        var mirror = s.n;
        if s.strands > 0.0 {
            // A round hair mirrors light all round itself.
            mirror = normalize(mix(s.n, normalize(s.v - s.along * dot(s.along, s.v) + s.n * 0.02), s.strands * 0.7));
        }
        let reflected = reflect(-s.v, mirror);
        let radiance = mix(sky_color(reflected), ambient, s.rough * s.rough);
        let f0 = mix(vec3<f32>(0.04), s.albedo, s.metallic);
        let grazing = pow(1.0 - clamp(dot(s.n, s.v), select(0.0, 0.45, s.strands > 0.0), 1.0), 5.0);
        let fresnel = f0 + (max(vec3<f32>(1.0 - s.rough), f0) - f0) * grazing;
        let diffuse = s.albedo * ambient * (1.0 - s.metallic) * (1.0 - fresnel);
        let specular = radiance * fresnel * (1.0 - 0.6 * s.rough) * frame.sky_top.w;
        return diffuse * s.reached + specular * s.occlusion;
    }
    return s.albedo * ambient * (1.0 - s.metallic * 0.5) * s.reached;
}

// What hair shines with in a light: its own colour at the surface, and
// tinted from inside. Its broad shine stands for `shade`'s.
fn hair_shine(s: Place, l: vec3<f32>, radiance: vec3<f32>) -> vec3<f32> {
    let h = normalize(l + s.v);
    let facing = clamp(dot(s.n, l) * 0.75 + 0.25, 0.0, 1.0);
    let first = along_strand(normalize(s.along + s.n * 0.08), h, 90.0) * 0.05;
    let second = along_strand(normalize(s.along - s.n * 0.12), h, 18.0) * 0.4;
    return (vec3<f32>(first) + s.albedo * second) * radiance * facing * s.strands * s.occlusion;
}

// The tangent of `DROP` in render/lamps.rs: straight ahead lies so far above
// the middle of a beam's cone.
const DROP: f32 = 0.1405;

// How a headlamp spreads its light: most of it far down the road, so that it
// is lit evenly. The dipped beam ends in a flat edge just below straight
// ahead, with a little light above it for signs.
fn beam(li: GpuLight, ray: vec3<f32>) -> f32 {
    let axis = normalize(li.dir_outer.xyz);
    let beside = cross(axis, vec3<f32>(0.0, 1.0, 0.0));
    let side = beside / max(length(beside), 1e-4);
    let along = max(dot(ray, axis), 0.05);
    let across = dot(ray, side) / along;
    let rise = dot(ray, cross(side, axis)) / along - DROP;
    let low = 1.0 / ((1.0 + 2200.0 * rise * rise) * (1.0 + 5.0 * across * across));
    if li.color.w > 2.5 {
        return 0.4 * low + 0.6 / (1.0 + 900.0 * rise * rise + 60.0 * across * across);
    }
    return mix(low, 0.012, smoothstep(-0.012, -0.003, rise));
}

// The sun and the lamps.
fn direct(s: Place, world: vec3<f32>) -> vec3<f32> {
    var c = vec3<f32>(0.0);
    if frame.sun_dir.w > 0.5 {
        let l = normalize(frame.sun_dir.xyz);
        let lit = sun_shadow(world, s.n, s.on);
        c += answer(s, l, frame.sun_color.rgb, frame.sun_texels.w) * lit;
        if s.soft.r > 0.0 { c += bleed(s.n, l, frame.sun_color.rgb, s.albedo, s.soft, lit); }
        if s.strands > 0.0 { c += hair_shine(s, l, frame.sun_color.rgb * lit); }
    }
    for (var i = 0u; i < min(frame.light_count.x, MAX_LIGHTS); i++) {
        let li = frame.lights[i];
        let to = li.pos_range.xyz - world;
        let dist = length(to);
        let l = to / max(dist, 1e-4);
        // Inverse square, windowed to reach zero at the range.
        let w = clamp(1.0 - pow(dist / li.pos_range.w, 4.0), 0.0, 1.0);
        var att = w * w / max(dist * dist, 0.01);
        var towards = l;
        var faces = dot(s.n, l) > 0.0;
        if li.color.w > 0.5 {
            let cd = dot(-l, normalize(li.dir_outer.xyz));
            att *= smoothstep(li.dir_outer.w, li.inner.x, cd);
        }
        if li.color.w > 1.5 && li.color.w < 3.5 {
            // A beam only grazes the road, and all that stands in it is far
            // brighter. The picture has no exposure that gets used to that:
            // the light falls as if from a little higher up.
            att *= beam(li, -l) * smoothstep(-0.03, 0.0, dot(s.on.plane, l));
            towards = normalize(l + vec3<f32>(0.0, 0.25, 0.0));
            faces = true;
        }
        var lit = 1.0;
        if li.inner.y > 0.0 && att > 0.0 && faces {
            lit = lamp_shadow(world, s.n, li, s.on);
        }
        c += answer(s, towards, li.color.rgb * att * lit, li.inner.w / max(dist, 1e-4));
        if s.soft.r > 0.0 && att > 0.0 { c += bleed(s.n, l, li.color.rgb * att, s.albedo, s.soft, lit); }
        if s.strands > 0.0 && att > 0.0 { c += hair_shine(s, l, li.color.rgb * att * lit); }
    }
    return c;
}

// ACES-like filmic curve (the frame is sRGB). `uncurve` in render/screen.rs undoes it.
fn curve(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Light as the picture shows it.
fn developed(c: vec3<f32>, world: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    return hazed(curve(c), world, v);
}

// The same of what is as the picture shows it already.
fn hazed(mapped: vec3<f32>, world: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    if frame.sky_ground.w > 0.5 {
        // The sky bypasses the filmic curve. Blend in the same linear
        // display space, and leave nearby props and the grid crisp.
        let metres = max(0.0, distance(world, frame.camera_pos.xyz) - 6.0);
        let transmission = exp(-4.60517 * metres * metres / (frame.sky_ground.w * frame.sky_ground.w));
        let d = clamp(dot(-v, frame.sun_dir.xyz), 0.0, 1.0);
        let sun = frame.sun_color.rgb * (frame.sun_dir.w * frame.sky_horizon.w);
        let haze = frame.sky_horizon.rgb + sun * (0.115 * pow(d, 19.0) + 0.24 * pow(d, 128.0));
        return mix(haze, mapped, transmission) + shafts(-v, distance(world, frame.camera_pos.xyz));
    }
    return mapped;
}

@fragment
fn fs_mesh(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = point_at(in, front);
    let c = lacquered(s, in.world, body(s, in.world), lacquer_sky(s, in.world)) + direct(s, in.world) + s.glow;
    let whole = over_pane(s, in.world, vec4<f32>(c, s.base.a));
    return vec4<f32>(developed(whole.rgb, in.world, s.v), whole.a);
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
fn fs_cut(in: MeshOut, @builtin(front_facing) front: bool) -> CutOut {
    let s = point_at(in, front);
    let object = objects[in.id & OBJECT];
    let mask = samples(covered(s.base.a, tiles(in) * object.material.z, object.soft.w));
    let c = lacquered(s, in.world, body(s, in.world), lacquer_sky(s, in.world)) + direct(s, in.world) + s.glow;
    if mask == 0u { discard; }
    return CutOut(vec4<f32>(developed(c, in.world, s.v), 1.0), mask);
}

@fragment
fn fs_pick(in: MeshOut) -> @location(0) u32 {
    let object = objects[in.id & OBJECT];
    var alpha = object.color.a;
    if object.material.z > 0.0 {
        alpha *= textureSample(base_tex, base_sampler, in.uv * object.material.z).a;
    }
    if alpha < max(object.soft.w, 0.004) { discard; }
    return object.skin.y;
}
