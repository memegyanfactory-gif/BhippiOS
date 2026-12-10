//! FBX skins and animation (FBX 7 animation stacks).
//!
//! Bones are the skeleton's `LimbNode`s, the models skin clusters link to,
//! and mesh models that an animation moves (or whose parents it moves).
//! FBX's inherit rules are applied here, so each bone carries its world
//! transform in the file's space (`Bone::inherit` is false) and the model's
//! root is the axis and unit conversion. Skin clusters give per-vertex
//! weights and the inverse bind `inverse(TransformLink) · Transform ·
//! geometric` (the convention ufbx uses). Each stack is sampled at 30 frames
//! a second by evaluating its curves through the same transform chain as
//! the rest pose; keys are interpolated linearly.

use std::collections::{HashMap, HashSet};

use super::curve::{Blend, Curve, TICKS};
use super::node::{Node, Value};
use super::scene::{M4, Overrides, Scene, mul, props};
use crate::model::{Bone, Clip, Track, WeightTrack};
use crate::pose;

/// Animation is sampled at this rate.
const FPS: f64 = 30.0;
/// At most this many samples per clip (ten minutes).
const MAX_SAMPLES: usize = 30 * 600;
const CHANNELS: [&str; 3] = ["Lcl Translation", "Lcl Rotation", "Lcl Scaling"];

/// One animated property of a model in one layer: three curves (or fixed values).
struct Channel {
    model: String,
    property: &'static str,
    axes: [Option<Curve>; 3],
    defaults: [f64; 3],
}

/// One animated blend-shape weight (percent) in one layer.
struct WeightChannel {
    /// The blend channel's key (see `blend::BlendChannel::key`).
    key: String,
    curve: Option<Curve>,
    default: f64,
}

/// A layer's channels and how it blends.
struct Layer {
    blend: Blend,
    /// An animated weight (percent), when the layer has one.
    weight: Option<Curve>,
    channels: Vec<Channel>,
    /// Animated blend-shape weights.
    weights: Vec<WeightChannel>,
}

impl Layer {
    /// How the layer blends at time `t` (an animated weight counts for blended layers).
    fn blend_at(&self, t: f64) -> Blend {
        let mut b = self.blend;
        if let (Some(w), true) = (&self.weight, b.blended) {
            let w = (w.at(t) / 100.0).max(0.0);
            b.weight = if w > 0.99999 { 1.0 } else { w };
        }
        b
    }
}

/// The skeleton and animated nodes of a file.
pub(super) struct Rig {
    pub bones: Vec<Bone>,
    /// Model key → bone.
    pub bone_of: HashMap<String, usize>,
    /// Bone → model key.
    keys: Vec<String>,
    /// Models (keys) moved by some animation, with their descendants.
    moved: HashSet<String>,
    /// Bind pose matrices per model key (`Pose` objects of type BindPose).
    bind_pose: HashMap<String, M4>,
}

/// A geometry's skin: per control point up to four (skin joint, weight).
pub(super) struct GeoSkin {
    pub bones: Vec<usize>,
    pub inverse_bind: Vec<[[f32; 4]; 4]>,
    pub per_point: Vec<[(u16, f32); 4]>,
    /// Per control point dual-quaternion weight; empty when all linear.
    pub dual_quaternion: Vec<f32>,
}

impl Rig {
    pub fn new(scene: &Scene) -> Self {
        let animated: HashSet<String> = sources(scene)
            .into_iter()
            .flat_map(|s| s.layers)
            .flat_map(|l| l.channels.into_iter().map(|c| c.model))
            .collect();
        // A model is moved when it or an ancestor is animated.
        let is_moved = |key: &str| {
            let mut cur = Some(key.to_string());
            let mut depth = 0;
            while let Some(k) = cur {
                if animated.contains(&k) {
                    return true;
                }
                depth += 1;
                if depth > 64 {
                    break;
                }
                cur = scene.parent_model(&k).cloned();
            }
            false
        };
        let mut chosen: Vec<(String, bool)> = Vec::new();
        let mut seen = HashSet::new();
        let links = cluster_links(scene);
        let mesh_models: HashSet<String> =
            scene.mesh_geometries().iter().flat_map(|g| scene.models_of(g)).collect();
        let skinned_models: HashSet<String> = scene
            .mesh_geometries()
            .iter()
            .filter(|g| clusters(scene, g).is_some())
            .flat_map(|g| scene.models_of(g))
            .collect();
        for key in &scene.order {
            let o = &scene.objects[key];
            if o.class != "Model" {
                continue;
            }
            let joint = o.subtype == "LimbNode" || links.contains(key);
            let moved_mesh = mesh_models.contains(key) && is_moved(key);
            // A skinned mesh's own node: its unweighted vertices follow it.
            let skinned_mesh = skinned_models.contains(key);
            if (joint || moved_mesh || skinned_mesh || animated.contains(key))
                && seen.insert(key.clone())
            {
                chosen.push((key.clone(), joint));
            }
        }
        let moved: HashSet<String> =
            chosen.iter().filter(|(k, _)| is_moved(k)).map(|(k, _)| k.clone()).collect();
        // Parents first: by depth, then file order.
        let depth_of = |key: &str| {
            let mut d = 0;
            let mut cur = scene.parent_model(key).cloned();
            while let Some(k) = cur {
                d += 1;
                if d > 64 {
                    break;
                }
                cur = scene.parent_model(&k).cloned();
            }
            d
        };
        let mut ordered: Vec<(usize, usize, String, bool)> = chosen
            .into_iter()
            .enumerate()
            .map(|(i, (k, joint))| (depth_of(&k), i, k, joint))
            .collect();
        ordered.sort();
        let mut bone_of = HashMap::new();
        let mut bones = Vec::new();
        let mut keys = Vec::new();
        for (_, _, key, joint) in ordered {
            // The nearest ancestor that is a bone (for drawing the skeleton).
            let mut parent = None;
            let mut cur = scene.parent_model(&key).cloned();
            let mut d = 0;
            while let Some(k) = cur {
                if let Some(&b) = bone_of.get(&k) {
                    parent = Some(b);
                    break;
                }
                d += 1;
                if d > 64 {
                    break;
                }
                cur = scene.parent_model(&k).cloned();
            }
            bone_of.insert(key.clone(), bones.len());
            bones.push(Bone {
                name: scene.objects[&key].name.clone(),
                parent,
                rest: to_f32(&scene.world(&key, 0)),
                inherit: false,
                joint,
            });
            keys.push(key);
        }
        // Bind poses: the first one naming a node wins.
        let mut bind_pose = HashMap::new();
        for key in &scene.order {
            let o = &scene.objects[key];
            if o.class != "Pose" || o.subtype != "BindPose" {
                continue;
            }
            for pn in o.node.children_named("PoseNode") {
                let node = pn.child_value("Node").and_then(|v| match v {
                    Value::Int(i) => Some(i.to_string()),
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                });
                let m = pn.child_floats("Matrix");
                if let Some(node) = node
                    && m.len() >= 16
                {
                    bind_pose.entry(node).or_insert_with(|| matrix(&m));
                }
            }
        }
        Self { bones, bone_of, keys, moved, bind_pose }
    }

    /// Whether animation moves this model (so its mesh follows a bone).
    pub fn moves(&self, model: &str) -> bool {
        self.moved.contains(model)
    }

    /// The skin deforming a geometry, if any.
    pub fn skin(&self, scene: &Scene, geometry: &str, model: &str) -> Option<GeoSkin> {
        let (skin_node, clusters) = clusters(scene, geometry)?;
        let points = scene.objects[geometry].node.child_floats("Vertices").len() / 3;
        let mut per_point: Vec<Vec<(u16, f32)>> = vec![Vec::new(); points];
        let mut bones = Vec::new();
        let mut inverse_bind = Vec::new();
        let geometric = scene.geometric(model);
        for (link, cluster) in clusters {
            let Some(&bone) = self.bone_of.get(&link) else { continue };
            let Ok(joint) = u16::try_from(bones.len()) else { break };
            // `Transform` maps the mesh node into the bone's bind space; when
            // a file leaves it empty it comes from the bone's bind matrix
            // (`TransformLink`) and the mesh node's world (as ufbx does).
            let transform = matrix(&cluster.child_floats("Transform"));
            let zero = |m: &M4| m.iter().flatten().all(|v| *v == 0.0);
            let mesh_to_bone = if zero(&transform) {
                let mut link_m = matrix(&cluster.child_floats("TransformLink"));
                if zero(&link_m)
                    && let Some(pose) = self.bind_pose.get(&link)
                {
                    link_m = *pose;
                }
                mul(&invert(&link_m), &scene.world(model, 0))
            } else {
                transform
            };
            let ib = mul(&mesh_to_bone, &geometric);
            bones.push(bone);
            inverse_bind.push(to_f32(&ib));
            let indexes = cluster.child_ints("Indexes");
            let weights = cluster.child_floats("Weights");
            for (&i, &w) in indexes.iter().zip(&weights) {
                if let Some(slot) = usize::try_from(i).ok().and_then(|i| per_point.get_mut(i))
                    && w > 0.0
                    && w.is_finite()
                {
                    slot.push((joint, w as f32));
                }
            }
        }
        // Vertices without weights follow the mesh's own node (as ufbx
        // places them): one more joint, the node's world times the
        // geometric transform.
        if !bones.is_empty()
            && per_point.iter().any(Vec::is_empty)
            && let Some(&own) = self.bone_of.get(model)
            && let Ok(joint) = u16::try_from(bones.len())
        {
            bones.push(own);
            inverse_bind.push(to_f32(&geometric));
            for slot in per_point.iter_mut().filter(|s| s.is_empty()) {
                slot.push((joint, 1.0));
            }
        }
        if bones.is_empty() {
            return None;
        }
        let per_point = per_point
            .into_iter()
            .map(|mut list| {
                // The four strongest, normalised.
                list.sort_by(|a, b| b.1.total_cmp(&a.1));
                list.truncate(4);
                let total: f32 = list.iter().map(|x| x.1).sum();
                let mut out = [(0u16, 0.0f32); 4];
                for (slot, (j, w)) in out.iter_mut().zip(list) {
                    *slot = (j, if total > 0.0 { w / total } else { 0.0 });
                }
                out
            })
            .collect();
        // Skinning method: DualQuaternion (all 1), Blend (per-vertex
        // BlendWeights), else linear.
        let default_dq = match skin_node.and_then(|s| s.child_str("SkinningType")) {
            Some("DualQuaternion") => 1.0,
            _ => 0.0,
        };
        let mut dual_quaternion = vec![default_dq; points];
        let dq_index = skin_node.map(|s| s.child_ints("Indexes")).unwrap_or_default();
        let dq_weights = skin_node.map(|s| s.child_floats("BlendWeights")).unwrap_or_default();
        for (&i, &w) in dq_index.iter().zip(&dq_weights) {
            if let Some(slot) = usize::try_from(i).ok().and_then(|i| dual_quaternion.get_mut(i)) {
                *slot = w as f32;
            }
        }
        if dual_quaternion.iter().all(|&d| d == 0.0) {
            dual_quaternion.clear();
        }
        Some(GeoSkin { bones, inverse_bind, per_point, dual_quaternion })
    }

    /// The animation stacks as clips (FBX 6 takes: names only, no keys).
    /// `morphs`: blend channel key → (model channel, rest weight in percent).
    pub fn clips(
        &self,
        scene: &Scene,
        warnings: &mut Vec<String>,
        morphs: &HashMap<String, (usize, f64)>,
    ) -> Vec<Clip> {
        let mut out = Vec::new();
        for source in sources(scene) {
            let Source { name, layers, props: sp, unreadable } = source;
            if unreadable > 0 {
                warnings.push(format!("{name}: {unreadable} animation channels could not be read"));
            }
            // The stack's values over its template's; an empty range means the
            // clip runs over its keys (as ufbx reads it).
            let tick = |n: &str| {
                sp.get(n).and_then(|v| v.first()).and_then(Value::as_f64).map(|t| t / TICKS)
            };
            // A layer's transform curves and the blend-shape weight curves
            // the meshes use.
            fn curves<'a>(l: &'a Layer, morphs: &HashMap<String, (usize, f64)>) -> Vec<&'a Curve> {
                l.channels
                    .iter()
                    .flat_map(|c| c.axes.iter().flatten())
                    .chain(
                        l.weights
                            .iter()
                            .filter(|w| morphs.contains_key(&w.key))
                            .flat_map(|w| w.curve.iter()),
                    )
                    .collect()
            }
            let (kmin, kmax) = layers
                .iter()
                .flat_map(|l| curves(l, morphs))
                .flat_map(|c| [c.first_time(), c.last_time()])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| (a.min(t), b.max(t)));
            // The stack's own range (local, else reference).
            let range = match (tick("LocalStart"), tick("LocalStop")) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => tick("ReferenceStart").zip(tick("ReferenceStop")),
            };
            let (start, mut stop) = match range {
                Some((a, b)) if b > a => (a, b),
                _ => (kmin, kmax),
            };
            if (stop.is_nan() || stop <= start) && kmax.is_finite() && kmax > start {
                stop = kmax;
            }
            let any = layers.iter().any(|l| {
                !l.channels.is_empty() || l.weights.iter().any(|w| morphs.contains_key(&w.key))
            });
            if !any || !(start.is_finite() && stop.is_finite()) || !kmin.is_finite() {
                out.push(Clip { name, ..Clip::default() });
                continue;
            }
            // Sample times: a 30 fps grid (coarser for very long clips), every
            // key, and the moment just before each step of a constant key.
            let span = (stop - start).max(0.0);
            let step = (1.0 / FPS).max(span / MAX_SAMPLES as f64);
            let mut times: Vec<f64> = (0..=((span / step).ceil() as usize))
                .map(|i| (start + i as f64 * step).min(stop))
                .collect();
            let mut keys: Vec<(f64, bool)> = layers
                .iter()
                .flat_map(|l| {
                    let mut all = curves(l, morphs);
                    all.extend(l.weight.iter());
                    all
                })
                .flat_map(|c| c.key_times().collect::<Vec<_>>())
                .collect();
            keys.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (i, &(t, stepped)) in keys.iter().enumerate() {
                if t > start && t < stop {
                    times.push(t);
                }
                if stepped && let Some(&(next, _)) = keys[i + 1..].iter().find(|k| k.0 > t) {
                    let before = next - (next - t).min(1.0 / FPS) * 1e-3;
                    if before > start && before < stop {
                        times.push(before);
                    }
                }
            }
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a, b| (*a - *b).abs() <= 1e-9 * a.abs().max(1.0));
            times.truncate(MAX_SAMPLES * 3);
            // Every animated (model, property), and the bones it moves.
            let mut props_animated: Vec<(String, &'static str)> = Vec::new();
            for l in &layers {
                for c in &l.channels {
                    if !props_animated.iter().any(|(m, p)| *m == c.model && *p == c.property) {
                        props_animated.push((c.model.clone(), c.property));
                    }
                }
            }
            let animated: HashSet<&str> = props_animated.iter().map(|(m, _)| m.as_str()).collect();
            let affected: Vec<usize> = (0..self.bones.len())
                .filter(|&b| {
                    let mut cur = Some(self.keys[b].clone());
                    let mut d = 0;
                    while let Some(k) = cur {
                        if animated.contains(k.as_str()) {
                            return true;
                        }
                        d += 1;
                        if d > 64 {
                            break;
                        }
                        cur = scene.parent_model(&k).cloned();
                    }
                    false
                })
                .collect();
            let mut tracks: Vec<Track> =
                affected.iter().map(|&bone| Track { bone, ..Track::default() }).collect();
            // Every animated blend-shape weight known to the meshes.
            let mut weight_keys: Vec<&str> = Vec::new();
            for l in &layers {
                for w in &l.weights {
                    if morphs.contains_key(&w.key) && !weight_keys.contains(&w.key.as_str()) {
                        weight_keys.push(&w.key);
                    }
                }
            }
            let mut weight_tracks: Vec<WeightTrack> = weight_keys
                .iter()
                .map(|k| WeightTrack { channel: morphs[*k].0, ..WeightTrack::default() })
                .collect();
            // Static values and rotation orders the layers start from.
            let statics: HashMap<(String, &'static str), ([f64; 3], i64)> = props_animated
                .iter()
                .map(|(m, p)| {
                    let mp = scene.model_props(m);
                    let base = if *p == "Lcl Scaling" { 1.0 } else { 0.0 };
                    let v = match mp.get(*p) {
                        Some(v) if v.len() >= 3 => [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(base)),
                        _ => [base; 3],
                    };
                    let order = mp
                        .get("RotationOrder")
                        .and_then(|v| v.first())
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    ((m.clone(), *p), (v, order))
                })
                .collect();
            for &t in &times {
                let mut over: Overrides = HashMap::new();
                for (model, property) in &props_animated {
                    let (mut value, order) = statics[&(model.clone(), *property)];
                    for (li, layer) in layers.iter().enumerate() {
                        let Some(c) = layer
                            .channels
                            .iter()
                            .find(|c| c.model == *model && c.property == *property)
                        else {
                            continue;
                        };
                        let v = [0, 1, 2]
                            .map(|a| c.axes[a].as_ref().map_or(c.defaults[a], |k| k.at(t)));
                        value = if li == 0 {
                            v
                        } else {
                            layer.blend_at(t).combine(property, order, value, v)
                        };
                    }
                    over.entry(model.clone()).or_default().insert(
                        property.to_string(),
                        value.iter().map(|&x| Value::Float(x)).collect(),
                    );
                }
                for (track, key) in weight_tracks.iter_mut().zip(&weight_keys) {
                    // Layered like the transforms: the first layer sets, the
                    // ones above blend in.
                    let mut value = morphs[*key].1;
                    for (li, layer) in layers.iter().enumerate() {
                        let Some(w) = layer.weights.iter().find(|w| w.key == *key) else {
                            continue;
                        };
                        let v = w.curve.as_ref().map_or(w.default, |c| c.at(t));
                        value = if li == 0 {
                            v
                        } else {
                            layer.blend_at(t).combine(
                                "DeformPercent",
                                0,
                                [value, 0.0, 0.0],
                                [v, 0.0, 0.0],
                            )[0]
                        };
                    }
                    track.times.push((t - start) as f32);
                    track.weights.push((value / 100.0) as f32);
                }
                for track in &mut tracks {
                    let world = to_f32(&scene.world_with(&self.keys[track.bone], 0, &over));
                    let (tr, r, s) = pose::decompose(&world);
                    track.times.push((t - start) as f32);
                    track.translation.push(tr);
                    track.rotation.push(r);
                    track.scale.push(s);
                    track.matrices.push(world);
                }
            }
            // Keep whole matrices only for tracks that need them (shear).
            for track in &mut tracks {
                let sheared = track.matrices.iter().any(|m| {
                    let (t, r, s) = pose::decompose(m);
                    let back = pose::trs(t, r, s);
                    let size = m
                        .iter()
                        .take(3)
                        .flat_map(|c| c.iter().take(3))
                        .fold(0.0f32, |a, v| a.max(v.abs()));
                    m.iter()
                        .zip(&back)
                        .flat_map(|(x, y)| x.iter().zip(y))
                        .any(|(x, y)| (x - y).abs() > 1e-4 * size.max(1e-6))
                });
                if !sheared {
                    track.matrices.clear();
                }
            }
            out.push(Clip {
                name,
                duration: (stop - start).max(0.0) as f32,
                tracks,
                weights: weight_tracks,
            });
        }
        out
    }
}

/// Where a clip comes from: an FBX 7 animation stack, or an FBX 6 (and
/// older) take read as a stack with one layer.
struct Source {
    name: String,
    layers: Vec<Layer>,
    /// The range properties (`LocalStart`, `ReferenceStop` …) over defaults.
    props: HashMap<String, Vec<Value>>,
    /// Channels whose keys could not be read.
    unreadable: usize,
}

/// Every clip source of the file: its stacks, and before FBX 7 its takes.
fn sources(scene: &Scene) -> Vec<Source> {
    let mut out: Vec<Source> = scene
        .order
        .iter()
        .filter(|k| scene.objects[*k].class == "AnimationStack")
        .map(|k| Source {
            name: scene.objects[k].name.clone(),
            layers: stack_layers(scene, k),
            props: scene.object_props(k),
            unreadable: 0,
        })
        .collect();
    let version = super::blend::version(scene.root);
    if version < 7000
        && let Some(takes) = scene.root.child("Takes")
    {
        for take in takes.children_named("Take") {
            let Some(name) = take.values.first().and_then(Value::as_str) else { continue };
            let mut props = HashMap::new();
            for (field, start, stop) in [
                ("LocalTime", "LocalStart", "LocalStop"),
                ("ReferenceTime", "ReferenceStart", "ReferenceStop"),
            ] {
                if let Some(t) = take.child(field)
                    && let (Some(a), Some(b)) = (t.values.first(), t.values.get(1))
                {
                    props.insert(start.to_string(), vec![a.clone()]);
                    props.insert(stop.to_string(), vec![b.clone()]);
                }
            }
            let (layer, unreadable) = take_layer(scene, take, version);
            out.push(Source { name: name.to_string(), layers: vec![layer], props, unreadable });
        }
    }
    out
}

/// One FBX 6 take as a layer (ufbx's `ufbxi_read_take`): per `Model`, its
/// `Transform` channel's `T`, `R` and `S` as `Lcl Translation`, `Rotation`
/// and `Scaling`, and channels named after a `Shape` the model keeps as
/// that shape's weight. Returns the layer and how many channels failed.
fn take_layer(scene: &Scene, take: &Node, version: i64) -> (Layer, usize) {
    let mut layer = Layer {
        blend: Blend::of(&HashMap::new()),
        weight: None,
        channels: Vec::new(),
        weights: Vec::new(),
    };
    let mut unreadable = 0;
    // A channel with keys or a default: its curve and default.
    let mut curve_of = |node: &Node| -> Option<(Option<Curve>, f64)> {
        let has_keys = node.child("Key").is_some();
        if !has_keys && node.child("Default").is_none() {
            return None;
        }
        let default = node.child_value("Default").and_then(Value::as_f64).unwrap_or(0.0);
        let curve = if has_keys { Curve::legacy(node, version) } else { None };
        if has_keys && curve.is_none() {
            unreadable += 1;
        }
        Some((curve, default))
    };
    for object in take.children_named("Model") {
        let Some(target) = object.values.first().and_then(Value::as_str) else { continue };
        let Some(o) = scene.objects.get(target).filter(|o| o.class == "Model") else { continue };
        for channel in object.children_named("Channel") {
            let Some(name) = channel.values.first().and_then(Value::as_str) else { continue };
            if name == "Transform" {
                for part in channel.children_named("Channel") {
                    let property = match part.values.first().and_then(Value::as_str) {
                        Some("T") => CHANNELS[0],
                        Some("R") => CHANNELS[1],
                        Some("S") => CHANNELS[2],
                        _ => continue,
                    };
                    let mut axes: [Option<Curve>; 3] = [None, None, None];
                    let mut defaults = [0.0; 3];
                    let mut any = false;
                    for axis in part.children_named("Channel") {
                        let a = match axis.values.first().and_then(Value::as_str) {
                            Some("X") => 0,
                            Some("Y") => 1,
                            Some("Z") => 2,
                            _ => continue,
                        };
                        if let Some((curve, default)) = curve_of(axis) {
                            axes[a] = curve;
                            defaults[a] = default;
                            any = true;
                        }
                    }
                    if any {
                        layer.channels.push(Channel {
                            model: target.to_string(),
                            property,
                            axes,
                            defaults,
                        });
                    }
                }
                continue;
            }
            // FBX 5 writes a shape's weight as "<name> (Shape)".
            let shape =
                if version < 6000 { name.strip_suffix(" (Shape)").unwrap_or(name) } else { name };
            let keeps = o.node.children_named("Shape").any(|s| {
                s.values.first().and_then(Value::as_str).map(super::scene::clean_name).as_deref()
                    == Some(shape)
            });
            if keeps && let Some((curve, default)) = curve_of(channel) {
                layer.weights.push(WeightChannel {
                    key: super::blend::inline_key(target, shape),
                    curve,
                    default,
                });
            }
        }
    }
    (layer, unreadable)
}

/// A stack's layers in order, with their animated properties.
fn stack_layers(scene: &Scene, stack: &str) -> Vec<Layer> {
    scene
        .children_of(stack)
        .filter(|(c, _, _)| scene.objects.get(c).is_some_and(|o| o.class == "AnimationLayer"))
        .map(|(c, _, _)| Layer {
            blend: Blend::of(&scene.object_props(c)),
            weight: layer_weight(scene, c),
            channels: layer_channels(scene, c),
            weights: layer_weights(scene, c),
        })
        .collect()
}

/// The animated blend-shape weights of one layer: curve nodes on a
/// `BlendShapeChannel`'s `DeformPercent`, or on a geometry's property named
/// after a `Shape` it keeps inside (FBX 7.1 and older).
fn layer_weights(scene: &Scene, layer: &str) -> Vec<WeightChannel> {
    let mut out = Vec::new();
    for (node, _, _) in scene.children_of(layer) {
        let Some(o) = scene.objects.get(node).filter(|o| o.class == "AnimationCurveNode") else {
            continue;
        };
        let key = scene.parents_of(node).find_map(|(_, p, prop)| {
            let prop = prop.as_deref()?;
            let target = scene.objects.get(p)?;
            if target.class == "Deformer" && target.subtype == "BlendShapeChannel" {
                return (prop == "DeformPercent").then(|| p.clone());
            }
            let inline = target.node.children_named("Shape").any(|s| {
                s.values.first().and_then(Value::as_str).map(super::scene::clean_name).as_deref()
                    == Some(prop)
            });
            inline.then(|| super::blend::inline_key(p, prop))
        });
        let Some(key) = key else { continue };
        let np = props(o.node);
        let default = np
            .iter()
            .find(|(k, _)| k.starts_with("d|"))
            .and_then(|(_, v)| v.first())
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        // Its curve: the one on a `d|` property.
        let curve = scene.children_of(node).find_map(|(c, _, prop)| {
            let curve = scene.objects.get(c).filter(|o| o.class == "AnimationCurve")?;
            prop.as_deref()
                .is_some_and(|p| p.starts_with("d|"))
                .then(|| Curve::parse(curve.node))
                .flatten()
        });
        out.push(WeightChannel { key, curve, default });
    }
    out
}

/// A layer's animated weight: the curve on its `Weight` property.
fn layer_weight(scene: &Scene, layer: &str) -> Option<Curve> {
    let node = scene.children_of(layer).find_map(|(c, _, prop)| {
        (prop.as_deref() == Some("Weight")
            && scene.objects.get(c).is_some_and(|o| o.class == "AnimationCurveNode"))
        .then_some(c)
    })?;
    scene.children_of(node).find_map(|(c, _, prop)| {
        let o = scene.objects.get(c).filter(|o| o.class == "AnimationCurve")?;
        (prop.as_deref() == Some("d|Weight")).then(|| Curve::parse(o.node)).flatten()
    })
}

/// The animated transform properties of one layer.
fn layer_channels(scene: &Scene, layer: &str) -> Vec<Channel> {
    let mut out = Vec::new();
    for (node, _, _) in scene.children_of(layer) {
        let Some(o) = scene.objects.get(node) else { continue };
        if o.class != "AnimationCurveNode" {
            continue;
        }
        let Some((model, property)) = scene.parents_of(node).find_map(|(_, p, prop)| {
            let prop = prop.as_deref()?;
            let property = CHANNELS.iter().find(|c| **c == prop)?;
            scene.objects.get(p).filter(|o| o.class == "Model").map(|_| (p.clone(), *property))
        }) else {
            continue;
        };
        let np = props(o.node);
        let default = |a: &str, d: f64| {
            np.get(a).and_then(|v| v.first()).and_then(Value::as_f64).unwrap_or(d)
        };
        let base = if property == "Lcl Scaling" { 1.0 } else { 0.0 };
        let defaults = [default("d|X", base), default("d|Y", base), default("d|Z", base)];
        let mut axes: [Option<Curve>; 3] = [None, None, None];
        for (curve, _, prop) in scene.children_of(node) {
            let Some(c) = scene.objects.get(curve).filter(|o| o.class == "AnimationCurve") else {
                continue;
            };
            let axis = match prop.as_deref() {
                Some("d|X") => 0,
                Some("d|Y") => 1,
                Some("d|Z") => 2,
                _ => continue,
            };
            axes[axis] = Curve::parse(c.node);
        }
        out.push(Channel { model, property, axes, defaults });
    }
    out
}
/// Models that skin clusters link to.
fn cluster_links(scene: &Scene) -> HashSet<String> {
    let mut out = HashSet::new();
    for key in &scene.order {
        let o = &scene.objects[key];
        if o.class == "Deformer" && o.subtype == "Cluster" {
            for (c, _, _) in scene.children_of(key) {
                if scene.objects.get(c).is_some_and(|o| o.class == "Model") {
                    out.insert(c.clone());
                }
            }
        }
    }
    // FBX 5 skins: `Link` nodes inside the mesh model.
    for g in scene.mesh_geometries() {
        if let Some((None, links)) = clusters(scene, g) {
            out.extend(links.into_iter().map(|(link, _)| link));
        }
    }
    out
}

/// The skin deformer's node (FBX 7) and each cluster as (bone model key, node).
type Clusters<'a> = (Option<&'a Node>, Vec<(String, &'a Node)>);

/// A geometry's skin clusters as (bone model key, cluster node), with the
/// skin deformer's node: FBX 7 `Deformer` "Skin" → "Cluster"s, or FBX 5
/// `Link` nodes inside the mesh model (each a cluster, as ufbx reads
/// them; no skin node). `None` when the geometry has no skin.
fn clusters<'a>(scene: &'a Scene, geometry: &str) -> Option<Clusters<'a>> {
    let skin = scene.children_of(geometry).find_map(|(c, _, _)| {
        scene.objects.get(c).filter(|o| o.class == "Deformer" && o.subtype == "Skin").map(|_| c)
    });
    if let Some(skin) = skin {
        let mut out = Vec::new();
        for (cluster, _, _) in scene.children_of(skin) {
            let Some(o) = scene.objects.get(cluster) else { continue };
            if !(o.class == "Deformer" && o.subtype == "Cluster") {
                continue;
            }
            if let Some(link) = scene.children_of(cluster).find_map(|(c, _, _)| {
                scene.objects.get(c).filter(|o| o.class == "Model").map(|_| c.clone())
            }) {
                out.push((link, o.node));
            }
        }
        return Some((Some(scene.objects[skin].node), out));
    }
    let node = scene.objects.get(geometry)?.node;
    let links: Vec<(String, &Node)> = node
        .children_named("Link")
        .filter_map(|l| {
            let name = l.values.first().and_then(Value::as_str)?;
            let wanted = super::scene::clean_name(name);
            let key = if scene.objects.get(name).is_some_and(|o| o.class == "Model") {
                name.to_string()
            } else {
                scene
                    .order
                    .iter()
                    .find(|k| {
                        scene.objects[*k].class == "Model" && scene.objects[*k].name == wanted
                    })?
                    .clone()
            };
            Some((key, l))
        })
        .collect();
    (!links.is_empty()).then_some((None, links))
}

/// Sixteen numbers, column by column (translation last), as a matrix;
/// all zero when the file has none (as ufbx treats a missing one).
fn matrix(v: &[f64]) -> M4 {
    if v.len() < 16 {
        return [[0.0; 4]; 4];
    }
    let mut m = [[0.0; 4]; 4];
    for (c, col) in m.iter_mut().enumerate() {
        for (r, cell) in col.iter_mut().enumerate() {
            *cell = v[c * 4 + r];
        }
    }
    m
}

fn to_f32(m: &M4) -> [[f32; 4]; 4] {
    m.map(|c| c.map(|v| v as f32))
}

/// General 4×4 inverse (identity when singular).
pub(super) fn invert(m: &M4) -> M4 {
    // Flattened column-major, the classic cofactor expansion.
    let a: Vec<f64> = m.iter().flatten().copied().collect();
    let mut inv = [0.0f64; 16];
    inv[0] = a[5] * a[10] * a[15] - a[5] * a[11] * a[14] - a[9] * a[6] * a[15]
        + a[9] * a[7] * a[14]
        + a[13] * a[6] * a[11]
        - a[13] * a[7] * a[10];
    inv[4] = -a[4] * a[10] * a[15] + a[4] * a[11] * a[14] + a[8] * a[6] * a[15]
        - a[8] * a[7] * a[14]
        - a[12] * a[6] * a[11]
        + a[12] * a[7] * a[10];
    inv[8] = a[4] * a[9] * a[15] - a[4] * a[11] * a[13] - a[8] * a[5] * a[15]
        + a[8] * a[7] * a[13]
        + a[12] * a[5] * a[11]
        - a[12] * a[7] * a[9];
    inv[12] = -a[4] * a[9] * a[14] + a[4] * a[10] * a[13] + a[8] * a[5] * a[14]
        - a[8] * a[6] * a[13]
        - a[12] * a[5] * a[10]
        + a[12] * a[6] * a[9];
    inv[1] = -a[1] * a[10] * a[15] + a[1] * a[11] * a[14] + a[9] * a[2] * a[15]
        - a[9] * a[3] * a[14]
        - a[13] * a[2] * a[11]
        + a[13] * a[3] * a[10];
    inv[5] = a[0] * a[10] * a[15] - a[0] * a[11] * a[14] - a[8] * a[2] * a[15]
        + a[8] * a[3] * a[14]
        + a[12] * a[2] * a[11]
        - a[12] * a[3] * a[10];
    inv[9] = -a[0] * a[9] * a[15] + a[0] * a[11] * a[13] + a[8] * a[1] * a[15]
        - a[8] * a[3] * a[13]
        - a[12] * a[1] * a[11]
        + a[12] * a[3] * a[9];
    inv[13] = a[0] * a[9] * a[14] - a[0] * a[10] * a[13] - a[8] * a[1] * a[14]
        + a[8] * a[2] * a[13]
        + a[12] * a[1] * a[10]
        - a[12] * a[2] * a[9];
    inv[2] = a[1] * a[6] * a[15] - a[1] * a[7] * a[14] - a[5] * a[2] * a[15]
        + a[5] * a[3] * a[14]
        + a[13] * a[2] * a[7]
        - a[13] * a[3] * a[6];
    inv[6] = -a[0] * a[6] * a[15] + a[0] * a[7] * a[14] + a[4] * a[2] * a[15]
        - a[4] * a[3] * a[14]
        - a[12] * a[2] * a[7]
        + a[12] * a[3] * a[6];
    inv[10] = a[0] * a[5] * a[15] - a[0] * a[7] * a[13] - a[4] * a[1] * a[15]
        + a[4] * a[3] * a[13]
        + a[12] * a[1] * a[7]
        - a[12] * a[3] * a[5];
    inv[14] = -a[0] * a[5] * a[14] + a[0] * a[6] * a[13] + a[4] * a[1] * a[14]
        - a[4] * a[2] * a[13]
        - a[12] * a[1] * a[6]
        + a[12] * a[2] * a[5];
    inv[3] = -a[1] * a[6] * a[11] + a[1] * a[7] * a[10] + a[5] * a[2] * a[11]
        - a[5] * a[3] * a[10]
        - a[9] * a[2] * a[7]
        + a[9] * a[3] * a[6];
    inv[7] = a[0] * a[6] * a[11] - a[0] * a[7] * a[10] - a[4] * a[2] * a[11]
        + a[4] * a[3] * a[10]
        + a[8] * a[2] * a[7]
        - a[8] * a[3] * a[6];
    inv[11] = -a[0] * a[5] * a[11] + a[0] * a[7] * a[9] + a[4] * a[1] * a[11]
        - a[4] * a[3] * a[9]
        - a[8] * a[1] * a[7]
        + a[8] * a[3] * a[5];
    inv[15] = a[0] * a[5] * a[10] - a[0] * a[6] * a[9] - a[4] * a[1] * a[10]
        + a[4] * a[2] * a[9]
        + a[8] * a[1] * a[6]
        - a[8] * a[2] * a[5];
    let det = a[0] * inv[0] + a[1] * inv[4] + a[2] * inv[8] + a[3] * inv[12];
    if det.abs() < 1e-300 || !det.is_finite() {
        return super::scene::IDENTITY;
    }
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, cell) in col.iter_mut().enumerate() {
            *cell = inv[c * 4 + r] / det;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_undoes_a_transform() {
        let m: M4 = [
            [2.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 3.0, 0.0],
            [0.0, -1.0, 0.0, 0.0],
            [4.0, 5.0, 6.0, 1.0],
        ];
        let p = mul(&invert(&m), &m);
        for (c, col) in p.iter().enumerate() {
            for (r, v) in col.iter().enumerate() {
                let want = if c == r { 1.0 } else { 0.0 };
                assert!((v - want).abs() < 1e-12, "{p:?}");
            }
        }
    }
}
