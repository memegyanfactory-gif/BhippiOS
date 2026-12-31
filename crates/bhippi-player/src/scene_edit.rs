//! The stopped editor's changes to the project: one history for all of them.
//!
//! A step holds every file a gesture touched, before and after, and what was
//! selected. Making, undoing and redoing a step are the same exchange of
//! files: each must still hold what the step expects (so a newer edit from
//! elsewhere is never overwritten), all are checked first, and all change
//! or none does. The sources are kept apart from the running world, so what
//! an edit does not name stays as it was written.
//!
//! While a prefab is open ([`Open`]) edits go to a draft of it, shown on
//! every instance, and reach its file as one step when saved.
use super::Game;
use bhippi_engine::control::{Scope, SelectMode, TreeRow, Widget, WidgetRow};
use bhippi_engine::files::kinds::{Anchor, Dimension, UiFile, UiNode};
use bhippi_engine::files::prefab::{child_id, from_project, load, root_of, split_id};
use bhippi_engine::hud::{Hud, reanchor};
use bhippi_engine::inspect::{Change, apply, apply_widget, is_model};
use bhippi_engine::render::components::MeshRenderer;
use bhippi_engine::world::{
    EngineError, Entity, Registry, StableId, Transform, World, load_scene, save_scene,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub(super) const HUD: &str = "ui/hud.ui.json";
const CREDITS: &str = "docs/credits.md";

/// What was selected, to come back with undo and redo.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Focus {
    pub entity: Option<StableId>,
    /// What else is selected; `entity` leads.
    pub others: Vec<StableId>,
    pub widget: Option<String>,
}

impl Focus {
    pub(super) fn entity(id: StableId) -> Self {
        Self { entity: Some(id), ..Self::default() }
    }
    pub(super) fn widget(id: &str) -> Self {
        Self { widget: Some(id.to_string()), ..Self::default() }
    }
    /// The last one leads.
    pub(super) fn of(mut ids: Vec<StableId>) -> Self {
        Self { entity: ids.pop(), others: ids, widget: None }
    }
    /// Every selected object, the lead last.
    pub(super) fn all(&self) -> Vec<StableId> {
        self.others.iter().chain(&self.entity).copied().collect()
    }
    /// With `ids` joined to it.
    pub(super) fn joined(&self, ids: &[StableId], mode: SelectMode) -> Self {
        let mut all = if mode == SelectMode::Replace { Vec::new() } else { self.all() };
        for id in ids {
            let at = all.iter().position(|a| a == id);
            match (mode, at) {
                (SelectMode::Remove, None) => {}
                (SelectMode::Remove | SelectMode::Toggle, Some(i)) => drop(all.remove(i)),
                (_, found) => {
                    // Chosen again it leads.
                    found.map(|i| all.remove(i));
                    all.push(*id);
                }
            }
        }
        Self::of(all)
    }
}

type Bytes = Option<Vec<u8>>;

struct FileStep {
    path: String,
    before: Bytes,
    after: Bytes,
}

struct Step {
    files: Vec<FileStep>,
    before: Focus,
    after: Focus,
}

impl Step {
    fn size(&self) -> usize {
        let len = |b: &Bytes| b.as_ref().map_or(0, Vec::len);
        self.files.iter().map(|f| len(&f.before) + len(&f.after)).sum()
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
}

impl History {
    fn record(&mut self, step: Step) {
        self.redo.clear();
        self.undo.push_back(step);
        // Keep at least the last gesture even on unusually large scenes.
        let mut bytes: usize = self.undo.iter().map(Step::size).sum();
        while self.undo.len() > 1 && (self.undo.len() > 100 || bytes > 64 * 1024 * 1024) {
            bytes -= self.undo.pop_front().map_or(0, |s| s.size());
        }
    }
}

/// A prefab being edited in the scene.
pub(super) struct Open {
    path: String,
    original: String,
    draft: String,
    undo: Vec<String>,
    redo: Vec<String>,
}

/// One file of an exchange: what it must hold now, and what it gets.
struct Move<'a> {
    path: &'a str,
    from: Option<&'a [u8]>,
    to: Option<&'a [u8]>,
}

fn pretty(doc: &Value) -> String {
    serde_json::to_string_pretty(doc).expect("JSON values serialize") + "\n"
}

/// Numbers as they are written: 0.2, not 0.2000…3 (through text).
fn plain(text: serde_json::Result<String>) -> Value {
    serde_json::from_str(&text.expect("plain values serialize")).expect("just written")
}

fn entities(doc: &Value) -> &[Value] {
    doc["entities"].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn entry(doc: &mut Value, id: u64) -> Option<&mut Value> {
    doc["entities"].as_array_mut()?.iter_mut().find(|v| v["id"].as_u64() == Some(id))
}

fn highest(doc: &Value) -> u64 {
    entities(doc).iter().filter_map(|e| e["id"].as_u64()).max().unwrap_or(0)
}

fn find_widget<'a>(node: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if node["id"] == id {
        return Some(node);
    }
    node.get_mut("children")?.as_array_mut()?.iter_mut().find_map(|c| find_widget(c, id))
}

/// A name nothing in `taken` has: "lamp", "lamp-2", "lamp-3"…
fn free_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_string();
    }
    let stem = match name.rsplit_once('-') {
        Some((stem, n)) if !stem.is_empty() && n.parse::<u32>().is_ok() => stem,
        _ => name,
    };
    (2..).map(|n| format!("{stem}-{n}")).find(|n| !taken.contains(n)).expect("endless")
}

/// A script or test that names an entity, as `engine.find("name")` does.
fn script_naming(project: &Path, name: &str) -> Option<String> {
    let mut stack = vec![PathBuf::from("scripts"), PathBuf::from("tests")];
    while let Some(rel) = stack.pop() {
        for e in fs::read_dir(project.join(&rel)).into_iter().flatten().flatten() {
            let child = rel.join(e.file_name());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(child);
            } else if child.extension().is_some_and(|x| x == "ts")
                && let Ok(text) = fs::read_to_string(project.join(&child))
                && ['"', '\'', '`'].iter().any(|q| text.contains(&format!("{q}{name}{q}")))
            {
                return Some(child.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    None
}

/// The ids of an entity and everything below it.
fn below(world: &World, top: Entity) -> HashSet<u64> {
    let mut out = HashSet::new();
    let mut stack = vec![top];
    while let Some(e) = stack.pop() {
        out.extend(world.stable_id(e).map(|s| s.0));
        stack.extend_from_slice(world.children(e));
    }
    out
}

impl Game {
    fn fail(&self, why: &str) -> EngineError {
        EngineError::new("scene_edit", self.scene_file.display().to_string(), why)
    }

    fn scene_path(&self) -> String {
        let rel = self.scene_file.strip_prefix(&self.project).unwrap_or(&self.scene_file);
        rel.to_string_lossy().replace('\\', "/")
    }

    pub(super) fn available(&self) -> (bool, bool) {
        match &self.open {
            Some(o) => (!o.undo.is_empty(), !o.redo.is_empty()),
            None => (!self.history.undo.is_empty(), !self.history.redo.is_empty()),
        }
    }

    // ---------------------------------------------------------- exchange

    /// The scene as it stands with these files in place of those on disk.
    fn build(
        &self,
        registry: &Registry,
        scene: &str,
        instead: &HashMap<&str, &str>,
    ) -> Result<World, EngineError> {
        let disk = from_project(&self.project);
        let read = |file: &str| match instead.get(file) {
            Some(text) => Ok(text.to_string()),
            None => disk(file),
        };
        load(scene, registry, &self.scene_path(), &read)
    }

    fn install(&mut self, registry: &Registry, mut world: World) -> Result<(), EngineError> {
        self.pristine = save_scene(&world, registry)?;
        // What `Runtime::start` adds for a 2D game.
        if self.dimension == Dimension::TwoD {
            bhippi_engine::twod::build_tile_colliders(&mut world);
        }
        self.rt.sim.world = world;
        Ok(())
    }

    /// A path of the project nothing leads out of.
    fn inside(&self, rel: &str) -> Result<PathBuf, EngineError> {
        let io = |e: std::io::Error| self.fail(&e.to_string());
        let outside = || self.fail("Cannot edit a linked file outside the project.");
        let plain = Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)));
        if rel.is_empty() || !plain || rel.contains(':') {
            return Err(outside());
        }
        let root = self.project.canonicalize().map_err(io)?;
        let path = self.project.join(rel);
        // The nearest folder that is there decides.
        let there = path.ancestors().find(|p| p.exists()).ok_or_else(outside)?;
        if path.is_symlink() || !there.canonicalize().map_err(io)?.starts_with(root) {
            return Err(outside());
        }
        Ok(path)
    }

    /// Checks the new files together, then puts all of them in place.
    fn exchange(&mut self, registry: &Registry, moves: &[Move]) -> Result<(), EngineError> {
        let scene_path = self.scene_path();
        let text = |m: &Move| -> Result<String, EngineError> {
            let bytes = m.to.ok_or_else(|| self.fail(&format!("{} cannot go.", m.path)))?;
            String::from_utf8(bytes.to_vec()).map_err(|_| self.fail("Not a text file."))
        };
        let (mut scene, mut hud, mut prefabs) = (None, None, Vec::new());
        for m in moves {
            if m.path == scene_path {
                scene = Some(text(m)?);
            } else if m.path == HUD {
                let t = text(m)?;
                let file: UiFile = serde_json::from_str(&t)
                    .map_err(|e| self.fail(&format!("The HUD is not valid: {e}.")))?;
                hud = Some((t, file));
            } else if m.path.starts_with("prefabs/") {
                let t = text(m)?;
                load_scene(&t, registry, m.path)?;
                prefabs.push((m.path, t));
            }
        }
        let world = if scene.is_some() || !prefabs.is_empty() {
            let instead = prefabs.iter().map(|(p, t)| (*p, t.as_str())).collect();
            Some(self.build(registry, scene.as_deref().unwrap_or(&self.source), &instead)?)
        } else {
            None
        };
        self.write(moves)?;
        self.wrote(moves.iter().map(|m| m.path));
        if let Some(world) = world {
            self.install(registry, world)?;
        }
        if let Some(scene) = scene {
            self.source = scene;
        }
        if let Some((text, file)) = hud {
            self.hud_source = Some(text);
            match self.rt.hud.as_mut() {
                Some(h) => drop(h.set_file(file, None)),
                None => self.rt.hud = Some(Hud::new(file)),
            }
        }
        Ok(())
    }

    /// These files are as this editor left them.
    fn wrote<'a>(&mut self, files: impl Iterator<Item = &'a str>) {
        for f in files {
            match bhippi_engine::files::stamp(&self.project, f) {
                Some(s) => drop(self.seen.insert(f.to_string(), s)),
                None => drop(self.seen.remove(f)),
            }
        }
        // Only what `stamps` looks at.
        self.seen.remove(CREDITS);
    }

    fn write(&self, moves: &[Move]) -> Result<(), EngineError> {
        // Each file with the new one lying ready beside it (none: it goes).
        let mut ready: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
        let result = self.write_ready(moves, &mut ready);
        for tmp in ready.iter().filter_map(|(_, t)| t.as_ref()) {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    fn write_ready(
        &self,
        moves: &[Move],
        ready: &mut Vec<(PathBuf, Option<PathBuf>)>,
    ) -> Result<(), EngineError> {
        let io = |e: std::io::Error| self.fail(&e.to_string());
        for (i, m) in moves.iter().enumerate() {
            let path = self.inside(m.path)?;
            let Some(bytes) = m.to else {
                ready.push((path, None));
                continue;
            };
            let dir = path.parent().ok_or_else(|| self.fail("No folder."))?;
            fs::create_dir_all(dir).map_err(io)?;
            let tmp = dir.join(format!(".scene-edit-{}-{i}.tmp", std::process::id()));
            let mut file = fs::File::create(&tmp).map_err(io)?;
            ready.push((path, Some(tmp)));
            file.write_all(bytes).map_err(io)?;
            file.sync_all().map_err(io)?;
        }
        for (m, (path, _)) in moves.iter().zip(ready.iter()) {
            let now = match fs::read(path) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(io(e)),
            };
            if now.as_deref() != m.from {
                let what =
                    if m.path == self.scene_path() { "Scene".into() } else { m.path.to_string() };
                return Err(self.fail(&format!("{what} changed on disk. Reload before editing.")));
            }
        }
        for (done, (path, tmp)) in ready.iter().enumerate() {
            let moved = match tmp {
                Some(tmp) => fs::rename(tmp, path),
                None if path.exists() => fs::remove_file(path),
                None => Ok(()),
            };
            if let Err(e) = moved {
                // All or none: the ones before go back.
                for (m, (path, _)) in moves.iter().zip(ready.iter()).take(done) {
                    let _ = match m.from {
                        Some(b) => fs::write(path, b),
                        None => fs::remove_file(path),
                    };
                }
                return Err(io(e));
            }
        }
        Ok(())
    }

    /// Makes a step and remembers it. Returns what to select.
    fn step(
        &mut self,
        registry: &Registry,
        files: Vec<FileStep>,
        after: Focus,
    ) -> Result<Focus, EngineError> {
        let moves: Vec<Move> = files
            .iter()
            .map(|f| Move { path: &f.path, from: f.before.as_deref(), to: f.after.as_deref() })
            .collect();
        self.exchange(registry, &moves)?;
        let before = self.selected.clone();
        self.history.record(Step { files, before, after: after.clone() });
        Ok(after)
    }

    /// Undo or redo; returns what was selected then.
    pub(super) fn travel(
        &mut self,
        registry: &Registry,
        redo: bool,
    ) -> Result<Option<Focus>, EngineError> {
        if let Some(o) = self.open.as_mut() {
            let Some(to) = (if redo { o.redo.pop() } else { o.undo.pop() }) else {
                return Ok(None);
            };
            let from = std::mem::replace(&mut o.draft, to);
            if redo {
                o.undo.push(from);
            } else {
                o.redo.push(from);
            }
            self.show_draft(registry)?;
            return Ok(Some(self.selected.clone()));
        }
        let taken = if redo { self.history.redo.pop() } else { self.history.undo.pop_back() };
        let Some(step) = taken else { return Ok(None) };
        let moves: Vec<Move> = step
            .files
            .iter()
            .map(|f| {
                let (from, to) = if redo { (&f.before, &f.after) } else { (&f.after, &f.before) };
                Move { path: &f.path, from: from.as_deref(), to: to.as_deref() }
            })
            .collect();
        let result = self.exchange(registry, &moves);
        let focus = if redo { step.after.clone() } else { step.before.clone() };
        // A conflict must leave the step on its original stack.
        if redo == result.is_ok() {
            self.history.undo.push_back(step);
        } else {
            self.history.redo.push(step);
        }
        result.map(|()| Some(focus))
    }

    // ---------------------------------------------------- scene documents

    /// Changes the scene, or the open prefab: `change` gets the document
    /// with the world it describes, and says which of its entities to
    /// select afterwards. `at` is the entity in the scene it starts from.
    fn change_doc(
        &mut self,
        registry: &Registry,
        at: StableId,
        change: impl FnOnce(&Self, &World, &mut Value) -> Result<Option<u64>, EngineError>,
    ) -> Result<Focus, EngineError> {
        let bad = |_| self.fail("Invalid scene.");
        let Some(o) = &self.open else {
            let mut doc: Value = serde_json::from_str(&self.source).map_err(bad)?;
            let old = doc.clone();
            let after = change(self, &self.rt.sim.world, &mut doc)?;
            if doc == old {
                return Ok(self.selected.clone());
            }
            let file = FileStep {
                path: self.scene_path(),
                before: Some(self.source.clone().into_bytes()),
                after: Some(pretty(&doc).into_bytes()),
            };
            let after = self.still(after.map(StableId));
            return self.step(registry, vec![file], after);
        };
        let instance = self.instance_of(at).map(|(i, _)| i);
        let mut doc: Value = serde_json::from_str(&o.draft).map_err(bad)?;
        let world = load_scene(&o.draft, registry, &o.path)?;
        let old = doc.clone();
        let after = change(self, &world, &mut doc)?;
        if doc == old {
            return Ok(self.selected.clone());
        }
        let root = root_of(&doc).and_then(|r| r["id"].as_u64());
        let draft = pretty(&doc);
        load_scene(&draft, registry, &o.path)?;
        let swap = |game: &mut Self, text| {
            std::mem::replace(&mut game.open.as_mut().expect("open above").draft, text)
        };
        let old = swap(self, draft);
        if let Err(e) = self.show_draft(registry) {
            swap(self, old);
            return Err(e);
        }
        let o = self.open.as_mut().expect("open above");
        o.undo.push(old);
        o.redo.clear();
        let id = after.zip(instance).and_then(|(own, instance)| {
            if Some(own) == root { Some(StableId(instance)) } else { child_id(instance, own) }
        });
        Ok(self.still(id))
    }

    /// The selection as it is when `id` leads it, else `id` alone.
    fn still(&self, id: Option<StableId>) -> Focus {
        if id.is_some() && id == self.selected.entity {
            return Focus { widget: None, ..self.selected.clone() };
        }
        Focus { entity: id, ..Focus::default() }
    }

    /// Changes one entity wherever it is written: its own entry, what an
    /// instance has of its own, or the open prefab. `change` gets the
    /// prefab's components when only differences from them are kept.
    fn change_entity(
        &mut self,
        registry: &Registry,
        id: StableId,
        component: &str,
        change: impl FnOnce(&World, StableId, Option<&Value>, &mut Value) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let mut change = Some(change);
        self.change_entities(registry, &[id], component, |world, _, own, base, entity| {
            change.take().expect("one entity")(world, own, base, entity)
        })
    }

    /// The same for several entities as one step. `change` gets the place
    /// in `ids` and the entity's ID in the document; `ids` leads with the
    /// one to select.
    fn change_entities(
        &mut self,
        registry: &Registry,
        ids: &[StableId],
        component: &str,
        mut change: impl FnMut(
            &World,
            usize,
            StableId,
            Option<&Value>,
            &mut Value,
        ) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let missing = || self.fail("Missing scene entity.");
        let first = *ids.first().ok_or_else(missing)?;
        if let Some(o) = &self.open {
            let draft: Value = serde_json::from_str(&o.draft).map_err(|_| missing())?;
            let mut owns = Vec::new();
            for &id in ids {
                if self.instance_of(id).is_none_or(|(_, prefab)| prefab != o.path) {
                    return Err(self.fail(
                        "This is not part of the open prefab. Save or cancel the prefab first.",
                    ));
                }
                owns.push(match split_id(id) {
                    Some((_, child)) => child,
                    None if component == "transform" => {
                        return Err(self.fail(
                            "Each instance has its own place. Save or cancel the prefab to move one.",
                        ));
                    }
                    None => root_of(&draft).and_then(|r| r["id"].as_u64()).ok_or_else(missing)?,
                });
            }
            self.change_doc(registry, first, |game, world, doc| {
                for (i, own) in owns.iter().enumerate() {
                    let e = entry(doc, *own).ok_or_else(|| game.fail("Missing prefab entity."))?;
                    change(world, i, StableId(*own), None, e)?;
                }
                Ok(owns.first().copied())
            })?;
            return Ok(());
        }
        self.change_doc(registry, first, |game, world, doc| {
            let missing = || game.fail("Missing scene entity.");
            for (i, &id) in ids.iter().enumerate() {
                let (holder, child) = match split_id(id) {
                    Some((instance, child)) => (instance, Some(child)),
                    None => (id.0, None),
                };
                let e = entry(doc, holder).ok_or_else(missing)?;
                let Some(prefab) = e.get("prefab").and_then(Value::as_str) else {
                    if child.is_some() {
                        return Err(missing());
                    }
                    change(world, i, id, None, e)?;
                    continue;
                };
                let text = from_project(&game.project)(prefab).map_err(|e| game.fail(&e))?;
                let source: Value = serde_json::from_str(&text).map_err(|_| missing())?;
                let base = match child {
                    None => root_of(&source),
                    Some(c) => entities(&source).iter().find(|e| e["id"].as_u64() == Some(c)),
                };
                let base = base.ok_or_else(missing)?["components"].clone();
                let slot = match child {
                    None => &mut e["components"],
                    Some(c) => &mut e["overrides"][c.to_string()],
                };
                let mut own = json!({ "components": {} });
                if slot.is_object() {
                    own["components"] = slot.clone();
                }
                change(world, i, id, Some(&base), &mut own)?;
                *slot = own["components"].take();
            }
            Ok(Some(first.0))
        })?;
        Ok(())
    }

    /// Puts several objects where they were moved to, as one step.
    pub(super) fn write_transforms(
        &mut self,
        registry: &Registry,
        moved: &[(StableId, Transform)],
    ) -> Result<(), EngineError> {
        let ids: Vec<StableId> = moved.iter().map(|(id, _)| *id).collect();
        self.change_entities(registry, &ids, "transform", |_, i, _, _, entity| {
            entity["components"]["transform"] = plain(serde_json::to_string(&moved[i].1));
            Ok(())
        })
    }

    pub(super) fn edit_transform(
        &mut self,
        registry: &Registry,
        id: StableId,
        original: Transform,
        value: Transform,
        commit: bool,
    ) -> Result<(), EngineError> {
        let world = &self.rt.sim.world;
        let e = world.entity(id).ok_or_else(|| self.fail("Selection no longer exists."))?;
        if world.get::<Transform>(e).copied().unwrap_or_default() != original {
            return Err(self.fail("Transform changed. Select the object again."));
        }
        if value == original {
            return Ok(());
        }
        // The rest of the selection goes along.
        let mut moved = vec![(e, id, value)];
        moved.extend(super::moving::along(world, id, &self.selected.all(), original, value));
        if !commit {
            self.preview = moved.into_iter().map(|(e, _, t)| (e, t)).collect();
            return Ok(());
        }
        let moved: Vec<_> = moved.into_iter().map(|(_, id, t)| (id, t)).collect();
        self.write_transforms(registry, &moved)
    }

    /// Sets fields of one component (the inspector). A refused value names
    /// its field and leaves the file and the history alone. Returns the
    /// assets the change left without a use.
    pub(super) fn edit_fields(
        &mut self,
        registry: &Registry,
        id: StableId,
        component: &str,
        changes: &[Change],
    ) -> Result<Vec<String>, EngineError> {
        let files = changes.iter().any(|c| matches!(c.path.as_str(), "/model" | "/image"));
        let before = if files { self.unused(registry) } else { Vec::new() };
        let project = self.project.clone();
        self.change_entity(registry, id, component, |world, at, base, entity| {
            apply(world, registry, &project, at, component, changes, base, entity).map_err(
                |(path, why)| {
                    EngineError::new("scene_field", format!("{}/{component}{path}", id.0), why)
                },
            )
        })?;
        if !files || self.open.is_some() {
            return Ok(Vec::new());
        }
        Ok(self.unused(registry).into_iter().filter(|f| !before.contains(f)).collect())
    }

    /// Lays a material of the library on an object: on one part of its
    /// model, or on all of it, in place of whatever lies there. Without
    /// `look` what lies there goes.
    pub(super) fn lay(
        &mut self,
        registry: &Registry,
        id: StableId,
        part: Option<&str>,
        look: Option<&str>,
    ) -> Result<(), EngineError> {
        let world = &self.rt.sim.world;
        if !world.entity(id).is_some_and(|e| world.get::<MeshRenderer>(e).is_some()) {
            return Err(self.fail("This object has no shape that a material could lie on."));
        }
        self.change_entity(registry, id, "looks", |_, _, base, entity| {
            let of = |v: &Value| v["looks"]["parts"].as_array().cloned();
            let own = of(&entity["components"]);
            let mut parts = own.or_else(|| base.and_then(of)).unwrap_or_default();
            parts.retain(|p| part.is_some() && p["part"].as_str() != part);
            if let Some(look) = look {
                let mut laid = json!({ "look": look });
                if let Some(part) = part {
                    laid["part"] = part.into();
                }
                parts.push(laid);
            }
            let inherits = base.is_some_and(|b| b["looks"].is_object());
            let components = &mut entity["components"];
            match components.as_object_mut() {
                Some(all) if parts.is_empty() && !inherits => {
                    all.remove("looks");
                }
                _ => components["looks"] = json!({ "parts": parts }),
            }
            Ok(())
        })
    }

    /// Assets no file of the project names.
    fn unused(&self, registry: &Registry) -> Vec<String> {
        let migrations = bhippi_engine::files::Migrations::new();
        bhippi_engine::files::validate_project(&self.project, registry, &migrations)
            .errors
            .into_iter()
            .filter(|e| e.code == "unused_asset")
            .map(|e| e.location)
            .collect()
    }

    /// Removes assets nothing uses, with the files they were made from.
    pub(super) fn remove_unused(
        &mut self,
        registry: &Registry,
        files: &[String],
    ) -> Result<Focus, EngineError> {
        let unused = self.unused(registry);
        let mut gone: Vec<FileStep> = Vec::new();
        for f in files {
            if !unused.contains(f) {
                return Err(self.fail(&format!("{f} is in use.")));
            }
            let stem = f.rsplit_once('.').map_or(f.as_str(), |(s, _)| s);
            let made = [".model.txt", ".paint.txt", ".base.txt", ".blend"];
            for path in std::iter::once(f.clone()).chain(made.map(|m| format!("{stem}{m}"))) {
                if !gone.iter().any(|g| g.path == path)
                    && let Ok(bytes) = fs::read(self.inside(&path)?)
                {
                    gone.push(FileStep { path, before: Some(bytes), after: None });
                }
            }
        }
        self.step(registry, gone, self.selected.clone())
    }

    // ------------------------------------------------------------ the tree

    /// The scene's objects in tree order, without what the engine adds.
    pub(super) fn tree(&mut self, registry: &Registry) -> Result<Vec<TreeRow>, EngineError> {
        // Reading a large scene takes long, and the host asks often.
        if let Some((pristine, source, rows)) = &self.listed
            && *pristine == self.pristine
            && *source == self.source
        {
            return Ok(rows.clone());
        }
        let rows = self.list(registry)?;
        self.listed = Some((self.pristine.clone(), self.source.clone(), rows.clone()));
        Ok(rows)
    }

    fn list(&self, registry: &Registry) -> Result<Vec<TreeRow>, EngineError> {
        const KINDS: [&str; 14] = [
            "camera",
            "camera-2d",
            "light",
            "mesh",
            "sprite",
            "tilemap",
            "emitter",
            "character",
            "character-2d",
            "audio-source",
            "environment",
            "sky",
            "collider",
            "ui-text",
        ];
        let world = load_scene(&self.pristine, registry, "(tree)")?;
        let doc: Value = serde_json::from_str(&self.source).unwrap_or_default();
        let prefabs: HashMap<u64, &str> = entities(&doc)
            .iter()
            .filter_map(|e| Some((e["id"].as_u64()?, e["prefab"].as_str()?)))
            .collect();
        let rows = world.walk().into_iter().map(|e| {
            let id = world.stable_id(e).unwrap_or(StableId(0));
            let depth = std::iter::successors(world.parent(e), |p| world.parent(*p)).count();
            let kind = KINDS.iter().find(|k| registry.get_json(&world, e, k).is_some());
            TreeRow {
                id,
                depth: depth as u32,
                name: world.name_of(e),
                kind: kind.map_or(String::new(), |k| k.to_string()),
                prefab: prefabs.get(&id.0).map(|p| p.to_string()),
                inherited: split_id(id).is_some(),
            }
        });
        Ok(rows.collect())
    }

    pub(super) fn widgets(&self) -> Vec<WidgetRow> {
        fn walk(n: &UiNode, depth: u32, out: &mut Vec<WidgetRow>) {
            out.push(WidgetRow { id: n.id.clone(), depth, kind: n.kind });
            n.children.iter().for_each(|c| walk(c, depth + 1, out));
        }
        let mut out = Vec::new();
        if let Some(h) = &self.rt.hud {
            walk(&h.file().root, 0, &mut out);
        }
        out
    }

    /// The instance an entity is (or is part of), and its prefab.
    pub(super) fn instance_of(&self, id: StableId) -> Option<(u64, String)> {
        let instance = split_id(id).map_or(id.0, |(i, _)| i);
        // Reading a large scene takes long, and most have none.
        if !self.source.contains("\"prefab\"") {
            return None;
        }
        let doc: Value = serde_json::from_str(&self.source).ok()?;
        let e = entities(&doc).iter().find(|e| e["id"].as_u64() == Some(instance))?;
        Some((instance, e["prefab"].as_str()?.to_string()))
    }

    /// The entity's id in the document being edited.
    fn own_id(&self, id: StableId) -> Result<StableId, EngineError> {
        let Some(o) = &self.open else {
            return match split_id(id) {
                None => Ok(id),
                Some(_) => Err(self.fail(
                    "This part comes from a prefab. Open the prefab to copy or remove its parts.",
                )),
            };
        };
        split_id(id)
            .filter(|_| self.instance_of(id).is_some_and(|(_, p)| p == o.path))
            .map(|(_, child)| StableId(child))
            .ok_or_else(|| {
                self.fail("Only the parts below the open prefab's root can be copied or removed.")
            })
    }

    /// `id`, with the rest of the selection when it is part of it. First the
    /// one that leads.
    pub(super) fn with(&self, id: StableId) -> Vec<StableId> {
        let mut all = self.selected.all();
        all.reverse();
        if all.contains(&id) { all } else { vec![id] }
    }

    /// Copies entities with everything below them: new ids, names of their
    /// own, and cameras in the copy follow the copied objects.
    pub(super) fn duplicate(
        &mut self,
        registry: &Registry,
        which: &[StableId],
    ) -> Result<Focus, EngineError> {
        let owns = which.iter().map(|id| self.own_id(*id)).collect::<Result<Vec<_>, _>>()?;
        let lead = *which.first().ok_or_else(|| self.fail("Nothing is selected."))?;
        let mut others = Vec::new();
        let mut focus = self.change_doc(registry, lead, |game, world, doc| {
            let missing = || game.fail("Selection no longer exists.");
            let mut ids = HashSet::new();
            for own in &owns {
                ids.extend(below(world, world.entity(*own).ok_or_else(missing)?));
            }
            let mut taken: HashSet<String> = world.entities().map(|e| world.name_of(e)).collect();
            let top = highest(doc);
            let list = doc["entities"].as_array_mut().ok_or_else(missing)?;
            let picked: Vec<usize> = (0..list.len())
                .filter(|i| list[*i]["id"].as_u64().is_some_and(|id| ids.contains(&id)))
                .collect();
            let (mut new_ids, mut new_names) = (HashMap::new(), HashMap::new());
            for (n, i) in picked.iter().enumerate() {
                new_ids.insert(list[*i]["id"].as_u64().unwrap_or(0), top + 1 + n as u64);
                if let Some(name) = list[*i]["name"].as_str() {
                    let free = free_name(name, &taken);
                    taken.insert(free.clone());
                    new_names.insert(name.to_string(), free);
                }
            }
            // What hangs on a copied instance's inner part hangs on the copy's.
            let moved = |id: u64| match split_id(StableId(id)) {
                Some((instance, child)) => {
                    new_ids.get(&instance).and_then(|i| child_id(*i, child)).map(|s| s.0)
                }
                None => new_ids.get(&id).copied(),
            };
            let mut copies = Vec::new();
            for i in &picked {
                let mut c = list[*i].clone();
                c["id"] = json!(c["id"].as_u64().and_then(&moved).ok_or_else(missing)?);
                if let Some(p) = c.get("parent").and_then(Value::as_u64).and_then(&moved) {
                    c["parent"] = json!(p);
                }
                let renamed = |v: &Value| v.as_str().and_then(|n| new_names.get(n)).cloned();
                if let Some(n) = c.get("name").and_then(renamed) {
                    c["name"] = json!(n);
                }
                if let Some(f) = c.pointer_mut("/components/camera-2d/follow")
                    && let Some(n) = renamed(f)
                {
                    *f = json!(n);
                }
                copies.push(c);
            }
            let at = picked.last().map_or(list.len(), |i| i + 1);
            list.splice(at..at, copies);
            let mut made = owns.iter().filter_map(|own| new_ids.get(&own.0).copied());
            let first = made.next();
            others = made.rev().map(StableId).collect();
            Ok(first)
        })?;
        // In a prefab the copies get other ids in the scene: the lead alone.
        if self.open.is_none() && focus.entity != self.selected.entity {
            focus.others = others;
            if let Some(step) = self.history.undo.back_mut() {
                step.after = focus.clone();
            }
        }
        Ok(focus)
    }

    /// Removes entities with everything below them, unless something that
    /// stays needs one of them by name.
    pub(super) fn delete(
        &mut self,
        registry: &Registry,
        which: &[StableId],
    ) -> Result<Focus, EngineError> {
        let owns = which.iter().map(|id| self.own_id(*id)).collect::<Result<Vec<_>, _>>()?;
        let lead = *which.first().ok_or_else(|| self.fail("Nothing is selected."))?;
        self.change_doc(registry, lead, |game, world, doc| {
            let missing = || game.fail("Selection no longer exists.");
            let mut ids = HashSet::new();
            for own in &owns {
                ids.extend(below(world, world.entity(*own).ok_or_else(missing)?));
            }
            // Names are looked up in the whole scene, also for a prefab's part.
            let scene = &game.rt.sim.world;
            let leaves = |e: &Entity| match (&game.open, scene.stable_id(*e)) {
                (Some(o), Some(s)) => split_id(s).is_some_and(|(_, child)| {
                    ids.contains(&child) && game.instance_of(s).is_some_and(|(_, p)| p == o.path)
                }),
                (None, Some(s)) => ids.contains(&s.0),
                _ => false,
            };
            let (lost, kept): (Vec<Entity>, Vec<Entity>) = scene.entities().partition(leaves);
            let staying: HashSet<String> = kept.iter().map(|e| scene.name_of(*e)).collect();
            for name in lost.iter().map(|e| scene.name_of(*e)).filter(|n| !staying.contains(n)) {
                let camera = kept.iter().find(|e| {
                    let cam = scene.get::<bhippi_engine::twod::Camera2d>(**e);
                    cam.is_some_and(|c| c.follow == name)
                });
                if let Some(c) = camera {
                    let who = scene.name_of(*c);
                    return Err(game.fail(&format!("The camera \"{who}\" follows \"{name}\".")));
                }
                if let Some(script) = script_naming(&game.project, &name) {
                    return Err(game.fail(&format!("{script} uses \"{name}\" by name.")));
                }
            }
            let list = doc["entities"].as_array_mut().ok_or_else(missing)?;
            list.retain(|e| !e["id"].as_u64().is_some_and(|id| ids.contains(&id)));
            Ok(None)
        })
    }

    // ------------------------------------------------------------- placing

    /// Puts a file of the project in the scene at `position`. When that
    /// fails the files just written for it go back.
    pub(super) fn place(
        &mut self,
        registry: &Registry,
        file: &str,
        position: [f32; 3],
        mut written: Vec<(String, Option<String>)>,
    ) -> Result<Focus, EngineError> {
        // Only what an import writes.
        written.retain(|(p, _)| p.starts_with("assets/") || p == CREDITS);
        let result = self.place_checked(registry, file, position, &written);
        if result.is_err() {
            for (path, before) in &written {
                if let Ok(p) = self.inside(path) {
                    let _ = match before {
                        Some(text) => fs::write(p, text),
                        None => fs::remove_file(p),
                    };
                }
            }
        }
        result
    }

    fn place_checked(
        &mut self,
        registry: &Registry,
        file: &str,
        position: [f32; 3],
        written: &[(String, Option<String>)],
    ) -> Result<Focus, EngineError> {
        if self.open.is_some() {
            return Err(self.fail("Save or cancel the open prefab first."));
        }
        let path = self.inside(file)?;
        if !path.is_file() {
            return Err(self.fail(&format!("{file} is not in the project.")));
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let flat = self.dimension == Dimension::TwoD;
        let place = json!({ "translation": plain(serde_json::to_string(&position)) });
        let mut made = if file.starts_with("prefabs/") && file.ends_with(".prefab.json") {
            json!({ "prefab": file, "components": { "transform": place } })
        } else if !file.starts_with("assets/") {
            return Err(self.fail("Only files in assets/ and prefabs/ can stand in a scene."));
        } else if is_model(&ext) && !flat {
            json!({ "components": { "transform": place, "mesh": { "model": file } } })
        } else if ["png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) && flat {
            json!({ "components": { "transform": place, "sprite": { "image": file } } })
        } else {
            return Err(self.fail(if flat {
                "A 2D scene takes pictures and prefabs."
            } else {
                "A 3D scene takes models and prefabs."
            }));
        };
        let mut doc: Value =
            serde_json::from_str(&self.source).map_err(|_| self.fail("Invalid scene."))?;
        let world = &self.rt.sim.world;
        let taken = world.entities().map(|e| world.name_of(e)).collect();
        let name = file.rsplit('/').next().and_then(|n| n.split('.').next()).unwrap_or("object");
        let id = highest(&doc) + 1;
        made["id"] = json!(id);
        made["name"] = json!(free_name(name, &taken));
        doc["entities"].as_array_mut().ok_or_else(|| self.fail("Invalid scene."))?.push(made);
        let file = FileStep {
            path: self.scene_path(),
            before: Some(self.source.clone().into_bytes()),
            after: Some(pretty(&doc).into_bytes()),
        };
        // The imported files are there already; the step takes them along.
        let mut along = Vec::new();
        for (path, text) in written {
            along.push(FileStep {
                path: path.clone(),
                before: text.clone().map(String::into_bytes),
                after: fs::read(self.inside(path)?).ok(),
            });
        }
        let after = self.step(registry, vec![file], Focus::entity(StableId(id)))?;
        self.wrote(written.iter().map(|(path, _)| path.as_str()));
        if let Some(step) = self.history.undo.back_mut() {
            step.files.extend(along);
        }
        Ok(after)
    }

    /// Adds an object with these components, and selects it.
    pub(super) fn create(
        &mut self,
        registry: &Registry,
        name: &str,
        components: Value,
    ) -> Result<Focus, EngineError> {
        if self.open.is_some() {
            return Err(self.fail("Save or cancel the open prefab first."));
        }
        let bad = || self.fail("Invalid scene.");
        let mut doc: Value = serde_json::from_str(&self.source).map_err(|_| bad())?;
        let world = &self.rt.sim.world;
        let taken = world.entities().map(|e| world.name_of(e)).collect();
        let id = highest(&doc) + 1;
        let made = json!({ "id": id, "name": free_name(name, &taken), "components": components });
        doc["entities"].as_array_mut().ok_or_else(bad)?.push(made);
        let file = FileStep {
            path: self.scene_path(),
            before: Some(self.source.clone().into_bytes()),
            after: Some(pretty(&doc).into_bytes()),
        };
        self.step(registry, vec![file], Focus::entity(StableId(id)))
    }

    // ----------------------------------------------------------------- HUD

    /// A widget as laid out now, with what is previewed.
    pub(super) fn widget(&self, id: &str, size: (u32, u32)) -> Option<Widget> {
        let hud = self.rt.hud.as_ref()?;
        let placed = self.rt.hud_layout(size);
        let rect = |id: &str| placed.iter().find(|p| p.id == id).map(|p| p.rect);
        let node = hud.node(id)?;
        Some(Widget {
            id: id.to_string(),
            kind: node.kind,
            rect: rect(id)?,
            parent: match hud.parent_of(id) {
                Some(p) => rect(&p.id)?,
                None => [0.0, 0.0, size.0 as f32, size.1 as f32],
            },
            anchor: node.anchor,
            offset: node.offset,
            size: node.size,
            text: node.text.clone(),
            scale: hud.scale([size.0 as f32, size.1 as f32]),
        })
    }

    /// Changes a widget: for the next pictures only, or in the file.
    pub(super) fn edit_widget(
        &mut self,
        registry: &Registry,
        id: &str,
        changes: &[Change],
        commit: bool,
        size: (u32, u32),
    ) -> Result<(), EngineError> {
        self.end_hud_preview();
        if changes.is_empty() {
            return Ok(());
        }
        let refuse = |(path, why): (String, String)| {
            EngineError::new("scene_field", format!("0/widget{path}"), why)
        };
        let gone = || self.fail("The widget no longer exists.");
        let source = self.hud_source.clone().ok_or_else(gone)?;
        let node = self.rt.hud.as_ref().and_then(|h| h.node(id)).ok_or_else(gone)?.clone();
        let now = self.widget(id, size);
        let mut changes = changes.to_vec();
        let value =
            |changes: &[Change], path: &str| changes.iter().find(|c| c.path == path)?.value.clone();
        let anchor: Option<Anchor> =
            value(&changes, "/anchor").and_then(|v| serde_json::from_value(v).ok());
        // A new anchor leaves the widget where it is.
        if let (Some(anchor), None, Some(w)) = (anchor, value(&changes, "/offset"), &now) {
            let [rect, parent] = [w.rect, w.parent].map(|r| r.map(|v| v / w.scale));
            let keep = if w.anchor == Anchor::Stretch { [rect[2], rect[3]] } else { w.size };
            let (offset, size) = reanchor(anchor, rect, keep, parent);
            for (path, v) in [("/offset", offset), ("/size", size)] {
                let v = v.map(|n| (f64::from(n) * 100.0).round() / 100.0);
                changes.push(Change { path: path.into(), value: Some(json!(v)) });
            }
        }
        let small = value(&changes, "/size").is_some_and(|v| {
            v.as_array().into_iter().flatten().any(|n| n.as_f64().is_some_and(|n| n < 0.0))
        });
        if small && anchor.unwrap_or(node.anchor) != Anchor::Stretch {
            return Err(refuse(("/size".into(), "A size is 0 (fit the content) or more.".into())));
        }
        let mut doc: Value = serde_json::from_str(&source).map_err(|_| gone())?;
        let target = find_widget(&mut doc["root"], id).ok_or_else(gone)?;
        let old = target.clone();
        apply_widget(&node, registry, &self.project, &changes, target).map_err(refuse)?;
        if *target == old {
            return Ok(());
        }
        let file: UiFile = serde_json::from_value(doc.clone())
            .map_err(|e| refuse((changes[0].path.clone(), format!("{e}."))))?;
        let hud = self.rt.hud.as_mut().expect("there above");
        if !commit {
            self.hud_preview = Some(hud.set_file(file, None));
            return Ok(());
        }
        let step = FileStep {
            path: HUD.to_string(),
            before: Some(source.into_bytes()),
            after: Some(pretty(&doc).into_bytes()),
        };
        self.step(registry, vec![step], Focus::widget(id))?;
        if changes.iter().any(|c| c.path == "/text")
            && let Some(hud) = self.rt.hud.as_mut()
        {
            // Over what a script had put there.
            let file = hud.file().clone();
            hud.set_file(file, Some(id));
        }
        Ok(())
    }

    /// True when there was one.
    pub(super) fn end_hud_preview(&mut self) -> bool {
        match (self.hud_preview.take(), self.rt.hud.as_mut()) {
            (Some(file), Some(hud)) => {
                hud.set_file(file, None);
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------- prefabs

    pub(super) fn scope(&self) -> Option<Scope> {
        let o = self.open.as_ref()?;
        let doc: Value = serde_json::from_str(&self.source).unwrap_or_default();
        let instances = entities(&doc).iter().filter(|e| e["prefab"] == o.path).count();
        Some(Scope { path: o.path.clone(), instances, changed: o.draft != o.original })
    }

    pub(super) fn open_prefab(&mut self, id: StableId) -> Result<(), EngineError> {
        if self.open.is_some() {
            return Err(self.fail("A prefab is open already. Save or cancel it first."));
        }
        let (_, path) = self
            .instance_of(id)
            .ok_or_else(|| self.fail("This object is not made from a prefab."))?;
        self.inside(&path)?;
        let text = from_project(&self.project)(&path).map_err(|e| self.fail(&e))?;
        self.open = Some(Open {
            path,
            original: text.clone(),
            draft: text,
            undo: Vec::new(),
            redo: Vec::new(),
        });
        Ok(())
    }

    fn show_draft(&mut self, registry: &Registry) -> Result<(), EngineError> {
        let Some(o) = &self.open else { return Ok(()) };
        let instead = HashMap::from([(o.path.as_str(), o.draft.as_str())]);
        let world = self.build(registry, &self.source, &instead)?;
        self.install(registry, world)
    }

    /// Saves the open prefab for every instance, or drops what changed.
    pub(super) fn close_prefab(
        &mut self,
        registry: &Registry,
        save: bool,
    ) -> Result<(), EngineError> {
        let Some(o) = self.open.take() else { return Ok(()) };
        if save && o.draft != o.original {
            let file = FileStep {
                path: o.path.clone(),
                before: Some(o.original.clone().into_bytes()),
                after: Some(o.draft.clone().into_bytes()),
            };
            if let Err(e) = self.step(registry, vec![file], self.selected.clone()) {
                self.open = Some(o); // nothing is lost: still open
                return Err(e);
            }
            return Ok(());
        }
        let world = self.build(registry, &self.source, &HashMap::new())?;
        self.install(registry, world)?;
        // A part made in the draft is gone with it.
        if self.selected.entity.is_some_and(|id| self.rt.sim.world.entity(id).is_none()) {
            self.selected = Focus::default();
        }
        Ok(())
    }
}
