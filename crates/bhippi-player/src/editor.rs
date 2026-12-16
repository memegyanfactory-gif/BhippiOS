//! The editor's commands: what is selected, and every change to the project
//! (see `scene_edit`). Only for the stopped editor; HUD widgets also while
//! the game is paused.
use super::scene_edit::Focus;
use super::{Player, no_game};
use bhippi_engine::control::{Command, EditorState, Event, Mode, PrefabStep};
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::hud::Hud;
use bhippi_engine::inspect;
use bhippi_engine::world::EngineError;

impl Player {
    /// Handles an editor command; gives back any other.
    pub(super) fn edit(&mut self, command: Command) -> Result<Option<Command>, EngineError> {
        // Whether it also works while paused, when only the HUD can change.
        let hud = match &command {
            Command::HudFields { .. }
            | Command::HudInspect { .. }
            | Command::SceneInspect { .. }
            | Command::SceneSelect { id: None, .. } => true,
            Command::SceneHistory { .. }
            | Command::SceneFields { .. }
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
            Command::SceneSelect { id, widget } => {
                let hud = game.rt.hud.as_ref();
                if id.is_none_or(|id| game.rt.sim.world.entity(id).is_some())
                    && widget.as_ref().is_none_or(|w| hud.is_some_and(|h| h.node(w).is_some()))
                {
                    game.preview = None;
                    game.end_hud_preview();
                    game.selected = Focus { entity: id, widget };
                }
            }
            Command::SceneHistory { redo } => {
                let busy = game.preview.is_some() || game.hud_preview.is_some();
                match if busy { None } else { game.travel(registry, redo)? } {
                    Some(focus) => game.selected = focus,
                    None => changed = false,
                }
            }
            Command::SceneFields { id, component, changes } => {
                game.preview = None;
                let files = game.edit_fields(registry, id, &component, &changes)?;
                answer = (!files.is_empty()).then_some(Event::Unused { files });
            }
            Command::SceneDuplicate { id } => {
                game.preview = None;
                game.selected = game.duplicate(registry, id)?;
            }
            Command::SceneDelete { id } => {
                game.preview = None;
                game.selected = game.delete(registry, id)?;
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
                let ready = !self.dirty && drawn.is_some_and(|s| s.has_depth());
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
                game.preview = None;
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
        let busy = game.preview.is_some() || game.hud_preview.is_some() || game.scope().is_some();
        if !self.editing || busy || self.placing.is_some() {
            return Ok(()); // later
        }
        self.refresh = false;
        let now = bhippi_engine::files::stamps(&game.project);
        if now == game.seen {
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

    /// A click on the picture: a HUD widget first, else the object there.
    /// Without a pixel the selection is framed.
    pub(super) fn pick(&mut self, sequence: u64, pixel: Option<[u32; 2]>) {
        if self.dirty || self.published != Some(sequence) || self.mode != Mode::Editor {
            return;
        }
        let size = self.size;
        let Some(game) = self.game.as_mut().filter(|g| !g.playing) else { return };
        let mut focus = game.selected.clone();
        let widget = pixel.and_then(|[x, y]| {
            let layout = game.rt.hud_layout(size);
            Hud::pick(&layout, [x as f32 + 0.5, y as f32 + 0.5]).map(|w| w.id.clone())
        });
        if let Some(id) = widget {
            focus = Focus::widget(&id);
        } else if !self.editing {
            focus = if pixel.is_some() { Focus::default() } else { focus };
        } else if self.pick_sequence == Some(sequence)
            && let Some(s) = self.renderer.as_mut().and_then(|r| r.selection.as_mut())
        {
            self.dirty = s.apply(pixel);
            if pixel.is_some() {
                focus = Focus { entity: s.selected(), widget: None };
            }
        }
        self.dirty |= game.selected != focus;
        game.selected = focus;
    }

    pub(super) fn place_point(&mut self, [x, y]: [u32; 2]) {
        let drawn = self.renderer.as_ref().and_then(|r| r.selection.as_ref());
        let drawn = drawn.filter(|s| s.has_depth());
        let flat = self.game.as_ref().is_some_and(|g| g.dimension == Dimension::TwoD);
        let position = drawn.and_then(|s| s.surface([x, y], flat));
        let pointer = [x as f32 / self.size.0 as f32, y as f32 / self.size.1 as f32];
        let at = drawn.zip(position).map_or(pointer, |(s, p)| s.on_picture(p));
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
