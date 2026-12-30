//! What buildings are made of: brick, stone, render, timber, slate, tiles,
//! concrete, floors and papers. Each is a square of true size that repeats
//! without a seam, with its colour, its roughness and its relief. A settings
//! file names one for a material: `"skin": {"tone1": "brick:1:#b9b1a5"}` is
//! brick in the colour of `tone1`, as large as it is, with that mortar.

use std::f64::consts::{PI, TAU};

use crate::bake::{self, Picture};
use crate::math::*;
use crate::mats::hex;

mod cloth;

type C = [f64; 3];

/// How a place looks: its height in metres, colour, roughness, metal.
#[derive(Clone, Copy)]
pub(crate) struct Px {
    pub h: f64,
    pub c: C,
    pub r: f64,
    pub m: f64,
    /// From here to the middle of the stone it is part of.
    pub to: [f64; 2],
}

impl Px {
    fn near(self, to: [f64; 2]) -> Px {
        Px { to, ..self }
    }
}

pub(crate) fn px(h: f64, c: C, r: f64) -> Px {
    Px { h, c, r, m: 0.0, to: [0.0; 2] }
}

/// A place on a tile `wide` metres large: x to the right, y up; `a` and `b`
/// are the two colours it was given.
#[derive(Clone, Copy)]
struct On {
    x: f64,
    y: f64,
    wide: f64,
    a: C,
    b: C,
}

type Draw = fn(&On) -> Px;

struct Kind {
    wide: f64,
    /// Its second colour when none is given: mortar, battens, joints.
    second: &'static str,
    /// Nothing on it chips or rusts.
    stone: bool,
    /// Its picture is twice as fine as that of others.
    fine: bool,
    draw: Draw,
}

const fn stone(wide: f64, second: &'static str, fine: bool, draw: Draw) -> Kind {
    Kind { wide, second, stone: true, fine, draw }
}

const fn metal(wide: f64, second: &'static str, draw: Draw) -> Kind {
    Kind { wide, second, stone: false, fine: false, draw }
}

pub const NAMES: &[&str] = &[
    "brick",
    "brick_flemish",
    "brick_english",
    "brick_roman",
    "brick_old",
    "brick_painted",
    "block",
    "ashlar",
    "ashlar_large",
    "rustic",
    "rockface",
    "castle",
    "rubble",
    "fieldstone",
    "sandstone",
    "granite",
    "marble",
    "marble_tiles",
    "travertine",
    "plaster",
    "plaster_old",
    "stucco",
    "roughcast",
    "adobe",
    "clapboard",
    "clapboard_old",
    "shiplap",
    "batten",
    "shingles",
    "weatherboard",
    "beam",
    "log",
    "bark",
    "bamboo",
    "slate",
    "slate_scallop",
    "clay",
    "clay_flat",
    "pantile",
    "mission",
    "glazed",
    "asphalt_shingle",
    "seam",
    "tin",
    "copper",
    "lead",
    "thatch",
    "gravel",
    "ballast",
    "bitumen",
    "sedum",
    "concrete",
    "concrete_old",
    "concrete_broken",
    "concrete_board",
    "concrete_panel",
    "concrete_rib",
    "terrazzo",
    "metro",
    "tile",
    "tile_check",
    "tile_hex",
    "tile_large",
    "mosaic",
    "azulejo",
    "parquet",
    "boards",
    "boards_wide",
    "deck_boards",
    "flags",
    "paving",
    "pavers",
    "cobble",
    "asphalt",
    "asphalt_fine",
    "asphalt_coarse",
    "road_paint",
    "earth",
    "turf",
    "sand",
    "snow",
    "tatami",
    "shoji",
    "paper_stripe",
    "paper_damask",
    "paper_small",
    "ceiling_tile",
    "ceiling_tin",
    "carpet_loop",
    "carpet_square",
    "rug",
    "cloth_weave",
    "cloth_linen",
    "cloth_tweed",
    "cloth_velvet",
    "cloth_knit",
    "cloth_terry",
    "cloth_ticking",
    "cloth_gingham",
    "cloth_plaid",
    "cloth_felt",
    "cloth_plush",
    "hide",
    "wicker",
    "fired_clay",
    "rubber_old",
    "straw",
    "zinc",
    "burlap",
    "tarpaulin",
    "awning",
    "rust",
    "corrugate_wall",
    "cassette",
    "hull_hex",
    "hull_plate",
    "ice",
    "icing",
    "rock_granite",
    "rock_slate",
    "rock_sand",
    "rock_basalt",
    "rock_lava",
    "rock_lime",
    "rock_chalk",
    "pebble",
    "moss",
];

/// Whether it is grown stone, moss or the ground, that nobody built, or so old
/// that it weathers like them.
pub(crate) fn grown(name: &str) -> bool {
    name.starts_with("rock_")
        || matches!(
            name,
            "concrete_old"
                | "concrete_broken"
                | "pebble"
                | "moss"
                | "earth"
                | "turf"
                | "sand"
                | "snow"
        )
}

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "brick" => stone(1.8, "#b3aa9c", true, |o| brick(o, &[0.225], 0.075, 0.1125, 0.25, false)),
        "brick_flemish" => {
            stone(2.7, "#b3aa9c", true, |o| brick(o, &[0.225, 0.1125], 0.075, 0.16875, 0.35, false))
        }
        "brick_english" => stone(1.8, "#aca294", true, english),
        "brick_roman" => {
            stone(1.8, "#a59b8c", true, |o| brick(o, &[0.30], 0.050, 0.10, 0.2, false))
        }
        "brick_old" => {
            stone(1.8, "#9c9080", true, |o| brick(o, &[0.225], 0.075, 0.1125, 1.0, false))
        }
        "brick_painted" => {
            stone(1.8, "#b3aa9c", true, |o| brick(o, &[0.225], 0.075, 0.1125, 0.5, true))
        }
        "block" => stone(2.4, "#8f8d88", false, block),
        "ashlar" => stone(2.4, "#8d8474", true, |o| ashlar(o, 0.60, 0.30, 0.004, 0.0015)),
        "ashlar_large" => stone(3.6, "#8d8474", true, |o| ashlar(o, 1.20, 0.60, 0.006, 0.002)),
        "rustic" => stone(2.4, "#7d7566", true, rustic),
        "rockface" => stone(2.4, "#8a8172", true, rockface),
        "castle" => stone(3.2, "#8a8274", true, castle),
        "rubble" => stone(2.4, "#9d9586", true, |o| rubble(o, 0.27, 0.17, 0.016, 0.022)),
        "fieldstone" => stone(2.4, "#776f62", true, |o| rubble(o, 0.30, 0.26, 0.030, 0.050)),
        "sandstone" => stone(2.4, "#8d8474", false, sandstone),
        "granite" => stone(1.2, "#2c2b2b", true, granite),
        "marble" => stone(2.4, "#77736c", true, |o| marble(o, false)),
        "marble_tiles" => stone(2.4, "#77736c", true, |o| marble(o, true)),
        "travertine" => stone(1.8, "#8b7a5e", true, travertine),
        "plaster" => stone(2.4, "#8a8272", false, |o| plaster(o, 1.0)),
        "plaster_old" => stone(3.6, "#8f5440", true, plaster_old),
        "stucco" => stone(1.2, "#8a8272", false, |o| stucco(o, 0.0022)),
        "roughcast" => stone(0.9, "#8a8272", false, |o| stucco(o, 0.0062)),
        "adobe" => stone(2.4, "#6a4a2c", false, adobe),
        "clapboard" => stone(1.8, "#5c4b38", false, |o| clapboard(o, 0.15, 0.25)),
        "clapboard_old" => stone(1.8, "#5f5344", true, |o| clapboard(o, 0.15, 1.0)),
        "weatherboard" => stone(2.4, "#4c3d2d", true, |o| clapboard(o, 0.20, 0.6)),
        "shiplap" => stone(1.4, "#5c4b38", false, shiplap),
        "batten" => stone(1.8, "#5c4b38", false, batten),
        "shingles" => stone(1.8, "#5a4a38", true, |o| shingles(o, 0.18, 0.13, 0.012)),
        "beam" => stone(0.9, "#1b120b", false, beam),
        "log" => stone(1.2, "#2a1c10", false, log),
        "bark" => stone(0.9, "#1a120c", false, bark),
        "bamboo" => stone(1.2, "#5e4a22", false, bamboo),
        "slate" => stone(2.4, "#3c4046", true, |o| tiles(o, 0.30, 0.20, 0.006, Shape::Square)),
        "slate_scallop" => {
            stone(1.8, "#3c4046", true, |o| tiles(o, 0.225, 0.15, 0.007, Shape::Scallop))
        }
        "clay_flat" => {
            stone(1.65, "#4a2a1e", true, |o| tiles(o, 0.165, 0.103125, 0.010, Shape::Old))
        }
        "clay" => stone(1.8, "#4a2a1e", true, |o| tiles(o, 0.20, 0.15, 0.012, Shape::Old)),
        "pantile" => stone(2.1, "#4a2a1e", true, |o| pantile(o, 0.21, 0.35, 0.045, false)),
        "mission" => stone(2.4, "#4a2a1e", true, |o| pantile(o, 0.24, 0.40, 0.075, true)),
        "glazed" => stone(2.4, "#23291f", true, glazed),
        "asphalt_shingle" => stone(1.8, "#2d2b29", true, asphalt_shingle),
        "seam" => metal(1.8, "#3c3e40", |o| seam(o, 0.45, 0.024)),
        "tin" => Kind { fine: true, ..metal(3.04, "#6a3a1c", tin) },
        "copper" => stone(2.4, "#5b3a28", false, copper),
        "lead" => metal(1.8, "#4c4e50", |o| seam(o, 0.60, 0.030)),
        "thatch" => stone(1.8, "#3f3120", true, thatch),
        "gravel" => stone(0.9, "#5c5750", true, |o| gravel(o, 0.022, 0.0075)),
        "ballast" => stone(1.8, "#5a544d", true, |o| gravel(o, 0.052, 0.026)),
        "bitumen" => stone(2.0, "#1a1a1b", false, bitumen),
        "sedum" => stone(1.8, "#6b3b2a", true, sedum),
        "concrete" => stone(3.0, "#57544e", false, concrete),
        "concrete_old" => stone(2.0, "#77705f", true, concrete_old),
        "concrete_broken" => stone(1.2, "#6f6a5f", true, concrete_broken),
        "fired_clay" => stone(0.8, "#4a2b24", false, fired_clay),
        "straw" => stone(1.1, "#8f7135", true, straw),
        "zinc" => metal(1.4, "#7a4526", zinc),
        "rubber_old" => stone(0.8, "#4c463f", false, rubber_old),
        "concrete_board" => stone(2.4, "#57544e", true, concrete_board),
        "concrete_panel" => stone(3.6, "#4d4a45", true, concrete_panel),
        "concrete_rib" => stone(1.2, "#4d4a45", false, concrete_rib),
        "terrazzo" => stone(1.2, "#6d6a66", true, terrazzo),
        "metro" => stone(1.2, "#c9c6bf", false, |o| glaze(o, 0.20, 0.10, 0.5, 0.004, Check::No)),
        "tile" => stone(1.2, "#bdb9b0", false, |o| glaze(o, 0.15, 0.15, 0.0, 0.004, Check::No)),
        "tile_large" => {
            stone(1.8, "#8d8a84", false, |o| glaze(o, 0.60, 0.30, 0.5, 0.003, Check::No))
        }
        "tile_check" => {
            stone(1.2, "#23211f", false, |o| glaze(o, 0.30, 0.30, 0.0, 0.003, Check::Two))
        }
        "tile_hex" => stone(2.4, "#8b8780", true, hex_tile),
        "mosaic" => {
            stone(0.6, "#a8a49b", false, |o| glaze(o, 0.025, 0.025, 0.0, 0.0025, Check::Mix))
        }
        "azulejo" => stone(1.2, "#22407e", true, azulejo),
        "parquet" => stone(1.68, "#2c1a0e", true, parquet),
        "boards" => stone(2.4, "#2c1a0e", true, |o| boards(o, 0.10, 0.0010, false)),
        "boards_wide" => stone(2.4, "#1d120a", true, |o| boards(o, 0.20, 0.0022, true)),
        "deck_boards" => stone(1.4, "#1d130c", true, deck_boards),
        "flags" => stone(3.0, "#6d675d", true, |o| flags(o, 0.62, 0.50)),
        "paving" => stone(2.4, "#6a675f", false, paving),
        "pavers" => stone(1.6, "#6f6a60", true, pavers),
        "cobble" => stone(1.6, "#4a443a", true, cobble),
        // The four of a road lie stone for stone the same: see `road.rs`.
        "asphalt" => stone(2.4, "#2c2b2a", true, |o| chips(o, 0.0115, 0.50, 1.0, 3.0)),
        "asphalt_fine" => stone(2.4, "#232324", true, |o| chips(o, 0.0074, 0.42, 0.7, 103.0)),
        "asphalt_coarse" => stone(2.4, "#33302c", true, |o| chips(o, 0.0160, 0.62, 1.5, 203.0)),
        "road_paint" => stone(2.4, "#6b6d6e", true, road_paint),
        "turf" => stone(1.2, "#a08e55", true, turf),
        "earth" => stone(1.8, "#3a2c1d", false, earth),
        "sand" => stone(2.4, "#a08a62", false, sand),
        "snow" => stone(3.0, "#c6d2e0", false, snow),
        "tatami" => stone(1.8, "#25331f", true, tatami),
        "shoji" => stone(0.9, "#c9c0ac", false, shoji),
        "paper_stripe" => stone(0.8, "#d9cfb8", false, paper_stripe),
        "paper_damask" => stone(0.9, "#8d7a52", true, paper_damask),
        "paper_small" => stone(0.6, "#5e6f4c", true, paper_small),
        "ceiling_tile" => stone(1.2, "#9b9890", false, ceiling_tile),
        "ceiling_tin" => stone(1.2, "#8d8a84", true, ceiling_tin),
        "carpet_loop" => stone(0.5, "#3c3a38", false, carpet_loop),
        "carpet_square" => stone(1.0, "#23262b", false, carpet_square),
        "rug" => stone(1.6, "#b0894a", true, rug),
        "burlap" => stone(0.40, "#6e5a3a", true, |o| weave(o, 0.0040, 1.0)),
        "tarpaulin" => stone(0.40, "#6d675a", true, |o| weave(o, 0.0020, 0.45)),
        "awning" => stone(0.40, "#ece6d8", false, awning),
        "rust" => stone(1.2, "#a5562a", true, rust),
        "corrugate_wall" => metal(2.0, "#6a3a1c", |o| corrugate(o, 0.20, 0.030)),
        "cassette" => metal(2.4, "#26282b", cassette),
        "hull_hex" => metal(2.4, "#3a4048", hull_hex),
        "hull_plate" => metal(4.0, "#4a525c", hull_plate),
        "ice" => stone(2.4, "#8fc4dd", false, ice),
        "icing" => stone(1.2, "#e8dfd2", false, icing),
        // Grown stone, without a joint.
        "rock_granite" => stone(2.4, "#3b3937", true, rock_granite),
        "rock_slate" => stone(2.4, "#7a5a3c", true, rock_slate),
        "rock_sand" => stone(3.0, "#a5673f", true, rock_sand),
        "rock_basalt" => stone(2.4, "#6b5a48", true, rock_basalt),
        "rock_lava" => stone(1.2, "#5e3024", true, rock_lava),
        "rock_lime" => stone(3.0, "#4d4b45", true, rock_lime),
        "rock_chalk" => stone(3.0, "#c9b98f", true, rock_chalk),
        "pebble" => stone(0.9, "#e4e0d6", true, pebble),
        "moss" => stone(0.9, "#8c9a3c", true, moss),
        _ => return cloth::kind(name),
    })
}

/// What a skin is for the wear: whether it is there, and whether it is stone,
/// which does not rust.
pub(crate) fn is(name: &str) -> Option<bool> {
    kind(name).map(|k| k.stone)
}

/// How many metres its pictures cover.
pub(crate) fn wide(name: &str) -> f64 {
    kind(name).map_or(1.0, |k| k.wide)
}

/// The three pictures of a skin.
pub(crate) struct Made {
    pub color: Vec<u8>,
    /// Green roughness, blue metal.
    pub rough: Vec<u8>,
    pub normal: Vec<u8>,
}

/// Draws a skin in two colours, `most` pixels at most.
pub(crate) fn make(
    name: &str,
    a: [f32; 3],
    b: Option<[f32; 3]>,
    most: usize,
) -> Result<Made, String> {
    let k = kind(name)
        .ok_or_else(|| format!("there is no skin {name}; there are: {}", NAMES.join(", ")))?;
    let size = if k.fine { 2048 } else { 1024 }.min(most).max(64);
    let b = b.or_else(|| hex(k.second)).unwrap_or([0.5; 3]).map(f64::from);
    let (color, rough, normal) = draw(&k, a.map(f64::from), b, size);
    // Thousands of small stones hide what is lost of them, and weigh much.
    let less = if crate::road::paved(name).is_some() { 12 } else { 0 };
    Ok(Made {
        color: color.jpeg(true, 88 - less)?,
        rough: rough.half().jpeg(false, 84)?,
        normal: normal.jpeg(false, 90 - less)?,
    })
}

/// A piece of wall `across` metres wide in a low sun from the upper left, as
/// a PNG: to look at a skin by itself.
pub fn sample(name: &str, a: &str, b: &str, across: f64, size: usize) -> Result<Vec<u8>, String> {
    let k = kind(name).ok_or_else(|| format!("there is no skin {name}"))?;
    let color = |s: &str| hex(s).ok_or_else(|| format!("{s} is not a colour like #aabbcc"));
    let a = color(a)?.map(f64::from);
    let b = color(if b.is_empty() { k.second } else { b })?.map(f64::from);
    let (c, r, n) = draw(&k, a, b, if k.fine { 2048 } else { 1024 });
    let sun = v(-0.55, 0.50, 0.62).unit();
    let mut out = Picture::new(size);
    let wide = k.wide;
    bake::rows(&mut out.px, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let at = |v: usize| (v as f64 + 0.5) / size as f64 * across / wide;
            let (u, w) = (at(x).fract(), at(size - 1 - y).fract());
            let i = (w * c.size as f64) as usize * c.size + (u * c.size as f64) as usize;
            let q = n.px[i].map(|v| f64::from(v) * 2.0 - 1.0);
            // Green is up in the picture, which is down on the wall.
            let q = v(q[0], -q[1], q[2]).unit();
            let light = q.dot(sun).max(0.0) * 2.1 + 0.42 + 0.20 * q.y;
            let half = (sun + Z).unit();
            let rough = f64::from(r.px[i][1]).max(0.05);
            let power = 2.0 / rough.powi(4);
            let shine = q.dot(half).max(0.0).powf(power) * (power + 2.0) / 8.0 * 0.04;
            let p = c.px[i];
            *o = [0, 1, 2]
                .map(|j| (f64::from(p[j]) * light + shine) as f32 * 0.72)
                .into_iter()
                .chain([1.0])
                .collect::<Vec<f32>>()
                .try_into()
                .unwrap_or([0.0; 4]);
        }
    });
    out.png(true)
}

/// A tile place by place, with what its hollows take of its light.
pub(crate) struct Tile {
    size: usize,
    px: Vec<[f32; 8]>,
}

impl Tile {
    pub fn new(name: &str, a: [f32; 3], b: Option<[f32; 3]>, most: usize) -> Result<Tile, String> {
        let k = kind(name).ok_or_else(|| format!("there is no skin {name}"))?;
        let b = b.or_else(|| hex(k.second)).unwrap_or([0.5; 3]).map(f64::from);
        let size = if k.fine { 2048 } else { 1024 }.min(most).max(64);
        let px = places(&k, a.map(f64::from), b, size);
        let px = (px.iter())
            .map(|p| [p.h, p.c[0], p.c[1], p.c[2], p.r, p.m, p.to[0], p.to[1]].map(|x| x as f32))
            .collect();
        Ok(Tile { size, px })
    }
    /// How many metres one place of a road's tiles is.
    pub fn of_road(most: usize) -> f64 {
        kind("asphalt").map_or(2.4, |k| k.wide) / 2048.min(most).max(64) as f64
    }
    /// Over its edges it goes on.
    pub fn at(&self, x: i64, y: i64) -> Px {
        let n = self.size as i64;
        let p = self.px[(y.rem_euclid(n) * n + x.rem_euclid(n)) as usize].map(f64::from);
        Px { h: p[0], c: [p[1], p[2], p[3]], r: p[4], m: p[5], to: [p[6], p[7]] }
    }
}

fn places(k: &Kind, a: C, b: C, size: usize) -> Vec<Px> {
    let mut all: Vec<Px> = vec![px(0.0, a, 0.8); size * size];
    let step = k.wide / size as f64;
    bake::rows(&mut all, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let at = |v: usize| (v as f64 + 0.5) * step;
            *o = (k.draw)(&On { x: at(x), y: at(y), wide: k.wide, a, b });
        }
    });
    // What lies deeper than its neighbours gets less light from the sky.
    let near = blurred(&all.iter().map(|p| p.h as f32).collect::<Vec<_>>(), size, 0.012 / step);
    let far = blurred(&near, size, 0.030 / step);
    for (i, p) in all.iter_mut().enumerate() {
        let deep = |f: &[f32], m: f64| ((f64::from(f[i]) - p.h) / m).clamp(0.0, 1.0);
        let k = (1.0 - 0.34 * deep(&near, 0.006)) * (1.0 - 0.36 * deep(&far, 0.020));
        p.c = p.c.map(|c| (c * k).clamp(0.0, 1.0));
    }
    all
}

/// Which way a place looks, by how fast it rises to the right and downwards.
pub(crate) fn leaning(dx: f64, dy: f64) -> [f32; 4] {
    // Steep sides stay sides one can still light.
    let k = 1.0 / (1.0 + (dx * dx + dy * dy).sqrt() / 3.2);
    let n = v(-dx * k, dy * k, 1.0).unit();
    let mut o = [n.x, n.y, n.z, 1.0].map(|c| (c * 0.5 + 0.5) as f32);
    o[3] = 1.0;
    o
}

/// Colour, roughness and metal, relief.
fn draw(k: &Kind, a: C, b: C, size: usize) -> (Picture, Picture, Picture) {
    let all = places(k, a, b, size);
    let step = k.wide / size as f64;
    let mut color = Picture::new(size);
    let mut rough = Picture::new(size);
    let mut normal = Picture::new(size);
    bake::rows(&mut color.px, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let [r, g, b] = all[y * size + x].c.map(|c| c as f32);
            *o = [r, g, b, 1.0];
        }
    });
    bake::rows(&mut rough.px, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let p = &all[y * size + x];
            *o = [1.0, p.r.clamp(0.03, 1.0) as f32, p.m as f32, 1.0];
        }
    });
    bake::rows(&mut normal.px, size, |y, row| {
        let h = |x: usize, y: usize| all[(y % size) * size + x % size].h;
        for (x, o) in row.iter_mut().enumerate() {
            let dx = (h(x + 1, y) - h(x + size - 1, y)) / (2.0 * step);
            let dy = (h(x, y + 1) - h(x, y + size - 1)) / (2.0 * step);
            *o = leaning(dx, dy);
        }
    });
    (color, rough, normal)
}

/// The mean over a square `r` pixels round each place, over the tile's edges.
fn blurred(f: &[f32], size: usize, r: f64) -> Vec<f32> {
    let r = (r.round() as usize).clamp(1, size / 4);
    let once = |f: &[f32]| -> Vec<f32> {
        // Along the rows, and turned round: twice gives both ways.
        let mut out = vec![0.0f32; f.len()];
        for y in 0..size {
            let row = &f[y * size..(y + 1) * size];
            let mut sum: f64 = (0..=2 * r).map(|k| f64::from(row[(k + size - r) % size])).sum();
            for x in 0..size {
                out[x * size + y] = (sum / (2 * r + 1) as f64) as f32;
                sum += f64::from(row[(x + r + 1) % size]) - f64::from(row[(x + size - r) % size]);
            }
        }
        out
    };
    once(&once(f))
}

// ---- helpers ----

fn mul(c: C, k: f64) -> C {
    c.map(|x| x * k)
}

fn blend(a: C, b: C, t: f64) -> C {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| mix(a[i], b[i], t))
}

fn grey(c: C) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// A colour a little warmer (`t` above 0) or cooler.
fn warm(c: C, t: f64) -> C {
    [c[0] * (1.0 + 0.16 * t), c[1], c[2] * (1.0 - 0.20 * t)]
}

/// A number from 0 to 1 that belongs to three others.
fn hash(a: f64, b: f64, c: f64) -> f64 {
    lattice(a as i64, b as i64, (c * 16.0) as i64)
}

fn noise2(x: f64, y: f64, wx: i64, wy: i64, seed: f64) -> f64 {
    let (fx, fy) = (x.floor(), y.floor());
    let e = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, ty) = (e(x - fx), e(y - fy));
    let at = |dx: i64, dy: i64| {
        lattice(
            (fx as i64 + dx).rem_euclid(wx),
            (fy as i64 + dy).rem_euclid(wy),
            (seed * 16.0) as i64,
        )
    };
    mix(mix(at(0, 0), at(1, 0), tx), mix(at(0, 1), at(1, 1), tx), ty)
}

/// The same with a slope at each corner instead of a height, -0.7 to 0.7: it
/// has no squares that show from near.
fn slopes2(x: f64, y: f64, wide: i64, seed: f64) -> f64 {
    let (fx, fy) = (x.floor(), y.floor());
    let e = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, ty) = (x - fx, y - fy);
    let at = |dx: i64, dy: i64| {
        let (i, j) = ((fx as i64 + dx).rem_euclid(wide), (fy as i64 + dy).rem_euclid(wide));
        let (s, c) = (lattice(i, j, (seed * 16.0) as i64) * TAU).sin_cos();
        c * (tx - dx as f64) + s * (ty - dy as f64)
    };
    mix(mix(at(0, 0), at(1, 0), e(tx)), mix(at(0, 1), at(1, 1), e(tx)), e(ty))
}

/// What a place lies in: how far its edge is in metres, a number of its own,
/// one that it shares with the neighbour behind that edge, and where its middle
/// is, in shares of its size.
struct Cell {
    edge: f64,
    own: f64,
    pair: f64,
    to: [f64; 2],
}

impl On {
    /// Pieces of about this size round points strewn about.
    fn cells(&self, x: f64, y: f64, size: [f64; 2], seed: f64) -> Cell {
        let n = size.map(|s| (self.wide / s).round().max(2.0));
        let (u, w) = (x / self.wide * n[0], y / self.wide * n[1]);
        let from = [(u - 0.5).floor(), (w - 0.5).floor()];
        let mut best = [(f64::MAX, [0.0; 2], 0.0); 2];
        for (j, i) in (-1..=2).flat_map(|j| (-1..=2).map(move |i| (j, i))) {
            let c = [from[0] + f64::from(i), from[1] + f64::from(j)];
            let h = |k: f64| hash(c[0].rem_euclid(n[0]), c[1].rem_euclid(n[1]), seed + k);
            let to = [c[0] + 0.08 + 0.84 * h(0.125) - u, c[1] + 0.08 + 0.84 * h(0.25) - w];
            let me = (to[0] * to[0] + to[1] * to[1], to, h(0.375));
            if me.0 < best[0].0 {
                best = [me, best[0]];
            } else if me.0 < best[1].0 {
                best[1] = me;
            }
        }
        let [a, b] = best;
        let way = [b.1[0] - a.1[0], b.1[1] - a.1[1]];
        let long = way[0].hypot(way[1]).max(1e-9);
        let way = way.map(|c| c / long);
        let mid = 0.5 * ((a.1[0] + b.1[0]) * way[0] + (a.1[1] + b.1[1]) * way[1]);
        let steep = (way[0] * n[0]).hypot(way[1] * n[1]) / self.wide;
        Cell { edge: mid.max(0.0) / steep, own: a.2, pair: ((a.2 + b.2) * 7.0).fract(), to: a.1 }
    }
    /// Clouds for grown things, as wide as high, 0 to 1.
    fn w(&self, grain: f64, octaves: u32, seed: f64) -> f64 {
        let mut n = ((self.wide / grain).round() as i64).max(1);
        let (x, y) = (self.x / self.wide, self.y / self.wide);
        let (mut sum, mut amp, mut all) = (0.0, 1.0, 0.0);
        for o in 0..octaves {
            sum += slopes2(x * n as f64, y * n as f64, n, seed + f64::from(o) * 7.3) * amp;
            all += amp;
            amp *= 0.5;
            n *= 2;
        }
        (0.5 + 1.25 * sum / all).clamp(0.0, 1.0)
    }
    /// The same, pushed aside here and there by up to `by` metres.
    fn wild(&self, grain: f64, by: f64, seed: f64) -> On {
        let to = |at: f64, k: f64| {
            (at + (self.w(grain, 2, seed + k) - 0.5) * 2.0 * by).rem_euclid(self.wide)
        };
        On { x: to(self.x, 0.0), y: to(self.y, 5.0), ..*self }
    }
    /// Broken stone: small faces that lean each its own way and meet in
    /// creases; how far a place stands out, about 0 to 0.5 of a face's width.
    fn broken(&self, gx: f64, gy: f64, seed: f64) -> f64 {
        let (nx, ny) = ((self.wide / gx).round().max(3.0), (self.wide / gy).round().max(3.0));
        let (x, y) = (self.x / self.wide * nx, self.y / self.wide * ny);
        let mut best = f64::MIN;
        for j in -2..=2 {
            for i in -2..=2 {
                let (a, b) = (x.floor() + f64::from(i), y.floor() + f64::from(j));
                let h = |k: f64| hash(a.rem_euclid(nx), b.rem_euclid(ny), seed + k);
                let (dx, dy) = (x - a - h(1.0), y - b - h(2.0));
                let lean = 1.2 * ((h(3.0) - 0.5) * dx + (h(4.0) - 0.5) * dy);
                best = best.max(0.50 * h(5.0) + lean - 0.42 * (dx * dx + dy * dy));
            }
        }
        best * gx.min(gy)
    }
    /// Clouds with grains so wide and so high, 0 to 1.
    fn n(&self, gx: f64, gy: f64, octaves: u32, seed: f64) -> f64 {
        self.at(self.x, self.y, gx, gy, octaves, seed)
    }
    fn at(&self, x: f64, y: f64, gx: f64, gy: f64, octaves: u32, seed: f64) -> f64 {
        let n = |g: f64| ((self.wide / g).round() as i64).max(1);
        let (mut nx, mut ny) = (n(gx), n(gy));
        let (x, y) = (x / self.wide, y / self.wide);
        let (mut sum, mut amp, mut all) = (0.0, 1.0, 0.0);
        for o in 0..octaves {
            sum += noise2(x * nx as f64, y * ny as f64, nx, ny, seed + f64::from(o) * 7.3) * amp;
            all += amp;
            amp *= 0.5;
            nx *= 2;
            ny *= 2;
        }
        sum / all
    }
    /// Grains with their full strength: about 0 to 1, most near the middle.
    fn g(&self, grain: f64, seed: f64) -> f64 {
        ((self.n(grain, grain, 2, seed) - 0.5) * 1.6 + 0.5).clamp(0.0, 1.0)
    }
    /// Bits strewn about: how near the middle of one it is (0: none) and a
    /// number of its own. `share` of the squares of `grain` metres have one.
    fn bits(&self, grain: f64, share: f64, r: [f64; 2], seed: f64) -> (f64, f64) {
        let n = (self.wide / grain).round().max(1.0);
        let (u, w) = (self.x / self.wide * n, self.y / self.wide * n);
        let mut best = (0.0f64, 0.0);
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let c = [(u.floor() + dx).rem_euclid(n), (w.floor() + dy).rem_euclid(n)];
            let h = |k: f64| hash(c[0], c[1], seed + k);
            if h(1.0) > share {
                continue;
            }
            let at = [
                u.floor() + dx + mix(0.25, 0.75, h(2.0)),
                w.floor() + dy + mix(0.25, 0.75, h(3.0)),
            ];
            let turn = h(4.0) * PI;
            let (s, k) = turn.sin_cos();
            let d = [u - at[0], w - at[1]];
            let d = [d[0] * k + d[1] * s, d[1] * k - d[0] * s];
            let long = mix(r[0], r[1], h(5.0)) / grain;
            let l =
                ((d[0] / long).powi(2) + (d[1] / (long * mix(0.5, 1.0, h(6.0)))).powi(2)).sqrt();
            let near = 1.0 - l;
            if near > best.0 {
                best = (near, h(7.0));
            }
        }
        best
    }
    /// Broken stones that lie on each other, about `size` metres wide, each a
    /// polygon with a top that leans: how high a place is, in stones, about 0
    /// to 1, and a number of the stone that lies on top there.
    fn heaped(&self, size: f64, seed: f64) -> (f64, f64) {
        let n = (self.wide / size).round().max(5.0);
        let (x, y) = (self.x / self.wide * n, self.y / self.wide * n);
        let mut best = (f64::MIN, 0.0);
        for j in -2..=2 {
            for i in -2..=2 {
                let (a, b) = (x.floor() + f64::from(i), y.floor() + f64::from(j));
                let h = |k: f64| hash(a.rem_euclid(n), b.rem_euclid(n), seed + k);
                let (dx, dy) = (x - a - h(1.0), y - b - h(2.0));
                let r = mix(0.38, 1.05, h(3.0).powf(1.7));
                if dx.hypot(dy) > r * 1.4 {
                    continue;
                }
                let (turn, sides) = (h(4.0) * TAU, 4 + (h(5.0) * 2.99) as u32);
                let out = (0..sides).fold(f64::MIN, |out, k| {
                    let own = |q: f64| h(q + f64::from(k));
                    let t =
                        turn + (f64::from(k) + 0.6 * (own(10.0) - 0.5)) * TAU / f64::from(sides);
                    out.max(dx * t.cos() + dy * t.sin() - r * mix(0.55, 0.95, own(20.0)))
                });
                let lean = 1.1 * ((h(6.0) - 0.5) * dx + (h(7.0) - 0.5) * dy);
                // A broken edge first, then the side of the stone.
                let down = 0.13 * smooth(-0.13, 0.0, out) + 2.6 * out.max(0.0);
                let z = 0.90 * h(8.0) + lean - down;
                if z > best.0 {
                    best = (z, h(9.0));
                }
            }
        }
        best
    }
    /// Stones between joints: the distance to its own edge in metres, a
    /// number of its own, and where its middle is.
    fn stones(&self, gx: f64, gy: f64, loose: f64, seed: f64) -> (f64, f64, [f64; 2]) {
        let nx = (self.wide / gx).round().max(2.0);
        let ny = (self.wide / gy).round().max(2.0);
        let (cx, cy) = (self.wide / nx, self.wide / ny);
        let (ix, iy) = ((self.x / cx).floor(), (self.y / cy).floor());
        let at = |dx: f64, dy: f64| {
            let c = [(ix + dx).rem_euclid(nx), (iy + dy).rem_euclid(ny)];
            // Every other row half a stone further.
            let half = if c[1] % 2.0 == 1.0 && ny % 2.0 == 0.0 { 0.5 } else { 0.0 };
            let h = |k: f64| mix(0.5 - loose / 2.0, 0.5 + loose / 2.0, hash(c[0], c[1], seed + k));
            let p = [(ix + dx + half + h(1.0) - 0.25) * cx, (iy + dy + h(2.0)) * cy];
            (p, hash(c[0], c[1], seed + 3.0))
        };
        let mut best = (f64::MAX, [0.0; 2], 0.0);
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (p, id) = at(f64::from(dx), f64::from(dy));
                let d = (p[0] - self.x).powi(2) + (p[1] - self.y).powi(2);
                if d < best.0 {
                    best = (d, p, id);
                }
            }
        }
        let (_, own, id) = best;
        let mut edge = f64::MAX;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (p, _) = at(f64::from(dx), f64::from(dy));
                let d = [p[0] - own[0], p[1] - own[1]];
                let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
                if l > 1e-6 {
                    let mid = [(p[0] + own[0]) / 2.0 - self.x, (p[1] + own[1]) / 2.0 - self.y];
                    edge = edge.min((mid[0] * d[0] + mid[1] * d[1]) / l);
                }
            }
        }
        (edge, id, own)
    }
    /// Cracks that drying tears into wood, 0 to 1: along its fibres, each of
    /// them `long` metres or less and `broad` at its widest, a point at both
    /// ends. In rows `apart`; `share` of the places there have one.
    fn checks(&self, long: f64, apart: f64, broad: f64, share: f64, seed: f64) -> f64 {
        let (nx, ny) = ((self.wide / long).round().max(1.0), (self.wide / apart).round().max(1.0));
        let (cx, cy) = (self.wide / nx, self.wide / ny);
        // The fibres bend slowly, and a crack goes with them.
        let y = self.y
            + (self.n(0.55, 0.30, 2, seed + 50.0) - 0.5) * 0.050
            + (self.n(0.045, 0.30, 2, seed + 60.0) - 0.5) * 0.0030;
        let mut most = 0.0f64;
        for j in -1..=1 {
            let b = (y / cy).floor() + f64::from(j);
            let row = b.rem_euclid(ny);
            let x = self.x - hash(row, 7.0, seed) * cx;
            for i in -1..=1 {
                let a = (x / cx).floor() + f64::from(i);
                let h = |k: f64| hash(a.rem_euclid(nx), row, seed + k);
                if h(1.0) > share {
                    continue;
                }
                let half = cx * mix(0.14, 0.50, h(2.0).powf(1.5));
                let t = (x - (a + mix(0.35, 0.65, h(3.0))) * cx) / half;
                if t.abs() >= 1.0 {
                    continue;
                }
                let at = (b + h(4.0)) * cy;
                let wide = broad * mix(0.30, 1.0, h(5.0)) * (1.0 - t * t).powf(0.7);
                most = most.max(1.0 - smooth(0.25 * wide, 0.5 * wide + 0.0004, (y - at).abs()));
            }
        }
        most
    }
    /// Grain of wood that runs along x (`up`: along y) in a board of its own.
    fn grain(&self, up: bool, own: f64) -> (f64, f64) {
        let (l, s) = if up { (self.y, self.x) } else { (self.x, self.y) };
        let k = self.wide;
        let at = |gl: f64, gs: f64, o: u32, seed: f64| {
            // The board lies elsewhere in the tree.
            let (l, s) = (l + own * k * 3.0, s + (own * 97.0).fract() * k);
            if up { self.at(s, l, gs, gl, o, seed) } else { self.at(l, s, gl, gs, o, seed) }
        };
        let bend = at(0.45, 0.060, 2, 3.0);
        let rings = ((s * 38.0 + bend * 5.2 + own * 31.0) * PI).sin() * 0.5 + 0.5;
        let fibre = at(0.120, 0.0016, 2, 11.0);
        let pores = at(0.030, 0.0011, 1, 17.0);
        let g = 0.42 * rings.powf(1.6) + 0.38 * fibre + 0.20 * bend;
        (g, smooth(0.70, 0.92, pores))
    }
}

/// One of the units of a bond: its place in it, measured from its middle.
struct Unit {
    id: [f64; 2],
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Unit {
    fn r(&self, k: f64) -> f64 {
        hash(self.id[0], self.id[1], k)
    }
    /// How far inside its own edge a place is, joints of `gap` taken off.
    fn edge(&self, gap: f64) -> f64 {
        ((self.w - gap) / 2.0 - self.x.abs()).min((self.h - gap) / 2.0 - self.y.abs())
    }
    /// As if it had not been laid quite flat.
    fn tilt(&self, k: f64) -> f64 {
        self.x / self.w * (self.r(21.0) - 0.5) * k + self.y / self.h * (self.r(22.0) - 0.5) * k
    }
}

/// Rows of units `lens` long, every other row moved by `shift`.
fn bond(o: &On, lens: &[f64], high: f64, shift: f64) -> Unit {
    let row = (o.y / high).floor();
    let rows = (o.wide / high).round();
    let r = row.rem_euclid(rows);
    let all: f64 = lens.iter().sum();
    let x = (o.x + if r % 2.0 == 1.0 { shift } else { 0.0 }).rem_euclid(o.wide);
    let k = (x / all).floor();
    let mut left = x - k * all;
    for (i, l) in lens.iter().enumerate() {
        if left < *l || i + 1 == lens.len() {
            return Unit {
                id: [k * lens.len() as f64 + i as f64, r],
                x: left - l / 2.0,
                y: o.y - (row + 0.5) * high,
                w: *l,
                h: high,
            };
        }
        left -= l;
    }
    Unit { id: [0.0; 2], x: 0.0, y: 0.0, w: all, h: high }
}

/// Which piece of a line cut into uneven ones a place is on: its number, its
/// middle and its length.
fn uneven(x: f64, wide: f64, mean: f64, loose: f64, seed: [f64; 2]) -> (f64, f64, f64) {
    let n = (wide / mean).round().max(1.0);
    let one = wide / n;
    let end = |k: f64| (k + (hash(k.rem_euclid(n), seed[0], seed[1]) - 0.5) * loose) * one;
    let x = x.rem_euclid(wide);
    let mut k = (x / one).floor();
    if x < end(k) {
        k -= 1.0;
    } else if x >= end(k + 1.0) {
        k += 1.0;
    }
    let (a, b) = (end(k), end(k + 1.0));
    (k.rem_euclid(n), (a + b) / 2.0, b - a)
}

/// Rows of units of uneven lengths, the rows uneven too if `loose[1]` is not 0.
fn random_bond(o: &On, mean: f64, high: f64, loose: [f64; 2], seed: f64) -> Unit {
    let (row, my, h) = uneven(o.y, o.wide, high, loose[1], [seed, 91.0]);
    let shift = hash(row, seed, 77.0) * mean + if row % 2.0 == 1.0 { mean * 0.5 } else { 0.0 };
    let (k, mx, w) = uneven(o.x + shift, o.wide, mean, loose[0], [row, seed + 5.0]);
    let wrap = |d: f64| d - (d / o.wide).round() * o.wide;
    Unit { id: [k, row + seed * 64.0], x: wrap(o.x + shift - mx), y: wrap(o.y - my), w, h }
}

// ---- brick and stone ----

fn brick(o: &On, lens: &[f64], high: f64, shift: f64, age: f64, painted: bool) -> Px {
    laid(o, &bond(o, lens, high, shift), age, painted)
}

fn english(o: &On) -> Px {
    // A row of long sides, a row of ends.
    let row = (o.y / 0.075).floor().rem_euclid(24.0);
    let u = if row % 2.0 == 0.0 {
        bond(o, &[0.225], 0.075, 0.0)
    } else {
        bond(o, &[0.1125], 0.075, 0.05625)
    };
    laid(o, &u, 0.45, false)
}

fn laid(o: &On, u: &Unit, age: f64, painted: bool) -> Px {
    let wob = (o.n(0.022, 0.022, 2, 1.0) - 0.5) * (0.0022 + 0.0014 * age)
        + (o.n(0.0065, 0.0065, 2, 2.0) - 0.5) * 0.0030 * age;
    let d = u.edge(0.010) + wob;
    // Corners knocked off, a few of them badly.
    let lost = smooth(0.58, 0.74, o.n(0.030, 0.030, 3, 4.0));
    let lost = lost * (0.0015 + 0.0130 * age * u.r(8.0).powi(2));
    let on = smooth(0.0, 0.0030 + 0.0014 * age, d - lost);
    let (grain, mottle) = (o.g(0.0036, 5.0), o.n(0.035, 0.020, 3, 6.0));
    let pit = o.bits(0.011, 0.16 + 0.25 * age, [0.0014, 0.0042], 7.0).0.max(0.0);
    let drag = o.n(0.060, 0.0026, 2, 17.0) - 0.5;
    let k = 0.74 + 0.46 * u.r(1.0) + 0.26 * (mottle - 0.5) + 0.20 * (grain - 0.5) + 0.14 * drag;
    let mut c = warm(mul(o.a, k), (u.r(3.0) - 0.5) * 1.5);
    // Some lay nearer the fire: darker, with a blue in them.
    if u.r(2.0) > 0.88 - 0.05 * age {
        c = blend(c, mul([0.75, 0.72, 0.86], grey(o.a) * 0.55), 0.55 * mottle + 0.12);
    } else if u.r(2.0) < 0.07 {
        c = blend(c, mul(o.a, 1.45), 0.4);
    }
    let bloom = smooth(0.62, 0.86, o.n(0.16, 0.10, 3, 9.0)) * 0.20 * age;
    c = blend(c, [0.58, 0.55, 0.50], bloom);
    c = mul(c, 1.0 - 0.45 * pit);
    // On an old wall frost took the face off some, and soot lies in clouds.
    let ruin = smooth(0.60, 0.80, age);
    let mut gone = 0.0;
    if ruin > 0.0 && u.r(11.0) < 0.13 {
        gone = ruin * smooth(0.40, 0.48, o.n(0.075, 0.045, 4, 21.0));
        c = blend(c, mul(o.a, 1.16 + 0.60 * (grain - 0.5)), 0.70 * gone);
    }
    let soot = ruin * smooth(0.42, 0.74, o.n(0.60, 0.80, 4, 25.0));
    c = mul(c, 1.0 - 0.36 * soot);
    let sand = o.g(0.0024, 12.0);
    let mut mortar = mul(o.b, 0.78 + 0.34 * sand + 0.26 * (o.n(0.10, 0.05, 2, 13.0) - 0.5));
    mortar = mul(blend(mortar, mul(o.a, 0.8), 0.05 + 0.10 * age), 1.0 - 0.44 * soot);
    let deep = 0.0042 + 0.0034 * age * o.n(0.12, 0.08, 2, 15.0);
    let h = on * (deep + (u.r(4.0) - 0.5) * 0.0018 + u.tilt(0.0022))
        + on * ((grain - 0.5) * 0.0010 + (mottle - 0.5) * 0.0016 - 0.0022 * pit)
        - on * gone * (0.0052 - 0.0060 * (o.n(0.012, 0.012, 3, 23.0) - 0.5))
        + (1.0 - on) * (sand - 0.5) * 0.0011;
    if painted {
        let worn = smooth(0.70, 0.80, o.n(0.09, 0.07, 4, 19.0) + 0.10 * (1.0 - on));
        let coat = mul(o.a, 0.94 + 0.12 * (mottle - 0.5) + 0.05 * (u.r(1.0) - 0.5));
        let under = blend(o.b, [0.30, 0.10, 0.06], on);
        let c = blend(coat, mul(under, 0.8 + 0.4 * grain), worn);
        return px(h * 0.82, c, mix(0.56, 0.92, worn));
    }
    px(h, blend(mortar, c, on), mix(0.95, 0.84 + 0.10 * grain, on))
}

fn block(o: &On) -> Px {
    let u = bond(o, &[0.40], 0.20, 0.20);
    let d = u.edge(0.010) + (o.n(0.03, 0.03, 2, 1.0) - 0.5) * 0.002;
    let on = smooth(0.0, 0.004, d);
    let (grain, hole) = (o.g(0.005, 5.0), o.bits(0.012, 0.45, [0.0016, 0.0048], 7.0).0.max(0.0));
    let k = 0.86 + 0.20 * u.r(1.0) + 0.24 * (grain - 0.5) + 0.16 * (o.n(0.14, 0.10, 3, 2.0) - 0.5);
    let c = mul(o.a, k * (1.0 - 0.5 * hole));
    let m = mul(o.b, 0.85 + 0.3 * o.g(0.003, 9.0));
    px(
        on * (0.004 + (grain - 0.5) * 0.0018 - 0.0035 * hole + u.tilt(0.0015)),
        blend(m, c, on),
        0.94,
    )
}

/// The face of cut stone: colour and height of what a chisel or a saw left.
fn cut_stone(o: &On, u: &Unit, seed: f64) -> (C, f64) {
    let (big, mid) = (o.n(0.26, 0.14, 4, seed), o.n(0.030, 0.022, 3, seed + 1.0));
    let fine = o.g(0.0030, seed + 2.0);
    let own = u.r(1.0) - 0.5;
    let k = 0.96 + 0.22 * own + 0.36 * (big - 0.5) + 0.16 * (mid - 0.5) + 0.12 * (fine - 0.5);
    let c = warm(mul(o.a, k), (u.r(2.0) - 0.5) * 0.9 + (big - 0.5) * 0.8);
    let pit = o.bits(0.016, 0.20, [0.0012, 0.0036], seed + 3.0).0.max(0.0);
    let h = (fine - 0.5) * 0.0007 + (mid - 0.5) * 0.0013 - 0.0016 * pit;
    (mul(c, 1.0 - 0.35 * pit), h)
}

fn ashlar(o: &On, w: f64, h: f64, gap: f64, soft: f64) -> Px {
    let u = bond(o, &[w], h, w / 2.0);
    let d = u.edge(gap) + (o.n(0.05, 0.05, 2, 1.0) - 0.5) * 0.0014;
    let on = smooth(-soft * 0.5, soft * 2.0, d);
    let (mut c, mut f) = cut_stone(o, &u, 3.0);
    // Dirt gathers along the joints.
    c = mul(c, 1.0 - 0.13 * (-d.max(0.0) / 0.012).exp());
    f += u.tilt(0.0014) + (u.r(5.0) - 0.5) * 0.0010;
    let m = mul(o.b, 0.8 + 0.4 * o.g(0.003, 12.0));
    px(on * (0.0036 + f), blend(m, c, on), 0.86)
}

fn rustic(o: &On) -> Px {
    let u = bond(o, &[0.80], 0.40, 0.40);
    let d = u.edge(0.0) + (o.n(0.06, 0.06, 2, 1.0) - 0.5) * 0.002;
    // A groove with slanting sides.
    let on = ((d - 0.008) / 0.030).clamp(0.0, 1.0);
    let (c, f) = cut_stone(o, &u, 3.0);
    let c = mul(c, mix(0.62, 1.0, smooth(0.0, 1.0, on)));
    px(on * 0.026 + f * (0.4 + on), c, 0.88)
}

fn rockface(o: &On) -> Px {
    let u = random_bond(o, 0.48, 0.24, [0.5, 0.0], 3.0);
    let d = u.edge(0.010) + (o.n(0.04, 0.04, 2, 1.0) - 0.5) * 0.006;
    let on = smooth(0.0, 0.010, d);
    let out = smooth(0.0, 0.075, d);
    let (c, f) = cut_stone(o, &u, 3.0);
    // Broken faces.
    let q = o.n(0.110, 0.085, 4, 21.0 + (u.r(9.0) * 3.0).floor());
    // The mason's blows leave faces, each leaning its own way.
    let chip = |size: f64, lean: f64, seed: f64| {
        let bent = [o.n(0.05, 0.05, 2, seed) - 0.5, o.n(0.05, 0.05, 2, seed + 1.0) - 0.5];
        let w = On { x: o.x + bent[0] * size * 0.5, y: o.y + bent[1] * size * 0.5, ..*o };
        let (_, id, mid) = w.stones(size, size * 0.8, 0.95, seed);
        let way = [(id * 71.0).fract() - 0.5, (id * 37.0).fract() - 0.5];
        ((w.x - mid[0]) * way[0] + (w.y - mid[1]) * way[1]) * lean + (id - 0.5) * size * 0.16
    };
    let step = chip(0.085, 0.75, 27.0) + chip(0.034, 0.60, 33.0);
    let h = on * (0.006 + out * (0.020 + 0.030 * (q - 0.35) + step));
    let m = mul(o.b, 0.8 + 0.4 * o.g(0.003, 12.0));
    px(h + f * 1.6 * on, blend(m, mul(c, 0.84 + 0.34 * q), on), 0.92)
}

fn castle(o: &On) -> Px {
    let u = random_bond(o, 0.62, 0.32, [0.72, 0.42], 7.0);
    let d = u.edge(0.022) + (o.n(0.09, 0.08, 3, 1.0) - 0.5) * 0.034;
    // Corners are gone from most stones.
    let corner =
        ((u.x.abs() / u.w * 2.0).powi(6) + (u.y.abs() / u.h * 2.0).powi(6)).powf(1.0 / 6.0);
    let d = d - 0.022 * smooth(0.86, 1.12, corner);
    let on = smooth(-0.004, 0.016, d);
    let round = smooth(0.0, 0.085, d);
    let (c, f) = cut_stone(o, &u, 3.0);
    let lump = o.n(0.12, 0.10, 4, 31.0);
    let c =
        blend(c, warm(mul(o.a, 0.70), 0.6), smooth(0.55, 0.80, o.n(0.24, 0.20, 3, 37.0)) * 0.45);
    let m = mul(o.b, 0.72 + 0.50 * o.g(0.0045, 12.0));
    let grit = (o.g(0.006, 14.0) - 0.5) * 0.0030;
    let h = on
        * (0.008 + 0.014 * round + 0.026 * (lump - 0.5) + (u.r(5.0) - 0.5) * 0.012 + u.tilt(0.018));
    px(h + f * 2.2 * on + grit * (1.0 - on), blend(m, mul(c, 0.86 + 0.30 * lump), on), 0.94)
}

fn rubble(o: &On, gx: f64, gy: f64, gap: f64, out: f64) -> Px {
    let warp = [(o.n(0.10, 0.10, 2, 41.0) - 0.5) * 0.050, (o.n(0.10, 0.10, 2, 43.0) - 0.5) * 0.050];
    let q = On { x: o.x + warp[0], y: o.y + warp[1], ..*o };
    let (d, id, mid) = q.stones(gx, gy, 0.78, 5.0);
    let d = d - gap / 2.0 + (o.n(0.028, 0.028, 2, 1.0) - 0.5) * 0.008;
    let on = smooth(-0.002, 0.012, d);
    let round = 1.0 - (1.0 - (d / (gy * 0.42)).clamp(0.0, 1.0)).powi(2);
    let u =
        Unit { id: [(id * 997.0).floor(), 3.0], x: q.x - mid[0], y: q.y - mid[1], w: gx, h: gy };
    let (c, f) = cut_stone(o, &u, 3.0);
    // Every stone from another place of the quarry.
    let t = (id * 53.0).fract();
    let c = blend(
        mul(c, 0.66 + 0.62 * t),
        mul([0.42, 0.40, 0.38], 0.6 + t),
        0.30 * (id * 17.0).fract(),
    );
    let lump = o.n(0.060, 0.050, 3, 31.0);
    let m = mul(o.b, 0.70 + 0.52 * o.g(0.0045, 12.0));
    let h = on * (0.004 + out * round * (0.6 + 0.6 * t) + 0.012 * (lump - 0.5) + u.tilt(0.020));
    px(h + f * 1.8 * on + (o.g(0.006, 14.0) - 0.5) * 0.003 * (1.0 - on), blend(m, c, on), 0.93)
}

fn sandstone(o: &On) -> Px {
    let u = bond(o, &[0.80], 0.40, 0.40);
    let d = u.edge(0.005) + (o.n(0.05, 0.05, 2, 1.0) - 0.5) * 0.002;
    let on = smooth(0.0, 0.004, d);
    let bent = o.y + (o.n(0.50, 0.30, 3, 11.0) - 0.5) * 0.16 + u.r(6.0) * 0.4;
    let q = On { y: bent.rem_euclid(o.wide), ..*o };
    let layer = q.n(1.2, 0.018, 3, 13.0);
    let (c, f) = cut_stone(o, &u, 3.0);
    let c = blend(mul(c, 0.86), warm(mul(c, 1.22), 0.8), layer);
    let gone = smooth(0.60, 0.80, o.n(0.18, 0.09, 3, 17.0)) * 0.006;
    let m = mul(o.b, 0.8 + 0.4 * o.g(0.003, 12.0));
    px(on * (0.005 + (layer - 0.5) * 0.0024 + f - gone), blend(m, c, on), 0.90)
}

fn granite(o: &On) -> Px {
    let (a, b) = (o.n(0.0042, 0.0042, 2, 1.0), o.n(0.0031, 0.0031, 2, 9.0));
    let mut c = mul(o.a, 0.82 + 0.4 * o.n(0.02, 0.02, 2, 5.0));
    c = blend(c, o.b, smooth(0.62, 0.70, a));
    c = blend(c, blend(o.a, [0.85; 3], 0.6), smooth(0.64, 0.72, b));
    let joint = from(o.x, 0.60).min(from(o.y, 0.60));
    let on = smooth(0.0008, 0.0020, joint);
    px(on * 0.0016, mul(c, 0.4 + 0.6 * on), 0.16 + 0.5 * (1.0 - on))
}

/// Lichen on a stone: pale crusts with torn rims that keep together, and
/// few yellow ones.
fn lichen(o: &On, c: C, share: f64, seed: f64) -> (C, f64) {
    let here = smooth(0.46, 0.64, o.w(0.60, 2, seed + 3.0));
    let grown = o.w(0.085, 5, seed);
    let on = smooth(0.0, 0.035, grown - (0.80 - 0.17 * share * here));
    let gold = smooth(0.66, 0.72, o.w(0.30, 2, seed + 7.0));
    let crust = blend(blend(mul(c, 1.25), [0.42, 0.44, 0.36], 0.5), [0.40, 0.25, 0.05], 0.7 * gold);
    (blend(c, mul(crust, 0.70 + 0.60 * o.g(0.004, seed + 2.0)), on * 0.70), on)
}

/// Where water runs down it: 0 to 1, in long streaks.
fn wet(o: &On, thin: f64, seed: f64) -> f64 {
    smooth(0.52, 0.80, o.n(thin, 1.2, 3, seed))
}

/// The same, moved up and down as beds of stone are bent.
fn bent(o: &On, by: f64, seed: f64) -> On {
    let y = o.y + (o.n(0.9, 0.6, 2, seed) - 0.5) * by;
    On { y: y.rem_euclid(o.wide), ..*o }
}

fn rock_granite(o: &On) -> Px {
    let (a, b) = (o.n(0.0060, 0.0060, 2, 1.0), o.n(0.0046, 0.0046, 2, 9.0));
    let big = o.n(0.60, 0.60, 5, 3.0);
    let mut c = mul(o.a, 0.70 + 0.54 * big);
    c = blend(c, o.b, 0.80 * smooth(0.61, 0.71, a));
    c = blend(c, blend(o.a, [0.80; 3], 0.5), 0.70 * smooth(0.60, 0.72, b));
    // Damp and old dirt, and rust out of the stone.
    c = blend(c, mul(c, 0.52), 0.55 * smooth(0.52, 0.74, o.n(0.24, 0.34, 5, 15.0)));
    c = blend(c, warm(mul(o.a, 0.74), 1.5), 0.34 * smooth(0.56, 0.78, o.n(0.26, 0.30, 4, 19.0)));
    let (c, crust) = lichen(o, c, 0.9, 31.0);
    let face = o.n(0.20, 0.20, 5, 21.0) - 0.5;
    let pit = smooth(0.66, 0.80, o.n(0.014, 0.014, 2, 27.0));
    px(face * 0.046 + (a - 0.5) * 0.0022 - pit * 0.0024 + crust * 0.0008, c, 0.84 + 0.10 * big)
}

fn rock_slate(o: &On) -> Px {
    let q = bent(o, 0.08, 5.0);
    let (leaf, bed) = (q.n(0.70, 0.0090, 3, 13.0), q.n(1.2, 0.046, 2, 17.0));
    let mut c = mul(o.a, 0.58 + 0.52 * leaf + 0.30 * bed);
    c = blend(c, o.b, 0.42 * smooth(0.60, 0.80, q.n(0.30, 0.055, 4, 23.0)));
    c = mul(c, 0.80 + 0.40 * o.n(0.16, 0.16, 4, 8.0));
    let (c, _) = lichen(o, c, 0.6, 31.0);
    let h = (leaf - 0.5) * 0.013 + (bed - 0.5) * 0.020 + (o.n(0.13, 0.13, 4, 3.0) - 0.5) * 0.018;
    px(h, c, 0.60 + 0.26 * leaf)
}

fn rock_sand(o: &On) -> Px {
    let q = bent(o, 0.22, 5.0);
    let (band, thin) = (q.n(1.0, 0.17, 3, 13.0), q.n(0.30, 0.016, 3, 17.0));
    let (big, grit) = (o.n(0.40, 0.34, 5, 23.0), o.g(0.0032, 7.0));
    let mut c = blend(o.a, o.b, 0.62 * smooth(0.40, 0.70, band));
    c = mul(c, 0.72 + 0.34 * big + 0.13 * thin + 0.12 * grit);
    // Bleached here, and the dark film that rain leaves in the desert.
    c = blend(
        c,
        blend(o.a, [0.62, 0.52, 0.40], 0.6),
        0.40 * smooth(0.54, 0.78, o.n(0.42, 0.30, 4, 29.0)),
    );
    c = blend(c, mul(c, 0.50), 0.42 * wet(o, 0.17, 19.0) * smooth(0.35, 0.60, big));
    // Holes that wind and salt have eaten, in families.
    let here = smooth(0.54, 0.68, o.n(0.62, 0.34, 2, 43.0));
    let hole = |g: f64, r: [f64; 2], seed: f64| smooth(0.0, 0.55, o.bits(g, 0.72, r, seed).0);
    let hole =
        here * hole(0.115, [0.014, 0.046], 41.0).max(0.7 * hole(0.045, [0.006, 0.017], 47.0));
    let h = (thin - 0.5) * 0.007 + (band - 0.5) * 0.022 + (o.n(0.15, 0.11, 5, 3.0) - 0.5) * 0.030;
    px(h - hole * 0.020 + (grit - 0.5) * 0.0010, mul(c, 1.0 - 0.36 * hole), 0.94)
}

fn rock_basalt(o: &On) -> Px {
    let big = o.n(0.45, 0.45, 5, 3.0);
    let mut c = mul(o.a, 0.62 + 0.66 * big);
    c = blend(c, o.b, 0.34 * smooth(0.52, 0.76, o.n(0.22, 0.34, 4, 9.0)));
    let (pit, _) = o.bits(0.020, 0.45, [0.0015, 0.0045], 11.0);
    let (c, crust) = lichen(o, c, 0.3, 31.0);
    let h = (o.n(0.13, 0.13, 5, 21.0) - 0.5) * 0.022 + (o.g(0.004, 7.0) - 0.5) * 0.0009;
    px(
        h - 0.0032 * pit.min(0.6) + crust * 0.0008,
        mul(c, 1.0 - 0.4 * pit.min(0.6)),
        0.80 + 0.12 * big,
    )
}

fn rock_lava(o: &On) -> Px {
    let big = o.n(0.30, 0.30, 4, 3.0);
    let bubble =
        |g: f64, share: f64, r: [f64; 2], seed: f64| smooth(0.0, 0.5, o.bits(g, share, r, seed).0);
    let (a, b) =
        (bubble(0.052, 0.62, [0.007, 0.022], 5.0), bubble(0.017, 0.80, [0.002, 0.0065], 9.0));
    let mut c = mul(o.a, 0.60 + 0.70 * big);
    c = blend(c, o.b, 0.58 * smooth(0.52, 0.78, o.n(0.24, 0.24, 5, 13.0)));
    c = mul(c, (1.0 - 0.50 * a) * (1.0 - 0.36 * b));
    let h = (o.n(0.075, 0.075, 5, 21.0) - 0.5) * 0.024;
    px(h - 0.011 * a - 0.0046 * b * (1.0 - a), c, 0.93)
}

fn rock_lime(o: &On) -> Px {
    let q = o.wild(0.50, 0.060, 51.0);
    let (big, mid) = (o.w(0.95, 4, 3.0), q.w(0.24, 6, 21.0));
    // Broken faces here, there a skin that rain has eaten.
    let fresh = smooth(0.44, 0.60, o.w(0.80, 3, 67.0));
    let (large, small) = (q.broken(0.40, 0.27, 61.0), q.broken(0.13, 0.090, 63.0));
    let pit = smooth(0.0, 0.6, q.bits(0.060, 0.62, [0.006, 0.020], 41.0).0)
        .max(0.7 * smooth(0.0, 0.6, q.bits(0.024, 0.66, [0.003, 0.009], 47.0).0));
    let pit = pit * (1.0 - fresh) * smooth(0.40, 0.62, o.w(0.40, 3, 43.0));
    let (e3, _, _) = q.stones(0.90, 0.62, 0.95, 71.0);
    let crack = (1.0 - (e3 / 0.0036).min(1.0)) * smooth(0.55, 0.66, o.w(0.55, 3, 73.0));
    let mut c = mul(o.a, 0.74 + 0.42 * big + 0.22 * (mid - 0.5));
    c = blend(c, o.b, 0.46 * smooth(0.50, 0.78, q.w(0.42, 6, 17.0)));
    c = blend(c, warm(mul(o.a, 0.86), 1.5), 0.42 * smooth(0.54, 0.76, o.w(0.55, 5, 23.0)));
    c = mul(c, (0.93 + 0.14 * o.g(0.0052, 5.0)) * (1.0 + 0.07 * fresh));
    c = mul(c, (1.0 - 0.34 * pit) * (1.0 - 0.55 * crack));
    let (c, crust) = lichen(o, c, 0.7, 31.0);
    let h = (big - 0.5) * 0.020
        + (mid - 0.5) * 0.044
        + (0.25 + 0.75 * fresh) * (0.42 * large - 0.40 * small)
        + (o.g(0.0052, 5.0) - 0.5) * 0.0009;
    px(h - 0.0060 * pit - 0.0045 * crack + crust * 0.0008, c, 0.92)
}

/// Chalk: soft and white, broken small, with rows of dark flints.
fn rock_chalk(o: &On) -> Px {
    let q = o.wild(0.40, 0.045, 51.0);
    let (big, mid) = (o.w(1.0, 4, 3.0), q.w(0.20, 6, 21.0));
    let (large, small) = (q.broken(0.25, 0.18, 61.0), q.broken(0.074, 0.054, 63.0));
    let some = smooth(0.36, 0.60, o.w(0.60, 3, 67.0));
    let mut c = mul(o.a, 0.88 + 0.18 * big + 0.12 * (mid - 0.5));
    c = blend(c, o.b, 0.42 * smooth(0.52, 0.80, q.w(0.50, 5, 17.0)));
    c = mul(c, 0.96 + 0.08 * o.g(0.0060, 5.0));
    // Two rows of flints in three metres, none quite level.
    let row = |y: f64, seed: f64| {
        let off = o.y - o.wide * y - (o.w(1.5, 2, seed) - 0.5) * 0.16;
        (-(off / 0.036).powi(2)).exp()
    };
    let (flint, id) = q.bits(0.105, 0.80, [0.014, 0.046], 41.0);
    let flint = smooth(0.0, 0.35, flint) * smooth(0.25, 0.55, row(0.30, 81.0).max(row(0.77, 83.0)));
    let dark = blend([0.030, 0.029, 0.030], [0.17, 0.155, 0.135], id * id);
    c = blend(c, dark, 0.92 * smooth(0.25, 0.75, flint));
    let h = (big - 0.5) * 0.020
        + (mid - 0.5) * 0.034
        + (0.40 + 0.60 * some) * (0.40 * large - 0.48 * small)
        + 0.010 * flint;
    px(h, c, 0.95 - 0.50 * smooth(0.3, 0.8, flint))
}

fn pebble(o: &On) -> Px {
    let big = o.n(0.12, 0.12, 3, 3.0);
    let mut c = mul(o.a, 0.80 + 0.40 * big);
    c = mul(c, 0.86 + 0.28 * o.g(0.0024, 5.0));
    let vein = 1.0 - ((o.n(0.16, 0.10, 2, 27.0) - 0.5).abs() / 0.014).min(1.0);
    c = blend(c, o.b, 0.55 * vein * smooth(0.50, 0.60, o.n(0.30, 0.30, 1, 9.0)));
    px((o.n(0.020, 0.020, 3, 21.0) - 0.5) * 0.0012, c, 0.46 + 0.14 * big)
}

/// Moss: cushions of short green hair.
fn moss(o: &On) -> Px {
    let (hair, tuft) = (o.n(0.0042, 0.0042, 2, 11.0), o.n(0.013, 0.013, 3, 13.0));
    let (soft, big) = (o.n(0.052, 0.052, 3, 5.0), o.n(0.20, 0.20, 3, 3.0));
    let high = 0.45 * soft + 0.33 * tuft + 0.22 * hair;
    let mut c = mul(blend(o.a, o.b, 1.7 * (high - 0.38) + 0.4 * (big - 0.5)), 0.34 + 1.25 * high);
    c = blend(c, [0.11, 0.068, 0.020], 0.55 * smooth(0.58, 0.76, o.n(0.09, 0.09, 4, 17.0)));
    px(0.030 * (soft - 0.5) + 0.012 * tuft + 0.005 * hair, c, 0.97)
}

fn from(x: f64, step: f64) -> f64 {
    let d = x.rem_euclid(step);
    d.min(step - d)
}

fn marble(o: &On, tiles: bool) -> Px {
    let mut q = On { ..*o };
    let mut on = 1.0;
    let mut dark = false;
    if tiles {
        let k = [(o.x / 0.60).floor(), (o.y / 0.60).floor()];
        on = smooth(0.0006, 0.0018, from(o.x, 0.60).min(from(o.y, 0.60)));
        dark = (k[0] + k[1]).rem_euclid(2.0) == 1.0;
        q.x = (o.x + hash(k[0], k[1], 1.0) * 2.4).rem_euclid(o.wide);
        q.y = (o.y + hash(k[0], k[1], 2.0) * 2.4).rem_euclid(o.wide);
    }
    let w = [q.n(0.55, 0.55, 4, 1.0) - 0.5, q.n(0.55, 0.55, 4, 5.0) - 0.5];
    let r = On {
        x: (q.x + w[0] * 0.75).rem_euclid(o.wide),
        y: (q.y + w[1] * 0.75).rem_euclid(o.wide),
        ..*o
    };
    let line = |g: f64, seed: f64, thin: f64| {
        let n = r.n(g, g, 3, seed) - 0.5;
        (1.0 - (n.abs() / thin).min(1.0)).powf(1.7)
    };
    let vein = line(0.48, 11.0, 0.030) * 0.85 + line(0.20, 17.0, 0.020) * 0.32;
    let cloud = q.n(0.32, 0.32, 4, 23.0);
    let (a, b) = if dark { (o.b, blend(o.b, o.a, 0.8)) } else { (o.a, o.b) };
    let c = blend(mul(a, 0.90 + 0.20 * cloud), b, vein * mix(0.35, 0.95, q.n(0.28, 0.28, 2, 29.0)));
    px(on * 0.001, mul(c, 0.35 + 0.65 * on), 0.10 + 0.05 * cloud + 0.5 * (1.0 - on))
}

fn travertine(o: &On) -> Px {
    let u = bond(o, &[0.90], 0.45, 0.45);
    let on = smooth(0.0, 0.002, u.edge(0.004));
    let bent = (o.y + (o.n(0.45, 0.30, 3, 11.0) - 0.5) * 0.06 + u.r(3.0)).rem_euclid(o.wide);
    let q = On { y: bent, ..*o };
    let layer = q.n(0.60, 0.020, 3, 13.0);
    let hole = smooth(0.66, 0.74, q.n(0.050, 0.0075, 3, 19.0)) * smooth(0.45, 0.62, layer);
    let c = blend(mul(o.a, 0.92 + 0.10 * u.r(1.0)), mul(o.a, 1.18), layer);
    let c = blend(c, o.b, (1.0 - layer) * 0.32);
    px(on * (0.003 - 0.0045 * hole), mul(blend(o.b, c, on), 1.0 - 0.55 * hole), 0.55 + 0.3 * hole)
}

// ---- render ----

fn plaster(o: &On, k: f64) -> Px {
    // The arcs of the trowel, and what the wall under it does.
    let (big, mid) = (o.n(0.80, 0.80, 3, 1.0), o.n(0.16, 0.10, 3, 3.0));
    let w = o.n(0.30, 0.30, 2, 5.0) * 6.0;
    let arc = o.at(o.x + w.sin() * 0.03, o.y + w.cos() * 0.03, 0.12, 0.010, 2, 7.0);
    let fine = o.g(0.0040, 9.0);
    let h =
        (big - 0.5) * 0.010 + (mid - 0.5) * 0.0030 + (arc - 0.5) * 0.0011 + (fine - 0.5) * 0.0004;
    let c = 0.95 + 0.14 * (big - 0.5) + 0.12 * (mid - 0.5) + 0.05 * (arc - 0.5);
    let crack = {
        let n = o.at(o.x + (mid - 0.5) * 0.06, o.y, 0.9, 0.9, 4, 21.0) - 0.5;
        (1.0 - (n.abs() / 0.0026).min(1.0)) * smooth(0.60, 0.75, o.n(0.7, 0.7, 2, 25.0))
    };
    px((h - 0.0012 * crack) * k, mul(o.a, c * (1.0 - 0.45 * crack)), 0.88 + 0.06 * arc)
}

fn plaster_old(o: &On) -> Px {
    let base = plaster(o, 1.4);
    // Where it fell off the bricks show.
    let n = o.n(0.75, 0.62, 5, 51.0) + 0.045 * (o.n(0.02, 0.02, 2, 57.0) - 0.5);
    let edge = n - 0.655;
    let q = On { a: o.b, b: [0.42, 0.39, 0.34], ..*o };
    let mut under = brick(&q, &[0.225], 0.075, 0.1125, 0.9, false);
    under.h -= 0.016;
    // Layers: the last coat, the rough one under it.
    let mid = blend(o.a, [0.40, 0.36, 0.30], 0.75);
    let coat2 = px(-0.006 + base.h, mul(mid, 0.8 + 0.4 * o.g(0.004, 61.0)), 0.95);
    let mut top = base;
    let stain = smooth(0.45, 0.70, o.n(0.20, 0.55, 4, 63.0));
    top.c = blend(top.c, mul([0.30, 0.27, 0.22], 0.9), 0.24 * stain);
    let over = |a: Px, b: Px, t: f64| Px {
        h: mix(a.h, b.h, t),
        c: blend(a.c, b.c, t),
        r: mix(a.r, b.r, t),
        m: 0.0,
        to: [0.0; 2],
    };
    let two = over(top, coat2, smooth(-0.022, -0.017, edge));
    over(two, under, smooth(0.0, 0.006, edge))
}

fn stucco(o: &On, deep: f64) -> Px {
    let (a, b) = (o.n(0.013, 0.013, 3, 1.0), o.n(0.0050, 0.0050, 2, 5.0));
    let h = smooth(0.30, 0.72, a) * deep
        + (b - 0.5) * deep * 0.55
        + (o.n(0.6, 0.6, 3, 9.0) - 0.5) * 0.008;
    let k = 0.92 + 0.16 * (a - 0.5) + 0.10 * (o.n(0.4, 0.4, 3, 11.0) - 0.5) + 0.08 * (b - 0.5);
    px(h, mul(o.a, k), 0.93)
}

fn adobe(o: &On) -> Px {
    let (big, mid) = (o.n(0.50, 0.40, 3, 1.0), o.n(0.090, 0.060, 3, 3.0));
    let straw = o.at(o.x + (mid - 0.5) * 0.08, o.y + (big - 0.5) * 0.10, 0.030, 0.0022, 2, 5.0);
    let straw = smooth(0.72, 0.86, straw);
    let pit = o.bits(0.030, 0.30, [0.002, 0.007], 7.0).0.max(0.0);
    let c =
        mul(o.a, 0.92 + 0.26 * (big - 0.5) + 0.22 * (mid - 0.5) + 0.10 * (o.g(0.004, 9.0) - 0.5));
    let c = blend(c, [0.62, 0.48, 0.26], 0.45 * straw);
    let h = (big - 0.5) * 0.026 + (mid - 0.5) * 0.008 + 0.0008 * straw - 0.004 * pit;
    px(h, mul(c, 1.0 - 0.35 * pit), 0.95)
}

// ---- timber ----

/// Paint over wood: `gone` 0 to 1 how much of it has come off.
fn painted(o: &On, up: bool, own: f64, gone: f64) -> (C, f64, f64) {
    let (g, pore) = o.grain(up, own);
    let wood = blend(blend(o.b, [0.30, 0.28, 0.25], 0.65), mul(o.b, 0.55), g);
    let bare = if gone > 0.0 {
        let (gx, gy) = if up { (0.030, 0.22) } else { (0.22, 0.030) };
        let k = o.n(gx, gy, 4, 71.0) + 0.16 * (g - 0.5) + 0.10 * (own - 0.5);
        smooth(0.0, 0.03, k - (0.90 - 0.34 * gone))
    } else {
        0.0
    };
    let coat = mul(o.a, 0.97 + 0.07 * (own - 0.5) + 0.05 * (g - 0.5));
    let h = mix(0.0003 * (g - 0.5), -0.0006 + 0.0011 * (g - 0.5) - 0.0006 * pore, bare);
    (blend(coat, wood, bare), h, mix(0.52, 0.90, bare))
}

fn clapboard(o: &On, high: f64, age: f64) -> Px {
    let row = (o.y / high).floor();
    let f = o.y / high - row;
    let u = random_bond(o, 1.2, high, [0.5, 0.0], 5.0);
    let (c, hw, r) = painted(o, false, u.r(1.0), if age > 0.5 { age } else { 0.0 });
    let butt = smooth(0.0004, 0.0018, u.w / 2.0 - u.x.abs());
    let wave = (o.n(0.7, 0.3, 2, 81.0) - 0.5) * 0.003 * age;
    // The lower edge stands out over the board below.
    let ramp = 0.014 * (1.0 - f) + 0.003 * age * (u.r(2.0) - 0.5) + wave;
    let lip = smooth(0.0, 0.0022 / high, f);
    let shade = 1.0 - 0.42 * smooth(1.0 - 0.012 / high, 1.0, f);
    px(ramp * lip + hw - 0.003 * (1.0 - butt), mul(c, shade * (0.45 + 0.55 * butt)), r)
}

fn shiplap(o: &On) -> Px {
    let u = random_bond(o, 1.4, 0.14, [0.4, 0.0], 5.0);
    let (c, hw, r) = painted(o, false, u.r(1.0), 0.0);
    let on = smooth(0.0012, 0.0075, u.edge(0.0));
    px(0.006 * on + hw, mul(c, 0.55 + 0.45 * on), r)
}

fn batten(o: &On) -> Px {
    let k = (o.x / 0.30).floor();
    let x = o.x - (k + 0.5) * 0.30;
    let on = smooth(0.0, 0.0022, 0.026 - (0.15 - x.abs()));
    let own = hash(k.rem_euclid(6.0), if on > 0.5 { 1.0 } else { 2.0 }, 3.0);
    let (c, hw, r) = painted(o, true, own, 0.0);
    let near = (-((0.15 - x.abs()) - 0.026).max(0.0) / 0.010).exp();
    px(0.019 * on + hw, mul(c, 1.0 - 0.28 * near * (1.0 - on)), r)
}

fn shingles(o: &On, high: f64, mean: f64, thick: f64) -> Px {
    let row = (o.y / high).floor();
    let (k, mid, w) = uneven(
        o.x + hash(row.rem_euclid((o.wide / high).round()), 1.0, 2.0) * mean * 9.0,
        o.wide,
        mean,
        0.75,
        [row.rem_euclid((o.wide / high).round()), 7.0],
    );
    let r = row.rem_euclid((o.wide / high).round());
    let own = hash(k, r, 11.0);
    let x = o.x + hash(r, 1.0, 2.0) * mean * 9.0 - mid;
    let x = x - (x / o.wide).round() * o.wide;
    // Each ends where it was split.
    let low = (hash(k, r, 13.0) - 0.5) * 0.022;
    let f = (o.y - row * high - low) / high;
    let side = smooth(0.0010, 0.0040, w / 2.0 - x.abs());
    let on = smooth(0.0, 0.0030 / high, f);
    let (g, pore) = o.grain(true, own);
    let grey_ = mix(0.75, 1.30, hash(k, r, 17.0));
    let c = blend(mul(o.a, grey_), mul(o.b, grey_), 0.55 * g + 0.15 * pore);
    let shade = 1.0 - 0.45 * smooth(1.0 - 0.020 / high, 1.0, f) - 0.10 * (1.0 - on);
    let h = thick * (1.0 - f.max(0.0)) * (0.8 + 0.5 * own) * on + (g - 0.5) * 0.0018
        - 0.008 * (1.0 - side);
    px(h, mul(c, shade * (0.35 + 0.65 * side)), 0.92)
}

fn beam(o: &On) -> Px {
    // Old oak as it stands in a frame: grain along x, long cracks.
    let (g, pore) = o.grain(false, 0.3);
    let split = o
        .checks(0.45, 0.030, 0.0042, 0.55, 93.0)
        .max(0.7 * o.checks(0.15, 0.011, 0.0016, 0.40, 95.0));
    let axe = o.n(0.11, 0.05, 2, 97.0);
    let c = blend(mul(o.a, 1.10), o.b, 0.62 * g + 0.20 * pore);
    let c = mul(c, (0.88 + 0.24 * axe) * (1.0 - 0.75 * split));
    px((g - 0.5) * 0.0022 + (axe - 0.5) * 0.006 - 0.006 * split - 0.0006 * pore, c, 0.84)
}

fn log(o: &On) -> Px {
    let (g, _) = o.grain(false, 0.6);
    let split = o
        .checks(0.60, 0.060, 0.0060, 0.60, 93.0)
        .max(0.7 * o.checks(0.20, 0.018, 0.0020, 0.40, 95.0));
    let knot = o.bits(0.20, 0.20, [0.012, 0.030], 97.0).0.max(0.0);
    let peel = smooth(0.62, 0.72, o.n(0.20, 0.060, 4, 99.0));
    let c = blend(mul(o.a, 1.06), blend(o.a, o.b, 0.7), 0.5 * g);
    let c = blend(c, mul(o.b, 1.4), 0.55 * peel);
    let c = mul(blend(c, o.b, 0.75 * knot), 1.0 - 0.72 * split);
    px((g - 0.5) * 0.0016 + 0.0012 * peel - 0.007 * split + 0.004 * knot, c, 0.78 + 0.12 * peel)
}

fn bark(o: &On) -> Px {
    // Ridges that run up, part and join again, furrows between them, cracks
    // that cut them into blocks, and each block leans its own way.
    let (gx, gy, deep) = (0.030, 0.19, 0.0120);
    let chip = o.cells(o.x, o.y, [gx * 0.34, gx * 0.62], 6.0);
    let crumb = o.cells(o.x, o.y, [gx * 0.13, gx * 0.20], 7.0);
    let x = o.x
        + (o.n(gx * 4.0, gy * 1.3, 3, 5.0) - 0.5) * 0.034
        + (chip.own - 0.5) * gx * 0.24
        + (crumb.own - 0.5) * gx * 0.11
        + (o.n(gx * 0.6, gy * 0.2, 1, 8.0) - 0.5) * gx * 0.30;
    let y = o.y
        + (o.n(gx * 1.35, gy * 4.0, 1, 9.0) - 0.5) * gy * 0.22
        + (o.n(gx * 3.0, gy * 0.8, 1, 10.0) - 0.5) * gy * 0.3;
    let c = o.cells(x, y, [gx, gy], 11.0);
    // Where a furrow is closed, two ridges are one.
    let open = smooth(0.24, 0.54, c.pair);
    let half = 0.30 * gx * mix(0.30, 1.25, open) * (0.45 + 1.1 * o.n(gx * 1.4, gy * 0.28, 1, 12.0));
    let round = |edge: f64, wide: f64| 1.0 - (1.0 - (edge / wide).min(1.0)).powi(2);
    let wall = round(c.edge, half);
    let up = wall * mix(0.62, 1.0, round(c.edge, gx * 0.55));
    let k = o.cells(x + c.own * 7.3, y + c.own * 13.7, [gx * 1.5, 0.060], 23.0);
    let wide = gx * 0.10 * (0.4 + 1.2 * o.n(gx * 0.6, gx * 0.4, 1, 24.0));
    let cut = (1.0 - (k.edge / wide).min(1.0)).powf(1.5) * smooth(0.30, 0.55, k.pair);
    let lean = k.to[1] * (k.own - 0.35) * 1.6 + k.to[0] * ((k.own * 37.0).fract() - 0.5) * 1.5;
    let grit = o.g(0.0024, 31.0);
    let h = mix(-deep * mix(0.2, 1.0, open), (c.own - 0.5) * deep * 0.45, up)
        + up * deep * 0.16 * (chip.own - 0.5 + 0.8 * chip.to[1] * (chip.own - 0.3))
        + up * deep * (0.42 * (k.own - 0.5) + 0.55 * lean.clamp(-0.6, 0.6) - 0.62 * cut)
        + 0.0009 * (grit - 0.5);
    let up = up * (1.0 - 0.80 * cut);
    let tone = 0.80 + 0.40 * (k.own - 0.5) + 0.34 * (grit - 0.5) + 0.24 * (chip.own - 0.5);
    let back = mul(o.a, tone + 0.50 * (o.n(0.22, 0.40, 3, 33.0) - 0.5));
    let c = blend(mul(o.b, 0.42 + 0.50 * grit), back, smooth(0.10, 0.85, up));
    let (c, _) = lichen(o, c, 0.10, 41.0);
    px(h, c, 0.94)
}

fn bamboo(o: &On) -> Px {
    let one = 0.060;
    let k = (o.x / one).floor();
    let x = (o.x / one - k - 0.5) * 2.0;
    let own = hash(k.rem_euclid(20.0), 1.0, 1.0);
    let y = (o.y + own * 0.40).rem_euclid(0.40);
    let node = (1.0 - ((y - 0.02) / 0.010).abs()).max(0.0);
    let round = (1.0 - x * x).max(0.0).sqrt();
    let c = blend(mul(o.a, 0.80 + 0.40 * own), o.b, 0.30 * o.n(0.004, 0.20, 2, 3.0));
    let c = mul(c, (0.35 + 0.65 * round.powf(0.5)) * (1.0 - 0.45 * node));
    px(round * one * 0.42 + node * 0.0030, c, 0.42)
}

// ---- roofs ----

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Square,
    /// Round at its foot, like scales.
    Scallop,
    /// Clay, made by hand: none quite flat.
    Old,
}

fn tiles(o: &On, w: f64, high: f64, thick: f64, shape: Shape) -> Px {
    let rows = (o.wide / high).round();
    let n = (o.wide / w).round();
    // The row that lies on top here: where its foot is cut away, the one
    // below shows.
    let base = (o.y / high).floor();
    for up in [0.0, -1.0] {
        let row = base + up;
        let r = row.rem_euclid(rows);
        let shift = if r % 2.0 == 1.0 { w / 2.0 } else { 0.0 };
        let k = ((o.x + shift) / w).floor();
        let x = o.x + shift - (k + 0.5) * w;
        let id = [k.rem_euclid(n), r];
        let own = |s: f64| hash(id[0], id[1], s);
        let slip = if shape == Shape::Square { 0.004 } else { 0.007 };
        let mut foot = (own(3.0) - 0.5) * slip + x / w * (own(5.0) - 0.5) * slip * 1.6;
        if shape == Shape::Scallop {
            let t = (x / (w * 0.5)).clamp(-1.0, 1.0);
            foot += w * 0.5 * (1.0 - (1.0 - t * t).sqrt());
        }
        let y = o.y - row * high - foot;
        if y < 0.0 {
            continue;
        }
        let f = y / high;
        let on = smooth(0.0, 0.0024, y);
        let side = smooth(0.0006, 0.0028, w / 2.0 - x.abs());
        let (grain, big) = (o.g(0.0034, 5.0), o.n(0.060, 0.050, 3, 7.0));
        let old = shape == Shape::Old;
        let layers =
            if old { 0.0 } else { (o.n(0.10, 0.035, 3, 9.0 + own(8.0) * 3.0) * 5.0).fract() };
        let k = 0.70 + 0.56 * own(1.0) + 0.24 * (big - 0.5) + 0.14 * (grain - 0.5);
        let mut c = warm(mul(o.a, k), (own(2.0) - 0.5) * if old { 1.8 } else { 1.0 });
        if own(6.0) > 0.86 {
            c = blend(c, o.b, 0.55);
        }
        // Lichen on a few, more of it low on each.
        let moss = smooth(0.66, 0.80, o.n(0.045, 0.040, 4, 13.0) + 0.05 * (1.0 - f));
        c = blend(c, [0.30, 0.31, 0.22], 0.40 * moss);
        let shade = 1.0 - 0.50 * smooth(1.0 - 0.016 / high, 1.0, f);
        let bow = if old { 0.0032 * (own(9.0) - 0.3) * (1.0 - (2.0 * x / w).powi(2)) } else { 0.0 };
        let mut h = thick * (1.0 - f) * on + bow + (big - 0.5) * 0.0018 + (grain - 0.5) * 0.0006;
        h += 0.0010 * smooth(0.1, 0.3, layers) + (own(10.0) - 0.5) * 0.0026;
        h -= (thick * 0.9 + 0.002) * (1.0 - side);
        let c = mul(c, shade * (0.35 + 0.65 * side));
        return px(h, c, if old { 0.86 } else { 0.58 + 0.2 * grain });
    }
    px(0.0, mul(o.b, 0.4), 0.9)
}

fn pantile(o: &On, w: f64, high: f64, deep: f64, half_round: bool) -> Px {
    let rows = (o.wide / high).round();
    let n = (o.wide / w).round();
    let k = (o.x / w).floor();
    let row = (o.y / high).floor();
    let id = [k.rem_euclid(n), row.rem_euclid(rows)];
    let own = |s: f64| hash(id[0], id[1], s);
    let y = o.y - row * high + (own(3.0) - 0.5) * 0.010;
    let f = (y / high).clamp(0.0, 1.0);
    let t = o.x / w - k;
    // Covers over troughs, or one wave.
    let wave = if half_round {
        let c = (t * 2.0 - 1.0).abs();
        if c < 0.62 {
            (1.0 - (c / 0.62).powi(2)).sqrt()
        } else {
            -0.35 * (1.0 - ((1.0 - c) / 0.38).powi(2)).max(0.0)
        }
    } else {
        0.5 - 0.5 * (t * 2.0 * PI).cos() + 0.18 * (t * 4.0 * PI).sin()
    };
    let foot = smooth(0.0, 0.004, y);
    let (grain, big) = (o.g(0.0034, 5.0), o.n(0.070, 0.060, 3, 7.0));
    let k = 0.72 + 0.52 * own(1.0) + 0.26 * (big - 0.5) + 0.12 * (grain - 0.5);
    let mut c = warm(mul(o.a, k), (own(2.0) - 0.5) * 1.6);
    if own(6.0) > 0.84 {
        c = blend(c, o.b, 0.5);
    }
    let moss = smooth(0.62, 0.78, o.n(0.050, 0.045, 4, 13.0) + 0.06 * (1.0 - wave));
    c = blend(c, [0.29, 0.30, 0.20], 0.42 * moss);
    let low = smooth(-0.1, 0.55, wave);
    let shade = (0.50 + 0.50 * low) * (1.0 - 0.45 * smooth(1.0 - 0.025 / high, 1.0, f));
    let h = wave * deep + 0.016 * (1.0 - f) * foot + (big - 0.5) * 0.002 + (own(9.0) - 0.5) * 0.004;
    px(h, mul(c, shade), 0.84)
}

fn glazed(o: &On) -> Px {
    // The roofs of temples: round ribs over broad troughs.
    let w = 0.24;
    let k = (o.x / w).floor();
    let t = o.x / w - k;
    let row = (o.y / 0.30).floor();
    let own = |s: f64| hash(k.rem_euclid(10.0), row.rem_euclid(8.0), s);
    let f = o.y / 0.30 - row;
    let c = (t * 2.0 - 1.0).abs();
    let rib = c < 0.42;
    let wave = if rib {
        (1.0 - (c / 0.42).powi(2)).sqrt()
    } else {
        -0.25 * (1.0 - ((1.0 - c) / 0.58).powi(2)).max(0.0)
    };
    let lip = 0.007 * (1.0 - f) * smooth(0.0, 0.010, f * 0.30);
    let base = mul(o.a, 0.78 + 0.40 * own(1.0) + 0.25 * (o.n(0.06, 0.05, 3, 7.0) - 0.5));
    let c = blend(blend(mul(base, 0.58), o.b, 0.25), base, smooth(-0.2, 0.35, wave));
    let shade = 1.0 - 0.45 * smooth(0.92, 1.0, f);
    px(wave * 0.055 + lip, mul(c, shade), 0.24 + 0.14 * o.n(0.03, 0.03, 2, 3.0))
}

fn asphalt_shingle(o: &On) -> Px {
    let high = 0.15;
    let row = (o.y / high).floor();
    let r = row.rem_euclid(12.0);
    let (k, mid, w) = uneven(o.x + hash(r, 1.0, 2.0) * 0.9, o.wide, 0.18, 0.7, [r, 7.0]);
    let x = o.x + hash(r, 1.0, 2.0) * 0.9 - mid;
    let x = x - (x / o.wide).round() * o.wide;
    let f = o.y / high - row;
    // Two layers: every other tab lies on top.
    let up = k % 2.0 == 1.0;
    let side = smooth(0.0, 0.004, w / 2.0 - x.abs());
    let on = smooth(0.0, 0.020, f);
    let grit = o.g(0.0026, 5.0);
    let own = hash(k, r, 3.0);
    let c = blend(
        mul(o.a, 0.72 + 0.55 * own),
        o.b,
        smooth(0.45, 0.85, o.n(0.0040, 0.0040, 2, 9.0)) * 0.55,
    );
    let shade = (1.0 - 0.40 * smooth(0.90, 1.0, f)) * mix(1.0, 0.82, f64::from(u8::from(!up)));
    let h = 0.004 * (1.0 - f) * on + if up { 0.004 * side } else { 0.0 } + (grit - 0.5) * 0.0011;
    px(h, mul(c, shade * (0.82 + 0.36 * grit)), 0.95)
}

fn seam(o: &On, step: f64, high: f64) -> Px {
    let k = (o.x / step).floor();
    let x = o.x - (k + 0.5) * step;
    let d = step / 2.0 - x.abs();
    let on = 1.0 - smooth(0.0045, 0.0085, d);
    let own = hash(k.rem_euclid((o.wide / step).round()), 1.0, 1.0);
    // Sheets do not lie flat between their seams.
    let oil = o.at(o.x, o.y, 0.30, 0.45, 2, 3.0 + own * 5.0) - 0.5;
    let fine = o.n(0.05, 0.05, 3, 9.0);
    let c = mul(o.a, 0.95 + 0.10 * (own - 0.5) + 0.12 * (fine - 0.5));
    let near = (-(d - 0.008).max(0.0) / 0.014).exp();
    let c = mul(c, 1.0 - 0.26 * near * (1.0 - on));
    Px { h: high * on + oil * 0.0050, c, r: 0.42 + 0.16 * (fine - 0.3), m: 0.0, to: [0.0; 2] }
}

fn tin(o: &On) -> Px {
    // Corrugated iron: rust starts at the laps and the nails.
    let w = 0.076;
    let wave = 0.5 + 0.5 * (o.x / w * 2.0 * PI).cos();
    let lap = from(o.x, 0.76);
    let row = o.y.rem_euclid(1.52);
    let foot = smooth(0.0, 0.004, row);
    let nail = {
        let x = from(o.x, 0.152);
        let y = from(o.y - 0.10, 0.76);
        (x * x + y * y).sqrt()
    };
    let seed = (-(lap / 0.05)).exp().max((-(row / 0.10)).exp()).max((-(nail / 0.035)).exp());
    // Water carries it down from the nails, from each one differently far.
    let [k, j] = [(o.x / 0.152).round(), ((o.y - 0.10) / 0.76).ceil()];
    let many = |d: f64| (o.wide / d).round();
    let id = hash(k.rem_euclid(many(0.152)), j.rem_euclid(many(0.76)), 23.0);
    let down = (j * 0.76 + 0.10 - o.y).max(0.0) / (0.06 + 0.42 * id * id);
    let side = from(o.x, 0.152) / (0.007 + 0.006 * id);
    let drip = (-side * side).exp() * (1.0 - down).max(0.0) * smooth(0.25, 0.6, id);
    let n = o.n(0.30, 0.76, 5, 1.0) + 0.22 * (o.n(0.02, 0.05, 3, 5.0) - 0.5);
    let rust = smooth(0.62, 0.90, 0.62 * n + 0.44 * seed + 0.10).max(0.75 * drip);
    let deep = o.n(0.012, 0.016, 3, 9.0);
    let red = blend(mul(o.b, 0.55), blend(o.b, [0.42, 0.17, 0.05], 0.7), deep);
    let zinc = mul(o.a, 0.88 + 0.26 * o.n(0.05, 0.07, 3, 11.0));
    let c = mul(blend(zinc, red, rust), 0.74 + 0.26 * wave);
    let head = 1.0 - smooth(0.006, 0.009, nail);
    let h = wave * 0.018 + 0.0014 * (1.0 - row / 1.52) * foot + head * 0.004;
    Px { h, c, r: mix(0.46, 0.93, rust), m: 0.75 * (1.0 - rust), to: [0.0; 2] }
}

fn copper(o: &On) -> Px {
    let s = seam(o, 0.60, 0.022);
    let run = o.n(0.030, 0.70, 4, 21.0);
    let spot = o.n(0.14, 0.18, 4, 23.0);
    let green = blend(mul(o.a, 0.82), mul(o.a, 1.22), run);
    let c = blend(green, o.b, smooth(0.58, 0.80, 0.6 * spot + 0.4 * (1.0 - run)) * 0.75);
    let k = grey(s.c) / grey(o.a).max(1e-6);
    px(s.h, mul(c, k.clamp(0.4, 1.3)), 0.72 + 0.14 * spot)
}

fn thatch(o: &On) -> Px {
    // Reed dressed to one slope: the ends of its stalks, laid in bundles that
    // run a little to either side. It has no rows, only soft swells where one
    // course goes over the next.
    let swell = 0.5 + 0.5 * ((o.y / 0.45 + 1.3 * (o.n(0.60, 0.30, 2, 1.0) - 0.5)) * 2.0 * PI).sin();
    let lean = (o.n(0.10, 0.16, 2, 3.0) - 0.5) * 0.030;
    let stalk = o.at(o.x + lean, o.y, 0.0050, 0.060, 2, 5.0);
    let thin = o.at(o.x + lean, o.y, 0.0026, 0.018, 1, 7.0);
    let bundle = o.n(0.055, 0.17, 3, 9.0);
    let end = o.g(0.0040, 13.0);
    // Weather has greyed it unevenly; water has drawn it out downwards.
    let old = o.n(0.45, 0.90, 4, 11.0);
    let run = o.n(0.040, 0.60, 3, 17.0);
    let lit = 0.60 * stalk + 0.25 * thin + 0.15 * end;
    let gray = blend(o.a, [grey(o.a) * 1.02, grey(o.a) * 0.99, grey(o.a) * 0.92], 0.62);
    let c = blend(o.a, gray, smooth(0.36, 0.66, 0.65 * old + 0.35 * run));
    let c = mul(c, 0.40 + 1.02 * lit + 0.22 * (bundle - 0.5));
    // Between the stalks it is dark.
    let c = blend(c, mul(o.b, 0.8), 0.62 * smooth(0.40, 0.20, lit));
    let h = (swell - 0.5) * 0.010
        + (bundle - 0.5) * 0.016
        + (stalk - 0.5) * 0.0075
        + (thin - 0.5) * 0.0030;
    px(h, c, 0.95)
}

fn gravel(o: &On, big: f64, out: f64) -> Px {
    let (z, id) = o.heaped(big, 3.0);
    let (t, grain) = ((id * 31.0).fract(), o.g(big * 0.09, 5.0));
    let c = mul(o.a, 0.72 + 0.80 * id);
    let c = blend(c, mul(o.b, 0.72 + 0.80 * id), if t > 0.66 { 0.70 } else { 0.10 });
    let c = warm(c, ((id * 71.0).fract() - 0.5) * 1.1);
    let c = mul(c, 0.86 + 0.28 * grain);
    // Dust lies in the depth; little light comes down there.
    let deep = smooth(-0.35, 0.42, z);
    px((z.max(-0.6) + 0.04 * (grain - 0.5)) * out, mul(c, 0.36 + 0.64 * deep), 0.90)
}

fn bitumen(o: &On) -> Px {
    let lap = from(o.x, 1.0);
    let on = 1.0 - smooth(0.0, 0.003, (o.x.rem_euclid(1.0) - 0.08).max(0.0));
    let grit = o.g(0.0030, 5.0);
    let dirt = smooth(0.46, 0.72, o.n(0.50, 0.50, 4, 7.0));
    let c = mul(o.a, 0.78 + 0.40 * grit);
    let c = blend(c, [0.20, 0.185, 0.155], 0.22 * dirt);
    let c = mul(c, 1.0 - 0.30 * (-(lap / 0.012)).exp());
    px(0.0030 * on + (grit - 0.5) * 0.0013 + (o.n(0.4, 0.4, 2, 9.0) - 0.5) * 0.006, c, 0.92)
}

fn sedum(o: &On) -> Px {
    let (d, id, _) = o.stones(0.030, 0.030, 0.95, 3.0);
    let round = (d / 0.012).clamp(0.0, 1.0);
    let patch = o.n(0.30, 0.30, 4, 5.0);
    let red = smooth(0.48, 0.66, patch + 0.10 * (id - 0.5));
    let c = blend(mul(o.a, 0.55 + 0.9 * id), mul(o.b, 0.6 + 0.8 * id), red);
    let h = round * 0.016 * (0.5 + id) + (patch - 0.5) * 0.03 + (o.g(0.006, 9.0) - 0.5) * 0.005;
    px(h, mul(c, 0.30 + 0.70 * round), 0.90)
}

// ---- concrete ----

fn concrete(o: &On) -> Px {
    let (big, mid) = (o.n(0.70, 0.55, 5, 1.0), o.n(0.050, 0.050, 3, 5.0));
    let hole = o.bits(0.045, 0.20, [0.0010, 0.0044], 7.0).0.max(0.0);
    let hole = smooth(0.05, 0.35, hole);
    let k = 0.94 + 0.34 * (big - 0.5) + 0.14 * (mid - 0.5) + 0.06 * (o.g(0.004, 9.0) - 0.5);
    let c = blend(mul(o.a, k), o.b, 0.16 * smooth(0.55, 0.8, big));
    px(
        (big - 0.5) * 0.0030 + (mid - 0.5) * 0.0010 - 0.0026 * hole,
        mul(c, 1.0 - 0.55 * hole),
        0.80 + 0.12 * mid,
    )
}

/// Concrete where it broke: stones that stick out of rough mortar.
fn concrete_broken(o: &On) -> Px {
    let lump = o.n(0.075, 0.075, 5, 61.0);
    let (z, id) = o.heaped(0.0175, 63.0);
    let sand = o.g(0.0032, 65.0);
    let up = smooth(0.40, 0.56, z + 0.25 * (lump - 0.5));
    let own = mul(blend(o.a, o.b, (id * 17.0).fract()), 0.66 + 0.62 * id);
    let own = warm(own, 1.3 * ((id * 71.0).fract() - 0.4));
    let dust = mul(o.a, 0.78 + 0.36 * sand + 0.50 * (lump - 0.5));
    let h = 0.016 * (lump - 0.5) + 0.0009 * (sand - 0.5) + 0.0042 * up * z.max(0.0);
    px(h, blend(dust, own, 0.80 * up), 0.94)
}

/// The skin of one brick or pot: sand in the clay, marks of the wire that cut
/// it, pores, smoke of the kiln in the second colour.
fn fired_clay(o: &On) -> Px {
    let (big, mid) = (o.n(0.17, 0.17, 4, 1.0), o.n(0.030, 0.030, 3, 3.0));
    let drag = o.n(0.075, 0.0024, 2, 5.0);
    let sand = o.g(0.0022, 7.0);
    let pit = smooth(0.05, 0.40, o.bits(0.011, 0.40, [0.0006, 0.0028], 9.0).0);
    let lime = smooth(0.10, 0.50, o.bits(0.019, 0.24, [0.0004, 0.0017], 11.0).0);
    let c = mul(o.a, 0.84 + 0.34 * (mid - 0.5) + 0.20 * (drag - 0.5) + 0.26 * sand);
    let c = blend(c, o.b, 0.62 * smooth(0.52, 0.72, big));
    let c = mul(blend(c, [0.55, 0.45, 0.36], 0.55 * lime), 1.0 - 0.50 * pit);
    let h = (mid - 0.5) * 0.0018 + (drag - 0.5) * 0.0008 + (sand - 0.5) * 0.0004 - 0.0024 * pit;
    px(h, c, 0.90)
}

/// Straw pressed into a bale: stalks that lie on each other, most of them
/// nearly along x, dark where one looks in between.
fn straw(o: &On) -> Px {
    let n = [(o.wide / 0.060).round().max(6.0), (o.wide / 0.0120).round().max(8.0)];
    let (u, w) = ((o.x / o.wide * n[0]).floor(), (o.y / o.wide * n[1]).floor());
    let mut p = px(-0.004, mul(blend(o.b, o.a, 0.3), 0.26 + 0.20 * o.g(0.004, 31.0)), 0.95);
    for (dy, dx) in (-3..=3).flat_map(|dy| (-2..=2).map(move |dx| (dy, dx))) {
        let (a, b) = (u + f64::from(dx), w + f64::from(dy));
        for k in 0..6 {
            let h = |q: f64| hash(a.rem_euclid(n[0]), b.rem_euclid(n[1]), q + 12.0 * f64::from(k));
            let d = [o.x - (a + h(1.0)) * o.wide / n[0], o.y - (b + h(2.0)) * o.wide / n[1]];
            // One in eight lies across the others.
            let lean = (h(3.0) - 0.5) * if h(4.0) > 0.86 { 1.20 } else { 0.62 };
            let (s, c) = lean.sin_cos();
            let half = mix(0.014, 0.064, h(5.0).powi(2));
            let along = (d[0] * c + d[1] * s) / half;
            if along.abs() >= 1.0 {
                continue;
            }
            let bow = (h(6.0) - 0.5) * 0.009 * (1.0 - along * along);
            let across = (d[1] * c - d[0] * s - bow) / mix(0.0009, 0.0026, h(7.0));
            if across.abs() >= 1.0 {
                continue;
            }
            let high = h(8.0) + 0.10 * along * (h(9.0) - 0.5);
            let z = 0.0065 * high + 0.0011 * (1.0 - across * across).sqrt() - 0.004;
            if z <= p.h {
                continue;
            }
            let c = blend(o.a, o.b, 0.80 * h(10.0).powi(2));
            let c = blend(c, [grey(c); 3], 0.40 * (h(10.0) * 17.0).fract());
            // Threads along it, a joint here and there, hollow at its end.
            let thread = 0.92 + 0.16 * hash(((across + 1.0) * 3.0).floor(), a + 7.0 * b, 5.0);
            let joint = (along - 2.7 + 5.4 * h(11.0)).abs() * half;
            let joint = 1.0 - 0.30 * (1.0 - smooth(0.0003, 0.0016, joint));
            let end = 1.0 - 0.50 * smooth(0.0022, 0.0012, (1.0 - along.abs()) * half);
            let tone = (0.30 + 0.78 * high) * thread * joint * end * mix(0.80, 1.16, h(9.0));
            p = px(z, mul(c, tone), 0.60);
        }
    }
    p
}

/// Zinc on steel: crystals that shine each its own way, dull and pale where
/// rain stood, the second colour where the zinc is gone.
fn zinc(o: &On) -> Px {
    let (jx, jy) = (o.n(0.009, 0.009, 2, 1.0) - 0.5, o.n(0.009, 0.009, 2, 2.0) - 0.5);
    let k = o.cells(o.x + jx * 0.010, o.y + jy * 0.010, [0.015, 0.015], 3.0);
    let big = 0.55 * o.n(0.50, 0.50, 4, 5.0) + 0.45 * o.n(0.050, 0.10, 4, 7.0);
    let pale = smooth(0.47, 0.60, big);
    let run = smooth(0.52, 0.76, o.n(0.028, 0.9, 3, 9.0));
    let gone =
        smooth(0.655, 0.700, 0.5 * o.n(0.30, 0.30, 4, 13.0) + 0.5 * o.n(0.045, 0.060, 5, 15.0));
    let c = mul(o.a, (0.86 + 0.28 * k.own) * (0.95 + 0.10 * o.g(0.003, 11.0)));
    let c = blend(c, warm([0.43; 3], 0.10), 0.50 * pale);
    let c = mul(c, 1.0 - 0.26 * run);
    let c = blend(c, mul(o.b, 0.62 + 0.76 * o.g(0.005, 17.0)), 0.90 * gone);
    let r = mix(0.36 + 0.16 * (k.own * 13.0).fract(), 0.64, pale);
    px(0.0002 * (k.own - 0.5) - 0.0005 * gone, c, mix(r, 0.92, gone))
}

/// Rubber after years in the yard: gone grey and brown, full of fine cracks.
fn rubber_old(o: &On) -> Px {
    let (big, mid) = (o.n(0.24, 0.24, 4, 1.0), o.n(0.045, 0.045, 4, 3.0));
    let net = |grain: f64, seed: f64| 1.0 - smooth(0.002, 0.020, (o.w(grain, 3, seed) - 0.5).abs());
    let net = net(0.013, 5.0).max(net(0.022, 7.0)) * smooth(0.42, 0.62, big);
    let c = blend(o.a, o.b, smooth(0.30, 0.78, 0.55 * big + 0.45 * mid));
    let c = mul(c, 0.88 + 0.24 * o.g(0.0030, 9.0));
    px((mid - 0.5) * 0.0008 - 0.0008 * net, mul(c, 1.0 - 0.50 * net), 0.88)
}

/// Concrete that stood in the rain for a lifetime: its skin is gone in
/// patches and shows the stones in it, dark runs, lichen, cracks like hairs.
fn concrete_old(o: &On) -> Px {
    let base = concrete(o);
    let (big, mid) = (o.n(0.60, 0.60, 5, 41.0), o.n(0.11, 0.11, 4, 43.0));
    let bare = smooth(0.50, 0.60, 0.62 * big + 0.38 * mid);
    let (z, id) = o.heaped(0.0125, 45.0);
    let own = mul(blend(o.a, o.b, (id * 17.0).fract()), 0.62 + 0.75 * id);
    let own = warm(own, 1.3 * ((id * 71.0).fract() - 0.4));
    let up = smooth(0.18, 0.44, z);
    let sand = o.g(0.0034, 47.0);
    let mortar = mul(o.b, 0.80 + 0.45 * sand);
    let c = blend(mul(base.c, 0.90 + 0.20 * sand), blend(mortar, own, up), bare);
    let h = base.h + (sand - 0.5) * 0.0007 + bare * (0.0040 * z.max(0.0) - 0.0034);
    // Cracks go where they like.
    let q = [o.n(0.22, 0.22, 4, 51.0) - 0.5, o.n(0.31, 0.31, 4, 53.0) - 0.5];
    let crack = (1.0 - smooth(0.0, 0.0040, q[0].abs())) * smooth(0.06, 0.16, q[1]);
    let run = smooth(0.50, 0.72, o.n(0.075, 1.1, 4, 55.0)) * smooth(0.40, 0.62, big);
    let c = mul(c, (1.0 - 0.62 * crack) * (1.0 - 0.42 * run));
    let (c, crust) = lichen(o, c, 0.8, 57.0);
    px(h - 0.0022 * crack + 0.0008 * crust, c, 0.92)
}

fn concrete_board(o: &On) -> Px {
    // Cast against rough boards that lay across.
    let (k, mid, w) = uneven(o.y, o.wide, 0.12, 0.0, [1.0, 1.0]);
    let y = o.y - mid;
    let own = hash(k, 1.0, 3.0);
    let base = concrete(o);
    let (g, pore) = o.grain(false, own);
    let gap = smooth(0.0006, 0.0030, w / 2.0 - y.abs());
    let end = o.x + own * o.wide;
    let butt = smooth(0.0006, 0.0024, from(end, o.wide));
    let h = base.h + (own - 0.5) * 0.0042 + (g - 0.5) * 0.0021 - pore * 0.0008
        + 0.0030 * (1.0 - gap.min(butt));
    let c = mul(base.c, 0.90 + 0.20 * own + 0.12 * (g - 0.5));
    px(h, mul(c, 0.86 + 0.14 * gap), 0.86)
}

fn concrete_panel(o: &On) -> Px {
    let base = concrete(o);
    let (px_, py) = (from(o.x, 1.80), from(o.y, 1.20));
    let gap = smooth(0.0030, 0.0085, px_.min(py));
    // Four holes where the ties went through.
    let hole = {
        let (x, y) = (from(o.x - 0.45, 0.90), from(o.y - 0.30, 0.60));
        (x * x + y * y).sqrt()
    };
    let deep = 1.0 - smooth(0.011, 0.0135, hole);
    let ring = 1.0 - smooth(0.0135, 0.030, hole);
    let own = hash((o.x / 1.80).floor(), (o.y / 1.20).floor(), 5.0);
    let run = smooth(0.50, 0.75, o.n(0.05, 0.9, 3, 31.0)) * 0.12;
    let c = mul(
        base.c,
        (0.91 + 0.18 * own - run) * (0.30 + 0.70 * gap) * (1.0 - 0.72 * deep) * (1.0 - 0.10 * ring),
    );
    px(base.h + 0.010 * gap - 0.014 * deep, c, base.r)
}

fn concrete_rib(o: &On) -> Px {
    let x = from(o.x, 0.060);
    let rib = smooth(0.012, 0.017, x);
    let broken = o.n(0.030, 0.060, 3, 3.0);
    let base = concrete(o);
    let h = rib * (0.022 + 0.016 * (broken - 0.5)) + base.h;
    let c = blend(mul(base.c, 0.62), mul(o.a, 0.80 + 0.44 * broken), rib);
    px(h, c, 0.92)
}

fn terrazzo(o: &On) -> Px {
    let (d, id, _) = o.stones(0.020, 0.020, 0.95, 3.0);
    let on = smooth(0.0015, 0.0022, d - 0.0022 * (id * 13.0).fract());
    let t = (id * 57.0).fract();
    let chip = if t < 0.30 {
        mul(o.b, 0.5 + id)
    } else if t < 0.62 {
        blend(o.a, [0.9, 0.88, 0.84], 0.7)
    } else if t < 0.80 {
        [0.30, 0.13, 0.08]
    } else {
        [0.42, 0.33, 0.20]
    };
    let joint = smooth(0.0010, 0.0020, from(o.x, 1.2).min(from(o.y, 1.2)));
    let c = blend(mul(o.a, 0.92 + 0.10 * o.g(0.003, 5.0)), chip, on * 0.92);
    px(0.0010 * joint, blend([0.42, 0.33, 0.16], c, joint), 0.17)
}

// ---- tiles and floors ----

#[derive(Clone, Copy, PartialEq)]
enum Check {
    No,
    Two,
    Mix,
}

fn glaze(o: &On, w: f64, h: f64, half: f64, gap: f64, check: Check) -> Px {
    let u = bond(o, &[w], h, w * half);
    let soft = (w.min(h) * 0.05).min(0.006);
    let d = u.edge(gap);
    let on = smooth(0.0, soft, d);
    let lump = o.n(w * 0.9, h * 0.9, 2, 3.0) - 0.5;
    let base = match check {
        Check::Two if (u.id[0] + u.id[1]).rem_euclid(2.0) == 1.0 => o.b,
        Check::Mix => blend(mul(o.a, 0.6 + 0.9 * u.r(1.0)), warm(o.a, 1.2), u.r(2.0)),
        _ => o.a,
    };
    let c = mul(base, 0.96 + 0.09 * (u.r(1.0) - 0.5) + 0.08 * lump);
    let joint = if check == Check::Two { [0.16, 0.15, 0.14] } else { o.b };
    let joint = mul(joint, 0.80 + 0.3 * o.g(0.003, 9.0));
    let flat = if gap < 0.0035 { 0.3 } else { 1.0 };
    let high = 0.0024 * on + (lump * 0.0010 + u.tilt(0.0012)) * flat * on;
    px(high, blend(joint, c, smooth(0.0, 0.0012, d)), mix(0.85, 0.09 + 0.06 * u.r(4.0), on))
}

fn hex_tile(o: &On) -> Px {
    let (d, id, [k, row]) = hexes(o, 0.10);
    let on = smooth(0.0010, 0.0032, d);
    // One dark tile in the middle of each ring.
    let dot = row.rem_euclid(4.0) == 0.0 && k.rem_euclid(3.0) == 0.0
        || row.rem_euclid(4.0) == 2.0 && k.rem_euclid(3.0) == 1.0;
    let c = if dot { o.b } else { mul(o.a, 0.92 + 0.12 * (id * 7.0).fract()) };
    px(0.0016 * on, blend([0.30, 0.28, 0.26], c, on), mix(0.85, 0.22, on))
}

/// Six-sided tiles so wide: how far it is to the edge, a number for each, and
/// the how manieth it is in which row. The tile's height comes out a little
/// stretched so that they repeat.
fn hexes(o: &On, w: f64) -> (f64, f64, [f64; 2]) {
    let n = (o.wide / w).round();
    let rows = 2.0 * (o.wide / (w * 3f64.sqrt())).round();
    let (sx, sy) = (o.wide / n, o.wide / rows);
    let mut best = (f64::MAX, 0.0, [0.0; 2], [0.0; 2]);
    let row0 = (o.y / sy).floor();
    let mut mids = Vec::with_capacity(12);
    for dr in -1..=2 {
        let row = row0 + f64::from(dr);
        let half = if row.rem_euclid(2.0) == 1.0 { 0.5 } else { 0.0 };
        let k0 = (o.x / sx - half).floor();
        for dk in 0..=1 {
            let k = k0 + f64::from(dk);
            let p = [(k + half + 0.5) * sx, (row + 0.5) * sy];
            // As if both ways were as large as they should be.
            let d = (p[0] - o.x).powi(2) + ((p[1] - o.y) * w * 3f64.sqrt() / 2.0 / sy).powi(2);
            mids.push(p);
            if d < best.0 {
                let at = [k.rem_euclid(n), row.rem_euclid(rows)];
                best = (d, hash(at[0], at[1], 3.0), p, at);
            }
        }
    }
    let own = best.2;
    let mut edge = w / 2.0 - (o.x - own[0]).abs();
    for p in mids {
        let d = [p[0] - own[0], p[1] - own[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if l > 1e-6 {
            let m = [(p[0] + own[0]) / 2.0 - o.x, (p[1] + own[1]) / 2.0 - o.y];
            edge = edge.min((m[0] * d[0] + m[1] * d[1]) / l);
        }
    }
    (edge, best.1, best.3)
}

fn azulejo(o: &On) -> Px {
    // Painted tiles: a star of leaves, a quarter on each.
    let w = 0.15;
    let (kx, ky) = ((o.x / w).floor(), (o.y / w).floor());
    let (mut x, mut y) = (o.x / w - kx, o.y / w - ky);
    let d = x.min(1.0 - x).min(y.min(1.0 - y)) * w;
    if kx.rem_euclid(2.0) == 1.0 {
        x = 1.0 - x;
    }
    if ky.rem_euclid(2.0) == 1.0 {
        y = 1.0 - y;
    }
    let r = (x * x + y * y).sqrt();
    let t = y.atan2(x);
    let leaf = 0.62 + 0.22 * (4.0 * t).cos();
    let f = [
        1.0 - smooth(0.010, 0.022, (r - leaf).abs()),
        1.0 - smooth(0.010, 0.020, (r - 0.24).abs()),
        smooth(0.0, 0.02, 0.10 - ((1.0 - x).powi(2) + (1.0 - y).powi(2)).sqrt()),
        (1.0 - smooth(0.05, 0.075, (t - PI / 4.0).abs() * r))
            * smooth(0.30, 0.34, r)
            * (1.0 - smooth(0.50, 0.55, r)),
        1.0 - smooth(0.008, 0.018, ((1.0 - x).max(1.0 - y) - 0.93).abs()),
    ];
    let blue = f.iter().fold(0.0f64, |a, b| a.max(*b));
    let gold = smooth(0.0, 0.02, 0.13 - r);
    let own = hash(kx.rem_euclid(8.0), ky.rem_euclid(8.0), 3.0);
    let c = mul(o.a, 0.94 + 0.08 * own);
    let c = blend(c, mul(o.b, 0.8 + 0.4 * o.n(0.02, 0.02, 2, 3.0)), 0.92 * blue);
    let c = blend(c, [0.62, 0.36, 0.05], 0.9 * gold);
    let on = smooth(0.0010, 0.0036, d);
    px(0.0020 * on, blend([0.42, 0.40, 0.36], c, on), mix(0.85, 0.12, on))
}

/// The colour and height of a floor board of its own.
fn board(o: &On, up: bool, own: f64) -> (C, f64) {
    let (g, pore) = o.grain(up, own);
    let c = blend(mul(o.a, 1.12), blend(o.a, o.b, 0.75), 0.75 * g + 0.25 * pore);
    let c = warm(mul(c, 0.78 + 0.44 * (own * 13.0).fract()), ((own * 29.0).fract() - 0.5) * 0.7);
    (c, (g - 0.5) * 0.0004 - pore * 0.0003)
}

fn parquet(o: &On) -> Px {
    // Herringbone: blocks seven times as long as wide, along both ways.
    let w = 0.07;
    let n = 6.0;
    // In a grid of blocks' widths every place belongs to one that lies along x
    // or stands along y.
    let (cx, cy) = ((o.x / w).floor(), (o.y / w).floor());
    let k = (cx - cy).rem_euclid(2.0 * n);
    let lies = k < n;
    let (x, y, id) = if lies {
        ((o.x / w - cx) + k, o.y / w - cy, [(cx - k).rem_euclid(24.0), cy.rem_euclid(24.0)])
    } else {
        let j = 2.0 * n - 1.0 - k;
        ((o.y / w - cy) + j, o.x / w - cx, [cx.rem_euclid(24.0) + 40.0, (cy - j).rem_euclid(24.0)])
    };
    let d = (y.min(1.0 - y)).min(x.min(n - x)) * w;
    let on = smooth(0.0003, 0.0016, d);
    let (c, h) = board(o, !lies, hash(id[0], id[1], 3.0));
    px(h + 0.0010 * on, mul(c, 0.30 + 0.70 * on), 0.30 + 0.12 * o.n(0.3, 0.3, 3, 5.0))
}

fn boards(o: &On, w: f64, gap: f64, old: bool) -> Px {
    let u = random_bond(o, 1.2, w, [0.6, 0.0], 5.0);
    let own = u.r(1.0);
    let (c, h) = board(o, false, own);
    let on = smooth(gap * 0.3, gap + 0.0012, u.edge(0.0));
    let worn = o.n(0.35, 0.25, 3, 5.0);
    let mut k = 0.25 + 0.75 * on;
    let mut nails = 0.0;
    if old {
        let (dx, dy) = ((u.w / 2.0 - u.x.abs() - 0.03).abs(), (u.y.abs() - w * 0.30).abs());
        nails = 1.0 - smooth(0.0030, 0.0042, (dx * dx + dy * dy).sqrt());
        k *= (1.0 - 0.75 * nails) * (0.80 + 0.36 * worn);
    }
    let cup = if old { 0.0016 * (2.0 * u.y / w).powi(2) } else { 0.0 };
    let r = if old { 0.62 + 0.24 * worn } else { 0.30 + 0.16 * worn };
    px(h * if old { 3.0 } else { 1.0 } + 0.0014 * on + cup - 0.0010 * nails, mul(c, k), r)
}

fn deck_boards(o: &On) -> Px {
    let u = random_bond(o, 1.4, 0.14, [0.5, 0.0], 5.0);
    let (c, h) = board(o, false, u.r(1.0));
    let d = u.h / 2.0 - u.y.abs();
    let on = smooth(0.0022, 0.0050, d).min(smooth(0.0010, 0.0030, u.w / 2.0 - u.x.abs()));
    let old = blend(c, [0.30, 0.29, 0.27], 0.30 + 0.4 * o.n(0.3, 0.1, 3, 7.0));
    px(h * 3.5 + 0.0090 * on, mul(old, 0.10 + 0.90 * on), 0.84)
}

fn flags(o: &On, mean: f64, high: f64) -> Px {
    let u = random_bond(o, mean, high, [0.55, 0.40], 9.0);
    let d = u.edge(0.014) + (o.n(0.05, 0.05, 2, 1.0) - 0.5) * 0.008;
    let on = smooth(0.0, 0.007, d);
    let (c, f) = cut_stone(o, &u, 3.0);
    let lump = o.n(0.16, 0.14, 4, 31.0);
    let m = mul(o.b, 0.65 + 0.5 * o.g(0.004, 12.0));
    let h = on * (0.007 + 0.009 * (lump - 0.5) + u.tilt(0.006)) + f * on * 1.4;
    px(h, blend(m, mul(c, 0.80 + 0.40 * u.r(6.0)), on), 0.80 - 0.18 * smooth(0.45, 0.7, lump))
}

fn paving(o: &On) -> Px {
    let u = bond(o, &[0.60], 0.40, 0.30);
    let base = concrete(o);
    let on = smooth(0.0, 0.004, u.edge(0.006));
    let c = mul(base.c, 0.88 + 0.24 * u.r(1.0));
    let gum = o.bits(0.30, 0.25, [0.008, 0.018], 77.0).0.max(0.0);
    let c = mul(c, 1.0 - 0.30 * smooth(0.1, 0.3, gum));
    px(on * (0.004 + u.tilt(0.0030)) + base.h * 0.6, blend(mul(o.b, 0.6), c, on), 0.86)
}

fn pavers(o: &On) -> Px {
    // Bricks laid two by two, turned by turn.
    let w = 0.20;
    let (kx, ky) = ((o.x / w).floor(), (o.y / w).floor());
    let (fx, fy) = (o.x / w - kx, o.y / w - ky);
    let up = (kx + ky).rem_euclid(2.0) == 1.0;
    let (s, l) = if up { (fx, fy) } else { (fy, fx) };
    let half = (s * 2.0).floor();
    let u = Unit {
        id: [kx.rem_euclid(8.0) * 2.0 + half, ky.rem_euclid(8.0)],
        x: (l - 0.5) * w,
        y: ((s * 2.0).fract() - 0.5) * w / 2.0,
        w,
        h: w / 2.0,
    };
    let mut p = laid(o, &u, 0.6, false);
    p.r = 0.88;
    p
}

fn cobble(o: &On) -> Px {
    let warp = [(o.n(0.12, 0.12, 2, 41.0) - 0.5) * 0.02, (o.n(0.12, 0.12, 2, 43.0) - 0.5) * 0.02];
    let q = On { x: o.x + warp[0], y: o.y + warp[1], ..*o };
    let (d, id, _) = q.stones(0.105, 0.100, 0.36, 5.0);
    let d = d - 0.006;
    let on = smooth(-0.001, 0.006, d);
    let round = 1.0 - (1.0 - (d / 0.042).clamp(0.0, 1.0)).powi(3);
    let t = (id * 53.0).fract();
    let c = warm(
        mul(o.a, 0.62 + 0.66 * t + 0.20 * (o.g(0.004, 3.0) - 0.5)),
        ((id * 19.0).fract() - 0.5) * 1.2,
    );
    let m = mul(o.b, 0.6 + 0.6 * o.g(0.005, 12.0));
    let h = on * (0.003 + 0.017 * round + (id - 0.5) * 0.008) + (o.g(0.006, 14.0) - 0.5) * 0.002;
    px(h, blend(m, mul(c, 0.55 + 0.45 * round), on), 0.78 - 0.22 * smooth(0.7, 1.0, round))
}

/// Asphalt as years leave it: broken stones of many kinds and sizes, the
/// widest `big` metres and `share` of the ground, that stand out of dark
/// bitumen by `high`. Its first colour is that of the whole seen from afar.
fn chips(o: &On, big: f64, share: f64, high: f64, seed: f64) -> Px {
    // Nothing that was broken has straight sides.
    let bend = |s: f64| (o.n(0.0058, 0.0058, 2, seed + s) - 0.5) * 0.0034;
    let q = On { x: o.x + bend(41.0), y: o.y + bend(47.0), wide: o.wide, a: o.a, b: o.b };
    let sand = o.g(0.0024, seed + 5.0);
    let wide = o.n(0.34, 0.34, 3, seed + 7.0) - 0.5;
    let tar = blend(mul(o.a, 0.26), o.b, 0.45);
    let mut out = px((sand - 0.5) * 0.0007, mul(tar, 0.55 + 0.95 * sand), 0.80);
    for (k, grain, part) in
        [(0.0, big, share), (1.0, big * 0.62, 0.52), (2.0, big * 0.40, 0.66), (3.0, 0.0031, 0.55)]
    {
        let (d, id, own) = q.stones(grain, grain, 0.92, seed + k * 10.0);
        let r = |n: f64| (id * (19.17 + 7.31 * n)).fract();
        // Where none of this size lies there is room for smaller ones.
        let d = d - grain * mix(0.02, 0.13, r(1.0));
        if r(2.0) > part || d <= 0.0 {
            continue;
        }
        let on = smooth(0.0, 0.0010, d);
        let tilt = [r(3.0) - 0.5, r(4.0) - 0.5].map(|t| t * 0.50);
        let up = high * (0.0010 + 0.0012 * r(5.0)) * (grain / big).sqrt();
        let lean = (o.x - own[0]) * tilt[0] + (o.y - own[1]) * tilt[1];
        let kind = r(6.0);
        let c = match kind {
            x if x < 0.60 => mul(o.a, mix(0.86, 1.62, r(7.0))),
            x if x < 0.74 => warm(mul(o.a, mix(1.50, 2.20, r(7.0))), 0.15),
            x if x < 0.86 => warm(mul(o.a, mix(0.95, 1.65, r(7.0))), 0.75),
            x if x < 0.93 => warm(mul(o.a, mix(0.95, 1.45, r(7.0))), -0.4),
            _ => mul(o.a, mix(0.38, 0.62, r(7.0))),
        };
        let c = mul(c, 0.86 + 0.28 * o.n(0.0016, 0.0016, 2, seed + 13.0));
        let h = up + lean + (sand - 0.5) * 0.0002;
        out = px(out.h + (h - out.h) * on, blend(tar, c, 0.18 + 0.82 * on), 0.86 - 0.12 * r(8.0));
        out.to = [own[0] - o.x, own[1] - o.y];
        break;
    }
    out.c = mul(out.c, 1.0 + 0.16 * wide);
    out
}

/// Paint on the stones of `asphalt`, whose colour is its second one: it fills
/// the gaps, and is worn off where the stones stand out.
fn road_paint(o: &On) -> Px {
    let was = chips(&On { a: o.b, b: mul(o.b, 0.17), ..*o }, 0.0115, 0.50, 1.0, 3.0);
    let bald = o.n(0.42, 0.42, 5, 61.0) - 0.5;
    let x = (was.h - 0.0012) / 0.0030 + bald * 2.6 + (o.g(0.0042, 63.0) - 0.5) * 0.7 - 0.36;
    let bare = smooth(0.0, 0.16, x);
    let pit = smooth(0.0009, -0.0002, was.h);
    let grey = 0.92 + 0.12 * o.n(0.11, 0.11, 4, 67.0) - 0.20 * pit;
    let c = blend(mul(o.a, grey), was.c, bare);
    let h = mix(was.h * 0.55 + 0.0014, was.h, bare);
    Px { r: mix(0.64, was.r, bare), ..px(h, c, 0.0) }.near(was.to)
}

/// Bare ground: crumbs and clods, some gravel trodden into it, a straw or two.
fn earth(o: &On) -> Px {
    let (big, mid) = (o.n(0.5, 0.5, 5, 1.0), o.n(0.05, 0.05, 4, 5.0));
    let (clod, crumb) = (o.broken(0.030, 0.030, 21.0), o.broken(0.0085, 0.0085, 23.0));
    let (fine, dry) = (o.g(0.0022, 9.0), smooth(0.35, 0.7, big));
    let c = blend(mul(o.a, 0.74 + 0.62 * mid), mul(o.b, 0.80 + 0.45 * mid), dry);
    let c = mul(c, 0.80 + 0.26 * fine + 14.0 * (crumb - 0.002));
    let mut p = px(
        (big - 0.5) * 0.05 + (mid - 0.5) * 0.014 + clod * 0.42 + crumb * 0.55 + fine * 0.0006,
        c,
        0.95,
    );
    // Stones lie where the ground is worn, half sunk in it and dusty.
    let many = smooth(0.30, 0.62, o.n(0.30, 0.30, 3, 27.0));
    for (grain, share, r, seed) in
        [(0.016, 0.30, [0.0022, 0.0062], 7.0), (0.060, 0.26, [0.006, 0.019], 11.0)]
    {
        let (near, id) = o.bits(grain, share * (0.25 + 0.95 * many), r, seed);
        if near > 0.0 {
            let on = smooth(0.04, 0.26, near + 0.08 * (fine - 0.5));
            // Of the ground's own colour, some darker, some twice as light.
            let own = grey(o.a) * (0.62 + 1.15 * id * id);
            let grey = warm([own; 3], 0.2 + (id * 9.0).fract());
            let own = blend(grey, p.c, 0.34);
            p.c = blend(p.c, mul(own, 0.82 + 0.30 * fine), on);
            p.h += r[1] * 0.42 * near.sqrt() * on;
        }
    }
    p
}

/// Short grass seen from above: blades that lie over each other, dead ones
/// (the second colour) under them, bare ground where nothing grows.
fn turf(o: &On) -> Px {
    let (cell, long) = (0.023, 0.047);
    let n = (o.wide / cell).round().max(4.0);
    let step = o.wide / n;
    let (u, w) = ((o.x / step).floor(), (o.y / step).floor());
    let lush = o.n(0.45, 0.45, 4, 3.0);
    let low = mul(blend(o.b, [0.085, 0.062, 0.036], 0.62), 0.30 + 0.35 * o.g(0.006, 31.0));
    let mut p = px(0.0, low, 0.95);
    for (dy, dx) in (-3..=3).flat_map(|dy| (-3..=3).map(move |dx| (dy, dx))) {
        let (a, b) = ((u + f64::from(dx)).rem_euclid(n), (w + f64::from(dy)).rem_euclid(n));
        for k in 0..11 {
            let h = |q: f64| hash(a, b, q + 10.0 * f64::from(k));
            let at = [u + f64::from(dx) + h(1.0), w + f64::from(dy) + h(2.0)].map(|c| c * step);
            // A tuft leans together, its blades go apart.
            let turn = TAU * (0.75 * hash(a, b, 99.0) + 0.45 * h(3.0));
            let l = long * mix(0.45, 1.0, h(4.0)) * (0.65 + 0.6 * lush);
            let d = [o.x - at[0], o.y - at[1]];
            if d[0].hypot(d[1]) > l * 1.02 {
                continue;
            }
            let (s, c) = turn.sin_cos();
            let along = (d[0] * c + d[1] * s) / l;
            if !(0.0..1.0).contains(&along) {
                continue;
            }
            let bend = 0.16 * (h(5.0) - 0.5) * l * 4.0 * along * (1.0 - along);
            let across = (d[1] * c - d[0] * s - bend).abs();
            let half = mix(0.0011, 0.0023, h(6.0)) * (1.0 - along).powf(0.55);
            if across > half {
                continue;
            }
            // It rises from its foot and hangs over at its tip.
            let up = 0.004 + 0.016 * h(7.0) * (along * PI * 0.8).sin() + 0.002 * h(8.0);
            let h_ = up + 0.0010 * (1.0 - (across / half).powi(2));
            if h_ > p.h {
                let dead = smooth(0.66, 0.82, h(9.0) + 0.55 * (0.55 - lush));
                let green = mul(o.a, 0.62 + 0.75 * h(8.0));
                let c = blend(green, mul(o.b, 0.75 + 0.5 * h(8.0)), dead);
                // Lighter towards the tip, dark down at the foot, a pale rib.
                let c = mul(c, (0.50 + 0.72 * along) * (0.55 + 26.0 * up));
                p = px(h_, mul(c, if across < half * 0.22 { 1.14 } else { 1.0 }), 0.72);
            }
        }
    }
    p
}

fn sand(o: &On) -> Px {
    let w = (o.n(0.5, 0.5, 3, 1.0) - 0.5) * 0.32;
    let q = o.y + w + 0.2 * o.x / o.wide * 0.0;
    let wave = 0.5 + 0.5 * (q / 0.12 * 2.0 * PI).sin();
    let grain = o.g(0.0026, 5.0);
    let c = blend(mul(o.a, 0.92 + 0.12 * wave), o.b, 0.20 * (1.0 - wave) + 0.18 * grain);
    px(
        wave.powf(1.5) * 0.012 + (grain - 0.5) * 0.0010 + (o.n(0.8, 0.8, 2, 7.0) - 0.5) * 0.03,
        c,
        0.93,
    )
}

fn snow(o: &On) -> Px {
    let (big, mid) = (o.n(0.9, 0.7, 4, 1.0), o.n(0.06, 0.05, 3, 5.0));
    let c = blend(o.a, o.b, 0.25 * (1.0 - big));
    px((big - 0.5) * 0.06 + (mid - 0.5) * 0.004, c, 0.62 + 0.2 * o.g(0.003, 9.0))
}

fn tatami(o: &On) -> Px {
    // A mat of 1.8 by 0.9 m with its two bands.
    let (kx, y) = ((o.y / 0.90).floor(), o.y.rem_euclid(0.90));
    let band = 1.0 - smooth(0.0, 0.001, y.min(0.90 - y) - 0.028);
    let end = smooth(0.0010, 0.0030, from(o.x, 1.8).min(from(o.y, 0.90)));
    let reed = (o.x / 0.0105 * PI).sin().abs();
    let weave = (o.y / 0.0042 * PI + (o.x / 0.0105).floor() * PI / 2.0).sin().abs();
    let tint = o.at(o.x, o.y + kx, 0.8, 0.010, 3, 3.0);
    let c = mul(o.a, (0.72 + 0.32 * reed) * (0.86 + 0.18 * weave) * (0.90 + 0.22 * tint));
    let cloth = mul(o.b, 0.8 + 0.4 * ((o.x + o.y) / 0.0024 * PI).sin().abs());
    px(
        0.0010 * reed + 0.0005 * weave + 0.0012 * band - 0.004 * (1.0 - end),
        mul(blend(c, cloth, band), 0.3 + 0.7 * end),
        0.84,
    )
}

fn shoji(o: &On) -> Px {
    // Paper with its long fibres.
    let f = o.at(o.x + (o.n(0.1, 0.1, 2, 1.0) - 0.5) * 0.1, o.y, 0.050, 0.0030, 2, 3.0);
    let c = blend(o.a, o.b, 0.34 * smooth(0.60, 0.85, f) + 0.10 * o.n(0.03, 0.03, 3, 7.0));
    px((f - 0.5) * 0.0002, c, 0.86)
}

fn paper_stripe(o: &On) -> Px {
    let x = o.x.rem_euclid(0.10);
    let t = smooth(0.0496, 0.0504, x) - smooth(0.0996, 0.1004, x);
    let thin = 1.0 - smooth(0.0010, 0.0016, (x - 0.025).abs());
    let c = blend(o.a, o.b, (t + 0.55 * thin).min(1.0));
    let linen = (o.x / 0.0018 * PI).sin().abs() * (o.y / 0.0018 * PI).sin().abs();
    px(0.0002 * linen, mul(c, 0.96 + 0.05 * linen), 0.72)
}

fn paper_damask(o: &On) -> Px {
    // A large leaf, mirrored, every other row between the others.
    let (w, h) = (0.30, 0.45);
    let row = (o.y / h).floor();
    let x = (o.x + if row.rem_euclid(2.0) == 1.0 { w / 2.0 } else { 0.0 }).rem_euclid(w) - w / 2.0;
    let y = o.y - row * h - h / 2.0;
    let (u, t) = (x.abs() / (w / 2.0), y / (h / 2.0));
    let lens = (1.0 - t * t).max(0.0);
    let outer = lens * 0.92 * (0.80 + 0.20 * (t * 11.0).cos().abs());
    let ring = |r: f64, s: f64| 1.0 - smooth(s * 0.6, s, (u - r).abs());
    let vein = ring(0.0, 0.05) * smooth(0.0, 0.1, lens - 0.12);
    let ribs = 1.0
        - smooth(
            0.10,
            0.22,
            ((t - u * 0.85) * 7.0)
                .rem_euclid(1.0)
                .min(1.0 - ((t - u * 0.85) * 7.0).rem_euclid(1.0)),
        );
    let body = smooth(0.0, 0.03, outer - u) * smooth(0.0, 0.02, lens - 0.02);
    let core = smooth(0.0, 0.03, lens * 0.42 - u);
    let on = (body * (1.0 - 0.9 * ribs * (1.0 - core)) * (1.0 - core)
        + core * (1.0 - ring(lens * 0.26, 0.05)))
    .max(vein);
    let corner = {
        let (cx, cy) = (1.0 - u, 1.0 - t.abs());
        let r = (cx * cx + (cy * 1.5).powi(2)).sqrt();
        let a = (cy * 1.5).atan2(cx);
        smooth(0.0, 0.03, 0.34 + 0.10 * (a * 6.0).cos() - r) * smooth(0.0, 0.03, r - 0.10)
    };
    let on = on.max(corner).clamp(0.0, 1.0);
    let silk = 0.5 + 0.5 * (o.y / 0.0014 * PI).sin();
    px(0.00025 * on, mul(blend(o.a, o.b, on), 0.96 + 0.06 * silk), mix(0.62, 0.36, on))
}

fn paper_small(o: &On) -> Px {
    // Small sprigs strewn evenly.
    let w = 0.10;
    let row = (o.y / w).floor();
    let sx = o.x + if row.rem_euclid(2.0) == 1.0 { w / 2.0 } else { 0.0 };
    let k = (sx / w).floor();
    let (x, y) = (sx / w - k - 0.5, o.y / w - row - 0.5);
    let r = (x * x + y * y).sqrt();
    let a = y.atan2(x);
    let bloom = smooth(0.0, 0.02, 0.13 + 0.05 * (a * 5.0).cos() - r);
    let heart = smooth(0.0, 0.015, 0.045 - r);
    let stalk = (1.0 - smooth(0.008, 0.018, (x - 0.25 * (y + 0.1).powi(2)).abs()))
        * smooth(0.0, 0.02, -y - 0.1)
        * smooth(0.0, 0.02, y + 0.42);
    let leaf = {
        let (lx, ly) = (x.abs() - 0.10, y + 0.28 + 0.4 * (x.abs() - 0.10));
        smooth(0.0, 0.02, 0.085 - (lx * lx + (ly * 2.4).powi(2)).sqrt())
    };
    let c = blend(o.a, o.b, stalk.max(leaf) * 0.9);
    let c = blend(c, warm(blend(o.b, [0.62, 0.20, 0.17], 0.8), 0.0), bloom);
    let c = blend(c, [0.72, 0.52, 0.14], heart);
    px(0.0, c, 0.74)
}

fn ceiling_tile(o: &On) -> Px {
    let d = from(o.x, 0.60).min(from(o.y, 0.60));
    let rail = 1.0 - smooth(0.0115, 0.0125, d);
    let hole = o.bits(0.010, 0.60, [0.0010, 0.0026], 3.0).0.max(0.0);
    let worm = smooth(0.66, 0.72, o.n(0.020, 0.012, 3, 7.0));
    let c = mul(o.a, 1.0 - 0.45 * smooth(0.0, 0.3, hole) - 0.22 * worm);
    let edge = smooth(0.0120, 0.0180, d);
    px(
        mix(-0.004 - 0.0015 * worm - 0.002 * hole, 0.004, rail),
        mul(blend(c, o.a, rail), 0.70 + 0.30 * edge.max(rail)),
        mix(0.92, 0.45, rail),
    )
}

fn ceiling_tin(o: &On) -> Px {
    // Pressed tin: a frame, a ring, a flower in each square.
    let w = 0.60;
    let (x, y) = (o.x.rem_euclid(w) / w * 2.0 - 1.0, o.y.rem_euclid(w) / w * 2.0 - 1.0);
    let m = x.abs().max(y.abs());
    let r = (x * x + y * y).sqrt();
    let a = y.atan2(x);
    let line = |d: f64, s: f64| (1.0 - (d / s).abs()).max(0.0);
    let h = 0.012 * line(m - 0.94, 0.05).sqrt()
        + 0.008 * line(m - 0.80, 0.04).sqrt()
        + 0.009 * line(r - 0.62, 0.05).sqrt()
        + 0.014 * smooth(0.0, 0.14, 0.40 + 0.09 * (a * 8.0).cos() - r)
        + 0.008 * smooth(0.0, 0.08, 0.12 - r)
        + 0.006 * line(((x.abs() - 0.72).powi(2) + (y.abs() - 0.72).powi(2)).sqrt() - 0.0, 0.10);
    px(h, mul(o.a, 0.94 + 0.10 * o.n(0.2, 0.2, 3, 3.0)), 0.44)
}

fn carpet_loop(o: &On) -> Px {
    let (d, id, _) = o.stones(0.0048, 0.0048, 0.6, 3.0);
    let round = (d / 0.0020).clamp(0.0, 1.0);
    let c = if id > 0.72 { blend(o.a, o.b, 0.6) } else { mul(o.a, 0.85 + 0.3 * id) };
    px(0.0024 * round, mul(c, 0.45 + 0.55 * round), 0.97)
}

fn carpet_square(o: &On) -> Px {
    let mut p = carpet_loop(o);
    let k = [(o.x / 0.5).floor(), (o.y / 0.5).floor()];
    let line = from(
        o.x * if (k[0] + k[1]).rem_euclid(2.0) == 1.0 { 1.0 } else { 0.0 }
            + o.y * if (k[0] + k[1]).rem_euclid(2.0) == 1.0 { 0.0 } else { 1.0 },
        0.0625,
    );
    p.c = mul(p.c, 0.88 + 0.16 * smooth(0.010, 0.014, line));
    let gap = smooth(0.0, 0.0012, from(o.x, 0.5).min(from(o.y, 0.5)));
    p.c = mul(p.c, 0.6 + 0.4 * gap);
    p
}

/// Threads over and under each other: sacks, tents, flags. `deep` is how
/// coarse it looks.
fn weave(o: &On, wide: f64, deep: f64) -> Px {
    // Threads run a little uneven, thicker here and there.
    let (x, y) =
        (o.x + 0.0007 * (o.w(0.05, 2, 3.0) - 0.5), o.y + 0.0007 * (o.w(0.05, 2, 5.0) - 0.5));
    let all = (o.wide / wide).round();
    let (u, v) = (x / wide, y / wide);
    let (iu, iv) = (u.floor(), v.floor());
    let (hu, hv) = ((PI * (u - iu)).sin(), (PI * (v - iv)).sin());
    let own = |i: f64, k: f64| hash(i.rem_euclid(all), 0.0, 40.0 + k);
    let up = (iu + iv).rem_euclid(2.0) < 0.5;
    let (across, along, tint) = if up { (hu, hv, own(iu, 0.0)) } else { (hv, hu, own(iv, 9.0)) };
    let top = across.powf(0.6) * (0.55 + 0.45 * along);
    let worn = smooth(0.52, 0.80, o.w(0.16, 3, 7.0));
    let c = blend(mul(o.a, 1.0 + deep * 0.55 * (tint - 0.5)), o.b, 0.42 * worn);
    px(wide * 0.28 * top, mul(c, 1.0 - deep * 0.62 * (1.0 - top)), 0.95)
}

/// Steel that nobody has painted for years: brown crust, fresh orange where
/// it came off, dark scale, runs of water.
fn rust(o: &On) -> Px {
    let q = o.wild(0.16, 0.030, 51.0);
    let (big, mid) = (o.w(0.55, 5, 1.0), q.w(0.110, 6, 2.0));
    let (small, grain) = (q.w(0.026, 4, 3.0), o.g(0.0034, 5.0));
    // Which of the browns: everything flows into everything.
    let t = 0.42 * big + 0.36 * mid + 0.22 * small;
    let fresh = smooth(0.47, 0.66, t) * (0.55 + 0.45 * smooth(0.35, 0.65, small));
    let dark = smooth(0.53, 0.69, 0.62 * o.w(0.30, 5, 9.0) + 0.38 * q.w(0.05, 4, 11.0));
    let run = smooth(0.52, 0.80, o.at(o.x, o.y, 0.011, 0.55, 3, 4.0));
    let pit =
        smooth(0.0, 0.7, q.bits(0.019, 0.55, [0.0012, 0.0046], 41.0).0) * smooth(0.40, 0.60, mid);
    let mut c = mul(o.a, 0.66 + 0.40 * big + 0.30 * (small - 0.5));
    c = blend(c, o.b, 0.50 * fresh + 0.14 * run);
    c = blend(c, mul(o.a, 0.36), 0.66 * dark * (1.0 - 0.5 * fresh));
    c = mul(c, (0.80 + 0.40 * grain) * (1.0 - 0.45 * pit));
    let h = 0.0020 * (mid - 0.5) + 0.0016 * (small - 0.5) + 0.0006 * (grain - 0.5);
    px(h + 0.0005 * dark - 0.0011 * pit, c, 0.90 + 0.06 * small)
}

fn awning(o: &On) -> Px {
    let mut p = weave(o, 0.0020, 0.30);
    let t = o.x.rem_euclid(0.20);
    let k =
        smooth(0.0994, 0.1006, t) - smooth(0.1994, 0.2006, t) + 1.0 - smooth(-0.0006, 0.0006, t);
    let own = |c: C| mul(c, 0.94 + 0.10 * o.w(0.10, 3, 5.0));
    let was = (p.c[0] / o.a[0].max(1e-4)).clamp(0.5, 1.2);
    p.c = mul(blend(own(o.a), own(o.b), k.clamp(0.0, 1.0)), 0.55 + 0.45 * was);
    p
}

fn rug(o: &On) -> Px {
    // A carpet of knots: diamonds in rows, a small ground between.
    let q = 0.0050;
    let (x, y) = ((o.x / q).floor() * q + q / 2.0, (o.y / q).floor() * q + q / 2.0);
    let (w, h) = (0.40, 0.40);
    let (u, t) = ((x.rem_euclid(w) / w * 2.0 - 1.0).abs(), (y.rem_euclid(h) / h * 2.0 - 1.0).abs());
    let d = u + t;
    let teeth = (((u - t) * 9.0).rem_euclid(1.0) - 0.5).abs();
    let ring = |r: f64, s: f64| (d - r).abs() < s;
    let dark = [0.018, 0.022, 0.050];
    let c = if ring(0.92, 0.035) || ring(0.36, 0.03) {
        dark
    } else if d > 0.955 {
        if (u - 1.0).abs() + (t - 0.0).abs() < 0.10 || u + (t - 1.0).abs() < 0.10 {
            o.b
        } else {
            mul(o.a, 0.55)
        }
    } else if d > 0.62 {
        if d > 0.74 + 0.10 * teeth * 2.0 { o.b } else { o.a }
    } else if d > 0.39 {
        mul(o.a, 1.5)
    } else if d > 0.16 {
        o.b
    } else {
        o.a
    };
    let knot = ((o.x / q).fract() - 0.5).abs().max(((o.y / q).fract() - 0.5).abs());
    let own = hash((x / q).floor(), (y / q).floor(), 5.0);
    px(0.0012 * (1.0 - knot * 1.6), mul(c, (0.80 + 0.30 * own) * (1.05 - 0.5 * knot)), 0.96)
}

// ---- metal and more ----

fn corrugate(o: &On, step: f64, high: f64) -> Px {
    // Folded sheet: flat, slope, flat, slope.
    let d = from(o.x, step) / (step / 2.0);
    let on = smooth(0.38, 0.62, d);
    let lap = 1.0 - smooth(0.0008, 0.0020, from(o.x - 0.02, 1.0));
    let fine = o.n(0.10, 0.4, 3, 3.0);
    let row = from(o.y, 1.0);
    let c = mul(o.a, (0.80 + 0.20 * on) * (0.94 + 0.12 * fine) * (1.0 - 0.45 * lap));
    let screw = {
        let (x, y) = (from(o.x - step / 2.0, step), row);
        1.0 - smooth(0.006, 0.0075, (x * x + y * y).sqrt())
    };
    Px {
        h: high * on + 0.004 * screw,
        c: mul(c, 1.0 - 0.25 * screw),
        r: 0.44 + 0.12 * fine,
        m: 0.0,
        to: [0.0; 2],
    }
}

fn cassette(o: &On) -> Px {
    // Panels of a new front, with dark joints.
    let d = from(o.x, 1.20).min(from(o.y, 0.60));
    let on = smooth(0.006, 0.009, d);
    let own = hash((o.x / 1.20).floor(), (o.y / 0.60).floor(), 3.0);
    let c = mul(o.a, 0.95 + 0.08 * own);
    let bow = (o.n(1.2, 0.6, 2, 5.0) - 0.5) * 0.002;
    Px {
        h: 0.014 * on + bow,
        c: blend(mul(o.b, 0.4), c, on),
        r: mix(0.9, 0.36 + 0.05 * own, on),
        m: 0.0,
        to: [0.0; 2],
    }
}

fn hull_hex(o: &On) -> Px {
    let (d, id, _) = hexes(o, 0.60);
    let on = smooth(0.006, 0.012, d);
    let ring = 1.0 - smooth(0.004, 0.007, (d - 0.060).abs());
    let c = blend(o.b, mul(o.a, 0.86 + 0.24 * id), on);
    Px {
        h: 0.012 * on - 0.003 * ring + (id - 0.5) * 0.004,
        c: mul(c, 1.0 - 0.20 * ring),
        r: 0.38 + 0.18 * id,
        m: 0.0,
        to: [0.0; 2],
    }
}

fn hull_plate(o: &On) -> Px {
    let u = random_bond(o, 1.3, 0.80, [0.7, 0.5], 9.0);
    let d = u.edge(0.0);
    let on = smooth(0.003, 0.007, d);
    let inner = (d - 0.050).abs();
    let line = if u.r(5.0) > 0.5 { 1.0 - smooth(0.0015, 0.0030, inner) } else { 0.0 };
    let c = if u.r(3.0) > 0.86 { o.b } else { mul(o.a, 0.86 + 0.24 * u.r(1.0)) };
    let dot = {
        let (x, y) = (from(o.x, 0.12), (d - 0.022).abs());
        1.0 - smooth(0.0045, 0.0060, (x * x + y * y).sqrt())
    };
    Px {
        h: 0.006 * on - 0.0025 * line + 0.0015 * dot + (u.r(2.0) - 0.5) * 0.004,
        c: mul(c, (0.40 + 0.60 * on) * (1.0 - 0.3 * line)),
        r: 0.40 + 0.20 * u.r(4.0),
        m: 0.0,
        to: [0.0; 2],
    }
}

fn ice(o: &On) -> Px {
    let u = bond(o, &[0.60], 0.30, 0.30);
    let on = smooth(0.0, 0.012, u.edge(0.008));
    let (big, crack) = (o.n(0.20, 0.20, 4, 3.0), {
        let n = o.n(0.30, 0.30, 4, 7.0) - 0.5;
        (1.0 - (n.abs() / 0.006).min(1.0)).powi(2)
    });
    let c = blend(o.b, o.a, 0.35 + 0.65 * big);
    let c = blend(c, [0.92, 0.96, 0.98], 0.6 * crack + 0.5 * (1.0 - on));
    px(on * 0.010 + (big - 0.5) * 0.010, c, 0.10 + 0.5 * (1.0 - on) + 0.3 * crack)
}

fn icing(o: &On) -> Px {
    let n = o.n(0.18, 0.12, 3, 3.0);
    let c = blend(o.a, o.b, 0.4 * (1.0 - n));
    px((n - 0.5) * 0.020, c, 0.34)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_a_skin_and_none_is_secret() {
        for name in NAMES {
            assert!(kind(name).is_some(), "{name}");
            // Nor is it the name of a relief that lies on a paint.
            assert!(crate::maps::skin(name).is_none(), "{name} means two things");
        }
        assert!(make("cheese", [0.5; 3], None, 64).err().unwrap().contains("brick_old"));
    }

    #[test]
    fn they_repeat_without_a_seam() {
        for name in NAMES {
            let k = kind(name).unwrap();
            let at = |x: f64, y: f64| {
                (k.draw)(&On { x, y, wide: k.wide, a: [0.4, 0.3, 0.2], b: [0.2, 0.2, 0.3] })
            };
            // What lies a tile further is the same place, a hair off or not.
            let (mut worst, e) = (0.0f64, 1e-6);
            for i in 0..97 {
                let t = (f64::from(i) + 0.37) / 97.0 * k.wide;
                for (p, q) in [(at(e, t), at(k.wide - e, t)), (at(t, e), at(t, k.wide - e))] {
                    worst = worst.max((p.h - q.h).abs() / 0.03);
                    worst = worst.max((0..3).map(|c| (p.c[c] - q.c[c]).abs()).fold(0.0, f64::max));
                }
            }
            // Where a new board begins at the edge there is a step, as there
            // is at every other board; a seam would show everywhere.
            assert!(worst < 1.6, "{name}: {worst}");
            assert!(worst.is_finite(), "{name}");
        }
    }
}
