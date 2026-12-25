//! Settings › Pet, and the pet's overlay: started and fed from here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use bhippi_pets::overlay::{AppScene, Overlay};
use bhippi_pets::{ChatState, Panel, Personality, PetEvent, PetInfo, PetSettings, Roam, library};
use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::theme::{SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_META, TEXT_UI};
use gpui::{
    AnyElement, Context, FontWeight, RenderImage, SharedString, Task, div, img, prelude::*, px,
};

use super::settings::{
    Section, button, choices, icon_button, note_row, notice_strip, page, section, setting_block,
    setting_row, stepper, toggle,
};
use super::{Shell, glass};
use crate::pets;

/// A pet's picture in the picker.
const PET_TILE: f32 = 64.;

/// The pet's state in the shell.
#[derive(Default)]
pub struct PetState {
    loaded: bool,
    show: bool,
    settings: PetSettings,
    overlay: Option<Overlay>,
    _events: Option<Task<()>>,
    last_scene: AppScene,
    /// The picker: every pet, and each one's animated idle tile.
    list: Vec<PetInfo>,
    tiles: HashMap<String, Option<Arc<RenderImage>>>,
    /// A PNG strip picked for import, with its frame count.
    pending_strip: Option<(PathBuf, u32)>,
    notice: Option<String>,
    /// When a click last made it sum up the chats (once a minute at most).
    summed_up: Option<std::time::Instant>,
}

impl PetState {
    /// The overlay is up (layout changes are worth telling it).
    pub fn is_running(&self) -> bool {
        self.overlay.is_some()
    }
}

fn chat_state(status: bhippi_protocol::ChatStatus) -> ChatState {
    use bhippi_protocol::ChatStatus as S;
    match status {
        S::Idle => ChatState::Idle,
        S::Queued => ChatState::Queued,
        S::Running => ChatState::Running,
        S::Waiting => ChatState::Waiting,
        S::Error => ChatState::Error,
        S::Done => ChatState::Done,
    }
}

impl Shell {
    /// Each frame: starts or stops the pet as Settings say and tells it
    /// where the panels are and what the chats are doing.
    pub(super) fn sync_pet(&mut self, cx: &mut Context<Self>) {
        pets::begin_frame();
        bhippi_ui::pet_marks::begin_frame();
        if !self.pet.loaded {
            self.pet.loaded = true;
            let (show, settings) = pets::load(&self.store);
            self.pet.show = show;
            self.pet.settings = settings;
            // A start that never finished last time (the app froze or was
            // closed mid-start): keep the pet off so Bhippi always opens.
            if pets::start_was_interrupted(&self.store) {
                pets::clear_starting(&self.store);
                if self.pet.show {
                    self.pet.show = false;
                    pets::save(&self.store, false, &self.pet.settings);
                    self.pet.notice =
                        Some("The pet was turned off because it did not start last time.".into());
                }
            }
        }
        if !self.pet.show || self.hwnd == 0 {
            if self.pet.overlay.take().is_some() {
                self.pet._events = None;
                self.pet.last_scene = AppScene::default();
            }
            return;
        }
        if self.pet.overlay.is_none() {
            self.start_pet(cx);
        }
        let workspace = self.workspace.read(cx);
        let mut panels = Vec::new();
        if self.settings_open {
            // Settings covers the workspace: it walks on Settings instead.
            if let Some(rect) = pets::rect(pets::SETTINGS_KEY) {
                let key = pets::SETTINGS_KEY.to_string();
                panels.push(Panel { key, rect, chat: None, focused: true });
            }
        } else if !workspace.is_overview() {
            let (open, focused) = workspace.open_chats();
            for id in open {
                let key = pets::chat_key(&id);
                if let Some(rect) = pets::rect(&key) {
                    let focused = focused.as_deref() == Some(id.as_str());
                    // Its messages, cards and composer: ledges (pets plan SP4).
                    if let Some(view) = workspace.chat_view(&id) {
                        let owner = view.entity_id().as_u64();
                        panels.extend(pets::ledges(&id, rect, bhippi_ui::pet_marks::marks(owner)));
                    }
                    panels.push(Panel { key, rect, chat: Some(id), focused });
                }
            }
            for tab in crate::workspace::PaneTab::ALL {
                let key = pets::panel_key(tab.key());
                if let Some(rect) = pets::rect(&key) {
                    panels.push(Panel { key, rect, chat: None, focused: false });
                }
            }
            if let Some(rect) = pets::rect(pets::SIDE_KEY) {
                panels.push(Panel { key: pets::SIDE_KEY.into(), rect, chat: None, focused: false });
            }
        }
        let chats =
            workspace.chats().iter().map(|c| (c.id.clone(), chat_state(c.status))).collect();
        let scene = AppScene { panels, chats };
        if scene != self.pet.last_scene
            && let Some(overlay) = &self.pet.overlay
        {
            overlay.set_scene(scene.clone());
            self.pet.last_scene = scene;
        }
    }

    fn start_pet(&mut self, cx: &mut Context<Self>) {
        let data = crate::diagnostics::data_dir();
        let pet = library::load(&self.pet.settings.pet, data.as_deref())
            .or_else(|_| library::load("shiba", None));
        pets::mark_starting(&self.store);
        let started =
            pet.and_then(|pet| Overlay::start(Arc::new(pet), self.pet.settings.clone(), self.hwnd));
        pets::clear_starting(&self.store);
        match started {
            Ok(overlay) => {
                overlay.set_bond(pets::load_bond(&self.store));
                let events = overlay.events();
                self.pet._events = Some(cx.spawn(async move |this, cx| {
                    while let Ok(event) = events.recv().await {
                        if this.update(cx, |this, cx| this.on_pet_event(event, cx)).is_err() {
                            break;
                        }
                    }
                }));
                self.pet.overlay = Some(overlay);
                self.pet.last_scene = AppScene::default();
            }
            Err(err) => {
                self.pet.show = false;
                pets::save(&self.store, false, &self.pet.settings);
                self.pet.notice = Some(format!("The pet could not start: {err}"));
            }
        }
    }

    fn on_pet_event(&mut self, event: PetEvent, cx: &mut Context<Self>) {
        match event {
            PetEvent::Hide => {
                self.pet.show = false;
                pets::save(&self.store, false, &self.pet.settings);
                cx.notify();
            }
            PetEvent::OpenSettings => self.open_settings(Section::Pet, cx),
            // A click: it says what is going on, like the Orchestrator would.
            PetEvent::Bond(bond) => pets::save_bond(&self.store, &bond),
            PetEvent::Clicked => {
                // Other clicks are petting; the words come once a minute.
                let now = std::time::Instant::now();
                if self.pet.summed_up.is_some_and(|t| now.duration_since(t).as_secs() < 60) {
                    return;
                }
                self.pet.summed_up = Some(now);
                let workspace = self.workspace.read(cx);
                let chats: Vec<(String, bhippi_protocol::ChatStatus)> = workspace
                    .chats()
                    .iter()
                    .filter(|c| !c.archived)
                    .map(|c| (c.display_name().to_string(), c.status))
                    .collect();
                if let Some(overlay) = &self.pet.overlay {
                    overlay.say(pets::summary(&chats), 5.);
                }
            }
        }
    }

    /// A chat finished, needs the user or an update is ready: the pet says
    /// so in words (pets plan SP3), whether or not a toast shows.
    pub(super) fn pet_heard(&self, kind: crate::notify::NotifyKind, title: &str, body: &str) {
        if let Some(overlay) = &self.pet.overlay
            && self.pet.settings.reacts
        {
            overlay.say(pets::news_line(kind, title, body), 6.);
        }
    }

    /// Settings › Reset all: read the pet's settings again (the overlay
    /// restarts with them next frame when it is shown).
    pub(super) fn reload_pet_settings(&mut self) {
        self.pet.overlay = None;
        self.pet._events = None;
        self.pet.last_scene = AppScene::default();
        self.pet.loaded = false;
    }

    /// A key was pressed in Bhippi.
    pub(super) fn pet_saw_typing(&self) {
        if let Some(overlay) = &self.pet.overlay {
            overlay.typing();
        }
    }

    fn change_pet(&mut self, change: impl FnOnce(&mut PetSettings), cx: &mut Context<Self>) {
        let before = self.pet.settings.clone();
        change(&mut self.pet.settings);
        pets::save(&self.store, self.pet.show, &self.pet.settings);
        if let Some(overlay) = &self.pet.overlay {
            if before.pet != self.pet.settings.pet {
                let data = crate::diagnostics::data_dir();
                match library::load(&self.pet.settings.pet, data.as_deref()) {
                    Ok(pet) => overlay.set_pet(Arc::new(pet)),
                    Err(err) => self.pet.notice = Some(err),
                }
            }
            overlay.set_settings(self.pet.settings.clone());
        }
        cx.notify();
    }

    fn set_pet_shown(&mut self, show: bool, cx: &mut Context<Self>) {
        self.pet.show = show;
        self.pet.notice = None;
        pets::save(&self.store, show, &self.pet.settings);
        cx.notify();
    }

    fn refresh_pet_list(&mut self) {
        let data = crate::diagnostics::data_dir();
        self.pet.list = library::all(data.as_deref());
        for info in &self.pet.list {
            if !self.pet.tiles.contains_key(&info.id) {
                let tile = library::load(&info.id, data.as_deref())
                    .ok()
                    .and_then(|pet| pets::idle_tile(&pet));
                self.pet.tiles.insert(info.id.clone(), tile);
            }
        }
    }

    fn import_pet_folder(&mut self, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Import this pet".into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                let Some(data) = crate::diagnostics::data_dir() else { return };
                match library::import_folder(&path, &data) {
                    Ok(id) => this.pet_imported(id, cx),
                    Err(err) => {
                        this.pet.notice = Some(format!("Could not import that folder: {err}"));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn pick_pet_strip(&mut self, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Import this PNG strip".into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                let frames = library::guess_frames(&path).unwrap_or(1);
                this.pet.pending_strip = Some((path, frames.clamp(1, 32)));
                this.pet.notice = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn import_pending_strip(&mut self, cx: &mut Context<Self>) {
        let Some((path, frames)) = self.pet.pending_strip.clone() else { return };
        let Some(data) = crate::diagnostics::data_dir() else { return };
        match library::import_strip(&path, frames, &data) {
            Ok(id) => {
                self.pet.pending_strip = None;
                self.pet_imported(id, cx);
            }
            Err(err) => {
                self.pet.notice = Some(format!("Could not import that strip: {err}"));
                cx.notify();
            }
        }
    }

    fn pet_imported(&mut self, id: String, cx: &mut Context<Self>) {
        self.pet.tiles.remove(&id);
        self.refresh_pet_list();
        self.pet.notice = Some("Imported. It is your pet now.".into());
        self.change_pet(|s| s.pet = id, cx);
    }

    fn remove_user_pet(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(data) = crate::diagnostics::data_dir() else { return };
        if let Err(err) = library::remove_user_pet(&id, &data) {
            self.pet.notice = Some(err);
        }
        self.pet.tiles.remove(&id);
        self.refresh_pet_list();
        if self.pet.settings.pet == id {
            self.change_pet(|s| s.pet = PetSettings::default().pet, cx);
        }
        cx.notify();
    }

    /// Settings › Pet: the header card, then cards for how it behaves,
    /// which pet it is and the user's own pets.
    pub(super) fn render_pet_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.pet.list.is_empty() {
            self.refresh_pet_list();
        }
        let theme = glass::theme();
        let s = self.pet.settings.clone();
        let show = self.pet.show;

        let show_toggle = toggle("pet-show", show).on_click(cx.listener(move |this, _, _, cx| {
            this.set_pet_shown(!show, cx);
        }));
        let roam = choices(
            "pet-roam",
            [(Roam::App, "Inside Bhippi".to_string()), (Roam::Screen, "Whole screen".to_string())],
            s.roam,
            cx,
            |this, roam, cx| this.change_pet(|s| s.roam = roam, cx),
        )
        .into_any_element();
        let size = choices(
            "pet-size",
            pets::SIZES.map(|p| (p, format!("{p}%"))),
            pets::SIZES.into_iter().min_by_key(|p| p.abs_diff(s.size_pct)).unwrap_or(100),
            cx,
            |this, pct, cx| this.change_pet(|s| s.size_pct = pct, cx),
        )
        .into_any_element();
        let reacts = s.reacts;
        let reacts_toggle =
            toggle("pet-reacts", reacts).on_click(cx.listener(move |this, _, _, cx| {
                this.change_pet(|s| s.reacts = !reacts, cx);
            }));
        let own = self
            .pet
            .list
            .iter()
            .find(|p| p.id == s.pet)
            .map_or("its own", |p| p.personality.label());
        let mut options = vec![(None, format!("Own ({own})"))];
        options.extend(Personality::ALL.map(|p| (Some(p), p.label().to_string())));
        let personality = choices("pet-personality", options, s.personality, cx, |this, p, cx| {
            this.change_pet(|s| s.personality = p, cx)
        })
        .into_any_element();

        let grid = |kinds: &[&str], this: &Self, cx: &mut Context<Self>| {
            let mut grid = div().flex().flex_wrap().gap(px(SPACE_SM));
            for info in this.pet.list.iter().filter(|p| kinds.contains(&p.kind.as_str())) {
                let chosen = info.id == s.pet;
                let id = info.id.clone();
                let picture: AnyElement = match this.pet.tiles.get(&info.id).cloned().flatten() {
                    Some(tile) => img(tile)
                        .id(SharedString::from(format!("pet-img-{}", info.id)))
                        .size(px(PET_TILE))
                        .into_any_element(),
                    None => div().size(px(PET_TILE)).into_any_element(),
                };
                grid = grid.child(
                    kit::option_tile(format!("pet-{}", info.id), chosen, &theme)
                        .w(px(PET_TILE + 2. * SPACE_XL))
                        .tab_index(0)
                        .child(picture)
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .when(chosen, |d| {
                                    d.font_weight(FontWeight::SEMIBOLD).text_color(theme.text)
                                })
                                .when(!chosen, |d| d.text_color(theme.text_muted))
                                .child(info.name.clone()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.change_pet(|s| s.pet = id, cx);
                        })),
                );
            }
            grid
        };
        let animals = grid(&["animal"], self, cx);
        let characters = grid(&["character"], self, cx);
        let custom = grid(&["custom"], self, cx);
        let has_custom = self.pet.list.iter().any(|p| !p.builtin);
        let has_characters = self.pet.list.iter().any(|p| p.kind == "character");

        let mut own_block = div().flex().flex_col().gap(px(SPACE_MD));
        own_block = own_block.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(SPACE_SM))
                .child(
                    icon_button("pet-import-folder", Icon::FolderPlus, "Import a folder…")
                        .on_click(cx.listener(|this, _, _, cx| this.import_pet_folder(cx))),
                )
                .child(
                    icon_button("pet-import-strip", Icon::Upload, "Import a PNG strip…")
                        .on_click(cx.listener(|this, _, _, cx| this.pick_pet_strip(cx))),
                ),
        );
        if let Some((path, frames)) = self.pet.pending_strip.clone() {
            let name =
                path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            own_block = own_block.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .text_size(px(TEXT_UI))
                    .child(div().flex_1().min_w_0().child(format!("{name}: frames")))
                    .child(stepper(
                        "pet-frames",
                        frames.to_string(),
                        28.,
                        cx.listener(|this, _, _, cx| {
                            if let Some((_, f)) = &mut this.pet.pending_strip {
                                *f = (*f - 1).max(1);
                            }
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            if let Some((_, f)) = &mut this.pet.pending_strip {
                                *f = (*f + 1).min(64);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(
                        button("pet-strip-import", "Import")
                            .on_click(cx.listener(|this, _, _, cx| this.import_pending_strip(cx))),
                    )
                    .child(button("pet-strip-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.pet.pending_strip = None;
                            cx.notify();
                        },
                    ))),
            );
        }
        if has_custom {
            own_block = own_block.child(custom);
            let mut remove = div().flex().flex_wrap().gap(px(SPACE_XS));
            for info in self.pet.list.iter().filter(|p| !p.builtin) {
                let id = info.id.clone();
                remove = remove.child(
                    button(
                        SharedString::from(format!("pet-remove-{}", info.id)),
                        format!("{}  ×", info.name),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.remove_user_pet(id.clone(), cx)),
                    ),
                );
            }
            own_block = own_block.child(remove);
        }

        let mut page = page(Section::Pet, None);
        if let Some(text) = &self.pet.notice {
            crate::diagnostics::log_notice("pet notice", text);
            page = page.child(notice_strip(text.clone()));
        }
        let mut pick = vec![setting_block("Pick a pet", "Animals.", animals)];
        if has_characters {
            pick.push(setting_block("Characters", "Bhippi's own heroes.", characters));
        }
        page.child(section(
            "Companion",
            [
                note_row(
                    "It walks on Bhippi's panels, reacts to your chats and can be picked up and \
                     dropped anywhere. Click it, double-click for its special move, right-click \
                     for its menu. It is left out of screenshots.",
                ),
                setting_row("Show pet", "Off by default.", show_toggle),
                setting_row(
                    "Where it roams",
                    "Inside Bhippi's window, or across every monitor.",
                    roam,
                ),
                setting_row("Size", "How big it is drawn.", size),
                setting_row(
                    "Reacts to work",
                    "Runs to chats that start, cheers when they finish, points when one needs \
                     you.",
                    reacts_toggle,
                ),
                setting_block(
                    "Personality",
                    "How often it wanders, naps or shows off.",
                    personality,
                ),
            ],
        ))
        .child(section("Pets", pick))
        .child(section(
            "Your own",
            [setting_block(
                "Your own",
                "A folder with pet.json and PNG strips, or one PNG strip of frames side by \
                 side. It is copied into Bhippi's data folder.",
                own_block,
            )],
        ))
        .into_any_element()
    }
}
