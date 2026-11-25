//! Settings pages and parts added with the remaining section 5 items:
//! Models & Keys, per-project allow rules (Permissions), rebindable
//! shortcuts (Keyboard), GitHub sign-in (Git), and the masked secret field
//! with its eye button (Updates, Voice, Git).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bhippi_core::{KeyringSecrets, SecretStore, allow_rules};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, Keystroke, SharedString, Window, div,
    prelude::*, px,
};

use super::settings::{Section, button, heading, note, row_card, row_visible, setting_row};
use super::{Shell, glass};
use crate::prefs;
use crate::shortcuts::{self, KeyCombo, REBINDABLE, Scope};

/// Settings › Git › GitHub while it is shown.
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
    div()
        .w(px(width))
        .flex()
        .items_center()
        .gap_1()
        .pl_2()
        .pr(px(2.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(glass::control())
        .border_1()
        .border_color(glass::edge())
        .child(div().flex_1().min_w_0().child(input))
        .child(
            bhippi_ui::focus::tab_stop(div().id(id), glass::focus_ring())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(glass::control_hover()))
                .child(
                    icon(if revealed { Icon::EyeOff } else { Icon::Eye })
                        .size(px(14.))
                        .text_color(glass::muted()),
                )
                .on_click(on_toggle),
        )
}

fn input_box(input: Entity<TextInput>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .px_2()
        .py_1()
        .rounded(px(6.))
        .bg(glass::control())
        .border_1()
        .border_color(glass::edge())
        .child(input)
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

fn message_line(message: &Result<String, String>) -> impl IntoElement {
    let (text, color) = match message {
        Ok(text) => (text.clone(), glass::success()),
        Err(text) => (text.clone(), glass::danger()),
    };
    div().text_size(px(12.)).text_color(color).child(text)
}

// ---- Models & Keys -------------------------------------------------------

impl Shell {
    /// Settings › Models & Keys: per agent, the model and reasoning effort
    /// new chats start with (the composer's model list), and where keys live.
    pub(super) fn render_models_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let mut page = super::settings::page().child(heading("Models & Keys")).child(note(
            "New chats start with these. Each chat can still change its model and effort from \
             the model button under the composer.",
        ));
        let agents: Vec<_> = workspace
            .agents()
            .iter()
            .filter(|a| a.install.is_some() && a.id != crate::workspace::DEMO_AGENT)
            .cloned()
            .collect();
        if agents.is_empty() && row_visible("Agents", "") {
            page = page.child(note("No agent CLI is installed yet (Settings › Agents)."));
        }
        for agent in agents {
            if !row_visible(&agent.display_name, "model effort default") {
                continue;
            }
            let (model, effort) = prefs::agent_defaults(&self.store, &agent.id);
            let models = match workspace.agent_extras(&agent.id).and_then(|e| e.models.as_ref()) {
                Some(Ok(list)) => list.clone(),
                _ => Vec::new(),
            };
            let id = agent.id.clone();
            let mut model_row = div().flex().flex_wrap().gap_1();
            let pick = |model: Option<String>, efforts: Vec<String>, current: Option<String>| {
                let id = id.clone();
                cx.listener(move |this: &mut Shell, _: &ClickEvent, _, cx| {
                    let effort = prefs::effort_for_model(&efforts, current.as_deref());
                    if let Err(err) = prefs::save_agent_defaults(
                        &this.store,
                        &id,
                        model.as_deref(),
                        effort.as_deref(),
                    ) {
                        this.error = Some(format!("Could not save: {err}").into());
                    }
                    cx.notify();
                })
            };
            let default_model = models.iter().find(|m| m.is_default);
            model_row = model_row.child(
                button(SharedString::from(format!("default-model-{id}-cli")), "CLI default")
                    .when(model.is_none(), |b| b.bg(glass::selected()))
                    .on_click(pick(
                        None,
                        default_model.map(|m| m.reasoning_efforts.clone()).unwrap_or_default(),
                        effort.clone(),
                    )),
            );
            for (ix, m) in models.iter().filter(|m| !m.is_default).enumerate() {
                model_row = model_row.child(
                    button(
                        SharedString::from(format!("default-model-{id}-{ix}")),
                        bhippi_ui::composer::model_label(m),
                    )
                    .when(model.as_deref() == Some(m.id.as_str()), |b| b.bg(glass::selected()))
                    .on_click(pick(
                        Some(m.id.clone()),
                        m.reasoning_efforts.clone(),
                        effort.clone(),
                    )),
                );
            }
            // A saved model the CLI no longer lists still shows, chosen.
            if let Some(saved) = model.as_ref().filter(|m| !models.iter().any(|x| &x.id == *m)) {
                model_row = model_row.child(
                    button(SharedString::from(format!("default-model-{id}-saved")), saved.clone())
                        .bg(glass::selected()),
                );
            }
            let chosen = match &model {
                Some(m) => models.iter().find(|x| &x.id == m),
                None => default_model,
            };
            let efforts = chosen.map(|m| m.reasoning_efforts.clone()).unwrap_or_default();
            let mut effort_row = div().flex().flex_wrap().gap_1();
            if !efforts.is_empty() {
                let save_effort = |value: Option<String>| {
                    let (id, model) = (id.clone(), model.clone());
                    cx.listener(move |this: &mut Shell, _: &ClickEvent, _, cx| {
                        if let Err(err) = prefs::save_agent_defaults(
                            &this.store,
                            &id,
                            model.as_deref(),
                            value.as_deref(),
                        ) {
                            this.error = Some(format!("Could not save: {err}").into());
                        }
                        cx.notify();
                    })
                };
                effort_row = effort_row.child(
                    button(SharedString::from(format!("default-effort-{id}-none")), "Default")
                        .when(effort.is_none(), |b| b.bg(glass::selected()))
                        .on_click(save_effort(None)),
                );
                for (ix, e) in efforts.iter().enumerate() {
                    effort_row = effort_row.child(
                        button(
                            SharedString::from(format!("default-effort-{id}-{ix}")),
                            bhippi_ui::composer::effort_label(e),
                        )
                        .when(effort.as_deref() == Some(e.as_str()), |b| b.bg(glass::selected()))
                        .on_click(save_effort(Some(e.clone()))),
                    );
                }
            }
            let label = |text: &'static str| {
                div()
                    .w(px(56.))
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(glass::muted())
                    .child(text)
            };
            let body = if models.is_empty() && model.is_none() {
                div()
                    .text_size(px(12.))
                    .text_color(glass::muted())
                    .child(format!(
                        "{} has not listed its models yet (it lists them once it is installed \
                         and signed in). New chats use its own default.",
                        agent.display_name
                    ))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div().flex().items_start().gap_2().child(label("Model")).child(model_row),
                    )
                    .when(!efforts.is_empty(), |col| {
                        col.child(
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .child(label("Effort"))
                                .child(effort_row),
                        )
                    })
                    .into_any_element()
            };
            page = page.child(
                row_card()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().font_weight(FontWeight::MEDIUM).child(agent.display_name.clone()))
                    .child(body),
            );
        }
        page.child(setting_row(
            "API keys",
            "Keys are kept as accounts (Windows Credential Manager), next to each agent's \
             sign-ins, so a chat can switch to another when one runs out.",
            button("models-open-accounts", "Open Accounts")
                .on_click(cx.listener(|this, _, _, cx| this.open_settings(Section::Accounts, cx))),
        ))
        .into_any_element()
    }
}

// ---- Permissions › allow rules -------------------------------------------

impl Shell {
    /// Per-project allow rules: tools and commands its chats may use without asking.
    pub(super) fn render_allow_rules(&self, cx: &mut Context<Self>) -> AnyElement {
        if !row_visible("Allow rules", "always allowed tools commands project") {
            return div().into_any_element();
        }
        let projects: Vec<_> = self.workspace.read(cx).projects().to_vec();
        let mut col = div().flex().flex_col().gap_2().child(heading("Allow rules")).child(note(
            "Per project: tools and commands its chats may use without asking, written like \
             Claude Code's rules: Bash(npm test) (exactly that command), Bash(cargo test:*) \
             (it and anything after it), Edit(src/**) (files under src), Read, \
             WebFetch(domain:docs.rs), mcp__github. Claude gets them as --allowedTools; for \
             other agents Bhippi answers matching requests itself and the approval card says \
             which rule did. Chained commands (&&, ;, |) only pass an exact rule.",
        ));
        if projects.is_empty() {
            return col.child(note("Add a project first.")).into_any_element();
        }
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved: Vec<Vec<String>> =
            projects.iter().map(|p| allow_rules::load(&store, &p.id)).collect();
        drop(store);
        for (project, rules) in projects.iter().zip(saved) {
            let project_id = project.id.clone();
            let mut chips = div().flex().flex_wrap().gap_1();
            if rules.is_empty() {
                chips = chips.child(
                    div()
                        .text_size(px(12.))
                        .text_color(glass::faint())
                        .child("No rules: every agent asks."),
                );
            }
            for (ix, rule) in rules.iter().enumerate() {
                let (pid, gone) = (project_id.clone(), rule.clone());
                chips = chips.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .h(px(24.))
                        .pl_2()
                        .pr(px(2.))
                        .rounded(px(6.))
                        .bg(glass::control())
                        .border_1()
                        .border_color(glass::edge())
                        .text_size(px(12.))
                        .font_family(bhippi_ui::theme::mono_family(cx))
                        .child(rule.clone())
                        .child(
                            div()
                                .id(SharedString::from(format!("rule-remove-{project_id}-{ix}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(glass::control_hover()))
                                .child(icon(Icon::Close).size(px(11.)).text_color(glass::muted()))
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
                    .gap_2()
                    .child(input_box(input, 300.))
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
                    button(SharedString::from(format!("rule-add-{project_id}")), "Add rule…")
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
            col = col.child(
                row_card()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().font_weight(FontWeight::MEDIUM).child(project.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(glass::faint())
                                    .child(project.path.clone()),
                            ),
                    )
                    .child(chips)
                    .child(add)
                    .children(
                        error
                            .map(|e| div().text_size(px(12.)).text_color(glass::danger()).child(e)),
                    ),
            );
        }
        col.into_any_element()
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

// ---- Keyboard ------------------------------------------------------------

/// Rebuilds the key bindings once the current key or click is handled
/// (the keymap may be in use while it is being dispatched).
fn apply_later(cx: &mut Context<Shell>, overrides: shortcuts::Overrides) {
    cx.defer(move |cx| shortcuts::apply(cx, &overrides));
}

impl Shell {
    /// Settings › Keyboard is waiting for new keys.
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
        let mut page = super::settings::page().child(heading("Keyboard")).child(note(
            "Click a shortcut and press the new keys (Esc cancels). Keys another shortcut uses in \
             the same place are refused. Changes apply at once.",
        ));
        if !overrides.is_empty() {
            page = page.child(
                div().flex().child(
                    button("shortcuts-reset-all", "Reset all to defaults")
                        .on_click(cx.listener(|this, _, _, cx| this.reset_shortcut(None, cx))),
                ),
            );
        }
        if let Some(text) = &self.settings.shortcut_notice {
            page = page.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .bg(glass::tint(glass::accent(), 0.15))
                    .text_size(px(13.))
                    .child(text.clone()),
            );
        }
        let keycap = |text: String, live: bool| {
            div()
                .flex_none()
                .px_2()
                .py_0p5()
                .rounded(px(6.))
                .bg(if live { glass::tint(glass::accent(), 0.25) } else { glass::control() })
                .border_1()
                .border_color(if live { glass::accent() } else { glass::edge() })
                .text_size(px(12.))
                .child(text)
        };
        for scope in Scope::ALL {
            let mut list = div().flex().flex_col();
            let mut any = false;
            for r in REBINDABLE.iter().filter(|r| r.scope == scope) {
                let keys = shortcuts::display(&shortcuts::effective(&overrides, r.id));
                if !row_visible(&keys, r.what) {
                    continue;
                }
                any = true;
                let recording = self.settings.recording == Some(r.id);
                let changed = overrides.contains_key(r.id);
                let id = r.id;
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1p5()
                        .border_b_1()
                        .border_color(glass::edge())
                        .child(div().flex_1().text_size(px(13.)).child(r.what))
                        .when(changed && !recording, |row| {
                            row.child(
                                div()
                                    .id(SharedString::from(format!("shortcut-reset-{id}")))
                                    .text_size(px(12.))
                                    .text_color(glass::muted())
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(glass::text()))
                                    .child(format!("Reset to {}", shortcuts::display(r.default)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.reset_shortcut(Some(id), cx)
                                    })),
                            )
                        })
                        .child(
                            bhippi_ui::focus::tab_stop(
                                div().id(SharedString::from(format!("shortcut-{id}"))),
                                glass::focus_ring(),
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
                        ),
                );
            }
            for (keys, what, _, _) in shortcuts::FIXED.iter().filter(|(_, _, s, _)| *s == scope) {
                if !row_visible(keys, what) {
                    continue;
                }
                any = true;
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1p5()
                        .border_b_1()
                        .border_color(glass::edge())
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.))
                                .text_color(glass::muted())
                                .child(*what),
                        )
                        .child(keycap((*keys).to_string(), false).text_color(glass::muted())),
                );
            }
            if any {
                page = page.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px_4()
                        .py_3()
                        .rounded(px(8.))
                        .bg(glass::row())
                        .border_1()
                        .border_color(glass::edge())
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(glass::muted())
                                .child(scope.label()),
                        )
                        .child(list),
                );
            }
        }
        page.child(note(
            "Greyed shortcuts are fixed. Ctrl, Ctrl is set in Settings › Orchestrator.",
        ))
        .into_any_element()
    }

    /// The smoke run's Settings › Keyboard waiting for keys for the palette.
    pub fn demo_recording_shortcut(&mut self) {
        self.settings.recording = Some(shortcuts::PALETTE);
        self.settings.shortcut_notice =
            Some("Ctrl+W is already used for \"Close the focused chat pane\".".into());
    }
}

// ---- Git › GitHub --------------------------------------------------------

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
                cx.open_url(&uri);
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

    /// Settings › Git › GitHub.
    pub(super) fn render_github(&self, cx: &mut Context<Self>) -> AnyElement {
        let gh = &self.settings.github;
        let client = self.github_client_id();
        let from_env = client.is_some()
            && self.setting(bhippi_github::CLIENT_ID_KEY).is_none_or(|v| v.trim().is_empty());
        let signed_in = gh.token_saved == Some(true);
        let mut col =
            div().flex().flex_col().gap(px(super::settings::PAGE_GAP)).child(heading("GitHub"));

        if let Some((code, uri)) = gh.flow.clone() {
            let copy = code.clone();
            let open = uri.clone();
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .rounded(px(8.))
                    .bg(glass::tint(glass::accent(), 0.12))
                    .border_1()
                    .border_color(glass::tint(glass::accent(), 0.33))
                    .child(
                        div().font_weight(FontWeight::SEMIBOLD).child("Enter this code on GitHub"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .font_family(bhippi_ui::theme::mono_family(cx))
                            .child(code),
                    )
                    .child(note(&format!(
                        "Your browser opened {uri}. Sign in there if asked, enter the code and \
                         approve Bhippi. This page updates by itself."
                    )))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(button("github-copy-code", "Copy code").on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copy.clone(),
                                    ))
                                },
                            )))
                            .child(
                                button("github-open-device", "Open the page again")
                                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&open))),
                            )
                            .child(button("github-cancel", "Cancel").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.cancel_github_flow();
                                    cx.notify();
                                },
                            ))),
                    ),
            );
        } else if signed_in {
            let who = match &gh.login {
                Some(login) => format!("Signed in as {login}"),
                None => "A token is saved".into(),
            };
            col = col.child(setting_row(
                "GitHub account",
                "Used for Create PR (Session pane › Changes) and, with no update token, for \
                 updates. Kept in Windows Credential Manager, sent only to GitHub.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_color(glass::muted()).child(who))
                    .child(
                        button("github-sign-out", "Sign out")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_out_github(cx))),
                    ),
            ));
        } else {
            let control = match &client {
                Some(_) => button(
                    "github-sign-in",
                    if gh.busy { "Starting…" } else { "Sign in with GitHub" },
                )
                .on_click(cx.listener(|this, _, _, cx| this.start_github_sign_in(cx)))
                .into_any_element(),
                None => div()
                    .max_w(px(220.))
                    .text_size(px(12.))
                    .text_color(glass::warn())
                    .child("Add your GitHub OAuth app client id")
                    .into_any_element(),
            };
            col = col.child(setting_row(
                "Sign in with GitHub",
                "Bhippi shows a code and opens github.com/login/device; you enter it there and \
                 approve. Used for Create PR (Session pane › Changes) and, with no update token, \
                 for updates.",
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
                .gap_2()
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
                .gap_2()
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
        col = col.child(setting_row(
            "OAuth app client id",
            "GitHub sign-in needs an OAuth App of your own: GitHub › Settings › Developer \
             settings › OAuth Apps › New OAuth App (any name; homepage and callback URL can be \
             http://localhost), tick \"Enable Device Flow\", then paste its Client ID here (no \
             secret is needed). Or set BHIPPI_GITHUB_CLIENT_ID.",
            client_control,
        ));

        let pat_control = match &gh.pat_input {
            Some(input) => div()
                .flex()
                .items_center()
                .gap_2()
                .child(secret_field(
                    input.clone(),
                    280.,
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
            None => button(
                "github-pat",
                if signed_in { "Replace with a token…" } else { "Paste a token…" },
            )
            .on_click(cx.listener(|this, _, window, cx| this.open_pat_input(window, cx)))
            .into_any_element(),
        };
        col = col.child(setting_row(
            "Use a personal access token instead",
            "No OAuth App needed: a classic token with the \"repo\" scope, or a fine-grained one \
             with Contents and Pull requests: Read and write on your repositories. Bhippi checks \
             it with GitHub, then keeps it in Windows Credential Manager.",
            pat_control,
        ));
        if gh.busy && gh.flow.is_none() {
            col = col.child(note("Talking to GitHub…"));
        }
        if let Some(message) = &gh.message {
            col = col.child(message_line(message));
        }
        col.into_any_element()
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
