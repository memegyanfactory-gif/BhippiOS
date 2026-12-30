// The water of a world from a file, after screen.wgsl and ground.wgsl: it is
// drawn over the picture of all that is solid, and looks into that for its
// bed, for what swims in it and for what it mirrors.

struct WaterOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
}

@vertex
fn vs_water(@builtin(vertex_index) i: u32) -> WaterOut {
    // Squares side by side out to the horizon: one alone would be too large
    // for the numbers of a picture. They are finer near the middle.
    let square = i / 6u;
    let corner = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 1.0), vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(1.0, 0.0))[i % 6u];
    let on = (vec2<f32>(f32(square % 16u), f32(square / 16u)) + corner) / 8.0 - 1.0;
    let reach = land.size * 0.5 + 5000.0;
    var out: WaterOut;
    out.world = vec3<f32>(on.x * abs(on.x) * reach.x, land.water.x, on.y * abs(on.y) * reach.y);
    out.pos = frame.view_proj * vec4<f32>(out.world, 1.0);
    return out;
}

// How the water is tilted there, from waves of many lengths. `coarse` is how
// many metres a pixel is wide: what is finer only makes it rougher (z).
fn waves(p: vec2<f32>, time: f32, coarse: f32, calm: f32) -> vec3<f32> {
    var tilt = vec2<f32>(0.0);
    var lost = 0.0;
    var long = 9.0;
    var steep = 0.050;
    var turn = 0.35;
    for (var i = 0; i < 8; i++) {
        let way = vec2<f32>(cos(turn), sin(turn));
        let k = 2.0 * PI / long;
        let there = 1.0 - smoothstep(0.12, 0.45, coarse / long);
        // Crests are not straight, and come in groups.
        let bent = p + vec2<f32>(cloud_noise(p / long * 0.45 + 3.0), cloud_noise(p / long * 0.45 + 17.0)) * long * 0.9;
        let group = 0.45 + 1.1 * cloud_noise(p / long * 0.23 + vec2<f32>(turn * 7.0, time * 0.05));
        let phase = dot(way, bent) * k - time * sqrt(9.81 * k);
        // Sharp above, flat below.
        let slope = cos(phase) * (0.75 + 0.35 * sin(phase)) * steep * group;
        tilt += way * slope * there;
        lost += 0.5 * steep * steep * (1.0 - there * there);
        long *= 0.58;
        steep *= 0.97;
        turn += 2.17;
    }
    return vec3<f32>(tilt * calm, lost * calm * calm);
}

@fragment
fn fs_water(in: WaterOut) -> @location(0) vec4<f32> {
    let p = in.world.xz;
    let away = in.world - frame.camera_pos.xyz;
    let v = -normalize(away);
    let coarse = max(length(dpdx(p)), length(dpdy(p)));
    let inside = all(abs(p) < land.size * 0.5);
    let deep = select(30.0, max(land.water.x - bed(p), 0.0), inside);
    let time = land.water.z;
    // Shallow water is calmer; rain makes it rough.
    let calm = mix(0.35, 1.0, smoothstep(0.2, 4.0, deep)) * (1.0 + 0.4 * land.water.w);
    let w = waves(p, time, coarse, calm);
    let far = length(away);
    var tilt = w.xy;
    if land.water.w > 0.0 && far < 24.0 {
        tilt += rings(p) * 0.10 * land.water.w * (1.0 - smoothstep(6.0, 24.0, far));
    }
    let n = normalize(vec3<f32>(-tilt.x, 1.0, -tilt.y));
    let facing = clamp(dot(n, v), 0.03, 1.0);
    // Where it is seen at a slant the backs of its waves are hidden: it
    // mirrors less than a flat one would.
    let rough = clamp(sqrt(0.0016 + w.z * 2.0), 0.04, 0.5);
    let share = 0.02 + 0.98 * pow(1.0 - facing, 5.0) / (1.0 + 11.0 * rough * rough + 0.8 * calm * pow(1.0 - facing, 3.0));

    // What lies under it, moved aside by the waves.
    let size = vec2<f32>(textureDimensions(behind));
    let clip = frame.view_proj * vec4<f32>(in.world, 1.0);
    let ndc = clip.xy / clip.w;
    let own = ahead_of(in.world);
    let ray = away / max(own, 1e-3);
    let straight = max(depth_at(ndc) - own, 0.0);
    let shift = tilt * min(straight, 2.5) * 1.6 / max(own, 0.5);
    var at = ndc + vec2<f32>(shift.x, shift.y);
    var there = depth_at(at);
    if there < own { at = ndc; there = depth_at(ndc); }
    // Metres through the water, down and back up.
    let path = max(there - own, 0.0) * length(ray);
    let hits = frame.camera_pos.xyz + ray * there;
    let down = max(land.water.x - hits.y, 0.0);
    let uv = at * vec2<f32>(0.5, -0.5) + 0.5;
    let below = seen_at(uv, min(path, 6.0) * 0.02, there);
    let through = exp(-(path + down * 0.6) * vec3<f32>(0.46, 0.115, 0.095));

    var s: Place;
    s.n = n; s.v = v; s.base = vec4<f32>(0.0, 0.0, 0.0, 1.0); s.albedo = vec3<f32>(0.0);
    s.rough = rough;
    s.on = Facing(vec3<f32>(0.0, 1.0, 0.0), grain(in.pos.xy) * 2.0 * PI);
    s.occlusion = 1.0; s.reached = vec3<f32>(1.0); s.left = 1.0;
    let glitter = min(direct(s, in.world), vec3<f32>(7.0));
    // What light the water itself gives back.
    let sun = frame.sun_color.rgb * (max(frame.sun_dir.y, 0.0) * frame.sun_dir.w);
    let lit = sun_shadow(in.world, s.on.plane, s.on);
    let daylight = soft_light(in.world, vec3<f32>(0.0, 1.0, 0.0)) + sun * lit * 0.32;
    let colour = vec3<f32>(0.012, 0.075, 0.085) * daylight;

    // Waves show the sky higher up than a flat mirror does.
    var r = reflect(-v, n);
    r = normalize(vec3<f32>(r.x, abs(r.y) + 0.35 * rough + 0.02, r.z));
    var mirror = beyond(in.world, r, rough, false);
    let hit = trace(in.world + vec3<f32>(0.0, 0.01 + 0.002 * own, 0.0), r, s.on.turn / (2.0 * PI), 0.05);
    if hit.sure > 0.0 { mirror = mix(mirror, seen_at(hit.uv, hit.far * (0.02 + rough * rough), hit.w), hit.sure); }

    // Foam where it runs out on the shore, and around what stands in it.
    let run = min(deep, down * 1.2 + 0.02) + (cloud_noise(p * 0.9 + time * 0.12) - 0.5) * 0.20;
    let lace = smoothstep(0.42, 0.70, cloud_noise(p * 5.3 + vec2<f32>(time * 0.25, 0.0)) * 0.6 + cloud_noise(p * 13.0) * 0.4);
    let edge = 0.8 * smoothstep(0.16, 0.02, run) + 0.5 * smoothstep(0.10, 0.0, abs(run - 0.30 - 0.10 * sin(time * 0.7 + cloud_noise(p * 0.05) * 9.0)));
    let foam = select(0.0, clamp(edge, 0.0, 1.0) * (0.25 + 0.75 * lace), inside);

    var light = (below * through + colour * (vec3<f32>(1.0) - through)) * (1.0 - share) + mirror * share + glitter;
    light = mix(light, vec3<f32>(0.62, 0.66, 0.68) * daylight, foam);
    return vec4<f32>(developed(light, in.world, v), 1.0);
}
