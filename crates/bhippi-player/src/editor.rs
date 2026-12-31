//! The editor's commands: what is selected, and every change to the project
//! (see `scene_edit`). Only for the stopped editor; HUD widgets also while
//! the game is paused.
use super::scene_edit::Focus;
use super::{Player, no_game};
use bhippi_engine::control::{Command, EditorState, Event, Mode, PrefabStep, SelectMode};
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::hud::Hud;
use bhippi_engine::inspect;
use bhippi_engine::render::views::join;
use bhippi_engine::world::EngineError;

impl Player {
    /// Handles an editor command; gives back any other.
    pub(super) fn edit(&mut self, command: Command) -> Result<Option<Command>, EngineError> {
        if let Command::Views { views, active } = command {
            // Also before a project is open and while it plays: for later.
            self.views.set(views, active);
            self.told_views = None;
            self.partial = true;
            return Ok(None);
        }
        // Whether it also works while paused, when only the HUD can change.
        let hud = match &command {
            Command::HudFields { .. }
            | Command::HudInspect { .. }
            | Command::SceneInspect { .. } => true,
            Command::SceneSelect { id: None, ids, .. } if ids.is_empty() => true,
            Command::SceneHistory { .. }
            | Command::SceneFields { .. }
            | Command::SceneLay { .. }
            | Command::SceneFrame { .. }
            | Command::SceneDrag { .. }
            | Command::SceneCreate { .. }
            | Command::SceneTree
            | Command::SceneSelect { .. }
            | Command::SceneDuplicate { .. }
            | Command::SceneDelete { .. }
            | Command::PlacePreview { .. }
            | Command::ScenePlace { .. }
            | Command::ScenePrefab { .. }
            | Command::RemoveUnused { .. } => false,
            _ => return Ok(Some(command)),
        };
        let (size, registry) = (self.size, &self.registry);
        let game = self.game.as_mut().ok_or_else(no_game)?;
        let paused = self.mode == Mode::Editor && !game.playing;
        let look = matches!(command, Command::SceneInspect { .. });
        if !(self.editing || look || (hud && paused)) {
            return Ok(None);
        }
        let looks = matches!(
            command,
            Command::SceneInspect { .. }
                | Command::HudInspect { .. }
                | Command::SceneTree
                | Command::SceneFrame { .. }
                | Command::SceneDrag { .. }
                | Command::SceneHistory { .. }
        );
        if !looks && self.drag.take().is_some() {
            // Something else was asked for in the middle of a drag.
            game.preview.clear();
            self.dirty = true;
        }
        let mut answer = None;
        // Whether the picture is out of date afterwards.
        let mut changed = true;
        match command {
            Command::SceneInspect { id } => {
                let mut d = inspect::details(&game.rt.sim.world, registry, &game.project, id);
                if let Some(d) = &mut d {
                    game.rt.offer_names(d);
                }
                answer = Some(Event::SceneDetails { details: d.map(Box::new) });
                changed = false;
            }
            Command::HudInspect { id } => {
                let node = game.rt.hud.as_ref().and_then(|h| h.node(&id));
                let d = node.map(|n| inspect::widget_details(n, registry, &game.project));
                answer = Some(Event::SceneDetails { details: d.map(Box::new) });
                changed = false;
            }
            Command::SceneTree => {
                let rows = game.tree(registry)?;
                answer = Some(Event::SceneTree { rows, widgets: game.widgets() });
                changed = false;
            }
            Command::SceneSelect { id, widget, mut ids, mode } => {
                changed = false;
                if ids.is_empty() {
                    ids.extend(id);
                }
                let hud = game.rt.hud.as_ref();
                if ids.iter().all(|id| game.rt.sim.world.entity(*id).is_some())
                    && widget.as_ref().is_none_or(|w| hud.is_some_and(|h| h.node(w).is_some()))
                {
                    self.dirty |= !game.preview.is_empty();
                    game.preview.clear();
                    self.dirty |= game.end_hud_preview();
                    game.selected = match widget {
                        Some(w) => Focus::widget(&w),
                        None => game.selected.joined(&ids, mode),
                    };
                    self.partial = true;
                }
            }
            Command::SceneFrame { all, view } => {
                changed = false;
                self.partial = self.frame_views(all, view);
            }
            Command::SceneDrag { id, pixel, phase, snap } => {
                self.drag(id, pixel, phase, snap)?;
                return Ok(None);
            }
            Command::SceneCreate { shape, pixel } => {
                game.preview.clear();
                self.create(shape, pixel)?;
                return Ok(None);
            }
            Command::SceneHistory { redo } => {
                let busy =
                    self.drag.is_some() || !game.preview.is_empty() || game.hud_preview.is_some();
                match if busy { None } else { game.travel(registry, redo)? } {
                    Some(focus) => game.selected = focus,
                    None => changed = false,
                }
            }
            Command::SceneFields { id, component, changes } => {
                game.preview.clear();
                let files = game.edit_fields(registry, id, &component, &changes)?;
                answer = (!files.is_empty()).then_some(Event::Unused { files });
            }
            Command::SceneLay { id, part, look } => {
                game.preview.clear();
                game.lay(registry, id, part.as_deref(), look.as_deref())?;
            }
            Command::SceneDuplicate { id } => {
                game.preview.clear();
                game.selected = game.duplicate(registry, &game.with(id))?;
            }
            Command::SceneDelete { id } => {
                game.preview.clear();
                game.selected = game.delete(registry, &game.with(id))?;
            }
            Command::RemoveUnused { files } => {
                game.selected = game.remove_unused(registry, &files)?;
            }
            Command::ScenePlace { file, position, written } => {
                self.placing = None;
                game.selected = game.place(registry, &file, position, written)?;
            }
            Command::PlacePreview { pixel } => {
                self.placing = pixel;
                let drawn = self.renderer.as_ref().and_then(|r| r.selection.as_ref());
                // One picture with depths serves the whole drag.
                let ready = !self.dirty && !self.partial && drawn.is_some_and(|s| s.has_depth());
                changed = pixel.is_some() && !ready;
                if let Some(pixel) = pixel.filter(|_| ready) {
                    self.place_point(pixel);
                }
            }
            Command::HudFields { id, changes, commit } => {
                let result = game.edit_widget(registry, &id, &changes, commit, size);
                // Whatever came of it, a preview before it is over.
                self.dirty = true;
                result?;
            }
            Command::ScenePrefab { step } => {
                game.preview.clear();
                match step {
                    PrefabStep::Open { id } => game.open_prefab(id)?,
                    PrefabStep::Apply => game.close_prefab(registry, true)?,
                    PrefabStep::Cancel => game.close_prefab(registry, false)?,
                }
            }
            _ => {}
        }
        self.dirty |= changed;
        if let Some(event) = answer {
            self.emit(&event);
        }
        Ok(None)
    }

    /// Reads the project again when someone else changed its files, once no
    /// edit is half done. Undo and what was selected stay.
    pub(super) fn read_changes(&mut self) -> Result<(), EngineError> {
        let Some(game) = self.game.as_mut().filter(|_| self.mode == Mode::Editor) else {
            self.refresh = false;
            return Ok(());
        };
        let busy = !game.preview.is_empty() || game.hud_preview.is_some() || game.scope().is_some();
        if !self.editing || busy || self.drag.is_some() || self.placing.is_some() {
            return Ok(()); // later
        }
        self.refresh = false;
        let now = bhippi_engine::files::stamps(&game.project);
        if now == game.seen {
            return Ok(());
        }
        // The models a world lacks come in by themselves while it is shown.
        let of = game.rt.sim.world.query::<bhippi_engine::land::Landscape>().next();
        let pieces = of.map(|(_, l)| format!("{}/", l.pieces.trim_end_matches('/')));
        let comes = |f: &str| {
            let new = !game.seen.contains_key(f);
            f.ends_with(".glb.part")
                || f.ends_with(".missing.txt")
                || new && pieces.as_ref().is_some_and(|p| f.starts_with(p.as_str()))
        };
        let news = now.iter().any(|(f, s)| game.seen.get(f) != Some(s) && !comes(f))
            || game.seen.keys().any(|f| !now.contains_key(f) && !comes(f));
        if !news {
            game.seen = now;
            return Ok(());
        }
        let (project, seed) = (game.project.clone(), game.seed);
        let history = std::mem::take(&mut game.history);
        let selected = game.selected.clone();
        let result = self.load(&project, seed);
        let Some(game) = self.game.as_mut() else { return result };
        game.history = history;
        if let Err(e) = result {
            // Told once; the last good scene stays until the next change.
            game.seen = now;
            let place =
                if e.location.is_empty() { String::new() } else { format!(" ({})", e.location) };
            let why = format!("The changed files do not load: {}{place}", e.message);
            return Err(EngineError { code: "scene_edit".into(), message: why, ..e });
        }
        let hud = game.rt.hud.as_ref();
        if selected.entity.is_none_or(|id| game.rt.sim.world.entity(id).is_some())
            && selected.widget.as_ref().is_none_or(|w| hud.is_some_and(|h| h.node(w).is_some()))
        {
            game.selected = selected;
        }
        Ok(())
    }

    /// Whether the picture the host means shows what the last one does.
    pub(super) fn shows(&self, sequence: u64) -> bool {
        self.published.is_some_and(|last| (self.alike..=last).contains(&sequence))
    }

    /// A click on the picture: a HUD widget first, else the object there.
    /// Without a pixel the selection is framed.
    pub(super) fn pick(&mut self, sequence: u64, pixel: Option<[u32; 2]>, mode: SelectMode) {
        if self.dirty || self.partial || !self.shows(sequence) || self.mode != Mode::Editor {
            return;
        }
        let size = self.size;
        let Some(game) = self.game.as_mut().filter(|g| !g.playing) else { return };
        let mut focus = game.selected.clone();
        let shown = !self.editing || self.views.shows_hud();
        let widget = pixel.filter(|_| shown).and_then(|[x, y]| {
            let layout = game.rt.hud_layout(size);
            Hud::pick(&layout, [x as f32 + 0.5, y as f32 + 0.5]).map(|w| w.id.clone())
        });
        if let Some(id) = widget {
            focus = Focus::widget(&id);
        } else if !self.editing {
            focus = if pixel.is_some() { Focus::default() } else { focus };
        } else if self.pick_sequence.is_some()
            && let Some(s) = self.renderer.as_mut().and_then(|r| r.selection.as_mut())
        {
            match pixel {
                Some(p) if p[0] < size.0 && p[1] < size.1 => {
                    let hit: Vec<_> = s.under(p).1.into_iter().collect();
                    focus = focus.joined(&hit, mode);
                }
                Some(_) => {}
                None if self.views.shows_hud() => self.partial = s.apply(None),
                None => {
                    self.partial = self.frame_views(false, Some(self.views.active()));
                    return;
                }
            }
        }
        self.partial |= game.selected != focus;
        game.selected = focus;
    }

    /// What a rectangle touches joins the selection.
    pub(super) fn pick_box(&mut self, sequence: u64, rect: [u32; 4], mode: SelectMode) {
        if self.dirty
            || self.partial
            || self.pick_sequence.is_none()
            || !self.shows(sequence)
            || !self.editing
        {
            return;
        }
        let (Some(game), Some(r)) = (self.game.as_mut(), self.renderer.as_mut()) else { return };
        let mut hit = r.pick_box(&game.rt.sim.world, rect);
        // What stands on the ground is meant, unless there is only ground.
        let eye = r.selection.as_ref().and_then(|s| s.shot(s.under([rect[0], rect[1]]).0));
        if let Some(eye) = eye.map(|s| s.eye().pos) {
            let all = self.scene_width();
            let things: Vec<_> =
                hit.iter().copied().filter(|id| !self.is_ground(*id, eye, all)).collect();
            if !things.is_empty() {
                hit = things;
            }
        }
        let Some(game) = self.game.as_mut() else { return };
        let focus = game.selected.joined(&hit, mode);
        self.partial |= game.selected != focus;
        game.selected = focus;
    }

    /// Moves the cameras to what is selected, or to everything. True when
    /// there was something to look at.
    fn frame_views(&mut self, all: bool, view: Option<usize>) -> bool {
        let (Some(game), Some(r)) = (self.game.as_ref(), self.renderer.as_mut()) else {
            return false;
        };
        let world = &game.rt.sim.world;
        let mut what = None;
        for e in game.selected.all().iter().filter_map(|id| world.entity(*id)).filter(|_| !all) {
            if let Some(mut b) = r.bounds_below(world, e, true) {
                // A light or an empty is a point: some room around it.
                if b[0] == b[1] {
                    b = [b[0].map(|v| v - 1.0), b[1].map(|v| v + 1.0)];
                }
                what = join(what, b);
            }
        }
        let what = what.or_else(|| r.scene_bounds(world)).unwrap_or([[-5.0; 3], [5.0; 3]]);
        if let Some(s) = r.selection.as_mut() {
            s.unfocus();
        }
        self.views.frame(what, view, self.size);
        true
    }

    /// What the pointer is over, from the IDs of the last picture. A newer
    /// picture than the host has seen still answers for its own pixels.
    pub(super) fn under(&mut self, _sequence: u64, pixel: [u32; 2]) {
        let drawn = self.renderer.as_ref().and_then(|r| r.selection.as_ref());
        let (view, id) = drawn.filter(|_| self.editing).map_or((0, None), |s| s.under(pixel));
        let eye = drawn.and_then(|s| s.shot(view)).map(|s| s.eye().pos);
        let all = self.scene_width();
        let ground = id.zip(eye).is_some_and(|(id, eye)| self.is_ground(id, eye, all));
        self.emit(&Event::Under { pixel, id, view, ground });
    }

    /// As wide as a good part of the scene, or wide and around the camera.
    fn is_ground(&mut self, id: bhippi_engine::world::StableId, eye: [f32; 3], all: f32) -> bool {
        let (Some(game), Some(r)) = (self.game.as_ref(), self.renderer.as_mut()) else {
            return false;
        };
        let world = &game.rt.sim.world;
        let Some(e) = world.entity(id) else { return false };
        let Some([low, high]) = r.bounds_below(world, e, false) else { return false };
        let wide = |b: [[f32; 3]; 2]| (b[1][0] - b[0][0]).max(b[1][2] - b[0][2]);
        let own = wide([low, high]);
        let around = [0, 2].into_iter().all(|i| low[i] <= eye[i] && eye[i] <= high[i]);
        own >= 8.0 && (around || own > 0.45 * all)
    }

    fn scene_width(&mut self) -> f32 {
        let (Some(game), Some(r)) = (self.game.as_ref(), self.renderer.as_mut()) else {
            return f32::MAX;
        };
        let b = r.scene_bounds(&game.rt.sim.world).unwrap_or_default();
        (b[1][0] - b[0][0]).max(b[1][2] - b[0][2])
    }

    pub(super) fn place_point(&mut self, [x, y]: [u32; 2]) {
        let drawn = self.renderer.as_ref().and_then(|r| r.selection.as_ref());
        let drawn = drawn.filter(|s| s.has_depth());
        let flat = self.game.as_ref().is_some_and(|g| g.dimension == Dimension::TwoD);
        let position = drawn.and_then(|s| s.surface([x, y], flat));
        let pointer = [x as f32 / self.size.0 as f32, y as f32 / self.size.1 as f32];
        let at = drawn.zip(position).map_or(pointer, |(s, p)| s.on_picture(p, [x, y]));
        self.emit(&Event::PlacePoint { position, at });
    }

    /// Tells the host about the HUD widget and the prefab being edited when
    /// that changed. A scene that has neither says nothing.
    pub(super) fn tell_state(&mut self) {
        let state = match self.game.as_ref().filter(|g| !g.playing && self.mode == Mode::Editor) {
            None => EditorState::default(),
            Some(game) => {
                let selected = &game.selected;
                EditorState {
                    widget: selected.widget.as_ref().and_then(|w| game.widget(w, self.size)),
                    scope: game.scope(),
                    prefab: selected.entity.and_then(|id| game.instance_of(id)).map(|(_, p)| p),
                }
            }
        };
        if state != self.told {
            self.told = state.clone();
            self.emit(&Event::EditorState { state: Box::new(state) });
        }
    }
}
