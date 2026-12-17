// The game renderer (engine plan G2.15): sky, lit meshes with a cascaded
// sun shadow and up to 16 point/spot lights, and textured quads (sprites,
// tiles, particles, HUD).

const MAX_LIGHTS: u32 = 16u;
const CASCADES: u32 = 3u;
const PI: f32 = 3.14159265;

struct GpuLight {
    pos_range: vec4<f32>,  // xyz position, w range
    color: vec4<f32>,      // rgb × intensity, w kind (0 point, 1 spot)
    dir_outer: vec4<f32>,  // xyz direction the spot points, w cos(outer)
    inner: vec4<f32>,      // x cos(inner)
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
    splits: vec4<f32>,      // view-space distances where cascades end
    cascades: array<mat4x4<f32>, 3>,
    light_count: vec4<u32>,
    lights: array<GpuLight, 16>,
    background: vec4<f32>,  // rgb linear, w 1 when the sky is shown instead
    grid_min: vec4<f32>,    // the baked grid's corner, w 0 live, 1 baked, 2 no soft light
    grid_size: vec4<f32>,   // its size, w how far off a surface it is read
    studio: vec4<f32>,      // for studio.wgsl: x 1 in a flat view, y how much nearer edges are there, z the grid's axis
}

struct Object {
    model: mat4x4<f32>,
    normal: mat4x4<f32>,
    color: vec4<f32>,       // linear RGBA
    material: vec4<f32>,    // x metallic, y roughness, z has texture, w strength of the normal map (0 none)
    emissive: vec4<f32>, // rgb glow, w enables the optional ground grid
    skin: vec4<u32>,        // x where its bones start in the palette, y its number in the ID picture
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
        let rim = mix(horizon, vec3<f32>(1.0), 0.55) + aureole * 0.55;
        let base = mix(middle, horizon, 0.38) * 0.86;
        let cloud = mix(rim, base, smoothstep(0.56, 0.85, bank) * 0.8);
        sky = mix(sky, cloud, cover * smoothstep(0.015, 0.105, y) * 0.83);
    }
    sky += sun * (0.42 * pow(d, 720.0) + 1.8 * smoothstep(0.99974, 0.99984, d));
    return mix(sky, frame.sky_ground.rgb, smoothstep(0.0, 0.34, -dir.y));
}

// Integrate the visible chord through the beam, clipped at the first surface.
fn shafts(ray: vec3<f32>, far_t: f32) -> vec3<f32> {
    var result = vec3<f32>(0.0);
    for (var i = 0u; i < min(frame.light_count.x, MAX_LIGHTS); i++) {
        let li = frame.lights[i];
        if li.color.w < 0.5 { continue; }
        let axis = normalize(li.dir_outer.xyz);
        let offset = li.pos_range.xyz - frame.camera_pos.xyz;
        let k = dot(ray, axis);
        let sin2 = max(0.0001, 1.0 - k * k);
        let t = (dot(offset, ray) - k * dot(offset, axis)) / sin2;
        let delta = t * ray - offset;
        let z = dot(delta, axis);
        if z <= 0.0 || z >= li.pos_range.w || t <= 0.0 { continue; }
        let cosine = li.dir_outer.w;
        let width = 0.14 + z * sqrt(max(0.0,1.0-cosine*cosine)) / max(0.01,cosine);
        let r = (delta - axis * z) / width;
        let s = max(0.0, 1.0-dot(r,r));
        let h = width * sqrt(s/sin2);
        let chord = max(0.0, min(far_t,t+h)-max(0.0,t-h));
        let fade = 1.0-z/li.pos_range.w;
        result += li.color.rgb * (0.055*chord*s*s*fade*fade/(1.0+0.35*z*z));
    }
    return result;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    if frame.background.w < 0.5 {
        return vec4<f32>(frame.background.rgb, 1.0);
    }
    let far = frame.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - frame.camera_pos.xyz);
    if frame.sky_ground.w > 0.5 {
        return vec4<f32>(daylight_sky(dir)+shafts(dir,10000.0), 1.0);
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

struct MeshOut {
    @location(3) @interpolate(flat) id: u32,
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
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
    let entry = order[id];
    let b = objects[entry & OBJECT].skin.x;
    let skin = bones[b + joints.x] * weights.x + bones[b + joints.y] * weights.y
        + bones[b + joints.z] * weights.z + bones[b + joints.w] * weights.w;
    var posed = v;
    posed.pos = (skin * vec4<f32>(v.pos, 1.0)).xyz;
    posed.normal = normalize((skin * vec4<f32>(v.normal, 0.0)).xyz);
    return placed(posed, entry);
}

fn placed(v: MeshIn, entry: u32) -> MeshOut {
    let id = entry & OBJECT;
    let world = objects[id].model * vec4<f32>(v.pos, 1.0);
    var o: MeshOut;
    o.id = entry;
    o.pos = frame.view_proj * world;
    o.world = world.xyz;
    o.normal = (objects[id].normal * vec4<f32>(v.normal, 0.0)).xyz;
    o.uv = v.uv;
    return o;
}

// The sun's shadow: 1 lit, 0 in shadow (3×3 PCF in the right cascade).
fn sun_shadow(world: vec3<f32>, n: vec3<f32>) -> f32 {
    if frame.sun_color.w < 0.5 {
        return 1.0;
    }
    let depth = -(frame.view * vec4<f32>(world, 1.0)).z;
    var c = 0u;
    if depth > frame.splits.x { c = 1u; }
    if depth > frame.splits.y { c = 2u; }
    if depth > frame.splits.z { return 1.0; }
    // Push along the normal by about a texel of this cascade.
    let bias = 0.02 * f32(c + 1u);
    let p = frame.cascades[c] * vec4<f32>(world + n * bias, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || p.z > 1.0 {
        return 1.0;
    }
    let texel = 1.0 / vec2<f32>(textureDimensions(shadow_map).xy);
    var lit = 0.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            lit += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2<f32>(f32(x), f32(y)) * texel, i32(c), p.z - 0.001);
        }
    }
    return lit / 9.0;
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

@fragment
fn fs_mesh(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let object = objects[in.id & OBJECT];
    var n = normalize(in.normal);
    if !front { n = -n; }
    let v = normalize(frame.camera_pos.xyz - in.world);
    var base = object.color;
    if object.material.z > 0.5 {
        base *= textureSample(base_tex, base_sampler, in.uv);
    }
    var albedo = base.rgb;
    if object.emissive.w > 0.5 {
        let minor = grid_line(in.world.xz);
        let major = grid_line(in.world.xz * 0.2);
        let fade = 1.0 - smoothstep(12.0, 42.0, distance(frame.camera_pos.xyz, in.world));
        albedo *= 1.0 - fade * max(0.20 * minor, 0.36 * major);
    }
    let mr = textureSample(metal_rough_tex, base_sampler, in.uv);
    let occlusion = textureSample(occlusion_tex, base_sampler, in.uv).r;
    let glow = textureSample(emissive_tex, base_sampler, in.uv).rgb;
    let metallic = object.material.x * mr.b;
    let rough = clamp(object.material.y * mr.g, 0.04, 1.0);
    if object.material.w > 0.0 {
        n = bumped(n, in.world, in.uv, textureSample(normal_tex, base_sampler, in.uv).xyz, object.material.w);
    }
    let ambient = soft_light(in.world, n);
    var c = albedo * ambient * (1.0 - metallic * 0.5) * occlusion;
    if frame.sky_ground.w > 0.5 {
        // Approximate the broad sky reflection with the three sky colours.
        // Rough surfaces see a wider, dimmer reflection. No cloud sampling
        // or extra textures are needed in the object pass.
        let reflected = reflect(-v, n);
        let radiance = mix(sky_color(reflected), ambient, rough * rough);
        let f0 = mix(vec3<f32>(0.04), albedo, metallic);
        let grazing = pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0);
        let fresnel = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * grazing;
        let diffuse = albedo * ambient * (1.0 - metallic) * (1.0 - fresnel);
        let specular = radiance * fresnel * (1.0 - 0.6 * rough) * frame.sky_top.w;
        c = (diffuse + specular) * occlusion;
    }
    if frame.sun_dir.w > 0.5 {
        let l = normalize(frame.sun_dir.xyz);
        c += shade(n, v, l, frame.sun_color.rgb, albedo, metallic, rough) * sun_shadow(in.world, n);
    }
    for (var i = 0u; i < min(frame.light_count.x, MAX_LIGHTS); i++) {
        let li = frame.lights[i];
        let to = li.pos_range.xyz - in.world;
        let dist = length(to);
        let l = to / max(dist, 1e-4);
        // Inverse square, windowed to reach zero at the range.
        let w = clamp(1.0 - pow(dist / li.pos_range.w, 4.0), 0.0, 1.0);
        var att = w * w / max(dist * dist, 0.01);
        if li.color.w > 0.5 {
            let cd = dot(-l, normalize(li.dir_outer.xyz));
            att *= smoothstep(li.dir_outer.w, li.inner.x, cd);
        }
        c += shade(n, v, l, li.color.rgb * att, albedo, metallic, rough);
    }
    c += object.emissive.rgb * glow;
    // ACES-like filmic curve (the frame is sRGB).
    let x = c;
    let mapped = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    if frame.sky_ground.w > 0.5 {
        // The sky bypasses the filmic curve. Blend in the same linear
        // display space, and leave nearby props and the grid crisp.
        let metres = max(0.0, distance(in.world, frame.camera_pos.xyz) - 6.0);
        let transmission = exp(-4.60517 * metres * metres / (frame.sky_ground.w * frame.sky_ground.w));
        let d = clamp(dot(-v, frame.sun_dir.xyz), 0.0, 1.0);
        let sun = frame.sun_color.rgb * (frame.sun_dir.w * frame.sky_horizon.w);
        let haze = frame.sky_horizon.rgb + sun * (0.115 * pow(d, 19.0) + 0.24 * pow(d, 128.0));
        return vec4<f32>(mix(haze, mapped, transmission)+shafts(-v,distance(in.world,frame.camera_pos.xyz)), base.a);
    }
    return vec4<f32>(mapped, base.a);
}



@fragment
fn fs_pick(in: MeshOut) -> @location(0) u32 {
    let object = objects[in.id & OBJECT];
    var alpha = object.color.a;
    if object.material.z > 0.5 {
        alpha *= textureSample(base_tex, base_sampler, in.uv).a;
    }
    if alpha < 0.004 { discard; }
    return object.skin.y;
}
