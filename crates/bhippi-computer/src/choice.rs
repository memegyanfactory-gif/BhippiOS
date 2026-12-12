//! Offline proposals only. The controller owns identity allocation, observations,
//! cancellation, policy, single-use approvals and independent evidence. Never
//! populate authority fields from UI content or accept a replacement action.
//! All times are milliseconds on the same monotonic clock.

use std::num::NonZeroU64 as Id;

const MAX_ROUTES: usize = 32;
const MAX_AGE_MS: u64 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub owner: Id,
    pub epoch: Id,
    pub scope: Id,
    pub process: Id,
    pub window: Id,
    pub tab: Option<Id>,
    pub dialog: Option<Id>,
    pub geometry_revision: Id,
    pub generation: u64,
    pub observed_ms: u64,
    pub app: Id,
    pub version: Id,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    Loading,
    UnexpectedDialog,
    Cancelled,
}

impl Context {
    fn same_session(self, other: Self) -> bool {
        (self.owner, self.epoch, self.scope, self.app, self.version)
            == (other.owner, other.epoch, other.scope, other.app, other.version)
    }

    fn fresh(self, now: u64) -> bool {
        now.checked_sub(self.observed_ms).is_some_and(|age| age < MAX_AGE_MS)
    }
}

/// Opaque references to immutable, controller-owned resources. No raw input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Focus { target: Id },
    SwitchTab { tab: Id },
    SetValue { target: Id, value: Id },
    Save { destination: Id },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tool {
    Project,
    Browser,
    Accessibility,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    Navigation,
    ReversibleWrite,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Focused(Id),
    ActiveTab(Id),
    ValueMatches { target: Id, value: Id },
    DestinationVerified(Id),
}

impl Goal {
    pub fn expected(self) -> Effect {
        match self {
            Self::Focus { target } => Effect::Focused(target),
            Self::SwitchTab { tab } => Effect::ActiveTab(tab),
            Self::SetValue { target, value } => Effect::ValueMatches { target, value },
            Self::Save { destination } => Effect::DestinationVerified(destination),
        }
    }

    fn supports(self, tool: Tool, risk: Risk) -> bool {
        match self {
            Self::Focus { .. } => tool != Tool::Project && risk == Risk::Navigation,
            Self::SwitchTab { .. } => tool == Tool::Browser && risk == Risk::Navigation,
            Self::SetValue { .. } => tool != Tool::Project && risk != Risk::Navigation,
            Self::Save { .. } => risk == Risk::Write,
        }
    }
}

/// One observed, enabled, in-scope, non-sensitive control with a supported
/// verifier. The adapter must withhold denied routes and classify side effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub context: Context,
    pub target: Id,
    pub tool: Tool,
    pub goal: Goal,
    pub risk: Risk,
    pub eligible: bool,
    pub expires_ms: u64,
}

/// Allocate a fresh batch for every generation call, even on the same frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub batch: Id,
    pub context: Context,
    pub goal: Goal,
    pub exact_control: Option<Id>,
    pub expires_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CandidateId {
    pub batch: Id,
    pub generation: u64,
    pub slot: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    WaitForChange,
    Refresh,
    Ask,
    Stop,
    Use(Route),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: CandidateId,
    pub action: Action,
    pub expires_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abstain {
    Stale,
    Stopped,
    UnexpectedDialog,
    TooMany,
    Unsupported,
    Ambiguous,
    InvalidChoice,
    Denied,
}

pub struct Choices {
    request: Request,
    generated_ms: u64,
    items: Vec<Candidate>,
    retry: bool,
}

impl Request {
    pub fn generate(self, routes: &[Route], now: u64) -> Result<Choices, Abstain> {
        self.collect_routes(routes, now, None)
    }

    fn collect_routes(
        self,
        routes: &[Route],
        now: u64,
        failed: Option<Tool>,
    ) -> Result<Choices, Abstain> {
        let ctx = self.context;
        if ctx.status == Status::Cancelled {
            return Err(Abstain::Stopped);
        }
        if ctx.status == Status::UnexpectedDialog {
            return Err(Abstain::UnexpectedDialog);
        }
        if !ctx.fresh(now) || now >= self.expires_ms {
            return Err(Abstain::Stale);
        }
        if routes.len() > MAX_ROUTES {
            return Err(Abstain::TooMany);
        }
        let deadline = self.expires_ms.min(ctx.observed_ms.saturating_add(MAX_AGE_MS));
        let mut items = Vec::new();
        let mut add = |action, expires_ms| {
            let id = CandidateId {
                batch: self.batch,
                generation: ctx.generation,
                slot: items.len() as u8,
            };
            items.push(Candidate { id, action, expires_ms });
        };
        for action in [Action::Stop, Action::Ask, Action::Refresh, Action::WaitForChange] {
            add(action, deadline);
        }
        if ctx.status == Status::Ready {
            for &route in routes {
                if route.context == ctx
                    && route.eligible
                    && route.goal == self.goal
                    && route.goal.supports(route.tool, route.risk)
                    && (route.tool != Tool::Browser || ctx.tab.is_some())
                    && self.exact_control.is_none_or(|target| route.target == target)
                    && Some(route.tool) != failed
                    && (failed.is_none() || route.risk != Risk::Write)
                    && now < route.expires_ms
                {
                    add(Action::Use(route), deadline.min(route.expires_ms));
                }
            }
        }
        Ok(Choices { request: self, generated_ms: now, items, retry: failed.is_some() })
    }
}

impl Choices {
    pub fn candidates(&self) -> &[Candidate] {
        &self.items
    }

    /// Also validates shadow scorer responses. None means voluntary abstention.
    /// Invalidate the entire list on expiry to avoid resolving ambiguity by age.
    pub fn resolve(
        &self,
        response: Option<CandidateId>,
        current: Context,
        now: u64,
    ) -> Result<Option<Action>, Abstain> {
        if now < self.generated_ms
            || current != self.request.context
            || !current.fresh(now)
            || self.items.iter().any(|item| item.expires_ms <= now)
        {
            return Err(Abstain::Stale);
        }
        response
            .map(|id| {
                self.items
                    .get(usize::from(id.slot))
                    .filter(|item| item.id == id)
                    .map(|item| item.action)
                    .ok_or(Abstain::InvalidChoice)
            })
            .transpose()
    }

    pub fn select(&self, current: Context, now: u64) -> Result<CandidateId, Abstain> {
        self.resolve(None, current, now)?;
        if current.status == Status::Loading {
            return self
                .items
                .iter()
                .find(|item| item.action == Action::WaitForChange)
                .map(|item| item.id)
                .ok_or(Abstain::Unsupported);
        }
        let mut best = None;
        let mut target = None;
        let mut tied = false;
        for item in &self.items {
            let Action::Use(route) = item.action else { continue };
            if target.replace(route.target).is_some_and(|old| old != route.target) {
                return Err(Abstain::Ambiguous);
            }
            let rank = (route.risk, route.tool);
            match best {
                Some((prior, _)) if prior < rank => {}
                Some((prior, _)) if prior == rank => tied = true,
                _ => {
                    best = Some((rank, item.id));
                    tied = false;
                }
            }
        }
        if tied {
            return Err(Abstain::Ambiguous);
        }
        best.map(|(_, id)| id).ok_or(Abstain::Unsupported)
    }

    /// Recheck the local winner against a freshly inspected route. The caller
    /// must still apply the live guard and consume any required approval.
    pub fn prepare(self, id: CandidateId, live: Route, now: u64) -> Result<Attempt, Abstain> {
        if self.select(live.context, now)? != id
            || self.resolve(Some(id), live.context, now)? != Some(Action::Use(live))
        {
            return Err(Abstain::Denied);
        }
        Ok(Attempt { id, request: self.request, route: live, retry: self.retry, prepared_ms: now })
    }
}

pub struct Readback {
    pub candidate: CandidateId,
    pub after: Context,
    pub evidence: Evidence,
}

pub struct Attempt {
    id: CandidateId,
    request: Request,
    route: Route,
    retry: bool,
    prepared_ms: u64,
}

/// Only an independent readback can establish success or absence of effects.
/// Delivery acknowledgments and timeouts must be reported as Unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    Observed(Effect),
    ConfirmedNoEffect,
    Unknown,
}

pub enum Outcome {
    Verified(Verified),
    Unknown,
    Failed,
    Alternative(Choices),
}

impl Attempt {
    pub fn route(&self) -> Route {
        self.route
    }

    /// Supply a fresh batch and observed routes only when an alternative
    /// is desired. Never substitute a different control or extend the budget.
    pub fn verify(
        self,
        readback: Readback,
        now: u64,
        alternative: Option<(Id, &[Route])>,
    ) -> Outcome {
        let before = self.request.context;
        let Readback { candidate, after, evidence } = readback;
        if candidate != self.id
            || !before.same_session(after)
            || after.process != before.process
            || after.window != before.window
            || (after.dialog != before.dialog
                && !(matches!(self.request.goal, Goal::Save { .. }) && after.dialog.is_none()))
            || (after.tab != before.tab && !matches!(self.request.goal, Goal::SwitchTab { .. }))
            || after.status != Status::Ready
            || after.generation <= before.generation
            || after.observed_ms < self.prepared_ms
            || !after.fresh(now)
        {
            return Outcome::Unknown;
        }
        match evidence {
            Evidence::Observed(effect) if effect == self.request.goal.expected() => {
                if let Effect::ActiveTab(tab) = effect
                    && after.tab != Some(tab)
                {
                    return Outcome::Unknown;
                }
                Outcome::Verified(Verified(RecipeKey {
                    app: before.app,
                    version: before.version,
                    task: self.request.goal.task(),
                    tool: self.route.tool,
                }))
            }
            Evidence::ConfirmedNoEffect => {
                let Some((batch, routes)) = alternative else {
                    return Outcome::Failed;
                };
                if self.retry
                    || self.route.risk == Risk::Write
                    || batch == self.request.batch
                    || after
                        != (Context {
                            generation: after.generation,
                            observed_ms: after.observed_ms,
                            ..before
                        })
                {
                    return Outcome::Failed;
                }
                let next = Request {
                    batch,
                    context: after,
                    exact_control: Some(self.route.target),
                    ..self.request
                };
                match next.collect_routes(routes, now, Some(self.route.tool)) {
                    Ok(choices) if choices.select(after, now).is_ok() => {
                        Outcome::Alternative(choices)
                    }
                    _ => Outcome::Failed,
                }
            }
            _ => Outcome::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Focus,
    SwitchTab,
    SetValue,
    Save,
}

impl Goal {
    pub fn task(self) -> Task {
        match self {
            Self::Focus { .. } => Task::Focus,
            Self::SwitchTab { .. } => Task::SwitchTab,
            Self::SetValue { .. } => Task::SetValue,
            Self::Save { .. } => Task::Save,
        }
    }
}

/// Consumed once to record a verified success.
#[derive(Debug)]
pub struct Verified(RecipeKey);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeKey {
    pub app: Id,
    pub version: Id,
    pub task: Task,
    pub tool: Tool,
}

#[derive(Default)]
pub struct Recipes {
    enabled: bool,
    entries: Vec<(RecipeKey, u16)>,
}

impl Recipes {
    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn entries(&self) -> &[(RecipeKey, u16)] {
        &self.entries
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn forget(&mut self, key: RecipeKey) {
        self.entries.retain(|(entry, _)| *entry != key);
    }

    pub fn record(&mut self, Verified(key): Verified) {
        if !self.enabled {
            return;
        }
        if let Some((_, count)) = self.entries.iter_mut().find(|(entry, _)| *entry == key) {
            *count = count.saturating_add(1);
        } else {
            if self.entries.len() == 64 {
                self.entries.remove(0);
            }
            self.entries.push((key, 1));
        }
    }

    /// Advisory only. Never grants eligibility or resolves a target tie.
    pub fn successes(&self, route: Route) -> u16 {
        if !self.enabled {
            return 0;
        }
        self.entries
            .iter()
            .find(|(key, _)| {
                key.app == route.context.app
                    && key.version == route.context.version
                    && key.task == route.goal.task()
                    && key.tool == route.tool
            })
            .map_or(0, |(_, count)| *count)
    }
}

/// Local planning hints only. No input, dispatch, or access to live services.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prediction {
    pub candidate: CandidateId,
    pub metadata_target: Id,
    pub verifier: Effect,
}

impl Choices {
    pub fn predict(&self, current: Context, now: u64) -> Result<Vec<Prediction>, Abstain> {
        self.resolve(None, current, now)?;
        Ok(self
            .items
            .iter()
            .filter_map(|item| {
                let Action::Use(route) = item.action else { return None };
                Some(Prediction {
                    candidate: item.id,
                    metadata_target: route.target,
                    verifier: route.goal.expected(),
                })
            })
            .collect())
    }

    /// Compare disposable snapshot results only. This cannot override select.
    pub fn compare_previews(
        &self,
        previews: &[Preview],
        current: Context,
        now: u64,
    ) -> Result<CandidateId, Abstain> {
        self.resolve(None, current, now)?;
        if previews.len() > MAX_ROUTES {
            return Err(Abstain::TooMany);
        }
        let mut scores = Vec::new();
        for preview in previews {
            let Some(Action::Use(route)) = self.resolve(Some(preview.id), current, now)? else {
                return Err(Abstain::InvalidChoice);
            };
            if preview.verified == Some(route.goal.expected()) {
                let score = (
                    route.risk,
                    !preview.accessible,
                    preview.rollback_difficulty,
                    preview.cost,
                    preview.elapsed_ms,
                );
                scores.push((score, preview.id));
            }
        }
        scores.sort_by_key(|(score, _)| *score);
        match scores.as_slice() {
            [] => Err(Abstain::Unsupported),
            [(a, _), (b, _), ..] if a == b => Err(Abstain::Ambiguous),
            [(_, id), ..] => Ok(*id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preview {
    pub id: CandidateId,
    pub verified: Option<Effect>,
    pub accessible: bool,
    pub rollback_difficulty: u8,
    pub cost: u64,
    pub elapsed_ms: u64,
}
