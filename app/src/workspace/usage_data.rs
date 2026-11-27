//! The Usage panel's numbers: the stored usage reports summed by day,
//! provider (agent), account and model over a range, with the range before
//! it for the change column, and the small helpers its cards use
//! (sparklines, shares, short numbers, masked e-mail addresses). Pure, so it
//! is tested without a window.

use std::collections::{HashMap, HashSet};

use bhippi_store::{LimitHit, UsageRow};

use bhippi_core::prices as usage_prices;

pub const DAY_MS: i64 = 86_400_000;

/// The range dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Range {
    Week,
    Month,
    Quarter,
}

impl Range {
    pub const ALL: [Self; 3] = [Self::Week, Self::Month, Self::Quarter];

    pub const fn days(self) -> usize {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Week => "Last 7 days",
            Self::Month => "Last 30 days",
            Self::Quarter => "Last 90 days",
        }
    }

    /// "last 30 days", inside a sentence.
    pub fn phrase(self) -> String {
        self.label().to_lowercase()
    }
}

/// API value | Tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Metric {
    Value,
    Tokens,
}

/// The donut's Provider | Account | Model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Breakdown {
    Provider,
    Account,
    Model,
}

impl Breakdown {
    pub const ALL: [Self; 3] = [Self::Provider, Self::Account, Self::Model];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Provider => "Provider",
            Self::Account => "Account",
            Self::Model => "Model",
        }
    }
}

/// Sums over some reports.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals {
    /// Estimated API value, US dollars.
    pub value: f64,
    /// Input, output and cache tokens.
    pub tokens: u64,
    pub cache: u64,
    /// Usage reports (one per finished turn).
    pub requests: usize,
}

impl Totals {
    fn add(&mut self, row: &UsageRow) {
        self.value += row_value(row);
        self.tokens += row.input_tokens + row.output_tokens + row.cache_tokens;
        self.cache += row.cache_tokens;
        self.requests += 1;
    }

    pub fn metric(&self, metric: Metric) -> f64 {
        match metric {
            Metric::Value => self.value,
            Metric::Tokens => self.tokens as f64,
        }
    }

    /// How much of the tokens were read from the cache (0–1).
    pub fn cache_share(&self) -> f64 {
        if self.tokens == 0 { 0. } else { self.cache as f64 / self.tokens as f64 }
    }
}

/// A report's estimated API value.
pub fn row_value(row: &UsageRow) -> f64 {
    let price = usage_prices::price_for(&row.agent_id, row.model.as_deref());
    usage_prices::estimate(price, row.input_tokens, row.output_tokens, row.cache_tokens)
}

/// The account a report counts for: the chat's account, or the agent's own
/// sign-in when the chat never picked one.
pub fn account_key(row: &UsageRow) -> String {
    row.account_id.clone().unwrap_or_else(|| format!("{}:default", row.agent_id))
}

/// The model a report counts for (`agent:` prefixed when the chat used the
/// agent's default).
pub fn model_key(row: &UsageRow) -> String {
    row.model.clone().unwrap_or_else(|| format!("{}:default", row.agent_id))
}

/// One provider, account or model over the range.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub key: String,
    /// Its agent (for an account or model; the key itself for a provider).
    pub provider: String,
    pub totals: Totals,
    /// One entry per day of the range, oldest first.
    pub daily: Vec<Totals>,
    /// The same length of time just before the range.
    pub previous: Totals,
}

/// Everything the panel shows for one range.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub days: usize,
    /// The range's first day (days since 1970-01-01, local time).
    pub first_day: i64,
    pub total: Totals,
    pub previous: Totals,
    pub daily: Vec<Totals>,
    /// Chats that reported usage.
    pub sessions: usize,
    pub providers: Vec<Group>,
    pub accounts: Vec<Group>,
    pub models: Vec<Group>,
    /// Accounts running out, per day.
    pub limit_hits: Vec<u32>,
    /// Accounts running out over the range, by account key.
    pub hits_by_account: HashMap<String, u32>,
}

impl Summary {
    pub fn groups(&self, breakdown: Breakdown) -> &[Group] {
        match breakdown {
            Breakdown::Provider => &self.providers,
            Breakdown::Account => &self.accounts,
            Breakdown::Model => &self.models,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.total.requests == 0 && self.previous.requests == 0
    }
}

/// The local day a time falls on (`offset_secs`: the local UTC offset).
pub fn day_of(ts_ms: i64, offset_secs: i64) -> i64 {
    (ts_ms + offset_secs * 1000).div_euclid(DAY_MS)
}

/// How far back the panel needs reports for `range` (the range and the one
/// before it), in Unix ms.
pub fn query_since(now_ms: i64, offset_secs: i64, range: Range) -> i64 {
    let first = day_of(now_ms, offset_secs) - 2 * range.days() as i64 + 1;
    first * DAY_MS - offset_secs * 1000
}

/// Sums `rows` (those `keep` accepts) over the `range` ending today.
pub fn summarize(
    rows: &[UsageRow],
    hits: &[LimitHit],
    now_ms: i64,
    offset_secs: i64,
    range: Range,
    keep: impl Fn(&UsageRow) -> bool,
) -> Summary {
    let days = range.days();
    let today = day_of(now_ms, offset_secs);
    let first_day = today - days as i64 + 1;
    let prev_first = first_day - days as i64;
    let mut total = Totals::default();
    let mut previous = Totals::default();
    let mut daily = vec![Totals::default(); days];
    let mut sessions = HashSet::new();
    let mut maps: [HashMap<String, Group>; 3] = Default::default();
    for row in rows.iter().filter(|r| keep(r)) {
        let day = day_of(row.ts, offset_secs);
        if day < prev_first || day > today {
            continue;
        }
        let current = day >= first_day;
        let keys = [row.agent_id.clone(), account_key(row), model_key(row)];
        for (map, key) in maps.iter_mut().zip(keys) {
            let group = map.entry(key.clone()).or_insert_with(|| Group {
                key,
                provider: row.agent_id.clone(),
                totals: Totals::default(),
                daily: vec![Totals::default(); days],
                previous: Totals::default(),
            });
            if current {
                group.totals.add(row);
                group.daily[(day - first_day) as usize].add(row);
            } else {
                group.previous.add(row);
            }
        }
        if current {
            total.add(row);
            daily[(day - first_day) as usize].add(row);
            sessions.insert(row.chat_id.as_str());
        } else {
            previous.add(row);
        }
    }
    let [providers, accounts, models] = maps.map(|map| {
        let mut groups: Vec<Group> = map
            .into_values()
            .filter(|g| g.totals.requests > 0 || g.previous.requests > 0)
            .collect();
        groups.sort_by(|a, b| {
            b.totals.value.total_cmp(&a.totals.value).then_with(|| a.key.cmp(&b.key))
        });
        groups
    });
    let mut limit_hits = vec![0u32; days];
    let mut hits_by_account = HashMap::new();
    for hit in hits {
        let day = day_of(hit.ts, offset_secs);
        if day < first_day || day > today {
            continue;
        }
        limit_hits[(day - first_day) as usize] += 1;
        let key = hit.account_id.clone().unwrap_or_else(|| format!("{}:default", hit.agent_id));
        *hits_by_account.entry(key).or_insert(0) += 1;
    }
    Summary {
        days,
        first_day,
        total,
        previous,
        daily,
        sessions: sessions.len(),
        providers,
        accounts,
        models,
        limit_hits,
        hits_by_account,
    }
}

/// The days' values scaled to 0–1 by the largest (all zero when nothing).
pub fn sparkline(values: &[f64]) -> Vec<f32> {
    let max = values.iter().copied().fold(0., f64::max);
    if max <= 0. {
        return vec![0.; values.len()];
    }
    values.iter().map(|v| (v / max).clamp(0., 1.) as f32).collect()
}

/// One metric per day.
pub fn series(daily: &[Totals], metric: Metric) -> Vec<f64> {
    daily.iter().map(|t| t.metric(metric)).collect()
}

/// Each group's share of the whole (0–1), in order.
pub fn shares(groups: &[Group], metric: Metric) -> Vec<f64> {
    let sum: f64 = groups.iter().map(|g| g.totals.metric(metric)).sum();
    groups.iter().map(|g| if sum > 0. { g.totals.metric(metric) / sum } else { 0. }).collect()
}

/// The change from the range before, in percent (`None`: nothing before).
pub fn change(now: f64, before: f64) -> Option<f64> {
    (before > 0.).then(|| (now - before) / before * 100.)
}

/// "$539.95", "$12.3k".
pub fn money(v: f64) -> String {
    if v >= 10_000. { format!("${:.1}k", v / 1_000.) } else { format!("${v:.2}") }
}

/// "950", "12.3k", "4.5M", "1.8B".
pub fn short(n: f64) -> String {
    let n = n.max(0.);
    if n >= 1e9 {
        format!("{:.1}B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.1}k", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

/// A metric's value as the panel writes it.
pub fn metric_text(v: f64, metric: Metric) -> String {
    match metric {
        Metric::Value => money(v),
        Metric::Tokens => short(v),
    }
}

/// "inna@wavecorp.com" → "in•••@wa•••"; anything else unchanged.
pub fn mask_email(text: &str) -> String {
    let Some((name, domain)) = text.split_once('@') else { return text.to_string() };
    let keep = |s: &str| s.chars().take(2).collect::<String>();
    format!("{}•••@{}•••", keep(name), keep(domain))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = DAY_MS;

    fn row(
        day: i64,
        chat: &str,
        agent: &str,
        account: Option<&str>,
        model: Option<&str>,
    ) -> UsageRow {
        UsageRow {
            ts: day * DAY + 3_600_000,
            chat_id: chat.into(),
            project_id: "p".into(),
            agent_id: agent.into(),
            model: model.map(Into::into),
            account_id: account.map(Into::into),
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            cache_tokens: 900_000,
            cost_usd: None,
        }
    }

    #[test]
    fn reports_sum_by_day_provider_account_and_model() {
        let today = 20_000;
        let now = today * DAY + 12 * 3_600_000;
        let rows = vec![
            row(today, "a", "claude", Some("acc-1"), Some("claude-opus-5-5")),
            row(today, "a", "claude", Some("acc-1"), Some("claude-opus-5-5")),
            row(today - 2, "b", "codex", None, None),
            row(today - 6, "c", "claude", Some("acc-2"), Some("claude-sonnet-4-6")),
            // Last week: only in "previous".
            row(today - 9, "d", "claude", Some("acc-1"), Some("claude-opus-5-5")),
            // Too old for either.
            row(today - 30, "e", "claude", Some("acc-1"), None),
        ];
        let s = summarize(&rows, &[], now, 0, Range::Week, |_| true);
        assert_eq!(s.days, 7);
        assert_eq!(s.first_day, today - 6);
        assert_eq!(s.total.requests, 4);
        assert_eq!(s.previous.requests, 1);
        assert_eq!(s.sessions, 3);
        assert_eq!(s.daily.len(), 7);
        assert_eq!(s.daily[6].requests, 2);
        assert_eq!(s.daily[4].requests, 1);
        assert_eq!(s.daily[0].requests, 1);
        assert_eq!(s.total.tokens, 4 * 2_000_000);
        assert!((s.total.cache_share() - 0.45).abs() < 1e-9);

        // Opus 5.5: 4 + 2 + 0.18 per report.
        let opus = 4. + 2. + 0.18;
        let claude = &s.providers[0];
        assert_eq!(claude.key, "claude");
        assert_eq!(claude.totals.requests, 3);
        assert_eq!(claude.previous.requests, 1);
        assert_eq!(s.providers[1].key, "codex");
        assert!((s.accounts[0].totals.value - 2. * opus).abs() < 1e-9);
        assert_eq!(s.accounts[0].key, "acc-1");
        assert!(s.accounts.iter().any(|g| g.key == "codex:default" && g.provider == "codex"));
        assert!(s.models.iter().any(|g| g.key == "claude-sonnet-4-6"));
        assert!(s.models.iter().any(|g| g.key == "codex:default"));
        // Groups by value, largest first.
        assert!(s.models.windows(2).all(|w| w[0].totals.value >= w[1].totals.value));
        let value: f64 = s.providers.iter().map(|g| g.totals.value).sum();
        assert!((value - s.total.value).abs() < 1e-9);

        // A filter (a provider tab, chips turned off).
        let codex = summarize(&rows, &[], now, 0, Range::Week, |r| r.agent_id == "codex");
        assert_eq!(codex.total.requests, 1);
        assert_eq!(codex.providers.len(), 1);
    }

    #[test]
    fn ranges_cover_their_days_and_the_ones_before() {
        let today = 20_000;
        let now = today * DAY + 1;
        let rows = vec![
            row(today - 29, "a", "claude", None, None),
            row(today - 45, "b", "claude", None, None),
        ];
        let week = summarize(&rows, &[], now, 0, Range::Week, |_| true);
        assert_eq!((week.total.requests, week.previous.requests), (0, 0));
        assert!(week.is_empty());
        let month = summarize(&rows, &[], now, 0, Range::Month, |_| true);
        assert_eq!((month.total.requests, month.previous.requests), (1, 1));
        assert_eq!(month.daily[0].requests, 1);
        let quarter = summarize(&rows, &[], now, 0, Range::Quarter, |_| true);
        assert_eq!(quarter.total.requests, 2);
        assert_eq!(quarter.daily.len(), 90);
        // The local offset moves a late-evening report to the next day.
        let late =
            UsageRow { ts: today * DAY - 1_800_000, ..row(today, "x", "claude", None, None) };
        assert_eq!(day_of(late.ts, 0), today - 1);
        assert_eq!(day_of(late.ts, 3_600), today);
        // The query starts at the first day of the range before.
        assert_eq!(query_since(now, 0, Range::Week), (today - 13) * DAY);
        assert_eq!(query_since(now, 3_600, Range::Week), (today - 13) * DAY - 3_600_000);
    }

    #[test]
    fn limit_hits_count_per_day_and_account() {
        let today = 100;
        let hits = vec![
            LimitHit { ts: today * DAY, agent_id: "claude".into(), account_id: Some("a".into()) },
            LimitHit { ts: today * DAY, agent_id: "claude".into(), account_id: None },
            LimitHit { ts: (today - 20) * DAY, agent_id: "claude".into(), account_id: None },
        ];
        let s = summarize(&[], &hits, today * DAY, 0, Range::Week, |_| true);
        assert_eq!(s.limit_hits[6], 2);
        assert_eq!(s.hits_by_account.get("a"), Some(&1));
        assert_eq!(s.hits_by_account.get("claude:default"), Some(&1));
    }

    #[test]
    fn sparklines_shares_and_changes() {
        assert_eq!(sparkline(&[0., 5., 10.]), vec![0., 0.5, 1.]);
        assert_eq!(sparkline(&[0., 0.]), vec![0., 0.]);
        assert!(sparkline(&[]).is_empty());
        let daily = vec![Totals { value: 2., tokens: 10, ..Totals::default() }; 2];
        assert_eq!(series(&daily, Metric::Value), vec![2., 2.]);
        assert_eq!(series(&daily, Metric::Tokens), vec![10., 10.]);
        let group = |value| Group {
            key: String::new(),
            provider: String::new(),
            totals: Totals { value, ..Totals::default() },
            daily: Vec::new(),
            previous: Totals::default(),
        };
        assert_eq!(shares(&[group(3.), group(1.)], Metric::Value), vec![0.75, 0.25]);
        assert_eq!(shares(&[group(0.)], Metric::Value), vec![0.]);
        assert_eq!(change(15., 10.), Some(50.));
        assert_eq!(change(1., 0.), None);
    }

    #[test]
    fn short_numbers_and_masked_addresses() {
        assert_eq!(money(539.951), "$539.95");
        assert_eq!(money(12_345.), "$12.3k");
        assert_eq!(short(950.), "950");
        assert_eq!(short(12_345.), "12.3k");
        assert_eq!(short(4_500_000.), "4.5M");
        assert_eq!(short(1_800_000_000.), "1.8B");
        assert_eq!(metric_text(2., Metric::Value), "$2.00");
        assert_eq!(mask_email("inna@wavecorp.com"), "in•••@wa•••");
        assert_eq!(mask_email("Work"), "Work");
        assert_eq!(Range::Month.phrase(), "last 30 days");
    }
}
