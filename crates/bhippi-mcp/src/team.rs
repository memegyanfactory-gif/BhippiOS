//! `subchat_team`: a chat hands Bhippi a task list and Bhippi runs it on the
//! chat's own sub-chats through [`bhippi_core::swarm`]: at most five at once,
//! in dependency order, one writer per file. A task counts as done only after a
//! check: the lead's own evidence, or (for `review` tasks) a second sub-chat that
//! did not do the work. Settings › Sub-chats › Team runs turns the tool on.
//!
//! There is no background thread: every call first reads the sub-chats and
//! moves the run on (finished turns, freed slots, next tasks).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use bhippi_core::is_settled;
use bhippi_core::subchats::SubChatWorkspace;
use bhippi_core::swarm::{
    Budget, Lease, MAX_AGENTS, MAX_LOCAL, Resource, Role, Status, Swarm, Task,
};
use bhippi_protocol::ChatStatus;
use serde_json::{Value, json};

use crate::chats::{ChatOps, SubChatArgs, TEAM_ROLES};
use crate::rpc::tool_def;

/// A worker or reviewer turn may run this long before its lease lapses.
const LEASE_MS: u64 = 6 * 60 * 60 * 1000;
/// Rough length of one task; anything above the scheduler's setup cost.
const ESTIMATE_MS: u64 = 10 * 60 * 1000;
/// How much of a worker's report the status shows.
const REPORT_CHARS: usize = 400;

pub fn tool() -> Value {
    tool_def(
        "subchat_team",
        "Run a task list on sub-chats: ≤5 at once, dependency order, one writer per file. \
         start, then status after subchat_wait; check a finished task with evidence.",
        json!({
            "action": { "type": "string", "enum": ["start", "status", "check", "stop"] },
            "tasks": { "type": "array", "items": { "type": "object", "properties": {
                "title": { "type": "string" },
                "brief": { "type": "string" },
                "after": { "type": "array", "items": { "type": "integer" } },
                "files": { "type": "array", "items": { "type": "string" } },
                "role": { "type": "string" },
                "review": { "type": "boolean" }
            } } },
            "task": { "type": "integer" },
            "ok": { "type": "boolean" },
            "evidence": { "type": "string" }
        }),
        &["action"],
    )
}

struct Spec {
    title: String,
    brief: String,
    label: &'static str,
    files: Vec<String>,
}

struct Live {
    lease: Lease,
    chat: String,
    review: bool,
    /// The worker's report once its turn ended, waiting for the lead's check.
    report: Option<String>,
}

struct Run {
    swarm: Swarm,
    started: Instant,
    specs: Vec<Spec>,
    /// Sub-chats this run started, `(id, planet name)`, reused when idle.
    pool: Vec<(String, String)>,
    live: Vec<Live>,
    /// The chat that did each task's work: it may not review it.
    worker: HashMap<usize, String>,
    /// Things to tell the lead once (spawn failures and the like).
    notes: Vec<String>,
}

impl Run {
    fn now(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn finished(&self) -> bool {
        let snap = self.swarm.snapshot();
        snap.stopped.is_some() || snap.tasks.iter().all(|t| terminal(t.status))
    }

    fn name<'a>(&'a self, chat: &'a str) -> &'a str {
        self.pool.iter().find(|(id, _)| id == chat).map_or(chat, |(_, name)| name.as_str())
    }
}

fn terminal(status: Status) -> bool {
    matches!(status, Status::Verified | Status::Failed | Status::Cancelled)
}

fn swarm_role(label: &str) -> Role {
    match label {
        "Coordinator" => Role::Lead,
        "Research" | "Browser" => Role::InterfaceReader,
        "Design" => Role::Designer,
        "Data" => Role::Data,
        "Mobile" => Role::Accessibility,
        "Integration" => Role::Integrator,
        "Review" => Role::Verifier,
        "Delivery" => Role::Delivery,
        _ => Role::Component,
    }
}

/// The team runs, one per lead chat.
#[derive(Default)]
pub struct Teams {
    runs: Mutex<HashMap<String, Run>>,
}

impl Teams {
    pub fn call(&self, ops: &dyn ChatOps, me: &str, args: &Value) -> Result<String, String> {
        let action = args.get("action").and_then(Value::as_str).unwrap_or_default();
        let mut runs = self.runs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match action {
            "start" => {
                if runs.get(me).is_some_and(|run| !run.finished()) {
                    return Err(
                        "A team run is already going. Call status, or stop it first.".into()
                    );
                }
                let run = start(me, args)?;
                runs.insert(me.to_string(), run);
            }
            "status" | "check" | "stop" => {
                let run = runs.get_mut(me).ok_or("No team run yet: start one with tasks.")?;
                pump(ops, me, run);
                if action == "check" {
                    check(run, args)?;
                } else if action == "stop" {
                    stop(ops, run);
                }
            }
            _ => return Err("action must be start, status, check or stop.".into()),
        }
        let run = runs.get_mut(me).expect("the run was just used");
        pump(ops, me, run);
        Ok(report(run))
    }
}

fn start(me: &str, args: &Value) -> Result<Run, String> {
    let list = args.get("tasks").and_then(Value::as_array).ok_or("start needs tasks.")?;
    if list.is_empty() || list.len() > MAX_AGENTS {
        return Err(format!("Give 1 to {MAX_AGENTS} tasks."));
    }
    let text = |t: &Value, key: &str| {
        t.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string()
    };
    let mut specs = Vec::new();
    let mut tasks = Vec::new();
    for (i, t) in list.iter().enumerate() {
        let title = text(t, "title");
        let brief = text(t, "brief");
        if title.is_empty() || brief.is_empty() {
            return Err(format!("Task {i} needs a title and a brief."));
        }
        let role = text(t, "role");
        let label = if role.is_empty() {
            "Code"
        } else {
            TEAM_ROLES.into_iter().find(|r| r.eq_ignore_ascii_case(&role)).ok_or_else(|| {
                format!("Task {i}: unknown role. Use one of: {}.", TEAM_ROLES.join(", "))
            })?
        };
        let review = t.get("review").and_then(Value::as_bool).unwrap_or(false);
        let files: Vec<String> = t
            .get("files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|f| f.trim().replace('\\', "/"))
            .filter(|f| !f.is_empty())
            .collect();
        let mut after = Vec::new();
        for d in t.get("after").and_then(Value::as_array).into_iter().flatten() {
            match d.as_u64().and_then(|d| usize::try_from(d).ok()) {
                Some(d) if d < i => after.push(d),
                _ => return Err(format!("Task {i}: after may only name earlier tasks.")),
            }
        }
        let proof = if review { "Independent review" } else { "Lead check with evidence" };
        let mut task = Task::new(title.clone(), swarm_role(label), proof);
        task.dependencies = after;
        task.resources = files.iter().cloned().map(Resource::File).collect();
        task.consequential = review;
        task.estimate_ms = ESTIMATE_MS;
        task.lease_ms = LEASE_MS;
        task.per_attempt = Budget { calls: 1, micros: 1 };
        task.budget = Budget { calls: 6, micros: 6 };
        tasks.push(task);
        specs.push(Spec { title, brief, label, files });
    }
    let calls = u64::try_from(tasks.len()).unwrap_or(1) * 8;
    let swarm = Swarm::new("project", me, tasks, Budget { calls, micros: calls }).map_err(|e| {
        use bhippi_core::swarm::Error;
        match e {
            Error::DuplicateOutput(i) => format!("Task {i} has the same title as an earlier one."),
            Error::InvalidTask(i) => format!("Task {i} is not valid."),
            _ => "The task list is not valid.".into(),
        }
    })?;
    Ok(Run {
        swarm,
        started: Instant::now(),
        specs,
        pool: Vec::new(),
        live: Vec::new(),
        worker: HashMap::new(),
        notes: Vec::new(),
    })
}

/// Reads the sub-chats, records finished turns, then starts what may start.
fn pump(ops: &dyn ChatOps, me: &str, run: &mut Run) {
    let now = run.now();
    // Turns that ended.
    let mut keep = Vec::new();
    for mut live in std::mem::take(&mut run.live) {
        if live.lease.cancelled() {
            continue;
        }
        if live.report.is_some() {
            keep.push(live);
            continue;
        }
        let chat = match ops.chat(&live.chat) {
            Ok(chat) => chat,
            Err(_) => {
                let _ = run.swarm.fail(&live.lease, "Its sub-chat is gone.", now);
                run.pool.retain(|(id, _)| *id != live.chat);
                continue;
            }
        };
        if !is_settled(chat.status) {
            keep.push(live);
            continue;
        }
        let reply = ops.result(&live.chat).ok().and_then(|(_, reply)| reply).unwrap_or_default();
        ops.collect(&live.chat);
        let task = live.lease.task;
        if chat.status == ChatStatus::Error {
            let _ =
                run.swarm.fail(&live.lease, &format!("{} stopped with an error.", chat.name), now);
        } else if live.review {
            let verdict = reply.trim_start();
            if verdict.starts_with("VERIFIED") {
                let _ = run.swarm.verify(&live.lease, verdict, now);
            } else {
                let reason = verdict.lines().next().unwrap_or("No verdict.").trim();
                let _ = run.swarm.fail(&live.lease, &format!("Review: {reason}"), now);
            }
        } else if run.swarm.snapshot().tasks[task].spec.consequential {
            let _ = run.swarm.submit(&live.lease, &reply, "", now);
        } else {
            live.report = Some(reply);
            keep.push(live);
        }
    }
    run.live = keep;
    if ops.tree_budget(me).is_reached() {
        run.swarm.cancel("The sub-chat budget is reached.", now);
    }
    // Free slots: the five-helper limit across all of my sub-chats, and the
    // open sub-chat limit for new ones; idle chats of this run are reused.
    let settings = ops.subchat_settings();
    let children = ops.subchats(me);
    let mine = |id: &str| run.pool.iter().any(|(p, _)| p == id);
    let busy_other = children
        .iter()
        .filter(|e| e.depth == 1 && !is_settled(e.chat.status) && !mine(&e.chat.id))
        .count();
    let open = children
        .iter()
        .filter(|e| e.depth == 1 && (!is_settled(e.chat.status) || mine(&e.chat.id)))
        .count();
    let spawnable = if settings.enabled { settings.max_children.saturating_sub(open) } else { 0 };
    let idle = idle_pool(ops, run).len();
    let capacity = MAX_LOCAL
        .saturating_sub(busy_other)
        .min(run.live.len() + idle + spawnable)
        .max(run.live.len());
    run.swarm.set_capacity(capacity, now);
    for lease in run.swarm.dispatch(now) {
        let review = run.swarm.snapshot().tasks[lease.task].status == Status::Reviewing;
        let brief = brief(run, &lease, review);
        let label = if review { "Review" } else { run.specs[lease.task].label };
        let worker = run.worker.get(&lease.task).cloned();
        let reuse =
            idle_pool(ops, run).into_iter().find(|id| !review || Some(id) != worker.as_ref());
        let chat = match reuse {
            Some(id) => ops.send(&id, &brief).map(|_| id),
            None => ops
                .spawn_subchat(
                    me,
                    SubChatArgs {
                        brief,
                        agent: None,
                        model: None,
                        effort: None,
                        mode: None,
                        workspace: SubChatWorkspace::Shared,
                        account: None,
                    },
                )
                .map(|chat| {
                    run.pool.push((chat.id.clone(), chat.name));
                    chat.id
                }),
        };
        match chat {
            Ok(id) => {
                ops.set_team_role(&id, label);
                if !review {
                    run.worker.insert(lease.task, id.clone());
                }
                run.live.push(Live { lease, chat: id, review, report: None });
            }
            Err(err) => {
                run.notes.push(format!("Task {} could not start: {err}", lease.task));
                let _ = run.swarm.fail(&lease, "Its sub-chat could not start.", now);
            }
        }
    }
}

/// This run's sub-chats that are between turns and hold no task.
fn idle_pool(ops: &dyn ChatOps, run: &Run) -> Vec<String> {
    run.pool
        .iter()
        .map(|(id, _)| id)
        .filter(|id| !run.live.iter().any(|l| &l.chat == *id))
        .filter(|id| ops.chat(id).is_ok_and(|c| is_settled(c.status)))
        .cloned()
        .collect()
}

fn brief(run: &Run, lease: &Lease, review: bool) -> String {
    let spec = &run.specs[lease.task];
    let files = if spec.files.is_empty() {
        String::new()
    } else {
        format!("\nOnly you may change these files now: {}.", spec.files.join(", "))
    };
    if review {
        let report = lease.candidate.as_deref().unwrap_or("(no report)");
        format!(
            "Team review, task {}: {}\nAnother sub-chat did this work:\n{}\nIts report:\n{}\n\n\
             Check it yourself (read the files, run the checks); change nothing. Start your \
             reply with VERIFIED: and the evidence, or FAILED: and the reason.",
            lease.task, spec.title, spec.brief, report
        )
    } else {
        format!(
            "Team task {}: {}\n{}{files}\n\nDo only this task. End with a short report: what \
             you changed and how you checked it.",
            lease.task, spec.title, spec.brief
        )
    }
}

fn check(run: &mut Run, args: &Value) -> Result<(), String> {
    let task = args
        .get("task")
        .and_then(Value::as_u64)
        .and_then(|t| usize::try_from(t).ok())
        .ok_or("check needs task.")?;
    let ok = args.get("ok").and_then(Value::as_bool).ok_or("check needs ok.")?;
    let evidence = args.get("evidence").and_then(Value::as_str).unwrap_or_default().trim();
    if evidence.is_empty() {
        return Err("check needs evidence: what you ran or read, and what it showed.".into());
    }
    let index = run
        .live
        .iter()
        .position(|l| l.lease.task == task && l.report.is_some())
        .ok_or_else(|| format!("Task {task} is not waiting for a check."))?;
    let live = run.live.remove(index);
    let now = run.now();
    let report = live.report.unwrap_or_default();
    let output = if report.trim().is_empty() { "(no report)" } else { report.as_str() };
    let done = if ok {
        run.swarm.submit(&live.lease, output, evidence, now)
    } else {
        run.swarm.fail(&live.lease, &format!("Check failed: {evidence}"), now)
    };
    done.map_err(|_| format!("Task {task} changed meanwhile; call status."))
}

fn stop(ops: &dyn ChatOps, run: &mut Run) {
    let now = run.now();
    run.swarm.cancel("Stopped by the lead.", now);
    for live in std::mem::take(&mut run.live) {
        if live.report.is_none() {
            ops.interrupt(&live.chat);
        }
    }
}

fn report(run: &mut Run) -> String {
    let snap = run.swarm.snapshot();
    let count = |s: Status| snap.tasks.iter().filter(|t| t.status == s).count();
    let checks = run.live.iter().filter(|l| l.report.is_some()).count();
    let running = run.live.len() - checks;
    let mut out = format!(
        "Team run: {} of {} verified, {running} running, {checks} waiting for your check, {} \
         failed, {} cancelled. At most {MAX_LOCAL} at once (peak {}).",
        count(Status::Verified),
        snap.tasks.len(),
        count(Status::Failed),
        count(Status::Cancelled),
        snap.peak,
    );
    if let Some(why) = &snap.stopped {
        out.push_str(&format!(" Stopped: {why}"));
    }
    for note in run.notes.drain(..) {
        out.push_str(&format!("\n{note}"));
    }
    for t in &snap.tasks {
        let live = run.live.iter().find(|l| l.lease.task == t.id);
        let line = match (t.status, live) {
            (_, Some(l)) if l.report.is_some() => {
                let report: String =
                    l.report.as_deref().unwrap_or_default().chars().take(REPORT_CHARS).collect();
                format!(
                    "waiting for your check ({} finished). Report: {}",
                    run.name(&l.chat),
                    report.trim()
                )
            }
            (Status::Working, Some(l)) => format!("working in {}", run.name(&l.chat)),
            (Status::Reviewing, Some(l)) => format!("being reviewed by {}", run.name(&l.chat)),
            (Status::AwaitingReview, _) => "waiting for a reviewer".into(),
            (Status::Verified, _) => {
                let by = run.worker.get(&t.id).map(|c| run.name(c).to_string());
                format!("verified{}", by.map(|n| format!(" ({n})")).unwrap_or_default())
            }
            (Status::Failed, _) | (Status::Cancelled, _) => format!(
                "{} — {}",
                if t.status == Status::Failed { "failed" } else { "cancelled" },
                t.reason.as_deref().unwrap_or("no reason given")
            ),
            _ => match &t.reason {
                Some(why) => format!("waiting: {why}"),
                None => "waiting".into(),
            },
        };
        out.push_str(&format!("\n#{} {} — {line}", t.id, run.specs[t.id].title));
    }
    if checks > 0 {
        out.push_str(
            "\nCheck each finished task yourself, then call subchat_team action check with \
             task, ok and evidence.",
        );
    } else if running > 0 {
        out.push_str("\nWait with subchat_wait, then call status.");
    }
    out
}
