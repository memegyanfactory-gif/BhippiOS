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

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u64) -> Id {
        Id::new(n).unwrap()
    }

    fn ctx() -> Context {
        Context {
            owner: id(1),
            epoch: id(1),
            scope: id(1),
            process: id(1),
            window: id(1),
            tab: Some(id(1)),
            dialog: None,
            geometry_revision: id(1),
            generation: 1,
            observed_ms: 0,
            app: id(1),
            version: id(1),
            status: Status::Ready,
        }
    }

    fn after(c: Context) -> Context {
        Context { generation: c.generation + 1, observed_ms: 100, ..c }
    }

    const FOCUS: Goal = Goal::Focus { target: Id::MIN };

    fn route(context: Context, tool: Tool, risk: Risk, goal: Goal, target: u64) -> Route {
        Route { context, target: id(target), tool, goal, risk, eligible: true, expires_ms: 10_000 }
    }

    fn request(goal: Goal) -> Request {
        Request { batch: id(1), context: ctx(), goal, exact_control: None, expires_ms: 10_000 }
    }

    fn uses(choices: &Choices) -> Vec<Route> {
        choices
            .candidates()
            .iter()
            .filter_map(|c| match c.action {
                Action::Use(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn safe_actions_are_always_offered_first() {
        let r = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let choices = request(FOCUS).generate(&[r], 10).unwrap();
        let actions: Vec<_> = choices.candidates().iter().map(|c| c.action).collect();
        assert_eq!(
            actions,
            vec![Action::Stop, Action::Ask, Action::Refresh, Action::WaitForChange, Action::Use(r)]
        );
        assert!(choices.candidates().iter().enumerate().all(|(i, c)| c.id.slot as usize == i));
    }

    #[test]
    fn generation_abstains_on_stop_dialogs_staleness_and_floods() {
        let mut stopped = request(FOCUS);
        stopped.context.status = Status::Cancelled;
        assert!(matches!(stopped.generate(&[], 0), Err(Abstain::Stopped)));
        let mut dialog = request(FOCUS);
        dialog.context.status = Status::UnexpectedDialog;
        assert!(matches!(dialog.generate(&[], 0), Err(Abstain::UnexpectedDialog)));
        assert!(matches!(request(FOCUS).generate(&[], MAX_AGE_MS), Err(Abstain::Stale)));
        let flood = vec![route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 1); MAX_ROUTES + 1];
        assert!(matches!(request(FOCUS).generate(&flood, 0), Err(Abstain::TooMany)));
    }

    #[test]
    fn unsafe_or_mismatched_routes_are_withheld() {
        let mut other_window = ctx();
        other_window.window = id(2);
        let mut ineligible = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 1);
        ineligible.eligible = false;
        let mut expired = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 1);
        expired.expires_ms = 5;
        let routes = [
            ineligible,
            expired,
            route(other_window, Tool::Browser, Risk::Navigation, FOCUS, 1),
            route(ctx(), Tool::Project, Risk::Navigation, FOCUS, 1),
            route(ctx(), Tool::Browser, Risk::Write, FOCUS, 1),
            route(ctx(), Tool::Browser, Risk::Navigation, Goal::Focus { target: id(9) }, 1),
        ];
        let choices = request(FOCUS).generate(&routes, 10).unwrap();
        assert!(uses(&choices).is_empty());
        let mut no_tab = request(Goal::SwitchTab { tab: id(2) });
        no_tab.context.tab = None;
        let mut tabless = ctx();
        tabless.tab = None;
        let switch = route(tabless, Tool::Browser, Risk::Navigation, no_tab.goal, 1);
        assert!(uses(&no_tab.generate(&[switch], 10).unwrap()).is_empty());
        let mut exact = request(FOCUS);
        exact.exact_control = Some(id(3));
        let other = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 4);
        assert!(uses(&exact.generate(&[other], 10).unwrap()).is_empty());
    }

    #[test]
    fn select_prefers_the_lowest_risk_route_to_one_target() {
        let browser = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let ax = route(ctx(), Tool::Accessibility, Risk::Navigation, FOCUS, 7);
        let choices = request(FOCUS).generate(&[ax, browser], 10).unwrap();
        let pick = choices.select(ctx(), 10).unwrap();
        assert_eq!(choices.resolve(Some(pick), ctx(), 10), Ok(Some(Action::Use(browser))));
    }

    #[test]
    fn select_abstains_on_two_targets_or_a_tie() {
        let a = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let b = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 8);
        let two = request(FOCUS).generate(&[a, b], 10).unwrap();
        assert_eq!(two.select(ctx(), 10), Err(Abstain::Ambiguous));
        let tie = request(FOCUS).generate(&[a, a], 10).unwrap();
        assert_eq!(tie.select(ctx(), 10), Err(Abstain::Ambiguous));
        let none = request(FOCUS).generate(&[], 10).unwrap();
        assert_eq!(none.select(ctx(), 10), Err(Abstain::Unsupported));
    }

    #[test]
    fn a_loading_page_waits_instead_of_acting() {
        let mut loading = request(FOCUS);
        loading.context.status = Status::Loading;
        let r = route(loading.context, Tool::Browser, Risk::Navigation, FOCUS, 7);
        let choices = loading.generate(&[r], 10).unwrap();
        assert!(uses(&choices).is_empty());
        let pick = choices.select(loading.context, 10).unwrap();
        assert_eq!(
            choices.resolve(Some(pick), loading.context, 10),
            Ok(Some(Action::WaitForChange))
        );
    }

    #[test]
    fn resolve_rejects_changed_state_and_invented_choices() {
        let r = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let choices = request(FOCUS).generate(&[r], 10).unwrap();
        let mut moved = ctx();
        moved.geometry_revision = id(2);
        assert_eq!(choices.resolve(None, moved, 10), Err(Abstain::Stale));
        assert_eq!(choices.resolve(None, ctx(), 5), Err(Abstain::Stale), "clock went back");
        assert_eq!(choices.resolve(None, ctx(), MAX_AGE_MS), Err(Abstain::Stale));
        let real = choices.candidates()[4].id;
        let invented = CandidateId { slot: 9, ..real };
        assert_eq!(choices.resolve(Some(invented), ctx(), 10), Err(Abstain::InvalidChoice));
        let other_batch = CandidateId { batch: id(2), ..real };
        assert_eq!(choices.resolve(Some(other_batch), ctx(), 10), Err(Abstain::InvalidChoice));
        assert_eq!(choices.resolve(None, ctx(), 10), Ok(None), "abstaining is allowed");
    }

    #[test]
    fn prepare_rejects_a_route_that_changed_since_selection() {
        let r = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let choices = request(FOCUS).generate(&[r], 10).unwrap();
        let pick = choices.select(ctx(), 10).unwrap();
        let changed = Route { target: id(8), ..r };
        assert!(matches!(choices.prepare(pick, changed, 10), Err(Abstain::Denied)));
        let choices = request(FOCUS).generate(&[r], 10).unwrap();
        let attempt = choices.prepare(pick, r, 10).unwrap();
        assert_eq!(attempt.route(), r);
    }

    fn attempt(goal: Goal, tool: Tool, risk: Risk, routes: &[Route]) -> (Attempt, CandidateId) {
        let choices = request(goal).generate(routes, 10).unwrap();
        let pick = choices.select(ctx(), 10).unwrap();
        let live = match choices.resolve(Some(pick), ctx(), 10).unwrap() {
            Some(Action::Use(r)) => r,
            other => panic!("expected a route, got {other:?}"),
        };
        assert_eq!((live.tool, live.risk), (tool, risk));
        (choices.prepare(pick, live, 10).unwrap(), pick)
    }

    #[test]
    fn only_an_independent_readback_verifies_and_records_a_recipe() {
        let r = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let (a, pick) = attempt(FOCUS, Tool::Browser, Risk::Navigation, &[r]);
        let readback = Readback {
            candidate: pick,
            after: after(ctx()),
            evidence: Evidence::Observed(FOCUS.expected()),
        };
        let Outcome::Verified(v) = a.verify(readback, 150, None) else {
            panic!("expected verified");
        };
        let mut recipes = Recipes::default();
        recipes.enable(true);
        recipes.record(v);
        assert_eq!(recipes.successes(r), 1);
        recipes.enable(false);
        assert_eq!(recipes.successes(r), 0, "disabled recipes give no hints");
        recipes.enable(true);
        recipes.forget(recipes.entries()[0].0);
        assert_eq!(recipes.successes(r), 0);
    }

    #[test]
    fn delivery_without_proof_is_unknown_not_success() {
        let r = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let cases = [
            (after(ctx()), Evidence::Unknown),
            (Context { generation: 1, ..after(ctx()) }, Evidence::Observed(FOCUS.expected())),
            (Context { window: id(2), ..after(ctx()) }, Evidence::Observed(FOCUS.expected())),
            (after(ctx()), Evidence::Observed(Effect::Focused(id(9)))),
        ];
        for (state, evidence) in cases {
            let (a, pick) = attempt(FOCUS, Tool::Browser, Risk::Navigation, &[r]);
            let readback = Readback { candidate: pick, after: state, evidence };
            assert!(matches!(a.verify(readback, 150, None), Outcome::Unknown));
        }
    }

    #[test]
    fn a_tab_switch_needs_the_expected_tab() {
        let goal = Goal::SwitchTab { tab: id(2) };
        let r = route(ctx(), Tool::Browser, Risk::Navigation, goal, 7);
        for (tab, verified) in [(id(1), false), (id(2), true)] {
            let (a, pick) = attempt(goal, Tool::Browser, Risk::Navigation, &[r]);
            let readback = Readback {
                candidate: pick,
                after: Context { tab: Some(tab), ..after(ctx()) },
                evidence: Evidence::Observed(goal.expected()),
            };
            assert_eq!(matches!(a.verify(readback, 150, None), Outcome::Verified(_)), verified);
        }
    }

    #[test]
    fn writes_are_never_retried_automatically() {
        let goal = Goal::Save { destination: id(5) };
        let r = route(ctx(), Tool::Accessibility, Risk::Write, goal, 7);
        let (a, pick) = attempt(goal, Tool::Accessibility, Risk::Write, &[r]);
        let later = [route(after(ctx()), Tool::Browser, Risk::Write, goal, 7)];
        let readback = Readback {
            candidate: pick,
            after: after(ctx()),
            evidence: Evidence::ConfirmedNoEffect,
        };
        assert!(matches!(a.verify(readback, 150, Some((id(2), &later))), Outcome::Failed));
    }

    #[test]
    fn a_failed_reversible_step_gets_one_alternative_on_another_tool() {
        let browser = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let ax = route(ctx(), Tool::Accessibility, Risk::Navigation, FOCUS, 7);
        let next = after(ctx());
        let fresh = [
            route(next, Tool::Browser, Risk::Navigation, FOCUS, 7),
            route(next, Tool::Accessibility, Risk::Navigation, FOCUS, 7),
        ];
        let no_effect =
            |pick| Readback { candidate: pick, after: next, evidence: Evidence::ConfirmedNoEffect };

        let (a, pick) = attempt(FOCUS, Tool::Browser, Risk::Navigation, &[browser, ax]);
        assert!(matches!(a.verify(no_effect(pick), 150, None), Outcome::Failed));

        let (a, pick) = attempt(FOCUS, Tool::Browser, Risk::Navigation, &[browser, ax]);
        assert!(
            matches!(a.verify(no_effect(pick), 150, Some((id(1), &fresh))), Outcome::Failed),
            "the alternative needs a fresh batch"
        );

        let (a, pick) = attempt(FOCUS, Tool::Browser, Risk::Navigation, &[browser, ax]);
        let Outcome::Alternative(alt) = a.verify(no_effect(pick), 150, Some((id(2), &fresh)))
        else {
            panic!("expected an alternative");
        };
        assert_eq!(
            uses(&alt).iter().map(|r| r.tool).collect::<Vec<_>>(),
            vec![Tool::Accessibility],
            "the failed tool is excluded"
        );
        let pick2 = alt.select(next, 150).unwrap();
        let live = fresh[1];
        let second = alt.prepare(pick2, live, 150).unwrap();
        let readback = Readback {
            candidate: pick2,
            after: Context { generation: 3, observed_ms: 200, ..next },
            evidence: Evidence::ConfirmedNoEffect,
        };
        assert!(
            matches!(second.verify(readback, 250, Some((id(3), &fresh))), Outcome::Failed),
            "only one alternative is allowed"
        );
    }

    #[test]
    fn predictions_and_previews_only_use_existing_candidates() {
        let a = route(ctx(), Tool::Browser, Risk::Navigation, FOCUS, 7);
        let b = route(ctx(), Tool::Accessibility, Risk::Navigation, FOCUS, 7);
        let choices = request(FOCUS).generate(&[a, b], 10).unwrap();
        let predictions = choices.predict(ctx(), 10).unwrap();
        assert_eq!(predictions.len(), 2);
        assert!(predictions.iter().all(|p| p.verifier == FOCUS.expected()));
        let [pa, pb] = [choices.candidates()[4].id, choices.candidates()[5].id];
        let preview = |id, verified: bool, cost| Preview {
            id,
            verified: verified.then(|| FOCUS.expected()),
            accessible: true,
            rollback_difficulty: 0,
            cost,
            elapsed_ms: 10,
        };
        assert_eq!(
            choices.compare_previews(&[preview(pa, true, 5), preview(pb, true, 1)], ctx(), 10),
            Ok(pb)
        );
        assert_eq!(
            choices.compare_previews(&[preview(pa, true, 5), preview(pb, false, 1)], ctx(), 10),
            Ok(pa),
            "unverified previews do not count"
        );
        assert_eq!(
            choices.compare_previews(&[preview(pa, true, 1), preview(pb, true, 1)], ctx(), 10),
            Err(Abstain::Ambiguous)
        );
        let stop = choices.candidates()[0].id;
        assert_eq!(
            choices.compare_previews(&[preview(stop, true, 1)], ctx(), 10),
            Err(Abstain::InvalidChoice)
        );
    }
}
