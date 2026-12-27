//! How the pane plays: the player in its own process, the newest picture it
//! painted, and where it is right now.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::talk::{Ask, Say, Trouble};
use bhippi_film::ticks;
use bhippi_ui::status::motion;
use bhippi_video::{Id, Rate, Video};
use gpui::{Context, RenderImage, Task, Window};

use super::Desk;
use crate::loud;
use crate::stage::{MOST, Stage};

/// The room for the picture has to rest so long before a new one is asked
/// for: while a panel is pulled the old picture is stretched.
const RESTS: Duration = Duration::from_millis(90);
/// After so long without being painted a video that plays is stopped.
const HIDDEN: Duration = Duration::from_millis(500);
/// And after so long its player is given back.
const ASLEEP: Duration = Duration::from_secs(30);
const FASTEST: f64 = 8.0;
/// Level bars fall by so much a second.
const FALLS: f32 = 1.7;
/// From this width of one picture on, in points, the needle glides from one
/// to the next.
const GLIDES: f64 = 1.2;

pub(super) struct Player {
    stage: Option<Stage>,
    hears: Option<Task<()>>,
    asleep: Option<Task<()>>,
    /// The room for the picture, in pixels, and the one that is there now.
    room: [u32; 2],
    wanted: [u32; 2],
    resting: Option<Task<()>>,

    pub painted: Option<Arc<RenderImage>>,
    /// Parts of it can be seen through.
    pub clear: bool,
    /// It was made from the films themselves, not from their copies.
    pub sharp: bool,
    /// Pictures that are not painted any more; let go of when it draws next.
    pub old: Vec<Arc<RenderImage>>,
    /// When it was painted last.
    pub seen: Rc<Cell<Instant>>,

    pub plays: bool,
    speed: f64,
    pub round: bool,
    /// Where it was when it last said so, in pictures, and when that was.
    mark: (f64, Instant),
    /// The needle is pulled.
    pub drags: bool,
    /// The last thing it was told is where to stand: where it stood before
    /// that does not matter any more.
    placed: bool,
    /// The moment that is looked at while something is tried out.
    pub peek: Option<i64>,
    /// How loud it is, left and right, and when that was looked at last.
    loud: ([f32; 2], Instant),
    pub trouble: Option<Trouble>,
    /// Pictures that came too late since it plays.
    pub late: u32,
}

impl Default for Player {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            stage: None,
            hears: None,
            asleep: None,
            room: [0; 2],
            wanted: [0; 2],
            resting: None,
            painted: None,
            clear: false,
            sharp: false,
            old: Vec::new(),
            seen: Rc::new(Cell::new(now)),
            plays: false,
            speed: 1.0,
            round: false,
            mark: (0.0, now),
            drags: false,
            placed: false,
            peek: None,
            loud: ([0.0; 2], now),
            trouble: None,
            late: 0,
        }
    }
}

impl Player {
    pub fn ask(&self, ask: Ask) {
        if let Some(stage) = &self.stage {
            stage.ask(ask);
        }
    }

    pub fn change(&self, video: Arc<Video>) {
        if let Some(stage) = &self.stage {
            stage.change(video);
        }
    }

    /// Where it is now, in pictures.
    fn now(&self, rate: Rate) -> f64 {
        let (at, since) = self.mark;
        if !self.plays {
            return at;
        }
        let gone = since.elapsed().as_secs_f64().min(0.25);
        at + gone * rate.per_second() * self.speed
    }

    /// It says where it is. Small differences are made up for bit by bit, so
    /// that the needle never twitches.
    fn hear_at(&mut self, at: f64, rate: Rate) {
        let guess = self.now(rate);
        let off = at - guess;
        let at = if self.plays && off.abs() < 3.0 { guess + off * 0.15 } else { at };
        self.mark = (at, Instant::now());
    }

    /// The bars that show what is heard have not come to rest.
    pub fn sounds(&self) -> bool {
        self.loud.0.iter().any(|l| *l > 0.0)
    }

    /// Something went wrong with it: with the next picture a new one begins.
    pub fn start_over(&mut self) {
        (self.stage, self.hears, self.asleep, self.resting) = (None, None, None, None);
        (self.trouble, self.plays) = (None, false);
    }

    /// How loud it is now, from 0 to 1, left and right.
    pub fn levels(&mut self) -> [f32; 2] {
        let (loud, since) = &mut self.loud;
        let gone = since.elapsed().as_secs_f32();
        *since = Instant::now();
        *loud = loud.map(|l| (l - gone * FALLS).max(0.0));
        *loud
    }
}

/// Loudness as the ear hears it, from -48 dB on.
fn bar(loud: f32) -> f32 {
    if loud <= 0.0 { 0.0 } else { (1.0 + 20.0 * loud.log10() / 48.0).clamp(0.0, 1.0) }
}

impl Desk {
    pub(super) fn rate(&self, cx: &gpui::App) -> Rate {
        self.cut.read(cx).video().rate
    }

    /// The needle is here, in whole pictures.
    pub fn at(&self, cx: &gpui::App) -> i64 {
        self.line.read(cx).needle()
    }

    /// Its room on the screen, in points: told each time it is drawn.
    pub(super) fn placed(&mut self, room: [f32; 2], window: &mut Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let part = |n: f32, most: u32| ((n * scale).round().max(0.0) as u32).min(most);
        let room = [part(room[0], MOST[0]), part(room[1], MOST[1])];
        if room.contains(&0) || !self.cut.read(cx).is_open() {
            return;
        }
        let p = &mut self.player;
        p.wanted = room;
        if p.stage.is_none() && p.trouble.is_none() {
            p.room = room;
            self.begin(window, cx);
        } else if room != p.room && p.resting.is_none() {
            p.resting = Some(cx.spawn(async move |this, cx| {
                let mut last = room;
                loop {
                    cx.background_executor().timer(RESTS).await;
                    let over = this.update(cx, |this, _| {
                        let p = &mut this.player;
                        if p.wanted != last {
                            last = p.wanted;
                            return false;
                        }
                        (p.room, p.resting) = (last, None);
                        p.ask(Ask::Room { size: last });
                        true
                    });
                    if over.unwrap_or(true) {
                        return;
                    }
                }
            }));
        }
    }

    /// Takes a player and shows the video as it is.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (stage, rings) = Stage::take();
        let cut = self.cut.read(cx);
        stage.ask(Ask::Room { size: self.player.room });
        stage.ask(Ask::Speed { speed: self.player.speed });
        let (base, copies) = (cut.base().to_path_buf(), cut.copies().to_path_buf());
        let comp = self.line.read(cx).comp().cloned();
        let at = ticks::begin(self.at(cx), self.rate(cx));
        stage.video(cut.video().clone(), (&base, Some(&copies)), comp.as_deref(), at);
        self.player.stage = Some(stage);
        self.say_loud();
        self.say_round(cx);
        self.player.seen.set(Instant::now());
        self.player.hears = Some(cx.spawn_in(window, async move |this, cx| {
            while rings.recv().await.is_ok() {
                if this.update_in(cx, |this, window, cx| this.hear(window, cx)).is_err() {
                    return;
                }
            }
        }));
        self.player.asleep = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(ASLEEP / 3).await;
                let over = this.update(cx, |this, _| this.sleep());
                if over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// Nobody has looked at it for a while: somebody else may need the
    /// player. Its last picture stays. True: it sleeps.
    fn sleep(&mut self) -> bool {
        let p = &mut self.player;
        let idle = p.seen.get().elapsed() > ASLEEP;
        if idle {
            (p.stage, p.hears, p.resting, p.plays) = (None, None, None, false);
        }
        idle
    }

    /// Something is new at the player's.
    fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(news) = self.player.stage.as_ref().map(Stage::news) else { return };
        let rate = self.rate(cx);
        let pictures = |at: i64| ticks::seconds(at) * rate.per_second();
        let was = self.at(cx);
        let mut told = false;
        for say in news.words {
            let p = &mut self.player;
            match say {
                Say::Playing { on, at } => {
                    p.plays = on;
                    if !p.drags && p.peek.is_none() && (on || !p.placed) {
                        p.mark = (pictures(at), Instant::now());
                    }
                    if !on && p.speed != 1.0 {
                        p.speed = 1.0;
                        p.ask(Ask::Speed { speed: 1.0 });
                    }
                    told = true;
                }
                Say::Heard { at, loud } => {
                    if p.plays && !p.drags {
                        p.hear_at(pictures(at), rate);
                    }
                    p.levels();
                    let now = loud.map(bar);
                    p.loud.0 = [0, 1].map(|i| p.loud.0[i].max(now[i]));
                    self.at_the_end(cx);
                }
                Say::Failed { error } => {
                    (p.plays, p.trouble) = (false, Some(error));
                    told = true;
                }
                Say::Kept { parts } => self.line.update(cx, |line, _| line.is_ready(parts)),
                Say::Saved { to } => self.saved(Ok(to), cx),
                Say::Unsaved { error } => self.saved(Err(error.message), cx),
                Say::Opened { .. }
                | Say::Ready
                | Say::Shown(_)
                | Say::Reads { .. }
                | Say::Behind => {}
            }
        }
        if let Some(new) = news.picture {
            self.painted(new);
            told = true;
        }
        self.follow(cx);
        self.is_it_hidden(window, cx);
        if told || self.at(cx) != was {
            cx.notify();
        }
    }

    /// The needle goes where the player is. True: it glides, and has to be
    /// painted again with every picture of the screen.
    pub(super) fn follow(&mut self, cx: &mut Context<Self>) -> bool {
        let (at, plays) = (self.player.now(self.rate(cx)), self.player.plays);
        self.line.update(cx, |line, cx| {
            line.go(at.clamp(0.0, line.last_moment() as f64 + 0.99), plays, cx);
        });
        let at = self.at(cx);
        self.library.update(cx, |l, cx| l.moved(at, plays, cx));
        self.settings.update(cx, |s, cx| s.moved(at, plays, cx));
        self.text.update(cx, |t, cx| t.moved(at, cx));
        plays && motion(cx) && self.line.read(cx).each() > GLIDES
    }

    /// Only a part is played, once: it ends where the part does.
    fn at_the_end(&mut self, cx: &mut Context<Self>) {
        let Some([_, to]) = self.line.read(cx).range().filter(|_| !self.player.round) else {
            return;
        };
        let p = &self.player;
        let now = p.now(self.rate(cx));
        // Only when it comes over the end: beyond it everything is played.
        if p.plays && p.speed > 0.0 && now >= to as f64 && now < to as f64 + 12.0 {
            self.play(false, cx);
            self.go_to(to - 1, false, cx);
        }
    }

    /// Its pane was closed or covered while the window is in use: then it
    /// stops.
    fn is_it_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let away = self.player.seen.get().elapsed() > HIDDEN;
        if self.player.plays && away && window.is_window_active() {
            self.play(false, cx);
        }
    }

    // --------------------------------------------------- what can be done

    pub fn plays(&self) -> bool {
        self.player.plays
    }

    pub fn play(&mut self, on: bool, cx: &mut Context<Self>) {
        let p = &mut self.player;
        if p.trouble.is_some() || p.plays == on {
            return;
        }
        if on {
            self.leaves_picture(None, cx);
        }
        let p = &mut self.player;
        let rate = self.cut.read(cx).video().rate;
        let line = self.line.read(cx);
        let at = p.now(rate);
        if on {
            let end = line.end();
            if end == 0 {
                return;
            }
            // From the end it begins anew, and a part of it from its start.
            let part = line.range();
            let over = at >= (end - 1) as f64 - 0.5;
            let from = match part {
                Some([from, to]) if at >= to as f64 - 1.5 && at < to as f64 + 0.5 => Some(from),
                _ if over && p.speed > 0.0 => Some(part.map_or(0, |[from, _]| from)),
                _ => None,
            };
            if let Some(from) = from {
                p.mark.0 = from as f64;
                p.ask(Ask::Seek { at: ticks::begin(from, rate), drag: false });
            }
        } else {
            p.mark.0 = at.floor();
        }
        // Seen at once; the player says the same a moment later.
        (p.plays, p.placed, p.mark.1) = (on, false, Instant::now());
        p.seen.set(Instant::now());
        p.ask(Ask::Play { on });
        self.follow(cx);
        self.stir(cx);
        cx.notify();
    }

    /// To this picture. `drag`: more of these are coming.
    pub fn go_to(&mut self, at: i64, drag: bool, cx: &mut Context<Self>) {
        let at = at.clamp(0, self.line.read(cx).last_moment());
        self.leaves_picture(Some(at), cx);
        self.cut_off = None;
        let rate = self.rate(cx);
        let p = &mut self.player;
        (p.drags, p.placed, p.mark) = (drag, true, (at as f64, Instant::now()));
        p.ask(Ask::Seek { at: ticks::begin(at, rate), drag });
        self.follow(cx);
        self.stir(cx);
        cx.notify();
    }

    /// Shows another place of the video: a comp, or the main timeline.
    pub(super) fn look_into(&mut self, comp: Option<Id>, at: i64, cx: &mut Context<Self>) {
        self.cut_off = None;
        let rate = self.rate(cx);
        let p = &mut self.player;
        (p.drags, p.placed, p.mark) = (false, true, (at as f64, Instant::now()));
        let comp = comp.map(|c| c.to_string());
        p.ask(Ask::Comp { comp, at: ticks::begin(at, rate) });
        self.say_round(cx);
        self.follow(cx);
    }

    /// So many pictures on, or back. `held`: the key is still down.
    pub(super) fn step(&mut self, by: i64, held: bool, cx: &mut Context<Self>) {
        self.play(false, cx);
        self.go_to(self.at(cx) + by, held, cx);
        self.player.drags = false;
        self.line.update(cx, |line, cx| line.reveal(cx));
    }

    /// Forwards or backwards, each time twice as fast.
    pub(super) fn shuttle(&mut self, way: f64, cx: &mut Context<Self>) {
        let p = &mut self.player;
        let along = p.plays && p.speed * way > 0.0;
        let speed = if along { (p.speed.abs() * 2.0).min(FASTEST) } else { 1.0 };
        let at = p.now(self.cut.read(cx).video().rate);
        (p.speed, p.mark) = (speed * way, (at, Instant::now()));
        p.ask(Ask::Speed { speed: speed * way });
        self.play(true, cx);
        cx.notify();
    }

    pub(super) fn speed(&self) -> f64 {
        self.player.speed
    }

    pub(super) fn go_round(&mut self, cx: &mut Context<Self>) {
        self.player.round = !self.player.round;
        self.say_round(cx);
        cx.notify();
    }

    /// Which part is played over and over.
    pub(super) fn say_round(&self, cx: &gpui::App) {
        let (line, rate) = (self.line.read(cx), self.rate(cx));
        let part = line.range().unwrap_or([0, line.end()]);
        let part = part.map(|at| ticks::begin(at, rate));
        let part = Some(part).filter(|p| self.player.round && p[0] < p[1]);
        self.player.ask(Ask::Round { part });
    }

    pub(super) fn say_loud(&self) {
        self.player.ask(Ask::Volume { volume: loud::volume() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_differences_are_made_up_for_softly() {
        let rate = Rate::USUAL;
        let mut p = Player { plays: true, ..Player::default() };
        p.mark = (100.0, Instant::now());
        p.hear_at(101.0, rate);
        assert!((100.1..100.6).contains(&p.mark.0), "{}", p.mark.0);
        // A leap is a leap.
        p.hear_at(400.0, rate);
        assert_eq!(p.mark.0, 400.0);
        p.plays = false;
        p.hear_at(401.0, rate);
        assert_eq!((p.mark.0, p.now(rate)), (401.0, 401.0));
    }

    #[test]
    fn bars_show_what_is_heard() {
        assert_eq!((bar(0.0), bar(1.0), bar(2.0)), (0.0, 1.0, 1.0));
        assert!((bar(0.5) - 0.875).abs() < 0.01);
        assert_eq!(bar(0.001), 0.0);
    }
}
