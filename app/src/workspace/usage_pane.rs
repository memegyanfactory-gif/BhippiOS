//! The Usage panel, laid out like Nexa's: tabs (Overview and one per
//! provider with data), the range dropdown and API value | Tokens; four
//! stat cards with sparklines; provider chips that filter everything below;
//! a Plan limits card per account; the Activity card (a bar chart by day and
//! a donut by provider, account or model); and the Accounts table.
//!
//! The numbers come from the usage reports Bhippi stored for every turn
//! (`Store::usage_since`) and the accounts' own state; the dollar value is
//! an estimate at standard API rates ([`bhippi_core::prices`]), not a bill.
//! The sums are in [`super::usage_data`].

use bhippi_ui::kit::Ellipsis as _;
use std::collections::{HashMap, HashSet};

use bhippi_protocol::{Account, AccountKind, ChatStatus, LimitsSnapshot};
use bhippi_store::{LimitHit, Store, TurnMetrics, TurnOutcome, UsageRow};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Segment};
use bhippi_ui::theme::{
    CARD_PAD, CHART_H, CHIP_H, DONUT, DONUT_RING, ICON_SM, ICON_XS, RADIUS, RADIUS_SM,
    SMALL_CARD_PAD, SPACE_2XL, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
    SPARK_H, STATUS_DOT, TEXT_CAPS, TEXT_HEADING, TEXT_META, TEXT_TITLE, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, Hsla, PathBuilder, Pixels, Rgba, SharedString, Window,
    canvas, div, point, prelude::*, px, relative,
};

use super::Workspace;
use super::usage_data::{self as ud, Breakdown, Group, Metric, Range, Summary};

/// The Usage panel's choices and the reports it last read.
pub(super) struct UsageState {
    pub range: Range,
    pub metric: Metric,
    /// `None`: Overview; else a provider (agent id).
    pub tab: Option<String>,
    pub breakdown: Breakdown,
    /// Providers whose chip is turned off.
    pub hidden: HashSet<String>,
    /// Accounts whose e-mail address is shown in full.
    pub revealed: HashSet<String>,
    pub range_open: bool,
    rows: Vec<UsageRow>,
    hits: Vec<LimitHit>,
    accounts: Vec<Account>,
    /// The latest plan-limits reading of each account, by limits key.
    limits: HashMap<String, LimitsSnapshot>,
    /// Finished turns of the last [`super::usage_turns::TURN_DAYS`] days.
    turns: Vec<TurnMetrics>,
    loaded: bool,
    /// A read is under way.
    loading: bool,
    /// Something changed during that read: read once more after it.
    again: bool,
    /// Made-up reports are on show (the smoke run): no real read replaces them.
    demo: bool,
}

impl Default for UsageState {
    fn default() -> Self {
        Self {
            range: Range::Month,
            metric: Metric::Value,
            tab: None,
            breakdown: Breakdown::Provider,
            hidden: HashSet::new(),
            revealed: HashSet::new(),
            range_open: false,
            rows: Vec::new(),
            hits: Vec::new(),
            accounts: Vec::new(),
            limits: HashMap::new(),
            turns: Vec::new(),
            loaded: false,
            loading: false,
            again: false,
            demo: false,
        }
    }
}

/// What the panel reads from the store.
struct UsageRead {
    rows: Vec<UsageRow>,
    hits: Vec<LimitHit>,
    accounts: Vec<Account>,
    limits: Vec<(String, LimitsSnapshot)>,
    turns: Vec<TurnMetrics>,
}

fn read_usage(s: &mut Store) -> bhippi_store::Result<UsageRead> {
    let now = now_ms();
    let since = ud::query_since(now, local_offset(), Range::Quarter);
    s.refresh_turn_metrics()?;
    Ok(UsageRead {
        rows: s.usage_since(since)?,
        hits: s.limit_hits_since(since)?,
        accounts: s.list_accounts(None)?,
        limits: s.all_usage_limits()?,
        turns: s.turn_metrics_since(now - super::usage_turns::TURN_DAYS * ud::DAY_MS)?,
    })
}

impl UsageState {
    fn take(&mut self, read: UsageRead) {
        let UsageRead { mut rows, hits, accounts, limits, turns } = read;
        // A chat that never chose an account ran on its agent's own sign-in.
        for row in &mut rows {
            if row.account_id.is_none() {
                row.account_id = accounts
                    .iter()
                    .find(|a| a.agent_id == row.agent_id && a.kind == AccountKind::Default)
                    .map(|a| a.id.clone());
            }
        }
        self.rows = rows;
        self.hits = hits;
        self.accounts = accounts;
        self.limits = limits.into_iter().collect();
        self.turns = turns;
    }
}

/// The local UTC offset, in seconds.
fn local_offset() -> i64 {
    i64::from(chrono::Local::now().offset().local_minus_utc())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// "Oct 28" for a day number.
fn day_label(day: i64) -> String {
    chrono::DateTime::from_timestamp(day * 86_400, 0)
        .map(|d| d.format("%b %-d").to_string())
        .unwrap_or_default()
}

/// The colour of the `ix`-th series (the accent is not one: it is the
/// same blue as links).
fn series_color(ix: usize, theme: &Theme) -> Rgba {
    let palette =
        [theme.accent_green, theme.link, theme.progress, theme.warn, theme.thinking, theme.danger];
    palette[ix % palette.len()]
}

fn kind_label(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Default => "System sign-in",
        AccountKind::Profile => "Profile sign-in",
        AccountKind::ApiKey => "API key",
    }
}

impl Workspace {
    /// Reads the reports for the longest range (and the one before it), so
    /// changing the range needs no new read. Away from the window: after a
    /// long day it reads a lot. Asked again meanwhile, it reads once more.
    pub(super) fn load_usage(&mut self, cx: &mut Context<Self>) {
        if self.usage.demo {
            return;
        }
        if self.usage.loading {
            self.usage.again = true;
            return;
        }
        self.usage.loading = true;
        let hub = self.core.hub();
        let task = cx.background_spawn(async move { hub.with_store(read_usage) });
        cx.spawn(async move |this, cx| {
            let read = task.await;
            this.update(cx, |this, cx| {
                this.usage.loading = false;
                // Also after a failure, or drawing would ask again for ever.
                this.usage.loaded = true;
                match read {
                    _ if this.usage.demo => {}
                    Ok(read) => this.usage.take(read),
                    Err(err) => this.error = Some(err.to_string().into()),
                }
                if std::mem::take(&mut this.usage.again) {
                    this.load_usage(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The smoke run's `usage` screen: a month of made-up reports for the
    /// chats there are (only in memory; nothing is saved).
    pub fn demo_usage(&mut self, cx: &mut Context<Self>) {
        if let Some(read) = self.with_store(read_usage) {
            self.usage.take(read);
        }
        self.usage.loaded = true;
        self.usage.demo = true;
        let now = now_ms();
        let mut rows = Vec::new();
        for (ix, chat) in self.chats.iter().enumerate().take(4) {
            for day in 0..30i64 {
                if (day + ix as i64) % 3 == 0 {
                    continue;
                }
                let scale = ((day * 7 + ix as i64 * 13) % 11 + 1) as u64;
                rows.push(UsageRow {
                    ts: now - day * ud::DAY_MS - 3_600_000,
                    chat_id: chat.id.clone(),
                    project_id: chat.project_id.clone(),
                    agent_id: if ix % 2 == 0 { "claude".into() } else { "codex".into() },
                    model: (ix == 0).then(|| "claude-opus-5-5".into()),
                    account_id: None,
                    input_tokens: 40_000 * scale,
                    output_tokens: 6_000 * scale,
                    cache_tokens: 300_000 * scale,
                    cost_usd: None,
                });
            }
        }
        rows.sort_by_key(|r| r.ts);
        self.usage.rows = rows;
        self.usage.turns = demo_turns(now);
        cx.notify();
    }

    /// A chat is running a turn (the "Live" pill).
    fn usage_live(&self) -> bool {
        self.chats.iter().any(|c| c.status == ChatStatus::Running)
    }

    /// The panel header's Live pill and Refresh button.
    pub(super) fn usage_header_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .when(self.usage_live(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .h(px(CHIP_H))
                        .px(px(SPACE_MD))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(div().size(px(STATUS_DOT)).rounded_full().bg(theme.accent_green))
                        .child("Live"),
                )
            })
            .child(
                kit::outline_button("usage-refresh", Some(Icon::Refresh), "Refresh", theme)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.load_usage(cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn agent_label(&self, agent_id: &str) -> String {
        self.agent_name(agent_id)
    }

    /// An account group's name and second line ("Claude · System sign-in").
    fn account_names(&self, group: &Group) -> (String, String, Option<&Account>) {
        let agent = self.agent_label(&group.provider);
        match self.usage.accounts.iter().find(|a| a.id == group.key) {
            Some(account) => {
                let kind = kind_label(account.kind);
                let name = if account.kind == AccountKind::Default && account.label == "Default" {
                    kind.to_string()
                } else {
                    account.label.clone()
                };
                (name, format!("{agent} · {kind}"), Some(account))
            }
            None if group.key.ends_with(":unknown") => ("Unknown account".into(), agent, None),
            None if group.key.ends_with(":default") => ("System sign-in".into(), agent, None),
            None => ("Removed account".into(), agent, None),
        }
    }

    /// A model group's name.
    fn model_name(&self, group: &Group) -> String {
        match group.key.strip_suffix(":default") {
            Some(agent) => format!("{} default", self.agent_label(agent)),
            None => group.key.clone(),
        }
    }

    fn group_name(&self, group: &Group, breakdown: Breakdown) -> String {
        match breakdown {
            Breakdown::Provider => self.agent_label(&group.key),
            Breakdown::Account => self.account_names(group).0,
            Breakdown::Model => self.model_name(group),
        }
    }

    fn set_usage(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut UsageState)) {
        change(&mut self.usage);
        cx.notify();
    }

    pub(super) fn render_usage(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.usage.loaded {
            if !self.usage.loading {
                self.load_usage(cx);
            }
            let note = div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(SPACE_SM))
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child(icon(Icon::Loader).size(px(ICON_SM)).text_color(theme.text_muted))
                .child("Reading your usage\u{2026}");
            return note.into_any_element();
        }
        let (now, offset) = (now_ms(), local_offset());
        let state = &self.usage;
        let range = state.range;
        let tab = state.tab.clone();
        let in_tab = |r: &UsageRow| tab.as_ref().is_none_or(|t| *t == r.agent_id);
        // Every provider with data in the longest range (the tabs).
        let mut tabs: Vec<String> = Vec::new();
        for row in &state.rows {
            if !tabs.contains(&row.agent_id) {
                tabs.push(row.agent_id.clone());
            }
        }
        // The chips list the tab's providers, the rest follows them.
        let all = ud::summarize(&state.rows, &state.hits, now, offset, range, in_tab);
        let hidden = state.hidden.clone();
        let shown = ud::summarize(&state.rows, &state.hits, now, offset, range, |r| {
            in_tab(r) && !hidden.contains(&r.agent_id)
        });
        // Each provider keeps its colour whatever is filtered.
        let colors: HashMap<String, Rgba> = tabs
            .iter()
            .enumerate()
            .map(|(ix, agent)| (agent.clone(), series_color(ix, theme)))
            .collect();

        let mut body = div()
            .id("usage-body")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .px(px(SPACE_2XL))
            .pb(px(SPACE_2XL))
            .gap(px(SPACE_2XL))
            .child(self.usage_tabs(&tabs, theme, cx))
            .child(self.usage_title(&shown, theme, cx));
        if all.is_empty() && shown.is_empty() {
            body = body.child(crate::empty_states::render(
                crate::empty_states::EmptyKind::NoUsage,
                theme,
                cx.listener(|_, _, _, cx| {
                    cx.emit(super::WorkspaceEvent::Navigate(
                        bhippi_core::app_nav::NavTarget::Settings(Some("Providers".into())),
                    ));
                }),
            ));
            return super::panels::pane_scroll("usage", body, theme, window, cx);
        }
        body = body
            .child(self.stat_cards(&shown, theme))
            .child(super::usage_turns::render(&self.usage.turns, self.usage.tab.as_deref(), theme))
            .child(self.provider_chips(&all, &colors, theme, cx))
            .child(self.plan_limits(&shown, theme, cx))
            .child(self.activity(&shown, &colors, theme, cx))
            .child(self.accounts_table(&shown, &colors, theme));
        super::panels::pane_scroll("usage", body, theme, window, cx)
    }

    /// Overview and one tab per provider.
    fn usage_tabs(&self, tabs: &[String], theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let current = self.usage.tab.clone();
        let tab = |id: SharedString,
                   glyph: Option<Icon>,
                   agent: Option<String>,
                   label: String,
                   selected: bool,
                   cx: &mut Context<Self>| {
            let hover = theme.bg_hover;
            let logo = agent.as_deref().and_then(bhippi_ui::logos::provider_logo);
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(CHIP_H + 4.))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS_SM))
                .border_1()
                .text_size(px(TEXT_UI))
                .cursor_pointer()
                .when(selected, |d| {
                    d.bg(theme.bg_active).border_color(theme.window_border).text_color(theme.text)
                })
                .when(!selected, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(theme.text_muted)
                        .hover(move |s| s.bg(hover))
                })
                .when_some(glyph, |d, glyph| {
                    d.child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_muted))
                })
                .when_some(logo, |d, logo| d.child(logo_tile(logo)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let agent = agent.clone();
                    this.set_usage(cx, |u| {
                        u.tab = agent;
                        u.hidden.clear();
                    });
                }))
        };
        let mut row =
            div().flex().flex_wrap().items_center().gap(px(SPACE_XS)).pt(px(SPACE_XS)).child(tab(
                "usage-tab-overview".into(),
                Some(Icon::Grid),
                None,
                "Overview".into(),
                current.is_none(),
                cx,
            ));
        for agent in tabs {
            let selected = current.as_deref() == Some(agent.as_str());
            row = row.child(tab(
                SharedString::from(format!("usage-tab-{agent}")),
                None,
                Some(agent.clone()),
                self.agent_label(agent),
                selected,
                cx,
            ));
        }
        row.into_any_element()
    }

    /// "Overview" and its line, the range dropdown and API value | Tokens.
    fn usage_title(&self, shown: &Summary, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let title = match &self.usage.tab {
            Some(agent) => self.agent_label(agent),
            None => "Overview".into(),
        };
        let providers = shown.providers.iter().filter(|g| g.totals.requests > 0).count();
        let accounts = shown.accounts.iter().filter(|g| g.totals.requests > 0).count();
        let subtitle = format!(
            "{providers} provider{} · {accounts} account{} with usage in the {}",
            if providers == 1 { "" } else { "s" },
            if accounts == 1 { "" } else { "s" },
            self.usage.range.phrase()
        );
        let metric_ix = usize::from(self.usage.metric == Metric::Tokens);
        let entity = cx.entity();
        let segmented = kit::segmented(
            "usage-metric",
            [Segment::label("API value"), Segment::label("Tokens")],
            metric_ix,
            theme,
            move |ix, _, cx| {
                let metric = if *ix == 1 { Metric::Tokens } else { Metric::Value };
                entity.update(cx, |this, cx| this.set_usage(cx, |u| u.metric = metric));
            },
        );
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(SPACE_LG))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(200.))
                    .gap(px(SPACE_2XS))
                    .child(
                        div()
                            .text_size(px(TEXT_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(subtitle),
                    ),
            )
            .child(self.range_dropdown(theme, cx))
            .child(segmented)
            .into_any_element()
    }

    fn range_dropdown(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let open = self.usage.range_open;
        let current = self.usage.range;
        let hover = theme.bg_hover;
        let mut wrap = div().relative().flex_none().child(
            div()
                .id("usage-range")
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(32.))
                .px(px(SPACE_LG))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .text_size(px(TEXT_UI))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(current.label())
                .child(icon(Icon::ChevronDown).size(px(ICON_XS)).text_color(theme.text_faint))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_usage(cx, |u| u.range_open = !u.range_open);
                })),
        );
        if open {
            let mut menu = kit::popover("usage-range-menu", theme).w(px(170.)).on_mouse_down_out(
                cx.listener(|this, _, _, cx| this.set_usage(cx, |u| u.range_open = false)),
            );
            for range in Range::ALL {
                menu = menu.child(
                    kit::menu_row(
                        SharedString::from(format!("usage-range-{}", range.days())),
                        None,
                        range.label(),
                        None,
                        range == current,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_usage(cx, |u| {
                            u.range = range;
                            u.range_open = false;
                        });
                    })),
                );
            }
            wrap = wrap.child(
                bhippi_ui::layer(div().absolute().top(px(36.)).right_0().child(menu))
                    .with_priority(1),
            );
        }
        wrap.into_any_element()
    }

    /// Estimated API value, Tokens, Requests, Closest to a limit.
    fn stat_cards(&self, s: &Summary, theme: &Theme) -> AnyElement {
        let phrase = self.usage.range.phrase();
        let value = ud::series(&s.daily, Metric::Value);
        let tokens = ud::series(&s.daily, Metric::Tokens);
        let requests: Vec<f64> = s.daily.iter().map(|d| d.requests as f64).collect();
        let hits: Vec<f64> = s.limit_hits.iter().map(|h| f64::from(*h)).collect();
        let (limit_title, limit_line) = self.closest_limit(s);
        let line = theme.accent_green;
        div()
            .flex()
            .flex_wrap()
            .gap(px(SPACE_LG))
            .child(stat_card(
                format!("Estimated API value · {phrase}"),
                ud::money(s.total.value),
                "Standard API rates · not your bill".into(),
                &value,
                line,
                theme,
            ))
            .child(stat_card(
                "Tokens".into(),
                ud::short(s.total.tokens as f64),
                format!(
                    "{} from cache · {:.0}%",
                    ud::short(s.total.cache as f64),
                    s.total.cache_share() * 100.
                ),
                &tokens,
                line,
                theme,
            ))
            .child(stat_card(
                "Requests".into(),
                s.total.requests.to_string(),
                format!(
                    "{} session{} · {} provider{}",
                    s.sessions,
                    if s.sessions == 1 { "" } else { "s" },
                    s.providers.len(),
                    if s.providers.len() == 1 { "" } else { "s" }
                ),
                &requests,
                line,
                theme,
            ))
            .child(stat_card(
                "Closest to a limit".into(),
                limit_title,
                limit_line,
                &hits,
                theme.progress,
                theme,
            ))
            .into_any_element()
    }

    /// The latest plan-limits reading of an account group: under its own id,
    /// or (for the agent's own sign-in) under `<agent>:default`, the newer.
    fn account_limits(&self, group: &Group) -> Option<&LimitsSnapshot> {
        let own = self.usage.limits.get(&group.key);
        let is_default = group.key == bhippi_protocol::limits_key(&group.provider, None)
            || self
                .usage
                .accounts
                .iter()
                .any(|a| a.id == group.key && a.kind == AccountKind::Default);
        let default = is_default
            .then(|| self.usage.limits.get(&bhippi_protocol::limits_key(&group.provider, None)))
            .flatten();
        [own, default].into_iter().flatten().max_by_key(|l| l.updated_at_ms)
    }

    /// The account nearest a limit: one used up now, else the one that ran
    /// out most often in the range.
    fn closest_limit(&self, s: &Summary) -> (String, String) {
        let now = chrono::Utc::now().timestamp();
        let agents: HashSet<&str> = s.providers.iter().map(|g| g.key.as_str()).collect();
        if let Some(account) = self
            .usage
            .accounts
            .iter()
            .filter(|a| agents.contains(a.agent_id.as_str()))
            .filter(|a| a.is_exhausted(now))
            .min_by_key(|a| a.exhausted_until)
        {
            let hours = (account.exhausted_until.unwrap_or(now) - now).max(0) as f64 / 3600.;
            return (account.label.clone(), format!("Used up · resets in {hours:.1} h"));
        }
        // The fullest window any account reported.
        let fullest = s
            .accounts
            .iter()
            .filter_map(|g| Some((g, self.account_limits(g)?.most_used(now)?)))
            .max_by(|(_, a), (_, b)| a.used_at(now).total_cmp(&b.used_at(now)));
        if let Some((group, window)) = fullest {
            let mut line = format!("{} {}%", window.label, window.shown_pct(now));
            let reset = bhippi_ui::limits::reset_text_local(window.resets_at, now);
            if !reset.is_empty() {
                line.push_str(&format!(" · {}", reset.replacen("Resets", "resets", 1)));
            }
            return (self.account_names(group).0, line);
        }
        match s.hits_by_account.iter().max_by_key(|(k, n)| (**n, std::cmp::Reverse((*k).clone()))) {
            Some((key, n)) => {
                let name = self
                    .usage
                    .accounts
                    .iter()
                    .find(|a| a.id == *key)
                    .map_or_else(|| "System sign-in".to_string(), |a| a.label.clone());
                (name, format!("Ran out {n} time{} in this range", if *n == 1 { "" } else { "s" }))
            }
            None => ("–".into(), "No limits reported".into()),
        }
    }

    /// One chip per provider: on/off, value and share.
    fn provider_chips(
        &self,
        all: &Summary,
        colors: &HashMap<String, Rgba>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metric = self.usage.metric;
        let shares = ud::shares(&all.providers, metric);
        let mut row = div().flex().flex_wrap().gap(px(SPACE_SM));
        for (group, share) in all.providers.iter().zip(shares) {
            let on = !self.usage.hidden.contains(&group.key);
            let color = colors.get(&group.key).copied().unwrap_or(theme.text_muted);
            let key = group.key.clone();
            let hover = theme.window_border;
            row = row.child(
                div()
                    .id(SharedString::from(format!("usage-chip-{}", group.key)))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(30.))
                    .px(px(SPACE_MD))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.panel)
                    .text_size(px(TEXT_UI))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(hover))
                    .when(!on, |d| d.opacity(0.5))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(color)
                            .when(on, |d| d.bg(color))
                            .when(on, |d| {
                                d.child(icon(Icon::Check).size(px(10.)).text_color(theme.bg))
                            }),
                    )
                    .children(bhippi_ui::logos::provider_logo(&group.key).map(logo_tile))
                    .child(self.agent_label(&group.key))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ud::metric_text(group.totals.metric(metric), metric)),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(format!("{:.0}%", share * 100.)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let key = key.clone();
                        this.set_usage(cx, |u| {
                            if !u.hidden.remove(&key) {
                                u.hidden.insert(key);
                            }
                        });
                    })),
            );
        }
        row.into_any_element()
    }

    /// A card per account: its state, its sign-in, its limits and totals.
    fn plan_limits(&self, s: &Summary, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let groups: Vec<&Group> = s.accounts.iter().filter(|g| g.totals.requests > 0).collect();
        let count = groups.len();
        let now = chrono::Utc::now().timestamp();
        let mut cards = div().flex().flex_wrap().gap(px(SPACE_LG));
        for group in &groups {
            let (name, mut line, account) = self.account_names(group);
            let reading = self.account_limits(group).filter(|l| !l.windows.is_empty());
            if let Some(plan) = reading.and_then(|l| l.plan.as_ref()) {
                line.push_str(&format!(" · {plan}"));
            }
            let (pill, pill_color) = match account {
                Some(a) if a.needs_login => ("SIGN IN", theme.warn),
                Some(a) if !a.enabled => ("OFF", theme.text_faint),
                Some(a) if a.is_exhausted(now) => ("USED UP", theme.danger),
                _ => ("ACTIVE", theme.accent_green),
            };
            let limits = match account {
                Some(a) if a.is_exhausted(now) => {
                    let until = a.exhausted_until.unwrap_or(now);
                    let reason = a.exhausted_reason.map_or("limit reached", |r| r.label());
                    format!(
                        "Used up ({reason}) · resets {}",
                        chrono::DateTime::from_timestamp(until, 0)
                            .map(|d| d
                                .with_timezone(&chrono::Local)
                                .format("%b %-d, %H:%M")
                                .to_string())
                            .unwrap_or_default()
                    )
                }
                _ => match s.hits_by_account.get(&group.key) {
                    Some(n) => {
                        format!("Ran out {n} time{} in this range", if *n == 1 { "" } else { "s" })
                    }
                    None if reading.is_some() => String::new(),
                    None if !bhippi_protocol::reports_usage_limits(&group.provider) => {
                        format!("Limits not reported by {}", self.agent_label(&group.provider))
                    }
                    None => "No limits reported yet.".into(),
                },
            };
            // The meters, as in the composer's usage popover.
            let meters = reading.map(|l| {
                let now = chrono::Utc::now().timestamp();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_MD))
                    .pt(px(SPACE_SM))
                    .children(
                        l.windows.iter().map(|w| bhippi_ui::limits::window_row(w, now, theme)),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(bhippi_ui::limits::updated_text(l.updated_at_ms, now_ms())),
                    )
            });
            // An e-mail address as the label is masked until the eye is pressed.
            let label = account.map(|a| a.label.clone()).unwrap_or_default();
            let is_email = label.contains('@');
            let revealed = self.usage.revealed.contains(&group.key);
            let key = group.key.clone();
            let email = is_email.then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(if revealed { label.clone() } else { ud::mask_email(&label) })
                    .child(
                        kit::icon_button_sm(
                            SharedString::from(format!("usage-reveal-{}", group.key)),
                            if revealed { Icon::EyeOff } else { Icon::Eye },
                            theme,
                        )
                        .tooltip(kit::tooltip(if revealed {
                            "Hide address"
                        } else {
                            "Show address"
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let key = key.clone();
                            this.set_usage(cx, |u| {
                                if !u.revealed.remove(&key) {
                                    u.revealed.insert(key);
                                }
                            });
                        })),
                    )
            });
            let name = if is_email && !revealed { ud::mask_email(&name) } else { name };
            let spark = ud::sparkline(&ud::series(&group.daily, self.usage.metric));
            cards = cards.child(
                kit::card(theme)
                    .w(px(300.))
                    .flex_none()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(SPACE_XS))
                            .p(px(SMALL_CARD_PAD))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(SPACE_SM))
                                    .children(
                                        bhippi_ui::logos::provider_logo(&group.provider)
                                            .map(logo_tile),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .ellipsis()
                                            .text_size(px(TEXT_UI))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .px(px(SPACE_SM))
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(theme.border)
                                            .text_size(px(TEXT_CAPS))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(pill_color)
                                            .child(pill),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(line),
                            )
                            .children(email)
                            .children(meters)
                            .when(!limits.is_empty(), |d| {
                                d.child(
                                    div()
                                        .pt(px(SPACE_SM))
                                        .text_size(px(TEXT_META))
                                        .text_color(theme.text_muted)
                                        .child(limits),
                                )
                            }),
                    )
                    .child(div().h(px(1.)).bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(SPACE_LG))
                            .p(px(SMALL_CARD_PAD))
                            .child(mini_stat(
                                ud::money(group.totals.value),
                                self.usage.range.phrase(),
                                theme,
                            ))
                            .child(mini_stat(
                                ud::short(group.totals.tokens as f64),
                                "tokens".into(),
                                theme,
                            ))
                            .child(mini_stat(
                                group.totals.requests.to_string(),
                                "requests".into(),
                                theme,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(40.))
                                    .child(sparkline(spark, theme.accent_green)),
                            ),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .child(section_title(
                "Plan limits",
                format!(
                    "{count} account{} · as each provider reports them",
                    if count == 1 { "" } else { "s" }
                ),
                theme,
            ))
            .child(if count == 0 {
                div()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .child("No account was used in this range.")
                    .into_any_element()
            } else {
                cards.into_any_element()
            })
            .into_any_element()
    }

    /// The bar chart by day and the donut.
    fn activity(
        &self,
        s: &Summary,
        colors: &HashMap<String, Rgba>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metric = self.usage.metric;
        let breakdown = self.usage.breakdown;
        let groups = s.groups(breakdown);
        let color_of = |ix: usize, g: &Group| match breakdown {
            Breakdown::Provider => colors.get(&g.key).copied().unwrap_or(theme.text_muted),
            _ => series_color(ix, theme),
        };
        let entity = cx.entity();
        let segmented = kit::segmented(
            "usage-breakdown",
            Breakdown::ALL.map(|b| Segment::label(b.label())),
            Breakdown::ALL.iter().position(|b| *b == breakdown).unwrap_or(0),
            theme,
            move |ix, _, cx| {
                let b = Breakdown::ALL[*ix];
                entity.update(cx, |this, cx| this.set_usage(cx, |u| u.breakdown = b));
            },
        );

        // Bars: each day stacked by group.
        let max = s.daily.iter().map(|d| d.metric(metric)).fold(0., f64::max);
        let mut bars = div()
            .flex()
            .items_end()
            .gap(px(if s.days > 40 { 1. } else { 3. }))
            .h(px(CHART_H))
            .flex_1();
        for day in 0..s.days {
            let mut bar = div().flex().flex_col_reverse().flex_1().h_full().justify_start();
            if max > 0. {
                for (ix, g) in groups.iter().enumerate() {
                    let v = g.daily[day].metric(metric);
                    if v > 0. {
                        bar = bar.child(
                            div()
                                .w_full()
                                .h(relative((v / max) as f32))
                                .min_h(px(1.))
                                .bg(color_of(ix, g)),
                        );
                    }
                }
            }
            bars = bars.child(bar);
        }
        let axis =
            |text: String| div().text_size(px(TEXT_CAPS)).text_color(theme.text_faint).child(text);
        let gridline = || div().h(px(1.)).w_full().bg(theme.border);
        let chart = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(260.))
            .gap(px(SPACE_SM))
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_size(px(TEXT_META))
                    .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(format!(
                        "{} by {}",
                        if metric == Metric::Value { "API value" } else { "Tokens" },
                        breakdown.label().to_lowercase()
                    )))
                    .child(div().text_color(theme.text_muted).child(format!(
                        "{} total",
                        ud::metric_text(s.total.metric(metric), metric)
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(SPACE_SM))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .h(px(CHART_H))
                            .child(axis(ud::metric_text(max, metric)))
                            .child(axis(ud::metric_text(max / 2., metric)))
                            .child(axis(ud::metric_text(0., metric))),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .child(gridline())
                                    .child(gridline())
                                    .child(gridline()),
                            )
                            .child(bars),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pl(px(40.))
                    .child(axis(day_label(s.first_day)))
                    .child(axis(day_label(s.first_day + s.days as i64 / 2)))
                    .child(axis(day_label(s.first_day + s.days as i64 - 1))),
            );

        // Donut and its legend.
        let shares = ud::shares(groups, metric);
        let segments: Vec<(f32, Rgba)> = groups
            .iter()
            .enumerate()
            .zip(&shares)
            .map(|((ix, g), share)| (*share as f32, color_of(ix, g)))
            .collect();
        let mut legend = div().flex().flex_col().gap(px(SPACE_XS)).w_full();
        for (ix, (g, share)) in groups.iter().zip(&shares).enumerate().take(8) {
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .text_size(px(TEXT_META))
                    .child(div().size(px(8.)).rounded(px(2.)).bg(color_of(ix, g)))
                    .child(div().flex_1().min_w_0().ellipsis().child(self.group_name(g, breakdown)))
                    .child(div().child(ud::metric_text(g.totals.metric(metric), metric)))
                    .child(
                        div()
                            .w(px(36.))
                            .text_right()
                            .text_color(theme.text_muted)
                            .child(format!("{:.0}%", share * 100.)),
                    ),
            );
        }
        let donut = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(SPACE_LG))
            .w(px(240.))
            .flex_none()
            .child(
                div().relative().size(px(DONUT)).child(donut(segments, theme.bg_active)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_size(px(TEXT_HEADING + 4.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(ud::metric_text(s.total.metric(metric), metric)),
                        )
                        .child(
                            div()
                                .text_size(px(TEXT_CAPS))
                                .text_color(theme.text_muted)
                                .child(self.usage.range.phrase()),
                        ),
                ),
            )
            .child(legend);

        kit::card(theme)
            .child(
                div()
                    .flex()
                    .items_center()
                    .px(px(CARD_PAD))
                    .pt(px(SPACE_XL))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(TEXT_HEADING))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Activity"),
                    )
                    .child(segmented),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(SPACE_2XL))
                    .p(px(CARD_PAD))
                    .child(chart)
                    .child(donut),
            )
            .into_any_element()
    }

    /// Account, API value bar and value, share, tokens, requests, change, limit.
    fn accounts_table(
        &self,
        s: &Summary,
        colors: &HashMap<String, Rgba>,
        theme: &Theme,
    ) -> AnyElement {
        let now = chrono::Utc::now().timestamp();
        let shares = ud::shares(&s.accounts, Metric::Value);
        let max = s.accounts.iter().map(|g| g.totals.value).fold(0., f64::max);
        let cell = |w: f32| div().w(px(w)).flex_none().text_right();
        let header = div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(32.))
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w(px(140.)).child("Account"))
            .child(cell(170.).child("API value"))
            .child(cell(56.).child("Share"))
            .child(cell(64.).child("Tokens"))
            .child(cell(64.).child("Requests"))
            .child(cell(64.).child("Change"))
            .child(cell(64.).child("Limit"));
        let mut table = div().flex().flex_col().child(header);
        for (group, share) in s.accounts.iter().zip(&shares) {
            let (name, line, account) = self.account_names(group);
            let name = if name.contains('@') && !self.usage.revealed.contains(&group.key) {
                ud::mask_email(&name)
            } else {
                name
            };
            let color = colors.get(&group.provider).copied().unwrap_or(theme.text_muted);
            let bar = if max > 0. { (group.totals.value / max) as f32 } else { 0. };
            let change = ud::change(group.totals.value, group.previous.value)
                .map_or_else(|| "–".to_string(), |c| format!("{c:+.0}%"));
            let limit = match account {
                Some(a) if a.is_exhausted(now) => "Used up".to_string(),
                _ => match s.hits_by_account.get(&group.key) {
                    Some(n) => format!("{n} hit{}", if *n == 1 { "" } else { "s" }),
                    None => "–".into(),
                },
            };
            table = table.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .py(px(SPACE_MD))
                    .text_size(px(TEXT_UI))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_SM))
                            .flex_1()
                            .min_w(px(140.))
                            .child(div().size(px(8.)).flex_none().rounded(px(2.)).bg(color))
                            .children(
                                bhippi_ui::logos::provider_logo(&group.provider).map(logo_tile),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(TEXT_META))
                                            .text_color(theme.text_muted)
                                            .child(line),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w(px(170.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_SM))
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(SPACE_XS))
                                    .rounded_full()
                                    .bg(theme.bg_active)
                                    .child(
                                        div().h_full().w(relative(bar)).rounded_full().bg(color),
                                    ),
                            )
                            .child(
                                div().w(px(70.)).text_right().child(ud::money(group.totals.value)),
                            ),
                    )
                    .child(cell(56.).child(format!("{:.0}%", share * 100.)))
                    .child(cell(64.).child(ud::short(group.totals.tokens as f64)))
                    .child(cell(64.).child(group.totals.requests.to_string()))
                    .child(cell(64.).text_color(theme.text_muted).child(change))
                    .child(cell(64.).text_color(theme.text_muted).child(limit)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .child(section_title("Accounts", "Every account and key, side by side".into(), theme))
            .child(table)
            .into_any_element()
    }
}

/// "Plan limits   1 account · …"
fn section_title(title: &'static str, line: String, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(SPACE_MD))
        .child(div().text_size(px(TEXT_HEADING)).font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(line))
}

/// A stat card: label, the number, a line under it and a sparkline.
fn stat_card(
    label: String,
    value: String,
    line: String,
    series: &[f64],
    color: Rgba,
    theme: &Theme,
) -> impl IntoElement {
    kit::card(theme)
        .flex_1()
        .min_w(px(180.))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .px(px(SMALL_CARD_PAD + 2.))
                .pt(px(SMALL_CARD_PAD + 2.))
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .truncate()
                        .child(label),
                )
                .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(value))
                .child(
                    div()
                        .text_size(px(TEXT_CAPS))
                        .text_color(theme.text_muted)
                        .truncate()
                        .child(line),
                ),
        )
        .child(div().pt(px(SPACE_SM)).child(sparkline(ud::sparkline(series), color)))
}

/// A number over a muted caption.
fn mini_stat(value: String, caption: String, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .child(div().text_size(px(TEXT_UI)).font_weight(FontWeight::SEMIBOLD).child(value))
        .child(div().text_size(px(TEXT_CAPS)).text_color(theme.text_muted).child(caption))
}

/// Made-up turns for the smoke run's `usage` screen (two agents).
fn demo_turns(now: i64) -> Vec<TurnMetrics> {
    (0..23)
        .map(|i: i64| {
            let claude = i % 3 != 0;
            TurnMetrics {
                chat_id: "demo".into(),
                start_seq: i * 10,
                end_seq: i * 10 + 9,
                started_at: now - i * 3_600_000,
                ended_at: now - i * 3_600_000 + 40_000 + i * 7_000,
                agent_id: if claude { "claude".into() } else { "codex".into() },
                model: claude.then(|| "claude-opus-5-5".into()),
                outcome: match i % 9 {
                    4 => TurnOutcome::Error,
                    7 => TurnOutcome::Interrupted,
                    _ => TurnOutcome::Ok,
                },
                failure: None,
                wall_ms: 40_000 + i * 7_000,
                first_output_ms: Some(900 + i * 60),
                tool_calls: 6 + (i % 5) as u32,
                tool_errors: u32::from(i % 4 == 0),
                retries: u32::from(i == 5),
                input_tokens: 20_000,
                output_tokens: 3_000,
                cache_tokens: 140_000,
                cost_usd: claude.then_some(0.21),
            }
        })
        .collect()
}

/// A provider's logo on its small tile.
pub(super) fn logo_tile(logo: &'static bhippi_ui::logos::Logo) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded(px(4.))
        .when_some(logo.tile, |d, tile| d.bg(tile))
        .child(gpui::img(logo.image.clone()).size(px(10.)))
        .into_any_element()
}

/// A line through the days' values (0–1), drawn once per frame on a canvas.
fn sparkline(values: Vec<f32>, color: Rgba) -> impl IntoElement {
    let color: Hsla = color.into();
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let step = w / (values.len() - 1) as f32;
            let mut path = PathBuilder::stroke(px(1.5));
            for (ix, v) in values.iter().enumerate() {
                let p = point(px(x0 + ix as f32 * step), px(y0 + h - 1. - v * (h - 3.)));
                if ix == 0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w_full()
    .h(px(SPARK_H))
}

/// A ring split into `segments` (share, colour), from the top, clockwise;
/// a plain `track` ring when there is nothing.
fn donut(segments: Vec<(f32, Rgba)>, track: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let r = w.min(h) / 2. - DONUT_RING / 2.;
            let (cx, cy) =
                (f32::from(bounds.origin.x) + w / 2., f32::from(bounds.origin.y) + h / 2.);
            let arc = |from: f32, to: f32, color: Hsla, window: &mut Window| {
                let steps = (((to - from) * 96.).ceil() as usize).max(2);
                let mut path = PathBuilder::stroke(px(DONUT_RING));
                for i in 0..=steps {
                    let t = from + (to - from) * i as f32 / steps as f32;
                    let a = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let p = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                    if i == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            arc(0., 1., track.into(), window);
            let mut at = 0.;
            for (share, color) in &segments {
                if *share > 0. {
                    arc(at, (at + share).min(1.), (*color).into(), window);
                    at += share;
                }
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use bhippi_ui::theme::contrast;

    use super::*;

    /// Chart series stay apart from each other and visible on the cards
    /// (3:1 for graphics) in both themes.
    #[test]
    fn series_colours_are_distinct_and_visible() {
        for theme in [Theme::dark(), Theme::light()] {
            let colors: Vec<Rgba> = (0..6).map(|ix| series_color(ix, &theme)).collect();
            for (i, a) in colors.iter().enumerate() {
                assert!(contrast(*a, theme.panel) >= 3., "series {i} on the card");
                for b in &colors[i + 1..] {
                    assert_ne!(a, b, "series {i} repeats a colour");
                }
            }
            assert_eq!(series_color(6, &theme), series_color(0, &theme));
        }
    }
}
