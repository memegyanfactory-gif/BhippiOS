//! Settings › Providers › accounts: several accounts per agent, the order
//! they are tried in, and automatic switching when one hits its limit.

use bhippi_core::{AccountState, AccountStatus};
use bhippi_protocol::{AccountKind, SwitchStrategy};
use bhippi_ui::TextInput;
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::{CARD_PAD, SPACE_LG, SPACE_MD, SPACE_XS, TEXT_META};
use chrono::{Local, TimeZone};
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div, prelude::*, px};

use super::settings::{
    button, choices, dot, icon_button, input_box, note, note_row, section, setting_row, toggle,
};
use super::{Shell, glass};

/// An account being added on a provider's detail view.
pub struct NewAccount {
    pub agent_id: String,
    pub kind: AccountKind,
    pub label: Entity<TextInput>,
    /// For API-key accounts.
    pub key: Option<Entity<TextInput>>,
}

impl Shell {
    /// Switch accounts automatically, and which one goes next (for every agent).
    pub(super) fn render_account_switching(&self, cx: &mut Context<Self>) -> AnyElement {
        let core = self.workspace.read(cx).core();
        let auto = core.auto_switch();
        let strategy = core.switch_strategy();
        section(
            "Account switching",
            [
                note_row(
                    "Add more accounts for an agent and Bhippi moves a chat to the next one when \
                     an account hits its limit, then uses it again once it resets. Some \
                     providers' terms limit using several personal accounts to get around plan \
                     limits; check them for the accounts you add.",
                ),
                setting_row(
                    "Switch accounts automatically",
                    "When an account hits a usage or rate limit.",
                    toggle("auto-switch", auto).on_click(cx.listener(move |this, _, _, cx| {
                        let result = this.workspace.read(cx).core().set_auto_switch(!auto);
                        this.report(result.map_err(|e| e.to_string()), cx);
                    })),
                ),
                setting_row(
                    "Which account goes next",
                    "Among accounts that are ready.",
                    choices(
                        "strategy",
                        SwitchStrategy::ALL.map(|s| (s, strategy_label(s).to_string())),
                        strategy,
                        cx,
                        |this, s, cx| {
                            let result = this.workspace.read(cx).core().set_switch_strategy(s);
                            this.report(result.map_err(|e| e.to_string()), cx);
                        },
                    ),
                ),
            ],
        )
    }

    /// One agent's accounts in the order they are tried, with add, remove,
    /// move up or down, sign in and on/off.
    pub(super) fn render_provider_accounts(
        &self,
        agent_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let installed = workspace.agents().iter().any(|a| a.id == agent_id && a.install.is_some());
        if !installed {
            return section("Accounts", [note_row("Install the CLI to add accounts.")]);
        }
        let core = workspace.core();
        let kinds = core.account_support(agent_id).kinds();
        let accounts: Vec<AccountStatus> = core.accounts(agent_id);
        let mut rows: Vec<AnyElement> = Vec::new();
        if accounts.is_empty() {
            rows.push(note_row(
                "Uses the CLI's own sign-in. Add an account to switch between several.",
            ));
        }
        let order: Vec<String> = accounts.iter().map(|s| s.account.id.clone()).collect();
        for (ix, status) in accounts.iter().enumerate() {
            rows.push(self.render_account_row(status, ix, &order, cx));
        }

        if kinds.len() == 1 {
            rows.push(note_row(
                "This agent only supports its own sign-in, so there is nothing to switch to.",
            ));
            return section("Accounts", rows);
        }

        let adding = self.settings.new_account.as_ref().filter(|n| n.agent_id == agent_id);
        let footer = if let Some(new) = adding {
            let mut form = div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(input_box(new.label.clone(), 180.));
            if let Some(key) = &new.key {
                form = form.child(input_box(key.clone(), 280.));
            }
            form =
                form.child(button("account-save", "Add").on_click(
                    cx.listener(|this, _, window, cx| this.save_new_account(window, cx)),
                ))
                .child(button("account-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.new_account = None;
                        cx.notify();
                    },
                )));
            div().flex().flex_col().gap(px(SPACE_MD)).child(form).when(new.key.is_some(), |col| {
                col.child(note(
                    "The key is kept in Windows Credential Manager, never in Bhippi's \
                         database. It is visible while you type it.",
                ))
            })
        } else {
            let mut actions = div().flex().gap(px(SPACE_MD));
            if kinds.contains(&AccountKind::Profile) {
                let id = agent_id.to_string();
                actions = actions.child(
                    icon_button(
                        SharedString::from(format!("add-profile-{agent_id}")),
                        Icon::Plus,
                        "Another sign-in",
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_new_account(&id, AccountKind::Profile, window, cx)
                    })),
                );
            }
            if kinds.contains(&AccountKind::ApiKey) {
                let id = agent_id.to_string();
                actions = actions.child(
                    icon_button(
                        SharedString::from(format!("add-key-{agent_id}")),
                        Icon::Key,
                        "API key",
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_new_account(&id, AccountKind::ApiKey, window, cx)
                    })),
                );
            }
            div().flex().flex_col().child(actions)
        };
        rows.push(div().px(px(CARD_PAD)).py(px(SPACE_LG)).child(footer).into_any_element());
        section("Accounts", rows)
    }

    fn render_account_row(
        &self,
        status: &AccountStatus,
        ix: usize,
        order: &[String],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let account = &status.account;
        let id = account.id.clone();
        let (state_text, state_colour) = match &status.state {
            AccountState::Ready => ("Ready".to_string(), glass::success()),
            AccountState::Exhausted { until, reason } => {
                let when = Local
                    .timestamp_opt(*until, 0)
                    .single()
                    .map_or_else(|| "later".to_string(), |t| t.format("%-I:%M %p").to_string());
                (format!("{} until {when}", reason.map_or("Paused", |r| r.label())), glass::warn())
            }
            AccountState::NeedsLogin => ("Needs sign-in".to_string(), glass::danger()),
            AccountState::Disabled => ("Off".to_string(), glass::faint()),
        };
        let kind = match account.kind {
            AccountKind::Default => "the CLI's own sign-in",
            AccountKind::Profile => "separate sign-in",
            AccountKind::ApiKey => "API key",
        };
        let agent = account.agent_id.clone();
        let enabled = account.enabled;

        let mut row = div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .px(px(CARD_PAD))
            .py(px(SPACE_LG))
            .child(
                div()
                    .w(px(20.))
                    .text_size(px(TEXT_META))
                    .text_color(glass::faint())
                    .child(format!("{}.", ix + 1)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(account.label.clone()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS + 2.))
                            .text_size(px(TEXT_META))
                            .text_color(glass::muted())
                            .child(dot(state_colour))
                            .child(state_text)
                            .child(format!("· {kind}")),
                    ),
            );

        // Move up or down in the order accounts are tried.
        for (label, target) in
            [("↑", ix.checked_sub(1)), ("↓", Some(ix + 1).filter(|t| *t < order.len()))]
        {
            let Some(target) = target else { continue };
            let (ids, agent) = (order.to_vec(), agent.clone());
            row = row.child(
                button(SharedString::from(format!("move-{label}-{id}")), label)
                    .tooltip(bhippi_ui::kit::tooltip(if label == "↑" {
                        "Try earlier"
                    } else {
                        "Try later"
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut ids = ids.clone();
                        ids.swap(ix, target);
                        let result = this.workspace.read(cx).core().reorder_accounts(&agent, &ids);
                        this.report(result.map_err(|e| e.to_string()), cx);
                    })),
            );
        }
        if account.kind == AccountKind::Profile {
            let (a, b) = (id.clone(), id.clone());
            row = row
                .child(button(SharedString::from(format!("signin-{id}")), "Sign in").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.sign_in_account_here(&a, window, cx)
                    }),
                ))
                .child(button(SharedString::from(format!("signedin-{id}")), "Signed in").on_click(
                    cx.listener(move |this, _, _, cx| {
                        let result = this.workspace.read(cx).core().mark_account_signed_in(&b);
                        this.report(result.map_err(|e| e.to_string()), cx);
                    }),
                ));
        }
        if matches!(status.state, AccountState::Exhausted { .. }) {
            let a = id.clone();
            row = row.child(button(SharedString::from(format!("reset-{id}")), "Use now").on_click(
                cx.listener(move |this, _, _, cx| {
                    let result = this.workspace.read(cx).core().reset_account(&a);
                    this.report(result.map_err(|e| e.to_string()), cx);
                }),
            ));
        }
        let a = id.clone();
        row = row.child(toggle(SharedString::from(format!("enable-{id}")), enabled).on_click(
            cx.listener(move |this, _, _, cx| {
                let result = this.workspace.read(cx).core().set_account_enabled(&a, !enabled);
                this.report(result.map_err(|e| e.to_string()), cx);
            }),
        ));
        if account.kind != AccountKind::Default {
            let a = id.clone();
            row = row.child(button(SharedString::from(format!("remove-{id}")), "Remove").on_click(
                cx.listener(move |this, _, _, cx| {
                    let result = this.workspace.read(cx).core().remove_account(&a).map(|_| ());
                    this.report(result.map_err(|e| e.to_string()), cx);
                }),
            ));
        }
        row.into_any_element()
    }

    fn start_new_account(
        &mut self,
        agent_id: &str,
        kind: AccountKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = |placeholder: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                input.set_max_lines(1, cx);
                input
            })
        };
        let label = input("Name, e.g. Work", cx);
        let key = (kind == AccountKind::ApiKey).then(|| input("API key", cx));
        label.update(cx, |l, _| l.focus(window));
        self.settings.new_account =
            Some(NewAccount { agent_id: agent_id.to_string(), kind, label, key });
        cx.notify();
    }

    fn save_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = self.settings.new_account.take() else { return };
        let label = new.label.read(cx).text().trim().to_string();
        let label = if label.is_empty() { "Another account".to_string() } else { label };
        let result = match new.kind {
            AccountKind::Profile => {
                let root = crate::workspace::accounts_ui::profiles_root();
                self.workspace
                    .read(cx)
                    .core()
                    .create_profile_account(&new.agent_id, &label, &root)
                    .map(|account| Some(account.id))
            }
            AccountKind::ApiKey => {
                let key = new
                    .key
                    .as_ref()
                    .map(|k| k.read(cx).text().trim().to_string())
                    .unwrap_or_default();
                if key.is_empty() {
                    self.error = Some("Paste the API key first.".into());
                    self.settings.new_account = Some(new);
                    cx.notify();
                    return;
                }
                self.workspace
                    .read(cx)
                    .core()
                    .add_api_key_account(&new.agent_id, &label, &key)
                    .map(|_| None)
            }
            AccountKind::Default => Ok(None),
        };
        match result {
            // A new separate sign-in is useless until it is signed in, so start that now.
            Ok(Some(account_id)) => self.sign_in_account_here(&account_id, window, cx),
            Ok(None) => {}
            Err(err) => self.error = Some(format!("Could not add the account: {err}").into()),
        }
        cx.notify();
    }

    /// Shows a failed account action instead of dropping it, and redraws.
    fn report(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        if let Err(message) = result {
            self.error = Some(message.into());
        }
        cx.notify();
    }
}

fn strategy_label(s: SwitchStrategy) -> &'static str {
    match s {
        SwitchStrategy::Priority => "In my order",
        SwitchStrategy::RoundRobin => "Take turns",
        SwitchStrategy::LeastRecentlyUsed => "Least used",
    }
}
