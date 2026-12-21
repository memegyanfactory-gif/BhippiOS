//! The modifier stack (task G3.5, acceptance C10; G4.26): mirror, array,
//! solidify, subdivision (Catmull–Clark, our own), bevel, boolean,
//! decimate, triangulate, wireframe, screw, displace, weld and shrinkwrap. A stack is evaluated top to bottom on a copy:
//! the base mesh is never changed. Saved as text, one modifier per line,
//! so reordering two modifiers changes only the order of their lines.

use std::cmp::Ordering;
use std::collections::{BTreeSet, BinaryHeap, HashMap};
use std::fmt;

use crate::boolean::{BoolOp, boolean};
use crate::carry::{self, Trace};
use crate::mesh::Mesh;
use crate::ops::{self, Axis, remove_face_pairs, remove_face_pairs_traced};
use crate::polys::{self, Polys, V3, add, cross, dot, length, normalize, scale, sub};

#[path = "modifier_extra.rs"]
mod extra;
pub use extra::noise;

/// One modifier and its settings.
#[derive(Debug, Clone, PartialEq)]
pub enum Modifier {
    Mirror {
        axis: Axis,
        merge: f64,
    },
    Array {
        count: u32,
        offset: V3,
        merge: f64,
    },
    Solidify {
        thickness: f64,
    },
    Subdivision {
        levels: u32,
    },
    Bevel {
        width: f64,
    },
    /// With another object of the scene, looked up by name when evaluated.
    Boolean {
        op: BoolOp,
        object: String,
    },
    /// Keeps about `ratio` of the triangles, taking away first what changes
    /// the shape least.
    Decimate {
        ratio: f64,
    },
    Triangulate,
    /// Every face becomes a frame of bars `thickness` wide and deep.
    Wireframe {
        thickness: f64,
    },
    /// Sweeps the open profile round `axis` (through the origin) by
    /// `degrees` in `steps`, rising `height` over the whole sweep.
    Screw {
        axis: Axis,
        degrees: f64,
        steps: u32,
        height: f64,
    },
    /// Moves each point along its normal by up to `strength`, by a smooth
    /// noise whose bumps are about `size` across.
    Displace {
        strength: f64,
        size: f64,
        seed: u32,
    },
    /// Merges points closer than `distance`.
    Weld {
        distance: f64,
    },
    /// Moves each point onto the nearest place of another object's
    /// surface, then `offset` out along that surface's normal.
    Shrinkwrap {
        object: String,
        offset: f64,
    },
}

/// Why the stack could not be evaluated or read.
#[derive(Debug, Clone, PartialEq)]
pub struct ModifierError {
    pub code: &'static str,
    /// The modifier's place in the stack (from 0), when known.
    pub index: Option<usize>,
    pub message: String,
}

impl fmt::Display for ModifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.index {
            Some(i) => write!(f, "modifier {i}: {}: {}", self.code, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

impl std::error::Error for ModifierError {}

fn err(code: &'static str, message: impl Into<String>) -> ModifierError {
    ModifierError { code, index: None, message: message.into() }
}

fn op_name(op: BoolOp) -> &'static str {
    match op {
        BoolOp::Union => "union",
        BoolOp::Difference => "difference",
        BoolOp::Intersection => "intersection",
    }
}

/// Every modifier and its settings, for checking text.
const MODIFIERS: &[(&str, &[&str])] = &[
    ("mirror", &["axis", "merge"]),
    ("array", &["count", "offset", "merge"]),
    ("solidify", &["thickness"]),
    ("subdivision", &["levels"]),
    ("bevel", &["width"]),
    ("boolean", &["op", "object"]),
    ("decimate", &["ratio"]),
    ("triangulate", &[]),
    ("wireframe", &["thickness"]),
    ("screw", &["axis", "degrees", "steps", "height"]),
    ("displace", &["strength", "size", "seed"]),
    ("weld", &["distance"]),
    ("shrinkwrap", &["object", "offset"]),
];

/// An object name as one word: spaces and the characters the text form uses
/// are written `%20` style.
fn write_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_whitespace() || c.is_control() || "[]=%,".contains(c) {
            let mut buf = [0; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn read_name(word: &str) -> Option<String> {
    let (b, mut out, mut i) = (word.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `; did you mean a, b?`, or nothing when no known name is close.
fn close_names<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> String {
    let close = crate::command::did_you_mean(name, known);
    if close.is_empty() { String::new() } else { format!("; did you mean {}?", close.join(", ")) }
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Modifier::Mirror { axis, merge } => {
                write!(f, "mirror axis={} merge={merge}", axis.name())
            }
            Modifier::Array { count, offset, merge } => write!(
                f,
                "array count={count} offset=[{}, {}, {}] merge={merge}",
                offset[0], offset[1], offset[2]
            ),
            Modifier::Solidify { thickness } => write!(f, "solidify thickness={thickness}"),
            Modifier::Subdivision { levels } => write!(f, "subdivision levels={levels}"),
            Modifier::Bevel { width } => write!(f, "bevel width={width}"),
            Modifier::Boolean { op, object } => {
                write!(f, "boolean op={} object={}", op_name(*op), write_name(object))
            }
            Modifier::Decimate { ratio } => write!(f, "decimate ratio={ratio}"),
            Modifier::Triangulate => f.write_str("triangulate"),
            Modifier::Wireframe { thickness } => write!(f, "wireframe thickness={thickness}"),
            Modifier::Screw { axis, degrees, steps, height } => write!(
                f,
                "screw axis={} degrees={degrees} steps={steps} height={height}",
                axis.name()
            ),
            Modifier::Displace { strength, size, seed } => {
                write!(f, "displace strength={strength} size={size} seed={seed}")
            }
            Modifier::Weld { distance } => write!(f, "weld distance={distance}"),
            Modifier::Shrinkwrap { object, offset } => {
                write!(f, "shrinkwrap object={} offset={offset}", write_name(object))
            }
        }
    }
}

impl Modifier {
    /// Reads one line written by `Display`.
    pub fn parse(line: &str) -> Result<Self, ModifierError> {
        let call =
            crate::command::Call::parse(line).map_err(|e| err("bad_modifier_text", e.message))?;
        let Some((_, settings)) = MODIFIERS.iter().find(|(n, _)| *n == call.name) else {
            let close = close_names(&call.name, MODIFIERS.iter().map(|(n, _)| *n));
            return Err(err(
                "unknown_modifier",
                format!("there is no modifier `{}`{close}", call.name),
            ));
        };
        for (i, (k, _)) in call.args.iter().enumerate() {
            if !settings.contains(&k.as_str()) {
                let close = close_names(k, settings.iter().copied());
                return Err(err(
                    "unknown_parameter",
                    format!("`{}` has no `{k}`{close}", call.name),
                ));
            }
            if call.args[..i].iter().any(|(o, _)| o == k) {
                return Err(err("repeated_parameter", format!("`{k}` is given twice")));
            }
        }
        let word = |k: &str| -> Result<String, ModifierError> {
            match call.args.iter().find(|(n, _)| n == k) {
                Some((_, crate::command::Value::Word(w))) => Ok(w.clone()),
                _ => Err(err("missing_parameter", format!("`{}` needs `{k}`", call.name))),
            }
        };
        let num = |k: &str| -> Result<f64, ModifierError> {
            word(k)?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| err("wrong_type", format!("`{k}` must be a number")))
        };
        Ok(match call.name.as_str() {
            "mirror" => Modifier::Mirror {
                axis: Axis::parse(&word("axis")?)
                    .ok_or_else(|| err("wrong_type", "axis is x, y or z"))?,
                merge: num("merge")?,
            },
            "array" => {
                let offset = match call.args.iter().find(|(n, _)| n == "offset") {
                    Some((_, crate::command::Value::List(l))) if l.len() == 3 => {
                        let mut o = [0.0; 3];
                        for (o, w) in o.iter_mut().zip(l) {
                            *o = w
                                .parse::<f64>()
                                .ok()
                                .filter(|v| v.is_finite())
                                .ok_or_else(|| err("wrong_type", "offset is [x, y, z]"))?;
                        }
                        o
                    }
                    _ => return Err(err("missing_parameter", "`array` needs `offset=[x, y, z]`")),
                };
                Modifier::Array {
                    count: word("count")?
                        .parse()
                        .map_err(|_| err("wrong_type", "count is a whole number"))?,
                    offset,
                    merge: num("merge")?,
                }
            }
            "solidify" => Modifier::Solidify { thickness: num("thickness")? },
            "subdivision" => Modifier::Subdivision {
                levels: word("levels")?
                    .parse()
                    .map_err(|_| err("wrong_type", "levels is a whole number"))?,
            },
            "bevel" => Modifier::Bevel { width: num("width")? },
            "boolean" => Modifier::Boolean {
                op: match word("op")?.as_str() {
                    "union" => BoolOp::Union,
                    "difference" => BoolOp::Difference,
                    "intersection" => BoolOp::Intersection,
                    _ => return Err(err("wrong_type", "op is union, difference or intersection")),
                },
                object: read_name(&word("object")?)
                    .ok_or_else(|| err("wrong_type", "object is a name"))?,
            },
            "decimate" => Modifier::Decimate { ratio: num("ratio")? },
            "triangulate" => Modifier::Triangulate,
            "wireframe" => Modifier::Wireframe { thickness: num("thickness")? },
            "screw" => Modifier::Screw {
                axis: Axis::parse(&word("axis")?)
                    .ok_or_else(|| err("wrong_type", "axis is x, y or z"))?,
                degrees: num("degrees")?,
                steps: word("steps")?
                    .parse()
                    .map_err(|_| err("wrong_type", "steps is a whole number"))?,
                height: num("height")?,
            },
            "displace" => Modifier::Displace {
                strength: num("strength")?,
                size: num("size")?,
                seed: word("seed")?
                    .parse()
                    .map_err(|_| err("wrong_type", "seed is a whole number"))?,
            },
            "weld" => Modifier::Weld { distance: num("distance")? },
            "shrinkwrap" => Modifier::Shrinkwrap {
                object: read_name(&word("object")?)
                    .ok_or_else(|| err("wrong_type", "object is a name"))?,
                offset: num("offset")?,
            },
            other => unreachable!("modifier `{other}` is listed but not read"),
        })
    }

    /// The modifier applied to one mesh.
    pub fn apply(
        &self,
        mesh: &Mesh,
        objects: &HashMap<String, Mesh>,
    ) -> Result<Mesh, ModifierError> {
        self.run(mesh, objects, false).map(|r| r.0)
    }

    /// The result and, when `trace` is asked for and this modifier keeps
    /// faces' identity, where each result face came from (see
    /// [`crate::carry`]): result faces in order onto `mesh`'s in order.
    pub(crate) fn run(
        &self,
        mesh: &Mesh,
        objects: &HashMap<String, Mesh>,
        trace: bool,
    ) -> Result<(Mesh, Option<Trace>), ModifierError> {
        let (p, map) = Polys::from_mesh(mesh);
        let built = |p: &Polys| p.to_mesh().map_err(|e| err("result_not_manifold", e.to_string()));
        let mut t = trace.then(|| carry::identity(&p));
        let with = |m: Mesh, t: Option<Trace>| Ok((m, t));
        match self {
            Modifier::Mirror { axis, merge } => {
                let q = ops::mirror_traced(&p, *axis, *merge, t.as_mut());
                with(built(&q)?, t)
            }
            Modifier::Array { count, offset, merge } => {
                if *count == 0 || *count > 10_000 {
                    return Err(err("bad_value", "count must be 1 to 10000"));
                }
                let mut out = Polys::new();
                let one = t.take();
                for i in 0..*count {
                    let mut c = p.clone();
                    let d = scale(*offset, f64::from(i));
                    c.map_points(|q| add(q, d));
                    out.append(&c);
                    if let Some(o) = &one {
                        t.get_or_insert_with(Vec::new).extend(o.iter().cloned());
                    }
                }
                if *merge > 0.0 {
                    out.weld_traced(*merge, t.as_mut());
                    remove_face_pairs_traced(&mut out, t.as_mut());
                    out.drop_unused();
                }
                with(built(&out)?, t)
            }
            Modifier::Solidify { thickness } => {
                with(built(&solidify(mesh, &p, *thickness, t.as_mut())?)?, t)
            }
            Modifier::Subdivision { levels } => {
                if *levels > 6 {
                    return Err(err("bad_value", "levels must be 0 to 6"));
                }
                // Creased edges stay sharp (G4.23).
                let mut creases = crate::edges::crease_map(mesh, &map);
                let mut q = p;
                for _ in 0..*levels {
                    if let Some(tr) = &mut t {
                        *tr = carry::compose(tr, &carry::catmull_clark_step(&q));
                    }
                    (q, creases) = catmull_clark_creased(&q, &creases);
                }
                with(built(&q)?, t)
            }
            Modifier::Bevel { width } => {
                let all: Vec<_> = mesh.edges().collect();
                let m = ops::bevel_edges(mesh, &all, *width).map_err(|e| err(e.code, e.message))?;
                let t = t.and_then(|_| carry::nearest_faces(&p, &Polys::from_mesh(&m).0));
                with(m, t)
            }
            Modifier::Boolean { op, object } => {
                let Some(other) = objects.get(object) else {
                    let close = close_names(object, objects.keys().map(String::as_str));
                    return Err(err(
                        "unknown_object",
                        format!("there is no object `{object}`{close}"),
                    ));
                };
                with(boolean(mesh, other, *op).map_err(|e| err(e.code, e.message))?, None)
            }
            Modifier::Decimate { ratio } => {
                if !(*ratio > 0.0 && *ratio <= 1.0) {
                    return Err(err("bad_value", "ratio must be above 0 and at most 1"));
                }
                with(built(&decimate(&triangulate(&p), *ratio))?, None)
            }
            Modifier::Triangulate => {
                let t = t.map(|_| carry::triangulate_step(&p));
                with(built(&triangulate(&p))?, t)
            }
            Modifier::Wireframe { thickness } => {
                let ring = extra::frames(&p, *thickness)?;
                let ring_mesh = built(&ring)?;
                let (rp, _) = Polys::from_mesh(&ring_mesh);
                // Where bars meet square on, their inner skin has no area:
                // its points fall together and it goes.
                let mut q = solidify(&ring_mesh, &rp, *thickness, None)?;
                q.weld(thickness * 1e-6);
                remove_face_pairs(&mut q);
                q.drop_unused();
                with(built(&q)?, None)
            }
            Modifier::Screw { axis, degrees, steps, height } => {
                with(built(&extra::screw(&p, *axis, *degrees, *steps, *height)?)?, None)
            }
            // These move points only: every face stays itself.
            Modifier::Displace { strength, size, seed } => {
                with(built(&extra::displace(&p, *strength, *size, *seed)?)?, t)
            }
            Modifier::Weld { distance } => {
                if !(distance.is_finite() && *distance >= 0.0) {
                    return Err(err("bad_value", "distance must be 0 or more"));
                }
                let mut q = p;
                q.weld_traced(*distance, t.as_mut());
                remove_face_pairs_traced(&mut q, t.as_mut());
                q.drop_unused();
                with(built(&q)?, t)
            }
            Modifier::Shrinkwrap { object, offset } => {
                let Some(target) = objects.get(object) else {
                    let close = close_names(object, objects.keys().map(String::as_str));
                    return Err(err(
                        "unknown_object",
                        format!("there is no object `{object}`{close}"),
                    ));
                };
                with(built(&extra::shrinkwrap(&p, target, *offset)?)?, t)
            }
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Modifier::Mirror { .. } => "mirror",
            Modifier::Array { .. } => "array",
            Modifier::Solidify { .. } => "solidify",
            Modifier::Subdivision { .. } => "subdivision",
            Modifier::Bevel { .. } => "bevel",
            Modifier::Boolean { .. } => "boolean",
            Modifier::Decimate { .. } => "decimate",
            Modifier::Triangulate => "triangulate",
            Modifier::Wireframe { .. } => "wireframe",
            Modifier::Screw { .. } => "screw",
            Modifier::Displace { .. } => "displace",
            Modifier::Weld { .. } => "weld",
            Modifier::Shrinkwrap { .. } => "shrinkwrap",
        }
    }

    /// The values' ranges, without a mesh: what [`Modifier::apply`] would
    /// refuse whatever the shape.
    pub fn check(&self) -> Result<(), ModifierError> {
        let bad = |ok: bool, why: &str| if ok { Ok(()) } else { Err(err("bad_value", why)) };
        match self {
            Modifier::Mirror { merge, .. } => bad(*merge >= 0.0, "merge must be 0 or more"),
            Modifier::Array { count, merge, .. } => {
                bad((1..=10_000).contains(count), "count must be 1 to 10000")?;
                bad(*merge >= 0.0, "merge must be 0 or more")
            }
            Modifier::Solidify { thickness } => {
                bad(*thickness != 0.0, "thickness must be a number other than 0")
            }
            Modifier::Subdivision { levels } => bad(*levels <= 6, "levels must be 0 to 6"),
            Modifier::Bevel { width } => bad(*width > 0.0, "width must be above 0"),
            Modifier::Boolean { object, .. } | Modifier::Shrinkwrap { object, .. } => {
                bad(!object.is_empty(), "object needs a name")
            }
            Modifier::Decimate { ratio } => {
                bad(*ratio > 0.0 && *ratio <= 1.0, "ratio must be above 0 and at most 1")
            }
            Modifier::Triangulate => Ok(()),
            Modifier::Wireframe { thickness } => bad(*thickness > 0.0, "thickness must be above 0"),
            Modifier::Screw { degrees, steps, height, .. } => {
                bad(
                    *degrees != 0.0 && degrees.abs() <= 3600.0,
                    "degrees must be other than 0 and at most 3600 either way",
                )?;
                bad((1..=1024).contains(steps), "steps must be 1 to 1024")?;
                bad(
                    degrees.abs() <= 360.0 + 1e-9 || *height != 0.0,
                    "more than one turn needs a height, or it runs into itself",
                )
            }
            Modifier::Displace { size, .. } => bad(*size > 0.0, "size must be above 0"),
            Modifier::Weld { distance } => bad(*distance >= 0.0, "distance must be 0 or more"),
        }
    }

    /// The other object it reads, for boolean and shrinkwrap.
    pub fn object(&self) -> Option<&str> {
        match self {
            Modifier::Boolean { object, .. } | Modifier::Shrinkwrap { object, .. } => Some(object),
            _ => None,
        }
    }

    /// Every modifier's name, in the order a menu lists them.
    pub fn names() -> impl Iterator<Item = &'static str> {
        MODIFIERS.iter().map(|(n, _)| *n)
    }
}

/// One modifier of a model's stack and whether it is switched on (G4.26).
/// The model keeps these on its mesh ([`Mesh::modifiers`]); the
/// `modifier_*` commands change them, so they are saved and replayed with
/// the rest of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub modifier: Modifier,
    pub on: bool,
}

/// The result of the switched-on layers in turn on a copy of `base`. An
/// error names the layer's place in the whole list (switched-off ones
/// counted). The result carries no layers of its own.
pub fn evaluate_layers(
    base: &Mesh,
    layers: &[Layer],
    objects: &HashMap<String, Mesh>,
) -> Result<Mesh, ModifierError> {
    if !base.marks.is_empty() {
        // Marks go along (sharp edges shade the result too).
        return carry::evaluate_traced(base, layers, objects).map(|r| r.0);
    }
    let mut m = base.clone();
    m.modifiers.clear();
    for (i, layer) in layers.iter().enumerate().filter(|(_, l)| l.on) {
        m = layer.modifier.apply(&m, objects).map_err(|mut e| {
            e.index = Some(i);
            e
        })?;
    }
    Ok(m)
}

/// A list of modifiers, applied in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stack {
    pub modifiers: Vec<Modifier>,
}

impl Stack {
    /// The result of every modifier in turn on a copy of `base`.
    pub fn evaluate(
        &self,
        base: &Mesh,
        objects: &HashMap<String, Mesh>,
    ) -> Result<Mesh, ModifierError> {
        let mut m = base.clone();
        for (i, md) in self.modifiers.iter().enumerate() {
            m = md.apply(&m, objects).map_err(|mut e| {
                e.index = Some(i);
                e
            })?;
        }
        Ok(m)
    }

    /// One line per modifier.
    pub fn to_text(&self) -> String {
        self.modifiers.iter().map(|m| format!("{m}\n")).collect()
    }

    pub fn from_text(text: &str) -> Result<Self, ModifierError> {
        let mut modifiers = Vec::new();
        for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            modifiers.push(Modifier::parse(line).map_err(|mut e| {
                e.index = Some(i);
                e
            })?);
        }
        Ok(Self { modifiers })
    }
}

// ----- solidify -----

/// A second skin `thickness` inside the first (outside when below 0),
/// joined along the borders. At a corner the point moves further than the
/// thickness, so the walls on each side are that thick.
fn solidify(
    mesh: &Mesh,
    p: &Polys,
    thickness: f64,
    mut tr: Option<&mut Trace>,
) -> Result<Polys, ModifierError> {
    if !(thickness.is_finite() && thickness != 0.0) {
        return Err(err("bad_value", "thickness must be a number other than 0"));
    }
    let n = p.points.len() as u32;
    let mut normals = vec![[0.0; 3]; p.points.len()];
    for f in &p.faces {
        let fnrm = normalize(p.face_normal(f));
        for &i in f {
            normals[i as usize] = add(normals[i as usize], fnrm);
        }
    }
    for n in &mut normals {
        *n = normalize(*n);
    }
    // How much each point's direction leans from its faces' normals.
    let mut lean = vec![(0.0, 0u32); p.points.len()];
    for f in &p.faces {
        let fnrm = normalize(p.face_normal(f));
        for &i in f {
            let l = &mut lean[i as usize];
            *l = (l.0 + dot(normals[i as usize], fnrm), l.1 + 1);
        }
    }
    let mut out = p.clone();
    for (i, q) in p.points.iter().enumerate() {
        let cos = if lean[i].1 == 0 { 1.0 } else { lean[i].0 / f64::from(lean[i].1) };
        out.points.push(sub(*q, scale(normals[i], thickness / cos.max(0.25))));
    }
    for f in &p.faces {
        out.faces.push(f.iter().rev().map(|i| i + n).collect());
    }
    if let Some(t) = tr.as_deref_mut() {
        let inner: Vec<_> = t.iter().map(carry::FaceTr::reversed).collect();
        t.extend(inner);
    }
    // Rims along the borders.
    let (_, map) = Polys::from_mesh(mesh);
    let dense: HashMap<u32, u32> = mesh.faces().enumerate().map(|(i, f)| (f.0, i as u32)).collect();
    for e in mesh.edges().filter(|&e| mesh.is_border_edge(e)) {
        let h =
            [e.half(0), e.half(1)].into_iter().find(|&h| mesh.is_border_half(h)).expect("border");
        let (a, b) = (map[mesh.from(h).index()], map[mesh.to(h).index()]);
        // The border half runs a → b with no face; the rim quad uses it.
        out.faces.push(vec![a, b, b + n, a + n]);
        // The rim lies on the face across: a thin strip along its edge.
        if let Some(t) = tr.as_deref_mut() {
            let face = mesh.face(h.twin()).map_or(0, |f| dense[&f.0]);
            let at = |q: u32| p.faces[face as usize].iter().position(|&x| x == q).unwrap_or(0);
            let (ka, kb) = (at(a) as u32, at(b) as u32);
            t.push(carry::FaceTr {
                origin: face,
                corners: vec![vec![(ka, 1.0)], vec![(kb, 1.0)], vec![(kb, 1.0)], vec![(ka, 1.0)]],
            });
        }
    }
    if thickness < 0.0 {
        out.flip();
        if let Some(t) = tr {
            t.iter_mut().for_each(|f| f.corners.reverse());
        }
    }
    Ok(out)
}

// ----- subdivision -----

/// One level of Catmull–Clark: every face becomes quads; border edges and
/// corners follow the usual crease rules, so open meshes keep their edge.
pub fn catmull_clark(p: &Polys) -> Polys {
    catmull_clark_creased(p, &HashMap::new()).0
}

/// Catmull–Clark that keeps creased edges (G4.23): `creases` gives the
/// sharpness of edges by point pair, smaller index first (infinite for a
/// fully sharp edge, see [`crate::edges::sharpness`]). A sharpness of 1 or
/// more keeps the edge sharp at this level; below 1 it blends between
/// smooth and sharp. Returns the next level's creases, each one level
/// softer. With no creases the result is plain [`catmull_clark`].
pub fn catmull_clark_creased(
    p: &Polys,
    creases: &HashMap<(u32, u32), f64>,
) -> (Polys, HashMap<(u32, u32), f64>) {
    let np = p.points.len();
    let mut out = Polys::new();
    // Face points.
    let face_pt: Vec<V3> = p.faces.iter().map(|f| p.centroid(f)).collect();
    // Edges: key (min, max) → faces.
    let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (fi, f) in p.faces.iter().enumerate() {
        for (i, &a) in f.iter().enumerate() {
            let b = f[(i + 1) % f.len()];
            edge_faces.entry((a.min(b), a.max(b))).or_default().push(fi);
        }
    }
    let mut edge_keys: Vec<(u32, u32)> = edge_faces.keys().copied().collect();
    edge_keys.sort();
    let mut edge_pt: HashMap<(u32, u32), V3> = HashMap::new();
    for &k in &edge_keys {
        let fs = &edge_faces[&k];
        let mid = scale(add(p.p(k.0), p.p(k.1)), 0.5);
        let q = if fs.len() == 2 {
            let smooth =
                scale(add(add(p.p(k.0), p.p(k.1)), add(face_pt[fs[0]], face_pt[fs[1]])), 0.25);
            match creases.get(&k) {
                Some(&c) if c >= 1.0 => mid,
                Some(&c) if c > 0.0 => add(scale(smooth, 1.0 - c), scale(mid, c)),
                _ => smooth,
            }
        } else {
            mid
        };
        edge_pt.insert(k, q);
    }
    // Vertex points.
    let mut v_faces = vec![Vec::new(); np];
    let mut v_edges: Vec<Vec<(u32, u32)>> = vec![Vec::new(); np];
    for (fi, f) in p.faces.iter().enumerate() {
        for &i in f {
            v_faces[i as usize].push(fi);
        }
    }
    for &k in &edge_keys {
        v_edges[k.0 as usize].push(k);
        v_edges[k.1 as usize].push(k);
    }
    for i in 0..np {
        let pos = p.points[i];
        let border: Vec<(u32, u32)> =
            v_edges[i].iter().copied().filter(|k| edge_faces[k].len() != 2).collect();
        let q = if v_faces[i].is_empty() {
            pos
        } else if !border.is_empty() {
            if border.len() == 2 {
                let mids: V3 = border
                    .iter()
                    .fold([0.0; 3], |acc, k| add(acc, scale(add(p.p(k.0), p.p(k.1)), 0.5)));
                add(scale(pos, 0.5), scale(mids, 0.25))
            } else {
                pos
            }
        } else {
            let n = v_faces[i].len() as f64;
            let f_avg =
                scale(v_faces[i].iter().fold([0.0; 3], |a, &f| add(a, face_pt[f])), 1.0 / n);
            let e_avg = scale(
                v_edges[i]
                    .iter()
                    .fold([0.0; 3], |a, k| add(a, scale(add(p.p(k.0), p.p(k.1)), 0.5))),
                1.0 / v_edges[i].len() as f64,
            );
            let smooth = scale(add(add(f_avg, scale(e_avg, 2.0)), scale(pos, n - 3.0)), 1.0 / n);
            let sharp: Vec<((u32, u32), f64)> = v_edges[i]
                .iter()
                .filter_map(|k| creases.get(k).filter(|c| **c > 0.0).map(|c| (*k, *c)))
                .collect();
            if sharp.len() < 2 {
                smooth
            } else {
                // Two creased edges: the crease rule; more: a corner.
                let hard = if sharp.len() == 2 {
                    let other = |k: (u32, u32)| p.p(if k.0 as usize == i { k.1 } else { k.0 });
                    add(scale(pos, 0.75), scale(add(other(sharp[0].0), other(sharp[1].0)), 0.125))
                } else {
                    pos
                };
                let c = sharp.iter().map(|s| s.1).sum::<f64>() / sharp.len() as f64;
                if c >= 1.0 { hard } else { add(scale(smooth, 1.0 - c), scale(hard, c)) }
            }
        };
        out.add_point(q);
    }
    let mut e_index: HashMap<(u32, u32), u32> = HashMap::new();
    for &k in &edge_keys {
        e_index.insert(k, out.add_point(edge_pt[&k]));
    }
    for (fi, f) in p.faces.iter().enumerate() {
        let c = out.add_point(face_pt[fi]);
        let n = f.len();
        for i in 0..n {
            let (prev, cur, next) = (f[(i + n - 1) % n], f[i], f[(i + 1) % n]);
            let e_in = e_index[&(prev.min(cur), prev.max(cur))];
            let e_out = e_index[&(cur.min(next), cur.max(next))];
            out.faces.push(vec![cur, e_out, c, e_in]);
        }
    }
    let mut next = HashMap::new();
    for (k, c) in creases {
        let Some(&m) = e_index.get(k) else { continue };
        let softer = if c.is_infinite() { *c } else { c - 1.0 };
        if softer > 0.0 {
            next.insert((k.0.min(m), k.0.max(m)), softer);
            next.insert((k.1.min(m), k.1.max(m)), softer);
        }
    }
    (out, next)
}

// ----- triangulate -----

/// Every face cut into triangles.
pub fn triangulate(p: &Polys) -> Polys {
    let faces = p.faces.iter().flat_map(|f| polys::triangles(&p.points, f)).map(Vec::from);
    Polys { points: p.points.clone(), faces: faces.collect() }
}

// ----- decimate -----

/// The sum of squared distances to a set of planes, each with a weight
/// (Garland and Heckbert 1997): `xᵀAx + 2bᵀx + c`.
#[derive(Clone, Copy, Default)]
struct Quadric {
    /// The upper half of A: xx, xy, xz, yy, yz, zz.
    a: [f64; 6],
    b: V3,
    c: f64,
}

impl Quadric {
    fn add_plane(&mut self, n: V3, d: f64, w: f64) {
        let m = [n[0] * n[0], n[0] * n[1], n[0] * n[2], n[1] * n[1], n[1] * n[2], n[2] * n[2]];
        for (a, m) in self.a.iter_mut().zip(m) {
            *a += m * w;
        }
        self.b = add(self.b, scale(n, d * w));
        self.c += d * d * w;
    }
    fn sum(&self, o: &Self) -> Self {
        let mut a = self.a;
        for (x, y) in a.iter_mut().zip(o.a) {
            *x += y;
        }
        Self { a, b: add(self.b, o.b), c: self.c + o.c }
    }
    fn rows(&self) -> [V3; 3] {
        let a = &self.a;
        [[a[0], a[1], a[2]], [a[1], a[3], a[4]], [a[2], a[4], a[5]]]
    }
    fn error(&self, q: V3) -> f64 {
        let ax = self.rows().map(|r| dot(r, q));
        (dot(ax, q) + 2.0 * dot(self.b, q) + self.c).max(0.0)
    }
    /// The point with the least error, when the planes pin one down.
    fn best(&self) -> Option<V3> {
        let [x, y, z] = self.rows();
        let det = dot(x, cross(y, z));
        let size = x[0] + y[1] + z[2];
        if det.abs() < 1e-4 * size * size * size {
            return None;
        }
        let s = add(
            add(scale(cross(y, z), self.b[0]), scale(cross(z, x), self.b[1])),
            scale(cross(x, y), self.b[2]),
        );
        Some(scale(s, -1.0 / det))
    }
}

/// An edge that could be collapsed: the cost, its ends, how often each end
/// had changed when the cost was worked out, and where the point goes.
struct Cand {
    cost: f64,
    ends: (u32, u32),
    seen: (u32, u32),
    to: V3,
}
impl PartialEq for Cand {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Cand {}
impl PartialOrd for Cand {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
/// The cheapest is the greatest, so the heap gives it first.
impl Ord for Cand {
    fn cmp(&self, o: &Self) -> Ordering {
        o.cost.total_cmp(&self.cost).then(o.ends.cmp(&self.ends)).then(o.seen.cmp(&self.seen))
    }
}

struct Decimator {
    pts: Vec<V3>,
    tris: Vec<Option<[u32; 3]>>,
    /// The triangles round each point.
    round: Vec<BTreeSet<usize>>,
    quadrics: Vec<Quadric>,
    border: Vec<bool>,
    changed: Vec<u32>,
    heap: BinaryHeap<Cand>,
}

impl Decimator {
    fn neighbours(&self, v: u32) -> BTreeSet<u32> {
        let tris = self.round[v as usize].iter();
        tris.flat_map(|&t| self.tris[t].expect("live")).filter(|&w| w != v).collect()
    }

    fn offer(&mut self, a: u32, b: u32) {
        let (a, b) = (a.min(b), a.max(b));
        let (i, j) = (a as usize, b as usize);
        let q = self.quadrics[i].sum(&self.quadrics[j]);
        let (pa, pb) = (self.pts[i], self.pts[j]);
        let options = match (self.border[i], self.border[j]) {
            (true, false) => vec![pa],
            (false, true) => vec![pb],
            _ => {
                let near = |x: &V3| length(sub(*x, pa)) <= 2.0 * length(sub(pb, pa));
                let mut o = vec![scale(add(pa, pb), 0.5), pa, pb];
                o.extend(q.best().filter(near));
                o
            }
        };
        let to = options.into_iter().min_by(|x, y| q.error(*x).total_cmp(&q.error(*y)));
        let to = to.expect("an option");
        // On flat parts every place is as good: the shortest edge goes first.
        let d = sub(pa, pb);
        let cost = q.error(to) + 1e-9 * dot(d, d) * dot(d, d);
        let seen = (self.changed[i], self.changed[j]);
        self.heap.push(Cand { cost, ends: (a, b), seen, to });
    }

    /// Whether the edge can go without pinching the surface or turning a
    /// triangle over.
    fn allowed(&self, a: u32, b: u32, to: V3, shared: &[usize]) -> bool {
        let (na, nb) = (self.neighbours(a), self.neighbours(b));
        let both_border = self.border[a as usize] && self.border[b as usize];
        if shared.len() != if both_border { 1 } else { 2 }
            || na.intersection(&nb).count() != shared.len()
            || na.union(&nb).count() <= 2 + shared.len()
        {
            return false;
        }
        self.round[a as usize].union(&self.round[b as usize]).all(|t| {
            if shared.contains(t) {
                return true;
            }
            let tri = self.tris[*t].expect("live");
            let before = tri.map(|v| self.pts[v as usize]);
            let after = tri.map(|v| if v == a || v == b { to } else { self.pts[v as usize] });
            let n = |p: [V3; 3]| cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let (n0, n1) = (n(before), n(after));
            length(n1) > 1e-6 * length(n0) && dot(normalize(n0), normalize(n1)) > 0.2
        })
    }
}

/// Collapses the edges of a triangle mesh that change its shape least
/// (quadric error) until about `ratio` of the triangles are left. Borders
/// only collapse along themselves, so an open mesh keeps its outline.
pub fn decimate(p: &Polys, ratio: f64) -> Polys {
    let n = p.points.len();
    let mut d = Decimator {
        pts: p.points.clone(),
        tris: p.faces.iter().map(|f| Some([f[0], f[1], f[2]])).collect(),
        round: vec![BTreeSet::new(); n],
        quadrics: vec![Quadric::default(); n],
        border: vec![false; n],
        changed: vec![0; n],
        heap: BinaryHeap::new(),
    };
    let directed = p.directed_edges();
    let mut edges = BTreeSet::new();
    for (i, f) in p.faces.iter().enumerate() {
        let area = p.face_normal(f);
        let normal = normalize(area);
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            edges.insert((a.min(b), a.max(b)));
            d.round[a as usize].insert(i);
            d.quadrics[a as usize].add_plane(normal, -dot(normal, p.p(a)), length(area));
            if !directed.contains_key(&(b, a)) {
                // A wall along the border holds it in place.
                let along = sub(p.p(b), p.p(a));
                let wall = normalize(cross(along, normal));
                let weight = 10.0 * dot(along, along);
                for v in [a, b] {
                    d.border[v as usize] = true;
                    d.quadrics[v as usize].add_plane(wall, -dot(wall, p.p(a)), weight);
                }
            }
        }
    }
    for (a, b) in edges {
        d.offer(a, b);
    }
    let target = ((p.faces.len() as f64) * ratio).round() as usize;
    let mut alive = p.faces.len();
    while alive > target {
        let Some(Cand { ends: (a, b), seen, to, .. }) = d.heap.pop() else { break };
        let (i, j) = (a as usize, b as usize);
        if seen != (d.changed[i], d.changed[j]) {
            continue; // Worked out before an end moved.
        }
        let shared: Vec<usize> = d.round[i].intersection(&d.round[j]).copied().collect();
        if !d.allowed(a, b, to, &shared) {
            continue;
        }
        for &t in &shared {
            for v in d.tris[t].expect("live") {
                d.round[v as usize].remove(&t);
            }
            d.tris[t] = None;
            alive -= 1;
        }
        for t in std::mem::take(&mut d.round[j]) {
            for v in d.tris[t].as_mut().expect("live") {
                if *v == b {
                    *v = a;
                }
            }
            d.round[i].insert(t);
        }
        d.pts[i] = to;
        d.quadrics[i] = d.quadrics[i].sum(&d.quadrics[j]);
        d.border[i] |= d.border[j];
        d.changed[i] += 1;
        d.changed[j] += 1;
        for w in d.neighbours(a) {
            d.offer(a, w);
        }
    }
    let faces = d.tris.into_iter().flatten().map(Vec::from).collect();
    let mut out = Polys { points: d.pts, faces };
    out.drop_unused();
    out
}
