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
        way = 0.5 * look.glass[0].y / max(dot(s.n, s.v), 0.08);
    }
    let soft = soft_light(in.world, s.n);
    var through = looked_through(s, in.world, from_here, normalize(leave), ior);
    // Milk and veils in it send light every way.
    let milk = exp(-look.glass[1].w * way);
    through = through * milk + look.glass[1].rgb * soft * (1.0 - milk);
    if look.glass[2].x > 0.0 {
        var at: Spot;
        at.own = in.own;
        at.n = normalize(in.own_n);
        let n = noise_at(at, look.glass[2].y * 3.0, 1.0).r;
        let veil = exp(-smoothstep(1.0 - look.glass[2].x * 0.62, 1.12 - look.glass[2].x * 0.5, n) * way * look.glass[3].w);
        through = through * veil + look.glass[3].rgb * soft * (1.0 - veil);
    }
    let stain = -log(clamp(s.albedo, vec3<f32>(0.0015), vec3<f32>(0.9995))) / max(look.glass[0].y, 1e-5);
    through *= exp(-stain * way);
    let seen = mirrored(s, in.world);
    return shown(s, in.world, seen, in_lacquer(s, in.world, in.id & OBJECT), through);
}
