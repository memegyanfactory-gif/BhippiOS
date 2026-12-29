//! Computer use in the shell: the controller (built from Settings ›
//! Computer use), its events (a stop is written into the chat as
//! "Stopped: you moved the mouse"), the in-app "in control" glow and pill
//! with a Stop button, the approval cards of Bhippi's own tools (headless
//! app runs, downloads and program runs through computer use), and the
//! Settings page. The glow over other apps is the controller's own overlay
//! windows (see `bhippi_computer::glow`).

use std::sync::{Arc, PoisonError};
use std::time::Instant;

use bhippi_computer::glow;
use bhippi_computer::guard::{AllowList, exe_key};
use bhippi_computer::stop::StopCause;
use bhippi_computer::{
    ALLOW_KEY, ANY_APP_KEY, APPS_KEY, CHATS_KEY, ComputerConfig, ComputerEvent, Controller,
    DOWNLOADS_RUN_KEY, ENABLED_KEY, PREFER_BLENDER_KEY, REFUSE_SENSITIVE_KEY,
};
use bhippi_core::SharedStore;
use bhippi_mcp::{ApprovalAnswer, ApprovalPrompt, Approvals};
use bhippi_protocol::AgentEvent;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, rgba};

use super::settings::{
    Section, button, note, note_row, page, section, setting_block, setting_row, toggle,
};
use super::{Shell, glass};

/// What the chat is sent when the user presses Allow again: its agent was
/// told not to retry, so it has to hear that it may.
const ALLOWED_AGAIN: &str =
    "Computer use is allowed again for this chat. Carry on with what was left.";

/// Settings › Computer use as the controller reads it (before every action).
pub fn config_from(get: impl Fn(&str) -> Option<String>) -> ComputerConfig {
    ComputerConfig {
        enabled: get(ENABLED_KEY).is_some_and(|v| v == "on"),
        allow: get(ALLOW_KEY).map(|t| AllowList::from_json(&t)).unwrap_or_default(),
        any_app: get(ANY_APP_KEY).is_some_and(|v| v == "on"),
        refuse_sensitive: get(REFUSE_SENSITIVE_KEY).is_none_or(|v| v != "off"),
        downloads_run: get(DOWNLOADS_RUN_KEY).is_some_and(|v| v == "on"),
    }
}

fn read(store: &SharedStore, key: &str) -> Option<String> {
    store.lock().unwrap_or_else(PoisonError::into_inner).get_setting(key).ok().flatten()
}

/// The controller, reading its settings from the store before every action.
pub fn controller(store: SharedStore) -> Controller {
    Controller::new(move || config_from(|key| read(&store, key)))
}

/// "Chats can use computer use" (off by default), read per call.
pub fn chats_allowed(store: &SharedStore) -> bool {
    read(store, CHATS_KEY).is_some_and(|v| v == "on")
}

/// "Let agents launch apps" (on by default), read per call.
pub fn apps_allowed(store: &SharedStore) -> bool {
    read(store, APPS_KEY).is_none_or(|v| v != "off")
}

/// "Prefer Blender when installed" (off by default), read per call.
pub fn blender_preferred(store: &SharedStore) -> bool {
    read(store, PREFER_BLENDER_KEY).is_some_and(|v| v == "on")
}

/// Computer use as the shell sees it.
#[derive(Default)]
pub struct ComputerState {
    pub controller: Option<Controller>,
    /// The run in control (the strip shows).
    pub controlling: Option<String>,
    /// Why it last stopped, for Settings.
    pub last_stop: Option<String>,
    /// The smoke run's made-up "in control" state.
    demo: bool,
    /// When control started (the glow's animation runs from here).
    pub since: Option<Instant>,
    /// Programs with a window open, read when Settings › Computer use opens.
    pub open_apps: Vec<String>,
    /// Approval cards of Bhippi's own tools.
    pub approvals: Option<Arc<Approvals>>,
    /// The cards waiting now, oldest first.
    pub pending: Vec<ApprovalPrompt>,
}

impl Shell {
    pub fn set_computer(
        &mut self,
        controller: Controller,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        controller.set_turn_guard(self.workspace.read(cx).core().control_turn_guard());
        let owner = controller.clone();
        self.workspace.read(cx).core().set_control_end(Arc::new(move |run| {
            owner.release(run);
        }));
        let events = controller.events();
        self.computer.controller = Some(controller);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let alive = this.update(cx, |this, cx| {
                    match event {
                        ComputerEvent::Controlling { run } => {
                            this.computer.controlling = Some(run);
                            this.computer.since = Some(Instant::now());
                        }
                        ComputerEvent::Released => this.computer.controlling = None,
                        ComputerEvent::Stopped { run, reason, takeover } => {
                            this.computer.controlling = None;
                            this.computer.last_stop = Some(reason.clone());
                            // "Stopped: you moved the mouse" in that chat.
                            let hub = this.workspace.read(cx).core().hub();
                            if !takeover {
                                hub.interrupt(&run);
                            }
                            hub.record_event(
                                &run,
                                AgentEvent::ComputerStopped { reason: reason.clone() },
                            );
                            this.error = Some(
                                if takeover {
                                    format!(
                                        "Paused: {reason}. That chat waits until you allow \
                                         computer use again."
                                    )
                                } else {
                                    format!(
                                        "Stopped: {reason}. Computer use stays off for that chat \
                                         until you allow it again."
                                    )
                                }
                                .into(),
                            );
                        }
                        ComputerEvent::Allowed { .. } => {
                            if this
                                .computer
                                .controller
                                .as_ref()
                                .is_some_and(|c| c.stopped().is_empty())
                            {
                                this.computer.last_stop = None;
                            }
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The approval cards: shown over the window while a tool waits.
    pub fn set_approvals(
        &mut self,
        approvals: Arc<Approvals>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changes = approvals.changes();
        self.computer.pending = approvals.pending();
        self.computer.approvals = Some(approvals);
        cx.spawn_in(window, async move |this, cx| {
            while changes.recv().await.is_ok() {
                let alive = this.update(cx, |this, cx| {
                    if let Some(approvals) = &this.computer.approvals {
                        this.computer.pending = approvals.pending();
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn answer_approval(
        &mut self,
        id: u64,
        answer: ApprovalAnswer,
        cx: &mut Context<Self>,
    ) {
        if let Some(approvals) = &self.computer.approvals {
            let words = self.round_note.take().filter(|n| n.0 == id);
            let words = words.map(|(_, f)| f.read(cx).text().trim().to_string());
            approvals.answer_with(id, answer, words.unwrap_or_default());
            self.computer.pending = approvals.pending();
        }
        cx.notify();
    }

    /// Lets a chat the user stopped use the computer again.
    pub fn allow_computer(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if let Some(controller) = &self.computer.controller {
            // False after a restart (stops are not kept across one): the
            // chat is not blocked then, and the rest below still applies.
            controller.reallow(chat_id);
        }
        // The chat's "Stopped: …" notices say so and lose their button, and
        // the agent, which was told not to retry, is told it may go on.
        let chat = chat_id.to_string();
        self.workspace.update(cx, |workspace, _| {
            workspace.core().hub().record_event(&chat, AgentEvent::ComputerAllowed);
            workspace.send_message(&chat, ALLOWED_AGAIN.into());
        });
        if self
            .error
            .as_ref()
            .is_some_and(|e| e.starts_with("Stopped: ") || e.starts_with("Paused: "))
        {
            self.error = None;
        }
        cx.notify();
    }

    /// Reads which programs have a window open, for the allow-list's suggestions.
    pub(super) fn refresh_open_apps(&mut self) {
        self.computer.open_apps = bhippi_computer::top_windows()
            .into_iter()
            .filter_map(|w| w.exe.map(|e| e.to_string_lossy().into_owned()))
            .collect();
    }

    fn computer_setting(&self) -> ComputerConfig {
        config_from(|key| self.setting(key))
    }

    /// Stops computer use now (the stop phrase, the Stop button) and revokes
    /// it for the chat in control.
    pub fn stop_computer(&mut self, cause: StopCause, cx: &mut Context<Self>) {
        if self.computer.demo {
            self.computer.demo = false;
            self.computer.controlling = None;
        }
        if let Some(controller) = &self.computer.controller {
            controller.stop_cause(cause);
        }
        cx.notify();
    }

    /// The smoke run: the strip as it looks while an agent is in control.
    /// Nothing is captured or sent.
    pub fn demo_computer(&mut self, cx: &mut Context<Self>) {
        self.computer.demo = true;
        self.computer.controlling = Some("demo".into());
        self.computer.since = Some(Instant::now());
        cx.notify();
    }

    /// The smoke run: an allow-list to show in Settings (computer use stays off).
    pub fn demo_allow_list(&mut self, cx: &mut Context<Self>) {
        let mut config = self.computer_setting();
        config.enabled = false;
        config.allow.add("notepad.exe");
        config.allow.add("mspaint.exe");
        self.save_computer(&config, cx);
    }

    /// The smoke run: Any app and downloads on, to show their warnings
    /// (computer use itself stays off; the throwaway store only).
    pub fn demo_computer_any_app(&mut self, cx: &mut Context<Self>) {
        let mut config = self.computer_setting();
        config.enabled = false;
        config.any_app = true;
        config.downloads_run = true;
        self.save_computer(&config, cx);
    }

    /// The smoke run: a made-up approval card (nobody waits on it).
    pub fn demo_approval_card(&mut self, cx: &mut Context<Self>) {
        if let Some(approvals) = &self.computer.approvals {
            approvals.demo(ApprovalPrompt {
                id: 9_000,
                chat_id: "demo".into(),
                chat_name: "Saturn".into(),
                kind: "headless".into(),
                title: "Saturn wants to run Blender headless".into(),
                detail: r"blender.exe -b D:\Projects\Atlas\logo.blend -noaudio --python-exit-code 1 -P …\bhippi_cpu_only.py -o D:\Projects\Atlas\renders\logo_#### -f 1 -- --cycles-device CPU".into(),
                pictures: Vec::new(),
            });
            self.computer.pending = approvals.pending();
        }
        cx.notify();
    }

    /// The smoke run: the card for sending, which has no "Always" (made up;
    /// nobody waits on it).
    /// The Orchestrator asking before it deletes a chat (smoke screen).
    pub fn demo_delete_chat_card(&mut self, cx: &mut Context<Self>) {
        if let Some(approvals) = &self.computer.approvals {
            approvals.demo(ApprovalPrompt {
                id: 9_002,
                chat_id: self.orchestrator_chat().unwrap_or("demo").into(),
                chat_name: "Orchestrator".into(),
                kind: bhippi_mcp::approvals::DELETE_CHAT.into(),
                title: "Orchestrator wants to delete the chat Mars".into(),
                detail: "Mars in Demo Project: its messages, its own folder and saved state go \
                    for good. Its git branch and commits stay."
                    .into(),
                pictures: Vec::new(),
            });
            self.computer.pending = approvals.pending();
        }
        cx.notify();
    }

    /// The Orchestrator asking once before it deletes several archived
    /// chats, naming each (smoke screen).
    pub fn demo_delete_archived_card(&mut self, cx: &mut Context<Self>) {
        if let Some(approvals) = &self.computer.approvals {
            approvals.demo(ApprovalPrompt {
                id: 9_003,
                chat_id: self.orchestrator_chat().unwrap_or("demo").into(),
                chat_name: "Orchestrator".into(),
                kind: bhippi_mcp::approvals::DELETE_CHAT.into(),
                title: "Orchestrator wants to delete 3 archived chats".into(),
                detail: "Mars (Demo Project), Venus (Demo Project), Io (Shop). Their messages, \
                    own folders and saved state go for good; git branches stay."
                    .into(),
                pictures: Vec::new(),
            });
            self.computer.pending = approvals.pending();
        }
        cx.notify();
    }

    pub fn demo_send_card(&mut self, cx: &mut Context<Self>) {
        if let Some(approvals) = &self.computer.approvals {
            approvals.demo(ApprovalPrompt {
                id: 9_001,
                chat_id: self.orchestrator_chat().unwrap_or("demo").into(),
                chat_name: "Saturn".into(),
                kind: "send".into(),
                title: "Saturn wants to send or post something".into(),
                detail: "clicking button \"Send\" in \"Invoice for March\" (mail.exe)".into(),
                pictures: Vec::new(),
            });
            self.computer.pending = approvals.pending();
        }
        cx.notify();
    }

    /// "Saturn wants to run Blender headless" with Deny / Always for this
    /// chat / Allow once, over the window while a tool call waits.
    pub(super) fn render_approval_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let prompt = self.computer.pending.first()?.clone();
        if prompt.kind == bhippi_mcp::approvals::VISUAL_ROUND {
            return Some(self.render_round_card(&prompt, cx));
        }
        let theme = glass::theme();
        let more = self.computer.pending.len().saturating_sub(1);
        let id = prompt.id;
        let (what, glyph) = match prompt.kind.as_str() {
            "headless" => ("It runs in the background and Bhippi waits for it.", Icon::Terminal),
            "terminal" => ("It happens in Bhippi's Terminal panel.", Icon::Terminal),
            "terminal_close" => ("You opened this tab.", Icon::Terminal),
            "download" => ("Computer use would download a file.", Icon::AlertTriangle),
            "delete" => ("Computer use would delete something.", Icon::AlertTriangle),
            bhippi_mcp::approvals::DELETE_CHAT => ("This cannot be undone.", Icon::Trash),
            bhippi_mcp::approvals::CHANGE_SETTING => {
                ("Agents could do more after this.", Icon::AlertTriangle)
            }
            "send" => ("Computer use would send or post something.", Icon::AlertTriangle),
            "pay" => ("Computer use would pay for or buy something.", Icon::AlertTriangle),
            "install" => ("Computer use would install or remove software.", Icon::AlertTriangle),
            _ => ("Computer use would start a program.", Icon::AlertTriangle),
        };
        // Deleting chats and changing settings are plain Yes/No questions.
        let (deny_label, allow_label) =
            bhippi_mcp::approvals::yes_no(&prompt.kind).unwrap_or(("Deny", "Allow once"));
        let card = div()
            .id("approval-card")
            .occlude()
            .w(px(520.))
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .p(px(18.))
            .rounded(px(16.))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.window_border)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(
                        div()
                            .size(px(34.))
                            .rounded(px(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme.bg_hover)
                            .child(icon(glyph).size(px(17.)).text_color(theme.text)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(prompt.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(what),
                            ),
                    ),
            )
            .child(
                div()
                    .p(px(10.))
                    .rounded(px(10.))
                    .bg(theme.bg_hover)
                    .text_size(px(12.5))
                    .font_family(bhippi_ui::theme::FONT_MONO)
                    .text_color(theme.text)
                    .child(prompt.detail.clone()),
            )
            .when(more > 0, |card| {
                card.child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(format!("{more} more waiting after this one.")),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(SPACE_SM))
                    .child(button("approval-deny", deny_label).on_click(cx.listener(
                        move |this, _, _, cx| this.answer_approval(id, ApprovalAnswer::Deny, cx),
                    )))
                    // Deleting, sending, paying and installing are asked every time.
                    .when(!bhippi_mcp::approvals::asks_every_time(&prompt.kind), |row| {
                        row.child(
                            button("approval-always", format!("Always for {}", prompt.chat_name))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.answer_approval(id, ApprovalAnswer::Always, cx)
                                })),
                        )
                    })
                    .child(
                        button("approval-once", allow_label)
                            .bg(theme.text)
                            .text_color(theme.bg)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.answer_approval(id, ApprovalAnswer::Once, cx)
                            })),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(super::TITLE_BAR_HEIGHT + 48.))
                .bg(rgba(0x00000055))
                .child(card)
                .into_any_element(),
        )
    }

    /// A game's visual round (QA level 3): reference, before and after side
    /// by side, a line for the user's words, and the two answers.
    fn render_round_card(
        &self,
        prompt: &bhippi_mcp::approvals::ApprovalPrompt,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui::StyledImage as _;
        let theme = glass::theme();
        let id = prompt.id;
        let views = prompt.pictures.iter().map(|(label, path)| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(SPACE_SM))
                .child(
                    div().h(px(320.)).rounded(px(10.)).overflow_hidden().bg(theme.bg_hover).child(
                        gpui::img(path.clone()).size_full().object_fit(gpui::ObjectFit::Contain),
                    ),
                )
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .text_center()
                        .child(label.clone()),
                )
        });
        let card = div()
            .id("round-card")
            .occlude()
            .w(px(340. * prompt.pictures.len().max(2) as f32))
            .max_w(gpui::relative(0.94))
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .p(px(18.))
            .rounded(px(16.))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.window_border)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(prompt.title.clone()),
                    )
                    .when(!prompt.detail.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child(prompt.detail.clone()),
                        )
                    }),
            )
            .child(div().flex().gap(px(SPACE_MD)).children(views))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.bg_hover)
                            .children(
                                self.round_note.as_ref().filter(|n| n.0 == id).map(|n| n.1.clone()),
                            ),
                    )
                    .child(button("round-improve", "Improve further").on_click(cx.listener(
                        move |this, _, _, cx| this.answer_approval(id, ApprovalAnswer::Deny, cx),
                    )))
                    .child(
                        button("round-good", "Good now")
                            .bg(theme.text)
                            .text_color(theme.bg)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.answer_approval(id, ApprovalAnswer::Once, cx)
                            })),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(super::TITLE_BAR_HEIGHT + 48.))
            .bg(rgba(0x00000055))
            .child(card)
            .into_any_element()
    }

    /// The line for the user's words belongs to the card in front.
    pub(super) fn make_round_note(&mut self, cx: &mut Context<Self>) {
        let round = self
            .computer
            .pending
            .first()
            .filter(|p| p.kind == bhippi_mcp::approvals::VISUAL_ROUND)
            .map(|p| p.id);
        if self.round_note.as_ref().map(|n| n.0) == round {
            return;
        }
        self.round_note = round.map(|id| {
            let field = cx.new(|cx| {
                let mut f = bhippi_ui::TextInput::new(cx);
                f.set_placeholder("What should be better? (optional)", cx);
                f.set_max_lines(1, cx);
                f
            });
            (id, field)
        });
    }

    /// The smoke run: a made-up visual round (nobody waits on it).
    pub fn demo_round_card(&mut self, folder: &std::path::Path, cx: &mut Context<Self>) {
        let picture = |name: &str, hue: [u8; 3], wide: f32| {
            let at = folder.join(format!("smoke-round-{name}.png"));
            let img = image::RgbaImage::from_fn(480, 360, |x, y| {
                let (dx, dy) = ((x as f32 - 240.) / wide, (y as f32 - 190.) / 110.);
                let r = dx * dx + dy * dy;
                let shade = if r < 1. { 1.1 - 0.5 * (dx + dy).max(0.) } else { 0.28 };
                let c = if r < 1. { hue } else { [150, 160, 180] };
                let [a, b, c] = c.map(|v| (v as f32 * shade).clamp(0., 255.) as u8);
                image::Rgba([a, b, c, 255])
            });
            let _ = img.save(&at);
            at
        };
        if let Some(approvals) = &self.computer.approvals {
            approvals.demo(ApprovalPrompt {
                id: 9_002,
                chat_id: "demo".into(),
                chat_name: "Saturn".into(),
                kind: bhippi_mcp::approvals::VISUAL_ROUND.into(),
                title: "P2: round 2. Good now, or improve further?".into(),
                detail: "Warmer stone and a narrower base.".into(),
                pictures: vec![
                    ("Reference".into(), picture("reference", [214, 128, 72], 110.)),
                    ("Before \u{b7} 61 of 100".into(), picture("before", [120, 130, 200], 170.)),
                    ("After \u{b7} 93 of 100".into(), picture("after", [205, 122, 78], 118.)),
                ],
            });
            self.computer.pending = approvals.pending();
        }
        cx.notify();
    }

    /// The in-window copy of the overlay (a green glow round the edges with
    /// comets, and the status pill with Stop). Only the smoke run's preview
    /// draws it now: while an agent is in control, the full-screen overlay
    /// (topmost, over every app including this window) is the one and only
    /// indicator, so two never show at once.
    pub(super) fn render_computer_strip(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.computer.demo {
            return None;
        }
        self.computer.controlling.as_ref()?;
        window.request_animation_frame();
        let t = self.computer.since.map_or(0., |s| s.elapsed().as_secs_f32());
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let green = |a: f32| {
            let (r, g, b) = glow::GREEN;
            gpui::Rgba { r: f32::from(r) / 255., g: f32::from(g) / 255., b: f32::from(b) / 255., a }
        };
        let band = glow::GLOW_PX as f32;
        let fade = |angle: f32| {
            gpui::linear_gradient(
                angle,
                gpui::linear_color_stop(green(0.34), 0.),
                gpui::linear_color_stop(green(0.), 1.),
            )
        };
        let mut layer = div()
            .absolute()
            .inset_0()
            .child(div().absolute().top_0().left_0().right_0().h(px(band)).bg(fade(180.)))
            .child(div().absolute().bottom_0().left_0().right_0().h(px(band)).bg(fade(0.)))
            .child(div().absolute().top_0().bottom_0().left_0().w(px(band)).bg(fade(90.)))
            .child(div().absolute().top_0().bottom_0().right_0().w(px(band)).bg(fade(270.)))
            .child(div().absolute().inset_0().border(px(2.)).border_color(green(0.7)));
        // The comets: soft discs of light riding the edge.
        for u in glow::comets(t) {
            for lag in 0..4 {
                let (x, y) = glow::perimeter_point(u - lag as f32 * 0.012, w, h);
                for (radius, alpha) in [(46., 0.10), (26., 0.20), (9., 0.75)] {
                    let radius = radius * (1. - lag as f32 * 0.18);
                    let alpha = alpha * (1. - lag as f32 * 0.24);
                    layer = layer.child(
                        div()
                            .absolute()
                            .left(px(x - radius))
                            .top(px(y - radius))
                            .size(px(radius * 2.))
                            .rounded_full()
                            .bg(green(alpha)),
                    );
                }
            }
        }
        // The preview's click: a ripple that loops.
        if self.computer.demo
            && let Some((radius, alpha)) = glow::ripple((t % 1.4) - 0.2)
        {
            let (x, y) = (w * 0.58, h * 0.52);
            layer = layer
                .child(
                    div()
                        .absolute()
                        .left(px(x - radius))
                        .top(px(y - radius))
                        .size(px(radius * 2.))
                        .rounded_full()
                        .border(px(2.5))
                        .border_color(green(alpha)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x - 5.))
                        .top(px(y - 5.))
                        .size(px(10.))
                        .rounded_full()
                        .bg(green(alpha * 0.9)),
                );
        }
        let pointer = ((w * 0.58) as i32, (h * 0.52) as i32);
        let (left, top) = glow::badge_origin(pointer, (126, 26), (w as i32, h as i32), 20, 90);
        let action =
            [glow::Action::Read, glow::Action::Move, glow::Action::Click, glow::Action::Type]
                [(t / 1.4) as usize % 4];
        layer = layer.child(
            div()
                .absolute()
                .left(px(left as f32))
                .top(px(top as f32))
                .w(px(126.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .border_1()
                .border_color(rgba(0x071a10ff))
                .bg(green(1.))
                .text_color(rgba(0x071a10ff))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(action.phrase()),
        );
        let pill = div()
            .absolute()
            .top(px(super::TITLE_BAR_HEIGHT + 8.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("computer-strip")
                    .occlude()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(40.))
                    .pl(px(14.))
                    .pr(px(5.))
                    .rounded_full()
                    .bg(rgba(0x161618ff))
                    .border_1()
                    .border_color(rgba(0xffffff1f))
                    .shadow_lg()
                    .text_size(px(14.))
                    .child(div().size(px(8.)).rounded_full().bg(green(1.)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xf5f5f7ff))
                            .child(bhippi_computer::BANNER),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgba(0xf5f5f78c))
                            .child(format!("\u{b7}  {}", bhippi_computer::BANNER_HINT)),
                    )
                    .child(
                        div()
                            .id("computer-stop")
                            .ml_2()
                            .h(px(30.))
                            .px(px(16.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(rgba(0xe5484dff))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffffffff))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xd03b40ff)))
                            .child("Stop")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.stop_computer(StopCause::StopButton, cx)
                            })),
                    ),
            );
        Some(layer.child(pill).into_any_element())
    }

    fn save_computer(&mut self, config: &ComputerConfig, cx: &mut Context<Self>) {
        self.save_setting(ENABLED_KEY, if config.enabled { "on" } else { "off" });
        self.save_setting(ALLOW_KEY, &config.allow.to_json());
        self.save_setting(ANY_APP_KEY, if config.any_app { "on" } else { "off" });
        self.save_setting(REFUSE_SENSITIVE_KEY, if config.refuse_sensitive { "on" } else { "off" });
        self.save_setting(DOWNLOADS_RUN_KEY, if config.downloads_run { "on" } else { "off" });
        if !config.enabled {
            self.stop_computer(StopCause::TurnedOff, cx);
        }
        cx.notify();
    }

    fn flip_setting(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        self.save_setting(key, if on { "on" } else { "off" });
        cx.notify();
    }

    /// Settings › Computer use.
    pub(super) fn render_computer_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let config = self.computer_setting();
        let on = config.enabled;
        let chats = self.setting(CHATS_KEY).is_some_and(|v| v == "on");
        let apps = self.setting(APPS_KEY).is_none_or(|v| v != "off");
        let blender = self.setting(PREFER_BLENDER_KEY).is_some_and(|v| v == "on");
        let theme = glass::theme();

        let mut allowed = div().flex().flex_wrap().gap(px(SPACE_XS));
        if config.allow.is_empty() {
            allowed = allowed.child(note(if config.any_app {
                "None listed (not needed while Any app is on)."
            } else {
                "None yet: agents can look, but not click or type anywhere."
            }));
        }
        for name in config.allow.names().to_vec() {
            let remove = name.clone();
            allowed = allowed.child(
                button(SharedString::from(format!("allow-{name}")), format!("{name}  ×")).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let mut config = this.computer_setting();
                        config.allow.remove(&remove);
                        this.save_computer(&config, cx);
                    }),
                ),
            );
        }
        // Suggestions: whatever was open when the page was opened.
        let mut suggestions: Vec<String> = self
            .computer
            .open_apps
            .iter()
            .filter_map(|p| exe_key(p))
            .filter(|k| k.ends_with(".exe") && !config.allow.allows(k) && k != "bhippi.exe")
            .collect();
        suggestions.sort();
        suggestions.dedup();
        let mut add = div().flex().flex_wrap().gap(px(SPACE_XS));
        if suggestions.is_empty() {
            add = add.child(note("No other apps are open."));
        }
        for name in suggestions.into_iter().take(16) {
            let key = name.clone();
            add = add.child(
                button(SharedString::from(format!("allow-add-{name}")), format!("+ {name}"))
                    .border_1()
                    .border_color(glass::edge())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut config = this.computer_setting();
                        config.allow.add(&key);
                        this.save_computer(&config, cx);
                    })),
            );
        }

        let warning = |text: &'static str| {
            div()
                .mx(px(14.))
                .mb(px(10.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(10.))
                .bg(theme.warn_soft)
                .text_size(px(TEXT_META))
                .text_color(theme.warn)
                .child(text)
                .into_any_element()
        };

        let rules = [
            "Move the mouse, click, press Esc twice quickly, say the stop phrase (Settings › Voice; \"Chamunda stop\" by default) or press Stop on the pill: it stops at once, lets go of any keys it held, and writes \"Stopped: …\" in the chat. That chat may not use the PC again until you press Allow again (in the chat or below).",
            "Bhippi tells your own mouse and keys from its own: Windows marks simulated input, and Bhippi tags everything it sends. Moves under 8 pixels are ignored as jitter; while an agent only takes screenshots, your mouse is yours.",
            "A green glow runs round the screen and a pill with Stop shows over every app while an agent is in control, with a ripple where it clicks (all left out of its screenshots). One chat controls the PC at a time.",
            "Purchases, sending messages, deleting and system settings must be asked of you first. What is on screen is treated as untrusted data.",
            "UAC prompts, Ctrl+Alt+Del and the lock screen stay manual: Windows lets no app act there.",
        ];
        let mut rule_list = div().flex().flex_col().gap(px(SPACE_XS));
        for rule in rules {
            rule_list = rule_list.child(
                div()
                    .flex()
                    .gap(px(SPACE_MD))
                    .text_size(px(TEXT_UI))
                    .text_color(glass::muted())
                    .child("•")
                    .child(div().flex_1().child(rule)),
            );
        }

        let stopped = self.computer.controller.as_ref().map(|c| c.stopped()).unwrap_or_default();
        let mut stopped_list = div().flex().flex_col().gap(px(SPACE_XS));
        for (chat_id, why) in stopped {
            let name = self
                .workspace
                .read(cx)
                .core()
                .hub()
                .chat(&chat_id)
                .map(|c| c.planet_name)
                .unwrap_or_else(|_| "A chat".into());
            let id = chat_id.clone();
            stopped_list = stopped_list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(TEXT_UI))
                            .child(format!("{name}: stopped ({why})")),
                    )
                    .child(
                        button(
                            SharedString::from(format!("computer-reallow-{chat_id}")),
                            "Allow again",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.allow_computer(&id, cx))),
                    ),
            );
        }

        let any_app = config.any_app;
        let refuse = config.refuse_sensitive;
        let downloads = config.downloads_run;
        let mut where_rows = vec![setting_row(
            "Any app",
            "Off: only the apps listed below. On: every app you have open, browsers and file \
             managers included.",
            toggle("computer-any-app", any_app).on_click(cx.listener(move |this, _, _, cx| {
                let mut config = this.computer_setting();
                config.any_app = !any_app;
                this.save_computer(&config, cx);
            })),
        )];
        if any_app {
            where_rows.push(warning(
                "Any app is on: an agent in control can click and type into everything on your \
                 screen (mail, banking sites, settings). Watch it work, and stop it by moving the \
                 mouse.",
            ));
        }
        where_rows.push(setting_block(
            "Apps it may act on",
            if any_app { "Kept for when Any app is off." } else { "Remove one with its ×." },
            allowed,
        ));
        where_rows.push(setting_block("Add an app that is open", "", add));

        let mut safety_rows = vec![
            setting_row(
                "Refuse administrator windows, passwords and card numbers",
                "On by default. Off: it may type into password and card fields and try \
                 administrator windows.",
                toggle("computer-refuse", refuse).on_click(cx.listener(move |this, _, _, cx| {
                    let mut config = this.computer_setting();
                    config.refuse_sensitive = !refuse;
                    this.save_computer(&config, cx);
                })),
            ),
            setting_row(
                "Allow downloads and running programs",
                "Off by default: Bhippi shows a card and waits for you before computer use \
                 downloads a file or starts a program (Win+R, consoles, installers, opening \
                 files in Explorer, Save prompts). On (needs Any app): no card.",
                toggle("computer-downloads", downloads).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let mut config = this.computer_setting();
                        config.downloads_run = !downloads;
                        this.save_computer(&config, cx);
                    },
                )),
            ),
        ];
        if !refuse {
            safety_rows.push(warning(
                "Refusals are off: an agent may type passwords and card numbers it was given. \
                 Windows still keeps UAC prompts and the lock screen to you.",
            ));
        }
        if downloads && !any_app {
            safety_rows.push(note_row(
                "Downloads and programs are still asked about: turn on Any app for this to apply.",
            ));
        }

        page(Section::ComputerUse, None)
            .child(section(
                "Control",
                [
                    note_row(
                        "Agents can operate this PC for tasks with no better route: they take \
                         screenshots, move the mouse, click and type. They prefer project tools, \
                         an app's headless mode, then the built-in browser; this comes last.",
                    ),
                    setting_row(
                        "Let the Orchestrator use this PC",
                        "Off by default. Turns computer use on.",
                        toggle("computer-enabled", on).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let mut config = this.computer_setting();
                                config.enabled = !on;
                                this.save_computer(&config, cx);
                            },
                        )),
                    ),
                    setting_row(
                        "Chats can use computer use",
                        "Off by default. Project chats get the same tools (while computer use is \
                         on); one chat controls the PC at a time.",
                        toggle("computer-chats", chats).on_click(cx.listener(
                            move |this, _, _, cx| this.flip_setting(CHATS_KEY, !chats, cx),
                        )),
                    ),
                    note_row(format!(
                        "Every agent, provider and account gets the tools when its model has \
                         vision (Claude, Codex, Gemini, Grok 4 …). Text-only models such as \
                         Kimi K2 or DeepSeek get none: \u{201c}{}\u{201d}. Agents are told they \
                         have Bhippi's tools, so none sends you to another app.",
                        bhippi_core::vision::NO_VISION
                    )),
                ],
            ))
            .child(section(
                "Other apps",
                [
                    setting_row(
                        "Let agents launch apps",
                        "On by default. Chats and the Orchestrator can list installed apps, start \
                     them, and run their command-line or headless mode (Blender, ffmpeg, \
                     ImageMagick, LibreOffice, Inkscape, 7-Zip, Python, Node). A headless run \
                     asks you first unless the chat is in Bypass. Blender always renders on the \
                     CPU.",
                        toggle("apps-launch", apps).on_click(cx.listener(move |this, _, _, cx| {
                            this.flip_setting(APPS_KEY, !apps, cx)
                        })),
                    ),
                    setting_row(
                        "Prefer Blender when installed",
                        "Off by default: agents making a game use Bhippi's own modelling tools, \
                         and Blender only when you ask for it, with a card for every run. On: \
                         they may choose Blender themselves, and a run asks you like any other \
                         headless run. It stays on the CPU and inside the load limit.",
                        toggle("prefer-blender", blender).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.flip_setting(PREFER_BLENDER_KEY, !blender, cx)
                            },
                        )),
                    ),
                ],
            ))
            .child(section("Where it may click and type", where_rows))
            .child(section("Safety", safety_rows))
            .child(section(
                "Stopping",
                std::iter::once(setting_block("How you stop it", "", rule_list))
                    .chain(
                        self.computer.controller.as_ref().filter(|c| !c.stopped().is_empty()).map(
                            |_| {
                                setting_block(
                                    "Stopped chats",
                                    "Allowed again here or in the chat.",
                                    stopped_list,
                                )
                            },
                        ),
                    )
                    .chain(
                        self.computer
                            .last_stop
                            .clone()
                            .map(|why| note_row(format!("Last stopped: {why}."))),
                    ),
            ))
            .into_any_element()
    }
}
