//! All surfaces and materials there are: those that lie in the program, or
//! those of a folder.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use crate::material::Material;
use crate::surface::{About, Surface};
use crate::{FILE, glsl, packed};

#[derive(Clone, Debug, Default)]
pub struct Library {
    /// The helpers that every surface has.
    pub tools: String,
    /// Helpers that only some ask for.
    pub parts: BTreeMap<String, String>,
    pub surfaces: BTreeMap<String, Surface>,
    pub materials: BTreeMap<String, Material>,
    /// What could not be read, and why.
    pub refused: Vec<String>,
}

/// The colour, the shape and the touch of a photograph, as JPEG files.
pub type Photo = [Cow<'static, [u8]>; 3];
/// What those files are called.
pub const PHOTO: [&str; 3] = ["color.jpg", "shape.jpg", "touch.jpg"];

impl Library {
    /// The one that lies in the program.
    pub fn built_in() -> &'static Self {
        static ALL: OnceLock<Library> = OnceLock::new();
        ALL.get_or_init(|| {
            let names = |start, end| packed::names(start, end).map(str::to_string).collect();
            Self::gather(names("surfaces/", ".glsl"), names("library/", FILE), &packed::text)
        })
    }

    /// The one in a folder that has `surfaces`, `library` and `pictures`.
    pub fn of(folder: &Path) -> Self {
        fn below(root: &Path, at: &str, end: &str, out: &mut Vec<String>) {
            for e in std::fs::read_dir(root.join(at)).into_iter().flatten().flatten() {
                let name = format!("{at}/{}", e.file_name().to_string_lossy());
                if e.path().is_dir() {
                    below(root, &name, end, out);
                } else if name.ends_with(end) {
                    out.push(name);
                }
            }
            out.sort();
        }
        let (mut surfaces, mut materials) = (Vec::new(), Vec::new());
        below(folder, "surfaces", ".glsl", &mut surfaces);
        below(folder, "library", FILE, &mut materials);
        Self::gather(surfaces, materials, &|name| std::fs::read_to_string(folder.join(name)).ok())
    }

    fn gather(
        surfaces: Vec<String>,
        materials: Vec<String>,
        text: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        let mut out = Self::default();
        let about = |name: &str| -> Option<About> {
            serde_json::from_str(&text(&format!("pictures/{name}/about.json"))?).ok()
        };
        let id = |name: &str, end| {
            let file = name.rsplit('/').next().unwrap_or(name);
            file.strip_suffix(end).unwrap_or(file).to_string()
        };
        for name in surfaces {
            let Some(text) = text(&name) else { continue };
            let id = id(&name, ".glsl");
            if text.starts_with("//!") {
                match Surface::read(&id, &text, about) {
                    Ok(s) => drop(out.surfaces.insert(id, s)),
                    Err(e) => out.refused.push(e),
                }
            } else if id == "tools" {
                out.tools = text;
            } else {
                out.parts.insert(id, text);
            }
        }
        for name in materials {
            let Some(text) = text(&name) else { continue };
            let id = id(&name, FILE);
            match Material::read(&id, &text) {
                Ok(m) => drop(out.materials.insert(id, m)),
                Err(e) => out.refused.push(e),
            }
        }
        out
    }

    pub fn material(&self, id: &str) -> Result<&Material, String> {
        self.materials.get(id).ok_or_else(|| {
            let near = near(id, self.materials.keys().map(String::as_str));
            format!("there is no material called {id}{}", or(&near))
        })
    }

    pub fn surface(&self, name: &str) -> Result<&Surface, String> {
        self.surfaces.get(name).ok_or_else(|| {
            let near = near(name, self.surfaces.keys().map(String::as_str));
            format!("there is no surface called {name}{}", or(&near))
        })
    }

    /// The program that paints a surface's tile.
    pub fn paint(&self, surface: &str) -> Result<String, String> {
        let s = self.surface(surface)?;
        let parts = s.needs.iter().map(|n| {
            let part = self.parts.get(n).map(String::as_str);
            part.ok_or_else(|| format!("{surface} needs {n}, which is not there"))
        });
        Ok(glsl::paint(&self.tools, &parts.collect::<Result<Vec<_>, _>>()?, s))
    }

    /// The program that paints the noise the masks are made of.
    pub fn noise(&self) -> String {
        glsl::noise(&self.tools)
    }

    /// The materials that go with every one of these words, the best first;
    /// all of a shelf when there are none.
    pub fn find(&self, words: &str, kind: &str) -> Vec<&Material> {
        let words: Vec<String> = words
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        let mut found: Vec<(u32, &Material)> = self
            .materials
            .values()
            .filter(|m| kind.is_empty() || m.kind == kind)
            .filter_map(|m| {
                let (name, family) = (m.name.to_lowercase(), m.family.to_lowercase());
                let about = m.about.to_lowercase();
                let has = |text: &str, w: &str| {
                    text.split(|c: char| !c.is_alphanumeric()).any(|t| t == w)
                };
                let mut score = 0;
                for w in &words {
                    // "bricks" finds "brick".
                    let one = w.strip_suffix('s').filter(|s| s.len() > 2).unwrap_or(w);
                    let any = |text: &str| has(text, w) || has(text, one);
                    score += if any(&name) || any(&m.id) {
                        8
                    } else if any(&family) || m.kind.contains(one) {
                        5
                    } else if m.layers.iter().any(|l| any(&l.surface.replace('_', " "))) {
                        4
                    } else if any(&about) {
                        3
                    } else if one.len() > 3 && (name.contains(one) || about.contains(one)) {
                        2
                    } else {
                        return None;
                    };
                }
                Some((score, m))
            })
            .collect();
        found.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| (&a.1.kind, a.1.order, &a.1.id).cmp(&(&b.1.kind, b.1.order, &b.1.id)))
        });
        found.into_iter().map(|(_, m)| m).collect()
    }

    /// The photographs that a material's layers are painted from.
    pub fn photographs(&self, m: &Material) -> Vec<&str> {
        let of = |s: &str| Some(self.surfaces.get(s)?.picture.as_ref()?.name.as_str());
        let mut out: Vec<&str> = m.layers.iter().filter_map(|l| of(&l.surface)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The shelves, and how many materials stand on each.
    pub fn kinds(&self) -> BTreeMap<&str, usize> {
        let mut out = BTreeMap::new();
        for m in self.materials.values() {
            *out.entry(m.kind.as_str()).or_default() += 1;
        }
        out
    }
}

/// A photograph that lies in the program: with the feature `pictures` only.
pub fn photo(name: &str) -> Option<Photo> {
    let one = |file: &str| packed::bytes(&format!("pictures/{name}/{file}")).map(Cow::Borrowed);
    let [color, shape, touch] = PHOTO.map(one);
    Some([color?, shape?, touch?])
}

/// The names most like one that is not there: at most three.
pub(crate) fn near<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> Vec<String> {
    let pairs = |s: &str| -> Vec<[char; 2]> {
        let c: Vec<char> = s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        c.windows(2).map(|w| [w[0], w[1]]).collect()
    };
    let want = pairs(name);
    let mut found: Vec<(usize, &str)> = all
        .filter_map(|one| {
            let has = pairs(one);
            let same = want.iter().filter(|p| has.contains(p)).count();
            let like = 200 * same / (want.len() + has.len()).max(1);
            (like >= 60).then_some((like, one))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    found.into_iter().take(3).map(|(_, n)| n.to_string()).collect()
}

pub(crate) fn or(near: &[String]) -> String {
    if near.is_empty() { String::new() } else { format!("; did you mean {}?", near.join(" or ")) }
}
