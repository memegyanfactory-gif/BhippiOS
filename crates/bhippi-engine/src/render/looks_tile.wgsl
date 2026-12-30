// The tile of one layer of a material, out of what its surface painted
// (render/looks.rs): how it slopes, from its heights, and how dark its hollows
// are; then the smaller copies. `FINISH` in docs/vehicles/viewer/matgl.js says
// the same.

struct Finish {
    real: vec2<f32>,    // its relief and its side, in metres
    shade: f32,         // how dark hollows are
    given: f32,         // of a photograph: its own slopes times this
}

@group(0) @binding(0) var<uniform> told: Finish;
// Colour and how open it is; height, roughness, metal and what is there;
// glow, shine and slopes. For a smaller copy: the three below, one size up.
@group(0) @binding(1) var a_tex: texture_2d<f32>;
@group(0) @binding(2) var b_tex: texture_2d<f32>;
@group(0) @binding(3) var c_tex: texture_2d<f32>;

struct Tile {
    @location(0) color: vec4<f32>,  // and how open it is
    @location(1) shape: vec4<f32>,  // slope along and up, height, roughness
    @location(2) touch: vec4<f32>,  // metal, what is there, glow, half the shine
}

@vertex
fn vs_whole(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0, 0.0, 1.0);
}

// The height in metres, on past the edge.
fn height(at: vec2<i32>, side: vec2<i32>) -> f32 {
    return textureLoad(b_tex, ((at % side) + side) % side, 0).r * told.real.x;
}

@fragment
fn fs_finish(@builtin(position) pos: vec4<f32>) -> Tile {
    let side = vec2<i32>(textureDimensions(b_tex));
    let p = vec2<i32>(pos.xy);
    let a = textureLoad(a_tex, p, 0);
    let b = textureLoad(b_tex, p, 0);
    let c = textureLoad(c_tex, p, 0);
    let step = told.real.y / f32(side.x);
    let h = b.r * told.real.x;
    let l = height(p + vec2<i32>(-1, 0), side);
    let r = height(p + vec2<i32>(1, 0), side);
    let d = height(p + vec2<i32>(0, -1), side);
    let u = height(p + vec2<i32>(0, 1), side);
    let ld = height(p + vec2<i32>(-1, -1), side);
    let rd = height(p + vec2<i32>(1, -1), side);
    let lu = height(p + vec2<i32>(-1, 1), side);
    let ru = height(p + vec2<i32>(1, 1), side);
    var slope = vec2<f32>((r - l) * 0.25 + (rd - ld + ru - lu) * 0.125, (u - d) * 0.25 + (lu - ld + ru - rd) * 0.125) / step;
    if told.given > 0.0 { slope = c.ba * told.given; }
    // How much of the sky the hills around hide.
    var shut = 0.0;
    for (var k = 0; k < 8; k++) {
        let way = f32(k) * 0.7853982 + 0.39;
        let along = vec2<f32>(cos(way), sin(way));
        var up = 0.0;
        for (var j = 0; j < 5; j++) {
            let far = exp2(f32(j) * 1.15 + 0.35);
            let there = height(p + vec2<i32>(round(along * far)), side);
            up = max(up, (there - h) / (far * step));
        }
        shut += up / sqrt(1.0 + up * up);
    }
    let open = 1.0 - shut / 8.0 * told.shade;
    var o: Tile;
    o.color = vec4<f32>(min(a.rgb, vec3<f32>(1.0)), clamp(a.a * open, 0.0, 1.0));
    o.shape = vec4<f32>(slope, b.r, b.g);
    o.touch = vec4<f32>(b.b, b.a, c.r, c.g * 0.5);
    return o;
}

fn mean(larger: texture_2d<f32>, at: vec2<i32>) -> vec4<f32> {
    return 0.25 * (textureLoad(larger, at, 0) + textureLoad(larger, at + vec2<i32>(1, 0), 0)
        + textureLoad(larger, at + vec2<i32>(0, 1), 0) + textureLoad(larger, at + vec2<i32>(1, 1), 0));
}

@fragment
fn fs_smaller(@builtin(position) pos: vec4<f32>) -> Tile {
    let at = vec2<i32>(pos.xy) * 2;
    return Tile(mean(a_tex, at), mean(b_tex, at), mean(c_tex, at));
}

// One picture alone.
@fragment
fn fs_smaller_one(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return mean(a_tex, vec2<i32>(pos.xy) * 2);
}
