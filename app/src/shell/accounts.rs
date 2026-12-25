//! Settings › Providers › accounts: several accounts per agent, the order
//! they are tried in, and automatic switching when one hits its limit.
//!
//! A separate sign-in (profile) has its own CLI config folder; signing it in
//! runs the CLI's login in the page's terminal with that folder. The login
//! page is the catch: a browser already signed in to the site approves the
//! *same* person again without asking, so the page offers a fresh browser
//! profile per account and checks who actually signed in afterwards.

use bhippi_core::{AccountState, AccountStatus};
use bhippi_protocol::{Account, AccountKind, AccountStatusReport, ExhaustedReason, SwitchStrategy};
use bhippi_terminal::{TabId, TerminalTabsEvent};
use bhippi_ui::TextInput;
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::{CARD_PAD, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI};
use chrono::{Local, TimeZone};
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, FontWeight, SharedString, Window, div, prelude::*,
    px,
};

use super::settings::{
    Section, button, choices, dot, icon_button, input_box, note, note_row, section, setting_row,
    toggle,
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

/// A separate sign-in being signed in, in the provider page's terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInFlow {
    pub agent_id: String,
    pub account_id: String,
    /// The terminal tab running the CLI's login.
    pub tab: Option<TabId>,
    /// The sign-in page, once the CLI printed it (or handed it to Bhippi).
    pub url: Option<String>,
    /// How the page was opened by itself, e.g. "a Chrome incognito window".
    pub opened: Option<String>,
    pub outcome: SignInOutcome,
}

/// Where a sign-in stands, as far as the page can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInOutcome {
    /// The CLI is still waiting for the browser.
    Waiting,
    /// Asking the CLI who is signed in now.
    Checking,
    /// Signed in, as the account says (its identity is on the account).
    SignedIn,
    /// The CLI says nobody is signed in for this account.
    NotSignedIn,
    /// The check itself failed.
    Failed(String),
}

/// The site whose login the CLI opens, as the user knows it.
fn sign_in_site(agent_id: &str) -> &'static str {
    match agent_id {
        "claude" => "claude.ai",
        "codex" => "chatgpt.com",
        _ => "the sign-in site",
    }
}

/// The account chats use now: the ready one that ran a turn last.
pub(crate) fn active_account(accounts: &[AccountStatus]) -> Option<&str> {
    accounts
        .iter()
        .filter(|s| s.state == AccountState::Ready)
        .filter_map(|s| s.account.last_used_at.map(|at| (at, s.account.id.as_str())))
        .max_by_key(|(at, _)| *at)
        .map(|(_, id)| id)
}

/// What an account row says about its state ("Active", "Limit reached until
/// 4:30 PM"); `time` formats a Unix time for it.
pub(crate) fn status_label(
    state: &AccountState,
    active: bool,
    time: impl Fn(i64) -> String,
) -> String {
    match state {
        AccountState::Ready if active => "Active".into(),
        AccountState::Ready => "Available".into(),
        AccountState::Exhausted { until, reason } => {
            let what = match reason {
                Some(ExhaustedReason::RateLimit) => "Rate limited",
                Some(ExhaustedReason::AuthExpired) => "Needs sign-in",
                None => "Paused",
                Some(_) => "Limit reached",
            };
            format!("{what} until {}", time(*until))
        }
        AccountState::NeedsLogin => "Needs sign-in".into(),
        AccountState::Disabled => "Off".into(),
    }
}

/// "4:30 PM" (or "Tue 4:30 PM" when not today).
fn local_time(unix: i64) -> String {
    let Some(at) = Local.timestamp_opt(unix, 0).single() else { return "later".into() };
    if at.date_naive() == Local::now().date_naive() {
        at.format("%-I:%M %p").to_string()
    } else {
        at.format("%a %-I:%M %p").to_string()
    }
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
                    "When an account hits a usage or rate limit, the chat goes on with the next \
                     available account, with a summary of the conversation so far.",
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
    /// move up or down, sign in and out, and on/off.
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
        if let Some(flow) = self.settings.sign_in.as_ref().filter(|f| f.agent_id == agent_id) {
            rows.push(self.render_sign_in_flow(flow, &accounts, cx));
        }
        let order: Vec<String> = accounts.iter().map(|s| s.account.id.clone()).collect();
        let all: Vec<Account> = accounts.iter().map(|s| s.account.clone()).collect();
        let active = active_account(&accounts).map(str::to_string);
        for (ix, status) in accounts.iter().enumerate() {
            let is_active = active.as_deref() == Some(status.account.id.as_str());
            rows.push(self.render_account_row(status, ix, &order, is_active, cx));
            if let Some(same) = bhippi_core::duplicate_of(&status.account, &all) {
                let number = order.iter().position(|id| *id == same.id).map_or(0, |p| p + 1);
                rows.push(self.render_duplicate_warning(&status.account, number, &same.label, cx));
            }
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
                .child(input_box(new.label.clone(), 220.));
            if let Some(key) = &new.key {
                form = form.child(input_box(key.clone(), 280.));
            }
            let save = if new.key.is_some() { "Add" } else { "Add and sign in" };
            form =
                form.child(button("account-save", save).on_click(
                    cx.listener(|this, _, window, cx| this.save_new_account(window, cx)),
                ))
                .child(button("account-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.new_account = None;
                        cx.notify();
                    },
                )));
            let hint = if new.key.is_some() {
                "The key is kept in Windows Credential Manager, never in Bhippi's database. It is \
                 visible while you type it."
                    .to_string()
            } else {
                format!(
                    "Name it after its email (e.g. you@work.com) or anything else. Bhippi gives \
                     it its own sign-in folder and opens the CLI's sign-in below; sign in there \
                     with the {} account you want to add.",
                    sign_in_site(agent_id)
                )
            };
            div().flex().flex_col().gap(px(SPACE_MD)).child(form).child(note(hint))
        } else {
            let mut actions = div().flex().flex_wrap().gap(px(SPACE_MD));
            if kinds.contains(&AccountKind::Profile) {
                let id = agent_id.to_string();
                actions = actions.child(
                    icon_button(
                        SharedString::from(format!("add-profile-{agent_id}")),
                        Icon::Plus,
                        "Add account",
                    )
                    .tooltip(bhippi_ui::kit::tooltip("Another sign-in with a different email"))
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
            if !accounts.is_empty() {
                let id = agent_id.to_string();
                actions = actions.child(
                    icon_button(
                        SharedString::from(format!("check-accounts-{agent_id}")),
                        Icon::Refresh,
                        "Check sign-ins",
                    )
                    .tooltip(bhippi_ui::kit::tooltip(
                        "Ask the CLI who each account is signed in as",
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.check_all_accounts(&id, cx))),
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
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let account = &status.account;
        let id = account.id.clone();
        let state_text = status_label(&status.state, active, local_time);
        let state_colour = match &status.state {
            AccountState::Ready if active => glass::accent(),
            AccountState::Ready => glass::success(),
            AccountState::Exhausted { .. } => glass::warn(),
            AccountState::NeedsLogin => glass::danger(),
            AccountState::Disabled => glass::faint(),
        };
        let kind = match account.kind {
            AccountKind::Default => "the CLI's own sign-in",
            AccountKind::Profile => "separate sign-in",
            AccountKind::ApiKey => "API key",
        };
        let who = account.identity.as_ref().and_then(|i| i.summary());
        let agent = account.agent_id.clone();
        let enabled = account.enabled;
        let signing_in = self.settings.sign_in.as_ref().is_some_and(|f| f.account_id == id);

        let mut row = div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .px(px(CARD_PAD))
            .py(px(SPACE_LG))
            .when(signing_in, |r| r.bg(glass::tint(glass::accent(), 0.06)))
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
                            .flex_wrap()
                            .items_center()
                            .gap(px(SPACE_XS + 2.))
                            .text_size(px(TEXT_META))
                            .text_color(glass::muted())
                            .child(dot(state_colour))
                            .child(state_text)
                            .children(who.map(|w| format!("\u{b7} {w}")))
                            .child(format!("\u{b7} {kind}")),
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
            let a = id.clone();
            row = if account.needs_login || account.identity.is_none() {
                row.child(button(SharedString::from(format!("signin-{id}")), "Sign in").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.sign_in_account_here(&a, window, cx)
                    }),
                ))
            } else {
                row.child(
                    button(SharedString::from(format!("signout-{id}")), "Sign out")
                        .tooltip(bhippi_ui::kit::tooltip(
                            "Signs out this account only (its own folder)",
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| this.sign_out_account(&a, cx))),
                )
            };
        } else if account.kind == AccountKind::Default {
            let a = id.clone();
            row = row.child(
                button(SharedString::from(format!("check-{id}")), "Check")
                    .tooltip(bhippi_ui::kit::tooltip("Ask the CLI who it is signed in as"))
                    .on_click(cx.listener(move |this, _, _, cx| this.check_account_here(&a, cx))),
            );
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
        row = row.child(
            toggle(SharedString::from(format!("enable-{id}")), enabled)
                .tooltip(bhippi_ui::kit::tooltip(if enabled {
                    "Used by chats"
                } else {
                    "Never used"
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let result = this.workspace.read(cx).core().set_account_enabled(&a, !enabled);
                    this.report(result.map_err(|e| e.to_string()), cx);
                })),
        );
        if account.kind != AccountKind::Default {
            let a = id.clone();
            row = row.child(button(SharedString::from(format!("remove-{id}")), "Remove").on_click(
                cx.listener(move |this, _, _, cx| {
                    if this.settings.sign_in.as_ref().is_some_and(|f| f.account_id == a) {
                        this.settings.sign_in = None;
                    }
                    let result = this.workspace.read(cx).core().remove_account(&a).map(|_| ());
                    this.report(result.map_err(|e| e.to_string()), cx);
                }),
            ));
        }
        row.into_any_element()
    }

    /// "This is the same account as #1": signed in as someone already listed.
    fn render_duplicate_warning(
        &self,
        account: &Account,
        number: usize,
        other: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = account.id.clone();
        let site = sign_in_site(&account.agent_id);
        let mut strip = div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .mx(px(CARD_PAD))
            .mb(px(SPACE_LG))
            .px(px(SPACE_LG))
            .py(px(SPACE_MD))
            .rounded(px(bhippi_ui::theme::RADIUS_SM))
            .bg(glass::tint(glass::warn(), 0.12))
            .border_1()
            .border_color(glass::tint(glass::warn(), 0.35))
            .text_size(px(TEXT_META))
            .child(dot(glass::warn()))
            .child(div().flex_1().min_w_0().child(format!(
                "This is the same account as #{number} ({other}). Sign in with a different \
                 email; if your browser is signed in to {site} as #{number}, use Bhippi's fresh \
                 browser or a private window."
            )));
        if account.kind == AccountKind::Profile {
            strip = strip.child(
                button(SharedString::from(format!("dup-signin-{id}")), "Sign in again").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.sign_in_account_here(&id, window, cx)
                    }),
                ),
            );
        }
        strip.into_any_element()
    }

    /// The steps of a sign-in in progress, with the sign-in page's buttons.
    fn render_sign_in_flow(
        &self,
        flow: &SignInFlow,
        accounts: &[AccountStatus],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = glass::theme();
        let account = accounts.iter().map(|s| &s.account).find(|a| a.id == flow.account_id);
        let label = account.map_or("the new account", |a| a.label.as_str()).to_string();
        let site = sign_in_site(&flow.agent_id);
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .mx(px(CARD_PAD))
            .my(px(SPACE_LG))
            .p(px(SPACE_LG))
            .rounded(px(bhippi_ui::theme::RADIUS_SM))
            .bg(glass::tint(theme.accent, 0.08))
            .border_1()
            .border_color(glass::tint(theme.accent, 0.3))
            .child(
                div()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Signing in \u{201c}{label}\u{201d}")),
            )
            .child(note(format!(
                "Sign in on {site} with the account you want to add. Bhippi opens the page in a \
                 private window of your browser, so the account you are already signed in to is \
                 not picked again. This card updates by itself when the sign-in finishes."
            )));

        match &flow.url {
            None if flow.outcome == SignInOutcome::Waiting => {
                card =
                    card.child(note("Waiting for the CLI's sign-in link in the terminal below…"));
            }
            None => {}
            Some(url) => {
                let (fresh, copy) = (url.clone(), url.clone());
                let account_id = flow.account_id.clone();
                if let Some(how) = &flow.opened {
                    card = card.child(note(format!(
                        "Opened in {how}. Finish signing in there; you can close that window \
                         afterwards."
                    )));
                }
                card = card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(SPACE_SM))
                        .child(
                            icon_button(
                                "signin-open-private",
                                Icon::ExternalLink,
                                if flow.opened.is_some() {
                                    "Open private window again"
                                } else {
                                    "Open in a private window"
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.open_sign_in_private(cx))),
                        )
                        .child(
                            icon_button("signin-open-fresh", Icon::Globe, "Use Bhippi's browser")
                                .tooltip(bhippi_ui::kit::tooltip(
                                    "An empty browser of its own for this account: no other login is there",
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_sign_in_fresh(&account_id, &fresh, window, cx)
                                })),
                        )
                        .child(icon_button("signin-copy", Icon::File, "Copy link").on_click(
                            cx.listener(move |this, _, _, cx| {
                                bhippi_ui::outside::copy(cx, ClipboardItem::new_string(copy.clone()));
                                this.settings.notice = Some((
                                    Section::Providers,
                                    "Sign-in link copied. Paste it into a private window.".into(),
                                ));
                                cx.notify();
                            }),
                        )),
                );
            }
        }

        let account_id = flow.account_id.clone();
        let outcome = match &flow.outcome {
            SignInOutcome::Waiting => None,
            SignInOutcome::Checking => {
                Some(("Checking who signed in…".to_string(), theme.text_muted))
            }
            SignInOutcome::SignedIn => {
                let who = account
                    .and_then(|a| a.identity.as_ref())
                    .and_then(|i| i.summary())
                    .unwrap_or_else(|| "this account".into());
                Some((format!("Signed in as {who}."), glass::success()))
            }
            SignInOutcome::NotSignedIn => Some((
                "Not signed in yet. Finish in the browser, or sign in again.".to_string(),
                glass::warn(),
            )),
            SignInOutcome::Failed(why) => {
                Some((format!("Could not check the sign-in: {why}"), glass::danger()))
            }
        };
        let mut footer = div().flex().flex_wrap().items_center().gap(px(SPACE_SM));
        if let Some((text, colour)) = outcome {
            footer = footer.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS + 2.))
                    .flex_1()
                    .min_w_0()
                    .text_size(px(TEXT_META))
                    .child(dot(colour))
                    .child(text),
            );
        } else {
            footer = footer.child(div().flex_1());
        }
        let again = account_id.clone();
        footer = footer
            .child(button("signin-check", "Check now").on_click(
                cx.listener(move |this, _, _, cx| this.check_account_here(&account_id, cx)),
            ))
            .child(button("signin-again", "Sign in again").on_click(cx.listener(
                move |this, _, window, cx| this.sign_in_account_here(&again, window, cx),
            )))
            .child(button("signin-done", "Done").on_click(cx.listener(|this, _, _, cx| {
                this.settings.sign_in = None;
                cx.notify();
            })));
        card.child(footer).into_any_element()
    }

    /// The model picker's "New account" form was filled in. With a key the
    /// account is saved and nothing else opens. Without one it is a separate
    /// sign-in of the CLI's own: the account is made and its sign-in starts,
    /// with this agent's page in Settings › Providers showing how it goes
    /// (the CLI's login runs in the terminal there).
    pub(super) fn add_account_from_picker(
        &mut self,
        agent_id: &str,
        label: Option<&str>,
        key: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = label.map(str::to_string).unwrap_or_else(|| {
            let n = self.workspace.read(cx).core().accounts(agent_id).len().max(1) + 1;
            format!("Account {n}")
        });
        let made = match key {
            Some(key) => self
                .workspace
                .read(cx)
                .core()
                .add_api_key_account(agent_id, &label, key)
                .map(|_| None),
            None => {
                let root = crate::workspace::accounts_ui::profiles_root();
                self.workspace
                    .read(cx)
                    .core()
                    .create_profile_account(agent_id, &label, &root)
                    .map(|account| Some(account.id))
            }
        };
        match made {
            Ok(Some(account_id)) => {
                self.open_provider_page(agent_id, cx);
                self.sign_in_account_here(&account_id, window, cx);
            }
            // A key account is ready as it is: the pickers list it now.
            Ok(None) => self.workspace.update(cx, |w, cx| w.push_composer_state(cx)),
            Err(err) => self.error = Some(format!("Could not add the account: {err}").into()),
        }
        cx.notify();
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
        let placeholder = match kind {
            AccountKind::ApiKey => "Name, e.g. Work key",
            _ => "Name or email, e.g. you@work.com",
        };
        let label = input(placeholder, cx);
        let key = (kind == AccountKind::ApiKey).then(|| input("API key", cx));
        label.update(cx, |l, _| l.focus(window));
        self.settings.new_account =
            Some(NewAccount { agent_id: agent_id.to_string(), kind, label, key });
        cx.notify();
    }

    fn save_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = self.settings.new_account.take() else { return };
        let label = new.label.read(cx).text().trim().to_string();
        let label = if label.is_empty() {
            let n = self.workspace.read(cx).core().accounts(&new.agent_id).len().max(1) + 1;
            format!("Account {n}")
        } else {
            label
        };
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

    /// Watches the provider page's terminal: a sign-in page printed, or the
    /// login finished (the CLI exits), for the account being signed in.
    pub(super) fn on_provider_terminal_event(
        &mut self,
        event: &TerminalTabsEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(flow) = self.settings.sign_in.as_mut() else { return };
        match event {
            TerminalTabsEvent::SignInUrl { tab, url } if flow.tab == Some(*tab) => {
                flow.url = Some(url.clone());
                if flow.opened.is_none() {
                    self.open_sign_in_private(cx);
                }
                cx.notify();
            }
            TerminalTabsEvent::Exited { tab, .. } if flow.tab == Some(*tab) => {
                let account_id = flow.account_id.clone();
                self.check_account_here(&account_id, cx);
            }
            _ => {}
        }
    }

    /// The CLI handed its sign-in page to Bhippi (`BROWSER` in the sign-in
    /// terminal): show the page's buttons for that account.
    pub(crate) fn on_sign_in_url(&mut self, account_id: &str, url: String, cx: &mut Context<Self>) {
        let account = self.workspace.read(cx).core().account_by_id(account_id);
        let Some(account) = account else { return };
        match self.settings.sign_in.as_mut().filter(|f| f.account_id == account_id) {
            Some(flow) => flow.url = Some(url),
            None => {
                self.settings.sign_in = Some(SignInFlow {
                    agent_id: account.agent_id.clone(),
                    account_id: account_id.to_string(),
                    tab: None,
                    url: Some(url),
                    opened: None,
                    outcome: SignInOutcome::Waiting,
                })
            }
        }
        // Open the page at once, in a window with no login of its own.
        if self.settings.sign_in.as_ref().is_some_and(|f| f.opened.is_none()) {
            self.open_sign_in_private(cx);
        }
        if !self.settings_open || self.settings.provider.as_deref() != Some(&account.agent_id) {
            self.open_settings(Section::Providers, cx);
            self.settings.provider = Some(account.agent_id.clone());
        }
        cx.notify();
    }

    /// Opens the sign-in page in a private window of the user's browser: no
    /// login there yet (so the right account is added), Google sign-in works,
    /// and the CLI's `localhost` callback is reachable.
    fn open_sign_in_private(&mut self, cx: &mut Context<Self>) {
        let Some(flow) = self.settings.sign_in.as_mut() else { return };
        let Some(url) = flow.url.clone() else { return };
        match crate::private_browser::open(&url) {
            Ok(how) => flow.opened = Some(how),
            Err(why) => {
                // Not retried by itself; the buttons stay.
                flow.opened = Some("no window (use Copy link)".into());
                self.error = Some(
                    format!("Could not open a private window: {why}. Use Copy link instead.")
                        .into(),
                );
            }
        }
        cx.notify();
    }

    /// Opens the sign-in page in the built-in browser, in an empty profile
    /// of the account's own.
    fn open_sign_in_fresh(
        &mut self,
        account_id: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = self.workspace.read(cx).core().account_by_id(account_id);
        let Some(dir) = account.as_ref().and_then(bhippi_core::sign_in_browser_dir) else {
            self.error = Some("This account has no folder for a browser of its own.".into());
            cx.notify();
            return;
        };
        self.close_settings(cx);
        let opened = self.workspace.update(cx, |w, cx| w.open_sign_in_page(url, dir, window, cx));
        if !opened {
            self.error = Some(
                "The built-in browser is unavailable. Use Copy link and a private window.".into(),
            );
        }
        cx.notify();
    }

    /// Asks the account's CLI who it is signed in as, and shows the answer.
    pub(super) fn check_account_here(&mut self, account_id: &str, cx: &mut Context<Self>) {
        if let Some(flow) = self.settings.sign_in.as_mut().filter(|f| f.account_id == account_id) {
            flow.outcome = SignInOutcome::Checking;
        }
        let checked = self.workspace.read(cx).core().check_account(account_id);
        let account_id = account_id.to_string();
        cx.spawn(async move |this, cx| {
            let result = checked.recv().await.unwrap_or_else(|_| Err("no answer".into()));
            this.update(cx, |this, cx| this.on_account_checked(&account_id, result, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn on_account_checked(
        &mut self,
        account_id: &str,
        result: Result<AccountStatusReport, String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(flow) = self.settings.sign_in.as_mut().filter(|f| f.account_id == account_id) {
            flow.outcome = match &result {
                Ok(report) if report.logged_in == Some(false) => SignInOutcome::NotSignedIn,
                Ok(_) => SignInOutcome::SignedIn,
                Err(why) => SignInOutcome::Failed(why.clone()),
            };
        }
        cx.notify();
    }

    /// Checks every account of the agent (except API keys), e.g. on opening
    /// its page, so each row shows who it is.
    pub(super) fn check_all_accounts(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .workspace
            .read(cx)
            .core()
            .accounts(agent_id)
            .into_iter()
            .filter(|s| s.account.kind != AccountKind::ApiKey)
            .map(|s| s.account.id)
            .collect();
        for id in ids {
            self.check_account_here(&id, cx);
        }
    }

    /// Signs one separate sign-in out (its own folder only).
    fn sign_out_account(&mut self, account_id: &str, cx: &mut Context<Self>) {
        let done = self.workspace.read(cx).core().sign_out_account(account_id);
        cx.spawn(async move |this, cx| {
            let result = done.recv().await.unwrap_or_else(|_| Err("no answer".into()));
            this.update(cx, |this, cx| {
                if let Err(why) = result {
                    this.error = Some(format!("Signing out did not finish: {why}").into());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn status(id: &str, state: AccountState, last_used_at: Option<i64>) -> AccountStatus {
        AccountStatus {
            account: Account {
                id: id.into(),
                agent_id: "claude".into(),
                label: id.into(),
                kind: AccountKind::Profile,
                profile_dir: None,
                priority: 0,
                enabled: true,
                exhausted_until: None,
                exhausted_reason: None,
                needs_login: false,
                last_used_at,
                created_at: 0,
                identity: None,
            },
            state,
        }
    }

    #[test]
    fn the_active_account_is_the_ready_one_used_last() {
        let used_up =
            AccountState::Exhausted { until: 9, reason: Some(ExhaustedReason::UsageLimit) };
        let list = [
            status("a", used_up, Some(30)),
            status("b", AccountState::Ready, Some(20)),
            status("c", AccountState::Ready, Some(10)),
            status("d", AccountState::Ready, None),
        ];
        assert_eq!(active_account(&list), Some("b"));
        assert_eq!(active_account(&list[3..]), None);
    }

    #[test]
    fn rows_say_where_each_account_stands() {
        let at = |_: i64| "4:30 PM".to_string();
        assert_eq!(status_label(&AccountState::Ready, true, at), "Active");
        assert_eq!(status_label(&AccountState::Ready, false, at), "Available");
        let limit = AccountState::Exhausted { until: 1, reason: Some(ExhaustedReason::UsageLimit) };
        assert_eq!(status_label(&limit, false, at), "Limit reached until 4:30 PM");
        let rate = AccountState::Exhausted { until: 1, reason: Some(ExhaustedReason::RateLimit) };
        assert_eq!(status_label(&rate, false, at), "Rate limited until 4:30 PM");
        assert_eq!(status_label(&AccountState::NeedsLogin, false, at), "Needs sign-in");
        assert_eq!(status_label(&AccountState::Disabled, false, at), "Off");
    }
}
