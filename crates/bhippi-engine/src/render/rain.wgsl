// Falling rain, after game.wgsl: streaks in a box that goes with the eye.

const BOX: vec3<f32> = vec3<f32>(26.0, 15.0, 26.0);
// How a drop falls, metres a second.
const FALLS: vec3<f32> = vec3<f32>(0.9, -8.6, 0.35);

struct DropOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) on: vec2<f32>,
    @location(1) much: f32,
}

@vertex
fn vs_rain(@builtin(vertex_index) i: u32) -> DropOut {
    let drop = vec2<f32>(f32((i / 6u) % 97u), f32(i / 582u));
    let on = array<vec2<f32>, 6>(vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(-1.0, 0.0), vec2(1.0, 1.0), vec2(-1.0, 1.0))[i % 6u];
    let own = vec3<f32>(cloud_hash(drop + 0.7), cloud_hash(drop + 41.3), cloud_hash(drop + 87.1));
    let speed = FALLS * (0.85 + 0.3 * own.y);
    let eye = frame.camera_pos.xyz;
    let at = own * BOX + speed * frame.weather.z;
    let off = (fract((at - eye) / BOX + 0.5) - 0.5) * BOX;
    let far = length(off);
    let way = normalize(speed);
    let side = normalize(cross(way, off + vec3<f32>(1e-4)));
    // Never thinner than a pixel can show: then it shows less.
    let fine = far / max(frame.view_proj[1].y * 540.0, 1.0);
    let wide = max(0.0028, fine * 0.75);
    var out: DropOut;
    let p = eye + off + way * (on.y - 0.5) * 0.42 + side * on.x * wide;
    out.pos = frame.view_proj * vec4<f32>(p, 1.0);
    out.on = on;
    out.much = 0.34 * (0.0028 / wide) * smoothstep(0.5, 1.6, far) * (1.0 - smoothstep(9.0, 13.0, far));
    return out;
}

@fragment
fn fs_rain(in: DropOut) -> @location(0) vec4<f32> {
    let round = (1.0 - in.on.x * in.on.x) * smoothstep(0.0, 0.3, in.on.y) * smoothstep(1.0, 0.7, in.on.y);
    let light = mix(frame.sky_horizon.rgb, vec3<f32>(1.0), 0.25 * (1.0 - frame.weather.y));
    return vec4<f32>(light, in.much * round * frame.weather.x);
}
