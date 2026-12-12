//! Local scheduling only. The host supplies unique run IDs, canonical resource IDs,
//! trusted capability grants, monotonic milliseconds and independent readbacks.
//! Serialize calls through one owner. Intersect limits with available machine-wide
//! capacity and acquire the desktop controller's global permit before actual input.
//! Stage edits per lease and publish only accepted generations. Never execute a
//! replacement until the cancelled worker has stopped accessing its resources.

use std::collections::BTreeSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub const MAX_AGENTS: usize = 50;
pub const MAX_LOCAL: usize = 5;
pub const CARGO_BUILD_JOBS: usize = 3;
pub const WAVES_REASON: &str = "External execution is disabled. Local capacity is at most five.";

pub type TaskId = usize; // zero-based index in the immutable plan
pub type AgentId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    WorkspaceResolver,
    InterfaceReader,
    VisualReader,
    RoutePlanner,
    Verifier,
    Lead,
    Integrator,
    Designer,
    Component,
    Data,
    Accessibility,
    Delivery,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Resource {
    Physical,
    File(String),
    /// Half-open byte interval on the agreed base revision.
    Region(String, u64, u64),
    Document(String),
    BrowserTab(String),
    Device(String),
    SceneAsset(String),
    Terminal(String),
}

impl Resource {
    fn valid(&self) -> bool {
        match self {
            Self::Physical => true,
            Self::Region(id, start, end) => !id.trim().is_empty() && start < end,
            Self::File(id)
            | Self::Document(id)
            | Self::BrowserTab(id)
            | Self::Device(id)
            | Self::SceneAsset(id)
            | Self::Terminal(id) => !id.trim().is_empty(),
        }
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        use Resource::*;
        match (self, other) {
            (File(a), Region(b, ..)) | (Region(a, ..), File(b)) => a == b,
            (Region(a, l, r), Region(b, x, y)) => a == b && l < y && x < r,
            _ => self == other,
        }
    }
}

/// All dimensions are upper bounds. Charge the full reservation before issuing
/// a lease, even on disconnect. Hosts must enforce it at the provider boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub calls: u64,
    pub micros: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Self { calls: 128, micros: 1_280_000 }
    }
}

impl Budget {
    fn covers(self, cost: Self) -> bool {
        self.calls >= cost.calls && self.micros >= cost.micros
    }

    fn debit(&mut self, cost: Self) {
        self.calls -= cost.calls;
        self.micros -= cost.micros;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    pub role: Role,
    pub tool: String,
    pub surface: String,
    pub precondition: String,
    pub verification: String,
    pub provider: String,
    pub context: String,
}

impl Capability {
    fn valid(&self) -> bool {
        [
            &self.tool,
            &self.surface,
            &self.precondition,
            &self.verification,
            &self.provider,
            &self.context,
        ]
        .iter()
        .all(|s| !s.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub skills: Vec<Capability>,
    pub performance: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    Exact(AgentId),
    Scored(AgentId),
    NeedsPlanner,
    Abstain,
}

/// Only interchangeable workers may tie. Target ambiguity always stops routing.
/// Additional roles require explicit grants with matching safety constraints.
pub fn assign<'a>(
    need: &Capability,
    unique_target: bool,
    candidates: impl IntoIterator<Item = (AgentId, &'a Profile)>,
) -> Match {
    if !unique_target || !need.valid() {
        return Match::Abstain;
    }
    let best = candidates
        .into_iter()
        .filter_map(|(id, p)| {
            let rank = p
                .skills
                .iter()
                .filter(|s| {
                    s.role == need.role
                        && s.tool == need.tool
                        && s.surface == need.surface
                        && s.precondition == need.precondition
                        && s.verification == need.verification
                        && (s.provider == need.provider || s.provider == "*")
                        && (s.context == need.context || s.context == "*")
                })
                .map(|s| (s.provider == need.provider) as u8 + (s.context == need.context) as u8)
                .max()?;
            Some((rank, p.performance, std::cmp::Reverse(id)))
        })
        .max();
    match best {
        Some((2, _, id)) => Match::Exact(id.0),
        Some((_, _, id)) => Match::Scored(id.0),
        None => Match::NeedsPlanner,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub output: String,
    pub need: Capability,
    pub dependencies: Vec<TaskId>,
    pub resources: Vec<Resource>,
    pub estimate_ms: u64,
    pub deadline_ms: u64,
    pub lease_ms: u64,
    pub per_attempt: Budget,
    pub budget: Budget,
    pub retries: u16,
    pub external_effect: bool,
    pub unique_target: bool,
    pub consequential: bool,
}

impl Task {
    pub fn new(output: impl Into<String>, role: Role, proof: impl Into<String>) -> Self {
        Self {
            output: output.into(),
            need: Capability {
                role,
                tool: "workspace".into(),
                surface: "editor".into(),
                precondition: "Authorized scope and current revision".into(),
                verification: proof.into(),
                provider: "local".into(),
                context: "project".into(),
            },
            dependencies: vec![],
            resources: vec![],
            estimate_ms: 10_000,
            deadline_ms: u64::MAX,
            lease_ms: 60_000,
            per_attempt: Budget { calls: 1, micros: 10_000 },
            budget: Budget { calls: 4, micros: 40_000 },
            retries: 1,
            external_effect: false,
            unique_target: true,
            consequential: false,
        }
    }

    fn review(&self) -> Capability {
        Capability { role: Role::Verifier, tool: "readback".into(), ..self.need.clone() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Working,
    AwaitingReview,
    Reviewing,
    Verified,
    Failed,
    Cancelled,
}

impl Status {
    fn active(self) -> bool {
        matches!(self, Self::Working | Self::Reviewing)
    }
    fn terminal(self) -> bool {
        matches!(self, Self::Verified | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidPlan,
    InvalidTask(TaskId),
    DuplicateOutput(TaskId),
    Stale,
    MissingEvidence,
}

#[derive(Debug, Clone)]
pub struct Lease {
    pub project: String,
    pub run: String,
    pub task: TaskId,
    pub agent: AgentId,
    pub generation: u64,
    pub expires_ms: u64,
    pub capability: Capability,
    pub resources: Vec<Resource>,
    pub budget: Budget,
    pub checkpoint: Option<String>,
    pub candidate: Option<String>,
    cancelled: Arc<AtomicBool>,
}

impl Lease {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone)]
pub struct TaskState {
    pub id: TaskId,
    pub spec: Task,
    pub owner: Option<AgentId>,
    pub verifier: Option<AgentId>,
    pub status: Status,
    pub updated_ms: u64,
    pub remaining: Budget,
    pub attempts: u32,
    pub review_attempts: u32,
    pub critical_ms: u64,
    pub checkpoint: Option<String>,
    pub output: Option<String>,
    pub evidence: Option<String>,
    pub reason: Option<String>,
    pub lease: Option<Lease>,
}

#[derive(Debug, Clone)]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    pub parent: Option<AgentId>,
    pub role: Role,
    pub task: Option<TaskId>,
    pub profile: Profile,
    pub updated_ms: u64,
    pub status: Status,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub project: String,
    pub run: String,
    pub agents: Vec<Agent>,
    pub tasks: Vec<TaskState>,
    pub assigned: usize,
    pub working: usize,
    pub waiting: usize,
    pub verified: usize,
    pub physical_owner: Option<AgentId>,
    pub remaining: Budget,
    pub stopped: Option<String>,
    pub limit: usize,
    pub peak: usize,
    pub waves_reason: &'static str,
}

pub struct Swarm {
    project: String,
    run: String,
    agents: Vec<Agent>,
    tasks: Vec<TaskState>,
    remaining: Budget,
    now: u64,
    generation: u64,
    stopped: Option<String>,
    capacity: usize,
    limit: usize,
    expand_at: u64,
    peak: usize,
    setup_ms: u64,
}

impl Swarm {
    pub fn website(
        project: impl Into<String>,
        run: impl Into<String>,
        budget: Budget,
    ) -> Result<Self, Error> {
        Self::new(project, run, website_tasks(), budget)
    }

    /// Supply one task per unique output in topological order. Duplicate keys
    /// are rejected before any work can start, preserving dependency indices.
    pub fn new(
        project: impl Into<String>,
        run: impl Into<String>,
        mut tasks: Vec<Task>,
        budget: Budget,
    ) -> Result<Self, Error> {
        let project = project.into();
        let run = run.into();
        if tasks.is_empty() || project.trim().is_empty() || run.trim().is_empty() {
            return Err(Error::InvalidPlan);
        }
        let mut outputs = BTreeSet::new();
        let mut skills = Vec::new();
        for (id, t) in tasks.iter_mut().enumerate() {
            if t.output.trim().is_empty()
                || !t.need.valid()
                || t.lease_ms == 0
                || t.estimate_ms == 0
                || t.dependencies.iter().any(|&d| d >= id)
                || t.resources.iter().any(|r| !r.valid())
            {
                return Err(Error::InvalidTask(id));
            }
            if !outputs.insert(t.output.trim().to_owned()) {
                return Err(Error::DuplicateOutput(id));
            }
            t.dependencies.sort_unstable();
            t.dependencies.dedup();
            t.resources.sort();
            t.resources.dedup();
            if t.resources.contains(&Resource::Physical) {
                t.external_effect = true;
            }
            if t.consequential
                && (t.per_attempt.calls > u64::MAX / 2 || t.per_attempt.micros > u64::MAX / 2)
            {
                return Err(Error::InvalidTask(id));
            }
            if t.consequential && !skills.contains(&t.review()) {
                skills.push(t.review());
            }
        }
        let count = tasks
            .len()
            .clamp(if tasks.iter().any(|t| t.consequential) { 2 } else { 1 }, MAX_AGENTS);
        let agents = (0..count)
            .map(|id| Agent {
                id,
                name: format!("A{:02}", id + 1),
                parent: (id != 0).then_some(0),
                role: tasks.get(id).map_or(Role::Verifier, |t| t.need.role),
                task: tasks.get(id).map(|_| id),
                // A slot can cover its later waves and independent readbacks.
                profile: Profile {
                    skills: skills
                        .iter()
                        .cloned()
                        .chain(tasks.iter().skip(id).step_by(count).map(|t| t.need.clone()))
                        .collect(),
                    performance: 0,
                },
                updated_ms: 0,
                status: Status::Waiting,
            })
            .collect();
        let mut tasks: Vec<_> = tasks
            .into_iter()
            .enumerate()
            .map(|(id, spec)| TaskState {
                id,
                owner: (id < count).then_some(id),
                verifier: None,
                status: Status::Waiting,
                updated_ms: 0,
                remaining: spec.budget,
                attempts: 0,
                review_attempts: 0,
                critical_ms: spec.estimate_ms,
                checkpoint: None,
                output: None,
                evidence: None,
                reason: None,
                lease: None,
                spec,
            })
            .collect();
        for id in (0..tasks.len()).rev() {
            let (before, after) = tasks.split_at_mut(id);
            for &d in &after[0].spec.dependencies {
                let parent = &mut before[d];
                parent.critical_ms = parent
                    .critical_ms
                    .max(parent.spec.estimate_ms.saturating_add(after[0].critical_ms));
            }
        }
        Ok(Self {
            project,
            run,
            agents,
            tasks,
            remaining: budget,
            now: 0,
            generation: 0,
            stopped: None,
            capacity: MAX_LOCAL,
            limit: 1,
            expand_at: 0,
            peak: 0,
            setup_ms: 500,
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        let working = self.tasks.iter().filter(|t| t.status.active()).count();
        Snapshot {
            project: self.project.clone(),
            run: self.run.clone(),
            agents: self.agents.clone(),
            tasks: self.tasks.clone(),
            assigned: self.agents.len(),
            working,
            waiting: self
                .tasks
                .iter()
                .filter(|t| !t.status.active() && !t.status.terminal())
                .count(),
            verified: self.tasks.iter().filter(|t| t.status == Status::Verified).count(),
            physical_owner: self
                .tasks
                .iter()
                .filter_map(|t| t.lease.as_ref())
                .find(|l| l.resources.contains(&Resource::Physical))
                .map(|l| l.agent),
            remaining: self.remaining,
            stopped: self.stopped.clone(),
            limit: self.limit,
            peak: self.peak,
            waves_reason: WAVES_REASON,
        }
    }

    pub fn set_profile(&mut self, id: AgentId, profile: Profile) -> Result<(), Error> {
        let agent = self.agents.get_mut(id).ok_or(Error::InvalidPlan)?;
        if agent.status.active() {
            return Err(Error::InvalidPlan);
        }
        agent.profile = profile;
        Ok(())
    }

    /// Supply the minimum of free provider, governor and project slots,
    /// including this run's current leases. Shrinking revokes excess leases.
    pub fn set_capacity(&mut self, slots: usize, now_ms: u64) {
        self.tick(now_ms);
        self.capacity = slots.min(MAX_LOCAL);
        self.limit = self.limit.min(self.capacity);
        let excess: Vec<_> = self
            .tasks
            .iter()
            .filter(|t| t.status.active())
            .skip(self.capacity)
            .map(|t| t.id)
            .collect();
        for id in excess {
            self.interrupt(id, "Local capacity was reduced.");
        }
        self.propagate();
    }

    pub fn set_setup_ms(&mut self, setup_coordination_and_review_ms: u64) {
        self.setup_ms = setup_coordination_and_review_ms;
    }

    /// Called by the trusted resolver after disambiguation. Never changes the
    /// approved resource set or authorizes an in-flight target change.
    pub fn resolve_target(&mut self, id: TaskId, now_ms: u64) -> Result<(), Error> {
        self.tick(now_ms);
        let t = self.tasks.get_mut(id).ok_or(Error::InvalidTask(id))?;
        if t.status != Status::Waiting {
            return Err(Error::Stale);
        }
        t.spec.unique_target = true;
        t.updated_ms = self.now;
        t.reason = None;
        Ok(())
    }

    pub fn restrict_budget(&mut self, available: Budget, now_ms: u64) {
        self.tick(now_ms);
        self.remaining.calls = self.remaining.calls.min(available.calls);
        self.remaining.micros = self.remaining.micros.min(available.micros);
        if self.remaining.calls == 0 && self.remaining.micros == 0 {
            self.cancel("Shared budget exhausted.", now_ms);
        }
    }

    fn transition(&mut self, id: TaskId, status: Status, reason: Option<String>) {
        let t = &mut self.tasks[id];
        if let Some(l) = t.lease.take() {
            l.cancelled.store(true, Ordering::Release);
            let a = &mut self.agents[l.agent];
            a.status = status;
            a.updated_ms = self.now;
        }
        t.status = status;
        t.reason = reason;
        t.updated_ms = self.now;
        for a in &mut self.agents {
            if a.task == Some(id) && !a.status.active() {
                a.status = status;
                a.updated_ms = self.now;
            }
        }
    }

    fn propagate(&mut self) {
        for id in 0..self.tasks.len() {
            let t = &self.tasks[id];
            if !t.status.terminal()
                && t.spec
                    .dependencies
                    .iter()
                    .any(|&d| matches!(self.tasks[d].status, Status::Failed | Status::Cancelled))
            {
                self.transition(
                    id,
                    Status::Cancelled,
                    Some("A prerequisite did not verify.".into()),
                );
            }
        }
    }

    fn interrupt(&mut self, id: TaskId, reason: &str) {
        let t = &self.tasks[id];
        let next = if t.status == Status::Reviewing {
            if t.review_attempts <= u32::from(t.spec.retries) {
                Status::AwaitingReview
            } else {
                Status::Failed
            }
        } else if !t.spec.external_effect && t.attempts <= u32::from(t.spec.retries) {
            Status::Waiting
        } else {
            Status::Failed
        };
        self.transition(id, next, Some(reason.into()));
    }

    pub fn tick(&mut self, now_ms: u64) {
        self.now = self.now.max(now_ms);
        for id in 0..self.tasks.len() {
            let t = &self.tasks[id];
            if t.status.terminal() {
                continue;
            }
            if self.now >= t.spec.deadline_ms {
                self.transition(id, Status::Failed, Some("Task deadline expired.".into()));
            } else if t.lease.as_ref().is_some_and(|l| self.now >= l.expires_ms) {
                self.interrupt(id, "Worker lease expired.");
            }
        }
        self.propagate();
    }

    pub fn cancel(&mut self, reason: &str, now_ms: u64) {
        self.now = self.now.max(now_ms);
        self.stopped.get_or_insert_with(|| reason.to_owned());
        for id in 0..self.tasks.len() {
            if !self.tasks[id].status.terminal() {
                self.transition(id, Status::Cancelled, Some(reason.into()));
            }
        }
    }

    pub fn cancel_task(&mut self, id: TaskId, now_ms: u64) -> Result<(), Error> {
        self.tick(now_ms);
        let t = self.tasks.get(id).ok_or(Error::InvalidTask(id))?;
        if !t.status.terminal() {
            self.transition(id, Status::Cancelled, Some("Task cancelled.".into()));
            self.propagate();
        }
        Ok(())
    }

    fn validate(&mut self, l: &Lease, now_ms: u64) -> Result<TaskId, Error> {
        self.tick(now_ms);
        let live = self.tasks.get(l.task).and_then(|t| t.lease.as_ref()).ok_or(Error::Stale)?;
        if live.generation != l.generation
            || live.agent != l.agent
            || live.run != l.run
            || live.project != l.project
            || !Arc::ptr_eq(&live.cancelled, &l.cancelled)
        {
            return Err(Error::Stale);
        }
        Ok(l.task)
    }

    pub fn disconnect(&mut self, l: &Lease, now_ms: u64) -> Result<(), Error> {
        let id = self.validate(l, now_ms)?;
        self.interrupt(id, "Worker disconnected.");
        self.set_capacity(self.capacity.min(1), now_ms);
        Ok(())
    }

    pub fn fail(&mut self, l: &Lease, reason: &str, now_ms: u64) -> Result<(), Error> {
        let id = self.validate(l, now_ms)?;
        if self.tasks[id].status == Status::Reviewing {
            self.transition(id, Status::Failed, Some(reason.into()));
        } else {
            self.interrupt(id, reason);
        }
        self.propagate();
        Ok(())
    }

    /// Accept only a reference to an immutable, independently verified checkpoint.
    pub fn checkpoint(&mut self, l: &Lease, reference: &str, now_ms: u64) -> Result<(), Error> {
        let id = self.validate(l, now_ms)?;
        if self.tasks[id].status != Status::Working || reference.trim().is_empty() {
            return Err(Error::MissingEvidence);
        }
        self.tasks[id].checkpoint = Some(reference.into());
        self.tasks[id].updated_ms = self.now;
        Ok(())
    }

    /// Submit a staged artifact. Consequential work requires a separate review
    /// lease. For other outputs the host supplies a trusted local readback.
    pub fn submit(
        &mut self,
        l: &Lease,
        output: &str,
        readback: &str,
        now_ms: u64,
    ) -> Result<(), Error> {
        let id = self.validate(l, now_ms)?;
        let t = &mut self.tasks[id];
        if t.status != Status::Working
            || output.trim().is_empty()
            || (!t.spec.consequential && readback.trim().is_empty())
        {
            return Err(Error::MissingEvidence);
        }
        t.output = Some(output.into());
        if t.spec.consequential {
            self.transition(id, Status::AwaitingReview, None);
        } else {
            t.evidence = Some(readback.into());
            self.transition(id, Status::Verified, None);
        }
        Ok(())
    }

    pub fn verify(&mut self, l: &Lease, evidence: &str, now_ms: u64) -> Result<(), Error> {
        let id = self.validate(l, now_ms)?;
        let t = &mut self.tasks[id];
        if t.status != Status::Reviewing || t.owner == Some(l.agent) || evidence.trim().is_empty() {
            return Err(Error::MissingEvidence);
        }
        t.evidence = Some(evidence.into());
        self.transition(id, Status::Verified, None);
        Ok(())
    }

    /// Re-evaluate dependencies, rank the longest remaining chains, then claim
    /// all exclusive resources together. Review leases have first priority.
    pub fn dispatch(&mut self, now_ms: u64) -> Vec<Lease> {
        self.tick(now_ms);
        if self.stopped.is_some() || self.capacity == 0 {
            return vec![];
        }
        let mut ready: Vec<_> = self
            .tasks
            .iter()
            .filter(|t| {
                !t.status.terminal()
                    && !t.status.active()
                    && t.spec.dependencies.iter().all(|&d| self.tasks[d].status == Status::Verified)
            })
            .map(|t| t.id)
            .collect();
        ready.sort_by_key(|&id| {
            let t = &self.tasks[id];
            (t.status != Status::AwaitingReview, std::cmp::Reverse(t.critical_ms), id)
        });
        let mut running = self.tasks.iter().filter(|t| t.status.active()).count();
        let worthwhile = ready
            .iter()
            .filter(|&&id| {
                let t = &self.tasks[id];
                t.spec.estimate_ms > self.setup_ms || t.status == Status::AwaitingReview
            })
            .count();
        let target = (running + worthwhile).max(1).min(self.capacity);
        if target <= self.limit || self.now >= self.expand_at || self.limit == 0 {
            if target > self.limit {
                self.expand_at = self.now.saturating_add(1_000);
            }
            self.limit = target;
        }
        let mut leases = vec![];
        let mut over_budget = false;
        for id in ready {
            if running >= self.limit {
                break;
            }
            let t = &self.tasks[id];
            let review = t.status == Status::AwaitingReview;
            let need = if review { t.spec.review() } else { t.spec.need.clone() };
            let cost = t.spec.per_attempt;
            let mut required = cost;
            if !review && t.spec.consequential {
                required.calls = cost.calls.saturating_mul(2);
                required.micros = cost.micros.saturating_mul(2);
            }
            if !t.remaining.covers(required) {
                self.transition(id, Status::Failed, Some("Task budget exhausted.".into()));
                continue;
            }
            // Hold one review reservation per outstanding consequential output.
            let mut available = self.remaining;
            for other in &self.tasks {
                if other.id != id
                    && other.spec.consequential
                    && matches!(other.status, Status::Working | Status::AwaitingReview)
                {
                    available.calls = available.calls.saturating_sub(other.spec.per_attempt.calls);
                    available.micros =
                        available.micros.saturating_sub(other.spec.per_attempt.micros);
                }
            }
            if !available.covers(required) {
                over_budget = true;
                self.tasks[id].reason = Some("Insufficient unreserved budget.".into());
                continue;
            }
            if self.tasks.iter().any(|other| {
                other.id != id
                    && (other.status.active() || other.status == Status::AwaitingReview)
                    && other
                        .spec
                        .resources
                        .iter()
                        .any(|r| t.spec.resources.iter().any(|s| r.overlaps(s)))
            }) {
                self.tasks[id].reason = Some("Waiting for an exclusive resource.".into());
                continue;
            }
            let eligible = self
                .agents
                .iter()
                .filter(|a| !a.status.active() && (!review || Some(a.id) != t.owner));
            let preferred = if review { t.verifier } else { t.owner };
            let candidates = eligible.map(|a| (a.id, &a.profile));
            let choice = assign(
                &need,
                t.spec.unique_target,
                candidates.clone().filter(|(id, _)| Some(*id) == preferred),
            );
            let choice = if matches!(choice, Match::Exact(_)) {
                choice
            } else {
                assign(&need, t.spec.unique_target, candidates)
            };
            let agent = match choice {
                Match::Exact(a) | Match::Scored(a) => a,
                Match::Abstain => {
                    self.tasks[id].reason = Some("Target is ambiguous.".into());
                    continue;
                }
                Match::NeedsPlanner => {
                    self.tasks[id].reason = Some("No eligible worker is available.".into());
                    continue;
                }
            };
            self.generation += 1;
            let lease = Lease {
                project: self.project.clone(),
                run: self.run.clone(),
                task: id,
                agent,
                generation: self.generation,
                capability: need,
                budget: cost,
                expires_ms: self.now.saturating_add(t.spec.lease_ms).min(t.spec.deadline_ms),
                resources: t
                    .spec
                    .resources
                    .iter()
                    .filter(|r| !review || **r != Resource::Physical)
                    .cloned()
                    .collect(),
                checkpoint: t.checkpoint.clone(),
                candidate: t.output.clone(),
                cancelled: Arc::new(AtomicBool::new(false)),
            };
            let t = &mut self.tasks[id];
            t.remaining.debit(cost);
            self.remaining.debit(cost);
            if review {
                t.review_attempts += 1;
                t.verifier = Some(agent);
                t.status = Status::Reviewing;
            } else {
                t.owner = Some(agent);
                t.attempts += 1;
                t.status = Status::Working;
            }
            t.reason = None;
            t.updated_ms = self.now;
            t.lease = Some(lease.clone());
            let a = &mut self.agents[agent];
            a.task = Some(id);
            a.status = t.status;
            a.role = lease.capability.role;
            a.updated_ms = self.now;
            leases.push(lease);
            running += 1;
            self.peak = self.peak.max(running);
        }
        self.propagate();
        if running == 0 && over_budget {
            self.cancel("Shared budget cannot fund pending work.", now_ms);
        }
        leases
    }
}

impl Drop for Swarm {
    fn drop(&mut self) {
        for l in self.tasks.iter().filter_map(|t| t.lease.as_ref()) {
            l.cancelled.store(true, Ordering::Release);
        }
    }
}

/// The dashboard plan in dependency order. Resource names are logical adapter
/// keys. Bind them to approved project targets before executing real work.
pub fn website_tasks() -> Vec<Task> {
    use Role::*;
    let mut tasks = Vec::with_capacity(32);
    let mut add = |name: &str,
                   role: Role,
                   dependencies: Vec<TaskId>,
                   proof: &str,
                   tool: &str,
                   surface: &str,
                   resource: Resource| {
        let mut t = Task::new(name, role, proof);
        t.dependencies = dependencies;
        t.need.tool = tool.into();
        t.need.surface = surface.into();
        t.resources.push(resource);
        t.consequential = matches!(role, Integrator | Delivery);
        tasks.push(t);
    };
    let file = |name: &str| Resource::File(format!("dashboard/{name}"));
    add(
        "Ownership and dependency graph",
        Lead,
        vec![],
        "Each output has an owner and conflict policy",
        "plan",
        "workspace",
        file("plan"),
    );
    for name in ["Layout", "Tokens", "Typography", "Interaction states"] {
        add(
            name,
            Designer,
            vec![0],
            "Visual review at agreed widths",
            "design",
            "editor",
            file(name),
        );
    }
    for name in ["Schema", "Adapters", "Fixtures", "Validation", "Error handling"] {
        add(
            name,
            Data,
            if name == "Schema" { vec![0] } else { vec![5] },
            "Passing data contract and failure cases",
            "edit",
            "editor",
            file(name),
        );
    }
    for name in
        ["Navigation", "Header", "Filters", "Cards", "Chart", "Table", "Details panel", "Settings"]
    {
        add(
            name,
            Component,
            (1..=5).collect(),
            "Passing component tests and visible preview",
            "edit",
            "editor",
            file(name),
        );
    }
    add(
        "Integrate dashboard",
        Integrator,
        (1..18).collect(),
        "Verified merge and refreshed browser revision",
        "merge",
        "workspace",
        file("entry"),
    );
    for name in ["Phone", "Tablet", "Keyboard", "Assistive navigation"] {
        let mobile = matches!(name, "Phone" | "Tablet");
        add(
            name,
            Accessibility,
            vec![18],
            "Device or keyboard trace with no overflow or focus traps",
            "inspect",
            if mobile { "mobile" } else { "browser" },
            if mobile {
                Resource::Device(name.into())
            } else {
                Resource::BrowserTab("dashboard".into())
            },
        );
    }
    for name in
        ["Browser flows", "Regression", "Visual review", "Performance", "Error recovery", "Privacy"]
    {
        add(
            name,
            Verifier,
            (19..23).collect(),
            "Reproducible report against the integrated revision",
            "inspect",
            "browser",
            Resource::BrowserTab(name.into()),
        );
    }
    add(
        "Packaging",
        Delivery,
        (23..29).collect(),
        "Versioned build artifact",
        "build",
        "terminal",
        Resource::Terminal("package".into()),
    );
    add(
        "Documentation",
        Delivery,
        (23..29).collect(),
        "Release notes cover verified behavior",
        "edit",
        "editor",
        file("notes"),
    );
    add(
        "Final review",
        Delivery,
        vec![29, 30],
        "Independent sign-off on artifact and release notes",
        "review",
        "workspace",
        file("release"),
    );
    tasks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tasks(n: usize) -> Vec<Task> {
        (0..n).map(|i| Task::new(format!("output {i}"), Role::Component, "tests pass")).collect()
    }

    fn swarm(tasks: Vec<Task>) -> Swarm {
        Swarm::new("project", "run", tasks, Budget::default()).unwrap()
    }

    #[test]
    fn plans_are_validated_before_any_work_starts() {
        assert!(matches!(Swarm::new("p", "r", vec![], Budget::default()), Err(Error::InvalidPlan)));
        assert!(matches!(
            Swarm::new(" ", "r", tasks(1), Budget::default()),
            Err(Error::InvalidPlan)
        ));
        let mut forward = tasks(2);
        forward[0].dependencies = vec![1];
        assert!(matches!(
            Swarm::new("p", "r", forward, Budget::default()),
            Err(Error::InvalidTask(0))
        ));
        let mut dup = tasks(2);
        dup[1].output = " output 0 ".into();
        assert!(matches!(
            Swarm::new("p", "r", dup, Budget::default()),
            Err(Error::DuplicateOutput(1))
        ));
        let mut bad_region = tasks(1);
        bad_region[0].resources = vec![Resource::Region("f".into(), 5, 5)];
        assert!(matches!(
            Swarm::new("p", "r", bad_region, Budget::default()),
            Err(Error::InvalidTask(0))
        ));
    }

    #[test]
    fn resources_overlap_by_file_and_byte_range() {
        let file = Resource::File("a.rs".into());
        let low = Resource::Region("a.rs".into(), 0, 10);
        let high = Resource::Region("a.rs".into(), 10, 20);
        let mid = Resource::Region("a.rs".into(), 5, 15);
        assert!(file.overlaps(&low) && low.overlaps(&file));
        assert!(!low.overlaps(&high), "half-open ranges that touch do not overlap");
        assert!(low.overlaps(&mid) && mid.overlaps(&high));
        assert!(!file.overlaps(&Resource::File("b.rs".into())));
        assert!(!Resource::Region("b.rs".into(), 0, 10).overlaps(&low));
    }

    #[test]
    fn never_runs_more_than_five_local_helpers() {
        let mut s = swarm(tasks(12));
        assert_eq!(s.snapshot().assigned, 12);
        let leases = s.dispatch(0);
        assert_eq!(leases.len(), MAX_LOCAL);
        assert!(s.dispatch(1).is_empty(), "no slot is free while five run");
        let snap = s.snapshot();
        assert_eq!((snap.working, snap.peak, snap.limit), (MAX_LOCAL, MAX_LOCAL, MAX_LOCAL));
        s.set_capacity(50, 2);
        assert_eq!(s.snapshot().limit, MAX_LOCAL, "capacity is clamped to the local limit");
    }

    #[test]
    fn shrinking_capacity_revokes_extra_leases_and_rejects_their_results() {
        let mut s = swarm(tasks(6));
        let leases = s.dispatch(0);
        assert_eq!(leases.len(), 5);
        s.set_capacity(2, 10);
        assert_eq!(s.snapshot().working, 2);
        assert!(!leases[0].cancelled() && !leases[1].cancelled());
        assert!(leases[2..].iter().all(Lease::cancelled));
        assert_eq!(s.snapshot().tasks[2].status, Status::Waiting, "safe work is retried");
        assert_eq!(s.submit(&leases[2], "late", "readback", 11), Err(Error::Stale));
        assert!(s.submit(&leases[0], "done", "readback", 11).is_ok());
    }

    #[test]
    fn dependencies_wait_for_verified_results() {
        let mut t = tasks(3);
        t[1].dependencies = vec![0];
        t[2].dependencies = vec![1];
        let mut s = swarm(t);
        let first = s.dispatch(0);
        assert_eq!(first.iter().map(|l| l.task).collect::<Vec<_>>(), vec![0]);
        assert_eq!(s.snapshot().tasks[0].critical_ms, 30_000, "longest chain is measured");
        assert_eq!(s.submit(&first[0], "x", " ", 1), Err(Error::MissingEvidence));
        s.submit(&first[0], "x", "readback ok", 1).unwrap();
        let second = s.dispatch(2);
        assert_eq!(second.iter().map(|l| l.task).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn one_writer_per_resource() {
        let mut t = tasks(3);
        t[0].resources = vec![Resource::File("shared.rs".into())];
        t[1].resources = vec![Resource::Region("shared.rs".into(), 0, 4)];
        t[2].resources = vec![Resource::File("other.rs".into())];
        let mut s = swarm(t);
        let leases = s.dispatch(0);
        assert_eq!(leases.iter().map(|l| l.task).collect::<Vec<_>>(), vec![0, 2]);
        assert_eq!(
            s.snapshot().tasks[1].reason.as_deref(),
            Some("Waiting for an exclusive resource.")
        );
        s.submit(&leases[0], "x", "readback", 1).unwrap();
        assert_eq!(s.dispatch(2).iter().map(|l| l.task).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn consequential_work_needs_a_different_reviewer() {
        let mut t = tasks(1);
        t[0].consequential = true;
        let mut s = swarm(t);
        assert_eq!(s.snapshot().assigned, 2, "a reviewer slot is reserved");
        let work = s.dispatch(0).remove(0);
        s.submit(&work, "merged", "", 1).unwrap();
        assert_eq!(s.snapshot().tasks[0].status, Status::AwaitingReview);
        let review = s.dispatch(2).remove(0);
        assert_ne!(review.agent, work.agent);
        assert_eq!(review.capability.role, Role::Verifier);
        assert_eq!(review.candidate.as_deref(), Some("merged"));
        assert_eq!(s.verify(&review, "", 3), Err(Error::MissingEvidence));
        s.verify(&review, "readback matches", 3).unwrap();
        let snap = s.snapshot();
        assert_eq!(snap.tasks[0].status, Status::Verified);
        assert_eq!(snap.verified, 1);
    }

    #[test]
    fn a_failed_prerequisite_cancels_dependents() {
        let mut t = tasks(2);
        t[0].retries = 0;
        t[1].dependencies = vec![0];
        let mut s = swarm(t);
        let l = s.dispatch(0).remove(0);
        s.fail(&l, "broke", 1).unwrap();
        let snap = s.snapshot();
        assert_eq!(snap.tasks[0].status, Status::Failed);
        assert_eq!(snap.tasks[1].status, Status::Cancelled);
        assert_eq!(snap.tasks[1].reason.as_deref(), Some("A prerequisite did not verify."));
    }

    #[test]
    fn physical_input_is_never_retried_and_has_one_owner() {
        let mut t = tasks(2);
        t[0].resources = vec![Resource::Physical];
        t[1].resources = vec![Resource::Physical];
        let mut s = swarm(t);
        let leases = s.dispatch(0);
        assert_eq!(leases.len(), 1, "one physical owner at a time");
        assert_eq!(s.snapshot().physical_owner, Some(leases[0].agent));
        s.fail(&leases[0], "unknown outcome", 1).unwrap();
        assert_eq!(s.snapshot().tasks[0].status, Status::Failed, "uncertain input is not repeated");
        assert_eq!(s.snapshot().physical_owner, None);
    }

    #[test]
    fn expired_leases_are_revoked_and_late_results_rejected() {
        let mut s = swarm(tasks(1));
        let l = s.dispatch(0).remove(0);
        s.tick(l.expires_ms);
        assert!(l.cancelled());
        assert_eq!(s.snapshot().tasks[0].status, Status::Waiting);
        assert_eq!(s.submit(&l, "late", "readback", l.expires_ms), Err(Error::Stale));
        let again = s.dispatch(l.expires_ms + 1).remove(0);
        assert!(again.generation > l.generation);
    }

    #[test]
    fn checkpoints_survive_a_retry() {
        let mut s = swarm(tasks(1));
        let l = s.dispatch(0).remove(0);
        assert_eq!(s.checkpoint(&l, " ", 1), Err(Error::MissingEvidence));
        s.checkpoint(&l, "commit abc", 1).unwrap();
        s.disconnect(&l, 2).unwrap();
        let retry = s.dispatch(3).remove(0);
        assert_eq!(retry.checkpoint.as_deref(), Some("commit abc"));
    }

    #[test]
    fn ambiguous_targets_abstain_until_resolved() {
        let mut t = tasks(1);
        t[0].unique_target = false;
        let mut s = swarm(t);
        assert!(s.dispatch(0).is_empty());
        assert_eq!(s.snapshot().tasks[0].reason.as_deref(), Some("Target is ambiguous."));
        s.resolve_target(0, 1).unwrap();
        assert_eq!(s.dispatch(2).len(), 1);
        assert_eq!(s.resolve_target(0, 3), Err(Error::Stale), "in-flight targets cannot change");
    }

    #[test]
    fn stop_cancels_everything_and_dispatches_nothing() {
        let mut s = swarm(tasks(3));
        let leases = s.dispatch(0);
        s.cancel("Stop pressed", 1);
        assert!(leases.iter().all(Lease::cancelled));
        assert!(s.dispatch(2).is_empty());
        let snap = s.snapshot();
        assert_eq!(snap.stopped.as_deref(), Some("Stop pressed"));
        assert!(snap.tasks.iter().all(|t| t.status == Status::Cancelled));
        assert_eq!(snap.waves_reason, WAVES_REASON);
    }

    #[test]
    fn an_empty_budget_stops_the_run() {
        let mut s = Swarm::new("p", "r", tasks(2), Budget { calls: 0, micros: 0 }).unwrap();
        assert!(s.dispatch(0).is_empty());
        assert_eq!(
            s.snapshot().stopped.as_deref(),
            Some("Shared budget cannot fund pending work.")
        );
        let mut s = swarm(tasks(1));
        s.restrict_budget(Budget { calls: 0, micros: 0 }, 1);
        assert_eq!(s.snapshot().stopped.as_deref(), Some("Shared budget exhausted."));
    }

    #[test]
    fn dropping_the_swarm_cancels_live_leases() {
        let mut s = swarm(tasks(2));
        let leases = s.dispatch(0);
        drop(s);
        assert!(leases.iter().all(Lease::cancelled));
    }

    #[test]
    fn assign_prefers_exact_matches_and_abstains_on_ambiguity() {
        let need = Task::new("x", Role::Data, "proof").need;
        let exact = Profile { skills: vec![need.clone()], performance: 0 };
        let wild = Profile {
            skills: vec![Capability { provider: "*".into(), ..need.clone() }],
            performance: 9,
        };
        assert_eq!(assign(&need, true, [(0, &wild), (1, &exact)]), Match::Exact(1));
        assert_eq!(assign(&need, true, [(0, &wild)]), Match::Scored(0));
        assert_eq!(assign(&need, false, [(1, &exact)]), Match::Abstain);
        assert_eq!(assign(&need, true, std::iter::empty()), Match::NeedsPlanner);
    }

    #[test]
    fn the_website_plan_has_32_tasks_and_starts_with_one() {
        let mut s = Swarm::website("p", "r", Budget::default()).unwrap();
        let snap = s.snapshot();
        assert_eq!(snap.tasks.len(), 32);
        assert!(snap.assigned <= MAX_AGENTS);
        let first = s.dispatch(0);
        assert_eq!(first.iter().map(|l| l.task).collect::<Vec<_>>(), vec![0]);
    }
}
