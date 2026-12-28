//! QP, the quality pass (docs/qp-plan.md): the engine behind the chat's QP
//! button. Once it is on, the agent takes its result from working to really
//! good in 3, 6 or 12 passes: the first writes the benchmark, every later
//! one works on the next stage of quality ([`guides`]), and in the longer
//! runs a fresh reviewer looks at the result in between.
//!
//! A chat has at most one [`Run`]. It lives here, not in a view, so it goes
//! on for a chat on no screen; the store keeps it (`qp:<chat id>`), so it
//! outlives a restart. The rules are in [`run`] (what a finished turn means,
//! what comes next). This file hears what happens in the chats
//! ([`observe`], [`after_turn`]) and does what is due ([`step`]): sends the
//! next pass, starts a reviewer, or ends the run.
//!
//! Locks: this module's lock may be held while taking the store's, never
//! the other way round.

pub mod guides;
pub mod reply;
mod run;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bhippi_protocol::qp::{self as shared, QpEnd, QpPause, QpView};
use bhippi_protocol::{
    AgentEvent, ApprovalDecision, Chat, ChatOrigin, ChatStatus, HarnessNotice, PermissionMode,
    PlanDecision, TaskKind,
};
use bhippi_store::Store;

pub use run::{Check, Phase, Run, Step, TurnEnd, own_words, request_of};

use crate::hub::{ChatHub, HubError, HubNotice, NewChat, Placement, is_settled};
use crate::{Inner, lock, read_long};

/// `3`, `6` or `12`: the passes a plain click runs.
pub const PASSES_KEY: &str = "chats.qp_passes";
/// `on` or `off` (default): passes by themselves after a big piece of work.
pub const AUTO_KEY: &str = "chats.auto_qp";
/// The same setting while the button was called QA.
pub const OLD_AUTO_KEY: &str = "chats.auto_qa";
/// Settings key prefix: `qp:<chat id>` = the chat's run.
const RUN_KEY: &str = "qp:";
/// Where passes keep their proof pictures, in the chat's folder.
const PROOF_DIR: &str = ".bhippi/qp";
/// How long things take; tests are quicker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// What a chat gets after a turn before the next pass goes out: the
    /// user's queued messages and Bhippi's own follow-ups go first.
    pub grace: Duration,
    /// The longest a fresh reviewer may look.
    pub review_limit: Duration,
    /// A turn at least this long that made something is a big piece of
    /// work: running passes start again for it, and passes may start by
    /// themselves ([`AUTO_KEY`]).
    pub big_turn: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: Duration::from_millis(1200),
            review_limit: Duration::from_secs(20 * 60),
            big_turn: Duration::from_secs(crate::notes::LONG_TURN_SECS as u64),
        }
    }
}

/// How long a reviewer's request waits for an allow rule before it is refused.
const REFUSE_AFTER: Duration = Duration::from_millis(300);
/// Helpers say when they end. Should one get lost, the chat is looked at
/// again after this long.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
/// The title of a fresh reviewer's chat.
pub const REVIEWER_TITLE: &str = "Fresh reviewer";

/// The passes a plain click runs.
pub fn default_passes(store: &Store) -> u32 {
    let set = store.get_setting(PASSES_KEY).ok().flatten().and_then(|v| v.parse().ok());
    set.map_or(shared::DEFAULT_PASSES, shared::passes)
}

/// Whether big pieces of work get their passes without a click.
pub fn by_itself(store: &Store) -> bool {
    let get = |key: &str| store.get_setting(key).ok().flatten();
    get(AUTO_KEY).or_else(|| get(OLD_AUTO_KEY)).as_deref() == Some("on")
}

/// The chat's folder for proof pictures, seen from where it works.
pub fn proof_dir(chat: &Chat) -> String {
    let word = |text: &str| -> String {
        text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
    };
    let id: String = word(&chat.id).chars().take(4).collect();
    format!("{PROOF_DIR}/{}-{id}", word(&chat.planet_name))
}

/// A chat's run, and what only matters while Bhippi is open.
#[derive(Debug, Clone, Default)]
struct Entry {
    run: Run,
    /// Counts the chat's finished turns: only the newest leads on.
    turn: u64,
    /// The result for the chat that started this one waits for the last pass.
    held: bool,
    /// Helpers are looked at again soon ([`LOOK_AGAIN`]).
    looks_again: bool,
}

#[derive(Default)]
struct Chats {
    runs: HashMap<String, Entry>,
    /// Fresh reviewers at work, and the chat each looks at.
    reviewers: HashMap<String, String>,
    /// Those put away: how they end interests nobody.
    put_away: HashSet<String>,
    /// Requests of reviewers that nothing has answered yet.
    requests: HashSet<String>,
    /// Subagents still at work after their chat's turn, by chat.
    helpers: HashMap<String, HashSet<String>>,
    /// Chats whose agent works, or is about to.
    busy: HashSet<String>,
    /// Chats whose run changed since it was stored ([`keep`]).
    unsaved: HashSet<String>,
}

/// Work that needs the core itself, asked for from inside [`observe`].
enum Job {
    /// The chat may be free for its next step.
    Step(String),
    /// A chat finished: the one it works for may be free now.
    StepParent(String),
    /// A reviewer's turn is over.
    Reviewed(String),
    /// A reviewer nobody waits for any more.
    PutAway(String),
    /// A reviewer asks for something: nobody is there to answer.
    Refuse(String, Ask),
}

enum Ask {
    Approval(String),
    Question(String),
    Plan(String),
}

/// The core's part of QP.
pub(crate) struct Qp {
    /// Held for moments only, and never while waiting for the store: the
    /// window reads it with every button it draws.
    chats: Mutex<Chats>,
    jobs: (async_channel::Sender<Job>, async_channel::Receiver<Job>),
    timing: Mutex<Timing>,
    /// Bhippi closes: the turns that end now were stopped by nobody.
    closing: AtomicBool,
}

impl Qp {
    /// Reads the runs of the last time. What was on its way then stands
    /// still now: nothing starts by itself when Bhippi opens.
    pub(crate) fn load(store: &mut Store) -> Self {
        let mut chats = Chats::default();
        for (key, json) in store.settings_starting(RUN_KEY).unwrap_or_default() {
            let chat_id = key[RUN_KEY.len()..].to_string();
            let known = store.chat(&chat_id).ok().flatten().is_some();
            let run = serde_json::from_str::<Run>(&json).ok().filter(|_| known);
            let Some(mut run) = run.filter(|r| {
                !matches!(r.phase, Phase::Done { .. } | Phase::Paused(QpPause::SwitchedOff))
            }) else {
                let _ = store.delete_setting(&key);
                continue;
            };
            run.armed = false;
            if matches!(run.phase, Phase::Due | Phase::Working | Phase::Reviewing) {
                if let Some(reviewer) = run.reviewer.take() {
                    let _ = store.archive_chat(&reviewer);
                }
                run.phase = Phase::Paused(QpPause::Closed);
                let notice = notice(&run, QpEnd::Closed);
                if let Err(err) = store.append_event(&chat_id, &AgentEvent::Harness { notice }) {
                    log_line!("could not note the paused quality pass of {chat_id}: {err}");
                }
            }
            save(store, &chat_id, Some(&run));
            chats.runs.insert(chat_id, Entry { run, ..Entry::default() });
        }
        Self {
            chats: Mutex::new(chats),
            jobs: async_channel::unbounded(),
            timing: Mutex::new(Timing::default()),
            closing: AtomicBool::new(false),
        }
    }

    /// Bhippi closes. What is on its way stays stored as it is, for
    /// [`Qp::load`] to find.
    pub(crate) fn close(&self) {
        self.closing.store(true, Ordering::Relaxed);
    }

    fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Relaxed)
    }

    fn ask(&self, job: Job) {
        let _ = self.jobs.0.try_send(job);
    }

    /// Passes follow the turn that runs or just ended in this chat, or it is
    /// a fresh reviewer: what it says is no news for the user yet.
    pub(crate) fn goes_on(&self, chat_id: &str) -> bool {
        let chats = lock(&self.chats);
        chats.reviewers.contains_key(chat_id)
            || chats.runs.get(chat_id).is_some_and(|e| e.run.goes_on())
    }

    /// A message for the chat's agent is on its way.
    pub(crate) fn queued(&self, chat_id: &str) {
        lock(&self.chats).busy.insert(chat_id.to_string());
    }

    /// Whether the chat is a fresh reviewer at work.
    pub(crate) fn is_reviewer(&self, chat_id: &str) -> bool {
        lock(&self.chats).reviewers.contains_key(chat_id)
    }

    pub(crate) fn set_timing(&self, timing: Timing) {
        *lock(&self.timing) = timing;
    }

    fn timing(&self) -> Timing {
        *lock(&self.timing)
    }
}

/// Keeps the run with the chat (`None`: forgets it).
fn save(store: &Store, chat_id: &str, run: Option<&Run>) {
    let key = format!("{RUN_KEY}{chat_id}");
    let kept = match run.map(serde_json::to_string) {
        Some(Ok(json)) => match store.chat(chat_id) {
            // Deleted meanwhile: nothing may be written for it again.
            Ok(None) => Ok(()),
            _ => store.set_setting(&key, &json),
        },
        Some(Err(err)) => return log_line!("could not write the quality pass of {chat_id}: {err}"),
        None => store.delete_setting(&key),
    };
    if let Err(err) = kept {
        log_line!("could not keep the quality pass of {chat_id}: {err}");
    }
}

/// Stores a chat's run as it is now, if it changed since. Several may do so
/// for one chat: whoever has the store last has seen every change.
fn keep(inner: &Inner, chat_id: &str) {
    if !lock(&inner.qp.chats).unsaved.contains(chat_id) {
        return;
    }
    let store = lock(&inner.store);
    let run = {
        let mut chats = lock(&inner.qp.chats);
        if !chats.unsaved.remove(chat_id) {
            return;
        }
        chats.runs.get(chat_id).map(|e| e.run.clone())
    };
    save(&store, chat_id, run.as_ref());
}

/// Bhippi closes: what was pressed a moment ago is stored too.
pub(crate) fn keep_all(inner: &Inner) {
    let unsaved: Vec<String> = lock(&inner.qp.chats).unsaved.iter().cloned().collect();
    for chat_id in unsaved {
        keep(inner, &chat_id);
    }
}

/// Changes the chat's run, stores it, and tells the UI when the button has
/// something new to show. Not with the store locked, and `f` must not record
/// events.
fn change<T>(inner: &Inner, chat_id: &str, f: impl FnOnce(&mut Option<Entry>) -> T) -> T {
    let out = change_now(inner, chat_id, f);
    keep(inner, chat_id);
    out
}

/// [`change`] without storing it, for the window, which must not wait for
/// the store: [`keep`] follows on another thread.
fn change_now<T>(inner: &Inner, chat_id: &str, f: impl FnOnce(&mut Option<Entry>) -> T) -> T {
    let mut chats = lock(&inner.qp.chats);
    let mut entry = chats.runs.remove(chat_id);
    let before = entry.as_ref().map(|e| e.run.clone());
    let out = f(&mut entry);
    if let Some(e) = &mut entry
        && before.as_ref().is_none_or(|b| (b.phase, b.finished) != (e.run.phase, e.run.finished))
    {
        e.run.since = bhippi_protocol::now_ms();
    }
    let after = entry.as_ref().map(|e| e.run.clone());
    if before != after {
        chats.unsaved.insert(chat_id.to_string());
    }
    if let Some(entry) = entry {
        chats.runs.insert(chat_id.to_string(), entry);
    }
    drop(chats);
    let view = |run: Option<Run>| run.map(|r| r.view()).unwrap_or_default();
    if view(before) != view(after) {
        let _ = inner.notices.0.try_send(HubNotice::QpChanged(chat_id.to_string()));
    }
    out
}

fn notice(run: &Run, end: QpEnd) -> HarnessNotice {
    let view = run.view();
    HarnessNotice::QualityPass {
        end,
        pass: view.pass,
        total: view.total,
        met: view.met,
        checks: view.checks,
    }
}

/// Does what [`observe`] asked for, each piece on its own.
pub(crate) async fn work(inner: Arc<Inner>, runtime: tokio::runtime::Handle) {
    let hub = ChatHub { inner: inner.clone(), runtime };
    while let Ok(job) = inner.qp.jobs.1.recv().await {
        let hub = hub.clone();
        let Timing { grace, .. } = inner.qp.timing();
        tokio::spawn(async move {
            let wait = match &job {
                Job::Step(_) | Job::StepParent(_) => grace,
                Job::Refuse(..) => REFUSE_AFTER,
                Job::Reviewed(_) | Job::PutAway(_) => Duration::ZERO,
            };
            tokio::time::sleep(wait).await;
            let done = tokio::task::spawn_blocking(move || match job {
                Job::Step(chat_id) => step(&hub, &chat_id, None),
                Job::StepParent(child) => {
                    let parent = hub.chat(&child).ok().and_then(|c| c.parent_chat_id);
                    if let Some(parent) = parent {
                        step(&hub, &parent, None);
                    }
                }
                Job::Reviewed(reviewer) => reviewed(&hub, &reviewer),
                Job::PutAway(reviewer) => put_away(&hub, &reviewer),
                Job::Refuse(reviewer, ask) => refuse(&hub, &reviewer, ask),
            });
            if let Err(err) = done.await {
                log_line!("a step of a quality pass failed: {err}");
            }
        });
    }
}

/// What the core does with an event besides recording it.
#[derive(Default)]
pub(crate) struct Seen {
    /// The chat goes on by itself after this turn: its end is no news yet.
    pub quiet: bool,
    /// Nor is it a result for the chat it works for.
    pub holds_result: bool,
    /// To be recorded after the event.
    pub then: Option<AgentEvent>,
}

/// Follows what happens in a chat; called for every event before it is
/// recorded, so it looks at the kind first and locks only when it matters.
pub(crate) fn observe(inner: &Inner, chat_id: &str, event: &AgentEvent) -> Seen {
    let mut seen = Seen::default();
    if inner.qp.is_closing() {
        return seen;
    }
    match event {
        AgentEvent::UserMessage { text, .. } => said(inner, chat_id, text),
        AgentEvent::Status { status } if is_settled(*status) => {
            let failed = *status == ChatStatus::Error;
            if inner.qp.is_reviewer(chat_id) {
                seen.quiet = true;
                if failed {
                    inner.qp.ask(Job::Reviewed(chat_id.to_string()));
                }
            } else if failed {
                seen.then = halt(inner, chat_id, QpPause::Failed);
            }
            let someone_waits = {
                let mut chats = lock(&inner.qp.chats);
                chats.busy.remove(chat_id);
                if let Some(entry) = chats.runs.get_mut(chat_id) {
                    entry.held = entry.run.goes_on();
                    seen.quiet = entry.held;
                    seen.holds_result = entry.held;
                }
                if chats.put_away.contains(chat_id) {
                    seen.quiet = true;
                    seen.holds_result = true;
                }
                chats.runs.values().any(|e| e.run.phase == Phase::Due)
            };
            if someone_waits {
                inner.qp.ask(Job::StepParent(chat_id.to_string()));
            }
        }
        AgentEvent::Status { .. } => inner.qp.queued(chat_id),
        AgentEvent::TurnInterrupted => {
            if inner.qp.is_reviewer(chat_id) {
                inner.qp.ask(Job::Reviewed(chat_id.to_string()));
            } else {
                halt(inner, chat_id, QpPause::Stopped);
            }
        }
        AgentEvent::ConversationCleared { .. }
        | AgentEvent::ConversationRewound { error: None, .. } => {
            let reviewer = change(inner, chat_id, |entry| {
                let reviewer = entry.as_mut().and_then(|e| e.run.reviewer.take());
                if entry.as_mut().is_some_and(|e| !e.run.start_over()) {
                    *entry = None;
                }
                reviewer
            });
            if let Some(reviewer) = reviewer {
                inner.qp.ask(Job::PutAway(reviewer));
            }
        }
        AgentEvent::TaskStarted { task_id, kind: TaskKind::Agent, .. } => {
            let mut chats = lock(&inner.qp.chats);
            chats.helpers.entry(chat_id.to_string()).or_default().insert(task_id.clone());
        }
        AgentEvent::TaskEnded { task_id, .. } => {
            let free = {
                let mut chats = lock(&inner.qp.chats);
                let left = chats.helpers.get_mut(chat_id).map(|tasks| {
                    tasks.remove(task_id);
                    tasks.is_empty()
                });
                if left == Some(true) {
                    chats.helpers.remove(chat_id);
                }
                left == Some(true)
                    && chats.runs.get(chat_id).is_some_and(|e| e.run.phase == Phase::Due)
            };
            if free {
                inner.qp.ask(Job::Step(chat_id.to_string()));
            }
        }
        AgentEvent::ApprovalRequest { approval_id, .. } => {
            let asks = {
                let mut chats = lock(&inner.qp.chats);
                let asks = chats.reviewers.contains_key(chat_id);
                if asks {
                    chats.requests.insert(approval_id.clone());
                }
                asks
            };
            if asks {
                let ask = Ask::Approval(approval_id.clone());
                inner.qp.ask(Job::Refuse(chat_id.to_string(), ask));
            }
        }
        AgentEvent::ApprovalAutoAllowed { approval_id, .. } => {
            lock(&inner.qp.chats).requests.remove(approval_id);
        }
        AgentEvent::Question { question_id, .. } if inner.qp.is_reviewer(chat_id) => {
            let ask = Ask::Question(question_id.clone());
            inner.qp.ask(Job::Refuse(chat_id.to_string(), ask));
        }
        AgentEvent::PlanApproval { approval_id, .. } if inner.qp.is_reviewer(chat_id) => {
            let ask = Ask::Plan(approval_id.clone());
            inner.qp.ask(Job::Refuse(chat_id.to_string(), ask));
        }
        _ => {}
    }
    seen
}

/// A message went into the chat.
fn said(inner: &Inner, chat_id: &str, text: &str) {
    if !lock(&inner.qp.chats).runs.contains_key(chat_id) {
        return;
    }
    let own = own_words(text).is_some();
    let pass = shared::parse(text).filter(|p| !p.stage.is_empty()).map(|p| p.pass);
    change(inner, chat_id, |entry| {
        let Some(e) = entry else { return };
        match e.run.phase {
            // Its ring stays until the user goes on.
            Phase::Done { .. } if own => *entry = None,
            // "Run this request again" on the pass that broke off.
            Phase::Paused(why)
                if why != QpPause::SwitchedOff && pass == Some(e.run.finished + 1) =>
            {
                e.run.phase = Phase::Working;
            }
            _ => {}
        }
    });
}

/// The run stands still from here (an error, a Stop); waiting stays on for
/// the next request. Returns the line that says why, for an error.
fn halt(inner: &Inner, chat_id: &str, why: QpPause) -> Option<AgentEvent> {
    let (reviewer, line) = change(inner, chat_id, |entry| {
        let Some(e) = entry else { return (None, None) };
        e.run.armed = false;
        match e.run.phase {
            Phase::Due | Phase::Working | Phase::Reviewing => {
                e.run.phase = Phase::Paused(why);
                let line = (why == QpPause::Failed).then(|| notice(&e.run, QpEnd::Failed));
                (e.run.reviewer.take(), line)
            }
            // Its last pass will not end any more.
            Phase::Paused(QpPause::SwitchedOff) => {
                *entry = None;
                (None, None)
            }
            _ => (None, None),
        }
    });
    if let Some(reviewer) = reviewer {
        inner.qp.ask(Job::PutAway(reviewer));
    }
    line.map(|notice| AgentEvent::Harness { notice })
}

/// The user pressed Stop, also when no turn runs just then.
pub(crate) fn stopped(inner: &Inner, chat_id: &str) {
    halt(inner, chat_id, QpPause::Stopped);
    // With a turn under way, its end hands the result over.
    let status = lock(&inner.store).chat(chat_id).ok().flatten().map(|c| c.status);
    if status.is_some_and(is_settled) {
        release(inner, chat_id);
    }
}

/// The chat's session was closed (archived, deleted, moved to another
/// folder): nobody waits for a reviewer that still looks. A pass that runs
/// ends like a stopped one, and [`step`] skips archived chats.
pub(crate) fn closed(inner: &Inner, chat_id: &str) {
    let reviewing = |e: &Entry| e.run.phase == Phase::Reviewing;
    if lock(&inner.qp.chats).runs.get(chat_id).is_some_and(reviewing) {
        stopped(inner, chat_id);
    }
}

/// A turn ended without an error: `answered` is the message it answered,
/// `checks` the landing check that still runs. Must be called on the runtime,
/// before the chat's next turn starts.
pub(crate) fn after_turn(
    inner: &Arc<Inner>,
    chat_id: &str,
    answered: Option<&str>,
    cwd: &Path,
    checks: Option<tokio::task::JoinHandle<()>>,
) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    if inner.qp.is_closing() {
        return;
    }
    if inner.qp.is_reviewer(chat_id) {
        inner.qp.ask(Job::Reviewed(chat_id.to_string()));
        return;
    }
    let has_run = lock(&inner.qp.chats).runs.contains_key(chat_id);
    let own = answered.is_some_and(|text| own_words(text).is_some());
    let by_itself = own.then(|| wanted_by_itself(inner, chat_id)).flatten();
    if !has_run && by_itself.is_none() {
        return;
    }
    let timed = read_long(&inner.store, |s| s.list_events_timed_from(chat_id, 0));
    let Ok(timed) = timed else { return };
    let Timing { grace, big_turn, .. } = inner.qp.timing();
    let turn = TurnEnd::read(answered, &timed, cwd, big_turn);
    let next = change(inner, chat_id, |entry| {
        if entry.as_mut().is_some_and(|e| !e.run.absorb(&turn)) {
            *entry = None;
        }
        if entry.is_none() {
            let total = by_itself.filter(|_| turn.big && !turn.files.is_empty())?;
            let mut run = Run::new(total);
            run.absorb(&turn);
            *entry = Some(Entry { run, ..Entry::default() });
        }
        let e = entry.as_mut()?;
        e.turn += 1;
        (e.run.phase == Phase::Due).then_some(e.turn)
    });
    let Some(turn) = next else {
        if !inner.qp.goes_on(chat_id) {
            release(inner, chat_id);
        }
        return;
    };
    let hub = ChatHub { inner: inner.clone(), runtime: runtime.clone() };
    let chat_id = chat_id.to_string();
    runtime.spawn(async move {
        if let Some(checks) = checks {
            let _ = checks.await;
        }
        tokio::time::sleep(grace).await;
        let _ = tokio::task::spawn_blocking(move || step(&hub, &chat_id, Some(turn))).await;
    });
}

/// The passes a big piece of work in this chat gets without a click.
fn wanted_by_itself(inner: &Inner, chat_id: &str) -> Option<u32> {
    let store = lock(&inner.store);
    if !by_itself(&store) {
        return None;
    }
    let chat = store.chat(chat_id).ok()??;
    // Sub-chats of an agent answer to it, and the Orchestrator makes nothing.
    let users = chat.origin != ChatOrigin::SubChat
        && !chat.archived
        && !store.is_hidden_project(&chat.project_id).unwrap_or(true);
    users.then(|| default_passes(&store))
}

/// Something the chat's agent started still works for it, or its result is
/// about to come.
fn has_helpers(hub: &ChatHub, chat: &Chat) -> bool {
    if lock(&hub.inner.qp.chats).helpers.contains_key(&chat.id) {
        return true;
    }
    let store = lock(&hub.inner.store);
    // A chat that stopped with an error gets no results (`subchats::delivery`).
    let pending = store.subchats_in_state(&chat.id, bhippi_store::ResultState::Pending);
    if chat.status != ChatStatus::Error && pending.is_ok_and(|p| !p.is_empty()) {
        return true;
    }
    store.chat_links().unwrap_or_default().iter().any(|l| {
        l.parent_chat_id.as_deref() == Some(chat.id.as_str())
            && l.origin == ChatOrigin::SubChat
            && !l.archived
            && store.chat(&l.id).ok().flatten().is_some_and(|c| !is_settled(c.status))
    })
}

fn look_again(hub: &ChatHub, chat_id: &str) {
    let set = |on: bool| {
        let mut chats = lock(&hub.inner.qp.chats);
        chats.runs.get_mut(chat_id).map(|e| std::mem::replace(&mut e.looks_again, on))
    };
    if set(true) != Some(false) {
        return;
    }
    let (hub, chat_id) = (hub.clone(), chat_id.to_string());
    hub.runtime.clone().spawn(async move {
        tokio::time::sleep(LOOK_AGAIN).await;
        if let Some(e) = lock(&hub.inner.qp.chats).runs.get_mut(&chat_id) {
            e.looks_again = false;
        }
        let _ = tokio::task::spawn_blocking(move || step(&hub, &chat_id, None)).await;
    });
}

/// Does what is due in a chat, if it is free: the next pass, a fresh
/// review, or the end. `turn`: only while that turn is still the newest.
/// Blocks; not for the UI thread or async code.
fn step(hub: &ChatHub, chat_id: &str, turn: Option<u64>) {
    let inner = &hub.inner;
    let due = |e: &Entry| e.run.phase == Phase::Due && turn.is_none_or(|newest| newest == e.turn);
    if inner.qp.is_closing() || !lock(&inner.qp.chats).runs.get(chat_id).is_some_and(due) {
        return;
    }
    let Ok(chat) = hub.chat(chat_id) else {
        return change(inner, chat_id, |entry| *entry = None);
    };
    if chat.archived {
        halt(inner, chat_id, QpPause::Stopped);
        return;
    }
    // A message went first, or helpers still work: their end leads here again.
    if !is_settled(chat.status) {
        return;
    }
    if has_helpers(hub, &chat) {
        return look_again(hub, chat_id);
    }
    let taken = change(inner, chat_id, |entry| {
        let e = entry.as_mut().filter(|e| due(e))?;
        e.run.reports = chat.origin == ChatOrigin::SubChat;
        let step = e.run.next();
        e.run.phase = match step {
            Step::Pass => Phase::Working,
            Step::Review => Phase::Reviewing,
            Step::Finish { early } => Phase::Done { early },
        };
        Some((step, e.run.clone()))
    });
    match taken {
        Some((Step::Pass, run)) => {
            if run.finished == 0
                && let Ok(project) = hub.project(&chat.project_id)
            {
                crate::notes::keep_out_of_git(Path::new(&project.path));
            }
            let text = guides::pass_message(&run, &proof_dir(&chat));
            if let Err(err) = hub.send(chat_id, &text) {
                log_line!("could not send a quality pass to {chat_id}: {err}");
                if let Some(line) = halt(inner, chat_id, QpPause::Failed) {
                    inner.record(chat_id, line);
                }
                release(inner, chat_id);
            }
        }
        Some((Step::Review, run)) => review(hub, &chat, &run),
        Some((Step::Finish { early }, run)) => {
            let end = if early { QpEnd::Met } else { QpEnd::Finished };
            inner.record(chat_id, AgentEvent::Harness { notice: notice(&run, end) });
            inner.brain_turn_end(chat_id, true, None);
            release(inner, chat_id);
        }
        None => {}
    }
}

/// Hands a sub-chat's held result to the chat it works for.
fn release(inner: &Inner, chat_id: &str) {
    let held = lock(&inner.qp.chats)
        .runs
        .get_mut(chat_id)
        .is_some_and(|entry| std::mem::take(&mut entry.held));
    if held {
        deliver(inner, chat_id);
    }
}

fn deliver(inner: &Inner, chat_id: &str) {
    let (cards, parents) = {
        let store = lock(&inner.store);
        let Ok(Some(chat)) = store.chat(chat_id) else { return };
        crate::subchat_result(&store, &chat, chat.status)
    };
    for (parent, card) in cards {
        inner.record(&parent, card);
    }
    for parent in parents {
        let _ = inner.deliveries.0.try_send(parent);
    }
}

/// Has a fresh agent look at the result: a sub-chat that is told what was
/// asked and where the result is, not how or why it was made.
fn review(hub: &ChatHub, chat: &Chat, run: &Run) {
    let inner = &hub.inner;
    let reviewer = match start_reviewer(hub, chat) {
        Ok(id) => id,
        Err(err) => {
            log_line!("no fresh review for {}: {err}", chat.planet_name);
            return go_on_without_review(hub, &chat.id);
        }
    };
    let waited_for = change(inner, &chat.id, |entry| match entry {
        Some(e) if e.run.phase == Phase::Reviewing => {
            e.run.reviewer = Some(reviewer.clone());
            true
        }
        _ => false,
    });
    if !waited_for {
        return put_away(hub, &reviewer);
    }
    let brief = guides::review_brief(run, &proof_dir(chat));
    if let Err(err) = hub.send(&reviewer, &brief) {
        log_line!("could not brief a fresh reviewer for {}: {err}", chat.planet_name);
        return reviewed(hub, &reviewer);
    }
    let (hub, Timing { review_limit, .. }) = (hub.clone(), inner.qp.timing());
    hub.runtime.clone().spawn(async move {
        tokio::time::sleep(review_limit).await;
        let _ = tokio::task::spawn_blocking(move || reviewed(&hub, &reviewer)).await;
    });
}

fn go_on_without_review(hub: &ChatHub, chat_id: &str) {
    change(&hub.inner, chat_id, |entry| {
        if let Some(e) = entry {
            e.run.take_review(None);
        }
    });
    step(hub, chat_id, None);
}

fn start_reviewer(hub: &ChatHub, chat: &Chat) -> Result<String, HubError> {
    if hub.tree_budget(&chat.id).is_reached() {
        return Err(HubError::Invalid("the budget of its chats is used up".into()));
    }
    // It looks and runs things. Where the chat has to ask first, it may
    // only read: nobody is there to answer it.
    let mode = match chat.mode {
        PermissionMode::FullAuto | PermissionMode::Auto => chat.mode,
        _ => PermissionMode::Plan,
    };
    let reviewer = hub.create_chat(NewChat {
        project_id: chat.project_id.clone(),
        agent_id: chat.agent_id.clone(),
        model: chat.model.clone(),
        effort: chat.effort.clone(),
        mode,
        origin: ChatOrigin::SubChatUser,
        parent_chat_id: Some(chat.id.clone()),
        placement: Placement::SameAs(chat.id.clone()),
    })?;
    lock(&hub.inner.qp.chats).reviewers.insert(reviewer.id.clone(), chat.id.clone());
    {
        let store = lock(&hub.inner.store);
        let _ = store.rename_chat(&reviewer.id, REVIEWER_TITLE);
        // The account the user chose for this chat is meant for its reviewer too.
        if store.chat_account_pinned(&chat.id).unwrap_or(false)
            && let Ok(Some(account)) = store.chat_account_id(&chat.id)
        {
            let _ = store.pin_chat_account(&reviewer.id, Some(&account));
        }
    }
    hub.notify(HubNotice::ChatsChanged);
    Ok(reviewer.id)
}

/// A reviewer is done, failed, was stopped, or took too long: what it found
/// goes into the next pass. Only the first call for a reviewer counts.
fn reviewed(hub: &ChatHub, reviewer: &str) {
    let inner = &hub.inner;
    let Some(chat_id) = lock(&inner.qp.chats).reviewers.get(reviewer).cloned() else { return };
    // Its answer counts only when it finished it.
    let answered = hub.status(reviewer).is_ok_and(|s| is_settled(s) && s != ChatStatus::Error);
    let words = answered.then(|| hub.last_reply(reviewer).ok().flatten()).flatten();
    let waited_for = change(inner, &chat_id, |entry| {
        let Some(e) = entry.as_mut().filter(|e| e.run.reviewer.as_deref() == Some(reviewer)) else {
            return false;
        };
        e.run.take_review(words.as_deref());
        e.run.phase == Phase::Due
    });
    put_away(hub, reviewer);
    if waited_for {
        step(hub, &chat_id, None);
    }
}

/// Ends a reviewer's session and puts its chat into the archive.
fn put_away(hub: &ChatHub, reviewer: &str) {
    {
        let mut chats = lock(&hub.inner.qp.chats);
        if chats.reviewers.remove(reviewer).is_none() {
            return;
        }
        chats.put_away.insert(reviewer.to_string());
    }
    if hub.status(reviewer).is_ok_and(|s| !is_settled(s)) {
        hub.interrupt(reviewer);
    }
    hub.inner.close_chat(reviewer);
    if let Err(err) = lock(&hub.inner.store).archive_chat(reviewer) {
        log_line!("could not archive a fresh reviewer: {err}");
    }
    hub.notify(HubNotice::ChatsChanged);
}

/// Answers a reviewer's request in the user's place, always carefully.
fn refuse(hub: &ChatHub, reviewer: &str, ask: Ask) {
    match ask {
        Ask::Approval(id) => {
            if lock(&hub.inner.qp.chats).requests.remove(&id) {
                hub.approve(reviewer, id, ApprovalDecision::Deny);
            }
        }
        Ask::Question(id) => hub.answer_question(reviewer, id, None),
        Ask::Plan(id) => {
            let feedback = "No plan is needed: reply with your weakest points now.".to_string();
            hub.decide_plan(reviewer, id, PlanDecision::KeepPlanning { feedback });
        }
    }
}

/// Fills in what a run that was just switched on works on, and starts it if
/// the chat was free at that moment.
fn begin(hub: &ChatHub, chat_id: &str, free: bool) {
    let Ok(chat) = hub.chat(chat_id) else { return };
    let events = read_long(&hub.inner.store, |s| s.conversation_events(chat_id));
    let events = events.unwrap_or_default();
    let events = bhippi_protocol::since_last_clear(bhippi_protocol::visible_events(events));
    let request = request_of(&events);
    let cwd = hub
        .project(&chat.project_id)
        .ok()
        .and_then(|project| crate::chat_cwd(&hub.inner.store, chat_id, &project).ok())
        .unwrap_or_default();
    let files = run::shown_files(&crate::landing::facts(&events).edited, &cwd);
    let due = change(&hub.inner, chat_id, |entry| {
        let Some(e) = entry.as_mut().filter(|e| e.run.phase == Phase::Waiting) else {
            return false;
        };
        e.run.add_files(&files);
        if e.run.request.is_empty() {
            e.run.request = request;
        }
        let due = free && !e.run.request.is_empty();
        if due {
            e.run.phase = Phase::Due;
        }
        due
    });
    if due {
        step(hub, chat_id, None);
    }
}

impl ChatHub {
    /// What the chat's QP button shows.
    pub fn qp(&self, chat_id: &str) -> QpView {
        lock(&self.inner.qp.chats).runs.get(chat_id).map(|e| e.run.view()).unwrap_or_default()
    }

    /// Whether the chat goes on by itself after its turn (more passes come),
    /// or is a fresh reviewer: no news for the user yet.
    pub fn qp_goes_on(&self, chat_id: &str) -> bool {
        self.inner.qp.goes_on(chat_id)
    }

    /// Switches the chat's quality pass on with this many passes, changes
    /// their number, or goes on with a run that stands still; `None`
    /// switches it off. Never refused: while the agent works (or before
    /// anything was asked) the passes start by themselves later.
    ///
    /// For the window's own thread: [`Self::qp`] says the new state at once,
    /// and whatever takes time (the store, reading the chat) happens on
    /// another one.
    pub fn set_qp(&self, chat_id: &str, passes: Option<u32>) {
        let free = !lock(&self.inner.qp.chats).busy.contains(chat_id);
        let Some(total) = passes else { return self.switch_qp_off(chat_id, free) };
        let (new, resumed) = change_now(&self.inner, chat_id, |entry| match entry {
            Some(e) if !matches!(e.run.phase, Phase::Done { .. }) => {
                let paused = matches!(e.run.phase, Phase::Paused(_));
                e.run.resume();
                e.run.set_total(total);
                (false, paused)
            }
            _ => {
                let run = Run { armed: !free, ..Run::new(total) };
                *entry = Some(Entry { run, ..Entry::default() });
                (true, false)
            }
        });
        let (hub, chat_id) = (self.clone(), chat_id.to_string());
        self.runtime.spawn_blocking(move || {
            keep(&hub.inner, &chat_id);
            if new {
                begin(&hub, &chat_id, free);
            } else if resumed {
                step(&hub, &chat_id, None);
            }
        });
    }

    fn switch_qp_off(&self, chat_id: &str, free: bool) {
        let (reviewer, held) = change_now(&self.inner, chat_id, |entry| {
            let Some(e) = entry else { return (None, false) };
            if !free && e.run.phase == Phase::Working {
                // The running pass finishes what it began; switched on
                // again before that, nothing is lost.
                e.run.phase = Phase::Paused(QpPause::SwitchedOff);
                return (None, false);
            }
            let left = (e.run.reviewer.take(), e.held && free);
            *entry = None;
            left
        });
        if let Some(reviewer) = reviewer {
            self.inner.qp.ask(Job::PutAway(reviewer));
        }
        let (hub, chat_id) = (self.clone(), chat_id.to_string());
        self.runtime.spawn_blocking(move || {
            keep(&hub.inner, &chat_id);
            if held {
                deliver(&hub.inner, &chat_id);
            }
        });
    }
}
