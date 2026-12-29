// Shiny surfaces and glass, after game.wgsl and `uncurve` in one module. They
// look into a copy of the picture without them, and where that shows nothing,
// at the baked light or the sky.

// Light, with metres ahead of the camera in w (60000: the sky).
@group(3) @binding(4) var behind: texture_2d<f32>;
@group(3) @binding(5) var behind_sampler: sampler;

fn ahead_of(p: vec3<f32>) -> f32 {
    return -(frame.view * vec4<f32>(p, 1.0)).z;
}

fn depth_at(ndc: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(behind));
    let at = (ndc * vec2<f32>(0.5, -0.5) + 0.5) * size;
    return textureLoad(behind, vec2<i32>(clamp(at, vec2<f32>(0.0), size - 1.0)), 0).w;
}

// The light around a place on the picture, a disk `metres` in radius there.
fn seen_at(uv: vec2<f32>, metres: f32, w: f32) -> vec3<f32> {
    // Pixels a metre takes: the picture's y axis without what zooming adds.
    let m = frame.view_proj;
    let y = vec3<f32>(m[0].y, m[1].y, m[2].y);
    let z = vec3<f32>(m[0].w, m[1].w, m[2].w);
    let pixels = length(y - z * dot(y, z)) * 0.5 * f32(textureDimensions(behind).y) / max(w, 1e-4);
    return textureSampleLevel(behind, behind_sampler, uv, log2(max(metres * pixels, 1.0))).rgb;
}

// What is out there when the picture does not show it. `through`: seen
// through glass, so the background counts as it is drawn.
fn beyond(world: vec3<f32>, dir: vec3<f32>, rough: f32, through: bool) -> vec3<f32> {
    let shown = frame.background.w > 0.5;
    if through && !shown {
        return uncurve(frame.background.rgb);
    }
    if !through && frame.grid_min.w > 1.5 {
        return vec3<f32>(0.0);
    }
    if !through && frame.grid_min.w > 0.5 {
        return baked_light(world, dir);
    }
    var sky = sky_color(dir);
    if frame.sky_ground.w > 0.5 {
        sky = mix(daylight_sky(dir), sky, smoothstep(0.1, 0.4, rough));
    }
    if shown {
        sky = uncurve(sky);
    } else {
        sky *= frame.sky_top.w;
    }
    if through {
        return sky;
    }
    return mix(sky, soft_light(world, dir), rough * rough);
}

struct Hit {
    uv: vec2<f32>,
    far: f32,   // metres along the ray
    w: f32,     // clip space, for the size of things there
    sure: f32,  // 0 nothing was met
}

// Walks a ray over the picture until it goes behind something by `least`
// metres. Steps are even on the picture, closer together near the start.
fn trace(start: vec3<f32>, dir: vec3<f32>, shift: f32, least: f32) -> Hit {
    var hit = Hit(vec2<f32>(0.0), 0.0, 1.0, 0.0);
    let d0 = ahead_of(start);
    let turn = -(frame.view * vec4<f32>(dir, 0.0)).z;
    // Towards the camera only the backs of things are met.
    let fade = 1.0 - smoothstep(0.4, 0.9, -turn);
    if fade <= 0.0 || d0 <= 0.0 { return hit; }
    var reach = 3.0 * d0 + 10.0;
    if turn < -0.001 { reach = min(reach, 0.9 * d0 / -turn); }
    let a = frame.view_proj * vec4<f32>(start, 1.0);
    let b = frame.view_proj * vec4<f32>(start + dir * reach, 1.0);
    if a.w <= 0.0 || b.w <= 0.0 { return hit; }
    let na = a.xy / a.w;
    let go = b.xy / b.w - na;
    // Up to where it leaves the picture.
    var most = 1.0;
    if abs(go.x) > 1e-6 { most = min(most, (select(-1.0, 1.0, go.x > 0.0) - na.x) / go.x); }
    if abs(go.y) > 1e-6 { most = min(most, (select(-1.0, 1.0, go.y > 0.0) - na.y) / go.y); }
    let pixels = length(go * 0.5 * vec2<f32>(textureDimensions(behind))) * most;
    if most <= 0.0 || pixels < 1.5 { return hit; }
    let count = clamp(u32(pixels * 0.5), 8u, 40u);
    // These, divided by w, are what goes evenly across a picture.
    let ia = 1.0 / a.w;
    let ib = 1.0 / b.w;
    let qa = d0 * ia;
    let qb = (d0 + turn * reach) * ib;
    var last = 0.0;
    var before = d0;
    for (var i = 1u; i <= count; i++) {
        let f = (f32(i) - shift) / f32(count);
        let s = most * f * sqrt(f);
        let ray = mix(qa, qb, s) / mix(ia, ib, s);
        let there = depth_at(na + go * s);
        let gap = ray - there;
        // Things are taken to be a little thick; behind that the ray goes on.
        let thick = 0.05 + 0.02 * there + least;
        if gap > max(0.001 * there, least) && gap < max(thick, abs(ray - before) * 1.5) {
            // Close in on where it went in.
            var lo = last;
            var hi = s;
            for (var k = 0; k < 5; k++) {
                let mid = 0.5 * (lo + hi);
                if mix(qa, qb, mid) / mix(ia, ib, mid) > depth_at(na + go * mid) { hi = mid; } else { lo = mid; }
            }
            let iw = mix(ia, ib, hi);
            let end = mix(qa, qb, hi) / iw;
            let slack = abs(end - mix(qa, qb, lo) / mix(ia, ib, lo));
            if end - depth_at(na + go * hi) < thick + slack {
                hit.uv = (na + go * hi) * vec2<f32>(0.5, -0.5) + 0.5;
                hit.far = reach * ib * hi / iw;
                hit.w = 1.0 / iw;
                let edge = min(hit.uv, 1.0 - hit.uv);
                hit.sure = fade * smoothstep(0.0, 0.06, min(edge.x, edge.y))
                    * (1.0 - smoothstep(0.8, 1.0, hit.far / reach));
                return hit;
            }
        }
        last = s;
        before = ray;
    }
    return hit;
}

// What a surface mirrors: the rougher it is and the further off the thing,
// the more blurred.
fn mirrored(s: Place, world: vec3<f32>) -> vec3<f32> {
    let dir = reflect(-s.v, s.n);
    let rest = beyond(world, dir, s.rough, false);
    let lift = 0.002 + 0.002 * ahead_of(world);
    let hit = trace(world + s.on.plane * lift, dir, s.on.turn / (2.0 * PI), 0.0);
    if hit.sure <= 0.0 { return rest; }
    return mix(rest, seen_at(hit.uv, hit.far * s.rough * s.rough, hit.w), hit.sure);
}

// How much of the light around a surface reflects in all: Karis' fit of the
// GGX integral ("Physically Based Shading on Mobile", 2014).
fn mirror_share(f0: vec3<f32>, rough: f32, facing: f32) -> vec3<f32> {
    let r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let k = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    return f0 * (-1.04 * k + r.z) + (1.04 * k + r.w);
}

// `Shine` in render/screen.rs: rougher surfaces are not traced.
fn shine_limit() -> f32 {
    return select(0.24, 0.5, frame.sky_ground.w > 0.5);
}

// The ground a model stands on, where the picture shows it. `trace` does not
// find what comes towards the camera. How sure it is in w.
fn from_ground(id: u32, world: vec3<f32>, dir: vec3<f32>, rough: f32) -> vec4<f32> {
    let m = objects[id].model;
    let up = normalize(m[1].xyz);
    let far = dot(world - m[3].xyz, up) / max(-dot(dir, up), 1e-4);
    if far <= 0.0 || far > 500.0 { return vec4<f32>(0.0); }
    let there = world + dir * far;
    let clip = frame.view_proj * vec4<f32>(there, 1.0);
    if clip.w < 0.05 { return vec4<f32>(0.0); }
    let at = clip.xy / clip.w;
    let edge = 1.0 - max(abs(at.x), abs(at.y));
    let deep = ahead_of(there);
    let slack = 0.02 + 0.02 * deep;
    let sure = smoothstep(0.0, 0.1, edge) * (1.0 - smoothstep(slack, 2.0 * slack, abs(depth_at(at) - deep)));
    if sure <= 0.0 { return vec4<f32>(0.0); }
    return vec4<f32>(seen_at(at * vec2<f32>(0.5, -0.5) + 0.5, far * rough * rough, clip.w), sure);
}

// What lacquer mirrors: the picture where it shows that.
fn in_lacquer(s: Place, world: vec3<f32>, id: u32) -> vec3<f32> {
    // How much further off the next pixel of it is. Seen along itself a
    // surface meets rays from it by that much without being in their way.
    let slope = fwidth(ahead_of(world));
    let face = lacquer(s);
    if face.w <= 0.0 { return vec3<f32>(0.0); }
    let dir = reflect(-s.v, face.xyz);
    let ground = from_ground(id, world, dir, face.w);
    let rest = mix(lacquer_sky(s, world), ground.rgb, ground.w);
    // Steps at the same places for every pixel: no grain on what is so clear.
    let lift = 0.002 + 0.002 * ahead_of(world);
    let hit = trace(world + s.on.plane * lift, dir, 0.5, min(1.5 * slope, 0.5));
    if hit.sure <= 0.0 { return rest; }
    return mix(rest, seen_at(hit.uv, hit.far * face.w * face.w, hit.w), hit.sure);
}

@fragment
fn fs_mirror(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = point_at(in, front);
    var c = body(s, in.world);
    let limit = shine_limit();
    let share = 1.0 - smoothstep(0.6 * limit, limit, s.rough);
    if share > 0.0 {
        let f0 = mix(vec3<f32>(0.04), s.albedo, s.metallic);
        let f = mirror_share(f0, s.rough, clamp(dot(s.n, s.v), 0.0, 1.0));
        let under = s.albedo * soft_light(in.world, s.n) * (1.0 - s.metallic) * (1.0 - f);
        c = mix(c, (under + mirrored(s, in.world) * f) * s.occlusion, share);
    }
    c = lacquered(s, in.world, c, in_lacquer(s, in.world, in.id & OBJECT)) + direct(s, in.world) + s.glow;
    return vec4<f32>(developed(c, in.world, s.v), s.base.a);
}

// ---- glass --------------------------------------------------------------

// How much a clear surface reflects (Fresnel's equations, both polarisations).
fn fresnel(facing: f32, ior: f32) -> f32 {
    let g = sqrt(max(ior * ior - 1.0 + facing * facing, 0.0));
    let a = (g - facing) / max(g + facing, 1e-5);
    let b = (facing * (g + facing) - 1.0) / (facing * (g - facing) + 1.0);
    return clamp(0.5 * a * a * (1.0 + b * b), 0.0, 1.0);
}

// What is seen along a ray that left the glass at `start`. What lies there
// is guessed from what the picture shows, and the guess made better.
fn looked_through(s: Place, world: vec3<f32>, start: vec3<f32>, dir: vec3<f32>, ior: f32) -> vec3<f32> {
    let rest = beyond(start, dir, s.rough, true);
    let turn = -(frame.view * vec4<f32>(dir, 0.0)).z;
    if turn < 0.05 { return rest; }
    let d0 = ahead_of(start);
    var way = 0.0;
    var there = 0.0;
    var clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    for (var i = 0; i < 4; i++) {
        clip = frame.view_proj * vec4<f32>(start + dir * way, 1.0);
        there = depth_at(clip.xy / max(clip.w, 1e-4));
        way = max(there - d0, 0.0) / turn;
    }
    if there < d0 * 0.98 {
        // Something stands before the glass there. Straight behind it is safe.
        clip = frame.view_proj * vec4<f32>(world, 1.0);
        way = max(depth_at(clip.xy / clip.w) - d0, 0.0);
    } else {
        clip = frame.view_proj * vec4<f32>(start + dir * way, 1.0);
    }
    let uv = clip.xy / max(clip.w, 1e-4) * vec2<f32>(0.5, -0.5) + 0.5;
    let edge = min(uv, 1.0 - uv);
    let sure = smoothstep(0.0, 0.04, min(edge.x, edge.y));
    if sure <= 0.0 { return rest; }
    // Two rough faces, each turning light by (ior - 1) of their own tilt.
    let wide = s.rough * s.rough * (ior - 1.0) * 1.5;
    // The least roughness there is counts as polished.
    let blur = select(wide * way, 0.0, s.rough < 0.05);
    return mix(rest, seen_at(uv, blur, clip.w), sure);
}

// Glass closed all round, drawn by its front: light bends going in, crosses
// it and bends going out. A sheet (no thickness) only lets it through.
@fragment
fn fs_glass(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let object = objects[in.id & OBJECT];
    // How round it is here: one over its radius.
    let smooth_n = normalize(in.normal);
    let bend = length(fwidth(smooth_n)) / max(length(fwidth(in.world)), 1e-6);
    var s = point_at(in, front);
    let deep = bitcast<f32>(object.skin.w);
    if !front && deep > 0.0 { discard; }
    let pair = unpack2x16float(object.skin.z);
    let see = pair.x * (1.0 - s.metallic);
    let ior = max(pair.y, 1.0);

    let into = refract(-s.v, s.n, 1.0 / ior);
    // Right for a ball and for a slab met head on.
    let cross_way = deep * max(dot(into, -s.n), 0.05);
    // A ball's far side faces on from its middle; a slab's is the same as this one's.
    let ball = clamp(bend * deep * 0.5, 0.0, 1.0);
    let back = normalize(mix(-s.n, into * cross_way * bend + s.n, ball));
    var leave = refract(into, -back, ior);
    if dot(leave, leave) < 0.5 { leave = reflect(into, -back); }
    let through = looked_through(s, in.world, in.world + into * cross_way, normalize(leave), ior);
    let f = fresnel(clamp(dot(s.n, s.v), 0.0, 1.0), ior);
    let mirror = mirrored(s, in.world);

    // The part that is not clear is an ordinary surface.
    var c = body(s, in.world) * (1.0 - see) + s.glow;
    c += see * (through * s.base.rgb * (1.0 - f) + mirror * f);
    s.albedo *= 1.0 - see;
    c += direct(s, in.world);
    // Glass covers what it stands before: alpha is not used.
    return vec4<f32>(developed(over_pane(s, in.world, vec4<f32>(c, 1.0)).rgb, in.world, s.v), 1.0);
}
