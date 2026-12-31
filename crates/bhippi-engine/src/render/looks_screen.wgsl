// Materials of the library that mirror the picture or let it through, after
// looks.wgsl and screen.wgsl in one module.

@fragment
fn fs_look_mirror(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = look_at(in, front);
    if s.base.a < 0.5 { discard; }
    var seen = broad(s, in.world);
    let limit = shine_limit();
    let share = (1.0 - smoothstep(0.6 * limit, limit, s.rough)) * step(s.paint.brushed, 0.05);
    if share > 0.0 { seen = mix(seen, mirrored(s, in.world), share); }
    return shown(s, in.world, seen, in_lacquer(s, in.world, in.id & OBJECT), vec3<f32>(0.0));
}

// Clouds in a thing, by the noise in space (`n3` in matlook.js).
fn clouds(p: vec3<f32>) -> f32 {
    return textureSampleLevel(noise_tex, tile_sampler, p.xy + p.z * vec2<f32>(0.37, 0.21), 3.0).r * 0.36
        + textureSampleLevel(noise_tex, tile_sampler, p.yz + vec2<f32>(0.4, 0.7) + p.x * vec2<f32>(0.23, 0.31), 3.0).r * 0.36
        + textureSampleLevel(noise_tex, tile_sampler, p.zx * 1.3 + 0.2, 3.0).r * 0.28;
}

// Glass, water, gems: light bends going in, crosses it, is coloured by every
// millimetre of the way (Beer's law) and bends going out (`fs_glass` in
// screen.wgsl). The page follows it through the real shape; here the shape is
// taken for a ball or a slab as thick as it is.
@fragment
fn fs_look_glass(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let object = objects[in.id & OBJECT];
    // How round it is here: one over its radius.
    let bend = length(fwidth(normalize(in.normal))) / max(length(fwidth(in.world)), 1e-6);
    let s = look_at(in, front);
    let deep = bitcast<f32>(object.skin.w);
    let thin = look.glass[2].w > 0.5;
    if s.base.a < 0.5 || (!front && deep > 0.0 && !thin) { discard; }
    let ior = max(look.glass[0].w, 1.0);
    let into = refract(-s.v, s.n, 1.0 / ior);
    let steep = max(dot(s.n, s.v), 0.08);
    var way = deep * max(dot(into, -s.n), 0.05);
    let ball = clamp(bend * deep * 0.5, 0.0, 1.0);
    let back = normalize(mix(-s.n, into * way * bend + s.n, ball));
    var leave = refract(into, -back, ior);
    if dot(leave, leave) < 0.5 { leave = reflect(into, -back); }
    var from_here = in.world + into * way;
    if thin {
        // A wall as of a bubble: seen straight through.
        leave = -s.v;
        from_here = in.world;
        way = 0.5 * look.glass[0].y / steep;
    }
    // Veils and milk in it send light back, which the way behind them does not
    // colour, and hide what is behind.
    var sent = vec3<f32>(0.0);
    var left = 1.0;
    let veil = look.glass[2].x;
    if veil > 0.0 && !thin {
        let inside = transpose(mat3x3<f32>(in.out_x, in.out_y, in.out_z)) * into;
        var dense = 0.0;
        for (var i = 0; i < 4; i++) {
            let y = (in.own + inside * way * (f32(i) + 0.5) * 0.25) / look.glass[2].y;
            let a = clouds(y * 0.31) + 0.22 * (clouds(y * 1.3) - 0.5);
            dense += smoothstep(1.0 - veil * 0.62, 1.12 - veil * 0.5, a) * 0.25;
        }
        let hidden = 1.0 - exp(-dense * way * look.glass[3].w);
        sent = hidden * look.glass[3].rgb;
        left = 1.0 - hidden;
    }
    let milk = 1.0 - exp(-look.glass[1].w * select(way, 0.5 / steep, thin));
    sent += left * milk * look.glass[1].rgb;
    left *= 1.0 - milk;
    var all = vec3<f32>(0.0);
    if max(sent.r, max(sent.g, sent.b)) > 0.0 {
        let up = vec3<f32>(0.0, 1.0, 0.0);
        let east = vec3<f32>(1.0, 0.0, 0.0);
        all = 0.25 * (soft_light(in.world, up) + soft_light(in.world, -up)
            + soft_light(in.world, east) + soft_light(in.world, -east));
        if frame.sun_dir.w > 0.5 {
            all += frame.sun_color.rgb * (0.16 / PI * sun_shadow(in.world, s.n, s.on));
        }
    }
    let stain = -log(clamp(s.albedo, vec3<f32>(0.0015), vec3<f32>(0.9995))) / max(look.glass[0].y, 1e-5);
    let behind = looked_through(s, in.world, from_here, normalize(leave), ior);
    let through = behind * exp(-stain * way) * left + sent * all;
    let seen = mirrored(s, in.world);
    return shown(s, in.world, seen, in_lacquer(s, in.world, in.id & OBJECT), through);
}
