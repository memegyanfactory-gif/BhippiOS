//! The composer's provider/model picker: data types and pure selection logic.
//!
//! [`PickerState`] holds everything the picker popover shows (the provider
//! rail, the search query, the highlighted row and effort) and answers key
//! presses and clicks with a [`PickerAction`]. It knows nothing about GPUI
//! rendering, so it is unit-tested on its own; the chat view draws it.

use bhippi_protocol::{ModelInfo, PermissionMode};
use bhippi_protocol::{ULTRACODE, effort_offered, join_effort, split_effort};
use gpui::SharedString;

/// Whether an agent CLI can be used right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderStatus {
    Ready,
    NotInstalled {
        install_page: SharedString,
    },
    /// Installed but needs sign-in.
    SignedOut,
    /// Installed and not signed out, but not working (its handshake or model
    /// list failed): the picker dims it and shows why.
    Error(SharedString),
}

impl ProviderStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }
}

/// One agent CLI the composer can talk to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderOption {
    /// Agent id, e.g. "claude".
    pub id: SharedString,
    /// Display name, e.g. "Claude Code".
    pub name: SharedString,
    pub status: ProviderStatus,
    /// A newer CLI version is available, e.g. "2.1.340".
    pub update: Option<SharedString>,
    pub models: Vec<ModelInfo>,
    /// One of several signed-in accounts of this agent: each gets its own
    /// rail tile. `None` when the agent has a single account.
    pub account: Option<ProviderAccount>,
    /// This tile's own plan usage (its account's latest reading), when its
    /// CLI reports one: the ring on the tile and the meters beside it.
    pub usage: Option<TileUsage>,
}

/// The provider whose models run on this PC, and what it runs through.
pub const OPEN_MODELS: &str = "open-models";
pub const OPEN_MODELS_NEED: &str =
    "Open models work in chats through OpenCode, which is not on this PC.";

impl ProviderOption {
    pub fn is_open_models(&self) -> bool {
        self.id == OPEN_MODELS
    }

    /// It works, but there is no model to pick yet. Other CLIs without a
    /// list still take their default, or a name that is typed in.
    pub fn lacks_open_models(&self) -> bool {
        self.is_open_models() && self.status.is_ready() && self.models.is_empty()
    }
}

/// A tile's plan-limits reading.
#[derive(Debug, Clone, PartialEq)]
pub struct TileUsage(pub bhippi_protocol::LimitsSnapshot);

// A reading never holds NaN: its percentages come parsed from the CLI.
impl Eq for TileUsage {}

/// An account shown as its own provider tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderAccount {
    pub id: SharedString,
    /// Masked, e.g. "Work · w•••@example.com".
    pub label: SharedString,
    /// A short mark on the tile, e.g. "1".
    pub badge: SharedString,
}

/// What the composer will send with the next message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerChoice {
    pub agent_id: SharedString,
    /// `None` = the CLI's default model.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: PermissionMode,
    /// The account tile picked (`None` = the agent's account switching decides).
    pub account: Option<SharedString>,
}

/// The hint on providers that cannot be picked once a chat has started.
/// Footer hint in a started chat: another provider can take it over.
pub const SWITCH_HINT: &str = "Another provider picks this chat up with a summary of it";

/// The permission modes in menu order, with a label and a one-line explanation.
/// The first entry is the recommended one.
pub const MODES: [(PermissionMode, &str, &str); 5] = [
    (PermissionMode::Auto, "Auto", "The agent decides when to ask"),
    (PermissionMode::Ask, "Manual", "Always ask before making changes"),
    (PermissionMode::AutoEdit, "Accept edits", "Automatically accept all file edits"),
    (PermissionMode::Plan, "Plan", "Create a plan before making changes"),
    (PermissionMode::FullAuto, "Bypass permissions", "Accepts all permissions"),
];

pub fn mode_label(mode: PermissionMode) -> &'static str {
    MODES.iter().find(|(m, ..)| *m == mode).map_or("Manual", |(_, label, _)| label)
}

pub fn mode_index(mode: PermissionMode) -> usize {
    MODES.iter().position(|(m, ..)| *m == mode).unwrap_or(0)
}

/// The model's name with its version, e.g. "Opus 5.5", never just "Opus".
///
/// Uses the display name when it has a digit; otherwise the name the
/// description starts with ("Opus 5.5 · Best for everyday work" -> "Opus 5.5"),
/// which also resolves a CLI's "Default (recommended)" entry to the model it
/// stands for. Falls back to the display name.
pub fn model_label(model: &ModelInfo) -> String {
    let name = model.display_name.trim();
    // "Open Models / Qwen4 35B": the logo beside it says the first half.
    let name = match name.rsplit_once('/') {
        Some((_, own)) if on_this_pc(model) => own.trim(),
        _ => name,
    };
    if name.chars().any(|c| c.is_ascii_digit()) {
        return name.to_string();
    }
    let lead = model.description.as_deref().map(|description| {
        let first = description.split(['·', '—', '–', '(', ',', ':', '|']).next().unwrap_or("");
        first.split(" - ").next().unwrap_or("").trim().to_string()
    });
    match lead {
        Some(lead)
            if lead.chars().any(|c| c.is_ascii_digit()) && lead.split_whitespace().count() <= 4 =>
        {
            lead
        }
        _ => name.to_string(),
    }
}

/// A model that runs on this PC (Bhippi names them `bhippi-<port>/<id>`).
pub fn on_this_pc(model: &ModelInfo) -> bool {
    model.id.starts_with("bhippi-")
}

/// Where such a model comes from, for the picker's second line.
pub fn local_source(model: &ModelInfo) -> &'static str {
    match model.id.strip_prefix("bhippi-").and_then(|id| id.split('/').next()) {
        Some("lmstudio") => "LM Studio",
        Some("ollama") => "Ollama",
        Some(own) if own.starts_with("own") => "Your address",
        _ => "On this PC",
    }
}

/// "high" -> "High", "xhigh" -> "Extra", "high+ultracode" -> "High · Ultracode".
pub fn effort_label(effort: &str) -> String {
    if let (Some(level), true) = split_effort(Some(effort)) {
        return format!("{} · {}", effort_label(level), effort_label(ULTRACODE));
    }
    if effort == "xhigh" {
        return "Extra".into();
    }
    let mut chars = effort.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// How a favourite model is remembered: `<agent id>::<model id>`.
pub fn favorite_key(agent_id: &str, model_id: &str) -> String {
    format!("{agent_id}::{model_id}")
}

/// Which column keyboard navigation moves in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerFocus {
    Rail,
    List,
    Effort,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    /// The CLI's default model (offered when a provider lists no models).
    Default,
    /// `providers[provider].models[ix]`.
    Model(usize),
    /// "Use model id…": the search text taken as a model id.
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRow {
    pub provider: usize,
    pub kind: RowKind,
    /// Whether the row can be picked (always, today; kept for disabled rows).
    pub enabled: bool,
}

/// What a key press or click asks the view to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerAction {
    /// Nothing outside the picker changes (it may have moved its highlight).
    None,
    /// Pick this model and effort; the view closes the picker.
    Choose {
        agent_id: SharedString,
        model: Option<String>,
        effort: Option<String>,
        /// The account tile it was picked on, if the agent shows several.
        account: Option<SharedString>,
    },
    /// Open install / sign-in / update for this provider; the view closes the picker.
    Setup { agent_id: SharedString },
    /// The key was not for the picker (e.g. Left inside a non-empty search).
    Unhandled,
}

/// The closed chip's contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipSummary {
    pub provider_name: SharedString,
    /// The model's name with its version (see [`model_label`]).
    pub model: String,
    /// The chosen effort (or the model's default), only when the model offers efforts.
    pub effort: Option<String>,
    pub unavailable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PickerState {
    providers: Vec<ProviderOption>,
    choice: Option<ComposerChoice>,
    /// The name of the chat's open model, known before its list is.
    pub local_name: Option<String>,
    /// The chat has messages: switching provider hands it over with a summary.
    started: bool,
    /// Favourite models (`agent::model`, see [`favorite_key`]): starred, listed first.
    favorites: std::collections::HashSet<String>,
    /// Show starred models across providers in one list.
    favorites_across_providers: bool,
    /// The provider tab shown in the list.
    tab: usize,
    query: String,
    focus: Option<PickerFocus>,
    /// Index into [`Self::rows`].
    highlight: usize,
    /// Index into [`Self::effort_options`] of the highlighted row.
    effort_highlight: usize,
}

impl PickerState {
    pub fn providers(&self) -> &[ProviderOption] {
        &self.providers
    }

    pub fn choice(&self) -> Option<&ComposerChoice> {
        self.choice.as_ref()
    }

    /// Whether the chat has started, so a switch of provider is a hand-over
    /// (the new agent gets a summary; it cannot resume the old session).
    pub fn is_started(&self) -> bool {
        self.started
    }

    /// Whether the chosen provider is known and ready.
    pub fn current_available(&self) -> bool {
        self.current_provider().is_some_and(|ix| self.providers[ix].status.is_ready())
    }

    pub fn tab(&self) -> usize {
        self.tab
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn focus(&self) -> PickerFocus {
        self.focus.unwrap_or(PickerFocus::List)
    }

    pub fn highlight(&self) -> usize {
        self.highlight
    }

    pub fn effort_highlight(&self) -> usize {
        self.effort_highlight
    }

    /// The user's favourite models (keys from [`favorite_key`]).
    pub fn set_favorites(&mut self, keys: impl IntoIterator<Item = String>) {
        self.favorites = keys.into_iter().collect();
        self.clamp_highlight();
    }

    pub fn favorites_across_providers(&self) -> bool {
        self.favorites_across_providers
    }

    pub fn toggle_favorites_across_providers(&mut self) {
        self.favorites_across_providers = !self.favorites_across_providers;
        self.highlight = 0;
        self.clamp_highlight();
        self.reset_effort_highlight();
    }

    /// Whether the row's model is a favourite (starred).
    pub fn is_favorite(&self, row: &PickerRow) -> bool {
        let (Some(provider), Some(model)) = (self.providers.get(row.provider), self.model(row))
        else {
            return false;
        };
        self.favorites.contains(&favorite_key(&provider.id, &model.id))
    }

    /// Stars or unstars the row's model here at once (the host saves it);
    /// returns the agent and model, or `None` for rows that are not a model.
    pub fn toggle_favorite(&mut self, row: &PickerRow) -> Option<(SharedString, String)> {
        let agent = self.providers.get(row.provider)?.id.clone();
        let model = self.model(row)?.id.clone();
        let key = favorite_key(&agent, &model);
        if !self.favorites.remove(&key) {
            self.favorites.insert(key);
        }
        Some((agent, model))
    }

    pub fn set_providers(&mut self, providers: Vec<ProviderOption>) {
        self.providers = providers;
        self.tab = self.tab.min(self.providers.len().saturating_sub(1));
        self.clamp_highlight();
    }

    pub fn set_choice(&mut self, choice: ComposerChoice) {
        self.choice = Some(choice);
    }

    pub fn set_mode(&mut self, mode: PermissionMode) {
        if let Some(choice) = &mut self.choice {
            choice.mode = mode;
        }
    }

    pub fn set_started(&mut self, started: bool) {
        self.started = started;
    }

    /// Index of the chosen provider.
    pub fn current_provider(&self) -> Option<usize> {
        let choice = self.choice.as_ref()?;
        let same_account =
            |p: &ProviderOption| p.account.as_ref().map(|a| &a.id) == choice.account.as_ref();
        self.providers
            .iter()
            .position(|p| p.id == choice.agent_id && same_account(p))
            .or_else(|| self.providers.iter().position(|p| p.id == choice.agent_id))
    }

    /// Whether search lists this tile's models: an agent with several account
    /// tiles lists them once (on the current tile, else its first).
    fn searched(&self, ix: usize) -> bool {
        let id = &self.providers[ix].id;
        match self.current_provider() {
            Some(current) if self.providers[current].id == *id => current == ix,
            _ => self.providers.iter().position(|p| p.id == *id) == Some(ix),
        }
    }

    /// Whether the rail shows the provider's tile. A CLI that is not
    /// installed is left out, so the list only offers what can be used;
    /// the chat's own agent always shows (its panel says what to install),
    /// and so does everything when nothing is installed yet.
    pub fn tab_shown(&self, ix: usize) -> bool {
        let Some(provider) = self.providers.get(ix) else { return false };
        let installed =
            |p: &ProviderOption| !matches!(p.status, ProviderStatus::NotInstalled { .. });
        installed(provider)
            || self.current_provider() == Some(ix)
            || !self.providers.iter().any(installed)
    }

    /// Whether the rail tile can be selected. Every shown provider can: a
    /// started chat switching agent goes on with a summary of the conversation.
    pub fn tab_enabled(&self, ix: usize) -> bool {
        self.tab_shown(ix)
    }

    /// Resets the picker for opening: the current provider's tab, an empty
    /// query, and the current model highlighted.
    pub fn open(&mut self) {
        self.query.clear();
        self.focus = Some(PickerFocus::List);
        // A chat whose agent is unavailable opens on the first provider it can use.
        let first_ready = || self.providers.iter().position(|p| p.status.is_ready());
        let first_shown = || (0..self.providers.len()).find(|ix| self.tab_shown(*ix));
        self.tab = match self.current_provider() {
            Some(ix) if self.providers[ix].status.is_ready() => ix,
            current => first_ready().or(current).or_else(first_shown).unwrap_or(0),
        };
        self.highlight = self.rows().iter().position(|row| self.is_current(row)).unwrap_or(0);
        self.clamp_highlight();
        self.reset_effort_highlight();
    }

    pub fn set_query(&mut self, query: &str) {
        if self.query == query {
            return;
        }
        self.query = query.to_string();
        if self.focus() != PickerFocus::Rail || !self.query.trim().is_empty() {
            self.focus = Some(PickerFocus::List);
        }
        self.highlight = 0;
        self.clamp_highlight();
        self.reset_effort_highlight();
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// The rows the list shows, in order.
    pub fn rows(&self) -> Vec<PickerRow> {
        let mut rows = Vec::new();
        if self.favorites_across_providers && !self.searching() {
            for (provider_ix, provider) in self.providers.iter().enumerate() {
                if !provider.status.is_ready() || !self.searched(provider_ix) {
                    continue;
                }
                rows.extend((0..provider.models.len()).filter_map(|model_ix| {
                    let row = PickerRow {
                        provider: provider_ix,
                        kind: RowKind::Model(model_ix),
                        enabled: true,
                    };
                    self.is_favorite(&row).then_some(row)
                }));
            }
            return rows;
        }
        if self.searching() {
            let terms: Vec<String> =
                self.query.split_whitespace().map(|term| term.to_lowercase()).collect();
            for (provider_ix, provider) in self.providers.iter().enumerate() {
                if !provider.status.is_ready() || !self.searched(provider_ix) {
                    continue;
                }
                let enabled = self.tab_enabled(provider_ix);
                for (model_ix, model) in provider.models.iter().enumerate() {
                    let haystack = format!("{} {}", model.display_name, model.id).to_lowercase();
                    if terms.iter().all(|term| haystack.contains(term.as_str())) {
                        rows.push(PickerRow {
                            provider: provider_ix,
                            kind: RowKind::Model(model_ix),
                            enabled,
                        });
                    }
                }
            }
            self.favorites_first(&mut rows);
            if let Some(provider) = self.providers.get(self.tab)
                && provider.status.is_ready()
                && provider.models.is_empty()
                && !provider.is_open_models()
            {
                rows.push(PickerRow { provider: self.tab, kind: RowKind::Custom, enabled: true });
            }
            return rows;
        }
        let Some(provider) = self.providers.get(self.tab) else { return rows };
        if !provider.status.is_ready() || provider.lacks_open_models() {
            return rows;
        }
        let enabled = self.tab_enabled(self.tab);
        if provider.models.is_empty() {
            rows.push(PickerRow { provider: self.tab, kind: RowKind::Default, enabled });
            rows.push(PickerRow { provider: self.tab, kind: RowKind::Custom, enabled });
        } else {
            rows.extend((0..provider.models.len()).map(|ix| PickerRow {
                provider: self.tab,
                kind: RowKind::Model(ix),
                enabled,
            }));
            self.favorites_first(&mut rows);
        }
        rows
    }

    /// Starred models first, each group keeping the CLI's own order.
    fn favorites_first(&self, rows: &mut [PickerRow]) {
        rows.sort_by_key(|row| !self.is_favorite(row));
    }

    pub fn model(&self, row: &PickerRow) -> Option<&ModelInfo> {
        match row.kind {
            RowKind::Model(ix) => self.providers.get(row.provider)?.models.get(ix),
            _ => None,
        }
    }

    /// The model id a row would pick (`None` = the CLI default).
    fn row_model_id(&self, row: &PickerRow) -> Option<String> {
        match row.kind {
            RowKind::Default => None,
            RowKind::Model(_) => self.model(row).map(|model| model.id.clone()),
            RowKind::Custom => Some(self.query.trim().to_string()).filter(|id| !id.is_empty()),
        }
    }

    /// Whether the row is the composer's current choice (gets a check mark).
    pub fn is_current(&self, row: &PickerRow) -> bool {
        let Some(choice) = &self.choice else { return false };
        if self.providers.get(row.provider).is_none()
            || self.current_provider() != Some(row.provider)
        {
            return false;
        }
        match (&row.kind, &choice.model) {
            (RowKind::Default, None) => true,
            (RowKind::Model(_), Some(id)) => self.model(row).is_some_and(|model| &model.id == id),
            // No model chosen means the CLI default, i.e. the model marked default.
            (RowKind::Model(_), None) => self.model(row).is_some_and(|model| model.is_default),
            _ => false,
        }
    }

    pub fn highlighted_row(&self) -> Option<PickerRow> {
        self.rows().get(self.highlight).cloned()
    }

    /// The effort column for the highlighted row: `None` (the CLI default)
    /// then each level, or empty when the model has no levels.
    pub fn effort_options(&self) -> Vec<Option<String>> {
        self.highlighted_row().map(|row| self.efforts_of(&row)).unwrap_or_default()
    }

    /// The effort choices of a row's model: its default, then each level.
    pub fn efforts_of(&self, row: &PickerRow) -> Vec<Option<String>> {
        let mut levels = self.model(row).map(|m| m.reasoning_efforts.clone()).unwrap_or_default();
        // A switch of its own, not a level.
        levels.retain(|l| l != ULTRACODE);
        if levels.is_empty() {
            return Vec::new();
        }
        std::iter::once(None).chain(levels.into_iter().map(Some)).collect()
    }

    /// Whether Ultracode is on for a row's model; `None` when it has none.
    pub fn ultracode_of(&self, row: &PickerRow) -> Option<bool> {
        let has = self.model(row)?.reasoning_efforts.iter().any(|l| l == ULTRACODE);
        has.then(|| split_effort(self.effort_for(row).as_deref()).1)
    }

    /// The row the effort bar is about: the chat's own model while it is
    /// listed, so that moving the pointer over other models on the way to
    /// the bar changes nothing; the highlighted one with the keyboard there.
    pub fn effort_row(&self) -> Option<(usize, PickerRow)> {
        let rows = self.rows();
        let own = rows.iter().position(|row| self.is_current(row));
        let ix = own.filter(|_| self.focus() != PickerFocus::Effort).unwrap_or(self.highlight);
        rows.get(ix).map(|row| (ix, row.clone()))
    }

    /// The effort that picking `row` would use: the current effort when the
    /// row is the current model, or when the new model accepts it; else default.
    pub fn effort_for(&self, row: &PickerRow) -> Option<String> {
        let model = self.model(row)?;
        let effort = self.choice.as_ref()?.effort.clone()?;
        effort_offered(&model.reasoning_efforts, &effort).then_some(effort)
    }

    fn reset_effort_highlight(&mut self) {
        let options = self.effort_options();
        let current = self.highlighted_row().and_then(|row| self.effort_for(&row));
        let level = split_effort(current.as_deref()).0;
        self.effort_highlight =
            options.iter().position(|option| option.as_deref() == level).unwrap_or(0);
    }

    fn clamp_highlight(&mut self) {
        let rows = self.rows();
        if rows.is_empty() {
            self.highlight = 0;
            return;
        }
        self.highlight = self.highlight.min(rows.len() - 1);
        if !rows[self.highlight].enabled
            && let Some(ix) = rows.iter().position(|row| row.enabled)
        {
            self.highlight = ix;
        }
    }

    /// Moves the highlight by `delta` in the focused column, skipping disabled entries.
    pub fn move_by(&mut self, delta: isize) {
        match self.focus() {
            PickerFocus::Rail => {
                let mut ix = self.tab as isize;
                loop {
                    ix += delta;
                    if ix < 0 || ix as usize >= self.providers.len() {
                        return;
                    }
                    if self.tab_enabled(ix as usize) {
                        self.select_tab(ix as usize);
                        self.focus = Some(PickerFocus::Rail);
                        return;
                    }
                }
            }
            PickerFocus::List => {
                let rows = self.rows();
                let mut ix = self.highlight as isize;
                loop {
                    ix += delta;
                    if ix < 0 || ix as usize >= rows.len() {
                        return;
                    }
                    if rows[ix as usize].enabled {
                        self.highlight = ix as usize;
                        self.reset_effort_highlight();
                        return;
                    }
                }
            }
            PickerFocus::Effort => {
                // The bar lies under the list: up goes back to it.
                if delta < 0 {
                    self.focus = Some(PickerFocus::List);
                }
            }
        }
    }

    /// Left arrow: along the efforts, then list -> rail. Unhandled while
    /// typing a search.
    pub fn left(&mut self) -> PickerAction {
        match self.focus() {
            PickerFocus::Effort if self.effort_highlight > 0 => self.effort_highlight -= 1,
            PickerFocus::Effort => self.focus = Some(PickerFocus::List),
            PickerFocus::List if !self.searching() => self.focus = Some(PickerFocus::Rail),
            _ => return PickerAction::Unhandled,
        }
        PickerAction::None
    }

    /// Right arrow: rail -> list -> the efforts (when the model has levels),
    /// then along them.
    pub fn right(&mut self) -> PickerAction {
        match self.focus() {
            PickerFocus::Rail => self.focus = Some(PickerFocus::List),
            PickerFocus::List if !self.effort_options().is_empty() => {
                self.focus = Some(PickerFocus::Effort)
            }
            PickerFocus::Effort => {
                // The Ultracode switch comes after the last level.
                let row = self.highlighted_row();
                let switch = row.and_then(|row| self.ultracode_of(&row)).is_some();
                let last = (self.effort_options().len() + usize::from(switch)).saturating_sub(1);
                self.effort_highlight = (self.effort_highlight + 1).min(last);
            }
            _ => return PickerAction::Unhandled,
        }
        PickerAction::None
    }

    /// Shows a provider's tab (from a rail click). False for an unknown index.
    pub fn select_tab(&mut self, ix: usize) -> bool {
        if !self.tab_enabled(ix) {
            return false;
        }
        self.tab = ix;
        self.highlight = self.rows().iter().position(|row| self.is_current(row)).unwrap_or(0);
        self.clamp_highlight();
        self.reset_effort_highlight();
        true
    }

    /// Highlights a row (from mouse hover).
    pub fn hover_row(&mut self, ix: usize) {
        if self.highlight != ix && self.rows().get(ix).is_some_and(|row| row.enabled) {
            self.highlight = ix;
            if self.focus() == PickerFocus::Effort {
                self.focus = Some(PickerFocus::List);
            }
            self.reset_effort_highlight();
        }
    }

    /// Enter: picks the highlighted entry of the focused column.
    pub fn confirm(&mut self) -> PickerAction {
        match self.focus() {
            PickerFocus::Rail => {
                self.focus = Some(PickerFocus::List);
                PickerAction::None
            }
            PickerFocus::List => {
                if self.rows().is_empty() && !self.searching() {
                    return self.setup_action();
                }
                self.choose_row(self.highlight)
            }
            PickerFocus::Effort => self.choose_effort(self.highlight, self.effort_highlight),
        }
    }

    /// The message-panel action for a provider tab that is not ready.
    fn setup_action(&self) -> PickerAction {
        match self.providers.get(self.tab) {
            Some(provider) if !provider.status.is_ready() || provider.lacks_open_models() => {
                PickerAction::Setup { agent_id: provider.id.clone() }
            }
            _ => PickerAction::None,
        }
    }

    /// Picks a row (click or Enter) with the effort [`Self::effort_for`] gives.
    pub fn choose_row(&mut self, ix: usize) -> PickerAction {
        let Some(row) = self.rows().get(ix).cloned().filter(|row| row.enabled) else {
            return PickerAction::None;
        };
        if row.kind == RowKind::Custom && self.row_model_id(&row).is_none() {
            // Nothing typed yet: the view keeps focus in the search box.
            self.highlight = ix;
            return PickerAction::None;
        }
        let effort = self.effort_for(&row);
        self.choose(&row, effort)
    }

    /// Picks a row with the option `effort_ix` of [`Self::efforts_of`], which
    /// leaves Ultracode as it is; the one after the last turns Ultracode on
    /// or off and leaves the level.
    pub fn choose_effort(&mut self, ix: usize, effort_ix: usize) -> PickerAction {
        let Some(row) = self.rows().get(ix).cloned().filter(|row| row.enabled) else {
            return PickerAction::None;
        };
        let levels = self.efforts_of(&row);
        let now = self.effort_for(&row);
        let (level, on) = split_effort(now.as_deref());
        let effort = match (levels.get(effort_ix), self.ultracode_of(&row)) {
            (Some(level), _) => join_effort(level.as_deref(), on),
            (None, Some(_)) if effort_ix == levels.len() => join_effort(level, !on),
            _ => return PickerAction::None,
        };
        self.choose(&row, effort)
    }

    fn choose(&mut self, row: &PickerRow, effort: Option<String>) -> PickerAction {
        let Some(provider) = self.providers.get(row.provider) else { return PickerAction::None };
        let agent_id = provider.id.clone();
        let account = provider.account.as_ref().map(|a| a.id.clone());
        let model = self.row_model_id(row);
        let mode = self.choice.as_ref().map(|choice| choice.mode).unwrap_or_default();
        self.choice = Some(ComposerChoice {
            agent_id: agent_id.clone(),
            model: model.clone(),
            effort: effort.clone(),
            mode,
            account: account.clone(),
        });
        PickerAction::Choose { agent_id, model, effort, account }
    }

    /// What the closed chip shows, or `None` before a choice is set.
    pub fn chip(&self) -> Option<ChipSummary> {
        let choice = self.choice.as_ref()?;
        let provider = self.providers.iter().find(|p| p.id == choice.agent_id);
        let models = provider.map(|p| p.models.as_slice()).unwrap_or_default();
        let info = match &choice.model {
            // The CLI's own default: name the model it stands for, when known.
            None => models.iter().find(|model| model.is_default),
            Some(id) => models.iter().find(|model| &model.id == id),
        };
        let unavailable = !provider.is_some_and(|p| p.status.is_ready());
        let provider_name =
            provider.map_or_else(|| agent_name(&choice.agent_id).into(), |p| p.name.clone());
        let model = match (info, &choice.model) {
            // "<Agent> · Unavailable": the agent is what needs fixing.
            _ if unavailable => provider_name.to_string(),
            (Some(info), _) => model_label(info),
            // Not in the list yet: a model on this PC has a name all the same.
            (None, Some(id)) => self.local_name.clone().unwrap_or_else(|| id.clone()),
            (None, None) => "Default".to_string(),
        };
        let has_efforts = info.is_some_and(|info| !info.reasoning_efforts.is_empty());
        Some(ChipSummary {
            provider_name,
            model,
            // The chosen effort, else the model's own default when the CLI reports one.
            effort: choice
                .effort
                .clone()
                .or_else(|| info.and_then(|i| i.default_effort.clone()))
                .filter(|_| has_efforts),
            unavailable,
        })
    }
}

/// A name for an agent this build does not know: its id, capitalised ("demo" -> "Demo").
fn agent_name(agent_id: &str) -> String {
    effort_label(agent_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, name: &str, default: bool, efforts: &[&str]) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            display_name: name.into(),
            description: None,
            is_default: default,
            default_effort: None,
            reasoning_efforts: efforts.iter().map(|e| e.to_string()).collect(),
        }
    }

    fn providers() -> Vec<ProviderOption> {
        vec![
            ProviderOption {
                usage: None,
                id: "claude".into(),
                name: "Claude Code".into(),
                status: ProviderStatus::Ready,
                update: None,
                models: vec![
                    model("opus", "Opus", false, &["low", "medium", "high"]),
                    model("sonnet", "Sonnet", true, &["low", "high"]),
                    model("haiku", "Haiku", false, &[]),
                ],
                account: None,
            },
            ProviderOption {
                usage: None,
                id: "codex".into(),
                name: "Codex".into(),
                status: ProviderStatus::SignedOut,
                update: None,
                models: vec![model("gpt-x", "GPT X", true, &[])],
                account: None,
            },
            ProviderOption {
                usage: None,
                id: "gemini".into(),
                name: "Gemini".into(),
                status: ProviderStatus::Ready,
                update: Some("1.2.0".into()),
                models: vec![model("g-pro", "Gemini Pro", true, &[])],
                account: None,
            },
            ProviderOption {
                usage: None,
                id: "acp".into(),
                name: "ACP agent".into(),
                status: ProviderStatus::Ready,
                update: None,
                models: vec![],
                account: None,
            },
        ]
    }

    fn state(agent: &str, model: Option<&str>, effort: Option<&str>) -> PickerState {
        let mut state = PickerState::default();
        state.set_providers(providers());
        state.set_choice(ComposerChoice {
            agent_id: agent.to_string().into(),
            model: model.map(str::to_string),
            effort: effort.map(str::to_string),
            mode: PermissionMode::AutoEdit,
            account: None,
        });
        state.open();
        state
    }

    #[test]
    fn opens_on_the_current_model() {
        let state = state("claude", Some("haiku"), None);
        assert_eq!(state.tab(), 0);
        assert_eq!(state.highlight(), 2);
        assert_eq!(state.focus(), PickerFocus::List);
        // No model chosen: the default-marked model is current.
        let state = super::tests::state("claude", None, None);
        assert_eq!(state.highlight(), 1);
        assert!(state.is_current(&state.rows()[1]));
    }

    #[test]
    fn search_spans_ready_providers_only() {
        let mut state = state("claude", None, None);
        state.set_query("pro");
        let rows = state.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].provider, 2);
        // Signed-out providers are not searched.
        state.set_query("gpt");
        assert!(state.rows().is_empty());
        // All terms must match, case-insensitively.
        state.set_query("SON net");
        assert_eq!(state.rows().len(), 1);
        state.set_query("son x");
        assert!(state.rows().is_empty());
    }

    #[test]
    fn empty_model_list_offers_default_and_custom() {
        let mut state = state("acp", None, None);
        let rows = state.rows();
        assert_eq!(
            rows.iter().map(|r| r.kind.clone()).collect::<Vec<_>>(),
            vec![RowKind::Default, RowKind::Custom]
        );
        assert_eq!(state.highlight(), 0);
        // Custom with no text does nothing.
        assert_eq!(state.choose_row(1), PickerAction::None);
        state.set_query("my-model-7");
        let rows = state.rows();
        assert_eq!(rows.last().map(|r| &r.kind), Some(&RowKind::Custom));
        let ix = rows.len() - 1;
        assert_eq!(
            state.choose_row(ix),
            PickerAction::Choose {
                agent_id: "acp".into(),
                model: Some("my-model-7".into()),
                effort: None,
                account: None,
            }
        );
    }

    #[test]
    fn keyboard_moves_and_picks() {
        let mut state = state("claude", Some("opus"), Some("high"));
        assert_eq!(state.highlight(), 0);
        state.move_by(-1);
        assert_eq!(state.highlight(), 0);
        state.move_by(1);
        assert_eq!(state.highlight(), 1);
        // Sonnet accepts "high", so the effort is kept.
        assert_eq!(
            state.confirm(),
            PickerAction::Choose {
                agent_id: "claude".into(),
                model: Some("sonnet".into()),
                effort: Some("high".into()),
                account: None,
            }
        );
        state.open();
        state.move_by(1);
        // Haiku has no efforts: effort is dropped and Right is unhandled.
        assert_eq!(state.highlighted_row().map(|r| r.kind), Some(RowKind::Model(2)));
        assert_eq!(state.right(), PickerAction::Unhandled);
        assert_eq!(
            state.confirm(),
            PickerAction::Choose {
                agent_id: "claude".into(),
                model: Some("haiku".into()),
                effort: None,
                account: None,
            }
        );
    }

    #[test]
    fn effort_column() {
        let mut state = state("claude", Some("opus"), Some("medium"));
        assert_eq!(
            state.effort_options(),
            vec![None, Some("low".into()), Some("medium".into()), Some("high".into())]
        );
        assert_eq!(state.effort_highlight(), 2);
        assert_eq!(state.right(), PickerAction::None);
        assert_eq!(state.focus(), PickerFocus::Effort);
        // Right goes along the bar and stops at its end.
        state.right();
        state.right();
        assert_eq!(state.effort_highlight(), 3);
        assert_eq!(
            state.confirm(),
            PickerAction::Choose {
                agent_id: "claude".into(),
                model: Some("opus".into()),
                effort: Some("high".into()),
                account: None,
            }
        );
        state.open();
        state.right();
        state.left();
        state.left();
        assert_eq!((state.effort_highlight(), state.focus()), (1, PickerFocus::Effort));
        state.move_by(-1);
        assert_eq!(state.focus(), PickerFocus::List);
        assert_eq!(
            state.choose_effort(0, 0),
            PickerAction::Choose {
                agent_id: "claude".into(),
                model: Some("opus".into()),
                effort: None,
                account: None,
            }
        );
    }

    #[test]
    fn the_effort_bar_keeps_to_the_chats_own_model() {
        let mut state = state("claude", Some("opus"), Some("medium"));
        // The pointer passes Sonnet and Haiku on its way down to the bar.
        state.hover_row(1);
        state.hover_row(2);
        let (ix, row) = state.effort_row().expect("a row");
        assert_eq!((ix, state.efforts_of(&row).len()), (0, 4));
        // With the keyboard it is about the row that was left with Right.
        state.hover_row(1);
        state.right();
        assert_eq!(state.effort_row().map(|(ix, _)| ix), Some(1));
        // Another provider's tab has no model of the chat's.
        state.select_tab(2);
        assert_eq!(state.effort_row().map(|(ix, _)| ix), Some(0));
    }

    #[test]
    fn ultracode_is_a_switch_beside_the_levels() {
        let mut state = state("claude", Some("opus"), Some("high"));
        let mut all = providers();
        all[0].models[0].reasoning_efforts.push("ultracode".into());
        state.set_providers(all);
        state.open();
        let effort = |state: &PickerState| state.choice().and_then(|c| c.effort.clone());
        let (ix, row) = state.effort_row().expect("a row");
        assert_eq!((state.efforts_of(&row).len(), state.ultracode_of(&row)), (4, Some(false)));
        state.choose_effort(ix, 4);
        assert_eq!(effort(&state).as_deref(), Some("high+ultracode"));
        assert_eq!(state.ultracode_of(&row), Some(true));
        // Another level keeps it on; so does the model's own.
        state.choose_effort(ix, 1);
        assert_eq!(effort(&state).as_deref(), Some("low+ultracode"));
        state.choose_effort(ix, 0);
        assert_eq!(effort(&state).as_deref(), Some("ultracode"));
        // With the keyboard: past the last level, Enter switches it off.
        state.open();
        (0..9).for_each(|_| drop(state.right()));
        assert_eq!(state.effort_highlight(), 4);
        state.confirm();
        assert_eq!(effort(&state), None);
        // Sonnet has no such switch.
        assert_eq!(state.ultracode_of(&state.rows()[1].clone()), None);
        assert_eq!(state.choose_effort(1, 3), PickerAction::None);
    }

    #[test]
    fn rail_navigation_and_setup() {
        let mut state = state("claude", None, None);
        assert_eq!(state.left(), PickerAction::None);
        assert_eq!(state.focus(), PickerFocus::Rail);
        state.move_by(1);
        assert_eq!(state.tab(), 1);
        // Signed out: no rows, Enter asks for setup.
        assert!(state.rows().is_empty());
        assert_eq!(state.confirm(), PickerAction::None);
        assert_eq!(state.focus(), PickerFocus::List);
        assert_eq!(state.confirm(), PickerAction::Setup { agent_id: "codex".into() });
        // Left is unhandled while a query is typed.
        state.set_query("x");
        assert_eq!(state.left(), PickerAction::Unhandled);
    }

    #[test]
    fn a_started_chat_can_switch_to_any_provider() {
        // The user's bug: other providers were greyed out once a chat had
        // messages. The core hands the chat over with a summary instead.
        let mut state = state("claude", Some("opus"), None);
        state.set_started(true);
        assert!(state.is_started());
        assert!(state.tab_enabled(2) && state.select_tab(2));
        assert_eq!(
            state.choose_row(0),
            PickerAction::Choose {
                agent_id: "gemini".into(),
                model: Some("g-pro".into()),
                effort: None,
                account: None,
            }
        );
        // Search spans every ready provider, all pickable.
        let mut state = super::tests::state("claude", None, None);
        state.set_started(true);
        state.set_query("o");
        let rows = state.rows();
        assert!(rows.iter().any(|r| r.provider == 2));
        assert!(rows.iter().all(|r| r.enabled));
        // A signed-out provider still shows no rows (its status panel instead).
        assert!(!rows.iter().any(|r| r.provider == 1));
    }

    #[test]
    fn an_unavailable_agent_opens_on_the_first_ready_provider() {
        for (agent, status) in [
            ("codex", None),
            ("codex", Some(ProviderStatus::NotInstalled { install_page: "https://x".into() })),
            ("demo", None),
        ] {
            let mut state = state(agent, None, None);
            if let Some(status) = status {
                let mut providers = providers();
                providers[1].status = status;
                state.set_providers(providers);
            }
            state.set_started(true);
            assert!(!state.current_available());
            state.open();
            assert_eq!(state.tab(), 0);
            assert!(state.rows().iter().all(|r| r.enabled));
        }
        let state = state("demo", None, None);
        let chip = state.chip().expect("chip");
        assert_eq!((chip.model.as_str(), chip.unavailable), ("Demo", true));
    }

    #[test]
    fn each_account_gets_its_own_tile() {
        // Two Claude sign-ins: two Claude tiles, picked per account.
        let mut providers = providers();
        let tile = |id: &str, badge: &str| {
            let mut tile = providers[0].clone();
            tile.account = Some(ProviderAccount {
                id: id.to_string().into(),
                label: format!("Account {badge}").into(),
                badge: badge.to_string().into(),
            });
            tile
        };
        let (first, second) = (tile("acc-1", "1"), tile("acc-2", "2"));
        providers.splice(0..1, [first, second]);
        let mut state = PickerState::default();
        state.set_providers(providers);
        state.set_choice(ComposerChoice {
            agent_id: "claude".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Auto,
            account: Some("acc-2".into()),
        });
        state.open();
        // Opens on the chat's own account tile.
        assert_eq!(state.tab(), 1);
        assert!(state.is_current(&state.rows()[1]));
        // Picking on the other tile carries that account.
        assert!(state.select_tab(0));
        assert!(!state.rows().iter().any(|row| state.is_current(row)));
        match state.choose_row(0) {
            PickerAction::Choose { agent_id, account, .. } => {
                assert_eq!(agent_id.as_ref(), "claude");
                assert_eq!(account.as_ref().map(|id| id.as_ref()), Some("acc-1"));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(state.current_provider(), Some(0));
        // Search lists Claude's models once, not once per account.
        state.set_query("opus");
        assert_eq!(state.rows().len(), 1);
    }

    #[test]
    fn starred_models_come_first_and_stay_starred() {
        let mut state = state("claude", None, None);
        let before: Vec<String> =
            state.rows().iter().filter_map(|r| state.model(r)).map(|m| m.id.clone()).collect();
        let last = state.rows().len() - 1;
        let row = state.rows()[last].clone();
        let (agent, model) = state.toggle_favorite(&row).expect("a model row");
        assert_eq!(agent.as_ref(), "claude");
        // The starred model moved to the top; the rest keep their order.
        let rows = state.rows();
        assert!(state.is_favorite(&rows[0]));
        assert_eq!(state.model(&rows[0]).map(|m| m.id.clone()), Some(model.clone()));
        let after: Vec<String> =
            rows.iter().filter_map(|r| state.model(r)).map(|m| m.id.clone()).collect();
        let mut expected = vec![model.clone()];
        expected.extend(before.iter().filter(|id| **id != model).cloned());
        assert_eq!(after, expected);
        // Saved keys come back as favourites; toggling again unstars.
        state.set_favorites([favorite_key("claude", &model)]);
        assert!(state.is_favorite(&state.rows()[0]));
        let first = state.rows()[0].clone();
        state.toggle_favorite(&first);
        assert!(!state.rows().iter().any(|r| state.is_favorite(r)));
    }

    #[test]
    fn favorites_across_providers_shows_only_ready_starred_models() {
        let mut state = state("claude", None, None);
        let claude = state.rows()[0].clone();
        state.toggle_favorite(&claude);
        state.select_tab(2);
        let gemini = state.rows()[0].clone();
        state.toggle_favorite(&gemini);

        state.toggle_favorites_across_providers();
        assert!(state.favorites_across_providers());
        let rows = state.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(state.providers()[rows[0].provider].id.as_ref(), "claude");
        assert_eq!(state.providers()[rows[1].provider].id.as_ref(), "gemini");
        assert!(rows.iter().all(|row| state.is_favorite(row)));

        state.toggle_favorites_across_providers();
        assert!(!state.favorites_across_providers());
    }

    #[test]
    fn chip_summary() {
        let state = state("claude", Some("opus"), Some("high"));
        let chip = state.chip().expect("chip");
        assert_eq!(chip.model, "Opus");
        assert_eq!(chip.effort.as_deref(), Some("high"));
        assert!(!chip.unavailable);
        let state = super::tests::state("codex", None, None);
        let chip = state.chip().expect("chip");
        // An unavailable agent is named, as that is what needs fixing.
        assert_eq!(chip.model, "Codex");
        assert!(chip.unavailable);
        let state = super::tests::state("gemini", None, None);
        // The CLI's default is named by the model it stands for.
        assert_eq!(state.chip().map(|c| c.model), Some("Gemini Pro".into()));
        let state = super::tests::state("acp", Some("custom-1"), None);
        assert_eq!(state.chip().map(|c| c.model), Some("custom-1".into()));
    }

    #[test]
    fn model_labels_carry_the_version() {
        let info = |name: &str, description: Option<&str>| ModelInfo {
            id: "x".into(),
            display_name: name.into(),
            description: description.map(Into::into),
            is_default: false,
            default_effort: None,
            reasoning_efforts: Vec::new(),
        };
        assert_eq!(model_label(&info("Opus 4.1", Some("Older"))), "Opus 4.1");
        assert_eq!(
            model_label(&info("opus", Some("Opus 5.5 · Best for everyday work"))),
            "Opus 5.5"
        );
        assert_eq!(
            model_label(&info("Default (recommended)", Some("Sonnet 4.5 · Smart and fast"))),
            "Sonnet 4.5"
        );
        assert_eq!(model_label(&info("Haiku", Some("Haiku 4.5 - fastest"))), "Haiku 4.5");
        // No version anywhere: the name as is.
        assert_eq!(model_label(&info("Opus", Some("Most capable, for complex work"))), "Opus");
        assert_eq!(model_label(&info("Opus", None)), "Opus");
        let local =
            ModelInfo { id: "bhippi-8080/qwen4".into(), ..info("Open Models / Qwen4 35B", None) };
        assert_eq!(model_label(&local), "Qwen4 35B");
        assert_eq!(model_label(&info("vendor/model-2", None)), "vendor/model-2");
        // A long sentence with a number is not a name.
        assert_eq!(
            model_label(&info("Big", Some("Handles 1M tokens of context for big repos"))),
            "Big"
        );
    }

    #[test]
    fn labels() {
        assert_eq!(effort_label("medium"), "Medium");
        assert_eq!(effort_label("xhigh"), "Extra");
        assert_eq!(effort_label("max+ultracode"), "Max · Ultracode");
        assert_eq!(effort_label("ultracode"), "Ultracode");
        assert_eq!(mode_label(PermissionMode::FullAuto), "Bypass permissions");
        assert_eq!(mode_label(PermissionMode::Ask), "Manual");
        assert_eq!(mode_label(PermissionMode::AutoEdit), "Accept edits");
        assert_eq!(mode_label(PermissionMode::Auto), "Auto");
        assert_eq!(mode_index(PermissionMode::Auto), 0);
        assert_eq!(mode_index(PermissionMode::Plan), 3);
    }
}
