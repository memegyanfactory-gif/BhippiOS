// What only the editor draws, after game.wgsl in one module: surfaces in a
// studio light, edges and the grid.

@fragment
fn fs_backdrop(in: SkyOut) -> @location(0) vec4<f32> {
    // sRGB 64,67,72 at the top to 41,43,47 below.
    let c = mix(vec3<f32>(0.0222, 0.0242, 0.0284), vec3<f32>(0.0513, 0.0561, 0.0648), in.ndc.y * 0.5 + 0.5);
    return vec4<f32>(c, 1.0);
}

// A key light over the left shoulder, a soft fill and a little shine. It
// goes with the camera, so every side can be read.
fn studio(in: MeshOut, front: bool, albedo: vec3<f32>) -> vec3<f32> {
    var n = normalize(in.normal);
    if !front { n = -n; }
    let right = vec3<f32>(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let up = vec3<f32>(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let back = vec3<f32>(frame.view[0].z, frame.view[1].z, frame.view[2].z);
    var v = back;
    if frame.studio.x < 0.5 { v = normalize(frame.camera_pos.xyz - in.world); }
    let key = normalize(back * 0.8 + up * 0.7 - right * 0.55);
    let fill = normalize(back * 0.5 + right * 0.9 - up * 0.2);
    let sky = mix(0.07, 0.20, n.y * 0.5 + 0.5);
    let light = sky + 0.86 * pow(max(dot(n, key), 0.0), 1.3) + 0.12 * max(dot(n, fill), 0.0);
    let shine = pow(max(dot(n, normalize(key + v)), 0.0), 36.0) * 0.06;
    return albedo * light + shine;
}

@fragment
fn fs_solid(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return vec4<f32>(studio(in, front, vec3<f32>(0.40, 0.41, 0.43)), 1.0);
}

@fragment
fn fs_xray(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return vec4<f32>(studio(in, front, vec3<f32>(0.42, 0.52, 0.68)), 0.13);
}

@fragment
fn fs_textured(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let object = objects[in.id & OBJECT];
    var base = object.color;
    if object.material.z > 0.0 {
        base *= textureSample(base_tex, base_sampler, tiles(in) * object.material.z);
    }
    base = stained(base, in.uv, object.maps.w);
    if base.a < object.soft.w { discard; }
    let glow = min(object.emissive.rgb * textureSample(emissive_tex, base_sampler, in.uv).rgb, vec3<f32>(1.0));
    return vec4<f32>(studio(in, front, base.rgb) * 1.15 + glow * 0.6, base.a);
}

// ---- edges --------------------------------------------------------------

// Edges lie in their surface: a little nearer to the camera they win over it
// without moving on the picture.
fn lifted(o: MeshOut) -> MeshOut {
    var l = o;
    if frame.studio.x < 0.5 {
        l.pos = frame.view_proj * vec4<f32>(mix(o.world, frame.camera_pos.xyz, 0.0015), 1.0);
    } else {
        l.pos.z -= frame.studio.y;
    }
    return l;
}

@vertex
fn vs_edge(v: MeshIn, @builtin(instance_index) id: u32) -> MeshOut {
    return lifted(placed(v, order[id]));
}

@vertex
fn vs_edge_skinned(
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
    return lifted(placed(posed, entry));
}

// The order says which: 0 plain, 1 the lead, 2 selected, 3 over a shaded
// surface, 4 inside a see-through one.
@fragment
fn fs_edge(in: MeshOut) -> @location(0) vec4<f32> {
    // Far meshes fade, so dense ones behind do not fill the view.
    var near = 1.0;
    if frame.studio.x < 0.5 {
        near = mix(0.35, 1.0, exp(-distance(in.world, frame.camera_pos.xyz) * 0.03));
    }
    switch in.id >> 29u {
        case 1u: { return vec4<f32>(0.0561, 1.0, 0.3663, 1.0); }
        case 2u: { return vec4<f32>(1.0, 1.0, 1.0, 1.0); }
        case 3u: { return vec4<f32>(0.006, 0.008, 0.012, 0.55 * near); }
        case 4u: { return vec4<f32>(0.45, 0.58, 0.80, 0.22 * near); }
        default: { return vec4<f32>(0.34, 0.42, 0.55, 0.62 * near); }
    }
}

@fragment
fn fs_edge_pick(in: MeshOut) -> @location(0) u32 {
    return objects[in.id & OBJECT].skin.y | 0x80000000u;
}

// ---- grid ---------------------------------------------------------------

struct Ground {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

// How much of a pixel lines this far apart cover, each axis for itself.
fn ruled(p: vec2<f32>, px: vec2<f32>, gap: f32) -> f32 {
    let cell = gap / max(max(px.x, px.y), 1e-9);
    let d = abs(fract(p / gap + 0.5) - 0.5) * gap / px;
    let line = 1.0 - smoothstep(vec2<f32>(0.2), vec2<f32>(1.1), d);
    // Close lines go before they shimmer, sparse ones get stronger.
    let seen = smoothstep(9.0, 34.0, cell) * 0.085 + smoothstep(90.0, 320.0, cell) * 0.085;
    return max(line.x, line.y) * seen;
}

@fragment
fn fs_grid(in: SkyOut) -> Ground {
    var o: Ground;
    var origin = frame.camera_pos.xyz;
    var way: vec3<f32>;
    let far = frame.inv_view_proj * vec4<f32>(in.ndc, 0.5, 1.0);
    if frame.studio.x < 0.5 {
        way = normalize(far.xyz / far.w - origin);
    } else {
        way = -vec3<f32>(frame.view[0].z, frame.view[1].z, frame.view[2].z);
        origin = far.xyz / far.w;
    }
    // Through the origin: y = 0, z = 0 or x = 0.
    let axis = u32(frame.studio.z);
    let along = way[axis];
    let t = -origin[axis] / select(along, 1e-9, abs(along) < 1e-9);
    let at = origin + way * t;
    var p = at.xz;
    if axis == 2u { p = at.xy; }
    if axis == 0u { p = at.zy; }
    let px = max(fwidth(p), vec2<f32>(1e-7));
    var line = 0.0;
    var gap = 0.01;
    for (var i = 0; i < 7; i++) {
        line = max(line, ruled(p, px, gap));
        gap *= 10.0;
    }
    var fade = 1.0;
    if frame.studio.x < 0.5 {
        if t <= 0.0 { discard; }
        fade = smoothstep(0.01, 0.10, abs(along));
    }
    let centre = 1.0 - smoothstep(vec2<f32>(0.6), vec2<f32>(1.6), abs(p) / px);
    let dark = max(centre.x, centre.y) * 0.9;
    // The dark axes lie over the light lines.
    let light = line * (1.0 - dark);
    let ink = light + dark;
    o.color = vec4<f32>(vec3<f32>(0.85, 0.9, 1.0) * light / max(ink, 1e-5), ink * fade);
    let clip = frame.view_proj * vec4<f32>(mix(at, origin, 0.0015), 1.0);
    o.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    if o.color.a < 0.004 { discard; }
    return o;
}
