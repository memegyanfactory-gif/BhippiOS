//! The packed human (`data/human.bin`): MakeHuman's CC0 mesh and shapes,
//! made by `tools/library/makehuman.py`, which says how the file is laid
//! out. The shapes come in pairs (less, more), so each pair is one slider.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::sync::OnceLock;

use crate::math::V3;

/// Point and UV of each corner; a triangle has its last corner twice.
pub(crate) type Quad = [(u16, u16); 4];

pub(crate) struct Shape {
    pub points: Vec<u16>,
    pub moves: Vec<V3>,
}

/// A bone lies amid points of the mesh, so it follows every shape.
pub(crate) struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub head: Vec<u16>,
    pub tail: Vec<u16>,
}

pub(crate) struct Slider {
    /// What it belongs to: nose, mouth, torso, …
    pub group: String,
    less: Option<String>,
    more: Option<String>,
}

pub(crate) struct Human {
    /// Decimetres, Y up, the front to +Z.
    pub points: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub groups: BTreeMap<String, Vec<Quad>>,
    shapes: BTreeMap<String, Shape>,
    pub sliders: BTreeMap<String, Slider>,
    /// Parents first.
    pub bones: Vec<Bone>,
    /// The four bones that hold each point, and how firmly (sum 1).
    pub held: Vec<[(u16, f32); 4]>,
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (a, b) = self.0.split_at_checked(n).ok_or("human.bin is cut short")?;
        self.0 = b;
        Ok(a)
    }
    fn count(&mut self) -> Result<usize, String> {
        Ok(self.floats_raw::<4>(1)?.next().map_or(0, u32::from_le_bytes) as usize)
    }
    fn floats_raw<const N: usize>(
        &mut self,
        n: usize,
    ) -> Result<impl Iterator<Item = [u8; N]> + use<'a, N>, String> {
        Ok(self.take(n * N)?.as_chunks::<N>().0.iter().copied())
    }
    fn floats(&mut self, n: usize) -> Result<Vec<f32>, String> {
        Ok(self.floats_raw::<4>(n)?.map(f32::from_le_bytes).collect())
    }
    fn words(&mut self, n: usize) -> Result<Vec<u16>, String> {
        Ok(self.floats_raw::<2>(n)?.map(u16::from_le_bytes).collect())
    }
    fn name(&mut self) -> Result<String, String> {
        let n = self.take(1)?[0];
        Ok(String::from_utf8_lossy(self.take(usize::from(n))?).into_owned())
    }
}

/// The endings of a pair, and the word for the way it moves when its plain
/// name is taken.
const PAIRS: [(&str, &str, &str); 6] = [
    ("-decr", "-incr", "size"),
    ("-down", "-up", "vert"),
    ("-backward", "-forward", "depth"),
    ("-in", "-out", "side"),
    ("-concave", "-convex", "curve"),
    ("-compress", "-uncompress", "size"),
];

fn sliders(names: &[&String]) -> BTreeMap<String, Slider> {
    let mut out = BTreeMap::new();
    let mut paired = Vec::new();
    for (less, more, way) in PAIRS {
        for full in names {
            let (group, name) = full.split_once('/').unwrap_or_default();
            // A face's movements go one way only.
            let Some(base) = name.strip_suffix(more).filter(|_| group != "expression") else {
                continue;
            };
            let other = format!("{group}/{base}{less}");
            if !names.iter().any(|n| **n == other) {
                continue;
            }
            let plain = !base.ends_with("-trans") && !out.contains_key(base);
            let key = if plain {
                base.to_string()
            } else {
                format!("{}-{way}", base.replace("-trans", "-move"))
            };
            paired.extend([(*full).clone(), other.clone()]);
            let group = if group == "armslegs" { "limbs" } else { group };
            out.insert(
                key,
                Slider { group: group.into(), less: Some(other), more: Some((*full).clone()) },
            );
        }
    }
    for full in names.iter().filter(|n| !paired.contains(n)) {
        let (group, name) = full.split_once('/').unwrap_or_default();
        if group != "macro" {
            let slider = Slider { group: group.into(), less: None, more: Some((*full).clone()) };
            out.insert(name.to_string(), slider);
        }
    }
    out
}

fn read() -> Result<Human, String> {
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&include_bytes!("../data/human.bin")[..])
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    let mut c = Cursor(&raw);
    if c.take(8)? != b"BHUMAN1\0" {
        return Err("human.bin is something else".into());
    }
    let n = c.count()?;
    let points = c.floats(n * 3)?.as_chunks::<3>().0.to_vec();
    let n = c.count()?;
    // An image's rows run down; the file's V runs up.
    let uvs = c.floats(n * 2)?.as_chunks::<2>().0.iter().map(|[u, v]| [*u, 1.0 - v]).collect();
    let mut groups = BTreeMap::new();
    for _ in 0..c.count()? {
        let name = c.name()?;
        let n = c.count()?;
        let words = c.words(n * 8)?;
        let quads = words.as_chunks::<8>().0;
        let quads = quads.iter().map(|w| std::array::from_fn(|i| (w[i * 2], w[i * 2 + 1])));
        groups.insert(name, quads.collect());
    }
    let mut shapes = BTreeMap::new();
    for _ in 0..c.count()? {
        let name = c.name()?;
        let step = c.floats(1)?[0];
        let n = c.count()?;
        let mut at = 0u16;
        let steps = c.words(n)?;
        let ids = steps.iter().map(|s| {
            at += s;
            at
        });
        let ids: Vec<u16> = ids.collect();
        let axes = [c.words(n)?, c.words(n)?, c.words(n)?];
        let moves = (0..n).map(|i| [0, 1, 2].map(|k| f32::from(axes[k][i] as i16) * step));
        shapes.insert(name, Shape { points: ids, moves: moves.collect() });
    }
    let sliders = sliders(&shapes.keys().collect::<Vec<_>>());
    let mut bones = Vec::new();
    for _ in 0..c.count()? {
        let name = c.name()?;
        let parent = usize::try_from(c.words(1)?[0] as i16).ok();
        let n = usize::from(c.words(1)?[0]);
        let head = c.words(n)?;
        let n = usize::from(c.words(1)?[0]);
        bones.push(Bone { name, parent, head, tail: c.words(n)? });
    }
    let who = c.take(points.len() * 4)?.as_chunks::<4>().0;
    let much = c.take(points.len() * 4)?.as_chunks::<4>().0;
    let held = who.iter().zip(much);
    let held = held
        .map(|(b, w)| [0, 1, 2, 3].map(|k| (u16::from(b[k]), f32::from(w[k]) / 255.0)))
        .collect();
    let mut human = Human { points, uvs, groups, shapes, sliders, bones, held };
    crate::refine::head(&mut human);
    Ok(human)
}

pub(crate) fn human() -> Result<&'static Human, String> {
    static HUMAN: OnceLock<Result<Human, String>> = OnceLock::new();
    HUMAN.get_or_init(read).as_ref().map_err(Clone::clone)
}

impl Human {
    pub fn quads(&self, group: &str) -> &[Quad] {
        self.groups.get(group).map_or(&[], Vec::as_slice)
    }

    pub fn shapes_mut(&mut self) -> impl Iterator<Item = &mut Shape> {
        self.shapes.values_mut()
    }

    pub fn shape(&self, name: &str) -> Option<&Shape> {
        self.shapes.get(name)
    }

    fn push(&self, points: &mut [V3], shape: &str, weight: f32) {
        if let Some(s) = self.shapes.get(shape).filter(|_| weight != 0.0) {
            for (i, d) in s.points.iter().zip(&s.moves) {
                for k in 0..3 {
                    points[usize::from(*i)][k] += d[k] * weight;
                }
            }
        }
    }

    /// Moves one slider: below 0 towards less, above towards more.
    pub fn slide(&self, points: &mut [V3], name: &str, value: f32) {
        if let Some(s) = self.sliders.get(name) {
            let side = if value < 0.0 { &s.less } else { &s.more };
            if let Some(shape) = side {
                self.push(points, shape, value.abs());
            }
        }
    }

    pub fn two_way(&self, name: &str) -> bool {
        self.sliders.get(name).is_some_and(|s| s.less.is_some())
    }

    /// The whole body: `muscle` and `weight` 0 to 1, `age` in years (18 to
    /// 90), `looks` the shares of African, Asian and European features.
    pub fn build(&self, female: bool, age: f32, muscle: f32, weight: f32, looks: V3) -> Vec<V3> {
        let mut points = self.points.clone();
        let gender = if female { "female" } else { "male" };
        let old = ((age - 25.0) / 65.0).clamp(0.0, 1.0);
        // Three stops: least, average, most.
        let stops = |v: f32| {
            let v = v.clamp(0.0, 1.0) * 2.0;
            [(1.0 - v).max(0.0), 1.0 - (v - 1.0).abs(), (v - 1.0).max(0.0)]
        };
        let names = ["min", "average", "max"];
        for (when, share) in [("young", 1.0 - old), ("old", old)] {
            for (m, mw) in names.iter().zip(stops(muscle)) {
                for (w, ww) in names.iter().zip(stops(weight)) {
                    let name = format!("macro/universal-{gender}-{when}-{m}muscle-{w}weight");
                    self.push(&mut points, &name, share * mw * ww);
                }
            }
            for (look, l) in ["african", "asian", "caucasian"].iter().zip(looks) {
                self.push(&mut points, &format!("macro/{look}-{gender}-{when}"), share * l);
            }
        }
        points
    }

    /// How much a shape moves each point, 0 to 1: a soft mask of a part.
    pub fn mask(&self, shape: &str) -> Vec<f32> {
        let mut out = vec![0.0; self.points.len()];
        if let Some(s) = self.shape(shape) {
            let far = |d: &V3| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let most = s.moves.iter().map(far).fold(1e-6, f32::max);
            for (i, d) in s.points.iter().zip(&s.moves) {
                out[usize::from(*i)] = far(d) / most;
            }
        }
        out
    }
}
