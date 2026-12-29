// In place of paint.wgsl, for surfaces without lacquer, flakes and wear.
struct Paint { none: f32 }

fn finished(in: MeshOut, s: Place) -> Place { return s; }

fn coloured(own: vec4<f32>, seen: vec4<f32>, clean: vec4<f32>, on: f32) -> vec4<f32> { return own * seen; }

fn shining(steady: vec3<f32>, lamp: vec4<f32>, uv: vec2<f32>) -> vec3<f32> { return steady; }

fn answer(s: Place, l: vec3<f32>, radiance: vec3<f32>, wide: f32) -> vec3<f32> {
    return shade(s.n, s.v, l, radiance, s.albedo, s.metallic, s.rough);
}

fn body(s: Place, world: vec3<f32>) -> vec3<f32> { return indirect(s, world); }

fn lacquer(s: Place) -> vec4<f32> { return vec4<f32>(0.0); }

fn lacquer_sky(s: Place, world: vec3<f32>) -> vec3<f32> { return vec3<f32>(0.0); }

fn lacquered(s: Place, world: vec3<f32>, under: vec3<f32>, mirror: vec3<f32>) -> vec3<f32> { return under; }

fn over_pane(s: Place, world: vec3<f32>, pane: vec4<f32>) -> vec4<f32> { return pane; }
