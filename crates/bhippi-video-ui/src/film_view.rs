//! One film, to be looked at closely (`docs/video-plan.md` §14.7): the
//! picture as large as there is room, a bar to play it, all of it as a strip
//! of small pictures with its sound, and what is known about the file.
//!
//! Space plays, J K L go back, stop and go on (again: faster), the arrows
//! step by a picture (with Shift by ten), Home and End jump, R goes round, M
//! is quiet, F fills the screen.
//!
//! Nothing here waits for a file: the player and the copies are other
//! processes, and what they say arrives as news.

mod draw;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use bhippi_film::reader::{Facts, Kind};
use bhippi_film::talk::{Ask, Say, Trouble};
use bhippi_film::ticks::{self, SECOND};
use bhippi_film::work::{self, Job, State};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    Pixels, RenderImage, SharedString, Task, Window, prelude::*,
};

use crate::copies::{self, Need};
use crate::stage::{MOST, Stage, locked};
use crate::strip::{self, BAR, Reel};
use crate::words;

/// Longer films get their copy only when they are used in a video.
const LONG: f64 = 20.0 * 60.0;
/// After so long without being painted, a film that plays is stopped.
const HIDDEN: Duration = Duration::from_millis(500);
/// So long a change of the width has to rest before the strip is made anew.
const RESTS: Duration = Duration::from_millis(120);
/// So long it says that a picture was saved.
const SAYS: Duration = Duration::from_secs(6);
/// So long the bar stays in full screen when the mouse lies still.
const STILL: Duration = Duration::from_millis(2_200);
/// A window needs so long to become as large as the screen: sooner it is not
/// asked again.
const TURNS: Duration = Duration::from_millis(300);
/// It looks this often whether the file is still the one it was. One that
/// stays the same from one look to the next is written to its end.
const LOOKS: Duration = Duration::from_millis(1_200);
/// A file that cannot be read is said to be damaged only when nobody wrote
/// it for so long: before, it may just not be finished.
const FRESH: Duration = Duration::from_secs(8);
const FASTEST: f64 = 8.0;

/// How loud it is, and whether it is quiet for now: the same for every film.
static LOUD: Mutex<(f32, bool)> = Mutex::new((1.0, false));

/// What is told to whoever shows the film.
#[derive(Debug, Clone, PartialEq)]
pub enum FilmEvent {
    /// It has the whole screen now, or gave it back.
    Full(bool),
    /// A question about the film at this moment. `place` is how people read
    /// the time.
    Ask { path: PathBuf, at: i64, place: String },
    /// This picture of it was saved.
    Saved(PathBuf),
    /// Films are louder or quieter from now on ([`loudness`]).
    Loud,
}

/// A list or a card that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    Speeds,
    Facts,
}

/// What became of a picture that was to be saved.
enum Saved {
    Under(PathBuf),
    Not(String),
}

/// The strip below the picture, made for one width.
#[derive(Default)]
struct Row {
    image: Option<Arc<RenderImage>>,
    bars: Vec<f32>,
    /// The size it is to have, in pixels, and how many bars.
    wanted: ([u32; 2], usize),
    /// Counts the wishes: an older one that comes late is left out.
    turn: u64,
}

/// How a file can be told from the one that was there before: its weight,
/// and when it was written.
type Stamp = Option<(u64, SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    let about = std::fs::metadata(path).ok()?;
    Some((about.len(), about.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
}

/// Written so lately that somebody may still be at it.
fn is_fresh(stamp: Stamp) -> bool {
    stamp.is_some_and(|(_, written)| written.elapsed().map_or(true, |since| since < FRESH))
}

/// Where the mouse is on the strip, and the picture of that moment.
struct Hover {
    x: Pixels,
    at: i64,
    image: Option<Arc<RenderImage>>,
    busy: bool,
}

pub struct FilmView {
    path: PathBuf,
    copies: PathBuf,
    name: SharedString,
    /// The file that is open, once it was looked at, and whether somebody
    /// writes it anew.
    begun: bool,
    stamp: Stamp,
    changing: bool,
    facts: Option<Facts>,
    trouble: Option<Trouble>,
    focus: FocusHandle,
    /// It takes the keys when it is drawn next.
    keys: bool,

    stage: Option<Stage>,
    hears: Option<Task<()>>,
    /// The room for the picture, in pixels.
    room: [u32; 2],
    painted: Option<Arc<RenderImage>>,
    /// It came from the player, not from the look.
    shown: bool,
    /// Parts of the picture can be seen through.
    clear: bool,
    /// Pictures that are not painted any more; let go of when it draws next.
    old: Vec<Arc<RenderImage>>,
    /// When it was painted last.
    seen: Rc<Cell<Instant>>,

    /// Where it stands, and where the mouse holds it.
    at: i64,
    drag: Option<i64>,
    playing: bool,
    /// How fast it goes now, and how fast when it is started anew.
    speed: f64,
    pace: f64,
    round: bool,
    /// Pictures that came too late since it plays.
    late: u32,

    reel: Reel,
    row: Row,
    need: Option<Need>,
    /// Hears how far its copies are.
    follows: Option<Task<()>>,
    /// How much of its copy is made.
    copying: Option<f32>,
    /// The sound is there, long before the pictures.
    sound: bool,

    hover: Option<Hover>,
    open: Option<Open>,
    saved: Option<Saved>,
    saving: Option<Task<()>>,
    /// The mouse is at the loudness, or moves it.
    loud: bool,
    loud_drag: bool,
    full: bool,
    /// The window that was made as large as the screen for it, and when that
    /// was last changed.
    fills: Option<AnyWindowHandle>,
    turned: Option<Instant>,
    /// In full screen: when the mouse moved last, and whether it rests.
    stirred: Instant,
    rests: bool,
    stirring: Option<Task<()>>,

    strip_at: Rc<Cell<Bounds<Pixels>>>,
    loud_at: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<FilmEvent> for FilmView {}

impl Focusable for FilmView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FilmView {
    /// `copies` is where copies of this project's films are kept.
    pub fn new(path: PathBuf, copies: PathBuf, cx: &mut Context<Self>) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut this = Self {
            path,
            copies,
            name: name.into(),
            begun: false,
            stamp: None,
            changing: false,
            facts: None,
            trouble: None,
            focus: cx.focus_handle(),
            keys: false,
            stage: None,
            hears: None,
            room: [0, 0],
            painted: None,
            shown: false,
            clear: false,
            old: Vec::new(),
            seen: Rc::new(Cell::new(Instant::now())),
            at: 0,
            drag: None,
            playing: false,
            speed: 1.0,
            pace: 1.0,
            round: false,
            late: 0,
            reel: Reel::default(),
            row: Row::default(),
            need: None,
            follows: None,
            copying: None,
            sound: false,
            hover: None,
            open: None,
            saved: None,
            saving: None,
            loud: false,
            loud_drag: false,
            full: false,
            fills: None,
            turned: None,
            stirred: Instant::now(),
            rests: false,
            stirring: None,
            strip_at: Rc::default(),
            loud_at: Rc::default(),
        };
        this.watch_copies(cx);
        this.watch_file(cx);
        cx.on_release(Self::let_go_of_all).detach();
        this
    }

    /// It is closed.
    fn let_go_of_all(&mut self, cx: &mut App) {
        if let Some(window) = self.fills.take() {
            // This window may be what is being worked on right now.
            cx.defer(move |cx| {
                window.update(cx, |_, window, _| window.toggle_fullscreen()).ok();
            });
        }
        self.let_pictures_go(cx);
    }

    /// The graphics card holds every picture that was painted until it is
    /// told.
    fn let_pictures_go(&mut self, cx: &mut App) {
        let shown = [self.painted.take(), self.row.image.take()];
        let near = self.hover.take().and_then(|h| h.image);
        for image in self.old.drain(..).chain(shown.into_iter().flatten()).chain(near) {
            cx.drop_image(image, None);
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The keys are for this film from now on.
    pub fn take_keys(&mut self, cx: &mut Context<Self>) {
        self.keys = true;
        cx.notify();
    }

    pub fn is_full(&self) -> bool {
        self.full
    }

    /// For test runs: whether this much of it is there already.
    pub fn there(&self, what: &str) -> Option<bool> {
        Some(match what {
            "picture" => self.shown,
            "strip" => self.row.image.is_some() || !self.row.bars.is_empty(),
            "copy" => self.reel.all.is_some(),
            "trouble" => self.trouble.is_some(),
            "changing" => self.changing,
            _ => return None,
        })
    }

    /// How things are, for test runs.
    pub fn state(&self) -> String {
        let n = |t: Option<f32>| t.unwrap_or(-1.0);
        format!(
            "{{\"end\":{:.4},\"at\":{:.4},\"playing\":{},\"speed\":{},\"picture\":{},\"room\":[{},{}],\"row\":{},\"bars\":{},\"copying\":{:.2},\"late\":{},\"trouble\":{:?}}}",
            self.facts.as_ref().map_or(0.0, |f| ticks::seconds(f.end)),
            ticks::seconds(self.at),
            self.playing,
            self.speed,
            self.painted.is_some(),
            self.room[0],
            self.room[1],
            self.row.image.is_some(),
            self.row.bars.len(),
            n(self.copying),
            self.late,
            self.trouble.as_ref().map_or("", |t| &t.code),
        )
    }

    // -------------------------------------------------------------- file

    /// An agent may make the film once more while it is looked at: as soon
    /// as the new one is written, it takes the place of the old one.
    fn watch_file(&self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        cx.spawn(async move |this, cx| {
            let mut last = None;
            loop {
                cx.background_executor().timer(LOOKS).await;
                let path = path.clone();
                let now = cx.background_spawn(async move { stamp(&path) }).await;
                let rests = last.replace(now) == Some(now);
                let told = this.update(cx, |this, cx| {
                    let other = this.begun && now.is_some() && now != this.stamp;
                    if other && rests {
                        return this.anew(cx);
                    }
                    let changing = other || (is_fresh(now) && this.trouble.is_some());
                    if this.changing != changing {
                        this.changing = changing;
                        cx.notify();
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The film is another one now: it is opened again, at the same place.
    /// Its last picture stays until the first new one comes.
    fn anew(&mut self, cx: &mut Context<Self>) {
        self.begun = false;
        (self.trouble, self.hears, self.stage) = (None, None, None);
        (self.need, self.copying, self.sound) = (None, None, false);
        (self.facts, self.reel) = (None, Reel::default());
        (self.playing, self.shown, self.drag) = (false, false, None);
        self.old.extend(self.row.image.take());
        self.row.bars.clear();
        self.watch_copies(cx);
        cx.notify();
    }

    // ------------------------------------------------------------ copies

    fn job(&self, kind: work::Kind) -> Job {
        Job { kind, path: self.path.clone(), copies: self.copies.clone() }
    }

    /// First a look at it, then a copy of all of it: from then on every
    /// picture is there at once.
    fn watch_copies(&mut self, cx: &mut Context<Self>) {
        let (look, all) = (self.job(work::Kind::Look), self.job(work::Kind::Copy));
        let told = copies::watch();
        let first = look.clone();
        let first = cx.background_spawn(async move {
            let now = stamp(&first.path);
            (now, copies::want(&first))
        });
        self.follows = Some(cx.spawn(async move |this, cx| {
            let (now, state) = first.await;
            let begun = this.update(cx, |this, cx| {
                (this.begun, this.stamp) = (true, now);
                this.further(work::Kind::Look, state, cx);
            });
            if begun.is_err() {
                return;
            }
            while let Ok((job, state)) = told.recv().await {
                if job != look && job != all {
                    continue;
                }
                if this.update(cx, |this, cx| this.further(job.kind, state, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    fn further(&mut self, kind: work::Kind, state: State, cx: &mut Context<Self>) {
        match (kind, state) {
            (work::Kind::Look, State::Done(facts)) => {
                self.facts.get_or_insert_with(|| facts.clone());
                self.load(cx);
                self.copy(&facts, cx);
            }
            // The player says why, if it cannot read it either.
            (work::Kind::Look, _) => {}
            (work::Kind::Copy, State::Waiting) => self.copying = Some(0.0),
            (work::Kind::Copy, State::Working { part, sound }) => {
                self.copying = Some(part);
                if sound && !self.sound {
                    self.sound = true;
                    self.load(cx);
                    self.ask(Ask::Copied);
                }
            }
            (work::Kind::Copy, State::Done(_)) => {
                self.copying = None;
                self.load(cx);
                self.ask(Ask::Copied);
            }
            // It is seen without one too, only not as smoothly.
            (work::Kind::Copy, State::Failed(_)) => self.copying = None,
        }
        cx.notify();
    }

    fn copy(&mut self, facts: &Facts, cx: &mut Context<Self>) {
        if self.need.is_some() || facts.kind != Kind::Film || ticks::seconds(facts.end) > LONG {
            return;
        }
        let job = self.job(work::Kind::Copy);
        let made =
            cx.background_spawn(async move { copies::room(&job.copies).then(|| Need::new(job)) });
        cx.spawn(async move |this, cx| {
            let Some((need, state)) = made.await else { return };
            this.update(cx, |this, cx| {
                this.need = Some(need);
                this.further(work::Kind::Copy, state, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Takes what there is of its copies by now.
    fn load(&mut self, cx: &mut Context<Self>) {
        let (path, copies) = (self.path.clone(), self.copies.clone());
        let loaded = cx.background_spawn(async move {
            work::entry(&copies, &path).map(|entry| Reel::open(&entry))
        });
        cx.spawn(async move |this, cx| {
            let Some(reel) = loaded.await else { return };
            this.update(cx, |this, cx| {
                this.sound |= reel.waves.is_some();
                this.reel = reel;
                this.first_picture(cx);
                this.make_row(Duration::ZERO, cx);
            })
            .ok();
        })
        .detach();
    }

    /// One from its look, until the player has the right one.
    fn first_picture(&mut self, cx: &mut Context<Self>) {
        if self.painted.is_some() || self.room[0] == 0 {
            return;
        }
        let (reel, at, room) = (self.reel.clone(), self.at, self.room);
        let made = cx.background_spawn(async move { reel.near(at, room) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            this.update(cx, |this, cx| {
                if this.painted.is_none() {
                    this.painted = made;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------- strip

    /// The strip has this size now, in points.
    fn strip_is(&mut self, at: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        let size = [f32::from(at.size.width), draw::PICTURES].map(|n| (n * scale).round() as u32);
        let wanted = (size, (f32::from(at.size.width) / BAR) as usize);
        if self.row.wanted == wanted || size[0] == 0 {
            return;
        }
        self.row.wanted = wanted;
        let wait = if self.row.image.is_none() { Duration::ZERO } else { RESTS };
        self.make_row(wait, cx);
    }

    fn make_row(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.row.turn += 1;
        let (turn, (size, count)) = (self.row.turn, self.row.wanted);
        let (look, waves) = (self.reel.look.clone(), self.reel.waves.clone());
        if size[0] == 0 || (look.is_none() && waves.is_none()) {
            return;
        }
        let end = self.end();
        cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
                if !this.update(cx, |this, _| this.row.turn == turn).unwrap_or(false) {
                    return;
                }
            }
            let made = cx.background_spawn(async move {
                let image = look.and_then(|look| strip::row(&look, size));
                (image, waves.map(|w| strip::bars(&w, end, count)).unwrap_or_default())
            });
            let (image, bars) = made.await;
            this.update(cx, |this, cx| {
                if this.row.turn == turn {
                    this.old.extend(std::mem::replace(&mut this.row.image, image));
                    this.row.bars = bars;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The moment under this place of the strip.
    fn moment(&self, x: Pixels) -> i64 {
        let b = self.strip_at.get();
        let wide = f32::from(b.size.width).max(1.0);
        let part = (f32::from(x - b.left()) / wide).clamp(0.0, 1.0);
        (f64::from(part) * self.end() as f64) as i64
    }

    fn hold(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let at = self.moment(x);
        self.drag = Some(at);
        self.at = at;
        self.ask(Ask::Seek { at, drag: true });
        self.point_at(x, cx);
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.drag.take() {
            self.ask(Ask::Seek { at, drag: false });
            cx.notify();
        }
    }

    /// The mouse is here on the strip: the picture of that moment is shown
    /// above it.
    fn point_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let at = self.moment(x);
        match &mut self.hover {
            Some(h) => (h.x, h.at) = (x, at),
            None => self.hover = Some(Hover { x, at, image: None, busy: false }),
        }
        self.near(cx);
        cx.notify();
    }

    fn near(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.hover.as_mut().filter(|h| !h.busy) else { return };
        h.busy = true;
        let (at, reel) = (h.at, self.reel.clone());
        let made = cx.background_spawn(async move { reel.near(at, draw::NEAR_ROOM) });
        cx.spawn(async move |this, cx| {
            let image = made.await;
            this.update(cx, |this, cx| {
                let Some(h) = &mut this.hover else {
                    return this.old.extend(image);
                };
                h.busy = false;
                let moved = h.at != at;
                if let Some(image) = image {
                    this.old.extend(h.image.replace(image));
                }
                if moved {
                    this.near(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn point_away(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_none()
            && let Some(h) = self.hover.take()
        {
            self.old.extend(h.image);
            cx.notify();
        }
    }

    // ------------------------------------------------------------ player

    fn ask(&self, ask: Ask) {
        if let Some(stage) = &self.stage {
            stage.ask(ask);
        }
    }

    fn end(&self) -> i64 {
        self.facts.as_ref().map_or(SECOND, |f| f.end.max(1))
    }

    /// Its place on the screen, in points: told each time it is drawn.
    fn placed(&mut self, b: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let gap = if self.full { 0.0 } else { draw::GROUND * 2.0 };
        let part = |n: Pixels| ((f32::from(n) - gap) * scale).max(0.0) as u32;
        let room = [part(b.size.width).min(MOST[0]), part(b.size.height).min(MOST[1])];
        if room.contains(&0) {
            return;
        }
        if room != self.room {
            self.room = room;
            self.ask(Ask::Room { size: room });
        }
        if self.stage.is_none() && self.trouble.is_none() {
            self.begin(window, cx);
            self.first_picture(cx);
        }
    }

    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (stage, rings) = Stage::take();
        stage.ask(Ask::Room { size: self.room });
        stage.ask(Ask::Speed { speed: self.speed });
        stage.open(&self.path, Some(self.copies.clone()), self.at);
        self.stage = Some(stage);
        self.say_loud();
        self.say_round();
        self.hears = Some(cx.spawn_in(window, async move |this, cx| {
            while rings.recv().await.is_ok() {
                if this.update_in(cx, |this, window, cx| this.hear(window, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    /// Something is new at the player's.
    fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(news) = self.stage.as_ref().map(Stage::news) else { return };
        for say in news.words {
            match say {
                Say::Opened { facts, .. } => {
                    self.changing = false;
                    let first = self.facts.replace(facts.clone()).is_none();
                    self.say_round();
                    if first {
                        self.make_row(Duration::ZERO, cx);
                    }
                }
                Say::Playing { on, at } => {
                    self.playing = on;
                    if self.drag.is_none() {
                        self.at = at;
                    }
                    if !on && self.speed != self.pace {
                        self.set_speed(self.pace);
                    }
                }
                Say::Heard { at, .. } => {
                    if self.drag.is_none() {
                        self.at = at;
                    }
                    self.is_it_hidden(window, cx);
                }
                Say::Failed { error } => {
                    self.playing = false;
                    self.trouble = Some(error);
                    // Half of a film cannot be opened. That is no trouble.
                    self.changing = is_fresh(self.stamp);
                }
                Say::Saved { to } => self.tell_saved(Saved::Under(to), cx),
                Say::Unsaved { error } => self.tell_saved(Saved::Not(error.message), cx),
                Say::Ready | Say::Shown(_) | Say::Kept { .. } | Say::Reads { .. } | Say::Behind => {
                }
            }
        }
        if let Some(p) = news.picture {
            if self.drag.is_none() {
                self.at = p.shown.at;
            }
            (self.late, self.clear, self.shown) = (p.shown.late, p.shown.clear, true);
            self.old.extend(self.painted.replace(p.image));
            self.is_it_hidden(window, cx);
        }
        cx.notify();
    }

    /// Its pane was closed or covered while the window is in use: then it
    /// stops.
    fn is_it_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.playing && self.seen.get().elapsed() > HIDDEN && window.is_window_active() {
            self.play(false, cx);
        }
    }

    /// Once more from the beginning, with another player.
    fn try_again(&mut self, cx: &mut Context<Self>) {
        self.anew(cx);
    }

    pub fn play(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.trouble.is_some() {
            return;
        }
        // Seen at once; the player says the same a moment later.
        self.playing = on;
        self.seen.set(Instant::now());
        self.ask(Ask::Play { on });
        self.stir(cx);
        cx.notify();
    }

    fn step(&mut self, by: i32, cx: &mut Context<Self>) {
        self.ask(Ask::Step { by });
        self.stir(cx);
    }

    /// To this moment, in ticks.
    pub fn go_to(&mut self, at: i64, cx: &mut Context<Self>) {
        self.at = at.clamp(0, self.end());
        self.ask(Ask::Seek { at: self.at, drag: false });
        cx.notify();
    }

    fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        self.ask(Ask::Speed { speed });
    }

    /// The speed from now on.
    fn set_pace(&mut self, pace: f64, cx: &mut Context<Self>) {
        (self.pace, self.open) = (pace, None);
        self.set_speed(pace);
        cx.notify();
    }

    /// Forwards or backwards, each time twice as fast.
    fn shuttle(&mut self, way: f64, cx: &mut Context<Self>) {
        let along = self.playing && self.speed * way > 0.0;
        let speed = if along { (self.speed.abs() * 2.0).clamp(1.0, FASTEST) } else { 1.0 };
        self.set_speed(speed * way);
        if !self.playing {
            self.play(true, cx);
        }
        cx.notify();
    }

    fn go_round(&mut self, cx: &mut Context<Self>) {
        self.round = !self.round;
        self.say_round();
        cx.notify();
    }

    fn say_round(&self) {
        let part = self.facts.as_ref().filter(|_| self.round).map(|f| [0, f.end]);
        self.ask(Ask::Round { part });
    }

    fn say_loud(&self) {
        let (loud, quiet) = *locked(&LOUD);
        // The ear hears a half where a third is.
        let volume = if quiet { 0.0 } else { loud.powf(1.7) };
        self.ask(Ask::Volume { volume });
    }

    fn set_loud(&mut self, loud: f32, cx: &mut Context<Self>) {
        let loud = loud.clamp(0.0, 1.0);
        *locked(&LOUD) = (loud, loud == 0.0);
        self.say_loud();
        if !self.loud_drag {
            cx.emit(FilmEvent::Loud);
        }
        cx.notify();
    }

    fn hush(&mut self, cx: &mut Context<Self>) {
        let mut l = locked(&LOUD);
        l.1 = !l.1;
        // From nothing it comes back to something.
        l.0 = if l.0 == 0.0 { 0.5 } else { l.0 };
        drop(l);
        self.say_loud();
        cx.emit(FilmEvent::Loud);
        cx.notify();
    }

    // ----------------------------------------------------------- actions

    /// The picture that is seen, beside the film.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(facts) = &self.facts else { return };
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let name = format!("{}.png", words::picture_name(&stem, self.at, facts));
        self.ask(Ask::Save { to: self.path.with_file_name(name) });
        cx.notify();
    }

    fn tell_saved(&mut self, saved: Saved, cx: &mut Context<Self>) {
        if let Saved::Under(path) = &saved {
            cx.emit(FilmEvent::Saved(path.clone()));
        }
        self.saved = Some(saved);
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAYS).await;
            this.update(cx, |this, cx| {
                this.saved = None;
                cx.notify();
            })
            .ok();
        }));
    }

    fn ask_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The question is typed somewhere else.
        window.blur();
        let place = self.facts.as_ref().map_or(String::new(), |f| words::place(self.at, f));
        cx.emit(FilmEvent::Ask { path: self.path.clone(), at: self.at, place });
    }

    fn toggle(&mut self, what: Open, cx: &mut Context<Self>) {
        self.open = if self.open == Some(what) { None } else { Some(what) };
        cx.notify();
    }

    /// Over the whole screen, or back.
    pub fn fill(&mut self, full: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.full == full || self.turned.is_some_and(|t| t.elapsed() < TURNS) {
            return;
        }
        (self.full, self.open, self.rests) = (full, None, false);
        self.turned = Some(Instant::now());
        // A window that has the whole screen anyway keeps it.
        if full && !window.is_fullscreen() {
            window.toggle_fullscreen();
            self.fills = Some(window.window_handle());
        } else if !full && self.fills.take().is_some() {
            window.toggle_fullscreen();
        }
        cx.emit(FilmEvent::Full(full));
        self.stir(cx);
        cx.notify();
    }

    /// The mouse moved: what lies over the picture comes back, and goes
    /// again when it rests.
    fn stir(&mut self, cx: &mut Context<Self>) {
        self.stirred = Instant::now();
        if std::mem::take(&mut self.rests) {
            cx.notify();
        }
        if !self.full || self.stirring.is_some() {
            return;
        }
        self.stirring = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STILL / 4).await;
                let over = this.update(cx, |this, cx| {
                    if this.full && this.stirred.elapsed() < STILL {
                        return false;
                    }
                    let busy = this.drag.is_some() || this.loud || this.open.is_some();
                    this.rests = this.full && this.playing && !busy;
                    if this.rests || !this.full {
                        this.stirring = None;
                        cx.notify();
                    }
                    this.rests || !this.full
                });
                if over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        let ten = if k.modifiers.shift { 10 } else { 1 };
        match k.key.as_str() {
            // Held down it would flutter.
            "space" if e.is_held => {}
            "space" => self.play(!self.playing, cx),
            "left" => self.step(-ten, cx),
            "right" => self.step(ten, cx),
            "home" => self.go_to(0, cx),
            "end" => self.go_to(self.end(), cx),
            "up" => self.set_loud(locked_loud().0 + 0.05, cx),
            "down" => self.set_loud(locked_loud().0 - 0.05, cx),
            "j" if !e.is_held => self.shuttle(-1.0, cx),
            "l" if !e.is_held => self.shuttle(1.0, cx),
            "k" => self.play(false, cx),
            "r" if !e.is_held => self.go_round(cx),
            "m" if !e.is_held => self.hush(cx),
            "f" if !e.is_held => self.fill(!self.full, window, cx),
            "escape" if self.open.is_some() => {
                self.open = None;
                cx.notify();
            }
            "escape" if self.full => self.fill(false, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn locked_loud() -> (f32, bool) {
    *locked(&LOUD)
}

/// How loud films are, and whether they are quiet for now: to be kept from
/// one start of the app to the next.
pub fn loudness() -> (f32, bool) {
    locked_loud()
}

pub fn set_loudness(loud: f32, quiet: bool) {
    *locked(&LOUD) = (loud.clamp(0.0, 1.0), quiet);
}
