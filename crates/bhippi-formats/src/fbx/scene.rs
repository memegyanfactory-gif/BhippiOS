//! From the node tree to a scene: objects and their connections, mesh
//! geometry (FBX 7 `Geometry` objects, FBX 6 meshes inside `Model`), node
//! transforms (translation, rotation with its order, pre/post rotation,
//! pivots and offsets, geometric transforms), the file's axes and unit,
//! materials and their textures (files beside the FBX or embedded).

use std::collections::HashMap;
use std::path::Path;

use super::node::{Node, Value};
use crate::model::{Material, Mesh, Model, Morph, MorphChannel, MorphShape, Skin, TextureSource};

pub(super) type M4 = [[f64; 4]; 4];
/// Animated property values per model key ("Lcl Translation" and so on).
pub(super) type Overrides = HashMap<String, HashMap<String, Vec<Value>>>;
pub(super) const IDENTITY: M4 = I4;
const I4: M4 = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];

/// One object of the `Objects` section.
pub(super) struct Object<'a> {
    pub class: &'a str,
    pub name: String,
    pub subtype: String,
    pub node: &'a Node,
}

pub(super) struct Scene<'a> {
    pub objects: HashMap<String, Object<'a>>,
    /// Object keys in file order.
    pub order: Vec<String>,
    /// (child, parent, property) in file order.
    pub links: Vec<(String, String, Option<String>)>,
    pub root: &'a Node,
    /// FBX 5 and older: transform values per model key from the take.
    legacy: HashMap<String, HashMap<String, Vec<Value>>>,
    /// FBX 7 property templates (`Definitions`): defaults per object class.
    templates: HashMap<String, HashMap<String, Vec<Value>>>,
    /// Keys given to a second object with the same id or name → the key
    /// in the file, which connections use.
    alias: HashMap<String, String>,
}

/// `Definitions` → `ObjectType: "Model"` → `PropertyTemplate` →
/// `Properties70`: the values objects of that class have unless they set
/// their own.
fn templates(root: &Node) -> HashMap<String, HashMap<String, Vec<Value>>> {
    let mut out = HashMap::new();
    let Some(defs) = root.child("Definitions") else { return out };
    for ty in defs.children_named("ObjectType") {
        let Some(class) = ty.values.first().and_then(Value::as_str) else { continue };
        if let Some(t) = ty.child("PropertyTemplate") {
            out.insert(class.to_string(), props(t));
        }
    }
    out
}

/// FBX 5 and older: the current take's `Default` values of each model's
/// translation, rotation and scaling channels, as properties.
fn take_defaults(
    root: &Node,
    by_name: &HashMap<String, String>,
) -> HashMap<String, HashMap<String, Vec<Value>>> {
    let mut out = HashMap::new();
    // Models' own (non-take) channels first, then the current take's, which
    // override them.
    let mut sources: Vec<(&str, &Node)> = Vec::new();
    for model in root.children_named("Model") {
        if let Some(name) = model.values.first().and_then(Value::as_str) {
            sources.push((name, model));
        }
    }
    if let Some(takes) = root.child("Takes") {
        let current = takes.child_str("Current").unwrap_or("");
        let take = takes
            .children_named("Take")
            .find(|t| t.values.first().and_then(Value::as_str) == Some(current))
            .or_else(|| takes.child("Take"));
        if let Some(take) = take {
            for model in take.children_named("Model") {
                if let Some(name) = model.values.first().and_then(Value::as_str) {
                    sources.push((name, model));
                }
            }
        }
    }
    for (name, model) in sources {
        let Some(key) = by_name.get(&clean_name(name)) else { continue };
        let Some(transform) = model
            .children_named("Channel")
            .find(|c| c.values.first().and_then(Value::as_str) == Some("Transform"))
        else {
            continue;
        };
        let mut props = HashMap::new();
        for (channel, prop) in
            [("T", "Lcl Translation"), ("R", "Lcl Rotation"), ("S", "Lcl Scaling")]
        {
            let Some(c) = transform
                .children_named("Channel")
                .find(|c| c.values.first().and_then(Value::as_str) == Some(channel))
            else {
                continue;
            };
            let default = if channel == "S" { 1.0 } else { 0.0 };
            let axis = |a: &str| {
                c.children_named("Channel")
                    .find(|x| x.values.first().and_then(Value::as_str) == Some(a))
                    .and_then(|x| x.child_value("Default"))
                    .and_then(Value::as_f64)
                    .unwrap_or(default)
            };
            props.insert(
                prop.to_string(),
                vec![Value::Float(axis("X")), Value::Float(axis("Y")), Value::Float(axis("Z"))],
            );
        }
        out.entry(key.clone()).or_insert_with(HashMap::new).extend(props);
    }
    out
}

/// "Name\0\x01Class" (binary) or "Class::Name" (ASCII) → "Name".
pub(super) fn clean_name(raw: &str) -> String {
    if let Some(i) = raw.find("\u{0}\u{1}") {
        return raw[..i].to_string();
    }
    match raw.find("::") {
        Some(i) => raw[i + 2..].to_string(),
        None => raw.to_string(),
    }
}

/// An object key from a value: an id number, or (FBX 6) the full name.
fn key_of(v: &Value) -> Option<String> {
    match v {
        Value::Int(i) => Some(i.to_string()),
        Value::String(s) => Some(s.clone()),
        Value::Float(f) => Some((*f as i64).to_string()),
        _ => None,
    }
}

impl<'a> Scene<'a> {
    pub fn new(root: &'a Node) -> Self {
        let mut objects = HashMap::new();
        let mut order = Vec::new();
        let mut alias = HashMap::new();
        // FBX 7 and 6 keep objects in `Objects`; FBX 5 and older write
        // models, materials and textures at the top level.
        let mut sources: Vec<&Node> = Vec::new();
        if let Some(section) = root.child("Objects") {
            sources.extend(section.children.iter());
        }
        sources.extend(
            root.children
                .iter()
                .filter(|n| matches!(n.name.as_str(), "Model" | "Material" | "Texture" | "Video")),
        );
        {
            for node in sources {
                let Some(first) = node.values.first() else { continue };
                // FBX 7: id, name, subtype. FBX 6: name, subtype.
                let (key, name, subtype) = match first {
                    Value::String(s) => (s.clone(), clean_name(s), node.values.get(1)),
                    _ => (
                        key_of(first).unwrap_or_default(),
                        node.values
                            .get(1)
                            .and_then(Value::as_str)
                            .map(clean_name)
                            .unwrap_or_default(),
                        node.values.get(2),
                    ),
                };
                let subtype = subtype.and_then(Value::as_str).unwrap_or("").to_string();
                // Two objects with one id or name are both kept; connections
                // name the first.
                let base = key.clone();
                let mut key = key;
                let mut n = 1;
                while objects.contains_key(&key) {
                    n += 1;
                    key = format!("{base}\u{0}{n}");
                }
                if key != base {
                    alias.insert(key.clone(), base);
                }
                order.push(key.clone());
                objects.insert(key, Object { class: &node.name, name, subtype, node });
            }
        }
        let mut links = Vec::new();
        if let Some(section) = root.child("Connections") {
            for c in &section.children {
                if c.name != "C" && c.name != "Connect" {
                    continue;
                }
                let kind = c.values.first().and_then(Value::as_str).unwrap_or("OO");
                let (Some(child), Some(parent)) =
                    (c.values.get(1).and_then(key_of), c.values.get(2).and_then(key_of))
                else {
                    continue;
                };
                let prop = (kind == "OP")
                    .then(|| c.values.get(3).and_then(Value::as_str).unwrap_or("").to_string());
                links.push((child, parent, prop));
            }
        }
        // FBX 5 and older: the hierarchy is a `Children` list of names, and
        // transform values live in the current take's channel defaults.
        let mut legacy = HashMap::new();
        if root.child("Objects").is_none() {
            let by_name: HashMap<String, String> = order
                .iter()
                .filter(|k| objects[*k].class == "Model")
                .map(|k| (objects[k].name.clone(), k.clone()))
                .collect();
            for key in &order {
                let o: &Object = &objects[key];
                if o.class != "Model" {
                    continue;
                }
                for child in o.node.children_named("Children") {
                    for name in child.values.iter().filter_map(Value::as_str) {
                        if let Some(child_key) = by_name.get(&clean_name(name)) {
                            links.push((child_key.clone(), key.clone(), None));
                        }
                    }
                }
            }
            legacy = take_defaults(root, &by_name);
        }
        let templates = templates(root);
        Self { objects, order, links, root, legacy, templates, alias }
    }

    pub fn has_duplicates(&self) -> bool {
        !self.alias.is_empty()
    }

    /// The key connections use for an object.
    fn link_key<'k>(&'k self, key: &'k str) -> &'k str {
        self.alias.get(key).map_or(key, String::as_str)
    }

    /// A model's typed properties: its class template's defaults, its own
    /// values over them, and legacy take defaults for what is still unset.
    pub(super) fn model_props(&self, key: &str) -> HashMap<String, Vec<Value>> {
        self.model_props_with(key, &Overrides::new())
    }

    /// [`Self::model_props`] with animated values over them.
    fn model_props_with(&self, key: &str, over: &Overrides) -> HashMap<String, Vec<Value>> {
        let mut p = self.templates.get("Model").cloned().unwrap_or_default();
        p.extend(props(self.objects[key].node));
        if let Some(values) = over.get(key) {
            p.extend(values.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(extra) = self.legacy.get(key) {
            for (k, v) in extra {
                p.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        p
    }

    /// Mesh geometries in file order: FBX 7 `Geometry` "Mesh" objects and
    /// FBX 6 `Model` "Mesh" objects that carry vertices.
    pub fn mesh_geometries(&self) -> Vec<&String> {
        self.order
            .iter()
            .filter(|k| {
                let o = &self.objects[*k];
                (o.class == "Geometry" && o.subtype == "Mesh")
                    || (o.class == "Model" && o.node.child("Vertices").is_some())
            })
            .collect()
    }

    pub(super) fn parents_of(
        &self,
        key: &str,
    ) -> impl Iterator<Item = &(String, String, Option<String>)> + '_ {
        let key = self.link_key(key).to_string();
        self.links.iter().filter(move |(c, _, _)| *c == key)
    }

    pub(super) fn children_of(
        &self,
        key: &str,
    ) -> impl Iterator<Item = &(String, String, Option<String>)> + '_ {
        let key = self.link_key(key).to_string();
        self.links.iter().filter(move |(_, p, _)| *p == key)
    }

    /// The models a geometry belongs to (FBX 6: the model itself).
    pub fn models_of(&self, geometry: &str) -> Vec<String> {
        let o = &self.objects[geometry];
        if o.class == "Model" {
            return vec![geometry.to_string()];
        }
        self.parents_of(geometry)
            .filter(|(_, p, _)| self.objects.get(p).is_some_and(|o| o.class == "Model"))
            .map(|(_, p, _)| p.clone())
            .collect()
    }

    /// A model's parent model, if any.
    pub(super) fn parent_model(&self, model: &str) -> Option<&String> {
        self.parents_of(model)
            .find(|(_, p, prop)| {
                prop.is_none() && self.objects.get(p).is_some_and(|o| o.class == "Model")
            })
            .map(|(_, p, _)| p)
    }

    /// A model's materials in connection order.
    pub fn materials_of(&self, model: &str) -> Vec<&String> {
        self.children_of(model)
            .filter(|(c, _, _)| self.objects.get(c).is_some_and(|o| o.class == "Material"))
            .map(|(c, _, _)| c)
            .collect()
    }

    /// The colour texture connected to a material.
    pub fn color_texture_of(&self, material: &str) -> Option<&String> {
        let mut fallback = None;
        for (c, _, prop) in self.children_of(material) {
            if !self.objects.get(c).is_some_and(|o| o.class == "Texture") {
                continue;
            }
            let p = prop.as_deref().unwrap_or("").to_ascii_lowercase();
            if p.contains("diffuse")
                || p.contains("basecolor")
                || p.contains("base_color")
                || p.contains("base color")
            {
                return Some(c);
            }
            if prop.is_none() && fallback.is_none() {
                fallback = Some(c);
            }
        }
        fallback
    }

    pub fn video_of(&self, texture: &str) -> Option<&Node> {
        self.children_of(texture).find_map(|(c, _, _)| {
            self.objects.get(c).filter(|o| o.class == "Video").map(|o| o.node)
        })
    }

    /// World transform of a model's node (parents included). Geometric
    /// transforms are not part of it: they move only this model's own
    /// geometry, never its children ([`Self::geometry_world`]).
    pub fn world(&self, model: &str, depth: usize) -> M4 {
        self.world_with(model, depth, &Overrides::new())
    }

    /// [`Self::world`] with animated property values (per model key).
    pub(super) fn world_with(&self, model: &str, depth: usize, over: &Overrides) -> M4 {
        self.node_xf(model, depth, over).world
    }

    /// A node's world transforms by FBX's inherit rules (as ufbx applies
    /// them): `InheritType` 1 multiplies the parent's world; 0 (RrSs) and 2
    /// (Rrs) rebuild the node on its parent's unscaled world, with the
    /// translation scaled by the parent's own scale and the node's scale
    /// multiplied by the scale it inherits (the parent's for RrSs, the
    /// parent's inherited one for Rrs).
    fn node_xf(&self, model: &str, depth: usize, over: &Overrides) -> NodeXf {
        let p = self.model_props_with(model, over);
        let local = node_transform(&p);
        let t = [local[3][0], local[3][1], local[3][2]];
        let r = rotation_part(&p);
        let s = vec3(&p, "Lcl Scaling", [1.0; 3]);
        let parent = self.parent_model(model).filter(|_| depth < 64);
        let Some(parent) = parent else {
            return NodeXf {
                world: local,
                unscaled: mul(&translate(t), &r),
                inherit_scale: s,
                scale_source: None,
            };
        };
        let px = self.node_xf(parent, depth + 1, over);
        let inherit =
            p.get("InheritType").and_then(|v| v.first()).and_then(Value::as_i64).unwrap_or(1);
        if inherit != 0 && inherit != 2 {
            return NodeXf {
                world: mul(&px.world, &local),
                unscaled: mul(&px.world, &mul(&translate(t), &r)),
                inherit_scale: s,
                scale_source: None,
            };
        }
        let (parent_scale, scale_source) = if inherit == 0 {
            (px.inherit_scale, Some(px.inherit_scale))
        } else {
            (px.scale_source.unwrap_or([1.0; 3]), px.scale_source)
        };
        let s2 = [s[0] * parent_scale[0], s[1] * parent_scale[1], s[2] * parent_scale[2]];
        let t2 =
            [t[0] * px.inherit_scale[0], t[1] * px.inherit_scale[1], t[2] * px.inherit_scale[2]];
        let tr = mul(&translate(t2), &r);
        NodeXf {
            world: mul(&px.unscaled, &mul(&tr, &scale(s2[0], s2[1], s2[2]))),
            unscaled: mul(&px.unscaled, &tr),
            inherit_scale: s2,
            scale_source,
        }
    }

    /// Where a model's geometry goes: its node's world transform times its
    /// geometric transform.
    pub fn geometry_world(&self, model: &str) -> M4 {
        mul(&self.world(model, 0), &geometric_transform(&self.model_props(model)))
    }

    /// Any object's properties over its class template's defaults.
    pub(super) fn object_props(&self, key: &str) -> HashMap<String, Vec<Value>> {
        let o = &self.objects[key];
        let mut p = self.templates.get(o.class).cloned().unwrap_or_default();
        p.extend(props(o.node));
        p
    }

    /// A model's geometric transform alone.
    pub(super) fn geometric(&self, model: &str) -> M4 {
        geometric_transform(&self.model_props(model))
    }

    /// Converts the file's axes and unit to right-handed Y-up metres.
    pub fn conversion(&self) -> M4 {
        // FBX 7 keeps GlobalSettings at the top level, FBX 6 inside Objects.
        let settings = self
            .root
            .child("GlobalSettings")
            .or_else(|| self.root.child("Objects").and_then(|o| o.child("GlobalSettings")))
            .map(props)
            .unwrap_or_default();
        let int = |n: &str, d: i64| {
            settings.get(n).and_then(|v| v.first()).and_then(Value::as_i64).unwrap_or(d)
        };
        let unit = settings
            .get("UnitScaleFactor")
            .and_then(|v| v.first())
            .and_then(Value::as_f64)
            .filter(|u| *u > 0.0)
            .unwrap_or(1.0)
            / 100.0;
        let axis = |a: i64, sign: i64| {
            let mut v = [0.0; 3];
            v[a.clamp(0, 2) as usize] = if sign < 0 { -1.0 } else { 1.0 };
            v
        };
        let right = axis(int("CoordAxis", 0), int("CoordAxisSign", 1));
        let up = axis(int("UpAxis", 1), int("UpAxisSign", 1));
        if right == up || right.iter().zip(&up).any(|(a, b)| *a != 0.0 && *b != 0.0) {
            return scale(unit, unit, unit);
        }
        let front = cross(right, up);
        // Rows: target x = right·v, y = up·v, z = front·v.
        let mut m = I4;
        for c in 0..3 {
            m[c][0] = right[c] * unit;
            m[c][1] = up[c] * unit;
            m[c][2] = front[c] * unit;
        }
        m
    }
}

/// A node's typed properties (`Properties70` P / `Properties60` Property):
/// name → its values (after the type and flag fields).
pub(super) fn props(node: &Node) -> HashMap<String, Vec<Value>> {
    let mut out = HashMap::new();
    for (section, skip) in [("Properties70", 4usize), ("Properties60", 3usize)] {
        if let Some(p) = node.child(section) {
            for entry in &p.children {
                // A property written twice: the last one counts.
                if let Some(name) = entry.values.first().and_then(Value::as_str) {
                    out.insert(name.to_string(), entry.values.iter().skip(skip).cloned().collect());
                }
            }
        }
    }
    out
}

fn vec3(props: &HashMap<String, Vec<Value>>, name: &str, default: [f64; 3]) -> [f64; 3] {
    match props.get(name) {
        Some(v) if v.len() >= 3 => [
            v[0].as_f64().unwrap_or(default[0]),
            v[1].as_f64().unwrap_or(default[1]),
            v[2].as_f64().unwrap_or(default[2]),
        ],
        _ => default,
    }
}

/// A node's transforms on the way down the tree (see `Scene::node_xf`).
struct NodeXf {
    world: M4,
    /// The world transform without this node's own scale.
    unscaled: M4,
    /// The scale this node passes on (its own, times what it inherited).
    inherit_scale: [f64; 3],
    /// The inherited scale of the node this one takes scale from, if any.
    scale_source: Option<[f64; 3]>,
}

/// A node's rotation: pre-rotation · rotation (in its order) · post-rotation⁻¹.
fn rotation_part(p: &HashMap<String, Vec<Value>>) -> M4 {
    let r = vec3(p, "Lcl Rotation", [0.0; 3]);
    let pre = vec3(p, "PreRotation", [0.0; 3]);
    let post = vec3(p, "PostRotation", [0.0; 3]);
    mul(&mul(&euler(pre, 0), &euler(r, rotation_order(p))), &transpose3(&euler(post, 0)))
}

fn rotation_order(p: &HashMap<String, Vec<Value>>) -> i64 {
    p.get("RotationOrder").and_then(|v| v.first()).and_then(Value::as_i64).unwrap_or(0)
}

/// The node's own transform (FBX's chain: T · Roff · Rp · Rpre · R ·
/// Rpost⁻¹ · Rp⁻¹ · Soff · Sp · S · Sp⁻¹).
fn node_transform(p: &HashMap<String, Vec<Value>>) -> M4 {
    let t = vec3(p, "Lcl Translation", [0.0; 3]);
    let r = vec3(p, "Lcl Rotation", [0.0; 3]);
    let s = vec3(p, "Lcl Scaling", [1.0; 3]);
    let pre = vec3(p, "PreRotation", [0.0; 3]);
    let post = vec3(p, "PostRotation", [0.0; 3]);
    let roff = vec3(p, "RotationOffset", [0.0; 3]);
    let rpiv = vec3(p, "RotationPivot", [0.0; 3]);
    let soff = vec3(p, "ScalingOffset", [0.0; 3]);
    let spiv = vec3(p, "ScalingPivot", [0.0; 3]);
    let order = rotation_order(p);
    let chain = [
        translate(t),
        translate(roff),
        translate(rpiv),
        euler(pre, 0),
        euler(r, order),
        transpose3(&euler(post, 0)),
        translate(neg(rpiv)),
        translate(soff),
        translate(spiv),
        scale(s[0], s[1], s[2]),
        translate(neg(spiv)),
    ];
    chain.iter().fold(I4, |acc, m| mul(&acc, m))
}

/// The geometric transform (moves only this node's geometry); its rotation
/// is always in XYZ order (checked against ufbx).
pub(super) fn geometric_transform(p: &HashMap<String, Vec<Value>>) -> M4 {
    let gt = vec3(p, "GeometricTranslation", [0.0; 3]);
    let gr = vec3(p, "GeometricRotation", [0.0; 3]);
    let gs = vec3(p, "GeometricScaling", [1.0; 3]);
    mul(&mul(&translate(gt), &euler(gr, 0)), &scale(gs[0], gs[1], gs[2]))
}

fn neg(v: [f64; 3]) -> [f64; 3] {
    [-v[0], -v[1], -v[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn translate(t: [f64; 3]) -> M4 {
    let mut m = I4;
    m[3][0] = t[0];
    m[3][1] = t[1];
    m[3][2] = t[2];
    m
}

fn scale(x: f64, y: f64, z: f64) -> M4 {
    let mut m = I4;
    m[0][0] = x;
    m[1][1] = y;
    m[2][2] = z;
    m
}

fn rot(axis: usize, deg: f64) -> M4 {
    let (s, c) = deg.to_radians().sin_cos();
    let mut m = I4;
    let (a, b) = match axis {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    m[a][a] = c;
    m[a][b] = s;
    m[b][a] = -s;
    m[b][b] = c;
    m
}

/// Euler angles in degrees; `order` is FBX's (0 XYZ … 5 ZYX), the first
/// axis applied first.
fn euler(r: [f64; 3], order: i64) -> M4 {
    let (x, y, z) = (rot(0, r[0]), rot(1, r[1]), rot(2, r[2]));
    let seq: [&M4; 3] = match order {
        1 => [&y, &z, &x], // XZY: apply X, then Z, then Y
        2 => [&x, &z, &y], // YZX
        3 => [&z, &x, &y], // YXZ
        4 => [&y, &x, &z], // ZXY
        5 => [&x, &y, &z], // ZYX
        _ => [&z, &y, &x], // XYZ
    };
    mul(&mul(seq[0], seq[1]), seq[2])
}

fn transpose3(m: &M4) -> M4 {
    let mut t = *m;
    for i in 0..3 {
        for j in 0..3 {
            t[i][j] = m[j][i];
        }
    }
    t
}

pub(super) fn mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

pub(super) fn apply(m: &M4, p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

/// The inverse-transpose of the upper 3×3 (for normals), as an M4.
fn normal_matrix(m: &M4) -> M4 {
    let a = |r: usize, c: usize| m[c][r];
    let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1))
        - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0))
        + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0));
    if det.abs() < 1e-20 {
        return *m;
    }
    // Cofactor matrix / det = inverse-transpose.
    let mut out = I4;
    for (c, col) in out.iter_mut().enumerate().take(3) {
        for (r, cell) in col.iter_mut().enumerate().take(3) {
            let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
            let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
            *cell = (a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1)) / det;
        }
    }
    out
}

fn det3(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}

/// A layer element (normals, UVs, material ids) resolved per polygon corner.
struct Layer {
    data: Vec<f64>,
    index: Option<Vec<i64>>,
    mapping: Mapping,
    comps: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Mapping {
    Corner,
    Vertex,
    Polygon,
    All,
}

impl Layer {
    fn find(geo: &Node, element: &str, data: &str, index: &str, comps: usize) -> Option<Self> {
        let el = geo.child(element)?;
        let values = el.child_floats(data);
        if values.is_empty() {
            return None;
        }
        let mapping = match el.child_str("MappingInformationType").unwrap_or("ByPolygonVertex") {
            "ByVertice" | "ByVertex" => Mapping::Vertex,
            "ByPolygon" => Mapping::Polygon,
            "AllSame" => Mapping::All,
            _ => Mapping::Corner,
        };
        let indexed =
            matches!(el.child_str("ReferenceInformationType"), Some("IndexToDirect" | "Index"));
        let index = indexed.then(|| el.child_ints(index)).filter(|i| !i.is_empty());
        Some(Self { data: values, index, mapping, comps })
    }

    fn get(&self, corner: usize, vertex: usize, polygon: usize) -> Option<&[f64]> {
        let key = match self.mapping {
            Mapping::Corner => corner,
            Mapping::Vertex => vertex,
            Mapping::Polygon => polygon,
            Mapping::All => 0,
        };
        let i = match &self.index {
            Some(ix) => usize::try_from(*ix.get(key)?).ok()?,
            None => key,
        };
        self.data.get(i * self.comps..(i + 1) * self.comps)
    }
}

/// Polygons of `PolygonVertexIndex` as ranges of corner numbers.
pub(super) fn polygons(index: &[i64]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &v) in index.iter().enumerate() {
        if v < 0 {
            out.push(start..i + 1);
            start = i + 1;
        }
    }
    if start < index.len() {
        out.push(start..index.len());
    }
    out
}

fn vertex_of(v: i64) -> usize {
    if v < 0 { (-v - 1) as usize } else { v as usize }
}

/// Every mesh as its polygons, placed in the scene.
pub(super) fn cages(scene: &Scene) -> Vec<super::Cage> {
    let conv = scene.conversion();
    let mut out = Vec::new();
    for key in scene.mesh_geometries() {
        let geo = scene.objects[key].node;
        let positions = geo.child_floats("Vertices");
        let index = geo.child_ints("PolygonVertexIndex");
        let count = positions.len() / 3;
        let mut models = scene.models_of(key);
        if models.is_empty() {
            models.push(String::new());
        }
        for model in &models {
            let world =
                if model.is_empty() { conv } else { mul(&conv, &scene.geometry_world(model)) };
            let flip = det3(&world) < 0.0;
            let faces = polygons(&index)
                .into_iter()
                .map(|r| {
                    let mut f: Vec<u32> = index[r].iter().map(|v| vertex_of(*v) as u32).collect();
                    if flip {
                        f.reverse();
                    }
                    f
                })
                .filter(|f| f.len() > 2 && f.iter().all(|v| (*v as usize) < count))
                .collect();
            out.push(super::Cage {
                name: scene
                    .objects
                    .get(model)
                    .map_or_else(|| scene.objects[key].name.clone(), |o| o.name.clone()),
                points: positions
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| apply(&world, [p[0], p[1], p[2]]).map(|v| v as f32))
                    .collect(),
                faces,
            });
        }
    }
    out
}

/// Builds the model: one mesh per (geometry, model, material).
pub(super) fn build(scene: &Scene, dir: &Path) -> Model {
    let mut out = Model::default();
    let conv = scene.conversion();
    let mut material_index: HashMap<String, usize> = HashMap::new();
    let mut texture_index: HashMap<String, Option<usize>> = HashMap::new();
    let rig = super::anim::Rig::new(scene);
    // Blend-shape channel key → (model channel, rest weight in percent).
    let mut morph_index: HashMap<String, (usize, f64)> = HashMap::new();

    for key in scene.mesh_geometries() {
        let geo = scene.objects[key].node;
        let blends = scene.blend_channels(key);
        for b in &blends {
            if !morph_index.contains_key(&b.key) {
                morph_index.insert(b.key.clone(), (out.morph_channels.len(), b.weight * 100.0));
                out.morph_channels
                    .push(MorphChannel { name: b.name.clone(), weight: b.weight as f32 });
            }
        }
        let positions = geo.child_floats("Vertices");
        let index = geo.child_ints("PolygonVertexIndex");
        let polys = polygons(&index);
        let normals = Layer::find(geo, "LayerElementNormal", "Normals", "NormalsIndex", 3);
        let uvs = Layer::find(geo, "LayerElementUV", "UV", "UVIndex", 2);
        let mats = geo.child("LayerElementMaterial").map(|el| {
            (el.child_ints("Materials"), el.child_str("MappingInformationType") == Some("AllSame"))
        });
        let mut models = scene.models_of(key);
        if models.is_empty() {
            models.push(String::new()); // an unattached geometry: shown untransformed
        }
        for model in &models {
            let world =
                if model.is_empty() { conv } else { mul(&conv, &scene.geometry_world(model)) };
            let nworld = normal_matrix(&world);
            // How the mesh follows bones: its skin, or its own node when animated.
            let geo_skin = if model.is_empty() { None } else { rig.skin(scene, key, model) };
            let rigid = match (&geo_skin, rig.bone_of.get(model)) {
                (None, Some(&bone)) if rig.moves(model) => {
                    Some((bone, scene.geometric(model).map(|c| c.map(|v| v as f32))))
                }
                _ => None,
            };
            let flip = det3(&world) < 0.0;
            let model_mats: Vec<Option<usize>> = if model.is_empty() {
                Vec::new()
            } else {
                scene
                    .materials_of(model)
                    .into_iter()
                    .map(|m| {
                        Some(material(
                            scene,
                            m,
                            dir,
                            &mut out,
                            &mut material_index,
                            &mut texture_index,
                        ))
                    })
                    .collect()
            };
            // Group polygons by material slot.
            let mut by_slot: HashMap<usize, Vec<usize>> = HashMap::new();
            for (p, _) in polys.iter().enumerate() {
                let slot = match &mats {
                    Some((ids, true)) => ids.first().copied().unwrap_or(0),
                    Some((ids, false)) => ids.get(p).copied().unwrap_or(0),
                    None => 0,
                };
                by_slot.entry(slot.max(0) as usize).or_default().push(p);
            }
            let mut slots: Vec<usize> = by_slot.keys().copied().collect();
            slots.sort_unstable();
            for slot in slots {
                let mut skin = match (&geo_skin, rigid) {
                    (Some(g), _) => Some(Skin {
                        bones: g.bones.clone(),
                        inverse_bind: g.inverse_bind.clone(),
                        skinned: true,
                        ..Skin::default()
                    }),
                    (None, Some((bone, ib))) => {
                        Some(Skin { bones: vec![bone], inverse_bind: vec![ib], ..Skin::default() })
                    }
                    _ => None,
                };
                let mut mesh = Mesh {
                    name: scene
                        .objects
                        .get(model)
                        .map_or_else(|| scene.objects[key].name.clone(), |o| o.name.clone()),
                    material: model_mats.get(slot).copied().flatten(),
                    ..Default::default()
                };
                // The control point behind each vertex (for blend shapes).
                let mut points: Vec<usize> = Vec::new();
                // Corners share their control point's vertex when nothing
                // differs per corner (normals and UVs per control point or
                // absent): less memory, smooth shading as modelling tools show.
                let shared = [normals.as_ref(), uvs.as_ref()]
                    .into_iter()
                    .flatten()
                    .all(|l| matches!(l.mapping, Mapping::Vertex | Mapping::All));
                let mut vertex_of_point: Vec<u32> =
                    if shared { vec![u32::MAX; positions.len() / 3] } else { Vec::new() };
                let mut ids: Vec<u32> = Vec::new();
                for &p in &by_slot[&slot] {
                    let range = polys[p].clone();
                    if range.len() < 3 {
                        continue;
                    }
                    out.source_faces += 1;
                    if range.len() == 4 {
                        out.source_quads += 1;
                    }
                    ids.clear();
                    for corner in range.clone() {
                        let v = vertex_of(index[corner]);
                        if let Some(&id) = vertex_of_point.get(v).filter(|&&id| id != u32::MAX) {
                            ids.push(id);
                            continue;
                        }
                        let id = mesh.positions.len() as u32;
                        if let Some(slot) = vertex_of_point.get_mut(v) {
                            *slot = id;
                        }
                        ids.push(id);
                        if !blends.is_empty() {
                            points.push(v);
                        }
                        let pos = positions
                            .get(v * 3..v * 3 + 3)
                            .map_or([0.0; 3], |s| [s[0], s[1], s[2]]);
                        let w = apply(&world, pos);
                        if let Some(skin) = &mut skin {
                            let (joints, weights) = match &geo_skin {
                                Some(g) => {
                                    let p = g.per_point.get(v).copied().unwrap_or_default();
                                    (p.map(|x| x.0), p.map(|x| x.1))
                                }
                                None => ([0; 4], [1.0, 0.0, 0.0, 0.0]),
                            };
                            skin.joints.push(joints);
                            skin.weights.push(weights);
                            if let Some(g) =
                                geo_skin.as_ref().filter(|g| !g.dual_quaternion.is_empty())
                            {
                                skin.dual_quaternion
                                    .push(g.dual_quaternion.get(v).copied().unwrap_or(0.0));
                            }
                            skin.bind_positions.push([pos[0] as f32, pos[1] as f32, pos[2] as f32]);
                            if let Some(n) = normals.as_ref().and_then(|l| l.get(corner, v, p)) {
                                skin.bind_normals.push([n[0] as f32, n[1] as f32, n[2] as f32]);
                            }
                        }
                        mesh.positions.push([w[0] as f32, w[1] as f32, w[2] as f32]);
                        if let Some(n) = normals.as_ref().and_then(|l| l.get(corner, v, p)) {
                            let d = apply(&nworld, [n[0], n[1], n[2]]);
                            let d = [d[0] - nworld[3][0], d[1] - nworld[3][1], d[2] - nworld[3][2]];
                            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-12);
                            mesh.normals.push([
                                (d[0] / len) as f32,
                                (d[1] / len) as f32,
                                (d[2] / len) as f32,
                            ]);
                        }
                        if let Some(t) = uvs.as_ref().and_then(|l| l.get(corner, v, p)) {
                            mesh.uvs.push([t[0] as f32, 1.0 - t[1] as f32]);
                        }
                    }
                    for k in 1..ids.len() - 1 {
                        let (a, b, c) = (ids[0], ids[k], ids[k + 1]);
                        if flip {
                            mesh.indices.extend_from_slice(&[a, c, b]);
                        } else {
                            mesh.indices.extend_from_slice(&[a, b, c]);
                        }
                    }
                }
                if mesh.normals.len() != mesh.positions.len() {
                    mesh.normals.clear();
                }
                if mesh.uvs.len() != mesh.positions.len() {
                    mesh.uvs.clear();
                }
                // Blend shapes: per vertex, its control point's offset; in
                // geometry space under a skin, else placed like the vertices.
                let place = |m: &M4, d: [f64; 3]| {
                    if skin.is_some() {
                        d
                    } else {
                        let a = apply(m, d);
                        [a[0] - m[3][0], a[1] - m[3][1], a[2] - m[3][2]]
                    }
                };
                let f32s = |d: [f64; 3]| [d[0] as f32, d[1] as f32, d[2] as f32];
                for b in &blends {
                    let shapes: Vec<MorphShape> = b
                        .shapes
                        .iter()
                        .map(|(at, offsets)| {
                            let mut s = MorphShape { at: *at as f32, ..MorphShape::default() };
                            let with_normals = offsets.values().any(|o| o.1.is_some());
                            for (i, cp) in points.iter().enumerate() {
                                let Some((d, n)) = offsets.get(cp) else { continue };
                                s.indices.push(i as u32);
                                s.positions.push(f32s(place(&world, *d)));
                                if with_normals {
                                    s.normals.push(f32s(place(&nworld, n.unwrap_or([0.0; 3]))));
                                }
                            }
                            s
                        })
                        .filter(|s| !s.indices.is_empty())
                        .collect();
                    if !shapes.is_empty() {
                        mesh.morphs.push(Morph { channel: morph_index[&b.key].0, shapes });
                    }
                }
                if let Some(mut skin) = skin {
                    if skin.bind_normals.len() != skin.bind_positions.len() {
                        skin.bind_normals.clear();
                    }
                    // A mirrored bind flips the winding the same way as the rest pose.
                    mesh.skin = Some(skin);
                }
                if !mesh.indices.is_empty() {
                    out.meshes.push(mesh);
                }
            }
        }
    }
    out.joint_count =
        scene.order.iter().filter(|k| scene.objects[*k].subtype == "LimbNode").count();
    let mut warnings = Vec::new();
    out.clips = rig.clips(scene, &mut warnings, &morph_index);
    out.warnings.extend(warnings);
    out.bones = rig.bones;
    out.root = conv.map(|c| c.map(|v| v as f32));
    out
}

fn material(
    scene: &Scene,
    key: &str,
    dir: &Path,
    out: &mut Model,
    materials: &mut HashMap<String, usize>,
    textures: &mut HashMap<String, Option<usize>>,
) -> usize {
    if let Some(&i) = materials.get(key) {
        return i;
    }
    let o = &scene.objects[key];
    let p = props(o.node);
    let color = ["Maya|baseColor", "DiffuseColor", "Diffuse", "3dsMax|Parameters|base_color"]
        .iter()
        .find_map(|n| p.get(*n).filter(|v| v.len() >= 3))
        .map_or([0.8, 0.8, 0.8], |v| {
            [
                v[0].as_f64().unwrap_or(0.8),
                v[1].as_f64().unwrap_or(0.8),
                v[2].as_f64().unwrap_or(0.8),
            ]
        });
    let factor =
        p.get("DiffuseFactor").and_then(|v| v.first()).and_then(Value::as_f64).unwrap_or(1.0);
    let shininess = p
        .get("ShininessExponent")
        .or_else(|| p.get("Shininess"))
        .and_then(|v| v.first())
        .and_then(Value::as_f64)
        .unwrap_or(20.0);
    let roughness = p
        .get("Maya|specularRoughness")
        .and_then(|v| v.first())
        .and_then(Value::as_f64)
        .unwrap_or_else(|| (2.0 / (shininess.max(0.0) + 2.0)).sqrt());
    let metallic =
        p.get("Maya|metalness").and_then(|v| v.first()).and_then(Value::as_f64).unwrap_or(0.0);
    let base_color_texture = scene.color_texture_of(key).and_then(|t| {
        if let Some(&i) = textures.get(t) {
            return i;
        }
        // Decoded later (`Model::decode_textures`), several at a time.
        let label = scene.objects[t].name.clone();
        let i = texture(scene, t, dir).map(|source| out.pending_texture(source, label));
        if i.is_none() {
            out.warnings.push(format!("texture of material {} not found", o.name));
        }
        textures.insert(t.clone(), i);
        i
    });
    out.materials.push(Material {
        name: o.name.clone(),
        base_color: [
            (color[0] * factor) as f32,
            (color[1] * factor) as f32,
            (color[2] * factor) as f32,
            1.0,
        ],
        base_color_texture,
        metallic: metallic as f32,
        roughness: roughness.clamp(0.04, 1.0) as f32,
        ..Material::default()
    });
    let i = out.materials.len() - 1;
    materials.insert(key.to_string(), i);
    i
}

/// Where a texture's image is: embedded in the file, or files beside it.
fn texture(scene: &Scene, key: &str, dir: &Path) -> Option<TextureSource> {
    let node = scene.objects[key].node;
    if let Some(video) = scene.video_of(key)
        && let Some(Value::Bytes(bytes)) = video.child_value("Content")
        && !bytes.is_empty()
    {
        return Some(TextureSource::Bytes(bytes.clone()));
    }
    let mut files = Vec::new();
    for field in ["RelativeFilename", "FileName", "Filename"] {
        let Some(name) = node.child_str(field).filter(|n| !n.is_empty()) else { continue };
        let name = name.replace('\\', "/");
        let path = Path::new(&name);
        let mut candidates = vec![dir.join(path), path.to_path_buf()];
        if let Some(file) = path.file_name() {
            candidates.push(dir.join(file));
        }
        files.extend(candidates.into_iter().filter(|c| c.is_file()));
    }
    files.dedup();
    (!files.is_empty()).then_some(TextureSource::Files(files))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygons_split_on_negative_indices() {
        assert_eq!(polygons(&[0, 1, -3, 2, 3, 4, -6]), vec![0..3, 3..7]);
        assert_eq!(vertex_of(-3), 2);
    }

    #[test]
    fn euler_xyz_applies_x_first() {
        // 90° about X then 90° about Y: +Y goes to +Z, then to +X.
        let m = euler([90.0, 90.0, 0.0], 0);
        let p = apply(&m, [0.0, 1.0, 0.0]);
        assert!((p[0] - 1.0).abs() < 1e-9 && p[1].abs() < 1e-9 && p[2].abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("Cube\u{0}\u{1}Model"), "Cube");
        assert_eq!(clean_name("Model::Cube"), "Cube");
    }
}
