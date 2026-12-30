//! What the editor's inspector shows and accepts (engine plan G4.4): the
//! components of one entity as a flat list of typed fields. Types, choices
//! and help come from the component registry's own schemas, so a component
//! added to the engine is editable without any work here.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::files::kinds::UiNode;
use crate::files::{FileKind, prefab::merge, schema, validate::walk};
use crate::world::{Registry, StableId, World};

/// How a field is edited.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FieldKind {
    Number {
        integer: bool,
        min: Option<f64>,
    },
    Toggle,
    Text,
    Choice {
        options: Vec<String>,
    },
    /// Numbers side by side, each with a short name.
    Vector {
        names: Vec<String>,
    },
    /// Red, green, blue and sometimes alpha.
    Color {
        alpha: bool,
    },
    /// A quaternion, shown as degrees around X, Y and Z.
    Rotation,
    /// A project file with one of these extensions.
    File {
        extensions: Vec<String>,
    },
    /// Shown only: lists, maps and the parts that decide a shape's fields.
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    /// The place inside the component, as a JSON pointer.
    pub path: String,
    pub label: String,
    /// The engine's own description, for a tooltip.
    pub help: String,
    pub kind: FieldKind,
    /// May be left out (`value` is then null).
    pub optional: bool,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub component: String,
    pub fields: Vec<Field>,
}

/// One entity, as the inspector shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub id: StableId,
    /// A HUD widget instead of an entity (the id is then 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget: Option<String>,
    pub name: String,
    pub parts: Vec<Part>,
    /// Project files the entity's file fields can take.
    pub files: Vec<String>,
}

/// One field to set; no value leaves an optional field out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub value: Option<Value>,
}

/// What the engine writes for itself: nothing to set by hand.
const KEPT: &[(&str, &str)] = &[("animation", "/finished"), ("animation", "/fading")];

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp"];

/// File fields are plain strings in the schema: which ones they are.
fn file_kind(component: &str, path: &str) -> Option<FieldKind> {
    let extensions = match (component, path) {
        ("mesh", "/model") => bhippi_formats::EXTENSIONS,
        ("sprite", "/image") | ("tilemap", "/tileset") => PICTURES,
        ("audio-source", "/sound") => &["ogg", "wav", "mp3", "flac"],
        ("widget", "/image") => PICTURES,
        ("environment", "/baked") => &["light"],
        _ => return None,
    };
    Some(FieldKind::File { extensions: extensions.iter().map(|e| e.to_string()).collect() })
}

/// Whether the engine draws files with this extension as models.
pub fn is_model(extension: &str) -> bool {
    bhippi_formats::EXTENSIONS.contains(&extension)
}

fn has_extension(file: &str, extensions: &[String]) -> bool {
    file.rsplit_once('.').is_some_and(|(_, e)| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// "max_slope_degrees" as "Max slope degrees".
fn title(key: &str) -> String {
    let mut s = key.replace(['_', '-'], " ");
    if let Some(first) = s.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    s
}

fn is_color(component: &str, key: &str) -> bool {
    component == "sky"
        || ["color", "tint", "emissive", "background"].iter().any(|w| key.contains(w))
        || (component, key) == ("mesh", "paint")
}

/// Follows `$ref`, drops "or null" and picks the variant `value` has.
fn resolve<'a>(root: &'a Value, mut s: &'a Value, value: &Value) -> (&'a Value, bool) {
    let mut optional = false;
    // Schemas nest only a few levels; the bound guards a self-reference.
    for _ in 0..8 {
        if let Some(target) = s["$ref"].as_str().and_then(|r| r.strip_prefix('#')) {
            let Some(next) = root.pointer(target) else { break };
            s = next;
        } else if let Some(any) = s["anyOf"].as_array() {
            let is_null = |v: &&Value| v["type"] == "null";
            optional |= any.iter().any(|v| is_null(&v));
            let Some(next) = any.iter().find(|v| !is_null(v)) else { break };
            s = next;
        } else if let Some(variant) = s["oneOf"].as_array().and_then(|all| {
            all.iter().find(|v| {
                v["properties"].as_object().is_some_and(|p| {
                    p.iter().any(|(k, v)| !v["const"].is_null() && v["const"] == value[k])
                })
            })
        }) {
            s = variant;
        } else {
            break;
        }
    }
    optional |= s["type"].as_array().is_some_and(|t| t.iter().any(|t| t == "null"));
    (s, optional)
}

fn has_type(s: &Value, name: &str) -> bool {
    s["type"] == name || s["type"].as_array().is_some_and(|t| t.iter().any(|t| t == name))
}

/// The names of a schema that is only a choice between words.
fn choices(s: &Value) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut add = |v: &Value| {
        if let Some(word) = v["const"].as_str() {
            out.push(word.to_string());
        }
        for word in v["enum"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            out.push(word.to_string());
        }
    };
    add(s);
    s["oneOf"].as_array().into_iter().flatten().for_each(&mut add);
    (!out.is_empty()).then_some(out)
}

struct Reader<'a> {
    root: &'a Value,
    component: &'a str,
    out: Vec<Field>,
}

impl Reader<'_> {
    fn read(&mut self, schema: &Value, value: &Value, path: String, label: String, depth: usize) {
        let (s, optional) = resolve(self.root, schema, value);
        let help = [schema, s]
            .iter()
            .find_map(|s| s["description"].as_str())
            .unwrap_or_default()
            .replace('\n', " ");
        let key = path.rsplit('/').next().unwrap_or_default().to_string();
        if let Some(properties) = s["properties"].as_object()
            && depth < 4
            && value.is_object()
        {
            for (k, v) in properties {
                // A shape's own fields read "Shape radius", not "Radius".
                let label = if label.is_empty() {
                    title(k)
                } else {
                    format!("{label} {}", title(k).to_lowercase())
                };
                self.read(v, &value[k], format!("{path}/{k}"), label, depth + 1);
            }
            return;
        }
        if path.is_empty() {
            return; // a component without fields: having it is all it says
        }
        let numbers = has_type(s, "array")
            && s["minItems"] == s["maxItems"]
            && (2..=4).contains(&s["maxItems"].as_u64().unwrap_or(0))
            && s["items"]["type"] == "number";
        let mut shown = value.clone();
        let kind = if let Some(kind) = file_kind(self.component, &path) {
            kind
        } else if self.component == "transform" && key == "rotation" {
            FieldKind::Rotation
        } else if numbers {
            let n = s["maxItems"].as_u64().unwrap_or(0) as usize;
            if n > 2 && is_color(self.component, &key) {
                FieldKind::Color { alpha: n == 4 }
            } else {
                FieldKind::Vector {
                    names: ["X", "Y", "Z", "W"][..n].iter().map(|s| s.to_string()).collect(),
                }
            }
        } else if !s["const"].is_null() {
            FieldKind::Fixed
        } else if let Some(options) = choices(s) {
            FieldKind::Choice { options }
        } else if has_type(s, "boolean") {
            FieldKind::Toggle
        } else if has_type(s, "number") || has_type(s, "integer") {
            FieldKind::Number { integer: has_type(s, "integer"), min: s["minimum"].as_f64() }
        } else if has_type(s, "string") {
            FieldKind::Text
        } else {
            // Long lists stay in the file; only their length is told.
            let count =
                value.as_array().map(Vec::len).or_else(|| value.as_object().map(|o| o.len()));
            shown = count.map_or(Value::Null, |n| {
                json!(if n == 1 { "1 item".to_string() } else { format!("{n} items") })
            });
            FieldKind::Fixed
        };
        self.out.push(Field { path, label, help, kind, optional, value: shown });
    }
}

fn parts(world: &World, registry: &Registry, id: StableId) -> Vec<Part> {
    let Some(e) = world.entity(id) else { return Vec::new() };
    let root = schema(FileKind::Scene, registry);
    let types = &root["$defs"]["Entity"]["properties"]["components"]["properties"];
    let mut list: Vec<Part> = registry
        .names()
        .filter_map(|name| {
            let value = match registry.get_json(world, e, name) {
                Some(v) => v,
                // Every entity stands somewhere, written down or not.
                None if name == "transform" => {
                    serde_json::to_value(crate::world::Transform::default()).ok()?
                }
                None => return None,
            };
            let mut r = Reader { root: &root, component: name, out: Vec::new() };
            r.read(&types[name], &value, String::new(), String::new(), 0);
            r.out.retain(|f| !KEPT.contains(&(name, f.path.as_str())));
            Some(Part { component: name.to_string(), fields: r.out })
        })
        .collect();
    // Place, then look, then the rest by name.
    list.sort_by_key(|p| match p.component.as_str() {
        "transform" => 0,
        "mesh" | "sprite" => 1,
        _ => 2,
    });
    list
}

/// The entity's fields, or `None` when it is gone.
pub fn details(
    world: &World,
    registry: &Registry,
    project: &Path,
    id: StableId,
) -> Option<Details> {
    let e = world.entity(id)?;
    let parts = parts(world, registry, id);
    let files = files_for(&parts, project);
    Some(Details { id, widget: None, name: world.name_of(e), parts, files })
}

/// A HUD widget's fields.
pub fn widget_details(node: &UiNode, registry: &Registry, project: &Path) -> Details {
    let parts = vec![widget_part(node, registry)];
    let files = files_for(&parts, project);
    Details { id: StableId(0), widget: Some(node.id.clone()), name: node.id.clone(), parts, files }
}

fn widget_part(node: &UiNode, registry: &Registry) -> Part {
    let root = schema(FileKind::Ui, registry);
    // Through text, so numbers read as they are written (0.2, not 0.2000…3).
    let value = serde_json::to_string(node).ok().and_then(|t| serde_json::from_str(&t).ok());
    let mut r = Reader { root: &root, component: "widget", out: Vec::new() };
    let none = String::new;
    r.read(&root["properties"]["root"], &value.unwrap_or_default(), none(), none(), 0);
    // Scripts know a widget by its id, and its kind decides what it can do.
    r.out.retain(|f| !matches!(f.path.as_str(), "/id" | "/kind" | "/children"));
    Part { component: "widget".into(), fields: r.out }
}

fn files_for(parts: &[Part], project: &Path) -> Vec<String> {
    let wanted: Vec<String> = parts
        .iter()
        .flat_map(|p| &p.fields)
        .filter_map(|f| match &f.kind {
            FieldKind::File { extensions } => Some(extensions.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    walk(project)
        .into_iter()
        .filter(|f| f.starts_with("assets/") && has_extension(f, &wanted))
        .collect()
}

impl FieldKind {
    /// Reads one typed number.
    pub fn number(&self, text: &str) -> Result<f64, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Enter a number.".into());
        }
        let n: f64 = text.parse().map_err(|_| format!("\"{text}\" is not a number."))?;
        self.check_number(n)?;
        Ok(n)
    }

    fn check_number(&self, n: f64) -> Result<(), String> {
        if !(n as f32).is_finite() {
            return Err("The number is too large.".into());
        }
        if let Self::Number { integer, min } = self {
            if *integer && (n.fract() != 0.0 || n.abs() > f64::from(u32::MAX)) {
                return Err("Enter a whole number.".into());
            }
            if min.is_some_and(|m| n < m) {
                return Err(format!("Enter {} or more.", min.unwrap_or_default()));
            }
        }
        Ok(())
    }

    /// The number as the file holds it (whole numbers without a dot).
    pub fn number_value(&self, n: f64) -> Value {
        if matches!(self, Self::Number { integer: true, .. }) { json!(n as i64) } else { json!(n) }
    }

    fn check(&self, value: &Value, project: &Path) -> Result<(), String> {
        let numbers = |n: usize| {
            let list = value.as_array().filter(|a| a.len() == n);
            let Some(list) = list else { return Err(format!("This takes {n} numbers.")) };
            list.iter().try_for_each(|v| {
                self.check_number(v.as_f64().ok_or_else(|| "Enter a number.".to_string())?)
            })
        };
        match self {
            Self::Number { .. } => self.check_number(value.as_f64().ok_or("Enter a number.")?),
            Self::Toggle => value.as_bool().map(drop).ok_or_else(|| "This is on or off.".into()),
            Self::Text => value.as_str().map(drop).ok_or_else(|| "This takes text.".into()),
            Self::Choice { options } => match value.as_str() {
                Some(v) if options.iter().any(|o| o == v) => Ok(()),
                _ => Err(format!("Choose one of: {}.", options.join(", "))),
            },
            Self::Vector { names } => numbers(names.len()),
            Self::Color { alpha } => numbers(if *alpha { 4 } else { 3 }),
            Self::Rotation => numbers(4),
            Self::File { extensions } => {
                let file = value.as_str().unwrap_or_default();
                if !has_extension(file, extensions) {
                    return Err(format!(
                        "This takes a file ending in .{}.",
                        extensions.join(", .")
                    ));
                }
                // From the project's own list, so no path leads outside it.
                if !walk(project).iter().any(|f| f == file) {
                    return Err(format!("\"{file}\" is not in the project."));
                }
                Ok(())
            }
            Self::Fixed => Err("This is changed in the scene file.".into()),
        }
    }
}

/// Checks `changes` to a HUD widget and makes them in its part of the file.
pub fn apply_widget(
    node: &UiNode,
    registry: &Registry,
    project: &Path,
    changes: &[Change],
    target: &mut Value,
) -> Result<(), (String, String)> {
    let part = widget_part(node, registry);
    for c in changes {
        set(&part, &json!({}), project, c, target, false)?;
    }
    Ok(())
}

/// Makes one change in `target`.
fn set(
    part: &Part,
    live: &Value,
    project: &Path,
    c: &Change,
    target: &mut Value,
    inherits: bool,
) -> Result<(), (String, String)> {
    let fail = |why: String| (c.path.clone(), why);
    let field = part
        .fields
        .iter()
        .find(|f| f.path == c.path)
        .ok_or_else(|| fail("There is no such field.".into()))?;
    let (parent, key) = c.path.rsplit_once('/').unwrap_or(("", &c.path));
    // Objects the file left to their defaults are written out first.
    let (mut node, mut at) = (target, String::new());
    for step in parent.split('/').skip(1) {
        at = format!("{at}/{step}");
        if !node[step].is_object() {
            node[step] = live.pointer(&at).cloned().unwrap_or_else(|| json!({}));
        }
        node = &mut node[step];
    }
    match &c.value {
        Some(v) => {
            field.kind.check(v, project).map_err(fail)?;
            node[key] = v.clone();
        }
        // Over a prefab's value, leaving out has to be said.
        None if field.optional && inherits => node[key] = Value::Null,
        None if field.optional => {
            if let Some(o) = node.as_object_mut() {
                o.remove(key);
            }
        }
        None => return Err(fail("This cannot be empty.".into())),
    }
    Ok(())
}

/// Checks `changes` to one component of an entity and returns the entity's
/// part of a scene file with them made. `entity` is that part as the file
/// has it; everything the changes do not name stays as it was. An error
/// comes with the path of its field. For an instance of a prefab,
/// `inherited` holds the prefab's own components: only what differs from
/// them is written.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    world: &World,
    registry: &Registry,
    project: &Path,
    id: StableId,
    component: &str,
    changes: &[Change],
    inherited: Option<&Value>,
    entity: &mut Value,
) -> Result<(), (String, String)> {
    let first = changes.first().map(|c| c.path.clone()).unwrap_or_default();
    let here = |why: String| (first.clone(), why);
    let e = world.entity(id).ok_or_else(|| here("The object no longer exists.".into()))?;
    let list = parts(world, registry, id);
    let part = list
        .iter()
        .find(|p| p.component == component)
        .ok_or_else(|| here(format!("The object has no '{component}'.")))?;
    let live = match inherited {
        None => registry.get_json(world, e, component).unwrap_or_else(|| json!({})),
        Some(_) => json!({}),
    };
    let target = &mut entity["components"][component];
    if !target.is_object() {
        *target = json!({});
    }
    for c in changes {
        set(part, &live, project, c, target, inherited.is_some())?;
    }
    let whole = match inherited {
        Some(base) if base[component].is_object() => merge(&base[component], target),
        _ => target.clone(),
    };
    // The component's own rules, before anything is written.
    let mut scratch = World::new();
    let e = scratch.spawn();
    registry.set_json(&mut scratch, e, component, &whole).map_err(|why| {
        let mut why = why;
        if let Some(first) = why.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        here(format!("{}.", why.trim_end_matches('.')))
    })
}

/// A rotation as degrees around X, Y and Z (turned Y, then X, then Z).
pub fn to_degrees(q: [f64; 4]) -> [f64; 3] {
    let len = q.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    let [x, y, z, w] = q.map(|v| v / len);
    let sin = (2.0 * (w * x - y * z)).clamp(-1.0, 1.0);
    let (yaw, roll) = if sin.abs() > 0.999_999 {
        // Straight up or down: all the turning goes to Y.
        ((2.0 * (w * y - x * z)).atan2(1.0 - 2.0 * (y * y + z * z)), 0.0)
    } else {
        (
            (2.0 * (w * y + x * z)).atan2(1.0 - 2.0 * (x * x + y * y)),
            (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (x * x + z * z)),
        )
    };
    [sin.asin(), yaw, roll].map(f64::to_degrees)
}

/// The quaternion of [`to_degrees`]'s angles.
pub fn from_degrees(angles: [f64; 3]) -> [f64; 4] {
    let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(|a| (a.to_radians() * 0.5).sin_cos());
    [
        cy * sx * cz + sy * cx * sz,
        sy * cx * cz - cy * sx * sz,
        cy * cx * sz - sy * sx * cz,
        cy * cx * cz + sy * sx * sz,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::load_scene;

    const SCENE: &str = r#"{ "version": 1, "entities": [ { "id": 7, "name": "Box", "components": {
        "mesh": { "primitive": "cube" }, "collider": { "shape": { "type": "sphere", "radius": 2 } },
        "light": {}, "emitter": {} } } ] }"#;

    fn field<'a>(d: &'a Details, component: &str, path: &str) -> &'a Field {
        let part = d.parts.iter().find(|p| p.component == component).unwrap();
        part.fields.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path}: {part:#?}"))
    }

    #[test]
    fn fields_take_their_types_from_the_registry() {
        let r = crate::registry();
        let w = load_scene(SCENE, &r, "s").unwrap();
        let d = details(&w, &r, Path::new("missing"), StableId(7)).unwrap();
        assert_eq!(d.parts[0].component, "transform");
        assert_eq!(d.parts[1].component, "mesh");
        assert_eq!(field(&d, "transform", "/rotation").kind, FieldKind::Rotation);
        assert_eq!(field(&d, "mesh", "/surface/color").kind, FieldKind::Color { alpha: true });
        assert_eq!(field(&d, "mesh", "/visible").kind, FieldKind::Toggle);
        let tint = field(&d, "mesh", "/tint");
        assert!(tint.optional && tint.value.is_null());
        assert_eq!(tint.kind, FieldKind::Color { alpha: true });
        assert_eq!(field(&d, "mesh", "/paint").kind, FieldKind::Color { alpha: false });
        let FieldKind::Choice { options } = &field(&d, "mesh", "/primitive").kind else { panic!() };
        assert_eq!(options.len(), crate::render::Primitive::ALL.len());
        assert!(options.iter().any(|o| o == "plane"), "a documented choice is there too");
        assert!(matches!(field(&d, "mesh", "/model").kind, FieldKind::File { .. }));
        // The fields of the shape it has, not of the others.
        let radius = field(&d, "collider", "/shape/radius");
        assert_eq!((radius.label.as_str(), radius.value.as_f64()), ("Shape radius", Some(2.0)));
        assert_eq!(field(&d, "collider", "/shape/type").kind, FieldKind::Fixed);
        let most = &field(&d, "emitter", "/max_particles").kind;
        assert_eq!(most, &FieldKind::Number { integer: true, min: Some(0.0) });
        assert!(!field(&d, "light", "/intensity").help.is_empty());
    }

    /// Every field of every component has an editor or a reason not to.
    #[test]
    fn only_lists_and_shape_names_are_fixed() {
        let r = crate::registry();
        for name in r.names() {
            let mut w = World::new();
            let e = w.spawn();
            if r.set_json(&mut w, e, name, &json!({})).is_err() {
                continue; // needs values of its own
            }
            let id = w.stable_id(e).unwrap();
            let d = details(&w, &r, Path::new("missing"), id).unwrap();
            for f in &d.parts.iter().find(|p| p.component == name).unwrap().fields {
                let expected = matches!(
                    (name, f.path.as_str()),
                    ("emitter", "/shape/kind")
                        | ("sprite-animation", "/clips")
                        | ("animation", "/shapes")
                        | ("parts", "/moved")
                        | ("moves", "/to")
                        | ("looks", "/parts")
                        | ("tilemap", "/tiles" | "/solid")
                        | ("sprite", "/grid")
                );
                assert_eq!(f.kind == FieldKind::Fixed, expected, "{name}{}", f.path);
            }
        }
    }

    #[test]
    fn changes_keep_the_rest_and_errors_name_their_field() {
        let r = crate::registry();
        let w = load_scene(SCENE, &r, "s").unwrap();
        let file: Value = serde_json::from_str(SCENE).unwrap();
        let run = |component: &str, path: &str, value: Option<Value>| {
            let mut entity = file["entities"][0].clone();
            let change = [Change { path: path.into(), value }];
            let nowhere = Path::new("missing");
            apply(&w, &r, nowhere, StableId(7), component, &change, None, &mut entity)
                .map(|()| entity)
        };
        let set = run("mesh", "/surface/roughness", Some(json!(0.25))).unwrap();
        assert_eq!(set["components"]["mesh"]["surface"]["roughness"], 0.25);
        assert_eq!(set["components"]["mesh"]["primitive"], "cube");
        assert_eq!(set["components"]["collider"], file["entities"][0]["components"]["collider"]);
        // A transform the file left out.
        let set = run("transform", "/translation", Some(json!([1, 2, 3]))).unwrap();
        assert_eq!(set["components"]["transform"], json!({ "translation": [1, 2, 3] }));
        for (component, path, value) in [
            ("mesh", "/surface/roughness", Some(json!(3))),
            ("mesh", "/surface/roughness", Some(json!("rough"))),
            ("mesh", "/surface/roughness", None),
            ("mesh", "/primitive", Some(json!("teapot"))),
            ("mesh", "/model", Some(json!("assets/models/gone.glb"))),
            ("mesh", "/model", Some(json!("../secret.glb"))),
            ("mesh", "/nothing", Some(json!(1))),
            ("emitter", "/max_particles", Some(json!(1.5))),
            ("emitter", "/max_particles", Some(json!(-1))),
            ("transform", "/rotation", Some(json!([0, 0, 0, 0]))),
            ("transform", "/translation", Some(json!([1e60, 0, 0]))),
            ("collider", "/shape/type", Some(json!("box"))),
            ("sprite", "/cell", Some(json!(1))),
        ] {
            let (at, why) = run(component, path, value.clone()).unwrap_err();
            assert_eq!(at, path, "{value:?}");
            assert!(why.ends_with('.') && why.len() > 8, "{why}");
        }
    }

    #[test]
    fn typed_numbers_are_read_or_explained() {
        let any = FieldKind::Number { integer: false, min: None };
        let whole = FieldKind::Number { integer: true, min: Some(0.0) };
        assert_eq!(any.number(" -0.5 "), Ok(-0.5));
        assert_eq!(whole.number_value(whole.number("12").unwrap()).to_string(), "12");
        for bad in ["", "abc", "1,5", "NaN", "inf", "1e60"] {
            assert!(any.number(bad).is_err(), "{bad}");
        }
        assert!(whole.number("1.5").is_err() && whole.number("-1").is_err());
    }

    #[test]
    fn degrees_and_quaternions_agree() {
        for angles in [[0., 0., 0.], [30., 45., 60.], [-80., 170., -20.], [10., -90., 5.]] {
            let back = to_degrees(from_degrees(angles));
            for (a, b) in angles.iter().zip(back) {
                assert!((a - b).abs() < 1e-6, "{angles:?} {back:?}");
            }
        }
        // One axis alone is the plain quaternion about it.
        let half = 15f64.to_radians();
        let q = from_degrees([0., 30., 0.]);
        assert!((q[1] - half.sin()).abs() < 1e-12 && (q[3] - half.cos()).abs() < 1e-12);
        // Straight up and down: the angles differ, the rotation does not.
        for x in [90., -90.] {
            let q = from_degrees([x, 40., 25.]);
            let p = from_degrees(to_degrees(q));
            let dot: f64 = q.iter().zip(p).map(|(a, b)| a * b).sum();
            assert!(dot.abs() > 1.0 - 1e-6, "{x}: {dot}");
        }
    }
}
