//! Settings pages and parts: Rules (per-project allow rules), Shortcuts
//! (rebindable keys), GitHub sign-in (Git), Secrets (every key and token in
//! one place), and the masked secret field with its eye button.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bhippi_core::{KeyringSecrets, SecretStore, allow_rules};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    CARD_PAD, CONTROL_H, RADIUS_SM, RADIUS_XS, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_XS, TEXT_META,
    TEXT_UI,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, Keystroke, SharedString, Window, div,
    prelude::*, px,
};

use super::settings::{
    Section, button, icon_button, input_box, note, note_row, page, plain_section, row_matches,
    section, setting_row,
};
use super::{Shell, glass};
use crate::shortcuts::{self, KeyCombo, REBINDABLE, Scope};

/// Settings › Git › GitHub (and Secrets › GitHub token) while shown.
#[derive(Default)]
pub struct GitHubUi {
    /// Whether a token is saved; `None` until the page first shows.
    pub token_saved: Option<bool>,
    /// The signed-in account's login, when known.
    pub login: Option<String>,
    /// A device flow waiting for the user on GitHub: the code and the page.
    pub flow: Option<(String, String)>,
    /// Stops the device flow's polling.
    pub cancel: Option<Arc<AtomicBool>>,
    pub busy: bool,
    /// The outcome of the last action.
    pub message: Option<Result<String, String>>,
    pub pat_input: Option<Entity<TextInput>>,
    pub pat_revealed: bool,
    pub client_input: Option<Entity<TextInput>>,
}

/// What the device flow's thread reports.
enum FlowEvent {
    Code { user_code: String, uri: String },
    Done { token: String, login: Option<String> },
    Failed(String),
}

/// A masked text field with an eye button that shows or hides what was typed.
pub(super) fn secret_field(
    input: Entity<TextInput>,
    width: f32,
    revealed: bool,
    id: &'static str,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let theme = glass::theme();
    let hover = theme.bg_active;
    div()
        .w(px(width))
        .h(px(CONTROL_H))
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .pl(px(SPACE_MD))
        .pr(px(SPACE_2XS + 1.))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_sidebar)
        .border_1()
        .border_color(theme.border)
        .child(div().flex_1().min_w_0().child(input))
        .child(
            bhippi_ui::focus::tab_stop(div().id(id), theme.focus_ring)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(px(RADIUS_XS))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(
                    icon(if revealed { Icon::EyeOff } else { Icon::Eye })
                        .size(px(14.))
                        .text_color(theme.text_muted),
                )
                .on_click(on_toggle),
        )
}

fn one_line_input(
    placeholder: &'static str,
    masked: bool,
    cx: &mut Context<Shell>,
) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(cx);
        input.set_placeholder(placeholder, cx);
        input.set_max_lines(1, cx);
        input.set_masked(masked, cx);
        input
    })
}

fn message_line(message: &Result<String, String>) -> AnyElement {
    let (text, color) = match message {
        Ok(text) => (text.clone(), glass::success()),
        Err(text) => (text.clone(), glass::danger()),
    };
    div()
        .px(px(CARD_PAD))
        .py(px(SPACE_LG))
        .text_size(px(TEXT_META))
        .text_color(color)
        .child(text)
        .into_any_element()
}

// ---- Rules ----------------------------------------------------------------

impl Shell {
    /// Settings › Rules: per project, tools and commands its chats may use
    /// without asking.
    pub(super) fn render_allow_rules(&self, cx: &mut Context<Self>) -> AnyElement {
        let projects: Vec<_> = self.workspace.read(cx).projects().to_vec();
        let mut page = page(Section::Rules, None).child(plain_section([note_row(
            "Allow rules are written like Claude Code's: Bash(npm test) (exactly that command), \
             Bash(cargo test:*) (it and anything after it), Edit(src/**) (files under src), \
             Read, WebFetch(domain:docs.rs), mcp__github. Claude gets them as --allowedTools; \
             for other agents Bhippi answers matching requests itself and the approval card says \
             which rule did. Chained commands (&&, ;, |) only pass an exact rule.",
        )]));
        if projects.is_empty() {
            return page
                .child(section("Allow rules", [note_row("Add a project first.")]))
                .into_any_element();
        }
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved: Vec<Vec<String>> =
            projects.iter().map(|p| allow_rules::load(&store, &p.id)).collect();
        drop(store);
        let theme = glass::theme();
        let mono = bhippi_ui::theme::mono_family(cx);
        for (project, rules) in projects.iter().zip(saved) {
            let project_id = project.id.clone();
            let mut chips = div().flex().flex_wrap().gap(px(SPACE_XS));
            if rules.is_empty() {
                chips = chips.child(note("No rules: every agent asks."));
            }
            for (ix, rule) in rules.iter().enumerate() {
                let (pid, gone) = (project_id.clone(), rule.clone());
                let hover = theme.bg_active;
                let lit = row_matches(rule, "");
                chips = chips.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .h(px(24.))
                        .pl(px(SPACE_MD))
                        .pr(px(SPACE_2XS))
                        .rounded(px(RADIUS_SM))
                        .bg(if lit { glass::tint(theme.accent, 0.15) } else { theme.bg_hover })
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_META))
                        .font_family(mono.clone())
                        .child(rule.clone())
                        .child(
                            div()
                                .id(SharedString::from(format!("rule-remove-{project_id}-{ix}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded(px(RADIUS_XS))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .child(icon(Icon::Close).size(px(11.)).text_color(theme.text_muted))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_allow_rule(&pid, &gone, cx)
                                })),
                        ),
                );
            }
            let editing = self
                .settings
                .rule_input
                .as_ref()
                .filter(|(pid, _)| *pid == project_id)
                .map(|(_, input)| input.clone());
            let add = match editing {
                Some(input) => div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(input_box(input, 320.))
                    .child(
                        button(SharedString::from(format!("rule-add-save-{project_id}")), "Add")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.submit_allow_rule(cx)),
                            ),
                    )
                    .child(
                        button(
                            SharedString::from(format!("rule-add-cancel-{project_id}")),
                            "Cancel",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.rule_input = None;
                            this.settings.rule_error = None;
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
                None => {
                    let pid = project_id.clone();
                    icon_button(
                        SharedString::from(format!("rule-add-{project_id}")),
                        Icon::Plus,
                        "Add rule…",
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_rule_input(&pid, window, cx)
                    }))
                    .into_any_element()
                }
            };
            let error = self
                .settings
                .rule_error
                .as_ref()
                .filter(|(pid, _)| *pid == project_id)
                .map(|(_, e)| e.clone());
            let body = div()
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .px(px(CARD_PAD))
                .py(px(SPACE_LG))
                .child(
                    div()
                        .truncate()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(project.path.clone()),
                )
                .child(chips)
                .child(div().flex().child(add))
                .children(
                    error.map(|e| div().text_size(px(TEXT_META)).text_color(theme.danger).child(e)),
                )
                .into_any_element();
            page = page.child(section(project.name.clone(), [body]));
        }
        page.into_any_element()
    }

    fn open_rule_input(&mut self, project_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = one_line_input("e.g. Bash(npm test) or Edit(src/**), then Enter", false, cx);
        cx.subscribe(&input, |this, _, event, cx| {
            if let TextInputEvent::Submit(_) = event {
                this.submit_allow_rule(cx);
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.settings.rule_input = Some((project_id.to_string(), input));
        self.settings.rule_error = None;
        cx.notify();
    }

    fn submit_allow_rule(&mut self, cx: &mut Context<Self>) {
        let Some((project_id, input)) = self.settings.rule_input.clone() else { return };
        let text = input.read(cx).text().to_string();
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let rules = allow_rules::load(&store, &project_id);
        let result = allow_rules::add(&rules, &text)
            .map_err(|e| e.to_string())
            .and_then(|rules| allow_rules::save(&store, &project_id, &rules));
        drop(store);
        match result {
            Ok(()) => {
                self.settings.rule_input = None;
                self.settings.rule_error = None;
            }
            Err(err) => self.settings.rule_error = Some((project_id, err)),
        }
        cx.notify();
    }

    fn remove_allow_rule(&mut self, project_id: &str, rule: &str, cx: &mut Context<Self>) {
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut rules = allow_rules::load(&store, project_id);
        rules.retain(|r| r != rule);
        if let Err(err) = allow_rules::save(&store, project_id, &rules) {
            drop(store);
            self.error = Some(format!("Could not save: {err}").into());
        }
        cx.notify();
    }
}

// ---- Shortcuts ------------------------------------------------------------

/// Rebuilds the key bindings once the current key or click is handled
/// (the keymap may be in use while it is being dispatched).
fn apply_later(cx: &mut Context<Shell>, overrides: shortcuts::Overrides) {
    cx.defer(move |cx| shortcuts::apply(cx, &overrides));
}

impl Shell {
    /// Settings › Shortcuts is waiting for new keys.
    pub(super) fn recording_shortcut(&self) -> bool {
        self.settings_open && self.settings.recording.is_some()
    }

    /// A key pressed while recording. True when it was used (always, while
    /// recording: keys never reach the app then).
    pub(super) fn record_keystroke(
        &mut self,
        keystroke: &Keystroke,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.settings.recording else { return false };
        let combo = KeyCombo::from_keystroke(keystroke);
        let plain = !keystroke.modifiers.modified();
        if combo.key == "escape" && plain {
            self.settings.recording = None;
            self.settings.shortcut_notice = None;
            cx.notify();
            return true;
        }
        let mut overrides = shortcuts::load(&self.store);
        match shortcuts::check(&overrides, id, &combo) {
            Err(shortcuts::Refusal::Incomplete) => {}
            Err(refusal) => self.settings.shortcut_notice = Some(refusal.message(&combo)),
            Ok(()) => {
                shortcuts::set(&mut overrides, id, &combo);
                match shortcuts::save(&self.store, &overrides) {
                    Ok(()) => {
                        apply_later(cx, overrides.clone());
                        let what = shortcuts::rebindable(id).map(|r| r.what).unwrap_or_default();
                        self.settings.shortcut_notice =
                            Some(format!("{what}: now {}.", combo.display()));
                    }
                    Err(err) => {
                        self.settings.shortcut_notice = Some(format!("Could not save: {err}"))
                    }
                }
                self.settings.recording = None;
            }
        }
        cx.notify();
        true
    }

    fn reset_shortcut(&mut self, id: Option<&'static str>, cx: &mut Context<Self>) {
        let mut overrides = shortcuts::load(&self.store);
        match id {
            Some(id) => {
                overrides.remove(id);
            }
            None => overrides.clear(),
        }
        // A default that another shortcut took meanwhile stays free only if
        // nothing else uses it; tell the user when it does not.
        let clash = id.and_then(|id| {
            let combo = KeyCombo::parse(&shortcuts::effective(&overrides, id))?;
            shortcuts::check(&overrides, id, &combo).err().map(|r| r.message(&combo))
        });
        match shortcuts::save(&self.store, &overrides) {
            Ok(()) => {
                apply_later(cx, overrides.clone());
                self.settings.shortcut_notice = Some(match clash {
                    Some(why) => format!("Reset, but {why}"),
                    None if id.is_none() => "Every shortcut is back to its default.".into(),
                    None => "Back to its default.".into(),
                });
            }
            Err(err) => self.settings.shortcut_notice = Some(format!("Could not save: {err}")),
        }
        self.settings.recording = None;
        cx.notify();
    }

    pub(super) fn render_keyboard_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let overrides = shortcuts::load(&self.store);
        let theme = glass::theme();
        let changed = overrides.len();
        let mut page = page(Section::Shortcuts, None);
        if let Some(text) = &self.settings.shortcut_notice {
            page = page.child(super::settings::notice_strip(text.clone()));
        }
        page = page.child(plain_section([
            note_row(
                "Click a shortcut and press the new keys (Esc cancels). Keys another shortcut \
                 uses in the same place are refused. Changes apply at once. Greyed shortcuts are \
                 fixed; Ctrl, Ctrl is set in Settings › Orchestrator.",
            ),
            setting_row(
                "Changed shortcuts",
                match changed {
                    0 => "Every shortcut uses its default keys.".to_string(),
                    1 => "1 shortcut uses keys you chose.".to_string(),
                    n => format!("{n} shortcuts use keys you chose."),
                },
                div().when(changed > 0, |d| {
                    d.child(
                        button("shortcuts-reset-all", "Reset all to defaults")
                            .on_click(cx.listener(|this, _, _, cx| this.reset_shortcut(None, cx))),
                    )
                }),
            ),
        ]));
        let keycap = |text: String, live: bool| {
            div()
                .flex_none()
                .px(px(SPACE_MD))
                .py(px(SPACE_2XS))
                .rounded(px(RADIUS_SM))
                .bg(if live { glass::tint(theme.accent, 0.25) } else { theme.bg_hover })
                .border_1()
                .border_color(if live { theme.accent } else { theme.border })
                .text_size(px(TEXT_META))
                .child(text)
        };
        for scope in Scope::ALL {
            let mut rows: Vec<AnyElement> = Vec::new();
            for r in REBINDABLE.iter().filter(|r| r.scope == scope) {
                let keys = shortcuts::display(&shortcuts::effective(&overrides, r.id));
                let recording = self.settings.recording == Some(r.id);
                let changed = overrides.contains_key(r.id);
                let lit = row_matches(&keys, r.what);
                let id = r.id;
                let muted = theme.text_muted;
                let text = theme.text;
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_MD))
                        .px(px(CARD_PAD))
                        .py(px(SPACE_LG))
                        .when(lit, |r| r.bg(glass::tint(theme.accent, 0.08)))
                        .child(div().flex_1().text_size(px(TEXT_UI)).child(r.what))
                        .when(changed && !recording, |row| {
                            row.child(
                                div()
                                    .id(SharedString::from(format!("shortcut-reset-{id}")))
                                    .text_size(px(TEXT_META))
                                    .text_color(muted)
                                    .cursor_pointer()
                                    .hover(move |s| s.text_color(text))
                                    .child(format!("Reset to {}", shortcuts::display(r.default)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.reset_shortcut(Some(id), cx)
                                    })),
                            )
                        })
                        .child(
                            bhippi_ui::focus::tab_stop(
                                div().id(SharedString::from(format!("shortcut-{id}"))),
                                theme.focus_ring,
                            )
                            .cursor_pointer()
                            .child(keycap(
                                if recording { "Press keys…".into() } else { keys },
                                recording,
                            ))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.settings.recording = if this.settings.recording == Some(id)
                                    {
                                        None
                                    } else {
                                        Some(id)
                                    };
                                    this.settings.shortcut_notice = None;
                                    cx.notify();
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }
            for (keys, what, _, _) in shortcuts::FIXED.iter().filter(|(_, _, s, _)| *s == scope) {
                let lit = row_matches(keys, what);
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_MD))
                        .px(px(CARD_PAD))
                        .py(px(SPACE_LG))
                        .when(lit, |r| r.bg(glass::tint(theme.accent, 0.08)))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(TEXT_UI))
                                .text_color(theme.text_muted)
                                .child(*what),
                        )
                        .child(keycap((*keys).to_string(), false).text_color(theme.text_muted))
                        .into_any_element(),
                );
            }
            if !rows.is_empty() {
                page = page.child(section(scope.label(), rows));
            }
        }
        page.into_any_element()
    }

    /// The smoke run's Settings › Shortcuts waiting for keys for the palette.
    pub fn demo_recording_shortcut(&mut self) {
        self.settings.recording = Some(shortcuts::PALETTE);
        self.settings.shortcut_notice =
            Some("Ctrl+W is already used for \"Close the focused chat pane\".".into());
    }
}

// ---- Git › GitHub and Secrets ---------------------------------------------

impl Shell {
    /// Reads whether a GitHub token is saved (once per visit to the page).
    pub(super) fn refresh_github(&mut self) {
        let saved = KeyringSecrets
            .get(bhippi_github::TOKEN_SECRET)
            .ok()
            .flatten()
            .is_some_and(|t| !t.trim().is_empty());
        self.settings.github.token_saved = Some(saved);
        self.settings.github.login =
            self.setting(bhippi_github::LOGIN_KEY).filter(|l| !l.trim().is_empty());
    }

    fn github_client_id(&self) -> Option<String> {
        bhippi_github::client_id(self.setting(bhippi_github::CLIENT_ID_KEY).as_deref())
    }

    fn start_github_sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(client_id) = self.github_client_id() else {
            self.settings.github.message =
                Some(Err("Add your GitHub OAuth app client id first (below).".into()));
            cx.notify();
            return;
        };
        if bhippi_github::http::offline() {
            self.settings.github.message =
                Some(Err("Offline mode (BHIPPI_OFFLINE): GitHub is not contacted.".into()));
            cx.notify();
            return;
        }
        self.cancel_github_flow();
        let cancel = Arc::new(AtomicBool::new(false));
        self.settings.github.cancel = Some(cancel.clone());
        self.settings.github.busy = true;
        self.settings.github.message = None;
        let (tx, rx) = async_channel::unbounded::<FlowEvent>();
        let started = std::thread::Builder::new()
            .name("github-sign-in".into())
            .spawn(move || run_device_flow(&client_id, &cancel, &tx));
        if let Err(err) = started {
            self.settings.github.busy = false;
            self.settings.github.message = Some(Err(format!("Could not start: {err}")));
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this.update(cx, |this, cx| this.on_flow_event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn on_flow_event(&mut self, event: FlowEvent, cx: &mut Context<Self>) {
        let gh = &mut self.settings.github;
        match event {
            FlowEvent::Code { user_code, uri } => {
                // The user finishes on GitHub's own page, in their browser.
                bhippi_ui::outside::open_url(cx, &uri);
                gh.flow = Some((user_code, uri));
            }
            FlowEvent::Done { token, login } => {
                gh.flow = None;
                gh.busy = false;
                gh.cancel = None;
                match KeyringSecrets.set(bhippi_github::TOKEN_SECRET, &token) {
                    Ok(()) => {
                        gh.token_saved = Some(true);
                        gh.login = login.clone();
                        gh.message = Some(Ok(match &login {
                            Some(l) => format!("Signed in to GitHub as {l}."),
                            None => "Signed in to GitHub.".into(),
                        }));
                        let login = login.unwrap_or_default();
                        self.save_setting(bhippi_github::LOGIN_KEY, &login);
                    }
                    Err(err) => gh.message = Some(Err(format!("Could not save the token: {err}"))),
                }
            }
            FlowEvent::Failed(why) => {
                gh.flow = None;
                gh.busy = false;
                gh.cancel = None;
                gh.message = Some(Err(why));
            }
        }
        cx.notify();
    }

    pub(super) fn cancel_github_flow(&mut self) {
        if let Some(cancel) = self.settings.github.cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        self.settings.github.flow = None;
        self.settings.github.busy = false;
    }

    fn sign_out_github(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = KeyringSecrets.delete(bhippi_github::TOKEN_SECRET) {
            self.error = Some(format!("Could not remove the token: {err}").into());
        }
        self.save_setting(bhippi_github::LOGIN_KEY, "");
        self.settings.github.token_saved = Some(false);
        self.settings.github.login = None;
        self.settings.github.message = Some(Ok("Signed out of GitHub.".into()));
        cx.notify();
    }

    fn open_pat_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = one_line_input("Paste the token (ghp_… or github_pat_…), then Enter", true, cx);
        cx.subscribe(&input, |this, _, event, cx| {
            if let TextInputEvent::Submit(token) = event {
                let token = token.trim().to_string();
                if !token.is_empty() {
                    this.save_pat(token, cx);
                }
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.settings.github.pat_input = Some(input);
        self.settings.github.pat_revealed = false;
        cx.notify();
    }

    /// Checks a pasted token with GitHub (who it belongs to), then keeps it.
    fn save_pat(&mut self, token: String, cx: &mut Context<Self>) {
        self.settings.github.pat_input = None;
        self.settings.github.busy = true;
        self.settings.github.message = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            let http = bhippi_github::UreqHttp::default();
            bhippi_github::api::user(&http, &token).map(|user| (token, user.login))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.settings.github.busy = false;
                match result {
                    Ok((token, login)) => {
                        this.on_flow_event(FlowEvent::Done { token, login: Some(login) }, cx)
                    }
                    Err(err) => {
                        this.settings.github.message = Some(Err(format!("Token not saved: {err}")))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_client_id_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = one_line_input("Client ID of your OAuth App (Ov23li…), then Enter", false, cx);
        if let Some(current) = self.setting(bhippi_github::CLIENT_ID_KEY) {
            input.update(cx, |i, cx| i.set_text(current, cx));
        }
        cx.subscribe(&input, |this, _, event, cx| {
            if let TextInputEvent::Submit(text) = event {
                let text = text.trim().to_string();
                if text.is_empty() || bhippi_github::valid_client_id(&text) {
                    this.save_setting(bhippi_github::CLIENT_ID_KEY, &text);
                    this.settings.github.client_input = None;
                    this.settings.github.message = None;
                } else {
                    this.settings.github.message = Some(Err(
                        "That does not look like a client id (letters and digits, e.g. Ov23li…)."
                            .into(),
                    ));
                }
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.settings.github.client_input = Some(input);
        cx.notify();
    }

    /// The device code card while GitHub waits for the user.
    fn render_github_flow(&self, code: String, uri: String, cx: &mut Context<Self>) -> AnyElement {
        const COPY_CODE: &str = "github-copy-code";
        let copy = code.clone();
        let open = uri.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .px(px(CARD_PAD))
            .py(px(SPACE_LG))
            .bg(glass::tint(glass::accent(), 0.10))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Enter this code on GitHub"))
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .font_family(bhippi_ui::theme::mono_family(cx))
                    .child(code),
            )
            .child(note(format!(
                "Your browser opened {uri}. Sign in there if asked, enter the code and approve \
                 Bhippi. This page updates by itself."
            )))
            .child(
                div()
                    .flex()
                    .gap(px(SPACE_MD))
                    .child(
                        button(
                            COPY_CODE,
                            if bhippi_ui::outside::just_copied(COPY_CODE) {
                                "Copied"
                            } else {
                                "Copy code"
                            },
                        )
                        .on_click(move |_, _, cx| {
                            bhippi_ui::outside::copy_saying_so(cx, &COPY_CODE.into(), copy.clone())
                        }),
                    )
                    .child(
                        icon_button(
                            "github-open-device",
                            Icon::ExternalLink,
                            "Open the page again",
                        )
                        .on_click(
                            cx.listener(move |_, _, _, cx| bhippi_ui::outside::open_url(cx, &open)),
                        ),
                    )
                    .child(button("github-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.cancel_github_flow();
                            cx.notify();
                        },
                    ))),
            )
            .into_any_element()
    }

    /// Settings › Git › GitHub: the account and the OAuth app's client id.
    /// (A pasted token is under Secrets.)
    pub(super) fn render_github(&self, cx: &mut Context<Self>) -> AnyElement {
        let gh = &self.settings.github;
        let client = self.github_client_id();
        let from_env = client.is_some()
            && self.setting(bhippi_github::CLIENT_ID_KEY).is_none_or(|v| v.trim().is_empty());
        let signed_in = gh.token_saved == Some(true);
        let mut rows: Vec<AnyElement> = Vec::new();

        if let Some((code, uri)) = gh.flow.clone() {
            rows.push(self.render_github_flow(code, uri, cx));
        } else if signed_in {
            let who = match &gh.login {
                Some(login) => format!("Signed in as {login}"),
                None => "A token is saved".into(),
            };
            rows.push(setting_row(
                "GitHub account",
                "Used for Create PR and, with no update token, for updates. The token is kept in \
                 Windows Credential Manager and sent only to GitHub.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(div().text_color(glass::muted()).child(who))
                    .child(
                        button("github-sign-out", "Sign out")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_out_github(cx))),
                    ),
            ));
        } else {
            let control = match &client {
                Some(_) => icon_button(
                    "github-sign-in",
                    Icon::ExternalLink,
                    if gh.busy { "Starting…" } else { "Sign in with GitHub" },
                )
                .on_click(cx.listener(|this, _, _, cx| this.start_github_sign_in(cx)))
                .into_any_element(),
                None => div()
                    .max_w(px(220.))
                    .text_size(px(TEXT_META))
                    .text_color(glass::warn())
                    .child("Add your GitHub OAuth app client id")
                    .into_any_element(),
            };
            rows.push(setting_row(
                "GitHub account",
                "Sign in with GitHub: Bhippi shows a code and opens github.com/login/device; you \
                 enter it there and approve. Used for Create PR and, with no update token, for \
                 updates. Or paste a token under Secrets.",
                control,
            ));
        }

        let client_shown = match (&client, from_env) {
            (Some(id), true) => format!("{id} (from {})", bhippi_github::CLIENT_ID_ENV),
            (Some(id), false) => id.clone(),
            (None, _) => "Not set".into(),
        };
        let client_control = match &gh.client_input {
            Some(input) => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(input_box(input.clone(), 260.))
                .child(button("github-client-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.github.client_input = None;
                        cx.notify();
                    },
                )))
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(
                    div().max_w(px(240.)).truncate().text_color(glass::muted()).child(client_shown),
                )
                .child(
                    button("github-client-edit", if client.is_some() { "Change…" } else { "Set…" })
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.open_client_id_input(window, cx)
                            }),
                        ),
                )
                .into_any_element(),
        };
        rows.push(setting_row(
            "OAuth app client id",
            "GitHub sign-in needs an OAuth App of your own: GitHub › Settings › Developer \
             settings › OAuth Apps › New OAuth App (any name; homepage and callback URL can be \
             http://localhost), tick \"Enable Device Flow\", then paste its Client ID here (no \
             secret is needed). Or set BHIPPI_GITHUB_CLIENT_ID.",
            client_control,
        ));
        if gh.busy && gh.flow.is_none() {
            rows.push(note_row("Talking to GitHub…"));
        }
        if let Some(message) = &gh.message {
            rows.push(message_line(message));
        }
        section("GitHub", rows)
    }

    /// Settings › Secrets › GitHub token: paste a personal access token
    /// instead of signing in.
    fn render_github_token_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let gh = &self.settings.github;
        let signed_in = gh.token_saved == Some(true);
        let status = match (&gh.login, signed_in) {
            (Some(login), true) => format!("Saved (GitHub account {login})"),
            (None, true) => "Saved in Windows Credential Manager".to_string(),
            _ => "Not set".to_string(),
        };
        let control = match &gh.pat_input {
            Some(input) => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(secret_field(
                    input.clone(),
                    300.,
                    gh.pat_revealed,
                    "github-pat-reveal",
                    cx.listener(|this, _, _, cx| {
                        this.settings.github.pat_revealed = !this.settings.github.pat_revealed;
                        let masked = !this.settings.github.pat_revealed;
                        if let Some(input) = &this.settings.github.pat_input {
                            input.update(cx, |i, cx| i.set_masked(masked, cx));
                        }
                        cx.notify();
                    }),
                ))
                .child(button("github-pat-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.github.pat_input = None;
                        cx.notify();
                    },
                )))
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(div().text_color(glass::muted()).child(status))
                .child(
                    button("github-pat", if signed_in { "Replace…" } else { "Paste a token…" })
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_pat_input(window, cx)),
                        ),
                )
                .when(signed_in, |row| {
                    row.child(
                        button("github-pat-remove", "Remove")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_out_github(cx))),
                    )
                })
                .into_any_element(),
        };
        setting_row(
            "GitHub token",
            "The same token GitHub sign-in (Settings › Git) keeps, or one you paste: a classic \
             token with the \"repo\" scope, or a fine-grained one with Contents and Pull \
             requests: Read and write. Bhippi checks it with GitHub before keeping it.",
            control,
        )
    }

    /// Settings › Secrets: every key and token Bhippi keeps, in one place.
    pub(super) fn render_secrets(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let deepgram = self.render_deepgram_key_row(cx);
        let github = self.render_github_token_row(cx);
        let update = self.render_update_token_row(cx);
        let gh_message = self
            .settings
            .github
            .message
            .as_ref()
            .filter(|_| self.settings.github.flow.is_none())
            .map(message_line);
        let busy = (self.settings.github.busy && self.settings.github.flow.is_none())
            .then(|| note_row("Talking to GitHub…"));
        let mut rows = vec![
            note_row(
                "Kept in Windows Credential Manager, never in Bhippi's files or logs, and sent \
                 only to the service each one is for. Agents' own API keys are accounts, under \
                 Providers.",
            ),
            deepgram,
            github,
        ];
        rows.extend(busy);
        rows.extend(gh_message);
        rows.push(update);
        page(Section::Secrets, None)
            .child(section("Keys and tokens", rows))
            .child(plain_section([setting_row(
                "Agent API keys",
                "API-key accounts for Claude, Codex and others live with each agent.",
                icon_button("secrets-open-providers", Icon::Agent, "Open Providers").on_click(
                    cx.listener(|this, _, _, cx| this.select_section(Section::Providers, cx)),
                ),
            )]))
            .into_any_element()
    }

    /// The smoke run's Settings › Git with a made-up device code on screen
    /// (nothing is sent to GitHub).
    pub fn demo_github_flow(&mut self) {
        self.settings.github.token_saved = Some(false);
        self.settings.github.flow =
            Some(("WDJB-MJHT".into(), "https://github.com/login/device".into()));
    }
}

/// The device flow on its own thread: ask for a code, report it, poll
/// until GitHub answers, report the outcome. Stops when `cancel` is set.
fn run_device_flow(client_id: &str, cancel: &AtomicBool, tx: &async_channel::Sender<FlowEvent>) {
    use bhippi_github::device::{self, DeviceFlow, Step};
    let http = bhippi_github::UreqHttp::default();
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    };
    let code = match device::start(&http, client_id, bhippi_github::SCOPES) {
        Ok(code) => code,
        Err(err) => {
            let _ = tx.send_blocking(FlowEvent::Failed(err.to_string()));
            return;
        }
    };
    let mut flow = DeviceFlow::new(code.clone(), now());
    let _ = tx.send_blocking(FlowEvent::Code {
        user_code: code.user_code.clone(),
        uri: code.verification_uri.clone(),
    });
    let mut wait = flow.first_wait();
    loop {
        // Sleep in short steps so Cancel is quick.
        let until = std::time::Instant::now() + wait;
        while std::time::Instant::now() < until {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let outcome = device::poll(&http, client_id, &code.device_code);
        match flow.on_poll(outcome, now()) {
            Step::Wait(next) => wait = next,
            Step::Done { token, .. } => {
                let login = bhippi_github::api::user(&http, &token).ok().map(|u| u.login);
                let _ = tx.send_blocking(FlowEvent::Done { token, login });
                return;
            }
            Step::Failed(why) => {
                let _ = tx.send_blocking(FlowEvent::Failed(why));
                return;
            }
        }
    }
}
