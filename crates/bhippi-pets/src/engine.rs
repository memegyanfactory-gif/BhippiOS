//! One pet's life: what it is doing, where it is, which frame shows, its
//! effects, and how it reacts to Bhippi's chats and to the user. Pure
//! logic, driven by [`Engine::tick`]; the overlay draws [`Engine::draw_pet`]
//! and [`Engine::draw_fx`].

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::anim::{AnimEvent, Player};
use crate::behaviour::{self, Choice, Rng, Traits};
use crate::manifest::{EffectKind, Motion, Personality};
use crate::physics::{self, AirResult, Body, GRAVITY, Vec2};
use crate::render::{Canvas, Glyph};
use crate::sprite::Pet;
use crate::surface::{self, Layout, Rect, Surface, SurfaceKind};

/// A chat's state, as the pet cares about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatState {
    #[default]
    Idle,
    Queued,
    Running,
    /// Waiting for the user (an approval or a question).
    Waiting,
    Error,
    Done,
}

/// Something the pet reacts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaction {
    ChatStarted(String),
    NeedsYou(String),
    Done(String),
    Failed(String),
    Typing,
    Click,
    DoubleClick,
    Sleep,
}

/// Where the user said to go next, in order.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Walk {
        x: f32,
        run: bool,
    },
    /// Jump onto surface `key` at `x`.
    Jump {
        key: String,
        x: f32,
    },
    Fly {
        key: String,
        x: f32,
    },
    Perform {
        anim: String,
        loops: u32,
    },
    Signature,
    Sit {
        secs: f32,
        watch: Option<f32>,
    },
    Idle {
        secs: f32,
    },
    Hop,
    Face(f32),
    Bubble(Glyph),
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Idle {
        until: f64,
    },
    Sit {
        until: f64,
    },
    Sleep {
        until: Option<f64>,
    },
    Walk {
        target: f32,
        run: bool,
    },
    Perform {
        anim: String,
        loops: u32,
    },
    Dash {
        anim: String,
        target: f32,
        turns: u32,
    },
    /// In the air; `anim` overrides jump/fall (a leap).
    Air {
        anim: Option<String>,
    },
    Fly {
        anim: String,
        to: Vec2,
        key: Option<String>,
    },
    Land,
    Dragged,
    Follow {
        until: f64,
    },
}

/// One effect on screen.
#[derive(Debug, Clone)]
struct Live {
    fx: String,
    kind: EffectKind,
    pos: Vec2,
    vel: Vec2,
    /// The far end, for lines and beams.
    to: Vec2,
    age: f32,
    ttl: f32,
    flip: bool,
    gravity: bool,
    /// Stays with the pet (offset from its feet, right-facing) while this
    /// animation plays.
    attached: Option<(Vec2, String)>,
    /// Walks along this surface (minions).
    walker: Option<String>,
}

#[derive(Debug, Clone)]
struct Bubble {
    glyph: Glyph,
    pos: Vec2,
    vel: Vec2,
    age: f32,
    ttl: f32,
}

#[derive(Debug, Clone)]
struct Drag {
    /// Feet relative to the cursor.
    offset: Vec2,
    trail: VecDeque<(f64, Vec2)>,
}

/// The user's settings that change how the pet behaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    /// Screen pixels per sprite pixel.
    pub scale: f32,
    pub personality: Personality,
    pub reacts: bool,
}

pub struct Engine {
    pub pet: Arc<Pet>,
    s: f32,
    traits: Traits,
    personality: Personality,
    reacts: bool,
    rng: Rng,
    pub body: Body,
    facing_right: bool,
    player: Player,
    state: State,
    plan: VecDeque<Step>,
    time: f64,
    layout: Layout,
    surfaces: Vec<Surface>,
    effects: Vec<Live>,
    bubbles: Vec<Bubble>,
    chats: HashMap<String, ChatState>,
    chats_known: bool,
    queue: VecDeque<Reaction>,
    cursor: Option<Vec2>,
    /// Seconds since the user last did anything.
    user_idle: f32,
    last_typing: f64,
    shake: Option<(String, f32)>,
    drag: Option<Drag>,
    portal_to: Option<Vec2>,
    next_zz: f64,
    /// Something changed that needs drawing.
    dirty: bool,
    placed: bool,
}

/// How long typing keeps it watching.
const WATCH_SECS: f32 = 3.;
/// User idle before it sleeps.
const SLEEP_AFTER: f32 = 300.;
const WALK: f32 = 34.;
const RUN: f32 = 80.;
const DASH: f32 = 150.;
const FLY: f32 = 90.;
const ACCEL: f32 = 140.;

impl Engine {
    pub fn new(pet: Arc<Pet>, tuning: Tuning, seed: u64) -> Self {
        let first = pet.strip("idle").0.to_string();
        let spec = &pet.manifest.animations[&first];
        let player = Player::new(&first, spec.frames, spec.fps, spec.looping);
        Self {
            s: tuning.scale.max(1.),
            traits: Traits::of(tuning.personality),
            personality: tuning.personality,
            reacts: tuning.reacts,
            rng: Rng::new(seed),
            body: Body::default(),
            facing_right: true,
            player,
            state: State::Idle { until: 1. },
            plan: VecDeque::new(),
            time: 0.,
            layout: Layout::default(),
            surfaces: Vec::new(),
            effects: Vec::new(),
            bubbles: Vec::new(),
            chats: HashMap::new(),
            chats_known: false,
            queue: VecDeque::new(),
            cursor: None,
            user_idle: 0.,
            last_typing: f64::NEG_INFINITY,
            shake: None,
            drag: None,
            portal_to: None,
            next_zz: 0.,
            dirty: true,
            placed: false,
            pet,
        }
    }

    // ------------------------------------------------------------ inputs

    pub fn set_tuning(&mut self, t: Tuning) {
        let ratio = t.scale.max(1.) / self.s;
        self.s = t.scale.max(1.);
        if (ratio - 1.).abs() > 1e-3 {
            self.body.vel.x *= ratio;
            self.body.vel.y *= ratio;
            self.surfaces = self.layout.surfaces(self.width(), self.height());
        }
        self.personality = t.personality;
        self.traits = Traits::of(t.personality);
        self.reacts = t.reacts;
        self.dirty = true;
    }

    pub fn tuning(&self) -> Tuning {
        Tuning { scale: self.s, personality: self.personality, reacts: self.reacts }
    }

    /// A new layout (panels moved, the window resized).
    pub fn set_layout(&mut self, layout: Layout) {
        if layout == self.layout && self.placed {
            return;
        }
        self.surfaces = layout.surfaces(self.width(), self.height());
        self.layout = layout;
        if !self.placed {
            self.place();
            return;
        }
        if self.body.ground.is_some() && !self.body.ride(&self.surfaces) {
            self.fall();
        }
        // Outside the new bounds: drop in from the top.
        let b = self.layout.bounds;
        if !matches!(self.state, State::Dragged)
            && (self.body.pos.x < b.x
                || self.body.pos.x > b.right()
                || self.body.pos.y > b.bottom() + 1.)
        {
            self.body.pos = Vec2::new(self.body.pos.x.clamp(b.x + 20., b.right() - 20.), b.y);
            self.fall();
        }
        self.dirty = true;
    }

    /// Puts the pet on a surface the first time it gets a layout.
    fn place(&mut self) {
        let pick = self
            .surfaces
            .iter()
            .filter(|s| s.kind == SurfaceKind::Panel)
            .max_by(|a, b| {
                let focus = |s: &Surface| self.layout.panel(&s.key).is_some_and(|p| p.focused);
                (focus(a), a.width())
                    .partial_cmp(&(focus(b), b.width()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .or_else(|| self.surfaces.iter().find(|s| s.kind == SurfaceKind::Floor))
            .cloned();
        if let Some(s) = pick {
            let x = s.x1 - (s.width() * 0.15).max(self.width());
            self.body.pos = Vec2::new(s.clamp(x, self.width()), s.y);
            self.body.land_on(&s);
            self.placed = true;
            self.facing_right = false;
            self.set_state(State::Idle { until: self.time + 1.5 });
            self.bubble(Glyph::Sparkle);
        }
    }

    /// Puts the pet at `pos` (a new pet taking the old one's place) and lets it fall.
    pub fn drop_at(&mut self, pos: Vec2) {
        if self.layout.bounds.is_empty() {
            return;
        }
        self.placed = true;
        self.body = Body { pos, ..Body::default() };
        self.plan.clear();
        self.set_state(State::Air { anim: None });
        self.bubble(Glyph::Sparkle);
    }

    /// The chats' states; changes become reactions.
    pub fn set_chats(&mut self, chats: &[(String, ChatState)]) {
        let new: HashMap<String, ChatState> = chats.iter().cloned().collect();
        if self.chats_known && self.reacts {
            for (id, &now) in &new {
                let before = self.chats.get(id).copied().unwrap_or_default();
                if before == now {
                    continue;
                }
                let r = match now {
                    ChatState::Running if before != ChatState::Waiting => {
                        Reaction::ChatStarted(id.clone())
                    }
                    ChatState::Waiting => Reaction::NeedsYou(id.clone()),
                    ChatState::Error => Reaction::Failed(id.clone()),
                    ChatState::Done | ChatState::Idle if before == ChatState::Running => {
                        Reaction::Done(id.clone())
                    }
                    _ => continue,
                };
                self.react(r);
            }
        }
        self.chats = new;
        self.chats_known = true;
    }

    pub fn set_cursor(&mut self, cursor: Option<Vec2>) {
        self.cursor = cursor;
    }

    /// Seconds since the user's last input (anywhere).
    pub fn set_user_idle(&mut self, secs: f32) {
        let was = self.user_idle;
        self.user_idle = secs;
        // Back from away: wake up.
        if was > SLEEP_AFTER && secs < 2. && matches!(self.state, State::Sleep { until: None }) {
            self.wake();
        }
    }

    pub fn react(&mut self, r: Reaction) {
        if r == Reaction::Typing {
            self.last_typing = self.time;
            if matches!(self.state, State::Sit { .. }) || self.queue.contains(&Reaction::Typing) {
                if let State::Sit { until } = &mut self.state {
                    *until = until.max(self.time + WATCH_SECS as f64);
                }
                return;
            }
        }
        if self.queue.len() < 6 {
            self.queue.push_back(r);
        }
    }

    // ------------------------------------------------------------ pointer

    /// The pointer pressed on the pet at `at` and moved: pick it up.
    pub fn grab(&mut self, at: Vec2) {
        let feet = self.body.pos;
        // Held a little above the feet, so it dangles from the scruff.
        let offset = Vec2::new(feet.x - at.x, (feet.y - at.y).max(self.height() * 0.55));
        self.drag = Some(Drag { offset, trail: VecDeque::from([(self.time, at)]) });
        self.body.ground = None;
        self.body.vel = Vec2::default();
        self.plan.clear();
        self.effects.retain(|e| e.attached.is_none());
        self.set_state(State::Dragged);
        self.drag_to(at);
    }

    pub fn drag_to(&mut self, at: Vec2) {
        let Some(drag) = &mut self.drag else { return };
        drag.trail.push_back((self.time, at));
        while drag.trail.len() > 8 {
            drag.trail.pop_front();
        }
        let target = Vec2::new(at.x + drag.offset.x, at.y + drag.offset.y);
        // Lean into the motion.
        let dx = target.x - self.body.pos.x;
        if dx.abs() > 1. {
            self.facing_right = dx > 0.;
        }
        self.body.pos = target;
        self.dirty = true;
    }

    /// Let go: it falls (thrown with the pointer's last speed).
    pub fn release(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        let mut vel = Vec2::default();
        if let (Some(&(t0, a)), Some(&(t1, b))) = (drag.trail.front(), drag.trail.back())
            && t1 - t0 > 0.01
        {
            let dt = (t1 - t0) as f32;
            vel = Vec2::new((b.x - a.x) / dt, (b.y - a.y) / dt);
        }
        let max = 900. * self.s / 2.;
        let len = vel.len();
        if len > max {
            vel = Vec2::new(vel.x / len * max, vel.y / len * max);
        }
        self.body.vel = vel;
        self.set_state(State::Air { anim: None });
    }

    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether screen point (`x`, `y`) is on one of the pet's pixels.
    pub fn hit(&self, x: f32, y: f32) -> bool {
        let (left, top, w, h) = self.sprite_box();
        if x < left || y < top || x >= left + w || y >= top + h {
            return false;
        }
        let mut ix = ((x - left) / self.s) as i32;
        let iy = ((y - top) / self.s) as i32;
        let (_, strip) = self.pet.strip(&self.player.name);
        if self.flipped() {
            ix = strip.fw as i32 - 1 - ix;
        }
        strip.frame(self.player.frame).get(ix, iy) >> 24 != 0
    }

    // ------------------------------------------------------------ queries

    pub fn width(&self) -> f32 {
        self.pet.size()[0] as f32 * self.s
    }
    pub fn height(&self) -> f32 {
        self.pet.size()[1] as f32 * self.s
    }
    pub fn scale(&self) -> f32 {
        self.s
    }
    pub fn anim(&self) -> &str {
        &self.player.name
    }
    pub fn frame(&self) -> u32 {
        self.player.frame
    }
    pub fn layout(&self) -> &Layout {
        &self.layout
    }
    pub fn is_placed(&self) -> bool {
        self.placed
    }
    pub fn state_name(&self) -> &'static str {
        match self.state {
            State::Idle { .. } => "idle",
            State::Sit { .. } => "sit",
            State::Sleep { .. } => "sleep",
            State::Walk { .. } => "walk",
            State::Perform { .. } => "perform",
            State::Dash { .. } => "dash",
            State::Air { .. } => "air",
            State::Fly { .. } => "fly",
            State::Land => "land",
            State::Dragged => "dragged",
            State::Follow { .. } => "follow",
        }
    }

    fn flipped(&self) -> bool {
        self.facing_right == self.pet.manifest.faces_left
    }

    fn shake_dy(&self) -> f32 {
        match (&self.shake, &self.body.ground) {
            (Some((key, t)), Some(g)) if key == g => {
                let k = 1. - t / 0.6;
                (t * 70.).sin() * 2. * self.s * k.max(0.)
            }
            _ => 0.,
        }
    }

    /// The sprite's box on screen: left, top, width, height.
    pub fn sprite_box(&self) -> (f32, f32, f32, f32) {
        let anchor = self.pet.manifest.anchor_of(&self.player.name);
        let (_, strip) = self.pet.strip(&self.player.name);
        let ax = if self.flipped() { strip.fw as f32 - 1. - anchor[0] } else { anchor[0] };
        // The anchor pixel's bottom edge sits on the feet line.
        let left = (self.body.pos.x - (ax + 0.5) * self.s).round();
        let top = (self.body.pos.y - (anchor[1] + 1.) * self.s + self.shake_dy()).round();
        (left, top, strip.fw as f32 * self.s, strip.fh as f32 * self.s)
    }

    /// Something moves, so it should be drawn at up to 30 fps.
    pub fn is_moving(&self) -> bool {
        matches!(
            self.state,
            State::Walk { .. }
                | State::Air { .. }
                | State::Fly { .. }
                | State::Dash { .. }
                | State::Dragged
        ) || matches!(self.state, State::Follow { .. }) && self.body.vel.x != 0.
            || !self.effects.is_empty()
            || !self.bubbles.is_empty()
            || self.shake.is_some()
    }

    /// Seconds until the picture next changes (for an idle overlay to sleep).
    pub fn next_change(&self) -> f32 {
        if self.is_moving() || !self.queue.is_empty() || !self.placed {
            return 1. / 30.;
        }
        let mut next = self.player.until_next_frame().unwrap_or(5.);
        let until = match &self.state {
            State::Idle { until } | State::Sit { until } | State::Follow { until } => Some(*until),
            State::Sleep { until } => Some(until.unwrap_or(self.next_zz).min(self.next_zz)),
            _ => None,
        };
        if let Some(until) = until {
            next = next.min(((until - self.time) as f32).max(0.001));
        }
        next.clamp(0.001, 5.)
    }

    /// Takes the "needs drawing" flag.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    // ------------------------------------------------------------ the step

    pub fn tick(&mut self, dt: f32) {
        let dt = dt.clamp(0., 0.1);
        self.time += dt as f64;
        if !self.placed {
            return;
        }
        self.take_reactions();
        self.update_state(dt);
        let events = self.player.advance(dt);
        if !events.is_empty() {
            self.dirty = true;
        }
        for event in events {
            match event {
                AnimEvent::Frame(f) if self.player.loops == 0 => self.fire_effects(f),
                AnimEvent::Finished => self.anim_finished(),
                AnimEvent::Looped => self.anim_looped(),
                _ => {}
            }
        }
        self.update_effects(dt);
        if let Some((_, t)) = &mut self.shake {
            *t += dt;
            if *t > 0.6 {
                self.shake = None;
            }
            self.dirty = true;
        }
    }

    fn take_reactions(&mut self) {
        if matches!(
            self.state,
            State::Dragged | State::Air { .. } | State::Land | State::Fly { .. }
        ) {
            return;
        }
        let Some(r) = self.queue.pop_front() else { return };
        self.plan.clear();
        let panel_of = |this: &Self, chat: &str| -> Option<(String, f32)> {
            let p = this.layout.chat_panel(chat)?;
            let s = surface::find(&this.surfaces, &p.key)?;
            let x =
                s.clamp(p.rect.x + p.rect.w * (0.25 + 0.5 * this.rng.clone().f()), this.width());
            Some((s.key.clone(), x))
        };
        match r {
            Reaction::ChatStarted(chat) => {
                self.plan.push_back(Step::Bubble(Glyph::Exclaim));
                self.plan.push_back(Step::Perform { anim: "alert".into(), loops: 1 });
                if let Some((key, x)) = panel_of(self, &chat) {
                    self.route(&key, x, true);
                }
                self.plan.push_back(Step::Idle { secs: 0.6 });
            }
            Reaction::NeedsYou(chat) => {
                let target = panel_of(self, &chat);
                if let Some((key, x)) = &target {
                    self.route(key, *x, true);
                }
                let center = self.layout.chat_panel(&chat).map(|p| p.rect.center().0);
                if let Some(cx) = center {
                    self.plan.push_back(Step::Face(cx));
                }
                self.plan.push_back(Step::Hop);
                self.plan.push_back(Step::Bubble(Glyph::Exclaim));
                self.plan.push_back(Step::Hop);
                self.plan.push_back(Step::Bubble(Glyph::Arrow));
                self.plan.push_back(Step::Perform { anim: "alert".into(), loops: 2 });
            }
            Reaction::Done(_) => {
                self.plan.push_back(Step::Bubble(Glyph::Heart));
                if self.rng.chance(0.4) && !self.pet.manifest.signature.is_empty() {
                    self.plan.push_back(Step::Signature);
                } else {
                    self.plan.push_back(Step::Perform { anim: "happy".into(), loops: 2 });
                }
            }
            Reaction::Failed(_) => {
                self.plan.push_back(Step::Bubble(Glyph::Sweat));
                self.plan.push_back(Step::Perform { anim: "sad".into(), loops: 3 });
            }
            Reaction::Typing => {
                let watch =
                    self.layout.panels.iter().find(|p| p.focused).map(|p| p.rect.center().0);
                if matches!(self.state, State::Sleep { .. }) {
                    self.plan.push_back(Step::Perform { anim: "alert".into(), loops: 1 });
                }
                self.plan.push_back(Step::Sit { secs: WATCH_SECS, watch });
            }
            Reaction::Click => {
                if matches!(self.state, State::Sleep { .. }) {
                    self.plan.push_back(Step::Bubble(Glyph::Exclaim));
                    self.plan.push_back(Step::Perform { anim: "alert".into(), loops: 1 });
                } else if self.rng.chance(0.5) {
                    self.plan.push_back(Step::Bubble(Glyph::Heart));
                    self.plan.push_back(Step::Hop);
                    self.plan.push_back(Step::Perform { anim: "happy".into(), loops: 1 });
                } else {
                    self.plan.push_back(Step::Bubble(Glyph::Exclaim));
                    self.plan.push_back(Step::Perform { anim: "alert".into(), loops: 1 });
                }
            }
            Reaction::DoubleClick => self.plan.push_back(Step::Signature),
            Reaction::Sleep => {
                self.plan.clear();
                self.set_state(State::Sleep { until: Some(self.time + 120.) });
                return;
            }
        }
        self.next_step();
    }

    /// Steps that take it to `x` on surface `key`.
    fn route(&mut self, key: &str, x: f32, run: bool) {
        if self.body.ground.as_deref() == Some(key) {
            self.plan.push_back(Step::Walk { x, run });
            return;
        }
        if self.fly_anim().is_some() {
            self.plan.push_back(Step::Fly { key: key.into(), x });
            return;
        }
        // Walk to the nearest spot of this surface, then jump across.
        if let Some(here) = self.ground_surface() {
            let near = here.clamp(x, self.width() * 0.6);
            if (near - self.body.pos.x).abs() > self.width() * 0.5 {
                self.plan.push_back(Step::Walk { x: near, run });
            }
        }
        self.plan.push_back(Step::Jump { key: key.into(), x });
    }

    fn ground_surface(&self) -> Option<&Surface> {
        surface::find(&self.surfaces, self.body.ground.as_deref()?)
    }

    fn fly_anim(&self) -> Option<String> {
        self.pet
            .manifest
            .animations
            .iter()
            .find(|(_, a)| a.motion == Motion::Fly)
            .map(|(n, _)| n.clone())
            .or_else(|| self.pet.manifest.animations.contains_key("fly").then(|| "fly".into()))
    }

    /// Starts the next planned step, or decides what to do.
    fn next_step(&mut self) {
        while let Some(step) = self.plan.pop_front() {
            match step {
                Step::Face(x) => self.facing_right = x >= self.body.pos.x,
                Step::Bubble(g) => self.bubble(g),
                Step::Walk { x, run } => {
                    let Some(s) = self.ground_surface() else { continue };
                    let target = s.clamp(x, self.width() * 0.5);
                    if (target - self.body.pos.x).abs() < 2. {
                        continue;
                    }
                    self.facing_right = target > self.body.pos.x;
                    return self.set_state(State::Walk { target, run });
                }
                Step::Jump { key, x } => {
                    let Some(s) = surface::find(&self.surfaces, &key).cloned() else { continue };
                    let to = Vec2::new(s.clamp(x, self.width() * 0.5), s.y);
                    self.jump_to(to);
                    return;
                }
                Step::Fly { key, x } => {
                    let Some(s) = surface::find(&self.surfaces, &key).cloned() else { continue };
                    let to = Vec2::new(s.clamp(x, self.width() * 0.5), s.y);
                    let anim = self.fly_anim().unwrap_or_else(|| "jump".into());
                    self.body.ground = None;
                    self.facing_right = to.x >= self.body.pos.x;
                    return self.set_state(State::Fly { anim, to, key: Some(key) });
                }
                Step::Perform { anim, loops } => return self.perform(&anim, loops),
                Step::Signature => return self.signature(),
                Step::Sit { secs, watch } => {
                    if let Some(x) = watch {
                        self.facing_right = x >= self.body.pos.x;
                    }
                    return self.set_state(State::Sit { until: self.time + secs as f64 });
                }
                Step::Idle { secs } => {
                    return self.set_state(State::Idle { until: self.time + secs as f64 });
                }
                Step::Hop => {
                    self.body.ground = None;
                    self.body.vel =
                        Vec2::new(0., -(2. * GRAVITY * self.s * self.height() * 0.45).sqrt());
                    return self.set_state(State::Air { anim: None });
                }
            }
        }
        self.decide();
    }

    /// What to do when nothing is planned.
    fn decide(&mut self) {
        // Busy chats keep it near them.
        if self.reacts && self.busy_step().is_some() {
            return;
        }
        if self.user_idle >= SLEEP_AFTER {
            return self.set_state(State::Sleep { until: None });
        }
        if (self.time - self.last_typing) < WATCH_SECS as f64 {
            return self.set_state(State::Sit { until: self.last_typing + WATCH_SECS as f64 });
        }
        let ctx = behaviour::Context {
            has_signature: !self.pet.manifest.signature.is_empty(),
            cursor_near: self.cursor.is_some_and(|c| self.layout.bounds.contains(c.x, c.y)),
            can_explore: self.surfaces.len() > 1,
            user_idle_min: self.user_idle / 60.,
        };
        let t = self.traits;
        match behaviour::decide(&t, &ctx, &mut self.rng) {
            Choice::Idle => {
                let secs = self.rng.range(t.idle);
                self.set_state(State::Idle { until: self.time + secs as f64 });
            }
            Choice::Wander | Choice::Run => {
                let run = matches!(behaviour::decide(&t, &ctx, &mut self.rng), Choice::Run);
                if let Some(s) = self.ground_surface().cloned() {
                    let x = self.rng.range((s.x0, s.x1));
                    self.plan.push_back(Step::Walk { x, run });
                    let secs = self.rng.range(t.idle) * 0.6;
                    self.plan.push_back(Step::Idle { secs });
                    self.next_step();
                } else {
                    self.set_state(State::Idle { until: self.time + 1. });
                }
            }
            Choice::Sit => {
                let secs = self.rng.range(t.rest);
                self.set_state(State::Sit { until: self.time + secs as f64 });
            }
            Choice::Nap => {
                let secs = self.rng.range(t.rest) * 1.5;
                self.set_state(State::Sleep { until: Some(self.time + secs as f64) });
            }
            Choice::ShowOff => self.signature(),
            Choice::Follow => {
                let secs = self.rng.range((3., 6.));
                self.set_state(State::Follow { until: self.time + secs as f64 });
            }
            Choice::Explore => {
                let here = self.body.ground.clone();
                let others: Vec<Surface> = self
                    .surfaces
                    .iter()
                    .filter(|s| Some(&s.key) != here.as_ref() && s.width() > self.width() * 2.)
                    .cloned()
                    .collect();
                match self.rng.pick(&others).cloned() {
                    Some(s) => {
                        let x = self.rng.range((s.x0, s.x1));
                        self.route(&s.key, x, false);
                        self.next_step();
                    }
                    None => self.set_state(State::Idle { until: self.time + 1. }),
                }
            }
        }
    }

    /// While a chat works: stay by its panel and keep busy.
    fn busy_step(&mut self) -> Option<()> {
        let running: Vec<String> = self
            .chats
            .iter()
            .filter(|(_, s)| matches!(s, ChatState::Running | ChatState::Waiting))
            .map(|(id, _)| id.clone())
            .collect();
        let chat =
            running.iter().find(|c| self.chats[*c] == ChatState::Waiting).or(running.first())?;
        let panel = self.layout.chat_panel(chat)?.clone();
        let s = surface::find(&self.surfaces, &panel.key)?.clone();
        if self.chats[chat] == ChatState::Waiting {
            // Keeps pointing at it now and then.
            let secs = self.rng.range((3., 5.));
            self.facing_right = panel.rect.center().0 >= self.body.pos.x;
            self.plan.push_back(Step::Bubble(Glyph::Exclaim));
            self.plan.push_back(Step::Hop);
            self.plan.push_back(Step::Idle { secs });
            self.next_step_no_decide();
            return Some(());
        }
        if self.body.ground.as_deref() != Some(&s.key) {
            let x = self.rng.range((s.x0, s.x1));
            self.route(&s.key, x, true);
            self.next_step_no_decide();
            return Some(());
        }
        // The busy loop: pace a little, show off, watch.
        match self.rng.next_u64() % 4 {
            0 if !self.pet.manifest.signature.is_empty() => self.signature(),
            1 => {
                let span = self.width() * 2.5;
                let x = s.clamp(self.body.pos.x + self.rng.range((-span, span)), self.width());
                self.plan.push_back(Step::Walk { x, run: self.personality == Personality::Hyper });
                self.next_step_no_decide();
            }
            2 => self.perform("happy", 1),
            _ => {
                let secs = self.rng.range((2., 4.));
                self.facing_right = panel.rect.center().0 >= self.body.pos.x;
                self.set_state(State::Sit { until: self.time + secs as f64 });
            }
        }
        Some(())
    }

    /// Like [`Self::next_step`], but idles instead of deciding when the plan runs out.
    fn next_step_no_decide(&mut self) {
        if self.plan.is_empty() {
            self.set_state(State::Idle { until: self.time + 1. });
        } else {
            self.next_step();
        }
    }

    fn perform(&mut self, anim: &str, loops: u32) {
        let resolved = self.pet.manifest.resolve(anim).to_string();
        self.set_state(State::Perform { anim: resolved, loops: loops.max(1) });
    }

    /// One of its signature moves, moving as the animation says.
    fn signature(&mut self) {
        let sig = self.pet.manifest.signature.clone();
        let Some(anim) = self.rng.pick(&sig).cloned() else {
            return self.perform("happy", 2);
        };
        let spec = &self.pet.manifest.animations[&anim];
        let looping = spec.looping;
        match spec.motion {
            Motion::Dash => {
                let Some(s) = self.ground_surface().cloned() else { return self.perform(&anim, 2) };
                let go_right = if self.body.pos.x - s.x0 < self.width() * 2. {
                    true
                } else if s.x1 - self.body.pos.x < self.width() * 2. {
                    false
                } else {
                    self.rng.chance(0.5)
                };
                let target = if go_right { s.x1 } else { s.x0 };
                let target = s.clamp(target, self.width() * 0.6);
                self.facing_right = go_right;
                let turns = if self.personality == Personality::Hyper { 3 } else { 1 };
                self.set_state(State::Dash { anim, target, turns });
            }
            Motion::Leap => {
                let dir = if self.facing_right { 1. } else { -1. };
                self.body.ground = None;
                self.body.vel = Vec2::new(
                    dir * 110. * self.s,
                    -(2. * GRAVITY * self.s * self.height() * 0.9).sqrt(),
                );
                self.set_state(State::Air { anim: Some(anim) });
                self.fire_effects(0);
            }
            Motion::Fly => {
                let b = self.layout.bounds;
                let here = self.body.pos;
                // A loop through the air, back down somewhere on a surface.
                let others: Vec<Surface> = self.surfaces.clone();
                let dest = self.rng.pick(&others).cloned();
                let (to, key) = match dest {
                    Some(s) => {
                        (Vec2::new(self.rng.range((s.x0 + 20., s.x1 - 20.)), s.y), Some(s.key))
                    }
                    None => (here, self.body.ground.clone()),
                };
                let up = Vec2::new(
                    (here.x + self.rng.range((-160., 160.)) * self.s / 2.)
                        .clamp(b.x + 30., b.right() - 30.),
                    (here.y - self.height() * 2.5).max(b.y + self.height()),
                );
                self.plan.push_front(Step::Fly { key: key.clone().unwrap_or_default(), x: to.x });
                self.body.ground = None;
                self.facing_right = up.x >= here.x;
                self.set_state(State::Fly { anim, to: up, key: None });
            }
            Motion::None => {
                let loops = if looping { 2 + (self.rng.next_u64() % 2) as u32 } else { 1 };
                self.set_state(State::Perform { anim, loops });
            }
        }
    }

    /// Leaps from where it is to `to` on a surface.
    fn jump_to(&mut self, to: Vec2) {
        let from = self.body.pos;
        let apex = self.height() * 0.6 + (from.y - to.y).max(0.) * 0.15;
        self.body.vel = physics::jump_velocity(from, to, apex, GRAVITY * self.s);
        self.body.ground = None;
        self.facing_right = to.x >= from.x;
        self.set_state(State::Air { anim: None });
    }

    fn fall(&mut self) {
        self.body.ground = None;
        if !matches!(self.state, State::Air { .. } | State::Dragged | State::Fly { .. }) {
            self.plan.clear();
            self.set_state(State::Air { anim: None });
        }
    }

    fn wake(&mut self) {
        self.plan.clear();
        self.plan.push_back(Step::Bubble(Glyph::Exclaim));
        self.plan.push_back(Step::Perform { anim: "alert".into(), loops: 1 });
        self.next_step();
    }

    fn set_state(&mut self, state: State) {
        let anim = match &state {
            State::Idle { .. } => "idle".to_string(),
            State::Sit { .. } => "sit".into(),
            State::Sleep { .. } => "sleep".into(),
            State::Walk { run, .. } => if *run { "run" } else { "walk" }.into(),
            State::Follow { .. } => "idle".into(),
            State::Perform { anim, .. } | State::Dash { anim, .. } => anim.clone(),
            State::Air { anim: Some(a) } => a.clone(),
            State::Air { anim: None } => if self.body.vel.y < 0. { "jump" } else { "fall" }.into(),
            State::Fly { anim, .. } => anim.clone(),
            State::Land => "land".into(),
            State::Dragged => "dragged".into(),
        };
        if matches!(state, State::Sleep { .. }) {
            self.next_zz = self.time + 0.8;
        }
        self.state = state;
        self.play(&anim);
        self.dirty = true;
    }

    fn play(&mut self, name: &str) {
        let resolved = self.pet.manifest.resolve(name).to_string();
        if self.player.name == resolved && self.player.looping && !self.player.done {
            return;
        }
        // Attached effects end with their animation.
        self.effects.retain(|e| e.attached.as_ref().is_none_or(|(_, a)| *a == resolved));
        let spec = &self.pet.manifest.animations[&resolved];
        self.player = Player::new(&resolved, spec.frames, spec.fps, spec.looping);
        self.fire_effects(0);
    }

    fn anim_finished(&mut self) {
        match self.state.clone() {
            State::Perform { anim, loops } => {
                if loops > 1 {
                    self.player = {
                        let spec = &self.pet.manifest.animations[&anim];
                        Player::new(&anim, spec.frames, spec.fps, spec.looping)
                    };
                    self.state = State::Perform { anim, loops: loops - 1 };
                    self.fire_effects(0);
                } else {
                    self.finish_portal();
                    self.next_step();
                }
            }
            State::Land => self.next_step(),
            _ => {}
        }
    }

    fn anim_looped(&mut self) {
        if let State::Perform { anim, loops } = self.state.clone() {
            if loops > 1 {
                self.state = State::Perform { anim, loops: loops - 1 };
            } else {
                self.finish_portal();
                self.next_step();
            }
        }
    }

    fn update_state(&mut self, dt: f32) {
        let s = self.s;
        let walls = (
            self.layout.bounds.x + self.width() * 0.3,
            self.layout.bounds.right() - self.width() * 0.3,
        );
        match self.state.clone() {
            State::Idle { until } => {
                if self.time >= until {
                    self.next_step();
                }
            }
            State::Sit { until } => {
                if self.time >= until {
                    self.next_step();
                }
            }
            State::Sleep { until } => {
                if self.time >= self.next_zz {
                    self.next_zz = self.time + 1.4;
                    self.bubble(Glyph::Z);
                }
                if until.is_some_and(|u| self.time >= u) {
                    self.next_step();
                }
            }
            State::Walk { target, run } => {
                let max = if run { RUN } else { WALK } * s * self.traits.speed;
                let (x, vx, done) = physics::walk_step(
                    self.body.pos.x,
                    self.body.vel.x,
                    target,
                    max,
                    ACCEL * s * 2.,
                    dt,
                );
                self.body.pos.x = x;
                self.body.vel.x = vx;
                self.dirty = true;
                if !self.body.ride(&self.surfaces) {
                    return self.fall();
                }
                if done {
                    self.body.vel.x = 0.;
                    self.next_step();
                }
            }
            State::Follow { until } => {
                let Some(c) = self.cursor else { return self.next_step() };
                let Some(g) = self.ground_surface().cloned() else { return self.next_step() };
                let target = g.clamp(c.x, self.width() * 0.5);
                if (target - self.body.pos.x).abs() > self.width() * 0.6 {
                    if self.player.name != self.pet.manifest.resolve("walk") {
                        self.play("walk");
                    }
                    let (x, vx, _) = physics::walk_step(
                        self.body.pos.x,
                        self.body.vel.x,
                        target,
                        RUN * s * 0.8,
                        ACCEL * s * 2.,
                        dt,
                    );
                    self.facing_right = vx >= 0.;
                    self.body.pos.x = x;
                    self.body.vel.x = vx;
                    self.dirty = true;
                } else {
                    self.body.vel.x = 0.;
                    self.facing_right = c.x >= self.body.pos.x;
                    if self.player.name != self.pet.manifest.resolve("idle") {
                        self.play("idle");
                    }
                }
                if !self.body.ride(&self.surfaces) {
                    return self.fall();
                }
                if self.time >= until {
                    self.next_step();
                }
            }
            State::Perform { .. } | State::Land => {
                if !self.body.ride(&self.surfaces) {
                    self.fall();
                }
            }
            State::Dash { anim, target, turns } => {
                let speed = DASH * s * self.traits.speed.max(0.9);
                let dir = (target - self.body.pos.x).signum();
                self.body.vel.x = dir * speed;
                self.body.pos.x += dir * speed * dt;
                self.dirty = true;
                if (self.body.pos.x - target) * dir >= 0. {
                    self.body.pos.x = target;
                    self.bubble_at(Glyph::Dust, self.body.pos);
                    if turns > 1
                        && let Some(g) = self.ground_surface().cloned()
                    {
                        let back = g.clamp(if dir > 0. { g.x0 } else { g.x1 }, self.width() * 0.6);
                        let back = self.body.pos.x + (back - self.body.pos.x) * 0.7;
                        self.facing_right = back > self.body.pos.x;
                        self.state = State::Dash { anim, target: back, turns: turns - 1 };
                    } else {
                        self.body.vel.x = 0.;
                        self.next_step();
                    }
                    return;
                }
                if self.rng.chance(dt * 6.) {
                    self.bubble_at(Glyph::Dust, self.body.pos);
                }
                if !self.body.ride(&self.surfaces) {
                    self.fall();
                }
            }
            State::Air { anim } => {
                let result = self.body.step_air(dt, s, &self.surfaces, walls, true);
                self.dirty = true;
                if anim.is_none() {
                    let want = if self.body.vel.y < 0. { "jump" } else { "fall" };
                    if self.player.name != self.pet.manifest.resolve(want)
                        && !(want == "fall"
                            && self.player.name == self.pet.manifest.resolve("jump")
                            && !self.player.done)
                    {
                        self.play(want);
                    }
                }
                if self.body.vel.x.abs() > 5. {
                    self.facing_right = self.body.vel.x > 0.;
                }
                match result {
                    AirResult::Landed { speed, .. } => {
                        if speed > 150. * s {
                            self.bubble_at(
                                Glyph::Dust,
                                Vec2::new(self.body.pos.x - self.width() * 0.3, self.body.pos.y),
                            );
                            self.bubble_at(
                                Glyph::Dust,
                                Vec2::new(self.body.pos.x + self.width() * 0.3, self.body.pos.y),
                            );
                        }
                        self.set_state(State::Land);
                    }
                    AirResult::Bounced => self.bubble_at(Glyph::Dust, self.body.pos),
                    AirResult::Flying => {}
                }
            }
            State::Fly { anim: _, to, key } => {
                let d = Vec2::new(to.x - self.body.pos.x, to.y - self.body.pos.y);
                let dist = d.len();
                let speed = FLY
                    * s
                    * self.traits.speed.max(0.9)
                    * physics::ease((dist / (40. * s)).min(1.)).max(0.35);
                let step = speed * dt;
                // A gentle bob while flying.
                let bob = (self.time as f32 * 9.).sin() * 0.6 * s;
                if dist <= step.max(1.) {
                    self.body.pos = to;
                    match key.and_then(|k| surface::find(&self.surfaces, &k).cloned()) {
                        Some(g) => {
                            self.body.land_on(&g);
                            self.set_state(State::Land);
                        }
                        None => self.next_step(),
                    }
                } else {
                    self.body.pos.x += d.x / dist * step;
                    self.body.pos.y += d.y / dist * step + bob * dt * 10.;
                    if d.x.abs() > 2. {
                        self.facing_right = d.x > 0.;
                    }
                }
                self.dirty = true;
            }
            State::Dragged => {}
        }
    }

    // ------------------------------------------------------------ effects

    fn bubble(&mut self, glyph: Glyph) {
        let (left, top, w, _) = self.sprite_box();
        let x = if self.facing_right { left + w * 0.75 } else { left + w * 0.25 };
        self.bubble_at(glyph, Vec2::new(x, top + self.s * 2.));
    }

    fn bubble_at(&mut self, glyph: Glyph, pos: Vec2) {
        let s = self.s;
        let (vel, ttl) = match glyph {
            Glyph::Z => (Vec2::new(6. * s, -10. * s), 2.2),
            Glyph::Heart | Glyph::Sparkle => (Vec2::new(0., -14. * s), 1.2),
            Glyph::Exclaim | Glyph::Arrow => (Vec2::new(0., -4. * s), 1.1),
            Glyph::Sweat => (Vec2::new(2. * s, 8. * s), 1.0),
            Glyph::Dust => (Vec2::new(self.rng.range((-6., 6.)) * s, -5. * s), 0.45),
        };
        if self.bubbles.len() < 24 {
            self.bubbles.push(Bubble { glyph, pos, vel, age: 0., ttl });
        }
        self.dirty = true;
    }

    /// The pet's point `p` (in its right-facing frame) on screen.
    fn frame_point(&self, p: [f32; 2]) -> Vec2 {
        let (left, top, w, _) = self.sprite_box();
        let x = if self.flipped() { w - (p[0] + 0.5) * self.s } else { (p[0] + 0.5) * self.s };
        Vec2::new(left + x, top + (p[1] + 0.5) * self.s)
    }

    fn fire_effects(&mut self, frame: u32) {
        let anim = self.player.name.clone();
        let list: Vec<(String, u32)> = self
            .pet
            .manifest
            .effects_for(&anim)
            .into_iter()
            .map(|(n, f)| (n.to_string(), f))
            .collect();
        for (name, at) in list {
            if at == frame {
                self.spawn_effect(&name, &anim);
            }
        }
    }

    fn spawn_effect(&mut self, name: &str, anim: &str) {
        let Some(fx) = self.pet.effects.get(name).cloned() else { return };
        let s = self.s;
        let dir = if self.facing_right { 1. } else { -1. };
        let [fw, fh] = self.pet.size().map(|v| v as f32);
        let spec = &fx.spec;
        let origin = spec.origin.map(|o| self.frame_point(o));
        let feet = self.body.pos;
        let front = self.frame_point([fw * 0.85, fh * 0.45]);
        let anim_secs = self.player.duration();
        let lname = name.to_ascii_lowercase();
        let mk = |pos: Vec2, ttl: f32| Live {
            fx: name.to_string(),
            kind: fx.kind,
            pos,
            vel: Vec2::default(),
            to: pos,
            age: 0.,
            ttl,
            flip: dir < 0.,
            gravity: spec.gravity,
            attached: None,
            walker: None,
        };
        let strip_secs =
            fx.strip.as_ref().map_or(0.5, |st| st.frames.len() as f32 / spec.fps.max(1.));
        let mut out = Vec::new();
        match fx.kind {
            EffectKind::Projectile => {
                let count = spec.count.unwrap_or(1).clamp(1, 12);
                let speed = spec.speed.unwrap_or(90.) * s;
                let range = spec.range.unwrap_or(70.) * s;
                let start = origin.unwrap_or(front);
                for i in 0..count {
                    let spread =
                        if count > 1 { (i as f32 / (count - 1) as f32 - 0.5) * 0.5 } else { 0. };
                    let lift = if spec.gravity { -0.75 } else { 0. };
                    let angle = lift + spread + self.rng.range((-0.08, 0.08));
                    let v = speed * self.rng.range((0.85, 1.1));
                    let mut live = mk(start, (range / speed).clamp(0.2, 3.));
                    live.vel = Vec2::new(dir * v * angle.cos(), v * angle.sin());
                    live.age = -(i as f32) * 0.05;
                    out.push(live);
                }
            }
            EffectKind::Beam => {
                let start = origin.unwrap_or(front);
                let range = spec.range.unwrap_or(110.) * s;
                let b = self.layout.bounds;
                let end_x = (start.x + dir * range).clamp(b.x, b.right());
                let mut live = mk(start, (anim_secs - self.player.t).max(0.4));
                live.to = Vec2::new(end_x, start.y);
                out.push(live);
            }
            EffectKind::Line => {
                let start = origin.unwrap_or_else(|| self.frame_point([fw * 0.7, fh * 0.25]));
                let to = self.line_target(start, dir);
                let mut live = mk(start, (anim_secs - self.player.t).max(0.5));
                live.to = to;
                live.attached =
                    Some((Vec2::new(start.x - feet.x, start.y - feet.y), anim.to_string()));
                out.push(live);
                // A splat where it sticks.
                if let Some(splat) = self
                    .pet
                    .effects
                    .keys()
                    .find(|k| k.contains("splat") || k.contains("hit"))
                    .cloned()
                    && let Some(sfx) = self.pet.effects.get(&splat)
                {
                    let secs = sfx
                        .strip
                        .as_ref()
                        .map_or(0.4, |st| st.frames.len() as f32 / sfx.spec.fps.max(1.));
                    let mut p = mk(to, secs);
                    p.fx = splat;
                    p.kind = EffectKind::Puff;
                    out.push(p);
                }
            }
            EffectKind::Spawn => {
                let count = spec.count.unwrap_or(3).clamp(1, 8);
                let ttl = spec.duration_ms.map_or(6., |ms| ms as f32 / 1000.);
                let speed = spec.speed.unwrap_or(22.) * s;
                let key = self.body.ground.clone();
                for i in 0..count {
                    let side = if i % 2 == 0 { 1. } else { -1. };
                    let x = feet.x + side * (fw * 0.6 + i as f32 * 7.) * s;
                    let mut live = mk(Vec2::new(x, feet.y), ttl + i as f32 * 0.3);
                    let d = if self.rng.chance(0.5) { 1. } else { -1. };
                    live.vel = Vec2::new(d * speed * self.rng.range((0.8, 1.2)), 0.);
                    live.flip = d < 0.;
                    live.walker = key.clone();
                    out.push(live);
                    self.bubble_at(Glyph::Dust, Vec2::new(x, feet.y));
                }
            }
            EffectKind::Portal => {
                // Only the opening effect starts the pair.
                if lname.contains("close")
                    || (lname == "portal" && self.pet.effects.contains_key("portal_open"))
                {
                    return;
                }
                let dest = self.portal_destination();
                let total = anim_secs + 0.8;
                let here = Vec2::new(feet.x + dir * fw * 0.55 * s, feet.y - fh * 0.4 * s);
                let mut a = mk(here, total);
                a.kind = EffectKind::Portal;
                let mut b = mk(Vec2::new(dest.x, dest.y - fh * 0.4 * s), total);
                b.kind = EffectKind::Portal;
                self.portal_to = Some(dest);
                out.push(a);
                out.push(b);
            }
            EffectKind::Shake => {
                if let Some(g) = self.body.ground.clone() {
                    self.shake = Some((g, 0.));
                    for i in 0..4 {
                        let x = feet.x + (i as f32 - 1.5) * fw * 0.5 * s;
                        self.bubble_at(Glyph::Dust, Vec2::new(x, feet.y));
                    }
                }
            }
            EffectKind::Puff => {
                // Splats go where a line sticks (made with the line).
                let has_line = self.pet.effects.values().any(|f| f.kind == EffectKind::Line);
                if has_line && (lname.contains("splat") || lname.contains("hit")) {
                    return;
                }
                let at_feet = ["shock", "ring", "stomp", "dust", "quake", "ground"]
                    .iter()
                    .any(|w| lname.contains(w));
                let pos = origin.unwrap_or(if at_feet { feet } else { front });
                out.push(mk(pos, strip_secs.max(0.3)));
            }
            EffectKind::Attach => {
                let feet_fx =
                    ["jet", "thruster", "exhaust", "flame"].iter().any(|w| lname.contains(w));
                let pos = origin.unwrap_or(if feet_fx { feet } else { front });
                let mut live = mk(pos, f32::INFINITY);
                live.attached =
                    Some((Vec2::new((pos.x - feet.x) * dir, pos.y - feet.y), anim.to_string()));
                out.push(live);
            }
        }
        // Some shakes come with any big hit.
        if self.effects.len() + out.len() <= 64 {
            self.effects.extend(out);
        }
        self.dirty = true;
    }

    /// Where a web line sticks: the nearest panel corner above and ahead,
    /// else straight up-ahead to the top of the bounds.
    fn line_target(&self, from: Vec2, dir: f32) -> Vec2 {
        let b = self.layout.bounds;
        let mut best: Option<(f32, Vec2)> = None;
        for p in &self.layout.panels {
            for corner in [Vec2::new(p.rect.x, p.rect.y), Vec2::new(p.rect.right(), p.rect.y)] {
                let dx = (corner.x - from.x) * dir;
                let dy = from.y - corner.y;
                if dx > 10. && dy > self.height() * 0.5 {
                    let d = dx * dx + dy * dy;
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, corner));
                    }
                }
            }
        }
        best.map(|(_, c)| c).unwrap_or_else(|| {
            let reach = 90. * self.s;
            Vec2::new((from.x + dir * reach * 0.6).clamp(b.x, b.right()), (from.y - reach).max(b.y))
        })
    }

    fn portal_destination(&mut self) -> Vec2 {
        let here = self.body.ground.clone();
        let others: Vec<Surface> = self
            .surfaces
            .iter()
            .filter(|s| Some(&s.key) != here.as_ref() && s.width() > self.width() * 2.)
            .cloned()
            .collect();
        let s = self.rng.pick(&others).cloned().or_else(|| self.ground_surface().cloned());
        match s {
            Some(s) => Vec2::new(
                self.rng.range((s.x0 + self.width(), s.x1 - self.width())).clamp(s.x0, s.x1),
                s.y,
            ),
            None => self.body.pos,
        }
    }

    /// After going into a portal: out of the other one.
    fn finish_portal(&mut self) {
        let Some(to) = self.portal_to.take() else { return };
        if let Some(s) = surface::below(&self.surfaces, to.x, to.y - 1.).cloned() {
            self.body.pos = Vec2::new(to.x, s.y);
            self.body.land_on(&s);
        }
        self.bubble(Glyph::Sparkle);
    }

    fn update_effects(&mut self, dt: f32) {
        let feet = self.body.pos;
        let dir = if self.facing_right { 1. } else { -1. };
        let current = self.player.name.clone();
        let g = GRAVITY * self.s * 0.6;
        let surfaces = &self.surfaces;
        for e in &mut self.effects {
            e.age += dt;
            if e.age < 0. {
                continue;
            }
            if let Some((off, anim)) = &e.attached {
                if *anim != current {
                    e.ttl = e.ttl.min(e.age);
                }
                let start = Vec2::new(
                    feet.x + off.x * if e.kind == EffectKind::Line { 1. } else { dir },
                    feet.y + off.y,
                );
                if e.kind == EffectKind::Line {
                    e.pos = start;
                } else {
                    e.pos = start;
                    e.flip = dir < 0.;
                }
            }
            if e.gravity {
                e.vel.y += g * dt;
            }
            e.pos.x += e.vel.x * dt;
            e.pos.y += e.vel.y * dt;
            if let Some(key) = &e.walker {
                match surface::find(surfaces, key) {
                    Some(sf) => {
                        e.pos.y = sf.y;
                        if e.pos.x < sf.x0 + 6. || e.pos.x > sf.x1 - 6. {
                            e.vel.x = -e.vel.x;
                            e.flip = e.vel.x < 0.;
                            e.pos.x = e.pos.x.clamp(sf.x0 + 6., sf.x1 - 6.);
                        }
                    }
                    None => e.ttl = e.ttl.min(e.age),
                }
            }
        }
        let before = self.effects.len();
        self.effects.retain(|e| e.age < e.ttl);
        for b in &mut self.bubbles {
            b.age += dt;
            b.pos.x += b.vel.x * dt;
            b.pos.y += b.vel.y * dt;
        }
        let bubbles = self.bubbles.len();
        self.bubbles.retain(|b| b.age < b.ttl);
        if before != self.effects.len()
            || bubbles != self.bubbles.len()
            || !self.effects.is_empty()
            || !self.bubbles.is_empty()
        {
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------ drawing

    /// Draws the pet onto a canvas sized and placed by [`Self::sprite_box`].
    pub fn draw_pet(&self, canvas: &mut Canvas) {
        let (left, top, _, _) = self.sprite_box();
        let (_, strip) = self.pet.strip(&self.player.name);
        canvas.blit(strip.frame(self.player.frame), left, top, self.s, self.flipped(), 1.);
    }

    /// The screen area effects and bubbles cover (None when there are none).
    pub fn fx_box(&self) -> Option<Rect> {
        let mut area: Option<Rect> = None;
        let mut add = |r: Rect| area = Some(area.map_or(r, |a| a.union(&r)));
        let s = self.s;
        for e in &self.effects {
            if e.age < 0. {
                continue;
            }
            let (w, h) = self.fx_size(e);
            match e.kind {
                EffectKind::Line | EffectKind::Beam => {
                    let r = Rect::new(
                        e.pos.x.min(e.to.x),
                        e.pos.y.min(e.to.y),
                        (e.to.x - e.pos.x).abs(),
                        (e.to.y - e.pos.y).abs(),
                    );
                    add(Rect::new(r.x - h, r.y - h, r.w + 2. * h + s, r.h + 2. * h + s));
                }
                _ => add(Rect::new(e.pos.x - w, e.pos.y - h, w * 2., h * 2.)),
            }
        }
        for b in &self.bubbles {
            add(Rect::new(b.pos.x - 8. * s, b.pos.y - 8. * s, 16. * s, 16. * s));
        }
        if let Some((key, _)) = &self.shake
            && let Some(sf) = surface::find(&self.surfaces, key)
        {
            add(Rect::new(sf.x0, sf.y - 3. * s, sf.width(), 6. * s));
        }
        // Screen-sized at most.
        let b = self.layout.bounds;
        area.and_then(|a| a.intersect(&Rect::new(b.x, b.y - 64. * s, b.w, b.h + 64. * s)))
    }

    fn fx_size(&self, e: &Live) -> (f32, f32) {
        self.pet
            .effects
            .get(&e.fx)
            .and_then(|f| f.strip.as_ref())
            .map_or((8. * self.s, 8. * self.s), |st| (st.fw as f32 * self.s, st.fh as f32 * self.s))
    }

    /// Draws effects and bubbles (screen coordinates) onto `canvas`.
    pub fn draw_fx(&self, canvas: &mut Canvas) {
        let s = self.s;
        for e in &self.effects {
            if e.age < 0. {
                continue;
            }
            let Some(fx) = self.pet.effects.get(&e.fx) else { continue };
            let frame_of = |strip: &crate::sprite::Strip, fps: f32, looping: bool, age: f32| {
                let n = strip.frames.len() as u32;
                let f = (age * fps.max(0.1)) as u32;
                if looping { f % n } else { f.min(n - 1) }
            };
            match e.kind {
                EffectKind::Portal => {
                    // open → loop → close, from whichever strips exist.
                    let open = self.pet.effects.get("portal_open").or(Some(fx));
                    let lp = self.pet.effects.get("portal").or(Some(fx));
                    let close = self.pet.effects.get("portal_close").or(Some(fx));
                    let secs = |f: Option<&crate::sprite::Effect>| {
                        f.and_then(|f| {
                            f.strip.as_ref().map(|st| st.frames.len() as f32 / f.spec.fps.max(1.))
                        })
                        .unwrap_or(0.3)
                    };
                    let (o, c) = (secs(open), secs(close));
                    let (which, age, looping) = if e.age < o {
                        (open, e.age, false)
                    } else if e.age > e.ttl - c {
                        (close, e.age - (e.ttl - c), false)
                    } else {
                        (lp, e.age - o, true)
                    };
                    if let Some(f) = which
                        && let Some(st) = &f.strip
                    {
                        let i = frame_of(st, f.spec.fps, looping, age);
                        canvas.blit(
                            st.frame(i),
                            e.pos.x - f.anchor[0] * s,
                            e.pos.y - f.anchor[1] * s,
                            s,
                            e.flip,
                            1.,
                        );
                    }
                }
                EffectKind::Line => {
                    let color = fx
                        .strip
                        .as_ref()
                        .and_then(|st| main_color(st.frame(0)))
                        .unwrap_or(0xFFF6_F4EE);
                    canvas.line((e.pos.x, e.pos.y), (e.to.x, e.to.y), color, s);
                }
                EffectKind::Beam => {
                    let Some(st) = &fx.strip else {
                        canvas.line((e.pos.x, e.pos.y), (e.to.x, e.to.y), 0xFF68_D8FF, 2. * s);
                        continue;
                    };
                    let img = st.frame(frame_of(st, fx.spec.fps, true, e.age));
                    let tw = st.fw as f32 * s;
                    let len = (e.to.x - e.pos.x).abs();
                    let dir = if e.to.x >= e.pos.x { 1. } else { -1. };
                    // Grows out over the first fifth of a second.
                    let shown = len * (e.age / 0.2).min(1.);
                    let mut d = 0.;
                    while d < shown {
                        let x = if dir > 0. { e.pos.x + d } else { e.pos.x - d - tw };
                        canvas.blit(img, x, e.pos.y - fx.anchor[1] * s, s, dir < 0., 1.);
                        d += tw;
                    }
                }
                _ => {
                    let Some(st) = &fx.strip else { continue };
                    let i = frame_of(st, fx.spec.fps, fx.spec.looping, e.age);
                    let ax = if e.flip { st.fw as f32 - fx.anchor[0] } else { fx.anchor[0] };
                    let fade =
                        if e.ttl.is_finite() { ((e.ttl - e.age) / 0.15).clamp(0., 1.) } else { 1. };
                    let alpha = if e.kind == EffectKind::Spawn || e.kind == EffectKind::Projectile {
                        fade
                    } else {
                        1.
                    };
                    canvas.blit(
                        st.frame(i),
                        e.pos.x - ax * s,
                        e.pos.y - fx.anchor[1] * s,
                        s,
                        e.flip,
                        alpha,
                    );
                }
            }
        }
        for b in &self.bubbles {
            let img = b.glyph.image();
            let pop = (b.age / 0.12).min(1.);
            let fade = ((b.ttl - b.age) / 0.3).clamp(0., 1.);
            let scale = (s * (0.6 + 0.4 * pop)).max(1.).round();
            canvas.blit(
                &img,
                b.pos.x - img.w as f32 * scale / 2.,
                b.pos.y - img.h as f32 * scale,
                scale,
                false,
                fade,
            );
        }
    }
}

/// The most common opaque colour of an image (a web line's colour).
fn main_color(img: &crate::sprite::Image) -> Option<u32> {
    let mut counts: HashMap<u32, u32> = HashMap::new();
    for &p in &img.px {
        if p >> 24 == 255 && p != 0xFF19_1A24 {
            *counts.entry(p).or_insert(0) += 1;
        }
    }
    counts.into_iter().max_by_key(|(c, n)| (*n, *c)).map(|(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprite::tests::test_pet;
    use crate::surface::Panel;

    fn layout() -> Layout {
        Layout {
            bounds: Rect::new(0., 0., 1200., 800.),
            window: Some(Rect::new(0., 0., 1200., 800.)),
            panels: vec![
                Panel {
                    key: "chat:a".into(),
                    rect: Rect::new(0., 100., 600., 700.),
                    chat: Some("a".into()),
                    focused: true,
                },
                Panel {
                    key: "chat:b".into(),
                    rect: Rect::new(600., 300., 600., 500.),
                    chat: Some("b".into()),
                    focused: false,
                },
            ],
            floors: vec![],
        }
    }

    fn engine() -> Engine {
        let tuning = Tuning { scale: 4., personality: Personality::Calm, reacts: true };
        let mut e = Engine::new(Arc::new(test_pet()), tuning, 42);
        e.set_layout(layout());
        e
    }

    fn run(e: &mut Engine, secs: f32) {
        for _ in 0..(secs * 60.) as u32 {
            e.tick(1. / 60.);
        }
    }

    #[test]
    fn starts_standing_on_the_widest_panel() {
        let e = engine();
        assert!(e.is_placed());
        assert_eq!(e.body.ground.as_deref(), Some("chat:a"));
        assert_eq!(e.body.pos.y, 100.);
        assert_eq!(e.state_name(), "idle");
    }

    #[test]
    fn drop_falls_to_the_edge_below_and_lands() {
        let mut e = engine();
        let feet = e.body.pos;
        e.grab(Vec2::new(feet.x, feet.y - 10.));
        assert_eq!(e.state_name(), "dragged");
        assert_eq!(e.anim(), e.pet.manifest.resolve("dragged"));
        e.drag_to(Vec2::new(900., 40.));
        assert!(e.body.pos.x > 890.);
        e.release();
        assert_eq!(e.state_name(), "air");
        let mut landed = false;
        for _ in 0..600 {
            e.tick(1. / 60.);
            if e.body.ground.is_some() {
                landed = true;
                break;
            }
        }
        assert!(landed);
        assert_eq!(e.body.ground.as_deref(), Some("chat:b"));
        assert_eq!(e.body.pos.y, 300.);
    }

    #[test]
    fn a_vanished_panel_drops_it_to_the_floor() {
        let mut e = engine();
        let mut l = layout();
        l.panels.remove(0);
        e.set_layout(l);
        run(&mut e, 4.);
        assert_eq!(e.body.ground.as_deref(), Some("floor"));
        assert_eq!(e.body.pos.y, 800.);
    }

    #[test]
    fn rides_along_when_the_window_moves() {
        let mut e = engine();
        let x = e.body.pos.x;
        let mut l = layout();
        for p in &mut l.panels {
            p.rect.x += 50.;
            p.rect.y += 30.;
        }
        l.bounds.x += 50.;
        l.bounds.y += 30.;
        e.set_layout(l);
        assert_eq!(e.body.pos.y, 130.);
        assert!((e.body.pos.x - (x + 50.)).abs() < 0.01);
    }

    #[test]
    fn chat_events_become_reactions() {
        let mut e = engine();
        e.set_chats(&[("a".into(), ChatState::Idle), ("b".into(), ChatState::Idle)]);
        // The first snapshot is only remembered.
        assert!(e.queue.is_empty());
        e.set_chats(&[("a".into(), ChatState::Idle), ("b".into(), ChatState::Running)]);
        assert_eq!(e.queue.front(), Some(&Reaction::ChatStarted("b".into())));
        e.tick(0.01);
        assert_eq!(e.anim(), e.pet.manifest.resolve("alert"));
        // It goes to chat b's panel (a jump from panel a), then stays busy there.
        run(&mut e, 8.);
        assert_eq!(e.body.ground.as_deref(), Some("chat:b"));
        e.set_chats(&[("a".into(), ChatState::Idle), ("b".into(), ChatState::Error)]);
        assert_eq!(e.queue.back(), Some(&Reaction::Failed("b".into())));
        e.set_chats(&[("a".into(), ChatState::Waiting), ("b".into(), ChatState::Error)]);
        assert_eq!(e.queue.back(), Some(&Reaction::NeedsYou("a".into())));
        e.queue.clear();
        e.set_chats(&[("a".into(), ChatState::Running)]);
        // Waiting → running again is not a new start.
        assert!(e.queue.is_empty());
        e.set_chats(&[("a".into(), ChatState::Idle)]);
        assert_eq!(e.queue.back(), Some(&Reaction::Done("a".into())));
    }

    #[test]
    fn ignores_work_when_reactions_are_off() {
        let mut e = engine();
        e.set_tuning(Tuning { reacts: false, ..e.tuning() });
        e.set_chats(&[("a".into(), ChatState::Idle)]);
        e.set_chats(&[("a".into(), ChatState::Running)]);
        assert!(e.queue.is_empty());
    }

    #[test]
    fn typing_makes_it_sit_and_watch() {
        let mut e = engine();
        run(&mut e, 0.2);
        e.react(Reaction::Typing);
        run(&mut e, 0.5);
        if e.state_name() == "air" || e.state_name() == "land" {
            run(&mut e, 2.);
        }
        e.react(Reaction::Typing);
        e.tick(0.05);
        assert_eq!(e.state_name(), "sit");
        assert_eq!(e.anim(), e.pet.manifest.resolve("sit"));
    }

    #[test]
    fn sleeps_after_five_idle_minutes_and_wakes() {
        let mut e = engine();
        e.set_user_idle(301.);
        // Whatever it was doing ends within a minute; then it sleeps.
        let mut slept = false;
        for _ in 0..60 * 60 {
            e.tick(1. / 60.);
            if e.state_name() == "sleep" {
                slept = true;
                break;
            }
        }
        assert!(slept);
        run(&mut e, 2.);
        assert!(!e.bubbles.is_empty(), "Zz");
        e.set_user_idle(0.5);
        assert_ne!(e.state_name(), "sleep");
    }

    #[test]
    fn double_click_plays_the_signature_with_its_effect() {
        let mut e = engine();
        e.react(Reaction::DoubleClick);
        e.tick(0.01);
        assert_eq!(e.anim(), "spin");
        assert!(e.effects.iter().any(|f| f.fx == "spark"));
        assert!(e.fx_box().is_some());
        let mut c = Canvas::new(0, 0, 1200, 800);
        e.draw_fx(&mut c);
        assert!(!c.img.is_blank());
    }

    #[test]
    fn hit_test_follows_the_sprite_pixels() {
        let e = engine();
        let (left, top, w, h) = e.sprite_box();
        assert_eq!((w, h), (32., 32.));
        // The 4×6 body sits at x 2..6, y 2..8 of the 8×8 frame (scale 4).
        assert!(e.hit(left + 3. * 4. + 1., top + 4. * 4. + 1.));
        assert!(!e.hit(left + 1., top + 1.));
        assert!(!e.hit(left - 5., top + 20.));
        // Feet on the panel edge.
        assert_eq!(top + h, e.body.pos.y);
    }

    #[test]
    fn behaves_for_a_long_time_without_leaving_its_bounds() {
        for seed in 0..6 {
            let tuning =
                Tuning { scale: 3., personality: Personality::ALL[seed % 5], reacts: true };
            let mut e = Engine::new(Arc::new(test_pet()), tuning, seed as u64 + 1);
            e.set_layout(layout());
            e.set_cursor(Some(Vec2::new(300., 400.)));
            let mut states = std::collections::HashSet::new();
            for i in 0..60 * 120 {
                e.tick(1. / 60.);
                states.insert(e.state_name());
                if i % 900 == 0 {
                    e.react(Reaction::DoubleClick);
                }
                let b = e.layout.bounds;
                assert!(
                    e.body.pos.x >= b.x - 1. && e.body.pos.x <= b.right() + 1.,
                    "{:?}",
                    e.body.pos
                );
                assert!(e.body.pos.y <= b.bottom() + 1.);
                assert!(e.next_change() > 0.);
            }
            assert!(states.len() >= 3, "{states:?}");
        }
    }

    #[test]
    fn still_pets_ask_for_few_frames() {
        let mut e = engine();
        e.set_state(State::Sit { until: e.time + 10. });
        e.bubbles.clear();
        e.effects.clear();
        assert!(!e.is_moving());
        // The test pet's sit falls back to idle: 2 frames at 4 fps.
        assert!(e.next_change() > 0.1);
        e.set_state(State::Walk { target: 400., run: false });
        assert!(e.is_moving());
        assert!((e.next_change() - 1. / 30.).abs() < 1e-6);
    }
}
