// Materials of the library on a part of a model (render/looks.rs), after
// game.wgsl, dents.wgsl and `uncurve` in one module, in the place of
// paint.wgsl. Up to eight layers, each a painted tile that is laid on from
// three sides in its true size, so nothing stretches and no seam shows. Where
// a layer lies the shape itself tells: its edges, its hollows, what looks up,
// what is near the ground, and noise. docs/vehicles/viewer/matlook.js is the
// same for the page; both must stay alike.

struct MeshOut {
    @location(3) @interpolate(flat) id: u32,
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Its place in the model in metres and its normal there, before bones
    // move it.
    @location(4) own: vec3<f32>,
    @location(5) own_n: vec3<f32>,
    // The same place in the piece that hangs together with it, whose longest
    // side is x, and what turns the model's ways to that one's.
    @location(6) piece: vec3<f32>,
    @location(7) @interpolate(flat) lean: vec4<f32>,
    // Where the ways of the model go in the world.
    @location(8) out_x: vec3<f32>,
    @location(9) out_y: vec3<f32>,
    @location(10) out_z: vec3<f32>,
}

const ROWS: u32 = 10u;

struct Look {
    rows: array<vec4<f32>, 80>,     // ten for each layer (`told` in bhippi-material)
    glass: array<vec4<f32>, 4>,
    more: vec4<f32>,                // how many layers there are, 1 when the first has holes
}

@group(2) @binding(10) var<uniform> look: Look;
@group(2) @binding(11) var tile_color: texture_2d_array<f32>;
@group(2) @binding(12) var tile_shape: texture_2d_array<f32>;
@group(2) @binding(13) var tile_touch: texture_2d_array<f32>;
@group(2) @binding(14) var tile_sampler: sampler;
// Red clouds, green streaks, blue fine grain, alpha blots.
@group(2) @binding(15) var noise_tex: texture_2d<f32>;

// ---- the mesh -------------------------------------------------------------

fn turn_by(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

// `bent`: what its bones do to it. `pieced`: it has frames of its own.
fn laid(rest: MeshIn, plain: MeshOut, bent: mat3x3<f32>, entry: u32, pieced: bool) -> MeshOut {
    var o = plain;
    let id = entry & OBJECT;
    let m = objects[id].model;
    var out = mat3x3<f32>(m[0].xyz, m[1].xyz, m[2].xyz) * bent;
    if (u32(objects[id].worn.z) & IS_COPY) != 0u {
        let p = bones[objects[id].skin.x];
        let size = vec3<f32>(length(m[0].xyz), length(m[1].xyz), length(m[2].xyz));
        if pieced {
            // Its ways are those of the mesh it is like, at a place of its
            // own.
            o.own = (rest.pos + p[3].xyz) * size;
        } else {
            // Its ways are those of the model.
            let place = mat3x3<f32>(p[0].xyz, p[1].xyz, p[2].xyz);
            o.own_n = (place * rest.normal) / max(size, vec3<f32>(1e-6));
            out = out * transpose(place);
        }
    }
    o.out_x = normalize(out[0]);
    o.out_y = normalize(out[1]);
    o.out_z = normalize(out[2]);
    o.piece = o.own;
    o.lean = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    return o;
}

fn in_piece(plain: MeshOut, piece: vec3<f32>, lean: vec4<f32>, entry: u32) -> MeshOut {
    var o = plain;
    let id = entry & OBJECT;
    let m = objects[id].model;
    var at = piece;
    // No two boards have the same grain.
    if (u32(objects[id].worn.z) & IS_COPY) != 0u { at += bones[objects[id].skin.x][3].xyz * 1.7; }
    o.piece = at * (length(m[0].xyz) + length(m[1].xyz) + length(m[2].xyz)) / 3.0;
    o.lean = lean;
    return o;
}

const STILL: mat3x3<f32> = mat3x3<f32>(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);

fn by_bones(joints: vec4<u32>, weights: vec4<f32>, entry: u32) -> mat3x3<f32> {
    let b = objects[entry & OBJECT].skin.x;
    let s = bones[b + joints.x] * weights.x + bones[b + joints.y] * weights.y
        + bones[b + joints.z] * weights.z + bones[b + joints.w] * weights.w;
    return mat3x3<f32>(s[0].xyz, s[1].xyz, s[2].xyz);
}

@vertex
fn vs_look(v: MeshIn, @builtin(instance_index) id: u32) -> MeshOut {
    return laid(v, placed(v, order[id]), STILL, order[id], false);
}

@vertex
fn vs_look_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> MeshOut {
    let entry = order[id];
    return laid(v, bent(v, joints, weights, entry), by_bones(joints, weights, entry), entry, false);
}

@vertex
fn vs_look_pieced(
    v: MeshIn,
    @location(5) piece: vec3<f32>,
    @location(6) lean: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> MeshOut {
    let entry = order[id];
    return in_piece(laid(v, placed(v, entry), STILL, entry, true), piece, lean, entry);
}

@vertex
fn vs_look_pieced_skinned(
    v: MeshIn,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @location(5) piece: vec3<f32>,
    @location(6) lean: vec4<f32>,
    @builtin(instance_index) id: u32,
) -> MeshOut {
    let entry = order[id];
    let o = laid(v, bent(v, joints, weights, entry), by_bones(joints, weights, entry), entry, true);
    return in_piece(o, piece, lean, entry);
}

// ---- laid on from three sides ----------------------------------------------

// A place on the shape and the way to the next pixels, in metres.
struct Spot {
    own: vec3<f32>,
    own_x: vec3<f32>,
    own_y: vec3<f32>,
    piece: vec3<f32>,
    piece_x: vec3<f32>,
    piece_y: vec3<f32>,
    n: vec3<f32>,
    lean: vec4<f32>,
}

// How much each side counts.
fn sides(n: vec3<f32>) -> vec3<f32> {
    let a = n * n;
    var w = a * a * a;
    w /= w.x + w.y + w.z;
    w = max(w - 0.02, vec3<f32>(0.0));
    return w / (w.x + w.y + w.z);
}

// Seen from outside, so nothing is a mirror of itself, and each side starts
// at another place; rows go on round the corner.
fn flat_on(side: u32, p: vec3<f32>, m: vec3<f32>) -> vec2<f32> {
    if side == 0u { return vec2<f32>(select(-p.z, p.z, m.x < 0.0), p.y); }
    if side == 1u { return vec2<f32>(p.x, select(-p.z, p.z, m.y < 0.0)); }
    return vec2<f32>(select(p.x, -p.x, m.z < 0.0), p.y);
}

fn start_of(side: u32, m: vec3<f32>) -> vec2<f32> {
    if side == 0u { return vec2<f32>(select(0.37, 0.62, m.x < 0.0), 0.0); }
    if side == 1u { return select(vec2<f32>(0.23, 0.58), vec2<f32>(0.71, 0.12), m.y < 0.0); }
    return vec2<f32>(select(0.0, 0.81, m.z < 0.0), 0.0);
}

fn back_from(side: u32, l: vec2<f32>, m: vec3<f32>) -> vec3<f32> {
    if side == 0u { return vec3<f32>(0.0, l.y, select(-l.x, l.x, m.x < 0.0)); }
    if side == 1u { return vec3<f32>(l.x, 0.0, select(-l.y, l.y, m.y < 0.0)); }
    return vec3<f32>(select(l.x, -l.x, m.z < 0.0), l.y, 0.0);
}

// Where a side lies on a tile, and how far it is to the next pixels there.
struct On {
    at: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
}

fn color_at(o: On, i: u32) -> vec4<f32> { return textureSampleGrad(tile_color, tile_sampler, o.at, i, o.dx, o.dy); }
fn shape_at(o: On, i: u32) -> vec4<f32> { return textureSampleGrad(tile_shape, tile_sampler, o.at, i, o.dx, o.dy); }
fn touch_at(o: On, i: u32) -> vec4<f32> { return textureSampleGrad(tile_touch, tile_sampler, o.at, i, o.dx, o.dy); }

fn noise_on(side: u32, p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, n: vec3<f32>) -> vec4<f32> {
    return textureSampleGrad(noise_tex, tile_sampler, flat_on(side, p, n) + start_of(side, n),
        flat_on(side, dx, n), flat_on(side, dy, n));
}

fn noise_at(s: Spot, size: f32, tall: f32) -> vec4<f32> {
    let w = sides(s.n);
    let q = vec3<f32>(1.0, tall, 1.0) / size;
    let p = s.own * q;
    let dx = s.own_x * q;
    let dy = s.own_y * q;
    var a = vec4<f32>(0.0);
    if w.x > 0.01 { a += w.x * noise_on(0u, p, dx, dy, s.n); }
    if w.y > 0.01 { a += w.y * noise_on(1u, p, dx, dy, s.n); }
    if w.z > 0.01 { a += w.z * noise_on(2u, p, dx, dy, s.n); }
    return a;
}

// ---- one layer --------------------------------------------------------------

struct Layer {
    color: vec3<f32>,
    open: f32,
    slope: vec3<f32>,
    height: f32,
    rough: f32,
    metal: f32,
    there: f32,
    glow: f32,
    shine: f32,
}

fn layer(i: u32, s: Spot) -> Layer {
    let k = look.rows[i * ROWS];
    let way = u32(k.w);
    let turn = mat2x2<f32>(k.y, k.z, -k.z, k.y);
    var a = vec4<f32>(0.0);
    var b = vec4<f32>(0.0);
    var c = vec4<f32>(0.0);
    var slope = vec3<f32>(0.0);
    if way == 3u {
        // Only from above, as waves are.
        let above = vec3<f32>(0.0, 1.0, 0.0);
        let o = On(turn * flat_on(1u, s.own, above) * k.x, turn * flat_on(1u, s.own_x, above) * k.x,
            turn * flat_on(1u, s.own_y, above) * k.x);
        a = color_at(o, i);
        b = shape_at(o, i);
        c = touch_at(o, i);
        let up = smoothstep(0.25, 0.75, abs(s.n.y));
        slope = back_from(1u, b.xy * turn, above) * up;
        b.z = mix(0.5, b.z, up);
    } else {
        let pieced = way == 1u;
        let p = select(s.own, s.piece, pieced);
        let px = select(s.own_x, s.piece_x, pieced);
        let py = select(s.own_y, s.piece_y, pieced);
        var m = s.n;
        if pieced { m = turn_by(s.lean, s.n); }
        var w = sides(m);
        let x = On(turn * (flat_on(0u, p, m) * k.x + start_of(0u, m)), turn * flat_on(0u, px, m) * k.x, turn * flat_on(0u, py, m) * k.x);
        let y = On(turn * (flat_on(1u, p, m) * k.x + start_of(1u, m)), turn * flat_on(1u, px, m) * k.x, turn * flat_on(1u, py, m) * k.x);
        let z = On(turn * (flat_on(2u, p, m) * k.x + start_of(2u, m)), turn * flat_on(2u, px, m) * k.x, turn * flat_on(2u, py, m) * k.x);
        var bx = vec4<f32>(0.0);
        var by = vec4<f32>(0.0);
        var bz = vec4<f32>(0.0);
        if w.x > 0.0 { bx = shape_at(x, i); }
        if w.y > 0.0 { by = shape_at(y, i); }
        if w.z > 0.0 { bz = shape_at(z, i); }
        // Where two sides meet the higher one wins: stones stay whole.
        let h = vec3<f32>(bx.z, by.z, bz.z) + 0.15;
        w *= h * h * h;
        w /= max(w.x + w.y + w.z, 1e-6);
        b = w.x * bx + w.y * by + w.z * bz;
        slope = w.x * back_from(0u, bx.xy * turn, m) + w.y * back_from(1u, by.xy * turn, m) + w.z * back_from(2u, bz.xy * turn, m);
        if w.x > 0.004 { a += w.x * color_at(x, i); c += w.x * touch_at(x, i); }
        if w.y > 0.004 { a += w.y * color_at(y, i); c += w.y * touch_at(y, i); }
        if w.z > 0.004 { a += w.z * color_at(z, i); c += w.z * touch_at(z, i); }
        if pieced { slope = turn_by(vec4<f32>(-s.lean.xyz, s.lean.w), slope); }
    }
    let u = look.rows[i * ROWS + 1u];
    let r = look.rows[i * ROWS + 2u];
    var o: Layer;
    o.color = a.rgb * u.rgb;
    if r.w > 0.0 {
        // No large wall has one colour all over.
        let v = noise_at(s, 2.6 / k.x, 1.0);
        o.color *= 1.0 + r.w * ((v.r - 0.5) * vec3<f32>(0.9, 0.95, 1.05) + (v.b - 0.5) * 0.25);
    }
    o.open = a.a;
    o.slope = slope * u.a;
    o.height = b.z;
    o.rough = clamp(b.w * r.y + r.x, 0.02, 1.0);
    o.metal = c.r;
    o.there = c.g;
    o.glow = c.b * look.rows[i * ROWS + 6u].w;
    o.shine = c.a * 2.0;
    return o;
}

// ---- all of them -------------------------------------------------------------

// What a place has beyond what every surface has.
struct Paint {
    dull: vec3<f32>,        // how much of its colour comes back soft: all of it but on metal
    mirrors: vec3<f32>,     // how much light it mirrors head on
    rim: vec3<f32>,         // what a metal has of that near its rim (F82)
    metal: f32,
    film: f32,              // a thin clear film on it: how thick in nanometres, and how it bends light
    film_bends: f32,
    brushed: f32,           // how much its lines smear what it mirrors, and which way they run
    along: vec3<f32>,
    hairs: vec3<f32>,       // fine hairs catch light from the side
    deep: vec3<f32>,        // how far light goes on under it
    coat: f32,
    coat_rough: f32,
    coat_n: vec3<f32>,
    clear: f32,             // how much of it is glass
}

fn most(c: vec3<f32>) -> f32 { return max(c.r, max(c.g, c.b)); }

// How thick a film is here: its number says that, and how much the height
// changes it. And how strongly it bends light.
fn film_of(x: f32, h: f32) -> f32 {
    return (floor(x) % 4096.0) * max(1.0 + fract(x) * 2.2222 * (h - 0.5), 0.05);
}
fn film_bends(x: f32) -> f32 { return 1.0 + floor(x / 4096.0) * 0.05; }

fn look_at(in: MeshOut, front: bool) -> Place {
    let object = objects[in.id & OBJECT];
    let face = normalize(select(-in.normal, in.normal, front));
    let out = mat3x3<f32>(in.out_x, in.out_y, in.out_z);
    var at: Spot;
    at.own = in.own;
    at.own_x = dpdx(in.own);
    at.own_y = dpdy(in.own);
    at.piece = in.piece;
    at.piece_x = dpdx(in.piece);
    at.piece_y = dpdy(in.piece);
    at.n = normalize(select(-in.own_n, in.own_n, front));
    at.lean = in.lean;
    let guided = (u32(object.worn.z) & HAS_GUIDE) != 0u;
    let guide = textureSample(occlusion_tex, base_sampler, in.uv * select(1.0, object.worn.x, guided)).rgb;

    // What the shape tells of this place.
    let shut = clamp(guide.r, 0.0, 1.0);
    var hollow = clamp(1.0 - shut * 1.15, 0.0, 1.0);
    var edge = 0.0;
    if guided {
        edge = smoothstep(0.04, 0.46, guide.g);
        hollow = max(hollow * 0.6, guide.b);
    }
    let up = clamp(face.y, 0.0, 1.0);
    let foot = 1.0 - smoothstep(0.0, 1.0, (in.world.y - object.clean.x) / max(object.clean.y * 0.45, 0.05));

    // ---- the layers, one over the other
    let first = layer(0u, at);
    let cloud = noise_at(at, 1.3 / look.rows[0].x, 1.0).r;
    let p2 = look.rows[2];
    let p6 = look.rows[6];
    let p8 = look.rows[8];
    let p9 = look.rows[9];
    var dull = first.color * (1.0 - first.metal);
    var mirrors = mix(vec3<f32>(clamp(p2.z * first.shine, 0.0, 0.25)), first.color, first.metal);
    var color = first.color;
    var slope = first.slope;
    var height = first.height;
    var rough = first.rough;
    var metal = first.metal;
    var open = first.open;
    var glow = first.glow;
    var hairs = look.rows[7].rgb;
    var rim = p8.rgb;
    var deep = p9.rgb;
    var coat = p6.y * first.shine;
    var coat_rough = p6.z;
    var brushed = p8.w;
    var film = film_of(p9.w, mix(first.height, cloud, 0.65));
    var bends = film_bends(p9.w);
    var there = select(1.0, first.there, look.more.y > 0.5);
    var border = 0.0;
    var clear = look.glass[0].x;
    let count = u32(look.more.x);
    for (var i = 1u; i < count; i++) {
        let b = i * ROWS;
        let m = look.rows[b + 3u];
        let q = look.rows[b + 4u];
        let e = look.rows[b + 5u];
        if m.x <= -9.0 { continue; }
        var k = m.x + m.y * edge + m.z * hollow + m.w * up * up + q.x * clamp(-face.y, 0.0, 1.0) + q.y * foot;
        if k <= 0.0 { continue; }
        k = min(k, 1.0);
        var t: Layer;
        var have = false;
        if e.w != 0.0 || e.z != 0.0 || q.z > 0.0 {
            var n = 0.5;
            if q.z > 0.0 {
                let a = noise_at(at, q.w, 1.0);
                n = a.r * 0.62 + a.b * 0.38;
                if e.y > 0.0 { n = mix(n, noise_at(at, q.w, 0.07).g, e.y * (1.0 - up)); }
            }
            var own = 0.5;
            if e.w != 0.0 {
                t = layer(i, at);
                have = true;
                own = t.height;
            }
            let all = q.z + abs(e.z) + abs(e.w);
            let v = (q.z * n + select(-e.z * height, e.z * (1.0 - height), e.z > 0.0) + e.w * own) / max(all, 1e-4);
            let soft = max(e.x, 0.01);
            k = mix(k, clamp((k * (1.0 + soft) - (1.0 - v)) / soft, 0.0, 1.0), clamp(all, 0.0, 1.0));
        }
        if k <= 0.002 { continue; }
        if !have { t = layer(i, at); }
        k *= t.there;
        if k <= 0.002 { continue; }
        clear *= 1.0 - k;
        let a = look.rows[b + 2u];
        let c = look.rows[b + 6u];
        let d = look.rows[b + 7u];
        let f = look.rows[b + 8u];
        let z = look.rows[b + 9u];
        // A coat of paint or dust follows the relief under it; thick stuff
        // fills it.
        let over = clamp(c.x * 1.2 / max(p6.x, 1e-6), 0.0, 1.0);
        dull = mix(dull, t.color * (1.0 - t.metal), k);
        mirrors = mix(mirrors, mix(vec3<f32>(clamp(a.z * t.shine, 0.0, 0.25)), t.color, t.metal), k);
        color = mix(color, t.color, k);
        slope = mix(slope, slope * (1.0 - over) + t.slope, k);
        height = mix(height, max(height, t.height), k * over);
        rough = mix(rough, t.rough, k);
        metal = mix(metal, t.metal, k);
        open = mix(open, mix(open * t.open, t.open, over), k);
        glow = mix(glow, t.glow, k);
        coat = mix(coat, c.y * t.shine, k);
        coat_rough = mix(coat_rough, c.z, k);
        hairs = mix(hairs, d.rgb, k);
        rim = mix(rim, f.rgb, k);
        brushed = mix(brushed, f.w, k);
        deep = mix(deep, z.rgb, k);
        film = mix(film, film_of(z.w, mix(t.height, cloud, 0.65)), k);
        bends = mix(bends, film_bends(z.w), k);
        border += d.w * k;
    }

    // The step at the border of a layer that lies on another one.
    let r1 = cross(at.own_y, at.n);
    let r2 = cross(at.n, at.own_x);
    let size = dot(at.own_x, r1);
    let step = (dpdx(border) * r1 + dpdy(border) * r2) * sign(size) / max(abs(size), 1e-12);
    let steep = length(step);
    slope += select(step, step * 1.5 / max(steep, 1e-6), steep > 1.5);
    slope -= at.n * dot(slope, at.n);
    slope *= min(1.0, 3.0 / max(length(slope), 1e-6));

    var s: Place;
    s.n = normalize(out * normalize(at.n - slope));
    s.on = Facing(face, grain(in.pos.xy) * 2.0 * PI);
    s.v = normalize(frame.camera_pos.xyz - in.world);
    s.base = vec4<f32>(color, there);
    s.albedo = color;
    s.metallic = metal;
    s.left = 1.0;
    // Many small slopes in one pixel make it duller, not sparkling.
    let bend_x = dpdx(s.n);
    let bend_y = dpdy(s.n);
    let spread = 0.25 * (dot(bend_x, bend_x) + dot(bend_y, bend_y));
    let square = rough * rough;
    s.rough = clamp(sqrt(sqrt(min(square * square + min(2.0 * spread, 0.18), 1.0))), 0.03, 1.0);
    s.occlusion = shut * open;
    var p: Paint;
    p.dull = dull / max(color, vec3<f32>(1e-4));
    p.mirrors = mirrors;
    p.rim = rim;
    p.metal = metal;
    p.film = film;
    p.film_bends = max(bends, 1.05);
    p.brushed = brushed;
    p.hairs = hairs;
    p.deep = deep;
    p.coat = coat;
    p.coat_rough = clamp(coat_rough, 0.015, 1.0);
    p.coat_n = normalize(out * normalize(at.n - slope * fract(look.rows[0].w) * 1.1111));
    p.clear = clear;
    if brushed > 0.05 {
        let k = look.rows[0];
        let l = vec2<f32>(k.y, -k.z);
        let pieced = u32(k.w) == 1u;
        var m = at.n;
        if pieced { m = turn_by(at.lean, at.n); }
        let w = sides(m);
        var way = w.x * back_from(0u, l, m) + w.y * back_from(1u, l, m) + w.z * back_from(2u, l, m) + vec3<f32>(1e-5, 0.0, 0.0);
        if pieced { way = turn_by(vec4<f32>(-at.lean.xyz, at.lean.w), way); }
        p.along = normalize(out * way);
    }
    // Under the skin light goes on, red farthest: it comes round into the
    // shadow (`bleed` in game.wgsl).
    s.soft = deep * 0.55 * (1.0 - metal);
    s.reached = pow(vec3<f32>(s.occlusion), 1.0 / (1.0 + s.soft * 1.4));
    let over = coat * schlick(0.04, abs(dot(p.coat_n, s.v)));
    s.glow = color * glow * (1.0 - over) * (1.0 - 0.09 * coat);
    s.paint = p;
    if frame.weather.x > 0.0 { s = rained(s, in.world, 0.0); }
    return s;
}

// ---- what is all around -------------------------------------------------------

// The same as in paint.wgsl.
fn sun_in_sky(dir: vec3<f32>) -> vec3<f32> {
    let d = clamp(dot(dir, frame.sun_dir.xyz), 0.0, 1.0);
    let sun = frame.sun_color.rgb * (frame.sun_dir.w * frame.sky_horizon.w);
    return sun * (0.42 * pow(d, 720.0) + 1.8 * smoothstep(0.99974, 0.99984, d))
        * (1.0 - smoothstep(0.0, 0.34, -dir.y));
}

fn around(world: vec3<f32>, dir: vec3<f32>, rough: f32) -> vec3<f32> {
    if frame.grid_min.w > 1.5 { return vec3<f32>(0.0); }
    if frame.grid_min.w > 0.5 { return baked_light(world, dir); }
    var sky = sky_color(dir);
    if frame.sky_ground.w > 0.5 {
        if rough < 0.4 {
            let clear = max(daylight_sky(dir) - sun_in_sky(dir), vec3<f32>(0.0));
            sky = mix(clear, sky, smoothstep(0.1, 0.4, rough));
        }
    } else if dir.y < 0.0 {
        let line = mix(frame.sky_horizon.rgb, frame.sky_ground.rgb, smoothstep(0.0, 0.05, -dir.y));
        sky = mix(line, sky, smoothstep(0.05, 0.3, rough));
    }
    if frame.background.w > 0.5 {
        sky = uncurve(sky);
    } else {
        sky *= frame.sky_top.w;
    }
    return mix(sky, soft_light(world, dir), rough * rough);
}

fn schlick(f0: f32, facing: f32) -> f32 {
    return f0 + (1.0 - f0) * pow(1.0 - clamp(facing, 0.0, 1.0), 5.0);
}

// ---- light ----------------------------------------------------------------------

// How much a rough surface reflects in all: this for each part of what it
// mirrors head on, and that much besides (Karis 2014).
fn shares_of(facing: f32, rough: f32) -> vec2<f32> {
    let r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let k = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    return vec2<f32>(-1.04, 1.04) * k + r.zw;
}

// A thin clear film on something: light mirrored above and below it adds up
// or goes out, each colour at another thickness (Airy's sum).
fn filmed(under: vec3<f32>, facing: f32, thick: f32, n: f32) -> vec3<f32> {
    let s = sqrt(max(1.0 - (1.0 - facing * facing) / (n * n), 0.0));
    let a = (1.0 - n) / (1.0 + n);
    let ra = mix(a, -1.0, pow(1.0 - facing, 5.0));
    let rb = -sqrt(max(under, vec3<f32>(0.0)));
    let turn = 12.566371 * n * thick * s / vec3<f32>(612.0, 549.0, 465.0);
    let x = 2.0 * ra * rb * cos(turn) * exp(-turn * turn * 0.0006);
    return clamp((ra * ra + rb * rb + x) / (1.0 + ra * ra * rb * rb + x), vec3<f32>(0.0), vec3<f32>(1.0));
}

struct Mirror {
    head: vec3<f32>,    // of light that is mirrored head on
    all: vec3<f32>,     // of light from all around, with what comes out after more than one bounce
}

fn mirror_of(p: Paint, facing: f32, rough: f32) -> Mirror {
    var m: Mirror;
    m.head = p.mirrors;
    if p.film > 1.0 { m.head = filmed(p.mirrors, facing, p.film, p.film_bends); }
    let ab = shares_of(facing, rough);
    var c = m.head * ab.x + ab.y;
    if p.metal > 0.01 && dot(p.rim, vec3<f32>(1.0)) < 2.999 {
        // Metals lose their colour towards the rim, each its own way: the
        // measured dip near 82 degrees.
        let dip = (m.head + (1.0 - m.head) * 0.462) * (1.0 - p.rim);
        c = max(c - dip * (facing * pow(1.0 - facing, 6.0) / 0.0566) * p.metal * 0.9, vec3<f32>(0.0));
    }
    m.all = min(c * (1.0 + m.head * (1.0 / max(ab.x + ab.y, 0.2) - 1.0) * 0.6), vec3<f32>(1.0));
    return m;
}

// How much of what it mirrors reaches a place in a hollow.
fn open_to(facing: f32, open: f32, rough: f32) -> f32 {
    return clamp(pow(facing + open, exp2(-16.0 * rough - 1.0)) - 1.0 + open, 0.0, 1.0);
}

fn facing_of(n: vec3<f32>, v: vec3<f32>) -> f32 { return clamp(abs(dot(n, v)), 1e-3, 1.0); }

// The fine hairs of cloth and dust. What they take is gone for what is under
// them.
fn hairs_of(p: Paint, facing: f32) -> vec3<f32> {
    return min(p.hairs * (pow(1.0 - facing, 3.0) * 0.85 + 0.035) * 1.6, vec3<f32>(1.0));
}

// What it mirrors when nobody looks into the picture for it.
fn broad(s: Place, world: vec3<f32>) -> vec3<f32> {
    let p = s.paint;
    if p.brushed > 0.05 {
        // Fine lines smear it across them.
        let across = normalize(cross(s.n, p.along) + vec3<f32>(1e-5));
        let wide = mix(s.rough, min(s.rough * 2.1, 0.55), p.brushed) * 0.62;
        var sum = vec3<f32>(0.0);
        for (var i = 0; i < 6; i++) {
            let u = ((f32(i) + 0.5) / 3.0 - 1.0) * 0.97;
            var dir = reflect(-s.v, normalize(s.n + across * (wide * u / sqrt(1.0 - u * u))));
            let below = 0.02 - dot(dir, s.n);
            if below > 0.0 { dir = normalize(dir + s.n * below); }
            sum += around(world, dir, s.rough * mix(1.0, 0.62, p.brushed));
        }
        return sum / 6.0;
    }
    return around(world, normalize(mix(reflect(-s.v, s.n), s.n, s.rough * s.rough * 0.5)), s.rough);
}

fn lacquer(s: Place) -> vec4<f32> {
    return vec4<f32>(s.paint.coat_n, select(0.0, s.paint.coat_rough, s.paint.coat > 0.01));
}

fn lacquer_sky(s: Place, world: vec3<f32>) -> vec3<f32> {
    if s.paint.coat <= 0.01 { return vec3<f32>(0.0); }
    return around(world, reflect(-s.v, s.paint.coat_n), s.paint.coat_rough);
}

// The light from all around. `seen` is what it mirrors, `in_coat` what its
// lacquer does, `behind` what is seen through it.
fn all_round(s: Place, world: vec3<f32>, seen: vec3<f32>, in_coat: vec3<f32>, behind: vec3<f32>) -> vec3<f32> {
    let p = s.paint;
    let facing = facing_of(s.n, s.v);
    let m = mirror_of(p, facing, s.rough);
    let under = 1.0 - most(m.all);
    var soft = soft_light(world, s.n);
    if most(p.deep) > 0.0 {
        soft = mix(soft, soft_light(world, normalize(mix(s.n, s.on.plane, 0.7))), min(p.deep * 1.4, vec3<f32>(1.0)));
    }
    let lit = soft * s.reached;
    var c = min(s.albedo * p.dull * (1.0 + p.deep * 0.18), vec3<f32>(1.0)) * lit * (1.0 - p.clear);
    c = (c + behind * p.clear) * under;
    c += seen * m.all * open_to(facing, s.occlusion, s.rough);
    let h = hairs_of(p, facing);
    c = c * (1.0 - most(h)) + h * lit;
    if p.coat > 0.01 {
        let coat_facing = facing_of(p.coat_n, s.v);
        let ab = shares_of(coat_facing, p.coat_rough);
        c *= (1.0 - p.coat * schlick(0.04, coat_facing)) * (1.0 - 0.09 * p.coat);
        c += in_coat * min(0.04 * ab.x + ab.y, 1.0) * p.coat * open_to(coat_facing, s.occlusion, p.coat_rough);
    }
    return c;
}

// GGX, for lines too: how many facets face `h`. `ax` along them, `ay` across,
// both roughness squared.
fn facets(n: vec3<f32>, x: vec3<f32>, h: vec3<f32>, ax: f32, ay: f32) -> f32 {
    let a = dot(h, x) / ax;
    let b = dot(h, cross(n, x)) / ay;
    let c = dot(h, n);
    let d = a * a + b * b + c * c;
    return 1.0 / (PI * ax * ay * d * d);
}

// The same for a surface that is alike all round. `a2` is roughness to the
// fourth.
fn even_facets(n: vec3<f32>, h: vec3<f32>, a2: f32) -> f32 {
    let c = cross(n, h);
    let nh = max(dot(n, h), 0.0);
    let k = dot(c, c) + nh * nh * a2;
    return a2 / max(PI * k * k, 1e-9);
}

fn shadowed(nv: f32, nl: f32, a2: f32) -> f32 {
    return 0.5 / max(nl * sqrt((nv - nv * a2) * nv + a2) + nv * sqrt((nl - nl * a2) * nl + a2), 1e-5);
}

// The light of the sun or a lamp. `wide` is how wide it looks from here: the
// tangent of half its angle.
fn answer(s: Place, l: vec3<f32>, radiance: vec3<f32>, wide: f32) -> vec3<f32> {
    let p = s.paint;
    let h = normalize(l + s.v);
    let facing = facing_of(s.n, s.v);
    let nl = dot(s.n, l);
    let vh = max(dot(s.v, h), 0.0);
    // Behind the shape's own back no relief is lit.
    let reaches = smoothstep(-0.02, 0.06, dot(s.on.plane, l));
    let sharp = 0.25 * wide * wide;
    var c = vec3<f32>(0.0);
    if nl > 0.0 {
        let m = mirror_of(p, facing, s.rough);
        c = s.albedo * p.dull * (1.0 - p.clear) * (1.0 - most(m.all)) * nl / PI;
        let q = s.rough * s.rough;
        let a2 = min(max(q * q, 2e-4) + sharp, 1.0);
        var d = 0.0;
        if p.brushed > 0.05 {
            let x = normalize(p.along - s.n * dot(p.along, s.n));
            d = facets(s.n, x, h, max(q * mix(1.0, 0.30, p.brushed), 0.003), max(q * mix(1.0, 2.2, p.brushed), 0.003));
        } else {
            d = even_facets(s.n, h, a2);
        }
        c += (m.head + (1.0 - m.head) * pow(1.0 - vh, 5.0)) * d * shadowed(facing, nl, a2) * nl;
    }
    let hairs = hairs_of(p, facing);
    c = c * (1.0 - most(hairs)) + hairs * (max(nl, 0.0) * 0.6 + 0.12) / PI;
    if p.coat > 0.01 {
        let coat_facing = facing_of(p.coat_n, s.v);
        c *= (1.0 - p.coat * schlick(0.04, coat_facing)) * (1.0 - 0.09 * p.coat);
        let cl = dot(p.coat_n, l);
        if cl > 0.0 {
            let a = max(p.coat_rough * p.coat_rough, 0.0022);
            let a2 = min(a * a + sharp, 1.0);
            c += min(even_facets(p.coat_n, h, a2) * schlick(0.04, vh) * shadowed(coat_facing, cl, a2) * cl, 60.0) * p.coat;
        }
    }
    return c * radiance * reaches;
}

fn shown(s: Place, world: vec3<f32>, seen: vec3<f32>, in_coat: vec3<f32>, behind: vec3<f32>) -> vec4<f32> {
    let c = all_round(s, world, seen, in_coat, behind) + direct(s, world) + s.glow;
    return vec4<f32>(developed(c, world, s.v), 1.0);
}

@fragment
fn fs_look(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = look_at(in, front);
    if s.base.a < 0.5 { discard; }
    return shown(s, in.world, broad(s, in.world), lacquer_sky(s, in.world), vec3<f32>(0.0));
}

// ---- what game.wgsl and screen.wgsl call, for surfaces that are not drawn here --

fn tiles(in: MeshOut) -> vec2<f32> { return in.uv; }

fn stained(base: vec4<f32>, uv: vec2<f32>, clean: f32) -> vec4<f32> { return base; }

fn finished(in: MeshOut, s: Place) -> Place { return s; }

fn coloured(own: vec4<f32>, seen: vec4<f32>, clean: vec4<f32>, on: f32) -> vec4<f32> { return own * seen; }

fn shining(steady: vec3<f32>, lamp: vec4<f32>, uv: vec2<f32>) -> vec3<f32> { return steady; }

fn body(s: Place, world: vec3<f32>) -> vec3<f32> { return indirect(s, world); }

fn lacquered(s: Place, world: vec3<f32>, under: vec3<f32>, mirror: vec3<f32>) -> vec3<f32> { return under; }

fn over_pane(s: Place, world: vec3<f32>, pane: vec4<f32>) -> vec4<f32> { return pane; }
