//! The timeline (`docs/video-plan.md` §14.3): what lies when on which layer,
//! painted by hand so that thousands of clips scroll and zoom as smoothly as
//! ten. What a hand does here becomes a command of the video.
//!
//! - [`span`], [`rows`]: which part of the time is seen, where the layers are;
//! - [`cards`], [`paint`], [`mini`], [`heads`]: what they look like;
//! - [`fall`]: what is deleted falls to dust;
//! - [`guide`]: where things are right now, for the pointers of agents;
//! - [`under`], [`hold`], [`hands`]: what the mouse means;
//! - [`acts`], [`menus`]: what keys and menus do;
//! - [`needle`]: where it plays, over everything and painted by itself.

pub mod acts;
pub mod areas;
pub mod brush;
pub mod cards;
mod fall;
pub mod guide;
pub mod hands;
mod heads;
pub mod hold;
mod land;
pub mod lanes;
mod menus;
mod mini;
mod needle;
pub mod paint;
pub mod rows;
pub mod ruler;
pub mod shades;
pub mod span;
pub mod thumbs;
pub mod under;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use bhippi_ui::status::motion;
use bhippi_ui::theme::{SPACE_MD, active_theme};
use bhippi_video::{Clip, Comp, Id, Kind, Place, TrackId, Video};
use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, Entity, EventEmitter, ExternalPaths,
    HitboxBehavior, Pixels, Point, SharedString, Size, Subscription, Window, canvas, div,
    prelude::*, px,
};

use crate::cut::{Cut, CutEvent, Hands, made_of};
use crate::thing::Thing;
use crate::{dust, strip};
use areas::Area;
use bhippi_ui::room::in_room;
use brush::Brush;
use cards::{Before, Board, Film, GLIDES, Glide, Inside, Memory, Pace, Picked, is_off};
use fall::{Fall, Lay};
use guide::Paces;
use hands::{Hand, Mini};
use hold::Aim;
use lanes::Lanes;
use paint::Times;
use rows::{RULER, Room, Rows};
use shades::Shades;
use span::Sight;
use under::{Scene, Under};

pub use needle::timeline;

/// The names at the left, with the room beside them.
pub const HEADS: f32 = 112.0;
const SIDE: f32 = 10.0;
/// The whole video, small, under the layers.
pub const MINI: f32 = 22.0;
const MINI_UNDER: f32 = 8.0;
const MINI_OVER: f32 = 4.0;
/// A removed clip fades that long, in seconds.
const FADES: f32 = 0.2;
/// More clips than this do not glide one by one.
const MANY: usize = 400;

pub enum LineEvent {
    /// Go to this moment. `drag`: the hand is still down, there will be more.
    Seek { at: i64, drag: bool },
    /// Somebody takes hold of something: it stands still now.
    Stop,
    /// What it would be like if the hand let go now, and which moment shows
    /// that. None: it is as it was.
    Try(Option<(Arc<Video>, Option<i64>)>),
    /// Something else is chosen.
    Picked,
    /// Show the settings of what is chosen.
    Settings,
    /// Go into this comp, by this clip.
    Open { comp: Id, by: Id },
    /// Show this note.
    Note(Id),
    /// Put this clip into the chat.
    Ask(Id),
    /// The file of this source is not there, or of no use: help with it.
    Find(Id),
    /// Another part is to be played, or all of it.
    Range,
    /// To be said for a moment.
    Say(SharedString),
    /// Something was pressed: the keys belong here now.
    Touched,
}

/// What a press does to a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Move,
    /// Cuts it in two.
    Blade,
    /// Pulls an end, and everything after it comes along.
    Ripple,
    /// Shows another part of its source.
    Slip,
}

/// What it remembers of a place in the video while it shows another one.
#[derive(Clone)]
pub struct Seen {
    sight: Sight,
    top: f32,
    picked: Picked,
    lead: Option<Id>,
    ends: [Option<i64>; 2],
    folds: HashSet<Kind>,
    /// Where it stood.
    pub at: i64,
}

impl Seen {
    /// The part of it that is marked. It ends there.
    pub fn range(&self, end: i64) -> Option<[i64; 2]> {
        marked(self.ends, end)
    }
}

fn marked([from, to]: [Option<i64>; 2], end: i64) -> Option<[i64; 2]> {
    (from.is_some() || to.is_some())
        .then(|| [from.unwrap_or(0), to.unwrap_or(end)])
        .filter(|[from, to]| from < to)
}

/// What it would be like if the hand let go now.
struct Trial {
    video: Arc<Video>,
    aim: Aim,
}

/// A clip that was removed a moment ago.
struct Ghost {
    clip: Arc<Clip>,
    layer: TrackId,
    pace: Pace,
    act: u32,
}

pub struct Line {
    cut: Entity<Cut>,
    video: Arc<Video>,
    /// The comp that is shown. None: the main timeline.
    comp: Option<Id>,
    /// The part of it that is used outside.
    used: Option<[i64; 2]>,

    sight: Sight,
    rows: Rows,
    /// The room for them, with the ruler.
    high: f32,
    /// So far the rows are to be scrolled.
    rise: Option<f32>,
    folds: HashSet<Kind>,
    /// Where all of it is painted in the window, and the strip under it.
    at: Bounds<Pixels>,
    mini: Bounds<Pixels>,

    films: HashMap<Id, Film>,
    comps: HashMap<Id, Inside>,
    memory: Memory,
    bars: Option<mini::Bars>,

    needle: i64,
    /// The same with parts of a picture: while it plays the needle glides.
    fine: f64,
    plays: bool,
    /// Pictures that are ready to be played: from, and up to.
    ready: Vec<[i64; 2]>,

    picked: Picked,
    /// The clip that was chosen last: its settings and keyframes are shown.
    lead: Option<Id>,
    /// Rows of keyframes are shown.
    keys: bool,
    lanes: Option<Lanes>,

    tool: Tool,
    snap: bool,
    link: bool,
    beat: Option<f64>,
    /// Where the part begins and ends that is played or made.
    ends: [Option<i64>; 2],
    note: Option<Id>,
    /// Clips that were copied, to be put somewhere else.
    copied: Vec<Id>,
    /// The ones that were chosen when they were deleted: when they are back
    /// they are chosen again.
    fell: Vec<Id>,

    mouse: Option<[f32; 2]>,
    with: gpui::Modifiers,
    hover: Under,
    /// The layer whose name is under the mouse.
    over_head: Option<usize>,
    /// What of the strip's window is.
    over_mini: Option<Mini>,
    hand: Hand,
    trial: Option<Trial>,
    /// The settings hold something: it would be like this.
    tried: Option<Arc<Video>>,
    /// Something that is not on it yet hangs on the mouse.
    over: Option<land::Over>,
    menu: Option<menus::Open>,
    /// A layer gets another name, or will with the next picture.
    naming: Option<heads::Naming>,
    to_name: Option<TrackId>,

    glides: HashMap<Id, Glide>,
    /// When the change that comes now is shown, clip by clip.
    paces: Paces,
    /// What agents say they work on.
    areas: Vec<Area>,
    ghosts: Vec<Ghost>,
    /// Those that were deleted.
    falls: Vec<Fall>,
    /// The change that comes now was made by the hand: everything is where it
    /// belongs already.
    still: bool,
    stepping: bool,
    last: Option<Instant>,
    _watch: Subscription,
}

impl EventEmitter<LineEvent> for Line {}

impl Line {
    pub fn new(cut: Entity<Cut>, cx: &mut Context<Self>) -> Self {
        let watch = cx.subscribe(&cut, |this, cut, e: &CutEvent, cx| match e {
            CutEvent::Open => {
                this.films = this.look_at_films(cx);
                this.changed(cut.read(cx).video().clone(), &[], cx);
            }
            CutEvent::Changed { gone, .. } => {
                this.changed(cut.read(cx).video().clone(), gone, cx);
            }
            CutEvent::Footage(id) => {
                let film = this.film(id, cx);
                this.films.insert(id.clone(), film);
                this.memory.strips = None;
                this.comps = this.look_at_comps();
                cx.notify();
            }
            CutEvent::Said | CutEvent::Act(_) | CutEvent::Does(..) | CutEvent::Works => {}
        });
        // The small pictures leave the graphics card with it.
        cx.on_release(|this, cx| {
            this.memory.thumbs.all().into_iter().for_each(|i| cx.drop_image(i, None));
        })
        .detach();
        let video = cut.read(cx).video().clone();
        let mut this = Self {
            cut,
            video: Arc::default(),
            comp: None,
            used: None,
            sight: Sight::default(),
            rows: Rows::default(),
            high: 0.0,
            rise: None,
            folds: HashSet::new(),
            at: Bounds::default(),
            mini: Bounds::default(),
            films: HashMap::new(),
            comps: HashMap::new(),
            memory: Memory::default(),
            bars: None,
            needle: 0,
            fine: 0.0,
            plays: false,
            ready: Vec::new(),
            picked: Picked::default(),
            lead: None,
            keys: false,
            lanes: None,
            tool: Tool::default(),
            snap: true,
            link: true,
            beat: None,
            ends: [None; 2],
            note: None,
            copied: Vec::new(),
            fell: Vec::new(),
            mouse: None,
            with: gpui::Modifiers::default(),
            hover: Under::default(),
            over_head: None,
            over_mini: None,
            hand: Hand::None,
            trial: None,
            tried: None,
            over: None,
            menu: None,
            naming: None,
            to_name: None,
            glides: HashMap::new(),
            paces: Paces::default(),
            areas: Vec::new(),
            ghosts: Vec::new(),
            falls: Vec::new(),
            still: true,
            stepping: false,
            last: None,
            _watch: watch,
        };
        this.films = this.look_at_films(cx);
        this.changed(video, &[], cx);
        this
    }

    // ------------------------------------------------------ what is shown

    pub fn cut(&self) -> &Entity<Cut> {
        &self.cut
    }

    /// The layers that are shown: those of the video, or of the open comp.
    pub fn place(&self) -> &Place {
        static NONE: LazyLock<Place> = LazyLock::new(Place::default);
        self.video.place(self.comp.as_deref()).unwrap_or(&NONE)
    }

    pub fn end(&self) -> i64 {
        self.place().end()
    }

    /// The last moment there is something to see.
    pub fn last_moment(&self) -> i64 {
        (self.end() - 1).max(0)
    }

    /// Takes over how the video is by now, before it is told so.
    pub(crate) fn catch_up(&mut self, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        self.changed(video, &[], cx);
    }

    /// Something else is there now: clips glide to where they are, and those
    /// that were deleted fall to dust.
    fn changed(&mut self, video: Arc<Video>, fallen: &[Arc<Clip>], cx: &mut Context<Self>) {
        if Arc::ptr_eq(&self.video, &video) {
            return;
        }
        let old = std::mem::replace(&mut self.video, video);
        self.memory.forget();
        let still = std::mem::take(&mut self.still);
        let paces = std::mem::take(&mut self.paces);
        if self.video.sources.len() != self.films.len() {
            self.films = self.look_at_films(cx);
            self.memory.strips = None;
            let films = &self.films;
            let gone = self.memory.thumbs.keep(|of| match of {
                thumbs::Of::Film(id, _) => films.contains_key(id),
                thumbs::Of::Comp(_) => true,
            });
            gone.into_iter().for_each(|i| cx.drop_image(i, None));
        }
        self.comps = self.look_at_comps();
        if !still && motion(cx) {
            let was = old.place(self.comp.as_deref()).cloned().unwrap_or_default();
            self.glide_from(&was, fallen, &paces);
        }
        self.keep_picked(cx);
        // What is held may look different by now, or be gone.
        if self.hand.holds() {
            self.trial = None;
            self.pull(cx);
        }
        self.aim_over(cx);
        cx.notify();
    }

    /// Compares where clips were with where they are.
    fn glide_from(&mut self, was: &Place, fallen: &[Arc<Clip>], paces: &Paces) {
        let now = Instant::now();
        let span = self.sight.now;
        // What is seen when a pointer gets there is not known yet.
        let seen = |c: &Clip| {
            let (from, to) = (span.x(c.at as f64), span.x(c.end() as f64));
            paces.others.is_some() || to > -200.0 && from < self.sight.wide() + 200.0
        };
        let act = paces.act;
        let pace = |id: &Id| paces.of(id).unwrap_or(Pace { since: now, lasts: GLIDES });
        let old: HashMap<&Id, (usize, &Arc<Clip>)> = was
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(t, track)| track.clips.iter().map(move |c| (&c.id, (t, c))))
            .collect();
        let slots = was.tracks.iter().enumerate();
        let slots: HashMap<_, _> =
            slots.filter_map(|(i, t)| Some((t.id, self.rows.slot(i)?))).collect();
        let place = self.video.place(self.comp.as_deref());
        let (mut glides, mut there) = (Vec::new(), HashSet::new());
        for (track, c) in place.into_iter().flat_map(Place::clips) {
            there.insert(&c.id);
            let Some((t, o)) = old.get(&c.id) else {
                if seen(c) {
                    glides.push((c.id.clone(), Glide { pace: pace(&c.id), from: None, act }));
                }
                continue;
            };
            let layer = was.tracks[*t].id;
            if (o.at, o.length, layer) == (c.at, c.length, track) || !(seen(c) || seen(o)) {
                continue;
            }
            let Some(slot) = slots.get(&layer) else { continue };
            let across = [o.at as f64, o.length as f64];
            let mut from = Before { across, layer: Some(layer), slot: *slot };
            if let Some(runs) = self.glides.get(&c.id) {
                if runs.from.is_none() && !runs.pace.has_begun(now) {
                    // Nobody has seen it yet: it comes where it is now.
                    continue;
                }
                // On its way already: from where it is painted.
                let to = [span.x(across[0]) as f32, slot.0, span.wide(across[1]) as f32, slot.1];
                let ([x, y, w, h], _) = runs.at(to, now, span, |l| slots.get(&l).copied());
                let across = [span.frame(x.into()), f64::from(w) * span.each];
                from = Before { across, layer: None, slot: (y, h) };
            }
            glides.push((c.id.clone(), Glide { pace: pace(&c.id), from: Some(from), act }));
        }
        // Transitions that are new.
        let ways = |p: &Place| -> Vec<Id> {
            p.tracks.iter().flat_map(|t| &t.transitions).map(|q| q.id.clone()).collect()
        };
        let known: HashSet<Id> = ways(was).into_iter().collect();
        for id in place.map(ways).unwrap_or_default() {
            if !known.contains(&id) {
                glides.push((id.clone(), Glide { pace: pace(&id), from: None, act }));
            }
        }
        // One that is back does not fall any more.
        self.falls.retain(|f| !there.contains(&f.clip.id));
        let fallen: HashSet<&Id> = fallen.iter().map(|c| &c.id).collect();
        let gone = old.iter().filter(|(id, (_, c))| !there.contains(*id) && seen(c));
        let (falls, gone): (Vec<_>, Vec<_>) = gone.partition(|(id, _)| fallen.contains(*id));
        let gone: Vec<Ghost> = gone
            .into_iter()
            .map(|(id, (t, c))| {
                let pace = Pace { since: pace(id).since, lasts: FADES };
                Ghost { clip: (*c).clone(), layer: was.tracks[*t].id, pace, act }
            })
            .take(MANY)
            .collect();
        let solo = was.tracks.iter().any(|t| t.head.solo);
        let lay = |t: &usize, c: &Arc<Clip>| {
            let track = &was.tracks[*t];
            let (y, h) = *slots.get(&track.id)?;
            let (from, to) = (span.x(c.at as f64) as f32, span.x(c.end() as f64) as f32);
            let off = is_off(&track.head, track.id.kind, solo);
            let kind = track.id.kind;
            Some(Lay { clip: c.clone(), kind, y, h, across: [from, to - from], off })
        };
        let since = falls.first().map_or(now, |(id, _)| pace(id).since);
        let falls: Vec<Lay> = falls.into_iter().filter_map(|(_, (t, c))| lay(t, c)).collect();
        self.falls.extend(fall::falls(falls, self.sight.wide() as f32, since, act));
        if glides.len() <= MANY {
            self.glides.extend(glides);
        }
        self.ghosts.extend(gone);
    }

    fn look_at_films(&self, cx: &App) -> HashMap<Id, Film> {
        let video = self.cut.read(cx).video().clone();
        video.sources.iter().map(|s| (s.id.clone(), self.film(&s.id, cx))).collect()
    }

    /// What there is to show of a source by now.
    fn look_at_comps(&self) -> HashMap<Id, Inside> {
        use std::hash::{DefaultHasher, Hash as _, Hasher as _};
        let films = |id: &Id| {
            let mut all = DefaultHasher::new();
            for f in made_of(&self.video, id)[1].iter() {
                let film = self.films.get(*f);
                let strip = film.and_then(|f| Some((f.version, f.strip.as_ref()?.1)));
                strip.hash(&mut all);
            }
            all.finish()
        };
        let inside = |c: &Arc<Comp>| {
            let heard = self.video.comp_is_heard(&c.id);
            (c.id.clone(), Inside { clips: c.place.count(), heard, films: films(&c.id) })
        };
        self.video.comps.iter().map(inside).collect()
    }

    fn film(&self, id: &Id, cx: &App) -> Film {
        let cut = self.cut.read(cx);
        let facts = cut.video().source(id).map(|s| s.facts).unwrap_or_default();
        let shape = facts.picture.map(|[w, h]| w as f32 / h.max(1) as f32);
        let Some(f) = cut.footage(id) else { return Film { shape, ..Film::default() } };
        let reel = &f.reel;
        Film {
            strip: reel.thumbs.clone().map(|s| (s, true)).or(reel.look.clone().map(|s| (s, false))),
            look: reel.look.clone(),
            waves: reel.waves.clone(),
            up: reel.waves.as_ref().map_or(1.0, |w| strip::lift(w)),
            shape,
            missing: f.missing || f.why().is_some(),
            version: f.version,
            copying: f.copying,
        }
    }

    // ---------------------------------------------------- what is chosen

    pub fn picked(&self) -> &Picked {
        &self.picked
    }

    /// The clip whose settings are shown.
    pub fn lead(&self) -> Option<&Id> {
        self.lead.as_ref()
    }

    /// Forgets what is not there any more.
    fn keep_picked(&mut self, cx: &mut Context<Self>) {
        let place = self.video.place(self.comp.as_deref());
        let before = (self.picked.clone(), self.lead.clone());
        if !self.picked.clips.is_empty() {
            let there: HashSet<&Id> =
                place.into_iter().flat_map(Place::clips).map(|(_, c)| &c.id).collect();
            self.picked.clips.retain(|id| there.contains(id));
            self.lead = self.lead.take().filter(|l| there.contains(l));
        } else if self.is_back(place) {
            self.picked.clips = std::mem::take(&mut self.fell).into_iter().collect();
            self.lead = self.lead.take().or_else(|| self.picked.clips.iter().next().cloned());
        } else {
            self.lead = None;
        }
        let ways = || place.into_iter().flat_map(|p| &p.tracks).flat_map(|t| &t.transitions);
        self.picked.transition =
            self.picked.transition.take().filter(|t| ways().any(|w| w.id == *t));
        self.look_at_keys();
        if before != (self.picked.clone(), self.lead.clone()) {
            cx.emit(LineEvent::Picked);
        }
    }

    /// What was chosen when it was deleted is there again.
    fn is_back(&self, place: Option<&Place>) -> bool {
        if self.fell.is_empty() {
            return false;
        }
        let there: HashSet<&Id> =
            place.into_iter().flat_map(Place::clips).map(|(_, c)| &c.id).collect();
        self.fell.iter().all(|id| there.contains(id))
    }

    /// The rows of keyframes belong to the clip that was chosen last.
    fn look_at_keys(&mut self) {
        let lead = self.lead.clone().filter(|_| self.keys);
        self.lanes = lead.and_then(|id| Lanes::of(self.place(), &id));
        if self.lanes.is_none() {
            self.picked.key = None;
        }
    }

    /// Chooses these clips, or these as well.
    pub fn pick(&mut self, ids: Vec<Id>, more: bool, cx: &mut Context<Self>) {
        if !more {
            self.picked.clips.clear();
        }
        self.picked.transition = None;
        self.picked.key = None;
        self.lead = ids.first().cloned().or(self.lead.take().filter(|_| more));
        self.picked.clips.extend(ids);
        self.look_at_keys();
        cx.emit(LineEvent::Picked);
        cx.notify();
    }

    /// Nothing is chosen any more. False: nothing was.
    pub fn pick_none(&mut self, cx: &mut Context<Self>) -> bool {
        let some = self.picked != Picked::default();
        (self.picked, self.lead) = (Picked::default(), None);
        self.look_at_keys();
        if some {
            cx.emit(LineEvent::Picked);
            cx.notify();
        }
        some
    }

    /// What commands have to know about the one who sits here.
    pub fn hands(&self) -> Hands {
        // In the order of time, so that sums over several are as expected.
        let place = self.place();
        let picked = place.clips().filter(|(_, c)| self.picked.clips.contains(&c.id));
        let mut all: Vec<&Arc<Clip>> = picked.map(|(_, c)| c).collect();
        all.sort_by_key(|c| c.at);
        Hands {
            playhead: self.needle,
            selection: all.into_iter().map(|c| c.id.clone()).collect(),
            open: self.comp.clone(),
        }
    }

    // --------------------------------------------- what the pane tells it

    /// It plays or stands here. Paints nothing by itself: the needle does.
    pub fn go(&mut self, at: f64, plays: bool, cx: &mut Context<Self>) {
        // A hair before a picture is that picture.
        (self.needle, self.fine, self.plays) = ((at + 1e-3).floor() as i64, at, plays);
        if plays && !self.hand.is_busy() {
            let was = self.sight.glides();
            self.sight.follow(at);
            if self.sight.glides() && !was {
                cx.notify();
            }
        }
    }

    pub fn needle(&self) -> i64 {
        self.needle
    }

    /// These pictures can be played at once. Paints nothing by itself.
    pub fn is_ready(&mut self, parts: Vec<[i64; 2]>) {
        self.ready = parts;
    }

    /// One picture is so wide, in points.
    pub fn each(&self) -> f64 {
        1.0 / self.sight.now.each
    }

    /// The needle comes into view.
    pub fn reveal(&mut self, cx: &mut Context<Self>) {
        self.sight.show(self.needle as f64, motion(cx));
        cx.notify();
    }

    /// The part of the open comp that can be seen outside.
    pub fn set_used(&mut self, used: Option<[i64; 2]>, cx: &mut Context<Self>) {
        if self.used != used {
            self.used = used;
            cx.notify();
        }
    }

    /// How this place looks now, to come back to it.
    pub fn seen(&self) -> Seen {
        Seen {
            sight: self.sight.clone(),
            top: self.rows.top,
            picked: self.picked.clone(),
            lead: self.lead.clone(),
            ends: self.ends,
            folds: self.folds.clone(),
            at: self.needle,
        }
    }

    /// Shows a comp, or the main timeline, as it was `seen` last. `used`: the
    /// part of it that can be seen outside.
    pub fn show(
        &mut self,
        comp: Option<Id>,
        used: Option<[i64; 2]>,
        seen: Option<Seen>,
        cx: &mut Context<Self>,
    ) {
        self.used = used;
        if self.comp != comp {
            self.give_up(cx);
            self.menu = None;
            self.comp = comp;
            self.rows = Rows::default();
            self.glides.clear();
            self.ghosts.clear();
            self.falls.clear();
            self.ready.clear();
            self.hover = Under::default();
            self.note = None;
            let seen = seen.unwrap_or_else(|| Seen {
                sight: Sight::default(),
                top: 0.0,
                picked: Picked::default(),
                lead: None,
                ends: [None; 2],
                folds: HashSet::new(),
                at: 0,
            });
            (self.sight, self.rows.top) = (seen.sight, seen.top);
            (self.picked, self.lead) = (seen.picked, seen.lead);
            (self.ends, self.folds) = (seen.ends, seen.folds);
            self.keep_picked(cx);
            cx.emit(LineEvent::Picked);
        }
        cx.notify();
    }

    pub fn comp(&self) -> Option<&Id> {
        self.comp.as_ref()
    }

    /// The note that is open.
    pub fn note(&self) -> Option<&Id> {
        self.note.as_ref()
    }

    pub fn open_note(&mut self, note: Option<Id>, cx: &mut Context<Self>) {
        if self.note != note {
            self.note = note;
            cx.notify();
        }
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tool = tool;
        cx.notify();
    }

    pub fn snaps(&self) -> bool {
        self.snap
    }

    pub fn set_snap(&mut self, on: bool, cx: &mut Context<Self>) {
        self.snap = on;
        cx.notify();
    }

    pub fn links(&self) -> bool {
        self.link
    }

    pub fn set_link(&mut self, on: bool, cx: &mut Context<Self>) {
        self.link = on;
        cx.notify();
    }

    pub fn shows_keys(&self) -> bool {
        self.keys
    }

    /// The part that is played or made. None: all of it.
    pub fn range(&self) -> Option<[i64; 2]> {
        marked(self.ends, self.end())
    }

    /// Larger or smaller around the needle, or around the middle when it
    /// cannot be seen.
    pub fn zoom(&mut self, times: f64, cx: &mut Context<Self>) {
        self.sight.zoom(times, self.middle(), motion(cx));
        cx.notify();
    }

    /// How large it is, from 0 to 1.
    pub fn size(&self) -> f64 {
        self.sight.size()
    }

    pub fn set_size(&mut self, size: f64, cx: &mut Context<Self>) {
        self.sight.set_size(size, self.middle());
        cx.notify();
    }

    fn middle(&self) -> f64 {
        let x = self.sight.now.x(self.needle as f64);
        if x > 0.0 && x < self.sight.wide() { x } else { self.sight.wide() / 2.0 }
    }

    pub fn whole(&mut self, cx: &mut Context<Self>) {
        self.sight.whole(motion(cx));
        cx.notify();
    }

    /// Everything there is to see is painted: the copies are made, and the
    /// small pictures of them.
    pub fn is_whole(&self, cx: &App) -> bool {
        let cut = self.cut.read(cx);
        let films = || self.films.values();
        cut.is_open()
            && !self.place().is_empty()
            && cut.copying().is_none()
            && films()
                .all(|f| f.missing || f.waves.is_some() || f.strip.as_ref().is_some_and(|s| s.1))
            && !self.memory.thumbs.is_busy()
            && !self.moves()
    }

    /// Where a clip is in the window, for pointers and hints.
    pub fn where_is(&self, clip: &str) -> Option<Bounds<Pixels>> {
        let (t, i) = self.place().find(clip)?;
        let c = &self.place().tracks[t].clips[i];
        let (y, h) = self.rows.slot(t)?;
        let (from, to) = (self.sight.now.x(c.at as f64), self.sight.now.x(c.end() as f64));
        Some(Bounds {
            origin: self.at.origin + gpui::point(px(from as f32), px(y)),
            size: gpui::size(px((to - from) as f32), px(h)),
        })
    }

    /// Shows how it would be, as long as the layers are the same ones. None:
    /// how it is.
    pub fn try_out(&mut self, video: Option<Arc<Video>>, cx: &mut Context<Self>) {
        let video = video.filter(|v| {
            let there = v.place(self.comp.as_deref()).map(|p| &p.tracks);
            let same = |t: &Vec<_>| t.len() == self.place().tracks.len();
            there.is_some_and(same)
        });
        if video.is_some() || self.tried.is_some() {
            self.tried = video;
            // Its words may be other ones.
            self.memory.names.clear();
            cx.notify();
        }
    }

    // -------------------------------------------------------------- moving

    /// Something is on its way and has to be painted again.
    fn moves(&self) -> bool {
        self.sight.glides()
            || self.rise.is_some()
            || !self.glides.is_empty()
            || !self.ghosts.is_empty()
            || !self.falls.is_empty()
            || self.over_edge() != [0.0; 2]
    }

    /// The layers scroll up or down.
    fn scroll(&mut self, by: f32, soft: bool, cx: &mut Context<Self>) {
        let most = self.rows.most();
        if most <= 0.0 {
            return;
        }
        if soft && motion(cx) {
            self.rise = Some((self.rise.unwrap_or(self.rows.top) + by).clamp(0.0, most));
        } else {
            self.rise = None;
            self.rows.scroll_to(self.rows.top + by);
        }
        cx.notify();
    }

    /// This layer comes into view.
    fn show_row(&mut self, track: usize, cx: &mut Context<Self>) {
        let row = self.rows.all.iter().position(|r| r.tracks().any(|t| t == track));
        if let Some(row) = row {
            let by = self.rows.top_for(row) - self.rows.top;
            if by != 0.0 {
                self.scroll(by, true, cx);
            }
        }
    }

    /// One picture of the screen further.
    fn step(&mut self, cx: &mut Context<Self>) {
        self.stepping = false;
        let now = Instant::now();
        let after = self.last.replace(now).map_or(1.0 / 60.0, |l| (now - l).as_secs_f64());
        let after = after.min(0.05);
        self.sight.glide(after);
        if let Some(to) = self.rise {
            let to = to.clamp(0.0, self.rows.most());
            let k = 1.0 - (-after * 19.0).exp() as f32;
            let next = self.rows.top + (to - self.rows.top) * k;
            if (to - next).abs() < 0.5 {
                self.rows.scroll_to(to);
                self.rise = None;
            } else {
                self.rows.scroll_to(next);
            }
        }
        let [dx, dy] = self.over_edge();
        if dx != 0.0 {
            self.sight.pan(f64::from(dx) * after * 14.0, false);
        }
        if dy != 0.0 {
            self.rows.scroll_to(self.rows.top + dy * after as f32 * 12.0);
        }
        if dx != 0.0 || dy != 0.0 {
            self.drag(cx);
            self.aim_over(cx);
        }
        self.glides.retain(|_, g| !g.pace.is_over(now));
        self.ghosts.retain(|g| !g.pace.is_over(now));
        self.falls.retain(|f| now.saturating_duration_since(f.since).as_secs_f32() < dust::LASTS);
        cx.notify();
    }

    // ------------------------------------------------------------ painting

    fn lay_rows(&mut self) {
        let keys = self.lanes.as_ref().map(|l| (l.track, l.all.len()));
        let open = self.hand.holds() || self.over.is_some();
        let room = Room { high: self.high, folds: self.folds.clone(), keys, open };
        let Self { rows, video, comp, .. } = self;
        match video.place(comp.as_deref()) {
            Some(place) => rows.lay(place, &room),
            None => rows.lay(&Place::default(), &room),
        }
    }

    /// All of it, for this much room.
    fn whole_view(
        &mut self,
        room: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = active_theme(window, cx);
        let [w, h] = [room.width, room.height].map(f32::from);
        let left = SIDE + HEADS;
        let wide = (w - left - SIDE).max(40.0);
        let high = (h - MINI - MINI_UNDER - MINI_OVER).max(RULER);
        // While there is nothing yet, there are some seconds to put things on.
        let end = match self.end() {
            0 => (self.video.rate.per_second() * span::EMPTY).round(),
            end => end as f64,
        };
        self.sight.room(wide.into(), end);
        if let Some(track) = self.to_name.take() {
            self.name_layer(track, window, cx);
        }
        self.high = high;
        self.lay_rows();
        if self.moves() {
            if !self.stepping {
                self.stepping = true;
                cx.on_next_frame(window, |this, _, cx| this.step(cx));
            }
        } else {
            self.last = None;
        }
        let view = cx.entity();
        let paper = {
            let (a, b) = (view.clone(), view.clone());
            canvas(
                move |b, window, cx| {
                    a.update(cx, |this, _| this.at = b);
                    window.insert_hitbox(b, HitboxBehavior::Normal)
                },
                move |at, hitbox, window, cx| {
                    b.update(cx, |this, cx| this.paint(at, window, cx));
                    hands::hear(&b, hitbox, window, cx);
                },
            )
        };
        let mini = {
            let (a, b) = (view.clone(), view);
            canvas(
                move |b, window, cx| {
                    a.update(cx, |this, _| this.mini = b);
                    window.insert_hitbox(b, HitboxBehavior::Normal)
                },
                move |at, hitbox, window, cx| {
                    b.update(cx, |this, cx| this.paint_mini(at, window, cx));
                    mini::hear(&b, hitbox, window, cx);
                },
            )
        };
        let empty = self.place().is_empty() && self.trial.is_none() && self.over.is_none();
        div()
            .id("video-line")
            .size_full()
            .relative()
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<Thing>, _, cx| {
                let thing = e.drag(cx).clone();
                this.over(&thing, e.event.position, e.event.modifiers, cx);
            }))
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                let files = Thing::Files(e.drag(cx).paths().into());
                this.over(&files, e.event.position, e.event.modifiers, cx);
            }))
            .on_drop(cx.listener(|this, _: &Thing, _, cx| this.drop_over(cx)))
            .on_drop(cx.listener(|this, _: &ExternalPaths, _, cx| this.drop_over(cx)))
            .child(paper.absolute().left(px(left)).top_0().w(px(wide)).h(px(high)))
            .child(self.heads(high, &theme, cx))
            .children(self.bar(w, high, &theme, cx))
            .child(mini.absolute().left(px(left)).top(px(high + MINI_OVER)).w(px(wide)).h(px(MINI)))
            .when(empty, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(RULER))
                        .w(px(wide))
                        .h(px((high - RULER).max(0.0)))
                        .p(px(SPACE_MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(theme.text_faint)
                        .opacity(self.falls.last().map_or(1.0, |f| dust::after(f.since)))
                        .child("Drop a clip here"),
                )
            })
            .children(self.menu(&theme, window, cx))
            .into_any_element()
    }

    fn paint(&mut self, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let theme = active_theme(window, cx);
        let shades = Shades::new(&theme);
        let now = Instant::now();
        let held = self.held();
        let times = Times {
            end: self.end(),
            beat: self.beat,
            range: self.range(),
            used: self.used,
            note: self.note.clone(),
        };
        // Clips that are moved hang on the mouse, over how it was. All other
        // pulls show what it would be like.
        let lift = self.trial.as_ref().and_then(|t| t.aim.lift.clone());
        let video = match &self.trial {
            Some(t) if lift.is_none() => t.video.clone(),
            None => self.tried.as_ref().unwrap_or(&self.video).clone(),
            _ => self.video.clone(),
        };
        let Some(place) = video.place(self.comp.as_deref()) else { return };
        self.memory.thumbs.begin();
        let own = Lanes::of(place, self.lanes.as_ref().map_or("", |l| &l.clip));
        let lanes = self.lanes.as_ref().and(own.as_ref());
        let scene = Scene { place, rows: &self.rows, span: self.sight.now, lanes };
        let fallen: Vec<Arc<Clip>> = self.falls.iter().map(|f| f.clip.clone()).collect();
        let none = Under::Nothing;
        let hover = if self.hand.is_busy() { &none } else { &self.hover };
        let here = self.areas.iter().filter(|a| a.comp == self.comp);
        let tints = here.flat_map(|a| a.kinds.iter().map(|k| (*k, a.tint(&theme)))).collect();
        let mut board = Board {
            video: &video,
            scene,
            shades,
            films: &self.films,
            comps: &self.comps,
            picked: &self.picked,
            hover: hover.clip(),
            glides: &self.glides,
            blade: self.tool == Tool::Blade,
            keys: self.lanes.is_some(),
            tints,
            now,
            memory: &mut self.memory,
        };
        let gone =
            |g: &Ghost| now.saturating_duration_since(g.pace.since).as_secs_f32() / g.pace.lasts;
        // A ghost lies where its layer still is.
        let track = |g: &Ghost| scene.place.tracks.iter().position(|t| t.id == g.layer);
        let ghosts: Vec<_> = self
            .ghosts
            .iter()
            .filter_map(|g| Some((&*g.clip, track(g)?, gone(g).min(1.0))))
            .collect();
        let copies = self.with.alt && lift.is_some();
        let mut b = Brush::new(at, window, cx);
        let under = [0.0, RULER, b.wide(), (b.high() - RULER).max(0.0)];
        b.within(under, |b| {
            board.grounds(b, &times, &held);
            board.ghosts(b, &ghosts);
            // A copy leaves the first one where it is.
            board.clips(b, lift.as_ref().filter(|_| !copies).map(|l| &*l.ids));
            board.reaches(b);
            board.transitions(b, hover);
            board.falls(b, &fallen, &mut self.falls);
            if let Some(lift) = &lift {
                board.lift(b, lift);
            }
            board.lanes(b);
            board.held(b, &held);
        });
        board.ruler(&mut b, &times, hover);
        board.said(&mut b, &held);
        self.make(window, cx);
    }

    /// Small pictures that are not there yet are made beside the painting.
    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for old in self.memory.thumbs.old() {
            cx.drop_image(old, Some(window));
        }
        while let Some(jobs) = self.memory.thumbs.take() {
            let made = cx.background_spawn(async move { thumbs::make(jobs) });
            cx.spawn(async move |this, cx| {
                let made = made.await;
                let _ = this.update(cx, |this, cx| {
                    this.memory.thumbs.put(made);
                    // Also when none could be made: the next ones wait.
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Where the mouse is, from the corner of what is painted.
    fn local(&self, p: Point<Pixels>) -> [f32; 2] {
        let p = p - self.at.origin;
        [p.x.into(), p.y.into()]
    }
}

impl Render for Line {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        in_room(move |room, window, cx| {
            view.update(cx, |this, cx| this.whole_view(room, window, cx))
        })
        .size_full()
    }
}
