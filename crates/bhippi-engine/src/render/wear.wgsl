// Paints marks into a wear map (docs/vehicles/SHADING.md): the mesh is laid
// out flat by its UVs, and every texel knows its place on the model, so a
// mark crosses seams as if they were not there. Red mud, green dust, blue
// scratches, alpha dents.

struct Mark {
    start: vec4<f32>,   // where, and its radius in w
    end: vec4<f32>,     // where a scratch ends, and the strength in w
    kind: vec4<u32>,    // `MarkKind` in render/wear.rs, and a number of its own
}

struct Job {
    mark: u32,
    // Its place among the marks of this picture, from 0 to 1: later ones lie
    // on top, and each texel takes each of them once.
    turn: f32,
    uv: f32,
    // In texels. The mesh is drawn again some texels aside, so that what is
    // read across the edge of a piece fits.
    shift: u32,
}

@group(0) @binding(0) var<storage, read> marks: array<Mark>;
@group(0) @binding(1) var<storage, read> jobs: array<Job>;

const SIDE: f32 = 1024.0;
const MUD: u32 = 0u;
const DUST: u32 = 1u;
const SCRATCH: u32 = 2u;
const DENT: u32 = 3u;

struct Laid {
    @builtin(position) pos: vec4<f32>,
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) mark: u32,
}

@vertex
fn vs_laid(
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @builtin(instance_index) i: u32,
) -> Laid {
    let job = jobs[i];
    var aside = vec2<f32>(0.0);
    if job.shift > 0u {
        let k = job.shift - 1u;
        aside = (vec2<f32>(f32(k & 1u), f32(k >> 1u)) * 2.0 - 1.0) * 2.0 / SIDE;
    }
    let place = uv * job.uv + aside;
    return Laid(vec4<f32>(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, job.turn, 1.0), at, normal, job.mark);
}

fn random(p: vec3<i32>) -> vec4<f32> {
    // pcg4d (Jarzynski and Olano 2020).
    var v = vec4<u32>(vec3<u32>(bitcast<u32>(p.x), bitcast<u32>(p.y), bitcast<u32>(p.z)), 77u) * 1664525u + 1013904223u;
    v.x += v.y * v.w; v.y += v.z * v.x; v.z += v.x * v.y; v.w += v.y * v.z;
    v = v ^ (v >> vec4<u32>(16u));
    v.x += v.y * v.w; v.y += v.z * v.x; v.z += v.x * v.y; v.w += v.y * v.z;
    return vec4<f32>(v >> vec4<u32>(8u)) / 16777216.0;
}

fn noise(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    var sum = 0.0;
    for (var k = 0; k < 8; k++) {
        let up = vec3<i32>(k & 1, (k >> 1u) & 1, (k >> 2u) & 1);
        let near = mix(1.0 - u, u, vec3<f32>(up));
        sum += near.x * near.y * near.z * random(i + up).x;
    }
    return sum;
}

fn rough(p: vec3<f32>) -> f32 {
    return 0.5 * noise(p) + 0.3 * noise(p * 2.1 + 7.0) + 0.2 * noise(p * 4.3 + 19.0);
}

// Another place in the noise for every mark.
fn aside(m: Mark) -> vec3<f32> {
    return random(vec3<i32>(i32(m.kind.y), 3, 5)).xyz * 100.0;
}

fn splash(p: vec3<f32>, m: Mark) -> f32 {
    let q = (p - m.start.xyz) / m.start.w;
    let far = length(q);
    if far > 2.4 { return 0.0; }
    let place = q + aside(m);
    let ragged = rough(place * 2.6);
    let blob = 1.0 - smoothstep(0.62, 0.95, far + (ragged - 0.5) * 1.3);
    // Drops it threw off, the fewer the further.
    let cell = place / 0.34;
    let low = floor(cell - 0.5);
    var drop = 0.0;
    for (var k = 0; k < 8; k++) {
        let c = low + vec3<f32>(f32(k & 1), f32((k >> 1u) & 1), f32((k >> 2u) & 1));
        let r = random(vec3<i32>(c));
        let middle = c + 0.25 + 0.5 * r.xyz;
        let size = 0.12 + 0.34 * r.w * r.w;
        if fract(r.x * 91.0 + r.w * 37.0) > far * 0.36 + 0.1 {
            drop = max(drop, 1.0 - smoothstep(size * 0.6, size, distance(cell, middle)));
        }
    }
    return m.end.w * max(blob * (0.6 + 0.8 * ragged), 0.8 * drop * (1.0 - smoothstep(1.2, 2.4, far)));
}

fn cloud(p: vec3<f32>, m: Mark) -> f32 {
    let q = (p - m.start.xyz) / m.start.w;
    let far = length(q);
    if far > 1.6 { return 0.0; }
    let soft = exp(-2.2 * far * far) * (1.0 - smoothstep(1.2, 1.6, far));
    return m.end.w * soft * (0.55 + 0.9 * rough(q * 1.7 + aside(m)));
}

fn scratches(p: vec3<f32>, normal: vec3<f32>, m: Mark) -> f32 {
    let half = m.start.w;
    let whole = m.end.xyz - m.start.xyz;
    let long = max(length(whole), 1e-4);
    let way = whole / long;
    let q = p - m.start.xyz;
    let t = dot(q, way);
    // Across, along the surface; and off the line, over or under it.
    var side = cross(normal, way);
    side = side / max(length(side), 1e-3);
    let off = abs(dot(q, cross(way, side)));
    let w = dot(q, side);
    if abs(w) > half || t < -half || t > long + half || off > half * 2.0 + long * 0.25 { return 0.0; }
    // Lines, each with its own depth and its own ends. None is thinner than a texel.
    let width = max(half * 0.22, 0.005);
    let line = w / width + (noise(vec3<f32>(t / 0.3, 0.0, 0.0) + aside(m)) - 0.5) * 0.7;
    let r = random(vec3<i32>(i32(floor(line)), i32(m.kind.y), 11));
    let ends = smoothstep(-half * r.y, half * 0.6, t) * (1.0 - smoothstep(long - half * 0.6, long + half * r.z, t));
    let thin = 1.0 - smoothstep(0.25, 0.5, abs(fract(line) - 0.5));
    let edge = 1.0 - smoothstep(0.55, 1.0, abs(w) / half);
    return m.end.w * ends * edge * (0.25 + 0.75 * r.x * thin);
}

fn hollow(p: vec3<f32>, m: Mark, pixel: vec2<f32>) -> f32 {
    let q = (p - m.start.xyz) / m.start.w;
    // Not quite round.
    let far = length(q) * (1.0 + 0.35 * (noise(q * 1.4 + aside(m)) - 0.5));
    let k = max(1.0 - far * far, 0.0);
    let deep = m.end.w * k * k;
    if deep <= 0.0 { return 0.0; }
    // The map has 256 steps. Grain between them keeps the slope smooth.
    return deep + (random(vec3<i32>(vec2<i32>(pixel), 1)).x - 0.5) / 255.0;
}

@fragment
fn fs_mark(in: Laid) -> @location(0) vec4<f32> {
    let m = marks[in.mark];
    switch m.kind.x {
        case MUD: { return vec4<f32>(splash(in.at, m), 0.0, 0.0, 0.0); }
        case DUST: { return vec4<f32>(0.0, cloud(in.at, m), 0.0, 0.0); }
        case SCRATCH: { return vec4<f32>(0.0, 0.0, scratches(in.at, normalize(in.normal), m), 0.0); }
        case DENT: { return vec4<f32>(0.0, 0.0, 0.0, hollow(in.at, m, in.pos.xy)); }
        default: {
            let far = distance(in.at, m.start.xyz) / m.start.w;
            let much = m.end.w * (1.0 - smoothstep(0.7, 1.0, far));
            return vec4<f32>(much, much, 0.0, 0.0);
        }
    }
}

// ---- smaller copies -------------------------------------------------------

@group(0) @binding(2) var larger: texture_2d<f32>;
@group(0) @binding(3) var larger_sampler: sampler;

struct Whole {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_whole(@builtin(vertex_index) i: u32) -> Whole {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Whole(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn fs_smaller(in: Whole) -> @location(0) vec4<f32> {
    return textureSampleLevel(larger, larger_sampler, in.uv, 0.0);
}
