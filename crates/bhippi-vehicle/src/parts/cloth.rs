//! Soft things: pillows, cushions, mattresses, and cloth that lies over
//! something or hangs. Each is let go as a sheet of points held together by
//! threads and stays as it comes to rest: its creases, corners and folds come
//! about by themselves, they are not drawn.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::spec::{P2, P3, Part};

type Mats<'a> = &'a dyn Fn(&str) -> Result<Mat, String>;

/// Something filled, with feathers, foam or springs: a pillow, a cushion, a
/// mattress, the panels of a headboard. It lies flat, its underside at y = 0.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pillow {
    /// The middle of its underside.
    pub at: P3,
    pub rot: P3,
    /// Its cover laid flat: width along x, depth along z.
    pub size: P2,
    /// How thick it is in its middle.
    pub high: f64,
    /// Height of a band round it, between two seams, as box cushions and
    /// mattresses have; 0: its two halves meet in one seam.
    pub side: f64,
    /// Radius of its corners as seen from above.
    pub corner: f64,
    /// 0: a stiff and tight cover, 1: thin cloth with many creases.
    pub soft: f64,
    /// 0: feathers, which give way; 0.05: the padding of a chair; 1: foam,
    /// which keeps its shape.
    pub foam: f64,
    /// It lies on something flat and sinks by its own weight.
    pub lie: bool,
    /// Its back is a board, flat at y = 0: headboards, seats, wall panels.
    pub board: bool,
    /// Balls pressed into it, `[x, y, z, radius]`: where a head lay, the
    /// blow on the upper edge of a cushion.
    pub press: Vec<[f64; 4]>,
    /// Buttons that pull it in, `[x, z]`.
    pub tuft: Vec<P2>,
    /// Seams that part it into so many fields along x and along z: the
    /// channels of a headboard, a quilted mattress.
    pub quilt: [usize; 2],
    /// How thick it still is at its buttons and seams.
    pub pull: f64,
    /// Radius of the cord in its seam; 0: a plain seam.
    pub pipe: f64,
    /// What it was thrown on, boxes and other parts, in the measures of the
    /// part's own list: it falls from its place and its turn on to them.
    pub over: Vec<Body>,
    pub upon: Vec<Part>,
    /// Quads across its width.
    pub n: usize,
    /// Drawn with as few of them as keep its form within so many metres (0:
    /// all). It looks as soft as before, for its shading stays that of the
    /// whole: things in rooms that a building has many of.
    pub few: f64,
    pub m: String,
    /// Cord and buttons; empty: as the cover.
    pub m2: String,
    pub seed: f64,
    pub both: bool,
}

impl Default for Pillow {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            rot: [0.0; 3],
            size: [0.75, 0.50],
            high: 0.16,
            side: 0.0,
            corner: 0.0,
            soft: 0.6,
            foam: 0.0,
            lie: true,
            board: false,
            press: Vec::new(),
            tuft: Vec::new(),
            quilt: [1; 2],
            pull: 0.02,
            pipe: 0.0,
            over: Vec::new(),
            upon: Vec::new(),
            n: 30,
            few: 0.0,
            m: "fabric".into(),
            m2: String::new(),
            seed: 1.0,
            both: false,
        }
    }
}

/// Something cloth falls on: a box with round edges, or a disc.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Body {
    /// Its middle.
    pub at: P3,
    pub size: P3,
    pub rot: P3,
    /// Radius of its edges.
    pub r: f64,
    /// A disc `size[0]` across that stands upright, not a box.
    pub disc: bool,
}

/// Cloth that lies over something, or hangs from a rail: quilt, blanket,
/// sheet, throw, table cloth, towel, curtain.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Drape {
    pub at: P3,
    pub rot: P3,
    /// Width along x and length along z of all of it, laid flat.
    pub size: P2,
    /// Where the middle of what is not folded back lies, and how it was
    /// turned there, in degrees.
    pub off: P2,
    pub yaw: f64,
    /// What it falls on: boxes, and other parts as they are.
    pub over: Vec<Body>,
    pub upon: Vec<Part>,
    /// Height of the floor under it.
    pub ground: Option<f64>,
    pub thick: f64,
    /// How unevenly it is filled: 0 as a board, 1 as down.
    pub puff: f64,
    /// Seams that part it into so many fields along x and along z.
    pub quilt: [usize; 2],
    /// So much of its end at -z is folded back over it.
    pub back: f64,
    /// How slanting that fold is, in degrees.
    pub skew: f64,
    /// Pushed together: wrinkles and swells on top.
    pub ruck: f64,
    /// 0: thin cotton, 1: a heavy cover.
    pub stiff: f64,
    /// It hangs from a rail along x at its place, not over something: the
    /// width it takes there and how many pleats it has.
    pub hang: Option<P2>,
    /// Length of threads at both ends.
    pub fringe: f64,
    /// Size of its quads.
    pub q: f64,
    /// Drawn with as few of them as keep its form within so many metres.
    pub few: f64,
    pub m: String,
    /// The other side of it; empty: the same.
    pub m2: String,
    pub seed: f64,
    pub both: bool,
}

impl Default for Drape {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            rot: [0.0; 3],
            size: [2.0; 2],
            off: [0.0; 2],
            yaw: 0.0,
            over: Vec::new(),
            upon: Vec::new(),
            ground: None,
            thick: 0.004,
            puff: 0.0,
            quilt: [1; 2],
            back: 0.0,
            skew: 0.0,
            ruck: 0.3,
            stiff: 0.3,
            hang: None,
            fringe: 0.0,
            q: 0.055,
            few: 0.0,
            m: "fabric".into(),
            m2: String::new(),
            seed: 1.0,
            both: false,
        }
    }
}

/// What came to rest once lies there the same way for ever, whatever its
/// colours are.
static KNOWN: LazyLock<Mutex<HashMap<String, Geo>>> = LazyLock::new(Mutex::default);

/// The stuff itself and what is sewn to it, as long as they have no colours.
const PLAIN: [Mat; 2] = [Mat::Fabric, Mat::Leather];

/// A drawn thing's values without its colours: two of the same form are one.
fn form(o: &impl Serialize) -> Result<String, String> {
    fn bare(o: &mut serde_json::Value) {
        match o {
            serde_json::Value::Object(o) => {
                o.retain(|k, v| !(v.is_string() && (k == "m" || k == "m2")));
                o.values_mut().for_each(bare);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(bare),
            _ => {}
        }
    }
    let mut o = serde_json::to_value(o).map_err(|e| e.to_string())?;
    bare(&mut o);
    Ok(o.to_string())
}

fn known(
    key: String,
    colours: [Mat; 2],
    make: impl FnOnce() -> Result<Geo, String>,
) -> Result<Geo, String> {
    let in_hand = KNOWN.lock().ok().and_then(|k| k.get(&key).cloned());
    let mut g = match in_hand.or_else(|| shelf::take(&key)) {
        Some(g) => g,
        None => {
            let g = make()?;
            shelf::keep(&key, &g);
            g
        }
    };
    if let Ok(mut k) = KNOWN.lock() {
        if k.len() > 400 {
            k.clear();
        }
        k.entry(key).or_insert_with(|| g.clone());
    }
    for m in &mut g.m {
        *m = colours[usize::from(*m == PLAIN[1])];
    }
    Ok(g)
}

/// Tools that draw the same things again and again name a folder in
/// `BHIPPI_CLOTH`; what came to rest is kept there from one run to the next.
mod shelf {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::path::PathBuf;

    use super::{Geo, PLAIN, V, v};

    /// To be raised whenever cloth comes to rest in another way.
    const WAY: u64 = 3;

    fn place(key: &str) -> Option<PathBuf> {
        let folder = PathBuf::from(std::env::var_os("BHIPPI_CLOTH")?);
        let sum = |more: u64| {
            let mut h = DefaultHasher::new();
            (WAY, more, key).hash(&mut h);
            h.finish()
        };
        Some(folder.join(format!("{:016x}{:016x}.cloth", sum(1), sum(2))))
    }

    fn sum(b: &[u8]) -> u64 {
        let mut h = DefaultHasher::new();
        h.write(b);
        h.finish()
    }

    pub(super) fn keep(key: &str, g: &Geo) {
        let Some(at) = place(key) else { return };
        let mut b: Vec<u8> = Vec::with_capacity(g.p.len() * 68 + g.q.len() * 17 + 32);
        for n in [g.p.len(), g.n.len(), g.q.len()] {
            b.extend((n as u64).to_le_bytes());
        }
        for p in g.p.iter().chain(&g.n) {
            [p.x, p.y, p.z].iter().for_each(|x| b.extend(x.to_le_bytes()));
        }
        g.uv.iter().flatten().for_each(|x| b.extend(x.to_le_bytes()));
        g.isl.iter().chain(g.q.iter().flatten()).for_each(|i| b.extend(i.to_le_bytes()));
        b.extend(g.m.iter().map(|m| u8::from(*m == PLAIN[1])));
        b.extend(sum(&b).to_le_bytes());
        // Written aside first: another tool may be reading.
        let aside = at.with_extension(format!("{}", std::process::id()));
        if let Some(folder) = at.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if std::fs::write(&aside, &b).is_ok() && std::fs::rename(&aside, &at).is_err() {
            let _ = std::fs::remove_file(&aside);
        }
    }

    pub(super) fn take(key: &str) -> Option<Geo> {
        let all = std::fs::read(place(key)?).ok()?;
        let (b, end) = all.split_at_checked(all.len().checked_sub(8)?)?;
        if sum(b).to_le_bytes() != end {
            return None;
        }
        let mut at = 0;
        let mut next = |n: usize| {
            at += n;
            b.get(at - n..at)
        };
        let mut whole = || Some(u64::from_le_bytes(next(8)?.try_into().ok()?) as usize);
        let (np, nn, nq) = (whole()?, whole()?, whole()?);
        let mut real = |n: usize| -> Option<Vec<f64>> {
            next(n * 8)?
                .chunks_exact(8)
                .map(|c| Some(f64::from_le_bytes(c.try_into().ok()?)))
                .collect()
        };
        let points =
            |l: Vec<f64>| -> Vec<V> { l.chunks_exact(3).map(|c| v(c[0], c[1], c[2])).collect() };
        let (p, n) = (points(real(np * 3)?), points(real(nn * 3)?));
        let uv = real(np * 2)?.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        let mut count = |n: usize| -> Option<Vec<u32>> {
            next(n * 4)?
                .chunks_exact(4)
                .map(|c| Some(u32::from_le_bytes(c.try_into().ok()?)))
                .collect()
        };
        let isl = count(np)?;
        let q = count(nq * 4)?.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        let m = next(nq)?.iter().map(|k| PLAIN[usize::from(*k == 1)]).collect();
        Some(Geo { p, n, uv, isl, q, m })
    }
}

impl Body {
    /// Its own three ways as they lie.
    fn ways(&self) -> [V; 3] {
        [X, Y, Z].map(|a| turned(a, self.rot))
    }
    /// How far outside of it a place is, and which way leads out; from inside
    /// it is the way back to where it came from, `was`.
    fn out(&self, ways: &[V; 3], p: V, was: V) -> (f64, V) {
        let own = |p: V| {
            let o = p - V::of(self.at);
            v(o.dot(ways[0]), o.dot(ways[1]), o.dot(ways[2]))
        };
        let (o, was) = (own(p), own(was));
        let r = self.r.min(self.size.iter().copied().fold(f64::MAX, f64::min) / 2.0).max(0.0);
        let [a, b, c] = self.size.map(|s| s / 2.0 - r);
        let flat = (o.x * o.x + o.z * o.z).sqrt();
        let round = if flat > 1e-9 { v(o.x / flat, 0.0, o.z / flat) } else { X };
        // Beyond each pair of sides by so much, and the ways there.
        let far = if self.disc {
            [(flat - a, round), (o.y.abs() - b, v(0.0, o.y.signum(), 0.0)), (-1e9, Z)]
        } else {
            [
                (o.x.abs() - a, v(o.x.signum(), 0.0, 0.0)),
                (o.y.abs() - b, v(0.0, o.y.signum(), 0.0)),
                (o.z.abs() - c, v(0.0, 0.0, o.z.signum())),
            ]
        };
        // It was above and is not beside it: up again, however thin it is.
        if was.y > 0.0 && far[0].0 < 0.0 && far[2].0 < 0.0 {
            return (o.y - self.size[1] / 2.0, ways[1]);
        }
        let over = far.iter().fold(V::default(), |s, (d, w)| s + *w * d.max(0.0));
        let l = over.len();
        let (d, way) = if l > 1e-9 {
            (l - r, over * (1.0 / l))
        } else {
            let k = far.iter().fold(far[0], |a, b| if b.0 > a.0 { *b } else { a });
            (k.0 - r, k.1)
        };
        (d, ways[0] * way.x + ways[1] * way.y + ways[2] * way.z)
    }
}

/// Size of the cells in which the skin of other parts is looked up.
const CELL: f64 = 0.03;

/// Cells are looked up millions of times: their numbers need no more than this.
#[derive(Default, Clone, Copy)]
struct Quick(u64);

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 29
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u64(u64::from(*b)));
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type Cells<T> = HashMap<u64, T, BuildHasherDefault<Quick>>;

/// What soft things come to lie on.
#[derive(Default)]
pub(crate) struct Rests {
    bodies: Vec<(Body, [V; 3])>,
    floor: Option<f64>,
    /// For every cell near the skin of other parts: its nearest place there,
    /// the way out of it, and how far it is.
    skin: Cells<(V, V, f64)>,
}

impl Rests {
    pub(crate) fn of(bodies: &[Body], floor: Option<f64>, skin: Option<&Geo>) -> Self {
        let bodies = bodies.iter().map(|b| (b.clone(), b.ways())).collect();
        let mut r = Self { bodies, floor, skin: Cells::default() };
        let Some(g) = skin else { return r };
        for q in &g.q {
            let n = g.face_normal(*q).unit();
            if n.len() < 0.5 {
                continue;
            }
            let [a, b, c, d] = q.map(|i| g.p[i as usize]);
            let steps = |l: f64| ((l / (CELL * 0.8)).ceil().max(1.0) as usize).min(400);
            let nu = steps((b - a).len().max((c - d).len()));
            let nv = steps((d - a).len().max((c - b).len()));
            for i in 0..=nu {
                for j in 0..=nv {
                    let (s, t) = (i as f64 / nu as f64, j as f64 / nv as f64);
                    r.put(a.lerp(b, s).lerp(d.lerp(c, s), t), n);
                }
            }
        }
        r
    }
    fn cell(p: V) -> u64 {
        Self::number([p.x, p.y, p.z].map(|c| (c / CELL).floor() as i64))
    }
    fn number(at: [i64; 3]) -> u64 {
        at.iter().fold(0, |n, c| n << 21 | (c + (1 << 20)) as u64 & 0x1f_ffff)
    }
    fn put(&mut self, p: V, n: V) {
        let [x, y, z] = [p.x, p.y, p.z].map(|c| (c / CELL).floor() as i64);
        for i in x - 2..=x + 2 {
            for j in y - 2..=y + 2 {
                for k in z - 2..=z + 2 {
                    let mid = [i, j, k].map(|c| (c as f64 + 0.5) * CELL);
                    let far = (V::of(mid) - p).len();
                    let e = self.skin.entry(Self::number([i, j, k])).or_insert((p, n, f64::MAX));
                    if far < e.2 {
                        *e = (p, n, far);
                    }
                }
            }
        }
    }
    /// Highest place of it all.
    fn top(&self) -> f64 {
        let mut y = self.floor.unwrap_or(f64::MIN);
        for (b, _) in &self.bodies {
            let s = b.size;
            let corners = (0..8).map(|k| {
                let f = |b: usize, s: f64| if k >> b & 1 == 1 { s / 2.0 } else { -s / 2.0 };
                b.at[1] + turned(v(f(0, s[0]), f(1, s[1]), f(2, s[2])), b.rot).y
            });
            y = corners.fold(y, f64::max);
        }
        self.skin.values().map(|(p, ..)| p.y).fold(y, f64::max)
    }
    /// Where a point has to go to be `keep` away from everything, and which
    /// way that is; none when it is.
    fn away(&self, p: V, was: V, keep: f64) -> Option<(V, V)> {
        let (mut at, mut way) = (p, None);
        for (b, ways) in &self.bodies {
            let (d, n) = b.out(ways, at, was);
            if d < keep {
                at += n * (keep - d);
                way = Some(n);
            }
        }
        let here = self.skin.get(&Self::cell(at));
        // A thin thing has another side close by: it stays on the one it was.
        let there =
            self.skin.get(&Self::cell(was)).filter(|t| here.is_none_or(|h| h.1.dot(t.1) < -0.3));
        if let Some((q, n, _)) = there.or(here) {
            let o = at - *q;
            let up = o.dot(*n);
            let along = o - *n * up;
            let (d, n) =
                if up < 0.0 || along.len() < CELL * 0.8 { (up, *n) } else { (o.len(), o.unit()) };
            if d < keep {
                at += n * (keep - d);
                way = Some(n);
            }
        }
        if let Some(y) = self.floor.filter(|y| at.y < y + keep) {
            at.y = y + keep;
            way = Some(Y);
        }
        way.map(|w| (at, w))
    }
    fn none(&self) -> bool {
        self.bodies.is_empty() && self.skin.is_empty() && self.floor.is_none()
    }
}

/// The furthest a point goes in one step: nothing gets through a table top.
const SPEED: f64 = 0.014;

/// Points held together by threads.
#[derive(Default)]
struct Net {
    p: Vec<V>,
    /// Where they were a moment ago.
    was: Vec<V>,
    /// 0: held in its place.
    free: Vec<f64>,
    /// From, to, length, how hard it holds.
    threads: Vec<(u32, u32, f64, f64)>,
}

impl Net {
    fn point(&mut self, p: V) -> u32 {
        self.p.push(p);
        self.was.push(p);
        self.free.push(1.0);
        self.p.len() as u32 - 1
    }
    fn tie(&mut self, a: u32, b: u32, long: f64, hard: f64) {
        if a != b && hard > 0.0 {
            self.threads.push((a, b, long, hard));
        }
    }
    /// Every point goes on as it went, a little slower, and falls.
    fn go(&mut self, keep: f64, fall: V) {
        for ((p, was), free) in self.p.iter_mut().zip(&mut self.was).zip(&self.free) {
            if *free <= 0.0 {
                *was = *p;
                continue;
            }
            let by = (*p - *was) * keep + fall;
            let l = by.len();
            *was = *p;
            *p += if l > SPEED { by * (SPEED / l) } else { by };
        }
    }
    fn pull(&mut self, turned: bool) {
        let n = self.threads.len();
        for k in 0..n {
            let (a, b, long, hard) = self.threads[if turned { n - 1 - k } else { k }];
            let (a, b) = (a as usize, b as usize);
            let (fa, fb) = (self.free[a], self.free[b]);
            let d = self.p[b] - self.p[a];
            let (l, all) = (d.len(), fa + fb);
            if l < 1e-9 || all <= 0.0 {
                continue;
            }
            let by = d * ((l - long) / l * hard / all);
            self.p[a] += by * fa;
            self.p[b] = self.p[b] - by * fb;
        }
    }
    /// A closed skin is blown up, or let down, until it holds this much.
    fn fill(&mut self, skin: &[[u32; 4]], want: f64, hard: f64) {
        let mut ways = vec![V::default(); self.p.len()];
        let mut has = 0.0;
        for q in skin {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let [a, b, c] = t.map(|i| self.p[i as usize]);
                let (na, nb, nc) = (b.cross(c), c.cross(a), a.cross(b));
                has += a.dot(na) / 6.0;
                ways[t[0] as usize] += na * (1.0 / 6.0);
                ways[t[1] as usize] += nb * (1.0 / 6.0);
                ways[t[2] as usize] += nc * (1.0 / 6.0);
            }
        }
        let all: f64 = ways.iter().zip(&self.free).map(|(g, f)| g.dot(*g) * f).sum();
        if all > 1e-15 {
            let by = (want - has) / all * hard;
            for ((p, g), f) in self.p.iter_mut().zip(&ways).zip(&self.free) {
                *p += *g * (by * f);
            }
        }
    }
    /// Nothing gets closer than `keep` to what lies under it; `rub`: how well
    /// it holds there, as much as it is pressed on.
    fn rest(&mut self, on: &Rests, keep: &[f64], rub: f64) {
        if on.none() {
            return;
        }
        for (i, keep) in keep.iter().enumerate() {
            if self.free[i] <= 0.0 {
                continue;
            }
            if let Some((at, n)) = on.away(self.p[i], self.was[i], *keep) {
                let way = at - self.was[i];
                let along = way - n * way.dot(n);
                let (l, most) = (along.len(), (at - self.p[i]).len() * rub);
                self.p[i] = if l <= most { at - along } else { at - along * (most / l) };
            }
        }
    }
    /// The two halves of something filled do not go through each other: the
    /// first of each pair stays `keep` above the second.
    fn part(&mut self, pairs: &[(u32, u32)], skin: &[[u32; 4]], keep: f64) {
        let mut up = vec![V::default(); self.p.len()];
        for q in skin {
            let [a, b, c, d] = q.map(|i| self.p[i as usize]);
            let n = (c - a).cross(d - b);
            q.iter().for_each(|i| up[*i as usize] += n);
        }
        for (a, b) in pairs {
            let (a, b) = (*a as usize, *b as usize);
            let n = (up[a].unit() - up[b].unit()).unit();
            let (fa, fb) = (self.free[a], self.free[b]);
            let far = (self.p[a] - self.p[b]).dot(n);
            if far < keep && fa + fb > 0.0 {
                let by = n * ((keep - far) / (fa + fb));
                self.p[a] += by * fa;
                self.p[b] = self.p[b] - by * fb;
            }
        }
    }
    /// Nor does the middle of a thread, where it bends round an edge.
    fn rest_between(&mut self, on: &Rests, keep: &[f64], sides: &[(u32, u32)]) {
        for (a, b) in sides {
            let (a, b) = (*a as usize, *b as usize);
            let mid = (self.p[a] + self.p[b]) * 0.5;
            let was = (self.was[a] + self.was[b]) * 0.5;
            let keep = (keep[a] + keep[b]) * 0.5;
            if let Some((at, _)) = on.away(mid, was, keep) {
                let by = at - mid;
                self.p[a] += by * self.free[a];
                self.p[b] += by * self.free[b];
            }
        }
    }
    /// The smallest creases, which the net is too coarse for, are taken out;
    /// what is larger stays as large as it is.
    fn even(&mut self, near: &[Vec<u32>], skin: &[[u32; 4]], times: usize) {
        for t in 0..times * 2 {
            let by = if t % 2 == 0 { 0.42 } else { -0.44 };
            let old = self.p.clone();
            let mut up = vec![V::default(); old.len()];
            for q in skin {
                let [a, b, c, d] = q.map(|i| old[i as usize]);
                let n = (c - a).cross(d - b);
                q.iter().for_each(|i| up[*i as usize] += n);
            }
            for (i, near) in near.iter().enumerate() {
                if near.is_empty() || self.free[i] <= 0.0 {
                    continue;
                }
                let (mut sum, mut all) = (V::default(), 0.0);
                for k in near {
                    let d = old[*k as usize] - old[i];
                    let w = 1.0 / d.len().max(1e-6);
                    sum += d * w;
                    all += w;
                }
                let way = sum * (1.0 / all);
                // A side along a hem or a seam may go any way across it.
                let n = if near.len() < 3 { way } else { up[i].unit() * way.dot(up[i].unit()) };
                self.p[i] = old[i] + n * by;
            }
        }
    }
}

/// Seams that part a width into so many fields.
fn seams(w: f64, fields: usize) -> Vec<f64> {
    (1..fields.max(1)).map(|k| w * (k as f64 / fields as f64 - 0.5)).collect()
}

/// Places from -w/2 to w/2, about `n` of them: some of them on `lines`,
/// closer together at these and at the ends, and one at the corner's radius.
fn stops(w: f64, n: usize, lines: &[f64], corner: f64) -> Vec<f64> {
    let mut at: Vec<f64> = lines.iter().copied().filter(|x| x.abs() < w / 2.0 - 0.004).collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.004);
    let least = if at.is_empty() { 6 } else { 3 };
    at.insert(0, -w / 2.0);
    at.push(w / 2.0);
    let mut out = vec![at[0]];
    for a in at.windows(2) {
        let per = (((a[1] - a[0]) / w * n as f64).round() as usize).max(least);
        for k in 1..=per {
            let s = k as f64 / per as f64;
            out.push(mix(a[0], a[1], s - 0.45 * (TAU * s).sin() / TAU));
        }
    }
    if corner > 0.0 {
        let last = out.len() - 1;
        let first =
            out.iter().position(|x| (*x - at[1]).abs() < 1e-9).unwrap_or(last).min(last / 2);
        let k = (1..first)
            .min_by(|a, b| {
                let far = |k: &usize| (out[*k] + w / 2.0 - corner).abs();
                far(a).total_cmp(&far(b))
            })
            .unwrap_or(1);
        for i in 1..=k {
            let s = corner * (i as f64 / k as f64);
            out[i] = s - w / 2.0;
            out[last - i] = w / 2.0 - s;
        }
    }
    out
}

/// A place on a square with its corners pushed in to a radius.
fn rounded(x: f64, z: f64, [w, d]: P2, r: f64) -> (f64, f64) {
    let (a, b) = ((x.abs() - w / 2.0 + r) / r.max(1e-9), (z.abs() - d / 2.0 + r) / r.max(1e-9));
    if r <= 0.0 || a <= 0.0 || b <= 0.0 {
        return (x, z);
    }
    let (a, b) = (a * (1.0 - b * b / 2.0).sqrt(), b * (1.0 - a * a / 2.0).sqrt());
    ((w / 2.0 - r + a * r).copysign(x), (d / 2.0 - r + b * r).copysign(z))
}

/// Round the edge of a grid of `nu` by `nv` quads.
fn border(nu: usize, nv: usize) -> Vec<(usize, usize)> {
    let mut o: Vec<(usize, usize)> = (0..nu).map(|i| (i, 0)).collect();
    o.extend((0..nv).map(|j| (nu, j)));
    o.extend((0..nu).map(|i| (nu - i, nv)));
    o.extend((0..nv).map(|j| (0, nv - j)));
    o
}

/// Every point's neighbours; those of a border only lie on the border.
fn neighbours(count: usize, skin: &[[u32; 4]], seams: &HashSet<u32>) -> Vec<Vec<u32>> {
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); count];
    for q in skin {
        for k in 0..4 {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            for (a, b) in [(a, b), (b, a)] {
                let same = seams.contains(&b) || !seams.contains(&a);
                if same && !near[a as usize].contains(&b) {
                    near[a as usize].push(b);
                }
            }
        }
    }
    near
}

/// `under`: the skin of what it was thrown on.
pub(crate) fn pillow(s: &Pillow, under: Option<&Geo>, mat: Mats<'_>) -> Result<Geo, String> {
    let colours = [mat(&s.m)?, mat(if s.m2.is_empty() { &s.m } else { &s.m2 })?];
    if !s.over.is_empty() || under.is_some() {
        let on = || Rests::of(&s.over, None, under);
        return known(format!("p{}", form(s)?), colours, || filled(s, &on()));
    }
    let plain = Pillow { at: [0.0; 3], rot: [0.0; 3], both: false, ..s.clone() };
    let g = known(format!("p{}", form(&plain)?), colours, || filled(&plain, &Rests::default()))?;
    Ok(g.turned(s.rot).at(V::of(s.at)))
}

fn filled(s: &Pillow, on: &Rests) -> Result<Geo, String> {
    let [w, d] = s.size;
    if w < 0.02 || d < 0.02 || s.high < 0.002 {
        return Err("a pillow needs a size and a thickness".into());
    }
    let [m, trim] = PLAIN;
    let (soft, foam) = (s.soft.clamp(0.0, 1.5), s.foam.clamp(0.0, 1.0));
    let corner = s.corner.clamp(0.0, w.min(d) * 0.48);
    let lines = |k: usize, fields: usize, long: f64| -> Vec<f64> {
        let mut l = seams(long, fields);
        l.extend(s.tuft.iter().map(|t| t[k]));
        l
    };
    let us = stops(w, s.n.clamp(6, 80), &lines(0, s.quilt[0], w), corner);
    let deep = ((s.n as f64 * d / w).round() as usize).clamp(6, 80);
    let vs = stops(d, deep, &lines(1, s.quilt[1], d), corner);
    let (nu, nv) = (us.len() - 1, vs.len() - 1);
    let wide = nu + 1;
    let flat = |i: usize, j: usize| rounded(us[i], vs[j], s.size, corner);
    let side = s.side.clamp(0.0, s.high);
    let bands = if side > 0.0 { ((side / 0.045).round() as usize).clamp(2, 6) } else { 0 };
    let mut chance = Chance(s.seed.to_bits() ^ 0x9e37_79b9);
    let shift = v(chance.next() * 90.0, chance.next() * 90.0, chance.next() * 90.0);
    let rise = |i: usize, j: usize| {
        let (a, b) = (us[i] / w + 0.5, vs[j] / d + 0.5);
        ((PI * a).sin() * (PI * b).sin()).max(0.0)
    };
    // How foam alone would stand: round in each field, down to its seams.
    let sewn_at = [seams(w, s.quilt[0]), seams(d, s.quilt[1])];
    let swell = |x: f64, long: f64, seams: &[f64]| {
        let i = seams.partition_point(|s| *s <= x);
        let from = if i > 0 { seams[i - 1] } else { -long / 2.0 };
        let to = seams.get(i).copied().unwrap_or(long / 2.0);
        let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
        let end = if t < 0.5 { i == 0 } else { i == seams.len() };
        let low = if end { side } else { s.pull };
        let steep = if seams.is_empty() {
            4.0
        } else {
            ((to - from) / (s.high - s.pull).max(0.004) * 0.8).clamp(2.2, 14.0)
        };
        low + (s.high - low) * (1.0 - (2.0 * t - 1.0).abs().powf(steep)).max(0.0).sqrt()
    };
    let crown =
        |i: usize, j: usize| swell(us[i], w, &sewn_at[0]) * swell(vs[j], d, &sewn_at[1]) / s.high;
    let mut net = Net::default();
    for j in 0..=nv {
        for i in 0..=nu {
            let (x, z) = flat(i, j);
            let wave = (noise(v(x * 9.0, 0.0, z * 9.0) + shift, 0)
                + 0.6 * noise(v(x * 21.0, 0.0, z * 21.0) + shift, 0))
                * 0.016
                * soft;
            net.point(v(x, side + rise(i, j) * (s.high - side) * 0.5 + wave * rise(i, j), z));
        }
    }
    let edge = border(nu, nv);
    let top = |i: usize, j: usize| (j * wide + i) as u32;
    let mut under = vec![0u32; wide * (nv + 1)];
    let on_edge = |i: usize, j: usize| i == 0 || j == 0 || i == nu || j == nv;
    for j in 0..=nv {
        for i in 0..=nu {
            let (x, z) = flat(i, j);
            under[j * wide + i] = if side <= 0.0 && on_edge(i, j) {
                top(i, j)
            } else {
                let low = if side > 0.0 || s.board { 0.0 } else { -rise(i, j) * s.high * 0.5 };
                net.point(v(x, low, z))
            };
        }
    }
    let mut rings: Vec<Vec<u32>> = vec![edge.iter().map(|(i, j)| top(*i, *j)).collect()];
    for b in 1..bands {
        let y = side * (1.0 - b as f64 / bands as f64);
        rings.push(
            edge.iter()
                .map(|(i, j)| {
                    let (x, z) = flat(*i, *j);
                    net.point(v(x, y, z))
                })
                .collect(),
        );
    }
    rings.push(edge.iter().map(|(i, j)| under[j * wide + i]).collect());

    // The skin: above, below, and the band between.
    let mut skin: Vec<[u32; 4]> = Vec::new();
    for j in 0..nv {
        for i in 0..nu {
            skin.push([top(i, j), top(i, j + 1), top(i + 1, j + 1), top(i + 1, j)]);
        }
    }
    let low = |i: usize, j: usize| under[j * wide + i];
    for j in 0..nv {
        for i in 0..nu {
            skin.push([low(i, j), low(i + 1, j), low(i + 1, j + 1), low(i, j + 1)]);
        }
    }
    let round = edge.len();
    if bands > 0 {
        for r in rings.windows(2) {
            for k in 0..round {
                let l = (k + 1) % round;
                skin.push([r[0][k], r[0][l], r[1][l], r[1][k]]);
            }
        }
    }

    // Threads of the cloth: along it, across it, slanting, and longer ones
    // that keep it from folding too sharply.
    let bend = mix(0.22, 0.010, soft.min(1.0));
    let more = 1.0 + 0.045 * soft;
    let tight = 1.0 - 0.025 * soft;
    let far = |a: (f64, f64), b: (f64, f64)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    let mut laid = |id: &dyn Fn(usize, usize) -> u32| {
        for j in 0..=nv {
            for i in 0..=nu {
                let (x, z) = flat(i, j);
                let ripple = noise(v(x * 11.0, 3.0, z * 11.0) + shift, 0)
                    + 0.7 * noise(v(x * 23.0, 8.0, z * 23.0) + shift, 0);
                let more = more + 0.09 * soft * ripple;
                let mut tie = |k: usize, l: usize, hard: f64| {
                    if k <= nu && l <= nv {
                        let seam =
                            (i == k && (i == 0 || i == nu)) || (j == l && (j == 0 || j == nv));
                        let long = far(flat(i, j), flat(k, l));
                        net.tie(id(i, j), id(k, l), long * if seam { tight } else { more }, hard);
                    }
                };
                tie(i + 1, j, 1.0);
                tie(i, j + 1, 1.0);
                tie(i + 1, j + 1, 0.35);
                tie(i + 2, j, bend);
                tie(i, j + 2, bend);
                if i > 0 && j < nv {
                    net.tie(
                        id(i, j),
                        id(i - 1, j + 1),
                        far(flat(i, j), flat(i - 1, j + 1)) * more,
                        0.35,
                    );
                }
            }
        }
    };
    laid(&top);
    laid(&low);
    let step = side / bands.max(1) as f64;
    for (b, r) in rings.iter().enumerate().filter(|_| bands > 0) {
        for k in 0..round {
            let l = (k + 1) % round;
            let along = far(flat(edge[k].0, edge[k].1), flat(edge[l].0, edge[l].1));
            if b > 0 && b < bands {
                net.tie(r[k], r[l], along, 1.0);
            }
            if let Some(next) = rings.get(b + 1) {
                net.tie(r[k], next[k], step, 1.0);
                net.tie(r[k], next[l], (step * step + along * along).sqrt(), 0.35);
                net.tie(r[l], next[k], (step * step + along * along).sqrt(), 0.35);
            }
            if let Some(next) = rings.get(b + 2) {
                net.tie(r[k], next[k], step * 2.0, 0.25);
            }
        }
    }

    // What is held: a board behind it, buttons, seams.
    if s.board {
        under.iter().for_each(|i| net.free[*i as usize] = 0.0);
    }
    let still = s.board || foam > 0.0;
    let nearest = |x: f64, z: f64| {
        let near = |l: &[f64], a: f64| {
            (0..l.len()).min_by(|p, q| (l[*p] - a).abs().total_cmp(&(l[*q] - a).abs())).unwrap_or(0)
        };
        (near(&us, x), near(&vs, z))
    };
    let mut sewn: Vec<(usize, usize)> = s.tuft.iter().map(|t| nearest(t[0], t[1])).collect();
    let buttons = sewn.len();
    for x in seams(w, s.quilt[0]) {
        let i = nearest(x, 0.0).0;
        sewn.extend((1..nv).map(|j| (i, j)));
    }
    for z in seams(d, s.quilt[1]) {
        let j = nearest(0.0, z).1;
        sewn.extend((1..nu).map(|i| (i, j)));
    }
    for (k, (i, j)) in sewn.iter().enumerate() {
        let (a, b) = (top(*i, *j), low(*i, *j));
        if still {
            let (x, z) = flat(*i, *j);
            // A button goes deeper than the seams it sits on.
            let deep = if k < buttons && !sewn_at[0].is_empty() { 0.92 } else { 1.0 };
            if k >= buttons && net.free[a as usize] <= 0.0 {
                continue;
            }
            net.p[a as usize] = v(x, s.pull * deep, z);
            net.free[a as usize] = 0.0;
        } else {
            net.tie(a, b, s.pull, 1.0);
        }
    }

    let press: Vec<(V, f64)> = s.press.iter().map(|[x, y, z, r]| (v(*x, *y, *z), *r)).collect();
    let thrown = !on.none();
    let lies = s.lie && !s.board && !thrown;

    let mut halves = Vec::new();
    for j in 1..nv {
        halves.extend((1..nu).map(|i| (top(i, j), low(i, j))));
    }
    let apart = 0.003;

    // It comes to rest.
    let holds = if side > 0.0 {
        w * d * (side + (s.high - side) * 0.62)
    } else {
        w * d * s.high * if s.board { 0.60 } else { 0.56 }
    };
    let stands: Vec<V> = (0..=nv)
        .flat_map(|j| (0..=nu).map(move |i| (i, j)))
        .map(|(i, j)| {
            let (x, z) = flat(i, j);
            v(x, crown(i, j), z)
        })
        .collect();
    // Foam finds its form soon.
    let steps = if foam > 0.4 { 80 } else { 230 };
    for t in 0..steps {
        let late = f64::from(t) / f64::from(steps);
        net.go(0.90, if lies { v(0.0, -0.00045, 0.0) } else { V::default() });
        for pass in 0..8 {
            net.pull(pass % 2 == 1);
            if pass % 2 == 1 {
                net.fill(&skin, holds, 0.55);
            }
            for (c, r) in &press {
                for p in &mut net.p {
                    let far = (*p - *c).len();
                    if far < *r && late > 0.2 {
                        *p = p.lerp(*c + (*p - *c).unit() * *r, 0.45);
                    }
                }
            }
            if pass == 6 {
                net.part(&halves, &skin, apart);
            }
            if lies {
                for i in 0..net.p.len() {
                    if net.p[i].y < 0.0 {
                        let was = net.was[i];
                        net.p[i] = v(mix(net.p[i].x, was.x, 0.5), 0.0, mix(net.p[i].z, was.z, 0.5));
                    }
                }
            }
        }
        if foam > 0.0 {
            for (p, to) in net.p.iter_mut().zip(&stands) {
                *p = p.lerp(*to, foam * 0.5);
            }
            for (k, r) in rings.iter().enumerate().skip(1) {
                let y = side * (1.0 - k as f64 / bands.max(1) as f64);
                for (id, (i, j)) in r.iter().zip(&edge) {
                    let (x, z) = flat(*i, *j);
                    let p = &mut net.p[*id as usize];
                    *p = p.lerp(v(x, y, z), foam * 0.5);
                }
            }
        }
    }
    let seams: HashSet<u32> =
        rings.first().into_iter().chain(rings.last()).flatten().copied().collect();
    let near = neighbours(net.p.len(), &skin, &seams);
    net.even(&near, &skin, 3);
    net.part(&halves, &skin, apart);
    if lies {
        let lowest = net.p.iter().map(|p| p.y).fold(f64::MAX, f64::min);
        net.p.iter_mut().for_each(|p| p.y -= lowest);
    }
    if thrown {
        // Put down where it belongs it gives way to what it lies on, and its
        // filling keeps the rest of it in shape.
        let own: Vec<V> = net.p.iter().map(|p| turned(*p, s.rot) + V::of(s.at)).collect();
        net.p.clone_from(&own);
        net.was.clone_from(&own);
        let keep = vec![0.0015; net.p.len()];
        let firm = mix(0.030, 0.012, soft.min(1.0));
        // Corners of other things are felt between its points too.
        let between: Vec<(u32, u32)> =
            skin.iter().flat_map(|[a, b, c, d]| [(*a, *b), (*b, *c), (*a, *c), (*b, *d)]).collect();
        for t in 0..90 {
            net.go(0.85, v(0.0, -0.0004, 0.0));
            for pass in 0..6 {
                net.pull(pass % 2 == 1);
                if pass % 2 == 1 {
                    net.fill(&skin, holds, 0.5);
                    net.rest(on, &keep, 0.8);
                }
            }
            net.part(&halves, &skin, apart);
            for (p, to) in net.p.iter_mut().zip(&own) {
                *p = p.lerp(*to, firm);
            }
            if t % 3 == 2 {
                net.rest_between(on, &keep, &between);
            }
        }
        net.even(&near, &skin, 2);
        net.part(&halves, &skin, apart);
        net.rest(on, &keep, 0.0);
        net.rest_between(on, &keep, &between);
    }

    // As a mesh: each side on a place of its own in the unwrap.
    let mut g = Geo::default();
    let sheet = |id: &dyn Fn(usize, usize) -> u32| {
        let mut g = grid(nu, nv, m, |i, j| net.p[id(i, j) as usize]);
        for j in 0..=nv {
            for i in 0..=nu {
                g.uv[j * wide + i] = [us[i] + w / 2.0, vs[j] + d / 2.0];
            }
        }
        g
    };
    g.add(sheet(&top).flipped());
    if !s.board {
        g.add(sheet(&low));
    }
    if bands > 0 {
        g.add(grid(round, bands, m, |k, b| net.p[rings[b][k % round] as usize]));
    }
    let mut g = g.shaded(72.0);
    let few = s.few.max(0.0);
    let mut ring: Vec<usize> = (0..round).collect();
    if few > 0.0 {
        let mut up = vec![V::default(); net.p.len()];
        for q in &skin {
            let [a, b, c, d] = q.map(|i| net.p[i as usize]);
            let n = (c - a).cross(d - b);
            q.iter().for_each(|i| up[*i as usize] += n);
        }
        let of = |id: u32| (net.p[id as usize], up[id as usize].unit());
        // Rows for both halves at once, or for the one that is seen.
        let both = |k: usize, n: usize| (k % (n + 1), !s.board && k > n);
        let sides = if s.board { 1 } else { 2 };
        let fu = enough(
            &us,
            sides * (nv + 1) - 1,
            few,
            |k| k % (nv + 1) % nv == 0,
            |i, k| {
                let (j, under) = both(k, nv);
                of(if under { low(i, j) } else { top(i, j) })
            },
        );
        let fv = enough(
            &vs,
            sides * (nu + 1) - 1,
            few,
            |k| k % (nu + 1) % nu == 0,
            |j, k| {
                let (i, under) = both(k, nu);
                of(if under { low(i, j) } else { top(i, j) })
            },
        );
        let kept =
            |(i, j): &(usize, usize)| fu.binary_search(i).is_ok() && fv.binary_search(j).is_ok();
        ring = (0..round).filter(|k| kept(&edge[*k])).collect();
        let one = nu * nv;
        let mut q = fewer(&g.q[..one], nu, &fu, &fv, true);
        let mut past = one;
        if !s.board {
            // What lies flat on something shows its under side to nobody.
            if side <= 0.0 || thrown {
                q.extend(fewer(&g.q[one..one * 2], nu, &fu, &fv, false));
            }
            past += one;
        }
        if bands > 0 {
            let around: Vec<usize> = ring.iter().copied().chain([round]).collect();
            let down = if foam > 0.4 { vec![0, bands] } else { vec![0, bands / 2, bands] };
            q.extend(fewer(&g.q[past..], round, &around, &down, false));
        }
        g.m = vec![m; q.len()];
        g.q = q;
        g = swept(g);
    }
    if s.pipe > 0.0 {
        let n = if few > 0.0 { 3 } else { 6 };
        let cord: Vec<[f64; 2]> = (0..n)
            .map(|k| {
                let a = f64::from(k) / f64::from(n) * TAU;
                [s.pipe * a.cos(), s.pipe * a.sin()]
            })
            .collect();
        let both = [Some(&rings[0]), if side > 0.0 && !s.board { rings.last() } else { None }];
        for r in both.into_iter().flatten() {
            // The cord lies outside the seam it is sewn into.
            let path: Vec<V> = (ring.iter().map(|k| (r[*k], edge[*k])))
                .map(|(k, (i, j))| {
                    let (i, j) = (i.clamp(1, nu - 1), j.clamp(1, nv - 1));
                    let mid = (net.p[top(i, j) as usize] + net.p[low(i, j) as usize]) * 0.5;
                    let (p, flat) = (net.p[k as usize], side > 0.0);
                    let out = p - if flat { v(mid.x, p.y, mid.z) } else { mid };
                    p + out.unit() * (s.pipe * if thrown && flat { 0.0 } else { 0.7 })
                })
                .collect();
            let path = if few > 0.0 { straighter(&path, s.pipe * 0.6) } else { path };
            g.add(outwards(hoop(&path, &vec![Y; path.len()], &cord, trim), &path).shaded(80.0));
        }
    }
    for (i, j) in &sewn[..buttons] {
        let at = net.p[top(*i, *j) as usize];
        let r = (w.min(d) * 0.05).clamp(0.009, 0.016);
        let dome = [(0.0, r), (0.004, r * 0.97), (0.0075, r * 0.68), (0.009, 0.0004)];
        let up = if thrown { turned(Y, s.rot) } else { Y };
        let a = if up.x.abs() < 0.8 { X } else { Z };
        let b = up.cross(a).unit();
        let dome = if few > 0.0 {
            lathe(&[dome[0], dome[2], dome[3]], 6, trim)
        } else {
            lathe(&dome, 10, trim)
        };
        g.add(dome.shaded(60.0).framed(at, [up, a, b]).facing_out(at - up * 0.01));
    }
    Ok(g)
}

/// The rows of a net that are enough: between them it lies within `few` of
/// where all of them would lead, and hardly cuts into what lies under it.
/// `at` gives the point of a row, of `across` + 1 in it, and its way out;
/// `rim` says which of them lie on the border, whose outline is seen best.
fn enough(
    stops: &[f64],
    across: usize,
    few: f64,
    rim: impl Fn(usize) -> bool,
    at: impl Fn(usize, usize) -> (V, V),
) -> Vec<usize> {
    let last = stops.len() - 1;
    if few <= 0.0 {
        return (0..=last).collect();
    }
    let fits = |a: usize, b: usize| {
        let mut off = 0;
        for r in a + 1..b {
            let t = (stops[r] - stops[a]) / (stops[b] - stops[a]);
            for k in 0..=across {
                let (p, up) = at(r, k);
                let d = p - at(a, k).0.lerp(at(b, k).0, t);
                let (l, out) = (d.len(), d.dot(up));
                if l > few * if rim(k) { 0.4 } else { 3.0 } {
                    return false;
                }
                off += usize::from(l > few || out > few * 0.7);
            }
        }
        off * 16 <= (across + 1) * (b - a - 1)
    };
    let mut rows = vec![0];
    let mut a = 0;
    while a < last {
        let mut b = a + 1;
        while b < last && b - a < 8 && fits(a, b + 1) {
            b += 1;
        }
        rows.push(b);
        a = b;
    }
    rows
}

/// A closed line with as few points as keep it within `off` of where it was.
fn straighter(path: &[V], off: f64) -> Vec<V> {
    let n = path.len();
    let fits = |a: usize, b: usize| {
        let (p, q) = (path[a], path[b % n]);
        (a + 1..b).all(|k| {
            let t = (path[k] - p).dot(q - p) / (q - p).dot(q - p).max(1e-12);
            (path[k] - p.lerp(q, t.clamp(0.0, 1.0))).len() < off
        })
    };
    let mut out = vec![path[0]];
    let mut a = 0;
    while a < n {
        let mut b = a + 1;
        while b < n && b - a < 10 && fits(a, b + 1) {
            b += 1;
        }
        if b < n {
            out.push(path[b]);
        }
        a = b;
    }
    if out.len() < 4 { path.to_vec() } else { out }
}

/// The quads of a net of `nu` across, one for all those between two of the
/// rows left. Each corner stays the one of the quad it belonged to, and with
/// it the way it faces. `back`: they were turned to look the other way.
fn fewer(q: &[[u32; 4]], nu: usize, us: &[usize], vs: &[usize], back: bool) -> Vec<[u32; 4]> {
    let at = |i: usize, j: usize, k: usize| q[j * nu + i][if back { 3 - k } else { k }];
    let mut out = Vec::with_capacity(us.len() * vs.len());
    for v in vs.windows(2) {
        for u in us.windows(2) {
            let (a, b, c, d) = (u[0], u[1] - 1, v[0], v[1] - 1);
            let mut q = [at(a, c, 0), at(b, c, 1), at(b, d, 2), at(a, d, 3)];
            if back {
                q.reverse();
            }
            out.push(q);
        }
    }
    out
}

/// Only the points that a quad still has.
fn swept(g: Geo) -> Geo {
    let mut to = vec![u32::MAX; g.p.len()];
    let mut o = Geo { m: g.m, ..Geo::default() };
    for q in &g.q {
        o.q.push(q.map(|i| {
            let i = i as usize;
            if to[i] == u32::MAX {
                to[i] = o.p.len() as u32;
                o.p.push(g.p[i]);
                o.n.push(g.n[i]);
                o.uv.push(g.uv[i]);
                o.isl.push(g.isl[i]);
            }
            to[i]
        }));
    }
    o
}

/// A closed cord whose quads look away from its middle line.
fn outwards(mut g: Geo, path: &[V]) -> Geo {
    for q in &mut g.q {
        let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
        let near = path
            .iter()
            .min_by(|a, b| (**a - mid).len().total_cmp(&(**b - mid).len()))
            .copied()
            .unwrap_or_default();
        let [a, b, c, e] = q.map(|i| g.p[i as usize]);
        if (c - a).cross(e - b).dot(mid - near) < 0.0 {
            q.reverse();
        }
    }
    g
}

/// Where the seams of `fields` fields lie along `long`, both ends too; one of
/// them where it is folded back.
fn fields(long: f64, fields: usize, back: f64) -> Vec<f64> {
    let n = fields.max(1);
    let mut out = vec![0.0];
    let mut part = |to: f64, n: usize| {
        let from = out[out.len() - 1];
        out.extend((1..=n).map(|k| mix(from, to, k as f64 / n as f64)));
    };
    if n > 1 && back > 0.0 {
        let k = ((back / long * n as f64).round() as usize).clamp(1, n - 1);
        part(back, k);
        part(long, n - k);
    } else {
        part(long, n);
    }
    out
}

/// Places along a cloth, about `q` apart: closer together at its seams, or
/// without these one close to each end and at each of `folds`.
fn rows(seams: &[f64], q: f64, folds: &[f64]) -> Vec<f64> {
    let long = seams[seams.len() - 1];
    let mut out = vec![0.0];
    if seams.len() > 2 {
        for a in seams.windows(2) {
            let per = (((a[1] - a[0]) / q).round() as usize).clamp(4, 14);
            for k in 1..=per {
                let s = k as f64 / per as f64;
                out.push(mix(a[0], a[1], s - 0.55 * (TAU * s).sin() / TAU));
            }
        }
        return out;
    }
    let near = (q * 0.35).min(0.02);
    let mut stops = vec![near];
    let mut folds: Vec<f64> = folds.to_vec();
    folds.sort_by(f64::total_cmp);
    stops.extend(folds.into_iter().filter(|f| *f > q * 0.8 && *f < long - q * 0.8));
    stops.push(long - near);
    for s in stops {
        let from = out[out.len() - 1];
        if s - from < 0.004 {
            continue;
        }
        let n = ((s - from) / q).round().max(1.0) as usize;
        out.extend((1..=n).map(|k| mix(from, s, k as f64 / n as f64)));
    }
    out.push(long);
    out
}

/// A cloth that came to rest.
struct Laid {
    us: Vec<f64>,
    vs: Vec<f64>,
    p: Vec<V>,
    /// Which way its upper side looks, and half its thickness there.
    up: Vec<V>,
    half: Vec<f64>,
    /// It lies on something there.
    lies: Vec<bool>,
}

/// `under`: the skin of what it was laid over.
pub(crate) fn drape(s: &Drape, under: Option<&Geo>, mat: Mats<'_>) -> Result<Geo, String> {
    let plain = Drape { at: [0.0; 3], rot: [0.0; 3], both: false, ..s.clone() };
    let colours = [mat(&s.m)?, mat(if s.m2.is_empty() { &s.m } else { &s.m2 })?];
    let g = known(format!("d{}", form(&plain)?), colours, || {
        let on = Rests::of(&s.over, s.ground, under);
        let laid = if s.hang.is_some() { hung(&plain, &on)? } else { fallen(&plain, &on)? };
        clothed(&plain, &laid, &on)
    })?;
    Ok(g.turned(s.rot).at(V::of(s.at)))
}

/// Half its thickness at each point: thin at its edges and seams, uneven
/// where it is filled.
fn filling(s: &Drape, us: &[f64], vs: &[f64], seams: [&[f64]; 2], shift: V) -> Vec<f64> {
    let field = |a: f64, seams: &[f64]| {
        let i = seams.partition_point(|s| *s <= a).clamp(1, seams.len() - 1);
        let (from, to) = (seams[i - 1], seams[i]);
        let t = ((a - from) / (to - from)).clamp(0.0, 1.0);
        // Round as a cushion is, no matter how wide the field.
        let soft = (s.thick * 1.6 / (to - from)).clamp(0.02, 0.45);
        let near = (t.min(1.0 - t) / soft).min(1.0);
        (1.0 - (1.0 - near).powi(2)).max(0.0).sqrt()
    };
    let least = if s.thick < 0.012 { 1.0 } else { (0.004 / s.thick).max(0.14) };
    let mut out = Vec::with_capacity(us.len() * vs.len());
    for b in vs {
        for a in us {
            let full = field(*a, seams[0]) * field(*b, seams[1]);
            let wave = noise(v(a * 4.3, 0.0, b * 4.3) + shift, 0);
            let k = mix(least, 1.0 + 0.45 * s.puff * wave, full);
            out.push(s.thick / 2.0 * k.max(least));
        }
    }
    out
}

/// `loose`: how much longer the cloth is than it looks at each point; `side`:
/// how far it is from where it is folded over, which it does not mind.
fn threads(net: &mut Net, us: &[f64], vs: &[f64], stiff: f64, loose: &[f64], side: &[f64]) {
    let (nu, nv) = (us.len() - 1, vs.len() - 1);
    let id = |i: usize, j: usize| (j * (nu + 1) + i) as u32;
    let mut tie = |a: u32, b: u32, long: f64, hard: f64| {
        let more = loose
            .get(a as usize)
            .zip(loose.get(b as usize))
            .map_or(1.0, |(a, b)| 1.0 + (a + b) / 2.0);
        net.tie(a, b, long * more, hard);
    };
    let folded = |a: u32, b: u32| {
        side.get(a as usize).zip(side.get(b as usize)).is_some_and(|(a, b)| a * b < 0.0)
    };
    let bend = mix(0.012, 0.42, stiff);
    for j in 0..=nv {
        for i in 0..=nu {
            let (du, dv) = (us[(i + 1).min(nu)] - us[i], vs[(j + 1).min(nv)] - vs[j]);
            if i < nu {
                tie(id(i, j), id(i + 1, j), du, 1.0);
            }
            if j < nv {
                tie(id(i, j), id(i, j + 1), dv, 1.0);
            }
            if i < nu && j < nv {
                let slant = (du * du + dv * dv).sqrt();
                tie(id(i, j), id(i + 1, j + 1), slant, 0.22);
                tie(id(i + 1, j), id(i, j + 1), slant, 0.22);
            }
            for far in [2, 4] {
                let hard = if far == 2 { bend } else { bend * bend };
                if i + far <= nu && !folded(id(i, j), id(i + far, j)) {
                    tie(id(i, j), id(i + far, j), us[i + far] - us[i], hard);
                }
                if j + far <= nv && !folded(id(i, j), id(i, j + far)) {
                    tie(id(i, j), id(i, j + far), vs[j + far] - vs[j], hard);
                }
            }
        }
    }
}

/// Which way each point of a net of `wide` points a row looks.
fn looks(p: &[V], wide: usize) -> Vec<V> {
    let rows = p.len() / wide;
    let mut out = Vec::with_capacity(p.len());
    for j in 0..rows {
        for i in 0..wide {
            let at = |i: usize, j: usize| p[j * wide + i];
            let a = at((i + 1).min(wide - 1), j) - at(i.saturating_sub(1), j);
            let b = at(i, (j + 1).min(rows - 1)) - at(i, j.saturating_sub(1));
            out.push(b.cross(a).unit());
        }
    }
    out
}

/// Laid over something and let go.
fn fallen(s: &Drape, on: &Rests) -> Result<Laid, String> {
    let [w, l] = s.size;
    if w < 0.02 || l < 0.02 || s.thick < 0.0002 {
        return Err("a drape needs a size and a thickness".into());
    }
    if on.none() {
        return Err("a drape needs something to fall on (over, upon, ground) or hang".into());
    }
    let q = s.q.clamp(0.008, 0.3).max((w * l / 9000.0).sqrt());
    let back = s.back.clamp(0.0, l * 0.9);
    let slant = s.skew.clamp(-60.0, 60.0).to_radians();
    // Rows where it bends: at its own fold and at the edges of what it lies on.
    let edges = |k: usize, from: f64| -> Vec<f64> {
        let mut out = Vec::new();
        for b in s.over.iter().filter(|b| b.rot == [0.0; 3] && b.r < q && s.yaw == 0.0) {
            let half = if b.disc { continue } else { b.size[k] / 2.0 };
            for way in [-1.0, 1.0] {
                for d in [-b.r, b.r * 0.57] {
                    out.push(b.at[k] + way * (half + d) - from);
                }
            }
        }
        out
    };
    let straight = back > 0.0 && slant.abs() < 0.06;
    let seams =
        [fields(w, s.quilt[0], 0.0), fields(l, s.quilt[1], if straight { back } else { 0.0 })];
    let us = rows(&seams[0], q, &edges(0, s.off[0] - w / 2.0));
    let mut bends = edges(2, s.off[1] - (l - back) / 2.0 - back);
    if straight {
        bends.extend([back - q * 0.45, back, back + q * 0.45]);
    }
    let vs = rows(&seams[1], q, &bends);
    let (nu, nv, wide) = (us.len() - 1, vs.len() - 1, us.len());
    let mut chance = Chance(s.seed.to_bits() ^ 0x51_7cc1_b727);
    let shift = v(chance.next() * 90.0, chance.next() * 90.0, chance.next() * 90.0);
    let half = filling(s, &us, &vs, [&seams[0], &seams[1]], shift);
    let most = half.iter().copied().fold(0.0, f64::max);

    // Laid out flat above it all, its end folded back over it.
    let high = on.top() + most + 0.012;
    let start = -(l - back) / 2.0 - back;
    let lay = |p: V| turn(p, Y, s.yaw.to_radians()) + v(s.off[0], 0.0, s.off[1]);
    let bow = most.max(0.004) * 1.12;
    let (sin, cos) = slant.sin_cos();
    let fold = |a: f64, b: f64| -> (V, f64) {
        let x = a - w / 2.0;
        let e = (b - back) * cos - x * sin;
        if back <= 0.0 || e >= bow * PI / 2.0 {
            return (v(x, high, b + start), e);
        }
        let turn = ((bow * PI / 2.0 - e) / bow).min(PI);
        let past = -bow * PI / 2.0 - e;
        let to = if past > 0.0 { past } else { -bow * turn.sin() };
        let up = bow * (1.0 - turn.cos());
        let by = to - e;
        (v(x - by * sin, high + up, b + start + by * cos), e)
    };
    let mut net = Net::default();
    let mut over: Vec<(usize, usize, f64, f64)> = Vec::new();
    let mut side = Vec::new();
    for b in &vs {
        for a in &us {
            let (p, e) = fold(*a, *b);
            let k = net.point(lay(p)) as usize;
            side.push(if back > 0.0 { e - 1e-6 } else { 1.0 });
            if back <= 0.0 || e >= -bow * PI / 2.0 {
                continue;
            }
            // What lies under a point that is folded over.
            let (x, z) = (p.x + w / 2.0, p.z - start);
            let cell = |l: &[f64], x: f64| {
                let i = l.partition_point(|a| *a <= x).clamp(1, l.len() - 1) - 1;
                (i, ((x - l[i]) / (l[i + 1] - l[i])).clamp(0.0, 1.0))
            };
            if x > -q && x < w + q && z < l + q {
                let ((i, u), (j, t)) = (cell(&us, x), cell(&vs, z));
                over.push((k, j * wide + i, u, t));
            }
        }
    }
    // A cover that was slept in is longer in some places than in others, and
    // nothing lays it flat again.
    let ruck = s.ruck.max(0.0);
    let small = mix(9.0, 4.5, s.stiff.clamp(0.0, 1.0));
    let loose: Vec<f64> = (vs.iter())
        .flat_map(|b| us.iter().map(move |a| (*a, *b)))
        .map(|(a, b)| {
            let n = noise(v(a * small, 5.0, b * small) + shift, 0);
            let o = noise(v(a * 2.3, 9.0, b * 2.3) + shift, 0);
            ruck * (0.035 + 0.10 * n + 0.06 * o).max(-0.03)
        })
        .collect();
    for (p, l) in net.p.iter_mut().zip(&loose) {
        p.y += l * 0.25;
    }
    net.was = net.p.clone();
    threads(&mut net, &us, &vs, s.stiff.clamp(0.0, 1.0), &loose, &side);
    let keep: Vec<f64> = half.iter().map(|h| h + 0.003).collect();

    // Hands push it together once it lies.
    let field: Vec<V> = net
        .p
        .iter()
        .map(|p| {
            let at = |f: f64, k: f64| noise(v(p.x * f, k, p.z * f) + shift, 0);
            v(at(2.1, 7.0) + 0.45 * at(5.6, 3.0), 0.0, at(2.1, 19.0) + 0.45 * at(5.6, 11.0))
                * (0.085 * ruck)
        })
        .collect();
    let sides: Vec<(u32, u32)> = if s.thick < 0.02 && !s.over.is_empty() {
        let id = |i: usize, j: usize| (j * wide + i) as u32;
        (0..=nv)
            .flat_map(|j| (0..=nu).map(move |i| (i, j)))
            .flat_map(|(i, j)| {
                let a = (i < nu).then(|| (id(i, j), id(i + 1, j)));
                let b = (j < nv).then(|| (id(i, j), id(i, j + 1)));
                let c = (i < nu && j < nv).then(|| (id(i, j), id(i + 1, j + 1)));
                let d = (i < nu && j < nv).then(|| (id(i + 1, j), id(i, j + 1)));
                [a, b, c, d].into_iter().flatten()
            })
            .collect()
    } else {
        Vec::new()
    };
    let steps = 300;
    let (from, to) = (90, 170);
    let turned: Vec<usize> = over.iter().map(|o| o.0).collect();
    let rest: Vec<usize> = (0..nv * wide)
        .filter(|k| k % wide < nu && [0, 1, wide, wide + 1].iter().all(|d| side[k + d] > 0.0))
        .collect();
    for t in 0..steps {
        if t > 60 && t % 24 == 0 {
            over = beneath(&net.p, &turned, &rest, wide);
        }
        let fall = if t < steps * 5 / 6 { 0.0016 } else { 0.0008 };
        net.go(if t < steps * 5 / 6 { 0.93 } else { 0.80 }, v(0.0, -fall, 0.0));
        if ruck > 0.0 && t >= from && t < to {
            for i in 0..net.p.len() {
                if on.away(net.p[i], net.p[i], keep[i] + 0.03).is_some_and(|(_, n)| n.y > 0.6) {
                    let by = field[i] * (1.0 / f64::from(to - from));
                    net.p[i] += by;
                    net.was[i] += by;
                }
            }
        }
        for pass in 0..10 {
            net.pull(pass % 2 == 1);
            if pass % 3 == 2 {
                layers(&mut net, &over, &half, wide);
                net.rest(on, &keep, 0.6);
                net.rest_between(on, &keep, &sides);
            }
        }
    }
    let skin = quads(nu, nv);
    let near = beside(net.p.len(), nu, nv, &skin);
    let flat: Vec<[u32; 4]> = skin.iter().map(|q| q.map(|k| k as u32)).collect();
    for _ in 0..2 + (s.stiff * 3.0 + s.thick * 90.0) as usize {
        net.even(&near, &flat, 1);
        over = beneath(&net.p, &turned, &rest, wide);
        layers(&mut net, &over, &half, wide);
        net.rest(on, &keep, 0.0);
        net.rest_between(on, &keep, &sides);
    }
    let lies = net.p.iter().zip(&keep).map(|(p, k)| on.away(*p, *p, k + 0.02).is_some()).collect();
    let up = looks(&net.p, wide);
    let half = squeezed(&net.p, &up, half, &skin);
    Ok(Laid { us, vs, p: net.p, up, half, lies })
}

/// Where it is bent more sharply than it is thick it is squeezed, so that
/// neither side comes through the other.
fn squeezed(p: &[V], up: &[V], mut half: Vec<f64>, skin: &[[usize; 4]]) -> Vec<f64> {
    let look = |f: &dyn Fn(usize) -> V, q: &[usize; 4]| {
        let [a, b, c, d] = q.map(f);
        (c - a).cross(d - b)
    };
    for _ in 0..12 {
        let mut less = vec![false; p.len()];
        for q in skin {
            let mid = look(&|k| p[k], q);
            let l = mid.dot(mid).max(1e-18);
            for way in [1.0, -1.0] {
                let side = look(&|k| p[k] + up[k] * (half[k] * way), q);
                if side.dot(mid) < 0.25 * l {
                    q.iter().for_each(|k| less[*k] = true);
                }
            }
        }
        if !less.contains(&true) {
            break;
        }
        for (h, _) in half.iter_mut().zip(&less).filter(|(_, l)| **l) {
            *h = (*h * 0.7).max(0.0008);
        }
    }
    half
}

fn quads(nu: usize, nv: usize) -> Vec<[usize; 4]> {
    let at = |i: usize, j: usize| j * (nu + 1) + i;
    (0..nv)
        .flat_map(|j| {
            (0..nu).map(move |i| [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)])
        })
        .collect()
}

fn beside(count: usize, nu: usize, nv: usize, skin: &[[usize; 4]]) -> Vec<Vec<u32>> {
    let rim = border(nu, nv).iter().map(|(i, j)| (j * (nu + 1) + i) as u32).collect();
    let skin: Vec<[u32; 4]> = skin.iter().map(|q| q.map(|k| k as u32)).collect();
    neighbours(count, &skin, &rim)
}

/// Over which quads of the rest the turned points lie, and where in them.
fn beneath(
    p: &[V],
    turned: &[usize],
    rest: &[usize],
    wide: usize,
) -> Vec<(usize, usize, f64, f64)> {
    let cell = |x: f64| (x / 0.08).floor() as i32;
    let mut map: HashMap<[i32; 2], Vec<usize>> = HashMap::new();
    for c in rest {
        let at = [*c, c + 1, c + wide, c + wide + 1].map(|k| p[k]);
        let span = |f: fn(&V) -> f64| {
            let (a, b) = at.iter().map(f).fold((9e9, -9e9_f64), |(a, b), x| (x.min(a), x.max(b)));
            cell(a)..=cell(b)
        };
        for x in span(|p| p.x) {
            for z in span(|p| p.z) {
                map.entry([x, z]).or_default().push(*c);
            }
        }
    }
    let mut out = Vec::new();
    for k in turned {
        let to = p[*k];
        let mut best = (f64::MIN, None);
        for c in map.get(&[cell(to.x), cell(to.z)]).into_iter().flatten() {
            let [a, b, d, e] = [*c, c + 1, c + wide, c + wide + 1].map(|k| p[k]);
            for (x, along) in [(b, true), (d, false)] {
                let (r, s, w) = (x - a, e - x, to - a);
                let all = r.x * s.z - r.z * s.x;
                if all.abs() < 1e-12 {
                    continue;
                }
                let u = (w.x * s.z - w.z * s.x) / all;
                let t = (r.x * w.z - r.z * w.x) / all;
                let high = a.y + r.y * u + s.y * t;
                if t > -0.01 && t < u + 0.01 && u < 1.01 && high > best.0 {
                    best = (high, Some(if along { (*k, *c, u, t) } else { (*k, *c, t, u) }));
                }
            }
        }
        out.extend(best.1);
    }
    out
}

/// What is folded over stays above what it lies on.
fn layers(net: &mut Net, over: &[(usize, usize, f64, f64)], half: &[f64], wide: usize) {
    for (k, c, u, t) in over {
        let [a, b, d, e] = [*c, c + 1, c + wide, c + wide + 1].map(|i| net.p[i]);
        let low = a.lerp(b, *u).lerp(d.lerp(e, *u), *t);
        let n = (d - b).cross(e - a).unit();
        let n = if n.dot(net.p[*k] - low) < -0.05 { -n } else { n };
        let far = (net.p[*k] - low).dot(n);
        let want = half[*k] + half[*c].max(half[c + wide + 1]) + 0.004;
        if far < want {
            net.p[*k] += n * (want - far);
        }
    }
}

/// Hung on a rail in pleats.
fn hung(s: &Drape, on: &Rests) -> Result<Laid, String> {
    let [w, l] = s.size;
    let [takes, pleats] = s.hang.unwrap_or([w, 1.0]);
    if takes <= 0.0 || takes > w || l < 0.02 {
        return Err("a hanging cloth takes less width than it has".into());
    }
    let pleats = pleats.round().max(1.0);
    let q = s.q.clamp(0.008, 0.3).max((w * l / 9000.0).sqrt());
    let seams = [fields(w, 1, 0.0), fields(l, 1, 0.0)];
    let us = rows(&seams[0], q.min(w / pleats / 8.0), &[]);
    let vs = rows(&seams[1], q, &[]);
    let (nu, nv, wide) = (us.len() - 1, vs.len() - 1, us.len());
    let mut chance = Chance(s.seed.to_bits() ^ 0x2f_1a5c_9e37);
    let shift = v(chance.next() * 90.0, chance.next() * 90.0, chance.next() * 90.0);
    let half = filling(s, &us, &vs, [&seams[0], &seams[1]], shift);
    // Along the rail: as deep a wave as its width leaves, its pleats of
    // uneven width.
    let count = 40 * pleats as usize;
    let wave = |deep: f64| -> Vec<V> {
        (0..=count)
            .map(|k| {
                let a = k as f64 / count as f64;
                let bent = a + 0.35 / pleats * noise(v(a * pleats * 0.7, 0.0, 0.0) + shift, 0);
                let z = (bent * pleats * TAU).sin() * deep;
                v((a - 0.5) * takes, 0.0, z)
            })
            .collect()
    };
    let long = |p: &[V]| p.windows(2).map(|a| (a[1] - a[0]).len()).sum::<f64>();
    let (mut a, mut b) = (0.0, w / pleats);
    for _ in 0..40 {
        let m = (a + b) / 2.0;
        if long(&wave(m)) < w { a = m } else { b = m }
    }
    let path = wave(a);
    let all = long(&path);
    let mut top = Vec::with_capacity(wide);
    let (mut k, mut gone) = (0, 0.0);
    for u in &us {
        let want = u / w * all;
        while k + 2 < path.len() && gone + (path[k + 1] - path[k]).len() < want {
            gone += (path[k + 1] - path[k]).len();
            k += 1;
        }
        let one = (path[k + 1] - path[k]).len();
        top.push(path[k].lerp(path[k + 1], ((want - gone) / one).clamp(0.0, 1.0)));
    }
    let mut net = Net::default();
    let at = |t: f64| -> V {
        let k = (t.clamp(0.0, 1.0) * (wide - 1) as f64).min((wide - 1) as f64 - 1e-6);
        top[k as usize].lerp(top[k as usize + 1], k.fract())
    };
    for b in &vs {
        let down = b / l;
        for i in 0..wide {
            // Further down each pleat goes a way of its own.
            let t = i as f64 / nu as f64;
            let sway = |f: f64, k: f64| noise(v(t * f, down * 1.6, k) + shift, 0) * down;
            let p = at(t + sway(pleats * 0.6, 1.0) * 0.5 / pleats * (1.0 + s.ruck));
            let wide = 1.0 + 0.12 * s.ruck * down;
            let deep = 1.0 + 0.7 * sway(pleats * 0.5, 4.0);
            net.point(v(p.x * wide, -b, p.z * deep + sway(2.0, 7.0) * 0.05 * s.ruck));
        }
    }
    let start = net.p.clone();
    threads(&mut net, &us, &vs, s.stiff.clamp(0.0, 1.0), &[], &[]);
    net.free[..wide].iter_mut().for_each(|f| *f = 0.0);
    let keep: Vec<f64> = half.iter().map(|h| h + 0.0015).collect();
    for t in 0..220 {
        net.go(if t < 170 { 0.95 } else { 0.8 }, v(0.0, -0.0012, 0.0));
        for pass in 0..10 {
            net.pull(pass % 2 == 1);
            if pass % 3 == 2 {
                net.rest(on, &keep, 0.5);
            }
        }
        for (p, s) in net.p.iter_mut().zip(&start) {
            *p = p.lerp(v(s.x, p.y, s.z), 0.06);
        }
    }
    let skin = quads(nu, nv);
    let near = beside(net.p.len(), nu, nv, &skin);
    let flat: Vec<[u32; 4]> = skin.iter().map(|q| q.map(|k| k as u32)).collect();
    net.even(&near, &flat, 2);
    let up = looks(&net.p, wide);
    let lies = vec![false; net.p.len()];
    Ok(Laid { us, vs, p: net.p, up, half, lies })
}

/// Both sides of it and its rim.
fn clothed(s: &Drape, c: &Laid, on: &Rests) -> Result<Geo, String> {
    let [m, other] = PLAIN;
    let (nu, nv, wide) = (c.us.len() - 1, c.vs.len() - 1, c.us.len());
    let side = |way: f64, m: Mat| {
        let mut g = grid(nu, nv, m, |i, j| {
            let k = j * wide + i;
            c.p[k] + c.up[k] * (c.half[k] * way)
        });
        for j in 0..=nv {
            for i in 0..=nu {
                g.uv[j * wide + i] = [c.us[i], c.vs[j]];
            }
        }
        g
    };
    let mut g = side(1.0, m).flipped();
    g.add(side(-1.0, other));
    let edge = border(nu, nv);
    let round = edge.len();
    let at = |k: usize, b: usize| {
        let (i, j) = edge[k % round];
        let k = j * wide + i;
        c.p[k] + c.up[k] * (c.half[k] * if b == 0 { 1.0 } else { -1.0 })
    };
    g.add(grid(round, 1, m, at));
    let mut g = g.shaded(if s.thick > 0.012 { 80.0 } else { 62.0 });
    let few = s.few.max(0.0);
    let on_top = |i: usize, j: usize| {
        let k = j * wide + i;
        (c.p[k] + c.up[k] * c.half[k], c.up[k])
    };
    let fu = enough(&c.us, nv, few, |j| j % nv == 0, on_top);
    let fv = enough(&c.vs, nu, few, |i| i % nu == 0, |j, i| on_top(i, j));
    // Nobody sees the under side where it lies on something.
    let mut shown = Vec::with_capacity(fu.len() * fv.len());
    for v in fv.windows(2) {
        for u in fu.windows(2) {
            let rim = u[0] < 2 || v[0] < 2 || u[1] + 2 > nu || v[1] + 2 > nv;
            let mut free = (v[0]..=v[1]).flat_map(|j| (u[0]..=u[1]).map(move |i| j * wide + i));
            shown.push(rim || free.any(|k| !c.lies[k]));
        }
    }
    let one = nu * nv;
    let mut q = fewer(&g.q[..one], nu, &fu, &fv, true);
    let upper = q.len();
    let low = fewer(&g.q[one..one * 2], nu, &fu, &fv, false);
    q.extend(low.into_iter().zip(&shown).filter(|(_, s)| **s).map(|(q, _)| q));
    let both = q.len();
    let kept = |(i, j): &(usize, usize)| fu.binary_search(i).is_ok() && fv.binary_search(j).is_ok();
    let around: Vec<usize> = (0..round).filter(|k| kept(&edge[*k])).chain([round]).collect();
    q.extend(fewer(&g.q[one * 2..], round, &around, &[0, 1], false));
    g.m = (0..q.len()).map(|k| if (upper..both).contains(&k) { other } else { m }).collect();
    g.q = q;
    g = swept(g);
    if s.fringe > 0.0 {
        let mut chance = Chance(s.seed.to_bits() ^ 0x77);
        let r = (s.thick * 0.35).clamp(0.0012, 0.003) * if few > 0.0 { 1.9 } else { 1.0 };
        // Each thread goes on as the cloth does and falls until it lies.
        let fall = |from: V, to: V| {
            let mut p = to;
            for _ in 0..12 {
                if let Some((at, _)) = on.away(p, from + Y * 0.02, r + 0.001) {
                    return from + (at - from).unit() * (to - from).len();
                }
                p.y -= 0.004;
            }
            from + (p - from).unit() * (to - from).len()
        };
        for (j, before) in [(0, 1), (nv, nv - 1)] {
            for i in 0..nu {
                let wide = (c.us[i + 1] - c.us[i]) / if few > 0.0 { 0.040 } else { 0.017 };
                for h in 0..(wide.round().max(1.0) as usize) {
                    let t = (h as f64 + 0.3 + 0.4 * chance.next()) / wide.round().max(1.0);
                    let at =
                        |j: usize| c.p[j * c.us.len() + i].lerp(c.p[j * c.us.len() + i + 1], t);
                    let along = (c.p[j * c.us.len() + i + 1] - c.p[j * c.us.len() + i]).unit();
                    let way = (at(j) - at(before)).unit() + along * ((chance.next() - 0.5) * 0.4);
                    let long = s.fringe * (0.40 + 0.16 * chance.next());
                    let (p, a) = (at(j), at(j) - way * 0.004);
                    let mid = fall(p, p + way.unit() * long);
                    let end = fall(mid, mid + (mid - p).unit() * long);
                    if few > 0.0 {
                        // Three sides are enough, and nobody sees their ends.
                        let mut g3 = tube(&[a, mid, end], r, 3, m);
                        g3.q.truncate(6);
                        g3.m.truncate(6);
                        g.add(g3.shaded(80.0));
                        continue;
                    }
                    g.add(tube(&[a, mid, end], r, 3, m).shaded(80.0));
                }
            }
        }
    }
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mat(_: &str) -> Result<Mat, String> {
        Ok(Mat::Fabric)
    }

    /// Everything closed: each side of a quad has its fellow.
    fn open_sides(g: &Geo) -> usize {
        let key = |i: u32| {
            let p = g.p[i as usize];
            [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64)
        };
        let mut sides: HashMap<[[i64; 3]; 2], i32> = HashMap::new();
        for q in &g.q {
            for k in 0..4 {
                let (a, b) = (key(q[k]), key(q[(k + 1) % 4]));
                if a != b {
                    *sides.entry([a, b]).or_default() += 1;
                    *sides.entry([b, a]).or_default() -= 1;
                }
            }
        }
        sides.values().filter(|n| **n != 0).count()
    }

    fn holds(g: &Geo) -> f64 {
        g.q.iter()
            .map(|q| {
                let [a, b, c, d] = q.map(|i| g.p[i as usize]);
                (a.dot(b.cross(c)) + a.dot(c.cross(d))) / 6.0
            })
            .sum()
    }

    #[test]
    fn a_pillow_is_full_and_closed() {
        for (side, soft) in [(0.0, 0.9), (0.0, 0.2), (0.10, 0.4)] {
            let s = Pillow { side, soft, ..Pillow::default() };
            let g = pillow(&s, None, &mat).unwrap();
            assert_eq!(open_sides(&g), 0, "side {side}, soft {soft}");
            let v = holds(&g);
            assert!(v > 0.4 * 0.75 * 0.5 * 0.16, "holds only {v}");
            let (lo, hi) = g.p.iter().fold((9.0f64, -9.0f64), |a, p| (a.0.min(p.y), a.1.max(p.y)));
            assert!(lo > -0.001 && hi > 0.11 && hi < 0.24, "from {lo} to {hi}");
        }
    }

    #[test]
    fn a_cloth_stays_on_the_table() {
        let top =
            Body { at: [0.0, 0.73, 0.0], size: [1.2, 0.03, 0.8], r: 0.012, ..Body::default() };
        let s = Drape {
            size: [1.7, 1.3],
            over: vec![top],
            ground: Some(0.0),
            thick: 0.002,
            stiff: 0.1,
            ..Drape::default()
        };
        let g = drape(&s, None, &mat).unwrap();
        let mid = g.p.iter().filter(|p| p.x.abs() < 0.5 && p.z.abs() < 0.3);
        let low = mid.map(|p| p.y).fold(9.0, f64::min);
        assert!(low > 0.744, "it sank to {low}");
        let hem = g.p.iter().map(|p| p.y).fold(9.0, f64::min);
        assert!(hem > 0.3 && hem < 0.6, "its hem hangs at {hem}");
    }

    #[test]
    #[ignore]
    fn how_long() {
        let t = |name: &str, f: &dyn Fn() -> Geo| {
            let a = std::time::Instant::now();
            let g = f();
            println!("{name}: {:.2} s, {} quads", a.elapsed().as_secs_f64(), g.q.len());
            g
        };
        let seat = Pillow {
            size: [0.74, 0.75],
            high: 0.17,
            side: 0.12,
            corner: 0.05,
            foam: 0.1,
            soft: 0.55,
            n: 12,
            ..Pillow::default()
        };
        let g = t("seat", &|| pillow(&seat, None, &mat).unwrap());
        let foam = Pillow { foam: 0.9, ..seat.clone() };
        t("foam", &|| pillow(&foam, None, &mat).unwrap());
        t("free pillow", &|| pillow(&Pillow { n: 14, ..Pillow::default() }, None, &mat).unwrap());
        let on = Pillow { n: 14, at: [0.0, 0.4, 0.0], rot: [60.0, 10.0, 0.0], ..Pillow::default() };
        t("thrown pillow", &|| pillow(&on, Some(&g), &mat).unwrap());
        let over = vec![Body { at: [0.0, 0.0, 0.0], size: [1.6, 0.4, 2.0], ..Body::default() }];
        let quilt = Drape {
            size: [2.2, 2.0],
            thick: 0.05,
            puff: 0.9,
            quilt: [5, 4],
            back: 0.3,
            over: over.clone(),
            ground: Some(-0.4),
            ..Drape::default()
        };
        t("quilt", &|| drape(&quilt, None, &mat).unwrap());
        t("quilt upon", &|| drape(&quilt, Some(&g), &mat).unwrap());
        let throw = Drape { size: [0.6, 2.0], q: 0.05, over, ..Drape::default() };
        t("throw", &|| drape(&throw, None, &mat).unwrap());
    }
}
