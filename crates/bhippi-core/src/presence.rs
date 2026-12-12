//! Run-local, display-only presence. Feed ordered host events, never page text.
//! IDs are opaque host keys. Only supply public, redacted roster metadata.
//! All times are milliseconds on one monotonic host clock.

use std::collections::BTreeMap;
use std::num::NonZeroU64;
use std::ops::Range;

use bhippi_protocol::{AgentEvent, ChatStatus, TaskStatus};

pub const MAX_AGENTS: usize = 50;
pub type Id = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub project: Id,
    pub run: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Browser { session: Id, tab: Id },
    Editor { worktree: Id, file: Id },
    Terminal { terminal: Id },
    Mobile { session: Id, app: Id, preview: bool },
    Game { scene: Id, asset: Id },
    Desktop { desktop: Id },
}

/// Revision is the document generation, file version, process generation,
/// device frame, asset revision or desktop snapshot respectively.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub scope: Scope,
    pub surface: Surface,
    pub revision: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Touch,
    Swipe { end: [u32; 2] },
    Inspect { control: Id },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Anchor {
    Browser {
        frame: Id,
        element: Id,
    },
    Editor {
        bytes: Range<usize>,
    },
    Terminal {
        job: Id,
        exit: Option<i32>,
    },
    /// Coordinates in displayed frame pixels. Insets are left, top, right, bottom.
    Mobile {
        size: [u32; 2],
        scale_milli: u32,
        quarter_turns: u8,
        insets: [u32; 4],
        start: [u32; 2],
        gesture: Gesture,
    },
    Game {
        entity: Id,
        camera: Id,
        frame: Id,
        timeline_ms: Option<u64>,
    },
    Desktop {
        window: Id,
        screen_px: [i32; 2],
    },
}

impl Anchor {
    fn matches(&self, surface: Surface) -> bool {
        match (self, surface) {
            (Self::Browser { .. }, Surface::Browser { .. })
            | (Self::Terminal { .. }, Surface::Terminal { .. })
            | (Self::Game { .. }, Surface::Game { .. })
            | (Self::Desktop { .. }, Surface::Desktop { .. }) => true,
            (Self::Editor { bytes }, Surface::Editor { .. }) => bytes.start <= bytes.end,
            (
                Self::Mobile { size, scale_milli, quarter_turns, insets, start, gesture },
                Surface::Mobile { .. },
            ) => {
                let inside = |p: &[u32; 2]| p[0] < size[0] && p[1] < size[1];
                *scale_milli > 0
                    && *quarter_turns < 4
                    && insets[0].saturating_add(insets[2]) < size[0]
                    && insets[1].saturating_add(insets[3]) < size[1]
                    && inside(start)
                    && !matches!(gesture, Gesture::Swipe { end } if !inside(end))
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub binding: Binding,
    pub anchor: Anchor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Unknown,
    Observe,
    Select,
    Edit,
    Diagnose,
    ProposeDiff,
    Build,
    Test,
    Transform,
    Verify,
    Work,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Queued,
    Working,
    Waiting,
    Approval,
    Blocked,
    Failed,
    Cancelled,
    Completed,
    Verified,
}

impl State {
    pub fn needs_attention(self) -> bool {
        matches!(self, Self::Approval | Self::Blocked | Self::Failed | Self::Waiting)
    }
}

/// Map only structured signals. Route nested task events to their own agent.
/// A tool success alone does not verify the task.
pub fn protocol_state(event: &AgentEvent) -> Option<State> {
    use AgentEvent as E;
    Some(match event {
        E::Status { status } => match status {
            ChatStatus::Idle => State::Idle,
            ChatStatus::Queued => State::Queued,
            ChatStatus::Running => State::Working,
            ChatStatus::Waiting => State::Waiting,
            ChatStatus::Error => State::Failed,
            ChatStatus::Done => State::Completed,
        },
        E::ApprovalRequest { .. } | E::PlanApproval { .. } => State::Approval,
        E::Question { .. } => State::Waiting,
        E::NoAccountAvailable { .. } => State::Blocked,
        E::ToolStart { .. } | E::TaskStarted { .. } => State::Working,
        E::ToolEnd { ok: false, .. } | E::Error { .. } => State::Failed,
        E::TurnInterrupted | E::ComputerStopped { .. } => State::Cancelled,
        E::TaskEnded { status, .. } => match status {
            TaskStatus::Completed => State::Completed,
            TaskStatus::Failed => State::Failed,
            TaskStatus::Stopped => State::Cancelled,
            TaskStatus::Unknown => State::Idle,
        },
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct Agent {
    pub id: Id,
    pub name: String,
    pub role: String,
    pub workstream: String,
    pub job: String,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub scope: Scope,
    pub agent: Id,
    pub sequence: u64,
    pub at_ms: u64,
    /// Source change shared by builds, previews and verification.
    pub change: Id,
    pub action: Action,
    pub state: State,
    pub target: Option<Target>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Scope,
    Capacity,
    UnknownAgent,
    Stale,
    InvalidTarget,
}

struct Slot {
    agent: Agent,
    badge: String,
    watermark: Option<(u64, u64)>,
    current: Option<Event>,
    last_verified: Option<Id>,
    continuity: u64,
}

/// One latest snapshot per identity, including a sequence tombstone after expiry.
/// Ownership is read from the host at layout time, never granted by an event.
pub struct Presence {
    scope: Scope,
    slots: BTreeMap<Id, Slot>,
    ttl_ms: NonZeroU64,
    dirty: bool,
}

impl Presence {
    pub fn new(scope: Scope, ttl_ms: NonZeroU64) -> Self {
        Self { scope, slots: BTreeMap::new(), ttl_ms, dirty: false }
    }

    /// Register trusted run members. Reassignment preserves the badge and sequence.
    pub fn register(&mut self, agent: Agent) -> Result<(), Reject> {
        if let Some(slot) = self.slots.get_mut(&agent.id) {
            slot.agent = agent;
            self.dirty = true;
            return Ok(());
        }
        if self.slots.len() >= MAX_AGENTS {
            return Err(Reject::Capacity);
        }
        self.slots.insert(
            agent.id,
            Slot {
                agent,
                badge: format!("{:02}", self.slots.len() + 1),
                watermark: None,
                current: None,
                last_verified: None,
                continuity: 0,
            },
        );
        Ok(())
    }

    /// Deliver every accepted event synchronously before replacing the display
    /// snapshot. Handle approvals, outcomes and cancellation in this sink.
    /// The resolver must also check live handles, frame IDs and range bounds.
    /// A stale target parks the new state without losing its outcome.
    pub fn ingest(
        &mut self,
        mut event: Event,
        now_ms: u64,
        is_current: impl FnOnce(&Target) -> bool,
        deliver: impl FnOnce(&Event),
    ) -> Result<(), Reject> {
        if event.scope != self.scope {
            return Err(Reject::Scope);
        }
        let slot = self.slots.get_mut(&event.agent).ok_or(Reject::UnknownAgent)?;
        if event.at_ms > now_ms
            || slot.watermark.is_some_and(|(seq, at)| event.sequence <= seq || event.at_ms < at)
        {
            return Err(Reject::Stale);
        }
        if let Some(target) = &event.target {
            if target.binding.scope != self.scope {
                return Err(Reject::Scope);
            }
            if !target.anchor.matches(target.binding.surface) {
                return Err(Reject::InvalidTarget);
            }
            if !is_current(target) {
                event.target = None;
            }
        }
        deliver(&event);
        slot.watermark = Some((event.sequence, event.at_ms));
        if event.state == State::Verified {
            slot.last_verified = Some(event.change);
        }
        if slot.current.as_ref().and_then(active_binding) != active_binding(&event)
            || slot.current.as_ref().is_some_and(|old| {
                event.at_ms - old.at_ms >= self.ttl_ms.get() || old.change != event.change
            })
        {
            slot.continuity = slot.continuity.wrapping_add(1);
        }
        slot.current = (now_ms - event.at_ms < self.ttl_ms.get()).then_some(event);
        self.dirty = true;
        Ok(())
    }

    pub fn remove(&mut self, agent: Id) {
        if let Some(slot) = self.slots.get_mut(&agent) {
            slot.current = None;
            slot.continuity = slot.continuity.wrapping_add(1);
            self.dirty = true;
        }
    }

    pub fn next_expiry_ms(&self) -> Option<u64> {
        self.events().map(|(_, e)| e.at_ms.saturating_add(self.ttl_ms.get())).min()
    }

    /// Call once before batching all surfaces. Also redraw on host geometry,
    /// visibility, revision, view or ownership changes independently.
    pub fn begin_frame(&mut self, now_ms: u64) -> bool {
        for slot in self.slots.values_mut() {
            if slot
                .current
                .as_ref()
                .is_some_and(|e| now_ms.saturating_sub(e.at_ms) >= self.ttl_ms.get())
            {
                slot.current = None;
                self.dirty = true;
            }
        }
        std::mem::take(&mut self.dirty)
    }

    fn events(&self) -> impl Iterator<Item = (&Slot, &Event)> {
        self.slots.values().filter_map(|s| Some((s, s.current.as_ref()?)))
    }
}

fn active_binding(event: &Event) -> Option<Binding> {
    match event.state {
        State::Working | State::Verified | State::Completed => {
            event.target.as_ref().map(|t| t.binding)
        }
        _ => None,
    }
}

/// The file (and lines) a tool call works on, read from its input JSON:
/// `file_path`/`path`/`notebook_path`, Read's 1-based `offset` and `limit`,
/// and the text an Edit (or a MultiEdit's first edit) replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileAnchor {
    pub path: String,
    /// 0-based lines, end exclusive.
    pub lines: Option<Range<usize>>,
    pub find: Option<String>,
}

/// The longest edit text kept for finding its lines.
const FIND_MAX: usize = 4_000;

pub fn file_anchor(input: &str) -> Option<FileAnchor> {
    let v: serde_json::Value = serde_json::from_str(input).ok()?;
    let path = ["file_path", "path", "notebook_path", "filePath"]
        .iter()
        .find_map(|k| v.get(*k).and_then(serde_json::Value::as_str))
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.contains('*'))?
        .to_string();
    let number = |k: &str| v.get(k).and_then(serde_json::Value::as_u64);
    let lines = number("offset").map(|offset| {
        let start = usize::try_from(offset.saturating_sub(1)).unwrap_or(0);
        let len = number("limit").and_then(|l| usize::try_from(l).ok()).unwrap_or(1).max(1);
        start..start.saturating_add(len)
    });
    let find = v
        .get("old_string")
        .or_else(|| v.get("edits")?.get(0)?.get("old_string"))
        .and_then(serde_json::Value::as_str)
        .filter(|t| !t.trim().is_empty() && t.len() <= FIND_MAX)
        .map(str::to_string);
    Some(FileAnchor { path, lines, find })
}

/// A chat's two-character badge from its name ("Mercury" → "ME").
pub fn badge(name: &str) -> String {
    let mut chars = name.chars().filter(|c| c.is_alphanumeric());
    chars.by_ref().take(2).collect::<String>().to_uppercase()
}

pub type Point = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Point,
}

impl Rect {
    fn valid(self) -> bool {
        (0..2).all(|i| {
            self.origin[i].is_finite()
                && self.size[i] > 0.0
                && (self.origin[i] + self.size[i]).is_finite()
        })
    }

    fn contains(self, p: Point) -> bool {
        (0..2).all(|i| p[i] >= self.origin[i] && p[i] < self.origin[i] + self.size[i])
    }

    fn overlaps(self, other: Self) -> bool {
        (0..2).all(|i| {
            self.origin[i] < other.origin[i] + other.size[i]
                && other.origin[i] < self.origin[i] + self.size[i]
        })
    }

    fn center(self) -> Point {
        [self.origin[0] + self.size[0] / 2.0, self.origin[1] + self.size[1] / 2.0]
    }

    /// Fit a displayed mobile frame without stretching it.
    pub fn mobile_point(self, size: [u32; 2], pixel: [u32; 2]) -> Option<Point> {
        if !self.valid() || pixel[0] >= size[0] || pixel[1] >= size[1] {
            return None;
        }
        let scale = (self.size[0] / size[0] as f32).min(self.size[1] / size[1] as f32);
        Some(std::array::from_fn(|i| {
            self.origin[i] + (self.size[i] - size[i] as f32 * scale) / 2.0 + pixel[i] as f32 * scale
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Focus(Id),
    Team,
    Swarm,
}

pub struct Layout<'a> {
    pub binding: Binding,
    pub view: View,
    pub viewport: Rect,
    /// Measured uniform callout bounds including padding and pointer.
    pub cell: Point,
    pub reserved: &'a [Rect],
    pub reduced_motion: bool,
    /// Authoritative lease holder for this surface, if any.
    pub owner: Option<Id>,
    /// Change on scroll, zoom, camera changes or hiding the pane.
    pub projection_epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Hollow,
    Brackets,
    Check,
    /// Accent the existing system cursor without drawing another arrow.
    SystemAccent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    SolidGreen,
    Mint,
    Neutral,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub agent: Id,
    pub sequence: u64,
    pub label: String,
    pub shape: Shape,
    pub tone: Tone,
    /// Leader line runs from callout to the real projected point.
    pub point: Point,
    pub callout: Rect,
    /// Additional team members at this cluster. All retain individual rows.
    pub grouped: Vec<Id>,
    pub trail_from: Option<Point>,
    pub pulse: bool,
    pub success: bool,
    continuity: u64,
}

pub struct Row<'a> {
    pub agent: &'a Agent,
    pub badge: &'a str,
    pub event: &'a Event,
    pub last_verified: Option<Id>,
    pub accessible_label: String,
    /// None means parked. Grouped agents share a marker index.
    pub marker: Option<usize>,
}

pub struct Frame<'a> {
    /// Full keyboard roster, including offscreen and blocked agents in Focus.
    pub roster: Vec<Row<'a>>,
    pub batch: Batch,
}

pub struct Batch {
    pub binding: Binding,
    pub markers: Vec<Marker>,
    pub dirty: Vec<Rect>,
    epoch: u64,
    view: View,
    seen: BTreeMap<Id, u64>,
}

impl Marker {
    fn bounds(&self) -> Rect {
        let from = self.trail_from.unwrap_or(self.point);
        let origin =
            std::array::from_fn(|i| self.callout.origin[i].min(self.point[i]).min(from[i]) - 16.0);
        Rect {
            origin,
            size: std::array::from_fn(|i| {
                (self.callout.origin[i] + self.callout.size[i]).max(self.point[i]).max(from[i])
                    + 16.0
                    - origin[i]
            }),
        }
    }
}

fn surface_name(event: &Event) -> &'static str {
    match event.target.as_ref().map(|t| t.binding.surface) {
        None => "No current target",
        Some(Surface::Browser { .. }) => "Browser",
        Some(Surface::Editor { .. }) => "Editor",
        Some(Surface::Terminal { .. }) => "Terminal",
        Some(Surface::Mobile { preview: true, .. }) => "Mobile layout preview",
        Some(Surface::Mobile { .. }) => "Mobile device",
        Some(Surface::Game { .. }) => "Game",
        Some(Surface::Desktop { .. }) => "Desktop",
    }
}

impl Presence {
    /// Keep the returned batch for the next visible frame. Discard it when
    /// hidden. Project only live, visible handles, returning None on loss.
    pub fn layout<'a>(
        &'a self,
        options: &Layout<'_>,
        previous: Option<&Batch>,
        mut project: impl FnMut(&Target) -> Option<Point>,
    ) -> Result<Frame<'a>, Reject> {
        if options.binding.scope != self.scope {
            return Err(Reject::Scope);
        }
        let previous = previous.filter(|b| {
            b.binding.scope == self.scope && b.binding.surface == options.binding.surface
        });
        let continuous = previous.filter(|b| {
            b.binding == options.binding
                && b.epoch == options.projection_epoch
                && b.view == options.view
        });
        let mut batch = Batch {
            binding: options.binding,
            markers: Vec::new(),
            dirty: Vec::new(),
            epoch: options.projection_epoch,
            view: options.view,
            seen: BTreeMap::new(),
        };
        let mut roster = Vec::new();
        let mut points = Vec::new();
        for (slot, event) in self.events() {
            let a = &slot.agent;
            batch.seen.insert(a.id, event.sequence);
            roster.push(Row {
                agent: a,
                badge: &slot.badge,
                event,
                last_verified: slot.last_verified,
                accessible_label: format!(
                    "{}, {}, {}, {}, {}, {}, {:?}, {:?}",
                    slot.badge,
                    a.name,
                    a.role,
                    a.workstream,
                    a.job,
                    surface_name(event),
                    event.action,
                    event.state
                ),
                marker: None,
            });
            if matches!(options.view, View::Focus(id) if id != a.id)
                || active_binding(event) != Some(options.binding)
                || !options.viewport.valid()
            {
                continue;
            }
            if let Some(point) = event.target.as_ref().and_then(&mut project)
                && options.viewport.contains(point)
            {
                points.push((slot, event, point, roster.len() - 1));
            }
        }
        points.sort_by_key(|(_, e, _, _)| (options.owner != Some(e.agent), e.agent));
        let tips: Vec<_> = points
            .iter()
            .map(|(_, _, p, _)| Rect { origin: [p[0] - 5.0, p[1] - 5.0], size: [10.0; 2] })
            .collect();
        for (slot, event, point, index) in points {
            if options.view == View::Team
                && let Some((i, marker)) = batch
                    .markers
                    .iter_mut()
                    .enumerate()
                    .find(|(_, m)| (m.point[0] - point[0]).hypot(m.point[1] - point[1]) < 24.0)
            {
                marker.grouped.push(event.agent);
                roster[index].marker = Some(i);
                continue;
            }
            let Some(callout) = place(options, point, &tips, &batch.markers) else {
                continue;
            };
            let old = continuous.and_then(|b| b.markers.iter().find(|m| m.agent == event.agent));
            let changed =
                previous.is_none_or(|b| b.seen.get(&event.agent) != Some(&event.sequence));
            let animate = changed && !options.reduced_motion;
            let owner = options.owner == Some(event.agent);
            let editing = matches!(event.action, Action::Edit | Action::Transform);
            let verified = event.state == State::Verified;
            let shape = if owner && matches!(options.binding.surface, Surface::Desktop { .. }) {
                Shape::SystemAccent
            } else if verified {
                Shape::Check
            } else if editing {
                Shape::Brackets
            } else {
                Shape::Hollow
            };
            let tone = if owner {
                Tone::SolidGreen
            } else if editing || verified {
                Tone::Mint
            } else {
                Tone::Neutral
            };
            roster[index].marker = Some(batch.markers.len());
            batch.markers.push(Marker {
                agent: event.agent,
                sequence: event.sequence,
                label: match options.view {
                    View::Swarm => slot.badge.clone(),
                    _ => format!("{} {} {:?}", slot.badge, slot.agent.role, event.action),
                },
                shape,
                tone,
                point,
                callout,
                grouped: Vec::new(),
                trail_from: old
                    .filter(|m| {
                        animate && verified && m.continuity == slot.continuity && m.point != point
                    })
                    .map(|m| m.point),
                pulse: animate && editing && event.state == State::Working,
                success: animate && verified,
                continuity: slot.continuity,
            });
        }
        for marker in &mut batch.markers {
            if !marker.grouped.is_empty() {
                marker.label.push_str(&format!(" +{}", marker.grouped.len()));
            }
        }
        let prior = previous.map_or(&[][..], |b| b.markers.as_slice());
        for marker in prior {
            if !batch.markers.contains(marker) {
                batch.dirty.push(marker.bounds());
            }
        }
        for marker in &batch.markers {
            if !prior.contains(marker) {
                batch.dirty.push(marker.bounds());
            }
        }
        roster
            .sort_by(|a, b| a.agent.workstream.cmp(&b.agent.workstream).then(a.badge.cmp(b.badge)));
        Ok(Frame { roster, batch })
    }
}

/// Search a bounded neighborhood on a common grid. If no safe cell exists,
/// retain the roster entry instead of covering a control or another callout.
fn place(options: &Layout<'_>, point: Point, tips: &[Rect], placed: &[Marker]) -> Option<Rect> {
    let area = options.viewport;
    let step = options.cell.map(|n| n + 4.0);
    if !options.cell.iter().all(|n| n.is_finite() && *n > 0.0) {
        return None;
    }
    let base: Point = std::array::from_fn(|i| {
        area.origin[i] + ((point[i] - area.origin[i]) / step[i]).floor() * step[i]
    });
    let mut best = None;
    let mut distance = f32::INFINITY;
    // A single-column rail needs a longer search than a square pane.
    let capacity: [i32; 2] =
        std::array::from_fn(|i| ((area.size[i] + 4.0) / step[i]).floor().clamp(1.0, 52.0) as i32);
    let radius = |across: i32| (MAX_AGENTS as i32 / across + 2).max(8);
    let dx = radius(capacity[1]).min(capacity[0]);
    let dy = radius(capacity[0]).min(capacity[1]);
    for y in -dy..=dy {
        for x in -dx..=dx {
            let cell = Rect {
                origin: [base[0] + x as f32 * step[0], base[1] + y as f32 * step[1]],
                size: options.cell,
            };
            if !area.contains(cell.origin)
                || (0..2).any(|i| cell.origin[i] + cell.size[i] > area.origin[i] + area.size[i])
            {
                continue;
            }
            let center = cell.center();
            let score = (center[0] - point[0]).hypot(center[1] - point[1]);
            if score < distance
                && !options.reserved.iter().chain(tips).any(|r| r.overlaps(cell))
                && !placed.iter().any(|m| m.callout.overlaps(cell))
            {
                distance = score;
                best = Some(cell);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCOPE: Scope = Scope { project: 1, run: 1 };
    const BROWSER: Surface = Surface::Browser { session: 1, tab: 1 };

    fn binding(surface: Surface) -> Binding {
        Binding { scope: SCOPE, surface, revision: 1 }
    }

    fn target(surface: Surface) -> Target {
        let anchor = match surface {
            Surface::Desktop { .. } => Anchor::Desktop { window: 1, screen_px: [10, 10] },
            _ => Anchor::Browser { frame: 1, element: 1 },
        };
        Target { binding: binding(surface), anchor }
    }

    fn agent(id: Id) -> Agent {
        Agent {
            id,
            name: format!("Agent {id}"),
            role: "Code".into(),
            workstream: "ui".into(),
            job: "cards".into(),
        }
    }

    fn event(agent: Id, sequence: u64, at_ms: u64, state: State, action: Action) -> Event {
        Event {
            scope: SCOPE,
            agent,
            sequence,
            at_ms,
            change: 1,
            action,
            state,
            target: Some(target(BROWSER)),
        }
    }

    fn presence(agents: &[Id]) -> Presence {
        let mut p = Presence::new(SCOPE, NonZeroU64::new(1_000).unwrap());
        for &id in agents {
            p.register(agent(id)).unwrap();
        }
        p
    }

    fn feed(p: &mut Presence, e: Event, now: u64) -> Result<(), Reject> {
        p.ingest(e, now, |_| true, |_| {})
    }

    fn options(view: View, surface: Surface) -> Layout<'static> {
        Layout {
            binding: binding(surface),
            view,
            viewport: Rect { origin: [0.0, 0.0], size: [800.0, 600.0] },
            cell: [60.0, 20.0],
            reserved: &[],
            reduced_motion: false,
            owner: None,
            projection_epoch: 0,
        }
    }

    #[test]
    fn registration_caps_at_fifty_and_keeps_badges() {
        let mut p = presence(&[]);
        for id in 0..MAX_AGENTS as Id {
            p.register(agent(id)).unwrap();
        }
        assert_eq!(p.register(agent(999)), Err(Reject::Capacity));
        let mut renamed = agent(0);
        renamed.job = "table".into();
        assert!(p.register(renamed).is_ok(), "reassignment is not a new slot");
        feed(&mut p, event(0, 1, 0, State::Working, Action::Edit), 0).unwrap();
        let frame =
            p.layout(&options(View::Team, BROWSER), None, |_| Some([100.0, 100.0])).unwrap();
        assert_eq!(frame.roster[0].badge, "01");
        assert_eq!(frame.roster[0].agent.job, "table");
    }

    #[test]
    fn ingest_rejects_foreign_unknown_stale_and_invalid_events() {
        let mut p = presence(&[1]);
        let mut foreign = event(1, 1, 0, State::Working, Action::Observe);
        foreign.scope.project = 2;
        assert_eq!(feed(&mut p, foreign, 0), Err(Reject::Scope));
        let mut foreign_target = event(1, 1, 0, State::Working, Action::Observe);
        foreign_target.target.as_mut().unwrap().binding.scope.run = 9;
        assert_eq!(feed(&mut p, foreign_target, 0), Err(Reject::Scope));
        assert_eq!(
            feed(&mut p, event(7, 1, 0, State::Working, Action::Observe), 0),
            Err(Reject::UnknownAgent)
        );
        assert_eq!(
            feed(&mut p, event(1, 1, 50, State::Working, Action::Observe), 10),
            Err(Reject::Stale),
            "events from the future are rejected"
        );
        let mut wrong_anchor = event(1, 1, 0, State::Working, Action::Observe);
        wrong_anchor.target.as_mut().unwrap().anchor = Anchor::Editor { bytes: 0..4 };
        assert_eq!(feed(&mut p, wrong_anchor, 0), Err(Reject::InvalidTarget));
        feed(&mut p, event(1, 5, 10, State::Working, Action::Observe), 10).unwrap();
        assert_eq!(
            feed(&mut p, event(1, 5, 11, State::Working, Action::Observe), 11),
            Err(Reject::Stale),
            "a repeated sequence is dropped"
        );
        assert_eq!(
            feed(&mut p, event(1, 6, 9, State::Working, Action::Observe), 11),
            Err(Reject::Stale),
            "time cannot go backwards"
        );
    }

    #[test]
    fn mobile_anchors_must_fit_the_frame() {
        let mut p = presence(&[1]);
        let mobile = Surface::Mobile { session: 1, app: 1, preview: false };
        let mut e = event(1, 1, 0, State::Working, Action::Observe);
        e.target = Some(Target {
            binding: binding(mobile),
            anchor: Anchor::Mobile {
                size: [100, 200],
                scale_milli: 1000,
                quarter_turns: 0,
                insets: [0, 10, 0, 10],
                start: [50, 50],
                gesture: Gesture::Swipe { end: [50, 250] },
            },
        });
        assert_eq!(feed(&mut p, e.clone(), 0), Err(Reject::InvalidTarget));
        if let Some(Target { anchor: Anchor::Mobile { gesture, .. }, .. }) = e.target.as_mut() {
            *gesture = Gesture::Swipe { end: [50, 150] };
        }
        assert_eq!(feed(&mut p, e, 0), Ok(()));
    }

    #[test]
    fn a_stale_target_is_parked_but_its_state_is_kept() {
        let mut p = presence(&[1]);
        let mut delivered = None;
        p.ingest(
            event(1, 1, 0, State::Verified, Action::Verify),
            0,
            |_| false,
            |e| delivered = Some(e.clone()),
        )
        .unwrap();
        let delivered = delivered.expect("accepted events are delivered");
        assert!(delivered.target.is_none());
        let frame =
            p.layout(&options(View::Team, BROWSER), None, |_| Some([100.0, 100.0])).unwrap();
        assert!(frame.batch.markers.is_empty());
        assert_eq!(frame.roster.len(), 1);
        assert_eq!(frame.roster[0].marker, None);
        assert_eq!(frame.roster[0].last_verified, Some(1));
        assert!(frame.roster[0].accessible_label.contains("No current target"));
    }

    #[test]
    fn events_expire_and_idle_frames_do_no_work() {
        let mut p = presence(&[1]);
        assert!(!p.begin_frame(0), "nothing to draw yet");
        feed(&mut p, event(1, 1, 0, State::Working, Action::Observe), 0).unwrap();
        assert_eq!(p.next_expiry_ms(), Some(1_000));
        assert!(p.begin_frame(500));
        assert!(!p.begin_frame(600), "no change means no redraw");
        assert!(p.begin_frame(1_000), "expiry redraws once");
        assert_eq!(p.next_expiry_ms(), None);
        let frame = p.layout(&options(View::Team, BROWSER), None, |_| Some([1.0, 1.0])).unwrap();
        assert!(frame.roster.is_empty());
        p.remove(1);
        assert!(p.begin_frame(1_001));
    }

    #[test]
    fn team_view_groups_nearby_agents_and_keeps_every_row() {
        let mut p = presence(&[1, 2]);
        feed(&mut p, event(1, 1, 0, State::Working, Action::Observe), 0).unwrap();
        feed(&mut p, event(2, 1, 0, State::Working, Action::Observe), 0).unwrap();
        let frame =
            p.layout(&options(View::Team, BROWSER), None, |_| Some([200.0, 200.0])).unwrap();
        assert_eq!(frame.batch.markers.len(), 1);
        assert_eq!(frame.batch.markers[0].grouped, vec![2]);
        assert!(frame.batch.markers[0].label.ends_with(" +1"));
        assert_eq!(frame.roster.len(), 2);
        assert!(frame.roster.iter().all(|r| r.marker == Some(0)));
    }

    #[test]
    fn swarm_view_places_callouts_without_collisions() {
        let ids: Vec<Id> = (1..=20).collect();
        let mut p = presence(&ids);
        for &id in &ids {
            feed(&mut p, event(id, 1, 0, State::Working, Action::Observe), 0).unwrap();
        }
        let stop = [Rect { origin: [380.0, 0.0], size: [40.0, 40.0] }];
        let mut opts = options(View::Swarm, BROWSER);
        opts.reserved = &stop;
        let frame = p.layout(&opts, None, |_| Some([400.0, 60.0])).unwrap();
        let markers = &frame.batch.markers;
        assert_eq!(markers.len(), 20, "no agent is silently hidden");
        for (i, a) in markers.iter().enumerate() {
            assert!(!a.callout.overlaps(stop[0]), "the Stop control stays clear");
            assert!(markers[i + 1..].iter().all(|b| !a.callout.overlaps(b.callout)));
            assert_eq!(a.label.len(), 2, "swarm labels are two-character badges");
        }
    }

    #[test]
    fn owner_editor_and_verified_markers_look_different() {
        let mut p = presence(&[1, 2, 3]);
        feed(&mut p, event(1, 1, 0, State::Working, Action::Observe), 0).unwrap();
        feed(&mut p, event(2, 1, 0, State::Working, Action::Edit), 0).unwrap();
        feed(&mut p, event(3, 1, 0, State::Verified, Action::Verify), 0).unwrap();
        let mut opts = options(View::Swarm, BROWSER);
        opts.owner = Some(1);
        let mut n: f32 = 0.0;
        let frame = p
            .layout(&opts, None, |_| {
                n += 200.0;
                Some([n, 300.0])
            })
            .unwrap();
        let by = |id| frame.batch.markers.iter().find(|m| m.agent == id).unwrap();
        assert_eq!((by(1).shape, by(1).tone), (Shape::Hollow, Tone::SolidGreen));
        assert_eq!((by(2).shape, by(2).tone), (Shape::Brackets, Tone::Mint));
        assert!(by(2).pulse);
        assert_eq!((by(3).shape, by(3).tone), (Shape::Check, Tone::Mint));
        assert!(by(3).success);
        opts.reduced_motion = true;
        let calm = p.layout(&opts, None, |_| Some([300.0, 300.0])).unwrap();
        assert!(calm.batch.markers.iter().all(|m| !m.pulse && !m.success));
    }

    #[test]
    fn the_desktop_owner_accents_the_real_cursor() {
        let desktop = Surface::Desktop { desktop: 1 };
        let mut p = presence(&[1]);
        let mut e = event(1, 1, 0, State::Working, Action::Select);
        e.target = Some(target(desktop));
        feed(&mut p, e, 0).unwrap();
        let mut opts = options(View::Focus(1), desktop);
        opts.owner = Some(1);
        let frame = p.layout(&opts, None, |_| Some([100.0, 100.0])).unwrap();
        assert_eq!(frame.batch.markers[0].shape, Shape::SystemAccent);
    }

    #[test]
    fn focus_view_draws_one_agent_and_lists_all() {
        let mut p = presence(&[1, 2]);
        feed(&mut p, event(1, 1, 0, State::Working, Action::Observe), 0).unwrap();
        feed(&mut p, event(2, 1, 0, State::Blocked, Action::Observe), 0).unwrap();
        let frame =
            p.layout(&options(View::Focus(1), BROWSER), None, |_| Some([100.0, 100.0])).unwrap();
        assert_eq!(frame.batch.markers.len(), 1);
        assert_eq!(frame.batch.markers[0].agent, 1);
        assert_eq!(frame.roster.len(), 2, "a blocked agent stays in the roster");
        assert!(State::Blocked.needs_attention());
    }

    #[test]
    fn points_outside_the_viewport_and_other_surfaces_are_not_drawn() {
        let mut p = presence(&[1]);
        feed(&mut p, event(1, 1, 0, State::Working, Action::Observe), 0).unwrap();
        let off = p.layout(&options(View::Team, BROWSER), None, |_| Some([900.0, 10.0])).unwrap();
        assert!(off.batch.markers.is_empty());
        let other = Surface::Browser { session: 1, tab: 2 };
        let elsewhere =
            p.layout(&options(View::Team, other), None, |_| Some([10.0, 10.0])).unwrap();
        assert!(elsewhere.batch.markers.is_empty());
        let mut foreign = options(View::Team, BROWSER);
        foreign.binding.scope.project = 5;
        assert!(matches!(p.layout(&foreign, None, |_| None), Err(Reject::Scope)));
    }

    #[test]
    fn unchanged_frames_have_no_dirty_rects() {
        let mut p = presence(&[1]);
        feed(&mut p, event(1, 1, 0, State::Working, Action::Observe), 0).unwrap();
        let opts = options(View::Team, BROWSER);
        let first = p.layout(&opts, None, |_| Some([100.0, 100.0])).unwrap();
        assert!(!first.batch.dirty.is_empty());
        let batch = first.batch;
        let second = p.layout(&opts, Some(&batch), |_| Some([100.0, 100.0])).unwrap();
        assert!(second.batch.dirty.is_empty());
        let batch = second.batch;
        p.remove(1);
        let third = p.layout(&opts, Some(&batch), |_| Some([100.0, 100.0])).unwrap();
        assert_eq!(third.batch.dirty.len(), 1, "the removed marker's area is repainted");
    }

    #[test]
    fn mobile_frames_are_letterboxed_not_stretched() {
        let pane = Rect { origin: [0.0, 0.0], size: [200.0, 100.0] };
        assert_eq!(pane.mobile_point([100, 100], [0, 0]), Some([50.0, 0.0]));
        assert_eq!(pane.mobile_point([100, 100], [99, 99]), Some([149.0, 99.0]));
        assert_eq!(pane.mobile_point([100, 100], [100, 0]), None);
    }

    #[test]
    fn tool_inputs_name_their_file_and_lines() {
        let edit = r#"{"file_path":"C:/w/src/a.rs","old_string":"fn a() {}","new_string":"x"}"#;
        assert_eq!(
            file_anchor(edit),
            Some(FileAnchor {
                path: "C:/w/src/a.rs".into(),
                lines: None,
                find: Some("fn a() {}".into())
            })
        );
        let read = r#"{"file_path":"src/b.rs","offset":10,"limit":5}"#;
        assert_eq!(file_anchor(read).unwrap().lines, Some(9..14));
        let multi = r#"{"file_path":"c.rs","edits":[{"old_string":"one","new_string":"two"}]}"#;
        assert_eq!(file_anchor(multi).unwrap().find.as_deref(), Some("one"));
        assert_eq!(
            file_anchor(r#"{"pattern":"*.rs","path":"src/**/*.rs"}"#),
            None,
            "globs are not files"
        );
        assert_eq!(file_anchor(r#"{"command":"ls"}"#), None);
        assert_eq!(file_anchor("not json"), None);
        assert_eq!(badge("Mercury"), "ME");
        assert_eq!(badge("io"), "IO");
    }

    #[test]
    fn protocol_events_map_to_states() {
        let running = AgentEvent::Status { status: ChatStatus::Running };
        assert_eq!(protocol_state(&running), Some(State::Working));
        assert_eq!(protocol_state(&AgentEvent::TurnInterrupted), Some(State::Cancelled));
        let error = AgentEvent::Status { status: ChatStatus::Error };
        assert_eq!(protocol_state(&error), Some(State::Failed));
    }
}
