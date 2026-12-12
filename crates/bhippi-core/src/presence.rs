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
