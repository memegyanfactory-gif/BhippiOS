//! The Orchestrator bubble: double-tap Ctrl (or Esc to close) anywhere in
//! the app. A small pill at the bottom centre with a chat panel above it,
//! talking to the lead agent that works in the Orchestrator's own folder
//! and drives other chats through Bhippi's MCP tools.
//!
//! Closing the bubble never stops anything: the lead agent and the chats it
//! started keep running, and reopening shows the same run.
//!
//! With Double-tap Ctrl set to Everywhere, a low-level keyboard hook (see
//! [`super::global_ctrl`]) catches the double tap in other apps too; it then
//! replaces the in-app path so one double tap never counts twice.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bhippi_core::app_nav::{AppView, NavTarget};
use bhippi_core::orchestrator::OrchestratorSettings;
use bhippi_core::{NewChat, Placement};
use bhippi_protocol::{ChatOrigin, ChatStatus, PermissionMode};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::logos::provider_logo;
use bhippi_ui::{ChatView, ChatViewEvent, ComposerChoice};
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, FontWeight, Global,
    KeyBinding, KeystrokeEvent, SharedString, Subscription, WeakEntity, Window, actions, div, img,
    prelude::*, px, rgba,
};

use super::double_tap::{DoubleTap, Input};
use super::global_ctrl::GlobalCtrl;
use super::motion::Presence;
use super::voice::{NoVoice, VoiceInput};
use super::{Shell, art, glass};

/// Panel size, in pixels.
const PANEL_WIDTH: f32 = 540.;
const PANEL_HEIGHT: f32 = 520.;
/// The pill sits just above the dock.
const PILL_BOTTOM: f32 = 92.;

pub(crate) struct OrchestratorState {
    pub open: bool,
    pub fx: Presence,
    /// The panel above the pill is shown (the pill alone otherwise).
    pub expanded: bool,
    /// The current run's chat (in the Orchestrator's hidden project).
    pub chat_id: Option<String>,
    pub view: Option<Entity<ChatView>>,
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
    /// The newest reply already read aloud (or there before the run loaded).
    pub spoken: Option<String>,
    /// A short notice under the pill (voice not available, an error).
    pub notice: Option<SharedString>,
    _view_events: Option<Subscription>,
}

impl Default for OrchestratorState {
    fn default() -> Self {
        let ms = Duration::from_millis;
        Self {
            open: false,
            fx: Presence::new(false, ms(220), ms(160)),
            expanded: true,
            chat_id: None,
            view: None,
            double_tap: DoubleTap::default(),
            double_ctrl: true,
            double_ctrl_everywhere: false,
            hook_allowed: false,
            hook: None,
            hook_error: None,
            voice: Box::new(NoVoice),
            listening: false,
            transcribing: false,
            levels: VecDeque::new(),
            spoken: None,
            notice: None,
            _view_events: None,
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
/// global action handler see every tap anywhere in the window.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("control", CtrlTap, None)]);
    cx.on_action(|_: &CtrlTap, cx: &mut App| {
        let Some(target) = cx.try_global::<TapTarget>() else { return };
        let (shell, window) = (target.shell.clone(), target.window);
        // The window is busy dispatching this key; act once it is done.
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    shell.update(cx, |shell, cx| shell.on_ctrl_tap(window, cx)).ok();
                })
                .ok();
        });
    });
}

impl Shell {
    /// Points lone Ctrl taps at this shell.
    pub(super) fn register_ctrl_taps(window: &Window, cx: &mut Context<Self>) {
        let target = TapTarget { shell: cx.entity().downgrade(), window: window.window_handle() };
        cx.set_global(target);
    }

    /// Watches every key press in the window: Esc closes the bubble, and any
    /// key breaks a half-done double tap. Returns the subscription to keep.
    pub(super) fn watch_double_ctrl(cx: &mut Context<Self>) -> Subscription {
        let shell = cx.entity().downgrade();
        cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx: &mut App| {
            let key = event.keystroke.key.clone();
            let modifiers = event.keystroke.modifiers;
            let plain = !modifiers.modified();
            // Ctrl+K: the command palette, wherever the focus is.
            let ctrl_k = key == "k"
                && modifiers.control
                && !modifiers.shift
                && !modifiers.alt
                && !modifiers.platform;
            shell.update(cx, |shell, cx| shell.on_key_down(&key, plain, ctrl_k, window, cx)).ok();
        })
    }

    fn on_key_down(
        &mut self,
        key: &str,
        plain: bool,
        ctrl_k: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.orchestrator.double_tap.input(Input::Key, Instant::now());
        if ctrl_k && self.intro.is_none() {
            self.toggle_palette(window, cx);
            cx.stop_propagation();
            return;
        }
        if plain && self.palette_key(key, window, cx) {
            cx.stop_propagation();
            return;
        }
        if key == "escape" && plain && self.workspace.read(cx).is_remove_worktree_open() {
            self.workspace.update(cx, |w, cx| w.close_remove_worktree(cx));
            cx.stop_propagation();
            return;
        }
        if key == "escape" && plain && self.workspace.read(cx).is_bypass_confirm_open() {
            self.workspace.update(cx, |w, cx| w.close_bypass_confirm(cx));
            cx.stop_propagation();
            return;
        }
        if key == "escape"
            && plain
            && self.settings_open
            && (self.settings.edit.is_some()
                || self.settings.confirm.is_some()
                || self.settings.mcp_form.is_some())
        {
            self.settings.edit = None;
            self.settings.confirm = None;
            self.settings.mcp_form = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key == "escape" && plain && self.orchestrator.open {
            self.close_orchestrator(cx);
            cx.stop_propagation();
        } else if key == "escape" && plain && (self.apps.launcher_open || self.apps.menu.is_some())
        {
            self.apps.launcher_open = false;
            self.apps.menu = None;
            cx.notify();
            cx.stop_propagation();
        } else if key == "escape" && plain && self.workspace.read(cx).is_handoff_open() {
            self.workspace.update(cx, |w, cx| w.close_handoff(cx));
            cx.stop_propagation();
        }
    }

    /// A lone Ctrl tap (see [`init`]): two in a row toggle the bubble.
    fn on_ctrl_tap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard hook sees these taps too and acts on them.
        if self.orchestrator.hook.is_some() {
            return;
        }
        if self.orchestrator.double_tap.input(Input::Tap, Instant::now())
            && self.orchestrator.double_ctrl
        {
            self.toggle_orchestrator(window, cx);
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
        } else if self.browser_open {
            "browser"
        } else if self.window_open && workspace.is_overview() {
            "mission control"
        } else if self.window_open {
            "projects window"
        } else {
            "desktop"
        };
        let in_window = self.window_open && !workspace.is_overview();
        let view = AppView {
            active: self.app_active,
            screen: screen.into(),
            settings_section: self.settings_open.then(|| self.settings.section.label().to_string()),
            project: project.filter(|_| in_window),
            chat: focused.map(|c| c.display_name().to_string()).filter(|_| in_window),
            panes: if in_window {
                panes.iter().filter_map(|id| name(id)).map(|c| c.display_name().into()).collect()
            } else {
                Vec::new()
            },
            side_panes: if in_window && panes.len() <= 1 {
                workspace.side_tabs().iter().map(|t| t.label().to_string()).collect()
            } else {
                Vec::new()
            },
            orchestrator_open: self.orchestrator.open,
        };
        workspace.hub().set_app_view(&view);
    }

    /// The Orchestrator's `app_navigate` for what the workspace does not
    /// show itself: the desktop, Mission Control, a settings page.
    pub(super) fn navigate(&mut self, target: NavTarget, cx: &mut Context<Self>) {
        match target {
            NavTarget::Desktop => {
                self.settings_open = false;
                self.browser_open = false;
                self.close_window(cx);
            }
            NavTarget::MissionControl => self.open_mission_control(cx),
            NavTarget::Settings(section) => {
                let current = self.settings.section;
                let section = section
                    .and_then(|name| {
                        super::settings::Section::ALL.into_iter().find(|s| s.label() == name)
                    })
                    .unwrap_or(current);
                self.open_settings(section, cx);
            }
            // Opened by the workspace, which then asks for the window.
            NavTarget::Project(_) | NavTarget::Chat(_) => self.open_window(cx),
        }
        cx.notify();
    }

    pub fn is_orchestrator_open(&self) -> bool {
        self.orchestrator.open
    }

    /// The current Orchestrator run's chat id, once the bubble was opened.
    pub fn orchestrator_chat(&self) -> Option<&str> {
        self.orchestrator.chat_id.as_deref()
    }

    pub fn toggle_orchestrator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.orchestrator.open {
            self.close_orchestrator(cx);
        } else {
            self.open_orchestrator(window, cx);
        }
    }

    /// Shows the bubble on the current run (starting one when there is none).
    pub fn open_orchestrator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.intro = None;
        self.orchestrator.open = true;
        self.orchestrator.expanded = true;
        self.orchestrator.notice = None;
        if self.orchestrator.view.is_none()
            && let Err(err) = self.load_orchestrator_run(false, window, cx)
        {
            self.orchestrator.notice = Some(err.into());
        }
        if let Some(view) = &self.orchestrator.view {
            view.update(cx, |view, cx| view.focus_input(window, cx));
        }
        // Settings › Voice: start talking right away.
        let voice = &self.voice.settings;
        if voice.input && voice.listen_on_open && !self.orchestrator.listening {
            self.press_mic(cx);
        }
        cx.notify();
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

    /// Hides the bubble; the run goes on.
    pub fn close_orchestrator(&mut self, cx: &mut Context<Self>) {
        self.orchestrator.open = false;
        if self.orchestrator.listening {
            self.orchestrator.voice.stop(false);
            self.orchestrator.listening = false;
            self.orchestrator.transcribing = false;
        }
        self.orchestrator.double_tap.reset();
        cx.notify();
    }

    /// Re-reads Settings › Orchestrator.
    pub(super) fn sync_orchestrator_settings(&mut self) {
        let settings = OrchestratorSettings::load(
            &self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        self.orchestrator.double_ctrl = settings.double_ctrl;
        self.orchestrator.double_ctrl_everywhere = settings.double_ctrl_everywhere;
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

    /// Installs or removes the keyboard hook to match the settings.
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
                        let handled = this.update_in(cx, |this, window, cx| {
                            this.on_global_double_ctrl(window, cx);
                        });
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

    /// A double tap seen by the keyboard hook, in Bhippi or in another app:
    /// brings Bhippi forward with the bubble open (or closes the bubble when
    /// Bhippi is already in front with it open).
    fn on_global_double_ctrl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.orchestrator.open && window.is_window_active() {
            self.close_orchestrator(cx);
            return;
        }
        window.activate_window();
        if !self.orchestrator.open {
            self.open_orchestrator(window, cx);
        }
        cx.notify();
    }

    /// Starts a new run: a fresh Orchestrator chat.
    pub fn new_orchestrator_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(err) = self.load_orchestrator_run(true, window, cx) {
            self.orchestrator.notice = Some(err.into());
        }
        cx.notify();
    }

    /// Shows the latest Orchestrator chat, or a new one (`fresh`, or when
    /// there is none yet) with the agent and model from Settings.
    fn load_orchestrator_run(
        &mut self,
        fresh: bool,
        window: &mut Window,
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
                let settings = hub.with_store(|s| OrchestratorSettings::load(s));
                let agent = if hub.has_agent(&settings.agent) {
                    settings.agent
                } else {
                    hub.agent_ids().into_iter().next().unwrap_or_default()
                };
                hub.create_chat(NewChat {
                    project_id: project.id,
                    agent_id: agent,
                    model: settings.model,
                    effort: None,
                    mode: PermissionMode::Auto,
                    origin: ChatOrigin::User,
                    parent_chat_id: None,
                    placement: Placement::Shared,
                })
                .map_err(|e| e.to_string())?
            }
        };

        let events = hub.with_store(|s| s.list_events(&chat.id)).unwrap_or_default();
        let view = cx.new(|cx| {
            let mut view = ChatView::new(window, cx);
            view.load(events, cx);
            view.set_header_visible(false, cx);
            // The panel is rounded; its bottom corners follow.
            view.set_bottom_corners(px(15.), px(15.), cx);
            view
        });
        let id = chat.id.clone();
        let subscription = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            this.on_orchestrator_event(&id, event, window, cx);
        });
        self.workspace.update(cx, |w, _| w.attach_view(&chat.id, view.clone()));
        self.orchestrator.chat_id = Some(chat.id);
        self.orchestrator.view = Some(view);
        self.orchestrator._view_events = Some(subscription);
        self.push_orchestrator_choice(cx);
        self.mark_replies_heard(cx);
        if let Some(view) = &self.orchestrator.view {
            view.update(cx, |view, cx| view.focus_input(window, cx));
        }
        Ok(())
    }

    /// Gives the bubble's composer the providers and the run's agent and model.
    pub(super) fn push_orchestrator_choice(&mut self, cx: &mut Context<Self>) {
        let (Some(view), Some(chat_id)) =
            (self.orchestrator.view.clone(), self.orchestrator.chat_id.clone())
        else {
            return;
        };
        let workspace = self.workspace.read(cx);
        let providers = workspace.provider_options();
        let Ok(chat) = workspace.hub().chat(&chat_id) else { return };
        let choice = ComposerChoice {
            agent_id: chat.agent_id.clone().into(),
            model: chat.model.clone(),
            effort: chat.effort.clone(),
            mode: chat.mode,
        };
        view.update(cx, |view, cx| {
            let started = !view.transcript().is_empty();
            view.set_providers(providers, cx);
            view.set_choice(choice, cx);
            view.set_provider_locked(started, cx);
        });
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
            ChatViewEvent::Send(text) => {
                if let Err(err) = hub.send(chat_id, text) {
                    self.orchestrator.notice = Some(err.to_string().into());
                }
            }
            ChatViewEvent::Approve { approval_id, decision } => {
                let (id, approval, decision) =
                    (chat_id.to_string(), approval_id.clone(), *decision);
                self.workspace.update(cx, |w, _| w.core().approve(&id, approval, decision));
            }
            ChatViewEvent::Interrupt => {
                let id = chat_id.to_string();
                self.workspace.update(cx, |w, _| w.core().interrupt(&id));
            }
            ChatViewEvent::ChooseModel { agent_id, model, effort } => {
                let Ok(chat) = hub.chat(chat_id) else { return };
                let saved = hub.with_store(|s| {
                    s.set_chat_settings(
                        chat_id,
                        agent_id,
                        model.as_deref(),
                        effort.as_deref(),
                        chat.mode,
                    )?;
                    // The choice is also what the next run starts with.
                    let mut settings = OrchestratorSettings::load(s);
                    settings.agent = agent_id.clone();
                    settings.model = model.clone();
                    settings.save(s)
                });
                if let Err(err) = saved {
                    self.orchestrator.notice = Some(err.to_string().into());
                }
                self.push_orchestrator_choice(cx);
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
            ChatViewEvent::OpenProviderSetup { agent_id } => {
                let agent = agent_id.clone();
                self.workspace.update(cx, |w, cx| w.open_provider_setup(&agent, cx));
            }
            ChatViewEvent::OpenChat { chat_id: other } => {
                let other = other.clone();
                self.workspace.update(cx, |w, cx| {
                    w.open_chat(&other, crate::workspace::OpenMode::Replace, window, cx)
                });
                self.open_window(cx);
            }
            // The composer's own mic does what the pill's mic does.
            ChatViewEvent::Mic => self.press_mic(cx),
            ChatViewEvent::Close | ChatViewEvent::Activated => {}
        }
        cx.notify();
    }

    /// The bubble: the chat panel (when expanded) over the pill.
    pub(super) fn render_orchestrator(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let now = Instant::now();
        self.speak_new_reply(cx);
        // Updates from a polled voice (the smoke run's fake one).
        while let Some(update) = self.orchestrator.voice.poll() {
            self.on_voice_update(update, cx);
        }
        if !self.orchestrator.fx.is_visible(now) {
            return None;
        }
        let shown = self.orchestrator.fx.value(now);
        let theme = bhippi_ui::theme::active_theme(window, cx);
        let viewport = window.viewport_size();
        let height = PANEL_HEIGHT.min(f32::from(viewport.height) - PILL_BOTTOM - 120.).max(240.);

        let chat = self
            .orchestrator
            .chat_id
            .as_deref()
            .and_then(|id| self.workspace.read(cx).hub().chat(id).ok());
        let (agent_name, status) = match &chat {
            Some(chat) => (self.workspace.read(cx).agent_name(&chat.agent_id), chat.status),
            None => ("No agent".to_string(), ChatStatus::Idle),
        };
        let spawned = chat.as_ref().map_or(0, |c| {
            self.workspace
                .read(cx)
                .hub()
                .with_store(|s| s.count_children(&c.id, ChatOrigin::Orchestrator))
                .unwrap_or(0)
        });
        let max = self
            .workspace
            .read(cx)
            .hub()
            .with_store(|s| OrchestratorSettings::load(s))
            .max_children;
        let budget = chat.as_ref().map(|c| self.workspace.read(cx).hub().run_budget(&c.id));
        let reached = budget.is_some_and(|b| b.is_reached());
        let budget_text = budget.map(|b| match b {
            bhippi_core::orchestrator::Budget::Unlimited { spent } => {
                format!(" · {}", bhippi_core::orchestrator::usd(spent))
            }
            b => format!(" · {}", b.describe()),
        });
        let working = matches!(status, ChatStatus::Running | ChatStatus::Queued);
        let (status_text, dot) = match status {
            ChatStatus::Running | ChatStatus::Queued => ("Working…", rgba(0xf5b400ff)),
            ChatStatus::Waiting => ("Needs you", rgba(0xffcf70ff)),
            ChatStatus::Error => ("Error", rgba(0xf06060ff)),
            ChatStatus::Idle | ChatStatus::Done => ("Ready", rgba(0x57d68dff)),
        };

        let logo = chat.as_ref().and_then(|c| provider_logo(&c.agent_id)).map(|logo| {
            div()
                .size(px(18.))
                .rounded(px(5.))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .when_some(logo.tile, |d, c| d.bg(c))
                .child(img(logo.image.clone()).size(px(if logo.tile.is_some() {
                    12.
                } else {
                    18.
                })))
        });

        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(44.))
            .px_3()
            .border_b_1()
            .border_color(theme.border)
            .child(img(art::mark()).size(px(18.)))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).child("Orchestrator"))
            .child(div().text_size(px(12.)).text_color(theme.text_faint).child(format!(
                "{spawned} of {max} chats{}",
                budget_text.clone().unwrap_or_default()
            )))
            .when(reached, |header| {
                header.child(
                    div()
                        .id("orch-budget-reached")
                        .flex()
                        .items_center()
                        .gap_1()
                        .h(px(22.))
                        .px_2()
                        .rounded(px(6.))
                        .bg(rgba(0xf5b40026))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xf5b400ff))
                        .child(icon(Icon::AlertCircle).size(px(13.)).text_color(rgba(0xf5b400ff)))
                        .child("Budget reached"),
                )
            })
            .child(div().flex_1())
            .child(
                header_button("orch-new-run", Icon::Plus, "New run", &theme).on_click(
                    cx.listener(|this, _, window, cx| this.new_orchestrator_run(window, cx)),
                ),
            )
            .child(header_button("orch-collapse", Icon::ChevronDown, "", &theme).on_click(
                cx.listener(|this, _, _, cx| {
                    this.orchestrator.expanded = false;
                    cx.notify();
                }),
            ))
            .child(
                header_button("orch-close", Icon::Close, "", &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.close_orchestrator(cx))),
            );

        let panel = (self.orchestrator.expanded).then(|| {
            let body = match &self.orchestrator.view {
                Some(view) => div().flex_1().min_h_0().child(view.clone()).into_any_element(),
                None => div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.text_muted)
                    .child("The Orchestrator could not start.")
                    .into_any_element(),
            };
            div()
                .id("orchestrator-panel")
                .occlude()
                .flex()
                .flex_col()
                .w(px(PANEL_WIDTH))
                .h(px(height))
                .rounded(px(16.))
                .overflow_hidden()
                .bg(theme.bg)
                .border_1()
                .border_color(theme.window_border)
                .shadow_2xl()
                .text_color(theme.text)
                .child(header)
                .child(body)
        });

        let mic_on = self.orchestrator.listening;
        if mic_on {
            window.request_animation_frame();
        }
        // The composer's mic mirrors the pill's.
        if let Some(view) = &self.orchestrator.view {
            view.update(cx, |view, cx| view.set_mic(Some(mic_on), cx));
        }
        let mic_ready = self.voice.settings.input || self.voice.service.is_none();
        let listening_label =
            if self.orchestrator.transcribing { "Transcribing…" } else { "Listening…" };
        let pill = div()
            .id("orchestrator-pill")
            .occlude()
            .flex()
            .items_center()
            .gap_2()
            .h(px(40.))
            .pl_2()
            .pr_1()
            .rounded_full()
            .bg(rgba(0x16161af0))
            .border_1()
            .border_color(glass::edge())
            .shadow_lg()
            .text_size(px(13.))
            .text_color(glass::text())
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.orchestrator.expanded = !this.orchestrator.expanded;
                cx.notify();
            }))
            .child(
                div()
                    .size(px(26.))
                    .rounded_full()
                    .bg(rgba(0xffffff14))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img(art::mark()).size(px(16.))),
            )
            .when(!mic_on, |pill| {
                pill.child(
                    div().size(px(7.)).rounded_full().bg(dot).when(working, |d| d.opacity(0.85)),
                )
                .child(div().font_weight(FontWeight::MEDIUM).child(status_text))
                .child(div().text_color(glass::faint()).child("·"))
                .children(logo)
                .child(div().text_color(glass::muted()).child(agent_name))
                .when(reached, |pill| {
                    pill.child(div().text_color(glass::faint()).child("·")).child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0xf5b400ff))
                            .child("Budget reached"),
                    )
                })
            })
            .when(mic_on, |pill| {
                pill.child(div().w(px(2.)))
                    .child(self.render_waveform())
                    .child(div().w(px(4.)))
                    .child(div().text_color(glass::muted()).child(listening_label))
            })
            .child(div().w(px(6.)))
            .child(
                div()
                    .id("orch-mic")
                    .size(px(30.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if mic_on { rgba(0xf06060ff) } else { rgba(0xffffff14) })
                    .when(!mic_ready, |b| b.opacity(0.7))
                    .hover(|s| s.bg(rgba(0xffffff26)))
                    .child(
                        icon(if mic_on { Icon::Stop } else { Icon::Mic })
                            .size(px(15.))
                            .text_color(glass::text()),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.press_mic(cx);
                    })),
            );

        let notice = self.orchestrator.notice.clone().map(|text| {
            div()
                .px_3()
                .py_1()
                .rounded(px(8.))
                .bg(rgba(0x16161ae6))
                .border_1()
                .border_color(glass::edge())
                .text_size(px(12.))
                .text_color(glass::muted())
                .child(text)
        });
        let hint_text: SharedString = if mic_on {
            let engine = self.orchestrator.voice.name();
            format!("Pause to send · press the mic to send now · {engine} speech").into()
        } else if reached {
            "Budget reached: the run can't start or message chats · raise it in Settings › \
             Orchestrator or start a new run"
                .into()
        } else {
            "Double-tap Ctrl or Esc to close · work keeps running".into()
        };
        let hint = div().text_size(px(11.)).text_color(glass::faint()).child(hint_text);

        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(PILL_BOTTOM - (1. - shown) * 12.))
                .opacity(shown)
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .children(panel)
                .child(pill)
                .children(notice)
                .child(hint)
                .into_any_element(),
        )
    }
}

fn header_button(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    theme: &bhippi_ui::theme::Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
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
