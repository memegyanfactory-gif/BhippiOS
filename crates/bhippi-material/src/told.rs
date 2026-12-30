//! What the shader that lays a material on a model has to know: one table of
//! ten rows for each layer, and what each layer's tile is painted from. The
//! page's `Look.told()` (`docs/vehicles/viewer/matlook.js`) makes the same.

use crate::library::Library;
use crate::material::{LAYERS, Layer, Look, Material, Rough};
use crate::measured::metals;
use crate::surface::{COLORS, Lay, SETS, Surface};
use crate::tone::{Light, Tone};

/// Rows of four numbers that a layer has in the table.
pub const ROWS: usize = 10;

/// What a painter is told to paint one layer's tile, and with it which tile
/// it is: two layers that say the same share it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub surface: String,
    pub set: [f32; SETS],
    /// Each with a fourth number that says nothing.
    pub colors: [[f32; 4]; COLORS],
    /// The size that the surface was made for, in metres.
    pub own: f32,
    /// Its relief and the size it is laid with, in metres.
    pub deep: f32,
    pub size: f32,
    /// How dark its hollows are.
    pub shade: f32,
    /// For a photograph: its slopes times this; 0 takes them from the heights.
    pub given: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub table: [[f32; 4]; ROWS * LAYERS],
    /// As many of them hold something.
    pub tiles: Vec<Tile>,
    pub glass: Option<[[f32; 4]; 4]>,
    /// The first layer has holes.
    pub cut: bool,
    /// Its relief is really raised where the mesh is fine enough.
    pub rise: f32,
    /// Some layer follows the parts of the model, or the model's own map.
    pub grain: bool,
    pub own: bool,
}

/// What a material is laid on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Onto {
    /// Any model. Nothing is known of the map it has, so what would follow
    /// one is laid from three sides like all else.
    #[default]
    Any,
    /// A shape made to show materials on.
    Shape,
    /// One whose map lies in metres: cloth and boards follow it.
    Mapped,
}

/// Red, green, blue and one more number.
fn with([r, g, b]: Light, a: f64) -> [f32; 4] {
    [r, g, b, a].map(|x| x as f32)
}

fn four(x: [f64; 4]) -> [f32; 4] {
    x.map(|x| x as f32)
}

fn light(t: &Option<Tone>, usual: Light) -> Light {
    t.as_ref().map_or(usual, Tone::light)
}

/// What a layer's light does: its own words, then its metal's, then its
/// surface's.
pub fn look_of(l: &Layer, s: &Surface) -> Look {
    let mut look = l.look.clone();
    if let Some(m) = l.metal.as_ref().and_then(|m| metals().get(m)) {
        look.f82.get_or_insert(Tone::Light(m.f82));
    }
    look.over(&s.look)
}

/// A colour of a layer: its own, its metal's, or the surface's.
pub fn color_of(l: &Layer, s: &Surface, key: &str) -> Option<Light> {
    if let Some(c) = l.colors.get(key) {
        return Some(c.light());
    }
    let metal = l.metal.as_ref().filter(|_| key == "main").and_then(|m| metals().get(m));
    metal.map(|m| m.f0).or_else(|| Some(s.colors.iter().find(|c| c.key == key)?.value.light()))
}

fn tile(l: &Layer, s: &Surface, deep: f64, size: f64) -> Tile {
    let mut set = [0.0; SETS];
    for (to, q) in set.iter_mut().zip(&s.sets) {
        *to = *l.set.get(&q.key).unwrap_or(&q.value) as f32;
    }
    let mut colors = [[0.0; 4]; COLORS];
    for (to, q) in colors.iter_mut().zip(&s.colors) {
        *to = with(color_of(l, s, &q.key).unwrap_or_default(), 0.0);
    }
    let given =
        if s.picture.is_some() && s.deep > 0.0 { deep / size / (s.deep / s.size) } else { 0.0 };
    Tile {
        surface: s.id.clone(),
        set,
        colors,
        own: s.size as f32,
        deep: deep as f32,
        size: size as f32,
        shade: l.shade.unwrap_or(1.0) as f32,
        given: given as f32,
    }
}

/// The table of a material on what it is laid on.
pub fn told(library: &Library, m: &Material, on: Onto) -> Told {
    let shown = m.layers.iter().filter(|l| !l.off);
    let shown: Vec<(&Layer, &Surface)> =
        shown.filter_map(|l| Some((l, library.surfaces.get(&l.surface)?))).take(LAYERS).collect();
    let mut out = Told {
        table: [[0.0; 4]; ROWS * LAYERS],
        tiles: Vec::new(),
        glass: None,
        cut: shown.first().is_some_and(|(_, s)| s.cut),
        rise: m.show.as_ref().and_then(|s| s.rise).unwrap_or(0.0) as f32,
        grain: false,
        own: false,
    };
    for (i, (l, s)) in shown.iter().enumerate() {
        let (k, m, d) = (look_of(l, s), &l.mask, &l.blend);
        let size = l.size.unwrap_or(s.size);
        let deep = l.deep.unwrap_or(s.deep) * (size / s.size);
        let (sin, cos) = l.turn.unwrap_or(0.0).to_radians().sin_cos();
        let lies = match (l.lay, s.lay) {
            (Some(lay), _) => lay,
            (None, Some(Lay::Up | Lay::Grain | Lay::Own)) if on == Onto::Mapped => Lay::Own,
            (None, lay) => lay.unwrap_or_default(),
        };
        let lies = if on == Onto::Any && lies == Lay::Own { Lay::Up } else { lies };
        let way = match lies {
            Lay::Any | Lay::Up => 0.0,
            Lay::Grain => 1.0,
            Lay::Own => 2.0,
            Lay::Top => 3.0,
        };
        out.grain |= lies == Lay::Grain;
        out.own |= lies == Lay::Own;
        let first = i == 0;
        let f0 = k.f0.unwrap_or_else(|| {
            let n = k.ior.unwrap_or(1.5);
            ((n - 1.0) / (n + 1.0)).powi(2)
        });
        let [add, times] = match l.rough {
            None => [0.0, 1.0],
            Some(Rough::Add(x)) => [x, 1.0],
            Some(Rough::Both(x)) => x,
        };
        let of = |x: Option<f64>, usual: f64| x.unwrap_or(usual);
        let bump = of(l.bump, 1.0);
        let sheen = light(&k.sheen_color, [1.0; 3]).map(|x| x * of(k.sheen, 0.0));
        let scatter = light(&k.scatter_color, [1.0, 0.6, 0.4]).map(|x| x * of(k.scatter, 0.0));
        // One number tells how thick a film is, how it bends light and how
        // much its thickness changes.
        let film = (of(k.film, 0.0) + 0.5).floor().min(4095.0)
            + 4096.0 * ((of(k.film_ior, 1.4).clamp(1.0, 2.6) - 1.0) * 20.0 + 0.5).floor()
            + 0.9 * of(k.film_vary, 0.0).clamp(0.0, 1.0);
        let rows = [
            four([1.0 / size, cos, sin, way + 0.9 * of(k.coat_bump, 0.35).clamp(0.0, 1.0)]),
            with(light(&l.tint, [1.0; 3]), bump),
            four([add, times, f0, of(l.vary, 0.0)]),
            four([
                if first { 1.0 } else { of(m.amount, 1.0) },
                of(m.edges, 0.0),
                of(m.hollows, 0.0),
                of(m.up, 0.0),
            ]),
            four([
                of(m.under, 0.0),
                of(m.foot, 0.0),
                if first { 0.0 } else { of(m.noise, 0.0) },
                of(m.noise_size, 0.6),
            ]),
            four([of(m.contrast, 0.35), of(m.streaks, 0.0), of(d.fill, 0.0), of(d.own, 0.0)]),
            four([deep * bump, of(k.coat, 0.0), of(k.coat_rough, 0.04), of(k.glow, 0.0) * 6.0]),
            with(sheen, of(d.lift, 0.0) / 1000.0),
            with(light(&k.f82, [1.0; 3]), of(k.aniso, 0.0)),
            with(scatter, film),
        ];
        out.table[i * ROWS..(i + 1) * ROWS].copy_from_slice(&rows);
        out.tiles.push(tile(l, s, deep, size));
        if first && of(k.glass, 0.0) > 0.0 {
            let white = [0.85, 0.87, 0.9];
            out.glass = Some([
                four([
                    of(k.glass, 0.0),
                    of(k.glass_depth, 0.05),
                    of(k.disperse, 0.0),
                    of(k.ior, 1.5),
                ]),
                with(light(&k.cloud_color, white), of(k.cloudy, 0.0)),
                four([of(k.veil, 0.0), of(k.veil_size, 0.2), of(k.bounces, 6.0), of(k.thin, 0.0)]),
                with(light(&k.veil_color, white), of(k.veil_dense, 60.0)),
            ]);
        }
    }
    out
}
