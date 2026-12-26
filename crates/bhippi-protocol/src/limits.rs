//! Plan usage limits: how much of each rolling window (5-hour, weekly, ...)
//! an account has used, as its CLI reports it.
//!
//! Adapters emit [`AgentEvent::UsageLimits`](crate::AgentEvent::UsageLimits);
//! the core keeps the latest reading per account ([`LimitsSnapshot`]); the
//! composer's ring and popover, the chat header and the Usage panel all read
//! that one snapshot, so they agree.

use serde::{Deserialize, Serialize};

/// One rolling limit window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitWindow {
    /// The CLI's own name for it: Claude's `five_hour`, `seven_day`,
    /// `seven_day_opus`, ...; Codex's `<limitId>:primary` / `:secondary`.
    pub kind: String,
    /// What the user reads: "5-hour limit", "Weekly · all models".
    pub label: String,
    /// Percent of the window used, 0–100 (it can go past 100).
    pub used_pct: f64,
    /// Unix seconds when the window resets, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
}

impl LimitWindow {
    /// The share used at `now` (Unix seconds): a window whose reset time
    /// has passed is empty again.
    pub fn used_at(&self, now: i64) -> f64 {
        match self.resets_at {
            Some(at) if at <= now => 0.0,
            _ => self.used_pct.max(0.0),
        }
    }

    /// The whole percent shown (rounded down, as the CLIs do, after
    /// trimming float noise: 0.29 × 100 is 28.999…, shown as 29).
    pub fn shown_pct(&self, now: i64) -> u8 {
        percent_floor(self.used_at(now))
    }

    /// The window has reset since it was read.
    pub fn has_reset(&self, now: i64) -> bool {
        self.resets_at.is_some_and(|at| at <= now)
    }
}

/// A percentage rounded down to a whole number, capped at 100.
pub fn percent_floor(pct: f64) -> u8 {
    if !pct.is_finite() || pct <= 0.0 {
        return 0;
    }
    ((pct * 100.0).round() / 100.0).floor().min(100.0) as u8
}

/// The latest limits reading of one account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitsSnapshot {
    pub agent_id: String,
    /// The plan or subscription, as shown ("Team", "Max", "Plus").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    pub windows: Vec<LimitWindow>,
    /// Unix milliseconds of the reading.
    pub updated_at_ms: i64,
}

impl LimitsSnapshot {
    /// The window closest to its limit at `now`.
    pub fn most_used(&self, now: i64) -> Option<&LimitWindow> {
        self.windows.iter().max_by(|a, b| a.used_at(now).total_cmp(&b.used_at(now)))
    }
}

/// How full a meter is, for its colour: blue, amber, red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitLevel {
    /// Under 60 %.
    Normal,
    /// 60–90 %.
    Warning,
    /// Over 90 %.
    Critical,
}

impl LimitLevel {
    pub fn of(pct: f64) -> Self {
        if pct > 90.0 {
            Self::Critical
        } else if pct >= 60.0 {
            Self::Warning
        } else {
            Self::Normal
        }
    }
}

/// What the composer's ring shows: the most-used limit window, else the
/// context window.
#[derive(Debug, Clone, PartialEq)]
pub enum RingValue {
    /// A limit window's label and percent used.
    Limit { label: String, pct: f64 },
    /// Percent of the context window used.
    Context(f64),
    /// Nothing known yet.
    Empty,
}

impl RingValue {
    pub fn pick(limits: Option<&LimitsSnapshot>, context_pct: Option<f64>, now: i64) -> Self {
        if let Some(window) = limits.and_then(|l| l.most_used(now)) {
            return Self::Limit { label: window.label.clone(), pct: window.used_at(now) };
        }
        match context_pct {
            Some(pct) => Self::Context(pct),
            None => Self::Empty,
        }
    }

    pub fn pct(&self) -> Option<f64> {
        match self {
            Self::Limit { pct, .. } | Self::Context(pct) => Some(*pct),
            Self::Empty => None,
        }
    }
}

/// Whether an agent's CLI reports plan limits at all (Claude Code's
/// `rate_limit_event`, Codex's `account/rateLimits`). ACP agents do not:
/// the protocol has no such message.
pub fn reports_usage_limits(agent_id: &str) -> bool {
    matches!(agent_id, "claude" | "codex")
}

/// Where a conversation is compacted when nothing is known about its model's
/// context window. It was the size for every model from 2026-12-21, to save
/// tokens; on models with room for a million a busy chat then compacted
/// every few minutes, so the size follows the model since 2026-12-26 (owner:
/// "it should be dynamic"; [`compact_at`], `docs/token-audit.md`).
pub const AUTO_COMPACT_TOKENS: u64 = 120_000;

/// The size Claude Code is told: more than any model holds or as much, so
/// it compacts near each model's own maximum ("or your model's maximum
/// context window if that is smaller", in its settings).
pub const CLAUDE_COMPACT_WINDOW: u64 = 1_000_000;

/// How full a chat gets before Bhippi compacts it, for agents that do not
/// do it themselves: 80 % of the window (`reported` by the agent, else the
/// model's published one).
pub fn compact_at(agent_id: &str, model: Option<&str>, reported: Option<u64>) -> u64 {
    reported
        .filter(|limit| *limit > 0)
        .or_else(|| known_context_window(agent_id, model))
        .map_or(AUTO_COMPACT_TOKENS, |window| window / 5 * 4)
}

/// A model's context window when its CLI does not report one, from the
/// agent and model names (the providers' published sizes). Lets the usage
/// ring show context use for every provider, not only those that report
/// plan limits. `None` when nothing is known.
pub fn known_context_window(agent_id: &str, model: Option<&str>) -> Option<u64> {
    let model = model.unwrap_or_default().to_ascii_lowercase();
    let has = |s: &str| model.contains(s);
    let tokens = if has("gemini") || matches!(agent_id, "gemini" | "antigravity") {
        1_048_576
    } else if has("claude") || has("opus") || has("sonnet") || has("haiku") || agent_id == "claude"
    {
        200_000
    } else if has("gpt-5") || has("codex") || agent_id == "codex" {
        400_000
    } else if has("grok") || has("kimi") || matches!(agent_id, "grok" | "kimi") {
        256_000
    } else {
        return None;
    };
    Some(tokens)
}

/// The key a snapshot is kept under: the account's id, or
/// `<agent>:default` for the CLI's own sign-in (the Usage panel's key).
pub fn limits_key(agent_id: &str, account_id: Option<&str>) -> String {
    account_id.map_or_else(|| format!("{agent_id}:default"), str::to_owned)
}

/// Where a chat's limits reading may come from, the keys to look under:
/// the account's own, and for the CLI's own sign-in (`own_sign_in`, or no
/// account at all) also `<agent>:default`, where its readings went before
/// the agent had accounts. Never another account's key: a chat on an account
/// without a reading shows "no reading yet", not somebody else's numbers.
pub fn limits_keys(agent_id: &str, account: Option<(&str, bool)>) -> Vec<String> {
    match account {
        None => vec![limits_key(agent_id, None)],
        Some((id, true)) => vec![id.to_owned(), limits_key(agent_id, None)],
        Some((id, false)) => vec![id.to_owned()],
    }
}

/// Claude Code's label for a `rateLimitType`.
pub fn claude_window_label(kind: &str) -> String {
    match kind {
        "five_hour" => "5-hour limit".into(),
        "seven_day" => "Weekly · all models".into(),
        "seven_day_opus" => "Weekly · Opus".into(),
        "seven_day_sonnet" => "Weekly · Sonnet".into(),
        // The CLI calls it the "Fable limit" (a per-model weekly bucket).
        "seven_day_overage_included" => "Weekly · Fable".into(),
        "overage" => "Usage credits".into(),
        other => other.replace('_', " "),
    }
}

/// A window's label from its length: "5-hour limit", "Weekly limit".
pub fn window_label_for_minutes(minutes: Option<i64>) -> String {
    const DAY: i64 = 24 * 60;
    match minutes {
        Some(m) if m <= 0 => "Limit".into(),
        Some(m) if m < 60 => format!("{m}-minute limit"),
        Some(m) if m < DAY && m % 60 == 0 => format!("{}-hour limit", m / 60),
        Some(m) if m < DAY => format!("{:.1}-hour limit", m as f64 / 60.0),
        Some(DAY) => "Daily limit".into(),
        Some(m) if m == 7 * DAY => "Weekly limit".into(),
        Some(m) if (28 * DAY..=31 * DAY).contains(&m) => "Monthly limit".into(),
        Some(m) => format!("{}-day limit", (m + DAY / 2) / DAY),
        None => "Limit".into(),
    }
}

/// A plan name as shown: Claude's "Claude Team" → "Team", Codex's
/// `prolite` → "Pro Lite". `None` for empty or unknown values.
pub fn plan_display(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let raw = raw.strip_prefix("Claude ").unwrap_or(raw);
    let lower = raw.to_ascii_lowercase();
    let known = match lower.as_str() {
        "" | "unknown" | "none" | "null" => return None,
        "prolite" => "Pro Lite",
        "promax" => "Pro Max",
        "self_serve_business_prolite" => "Business Pro Lite",
        "self_serve_business_usage_based" => "Business",
        "ent26" | "enterprise_cbp_automation" | "enterprise_cbp_usage_based" => "Enterprise",
        "edu_plus" => "Edu Plus",
        "edu_pro" => "Edu Pro",
        "sci_plus" => "Sci Plus",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.into());
    }
    // Title-case the words: "max" → "Max", "team" → "Team".
    let words: Vec<String> = raw
        .split(['_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) if w.chars().all(|c| c.is_ascii_lowercase()) => {
                    first.to_ascii_uppercase().to_string() + chars.as_str()
                }
                _ => w.to_owned(),
            }
        })
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_context_windows_cover_every_built_in_agent() {
        assert_eq!(known_context_window("antigravity", None), Some(1_048_576));
        assert_eq!(known_context_window("opencode", Some("gemini-3-pro")), Some(1_048_576));
        assert_eq!(known_context_window("claude", Some("opus")), Some(200_000));
        assert_eq!(known_context_window("codex", None), Some(400_000));
        assert_eq!(known_context_window("grok", None), Some(256_000));
        assert_eq!(known_context_window("kimi", None), Some(256_000));
        assert_eq!(known_context_window("custom", Some("mystery")), None);
    }

    fn window(kind: &str, pct: f64, resets_at: Option<i64>) -> LimitWindow {
        LimitWindow { kind: kind.into(), label: kind.into(), used_pct: pct, resets_at }
    }

    #[test]
    fn a_chats_limits_come_from_its_own_account_only() {
        // An agent without accounts: the CLI's own sign-in.
        assert_eq!(limits_keys("claude", None), ["claude:default"]);
        // The own sign-in as an account: its id, and its older readings.
        assert_eq!(limits_keys("claude", Some(("acc-own", true))), ["acc-own", "claude:default"]);
        // A separate sign-in: its own reading or none, never the default's.
        assert_eq!(limits_keys("claude", Some(("acc-work", false))), ["acc-work"]);
        assert_eq!(limits_keys("codex", Some(("acc-2", false))), ["acc-2"]);
    }

    #[test]
    fn colour_thresholds() {
        assert_eq!(LimitLevel::of(0.0), LimitLevel::Normal);
        assert_eq!(LimitLevel::of(59.9), LimitLevel::Normal);
        assert_eq!(LimitLevel::of(60.0), LimitLevel::Warning);
        assert_eq!(LimitLevel::of(79.0), LimitLevel::Warning);
        assert_eq!(LimitLevel::of(90.0), LimitLevel::Warning);
        assert_eq!(LimitLevel::of(90.5), LimitLevel::Critical);
        assert_eq!(LimitLevel::of(130.0), LimitLevel::Critical);
    }

    #[test]
    fn ring_shows_the_most_used_window_else_context() {
        let snap = LimitsSnapshot {
            agent_id: "claude".into(),
            plan: None,
            windows: vec![
                window("five_hour", 4.0, Some(400)),
                window("seven_day", 79.0, Some(300)),
            ],
            updated_at_ms: 0,
        };
        assert_eq!(
            RingValue::pick(Some(&snap), Some(51.0), 100),
            RingValue::Limit { label: "seven_day".into(), pct: 79.0 }
        );
        // After the weekly window reset, the 5-hour one is the fuller.
        assert_eq!(
            RingValue::pick(Some(&snap), Some(51.0), 350),
            RingValue::Limit { label: "five_hour".into(), pct: 4.0 }
        );
        let empty = LimitsSnapshot { windows: Vec::new(), ..snap };
        assert_eq!(RingValue::pick(Some(&empty), Some(51.0), 100), RingValue::Context(51.0));
        assert_eq!(RingValue::pick(None, None, 100), RingValue::Empty);
        assert_eq!(RingValue::Empty.pct(), None);
    }

    #[test]
    fn shown_percent_rounds_down_without_float_noise() {
        assert_eq!(window("w", 0.29 * 100.0, None).shown_pct(0), 29);
        assert_eq!(window("w", 79.9, None).shown_pct(0), 79);
        assert_eq!(window("w", 250.0, None).shown_pct(0), 100);
        assert_eq!(window("w", f64::NAN, None).shown_pct(0), 0);
        let reset = window("w", 80.0, Some(10));
        assert_eq!(reset.shown_pct(10), 0);
        assert!(reset.has_reset(10) && !reset.has_reset(9));
    }

    #[test]
    fn window_labels() {
        assert_eq!(window_label_for_minutes(Some(300)), "5-hour limit");
        assert_eq!(window_label_for_minutes(Some(10_080)), "Weekly limit");
        assert_eq!(window_label_for_minutes(Some(1_440)), "Daily limit");
        assert_eq!(window_label_for_minutes(Some(43_200)), "Monthly limit");
        assert_eq!(window_label_for_minutes(Some(30)), "30-minute limit");
        assert_eq!(window_label_for_minutes(Some(90)), "1.5-hour limit");
        assert_eq!(window_label_for_minutes(Some(4_320)), "3-day limit");
        assert_eq!(window_label_for_minutes(None), "Limit");
        assert_eq!(claude_window_label("five_hour"), "5-hour limit");
        assert_eq!(claude_window_label("seven_day"), "Weekly · all models");
        assert_eq!(claude_window_label("seven_day_opus"), "Weekly · Opus");
        assert_eq!(claude_window_label("something_new"), "something new");
    }

    #[test]
    fn plan_names() {
        assert_eq!(plan_display("Claude Team").as_deref(), Some("Team"));
        assert_eq!(plan_display("max").as_deref(), Some("Max"));
        assert_eq!(plan_display("Claude Max").as_deref(), Some("Max"));
        assert_eq!(plan_display("plus").as_deref(), Some("Plus"));
        assert_eq!(plan_display("prolite").as_deref(), Some("Pro Lite"));
        assert_eq!(plan_display("self_serve_business_usage_based").as_deref(), Some("Business"));
        assert_eq!(plan_display("enterprise").as_deref(), Some("Enterprise"));
        assert_eq!(plan_display("unknown"), None);
        assert_eq!(plan_display(""), None);
    }

    #[test]
    fn keys_and_support() {
        assert_eq!(limits_key("claude", None), "claude:default");
        assert_eq!(limits_key("claude", Some("acc-1")), "acc-1");
        assert!(reports_usage_limits("claude") && reports_usage_limits("codex"));
        assert!(!reports_usage_limits("gemini") && !reports_usage_limits("opencode"));
    }

    #[test]
    fn snapshot_round_trips_through_json() {
        let snap = LimitsSnapshot {
            agent_id: "codex".into(),
            plan: Some("Plus".into()),
            windows: vec![window("codex:primary", 12.0, Some(1))],
            updated_at_ms: 5,
        };
        let text = serde_json::to_string(&snap).unwrap();
        assert_eq!(serde_json::from_str::<LimitsSnapshot>(&text).unwrap(), snap);
    }
}
