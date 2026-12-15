//! The Orchestrator: double-tap Ctrl (or Esc to close). A slim bar to type
//! or talk into with a short answer by it (see [`super::orch_bar`]), or a
//! small pill with the full chat, in its own always-on-top window (see
//! [`super::bubble`]) that works while Bhippi is minimised or behind other
//! apps, talking to the lead agent that works in the Orchestrator's own
//! folder and drives other chats through Bhippi's MCP tools. The panel's
//! maximise button shows the run full size in the app window instead.
//!
//! Closing the bubble never stops anything: the lead agent and the chats it
//! started keep running, and reopening shows the same run.
//!
//! With Double-tap Ctrl set to Everywhere (the default), a low-level
//! keyboard hook (see [`super::global_ctrl`]) catches the double tap in any
//! app; it then replaces the in-app path so one double tap never counts twice.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bhippi_core::app_nav::AppView;
use bhippi_core::orchestrator::OrchestratorSettings;
use bhippi_core::{NewChat, Placement};
use bhippi_protocol::{ChatOrigin, ChatStatus, PermissionMode};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::Theme;
use bhippi_ui::{ChatView, ChatViewEvent, ComposerChoice};
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, FontWeight, Global,
    KeyBinding, KeystrokeEvent, SharedString, Subscription, WeakEntity, Window, WindowControlArea,
    actions, div, img, prelude::*, px, rgba,
};

use super::bubble::{self, shape};
use super::double_tap::{DoubleTap, Input};
use super::global_ctrl::GlobalCtrl;
use super::motion::Presence;
use super::voice::{NoVoice, VoiceInput};
use super::voice_talk::{Talk, VOICE_CARD_HEIGHT};
use super::{Shell, TITLE_BAR_HEIGHT, art};

/// The bubble's panel: its width, its height for an empty run and the most
/// it grows to, and its corners.
pub const PANEL_WIDTH: f32 = 400.;
pub const PANEL_EMPTY_HEIGHT: f32 = 168.;
pub const PANEL_MAX_HEIGHT: f32 = 440.;
const PANEL_RADIUS: f32 = 12.;
/// The pill: a compact dark capsule, whatever the theme.
const PILL_HEIGHT: f32 = 36.;
const PILL_BG: u32 = 0x161618ff;

pub(crate) struct OrchestratorState {
    /// The bubble is up (or coming up).
    pub open: bool,
    pub fx: Presence,
    /// The panel unfolding from the pill.
    pub panel_fx: Presence,
    /// The waveform's bars as drawn, easing towards the levels.
    pub wave: Vec<f32>,
    /// The full chat is shown (the bar with its short answer otherwise).
    pub expanded: bool,
    /// The run is shown full size in the app window instead of the bubble.
    pub docked: bool,
    /// The bubble's own window, while it exists.
    pub bubble: Option<AnyWindowHandle>,
    /// Where the bubble sits: the bottom centre of its window, in screen
    /// pixels (saved in Settings, so it comes back there).
    pub anchor: Option<(f32, f32)>,
    /// The card and chat go down from the bar (it is high on the screen).
    pub grows_down: bool,
    /// The bar's text field, made with the bubble's window.
    pub bar_input: Option<Entity<bhippi_ui::TextInput>>,
    /// The exchange (its user message) whose card was closed, or that was
    /// over before the bar opened.
    pub seen: Option<String>,
    /// The agent waits for an answer (the chat opened for it once).
    pub asked: bool,
    /// The current run's chat (in the Orchestrator's hidden project).
    pub chat_id: Option<String>,
    pub view: Option<Entity<ChatView>>,
    /// The window `view` was made in (the bubble's or the app's).
    pub view_window: Option<AnyWindowHandle>,
    pub double_tap: DoubleTap,
    /// Double-tap Ctrl is on (Settings › Orchestrator), cached.
    pub double_ctrl: bool,
    /// ... and works while other apps are in front (Everywhere), cached.
    pub double_ctrl_everywhere: bool,
    /// This session may install the keyboard hook (not the smoke run).
    pub hook_allowed: bool,
    /// The installed keyboard hook, while Everywhere is on.
    pub hook: Option<GlobalCtrl>,
    /// Why the hook could not be installed.
    pub hook_error: Option<String>,
    pub voice: Box<dyn VoiceInput>,
    /// The mic is listening for the bubble.
    pub listening: bool,
    /// What was said is being turned into text.
    pub transcribing: bool,
    /// Recent input levels for the pill's waveform, oldest first.
    pub levels: VecDeque<f32>,
    /// The spoken conversation (orb and captions), while one runs.
    pub talk: Talk,
    /// The newest reply already read aloud (or there before the run loaded).
    pub spoken: Option<String>,
    /// The reply whose spoken gist is being made (see `make_gist`).
    pub gist_pending: Option<String>,
    /// A short notice under the pill (voice not available, an error).
    pub notice: Option<SharedString>,
    _view_events: Option<Subscription>,
    pub(super) _bubble_moves: Option<Subscription>,
}

impl Default for OrchestratorState {
    fn default() -> Self {
        let ms = Duration::from_millis;
        Self {
            open: false,
            fx: Presence::new(false, ms(150), ms(120)),
            panel_fx: Presence::new(false, ms(200), ms(150)),
            wave: Vec::new(),
            expanded: false,
            docked: false,
            bubble: None,
            anchor: None,
            grows_down: true,
            bar_input: None,
            seen: None,
            asked: false,
            chat_id: None,
            view: None,
            view_window: None,
            double_tap: DoubleTap::default(),
            double_ctrl: true,
            double_ctrl_everywhere: true,
            hook_allowed: false,
            hook: None,
            hook_error: None,
            voice: Box::new(NoVoice),
            listening: false,
            transcribing: false,
            levels: VecDeque::new(),
            talk: Talk::default(),
            spoken: None,
            gist_pending: None,
            notice: None,
            _view_events: None,
            _bubble_moves: None,
        }
    }
}

actions!(orchestrator, [CtrlTap]);

/// Where lone Ctrl taps go: the shell and its window.
struct TapTarget {
    shell: WeakEntity<Shell>,
    window: AnyWindowHandle,
}

impl Global for TapTarget {}

/// Binds a lone Ctrl tap. GPUI turns Ctrl pressed and released with no
/// other key into the keystroke `control` and matches it against the
/// keymap from whatever has focus (even nothing), so a global binding and a
/// global action handler see every tap in any Bhippi window.
pub fn init(cx: &mut App) {
    bind_keys(cx);
    cx.on_action(|_: &CtrlTap, cx: &mut App| {
        let Some(target) = cx.try_global::<TapTarget>() else { return };
        let (shell, window) = (target.shell.clone(), target.window);
        // The window is busy dispatching this key; act once it is done.
        cx.defer(move |cx| {
            window
                .update(cx, |_, _, cx| {
                    shell.update(cx, |shell, cx| shell.on_ctrl_tap(cx)).ok();
                })
                .ok();
        });
    });
}

/// The lone-Ctrl binding (bound again whenever the keymap is rebuilt).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("control", CtrlTap, None)]);
}

impl Shell {
    /// Points lone Ctrl taps at this shell.
    pub(super) fn register_ctrl_taps(window: &Window, cx: &mut Context<Self>) {
        let target = TapTarget { shell: cx.entity().downgrade(), window: window.window_handle() };
        cx.set_global(target);
    }

    /// Watches every key press in every Bhippi window: Esc closes the
    /// bubble (pressed in it) or a dialog, Ctrl+K and Ctrl+, open the
    /// palette and Settings (in the app window), and any key breaks a
    /// half-done double tap. Returns the subscription to keep.
    pub(super) fn watch_double_ctrl(cx: &mut Context<Self>) -> Subscription {
        let shell = cx.entity().downgrade();
        cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx: &mut App| {
            let key = event.keystroke.key.clone();
            let modifiers = event.keystroke.modifiers;
            let plain = !modifiers.modified();
            let active =
                cx.try_global::<crate::shortcuts::ActiveShortcuts>().cloned().unwrap_or_default();
            let shortcut = if active.matches(crate::shortcuts::PALETTE, &event.keystroke) {
                Some(Shortcut::Palette)
            } else if active.matches(crate::shortcuts::SETTINGS, &event.keystroke) {
                Some(Shortcut::Settings)
            } else {
                None
            };
            let keystroke = event.keystroke.clone();
            shell
                .update(cx, |shell, cx| {
                    // Settings › Keyboard is waiting for new keys: they go there.
                    if shell.recording_shortcut() && shell.record_keystroke(&keystroke, window, cx)
                    {
                        cx.stop_propagation();
                        return;
                    }
                    shell.on_key_down(&key, plain, shortcut, window, cx)
                })
                .ok();
        })
    }

    fn on_key_down(
        &mut self,
        key: &str,
        plain: bool,
        shortcut: Option<Shortcut>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.orchestrator.double_tap.input(Input::Key, Instant::now());
        let in_bubble = self.orchestrator.bubble == Some(window.window_handle());
        if in_bubble {
            if key == "escape" && plain && self.orchestrator.open {
                // A draft is cleared first, then the bar closes.
                if !self.clear_bar_draft(cx) {
                    self.close_orchestrator(cx);
                }
                cx.stop_propagation();
            }
            return;
        }
        match shortcut {
            Some(Shortcut::Palette) => {
                self.toggle_palette(window, cx);
                cx.stop_propagation();
                return;
            }
            Some(Shortcut::Settings) => {
                let section = self.settings.section;
                self.open_settings(section, cx);
                cx.stop_propagation();
                return;
            }
            None => {}
        }
        if plain && self.palette_key(key, window, cx) {
            cx.stop_propagation();
            return;
        }
        if key != "escape" || !plain {
            return;
        }
        if self.new_project.is_some() {
            self.close_new_project(cx);
        } else if self.workspace.read(cx).is_remove_worktree_open() {
            self.workspace.update(cx, |w, cx| w.close_remove_worktree(cx));
        } else if self.workspace.read(cx).is_missing_worktree_open() {
            self.workspace.update(cx, |w, cx| w.close_missing_worktree(cx));
        } else if self.workspace.read(cx).is_subchat_open() {
            self.workspace.update(cx, |w, cx| w.close_subchat(cx));
        } else if self.workspace.read(cx).is_avatar_picker_open() {
            self.workspace.update(cx, |w, cx| w.close_avatar_picker(cx));
        } else if self.workspace.read(cx).is_bypass_confirm_open() {
            self.workspace.update(cx, |w, cx| w.close_bypass_confirm(cx));
        } else if self.settings_open {
            // A question, form or detail view first; then Settings itself.
            if !self.settings_escape(cx) {
                self.close_settings(cx);
            }
        } else if self.workspace.read(cx).is_handoff_open() {
            self.workspace.update(cx, |w, cx| w.close_handoff(cx));
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// A lone Ctrl tap (see [`init`]): two in a row toggle the bubble.
    fn on_ctrl_tap(&mut self, cx: &mut Context<Self>) {
        // The keyboard hook sees these taps too and acts on them.
        if self.orchestrator.hook.is_some() {
            return;
        }
        if self.orchestrator.double_tap.input(Input::Tap, Instant::now())
            && self.orchestrator.double_ctrl
        {
            self.toggle_orchestrator(cx);
        }
    }

    /// Tells the Orchestrator's `app_state` what is on screen (each frame;
    /// the hub keeps it only when it changed).
    pub(super) fn publish_app_view(&self, cx: &Context<Self>) {
        let workspace = self.workspace.read(cx);
        let (panes, focused) = workspace.open_chats();
        let name = |id: &str| workspace.chats().iter().find(|c| c.id == id);
        let focused = focused.as_deref().and_then(name);
        let project = focused.and_then(|c| {
            workspace.projects().iter().find(|p| p.id == c.project_id).map(|p| p.name.clone())
        });
        let screen = if self.settings_open {
            "settings"
        } else if self.orchestrator.docked {
            "orchestrator"
        } else if workspace.is_overview() {
            "mission control"
        } else {
            "projects window"
        };
        let in_window = screen == "projects window";
        let view = AppView {
            terminals: workspace.terminal_inventory(cx),
            active: self.app_active,
            screen: screen.into(),
            settings_section: self.settings_open.then(|| self.settings.section.label().to_string()),
            project: project.filter(|_| in_window),
            chat: focused.map(|c| c.display_name().to_string()).filter(|_| in_window),
            chat_id: focused.map(|c| c.id.clone()).filter(|_| in_window),
            panes: if in_window {
                panes.iter().filter_map(|id| name(id)).map(|c| c.display_name().into()).collect()
            } else {
                Vec::new()
            },
            pane_ids: if in_window {
                panes.iter().filter(|id| name(id).is_some()).cloned().collect()
            } else {
                Vec::new()
            },
            side_panes: if in_window {
                workspace.side_tabs().iter().map(|t| t.label().to_string()).collect()
            } else {
                Vec::new()
            },
            orchestrator_open: self.orchestrator.open || self.orchestrator.docked,
        };
        workspace.hub().set_app_view(&view);
    }

    pub fn is_orchestrator_open(&self) -> bool {
        self.orchestrator.open
    }

    /// The current Orchestrator run's chat id, once the bubble was opened.
    pub fn orchestrator_chat(&self) -> Option<&str> {
        self.orchestrator.chat_id.as_deref()
    }

    pub fn toggle_orchestrator(&mut self, cx: &mut Context<Self>) {
        if self.orchestrator.open {
            self.close_orchestrator(cx);
        } else {
            self.open_orchestrator(cx);
        }
    }

    /// Shows the bubble on the current run (starting one when there is
    /// none). The app window is left where it is.
    pub fn open_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.docked = false;
        self.orchestrator.open = true;
        self.orchestrator.expanded = false;
        self.orchestrator.asked = false;
        self.orchestrator.notice = None;
        if self.orchestrator.chat_id.is_none()
            && let Err(err) = self.ensure_orchestrator_run(false, cx)
        {
            self.orchestrator.notice = Some(err.into());
        }
        self.start_bar_clean(cx);
        if self.orchestrator.bubble.is_none() {
            // A new window: its motion follows Windows' animation setting.
            let motion = bubble::animations_on();
            let ms = |m| Duration::from_millis(if motion { m } else { 1 });
            self.orchestrator.fx = Presence::new(false, ms(150), ms(120));
            self.orchestrator.panel_fx = Presence::new(false, ms(200), ms(150));
        }
        match self.orchestrator.bubble {
            // Still fading out: it comes back.
            Some(handle) => {
                let shell = cx.entity();
                cx.defer(move |cx| {
                    handle
                        .update(cx, |_, window, cx| {
                            shell.update(cx, |shell, cx| shell.attach_bubble(window, cx));
                        })
                        .ok();
                });
            }
            None => bubble::open(cx.entity(), cx),
        }
        // Settings › Voice: start talking right away.
        let voice = &self.voice.settings;
        if voice.input && voice.listen_on_open && !self.orchestrator.listening {
            self.press_mic(cx);
        }
        cx.notify();
    }

    /// The bubble's window was just made (or came back): the run's view
    /// lives there and takes the keyboard.
    pub(super) fn attach_bubble(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.orchestrator.bubble = Some(window.window_handle());
        bubble::keep_on_top(window);
        if self.orchestrator.view_window != Some(window.window_handle()) {
            self.make_orchestrator_view(window, cx);
            self.make_bar_input(window, cx);
        }
        self.show_full_chat(self.orchestrator.expanded, window, cx);
        // Dragged somewhere: it reappears there next time.
        self.orchestrator._bubble_moves =
            Some(cx.observe_window_bounds(window, |this, window, cx| {
                this.orchestrator.anchor = Some(bubble::anchor_of(window));
                cx.notify();
            }));
    }

    /// Sends a message to the current run, as if typed in the bubble.
    pub fn send_to_orchestrator(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(chat_id) = self.orchestrator.chat_id.clone() else { return };
        let hub = self.workspace.read(cx).hub();
        if let Err(err) = hub.send(&chat_id, text) {
            self.orchestrator.notice = Some(err.to_string().into());
        }
        cx.notify();
    }

    /// Hides the bubble; the run goes on. Its window goes once it has faded.
    pub fn close_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.open = false;
        if self.orchestrator.listening || self.orchestrator.talk.active() {
            self.orchestrator.voice.stop(false);
            self.orchestrator.listening = false;
            self.orchestrator.transcribing = false;
            self.orchestrator.talk = Talk::default();
        }
        self.orchestrator.double_tap.reset();
        self.save_bubble_anchor();
        cx.notify();
    }

    /// Remembers where the bubble is (not in the smoke run).
    pub(super) fn save_bubble_anchor(&self) {
        if let (Some(anchor), false) = (self.orchestrator.anchor, self.quiet) {
            bubble::save_anchor(&self.store, anchor, self.orchestrator.grows_down);
        }
    }

    /// The bubble's window faded out: it is closed.
    pub(super) fn bubble_closed(&mut self) {
        self.orchestrator.bubble = None;
        self.orchestrator._bubble_moves = None;
    }

    /// The panel's maximise button: the run full size in the app window,
    /// which is brought up (restored when minimised).
    pub fn maximize_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.close_orchestrator(cx);
        let (shell, main) = (cx.entity(), self.main_window);
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                super::restore_window(crate::browser::window_hwnd(window));
                window.activate_window();
                shell.update(cx, |shell, cx| shell.dock_orchestrator(window, cx));
            })
            .ok();
        });
    }

    /// Shows the run full size over the workspace.
    pub fn dock_orchestrator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.orchestrator.chat_id.is_none()
            && let Err(err) = self.ensure_orchestrator_run(false, cx)
        {
            self.error = Some(err.into());
            return;
        }
        self.close_settings(cx);
        self.orchestrator.docked = true;
        if self.orchestrator.view_window != Some(window.window_handle()) {
            self.make_orchestrator_view(window, cx);
        }
        if let Some(view) = &self.orchestrator.view {
            view.update(cx, |view, cx| view.focus_input(window, cx));
        }
        cx.notify();
    }

    /// Back from the app window to the bubble.
    fn undock_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.docked = false;
        self.open_orchestrator(cx);
    }

    /// Re-reads Settings › Orchestrator.
    pub(super) fn sync_orchestrator_settings(&mut self) {
        let settings = OrchestratorSettings::load(
            &self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        self.orchestrator.double_ctrl = settings.double_ctrl;
        self.orchestrator.double_ctrl_everywhere = settings.double_ctrl_everywhere;
        bubble::forget_old_place(&self.store);
        // While the bubble is up, where it is now wins over what was saved.
        if self.orchestrator.bubble.is_none()
            && let Some((saved, down)) = bubble::saved_anchor(&self.store)
        {
            self.orchestrator.anchor = Some(saved);
            self.orchestrator.grows_down = down;
        }
    }

    /// The bubble's window, while it is open.
    pub fn bubble_window(&self) -> Option<AnyWindowHandle> {
        self.orchestrator.bubble
    }

    /// The smoke run: the full chat instead of the bar.
    pub fn demo_full_chat(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.expanded = true;
        cx.notify();
    }

    /// The smoke run: opens where a new user's bar does (the top centre).
    pub fn demo_first_place(&mut self) {
        self.orchestrator.anchor = None;
        self.orchestrator.grows_down = true;
    }

    /// The smoke run: the bar alone.
    pub fn demo_collapse_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.expanded = false;
        cx.notify();
    }

    /// Lets this session install the keyboard hook for Double-tap Ctrl
    /// Everywhere (the smoke run never calls this), and removes it on quit.
    pub fn allow_global_ctrl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.orchestrator.hook_allowed = true;
        cx.on_app_quit(|this, _| {
            this.orchestrator.hook = None;
            async {}
        })
        .detach();
        self.sync_ctrl_hook(window, cx);
    }

    /// Re-reads Settings › Orchestrator and installs or removes the hook.
    pub fn apply_orchestrator_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_orchestrator_settings();
        self.sync_ctrl_hook(window, cx);
    }

    /// Whether the keyboard hook is installed now.
    pub fn global_ctrl_installed(&self) -> bool {
        self.orchestrator.hook.is_some()
    }

    /// Installs or removes the hook to match the settings.
    pub(super) fn sync_ctrl_hook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let o = &mut self.orchestrator;
        let want = o.hook_allowed && o.double_ctrl && o.double_ctrl_everywhere;
        if !want {
            // Dropping it unhooks and ends its thread.
            o.hook = None;
            o.hook_error = None;
            return;
        }
        if o.hook.is_some() {
            return;
        }
        let (fired, taps) = async_channel::bounded(4);
        match GlobalCtrl::install(fired) {
            Ok(hook) => {
                o.hook = Some(hook);
                o.hook_error = None;
                o.double_tap.reset();
                cx.spawn_in(window, async move |this, cx| {
                    while taps.recv().await.is_ok() {
                        let handled = this.update(cx, |this, cx| this.toggle_orchestrator(cx));
                        if handled.is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(err) => o.hook_error = Some(err),
        }
    }

    /// Starts a new run: a fresh Orchestrator chat, shown where the old one was.
    pub fn new_orchestrator_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.ensure_orchestrator_run(true, cx) {
            Ok(()) => self.make_orchestrator_view(window, cx),
            Err(err) => self.orchestrator.notice = Some(err.into()),
        }
        cx.notify();
    }

    /// Picks the run: the latest Orchestrator chat, or a new one (`fresh`,
    /// or when there is none yet) with the agent and model from Settings.
    fn ensure_orchestrator_run(
        &mut self,
        fresh: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (hub, dir) = {
            let workspace = self.workspace.read(cx);
            (workspace.hub(), workspace.orchestrator_dir().to_path_buf())
        };
        let project = hub.orchestrator_project(&dir).map_err(|e| e.to_string())?;
        let latest = if fresh {
            None
        } else {
            hub.with_store(|s| s.chats_in_project(&project.id)).map_err(|e| e.to_string())?.pop()
        };
        let chat = match latest {
            Some(chat) => chat,
            None => {
                let (settings, off, default) = hub.with_store(|s| {
                    let default = s.get_setting("default_agent").ok().flatten();
                    (OrchestratorSettings::load(s), bhippi_core::providers::off(s), default)
                });
                // An agent switched off for chats (Settings › Providers) is
                // not used: the default agent, else the first that is on.
                let agent = bhippi_core::providers::pick_agent(
                    &settings.agent,
                    &[default.as_deref().unwrap_or(""), bhippi_core::orchestrator::DEFAULT_AGENT],
                    &hub.agent_ids(),
                    &off,
                );
                // The saved model belongs to the saved agent only.
                let model = if agent == settings.agent { settings.model } else { None };
                hub.create_chat(NewChat {
                    project_id: project.id,
                    agent_id: agent,
                    model,
                    effort: None,
                    mode: PermissionMode::Auto,
                    origin: ChatOrigin::User,
                    parent_chat_id: None,
                    placement: Placement::Shared,
                })
                .map_err(|e| e.to_string())?
            }
        };
        if self.orchestrator.chat_id.as_deref() != Some(chat.id.as_str()) {
            self.orchestrator.chat_id = Some(chat.id);
            self.orchestrator.view = None;
            self.orchestrator.view_window = None;
        }
        Ok(())
    }

    /// The run's chat view, made in `window` (the bubble's or the app's).
    fn make_orchestrator_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.orchestrator.chat_id.clone() else { return };
        let hub = self.workspace.read(cx).hub();
        let events = hub.with_store(|s| s.list_events(&chat_id)).unwrap_or_default();
        let fresh = self.orchestrator.view.is_none();
        let view = cx.new(|cx| {
            let mut view = ChatView::new(window, cx);
            view.load(events, cx);
            view.set_header_visible(false, cx);
            // Replies start with their spoken line: a caption over the answer.
            view.set_spoken_captions(true, cx);
            // The panel is rounded; its bottom corners follow.
            view.set_bottom_corners(px(15.), px(15.), cx);
            view
        });
        let id = chat_id.clone();
        let subscription = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            this.on_orchestrator_event(&id, event, window, cx);
        });
        self.workspace.update(cx, |w, _| w.attach_view(&chat_id, view.clone()));
        self.orchestrator.view = Some(view);
        self.orchestrator.view_window = Some(window.window_handle());
        self.orchestrator._view_events = Some(subscription);
        self.push_orchestrator_choice(cx);
        if fresh {
            self.mark_replies_heard(cx);
        }
        if let Some(view) = &self.orchestrator.view {
            view.update(cx, |view, cx| view.focus_input(window, cx));
        }
    }

    /// Gives the bubble's composer the providers and the run's agent and model.
    pub(super) fn push_orchestrator_choice(&mut self, cx: &mut Context<Self>) {
        let (Some(view), Some(chat_id)) =
            (self.orchestrator.view.clone(), self.orchestrator.chat_id.clone())
        else {
            return;
        };
        let workspace = self.workspace.read(cx);
        let mut providers = workspace.provider_options();
        let Ok(chat) = workspace.hub().chat(&chat_id) else { return };
        // Agents switched off for chats are not offered, except the one the
        // run already uses.
        let off = crate::prefs::providers_off(&self.store);
        providers.retain(|p| {
            p.id.as_ref() == chat.agent_id || !off.iter().any(|id| id == p.id.as_ref())
        });
        let choice = ComposerChoice {
            agent_id: chat.agent_id.clone().into(),
            model: chat.model.clone(),
            effort: chat.effort.clone(),
            mode: chat.mode,
            account: workspace.choice_account(&chat_id, &chat.agent_id),
        };
        let favorites = crate::prefs::favorite_models(&self.store);
        let commands = workspace.core().agent_commands(&chat.agent_id);
        view.update(cx, |view, cx| {
            let started = !view.transcript().is_empty();
            view.set_agent_commands(commands, cx);
            view.set_providers(providers, cx);
            view.set_choice(choice, cx);
            view.set_chat_started(started, cx);
            view.set_favorite_models(favorites, cx);
        });
    }

    /// `/clear`, `/compact` and `/export` typed in the bubble: on the
    /// Orchestrator's own chat.
    pub(super) fn run_orchestrator_command(
        &mut self,
        chat_id: &str,
        command: bhippi_protocol::BhippiCommand,
        args: &str,
        cx: &mut Context<Self>,
    ) {
        use bhippi_protocol::{BhippiCommand, ChatAction};
        let hub = self.workspace.read(cx).hub();
        let instructions = Some(args.trim().to_string()).filter(|a| !a.is_empty());
        let result = match command {
            BhippiCommand::Clear => hub.chat_action(chat_id, ChatAction::Clear).map(|()| None),
            BhippiCommand::Compact => {
                hub.chat_action(chat_id, ChatAction::Compact { instructions }).map(|()| None)
            }
            BhippiCommand::Export => hub
                .export_chat(chat_id)
                .map(|path| Some(format!("Saved the conversation to {}", path.display()))),
            _ => Ok(None),
        };
        match result {
            Ok(Some(message)) => self.orchestrator.notice = Some(message.into()),
            Ok(None) => {}
            Err(err) => self.orchestrator.notice = Some(err.to_string().into()),
        }
        cx.notify();
    }

    fn on_orchestrator_event(
        &mut self,
        chat_id: &str,
        event: &ChatViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hub = self.workspace.read(cx).hub();
        match event {
            // The bubble's composer has no attach button: files never come from it.
            ChatViewEvent::Send(text)
            | ChatViewEvent::SendFiles { text, .. }
            | ChatViewEvent::SendNow { text, .. } => {
                if let Err(err) = hub.send(chat_id, text) {
                    self.orchestrator.notice = Some(err.to_string().into());
                }
            }
            ChatViewEvent::Approve { approval_id, decision } => {
                let (id, approval, decision) =
                    (chat_id.to_string(), approval_id.clone(), *decision);
                self.workspace.update(cx, |w, _| w.core().approve(&id, approval, decision));
            }
            ChatViewEvent::Answer { question_id, answers } => {
                let (id, question, answers) =
                    (chat_id.to_string(), question_id.clone(), answers.clone());
                self.workspace.update(cx, |w, _| w.core().answer_question(&id, question, answers));
            }
            ChatViewEvent::DecidePlan { approval_id, decision } => {
                let (id, approval, decision) =
                    (chat_id.to_string(), approval_id.clone(), decision.clone());
                self.workspace.update(cx, |w, _| w.core().decide_plan(&id, approval, decision));
            }
            ChatViewEvent::Interrupt => {
                let id = chat_id.to_string();
                self.workspace.update(cx, |w, _| w.core().interrupt(&id));
            }
            ChatViewEvent::ChooseModel { agent_id, model, effort, account } => {
                let Ok(chat) = hub.chat(chat_id) else { return };
                let saved = hub.with_store(|s| {
                    s.set_chat_settings(
                        chat_id,
                        agent_id,
                        model.as_deref(),
                        effort.as_deref(),
                        chat.mode,
                    )?;
                    // Another agent cannot resume this session: the next
                    // message starts fresh, with a summary of the conversation.
                    if *agent_id != chat.agent_id {
                        s.set_native_session_id(chat_id, None)?;
                        s.set_chat_account(chat_id, None)?;
                    }
                    // The choice is also what the next run starts with.
                    let mut settings = OrchestratorSettings::load(s);
                    settings.agent = agent_id.clone();
                    settings.model = model.clone();
                    settings.save(s)
                });
                if let Err(err) = saved {
                    self.orchestrator.notice = Some(err.to_string().into());
                }
                if account.is_some() {
                    self.workspace.update(cx, |workspace, _| {
                        workspace.pin_account(chat_id, account.as_deref())
                    });
                }
                self.push_orchestrator_choice(cx);
            }
            ChatViewEvent::ToggleFavoriteModel { agent_id, model_id } => {
                crate::prefs::toggle_favorite_model(&self.store, agent_id, model_id);
                self.push_orchestrator_choice(cx);
                // The main window's composers star it too.
                self.workspace.update(cx, |w, cx| w.push_composer_state(cx));
            }
            ChatViewEvent::ChooseMode(mode) => {
                if let Ok(chat) = hub.chat(chat_id) {
                    let _ = hub.with_store(|s| {
                        s.set_chat_settings(
                            chat_id,
                            &chat.agent_id,
                            chat.model.as_deref(),
                            chat.effort.as_deref(),
                            *mode,
                        )
                    });
                }
                self.push_orchestrator_choice(cx);
            }
            ChatViewEvent::CheckProviderAgain { agent_id } => {
                let agent = agent_id.clone();
                self.workspace.update(cx, |w, cx| w.check_agent_again(&agent, cx));
            }
            ChatViewEvent::OpenProviderSetup { agent_id } => {
                // Sign-in (or why it is not working) is on the agent's
                // Settings page in the app window: bring that window up.
                let agent = agent_id.clone();
                let to_settings =
                    self.workspace.update(cx, |w, cx| w.open_provider_setup(&agent, cx));
                if to_settings {
                    let docked_here = self.orchestrator.view_window == Some(window.window_handle())
                        && self.orchestrator.docked;
                    if docked_here {
                        self.orchestrator.docked = false;
                    }
                    let (shell, main) = (cx.entity(), self.main_window);
                    cx.defer(move |cx| {
                        main.update(cx, |_, window, cx| {
                            super::restore_window(crate::browser::window_hwnd(window));
                            window.activate_window();
                            shell.update(cx, |shell, cx| shell.open_provider_page(&agent, cx));
                        })
                        .ok();
                    });
                }
            }
            ChatViewEvent::OpenChat { chat_id: other } => {
                // A chat the run started: shown in the app window.
                let other = other.clone();
                self.in_main_window(window, cx, move |w, window, cx| {
                    w.open_chat(&other, crate::workspace::OpenMode::Replace, window, cx)
                });
            }
            // A subagent row (or a "N subagents" row's entry): its steps in
            // the app window's Session pane, followed from the bubble's view.
            ChatViewEvent::OpenTask { task_id } => {
                let Some(view) = self.orchestrator.view.clone() else { return };
                let (chat, task) = (chat_id.to_string(), task_id.clone());
                self.in_main_window(window, cx, move |w, window, cx| {
                    w.open_external_task(&chat, &task, view, window, cx)
                });
            }
            ChatViewEvent::Notice(why) => {
                self.error = Some(why.clone().into());
                cx.notify();
            }
            // A file card: the file in the app window's side view.
            ChatViewEvent::RevealFile(path) => {
                let (chat, path) = (chat_id.to_string(), path.clone());
                self.in_main_window(window, cx, move |w, _, cx| w.reveal_chat_file(&chat, &path, cx));
            }
            ChatViewEvent::OpenFile(card) => {
                let (chat, card) = (chat_id.to_string(), card.clone());
                self.in_main_window(window, cx, move |w, _, cx| w.open_chat_file(&chat, card, cx));
            }
            // A thumbnail: the image viewer over the app window.
            ChatViewEvent::OpenImage { images, index } => {
                let (images, index) = (images.clone(), *index);
                self.in_main_window(window, cx, move |w, window, cx| {
                    w.open_images(images, index, window, cx)
                });
            }
            // "See all" in the usage popover: the app window's Usage panel.
            ChatViewEvent::Request(bhippi_ui::ChatRequest::OpenUsage { agent_id }) => {
                let agent = agent_id.clone();
                self.in_main_window(window, cx, move |w, window, cx| {
                    w.open_usage(agent, window, cx)
                });
            }
            // The composer's own mic does what the pill's mic does.
            ChatViewEvent::Mic => self.press_mic(cx),
            ChatViewEvent::Request(bhippi_ui::ChatRequest::Reconnect) => {
                let id = chat_id.to_string();
                self.workspace.update(cx, |w, _| w.core().close_chat(&id));
            }
            ChatViewEvent::Request(bhippi_ui::ChatRequest::AllowComputer) => {
                let id = chat_id.to_string();
                self.allow_computer(&id, cx);
            }
            // The bubble has no Session pane; subagents show in the app
            // window. Its compact view has no title menu, home or panels.
            // `/clear`, `/compact`, `/export` on the Orchestrator's own chat.
            ChatViewEvent::Command { command, args } => {
                self.run_orchestrator_command(chat_id, *command, args, cx);
            }
            ChatViewEvent::Close
            | ChatViewEvent::Activated
            | ChatViewEvent::Rename(_)
            | ChatViewEvent::StopDictation { .. }
            // The bubble's compact view offers no message actions.
            | ChatViewEvent::Rewind { .. }
            | ChatViewEvent::PreviewCode { .. }
            | ChatViewEvent::Resend { .. }
            | ChatViewEvent::Fork { .. }
            | ChatViewEvent::UndoRestore { .. }
            | ChatViewEvent::Request(_) => {}
        }
        cx.notify();
    }

    /// Brings the app window up (un-docking the run if it was docked in
    /// this window) and does `act` on its workspace there.
    fn in_main_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(
            &mut crate::workspace::Workspace,
            &mut Window,
            &mut Context<crate::workspace::Workspace>,
        ) + 'static,
    ) {
        let (shell, main) = (cx.entity(), self.main_window);
        let docked_here = self.orchestrator.view_window == Some(window.window_handle())
            && self.orchestrator.docked;
        if docked_here {
            self.orchestrator.docked = false;
        }
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                super::restore_window(crate::browser::window_hwnd(window));
                window.activate_window();
                shell.update(cx, |shell, cx| {
                    shell.workspace.update(cx, |w, cx| act(w, window, cx));
                    shell.show_workspace(cx);
                });
            })
            .ok();
        });
    }

    /// Voice updates from a polled voice (the smoke run's fake one), and
    /// reading a new reply aloud. Runs from every window that draws the run.
    pub(super) fn tick_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.speak_new_reply(cx);
        if self.orchestrator.talk.active() {
            self.stream_reply_to_voice(cx);
        }
        while let Some(update) = self.orchestrator.voice.poll() {
            self.on_voice_update(update, cx);
        }
    }

    /// The run's name line: mark, "Orchestrator", the agent, chats and
    /// spending once there are any, a "Budget reached" tag, and the buttons.
    /// `docked`: in the app window (a full header); else the bubble's soft one.
    fn render_orchestrator_header(
        &self,
        theme: &Theme,
        docked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let info = self.run_info(cx);
        let mut meta = vec![info.agent_name.clone()];
        if info.spawned > 0 {
            meta.push(if info.max == 0 {
                format!("{} chats", info.spawned)
            } else {
                format!("{} of {} chats", info.spawned, info.max)
            });
        }
        if let Some(spent) = &info.spent_text {
            meta.push(spent.clone());
        }
        if self.orchestrator.listening {
            meta.push(format!("listening, {} speech", self.orchestrator.voice.name()));
        }
        let header = div()
            .id(if docked { "orch-docked-header" } else { "orch-header" })
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(if docked { 44. } else { 40. }))
            .pl_3()
            .pr_1p5()
            .when(docked, |h| h.border_b_1().border_color(theme.border))
            .child(img(art::mark_for(theme)).flex_none().size(px(16.)))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.))
                    .child("Orchestrator"),
            )
            .child(
                div()
                    .id("orch-meta")
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(12.))
                    .text_color(theme.text_faint)
                    .tooltip(bhippi_ui::kit::tooltip(meta.join(" · ")))
                    .child(meta.join(" · ")),
            )
            // The projects the run works in, each with its strongest dot.
            .children(info.projects.clone().into_iter().take(5).enumerate().map(
                |(ix, (avatar, name, dot))| {
                    let name: gpui::SharedString = name.into();
                    let badge = dot.color(theme).map(|color| {
                        div()
                            .absolute()
                            .right(px(-2.))
                            .bottom(px(-2.))
                            .p(px(1.5))
                            .rounded_full()
                            .bg(theme.popover)
                            .child(div().size(px(6.)).rounded_full().bg(color))
                    });
                    div()
                        .id(("orch-project", ix))
                        .relative()
                        .flex_none()
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::shell::orchestrator::TextTip(name.clone())).into()
                        })
                        .child(bhippi_ui::avatars::avatar(&avatar, 18.))
                        .children(badge)
                },
            ))
            .when(info.reached, |header| {
                header.child(
                    div()
                        .id("orch-budget-reached")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .h(px(20.))
                        .px_1p5()
                        .rounded(px(6.))
                        .bg(theme.warn_soft)
                        .text_size(px(12.))
                        .text_color(theme.warn)
                        .child(icon(Icon::AlertCircle).size(px(12.)).text_color(theme.warn))
                        .child("Budget reached"),
                )
            })
            .child(div().flex_1())
            .child(
                header_button(
                    "orch-new-run",
                    Icon::Plus,
                    if docked { "New run" } else { "" },
                    theme,
                )
                .on_click(cx.listener(|this, _, window, cx| this.new_orchestrator_run(window, cx))),
            );
        if docked {
            header
                .child(
                    header_button("orch-to-bubble", Icon::Minimize, "Bubble", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.undock_orchestrator(cx))),
                )
                .child(header_button("orch-docked-close", Icon::Close, "", theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.orchestrator.docked = false;
                        cx.notify();
                    }),
                ))
        } else {
            header
                // Drag the panel by its header.
                .window_control_area(WindowControlArea::Drag)
                .child(
                    header_button("orch-maximize", Icon::Maximize, "", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.maximize_orchestrator(cx))),
                )
                .child(
                    header_button("orch-collapse", Icon::Minimize, "", theme)
                        .tooltip(bhippi_ui::kit::tooltip("Back to the bar"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_full_chat(false, window, cx)
                        })),
                )
                .child(
                    header_button("orch-close", Icon::Close, "", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.close_orchestrator(cx))),
                )
        }
    }

    fn run_info(&self, cx: &App) -> RunInfo {
        use bhippi_core::orchestrator::{Budget, usd};
        let workspace = self.workspace.read(cx);
        let hub = workspace.hub();
        let chat = self.orchestrator.chat_id.as_deref().and_then(|id| hub.chat(id).ok());
        let spawned = chat.as_ref().map_or(0, |c| {
            hub.with_store(|s| s.count_children(&c.id, ChatOrigin::Orchestrator)).unwrap_or(0)
        });
        let max = hub.with_store(|s| OrchestratorSettings::load(s)).max_children;
        let budget = chat.as_ref().map(|c| hub.run_budget(&c.id));
        // Only once something was spent.
        let spent_text = budget.and_then(|b| match b {
            Budget::Unlimited { spent } if spent > 0. => Some(usd(spent)),
            Budget::Within { spent, .. } | Budget::Reached { spent, .. } if spent > 0. => {
                Some(b.describe())
            }
            _ => None,
        });
        let (agent_name, status) = match &chat {
            Some(chat) => (workspace.agent_name(&chat.agent_id), chat.status),
            None => ("No agent".to_string(), ChatStatus::Idle),
        };
        // The projects its chats (and their sub-chats) work in.
        let mut projects: Vec<(bhippi_ui::avatars::Avatar, String, bhippi_ui::status::Dot)> =
            Vec::new();
        if let Some(lead) = &chat {
            let rank = |d: bhippi_ui::status::Dot| {
                use bhippi_ui::status::Dot::*;
                match d {
                    Waiting => 4,
                    Working => 3,
                    Failed => 2,
                    Done => 1,
                    Idle => 0,
                }
            };
            for c in workspace.chats().iter().filter(|c| hub.is_below(&lead.id, &c.id)) {
                let Some(project) = workspace.projects().iter().find(|p| p.id == c.project_id)
                else {
                    continue;
                };
                let dot = workspace.chat_dot(c);
                match projects.iter_mut().find(|(_, name, _)| *name == project.name) {
                    Some(entry) if rank(dot) > rank(entry.2) => entry.2 = dot,
                    Some(_) => {}
                    None => projects.push((
                        workspace.project_avatar(&project.id),
                        project.name.clone(),
                        dot,
                    )),
                }
            }
        }
        RunInfo {
            projects,
            spawned,
            max,
            spent_text,
            reached: budget.is_some_and(|b| b.is_reached()),
            agent_name,
            status,
        }
    }

    /// The run's body: its chat, or why there is none.
    fn render_run_body(&self, theme: &Theme) -> AnyElement {
        match &self.orchestrator.view {
            Some(view) => div().flex_1().min_h_0().child(view.clone()).into_any_element(),
            None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.text_muted)
                .child("The Orchestrator could not start.")
                .into_any_element(),
        }
    }

    /// The bubble's contents, in its own window: a small dark pill (the mark
    /// and a status dot, or a live waveform while listening) with the chat
    /// panel growing out of it when expanded, and a notice when there is one.
    /// `None` once it has faded out (its window then closes).
    pub(super) fn render_bubble(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let now = Instant::now();
        let o = &mut self.orchestrator;
        o.fx.set(o.open, now);
        o.panel_fx.set(o.open && o.expanded, now);
        self.tick_orchestrator(cx);
        self.open_chat_for_question(window, cx);
        if !self.orchestrator.fx.is_visible(now) {
            return None;
        }
        let o = &self.orchestrator;
        if o.fx.is_animating(now)
            || o.panel_fx.is_animating(now)
            || o.listening
            || o.talk.card_visible()
        {
            window.request_animation_frame();
        }
        let shown = o.fx.value(now);
        let unfolded = o.panel_fx.value(now);
        let theme = bhippi_ui::theme::active_theme(window, cx);
        let info = self.run_info(cx);
        let mic_on = self.orchestrator.listening;
        // One dot says it all: the mic open for the wake word (red) or
        // typing (blue), else how the run is doing.
        let dot = if self.voice.dictating {
            rgba(0x5aa9ffff)
        } else if self.voice.mic_live {
            rgba(0xff6259ff)
        } else if info.reached {
            rgba(0xf5b400ff)
        } else {
            // The run's own state, as every status dot shows it; between
            // turns the pill keeps Bhippi's green (ready).
            match bhippi_ui::status::Dot::of(info.status, false) {
                bhippi_ui::status::Dot::Idle => theme.accent_green,
                state => state.color(&theme).unwrap_or(theme.accent_green),
            }
        };
        // A working run breathes, like every working dot.
        let dot_opacity = if !self.voice.dictating
            && !self.voice.mic_live
            && !info.reached
            && matches!(info.status, ChatStatus::Running | ChatStatus::Queued)
        {
            bhippi_ui::status::working_opacity(window, cx)
        } else {
            1.
        };

        // The panel: grows up out of the pill, to fit an empty run or a
        // conversation.
        let empty =
            self.orchestrator.view.as_ref().is_none_or(|v| v.read(cx).transcript().is_empty());
        let talking = self.orchestrator.talk.card_visible();
        let full_height = if empty { PANEL_EMPTY_HEIGHT } else { PANEL_MAX_HEIGHT };
        // The voice card sits between the panel and the pill: the panel
        // gives up its room so both fit the bubble's window.
        let full_height =
            if talking && !empty { full_height - VOICE_CARD_HEIGHT - 8. } else { full_height };
        let panel = (unfolded > 0.01).then(|| {
            let (bg, edge) = (theme.popover, theme.window_border);
            shape(
                div()
                    .id("orchestrator-panel")
                    .flex()
                    .flex_col()
                    .w(px(PANEL_WIDTH))
                    .h(px((full_height * unfolded).max(1.)))
                    .opacity(unfolded)
                    .rounded(px(PANEL_RADIUS))
                    .overflow_hidden()
                    .bg(bg)
                    .border_1()
                    .border_color(edge)
                    .text_color(theme.text)
                    .child(self.render_orchestrator_header(&theme, false, cx))
                    .child(self.render_run_body(&theme)),
                PANEL_RADIUS,
                bg,
            )
        });

        // The composer's mic mirrors the pill's.
        if let Some(view) = &self.orchestrator.view {
            view.update(cx, |view, cx| {
                view.set_mic(Some(mic_on), cx);
                view.set_compact(true, cx);
            });
        }
        let voice_card = self.render_voice_card(&theme, cx);

        let in_chat = self.orchestrator.expanded;
        let card = if in_chat || talking { None } else { self.render_answer_card(&theme, cx) };
        let bar = (!in_chat).then(|| self.render_bar(dot, dot_opacity, &theme, cx));
        let waveform = (mic_on && in_chat).then(|| self.render_waveform().into_any_element());
        let pill = in_chat.then(|| {
            shape(
                div()
                    .id("orchestrator-pill")
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(PILL_HEIGHT))
                    .pl(px(4.))
                    .pr(px(if mic_on { 4. } else { 12. }))
                    .rounded_full()
                    .bg(rgba(PILL_BG))
                    .border_1()
                    .border_color(rgba(0xffffff1f))
                    // Drag the pill anywhere; it stays there.
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .id("orch-expand")
                            .occlude()
                            .size(px(PILL_HEIGHT - 10.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff1a)))
                            .child(img(art::mark()).size(px(16.)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_full_chat(!this.orchestrator.expanded, window, cx)
                            })),
                    )
                    .children(waveform)
                    .when(!mic_on, |pill| {
                        pill.child(div().size(px(6.)).rounded_full().bg(dot).opacity(dot_opacity))
                    })
                    .when(mic_on, |pill| {
                        pill.child(
                            div()
                                .id("orch-mic")
                                .occlude()
                                .size(px(PILL_HEIGHT - 12.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .bg(rgba(0xf06060ff))
                                .hover(|s| s.opacity(0.85))
                                .child(icon(Icon::Stop).size(px(12.)).text_color(rgba(0xffffffff)))
                                // In a conversation it ends it; else it sends now.
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.orchestrator.talk.active() {
                                        this.end_talk(cx)
                                    } else {
                                        this.press_mic(cx)
                                    }
                                })),
                        )
                    }),
                f32::INFINITY,
                rgba(PILL_BG),
            )
        });

        let notice = self.orchestrator.notice.clone().map(|text| {
            crate::diagnostics::log_notice("orchestrator notice", &text);
            shape(
                div()
                    .max_w(px(PANEL_WIDTH))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(rgba(PILL_BG))
                    .text_size(px(12.))
                    .text_color(rgba(0xf5f5f7b3))
                    .child(text),
                f32::INFINITY,
                rgba(PILL_BG),
            )
        });

        // From the bar outwards: down from the top of the screen, up from
        // the bottom (there the notice stays under the bar).
        let down = self.orchestrator.grows_down;
        let base = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py(px(2.))
            .relative()
            // Appears with a quick slide and fade; leaves the same way back.
            .top(px((1. - shown) * if down { -8. } else { 8. }))
            .opacity(shown)
            .font_family(bhippi_ui::theme::FONT_UI);
        let inner = [voice_card, card, panel.map(IntoElement::into_any_element)];
        Some(if down {
            base.justify_start()
                .children(bar)
                .children(pill)
                .children(notice)
                .children(inner.into_iter().flatten())
                .into_any_element()
        } else {
            base.justify_end()
                .children(inner.into_iter().rev().flatten())
                .children(bar)
                .children(pill)
                .children(notice)
                .into_any_element()
        })
    }

    /// The run full size over the workspace (the panel's maximise button).
    pub(super) fn render_docked_orchestrator(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.orchestrator.docked {
            return None;
        }
        self.tick_orchestrator(cx);
        let theme = bhippi_ui::theme::active_theme(window, cx);
        if let Some(view) = &self.orchestrator.view {
            let mic_on = self.orchestrator.listening;
            view.update(cx, |view, cx| view.set_mic(Some(mic_on), cx));
        }
        Some(
            div()
                .id("orchestrator-docked")
                .occlude()
                .absolute()
                .top(px(TITLE_BAR_HEIGHT))
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .flex_col()
                .bg(theme.bg)
                .text_color(theme.text)
                .child(self.render_orchestrator_header(&theme, true, cx))
                .child(
                    div().flex().flex_1().min_h_0().justify_center().child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .max_w(px(900.))
                            .h_full()
                            .child(self.render_run_body(&theme)),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// Ctrl+K and Ctrl+, wherever the focus is in the app window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    Palette,
    Settings,
}

/// What the header and pill say about the run.
struct RunInfo {
    /// The projects this run's chats work in: avatar, name and the most
    /// pressing dot among its chats there.
    projects: Vec<(bhippi_ui::avatars::Avatar, String, bhippi_ui::status::Dot)>,
    spawned: usize,
    max: usize,
    /// What the run's chats cost, once they cost anything.
    spent_text: Option<String>,
    reached: bool,
    agent_name: String,
    status: ChatStatus,
}

fn header_button(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .occlude()
        .flex()
        .items_center()
        .gap_1()
        .h(px(28.))
        .px_1p5()
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(theme.text_muted)
        .hover(move |s| s.bg(hover))
        .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
        .when(!label.is_empty(), |b| b.child(label))
}

/// A plain one-line tooltip.
pub(crate) struct TextTip(pub gpui::SharedString);

impl gpui::Render for TextTip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = bhippi_ui::theme::active_theme(window, cx);
        div()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .text_size(px(12.))
            .text_color(theme.text)
            .child(self.0.clone())
    }
}
