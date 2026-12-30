// The ground of a world from a file (`crate::land`). It stands after game.wgsl,
// whose light, shadows and haze it uses.

struct LandU {
    size: vec2<f32>,
    step: f32,                  // metres between two heights
    cell: f32,                  // metres of a cell of what covers it
    count: vec2<f32>,
    cells: vec2<f32>,
    water: vec4<f32>,           // its height, 1 when there is any, seconds, rain
    kinds: array<vec4<f32>, 12>, // metres across, how ragged its edge is, 1 when it may be turned, 1 when grown or loose
}
@group(2) @binding(0) var<uniform> land: LandU;
@group(2) @binding(1) var land_heights: texture_2d<f32>;
@group(2) @binding(2) var land_cover: texture_2d<u32>;
@group(2) @binding(3) var land_colour: texture_2d_array<f32>;
@group(2) @binding(4) var land_relief: texture_2d_array<f32>;
@group(2) @binding(5) var land_sampler: sampler;

const ROCK: u32 = 7u;

struct GroundOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

@vertex
fn vs_ground(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>) -> GroundOut {
    var out: GroundOut;
    // It gives way to what lies at its own height, a road or a lawn: the same
    // place in the picture, a little farther off.
    let eye = frame.camera_pos.xyz;
    let behind = select(eye + (p - eye) * 1.0012, p, frame.studio.x > 0.5);
    out.pos = frame.view_proj * vec4<f32>(behind, 1.0);
    out.world = p;
    out.normal = n;
    return out;
}

// The height of the ground there.
fn bed(at: vec2<f32>) -> f32 {
    let q = clamp((at + land.size * 0.5) / land.step, vec2<f32>(0.0), land.count - 1.0);
    let i = min(floor(q), land.count - 2.0);
    let f = q - i;
    let c = vec2<i32>(i);
    let a = textureLoad(land_heights, c, 0).r;
    let b = textureLoad(land_heights, c + vec2<i32>(1, 0), 0).r;
    let d = textureLoad(land_heights, c + vec2<i32>(0, 1), 0).r;
    let e = textureLoad(land_heights, c + vec2<i32>(1, 1), 0).r;
    return mix(mix(a, b, f.x), mix(d, e, f.x), f.y);
}

struct Cover {
    colour: vec3<f32>,
    facing: vec2<f32>,
    rough: f32,
    open: f32,
}

fn laid(kind: u32, at: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> Cover {
    let layer = i32(kind) - 1;
    let c = textureSampleGrad(land_colour, land_sampler, at, layer, dx, dy);
    let r = textureSampleGrad(land_relief, land_sampler, at, layer, dx, dy);
    return Cover(c.rgb, r.xy * 2.0 - 1.0, r.z, r.w);
}

fn between(a: Cover, b: Cover, t: f32) -> Cover {
    return Cover(mix(a.colour, b.colour, t), mix(a.facing, b.facing, t), mix(a.rough, b.rough, t), mix(a.open, b.open, t));
}

fn covering(kind: u32, p: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> Cover {
    let k = land.kinds[kind];
    let one = laid(kind, p / k.x, dx / k.x, dy / k.x);
    if k.z < 0.5 { return one; }
    // Once more, turned and larger, where a slow noise says so: so nothing
    // is seen to repeat.
    let turn = mat2x2<f32>(0.7771, 0.6293, -0.6293, 0.7771);
    let wide = k.x * 1.37;
    var two = laid(kind, turn * p / wide + 0.37, turn * dx / wide, turn * dy / wide);
    two.facing = transpose(turn) * two.facing;
    return between(one, two, smoothstep(0.38, 0.62, cloud_noise(p * 0.23 + f32(kind) * 7.3)));
}

// Rock on a slope, seen from three sides.
fn cliff(p: vec3<f32>, n: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>) -> Cover {
    let k = land.kinds[ROCK].x;
    let w = pow(abs(n), vec3<f32>(3.0)) / dot(pow(abs(n), vec3<f32>(3.0)), vec3<f32>(1.0));
    let a = laid(ROCK, p.zy / k, dx.zy / k, dy.zy / k);
    let b = laid(ROCK, p.xz / k, dx.xz / k, dy.xz / k);
    let c = laid(ROCK, p.xy / k, dx.xy / k, dy.xy / k);
    return Cover(
        a.colour * w.x + b.colour * w.y + c.colour * w.z,
        a.facing * w.x + b.facing * w.y + c.facing * w.z,
        a.rough * w.x + b.rough * w.y + c.rough * w.z,
        a.open * w.x + b.open * w.y + c.open * w.z,
    );
}

@fragment
fn fs_ground(in: GroundOut) -> @location(0) vec4<f32> {
    let p = in.world.xz;
    let dx = dpdx(in.world);
    let dy = dpdy(in.world);
    // How much of each kind is here, from the four cells around.
    let at = (p + land.size * 0.5) / land.cell - 0.5;
    let f = fract(at);
    var much: array<f32, 12>;
    for (var i = 0; i < 4; i++) {
        let o = vec2<f32>(f32(i & 1), f32(i >> 1));
        let w = mix(1.0 - f, f, o);
        let t = textureLoad(land_cover, vec2<i32>(clamp(floor(at) + o, vec2<f32>(0.0), land.cells - 1.0)), 0);
        let over = f32(t.b) / 255.0;
        much[min(t.r, 11u)] += w.x * w.y * (1.0 - over);
        much[min(t.g, 11u)] += w.x * w.y * over;
    }
    var first = 0u;
    var second = 0u;
    var most = -1.0;
    var next = -1.0;
    for (var k = 0u; k < 12u; k++) {
        if much[k] > most {
            next = most; second = first;
            most = much[k]; first = k;
        } else if much[k] > next {
            next = much[k]; second = k;
        }
    }
    // The two that have most of it, always in the same order.
    let a = min(first, second);
    let b = max(first, second);
    var share = much[b] / max(much[a] + much[b], 1e-4);
    if next > 0.0 {
        // The edge is known to a fraction of a cell: over two cells a kind
        // goes from nothing to all.
        // What is built has a straight edge that only a little grows over.
        let built = land.kinds[a].w < 0.5 || land.kinds[b].w < 0.5;
        let ragged = max(land.kinds[a].y, land.kinds[b].y) * select(select(1.0, 0.16, built), 0.0, a == 0u);
        let rough = (cloud_noise(p * 2.7) - 0.5) + (cloud_noise(p * 9.1) - 0.5) * 0.6;
        let blur = max(length(vec2<f32>(length(dx.xz), length(dy.xz))) * 0.6, 0.006 + ragged * 0.18) / (2.0 * land.cell);
        share = smoothstep(0.5 - blur, 0.5 + blur, share + rough * ragged / land.cell);
    } else {
        share = select(0.0, 1.0, first == b);
    }
    if a == 0u && share < 0.5 { discard; }
    var c: Cover;
    if share < 0.004 && a > 0u {
        c = covering(a, p, dx.xz, dy.xz);
    } else if share > 0.996 || a == 0u {
        c = covering(b, p, dx.xz, dy.xz);
    } else {
        c = between(covering(a, p, dx.xz, dy.xz), covering(b, p, dx.xz, dy.xz), share);
    }
    let main = select(a, b, share > 0.5);
    let up = normalize(in.normal);
    var grown = land.kinds[main].w;
    // Where it is steep nothing grows.
    let steep = smoothstep(0.80, 0.64, up.y + (cloud_noise(p * 0.7) - 0.5) * 0.10) * grown;
    if steep > 0.0 { c = between(c, cliff(in.world, up, dx, dy), steep); }
    // Lighter and darker over wide places.
    let wide = cloud_bank(p * 0.031) * 0.6 + cloud_noise(p * 0.21) * 0.4;
    c.colour *= mix(1.0, 0.72 + 0.56 * wide, 0.35 + 0.65 * grown);
    let distant = distance(frame.camera_pos.xyz, in.world);
    var n = normalize(up + vec3<f32>(c.facing.x, 0.0, c.facing.y) * (0.9 - 0.5 * smoothstep(20.0, 90.0, distant)));
    // Sand and stones by the water are wet.
    let edge = (1.0 - smoothstep(0.05, 0.55, in.world.y - land.water.x + (cloud_noise(p * 0.8) - 0.5) * 0.3)) * land.water.y;
    c.colour *= mix(1.0, mix(0.72, 0.55, grown), edge);
    c.rough = mix(c.rough, 0.38 + 0.25 * grown, edge);

    var s: Place;
    s.n = n;
    s.v = normalize(frame.camera_pos.xyz - in.world);
    s.base = vec4<f32>(c.colour, 1.0);
    s.albedo = c.colour;
    s.metallic = 0.0;
    s.rough = clamp(c.rough, 0.05, 1.0);
    s.occlusion = mix(c.open, 1.0, smoothstep(15.0, 60.0, distant) * 0.7);
    s.reached = vec3<f32>(s.occlusion);
    s.left = 1.0;
    s.on = Facing(up, grain(in.pos.xy) * 2.0 * PI);
    s.along = vec3<f32>(1.0, 0.0, 0.0);
    if frame.weather.x > 0.0 { s = rained(s, in.world, grown); }
    let light = indirect(s, in.world) + direct(s, in.world);
    return vec4<f32>(developed(light, in.world, s.v), 1.0);
}
