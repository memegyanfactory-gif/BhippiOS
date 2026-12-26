//! Per-turn metrics (harness plan H0.1): one row per finished turn with its
//! outcome, wall time, time to first output, tool calls and errors, retries,
//! tokens and cost, per agent and model.
//!
//! The rows are derived from the chat's stored event log, so nothing in the
//! live path changes and old chats count too. [`Store::refresh_turn_metrics`]
//! reads only events after the last turn it stored per chat, and is cheap to
//! call whenever the stats are shown.
//!
//! What a turn is, read from the log: it starts at a `user-message` and ends
//! at the first settled `status` (idle, done or error) after the agent ran.
//! "First output" is the first stored event the agent produced (thinking,
//! a tool start, a message, usage): streaming text deltas are not stored, so
//! this is an upper bound on the true time to first token.

use bhippi_protocol::{AgentEvent, ChatStatus};
use rusqlite::params;

use crate::{Result, Store};

/// How a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TurnOutcome {
    /// Ended normally.
    Ok,
    /// Ended in an error.
    Error,
    /// The user stopped it.
    Interrupted,
    /// No account of the agent could run it.
    Limit,
}

impl TurnOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Error => "error",
            Self::Interrupted => "interrupted",
            Self::Limit => "limit",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "error" => Self::Error,
            "interrupted" => Self::Interrupted,
            "limit" => Self::Limit,
            _ => Self::Ok,
        }
    }
}

/// One finished turn.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnMetrics {
    pub chat_id: String,
    /// Sequence numbers of the turn's first (`user-message`) and last
    /// (settled `status`) events.
    pub start_seq: i64,
    pub end_seq: i64,
    /// Unix milliseconds.
    pub started_at: i64,
    pub ended_at: i64,
    pub agent_id: String,
    pub model: Option<String>,
    pub outcome: TurnOutcome,
    /// The last error message, when the turn did not end well.
    pub failure: Option<String>,
    pub wall_ms: i64,
    /// Milliseconds to the first stored output (see the module notes).
    pub first_output_ms: Option<i64>,
    pub tool_calls: u32,
    pub tool_errors: u32,
    /// Account switches, resumes and retries inside the turn.
    pub retries: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub cost_usd: Option<f64>,
}

impl TurnMetrics {
    /// Share of the prompt served from the cache: cached / (input + cached).
    pub fn cache_hit_rate(&self) -> Option<f64> {
        let total = self.input_tokens + self.cache_tokens;
        (total > 0).then(|| self.cache_tokens as f64 / total as f64)
    }
}

/// One stored event as [`turns_from_events`] reads it.
#[derive(Debug, Clone)]
pub struct LoggedEvent {
    pub seq: i64,
    /// Unix milliseconds.
    pub ts: i64,
    pub event: AgentEvent,
    /// Agent and model that produced it, when the store knows (usage rows).
    pub source: Option<(String, Option<String>)>,
}

/// Finished turns in a chat's events (in sequence order). An unfinished last
/// turn is left out; `agent_id`/`model` fill in what the events do not say.
pub fn turns_from_events(
    chat_id: &str,
    agent_id: &str,
    model: Option<&str>,
    events: &[LoggedEvent],
) -> Vec<TurnMetrics> {
    let mut out = Vec::new();
    let mut current: Option<TurnMetrics> = None;
    let mut ran = false;
    for logged in events {
        let event = &logged.event;
        if let AgentEvent::UserMessage { .. } = event {
            // A message sent while a turn runs is part of that turn.
            if current.is_none() {
                current = Some(TurnMetrics {
                    chat_id: chat_id.to_owned(),
                    start_seq: logged.seq,
                    end_seq: logged.seq,
                    started_at: logged.ts,
                    ended_at: logged.ts,
                    agent_id: agent_id.to_owned(),
                    model: model.map(str::to_owned),
                    outcome: TurnOutcome::Ok,
                    failure: None,
                    wall_ms: 0,
                    first_output_ms: None,
                    tool_calls: 0,
                    tool_errors: 0,
                    retries: 0,
                    input_tokens: 0,
                    output_tokens: 0,
                    cache_tokens: 0,
                    cost_usd: None,
                });
                ran = false;
            }
            continue;
        }
        let Some(turn) = current.as_mut() else { continue };
        let output = matches!(
            event,
            AgentEvent::ThinkingDelta { .. }
                | AgentEvent::MessageDone { .. }
                | AgentEvent::ToolStart { .. }
                | AgentEvent::PlanUpdate { .. }
        );
        if output && turn.first_output_ms.is_none() {
            turn.first_output_ms = Some(logged.ts - turn.started_at);
        }
        match event {
            AgentEvent::ToolStart { .. } => turn.tool_calls += 1,
            AgentEvent::ToolEnd { ok: false, .. } => turn.tool_errors += 1,
            AgentEvent::AccountSwitched { .. } | AgentEvent::AccountResumed { .. } => {
                turn.retries += 1
            }
            AgentEvent::Usage { input_tokens, output_tokens, cache_tokens, cost_usd, .. } => {
                turn.input_tokens += input_tokens.unwrap_or(0);
                turn.output_tokens += output_tokens.unwrap_or(0);
                turn.cache_tokens += cache_tokens.unwrap_or(0);
                if let Some(cost) = cost_usd {
                    turn.cost_usd = Some(turn.cost_usd.unwrap_or(0.0) + cost);
                }
                if let Some((agent, model)) = &logged.source {
                    turn.agent_id = agent.clone();
                    turn.model = model.clone();
                }
            }
            AgentEvent::Error { message, .. } => turn.failure = Some(message.clone()),
            AgentEvent::TurnInterrupted => turn.outcome = TurnOutcome::Interrupted,
            AgentEvent::NoAccountAvailable { .. } => {
                turn.outcome = TurnOutcome::Limit;
                turn.failure.get_or_insert_with(|| "no account available".into());
            }
            AgentEvent::Status { status } => match status {
                ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Queued => ran = true,
                ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error if ran => {
                    if *status == ChatStatus::Error && turn.outcome == TurnOutcome::Ok {
                        turn.outcome = TurnOutcome::Error;
                    }
                    if turn.outcome == TurnOutcome::Ok {
                        turn.failure = None;
                    }
                    turn.end_seq = logged.seq;
                    turn.ended_at = logged.ts;
                    turn.wall_ms = logged.ts - turn.started_at;
                    out.extend(current.take());
                }
                _ => {}
            },
            _ => {}
        }
    }
    out
}

/// Totals over many turns (one agent and model, or everything).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnTotals {
    pub agent_id: String,
    pub model: Option<String>,
    pub turns: u32,
    pub ok: u32,
    pub errors: u32,
    pub interrupted: u32,
    pub limits: u32,
    pub wall_ms: i64,
    /// Median milliseconds to first output, over turns that have it.
    pub median_first_output_ms: Option<i64>,
    pub median_wall_ms: Option<i64>,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub retries: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub cost_usd: f64,
}

impl TurnTotals {
    /// Turns that ended well, of those that ran (interrupted ones left out).
    pub fn success_rate(&self) -> Option<f64> {
        let judged = self.turns - self.interrupted;
        (judged > 0).then(|| f64::from(self.ok) / f64::from(judged))
    }

    pub fn cache_hit_rate(&self) -> Option<f64> {
        let total = self.input_tokens + self.cache_tokens;
        (total > 0).then(|| self.cache_tokens as f64 / total as f64)
    }

    pub fn tool_error_rate(&self) -> Option<f64> {
        (self.tool_calls > 0).then(|| self.tool_errors as f64 / self.tool_calls as f64)
    }
}

fn median(mut values: Vec<i64>) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

/// Sums turns per agent and model, busiest first.
pub fn totals_by_agent(turns: &[TurnMetrics]) -> Vec<TurnTotals> {
    let mut groups: Vec<(TurnTotals, Vec<i64>, Vec<i64>)> = Vec::new();
    for turn in turns {
        let index = match groups
            .iter()
            .position(|(t, _, _)| t.agent_id == turn.agent_id && t.model == turn.model)
        {
            Some(i) => i,
            None => {
                groups.push((
                    TurnTotals {
                        agent_id: turn.agent_id.clone(),
                        model: turn.model.clone(),
                        ..TurnTotals::default()
                    },
                    Vec::new(),
                    Vec::new(),
                ));
                groups.len() - 1
            }
        };
        let (t, first, wall) = &mut groups[index];
        t.turns += 1;
        match turn.outcome {
            TurnOutcome::Ok => t.ok += 1,
            TurnOutcome::Error => t.errors += 1,
            TurnOutcome::Interrupted => t.interrupted += 1,
            TurnOutcome::Limit => t.limits += 1,
        }
        t.wall_ms += turn.wall_ms;
        wall.push(turn.wall_ms);
        first.extend(turn.first_output_ms);
        t.tool_calls += u64::from(turn.tool_calls);
        t.tool_errors += u64::from(turn.tool_errors);
        t.retries += u64::from(turn.retries);
        t.input_tokens += turn.input_tokens;
        t.output_tokens += turn.output_tokens;
        t.cache_tokens += turn.cache_tokens;
        t.cost_usd += turn.cost_usd.unwrap_or(0.0);
    }
    let mut out: Vec<TurnTotals> = groups
        .into_iter()
        .map(|(mut t, first, wall)| {
            t.median_first_output_ms = median(first);
            t.median_wall_ms = median(wall);
            t
        })
        .collect();
    out.sort_by(|a, b| b.turns.cmp(&a.turns).then_with(|| a.agent_id.cmp(&b.agent_id)));
    out
}

/// Per-turn metrics: stored once a turn has finished.
impl Store {
    /// Stores metrics for every turn that finished since the last refresh and
    /// returns how many were added.
    pub fn refresh_turn_metrics(&mut self) -> Result<usize> {
        let chats: Vec<(String, String, Option<String>, i64)> = {
            let mut stmt = self.conn.prepare(
                "SELECT c.id, c.agent_id, c.model,
                        COALESCE((SELECT MAX(t.end_seq) FROM turn_metrics t WHERE t.chat_id = c.id), 0)
                 FROM chats c",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut added = 0;
        for (chat_id, agent_id, model, after) in chats {
            let events = {
                let mut stmt = self.conn.prepare(
                    "SELECT seq, ts, payload, source_agent, source_model FROM events
                     WHERE chat_id = ?1 AND seq > ?2 AND type != 'tool-update'
                     ORDER BY seq",
                )?;
                let rows = stmt.query_map(params![chat_id, after], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })?;
                let mut events = Vec::new();
                for row in rows {
                    let (seq, ts, payload, agent, model) = row?;
                    let Ok(event) = serde_json::from_str(&payload) else { continue };
                    events.push(LoggedEvent { seq, ts, event, source: agent.map(|a| (a, model)) });
                }
                events
            };
            if events.is_empty() {
                continue;
            }
            let turns = turns_from_events(&chat_id, &agent_id, model.as_deref(), &events);
            let tx = self.conn.transaction()?;
            for t in &turns {
                added += tx.execute(
                    "INSERT OR IGNORE INTO turn_metrics (chat_id, start_seq, end_seq, started_at,
                        ended_at, agent_id, model, outcome, failure, wall_ms, first_output_ms,
                        tool_calls, tool_errors, retries, input_tokens, output_tokens,
                        cache_tokens, cost_usd)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                        ?16, ?17, ?18)",
                    params![
                        t.chat_id,
                        t.start_seq,
                        t.end_seq,
                        t.started_at,
                        t.ended_at,
                        t.agent_id,
                        t.model,
                        t.outcome.as_str(),
                        t.failure,
                        t.wall_ms,
                        t.first_output_ms,
                        t.tool_calls,
                        t.tool_errors,
                        t.retries,
                        t.input_tokens as i64,
                        t.output_tokens as i64,
                        t.cache_tokens as i64,
                        t.cost_usd,
                    ],
                )?;
            }
            tx.commit()?;
        }
        Ok(added)
    }

    /// Stored turns that ended at or after `since_millis`, oldest first.
    pub fn turn_metrics_since(&self, since_millis: i64) -> Result<Vec<TurnMetrics>> {
        let mut stmt = self.conn.prepare(
            "SELECT chat_id, start_seq, end_seq, started_at, ended_at, agent_id, model, outcome,
                    failure, wall_ms, first_output_ms, tool_calls, tool_errors, retries,
                    input_tokens, output_tokens, cache_tokens, cost_usd
             FROM turn_metrics WHERE ended_at >= ?1 ORDER BY ended_at, chat_id",
        )?;
        let rows = stmt.query_map([since_millis], |r| {
            Ok(TurnMetrics {
                chat_id: r.get(0)?,
                start_seq: r.get(1)?,
                end_seq: r.get(2)?,
                started_at: r.get(3)?,
                ended_at: r.get(4)?,
                agent_id: r.get(5)?,
                model: r.get(6)?,
                outcome: TurnOutcome::parse(&r.get::<_, String>(7)?),
                failure: r.get(8)?,
                wall_ms: r.get(9)?,
                first_output_ms: r.get(10)?,
                tool_calls: r.get(11)?,
                tool_errors: r.get(12)?,
                retries: r.get(13)?,
                input_tokens: r.get::<_, i64>(14)?.max(0) as u64,
                output_tokens: r.get::<_, i64>(15)?.max(0) as u64,
                cache_tokens: r.get::<_, i64>(16)?.max(0) as u64,
                cost_usd: r.get(17)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(seq: i64, ts: i64, event: AgentEvent) -> LoggedEvent {
        LoggedEvent { seq, ts, event, source: None }
    }

    fn user(seq: i64, ts: i64) -> LoggedEvent {
        ev(
            seq,
            ts,
            AgentEvent::UserMessage {
                message_id: format!("m{seq}"),
                text: "hi".into(),
                files: vec![],
            },
        )
    }

    fn status(seq: i64, ts: i64, status: ChatStatus) -> LoggedEvent {
        ev(seq, ts, AgentEvent::Status { status })
    }

    #[test]
    fn a_turn_counts_tools_tokens_and_time() {
        let events = vec![
            user(1, 1000),
            status(2, 1001, ChatStatus::Running),
            ev(
                3,
                1400,
                AgentEvent::ToolStart {
                    tool_call_id: "t".into(),
                    kind: bhippi_protocol::ToolKind::Bash,
                    title: "ls".into(),
                    input: None,
                },
            ),
            ev(4, 1500, AgentEvent::ToolEnd { tool_call_id: "t".into(), ok: false, output: None }),
            ev(
                5,
                1900,
                AgentEvent::Usage {
                    input_tokens: Some(100),
                    output_tokens: Some(20),
                    cache_tokens: Some(300),
                    cost_usd: Some(0.01),
                    context_used: None,
                    context_limit: None,
                },
            ),
            status(6, 2000, ChatStatus::Idle),
            user(7, 3000),
        ];
        let turns = turns_from_events("c", "claude", Some("opus"), &events);
        assert_eq!(turns.len(), 1, "the unfinished second turn is left out");
        let t = &turns[0];
        assert_eq!((t.start_seq, t.end_seq, t.wall_ms), (1, 6, 1000));
        assert_eq!(t.first_output_ms, Some(400));
        assert_eq!((t.tool_calls, t.tool_errors), (1, 1));
        assert_eq!((t.input_tokens, t.output_tokens, t.cache_tokens), (100, 20, 300));
        assert_eq!(t.cache_hit_rate(), Some(0.75));
        assert_eq!(t.outcome, TurnOutcome::Ok);
    }

    #[test]
    fn errors_interrupts_and_limits_are_told_apart() {
        let events = vec![
            user(1, 0),
            status(2, 1, ChatStatus::Running),
            ev(3, 2, AgentEvent::Error { message: "overloaded".into(), fatal: false }),
            status(4, 3, ChatStatus::Error),
            user(5, 10),
            status(6, 11, ChatStatus::Running),
            ev(7, 12, AgentEvent::TurnInterrupted),
            status(8, 13, ChatStatus::Idle),
            user(9, 20),
            status(10, 21, ChatStatus::Queued),
            ev(11, 22, AgentEvent::NoAccountAvailable { resets_at: None }),
            status(12, 23, ChatStatus::Error),
        ];
        let turns = turns_from_events("c", "codex", None, &events);
        let outcomes: Vec<_> = turns.iter().map(|t| t.outcome).collect();
        assert_eq!(outcomes, [TurnOutcome::Error, TurnOutcome::Interrupted, TurnOutcome::Limit]);
        assert_eq!(turns[0].failure.as_deref(), Some("overloaded"));
        let totals = totals_by_agent(&turns);
        assert_eq!(totals.len(), 1);
        assert_eq!(totals[0].turns, 3);
        assert_eq!(totals[0].success_rate(), Some(0.0));
    }

    #[test]
    fn refresh_stores_each_finished_turn_once() {
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(r"D:\demo").unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        for e in [
            AgentEvent::UserMessage { message_id: "m".into(), text: "hi".into(), files: vec![] },
            AgentEvent::Status { status: ChatStatus::Running },
            AgentEvent::MessageDone { message_id: "a".into(), text: "ok".into() },
            AgentEvent::Status { status: ChatStatus::Idle },
        ] {
            store.append_event(&chat.id, &e).unwrap();
        }
        assert_eq!(store.refresh_turn_metrics().unwrap(), 1);
        assert_eq!(store.refresh_turn_metrics().unwrap(), 0, "nothing new");
        store
            .append_event(
                &chat.id,
                &AgentEvent::UserMessage {
                    message_id: "n".into(),
                    text: "x".into(),
                    files: vec![],
                },
            )
            .unwrap();
        store.append_event(&chat.id, &AgentEvent::Status { status: ChatStatus::Running }).unwrap();
        assert_eq!(store.refresh_turn_metrics().unwrap(), 0, "the second turn still runs");
        store.append_event(&chat.id, &AgentEvent::Status { status: ChatStatus::Done }).unwrap();
        assert_eq!(store.refresh_turn_metrics().unwrap(), 1);
        let rows = store.turn_metrics_since(0).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].agent_id, "claude");
    }
}
