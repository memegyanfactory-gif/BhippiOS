//! Blender materials as metallic-roughness ones: the Principled shader's
//! values and images, plain shaders, and materials without nodes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use super::file::Item;
use crate::model::{Material, Model, TextureSource};

struct Link<'a> {
    node: u64,
    socket: u64,
    from: Item<'a>,
}

/// The links of a node tree, by where they go.
struct Tree<'a>(Vec<Link<'a>>);

impl<'a> Tree<'a> {
    fn new(tree: &Item<'a>) -> Self {
        let link = |l: &Item<'a>| {
            let from = l.follow("fromnode")?.first()?;
            Some(Link { node: l.pointer("tonode"), socket: l.pointer("tosock"), from })
        };
        Self(tree.list("links").iter().filter_map(link).collect())
    }

    fn before<'t>(&'t self, node: &Item<'a>) -> impl Iterator<Item = &'t Link<'a>> + use<'t, 'a> {
        let node = node.address();
        self.0.iter().filter(move |l| l.node == node)
    }

    /// What is plugged into a socket (looking through reroutes).
    fn source(&self, node: &Item<'a>, socket: &Item<'a>) -> Option<Item<'a>> {
        let mut found = self.before(node).find(|l| l.socket == socket.address())?.from;
        for _ in 0..64 {
            if found.text("idname") != "NodeReroute" {
                break;
            }
            found = self.before(&found).next()?.from;
        }
        Some(found)
    }

    /// The nearest node upstream (itself first) that `want` accepts.
    fn upstream(&self, from: Item<'a>, want: impl Fn(&Item<'a>) -> bool) -> Option<Item<'a>> {
        let mut seen = HashSet::new();
        let mut queue = VecDeque::from([from]);
        while let Some(node) = queue.pop_front() {
            if want(&node) {
                return Some(node);
            }
            if seen.insert(node.address()) {
                queue.extend(self.before(&node).map(|l| l.from));
            }
        }
        None
    }
}

fn socket<'a>(node: &Item<'a>, names: &[&str]) -> Option<Item<'a>> {
    let inputs = node.list("inputs");
    names.iter().find_map(|n| inputs.iter().find(|s| s.text("name") == *n).copied())
}

fn value(socket: &Item) -> Vec<f32> {
    let value = socket.follow("default_value").and_then(|i| i.first());
    value.map(|v| v.numbers("value").iter().map(|n| *n as f32).collect()).unwrap_or_default()
}

fn is(node: &Item, what: &str) -> bool {
    node.text("idname").contains(what)
}

/// Turns materials into the model's, each once.
pub struct Materials {
    folder: PathBuf,
    done: HashMap<u64, usize>,
    images: HashMap<u64, Option<usize>>,
    /// What was left out, per material.
    pub notes: Vec<String>,
}

impl Materials {
    /// `folder`: where the .blend file is, for images named relative to it.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
            done: HashMap::new(),
            images: HashMap::new(),
            notes: Vec::new(),
        }
    }

    pub fn get(&mut self, model: &mut Model, item: &Item) -> usize {
        if let Some(i) = self.done.get(&item.address()) {
            return *i;
        }
        let mut out = Material { name: item.id_name(), ..Material::default() };
        let tree = item.follow("nodetree").and_then(|t| t.first());
        match tree.filter(|_| item.int("use_nodes") != 0 || !item.has("use_nodes")) {
            Some(tree) => self.read_nodes(model, &tree, &mut out),
            None => {
                if let (Some(r), Some(g), Some(b)) = (item.f32("r"), item.f32("g"), item.f32("b")) {
                    out.base_color = [r, g, b, 1.0];
                }
                if item.has_pointers("mtex") {
                    self.notes.push(format!("{}: its textures of Blender 2.7", out.name));
                }
                // Blender 2.7's own renderer had neither of these.
                if let Some(v) = item.f32("metallic") {
                    out.metallic = v.clamp(0.0, 1.0);
                    out.roughness = item.f32("roughness").unwrap_or(out.roughness).clamp(0.0, 1.0);
                }
            }
        }
        model.materials.push(out);
        self.done.insert(item.address(), model.materials.len() - 1);
        model.materials.len() - 1
    }

    fn read_nodes(&mut self, model: &mut Model, tree: &Item, out: &mut Material) {
        const ACTIVE: i64 = 1 << 6;
        let nodes = tree.list("nodes");
        let links = Tree::new(tree);
        let outputs = || nodes.iter().filter(|n| is(n, "ShaderNodeOutputMaterial"));
        let output = outputs().find(|n| n.int("flag") & ACTIVE != 0).or_else(|| outputs().next());
        let surface = output.and_then(|o| links.source(o, &socket(o, &["Surface"])?));
        let Some(surface) = surface else {
            self.notes.push(format!("{}: no surface shader", out.name));
            return;
        };
        let shader = links
            .upstream(surface, |n| is(n, "BsdfPrincipled"))
            .or_else(|| links.upstream(surface, |n| is(n, "Bsdf") || is(n, "Emission")));
        let Some(shader) = shader else {
            self.notes.push(format!("{}: its shader \"{}\"", out.name, surface.text("name")));
            return;
        };
        if shader.address() != surface.address() {
            self.notes.push(format!("{}: the other shaders mixed into it", out.name));
        }
        let colour = |names: &[&str]| {
            let s = socket(&shader, names)?;
            let v = value(&s);
            Some((s, [*v.first()?, *v.get(1)?, *v.get(2)?]))
        };
        let number = |name: &str| {
            let v = value(&socket(&shader, &[name])?).first().copied()?;
            v.is_finite().then_some(v)
        };
        if is(&shader, "Emission") {
            if let Some((_, c)) = colour(&["Color"]) {
                let strength = number("Strength").unwrap_or(1.0);
                out.emissive = c.map(|v| (v * strength).max(0.0));
                out.base_color = [0.0, 0.0, 0.0, 1.0];
            }
            return;
        }
        if let Some((s, c)) = colour(&["Base Color", "Color"]) {
            let alpha = number("Alpha").unwrap_or(1.0).clamp(0.0, 1.0);
            out.base_color = [c[0], c[1], c[2], alpha];
            if let Some(source) = links.source(&shader, &s) {
                if !is(&source, "TexImage") {
                    self.notes.push(format!("{}: the nodes that make its colour", out.name));
                }
                let image = links.upstream(source, |n| is(n, "TexImage") && n.pointer("id") != 0);
                let image = image.and_then(|n| n.follow("id")?.first());
                out.base_color_texture = image.and_then(|i| self.image(model, &i));
                let shown = if out.base_color_texture.is_some() { 1.0 } else { 0.8 };
                out.base_color = [shown, shown, shown, alpha];
            }
        }
        let metal = if is(&shader, "Glossy") || is(&shader, "Anisotropic") { 1.0 } else { 0.0 };
        out.metallic = number("Metallic").unwrap_or(metal).clamp(0.0, 1.0);
        out.roughness = number("Roughness").unwrap_or(out.roughness).clamp(0.0, 1.0);
        if let Some((_, c)) = colour(&["Emission Color", "Emission"]) {
            // Files before 2.91 have no strength: the colour alone glows.
            let strength = number("Emission Strength").unwrap_or(1.0);
            out.emissive = c.map(|v| (v * strength).max(0.0));
        }
        for name in ["Metallic", "Roughness", "Normal", "Alpha"] {
            if socket(&shader, &[name]).and_then(|s| links.source(&shader, &s)).is_some() {
                self.notes.push(format!("{}: its {} map", out.name, name.to_lowercase()));
            }
        }
    }

    fn image(&mut self, model: &mut Model, image: &Item) -> Option<usize> {
        if let Some(slot) = self.images.get(&image.address()) {
            return *slot;
        }
        let name = image.id_name();
        // "filepath" in Blender's own words, "name" in its files.
        let path = if image.has("filepath") { image.text("filepath") } else { image.text("name") };
        let of_list = image.list("packedfiles").first().and_then(|p| p.follow("packedfile"));
        let packed = of_list.or_else(|| image.follow("packedfile")).and_then(|p| p.first());
        let bytes = packed.and_then(|p| {
            let n = usize::try_from(p.int("size")).ok()?;
            Some(p.follow("data")?.bytes.get(..n)?.to_vec())
        });
        let source = match bytes {
            Some(bytes) => Some(TextureSource::Bytes(bytes)),
            None if path.is_empty() => None,
            None => Some(TextureSource::Files(self.places(&path))),
        };
        if source.is_none() {
            self.notes.push(format!("{name}: an image made inside Blender"));
        }
        let slot = source.map(|s| model.pending_texture(s, name));
        self.images.insert(image.address(), slot);
        slot
    }

    /// Where an image may be: as the file says, then beside the file.
    fn places(&self, path: &str) -> Vec<PathBuf> {
        let text = path.replace('\\', "/");
        let mut out = vec![match text.strip_prefix("//") {
            Some(relative) => self.folder.join(relative),
            None => PathBuf::from(&text),
        }];
        if let Some(name) = text.rsplit('/').next().filter(|n| !n.is_empty()) {
            out.extend(["", "textures"].map(|d| self.folder.join(d).join(name)));
        }
        out
    }
}
