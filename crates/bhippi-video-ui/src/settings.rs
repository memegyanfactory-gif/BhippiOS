//! What can be changed of what is chosen (`docs/video-plan.md` §14.4): at the
//! right of the picture, as sliders, numbers and words. While something is
//! pulled the picture shows it already; it is one step once the hand lets go.
//!
//! - [`rows`]: the numbers, how they are written, and their commands;
//! - [`fields`]: words and names that are typed;
//! - [`draw`]: how it looks.

mod draw;
mod fields;
pub(crate) mod rows;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_video::{Clip, Done, Id, Place, Track, TrackId, Video};
use gpui::{
    App, Context, Entity, EventEmitter, Focusable as _, MouseDownEvent, ScrollHandle, SharedString,
    Subscription, Task, Window, prelude::*, px,
};

use crate::cut::{Cut, CutEvent};
use crate::line::hold::name;
use crate::line::{Line, LineEvent};
use crate::parts::Slide;
use crate::tiles::{Base, Tiles};
use fields::Field;
use rows::{Numbers, Row, Sort, What, sort};

/// So long the playhead rests before the tiles take up what is there.
const RESTS: Duration = Duration::from_millis(400);
/// A name that is pulled: so far for all of its slider, in points, and so far
/// before it begins.
const PULLS: f32 = 260.;
const BEGINS: f32 = 3.;

pub enum SettingsEvent {
    /// It was opened or closed.
    Open,
    /// The picture shows this while the hand holds something, at this moment
    /// if one is given. None: how the video is.
    Try(Option<(Arc<Video>, Option<i64>)>),
    /// The playhead goes there, so that one sees what is chosen.
    Look(i64),
    /// The shelf with the effects is asked for.
    Effects,
    /// Into this comp, by this clip.
    Comp {
        comp: Id,
        by: Id,
    },
    Shape([u32; 2]),
    /// It plays from here on, so that one sees how something moves.
    Play(i64),
    /// The file of this source is not there, or of no use: help with it.
    Find(Id),
    Say(SharedString),
    /// The keys go back to the pane.
    Keys,
}

/// What is shown.
#[derive(Debug, Clone, PartialEq)]
enum About {
    Video,
    Comp(Id),
    /// A transition, and the clips it lies between.
    Way {
        id: Id,
        between: [Id; 2],
    },
    /// The clip whose values are shown, and how many others are chosen.
    Clip {
        id: Id,
        more: usize,
    },
}

/// What the hand changes now: seen already, but not done yet.
struct Trial {
    text: String,
    video: Arc<Video>,
    /// The timeline shows it too.
    on_line: bool,
}

/// The name of a number that is pulled to change it.
struct Pull {
    row: Row,
    /// Where the mouse was, and where on its slider the value was.
    from: [f32; 2],
    moved: bool,
}

/// A number that is typed.
struct Typed {
    row: Row,
    input: Entity<TextInput>,
    _watch: [Subscription; 2],
}

pub struct Settings {
    cut: Entity<Cut>,
    line: Entity<Line>,
    tiles: Entity<Tiles>,
    open: bool,
    /// The parts of which only the name is shown.
    folded: HashSet<&'static str>,
    scroll: ScrollHandle,
    /// Of what kind it was that was shown last.
    kind: Option<u8>,
    slides: HashMap<What, Slide>,
    trial: Option<Trial>,
    /// The hand changes something in the picture: the numbers go along.
    seen: Option<Arc<Video>>,
    pull: Option<Pull>,
    typed: Option<Typed>,
    fields: Vec<Field>,
    /// The first field takes the keys when it is drawn next.
    wants_words: bool,
    at: i64,
    plays: bool,
    settles: Option<Task<()>>,
    _watch: [Subscription; 3],
}

impl EventEmitter<SettingsEvent> for Settings {}

impl Settings {
    pub fn new(cut: Entity<Cut>, line: Entity<Line>, cx: &mut Context<Self>) -> Self {
        let tiles = cx.new(|cx| Tiles::new(cut.clone(), cx));
        let watch = [
            cx.subscribe(&cut, |this, _, e: &CutEvent, cx| this.cut_says(e, cx)),
            cx.subscribe(&line, |this, _, e: &LineEvent, cx| {
                if matches!(e, LineEvent::Picked) {
                    this.picked(cx);
                }
            }),
            cx.observe(&tiles, |_, _, cx| cx.notify()),
        ];
        Self {
            cut,
            line,
            tiles,
            open: false,
            folded: HashSet::from(["Speed"]),
            scroll: ScrollHandle::new(),
            kind: None,
            slides: HashMap::new(),
            trial: None,
            seen: None,
            pull: None,
            typed: None,
            fields: Vec::new(),
            wants_words: false,
            at: 0,
            plays: false,
            settles: None,
            _watch: watch,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.open == on {
            return;
        }
        self.let_go(cx);
        self.open = on;
        if on {
            self.at = self.line.read(cx).needle();
            self.take_base(cx);
        }
        cx.emit(SettingsEvent::Open);
        cx.notify();
    }

    /// Opens it for what is chosen. Words can be written at once.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        self.open(true, cx);
        self.wants_words = true;
        let video = self.cut.read(cx).video().clone();
        if let Some(at) = self.to_see(&video, cx) {
            cx.emit(SettingsEvent::Look(at));
        }
        cx.notify();
    }

    /// Escape. False: there was nothing to close or to take back.
    pub fn give_up(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let typed = self.typed.take().is_some();
        let pulled = self.pull.take().is_some();
        let held = self.slides.values().any(Slide::is_held);
        if held {
            // The hand is still on the old one, which nobody listens to now.
            self.slides.clear();
        }
        let words = self.give_up_words(window, cx);
        let back = self.take_back(cx);
        if typed || pulled || held || words {
            cx.notify();
        }
        typed || pulled || held || words || back
    }

    /// Whatever was typed or is held is put into the video, or let go of.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.written(cx);
        (self.typed, self.pull) = (None, None);
        self.take_back(cx);
    }

    /// For trials: whether everything in it is drawn.
    pub fn is_whole(&self, cx: &App) -> bool {
        let [all, done] = self.tiles.read(cx).count();
        self.open && all == done && self.settles.is_none()
    }

    // ------------------------------------------------- what others tell it

    /// Where the playhead is now.
    pub fn moved(&mut self, at: i64, plays: bool, cx: &mut Context<Self>) {
        if !self.open || (self.at, self.plays) == (at, plays) {
            return;
        }
        (self.at, self.plays) = (at, plays);
        // Only what moves shows another value now.
        if self.lead(cx).is_some_and(|c| c.moves()) {
            cx.notify();
        }
        if !plays {
            self.settle(cx);
        }
    }

    /// Something else is chosen, or another comp is open.
    fn picked(&mut self, cx: &mut Context<Self>) {
        self.let_go(cx);
        self.fields.clear();
        // From one film to the next it stays where one was; anything else
        // begins at the top.
        let kind = Some(self.kind(cx));
        if self.kind != kind {
            self.kind = kind;
            self.scroll.set_offset(Default::default());
        }
        if self.open {
            self.take_base(cx);
        }
        cx.notify();
    }

    fn kind(&self, cx: &App) -> u8 {
        match self.about(cx) {
            About::Video => 0,
            About::Comp(_) => 1,
            About::Way { .. } => 2,
            About::Clip { id, .. } => clip(self.line.read(cx).place(), &id)
                .map_or(3, |(track, c)| 4 + sort(track.id.kind, c) as u8),
        }
    }

    fn cut_says(&mut self, e: &CutEvent, cx: &mut Context<Self>) {
        match e {
            CutEvent::Changed { .. } | CutEvent::Open => {
                // Somebody else changed something while the hand holds this.
                if let Some(trial) = self.trial.take() {
                    self.try_it(trial.text, trial.on_line, cx);
                }
                if self.open {
                    self.settle(cx);
                    cx.notify();
                }
            }
            CutEvent::Footage(_) if self.open => {
                // While films are copied this comes again and again.
                if self.settles.is_none() {
                    self.settle(cx);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The playhead went somewhere else, or something was changed: once it
    /// rests, the tiles take up what is there.
    fn settle(&mut self, cx: &mut Context<Self>) {
        self.settles = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            let _ = this.update(cx, |this, cx| {
                this.settles = None;
                if !this.plays && this.open {
                    this.take_base(cx);
                }
            });
        }));
    }

    /// The tiles show what is chosen.
    fn take_base(&mut self, cx: &mut Context<Self>) {
        let line = self.line.read(cx);
        let place = line.place();
        let base = match self.about(cx) {
            About::Way { between, .. } => match between.map(|id| place.clip(&id).cloned()) {
                [Some(a), Some(b)] => Base::between(line, [&a, &b], cx),
                _ => Base::default(),
            },
            About::Clip { id, .. } => match clip(place, &id) {
                Some((track, c)) if sort(track.id.kind, c) == Sort::Picture => {
                    Base::of(line, c, cx)
                }
                _ => Base::here(line, cx),
            },
            About::Video | About::Comp(_) => Base::default(),
        };
        self.tiles.update(cx, |t, cx| t.stand_on(base, cx));
    }

    // ------------------------------------------------------ what is chosen

    fn about(&self, cx: &App) -> About {
        let line = self.line.read(cx);
        let place = line.place();
        if let Some(id) = &line.picked().transition {
            let mut ways = place.tracks.iter().flat_map(|t| &t.transitions);
            if let Some(way) = ways.find(|w| w.id == *id) {
                return About::Way { id: id.clone(), between: way.between.clone() };
            }
        }
        let clips = &line.picked().clips;
        let first = || place.clips().map(|(_, c)| &c.id).find(|id| clips.contains(*id));
        if let Some(id) = line.lead().filter(|l| clips.contains(*l)).or_else(first) {
            return About::Clip { id: id.clone(), more: clips.len() - 1 };
        }
        line.comp().map_or(About::Video, |c| About::Comp(c.clone()))
    }

    /// The clip whose values are shown, as it is.
    fn lead(&self, cx: &App) -> Option<Arc<Clip>> {
        let About::Clip { id, .. } = self.about(cx) else { return None };
        self.line.read(cx).place().clip(&id).cloned()
    }

    /// From where one sees what is chosen, in this video. None: it is seen
    /// from where the playhead is, or there is nothing to see.
    fn to_see(&self, video: &Video, cx: &App) -> Option<i64> {
        let line = self.line.read(cx);
        let needle = line.needle();
        let place = video.place(line.comp().map(|c| &**c))?;
        let (from, to, best) = match self.about(cx) {
            About::Clip { id, .. } => {
                let (track, c) = clip(place, &id)?;
                if track.id.kind.is_sound() {
                    return None;
                }
                // It was there before the hand made it shorter: then its end.
                // Otherwise most things have come in after a second.
                let was = line.place().clip(&id);
                let was = was.is_some_and(|c| (c.at..c.end()).contains(&needle));
                let second = c.at + (c.length / 2).min(video.rate.frames(1.0));
                (c.at, c.end(), if was { c.end() - 1 } else { second })
            }
            About::Way { id, between } => {
                let cut = place.clip(&between[1])?.at;
                let mut ways = place.tracks.iter().flat_map(|t| &t.transitions);
                let half = ways.find(|w| w.id == id).map_or(1, |w| w.length / 2);
                (cut - half, cut + half, cut)
            }
            About::Video | About::Comp(_) => return None,
        };
        (!(from..to).contains(&needle)).then_some(best)
    }

    /// The video as it would be if the hand let go now.
    fn video(&self, cx: &App) -> Arc<Video> {
        let tried = self.trial.as_ref().map(|t| &t.video).or(self.seen.as_ref());
        tried.unwrap_or_else(|| self.cut.read(cx).video()).clone()
    }

    /// Something is pulled in the picture, and looks like this now.
    pub fn see(&mut self, video: Option<Arc<Video>>, cx: &mut Context<Self>) {
        self.seen = video;
        if self.open {
            cx.notify();
        }
    }

    /// The numbers of a clip where the playhead is, or as near as it gets.
    fn numbers<'a>(&self, clip: &'a Clip, video: &Video, cx: &App) -> Numbers<'a> {
        let own = self.lead(cx).map_or(clip.at, |c| c.at);
        let at = (self.line.read(cx).needle() - own).clamp(0, (clip.length - 1).max(0));
        Numbers { clip, at, rate: video.rate }
    }

    /// The clips a change is meant for, as commands read them, and where the
    /// playhead is for those that have keyframes.
    fn meant(&self, cx: &App) -> Option<(String, i64)> {
        match self.about(cx) {
            About::Way { between: [before, _], .. } => Some((name(&before), 0)),
            About::Clip { .. } => {
                let c = self.lead(cx)?;
                let needle = self.line.read(cx).needle();
                let at = needle.clamp(c.at, (c.end() - 1).max(c.at));
                Some((self.line.read(cx).chosen()?, at))
            }
            About::Video | About::Comp(_) => None,
        }
    }

    // ------------------------------------------------------- changing it

    /// Shows what a command would do, without doing it.
    fn try_it(&mut self, text: String, on_line: bool, cx: &mut Context<Self>) {
        let hands = self.line.read(cx).hands();
        let Ok(done) = self.cut.read(cx).try_out(&hands, &text) else { return };
        let video = done.video;
        if on_line {
            self.line.update(cx, |l, cx| l.try_out(Some(video.clone()), cx));
        }
        let moment = self.to_see(&video, cx);
        cx.emit(SettingsEvent::Try(Some((video.clone(), moment))));
        self.trial = Some(Trial { text, video, on_line });
        cx.notify();
    }

    /// It is as it was. False: nothing was tried out.
    fn take_back(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(trial) = self.trial.take() else { return false };
        if trial.on_line {
            self.line.update(cx, |l, cx| l.try_out(None, cx));
        }
        cx.emit(SettingsEvent::Try(None));
        cx.notify();
        true
    }

    /// Does what a command says. What was tried out before is there already,
    /// so nothing moves a second time.
    fn run(&mut self, text: &str, cx: &mut Context<Self>) -> Option<Done> {
        let done = self.line.update(cx, |l, cx| {
            l.try_out(None, cx);
            l.run_still(text, cx)
        });
        // Only now: the picture would show the old one for a moment.
        if self.trial.take().is_some() {
            cx.emit(SettingsEvent::Try(None));
        }
        cx.notify();
        done
    }

    /// A number gets this value. `done`: the hand has let go.
    fn set(&mut self, row: &Row, v: f64, done: bool, cx: &mut Context<Self>) {
        let Some((clips, at)) = self.meant(cx) else { return };
        let text = row.command(&clips, v, at);
        if done {
            self.run(&text, cx);
        } else if self.trial.as_ref().is_none_or(|t| t.text != text) {
            self.try_it(text, row.is_on_the_line(), cx);
        }
    }

    /// The diamond: a keyframe comes or goes where the playhead is.
    fn key(&mut self, row: &Row, cx: &mut Context<Self>) {
        let Some((clips, at)) = self.meant(cx) else { return };
        let Some(text) = row.key_command(&clips, at) else { return };
        if self.run(&text, cx).is_some() && row.keys != Some(rows::Keys::Here) {
            self.line.update(cx, |l, cx| {
                if !l.shows_keys() {
                    l.toggle_keys(cx);
                }
            });
        }
    }

    // --------------------------------------------- the name of a number

    fn press(&mut self, row: Row, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.let_go(cx);
        if e.click_count == 2 {
            self.set(&row, row.usual, true, cx);
        } else {
            let from = [e.position.x.into(), row.part(row.now)];
            self.pull = Some(Pull { row, from, moved: false });
            cx.notify();
        }
    }

    fn pulled(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(pull) = &mut self.pull else { return };
        let far = x - pull.from[0];
        pull.moved |= far.abs() > BEGINS;
        if pull.moved {
            let (row, part) = (pull.row.clone(), pull.from[1] + far / PULLS);
            self.set(&row, row.at(part), false, cx);
        }
    }

    fn pulled_enough(&mut self, cx: &mut Context<Self>) {
        self.pull = None;
        if let Some(trial) = &self.trial {
            let text = trial.text.clone();
            self.run(&text, cx);
        }
        cx.emit(SettingsEvent::Keys);
        cx.notify();
    }

    // ------------------------------------------------- a number is typed

    fn type_number(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        self.let_go(cx);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_max_lines(1, cx);
            input.set_letters(12., 16.);
            input.set_text(row.how.write(row.now), cx);
            input.pick_all(cx);
            input
        });
        let handle = input.focus_handle(cx);
        let done = cx.subscribe(&input, |this, _, e: &TextInputEvent, cx| {
            if let TextInputEvent::Submit(_) = e {
                this.typed_enough(true, cx);
            }
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| this.typed_enough(false, cx));
        window.focus(&handle);
        self.typed = Some(Typed { row, input, _watch: [done, left] });
        cx.notify();
    }

    /// Enter, or the field was left: then what cannot be read is forgotten.
    fn typed_enough(&mut self, enter: bool, cx: &mut Context<Self>) {
        let Some(typed) = &self.typed else { return };
        let row = typed.row.clone();
        let value = row.how.read(typed.input.read(cx).text()).map(|v| row.round(v));
        if value.is_none() && enter {
            return typed.input.clone().update(cx, |i, cx| i.pick_all(cx));
        }
        self.typed = None;
        // Written with fewer digits than it has: that alone changes nothing.
        let same = |v: f64| row.how.write(v) == row.how.write(row.now);
        match value {
            Some(v) if !same(v) => self.set(&row, v, true, cx),
            _ => _ = self.take_back(cx),
        }
        if enter {
            cx.emit(SettingsEvent::Keys);
        }
        cx.notify();
    }

    /// Up and down in the field: a little more or less.
    fn nudge(&mut self, by: f32, cx: &mut Context<Self>) {
        let Some(typed) = &self.typed else { return };
        let (row, input) = (typed.row.clone(), typed.input.clone());
        let Some(now) = row.how.read(input.read(cx).text()) else { return };
        let v = row.next(now, by);
        input.update(cx, |i, cx| {
            i.set_text(row.how.write(v), cx);
            i.pick_all(cx);
        });
        self.set(&row, v, false, cx);
    }
}

/// A clip with the layer it lies on.
fn clip<'a>(place: &'a Place, id: &str) -> Option<(&'a Track, &'a Arc<Clip>)> {
    let (t, i) = place.find(id)?;
    let track = place.tracks.get(t)?;
    Some((track, track.clips.get(i)?))
}

/// How long a transition may be here: most of the shorter one of its clips.
fn room_for(place: &Place, between: &[Id; 2]) -> i64 {
    let long = |id: &Id| place.clip(id).map_or(0, |c| c.length);
    (long(&between[0]).min(long(&between[1])) * 8 / 10).max(2)
}

/// The words of a voice: its own, or those of the subtitle it belongs to.
fn words_of(place: &Place, voice: &Clip) -> Option<String> {
    if let Some(text) = voice.text() {
        return Some(text.into());
    }
    let link = voice.link.as_ref()?;
    let lines = place.clips().filter(|(t, _)| t.kind == bhippi_video::Kind::Subtitles);
    let mut same = lines.filter(|(_, c)| c.link.as_ref() == Some(link));
    same.find_map(|(_, c)| c.text()).map(String::from)
}

/// Whether what is on this layer goes down under a voice.
fn is_ducked(place: &Place, id: TrackId) -> bool {
    place.track(id).is_some_and(|t| t.head.duck.is_some())
}

#[cfg(test)]
mod tests {
    use bhippi_video::{Facts, NoWorld, Rate, World, run};

    use super::*;

    struct Films;

    impl World for Films {
        fn file(&self, path: &str) -> Result<(String, Facts), String> {
            Ok((path.into(), Facts { seconds: Some(60.0), picture: Some([64, 36]), sound: false }))
        }
    }

    fn video(commands: &str) -> Arc<Video> {
        let empty = Arc::new(Video::new("t", [1920, 1080], Rate::USUAL));
        run(&empty, &Films, commands).unwrap_or_else(|e| panic!("{}", e.message)).video
    }

    #[test]
    fn a_transition_is_at_most_as_long_as_its_clips_allow() {
        let v = video(
            "clip_add source=a.mp4 length=3s id=a\nclip_add source=b.mp4 length=1s id=b\n\
             transition_add dissolve at=3s",
        );
        let between = [Id::from("a"), Id::from("b")];
        assert_eq!(room_for(&v.main, &between), 24);
        // Longer than that it does not get by its command either.
        let run = |frames: i64| {
            let text = format!("transition_set after=a length={frames}f");
            let video = run(&v, &NoWorld, &text).unwrap().video;
            video.main.tracks.iter().flat_map(|t| &t.transitions).map(|t| t.length).next()
        };
        assert_eq!([run(24), run(300)], [Some(24); 2]);
        assert_eq!(room_for(&v.main, &["a".into(), "nobody".into()]), 2);
    }

    #[test]
    fn a_layer_that_goes_down_under_a_voice_says_so() {
        let v = video("track_add music");
        let music = TrackId::first(bhippi_video::Kind::Music);
        assert!(!is_ducked(&v.main, music));
        let v = run(&v, &NoWorld, "sound_duck track=\"music 1\" by=-9").unwrap().video;
        assert!(is_ducked(&v.main, music));
        let v = run(&v, &NoWorld, "sound_duck track=\"music 1\" by=0").unwrap().video;
        assert!(!is_ducked(&v.main, music));
    }
}
