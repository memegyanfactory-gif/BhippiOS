//! Harness robustness (docs/harness-plan.md H1): deterministic code that
//! keeps a turn going without the model's help.
//!
//! - **Retry** (H1.1): a turn that failed with an error that may pass (server
//!   overloaded, 5xx, network; see [`is_transient`]) is sent again after a
//!   backoff ([`backoff`]), up to [`RETRY_MAX_SETTING`] times. Each retry is a
//!   quiet [`HarnessNotice::Retrying`] line; the error itself is shown only
//!   when the retries are used up.
//! - **Fallback** (H1.2): when every account of the chat's agent is used up,
//!   the turn continues on the first other agent that can run it, with a
//!   summary of the conversation. By default every other agent that is on
//!   is tried (owner, 2026-12-22: a chat must never just stop at a limit);
//!   [`FALLBACK_SETTING`] can name a list instead, or `off`. When it is off,
//!   the first time it would have helped one notice says it exists.
//! - **Watchdog** (H1.3): no event for [`WATCHDOG_SETTING`] seconds while no
//!   known long tool runs → the session is probed (is its process still
//!   there?), then the chat shows [`HarnessNotice::Stalled`] with Stop and
//!   Resend. [`TURN_LIMIT_SETTING`] stops a turn that runs too long.
//! - **Loops** (H1.4): the same tool call with the same arguments, or the
//!   same error, [`LOOP_REPEATS`] times in a turn → one notice, and the next
//!   message to the agent opens with [`NUDGE`]. Looking again after a change
//!   is not a loop (media tools plan M12): see [`LoopGuard`].
//!
//! The actor in `lib.rs` owns one [`TurnGuard`] and calls into it.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::time::Duration;

use bhippi_protocol::{AgentEvent, HarnessNotice, ToolKind};
use bhippi_store::Store;
use tokio::time::Instant;

/// How many times a failed turn is sent again ("0" turns retries off). Default 3.
pub const RETRY_MAX_SETTING: &str = "harness.retry_max";
/// Seconds without any event before a turn counts as silent ("0": never). Default 600.
pub const WATCHDOG_SETTING: &str = "harness.watchdog_secs";
/// The longest a turn may run, in seconds ("0" or unset: no limit).
pub const TURN_LIMIT_SETTING: &str = "harness.turn_limit_secs";
/// Agents to continue on when every account of a chat's agent is used up,
/// in order, comma separated; each `agent` or `agent:model`. Unset or
/// [`FALLBACK_AUTO`]: every other agent that is on. Empty or [`FALLBACK_OFF`]:
/// off.
pub const FALLBACK_SETTING: &str = "harness.fallback_agents";
/// Set once the "a fallback exists" notice was shown.
pub const FALLBACK_ASKED_SETTING: &str = "harness.fallback_asked";

pub const DEFAULT_RETRY_MAX: u32 = 3;
pub const DEFAULT_WATCHDOG_SECS: u64 = 600;
/// The first retry's wait; each later one waits four times longer.
pub const DEFAULT_RETRY_BASE: Duration = Duration::from_secs(2);
/// No retry waits longer than this.
const RETRY_CAP: Duration = Duration::from_secs(60);
/// Repeats of one call or one error that count as a loop.
pub const LOOP_REPEATS: u32 = 3;
/// What the agent's next message opens with after a loop.
pub const NUDGE: &str = "[Bhippi: you repeated the same step several times with the same result. \
Stop repeating it: check your assumptions and try a different approach, or say what blocks you.]";

/// The limits a turn runs under, read from the settings when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub retry_max: u32,
    pub watchdog: Option<Duration>,
    pub turn_limit: Option<Duration>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            retry_max: DEFAULT_RETRY_MAX,
            watchdog: Some(Duration::from_secs(DEFAULT_WATCHDOG_SECS)),
            turn_limit: None,
        }
    }
}

/// The limits the settings ask for (defaults for anything unset or unreadable).
pub fn limits(store: &Store) -> Limits {
    let number = |key: &str| {
        store.get_setting(key).ok().flatten().and_then(|v| v.trim().parse::<u64>().ok())
    };
    let secs = |v: u64| (v > 0).then(|| Duration::from_secs(v));
    Limits {
        retry_max: number(RETRY_MAX_SETTING)
            .map_or(DEFAULT_RETRY_MAX, |v| u32::try_from(v).unwrap_or(u32::MAX)),
        watchdog: secs(number(WATCHDOG_SETTING).unwrap_or(DEFAULT_WATCHDOG_SECS)),
        turn_limit: number(TURN_LIMIT_SETTING).and_then(secs),
    }
}

/// One entry of the fallback list: an agent and, optionally, its model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    pub agent_id: String,
    pub model: Option<String>,
}

/// Parses [`FALLBACK_SETTING`]: `"codex, gemini:gemini-2.5-pro"`.
pub fn parse_fallbacks(raw: &str) -> Vec<Fallback> {
    raw.split([',', '\n'])
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|entry| match entry.split_once(':') {
            Some((agent, model)) => Fallback {
                agent_id: agent.trim().to_owned(),
                model: Some(model.trim().to_owned()).filter(|m| !m.is_empty()),
            },
            None => Fallback { agent_id: entry.to_owned(), model: None },
        })
        .filter(|f| !f.agent_id.is_empty())
        .collect()
}

/// [`FALLBACK_SETTING`] value: try every other agent that is on.
pub const FALLBACK_AUTO: &str = "auto";
/// [`FALLBACK_SETTING`] value: never move a chat to another agent.
pub const FALLBACK_OFF: &str = "off";

/// The agents preferred first when the fallback is automatic.
const AUTO_ORDER: &[&str] = &["claude", "codex", "gemini"];

/// The fallback list for a chat on `current`: what [`FALLBACK_SETTING`]
/// names, or, when it is unset or `auto`, every agent of `agents` that is not
/// `current` and not in `off` (Claude, Codex and Gemini first). Empty: off.
pub fn fallbacks(store: &Store, current: &str, agents: &[String], off: &[String]) -> Vec<Fallback> {
    let raw = store.get_setting(FALLBACK_SETTING).ok().flatten();
    resolve_fallbacks(raw.as_deref(), current, agents, off)
}

/// [`fallbacks`] without the store.
pub fn resolve_fallbacks(
    raw: Option<&str>,
    current: &str,
    agents: &[String],
    off: &[String],
) -> Vec<Fallback> {
    let usable = |id: &str| id != current && !off.iter().any(|o| o == id);
    match raw.map(str::trim) {
        Some(v) if v.is_empty() || v.eq_ignore_ascii_case(FALLBACK_OFF) => Vec::new(),
        Some(v) if !v.eq_ignore_ascii_case(FALLBACK_AUTO) => {
            parse_fallbacks(v).into_iter().filter(|f| f.agent_id != current).collect()
        }
        _ => {
            let mut ids: Vec<&String> = agents.iter().filter(|a| usable(a)).collect();
            ids.sort_by_key(|id| {
                (AUTO_ORDER.iter().position(|p| p == id).unwrap_or(AUTO_ORDER.len()), id.as_str())
            });
            ids.dedup();
            ids.into_iter().map(|id| Fallback { agent_id: id.clone(), model: None }).collect()
        }
    }
}

/// Whether an error a turn ended with may pass by itself if the turn is
/// sent again: the server was overloaded or failed, or the network broke.
/// Adapters that know their CLI's error codes add
/// "(temporary server error)" to such errors; the other words cover
/// agents whose errors are plain text. Limits and sign-in errors never are.
pub fn is_transient(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    let never =
        ["rate limit", "usage limit", "quota", "not logged in", "log in", "login", "unauthorized"];
    if never.iter().any(|w| m.contains(w)) {
        return false;
    }
    [
        "(temporary server error)",
        "overloaded",
        "internal server error",
        "bad gateway",
        "service unavailable",
        "gateway timeout",
        "api error: 5",
        "econnreset",
        "etimedout",
        "econnrefused",
        "socket hang up",
        "network error",
        "connection error",
        "connection reset",
        "fetch failed",
        "stream disconnected",
    ]
    .iter()
    .any(|w| m.contains(w))
}

/// The wait before retry number `attempt` (from 1): `base`, then four times
/// longer each time, at most a minute.
pub fn backoff(base: Duration, attempt: u32) -> Duration {
    let factor = 4u32.saturating_pow(attempt.saturating_sub(1));
    base.saturating_mul(factor).min(RETRY_CAP)
}

/// The first line of an error, short enough for a status line.
pub fn short_reason(message: &str) -> String {
    let line = message.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let line = line.replace(" (temporary server error)", "");
    if line.chars().count() > 80 {
        format!("{}…", line.chars().take(79).collect::<String>())
    } else {
        line
    }
}

/// Same results further apart than this many calls are not a loop.
const NEAR: u32 = 8;

/// One call (its title and arguments) in this turn.
#[derive(Debug, Default)]
struct Repeats {
    /// Times it ran since anything that may change what it finds.
    idle: u32,
    /// Times in a row it gave `result`; when it last did, in calls.
    same: u32,
    result: Option<u64>,
    at: u32,
}

/// Counts repeated calls and errors within one turn. A call repeats itself
/// when nothing that may change its answer ran in between, or when it keeps
/// giving the same answer. "Make a picture, look, correct it, look again" is
/// the same call each time but no loop: something changed, or the picture is
/// another one (a result names each picture by its contents).
#[derive(Debug, Default)]
pub struct LoopGuard {
    calls: HashMap<String, Repeats>,
    errors: HashMap<String, u32>,
    /// Every call seen, with its key in `calls`.
    seen_tools: HashMap<String, String>,
    /// A loop was reported this turn (one notice per turn).
    told: bool,
}

impl LoopGuard {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Follows one event; returns a loop notice the first time a call or an
    /// error reaches [`LOOP_REPEATS`].
    pub fn observe(&mut self, event: &AgentEvent) -> Option<HarnessNotice> {
        let (count, detail) = match event {
            AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
                if self.seen_tools.contains_key(tool_call_id) {
                    return None;
                }
                let key = format!("{title}\n{}", input.as_deref().unwrap_or(""));
                self.seen_tools.insert(tool_call_id.clone(), key.clone());
                if !matches!(kind, ToolKind::Read | ToolKind::Search | ToolKind::Web) {
                    self.calls.iter_mut().filter(|(k, _)| **k != key).for_each(|(_, r)| r.idle = 0);
                }
                let r = self.calls.entry(key).or_default();
                r.idle += 1;
                (r.idle, format!("the same call: {}", short_reason(title)))
            }
            AgentEvent::ToolEnd { ok: true, output: Some(output), tool_call_id }
                if !output.trim().is_empty() =>
            {
                let now = self.seen_tools.len() as u32;
                let key = self.seen_tools.get(tool_call_id)?;
                let r = self.calls.get_mut(key)?;
                let result = {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    output.trim().hash(&mut h);
                    h.finish()
                };
                match r.result.replace(result) {
                    Some(before) if before == result && now - r.at <= NEAR => r.same += 1,
                    // Another answer: something did change.
                    Some(before) if before != result => (r.same, r.idle) = (1, 1),
                    _ => r.same = 1,
                }
                r.at = now;
                let title = key.lines().next().unwrap_or_default();
                (r.same, format!("the same call: {}", short_reason(title)))
            }
            AgentEvent::ToolEnd { ok: false, output: Some(output), .. }
                if !output.trim().is_empty() =>
            {
                let n = self.errors.entry(output.trim().to_owned()).or_insert(0);
                *n += 1;
                (*n, format!("the same error: {}", short_reason(output)))
            }
            // A temporary error repeats because of the server, not the agent.
            AgentEvent::Error { message, fatal: false }
                if !message.trim().is_empty() && !is_transient(message) =>
            {
                let n = self.errors.entry(message.trim().to_owned()).or_insert(0);
                *n += 1;
                (*n, format!("the same error: {}", short_reason(message)))
            }
            _ => return None,
        };
        if count < LOOP_REPEATS || self.told {
            return None;
        }
        self.told = true;
        Some(HarnessNotice::Loop { detail, count })
    }
}

/// What a timer of the guard is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alarm {
    /// Send the failed turn again.
    Retry,
    /// Nothing came for the watchdog's time.
    Silent,
    /// The turn ran past its limit.
    TimeLimit,
}

/// One chat's robustness state; the turn-scoped parts reset with each turn.
#[derive(Debug, Default)]
pub struct TurnGuard {
    pub limits: Limits,
    /// Retries done for the current turn.
    pub attempt: u32,
    /// When the failed turn goes out again.
    pub retry_at: Option<Instant>,
    /// The non-fatal error the agent just sent, held until it is known
    /// whether the turn is retried (then it is not shown).
    pub held_error: Option<String>,
    /// The agent sent a fatal error this turn (its process died).
    pub fatal: bool,
    /// The turn's sign-in ran out and no other account takes it over.
    pub sign_in: bool,
    /// The user stopped the turn (or its time limit did): it is not sent
    /// again, whatever it ends with.
    pub stopped: bool,
    /// Agents this turn already fell back from.
    pub fell_from: Vec<String>,
    pub loops: LoopGuard,
    /// Opens the next message to the agent (after a loop).
    pub nudge: Option<String>,
    started: Option<Instant>,
    last_event: Option<Instant>,
    /// Open tool calls and whether each is a known long one.
    open_tools: HashMap<String, bool>,
    open_tasks: HashSet<String>,
    /// The current silence was reported.
    said_silent: bool,
    said_limit: bool,
}

impl TurnGuard {
    /// A new turn (not a retry of the current one) starts.
    pub fn new_turn(&mut self, limits: Limits) {
        let nudge = self.nudge.take();
        *self = Self { limits, nudge, ..Self::default() };
    }

    /// The message went to the agent: the clocks start.
    pub fn sent(&mut self) {
        let now = Instant::now();
        self.started.get_or_insert(now);
        self.last_event = Some(now);
        self.said_silent = false;
        self.open_tools.clear();
    }

    /// The turn ended (or went to wait): no timers but a pending retry.
    pub fn ended(&mut self) {
        self.started = None;
        self.last_event = None;
        self.open_tools.clear();
        self.open_tasks.clear();
    }

    /// Something came from the agent.
    pub fn touch(&mut self, event: &AgentEvent) {
        if self.last_event.is_some() {
            self.last_event = Some(Instant::now());
            self.said_silent = false;
        }
        match event {
            AgentEvent::ToolStart { tool_call_id, kind, .. } => {
                let long = matches!(kind, ToolKind::Bash | ToolKind::Mcp | ToolKind::Other);
                self.open_tools.insert(tool_call_id.clone(), long);
            }
            AgentEvent::ToolEnd { tool_call_id, .. } => {
                self.open_tools.remove(tool_call_id);
            }
            AgentEvent::TaskStarted { task_id, .. } => {
                self.open_tasks.insert(task_id.clone());
            }
            AgentEvent::TaskEnded { task_id, .. } => {
                self.open_tasks.remove(task_id);
            }
            _ => {}
        }
    }

    /// A known long tool (a command, an MCP tool, a subagent) is running.
    fn in_long_tool(&self) -> bool {
        self.open_tools.values().any(|long| *long) || !self.open_tasks.is_empty()
    }

    /// The next timer: when and what for.
    pub fn next_alarm(&self) -> Option<(Instant, Alarm)> {
        let mut next: Option<(Instant, Alarm)> = self.retry_at.map(|at| (at, Alarm::Retry));
        let mut consider = |at: Instant, alarm: Alarm| {
            if next.is_none_or(|(n, _)| at < n) {
                next = Some((at, alarm));
            }
        };
        if let (Some(last), Some(idle)) = (self.last_event, self.limits.watchdog)
            && !self.said_silent
            && !self.in_long_tool()
        {
            consider(last + idle, Alarm::Silent);
        }
        if let (Some(started), Some(limit)) = (self.started, self.limits.turn_limit)
            && !self.said_limit
        {
            consider(started + limit, Alarm::TimeLimit);
        }
        next
    }

    pub fn said_silent(&mut self) {
        self.said_silent = true;
    }

    pub fn said_limit(&mut self) {
        self.said_limit = true;
    }

    /// How long the turn has been silent.
    pub fn silent_for(&self) -> Duration {
        self.last_event.map_or(Duration::ZERO, |l| l.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_errors_are_told_from_limits_and_sign_in() {
        assert!(is_transient("Claude: API Error: 529 Overloaded (temporary server error)"));
        assert!(is_transient("stream disconnected before completion"));
        assert!(is_transient("request failed: ECONNRESET"));
        assert!(is_transient("503 Service Unavailable"));
        assert!(!is_transient("Claude: You've hit your limit · resets 5am"));
        assert!(!is_transient("Not logged in · Please run /login"));
        assert!(!is_transient("reached its turn limit"));
        assert!(!is_transient("the file was not found"));
    }

    #[test]
    fn backoff_grows_four_times_and_is_capped() {
        let base = Duration::from_secs(2);
        assert_eq!(backoff(base, 1), Duration::from_secs(2));
        assert_eq!(backoff(base, 2), Duration::from_secs(8));
        assert_eq!(backoff(base, 3), Duration::from_secs(32));
        assert_eq!(backoff(base, 4), Duration::from_secs(60));
        assert_eq!(backoff(base, 40), Duration::from_secs(60));
    }

    #[test]
    fn fallback_list_parses_agents_and_models() {
        assert_eq!(
            parse_fallbacks(" codex , gemini:gemini-2.5-pro,, :x,claude: "),
            vec![
                Fallback { agent_id: "codex".into(), model: None },
                Fallback { agent_id: "gemini".into(), model: Some("gemini-2.5-pro".into()) },
                Fallback { agent_id: "claude".into(), model: None },
            ]
        );
        assert!(parse_fallbacks("").is_empty());
    }

    #[test]
    fn fallback_is_automatic_unless_turned_off() {
        let agents: Vec<String> =
            ["opencode", "gemini", "claude", "codex"].iter().map(|s| s.to_string()).collect();
        let ids = |raw: Option<&str>, off: &[&str]| {
            let off: Vec<String> = off.iter().map(|s| s.to_string()).collect();
            resolve_fallbacks(raw, "claude", &agents, &off)
                .into_iter()
                .map(|f| f.agent_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(None, &[]), ["codex", "gemini", "opencode"]);
        assert_eq!(ids(Some("auto"), &["gemini"]), ["codex", "opencode"]);
        assert!(ids(Some(""), &[]).is_empty());
        assert!(ids(Some("off"), &[]).is_empty());
        assert_eq!(ids(Some("gemini, claude"), &[]), ["gemini"]);
    }

    #[test]
    fn limits_come_from_settings_with_defaults() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(limits(&store), Limits::default());
        store.set_setting(RETRY_MAX_SETTING, "0").unwrap();
        store.set_setting(WATCHDOG_SETTING, "0").unwrap();
        store.set_setting(TURN_LIMIT_SETTING, "90").unwrap();
        assert_eq!(
            limits(&store),
            Limits { retry_max: 0, watchdog: None, turn_limit: Some(Duration::from_secs(90)) }
        );
    }

    fn start(id: &str, title: &str, input: &str) -> AgentEvent {
        AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Read,
            title: title.into(),
            input: Some(input.into()),
        }
    }

    #[test]
    fn the_third_same_call_or_error_is_a_loop_told_once() {
        let mut guard = LoopGuard::default();
        assert_eq!(guard.observe(&start("1", "Read a.rs", "{}")), None);
        // The same call sent again under its id is not a repeat.
        assert_eq!(guard.observe(&start("1", "Read a.rs", "{}")), None);
        assert_eq!(guard.observe(&start("2", "Read a.rs", "{}")), None);
        assert_eq!(guard.observe(&start("x", "Read b.rs", "{}")), None);
        assert!(matches!(
            guard.observe(&start("3", "Read a.rs", "{}")),
            Some(HarnessNotice::Loop { count: 3, .. })
        ));
        assert_eq!(guard.observe(&start("4", "Read a.rs", "{}")), None, "told once");
        guard.reset();
        let error = |id: &str| AgentEvent::ToolEnd {
            tool_call_id: id.into(),
            ok: false,
            output: Some("No such file".into()),
        };
        assert_eq!(guard.observe(&error("1")), None);
        assert_eq!(guard.observe(&error("2")), None);
        assert!(matches!(guard.observe(&error("3")), Some(HarnessNotice::Loop { .. })));
        guard.reset();
        assert_eq!(guard.observe(&error("5")), None);
    }

    /// Media tools plan M12: make, look, correct, look again is good work.
    #[test]
    fn looking_again_after_a_change_is_not_a_loop() {
        let look = |id: &str| start(id, "Read look.jpg", "{}");
        let make = |id: &str, input: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: "python make.py".into(),
            input: Some(input.into()),
        };
        let end = |id: &str, output: &str| AgentEvent::ToolEnd {
            tool_call_id: id.into(),
            ok: true,
            output: Some(output.into()),
        };
        // A script makes the picture again before each look.
        let mut guard = LoopGuard::default();
        for i in 0..6 {
            assert_eq!(guard.observe(&make(&format!("m{i}"), &format!("size={i}"))), None);
            assert_eq!(guard.observe(&end(&format!("m{i}"), &format!("made {i}"))), None);
            assert_eq!(guard.observe(&look(&format!("l{i}"))), None, "look {i}");
            assert_eq!(guard.observe(&end(&format!("l{i}"), &format!("[image: {i}.jpg]"))), None);
        }
        // Something running in the background changes it: no call in between.
        guard.reset();
        for i in 0..6 {
            assert_eq!(guard.observe(&look(&format!("l{i}"))), None, "look {i}");
            assert_eq!(guard.observe(&end(&format!("l{i}"), &format!("[image: {i}.jpg]"))), None);
        }
        // The same picture over and over is one, whatever ran in between.
        guard.reset();
        let mut told = Vec::new();
        for i in 0..4 {
            told.push(guard.observe(&make(&format!("m{i}"), &format!("size={i}"))));
            told.push(guard.observe(&look(&format!("l{i}"))));
            told.push(guard.observe(&end(&format!("l{i}"), "[image: same.jpg]")));
        }
        let told: Vec<_> = told.into_iter().flatten().collect();
        assert!(
            matches!(&told[..], [HarnessNotice::Loop { count: 3, detail }] if detail.ends_with("Read look.jpg")),
            "{told:?}"
        );
        // The same answer now and then in long work is not.
        guard.reset();
        for i in 0..40 {
            assert_eq!(guard.observe(&make(&format!("m{i}"), &format!("size={i}"))), None);
            if i % 10 == 0 {
                assert_eq!(guard.observe(&look(&format!("l{i}"))), None);
                assert_eq!(guard.observe(&end(&format!("l{i}"), "[image: same.jpg]")), None);
            }
        }
    }

    #[test]
    fn the_watchdog_waits_out_long_tools_but_not_silence() {
        let limits = Limits {
            retry_max: 3,
            watchdog: Some(Duration::from_secs(10)),
            turn_limit: Some(Duration::from_secs(100)),
        };
        let mut guard = TurnGuard::default();
        guard.new_turn(limits);
        assert_eq!(guard.next_alarm(), None, "no clock before the message goes out");
        guard.sent();
        let (at, alarm) = guard.next_alarm().unwrap();
        assert_eq!(alarm, Alarm::Silent);
        let left = at - Instant::now();
        assert!(left <= Duration::from_secs(10) && left > Duration::from_secs(9));
        guard.touch(&AgentEvent::ToolStart {
            tool_call_id: "b".into(),
            kind: ToolKind::Bash,
            title: "cargo build".into(),
            input: None,
        });
        assert_eq!(guard.next_alarm().unwrap().1, Alarm::TimeLimit, "a command may be quiet");
        guard.touch(&AgentEvent::ToolEnd { tool_call_id: "b".into(), ok: true, output: None });
        assert_eq!(guard.next_alarm().unwrap().1, Alarm::Silent);
        guard.said_silent();
        assert_eq!(guard.next_alarm().unwrap().1, Alarm::TimeLimit);
        guard.ended();
        assert_eq!(guard.next_alarm(), None);
    }
}
