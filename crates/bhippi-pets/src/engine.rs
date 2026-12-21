//! One pet's life: what it is doing, where it is, which frame shows, its
//! effects, and how it reacts to Bhippi's chats and to the user. Pure
//! logic, driven by [`Engine::tick`]; the overlay draws [`Engine::draw_pet`]
//! and [`Engine::draw_fx`].
//!
//! Besides walking, sitting and its signature animations, a pet does the
//! scripted moves its `pet.json` lists under `moves` (climbing walls,
//! crawling on the ceiling, web swings, jet flights, smash leaps, grapples,
//! glides, dashes, …), hangs on a pendulum when picked up, and lands the
//! way a throw calls for. Everything it draws stays inside the area it may
//! roam: each monitor's work area, or Bhippi's window.

use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use crate::anim::{AnimEvent, Player};
use crate::behaviour::{self, Choice, Rng, Traits};
use crate::carry::{self, Landing, Pendulum};
use crate::manifest::{EffectKind, Motion, Personality};
use crate::moves::{self, Act, FlightKind, Waypoint};
use crate::physics::{self, AirResult, Body, GRAVITY, Vec2};
use crate::render::{Canvas, Glyph, Xform};
use crate::sprite::Pet;
use crate::surface::{self, Layout, Rect, Side, Surface, SurfaceKind, Wall};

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

/// The scripted moves the engine knows (a pet lists the ones it does).
pub const MOVES: [&str; 12] = [
    "wall_climb",
    "web_swing",
    "flight",
    "glide",
    "grapple",
    "smash_leap",
    "dash_slash",
    "shield_charge",
    "transform_drive",
    "portal_hop",
    "arc_jumps",
    "belly_slide",
];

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
    /// A leap `dx` ahead onto what is there, `apex` above, playing `anim`,
    /// turning to `spin` radians, landing with `land`, nose along the arc.
    Leap {
        dx: f32,
        apex: f32,
        anim: Option<String>,
        spin: f32,
        land: Option<String>,
        arc: bool,
    },
    /// A leap onto a point of a surface.
    LeapTo {
        to: Vec2,
        apex: f32,
        anim: Option<String>,
        land: Option<String>,
    },
    /// Fast along the ground to `x` playing `anim`.
    Dash {
        anim: String,
        x: f32,
    },
    /// Hop onto wall `key` and climb it.
    Climb {
        wall: String,
    },
    /// Swing from a web line fixed at `anchor`.
    Swing {
        anchor: Vec2,
    },
    /// Pulled along a line up to `to` on surface `key`.
    Zip {
        to: Vec2,
        key: String,
    },
    /// A flight of this kind ending on surface `key` at `x`.
    Flight {
        kind: FlightKind,
        key: String,
        x: f32,
    },
    /// The next portal opens near `x`.
    PortalTo(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WallMode {
    Climb,
    /// Holding on, looking round.
    Cling,
    /// Sliding down a little before the claws catch.
    Slip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WallAct {
    PullUp,
    PullOver,
    Kick,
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
    Land {
        anim: String,
    },
    Dragged,
    Follow {
        until: f64,
    },
    /// A short hop onto a wall (`from`/`to` are the sprite's middle).
    Hop {
        from: Vec2,
        to: Vec2,
        t: f32,
        dur: f32,
        wall: String,
        grip: Vec2,
    },
    /// On a wall: `pos` is where the paws grip it.
    Wall {
        key: String,
        mode: WallMode,
        until: f64,
    },
    /// Pulling up onto the ledge, or kicking off the wall.
    WallAct {
        key: String,
        act: WallAct,
    },
    /// Upside down along the top edge.
    Ceiling {
        target: f32,
        until: f64,
    },
    /// Swinging on a web line: `pos` is the hand on it.
    Swing {
        anchor: Vec2,
        theta: f32,
        omega: f32,
        r: f32,
        t: f32,
        chain: u32,
    },
    Flight {
        kind: FlightKind,
        path: VecDeque<Waypoint>,
        hold: Option<f64>,
        looping: bool,
        key: String,
    },
    /// Pulled along a line to a ledge.
    Zip {
        from: Vec2,
        to: Vec2,
        t: f32,
        dur: f32,
        key: String,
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

/// Words in a bubble over the pet (SP2).
#[derive(Debug, Clone)]
struct Speech {
    img: crate::sprite::Image,
    age: f32,
    ttl: f32,
}

/// How long a speech bubble takes to fade out.
const SPEECH_FADE: f32 = 0.3;

/// Panels the app marks as things in a chat to stand on (messages, the
/// composer, widget cards): `ledge:<chat>:<what>`.
pub const LEDGE_PREFIX: &str = "ledge:";
/// How often an idle pet tours the ledges instead of its usual choice.
const LEDGE_TOUR_CHANCE: f32 = 0.3;

#[derive(Debug, Clone)]
struct Bubble {
    glyph: Glyph,
    pos: Vec2,
    vel: Vec2,
    age: f32,
    ttl: f32,
}

/// A fake crack in the screen's glass where something smashed down.
#[derive(Debug, Clone)]
struct Crack {
    pos: Vec2,
    segs: Vec<(Vec2, Vec2, f32)>,
    radius: f32,
    age: f32,
    ttl: f32,
}

/// A fading copy of the pet left behind by a fast move.
#[derive(Debug, Clone)]
struct Ghost {
    x: Xform,
    anim: String,
    frame: u32,
    age: f32,
}

#[derive(Debug, Clone)]
struct Drag {
    /// The pointer (the pivot it hangs from).
    pivot: Vec2,
    /// The pivot in the sprite (image pixels, as drawn).
    local: Vec2,
    pend: Pendulum,
    trail: VecDeque<(f64, Vec2)>,
    last: Vec2,
    vel: Vec2,
    acc: Vec2,
}

/// What the sprite turns and squashes about.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pivot {
    /// The feet (the animation's anchor).
    Anchor,
    Center,
    /// A point of the sprite (image pixels, as drawn).
    Local(Vec2),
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
    /// When the current state began.
    state_since: f64,
    plan: VecDeque<Step>,
    time: f64,
    layout: Layout,
    surfaces: Vec<Surface>,
    walls: Vec<Wall>,
    effects: Vec<Live>,
    bubbles: Vec<Bubble>,
    speech: Option<Speech>,
    cracks: Vec<Crack>,
    ghosts: VecDeque<Ghost>,
    ghost_t: f32,
    chats: HashMap<String, ChatState>,
    chats_known: bool,
    queue: VecDeque<Reaction>,
    cursor: Option<Vec2>,
    /// Seconds since the user last did anything.
    user_idle: f32,
    last_typing: f64,
    shake: Option<(String, f32)>,
    /// The whole overlay shakes: age, length, strength (screen pixels).
    quake: Option<(f32, f32, f32)>,
    drag: Option<Drag>,
    portal_to: Option<Vec2>,
    portal_pref: Option<f32>,
    next_zz: f64,
    /// The sprite's turn (radians, clockwise) and what it turns towards.
    angle: f32,
    spin_omega: f32,
    spin_target: Option<f32>,
    pivot: Pivot,
    /// Squash and stretch (a spring): above 0 taller, below 0 flatter.
    squash: f32,
    squash_v: f32,
    /// While in the air: nose along the arc (a dolphin's leap).
    arc_rotate: bool,
    /// Thrown by the user (for the landing).
    thrown: bool,
    /// The landing animation the current jump ends with.
    air_land: Option<String>,
    /// A message ledge it is jumping onto: it passes through what lies above.
    drop_to: Option<String>,
    /// What it has learned about the user, and whether that changed.
    bond: crate::bond::Bond,
    bond_dirty: bool,
    /// Times of the current streak of quick clicks.
    clicks: VecDeque<f64>,
    /// The petting reaction played last, and when.
    last_pet_move: Option<(usize, f64)>,
    /// When the last finished task was celebrated (until a pat).
    last_done_at: Option<f64>,
    /// The next pat is for a finished task.
    pat_for_task: bool,
    /// When the user last touched it (for affection fading).
    last_touch: f64,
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
/// At most this many cracks on screen.
const MAX_CRACKS: usize = 2;
const GHOST_SECS: f32 = 0.28;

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
            state_since: 0.,
            plan: VecDeque::new(),
            time: 0.,
            layout: Layout::default(),
            surfaces: Vec::new(),
            walls: Vec::new(),
            effects: Vec::new(),
            bubbles: Vec::new(),
            speech: None,
            cracks: Vec::new(),
            ghosts: VecDeque::new(),
            ghost_t: 0.,
            chats: HashMap::new(),
            chats_known: false,
            queue: VecDeque::new(),
            cursor: None,
            user_idle: 0.,
            last_typing: f64::NEG_INFINITY,
            shake: None,
            quake: None,
            drag: None,
            portal_to: None,
            portal_pref: None,
            next_zz: 0.,
            angle: 0.,
            spin_omega: 0.,
            spin_target: None,
            pivot: Pivot::Anchor,
            squash: 0.,
            squash_v: 0.,
            arc_rotate: false,
            thrown: false,
            air_land: None,
            drop_to: None,
            bond: crate::bond::Bond::default(),
            bond_dirty: false,
            clicks: VecDeque::new(),
            last_pet_move: None,
            last_done_at: None,
            pat_for_task: false,
            last_touch: 0.,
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
            self.walls = self.layout.walls(self.width(), self.height());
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
        self.walls = layout.walls(self.width(), self.height());
        self.layout = layout;
        if !self.placed {
            self.place();
            return;
        }
        if self.body.ground.is_some() && !self.body.ride(&self.surfaces) {
            self.fall();
        }
        // Off every area it may be in: drop in from the top of the nearest.
        let p = self.body.pos;
        let inside =
            self.layout.areas().iter().any(|a| {
                p.x >= a.x && p.x <= a.right() && p.y >= a.y - 1. && p.y <= a.bottom() + 1.
            });
        if !matches!(self.state, State::Dragged) && !inside {
            let a = self.layout.area_at(p.x, p.y);
            let x =
                p.x.clamp(a.x + self.width(), (a.right() - self.width()).max(a.x + self.width()));
            self.body.pos = Vec2::new(x, a.y + self.height());
            self.reset_pose();
            self.plan.clear();
            self.body.ground = None;
            self.set_state(State::Air { anim: None });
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
        self.reset_pose();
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
        match r {
            Reaction::Click => {
                self.note_click();
                // Busy in the air: a heart right away, the rest on landing.
                if self.mid_move() {
                    self.bubble(Glyph::Heart);
                }
                // One petting reaction waits at a time; the streak counts on.
                if self.queue.contains(&Reaction::Click) {
                    return;
                }
            }
            Reaction::DoubleClick => self.note_play(),
            _ => {}
        }
        if self.queue.len() < 6 {
            self.queue.push_back(r);
        }
    }

    // ------------------------------------------------------------ pointer

    /// The pointer pressed on the pet at `at` and moved: pick it up there.
    /// It hangs from that point and swings.
    pub fn grab(&mut self, at: Vec2) {
        self.note_play();
        // Where it was pressed, in the sprite as it is drawn now.
        let (x, _) = self.placement();
        let (u, v) = x.invert(at.x, at.y);
        self.plan.clear();
        self.effects.retain(|e| e.attached.is_none());
        self.body.ground = None;
        self.body.vel = Vec2::default();
        self.spin_target = None;
        self.spin_omega = 0.;
        self.arc_rotate = false;
        self.air_land = None;
        self.drop_to = None;
        self.thrown = false;
        self.set_state(State::Dragged);
        let (_, strip) = self.pet.strip(&self.player.name);
        let (fw, fh) = (strip.fw as f32, strip.fh as f32);
        let local = Vec2::new(u.clamp(0., fw), v.clamp(0., fh));
        // The centre of mass: the middle of the body, a little low.
        let com = Vec2::new(fw / 2., fh * 0.58);
        let mut pend =
            Pendulum::new(Vec2::new((com.x - local.x) * self.s, (com.y - local.y) * self.s));
        // It keeps the turn it had (a flier picked up mid-loop).
        pend.alpha0 += self.angle;
        self.angle = pend.rotation();
        self.pivot = Pivot::Local(local);
        // Snatched: a quick stretch.
        self.squash = 0.18;
        self.squash_v = 0.;
        self.drag = Some(Drag {
            pivot: at,
            local,
            pend,
            trail: VecDeque::from([(self.time, at)]),
            last: at,
            vel: Vec2::default(),
            acc: Vec2::default(),
        });
        self.follow_pivot();
    }

    pub fn drag_to(&mut self, at: Vec2) {
        let Some(drag) = &mut self.drag else { return };
        drag.trail.push_back((self.time, at));
        while drag.trail.len() > 8 {
            drag.trail.pop_front();
        }
        drag.pivot = at;
        self.follow_pivot();
        self.dirty = true;
    }

    /// Puts the sprite so its picked point is on the pointer.
    fn follow_pivot(&mut self) {
        let Some(drag) = &self.drag else { return };
        let (pivot, local) = (drag.pivot, drag.local);
        let (ax, ay) = self.anchor_drawn(&self.player.name.clone());
        let left = pivot.x - local.x * self.s;
        let top = pivot.y - local.y * self.s;
        self.body.pos = Vec2::new(left + ax * self.s, top + ay * self.s);
    }

    /// The anchor of an animation as drawn (mirrored when it faces the
    /// other way): the feet point's offset from the frame's top-left, in
    /// image pixels.
    fn anchor_drawn(&self, anim: &str) -> (f32, f32) {
        let anchor = self.pet.manifest.anchor_of(self.pet.manifest.resolve(anim));
        let (_, strip) = self.pet.strip(anim);
        let ax = if self.flipped() { strip.fw as f32 - 1. - anchor[0] } else { anchor[0] };
        (ax + 0.5, anchor[1] + 1.)
    }

    /// The (unturned) sprite's middle when `anim` plays at the current position.
    fn center_of(&self, anim: &str) -> Vec2 {
        let (ax, ay) = self.anchor_drawn(anim);
        let (_, strip) = self.pet.strip(anim);
        Vec2::new(
            self.body.pos.x + (strip.fw as f32 / 2. - ax) * self.s,
            self.body.pos.y + (strip.fh as f32 / 2. - ay) * self.s,
        )
    }

    /// Moves the body so the (unturned) sprite's middle is at `c`.
    fn place_center(&mut self, c: Vec2) {
        let here = self.center_of(&self.player.name.clone());
        self.body.pos.x += c.x - here.x;
        self.body.pos.y += c.y - here.y;
    }

    /// Let go: it flies on with the pointer's speed and its swing's, turns
    /// in the air and lands as fits.
    pub fn release(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        let mut pointer = Vec2::default();
        if let (Some(&(t0, a)), Some(&(t1, b))) = (drag.trail.front(), drag.trail.back())
            && t1 - t0 > 0.01
        {
            let dt = (t1 - t0) as f32;
            pointer = Vec2::new((b.x - a.x) / dt, (b.y - a.y) / dt);
        }
        let max = carry::throw_max(900. * self.s / 2., self.pet.manifest.carry.weight);
        let vel = carry::throw_velocity(pointer, &drag.pend, max);
        // Turn about the middle from now on, staying exactly where it is.
        let (x, _) = self.placement();
        let (_, strip) = self.pet.strip(&self.player.name);
        let (cx, cy) = x.apply(strip.fw as f32 / 2., strip.fh as f32 / 2.);
        self.pivot = Pivot::Center;
        self.place_center(Vec2::new(cx, cy));
        self.body.vel = vel;
        self.body.ground = None;
        let speed = vel.len() / self.s;
        self.thrown = speed > 110.;
        self.spin_omega = -drag.pend.omega;
        let flip = self.pet.manifest.carry.flip && speed > 160.;
        self.spin_target = Some(carry::spin_target(self.angle, self.spin_omega, flip));
        let anim = (flip && self.has_anim("tuck")).then(|| "tuck".to_string());
        self.set_state(State::Air { anim });
        // The tuck may sit differently in its frame: keep the middle where it was.
        self.place_center(Vec2::new(cx, cy));
    }

    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether screen point (`x`, `y`) is on one of the pet's pixels.
    pub fn hit(&self, x: f32, y: f32) -> bool {
        let (xf, b) = self.placement();
        if x < b.x || y < b.y || x >= b.right() || y >= b.bottom() {
            return false;
        }
        let (u, v) = xf.invert(x, y);
        let (_, strip) = self.pet.strip(&self.player.name);
        if u < 0. || v < 0. || u >= strip.fw as f32 || v >= strip.fh as f32 {
            return false;
        }
        let mut ix = u as i32;
        if xf.flip {
            ix = strip.fw as i32 - 1 - ix;
        }
        strip.frame(self.player.frame).get(ix, v as i32) >> 24 != 0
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
    /// The surface it stands on, if any.
    pub fn ground(&self) -> Option<&str> {
        self.body.ground.as_deref()
    }

    pub fn is_placed(&self) -> bool {
        self.placed
    }
    /// How far the sprite is turned (radians, clockwise).
    pub fn rotation(&self) -> f32 {
        self.angle
    }
    /// How many cracks are on screen.
    pub fn crack_count(&self) -> usize {
        self.cracks.len()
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
            State::Land { .. } => "land",
            State::Dragged => "dragged",
            State::Follow { .. } => "follow",
            State::Hop { .. } => "hop",
            State::Wall { .. } => "wall",
            State::WallAct { .. } => "wall_act",
            State::Ceiling { .. } => "ceiling",
            State::Swing { .. } => "swing",
            State::Flight { .. } => "flight",
            State::Zip { .. } => "zip",
        }
    }

    /// One line about what it is doing (for `BHIPPI_PET_DEBUG`).
    pub fn debug_line(&self) -> String {
        let (_, b) = self.placement();
        let area = self.layout.area_for(&b);
        format!(
            "{} anim={}#{} pos=({:.0},{:.0}) box=({:.0},{:.0} {:.0}x{:.0}) area=({:.0},{:.0} {:.0}x{:.0}) turn={:.2} ground={:?} fx={} cracks={} plan={}",
            self.state_name(),
            self.player.name,
            self.player.frame,
            self.body.pos.x,
            self.body.pos.y,
            b.x,
            b.y,
            b.w,
            b.h,
            area.x,
            area.y,
            area.w,
            area.h,
            self.angle,
            self.body.ground,
            self.effects.len(),
            self.cracks.len(),
            self.plan.len()
        )
    }

    fn has_anim(&self, name: &str) -> bool {
        self.pet.manifest.animations.contains_key(name)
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

    /// The whole overlay's shake offset now.
    fn quake_offset(&self) -> (f32, f32) {
        match self.quake {
            Some((age, dur, amp)) if age < dur => {
                let k = amp * (1. - age / dur);
                (((age * 83.).sin() * k).round(), ((age * 61.).cos() * k).round())
            }
            _ => (0., 0.),
        }
    }

    /// The sprite's transform before shakes and keeping it on screen.
    fn raw_xform(&self) -> Xform {
        let (ax, ay) = self.anchor_drawn(&self.player.name);
        let (_, strip) = self.pet.strip(&self.player.name);
        let (fw, fh) = (strip.fw as f32, strip.fh as f32);
        let left = self.body.pos.x - ax * self.s;
        let top = self.body.pos.y - ay * self.s;
        let local = match self.pivot {
            Pivot::Anchor => (ax, ay),
            Pivot::Center => (fw / 2., fh / 2.),
            Pivot::Local(v) => (v.x, v.y),
        };
        Xform {
            pivot: (left + local.0 * self.s, top + local.1 * self.s),
            local,
            scale: self.s,
            sx: 1. - self.squash * 0.6,
            sy: 1. + self.squash,
            angle: self.angle,
            flip: self.flipped(),
        }
    }

    /// How the sprite is drawn (its transform) and the screen box it covers,
    /// moved fully inside its area.
    fn placement(&self) -> (Xform, Rect) {
        let mut x = self.raw_xform();
        let (_, strip) = self.pet.strip(&self.player.name);
        let (qx, qy) = self.quake_offset();
        x.pivot = (x.pivot.0 + qx, x.pivot.1 + qy + self.shake_dy());
        let mut b = if x.is_plain() {
            let l = (x.pivot.0 - x.local.0 * self.s).round();
            let t = (x.pivot.1 - x.local.1 * self.s).round();
            x.pivot = (l + x.local.0 * self.s, t + x.local.1 * self.s);
            Rect::new(l, t, strip.fw as f32 * self.s, strip.fh as f32 * self.s)
        } else {
            let (l, t, r, bt) = x.bounds(strip.fw, strip.fh);
            let (l, t) = (l.floor(), t.floor());
            Rect::new(l, t, r.ceil() - l, bt.ceil() - t)
        };
        if !self.layout.bounds.is_empty() {
            // Never partly off screen, whatever shakes or turns.
            let (dx, dy) = self.layout.confine(&b);
            let (dx, dy) = (dx.round(), dy.round());
            if dx != 0. || dy != 0. {
                b = b.translate(dx, dy);
                x.pivot = (x.pivot.0 + dx, x.pivot.1 + dy);
            }
        }
        (x, b)
    }

    /// The sprite's box on screen: left, top, width, height.
    pub fn sprite_box(&self) -> (f32, f32, f32, f32) {
        let (_, b) = self.placement();
        (b.x, b.y, b.w, b.h)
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
                | State::Hop { .. }
                | State::Ceiling { .. }
                | State::Swing { .. }
                | State::Flight { .. }
                | State::Zip { .. }
        ) || matches!(self.state, State::Follow { .. }) && self.body.vel.x != 0.
            || matches!(self.state, State::Wall { mode, .. } if mode != WallMode::Cling)
            || !self.effects.is_empty()
            || !self.bubbles.is_empty()
            || self.speech.as_ref().is_some_and(|sp| sp.age >= sp.ttl - SPEECH_FADE)
            || !self.cracks.is_empty()
            || !self.ghosts.is_empty()
            || self.shake.is_some()
            || self.quake.is_some()
            || self.squash != 0.
            || self.spin_target.is_some()
    }

    /// Seconds until the picture next changes (for an idle overlay to sleep).
    pub fn next_change(&self) -> f32 {
        if self.is_moving() || !self.queue.is_empty() || !self.placed {
            return 1. / 30.;
        }
        let mut next = self.player.until_next_frame().unwrap_or(5.);
        let until = match &self.state {
            State::Idle { until }
            | State::Sit { until }
            | State::Follow { until }
            | State::Wall { until, .. } => Some(*until),
            State::Sleep { until } => Some(until.unwrap_or(self.next_zz).min(self.next_zz)),
            _ => None,
        };
        if let Some(until) = until {
            next = next.min(((until - self.time) as f32).max(0.001));
        }
        if let Some(sp) = &self.speech {
            next = next.min((sp.ttl - SPEECH_FADE - sp.age).max(0.001));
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
        self.fade_bond();
        self.take_reactions();
        self.update_state(dt);
        self.watchdog();
        self.update_pose(dt);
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
        self.confine();
        self.update_effects(dt);
        if let Some((_, t)) = &mut self.shake {
            *t += dt;
            if *t > 0.6 {
                self.shake = None;
            }
            self.dirty = true;
        }
        if let Some((age, dur, _)) = &mut self.quake {
            *age += dt;
            if *age >= *dur {
                self.quake = None;
            }
            self.dirty = true;
        }
    }

    /// A move that has gone on far too long (its target vanished or cannot
    /// be reached) ends: the pet lets go and falls to whatever is below.
    fn watchdog(&mut self) {
        let limit = match self.state {
            State::Fly { .. } | State::Hop { .. } | State::Zip { .. } | State::Swing { .. } => 15.,
            State::Flight { .. } | State::Ceiling { .. } | State::Air { .. } => 40.,
            State::Wall { .. } | State::WallAct { .. } => 90.,
            _ => return,
        };
        if self.time - self.state_since > limit {
            self.plan.clear();
            self.air_land = None;
            self.drop_to = None;
            self.body.ground = None;
            self.body.vel = Vec2::default();
            self.reset_pose();
            self.set_state(State::Air { anim: None });
        }
    }

    /// Keeps the whole sprite inside its area: pushed back in, bouncing
    /// off the sides and turning down from the top.
    fn confine(&mut self) {
        if self.layout.bounds.is_empty() {
            return;
        }
        let x = self.raw_xform();
        let (_, strip) = self.pet.strip(&self.player.name);
        let (l, t, r, b) = x.bounds(strip.fw, strip.fh);
        let (dx, dy) = self.layout.confine(&Rect::new(l, t, r - l, b - t));
        if dx == 0. && dy == 0. {
            return;
        }
        self.body.pos.x += dx;
        self.body.pos.y += dy;
        self.dirty = true;
        match self.state {
            State::Air { .. } => {
                if dx != 0. {
                    self.body.vel.x = -self.body.vel.x * 0.4;
                }
                if dy > 0. {
                    self.body.vel.y = self.body.vel.y.max(0.);
                }
            }
            State::Swing { .. } if dx != 0. => {
                // Hit the side mid-swing: let go.
                let v = self.body.vel;
                self.body.vel = Vec2::new(-v.x * 0.3, v.y.max(0.));
                self.air_land = None;
                self.drop_to = None;
                self.set_state(State::Air { anim: None });
            }
            State::Flight { .. } | State::Fly { .. } if dy > 0. => {
                self.body.vel.y = self.body.vel.y.max(0.);
            }
            _ => {}
        }
    }

    /// Turns and squashes: springs back upright and round.
    fn update_pose(&mut self, dt: f32) {
        if self.squash != 0. || self.squash_v != 0. {
            let (k, c) = (260., 16.);
            self.squash_v += (-k * self.squash - c * self.squash_v) * dt;
            self.squash += self.squash_v * dt;
            if self.squash.abs() < 0.003 && self.squash_v.abs() < 0.05 {
                self.squash = 0.;
                self.squash_v = 0.;
            }
            self.dirty = true;
        }
        if let Some(target) = self.spin_target {
            let k = if (target - self.angle).abs() > 3. { 45. } else { 70. };
            let (a, w) = carry::spin_step(self.angle, self.spin_omega, target, dt, k);
            self.angle = a;
            self.spin_omega = w;
            if (a - target).abs() < 0.01 && w.abs() < 0.2 {
                self.angle = 0.;
                self.spin_omega = 0.;
                self.spin_target = None;
            }
            self.dirty = true;
        }
    }

    fn reset_pose(&mut self) {
        self.angle = 0.;
        self.spin_omega = 0.;
        self.spin_target = None;
        self.pivot = Pivot::Anchor;
        self.arc_rotate = false;
    }

    /// In the middle of something that must finish first (in the air, held).
    fn mid_move(&self) -> bool {
        matches!(
            self.state,
            State::Dragged
                | State::Air { .. }
                | State::Land { .. }
                | State::Fly { .. }
                | State::Hop { .. }
                | State::Wall { .. }
                | State::WallAct { .. }
                | State::Ceiling { .. }
                | State::Swing { .. }
                | State::Flight { .. }
                | State::Zip { .. }
        )
    }

    fn take_reactions(&mut self) {
        if self.mid_move() {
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
            Reaction::Done(_) => self.celebrate(),
            Reaction::Failed(_) => match self.reaction_anim("failed") {
                // Its own way (a chest-pounding roar).
                Some(anim) => {
                    self.plan.push_back(Step::Bubble(Glyph::Exclaim));
                    self.plan.push_back(Step::Perform { anim, loops: 2 });
                }
                None => {
                    self.plan.push_back(Step::Bubble(Glyph::Sweat));
                    self.plan.push_back(Step::Perform { anim: "sad".into(), loops: 3 });
                }
            },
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
                } else {
                    self.petted();
                }
            }
            Reaction::DoubleClick => {
                // Its big moves first.
                let moves = self.move_names();
                if let Some(m) = self.rng.pick(&moves).cloned()
                    && (self.pet.manifest.signature.is_empty() || self.rng.chance(0.7))
                    && self.start_move(&m)
                {
                    return;
                }
                self.plan.push_back(Step::Signature);
            }
            Reaction::Sleep => {
                self.plan.clear();
                self.set_state(State::Sleep { until: Some(self.time + 120.) });
                return;
            }
        }
        self.next_step();
    }

    fn reaction_anim(&self, what: &str) -> Option<String> {
        self.pet.manifest.reactions.get(what).filter(|a| self.has_anim(a)).cloned()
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

    /// The area the pet is in.
    fn area(&self) -> Rect {
        self.layout.area_at(self.body.pos.x, self.body.pos.y - self.height() * 0.5)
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
                    if key.starts_with(LEDGE_PREFIX) {
                        self.drop_to = Some(key);
                    }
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
                Step::Leap { dx, apex, anim, spin, land, arc } => {
                    let from = self.body.pos;
                    let a = self.area();
                    let w = self.width();
                    let x = (from.x + dx).clamp(a.x + w, (a.right() - w).max(a.x + w));
                    let to = match surface::below(&self.surfaces, x, from.y - self.height()) {
                        Some(s) => Vec2::new(x, s.y),
                        None => Vec2::new(x, from.y),
                    };
                    self.leap(to, apex, anim, land);
                    self.arc_rotate = arc;
                    if spin.abs() > 0.1 {
                        let c = self.center_of(&self.player.name.clone());
                        self.pivot = Pivot::Center;
                        self.place_center(c);
                        self.spin_omega = spin * 1.6;
                        self.spin_target = Some(spin);
                    }
                    return;
                }
                Step::LeapTo { to, apex, anim, land } => {
                    self.leap(to, apex, anim, land);
                    return;
                }
                Step::Dash { anim, x } => {
                    let Some(s) = self.ground_surface().cloned() else { continue };
                    let target = s.clamp(x, self.width() * 0.6);
                    if (target - self.body.pos.x).abs() < self.width() * 0.5 {
                        continue;
                    }
                    self.facing_right = target > self.body.pos.x;
                    return self.set_state(State::Dash { anim, target, turns: 1 });
                }
                Step::Climb { wall } => {
                    let Some(w) = self.walls.iter().find(|w| w.key == wall).cloned() else {
                        continue;
                    };
                    self.facing_right = w.side == Side::Right;
                    let from = self.center_of(&self.player.name.clone());
                    // Where the paws grip, a little way up.
                    let y = (self.body.pos.y - self.height() * 0.55)
                        .min(w.y1 - self.height() * 0.5)
                        .max(w.y0 + self.height());
                    let grip = Vec2::new(w.x, y);
                    let here = self.body.pos;
                    self.body.pos = grip;
                    let to = self.center_of("climb_wall");
                    self.body.pos = here;
                    self.body.ground = None;
                    self.set_state(State::Hop { from, to, t: 0., dur: 0.28, wall, grip });
                    self.place_center(from);
                    return;
                }
                Step::Swing { anchor } => {
                    if self.start_swing(anchor, 0) {
                        return;
                    }
                }
                Step::Zip { to, key } => {
                    let from = self.body.pos;
                    let d = Vec2::new(to.x - from.x, to.y - from.y).len();
                    let dur = (d / (260. * self.s)).clamp(0.25, 1.1);
                    self.body.ground = None;
                    self.facing_right = to.x >= from.x;
                    return self.set_state(State::Zip { from, to, t: 0., dur, key });
                }
                Step::Flight { kind, key, x } => {
                    let Some(s) = surface::find(&self.surfaces, &key).cloned() else { continue };
                    let land = Vec2::new(s.clamp(x, self.width()), s.y);
                    let dir = self.dir();
                    let size = (self.width(), self.height());
                    let area = self.area();
                    let path = moves::flight_path(
                        kind,
                        self.body.pos,
                        dir,
                        area,
                        size,
                        land,
                        &mut self.rng,
                    );
                    self.body.ground = None;
                    self.body.vel = Vec2::new(0., -40. * self.s);
                    self.set_state(State::Flight {
                        kind,
                        path: path.into(),
                        hold: None,
                        looping: false,
                        key,
                    });
                    let c = self.center_of(&self.player.name.clone());
                    self.pivot = Pivot::Center;
                    self.place_center(c);
                    return;
                }
                Step::PortalTo(x) => self.portal_pref = Some(x),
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
            has_signature: !self.pet.manifest.signature.is_empty() || !self.move_names().is_empty(),
            cursor_near: self.cursor.is_some_and(|c| self.layout.bounds.contains(c.x, c.y)),
            can_explore: self.surfaces.len() > 1,
            user_idle_min: self.user_idle / 60.,
        };
        if self.ledge_tour() || self.fond_moment() {
            return;
        }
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
            Choice::ShowOff => self.show_off(),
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

    /// Now and then, hops down the focused chat's messages, one ledge to the
    /// next (SP4/SP5). True when it set off.
    fn ledge_tour(&mut self) -> bool {
        let mut ledges: Vec<Surface> = self
            .surfaces
            .iter()
            .filter(|s| s.key.starts_with(LEDGE_PREFIX) && s.width() > self.width() * 1.5)
            .cloned()
            .collect();
        if ledges.len() < 2 || !self.rng.chance(self.tour_chance()) {
            return false;
        }
        ledges.sort_by(|a, b| a.y.total_cmp(&b.y));
        let start = (self.rng.next_u64() as usize) % ledges.len();
        let count = 2 + (self.rng.next_u64() % 2) as usize;
        for s in ledges.iter().cycle().skip(start).take(count.min(ledges.len())) {
            let x = self.rng.range((s.x0, s.x1));
            self.plan.push_back(Step::Jump { key: s.key.clone(), x });
            self.plan.push_back(Step::Idle { secs: self.rng.range((0.4, 1.2)) });
        }
        self.next_step();
        true
    }

    /// A signature animation or one of its scripted moves.
    fn show_off(&mut self) {
        let moves = self.move_names();
        if let Some(m) = self.rng.pick(&moves).cloned()
            && (self.pet.manifest.signature.is_empty() || self.rng.chance(0.55))
            && self.start_move(&m)
        {
            return;
        }
        self.signature();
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
            self.plan.push_back(Step::Bubble(Glyph::Arrow));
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
                // Think: sits by it with "…" over its head.
                let secs = self.rng.range((2., 4.));
                self.facing_right = panel.rect.center().0 >= self.body.pos.x;
                self.bubble(Glyph::Dots);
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
                let dir = self.dir();
                self.body.ground = None;
                self.body.vel = Vec2::new(
                    dir * 110. * self.s,
                    -(2. * GRAVITY * self.s * self.height() * 0.9).sqrt(),
                );
                self.set_state(State::Air { anim: Some(anim) });
                self.fire_effects(0);
            }
            Motion::Fly => {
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
                let room = moves::room(self.area(), self.width(), self.height());
                let up = moves::clamp_to(
                    &room,
                    Vec2::new(
                        here.x + self.rng.range((-160., 160.)) * self.s / 2.,
                        here.y - self.height() * 2.5,
                    ),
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

    // ------------------------------------------------------------ moves

    /// The scripted moves this pet does.
    pub fn move_names(&self) -> Vec<String> {
        MOVES.iter().filter(|m| self.pet.manifest.has_move(m)).map(|m| m.to_string()).collect()
    }

    /// Starts scripted move `name` from where the pet stands; false when it
    /// cannot do it here (no wall in reach, nothing to swing from, …).
    pub fn start_move(&mut self, name: &str) -> bool {
        if !self.pet.manifest.has_move(name) || self.body.ground.is_none() {
            return false;
        }
        self.plan.clear();
        let ok = match name {
            "wall_climb" => self.plan_wall_climb(),
            "web_swing" => self.plan_swing(),
            "flight" => self.plan_flight(),
            "glide" => self.plan_glide(),
            "grapple" => self.plan_grapple(),
            "smash_leap" => self.plan_smash_leap(),
            "dash_slash" | "shield_charge" | "transform_drive" | "belly_slide" => {
                self.plan_dash(name)
            }
            "portal_hop" => self.plan_portal_hop(),
            "arc_jumps" => self.plan_arc_jumps(),
            _ => false,
        };
        if ok {
            self.next_step();
        } else {
            self.plan.clear();
        }
        ok
    }

    fn dir(&self) -> f32 {
        if self.facing_right { 1. } else { -1. }
    }

    /// Runs to the foot of a wall it can reach and climbs it.
    fn plan_wall_climb(&mut self) -> bool {
        let Some(g) = self.ground_surface().cloned() else { return false };
        let (w, h) = (self.width(), self.height());
        let x = self.body.pos.x;
        let mut best: Option<(f32, Wall)> = None;
        for wall in &self.walls {
            let base = wall.x - wall.side.dir() * w * 0.55;
            let reach = wall.y1 >= g.y - h * 1.2 && wall.y1 <= g.y + h * 0.5;
            let tall = wall.y0 < g.y - h * 2.5;
            let on = base >= g.x0 - 1. && base <= g.x1 + 1.;
            if reach && tall && on {
                let d = (base - x).abs() * self.rng.range((0.7, 1.3));
                if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                    best = Some((d, wall.clone()));
                }
            }
        }
        let Some((_, wall)) = best else { return false };
        let base = wall.x - wall.side.dir() * w * 0.55;
        self.plan.push_back(Step::Walk { x: base, run: true });
        self.plan.push_back(Step::Face(wall.x));
        self.plan.push_back(Step::Climb { wall: wall.key });
        true
    }

    /// Somewhere high ahead to fix a web line: a panel's top corner, else
    /// the top edge.
    fn swing_anchor(&self, from: Vec2, dir: f32) -> Option<Vec2> {
        let (w, h) = (self.width(), self.height());
        let a = self.area();
        let ok = |p: Vec2| {
            let dx = (p.x - from.x) * dir;
            let dy = from.y - p.y;
            dx > w * 0.8
                && dx < w * 6.
                && dy > h * 2.2
                && dy < h * 7.
                && p.y >= a.y
                && p.x > a.x + w
                && p.x < a.right() - w
        };
        let mut best: Option<(f32, Vec2)> = None;
        let mut rects: Vec<Rect> = self.layout.panels.iter().map(|p| p.rect).collect();
        rects.extend(self.layout.window);
        for r in rects {
            for c in [Vec2::new(r.x, r.y), Vec2::new(r.right(), r.y)] {
                if ok(c) {
                    let score = ((c.x - from.x) * dir - w * 3.).abs();
                    if best.is_none_or(|(b, _)| score < b) {
                        best = Some((score, c));
                    }
                }
            }
        }
        best.map(|(_, c)| c).or_else(|| {
            let p = Vec2::new(from.x + dir * w * 3., (from.y - h * 4.5).max(a.y + 2.));
            ok(p).then_some(p)
        })
    }

    fn plan_swing(&mut self) -> bool {
        let mut dir = self.dir();
        let mut anchor = self.swing_anchor(self.body.pos, dir);
        if anchor.is_none() {
            dir = -dir;
            anchor = self.swing_anchor(self.body.pos, dir);
        }
        let Some(anchor) = anchor else { return false };
        self.plan.push_back(Step::Face(self.body.pos.x + dir));
        if self.has_anim("web_shoot") {
            self.plan.push_back(Step::Perform { anim: "web_shoot".into(), loops: 1 });
        }
        self.plan.push_back(Step::Swing { anchor });
        true
    }

    /// Hangs from `anchor` and swings; false when it cannot.
    fn start_swing(&mut self, anchor: Vec2, chain: u32) -> bool {
        let h = self.height();
        let hand = Vec2::new(self.body.pos.x, self.body.pos.y - h * 0.8);
        let below = surface::below(&self.surfaces, anchor.x, anchor.y + 1.)
            .map_or(self.area().bottom(), |s| s.y);
        let r =
            Vec2::new(hand.x - anchor.x, hand.y - anchor.y).len().min(below - anchor.y - h * 1.1);
        if r < h * 1.2 {
            return false;
        }
        let theta = (hand.x - anchor.x).atan2((hand.y - anchor.y).max(1.));
        let dir = self.dir();
        self.body.ground = None;
        self.spin_target = None;
        self.spin_omega = 0.;
        let omega = dir * (1.2 + 0.4 * chain as f32);
        self.set_state(State::Swing { anchor, theta, omega, r, t: 0., chain });
        self.body.pos = Vec2::new(anchor.x + r * theta.sin(), anchor.y + r * theta.cos());
        self.pivot = Pivot::Anchor;
        self.angle = -theta;
        true
    }

    /// Takes off and flies a path that ends on a surface.
    fn plan_flight(&mut self) -> bool {
        let kind = match self
            .pet
            .manifest
            .moves
            .get("flight")
            .and_then(|m| m.get("kind"))
            .and_then(|k| k.as_str())
        {
            Some("jet") => FlightKind::Jet,
            Some("glide") => FlightKind::Glide,
            _ => FlightKind::Wings,
        };
        let Some((key, x)) = self.landing_spot(None) else { return false };
        if let Some(t) = self.pet.manifest.move_anim("flight", "takeoff", "takeoff") {
            self.plan.push_back(Step::Perform { anim: t, loops: 1 });
        }
        self.plan.push_back(Step::Flight { kind, key, x });
        true
    }

    /// A surface to come down on (lower than `below_y` if given): key and x.
    fn landing_spot(&mut self, below_y: Option<f32>) -> Option<(String, f32)> {
        let (w, h) = (self.width(), self.height());
        let area = self.area();
        let here = self.body.ground.clone();
        let mut opts: Vec<Surface> = self
            .surfaces
            .iter()
            .filter(|s| s.width() > w * 2.5 && below_y.is_none_or(|y| s.y > y + h))
            .filter(|s| area.overlap(&Rect::new(s.x0, s.y - 2., s.width(), 4.)) > 0.)
            .cloned()
            .collect();
        if opts.len() > 1 {
            opts.retain(|s| Some(&s.key) != here.as_ref());
        }
        let s = self.rng.pick(&opts).cloned()?;
        let x = self.rng.range((s.x0 + w, s.x1 - w));
        Some((s.key, x))
    }

    /// Glides down from up high; from low down it grapples up first.
    fn plan_glide(&mut self) -> bool {
        let a = self.area();
        if self.body.pos.y > a.y + a.h * 0.55 {
            return self.plan_grapple();
        }
        let Some((key, x)) = self.landing_spot(Some(self.body.pos.y)) else { return false };
        self.plan.push_back(Step::Flight { kind: FlightKind::Glide, key, x });
        true
    }

    /// Fires a grapple to a ledge above, zips up, perches crouched on the
    /// corner, then glides down or drops.
    fn plan_grapple(&mut self) -> bool {
        let (w, h) = (self.width(), self.height());
        let pos = self.body.pos;
        let mut best: Option<(f32, Vec2, String)> = None;
        for s in &self.surfaces {
            if s.y > pos.y - h * 2. || s.width() < w * 1.5 {
                continue;
            }
            for x in [s.x0 + w * 0.45, s.x1 - w * 0.45] {
                let d = Vec2::new(x - pos.x, s.y - pos.y).len();
                if d < h * 14. {
                    let score = d * self.rng.range((0.6, 1.4));
                    if best.as_ref().is_none_or(|(b, _, _)| score < *b) {
                        best = Some((score, Vec2::new(x, s.y), s.key.clone()));
                    }
                }
            }
        }
        let Some((_, to, key)) = best else { return false };
        self.plan.push_back(Step::Face(to.x));
        if let Some(a) = self.pet.manifest.move_anim("grapple", "fire", "grapple") {
            self.plan.push_back(Step::Perform { anim: a, loops: 1 });
        }
        self.plan.push_back(Step::Zip { to, key });
        if let Some(p) = self.pet.manifest.move_anim("grapple", "perch", "perch") {
            let loops = 2 + (self.rng.next_u64() % 3) as u32;
            self.plan.push_back(Step::Perform { anim: p, loops });
        }
        let spot = {
            let keep = self.body.pos;
            self.body.pos = to;
            let spot = self.landing_spot(Some(to.y));
            self.body.pos = keep;
            spot
        };
        if let Some((k, x)) = spot {
            if self.pet.manifest.has_move("glide") && self.rng.chance(0.65) {
                self.plan.push_back(Step::Flight { kind: FlightKind::Glide, key: k, x });
            } else {
                let land = self.pet.manifest.move_anim("glide", "land", "hero_land");
                let dx = (x - to.x).clamp(-w * 4., w * 4.);
                self.plan.push_back(Step::Leap {
                    dx,
                    apex: h * 0.5,
                    anim: None,
                    spin: 0.,
                    land,
                    arc: false,
                });
            }
        }
        true
    }

    /// Crouch, a huge leap, and a smash landing.
    fn plan_smash_leap(&mut self) -> bool {
        let (w, h) = (self.width(), self.height());
        let pos = self.body.pos;
        let a = self.area();
        let mut dir = self.dir();
        if (dir > 0. && a.right() - pos.x < w * 3.) || (dir < 0. && pos.x - a.x < w * 3.) {
            dir = -dir;
        }
        let x = (pos.x + dir * w * self.rng.range((2.5, 5.)))
            .clamp(a.x + w, (a.right() - w).max(a.x + w));
        let Some(s) = surface::below(&self.surfaces, x, pos.y - h * 3.).cloned() else {
            return false;
        };
        self.plan.push_back(Step::Face(x));
        if let Some(c) = self.pet.manifest.move_anim("smash_leap", "crouch", "leap_crouch") {
            self.plan.push_back(Step::Perform { anim: c, loops: 1 });
        }
        let anim = self.pet.manifest.move_anim("smash_leap", "air", "leap");
        let land = self.pet.manifest.carry.smash_land.clone().or_else(|| Some("smash".into()));
        let apex = h * self.pet.manifest.move_f32("smash_leap", "apex", 2.6);
        self.plan.push_back(Step::LeapTo { to: Vec2::new(x, s.y), apex, anim, land });
        true
    }

    /// A move along the ground: something before, a dash, something after.
    fn plan_dash(&mut self, name: &str) -> bool {
        let Some(g) = self.ground_surface().cloned() else { return false };
        let w = self.width();
        let m = &self.pet.manifest;
        let Some(dash) = m.move_anim(name, "dash", name) else { return false };
        let before = m.move_anim(name, "before", "");
        let after = m.move_anim(name, "after", "");
        let dist = m.move_f32(name, "distance", 5.) * w;
        let runup = m.move_bool(name, "runup", false);
        if g.width() < w * 3. {
            return false;
        }
        let mut dir = self.dir();
        let x = self.body.pos.x;
        if (dir > 0. && g.x1 - x < dist * 0.6) || (dir < 0. && x - g.x0 < dist * 0.6) {
            dir = -dir;
        }
        self.plan.push_back(Step::Face(x + dir));
        if let Some(b) = before {
            self.plan.push_back(Step::Perform { anim: b, loops: 1 });
        }
        if runup {
            self.plan.push_back(Step::Walk { x: x + dir * w * 1.5, run: true });
        }
        self.plan.push_back(Step::Dash { anim: dash, x: x + dir * dist });
        if let Some(a) = after {
            self.plan.push_back(Step::Perform { anim: a, loops: 1 });
        }
        true
    }

    /// Opens a portal and comes out near the opposite edge.
    fn plan_portal_hop(&mut self) -> bool {
        let Some(anim) = self.pet.manifest.move_anim("portal_hop", "anim", "portal") else {
            return false;
        };
        let a = self.area();
        let w = self.width();
        let far = if self.body.pos.x > a.center().0 { a.x + w * 1.5 } else { a.right() - w * 1.5 };
        self.plan.push_back(Step::PortalTo(far));
        self.plan.push_back(Step::Perform { anim, loops: 1 });
        true
    }

    /// Leaps in arcs along the ground, nose along each arc.
    fn plan_arc_jumps(&mut self) -> bool {
        let Some(anim) = self.pet.manifest.move_anim("arc_jumps", "anim", "leap") else {
            return false;
        };
        let (w, h) = (self.width(), self.height());
        let a = self.area();
        let mut dir = self.dir();
        let mut x = self.body.pos.x;
        let n = self.pet.manifest.move_f32("arc_jumps", "count", 3.) as u32;
        for _ in 0..n.clamp(1, 5) {
            if (dir > 0. && a.right() - x < w * 3.5) || (dir < 0. && x - a.x < w * 3.5) {
                dir = -dir;
                self.plan.push_back(Step::Face(x + dir));
            }
            let dx = dir * w * 2.5;
            x += dx;
            self.plan.push_back(Step::Leap {
                dx,
                apex: h * 1.4,
                anim: Some(anim.clone()),
                spin: 0.,
                land: None,
                arc: true,
            });
        }
        true
    }

    /// Thrown into an arc that comes down on `to`.
    fn leap(&mut self, to: Vec2, apex: f32, anim: Option<String>, land: Option<String>) {
        let from = self.body.pos;
        // Never above the top of its area.
        let a = self.area();
        let room_top = a.y + self.height() * 1.05;
        let apex = apex.min((from.y.min(to.y) - room_top).max(4.));
        self.body.vel = physics::jump_velocity(from, to, apex, GRAVITY * self.s);
        self.body.ground = None;
        if (to.x - from.x).abs() > 1. {
            self.facing_right = to.x >= from.x;
        }
        self.air_land = land;
        self.set_state(State::Air { anim });
        self.fire_effects(0);
    }

    /// Leaps from where it is to `to` on a surface.
    fn jump_to(&mut self, to: Vec2) {
        let from = self.body.pos;
        let apex = self.height() * 0.6 + (from.y - to.y).max(0.) * 0.15;
        self.leap(to, apex, None, None);
    }

    fn fall(&mut self) {
        self.body.ground = None;
        if !matches!(
            self.state,
            State::Air { .. }
                | State::Dragged
                | State::Fly { .. }
                | State::Flight { .. }
                | State::Swing { .. }
                | State::Zip { .. }
                | State::Hop { .. }
                | State::Wall { .. }
                | State::WallAct { .. }
                | State::Ceiling { .. }
        ) {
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
            State::Land { anim } => anim.clone(),
            State::Dragged => "dragged".into(),
            State::Hop { .. } => "jump".into(),
            State::Wall { mode, .. } => match mode {
                WallMode::Climb => "climb_wall",
                WallMode::Cling => "wall_cling",
                WallMode::Slip => "wall_slip",
            }
            .into(),
            State::WallAct { act, .. } => match act {
                WallAct::PullUp => "pull_up",
                WallAct::PullOver => "pull_over",
                WallAct::Kick => "wall_jump",
            }
            .into(),
            State::Ceiling { .. } => "ceiling".into(),
            State::Swing { .. } => "swing".into(),
            State::Flight { kind, .. } => self.flight_anim(*kind, false),
            State::Zip { .. } => self
                .pet
                .manifest
                .move_anim("grapple", "zip", "zip")
                .unwrap_or_else(|| "jump".into()),
        };
        // Standing and clinging states are upright.
        if matches!(
            state,
            State::Idle { .. }
                | State::Sit { .. }
                | State::Sleep { .. }
                | State::Walk { .. }
                | State::Perform { .. }
                | State::Dash { .. }
                | State::Land { .. }
                | State::Follow { .. }
                | State::Wall { .. }
                | State::WallAct { .. }
                | State::Ceiling { .. }
                | State::Hop { .. }
                | State::Zip { .. }
        ) {
            self.angle = 0.;
            self.spin_omega = 0.;
            self.spin_target = None;
            self.pivot = Pivot::Anchor;
            self.arc_rotate = false;
        }
        if !matches!(state, State::Dragged) {
            self.drag = None;
            self.player.rate = 1.;
        }
        if matches!(state, State::Sleep { .. }) {
            self.next_zz = self.time + 0.8;
        }
        self.state = state;
        self.state_since = self.time;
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
        let rate = self.player.rate;
        self.player = Player::new(&resolved, spec.frames, spec.fps, spec.looping);
        self.player.rate = rate;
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
            State::Land { .. } => self.next_step(),
            State::WallAct { key, act } => self.wall_act_done(&key, act),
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

    /// The animation a flight shows.
    fn flight_anim(&self, kind: FlightKind, hover: bool) -> String {
        let m = &self.pet.manifest;
        let fly = self.fly_anim().unwrap_or_else(|| "jump".into());
        match kind {
            FlightKind::Jet => {
                let key = if hover { "hover" } else { "cruise" };
                m.move_anim("flight", key, &fly).unwrap_or(fly)
            }
            FlightKind::Wings => m.move_anim("flight", "cruise", &fly).unwrap_or(fly),
            FlightKind::Glide => {
                let name = if m.has_move("glide") { "glide" } else { "flight" };
                let key = if hover { "flap" } else { "anim" };
                let default = if hover { fly.as_str() } else { "glide" };
                m.move_anim(name, key, default).unwrap_or(fly)
            }
        }
    }

    fn update_state(&mut self, dt: f32) {
        let s = self.s;
        let area = self.area();
        let walls = (area.x + self.width() * 0.3, area.right() - self.width() * 0.3);
        match self.state.clone() {
            State::Idle { until } | State::Sit { until } => {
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
            State::Perform { .. } | State::Land { .. } => {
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
                self.record_ghost(dt);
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
            State::Air { anim } => self.update_air(dt, anim, walls),
            State::Fly { anim: _, to, key } => {
                let d = Vec2::new(to.x - self.body.pos.x, to.y - self.body.pos.y);
                let dist = d.len();
                let speed = FLY
                    * s
                    * self.traits.speed.max(0.9)
                    * physics::ease((dist / (40. * s)).min(1.)).max(0.35);
                let step = speed * dt;
                // Close enough (an edge can keep it a few pixels off).
                if dist <= step.max(self.height() * 0.2) {
                    self.body.pos = to;
                    match key.and_then(|k| surface::find(&self.surfaces, &k).cloned()) {
                        Some(g) => {
                            self.body.land_on(&g);
                            self.set_state(State::Land { anim: "land".into() });
                        }
                        None => self.next_step(),
                    }
                } else {
                    self.body.pos.x += d.x / dist * step;
                    self.body.pos.y += d.y / dist * step;
                    self.body.vel = Vec2::new(d.x / dist * speed, d.y / dist * speed);
                    if d.x.abs() > 2. {
                        self.facing_right = d.x > 0.;
                    }
                    // A little tilt into the way it flies.
                    let tilt = (d.y / dist * 0.25 * self.dir()).clamp(-0.2, 0.2);
                    self.angle += (tilt - self.angle) * (dt * 6.).min(1.);
                }
                self.dirty = true;
            }
            State::Dragged => self.update_drag(dt),
            State::Hop { from, to, t, dur, wall, grip } => {
                let t = t + dt;
                let k = (t / dur).min(1.);
                let lift = (k * PI).sin() * self.height() * 0.25;
                let c = Vec2::new(
                    from.x + (to.x - from.x) * physics::ease(k),
                    from.y + (to.y - from.y) * k - lift,
                );
                self.place_center(c);
                self.dirty = true;
                if k >= 1. {
                    self.squash = -0.1;
                    let until = self.time + 0.25;
                    self.set_state(State::Wall { key: wall, mode: WallMode::Cling, until });
                    self.body.pos = grip;
                } else {
                    self.state = State::Hop { from, to, t, dur, wall, grip };
                }
            }
            State::Wall { key, mode, until } => self.update_wall(dt, key, mode, until),
            State::WallAct { key, .. } => match self.walls.iter().find(|w| w.key == key) {
                Some(w) => self.body.pos.x = w.x,
                None => self.set_state(State::Air { anim: None }),
            },
            State::Ceiling { target, until } => {
                let speed = self.pet.manifest.move_f32("wall_climb", "ceiling_speed", 55.) * s;
                let dir = (target - self.body.pos.x).signum();
                self.body.pos.y = area.y + s;
                self.body.pos.x += dir * speed * dt;
                self.facing_right = dir > 0.;
                self.dirty = true;
                if (target - self.body.pos.x) * dir <= 0. || self.time >= until {
                    // Let go: a flip on the way down and a hero landing.
                    let c = self.center_of(&self.player.name.clone());
                    self.body.vel = Vec2::new(dir * 40. * s, 20. * s);
                    self.air_land = self.pet.manifest.carry.hard_land.clone();
                    let tuck = self.has_anim("tuck").then(|| "tuck".to_string());
                    self.set_state(State::Air { anim: tuck });
                    self.pivot = Pivot::Center;
                    self.place_center(c);
                    self.spin_omega = dir * 9.;
                    self.spin_target = Some(dir * TAU);
                }
            }
            State::Swing { anchor, theta, omega, r, t, chain } => {
                self.update_swing(dt, (anchor, theta, omega, r, t, chain))
            }
            State::Flight { kind, path, hold, looping, key } => {
                self.update_flight(dt, kind, path, (hold, looping), key)
            }
            State::Zip { from, to, t, dur, key } => {
                let t = t + dt;
                let k = (t / dur).min(1.);
                // Speeds up as the line reels in.
                let e = (k * k * (2. - k * 0.6)).min(1.);
                self.body.pos =
                    Vec2::new(from.x + (to.x - from.x) * e, from.y + (to.y - from.y) * e);
                self.dirty = true;
                if k >= 1. {
                    match surface::find(&self.surfaces, &key).cloned() {
                        Some(g) => {
                            self.body.pos = to;
                            self.body.land_on(&g);
                            // Faces out over the edge it perches on.
                            self.facing_right = to.x >= (g.x0 + g.x1) / 2.;
                            self.squash = -0.12;
                            self.dust_burst(to, 3);
                            self.set_state(State::Land { anim: "land".into() });
                        }
                        None => self.set_state(State::Air { anim: None }),
                    }
                } else {
                    self.state = State::Zip { from, to, t, dur, key };
                }
            }
        }
    }

    fn update_air(&mut self, dt: f32, anim: Option<String>, walls: (f32, f32)) {
        let s = self.s;
        // Dropping onto a message ledge: only that ledge catches it.
        let target = self
            .drop_to
            .as_ref()
            .and_then(|k| surface::find(&self.surfaces, k))
            .filter(|t| t.spans(self.body.pos.x))
            .cloned();
        let result = match &target {
            Some(t) => self.body.step_air(dt, s, std::slice::from_ref(t), walls, true),
            None => self.body.step_air(dt, s, &self.surfaces, walls, true),
        };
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
        if self.body.vel.x.abs() > 5. && self.spin_target.is_none() && !self.arc_rotate {
            self.facing_right = self.body.vel.x > 0.;
        }
        if self.arc_rotate {
            // Nose along the arc.
            let v = self.body.vel;
            let a = v.y.atan2(v.x.abs().max(1.)) * self.dir() * 0.8;
            if self.pivot != Pivot::Center {
                let c = self.center_of(&self.player.name.clone());
                self.pivot = Pivot::Center;
                self.place_center(c);
            }
            self.angle = a;
        }
        match result {
            AirResult::Landed { speed, .. } => {
                let (kind, anim) = self.landing_for(speed);
                self.arc_rotate = false;
                self.thrown = false;
                self.air_land = None;
                self.drop_to = None;
                self.land_with(kind, anim);
            }
            AirResult::Bounced { surface, speed } => {
                let (kind, anim) = self.landing_for(speed);
                // Heroes and smashers stick the landing instead of bouncing.
                if matches!(kind, Landing::Hero | Landing::Smash)
                    && let Some(g) = surface::find(&self.surfaces, &surface).cloned()
                {
                    self.body.land_on(&g);
                    self.arc_rotate = false;
                    self.thrown = false;
                    self.air_land = None;
                    self.drop_to = None;
                    self.land_with(kind, anim);
                } else {
                    self.bubble_at(Glyph::Dust, self.body.pos);
                }
            }
            AirResult::Flying => {}
        }
    }

    /// How it lands coming down at `speed` (screen pixels per second): the
    /// landing its jump asked for, else what the fall and the pet call for.
    fn landing_for(&self, speed: f32) -> (Landing, Option<String>) {
        let m = &self.pet.manifest;
        match self.air_land.clone() {
            Some(a) if Some(&a) == m.carry.smash_land.as_ref() || a == "smash" => {
                (Landing::Smash, Some(a))
            }
            Some(a) => (Landing::Hero, Some(a)),
            None => {
                let hero = m.carry.hard_land.as_ref().is_some_and(|a| self.has_anim(a));
                let smash = m.carry.smash_land.as_ref().is_some_and(|a| self.has_anim(a));
                (carry::landing(speed / self.s, self.thrown, hero, smash), None)
            }
        }
    }

    /// Comes down: the landing's animation, dust, shakes and cracks.
    fn land_with(&mut self, kind: Landing, anim: Option<String>) {
        let feet = self.body.pos;
        let (w, s) = (self.width(), self.s);
        let weight = self.pet.manifest.carry.weight;
        let anim = match kind {
            Landing::Soft => "land".to_string(),
            Landing::Hard => {
                self.bubble_at(Glyph::Dust, Vec2::new(feet.x - w * 0.3, feet.y));
                self.bubble_at(Glyph::Dust, Vec2::new(feet.x + w * 0.3, feet.y));
                // Heavy pets come down with a thump.
                if weight >= 1.8 {
                    self.dust_burst(feet, 4);
                    self.quake = Some((0., 0.25, (s / 2.).max(1.) * weight.min(3.)));
                }
                "land".to_string()
            }
            Landing::Hero => {
                let a = anim
                    .or_else(|| self.pet.manifest.carry.hard_land.clone())
                    .unwrap_or_else(|| "hero_land".into());
                self.dust_burst(feet, 6);
                self.quake = Some((0., 0.3, (s / 2.).max(1.) * 2.));
                a
            }
            Landing::Smash => {
                let a = anim
                    .or_else(|| self.pet.manifest.carry.smash_land.clone())
                    .unwrap_or_else(|| "smash".into());
                self.dust_burst(feet, 8);
                self.quake = Some((0., 0.55, (s / 2.).max(1.) * 4.));
                let dir = self.dir();
                self.add_crack(Vec2::new(feet.x + dir * w * 0.25, feet.y - 3. * s));
                if let Some(g) = self.body.ground.clone() {
                    self.shake = Some((g, 0.));
                }
                a
            }
        };
        self.set_state(State::Land { anim });
        // A squash on impact, harder the harder it came down.
        self.squash = match kind {
            Landing::Soft => -0.06,
            Landing::Hard => -0.18,
            Landing::Hero => -0.1,
            Landing::Smash => -0.14,
        };
        self.squash_v = 0.;
        if kind == Landing::Smash && self.pet.effects.contains_key("shockwave") {
            let anim_name = self.player.name.clone();
            self.spawn_effect("shockwave", &anim_name);
        }
    }

    /// A fake crack in the screen at `at` (at most two at once).
    fn add_crack(&mut self, at: Vec2) {
        let radius = 30. * self.s;
        let segs = moves::crack(&mut self.rng, radius);
        if self.cracks.len() >= MAX_CRACKS {
            self.cracks.remove(0);
        }
        // Wholly inside the area.
        let a = self.layout.area_at(at.x, at.y);
        let r = radius + 2.;
        let pos = Vec2::new(
            at.x.clamp(a.x + r, (a.right() - r).max(a.x + r)),
            at.y.clamp(a.y + r, (a.bottom() - r).max(a.y + r)),
        );
        self.cracks.push(Crack { pos, segs, radius, age: 0., ttl: 3.6 });
        self.dirty = true;
    }

    fn update_drag(&mut self, dt: f32) {
        let carry = &self.pet.manifest.carry;
        let (hovers, weight, wriggle) = (carry.hovers, carry.weight, carry.wriggle.clamp(0., 2.));
        let s = self.s;
        // Squirming: small random kicks to the swing.
        let kick = if wriggle > 0. && dt > 0. {
            self.rng.range((-1., 1.)) * wriggle * 14. * dt
        } else {
            0.
        };
        let Some(drag) = &mut self.drag else { return };
        if dt > 0. {
            let v = Vec2::new((drag.pivot.x - drag.last.x) / dt, (drag.pivot.y - drag.last.y) / dt);
            let raw = Vec2::new((v.x - drag.vel.x) / dt, (v.y - drag.vel.y) / dt);
            let lim = 9000. * s / 2.;
            drag.acc = Vec2::new(
                (drag.acc.x + (raw.x - drag.acc.x) * 0.5).clamp(-lim, lim),
                (drag.acc.y + (raw.y - drag.acc.y) * 0.5).clamp(-lim, lim),
            );
            drag.vel = v;
            drag.last = drag.pivot;
        }
        // Fliers flap to stay up, heavy pets swing slowly.
        let (g, damping) = carry::swing_params(hovers, weight);
        drag.pend.omega += kick;
        drag.pend.step(dt, drag.acc, GRAVITY * s * g, damping);
        let omega = drag.pend.omega;
        self.angle = drag.pend.rotation();
        // Livelier dangling the faster it swings (and the more it squirms).
        self.player.rate = 1. + omega.abs().min(6.) * 0.25 + wriggle * 0.3;
        self.follow_pivot();
        self.dirty = true;
    }

    fn update_wall(&mut self, dt: f32, key: String, mode: WallMode, until: f64) {
        let Some(wall) = self.walls.iter().find(|w| w.key == key).cloned() else {
            return self.set_state(State::Air { anim: None });
        };
        let (s, h) = (self.s, self.height());
        let m = &self.pet.manifest;
        let speed = m.move_f32("wall_climb", "speed", 32.) * s;
        let slips = m.move_bool("wall_climb", "slips", true);
        let looks = m.move_bool("wall_climb", "look", true);
        let anchor = m.anchor_of(m.resolve("climb_wall"));
        self.body.pos.x = wall.x;
        self.facing_right = wall.side == Side::Right;
        // Where it stops: its head just over a ledge, or at the top edge.
        let top = if wall.ledge.is_some() {
            wall.y0 + (anchor[1] - 3.).max(0.) * s
        } else {
            wall.y0 + (anchor[1] + 1.) * s
        };
        let low = (wall.y1 - h * 0.45).max(top);
        match mode {
            WallMode::Climb => {
                self.dirty = true;
                self.body.pos.y -= speed * dt;
                if slips && self.rng.chance(dt * 0.35) {
                    let until = self.time + 0.35;
                    return self.set_state(State::Wall { key, mode: WallMode::Slip, until });
                }
                if looks && self.rng.chance(dt * 0.22) {
                    let until = self.time + self.rng.range((0.8, 2.)) as f64;
                    return self.set_state(State::Wall { key, mode: WallMode::Cling, until });
                }
                // Now and then it jumps off halfway.
                if wall.ledge.is_none()
                    && self.body.pos.y < low - h * 3.
                    && self.rng.chance(dt * 0.05)
                {
                    return self.set_state(State::WallAct { key, act: WallAct::Kick });
                }
                if self.body.pos.y <= top {
                    self.body.pos.y = top;
                    return self.wall_top(&wall);
                }
            }
            WallMode::Slip => {
                self.dirty = true;
                self.body.pos.y = (self.body.pos.y + speed * 2.4 * dt).min(low);
                if self.time >= until {
                    self.squash = -0.06;
                    let until = self.time + 0.45;
                    return self.set_state(State::Wall { key, mode: WallMode::Cling, until });
                }
            }
            WallMode::Cling => {
                if self.time >= until {
                    return self.set_state(State::Wall { key, mode: WallMode::Climb, until: 0. });
                }
            }
        }
        self.body.pos.y = self.body.pos.y.clamp(top, low);
    }

    /// At the top of a wall: pull up onto the ledge, crawl onto the
    /// ceiling, or kick off.
    fn wall_top(&mut self, wall: &Wall) {
        if let Some(ledge) = &wall.ledge
            && let Some(g) = surface::find(&self.surfaces, ledge).cloned()
        {
            if self.has_anim("pull_up") {
                self.body.pos.y = wall.y0;
                return self
                    .set_state(State::WallAct { key: wall.key.clone(), act: WallAct::PullUp });
            }
            let x = g.clamp(wall.x + wall.side.dir() * self.width() * 0.5, self.width() * 0.5);
            self.body.pos = Vec2::new(x, g.y);
            self.body.land_on(&g);
            return self.set_state(State::Land { anim: "land".into() });
        }
        if self.pet.manifest.move_bool("wall_climb", "ceiling", false) && self.has_anim("ceiling") {
            let a = self.area();
            let dir = -wall.side.dir();
            let span = a.w - self.width() * 2.;
            let start = wall.x + dir * self.width() * 0.6;
            let target = (start + dir * self.rng.range((0.25, 0.7)) * span)
                .clamp(a.x + self.width(), (a.right() - self.width()).max(a.x + self.width()));
            let until = self.time + 6.;
            self.set_state(State::Ceiling { target, until });
            self.body.pos = Vec2::new(start, a.y + self.s);
            return;
        }
        self.set_state(State::WallAct { key: wall.key.clone(), act: WallAct::Kick })
    }

    fn wall_act_done(&mut self, key: &str, act: WallAct) {
        let wall = self.walls.iter().find(|w| w.key == key).cloned();
        let s = self.s;
        match (act, wall) {
            // Hooked on and heaved up: now over the edge (a second strip
            // placed on the same corner).
            (WallAct::PullUp, Some(w)) if self.has_anim("pull_over") => {
                self.set_state(State::WallAct { key: key.to_string(), act: WallAct::PullOver });
                self.body.pos = Vec2::new(w.x, w.y0);
            }
            (WallAct::PullUp | WallAct::PullOver, Some(w)) => {
                let ledge =
                    w.ledge.as_deref().and_then(|k| surface::find(&self.surfaces, k)).cloned();
                if let Some(g) = ledge {
                    let dx = self.pet.manifest.move_f32("wall_climb", "pull_dx", 8.) * s;
                    let x = g.clamp(w.x + w.side.dir() * dx, self.width() * 0.5);
                    self.facing_right = w.side == Side::Right;
                    self.set_state(State::Idle { until: self.time + 0.6 });
                    self.body.pos = Vec2::new(x, g.y);
                    self.body.land_on(&g);
                    return;
                }
                self.set_state(State::Air { anim: None });
            }
            (WallAct::Kick, Some(w)) => {
                let away = -w.side.dir();
                let c = self.center_of(&self.player.name.clone());
                self.facing_right = away > 0.;
                self.body.vel = Vec2::new(away * 120. * s, -150. * s);
                let twist = self.has_anim("twist").then(|| "twist".to_string());
                self.set_state(State::Air { anim: twist });
                self.place_center(Vec2::new(c.x + away * self.width() * 0.2, c.y));
            }
            _ => self.set_state(State::Air { anim: None }),
        }
    }

    fn update_swing(
        &mut self,
        dt: f32,
        (anchor, theta, omega, r, t, chain): (Vec2, f32, f32, f32, f32, u32),
    ) {
        let s = self.s;
        let mut p = Pendulum { theta, omega, r, alpha0: 0. };
        p.step(dt, Vec2::default(), GRAVITY * s, 0.05);
        let t = t + dt;
        self.body.pos = Vec2::new(anchor.x + r * p.theta.sin(), anchor.y + r * p.theta.cos());
        self.body.vel = p.com_velocity();
        self.angle = -p.theta;
        self.pivot = Pivot::Anchor;
        self.dirty = true;
        let dir = self.dir();
        let forward = p.theta * dir > 0.55 && p.omega * dir > 0.;
        let back = p.omega * dir < -0.05 && t > 0.3;
        if forward || back || t > 3.5 {
            let v = p.com_velocity();
            let v = Vec2::new(v.x, v.y.min(-60. * s));
            // On to a second line, if there is one ahead.
            if chain == 0 && forward {
                let hang = Vec2::new(self.body.pos.x, self.body.pos.y + self.height() * 0.8);
                if let Some(next) = self.swing_anchor(hang, dir)
                    && (next.x - anchor.x) * dir > self.width()
                {
                    let keep = self.body.pos;
                    self.body.pos = hang;
                    if self.start_swing(next, chain + 1) {
                        return;
                    }
                    self.body.pos = keep;
                }
            }
            // The pivot moves to the middle without the sprite jumping.
            let (x, _) = self.placement();
            let (_, strip) = self.pet.strip(&self.player.name);
            let (cx, cy) = x.apply(strip.fw as f32 / 2., strip.fh as f32 / 2.);
            let tuck = self.has_anim("tuck").then(|| "tuck".to_string());
            self.body.vel = v;
            self.set_state(State::Air { anim: tuck });
            self.air_land = self.pet.manifest.carry.hard_land.clone();
            self.pivot = Pivot::Center;
            self.place_center(Vec2::new(cx, cy));
            self.spin_omega = dir * 7.;
            self.spin_target = Some(carry::spin_target(self.angle, self.spin_omega, true));
            return;
        }
        self.state = State::Swing { anchor, theta: p.theta, omega: p.omega, r, t, chain };
    }

    fn update_flight(
        &mut self,
        dt: f32,
        kind: FlightKind,
        mut path: VecDeque<Waypoint>,
        (mut hold, mut looping): (Option<f64>, bool),
        key: String,
    ) {
        let (s, w, h) = (self.s, self.width(), self.height());
        let base = match kind {
            FlightKind::Jet => 150.,
            FlightKind::Wings => 100.,
            FlightKind::Glide => 70.,
        };
        let speed = self.pet.manifest.move_f32("flight", "speed", base) * s;
        let Some(wp) = path.front().copied() else {
            return self.set_state(State::Air { anim: None });
        };
        self.dirty = true;
        if let Some(until) = hold {
            // Hovering in place (a beam, a breath of fire, a look round).
            self.body.vel = Vec2::new(self.body.vel.x * 0.85, self.body.vel.y * 0.85);
            self.angle *= 0.85;
            if self.time >= until {
                path.pop_front();
                hold = None;
                let anim = self.flight_anim(kind, false);
                self.play(&anim);
            }
            self.state = State::Flight { kind, path, hold, looping, key };
            return;
        }
        let d = Vec2::new(wp.p.x - self.body.pos.x, wp.p.y - self.body.pos.y);
        let dist = d.len();
        let arrive = if wp.act == Act::Land { (dist / (h * 1.5)).clamp(0.3, 1.) } else { 1. };
        let want = if dist > 0.01 {
            Vec2::new(d.x / dist * speed * arrive, d.y / dist * speed * arrive)
        } else {
            Vec2::default()
        };
        let turn = if looping {
            9.
        } else if kind == FlightKind::Jet {
            5.
        } else {
            3.5
        };
        let k = (turn * dt).min(1.);
        let mut v = Vec2::new(
            self.body.vel.x + (want.x - self.body.vel.x) * k,
            self.body.vel.y + (want.y - self.body.vel.y) * k,
        );
        // Dip before the top edge instead of leaving.
        let room = moves::room(self.area(), w, h);
        if self.body.pos.y + v.y * 0.3 < room.y {
            v.y = v.y.max((room.y - self.body.pos.y) / 0.3);
        }
        self.body.vel = v;
        self.body.pos.x += v.x * dt;
        self.body.pos.y += v.y * dt;
        if looping {
            // Turns with its heading round the loop.
            self.angle = if self.facing_right { v.y.atan2(v.x) } else { (-v.y).atan2(-v.x) };
        } else {
            if v.x.abs() > 6. * s {
                self.facing_right = v.x > 0.;
            }
            let nose = (v.y / speed.max(1.)).clamp(-1., 1.) * 0.4 * self.dir();
            self.angle += (nose - self.angle) * (dt * 5.).min(1.);
        }
        let reach = (speed * dt * 1.5).max(h * 0.35);
        let landing_reach = speed * dt * 1.2 + 1.;
        if (wp.act != Act::Land && dist <= reach)
            || (wp.act == Act::Land && dist <= landing_reach.max(h * 0.1))
        {
            match wp.act {
                Act::Pass => {
                    path.pop_front();
                }
                Act::Loop => {
                    looping = true;
                    path.pop_front();
                }
                Act::LoopEnd => {
                    looping = false;
                    path.pop_front();
                }
                Act::Hover(secs) => {
                    hold = Some(self.time + secs as f64);
                    let anim = self.flight_anim(kind, true);
                    self.play(&anim);
                }
                Act::Fire | Act::Beam => {
                    let which = if wp.act == Act::Fire { "fire" } else { "beam" };
                    match self.pet.manifest.move_anim("flight", which, which) {
                        Some(anim) => {
                            let spec = &self.pet.manifest.animations[&anim];
                            let secs = spec.frames as f32 / spec.fps;
                            hold = Some(self.time + secs as f64 + 0.05);
                            self.angle = 0.;
                            self.play(&anim);
                        }
                        None => {
                            path.pop_front();
                        }
                    }
                }
                Act::Land => {
                    let g = surface::find(&self.surfaces, &key)
                        .cloned()
                        .or_else(|| surface::below(&self.surfaces, wp.p.x, wp.p.y - 2.).cloned());
                    match g {
                        Some(g) => {
                            self.body.pos = Vec2::new(g.clamp(wp.p.x, w * 0.5), g.y);
                            self.body.land_on(&g);
                            let m = &self.pet.manifest;
                            let land = match kind {
                                FlightKind::Jet => m.carry.hard_land.clone(),
                                FlightKind::Glide if m.has_move("glide") => {
                                    m.move_anim("glide", "land", "hero_land")
                                }
                                _ => None,
                            };
                            let landing =
                                if land.is_some() { Landing::Hero } else { Landing::Soft };
                            self.land_with(landing, land);
                        }
                        None => self.set_state(State::Air { anim: None }),
                    }
                    return;
                }
            }
        } else if !looping {
            // Cruise or hover by speed (jets), flap when climbing (gliders).
            let hover = match kind {
                FlightKind::Jet => v.len() < speed * 0.55 || wp.act == Act::Land,
                FlightKind::Glide => v.y < -10. * s,
                FlightKind::Wings => false,
            };
            let anim = self.flight_anim(kind, hover);
            if self.player.name != self.pet.manifest.resolve(&anim) {
                self.play(&anim);
            }
        }
        if path.is_empty() {
            return self.set_state(State::Air { anim: None });
        }
        self.state = State::Flight { kind, path, hold, looping, key };
    }

    // ------------------------------------------------------------ effects

    /// Says `text` in a bubble over the pet for `secs` (SP2). A new line
    /// replaces the one showing. Empty text clears it.
    pub fn say(&mut self, text: &str, secs: f32) {
        let px = (self.s * 4.3).clamp(12., 26.);
        self.speech = crate::speech::bubble(text, px, (self.s / 1.5).max(1.)).map(|img| Speech {
            img,
            age: 0.,
            ttl: secs.clamp(1.5, 12.),
        });
        self.dirty = true;
    }

    /// What it is saying, as the bubble's size (for tests and the overlay).
    pub fn speaking(&self) -> Option<(u32, u32)> {
        self.speech.as_ref().map(|sp| (sp.img.w, sp.img.h))
    }

    /// Where the speech bubble goes: over the pet's head, inside its area.
    fn speech_rect(&self) -> Option<Rect> {
        let sp = self.speech.as_ref()?;
        let (left, top, w, _) = self.sprite_box();
        let (bw, bh) = (sp.img.w as f32, sp.img.h as f32);
        let r = Rect::new(left + w / 2. - bw / 2., top - bh - self.s, bw, bh);
        let area = self.area();
        let (dx, dy) = r.shift_into(&area);
        Some(r.translate(dx.round(), dy.round()))
    }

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
            Glyph::Exclaim | Glyph::Arrow | Glyph::Check => (Vec2::new(0., -4. * s), 1.3),
            Glyph::Dots => (Vec2::new(0., -2. * s), 1.6),
            Glyph::Sweat => (Vec2::new(2. * s, 8. * s), 1.0),
            Glyph::Dust => (Vec2::new(self.rng.range((-6., 6.)) * s, -5. * s), 0.45),
        };
        if self.bubbles.len() < 24 {
            self.bubbles.push(Bubble { glyph, pos, vel, age: 0., ttl });
        }
        self.dirty = true;
    }

    /// Dust thrown out both ways along the ground.
    fn dust_burst(&mut self, at: Vec2, n: u32) {
        let s = self.s;
        for i in 0..n {
            let side = if i % 2 == 0 { 1. } else { -1. };
            let k = (i / 2) as f32;
            let vel = Vec2::new(side * (18. + 10. * k) * s, -(6. + 5. * k) * s);
            let pos = Vec2::new(at.x + side * (2. + k * 3.) * s, at.y);
            if self.bubbles.len() < 24 {
                self.bubbles.push(Bubble { glyph: Glyph::Dust, pos, vel, age: 0., ttl: 0.55 });
            }
        }
        self.dirty = true;
    }

    /// Leaves a fading copy behind while a fast animation that asks for it plays.
    fn record_ghost(&mut self, dt: f32) {
        let wants =
            self.pet.manifest.animations.get(&self.player.name).is_some_and(|a| a.afterimages);
        if !wants {
            return;
        }
        self.ghost_t += dt;
        if self.ghost_t >= 0.04 {
            self.ghost_t = 0.;
            let (x, _) = self.placement();
            let anim = self.player.name.clone();
            self.ghosts.push_back(Ghost { x, anim, frame: self.player.frame, age: 0. });
            while self.ghosts.len() > 8 {
                self.ghosts.pop_front();
            }
        }
    }

    /// The pet's point `p` (in its right-facing frame) on screen.
    fn frame_point(&self, p: [f32; 2]) -> Vec2 {
        let (x, _) = self.placement();
        let (_, strip) = self.pet.strip(&self.player.name);
        let u = if x.flip { strip.fw as f32 - (p[0] + 0.5) } else { p[0] + 0.5 };
        let (sx, sy) = x.apply(u, p[1] + 0.5);
        Vec2::new(sx, sy)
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
        let dir = self.dir();
        let [fw, fh] = self.pet.size().map(|v| v as f32);
        let spec = &fx.spec;
        let origin = spec.origin.map(|o| self.frame_point(o));
        let feet = self.body.pos;
        let front = self.frame_point([fw * 0.85, fh * 0.45]);
        let anim_secs = self.player.duration();
        let lname = name.to_ascii_lowercase();
        let area = self.area();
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
                // Aimed the way it faces, turned with the sprite.
                let tilt = self.angle * dir;
                for i in 0..count {
                    let spread =
                        if count > 1 { (i as f32 / (count - 1) as f32 - 0.5) * 0.5 } else { 0. };
                    let lift = if spec.gravity { -0.75 } else { 0. };
                    let angle = lift + spread + tilt + self.rng.range((-0.08, 0.08));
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
                let end_x = (start.x + dir * range).clamp(area.x, area.right());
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
                    let x = x.clamp(area.x + 8. * s, (area.right() - 8. * s).max(area.x + 8. * s));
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
        if self.effects.len() + out.len() <= 64 {
            self.effects.extend(out);
        }
        self.dirty = true;
    }

    /// Where a web line sticks: the nearest panel corner above and ahead,
    /// else straight up-ahead towards the top of the area.
    fn line_target(&self, from: Vec2, dir: f32) -> Vec2 {
        let b = self.area();
        let mut best: Option<(f32, Vec2)> = None;
        for p in &self.layout.panels {
            for corner in [Vec2::new(p.rect.x, p.rect.y), Vec2::new(p.rect.right(), p.rect.y)] {
                let dx = (corner.x - from.x) * dir;
                let dy = from.y - corner.y;
                if dx > 10. && dy > self.height() * 0.5 && b.contains(corner.x, corner.y + 1.) {
                    let d = dx * dx + dy * dy;
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, corner));
                    }
                }
            }
        }
        best.map(|(_, c)| c).unwrap_or_else(|| {
            let reach = 90. * self.s;
            Vec2::new(
                (from.x + dir * reach * 0.6).clamp(b.x + 2., b.right() - 2.),
                (from.y - reach).max(b.y + 2.),
            )
        })
    }

    fn portal_destination(&mut self) -> Vec2 {
        let here = self.body.ground.clone();
        if let Some(x) = self.portal_pref.take()
            && let Some(s) = surface::below(&self.surfaces, x, self.area().y).cloned()
        {
            return Vec2::new(s.clamp(x, self.width()), s.y);
        }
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
        let dir = self.dir();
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
                let line = e.kind == EffectKind::Line;
                e.pos = Vec2::new(feet.x + off.x * if line { 1. } else { dir }, feet.y + off.y);
                if !line {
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
        // Minions that dissolve leave a wisp of dust.
        let gone: Vec<Vec2> = self
            .effects
            .iter()
            .filter(|e| e.kind == EffectKind::Spawn && e.age >= e.ttl)
            .map(|e| e.pos)
            .collect();
        self.effects.retain(|e| e.age < e.ttl);
        for p in gone {
            self.bubble_at(Glyph::Dust, Vec2::new(p.x, p.y - 4. * self.s));
        }
        for b in &mut self.bubbles {
            b.age += dt;
            b.pos.x += b.vel.x * dt;
            b.pos.y += b.vel.y * dt;
        }
        let bubbles = self.bubbles.len();
        self.bubbles.retain(|b| b.age < b.ttl);
        if let Some(sp) = &mut self.speech {
            sp.age += dt;
            if sp.age >= sp.ttl - SPEECH_FADE {
                self.dirty = true;
            }
            if sp.age >= sp.ttl {
                self.speech = None;
            }
        }
        for c in &mut self.cracks {
            c.age += dt;
        }
        let cracks = self.cracks.len();
        self.cracks.retain(|c| c.age < c.ttl);
        for g in &mut self.ghosts {
            g.age += dt;
        }
        let ghosts = self.ghosts.len();
        self.ghosts.retain(|g| g.age < GHOST_SECS);
        if before != self.effects.len()
            || bubbles != self.bubbles.len()
            || cracks != self.cracks.len()
            || ghosts != self.ghosts.len()
            || !self.effects.is_empty()
            || !self.bubbles.is_empty()
            || !self.cracks.is_empty()
            || !self.ghosts.is_empty()
        {
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------ drawing

    /// Draws the pet onto a canvas sized and placed by [`Self::sprite_box`].
    pub fn draw_pet(&self, canvas: &mut Canvas) {
        let (x, _) = self.placement();
        let (_, strip) = self.pet.strip(&self.player.name);
        canvas.blit_xform(strip.frame(self.player.frame), &x, 1.);
    }

    /// A rope (web line, grapple line) the pet hangs on, if any: from, to, colour.
    fn rope(&self) -> Option<(Vec2, Vec2, u32)> {
        let color = |mv: &str, default: u32| {
            self.pet
                .manifest
                .moves
                .get(mv)
                .and_then(|m| m.get("rope"))
                .and_then(|c| c.as_str())
                .and_then(parse_color)
                .unwrap_or(default)
        };
        match &self.state {
            State::Swing { anchor, .. } => {
                Some((self.body.pos, *anchor, color("web_swing", 0xFFF6_F4EE)))
            }
            State::Zip { to, .. } => {
                let [fw, _] = self.pet.size().map(|v| v as f32);
                let hand = self.frame_point([fw * 0.6, 3.]);
                Some((hand, *to, color("grapple", 0xFF3D_4350)))
            }
            _ => None,
        }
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
        if let Some(r) = self.speech_rect() {
            add(r);
        }
        for c in &self.cracks {
            let r = c.radius + 4.;
            add(Rect::new(c.pos.x - r, c.pos.y - r, r * 2., r * 2.));
        }
        for g in &self.ghosts {
            let (_, strip) = self.pet.strip(&g.anim);
            let (l, t, r, b) = g.x.bounds(strip.fw, strip.fh);
            add(Rect::new(l - 1., t - 1., r - l + 2., b - t + 2.));
        }
        if let Some((a, b, _)) = self.rope() {
            let (x, y) = (a.x.min(b.x) - s, a.y.min(b.y) - s);
            add(Rect::new(x, y, (a.x - b.x).abs() + 2. * s, (a.y - b.y).abs() + 2. * s));
        }
        if let Some((key, _)) = &self.shake
            && let Some(sf) = surface::find(&self.surfaces, key)
        {
            add(Rect::new(sf.x0, sf.y - 3. * s, sf.width(), 6. * s));
        }
        // Only inside the area the pet is in: the window never leaves the screen.
        let (qx, qy) = self.quake_offset();
        let (_, pet) = self.placement();
        let a = self.layout.area_for(&pet);
        area.map(|r| r.translate(qx, qy)).and_then(|r| r.intersect(&a))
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
        // The whole layer shakes with a quake.
        let (qx, qy) = self.quake_offset();
        canvas.x -= qx as i32;
        canvas.y -= qy as i32;
        self.draw_fx_at(canvas);
        canvas.x += qx as i32;
        canvas.y += qy as i32;
    }

    fn draw_fx_at(&self, canvas: &mut Canvas) {
        let s = self.s;
        for c in &self.cracks {
            draw_crack(canvas, c);
        }
        for g in &self.ghosts {
            let (_, strip) = self.pet.strip(&g.anim);
            let alpha = 0.4 * (1. - g.age / GHOST_SECS);
            canvas.blit_xform(strip.frame(g.frame), &g.x, alpha);
        }
        if let Some((a, b, color)) = self.rope() {
            canvas.line((a.x, a.y), (b.x, b.y), color, (s / 2.).max(1.).round());
        }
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
                    // Minions dissolve slowly; shots fade fast.
                    let fade_secs = if e.kind == EffectKind::Spawn { 0.6 } else { 0.15 };
                    let fade = if e.ttl.is_finite() {
                        ((e.ttl - e.age) / fade_secs).clamp(0., 1.)
                    } else {
                        1.
                    };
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
        let said = self.speech.as_ref().and(self.speech_rect());
        for b in &self.bubbles {
            let img = b.glyph.image();
            let pop = (b.age / 0.12).min(1.);
            let fade = ((b.ttl - b.age) / 0.3).clamp(0., 1.);
            let scale = (s * (0.6 + 0.4 * pop)).max(1.).round();
            let (x, y) = (b.pos.x - img.w as f32 * scale / 2., b.pos.y - img.h as f32 * scale);
            // Words win: a glyph under the speech bubble is not drawn.
            let glyph = Rect::new(x, y, img.w as f32 * scale, img.h as f32 * scale);
            if said.is_some_and(|r| r.intersect(&glyph).is_some()) {
                continue;
            }
            canvas.blit(&img, x, y, scale, false, fade);
        }
        if let (Some(sp), Some(r)) = (&self.speech, self.speech_rect()) {
            let pop = 0.85 + 0.15 * (sp.age / 0.12).min(1.);
            let fade = ((sp.ttl - sp.age) / SPEECH_FADE).clamp(0., 1.);
            let (w, h) = (sp.img.w as f32, sp.img.h as f32);
            if pop >= 1. {
                canvas.blit(&sp.img, r.x, r.y, 1., false, fade);
            } else {
                // Grows out of its tail.
                canvas.blit(
                    &sp.img,
                    r.x + w * (1. - pop) / 2.,
                    r.y + h * (1. - pop),
                    pop,
                    false,
                    fade,
                );
            }
        }
    }
}

/// A crack in the "glass": white lines with a pale shine beside them and a
/// grey shadow, fading out over its last second and a half.
fn draw_crack(canvas: &mut Canvas, c: &Crack) {
    let fade = ((c.ttl - c.age) / 1.5).clamp(0., 1.);
    // It spreads out over the first tenth of a second.
    let grow = (c.age / 0.1).min(1.);
    for (a, b, w) in &c.segs {
        let p = |v: &Vec2, dx: f32, dy: f32| (c.pos.x + v.x * grow + dx, c.pos.y + v.y * grow + dy);
        // A grey shadow, the crack, a white shine on the heavy lines.
        canvas.thin_line(p(a, 1., 1.), p(b, 1., 1.), 0xFF5A_6170, 0.45 * fade);
        canvas.thin_line(p(a, 0., 0.), p(b, 0., 0.), 0xFFF2_F6FA, (0.55 + 0.4 * w) * fade);
        if *w > 0.55 {
            canvas.thin_line(p(a, 0., -1.), p(b, 0., -1.), 0xFFFF_FFFF, 0.5 * w * fade);
            canvas.thin_line(p(a, -1., 0.), p(b, -1., 0.), 0xFFB9_C0CC, 0.5 * fade);
        }
    }
    // The impact point: a small bright star.
    let k = 3. * grow;
    for (dx, dy) in [(-k, 0.), (k, 0.), (0., -k), (0., k)] {
        canvas.thin_line((c.pos.x, c.pos.y), (c.pos.x + dx, c.pos.y + dy), 0xFFFF_FFFF, 0.9 * fade);
    }
}

/// "#rrggbb" as an opaque premultiplied colour.
fn parse_color(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(|v| 0xFF00_0000 | v)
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

mod petting;
pub use petting::PET_MOVE_NAMES;

#[cfg(test)]
mod tests;
