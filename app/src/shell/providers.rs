//! Settings › Providers: every agent CLI with its status and a switch for
//! chats, and per agent a detail view: install, update and sign-in (in a
//! terminal on the page), its chat models, the model and effort new chats
//! start with, its accounts and account switching.

use bhippi_core::AgentInfo;
use bhippi_terminal::TerminalTabs;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::logos::provider_logo;
use bhippi_ui::theme::{
    CARD_PAD, ICON_SM, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_META,
    TEXT_TITLE, TEXT_UI,
};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Rgba, SharedString, Window, div, prelude::*, px,
};

use super::model_shop::{delete_question, loses_files};
use super::settings::{
    AddressForm, Section, button, dot, icon_button, input_box, note, note_row, page, pick_button,
    section, setting_block, setting_row, toggle,
};
use super::{Shell, glass};
use crate::prefs;

/// Where an agent CLI stands, as the Providers list shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderState {
    /// Not found on this PC.
    Missing,
    /// Found, but its sign-in is missing or expired.
    SignInNeeded,
    /// Found and not signed out, but asking it for its models failed (its
    /// handshake broke, it timed out, …): chats would fail too.
    NotWorking,
    /// A newer CLI is out (or an update the user started is running).
    UpdateAvailable,
    Updating,
    /// Found and signed in (or nothing says otherwise).
    Ready {
        signed_in: bool,
    },
}

impl ProviderState {
    pub fn of(
        installed: bool,
        logged_in: Option<bool>,
        models_error: Option<&str>,
        update: bool,
        updating: bool,
    ) -> Self {
        if !installed {
            return Self::Missing;
        }
        if updating {
            return Self::Updating;
        }
        let signed_out = logged_in == Some(false)
            || models_error.is_some_and(crate::workspace::agents::is_sign_in_error);
        if signed_out {
            Self::SignInNeeded
        } else if models_error.is_some() {
            Self::NotWorking
        } else if update {
            Self::UpdateAvailable
        } else {
            Self::Ready { signed_in: logged_in == Some(true) }
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Missing => "Missing CLI",
            Self::SignInNeeded => "Sign in needed",
            Self::NotWorking => "Not working",
            Self::UpdateAvailable => "Update available",
            Self::Updating => "Updating…",
            Self::Ready { signed_in: true } => "Signed in",
            Self::Ready { signed_in: false } => "Ready",
        }
    }

    /// Can run chats now (an update does not stop it).
    pub const fn connected(self) -> bool {
        matches!(self, Self::Ready { .. } | Self::UpdateAvailable | Self::Updating)
    }

    fn color(self) -> Rgba {
        match self {
            Self::Missing => glass::faint(),
            Self::SignInNeeded => glass::warn(),
            Self::NotWorking => glass::danger(),
            Self::UpdateAvailable | Self::Updating => glass::accent(),
            Self::Ready { .. } => glass::success(),
        }
    }
}

/// "N connected · M in chat" for the Connections card.
pub fn connections_summary(states: &[(ProviderState, bool)]) -> String {
    let connected = states.iter().filter(|(s, _)| s.connected()).count();
    let in_chat = states.iter().filter(|(s, on)| s.connected() && *on).count();
    format!("{CONNECTIONS} · {connected} connected · {in_chat} in chat")
}

/// The title of the card listing every agent CLI.
const CONNECTIONS: &str = "Connections";

/// What the provider page says about an agent's usage limits.
pub fn limits_note(agent_id: &str, name: &str) -> String {
    if agent_id == crate::local_models::AGENT {
        "No limits: these models run on this PC.".to_string()
    } else if bhippi_protocol::reports_usage_limits(agent_id) {
        format!(
            "{name} reports its plan limits while a chat runs: see the composer's usage ring \
             and the Usage panel."
        )
    } else {
        format!("Limits not reported by {name}.")
    }
}

/// A provider's logo on its tile (or its first letter), `size` square.
pub(super) fn logo_tile(name: &str, size: f32) -> AnyElement {
    let theme = glass::theme();
    match provider_logo(name) {
        Some(logo) => logo.on_tile(size).into_any_element(),
        None => div()
            .flex_none()
            .size(px(size))
            .rounded(px(RADIUS_SM))
            .bg(theme.bg_active)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(TEXT_META))
            .child(name.chars().next().unwrap_or('?').to_string())
            .into_any_element(),
    }
}

impl Shell {
    /// The agents Providers lists (the demo agent only when it is installed).
    pub(super) fn provider_agents(&self, cx: &gpui::App) -> Vec<AgentInfo> {
        self.workspace
            .read(cx)
            .agents()
            .iter()
            .filter(|a| a.id != crate::workspace::DEMO_AGENT)
            .cloned()
            .collect()
    }

    pub(super) fn provider_state(&self, agent: &AgentInfo, cx: &gpui::App) -> ProviderState {
        let extras = self.workspace.read(cx).agent_extras(&agent.id);
        let models_error = extras
            .and_then(|e| e.models.as_ref())
            .and_then(|m| m.as_ref().err())
            .map(String::as_str);
        ProviderState::of(
            agent.install.is_some(),
            agent.install.as_ref().and_then(|i| i.logged_in),
            models_error,
            extras.is_some_and(|e| e.update_available().is_some()),
            extras.is_some_and(|e| e.updating),
        )
    }

    pub(super) fn render_providers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agents = self.provider_agents(cx);
        if let Some(id) = self.settings.provider.clone()
            && let Some(agent) = agents.iter().find(|a| a.id == id)
        {
            return self.render_provider_detail(agent, window, cx);
        }
        let off = prefs::providers_off(&self.store);
        let states: Vec<(ProviderState, bool)> =
            agents.iter().map(|a| (self.provider_state(a, cx), !off.contains(&a.id))).collect();
        let mut rows: Vec<AnyElement> = Vec::new();
        if agents.is_empty() {
            rows.push(note_row("Looking for agent CLIs on this PC…"));
        }
        for (agent, (state, on)) in agents.iter().zip(&states) {
            rows.push(self.render_provider_row(agent, *state, *on, cx));
        }
        let refresh = icon_button("providers-refresh", Icon::Refresh, "Refresh")
            .tooltip(kit::tooltip("Look for agent CLIs again and ask them for their models"))
            .on_click(cx.listener(|this, _, _, cx| {
                std::thread::spawn(crate::local_models::others::look_at_all);
                this.workspace.update(cx, |w, cx| w.redetect_agents(cx));
                this.settings.notice =
                    Some((Section::Providers, "Looking for agent CLIs again…".into()));
                cx.notify();
            }))
            .into_any_element();
        page(Section::Providers, Some(refresh))
            .children(self.page_notice(Section::Providers))
            .child(self.open_model_catalog(cx))
            .child(self.render_other_models(cx))
            .child(section(
                connections_summary(&states),
                std::iter::once(note_row(
                    "Bhippi uses the agent CLIs you already have and your own sign-in for each. \
                     None is required. The switch takes an agent out of the chat pickers; \
                     click a row for its sign-in, models and accounts.",
                ))
                .chain(rows),
            ))
            .child(self.render_account_switching(cx))
            .child(self.render_turn_robustness(cx))
            .into_any_element()
    }

    /// The models that run on this PC: download, load, eject.
    fn open_model_catalog(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::local_models::{self, server};
        use bhippi_ui::limits::LocalPhase;
        let mut rows = vec![setting_row(
            "Get models",
            "Free models that run on this PC. Pick one in a chat and it loads by itself; pick \
             another and it is ejected.",
            icon_button("models-get", Icon::Search, "Get models")
                .tooltip(kit::tooltip("Search Hugging Face and download"))
                .on_click(cx.listener(|this, _, window, cx| this.open_model_shop(window, cx))),
        )];
        for m in local_models::models() {
            let facts = server::facts(m);
            let button = |icon, label: &'static str, tip: &'static str| {
                icon_button(format!("local-{}-{label}", m.id), icon, label)
                    .tooltip(kit::tooltip(tip))
            };
            let (status, control) = match &facts.phase {
                LocalPhase::Missing => (
                    "Not on this PC".to_string(),
                    Some(
                        button(Icon::Download, "Download", "Download it from Hugging Face")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.download_local_model(m, cx);
                            })),
                    ),
                ),
                LocalPhase::Downloading(mib) => (
                    format!(
                        "Downloading \u{b7} {}",
                        bhippi_ui::limits::download_text(*mib, facts.size_mib)
                    ),
                    Some(
                        button(Icon::Stop, "Cancel", "Stop; the next try goes on from here")
                            .on_click(cx.listener(move |_, _, _, _| {
                                std::thread::spawn(move || server::cancel_download(m));
                            })),
                    ),
                ),
                LocalPhase::Off => (
                    "Ready to use".to_string(),
                    Some(button(Icon::Play, "Load", "Load it into memory now").on_click(
                        cx.listener(move |_, _, _, _| {
                            std::thread::spawn(move || server::load(m));
                        }),
                    )),
                ),
                LocalPhase::Loading => ("Loading".to_string(), None),
                LocalPhase::Ready => {
                    let context = facts.context.map(bhippi_ui::limits::tokens_short);
                    let parts = [
                        Some("Loaded".to_string()),
                        facts.mode.map(str::to_string),
                        context.map(|c| format!("{c} context")),
                        facts.writing.map(bhippi_ui::limits::speed_text),
                    ];
                    let eject = facts.mode.is_some().then(|| {
                        button(Icon::Close, "Eject", "Take it out of memory").on_click(cx.listener(
                            move |_, _, _, _| {
                                std::thread::spawn(move || server::eject(m));
                            },
                        ))
                    });
                    (parts.into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} "), eject)
                }
                LocalPhase::Failed(why) => (
                    why.clone(),
                    Some(button(Icon::Refresh, "Try again", "Try again").on_click(cx.listener(
                        move |this, _, _, cx| {
                            if crate::local_models::files(m).is_some() {
                                std::thread::spawn(move || server::load(m));
                            } else {
                                this.download_local_model(m, cx);
                            }
                        },
                    ))),
                ),
            };
            let asks_first = loses_files(&facts.phase);
            let bin = m.file.is_some().then(|| {
                kit::icon_button_sm(format!("local-{}-remove", m.id), Icon::Trash, &glass::theme())
                    .tooltip(kit::tooltip("Delete it from this PC"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if asks_first {
                            this.settings.removing_model = Some(m.id);
                            cx.notify();
                        } else {
                            this.remove_local_model(m, cx);
                        }
                    }))
            });
            let controls = div().flex().items_center().gap(px(SPACE_SM));
            let controls = if self.settings.removing_model == Some(m.id) {
                let (delete, keep) = delete_question(m);
                controls
                    .child(delete.on_click(
                        cx.listener(move |this, _, _, cx| this.remove_local_model(m, cx)),
                    ))
                    .child(keep.on_click(cx.listener(|this, _, _, cx| {
                        this.settings.removing_model = None;
                        cx.notify();
                    })))
            } else {
                controls.children(bin).children(control)
            };
            rows.push(setting_row(m.name, status, controls));
        }
        section("Open Models", rows)
    }

    fn remove_local_model(
        &mut self,
        model: &'static crate::local_models::LocalModel,
        cx: &mut Context<Self>,
    ) {
        use crate::local_models;
        self.settings.removing_model = None;
        if let Some(json) = local_models::remove(model)
            && let Err(why) = prefs::set(&self.store, local_models::SETTING, &json)
        {
            crate::diagnostics::log(&format!("saving the open models: {why:#}"));
        }
        cx.notify();
    }

    /// Models from LM Studio, Ollama and the user's own addresses.
    fn render_other_models(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::local_models::others;
        let mut rows = vec![note_row(
            "LM Studio and Ollama are found by themselves while they run. Any other program with \
             an OpenAI-style address can be added. Their models are in the chat's picker, under \
             Open Models.",
        )];
        for server in others::servers() {
            let place = format!("{}:{}", server.host, server.port);
            let status = match others::offers(&server.key) {
                None => format!("Not running \u{b7} {place}"),
                Some(o) if o.is_empty() => format!("Running, no models yet \u{b7} {place}"),
                Some(o) if o.len() == 1 => format!("1 model \u{b7} {place}"),
                Some(o) => format!("{} models \u{b7} {place}", o.len()),
            };
            let key = server.key.clone();
            let remove = key.starts_with("own").then(|| {
                icon_button(format!("address-remove-{key}"), Icon::Trash, "Remove")
                    .tooltip(kit::tooltip("Take this address out of the list"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = prefs::set(&this.store, others::SETTING, &others::remove(&key));
                        cx.notify();
                    }))
            });
            rows.push(setting_row(server.name, status, div().children(remove)));
        }
        let add = |cx: &mut Context<Self>| {
            icon_button("address-add", Icon::Plus, "Add")
                .on_click(cx.listener(|this, _, _, cx| this.add_model_address(cx)))
        };
        match &self.settings.address_form {
            None => rows.push(setting_row(
                "Add an address",
                "For example localhost:8000 or 192.168.1.5:1234",
                icon_button("address-open", Icon::Plus, "Add address").on_click(cx.listener(
                    |this, _, window, cx| {
                        let input = cx.new(|cx| {
                            let mut input = bhippi_ui::TextInput::new(cx);
                            input.set_placeholder("localhost:1234", cx);
                            input.set_max_lines(1, cx);
                            input
                        });
                        window.focus(&gpui::Focusable::focus_handle(&input, cx));
                        let enter = cx.subscribe(&input, |this: &mut Self, _, event, cx| {
                            if matches!(event, bhippi_ui::TextInputEvent::Submit(_)) {
                                this.add_model_address(cx);
                            }
                        });
                        this.settings.address_form =
                            Some(AddressForm { input, wrong: None, _enter: enter });
                        cx.notify();
                    },
                )),
            )),
            Some(AddressForm { input, wrong, .. }) => {
                let cancel =
                    button("address-cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.settings.address_form = None;
                        cx.notify();
                    }));
                rows.push(setting_row(
                    "Add an address",
                    wrong.clone().unwrap_or_else(|| "http only, no key needed".to_string()),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .child(input_box(input.clone(), 220.))
                        .child(add(cx))
                        .child(cancel),
                ));
            }
        }
        section("From other apps", rows)
    }

    fn add_model_address(&mut self, cx: &mut Context<Self>) {
        use crate::local_models::others;
        let Some(form) = &mut self.settings.address_form else { return };
        match others::add(form.input.read(cx).text()) {
            Ok((server, json)) => {
                self.settings.address_form = None;
                if let Err(why) = prefs::set(&self.store, others::SETTING, &json) {
                    crate::diagnostics::log(&format!("saving a model address: {why:#}"));
                }
                std::thread::spawn(move || others::look(&server));
            }
            Err(why) => form.wrong = Some(why),
        }
        cx.notify();
    }

    /// Downloads a model; a chat that already picked it gets it loaded.
    pub(super) fn download_local_model(
        &mut self,
        model: &'static crate::local_models::LocalModel,
        cx: &mut Context<Self>,
    ) {
        use crate::local_models::server;
        let wanted = self.workspace.read(cx).local_models_used().contains(&model.id);
        server::download(model, move || {
            if wanted {
                let _ = server::load(model);
            }
        });
    }

    fn render_provider_row(
        &self,
        agent: &AgentInfo,
        state: ProviderState,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = glass::theme();
        let hover = theme.bg_hover;
        let id = agent.id.clone();
        let toggle_id = agent.id.clone();
        let version = agent.install.as_ref().and_then(|i| i.version.clone());
        let lit = super::settings::row_matches(&agent.display_name, state.label());
        div()
            .id(SharedString::from(format!("provider-row-{}", agent.id)))
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .px(px(CARD_PAD))
            .py(px(SPACE_XL))
            .cursor_pointer()
            .when(lit, |r| r.bg(glass::tint(theme.accent, 0.08)))
            .hover(move |s| s.bg(hover))
            .child(logo_tile(&agent.display_name, 32.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_XS))
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(agent.display_name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_SM))
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(dot(state.color()))
                            .child(state.label())
                            .children(version.map(|v| format!("· {v}"))),
                    ),
            )
            .child(icon(Icon::ChevronRight).size(px(ICON_SM)).text_color(theme.text_faint))
            .child(
                toggle(SharedString::from(format!("provider-on-{}", agent.id)), on)
                    .tooltip(kit::tooltip(if on {
                        "Offered in chats"
                    } else {
                        "Not offered in chats"
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_provider_on(&toggle_id, !on, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settings.provider = Some(id.clone());
                this.settings.scroll.set_offset(gpui::Point::default());
                // Each account row shows who it is signed in as.
                this.check_all_accounts(&id, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn set_provider_on(&mut self, agent_id: &str, on: bool, cx: &mut Context<Self>) {
        if let Err(err) = prefs::set_provider_on(&self.store, agent_id, on) {
            self.error = Some(format!("Could not save: {err}").into());
        }
        self.workspace.update(cx, |w, cx| w.providers_changed(cx));
        cx.notify();
    }

    /// Opens (or reuses) the detail view's terminal and runs `command` in a
    /// new tab there, through cmd so the window stays open when it ends.
    fn run_in_provider_terminal(
        &mut self,
        agent_id: &str,
        title: String,
        command: String,
        env: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_program_in_provider_terminal(
            agent_id,
            title,
            "cmd.exe".into(),
            vec!["/k".into(), command],
            env,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn run_program_in_provider_terminal(
        &mut self,
        agent_id: &str,
        title: String,
        program: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bhippi_terminal::TabId> {
        let tabs = match &self.settings.provider_terminal {
            Some((id, tabs)) if id == agent_id => tabs.clone(),
            _ => {
                let prefs = prefs::terminal_prefs(&self.store, &self.settings.shells);
                let tabs = cx.new(|cx| {
                    let mut tabs = TerminalTabs::new(cx);
                    tabs.set_prefs(prefs, cx);
                    tabs
                });
                self.settings.provider_terminal_events =
                    Some(cx.subscribe(&tabs, |this, _, event, cx| {
                        this.on_provider_terminal_event(event, cx)
                    }));
                self.settings.provider_terminal = Some((agent_id.to_string(), tabs.clone()));
                tabs
            }
        };
        let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
        let result = tabs
            .update(cx, |tabs, cx| tabs.new_program(title, program, args, home, env, window, cx));
        let tab = match result {
            Ok(tab) => {
                tabs.update(cx, |tabs, cx| tabs.focus_active(window, cx));
                Some(tab)
            }
            Err(err) => {
                // The failed tab shows why and the command tried: no toast.
                crate::diagnostics::log(&format!("provider terminal: {err:#}"));
                None
            }
        };
        cx.notify();
        tab
    }

    /// Install: npm's install in the terminal when the CLI comes from npm,
    /// else the vendor's install page in the browser.
    fn install_provider(&mut self, agent_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if agent_id == crate::local_models::AGENT {
            // What is missing is OpenCode: its page installs it.
            return self.open_provider_page("opencode", cx);
        }
        let Some(source) = bhippi_services::cli_source(agent_id) else { return };
        match source.npm_package {
            Some(package) => self.run_in_provider_terminal(
                agent_id,
                "Install".into(),
                format!("npm install -g {package}"),
                Vec::new(),
                window,
                cx,
            ),
            None => bhippi_ui::outside::open_url(cx, source.install_page),
        }
    }

    /// Runs the agent's own CLI (from its Settings program path or where it
    /// was found) with `args` in the detail view's terminal, through cmd so
    /// the tab stays open when it ends.
    fn run_cli_in_provider_terminal(
        &mut self,
        agent_id: &str,
        title: String,
        args: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(program) = self.workspace.read(cx).agent_cli_program(agent_id) else {
            return false;
        };
        // Resolved for the pseudo console and left at a prompt when it ends.
        let launch = crate::terminal_launch::launch(&program, args, true);
        self.run_program_in_provider_terminal(
            agent_id,
            title,
            launch.program,
            launch.args,
            Vec::new(),
            window,
            cx,
        );
        true
    }

    fn sign_in_provider(&mut self, agent_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let args = crate::workspace::agents::sign_in_args(agent_id);
        if !self.run_cli_in_provider_terminal(agent_id, "Sign in".into(), args, window, cx) {
            self.settings.notice = Some((
                Section::Providers,
                "This agent has no command line to sign in with.".into(),
            ));
            cx.notify();
            return;
        }
        self.settings.notice = Some((
            Section::Providers,
            "Finish signing in in the terminal below, then press Check again.".into(),
        ));
    }

    /// Settings › Providers › this agent, e.g. from a composer's "Sign in".
    pub fn open_provider_page(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        if !self.settings_open || self.settings.provider.as_deref() != Some(agent_id) {
            self.open_settings(Section::Providers, cx);
            self.settings.provider = Some(agent_id.to_string());
            self.check_all_accounts(agent_id, cx);
        }
        cx.notify();
    }

    /// "Check again": detects the CLIs again and asks this one for its
    /// models past any cache (after signing in, say).
    fn check_provider_again(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        let id = agent_id.to_string();
        self.workspace.update(cx, |w, cx| w.check_agent_again(&id, cx));
        self.settings.notice = Some((Section::Providers, "Checking again…".into()));
        cx.notify();
    }

    /// A separate sign-in (profile account) in the detail view's terminal,
    /// with that account's environment: its own config folder, so the login
    /// lands there and nowhere else. The CLI's browser hand-off comes to
    /// Bhippi (`BROWSER`), which offers a fresh browser for the page instead
    /// of the user's own (possibly signed in as someone else).
    pub(super) fn sign_in_account_here(
        &mut self,
        account_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = match self.workspace.read(cx).core().sign_in_command(account_id) {
            Ok(command) => command,
            Err(err) => {
                self.error = Some(format!("Cannot sign this account in: {err}").into());
                cx.notify();
                return;
            }
        };
        let Some(account) = self.workspace.read(cx).core().account_by_id(account_id) else {
            return;
        };
        let agent_id = account.agent_id.clone();
        if self.settings.provider.as_deref() != Some(agent_id.as_str()) {
            self.settings.provider = Some(agent_id.clone());
        }
        let mut env = command.env;
        env.push((crate::instance::SIGN_IN_ACCOUNT_ENV.to_string(), account_id.to_string()));
        // Claude Code runs `$BROWSER <url>` (2.1.332) instead of the default browser.
        if agent_id == "claude"
            && let Ok(exe) = std::env::current_exe()
        {
            env.push(("BROWSER".to_string(), exe.to_string_lossy().into_owned()));
        }
        let title = format!("Sign in \u{b7} {}", account.label);
        // The agent's own CLI as Settings or detection found it (a bare
        // `claude` found npm's shell script first), started the way the
        // pseudo console can (an npm shim's exe, or through cmd).
        let program = match crate::workspace::agents::cli_command(&agent_id) {
            Some(cli) if cli == command.program => {
                self.workspace.read(cx).agent_cli_program(&agent_id).unwrap_or(command.program)
            }
            _ => command.program,
        };
        let launch = crate::terminal_launch::launch(&program, command.args, false);
        let tab = self.run_program_in_provider_terminal(
            &agent_id,
            title,
            launch.program,
            launch.args,
            env,
            window,
            cx,
        );
        self.settings.sign_in = Some(super::accounts::SignInFlow {
            agent_id,
            account_id: account_id.to_string(),
            tab,
            url: None,
            opened: None,
            outcome: super::accounts::SignInOutcome::Waiting,
        });
        if let Some(hint) = command.hint {
            self.settings.notice = Some((Section::Providers, hint));
        }
        cx.notify();
    }

    fn render_provider_detail(
        &mut self,
        agent: &AgentInfo,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = glass::theme();
        let state = self.provider_state(agent, cx);
        let on = prefs::provider_on(&self.store, &agent.id);
        let installed = agent.install.is_some();
        let version = agent.install.as_ref().and_then(|i| i.version.clone());

        let back = div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .child(
                kit::icon_button_sm("provider-back", Icon::ArrowLeft, &theme)
                    .tooltip(kit::tooltip("Back to Providers (Esc)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.provider = None;
                        cx.notify();
                    })),
            )
            .child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child("Providers"));

        let id = agent.id.clone();
        let action =
            |label: &'static str,
             glyph: Icon,
             key: &str,
             run: fn(&mut Shell, &str, &mut Window, &mut Context<Shell>)| {
                let id = id.clone();
                icon_button(SharedString::from(format!("provider-{key}-{id}")), glyph, label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        run(this, &id, window, cx)
                    }))
            };
        let mut actions = div().flex().items_center().gap(px(SPACE_MD));
        match state {
            ProviderState::Missing => {
                actions =
                    actions.child(action("Install", Icon::Upload, "install", |this, id, w, cx| {
                        this.install_provider(id, w, cx)
                    }))
            }
            ProviderState::UpdateAvailable => {
                actions =
                    actions.child(action("Update", Icon::Refresh, "update", |this, id, _, cx| {
                        let id = id.to_string();
                        this.workspace.update(cx, |w, cx| w.open_provider_setup(&id, cx));
                    }))
            }
            _ => {}
        }
        if installed && crate::workspace::agents::cli_command(&agent.id).is_some() {
            actions = actions
                .child(action("Sign in", Icon::ExternalLink, "sign-in", |this, id, w, cx| {
                    this.sign_in_provider(id, w, cx)
                }))
                .child(action("Open terminal", Icon::Terminal, "terminal", |this, id, w, cx| {
                    let title = crate::workspace::agents::cli_command(id).unwrap_or(id).to_string();
                    this.run_cli_in_provider_terminal(id, title, Vec::new(), w, cx);
                }));
        }
        if installed {
            actions = actions.child(
                action("Check again", Icon::Refresh, "check", |this, id, _, cx| {
                    this.check_provider_again(id, cx)
                })
                .tooltip(kit::tooltip("Look for the CLI again and ask it for its models")),
            );
        }
        let header = kit::card(&theme).child(
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_LG))
                .p(px(CARD_PAD))
                .child(logo_tile(&agent.display_name, 36.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(SPACE_XS))
                        .child(
                            div()
                                .text_size(px(TEXT_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(agent.display_name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(SPACE_SM))
                                .text_size(px(TEXT_UI))
                                .text_color(theme.text_muted)
                                .child(dot(state.color()))
                                .child(state.label())
                                .children(version.clone().map(|v| format!("· version {v}"))),
                        ),
                )
                .child(actions),
        );

        // Why it is not working (or needs a sign-in), as the CLI said it.
        let models_error = self
            .workspace
            .read(cx)
            .agent_extras(&agent.id)
            .and_then(|e| e.models.as_ref())
            .and_then(|m| m.as_ref().err())
            .cloned();
        let problem = match (state, models_error) {
            (ProviderState::NotWorking, Some(why)) => Some(section(
                "Not working",
                [note_row(format!(
                    "{} is installed but did not answer as expected: {why}. Chats with it \
                     would fail. Fix it (update, sign in, or choose its program below), then \
                     press Check again.",
                    agent.display_name
                ))],
            )),
            (ProviderState::SignInNeeded, why) => Some(section(
                "Sign in needed",
                [note_row(match why {
                    Some(why) => format!(
                        "{why}. Press Sign in to sign in in a terminal here, then Check again."
                    ),
                    None => {
                        "Press Sign in to sign in in a terminal here, then Check again.".to_string()
                    }
                })],
            )),
            _ => None,
        };

        let terminal = self.render_provider_terminal(&agent.id, cx);
        let models = self.render_provider_models(agent, cx);
        let accounts = self.render_provider_accounts(&agent.id, cx);
        let toggle_id = agent.id.clone();
        page_without_header()
            .child(back)
            .child(header)
            .children(self.page_notice(Section::Providers))
            .children(problem)
            .children(terminal)
            .child(section(
                "In chats",
                [
                    setting_row(
                        "Use in chats",
                        "Off: new chats cannot pick this agent. Chats that already use it keep it.",
                        toggle(SharedString::from(format!("provider-detail-on-{}", agent.id)), on)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_provider_on(&toggle_id, !on, cx)
                            })),
                    ),
                    note_row(limits_note(&agent.id, &agent.display_name)),
                ],
            ))
            .child(self.render_provider_program(agent, cx))
            .child(models)
            .child(accounts)
            .child(self.render_account_switching(cx))
            .into_any_element()
    }

    /// Where the agent's CLI was found, and a program path to use instead.
    fn render_provider_program(&self, agent: &AgentInfo, cx: &mut Context<Self>) -> AnyElement {
        let chosen = prefs::agent_program(&self.store, &agent.id);
        let shown = match (&chosen, &agent.install) {
            (Some(path), _) => path.display().to_string(),
            (None, Some(install)) => install.path.display().to_string(),
            (None, None) => "Not found".to_string(),
        };
        let (pick_id, reset_id) = (agent.id.clone(), agent.id.clone());
        let controls = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(SPACE_MD))
            .child(
                div()
                    .id(SharedString::from(format!("provider-program-path-{}", agent.id)))
                    .min_w_0()
                    .max_w(px(300.))
                    .ellipsis()
                    .text_color(glass::muted())
                    .tooltip(bhippi_ui::kit::tooltip(shown.clone()))
                    .child(SharedString::from(shown)),
            )
            .child(
                icon_button(
                    SharedString::from(format!("provider-program-{}", agent.id)),
                    Icon::Folder,
                    "Choose…",
                )
                .on_click(cx.listener(move |this, _, _, cx| this.pick_agent_program(&pick_id, cx))),
            )
            .when(chosen.is_some(), |row| {
                row.child(
                    button(
                        SharedString::from(format!("provider-program-reset-{}", agent.id)),
                        "Reset",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_agent_program(&reset_id, None, cx)
                    })),
                )
            });
        section(
            "Program",
            [setting_row(
                "Program path",
                "Bhippi looks in PATH and the usual install folders each time a chat starts. \
                 Choose a program here to use it first.",
                controls,
            )],
        )
        .into_any_element()
    }

    fn pick_agent_program(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Use this program".into()),
            },
        );
        let agent_id = agent_id.to_string();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| this.set_agent_program(&agent_id, Some(path), cx)).ok();
        })
        .detach();
    }

    fn set_agent_program(
        &mut self,
        agent_id: &str,
        path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = prefs::save_agent_program(&self.store, agent_id, path.as_deref()) {
            self.error = Some(format!("Could not save: {err}").into());
        }
        self.workspace.update(cx, |w, cx| w.redetect_agents(cx));
        cx.notify();
    }

    /// The terminal under the header while one was opened for this agent.
    fn render_provider_terminal(
        &self,
        agent_id: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (id, tabs) = self.settings.provider_terminal.as_ref()?;
        if id != agent_id {
            return None;
        }
        let theme = glass::theme();
        Some(
            kit::card(&theme)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_MD))
                        .px(px(CARD_PAD))
                        .py(px(SPACE_LG))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(icon(Icon::Terminal).size(px(ICON_SM)).text_color(theme.text_muted))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(TEXT_UI))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Terminal"),
                        )
                        .child(
                            icon_button("provider-terminal-detect", Icon::Refresh, "Check again")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(id) = this.settings.provider.clone() {
                                        this.check_provider_again(&id, cx);
                                    }
                                })),
                        )
                        .child(button("provider-terminal-close", "Close").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.settings.provider_terminal = None;
                                this.settings.provider_terminal_events = None;
                                // An install or sign-in may have just finished there.
                                this.workspace.update(cx, |w, cx| w.redetect_agents(cx));
                                if let Some(flow) = this.settings.sign_in.clone() {
                                    this.check_account_here(&flow.account_id, cx);
                                }
                                cx.notify();
                            },
                        ))),
                )
                .child(div().h(px(320.)).bg(theme.bg_sidebar).child(tabs.clone()))
                .into_any_element(),
        )
    }

    /// The agent's chat models (refresh), and the model and effort new chats
    /// start with.
    fn render_provider_models(&self, agent: &AgentInfo, cx: &mut Context<Self>) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let id = agent.id.clone();
        let listed = workspace.agent_extras(&agent.id).and_then(|e| e.models.clone());
        let models = match &listed {
            Some(Ok(list)) => list.clone(),
            _ => Vec::new(),
        };
        let installed = agent.install.is_some();
        let refresh_id = agent.id.clone();
        let mut chips = div().flex().flex_wrap().gap(px(SPACE_XS));
        match &listed {
            _ if !installed => chips = chips.child(note("Install the CLI to see its models.")),
            None => chips = chips.child(note("Asking the CLI for its models…")),
            Some(Err(why)) => chips = chips.child(note(why.clone())),
            Some(Ok(list)) if list.is_empty() => chips = chips.child(note("It listed no models.")),
            Some(Ok(list)) => {
                for model in list {
                    chips = chips.child(kit::chip(
                        None,
                        if model.is_default {
                            format!("{} · default", bhippi_ui::composer::model_label(model))
                        } else {
                            bhippi_ui::composer::model_label(model).to_string()
                        },
                        &glass::theme(),
                    ));
                }
            }
        }
        let refresh = icon_button("provider-refresh-models", Icon::Refresh, "Refresh models")
            .when(!installed, |b| b.opacity(0.5))
            .on_click(cx.listener(move |this, _, _, cx| {
                let id = refresh_id.clone();
                this.workspace.update(cx, |w, cx| w.refresh_agent_models(&id, cx));
            }));

        let (model, effort) = prefs::agent_defaults(&self.store, &agent.id);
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
        let mut model_row =
            div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(460.));
        model_row = model_row.child(
            pick_button(format!("default-model-{id}-cli"), "CLI default", model.is_none())
                .on_click(pick(
                    None,
                    default_model.map(|m| m.reasoning_efforts.clone()).unwrap_or_default(),
                    effort.clone(),
                )),
        );
        for (ix, m) in models.iter().filter(|m| !m.is_default).enumerate() {
            model_row = model_row.child(
                pick_button(
                    format!("default-model-{id}-{ix}"),
                    bhippi_ui::composer::model_label(m),
                    model.as_deref() == Some(m.id.as_str()),
                )
                .on_click(pick(
                    Some(m.id.clone()),
                    m.reasoning_efforts.clone(),
                    effort.clone(),
                )),
            );
        }
        // A saved model the CLI no longer lists still shows, chosen.
        if let Some(saved) = model.as_ref().filter(|m| !models.iter().any(|x| &x.id == *m)) {
            model_row = model_row.child(pick_button(
                format!("default-model-{id}-saved"),
                saved.clone(),
                true,
            ));
        }
        let chosen = match &model {
            Some(m) => models.iter().find(|x| &x.id == m),
            None => default_model,
        };
        let efforts = chosen.map(|m| m.reasoning_efforts.clone()).unwrap_or_default();
        let mut effort_row =
            div().flex().flex_wrap().justify_end().gap(px(SPACE_XS)).max_w(px(460.));
        if efforts.is_empty() {
            effort_row = effort_row.child(note("This model has no effort levels."));
        } else {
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
                pick_button(format!("default-effort-{id}-none"), "Default", effort.is_none())
                    .on_click(save_effort(None)),
            );
            for (ix, e) in efforts.iter().enumerate() {
                effort_row = effort_row.child(
                    pick_button(
                        format!("default-effort-{id}-{ix}"),
                        bhippi_ui::composer::effort_label(e),
                        effort.as_deref() == Some(e.as_str()),
                    )
                    .on_click(save_effort(Some(e.clone()))),
                );
            }
        }
        let mut rows = vec![setting_block(
            "Chat models",
            "What the CLI offers; each chat picks from these under the composer.",
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .child(chips)
                .child(div().flex().child(refresh)),
        )];
        if installed {
            rows.push(setting_row(
                "Default model",
                "The model new chats with this agent start with.",
                model_row,
            ));
            rows.push(setting_row(
                "Default effort",
                "How hard the model thinks in new chats, where it has levels.",
                effort_row,
            ));
        }
        section("Models", rows)
    }
}

/// A column of cards like `page`, without the header card (the detail view
/// draws its own).
fn page_without_header() -> gpui::Div {
    div().flex().flex_col().gap(px(bhippi_ui::theme::CARD_GAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_follow_install_sign_in_and_updates() {
        assert_eq!(ProviderState::of(false, None, None, true, false), ProviderState::Missing);
        assert_eq!(
            ProviderState::of(true, Some(false), None, true, false),
            ProviderState::SignInNeeded
        );
        assert_eq!(
            ProviderState::of(true, None, Some("Please sign in first"), false, false),
            ProviderState::SignInNeeded
        );
        assert_eq!(
            ProviderState::of(true, Some(true), None, true, false),
            ProviderState::UpdateAvailable
        );
        assert_eq!(ProviderState::of(true, Some(true), None, true, true), ProviderState::Updating);
        assert_eq!(ProviderState::of(true, Some(true), None, false, false).label(), "Signed in");
        assert_eq!(ProviderState::of(true, None, None, false, false).label(), "Ready");
        assert_eq!(ProviderState::Missing.label(), "Missing CLI");
    }

    #[test]
    fn the_summary_counts_connected_and_in_chat() {
        let states = [
            (ProviderState::Ready { signed_in: true }, true),
            (ProviderState::UpdateAvailable, false),
            (ProviderState::SignInNeeded, true),
            (ProviderState::Missing, true),
        ];
        assert_eq!(connections_summary(&states), "Connections · 2 connected · 1 in chat");
        assert_eq!(connections_summary(&[]), "Connections · 0 connected · 0 in chat");
    }

    #[test]
    fn a_models_error_that_is_not_a_sign_in_is_not_working() {
        let broken = "the agent did not follow its protocol: session/new timed out";
        let state = ProviderState::of(true, None, Some(broken), false, false);
        assert_eq!(state, ProviderState::NotWorking);
        assert_eq!(state.label(), "Not working");
        assert!(!state.connected());
        // Not working wins over an update being out; signed out wins over both.
        assert_eq!(ProviderState::of(true, None, Some(broken), true, false), state);
        assert_eq!(
            ProviderState::of(true, Some(false), Some(broken), false, false),
            ProviderState::SignInNeeded
        );
        assert_eq!(
            ProviderState::of(true, None, Some("the agent needs you to sign in: x"), false, false),
            ProviderState::SignInNeeded
        );
        let states = [(state, true), (ProviderState::Ready { signed_in: false }, true)];
        assert_eq!(connections_summary(&states), "Connections · 1 connected · 1 in chat");
    }

    #[test]
    fn cli_commands_stay_one_argument_each() {
        let launch = crate::terminal_launch::build(
            r"C:\Program Files\Codex\codex.cmd",
            vec!["login".into()],
            true,
        );
        assert_eq!(launch.program, "cmd.exe");
        assert_eq!(launch.args, ["/d", "/k", "call", r"C:\Program Files\Codex\codex.cmd", "login"]);
    }

    #[test]
    fn limits_are_named_for_agents_that_do_not_report_them() {
        assert_eq!(limits_note("gemini", "Gemini"), "Limits not reported by Gemini.");
        assert!(limits_note("open-models", "Open Models").starts_with("No limits"));
        assert!(limits_note("claude", "Claude Code").contains("usage ring"));
    }
}
