//! Settings → Accounts: several accounts per agent, the order they are tried
//! in, and automatic switching when one hits its limit.

use bhippi_core::{AccountState, AccountStatus};
use bhippi_protocol::{AccountKind, SwitchStrategy};
use bhippi_ui::TextInput;
use chrono::{Local, TimeZone};
use gpui::{
    AnyElement, Context, Entity, FontWeight, SharedString, Window, div, prelude::*, px, rgba,
};

use super::settings::{button, heading, note, setting_row, toggle};
use super::{Shell, glass};

const ROW: u32 = 0xffffff0d;

/// An account being added from the Accounts section.
pub struct NewAccount {
    pub agent_id: String,
    pub kind: AccountKind,
    pub label: Entity<TextInput>,
    /// For API-key accounts.
    pub key: Option<Entity<TextInput>>,
}

/// One installed agent's accounts, as the section shows them.
struct AgentAccounts {
    id: String,
    name: String,
    kinds: Vec<AccountKind>,
    accounts: Vec<AccountStatus>,
}

impl Shell {
    pub(super) fn render_accounts(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let core = workspace.core();
        let auto = core.auto_switch();
        let strategy = core.switch_strategy();
        let agents: Vec<AgentAccounts> = workspace
            .agents()
            .iter()
            .filter(|a| a.install.is_some() && a.id != crate::workspace::DEMO_AGENT)
            .map(|a| AgentAccounts {
                id: a.id.clone(),
                name: a.display_name.clone(),
                kinds: core.account_support(&a.id).kinds(),
                accounts: core.accounts(&a.id),
            })
            .collect();

        let mut strategies = div().flex().gap_1();
        for s in SwitchStrategy::ALL {
            strategies = strategies.child(
                button(SharedString::from(format!("strategy-{}", s.as_str())), strategy_label(s))
                    .when(s == strategy, |b| b.bg(rgba(0xffffff33)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let result = this.workspace.read(cx).core().set_switch_strategy(s);
                        this.report(result.map_err(|e| e.to_string()), cx);
                    })),
            );
        }

        let mut body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading("Accounts"))
            .child(note(
                "Add more accounts for an agent and Bhippi moves a chat to the next one when an \
                 account hits its limit, then uses it again once it resets. Some providers' terms \
                 limit using several personal accounts to get around plan limits; check them for \
                 the accounts you add.",
            ))
            .child(setting_row(
                "Switch accounts automatically",
                "When an account hits a usage or rate limit.",
                toggle("auto-switch", auto).on_click(cx.listener(move |this, _, _, cx| {
                    let result = this.workspace.read(cx).core().set_auto_switch(!auto);
                    this.report(result.map_err(|e| e.to_string()), cx);
                })),
            ))
            .child(setting_row(
                "Which account goes next",
                "Among accounts that are ready.",
                strategies,
            ));

        if agents.is_empty() {
            body = body.child(note("No agent CLI is installed yet. Install one in Agents first."));
        }
        for agent in &agents {
            body = body.child(self.render_agent_accounts(agent, cx));
        }
        body.into_any_element()
    }

    fn render_agent_accounts(
        &self,
        agent: &AgentAccounts,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut card = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded(px(10.))
            .bg(rgba(ROW))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(agent.name.clone()));

        if agent.accounts.is_empty() {
            card = card.child(note(
                "Uses the CLI's own sign-in. Add an account to switch between several.",
            ));
        }
        let order: Vec<String> = agent.accounts.iter().map(|s| s.account.id.clone()).collect();
        for (ix, status) in agent.accounts.iter().enumerate() {
            card = card.child(self.render_account_row(status, ix, &order, cx));
        }

        if agent.kinds.len() == 1 {
            return card.child(note(
                "This agent only supports its own sign-in, so there is nothing to switch to.",
            ));
        }

        let adding = self.settings.new_account.as_ref().filter(|n| n.agent_id == agent.id);
        if let Some(new) = adding {
            let mut form =
                div().flex().items_center().gap_2().mt_2().child(field(new.label.clone(), 180.));
            if let Some(key) = &new.key {
                form = form.child(field(key.clone(), 260.));
            }
            form = form
                .child(
                    button("account-save", "Add")
                        .on_click(cx.listener(|this, _, _, cx| this.save_new_account(cx))),
                )
                .child(button("account-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.new_account = None;
                        cx.notify();
                    },
                )));
            card = card.child(form);
            if new.key.is_some() {
                card = card.child(note(
                    "The key is kept in Windows Credential Manager, never in Bhippi's database. It is visible while you type it.",
                ));
            }
            return card;
        }

        let mut actions = div().flex().gap_2().mt_2();
        if agent.kinds.contains(&AccountKind::Profile) {
            let id = agent.id.clone();
            actions = actions.child(
                button(
                    SharedString::from(format!("add-profile-{}", agent.id)),
                    "+ Another sign-in",
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_new_account(&id, AccountKind::Profile, window, cx)
                })),
            );
        }
        if agent.kinds.contains(&AccountKind::ApiKey) {
            let id = agent.id.clone();
            actions = actions.child(
                button(SharedString::from(format!("add-key-{}", agent.id)), "+ API key").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.start_new_account(&id, AccountKind::ApiKey, window, cx)
                    }),
                ),
            );
        }
        card.child(actions)
    }

    fn render_account_row(
        &self,
        status: &AccountStatus,
        ix: usize,
        order: &[String],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let account = &status.account;
        let id = account.id.clone();
        let (state_text, state_colour) = match &status.state {
            AccountState::Ready => ("Ready".to_string(), rgba(0x9be7a8ff)),
            AccountState::Exhausted { until, reason } => {
                let when = Local
                    .timestamp_opt(*until, 0)
                    .single()
                    .map_or_else(|| "later".to_string(), |t| t.format("%-I:%M %p").to_string());
                (
                    format!("{} until {when}", reason.map_or("Paused", |r| r.label())),
                    rgba(0xffcf70ff),
                )
            }
            AccountState::NeedsLogin => ("Needs sign-in".to_string(), rgba(0xff8a80ff)),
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
            .gap_2()
            .px_2()
            .py_1p5()
            .rounded(px(6.))
            .child(div().w(px(20.)).text_color(glass::faint()).child(format!("{}.", ix + 1)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .child(account.label.clone())
                    .child(div().text_size(px(12.)).text_color(glass::muted()).child(kind)),
            )
            .child(div().text_size(px(12.)).text_color(state_colour).child(state_text));

        // Move up or down in the order accounts are tried.
        for (label, target) in
            [("↑", ix.checked_sub(1)), ("↓", Some(ix + 1).filter(|t| *t < order.len()))]
        {
            let Some(target) = target else { continue };
            let (ids, agent) = (order.to_vec(), agent.clone());
            row = row.child(
                button(SharedString::from(format!("move-{label}-{id}")), label).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let mut ids = ids.clone();
                        ids.swap(ix, target);
                        let result = this.workspace.read(cx).core().reorder_accounts(&agent, &ids);
                        this.report(result.map_err(|e| e.to_string()), cx);
                    }),
                ),
            );
        }
        if account.kind == AccountKind::Profile {
            let (a, b) = (id.clone(), id.clone());
            row = row
                .child(button(SharedString::from(format!("signin-{id}")), "Sign in").on_click(
                    cx.listener(move |this, _, _, cx| {
                        let account = a.clone();
                        this.workspace.update(cx, |w, cx| w.sign_in_account(&account, cx));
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
        row =
            row.child(small_toggle(SharedString::from(format!("enable-{id}")), enabled).on_click(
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
        row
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

    fn save_new_account(&mut self, cx: &mut Context<Self>) {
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
            Ok(Some(account_id)) => {
                self.workspace.update(cx, |w, cx| w.sign_in_account(&account_id, cx))
            }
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

fn field(input: Entity<TextInput>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .px_2()
        .py_1()
        .rounded(px(6.))
        .bg(rgba(0xffffff14))
        .border_1()
        .border_color(glass::edge())
        .child(input)
}

fn small_toggle(id: SharedString, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(30.))
        .h(px(18.))
        .p(px(2.))
        .rounded_full()
        .cursor_pointer()
        .bg(if on { rgba(0x34c759ff) } else { rgba(0xffffff26) })
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(14.)).rounded_full().bg(rgba(0xffffffff)))
}
