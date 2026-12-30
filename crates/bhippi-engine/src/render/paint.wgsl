// Car paint, lacquer and live wear (docs/vehicles/SHADING.md), after
// game.wgsl and `uncurve` in one module. plain.wgsl stands in its place for
// surfaces that have none of it.

// How wide the detail picture is laid, in metres, and its side in texels
// (render/paint.rs).
const TILE: f32 = 0.5;
const TILE_TEXELS: f32 = 512.0;

// `Object::worn.y`: `Surface::number` in bhippi-formats.
const PAINTED: u32 = 1u;
const PLASTIC: u32 = 3u;
const GLASS: u32 = 4u;

const FLAKE: vec3<f32> = vec3<f32>(0.91, 0.92, 0.92);
const PRIMER: vec3<f32> = vec3<f32>(0.52, 0.52, 0.50);
const STEEL: vec3<f32> = vec3<f32>(0.56, 0.57, 0.58);
const DUST: vec3<f32> = vec3<f32>(0.42, 0.36, 0.29);
const DRY_MUD: vec3<f32> = vec3<f32>(0.28, 0.20, 0.13);
const WET_MUD: vec3<f32> = vec3<f32>(0.10, 0.065, 0.04);

struct Paint {
    coat: f32,              // the lacquer: how much of it, how rough, its own normal
    coat_rough: f32,
    coat_n: vec3<f32>,
    f0: f32,                // how much of the light it mirrors head on
    spread: f32,            // how far the surface turns within a pixel
    flakes: f32,
    flake_a: vec3<f32>,     // how the flakes there lie, and how much each stands out
    flake_b: vec3<f32>,
    spark: vec2<f32>,
    dirt: vec4<f32>,        // on glass: what lies on it, and how much of it that hides in w
    dirt_n: vec3<f32>,
    dirt_rough: f32,
}

// ---- what is all around ---------------------------------------------------

// The sun's disc and the glare next to it in `daylight_sky`: surfaces have
// them from the light itself.
fn sun_in_sky(dir: vec3<f32>) -> vec3<f32> {
    let d = clamp(dot(dir, frame.sun_dir.xyz), 0.0, 1.0);
    let sun = frame.sun_color.rgb * (frame.sun_dir.w * frame.sky_horizon.w);
    return sun * (0.42 * pow(d, 720.0) + 1.8 * smoothstep(0.99974, 0.99984, d))
        * (1.0 - smoothstep(0.0, 0.34, -dir.y));
}

// The best sky the scene has, that way, without the sun.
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
        // The plain sky fades slowly into its ground. Lacquer shows the line
        // between them, as it does out of doors.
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

// How much of the light all around lacquer mirrors.
fn schlick(f0: f32, facing: f32) -> f32 {
    return f0 + (1.0 - f0) * pow(1.0 - clamp(facing, 0.0, 1.0), 5.0);
}

// How much of it a rough surface reflects in all (Karis 2014, as
// `mirror_share` in screen.wgsl).
fn share_of(f0: vec3<f32>, rough: f32, facing: f32) -> vec3<f32> {
    let r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let k = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    return f0 * (-1.04 * k + r.z) + (1.04 * k + r.w);
}

// `indirect` for these surfaces: metal and wet mud mirror the sky whether
// the scene has an atmosphere or not.
fn body(s: Place, world: vec3<f32>) -> vec3<f32> {
    let facing = clamp(dot(s.n, s.v), 0.0, 1.0);
    // Pigment under lacquer has no shine of its own.
    let own = 1.0 - s.paint.coat * (1.0 - s.metallic);
    let f = share_of(mix(vec3<f32>(0.04), s.albedo, s.metallic), s.rough, facing) * own;
    var c = s.albedo * soft_light(world, s.n) * (1.0 - s.metallic) * (1.0 - f) * s.reached;
    if own > 0.0 {
        c += around(world, reflect(-s.v, s.n), s.rough) * f * s.occlusion;
    }
    return c;
}

fn lacquer(s: Place) -> vec4<f32> {
    return vec4<f32>(s.paint.coat_n, select(0.0, s.paint.coat_rough, s.paint.coat > 0.0));
}

// What lacquer mirrors when nobody looks into the picture for it.
fn lacquer_sky(s: Place, world: vec3<f32>) -> vec3<f32> {
    if s.paint.coat <= 0.0 { return vec3<f32>(0.0); }
    return around(world, reflect(-s.v, s.paint.coat_n), s.paint.coat_rough) * mix(1.0, s.occlusion, 0.85);
}

// The light from all around with flakes and lacquer: `under` is what the
// colour gives, `mirror` what the lacquer sees.
fn lacquered(s: Place, world: vec3<f32>, under: vec3<f32>, mirror: vec3<f32>) -> vec3<f32> {
    let p = s.paint;
    var c = under;
    if p.flakes > 0.0 {
        var shine = around(world, reflect(-s.v, s.n), 0.4);
        let own = p.spark.x + p.spark.y;
        if own > 0.02 {
            shine = shine * (1.0 - own) + around(world, reflect(-s.v, p.flake_a), 0.4) * p.spark.x
                + around(world, reflect(-s.v, p.flake_b), 0.4) * p.spark.y;
        }
        let facing = clamp(dot(s.n, s.v), 0.0, 1.0);
        c = mix(c, shine * share_of(s.albedo * FLAKE, 0.4, facing) * s.occlusion, p.flakes);
    }
    if p.coat > 0.0 {
        let f = p.coat * schlick(p.f0, dot(p.coat_n, s.v));
        // Of light from every side the lacquer turns away 8 percent.
        c = c * (1.0 - f) * (1.0 - 0.08 * p.coat) + mirror * f;
    }
    return c;
}

// ---- the sun and the lamps ------------------------------------------------

// GGX: how many facets face `h`. `a2` is roughness to the fourth.
fn facets(n: vec3<f32>, h: vec3<f32>, a2: f32) -> f32 {
    let c = cross(n, h);
    let nh = max(dot(n, h), 0.0);
    let k = dot(c, c) + nh * nh * a2;
    return a2 / max(PI * k * k, 1e-9);
}

// `shade` with flakes and lacquer. `wide` is how wide the light looks from
// here: the tangent of half its angle.
fn answer(s: Place, l: vec3<f32>, radiance: vec3<f32>, wide: f32) -> vec3<f32> {
    let p = s.paint;
    let h = normalize(l + s.v);
    let nl = max(dot(s.n, l), 0.0);
    var c = vec3<f32>(0.0);
    if nl > 0.0 {
        let own = 1.0 - p.coat * (1.0 - s.metallic);
        c = (s.albedo * (1.0 - s.metallic) / PI
            + own * ggx(s.n, s.v, l, s.rough, mix(vec3<f32>(0.04), s.albedo, s.metallic))) * radiance * nl;
        if p.flakes > 0.0 {
            // A broad shine from far off; near by each sends light its own way.
            let broad = max(facets(s.n, h, 0.0256), 1e-4);
            let one = vec2<f32>(facets(p.flake_a, h, 0.0036), facets(p.flake_b, h, 0.0036)) / broad;
            let sparks = 1.0 + dot(p.spark, min(one, vec2<f32>(18.0)) - 1.0);
            c = mix(c, ggx(s.n, s.v, l, 0.4, s.albedo * FLAKE) * radiance * nl * sparks, p.flakes);
        }
    }
    if p.coat > 0.0 {
        let facing = dot(p.coat_n, l);
        c *= (1.0 - p.coat * schlick(p.f0, dot(p.coat_n, s.v))) * (1.0 - p.coat * schlick(p.f0, facing));
        if facing > 0.0 {
            let a = p.coat_rough * p.coat_rough;
            // No sharper than the light is wide, nor than a pixel can show.
            let a2 = min(a * a + 0.25 * wide * wide + p.spread, 1.0);
            let vh = max(dot(s.v, h), 0.0);
            c += p.coat * facets(p.coat_n, h, a2) * schlick(p.f0, vh) * 0.25 / max(vh * vh, 0.04)
                * radiance * facing;
        }
    }
    return c;
}

// What lies on a pane of glass, over how the pane itself looks.
fn over_pane(s: Place, world: vec3<f32>, pane: vec4<f32>) -> vec4<f32> {
    let much = s.paint.dirt.w;
    if much <= 0.0 { return pane; }
    var on = s;
    on.n = s.paint.dirt_n;
    on.albedo = s.paint.dirt.rgb;
    on.metallic = 0.0;
    on.rough = s.paint.dirt_rough;
    let c = body(on, world) + direct(on, world);
    let a = much + (1.0 - much) * pane.a;
    return vec4<f32>((c * much + pane.rgb * pane.a * (1.0 - much)) / a, a);
}

// ---- its colour -----------------------------------------------------------

// `seen` is what the colour picture has here. When the paint has got another
// colour (`own`) that goes under what lies on it, which stays: `clean` is
// what the picture has where nothing does, and `on` how much there is here,
// below 0 when nobody knows. `anew` in render/paint.rs.
fn coloured(own: vec4<f32>, seen: vec4<f32>, clean: vec4<f32>, on: f32) -> vec4<f32> {
    if clean.w < 0.5 { return own * seen; }
    let was = max(clean.rgb, vec3<f32>(0.002));
    let k = seen.rgb / was;
    let least = min(k.r, min(k.g, k.b));
    let shows = min(least, select(1.15 * (1.0 - on), 1.2, on < 0.0));
    let rest = max(seen.rgb - shows * was, vec3<f32>(0.0));
    var c = own.rgb * shows;
    if on >= 0.0 {
        c += rest * smoothstep(0.0, 0.3, on);
    } else {
        let hides = clamp(dot(rest, vec3<f32>(0.3, 0.6, 0.1)) * 6.0, 0.0, 1.0);
        c = c * (1.0 - hides * smoothstep(1.2, 2.5, least)) + rest;
    }
    return vec4<f32>(c, own.a * seen.a);
}

// ---- lamps ----------------------------------------------------------------

// `Object::lamp.w` above this: a lamp; from zero on its signal runs.
const NO_LAMP: f32 = -1.5;
// The soft edge of the lit part of an indicator. `EDGE` in lamps.rs.
const EDGE: f32 = 0.03;

// The picture's curve takes each colour by itself, which turns bright amber
// yellow. A lamp mostly keeps its hue, however bright it is.
fn kept(light: vec3<f32>) -> vec3<f32> {
    let most = max(light.r, max(light.g, light.b));
    if most <= 0.0 { return light; }
    return uncurve(mix(curve(light), light / most * curve(vec3<f32>(most)), 0.85));
}

// What a surface gives of its own. While a signal runs, U is the way along
// its strip, lit up to `lamp.w`; what lies below zero never flashes. From 4
// on `lamp.w` is that of an emergency light, so far into the round of
// `BLINKS` in lamps.rs in which U is its place; from 6 on it stays lit.
fn shining(steady: vec3<f32>, lamp: vec4<f32>, uv: vec2<f32>) -> vec3<f32> {
    // Between a pixel's samples U may leave its triangle by so much.
    let slack = fwidth(uv.x);
    if lamp.w < NO_LAMP { return steady; }
    if lamp.w > 3.5 {
        let since = fract(lamp.w - uv.x + 0.0001);
        let lit = lamp.w > 5.5 || since < 0.1 || (since >= 0.16 && since < 0.26);
        return kept(select(steady, max(steady, lamp.rgb), lit));
    }
    if lamp.w < 0.0 || uv.x < -slack { return kept(steady); }
    return kept(lamp.rgb * (1.0 - smoothstep(lamp.w - EDGE, lamp.w, uv.x)));
}

// ---- flakes ---------------------------------------------------------------

// Three random numbers for a cell (Jarzynski and Olano 2020, pcg3d).
fn scattered(p: vec3<u32>) -> vec3<f32> {
    var v = p * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v = v ^ (v >> vec3<u32>(16u));
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3<f32>(v >> vec3<u32>(8u)) / 16777216.0;
}

// How the flake at a place lies, as a slope: up to about 15 degrees.
fn flake_slope(at: vec2<f32>, cell: f32, seed: u32) -> vec2<f32> {
    let p = at / cell;
    let low = floor(p - 0.5);
    var near = 8.0;
    var found = vec2<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let c = low + vec2<f32>(f32(i & 1u), f32(i >> 1u));
        let h = scattered(vec3<u32>(bitcast<u32>(i32(c.x)), bitcast<u32>(i32(c.y)), seed));
        let to = c + 0.2 + 0.6 * h.xy - p;
        if dot(to, to) < near {
            near = dot(to, to);
            found = vec2<f32>(h.z, fract(h.x * 57.0 + h.y * 113.0));
        }
    }
    let way = found.y * 2.0 * PI;
    return 0.148 * sqrt(-log(1.0 - 0.97 * found.x)) * vec2<f32>(cos(way), sin(way));
}

// ---- wear -----------------------------------------------------------------

// A place on the model for the picture laid over all of it: in metres, on
// the axes it faces, so that nothing stretches.
struct Over {
    own: vec3<f32>,
    dx: vec3<f32>,
    dy: vec3<f32>,
    share: vec3<f32>,
}

// Across an axis of the model. Along the picture is along it where it can
// be, and down in the picture is down on its sides.
fn across(p: vec3<f32>, axis: u32) -> vec2<f32> {
    if axis == 0u { return vec2<f32>(p.z, -p.y); }
    if axis == 1u { return p.zx; }
    return vec2<f32>(p.x, -p.y);
}

fn detail(o: Over, tile: f32, shift: vec3<f32>) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < 3u; i++) {
        let share = o.share[i];
        if share > 0.0 {
            sum += share * textureSampleGrad(detail_tex, base_sampler, across(o.own + shift, i) / tile,
                across(o.dx, i) / tile, across(o.dy, i) / tile);
        }
    }
    return sum;
}

// A normal turned by a slope, which is kept from getting too steep.
fn turned(n: vec3<f32>, slope: vec3<f32>, most: f32) -> vec3<f32> {
    return normalize(n - slope * min(1.0, most / max(length(slope), 1e-6)));
}

// Between corners a normal may turn away from the camera although the
// surface does not.
fn towards(n: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    return normalize(n + v * max(0.04 - dot(n, v), 0.0));
}

// How much of a surface is scratched so deep (`scratches` in render/paint.rs).
fn scratched(deep: vec3<f32>) -> vec3<f32> {
    let x = clamp(deep, vec3<f32>(0.0), vec3<f32>(1.0));
    return 0.36 * x + 0.64 * smoothstep(vec3<f32>(0.64), vec3<f32>(0.96), x);
}

// The place with its lacquer, its flakes and all that happened to it.
fn finished(in: MeshOut, plain: Place) -> Place {
    var s = plain;
    let object = objects[in.id & OBJECT];
    let made_of = u32(object.worn.y);
    let has = u32(object.worn.z);
    var level = unpack4x8unorm(object.core.w);
    let face = s.on.plane;
    // Rain wets what lies open to the sky (`rained` in game.wgsl).
    let wets = smoothstep(0.30, 0.75, s.occlusion) * smoothstep(-0.35, 0.30, face.y);
    level.w = max(level.w, frame.weather.x * wets);
    var p: Paint;
    p.coat = object.coat.x * s.left;
    p.coat_rough = clamp(object.coat.y, 0.02, 1.0);
    p.coat_n = face;
    p.f0 = object.worn.w;
    p.flakes = object.coat.z * s.left;

    // All that changes from pixel to pixel is asked for before any `if`.
    let bend_x = dpdx(face);
    let bend_y = dpdy(face);
    let at = in.uv * object.worn.x;
    let at_dx = dpdx(at);
    let at_dy = dpdy(at);
    let p1 = dpdx(in.world);
    let p2 = dpdy(in.world);
    var o: Over;
    o.own = in.own;
    o.dx = dpdx(in.own);
    o.dy = dpdy(in.own);
    // Tokuyoshi and Kaplanyan 2019: a highlight smaller than a pixel would flicker.
    let bend = dot(bend_x, bend_x) + dot(bend_y, bend_y);
    p.spread = min(0.25 * bend, 0.02);
    // An edge that turns within a pixel or two mirrors a bit of everything.
    let tight = smoothstep(0.02, 0.5, bend);
    p.coat_rough = mix(p.coat_rough, max(p.coat_rough, 0.5), tight);
    p.coat *= 1.0 - 0.6 * tight;

    let own_n = normalize(in.own_n);
    let most = max(abs(own_n) - 0.57, vec3<f32>(0.0));
    o.share = most / max(most.x + most.y + most.z, 1e-5);
    // Metres a pixel covers.
    let pixel = max(length(o.dx), length(o.dy));
    // Two ways along the surface: on the model, and in the world.
    let t1 = normalize(cross(select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(own_n.y) > 0.9), own_n));
    let t2 = cross(own_n, t1);
    let m = object.model;
    let axes = mat3x3<f32>(normalize(m[0].xyz), normalize(m[1].xyz), normalize(m[2].xyz));
    let w1 = axes * t1;
    let w2 = axes * t2;

    var guide = vec3<f32>(1.0, 0.0, 0.4);
    if (has & HAS_GUIDE) != 0u {
        guide = textureSampleGrad(occlusion_tex, base_sampler, at, at_dx, at_dy).rgb;
        s.occlusion = guide.r;
        s.reached = pow(vec3<f32>(guide.r), 1.0 / (1.0 + s.soft * 1.4));
    }

    // ---- dents ----
    var map = vec4<f32>(0.0);
    if (has & HAS_MAP) != 0u {
        map = textureSampleGrad(wear_tex, base_sampler, at, at_dx, at_dy);
    }
    if (has & HAS_DENTS) != 0u {
        // Over some texels, one copy smaller: the map has only 256 steps.
        let side = vec2<f32>(textureDimensions(wear_tex));
        let step = 2.5 / side;
        let wide = max(length(at_dx * side), length(at_dy * side));
        let lod = max(log2(max(wide, 1e-6)), 1.0);
        let along_u = textureSampleLevel(wear_tex, base_sampler, at + vec2<f32>(step.x, 0.0), lod).a
            - textureSampleLevel(wear_tex, base_sampler, at - vec2<f32>(step.x, 0.0), lod).a;
        let along_v = textureSampleLevel(wear_tex, base_sampler, at + vec2<f32>(0.0, step.y), lod).a
            - textureSampleLevel(wear_tex, base_sampler, at - vec2<f32>(0.0, step.y), lod).a;
        let deeper = vec2<f32>(along_u, along_v) / (2.0 * step) * DENT * length(m[1].xyz);
        // The way U and V run over the surface, per metre.
        let r1 = cross(p2, face);
        let r2 = cross(face, p1);
        let size = dot(p1, r1);
        if abs(size) > 1e-14 {
            let u_way = (r1 * at_dx.x + r2 * at_dy.x) / size;
            let v_way = (r1 * at_dx.y + r2 * at_dy.y) / size;
            let slope = -(u_way * deeper.x + v_way * deeper.y);
            s.n = turned(s.n, slope, 1.2);
            p.coat_n = turned(p.coat_n, slope, 1.2);
        }
    }

    // ---- lacquer and flakes ----
    if p.coat > 0.0 && pixel < 0.004 {
        // Orange peel: bumps some millimetres wide, a third of a degree steep.
        let e = 0.0012;
        let here = detail(o, 0.09, vec3<f32>(0.0)).r;
        let peel = vec2<f32>(detail(o, 0.09, t1 * e).r, detail(o, 0.09, t2 * e).r) - here;
        let much = 0.00003 / e * (1.0 - smoothstep(0.0015, 0.004, pixel));
        p.coat_n = turned(p.coat_n, (w1 * peel.x + w2 * peel.y) * much, 0.03);
    }
    if p.flakes > 0.0 {
        var axis = 2u;
        let facing = abs(own_n);
        if facing.x >= facing.y && facing.x >= facing.z { axis = 0u; } else if facing.y >= facing.z { axis = 1u; }
        let size = max(object.coat.w, 0.00005);
        // Cells smaller than a pixel give way to ones twice as big. Each of
        // those stands for four flakes, so it stands out half as much.
        let grow = max(log2(max(pixel * 1.4 / size, 1e-6)), 0.0);
        let low = floor(grow);
        let place = across(in.own, axis);
        let a = flake_slope(place, size * exp2(low), u32(low));
        let b = flake_slope(place, size * exp2(low + 1.0), u32(low) + 1u);
        p.flake_a = normalize(s.n + w1 * a.x + w2 * a.y);
        p.flake_b = normalize(s.n + w1 * b.x + w2 * b.y);
        let next = grow - low;
        p.spark = vec2<f32>(1.0 - next, next * 0.5) * exp2(-low);
    }

    if made_of == 0u || ((has & HAS_MAP) == 0u && all(level <= vec4<f32>(0.0))) {
        p.coat_n = towards(p.coat_n, s.v);
        s.paint = p;
        return s;
    }

    let fine = detail(o, TILE, vec3<f32>(0.0));
    // Which smaller copy of the picture is seen.
    let copy = log2(max(pixel / TILE * TILE_TEXELS, 1.0));
    let glass = made_of == GLASS;
    if glass {
        // Only what lies on it. The pane itself stays as it is.
        s.albedo = DUST;
        s.metallic = 0.0;
        s.rough = 0.9;
        p.coat_n = s.n;
    }
    var cover = 0.0;

    // ---- scratches ----
    let cut = map.b + level.z * (0.25 + guide.g);
    if made_of <= PLASTIC && cut > 0.0 {
        // How deep: lacquer, primer, steel. Far off, how much of it there is.
        let below = vec3<f32>(0.0, 0.26, 0.56);
        // Smaller copies of the picture lose the thin lines too soon.
        var sharp = o;
        sharp.dx *= 0.4;
        sharp.dy *= 0.4;
        let over = vec3<f32>(detail(sharp, TILE, vec3<f32>(0.0)).b + cut - 1.0) - below;
        let soft = 0.06 + 0.08 * clamp(copy, 0.0, 2.0);
        let deep = mix(smoothstep(vec3<f32>(0.0), vec3<f32>(soft), over), scratched(cut - below),
            smoothstep(1.6, 3.2, copy));
        if made_of == PAINTED {
            p.coat_rough = mix(p.coat_rough, 0.45, deep.x);
            p.coat *= (1.0 - 0.55 * deep.x) * (1.0 - deep.y);
            p.flakes *= (1.0 - 0.4 * deep.x) * (1.0 - deep.y);
            // Cut lacquer scatters some light before the colour is reached.
            s.albedo = mix(s.albedo, s.albedo * 0.75 + 0.1, 0.8 * deep.x);
            s.albedo = mix(mix(s.albedo, PRIMER, deep.y), STEEL, deep.z);
            s.metallic = mix(s.metallic * (1.0 - deep.y), 1.0, deep.z);
            s.rough = mix(mix(s.rough, 0.65, deep.y), 0.35, deep.z);
        } else if made_of == PLASTIC {
            p.coat *= 1.0 - deep.x;
            s.albedo = mix(s.albedo, s.albedo * 0.55 + 0.2, deep.x * 0.8);
            s.rough = mix(s.rough, 0.7, deep.x);
        } else {
            p.coat *= 1.0 - deep.x;
            s.rough = mix(s.rough, max(s.rough, 0.42), deep.x);
        }
    }

    // ---- where there is mud, and dust round it ----
    let amount = map.r + level.x * (0.2 + 1.5 * guide.b);
    // What turns has it all round.
    let up = select(clamp(own_n.y, 0.0, 1.0), 0.4, (has & TURNS) != 0u);
    var dust = map.g + level.y * (0.35 + 0.65 * up);
    var mud = 0.0;
    var rim = 0.0;
    if amount > 0.0 {
        let broad = detail(o, TILE * 3.7, vec3<f32>(0.13)).r;
        let clump = clamp((0.65 * fine.r + 0.35 * broad - 0.5) * 1.3 + 0.5, 0.0, 1.0);
        let far = smoothstep(3.0, 5.5, copy);
        let over = amount + clump - 1.0;
        let t = clamp(over / 0.06, 0.0, 1.0);
        rim = 4.0 * t * (1.0 - t) * (1.0 - far);
        mud = mix(t * t * (3.0 - 2.0 * t), min(amount, 1.0), far);
        // Round it lies a dirty film.
        dust += 0.45 * smoothstep(-0.35, 0.0, over) * (1.0 - far);
    }

    // How the clumps and the drops rise along the surface.
    let wet = level.w;
    var rise_1 = vec4<f32>(0.0);
    var rise_2 = vec4<f32>(0.0);
    if mud > 0.0 || wet > 0.0 {
        let e = max(0.001, pixel * 0.7);
        rise_1 = (detail(o, TILE, t1 * e) - fine) / e;
        rise_2 = (detail(o, TILE, t2 * e) - fine) / e;
    }

    // ---- drops ----
    if wet > 0.0 && (glass || made_of == PAINTED || p.coat > 0.0) {
        let first = 1.0 - 0.72 * wet;
        let far = smoothstep(1.5, 3.5, copy);
        let drop = smoothstep(first, first + 0.05, fine.a) * (1.0 - far);
        let lean = (w1 * rise_1.a + w2 * rise_2.a) * (0.0028 * drop);
        p.coat_n = turned(p.coat_n, lean, 1.3);
        if !glass {
            // Light that falls into a drop gathers at its other side.
            s.n = turned(s.n, -0.7 * lean, 0.8);
            p.coat_rough = mix(p.coat_rough, 0.02, drop);
            p.coat = max(p.coat, drop);
            s.albedo *= 1.0 - 0.25 * drop;
            // Far off all the small mirrors spread the shine.
            p.coat_rough = mix(p.coat_rough, max(p.coat_rough, 0.22), wet * far);
        }
    }

    // ---- dust, then mud over all of it ----
    // A little of it lies in patches, much of it all over.
    dust = clamp(dust, 0.0, 1.0);
    dust = min(dust * (0.55 + 0.9 * mix(fine.g, 0.55, 0.75 * dust)), 1.0);
    if dust > 0.0 {
        s.albedo = mix(s.albedo, DUST * (1.0 - 0.55 * wet), dust);
        s.metallic *= 1.0 - dust;
        s.rough = mix(s.rough, mix(0.9, 0.45, wet), dust);
        s.glow *= 1.0 - 0.6 * dust;
        p.flakes *= 1.0 - dust;
        // Under water the lacquer shines through again.
        p.coat *= 1.0 - 0.9 * dust * (1.0 - 0.7 * wet);
        p.coat_rough = mix(p.coat_rough, 0.4, 0.8 * dust * (1.0 - wet));
        cover = dust * mix(0.85, 0.55, wet);
    }
    if mud > 0.0 {
        let soaked = smoothstep(0.0, 0.6, wet);
        let n = turned(face, (w1 * rise_1.r + w2 * rise_2.r) * (0.007 + 0.012 * rim), 1.2);
        s.n = normalize(mix(s.n, n, mud));
        // Between the clumps less light comes in, and little of the sky.
        let open = mix(1.0, 0.45 + 0.75 * fine.r, mud * (1.0 - smoothstep(2.0, 4.5, copy)));
        s.reached *= min(open, 1.0);
        s.occlusion *= min(open, 1.0) * (1.0 - 0.4 * mud);
        s.albedo = mix(s.albedo, mix(DRY_MUD, WET_MUD, soaked) * (0.72 + 0.56 * fine.g), mud);
        s.metallic *= 1.0 - mud;
        s.rough = mix(s.rough, mix(0.95, 0.35, soaked), mud);
        s.glow *= 1.0 - mud;
        p.flakes *= 1.0 - mud;
        p.coat *= 1.0 - mud;
        cover = max(cover, mud);
    }

    if glass {
        p.dirt = vec4<f32>(s.albedo, cover);
        p.dirt_n = s.n;
        p.dirt_rough = s.rough;
        s.n = p.coat_n;
        s.albedo = plain.albedo;
        s.metallic = plain.metallic;
        s.rough = plain.rough;
    }
    s.n = towards(s.n, s.v);
    p.coat_n = towards(p.coat_n, s.v);
    s.paint = p;
    return s;
}
