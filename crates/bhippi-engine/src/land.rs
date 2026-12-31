//! A world of many pieces from one file (engine plan G3.54): the ground with
//! its heights and what covers it, water, the pieces that stand on it and
//! those that move along their ways. The file is the one the library's page
//! reads, described in docs/vehicles/CONTRACT.md, "World": plain JSON, or that
//! in a call, `window.worldData({ … });`.
//!
//! This is what it says, without a picture: the renderer draws it, the physics
//! stand on it, and what moves goes by it.

pub mod close;
pub mod going;
pub mod solid;
pub(crate) mod surfaces;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::render::math::{self, M4, V3};
use crate::world::SceneComponent;

/// A whole world of pieces from a file of the project. Where the entity
/// stands does not matter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Landscape {
    /// The world's file, `world/town.json`.
    pub file: String,
    /// The folder with a model for each piece, `<id>.glb`.
    pub pieces: String,
    /// Seconds what moves has been on its way.
    pub time: f32,
}

impl Default for Landscape {
    fn default() -> Self {
        Self { file: String::new(), pieces: "assets/pieces".into(), time: 0.0 }
    }
}

impl SceneComponent for Landscape {
    fn check(&self) -> Result<(), String> {
        let inside = |p: &str| !p.contains("..") && !p.starts_with(['/', '\\']) && !p.contains(':');
        if self.file.is_empty() || !inside(&self.file) || !inside(&self.pieces) {
            return Err("landscape.file is a world's file in the project, such as \
                        world/town.json, and landscape.pieces the folder with its models."
                .into());
        }
        if !self.time.is_finite() {
            return Err("landscape.time is a number of seconds.".into());
        }
        Ok(())
    }
}

/// How long until missing pieces are looked for again.
const LOOKS_AGAIN: Duration = Duration::from_secs(2);

/// Which pieces of a world have a model. The others may be made while the
/// game runs: they are looked for every other second, and come in by
/// themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// Goes up when some have come.
    pub turn: u64,
    /// How many kinds of pieces the world has.
    pub all: usize,
    /// Those without a model.
    pub missing: Vec<String>,
    /// How many of those somebody is making now (`MAKING`).
    pub making: usize,
}

impl Made {
    pub fn has(&self, id: &str) -> bool {
        !self.missing.iter().any(|m| m == id)
    }
}

/// Who makes models for a running game notes in this file, in the folder of a
/// world's pieces, how many are still to come.
pub const MAKING: &str = ".making";
/// Then the game notes in this one which pieces have no model yet, and how many
/// metres off the nearest of each stands: a line for each, the ones first that
/// would show the most.
pub const WANTED: &str = ".wanted";

/// What covers the ground, in the order of their numbers there.
pub const KINDS: [&str; 12] = [
    "none", "lawn", "meadow", "field", "forest", "earth", "sand", "rock", "gravel", "paving",
    "concrete", "asphalt",
];

/// A world's file, read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Land {
    pub name: String,
    pub ground: Ground,
    /// The height of the water, everywhere the ground lies lower.
    pub water: Option<f32>,
    pub sets: Vec<Set>,
    pub moving: Vec<Way>,
    pub views: Vec<View>,
}

/// One piece of the library, wherever it stands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Set {
    pub id: String,
    pub at: Vec<Seat>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    pub at: V3,
    /// Degrees about y; 0 looks south (+z), 90 east (+x).
    pub yaw: f32,
    pub scale: f32,
    /// sRGB, for what it is painted with.
    pub paint: Option<[f32; 3]>,
}

impl Seat {
    pub fn matrix(&self) -> M4 {
        placed(self.at, self.yaw, self.scale)
    }
}

/// Something that goes along a way through points, its corners rounded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Way {
    pub id: String,
    /// Metres a second, and where on the way it is at first.
    pub speed: f32,
    pub start: f32,
    pub closed: bool,
    /// Its paint in place of the model's own (sRGB).
    pub paint: Option<[f32; 3]>,
    /// Every metre or so: the place, and how far that is from the first.
    points: Vec<(V3, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub name: String,
    pub at: V3,
    pub to: V3,
    /// The hour of the day, 0 to 24.
    pub hour: f32,
    pub rain: bool,
    /// Degrees from top to bottom.
    pub lens: f32,
}

/// Heights from north-west to south-east, and what covers them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ground {
    /// Across (x) and deep (z), its middle at 0.
    pub size: [f32; 2],
    /// Metres between two heights.
    pub step: f32,
    /// Heights in a row, and rows.
    pub count: [usize; 2],
    pub heights: Vec<f32>,
    /// Metres of a cell of `cover`, and how many there are.
    pub cell: f32,
    pub cells: [usize; 2],
    /// For the middle of each cell: the kind below, the one on it, and how
    /// much of the cell that has (it falls from 255 to 0 over two cells, so
    /// that the edge is known better than to a cell).
    pub cover: Vec<[u8; 4]>,
}

/// Something that goes along a [`Way`] of the world's file; the simulation
/// makes one for each when it begins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rides {
    /// Which way of [`Land::moving`].
    pub way: usize,
    pub kind: going::Going,
    /// How far along it, metres, and how fast now.
    pub metres: f32,
    pub speed: f32,
    /// Seconds it has been waiting for its way to be free.
    pub waits: f32,
    /// Its middle, and how far it reaches from there; none until it is known.
    pub size: Option<[V3; 2]>,
}

/// How high a place is over what lies below it: the ground, or water.
pub(crate) fn height_over(land: &Land, at: V3) -> f32 {
    let ground = land.ground.height(at[0], at[2]);
    at[1] - land.water.map_or(ground, |w| ground.max(w))
}

/// A matrix from a place, degrees about y and a scale.
pub fn placed(at: V3, yaw: f32, scale: f32) -> M4 {
    let (s, c) = yaw.to_radians().sin_cos();
    [
        [c * scale, 0.0, -s * scale, 0.0],
        [0.0, scale, 0.0, 0.0],
        [s * scale, 0.0, c * scale, 0.0],
        [at[0], at[1], at[2], 1.0],
    ]
}

impl Ground {
    /// Which heights lie around a place, and how far on from the first.
    fn square(&self, x: f32, z: f32) -> Option<(usize, [f32; 2])> {
        if self.heights.is_empty() {
            return None;
        }
        let on = |v: f32, size: f32, n: usize| {
            let v = ((v + size * 0.5) / self.step).clamp(0.0, (n - 1) as f32);
            let i = (v as usize).min(n - 2);
            (i, v - i as f32)
        };
        let (i, u) = on(x, self.size[0], self.count[0]);
        let (k, v) = on(z, self.size[1], self.count[1]);
        Some((k * self.count[0] + i, [u, v]))
    }

    /// How high it is there, on the two triangles of the square.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let Some((i, [u, v])) = self.square(x, z) else { return 0.0 };
        let row = self.count[0];
        let [a, b, c, d] = [i, i + 1, i + row, i + row + 1].map(|i| self.heights[i]);
        // Cut from the north-west corner to the south-east one.
        if u > v { a + (b - a) * u + (d - b) * v } else { a + (c - a) * v + (d - c) * u }
    }

    /// The number in [`KINDS`] of what covers it there.
    pub fn kind(&self, x: f32, z: f32) -> u8 {
        let on = |v: f32, size: f32, n: usize| {
            (((v + size * 0.5) / self.cell).max(0.0) as usize).min(n.saturating_sub(1))
        };
        let at =
            on(z, self.size[1], self.cells[1]) * self.cells[0] + on(x, self.size[0], self.cells[0]);
        self.cover.get(at).map_or(
            0,
            |[under, over, much, _]| {
                if *much >= 128 { *over } else { *under }
            },
        )
    }

    /// Lays a shape over what is there. `inside` says how many metres a place
    /// is inside it.
    fn cover(&mut self, kind: u8, [x0, z0, x1, z1]: [f32; 4], inside: &dyn Fn(f32, f32) -> f32) {
        let cell = self.cell;
        let half = self.size.map(|s| s * 0.5);
        let first = |v: f32, half: f32| (((v + half) / cell - 1.5).max(0.0)) as usize;
        let last =
            |v: f32, half: f32, n: usize| (((v + half) / cell + 1.5).max(0.0) as usize).min(n);
        for k in first(z0, half[1])..last(z1, half[1], self.cells[1]) {
            for i in first(x0, half[0])..last(x1, half[0], self.cells[0]) {
                let x = (i as f32 + 0.5) * cell - half[0];
                let z = (k as f32 + 0.5) * cell - half[1];
                let much = (0.5 + inside(x, z) / (2.0 * cell)).clamp(0.0, 1.0);
                if much <= 0.0 {
                    continue;
                }
                let c = &mut self.cover[k * self.cells[0] + i];
                let was = if c[2] >= 128 { c[1] } else { c[0] };
                *c = if much >= 1.0 {
                    [kind, kind, 255, 0]
                } else {
                    [was, kind, (much * 255.0).round() as u8, 0]
                };
            }
        }
    }
}

/// How far a place is from a line between two others.
fn from_line(x: f32, z: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let long = dx * dx + dz * dz;
    let t = if long > 0.0 { ((x - a[0]) * dx + (z - a[1]) * dz) / long } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    (x - a[0] - dx * t).hypot(z - a[1] - dz * t)
}

fn box_of(points: &[[f32; 2]], more: f32) -> [f32; 4] {
    points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
        [b[0].min(p[0] - more), b[1].min(p[1] - more), b[2].max(p[0] + more), b[3].max(p[1] + more)]
    })
}

impl Way {
    pub fn length(&self) -> f32 {
        self.points.last().map_or(0.0, |p| p.1)
    }

    /// Its place after so many metres, and which way it goes there. At the
    /// end of one that is not closed it begins again.
    pub fn at(&self, metres: f32) -> (V3, V3) {
        let long = self.length();
        let (Some(first), true) = (self.points.first(), long > 0.0) else {
            return (self.points.first().map_or([0.0; 3], |p| p.0), [0.0, 0.0, 1.0]);
        };
        let far = metres.rem_euclid(long);
        let i = self.points.partition_point(|p| p.1 <= far).clamp(1, self.points.len() - 1);
        let ((a, s0), (b, s1)) = (self.points[i - 1], self.points[i]);
        let along = math::sub(b, a);
        let t = if s1 > s0 { (far - s0) / (s1 - s0) } else { 0.0 };
        let ahead = if math::dot(along, along) > 0.0 { along } else { math::sub(b, first.0) };
        (math::add(a, math::scale(along, t)), math::normalize(ahead))
    }

    /// How something stands on it that touches it `half` before and `half`
    /// behind its middle, as a car does with its wheels.
    pub fn held(&self, metres: f32, half: f32) -> M4 {
        let long = self.length();
        let far = metres.rem_euclid(long.max(1e-3));
        if half <= 0.0 || (!self.closed && (far < half || far + half > long)) {
            return self.matrix(metres);
        }
        let (a, b) = (self.at(metres + half).0, self.at(metres - half).0);
        self.looking(math::scale(math::add(a, b), 0.5), math::normalize(math::sub(a, b)))
    }

    /// How much it turns there, in radians a metre; to the left is +.
    pub fn bend(&self, metres: f32) -> f32 {
        let reach = (self.speed * 0.4).clamp(1.5, 25.0);
        let long = self.length();
        if !self.closed
            && (metres.rem_euclid(long.max(1e-3)) - long * 0.5).abs() > long * 0.5 - reach
        {
            return 0.0;
        }
        let (a, b) = (self.at(metres - reach).1, self.at(metres + reach).1);
        (a[2] * b[0] - a[0] * b[2]).atan2(a[0] * b[0] + a[2] * b[2]) / (2.0 * reach)
    }

    /// A way through some places.
    #[cfg(test)]
    pub(crate) fn of_points(points: &[V3]) -> Self {
        Self { speed: 20.0, points: Way::through(points, false), ..Self::default() }
    }

    /// How it stands after so many metres: it looks the way it goes.
    pub fn matrix(&self, metres: f32) -> M4 {
        let (at, on) = self.at(metres);
        self.looking(at, on)
    }

    fn looking(&self, at: V3, on: V3) -> M4 {
        let side = math::normalize(math::cross([0.0, 1.0, 0.0], on));
        let up = math::cross(on, side);
        let row = |v: V3| [v[0], v[1], v[2], 0.0];
        [row(side), row(up), row(on), [at[0], at[1], at[2], 1.0]]
    }

    /// Goes through the points with its corners rounded, a place each metre.
    fn through(points: &[V3], closed: bool) -> Vec<(V3, f32)> {
        let n = points.len();
        if n < 2 {
            return points.iter().map(|p| (*p, 0.0)).collect();
        }
        let mut line: Vec<V3> = Vec::new();
        for i in 0..n {
            let (p, ends) = (points[i], !closed && (i == 0 || i == n - 1));
            let (before, after) = (points[(i + n - 1) % n], points[(i + 1) % n]);
            let (back, on) = (math::sub(before, p), math::sub(after, p));
            let [long_back, long_on] = [back, on].map(|v| math::dot(v, v).sqrt());
            let (u, w) = (math::normalize(back), math::normalize(on));
            // A straight one needs no curve.
            if ends || long_back < 0.01 || long_on < 0.01 || math::dot(u, w) < -0.9998 {
                line.push(p);
                continue;
            }
            let cut = (long_back.min(long_on) * 0.45).min(9.0);
            let (a, b) = (math::add(p, math::scale(u, cut)), math::add(p, math::scale(w, cut)));
            let steps = (cut * 1.5).ceil().clamp(4.0, 24.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let mix = |k: usize| {
                    let (x, y) = (a[k] + (p[k] - a[k]) * t, p[k] + (b[k] - p[k]) * t);
                    x + (y - x) * t
                };
                line.push([mix(0), mix(1), mix(2)]);
            }
        }
        if closed {
            line.push(line[0]);
        }
        let mut out = vec![(line[0], 0.0)];
        for p in &line[1..] {
            let (last, far) = out[out.len() - 1];
            let d = math::sub(*p, last);
            let long = math::dot(d, d).sqrt();
            if long < 1e-4 {
                continue;
            }
            let parts = long.ceil().min(4000.0) as usize;
            for k in 1..=parts {
                let t = k as f32 / parts as f32;
                out.push((math::add(last, math::scale(d, t)), far + long * t));
            }
        }
        out
    }
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|v| v as f32).filter(|v| v.is_finite())
}

fn numbers<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let all = v.as_array().filter(|a| a.len() >= N)?;
    let mut out = [0.0; N];
    for (o, v) in out.iter_mut().zip(all) {
        *o = number(v)?;
    }
    Some(out)
}

fn colour(v: &Value) -> Option<[f32; 3]> {
    let hex = v.as_str()?.strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([16, 8, 0].map(|s| (n >> s & 255) as f32 / 255.0))
}

impl Land {
    /// Reads a world's file. What is wrong with it is said in words.
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim().trim_start_matches('\u{feff}');
        let plain = if text.starts_with('{') {
            text
        } else {
            let (from, to) = (text.find('{'), text.rfind('}'));
            from.zip(to).map(|(a, b)| &text[a..=b]).ok_or("there is no world in it")?
        };
        let all: Value = serde_json::from_str(plain).map_err(|e| e.to_string())?;
        let size: [f32; 2] = numbers(&all["size"])
            .filter(|s: &[f32; 2]| s.iter().all(|v| (1.0..=40_000.0).contains(v)))
            .ok_or("`size` is two numbers of metres, such as [800, 800]")?;
        let ground = read_ground(&all["ground"], size)?;
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let on_ground = |at: &Value, more: f32| -> Option<V3> {
            let a = at.as_array()?;
            match a.len() {
                2 => {
                    let [x, z] = numbers(at)?;
                    Some([x, ground.height(x, z) + more, z])
                }
                _ => {
                    let (x, z) = (number(a.first()?)?, number(a.get(2)?)?);
                    let y = number(&a[1])
                        .or_else(|| a[1].is_null().then(|| ground.height(x, z) + more))?;
                    Some([x, y, z])
                }
            }
        };
        let mut sets = Vec::new();
        for (i, set) in list(&all["sets"]).iter().enumerate() {
            let id = set["id"].as_str().ok_or(format!("set {i} has no `id`"))?;
            let mut at = Vec::new();
            for (k, seat) in list(&set["at"]).iter().enumerate() {
                let place = on_ground(seat, 0.0).ok_or(format!(
                    "`{id}`, place {k}: it is [x, y or null, z, yaw, scale, colour]"
                ))?;
                at.push(Seat {
                    at: place,
                    yaw: number(&seat[3]).unwrap_or(0.0),
                    scale: number(&seat[4]).filter(|s| *s > 0.0).unwrap_or(1.0),
                    paint: colour(&seat[5]),
                });
            }
            sets.push(Set { id: id.into(), at });
        }
        let mut moving = Vec::new();
        for (i, way) in list(&all["moving"]).iter().enumerate() {
            let id = way["id"].as_str().ok_or(format!("way {i} has no `id`"))?;
            let points: Option<Vec<V3>> =
                list(&way["p"]).iter().map(|p| on_ground(p, 0.0)).collect();
            let points = points
                .filter(|p| p.len() > 1)
                .ok_or(format!("the way of `{id}` goes through two points or more, [x, y, z]"))?;
            let closed = way["loop"].as_bool().unwrap_or(false);
            // Places without a height go up and down with the ground.
            let low = list(&way["p"]).iter().any(|p| p[1].is_null() || list(p).len() == 2);
            let low = low || way["on"] == "ground";
            let mut points = Way::through(&points, closed);
            for (p, _) in points.iter_mut().filter(|_| low) {
                p[1] = ground.height(p[0], p[2]);
            }
            moving.push(Way {
                id: id.into(),
                speed: number(&way["speed"]).unwrap_or(8.0),
                start: number(&way["start"]).unwrap_or(0.0),
                closed,
                paint: colour(&way["color"]).or_else(|| colour(&way["colour"])),
                points,
            });
        }
        let mut views = Vec::new();
        for (i, view) in list(&all["views"]).iter().enumerate() {
            let place = |name: &str| {
                on_ground(&view[name], 1.7).ok_or(format!("view {i}: `{name}` is [x, y, z]"))
            };
            views.push(View {
                name: view["n"].as_str().unwrap_or("View").into(),
                at: place("at")?,
                to: place("to")?,
                hour: number(&view["time"]).unwrap_or(12.0),
                rain: view["rain"].as_bool().unwrap_or(false),
                lens: number(&view["lens"]).unwrap_or(55.0).clamp(5.0, 120.0),
            });
        }
        let name = all["name"].as_str().unwrap_or("World").into();
        Ok(Self { name, water: number(&all["water"]), ground, sets, moving, views })
    }

    /// The world in a file of the project, read once until it changes.
    pub fn load(root: &Path, file: &str) -> Result<Arc<Self>, String> {
        type Known = HashMap<std::path::PathBuf, (Option<SystemTime>, Result<Arc<Land>, String>)>;
        static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
        let path = root.join(file);
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((when, land)) = known.get(&path)
            && *when == changed
        {
            return land.clone();
        }
        let land = std::fs::read_to_string(&path)
            .map_err(|e| format!("world {file}: {e}"))
            .and_then(|t| Self::read(&t).map_err(|e| format!("world {file}: {e}")))
            .map(Arc::new);
        known.insert(path, (changed, land.clone()));
        land
    }

    /// Which of its pieces are there already.
    pub fn made(&self, root: &Path, of: &Landscape) -> Arc<Made> {
        struct Known {
            key: (PathBuf, String, String),
            all: Vec<String>,
            looked: Instant,
            made: Arc<Made>,
        }
        static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let all = self.pieces();
        let folder = root.join(&of.pieces);
        let there = |id: &str| folder.join(format!("{id}.glb")).is_file();
        let making = |missing: &[String]| -> usize {
            let noted = || std::fs::read_to_string(folder.join(MAKING)).ok()?.trim().parse().ok();
            if missing.is_empty() { 0 } else { noted().unwrap_or(0) }
        };
        let its = |k: &&mut Known| {
            k.key.0 == root && k.key.1 == of.file && k.key.2 == of.pieces && k.all == all
        };
        if let Some(k) = known.iter_mut().find(its) {
            if !k.made.missing.is_empty() && k.looked.elapsed() > LOOKS_AGAIN {
                k.looked = Instant::now();
                let still = |id: &&String| !there(id);
                let missing: Vec<_> = k.made.missing.iter().filter(still).cloned().collect();
                let new = u64::from(missing.len() < k.made.missing.len());
                let making = making(&missing);
                if new > 0 || making != k.made.making {
                    let turn = k.made.turn + new;
                    k.made = Arc::new(Made { turn, all: all.len(), missing, making });
                }
            }
            return k.made.clone();
        }
        let missing: Vec<_> = all.iter().filter(|id| !there(id)).map(|s| s.to_string()).collect();
        let making = making(&missing);
        let made = Arc::new(Made { turn: 1, all: all.len(), missing, making });
        let key = (root.to_path_buf(), of.file.clone(), of.pieces.clone());
        known.retain(|k| k.key != key);
        let all = all.iter().map(|id| id.to_string()).collect();
        known.push(Known { key, all, looked: Instant::now(), made: made.clone() });
        made
    }

    /// These pieces with the metres to the nearest of each, the ones first that
    /// show the most from a place: the near ones, and those there are many of.
    pub fn nearest<'a>(&self, from: [f32; 3], of: &'a [String]) -> Vec<(&'a str, f32)> {
        let mut near: HashMap<&str, (f32, usize)> = HashMap::new();
        let mut put = |id, [x, _, z]: [f32; 3]| {
            let n = near.entry(id).or_insert((f32::MAX, 0));
            *n = (n.0.min((x - from[0]).hypot(z - from[2])), n.1 + 1);
        };
        for set in &self.sets {
            set.at.iter().for_each(|seat| put(set.id.as_str(), seat.at));
        }
        self.moving.iter().for_each(|way| put(way.id.as_str(), way.at(way.start).0));
        let its = |id: &str| near.get(id).copied().unwrap_or((f32::MAX, 1));
        let mut all: Vec<_> = of.iter().map(|id| (id.as_str(), its(id))).collect();
        let weight = |(d, n): (f32, usize)| d / (n as f32).sqrt();
        all.sort_by(|a, b| weight(a.1).total_cmp(&weight(b.1)));
        all.into_iter().map(|(id, (metres, _))| (id, metres)).collect()
    }

    /// Notes which pieces a game lacks from here (`WANTED`), every other
    /// second while somebody is there to make them.
    pub fn want(&self, root: &Path, of: &Landscape, from: [f32; 3]) {
        static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref().is_some_and(|(when, _)| when.elapsed() < LOOKS_AGAIN) {
            return;
        }
        let folder = root.join(&of.pieces);
        let mut text = String::new();
        if folder.join(MAKING).is_file() {
            for (id, metres) in self.nearest(from, &self.made(root, of).missing) {
                text += &format!("{id} {metres:.0}\n");
            }
            let note = folder.join(WANTED);
            let same = last.as_ref().is_some_and(|(_, before)| *before == text);
            if !(same && note.is_file()) {
                let _ = std::fs::write(note, &text);
            }
        }
        *last = Some((Instant::now(), text));
    }

    /// Every piece it needs from the library, once.
    pub fn pieces(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.sets.iter().map(|s| s.id.as_str()).collect();
        all.extend(self.moving.iter().map(|w| w.id.as_str()));
        all.sort_unstable();
        all.dedup();
        all
    }
}

fn read_ground(of: &Value, size: [f32; 2]) -> Result<Ground, String> {
    let step = number(&of["step"]).filter(|s| *s >= 0.1).unwrap_or(10.0);
    let count = size.map(|s| (s / step).round() as usize + 1);
    if count.iter().any(|n| *n < 2) || count[0] * count[1] > 4_000_000 {
        return Err("`ground.step` does not go with the size of the world".into());
    }
    let heights = match of["heights"].as_array() {
        None => vec![0.0; count[0] * count[1]],
        Some(all) => all.iter().map(number).collect::<Option<Vec<f32>>>().unwrap_or_default(),
    };
    if heights.len() != count[0] * count[1] {
        return Err(format!(
            "`ground.heights` has {} numbers, and {} rows of {} are {}",
            heights.len(),
            count[1],
            count[0],
            count[0] * count[1]
        ));
    }
    // No finer than some four thousand cells a side.
    let cell = number(&of["cell"]).unwrap_or(0.5).max(0.1).max(size[0].max(size[1]) / 4096.0);
    let cells = size.map(|s| (s / cell).ceil() as usize);
    let mut ground = Ground {
        size,
        step,
        count,
        heights,
        cell,
        cells,
        cover: vec![[1, 1, 255, 0]; cells[0] * cells[1]],
    };
    let half = size.map(|s| s * 0.5);
    for (i, shape) in of["paint"].as_array().into_iter().flatten().enumerate() {
        let wrong = |what: &str| format!("`ground.paint` {i}: {what}");
        let name = match shape["kind"].as_str() {
            Some("grass") => "lawn",
            Some(name) => name,
            None => return Err(wrong("it has no `kind`")),
        };
        let kind = KINDS.iter().position(|k| *k == name);
        let kind = kind
            .ok_or_else(|| wrong(&format!("no kind `{name}`; there are {}", KINDS.join(", "))))?
            as u8;
        let points =
            |v: &Value| -> Option<Vec<[f32; 2]>> { v.as_array()?.iter().map(numbers).collect() };
        if shape.get("rect").is_some() {
            let [x0, z0, x1, z1] =
                numbers(&shape["rect"]).ok_or_else(|| wrong("`rect` is [x0, z0, x1, z1]"))?;
            let (x0, x1, z0, z1) = (x0.min(x1), x0.max(x1), z0.min(z1), z0.max(z1));
            ground.cover(kind, [x0, z0, x1, z1], &|x, z| {
                (x - x0).min(x1 - x).min(z - z0).min(z1 - z)
            });
        } else if shape.get("circle").is_some() {
            let [x, z, r] =
                numbers(&shape["circle"]).ok_or_else(|| wrong("`circle` is [x, z, radius]"))?;
            ground.cover(kind, [x - r, z - r, x + r, z + r], &|a, b| r - (a - x).hypot(b - z));
        } else if shape.get("poly").is_some() {
            let p = points(&shape["poly"])
                .filter(|p| p.len() > 2)
                .ok_or_else(|| wrong("`poly` is three points or more, [x, z]"))?;
            ground.cover(kind, box_of(&p, 0.0), &|x, z| {
                let (mut far, mut within) = (f32::MAX, false);
                for k in 0..p.len() {
                    let (a, b) = (p[k], p[(k + 1) % p.len()]);
                    far = far.min(from_line(x, z, a, b));
                    if (a[1] > z) != (b[1] > z)
                        && x < (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]) + a[0]
                    {
                        within = !within;
                    }
                }
                if within { far } else { -far }
            });
        } else if shape.get("line").is_some() {
            let p = points(&shape["line"])
                .filter(|p| p.len() > 1)
                .ok_or_else(|| wrong("`line` is two points or more, [x, z]"))?;
            let wide = number(&shape["wide"]).unwrap_or(2.0) * 0.5;
            // The parts of a line are one: each cell asks those near it.
            let near = 16.0f32.max(wide * 2.0);
            let mut around: HashMap<[i32; 2], Vec<usize>> = HashMap::new();
            for k in 0..p.len() - 1 {
                let b = box_of(&[p[k], p[k + 1]], wide + ground.cell * 2.0);
                let on = |v: f32| (v / near).floor() as i32;
                for gz in on(b[1])..=on(b[3]) {
                    for gx in on(b[0])..=on(b[2]) {
                        around.entry([gx, gz]).or_default().push(k);
                    }
                }
            }
            for ([gx, gz], parts) in around {
                let (x0, z0) = (gx as f32 * near, gz as f32 * near);
                ground.cover(kind, [x0, z0, x0 + near, z0 + near], &|x, z| {
                    // Only its own cells: `cover` goes a little farther.
                    if x < x0 || x >= x0 + near || z < z0 || z >= z0 + near {
                        return f32::MIN;
                    }
                    let far = parts.iter().map(|k| from_line(x, z, p[*k], p[*k + 1]));
                    wide - far.fold(f32::MAX, f32::min)
                });
            }
        } else {
            ground.cover(kind, [-half[0], -half[1], half[0], half[1]], &|_, _| f32::MAX);
        }
    }
    Ok(ground)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_page_reads() {
        let text = r##"window.worldData({ "name": "Test town", "size": [40, 20], "water": -1.5,
          "ground": { "step": 10, "cell": 0.5,
            "heights": [0,0,0,0,0, 0,0,4,0,0, 0,0,0,0,0],
            "paint": [ {"kind": "grass"}, {"kind": "asphalt", "rect": [-20, -3, 20, 3]},
              {"kind": "sand", "circle": [10, 0, 2]}, {"kind": "none", "poly": [[-20,-10],[-10,-10],[-20,0]]},
              {"kind": "gravel", "line": [[0,-9],[0,9]], "wide": 2} ] },
          "sets": [ {"id": "test-house", "at": [[0, null, 5, 90], [5, 2.5, 0, 180, 1.05, "#ff0080"]]} ],
          "moving": [ {"id": "taxi", "p": [[-10, 0], [10, 0], [10, 8], [-10, 8]], "speed": 9, "loop": true, "start": 6} ],
          "views": [ {"n": "Here", "at": [-6, null, 1.9], "to": [4, 4.6, -1], "time": 8.2} ] });"##;
        let land = Land::read(text).unwrap();
        assert_eq!(land.pieces(), ["taxi", "test-house"]);
        let g = &land.ground;
        assert_eq!((g.height(0.0, 0.0), g.height(5.0, 0.0), g.height(0.0, 5.0)), (4.0, 2.0, 2.0));
        // The cut goes from north-west to south-east.
        assert_eq!((g.height(5.0, 5.0), g.height(-5.0, 5.0)), (2.0, 0.0));
        assert_eq!(g.height(-5.0, -5.0), 2.0);
        let kind = |x, z| KINDS[g.kind(x, z) as usize];
        assert_eq!(kind(-6.0, 0.0), "asphalt");
        assert_eq!((kind(6.0, 5.0), kind(10.0, 0.5)), ("lawn", "sand"));
        assert_eq!((kind(-18.0, -8.0), kind(-11.0, -2.0)), ("none", "asphalt"));
        assert_eq!((kind(0.4, 8.0), kind(1.6, 8.0)), ("gravel", "lawn"));
        let [house, other] = land.sets[0].at[..] else { panic!() };
        assert_eq!((house.at, house.yaw), ([0.0, 2.0, 5.0], 90.0));
        assert_eq!((other.at, other.scale), ([5.0, 2.5, 0.0], 1.05));
        assert_eq!(other.paint, Some([1.0, 0.0, 128.0 / 255.0]));
        // Looks east.
        let ahead = math::point(&placed([0.0; 3], 90.0, 1.0), [0.0, 0.0, 1.0]);
        assert!((ahead[0] - 1.0).abs() < 1e-6);
        // A person's eyes over the ground there, which is 0.84 high.
        let eyes = land.views[0].at;
        assert!((eyes[1] - 2.54).abs() < 1e-4, "{eyes:?}");
        assert_eq!(land.water, Some(-1.5));
    }

    #[test]
    fn a_way_is_round_at_its_corners_and_never_jumps() {
        let square = [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 0.0, 40.0], [0.0, 0.0, 40.0]];
        let way = Way { points: Way::through(&square, true), closed: true, ..Way::default() };
        assert!((140.0..160.0).contains(&way.length()), "{}", way.length());
        let (mut last, mut ahead) = way.at(0.0);
        for i in 1..=(way.length() * 4.0) as usize {
            let (at, on) = way.at(i as f32 * 0.25);
            let d = math::sub(at, last);
            assert!(math::dot(d, d).sqrt() < 0.3);
            assert!(math::dot(on, ahead) > 0.9, "it turns too fast at {at:?}");
            (last, ahead) = (at, on);
        }
        // It cuts the corner.
        let nearest = (0..640).map(|i| way.at(i as f32 * 0.25).0);
        assert!(nearest.map(|p| (p[0] - 40.0).hypot(p[2])).fold(f32::MAX, f32::min) > 2.0);
    }

    #[test]
    fn what_is_wrong_is_said() {
        let wrong = |t: &str| Land::read(t).unwrap_err();
        assert!(wrong("window.x()").contains("no world"));
        assert!(wrong(r#"{"size":[10]}"#).contains("size"));
        let bad = r#"{"size":[10,10],"ground":{"step":5,"heights":[1,2]}}"#;
        assert!(wrong(bad).contains("3 rows of 3 are 9"));
        let kind = r#"{"size":[10,10],"ground":{"step":5,"paint":[{"kind":"lava"}]}}"#;
        assert!(wrong(kind).contains("no kind `lava`"));
        let seat = r#"{"size":[10,10],"sets":[{"id":"a","at":[["x"]]}]}"#;
        assert!(wrong(seat).contains("`a`, place 0"));
    }
}
