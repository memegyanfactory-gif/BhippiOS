//! Materials of the library (`bhippi_material`) on the parts of a thing: the
//! component `looks`. It belongs to the one thing it is put on. The model's
//! file and the library stay as they are, and without it a thing is drawn as
//! its file says. `render::looks` draws it.
use std::borrow::Cow;
use std::path::Path;

use bhippi_material::{Library, Material, PHOTO};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::world::{EngineError, Registry, SceneComponent, World};

/// A material on a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Laid {
    /// The part: the name of the material that the model's file has there.
    /// Without it the material is on all of the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// The name of a material of the library, such as `steel-brushed`.
    pub look: String,
    /// What is different from the library's: `{ "rust.spread": 0.4 }`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub set: Map<String, Value>,
}

/// Materials of the library on the parts of a model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Looks {
    /// One with a part's name counts there and not one for all of the model;
    /// of two for the same the later one counts.
    pub parts: Vec<Laid>,
}

impl Looks {
    /// What is on the part with this name.
    pub fn on(&self, part: &str) -> Option<&Laid> {
        let last = |name: Option<&str>| self.parts.iter().rev().find(|l| l.part.as_deref() == name);
        last(Some(part)).or_else(|| last(None))
    }
}

impl SceneComponent for Looks {
    // A material that is not in the library must not keep a scene from being
    // read: the renderer says so and draws the part as its file has it.
    fn check(&self) -> Result<(), String> {
        match self.parts.iter().position(|l| l.look.trim().is_empty()) {
            Some(i) => Err(format!("parts[{i}].look must be the name of a material")),
            None => Ok(()),
        }
    }
}

/// Where a project has the pictures of a photograph that a material is
/// painted from.
pub fn pictures_of(photograph: &str) -> [String; 3] {
    PHOTO.map(|file| format!("assets/materials/{photograph}/{file}"))
}

/// Where a project has a material that is not in the program.
pub fn recipe_of(look: &str) -> String {
    format!("assets/materials/{look}/{look}.material.json")
}

/// A material by its name: the program's, or else the project's own.
pub fn material<'a>(
    library: &'a Library,
    project: &Path,
    look: &str,
) -> Result<Cow<'a, Material>, String> {
    let ours = library.material(look);
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if ours.is_err()
        && !look.is_empty()
        && look.chars().all(plain)
        && let Ok(text) = std::fs::read_to_string(project.join(recipe_of(look)))
    {
        return Material::read(look, &text).map(Cow::Owned);
    }
    ours.map(Cow::Borrowed)
}

/// What is wrong with the materials on the things of a scene, and the
/// files that they need.
pub(crate) fn check(world: &World, project: &Path, file: &str) -> (Vec<EngineError>, Vec<String>) {
    let library = Library::built_in();
    let (mut wrong, mut pictures) = (Vec::new(), Vec::new());
    for (e, looks) in world.query::<Looks>() {
        let at = |i: usize| format!("{file}: {}/looks/parts/{i}", world.name_of(e));
        for (i, laid) in looks.parts.iter().enumerate() {
            if library.materials.get(&laid.look).is_none() {
                pictures.push(recipe_of(&laid.look));
            }
            let m =
                material(library, project, &laid.look).and_then(|m| m.changed(library, &laid.set));
            let m = match m {
                Ok(m) => m,
                Err(e) => {
                    let fix = "material_search finds materials, material_read has what can be set.";
                    wrong.push(EngineError::new("bad_look", at(i), e).fix(fix));
                    continue;
                }
            };
            for path in library.photographs(&m).into_iter().flat_map(pictures_of) {
                if !project.join(&path).is_file() {
                    let told = format!("{} is painted from '{path}', which is missing.", laid.look);
                    let fix =
                        "Lay the material on again with material_put: it brings its pictures.";
                    wrong.push(EngineError::new("missing_file", at(i), told).fix(fix));
                }
                pictures.push(path);
            }
        }
    }
    (wrong, pictures)
}

pub fn register(registry: &mut Registry) {
    registry.register::<Looks>("looks");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_name_counts_more_than_all_and_the_later_one_more_than_the_earlier() {
        let looks: Looks = serde_json::from_value(json!({ "parts": [
            { "part": "paint", "look": "gold-polished" },
            { "look": "paint-machine" },
            { "part": "paint", "look": "steel-brushed", "set": { "metal.rough": 0.3 } },
        ] }))
        .unwrap();
        assert_eq!(looks.on("paint").unwrap().look, "steel-brushed");
        assert_eq!(looks.on("glass").unwrap().look, "paint-machine");
        assert!(looks.check().is_ok());
        assert_eq!(Looks::default().on("paint"), None);
        let again = serde_json::to_value(&looks).unwrap();
        assert_eq!(
            again["parts"][1],
            json!({ "look": "paint-machine" }),
            "nothing is written twice"
        );
        let bad: Looks = serde_json::from_value(json!({ "parts": [{ "look": " " }] })).unwrap();
        assert!(bad.check().unwrap_err().contains("parts[0]"));
    }
}
