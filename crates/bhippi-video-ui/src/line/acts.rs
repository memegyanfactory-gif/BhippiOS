//! What keys, buttons and menus do on the timeline. Each of them is a
//! command of the video, so it has a line in the history and an agent could
//! have done it as well.

use std::collections::BTreeSet;
use std::sync::Arc;

use bhippi_ui::status::motion;
use bhippi_video::json::number;
use bhippi_video::{Clip, Done, Id, Kind, Track, TrackId, What, Who};
use gpui::{Context, SharedString};

use super::heads::Flag;
use super::hold::{layer, name, names};
use super::{Line, LineEvent};
use crate::cut::deleted;

/// Clips are named one by one up to so many; more of them are `selected`.
const FEW: usize = 40;

impl Line {
    /// Does what a command says, as the one who sits here. What goes wrong is
    /// said. Commands with the same `join` right after each other are one
    /// step back.
    pub fn run(&mut self, text: &str, join: Option<&str>, cx: &mut Context<Self>) -> Option<Done> {
        let hands = self.hands();
        let done = self.cut.update(cx, |cut, cx| cut.run(&Who::you(), &hands, text, join, cx));
        match done {
            Ok(done) => {
                // It is shown at once; that it has changed is heard later.
                let video = self.cut.read(cx).video().clone();
                self.changed(video, &deleted(&done, &self.video), cx);
                Some(done)
            }
            Err(why) => {
                self.say(why.message, cx);
                None
            }
        }
    }

    /// The same for what was seen already while the hand held it: nothing
    /// goes to its place a second time.
    pub fn run_still(&mut self, text: &str, cx: &mut Context<Self>) -> Option<Done> {
        self.still = true;
        let done = self.run(text, None, cx);
        self.still = false;
        done
    }

    pub(super) fn say(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(LineEvent::Say(text.into()));
    }

    /// The clips that are chosen, as commands read them. None: nothing is.
    pub(crate) fn chosen(&self) -> Option<String> {
        let ids: Vec<Id> = self.picked.clips.iter().cloned().collect();
        match ids.len() {
            0 => None,
            1..=FEW => Some(names(&self.hands().selection)),
            _ => Some("selected".into()),
        }
    }

    /// The new clips of a command are chosen.
    pub(super) fn pick_new(&mut self, done: Option<Done>, cx: &mut Context<Self>) {
        let Some(done) = done else { return };
        let new: Vec<Id> = done.said.iter().flat_map(|s| s.clips.iter().cloned()).collect();
        if let Some((track, _)) = new.first().and_then(|id| self.place().find(id)) {
            self.pick(new, false, cx);
            self.show_row(track, cx);
        }
    }

    // ------------------------------------------------------------ cutting

    /// Removes the keyframe, the transition or the clips that are chosen.
    /// `close`: what comes after them moves up.
    pub fn remove(&mut self, close: bool, cx: &mut Context<Self>) {
        if let (Some((what, at)), Some(clip)) = (self.picked.key.take(), self.lead.clone()) {
            let from = self.place().clip(&clip).map_or(0, |c| c.at);
            let text = format!("key_remove {} what={what} at={}f", name(&clip), from + at);
            self.run(&text, None, cx);
            return;
        }
        if let Some(way) = self.picked.transition.take() {
            if let Some(after) = self.before_cut(&way) {
                self.run(&format!("transition_remove after={}", name(&after)), None, cx);
            }
            return;
        }
        match self.chosen() {
            Some(clips) => {
                let close = if close { " close=true" } else { "" };
                let ids = self.picked.clips.iter().cloned().collect();
                if self.run(&format!("clip_remove clip={clips}{close}"), None, cx).is_some() {
                    self.fell = ids;
                }
            }
            None => self.say("Select something first", cx),
        }
    }

    /// The clip before the cut a transition sits on.
    pub(super) fn before_cut(&self, way: &str) -> Option<Id> {
        let mut all = self.place().tracks.iter().flat_map(|t| &t.transitions);
        all.find(|t| &*t.id == way).map(|t| t.between[0].clone())
    }

    /// Cuts the chosen clips in two at the needle, or everything there.
    pub fn split(&mut self, cx: &mut Context<Self>) {
        let at = self.needle;
        let under = |c: &Clip| c.at < at && c.end() > at;
        let place = self.place();
        let open = place.tracks.iter().filter(|t| !t.head.locked).flat_map(|t| &t.clips);
        let there: Vec<Id> = open.filter(|c| under(c)).map(|c| c.id.clone()).collect();
        let some: Vec<Id> =
            there.iter().filter(|id| self.picked.clips.contains(*id)).cloned().collect();
        if there.is_empty() {
            return self.say("Nothing under the playhead to split", cx);
        }
        let which = if some.is_empty() { String::new() } else { format!(" clip={}", names(&some)) };
        self.run_still(&format!("clip_split at={at}f{which}"), cx);
    }

    /// Takes away everything of the clip before the needle, or after it, and
    /// closes up.
    pub fn trim_to_needle(&mut self, start: bool, cx: &mut Context<Self>) {
        let at = self.needle;
        let under = |c: &&Arc<Clip>| c.at < at && c.end() > at;
        let chosen = self.picked.clips.iter().filter_map(|id| self.place().clip(id)).find(under);
        let main = self.place().track(TrackId::PICTURE);
        let main = main.and_then(|t| t.hit(at)).filter(under);
        let Some(c) = chosen.or(main) else {
            return self.say("Move the playhead inside a clip first", cx);
        };
        let id = name(&c.id);
        let (from, by) = if start { (c.at, at - c.at) } else { (at, at - c.end()) };
        let end = if start { "start" } else { "end" };
        if self.run(&format!("clip_trim {id} {end}={by}f ripple=true"), None, cx).is_some() && start
        {
            cx.emit(LineEvent::Seek { at: from, drag: false });
        }
    }

    pub fn copy_after(&mut self, cx: &mut Context<Self>) {
        if let Some(clips) = self.chosen() {
            let done = self.run(&format!("clip_copy clip={clips}"), None, cx);
            self.pick_new(done, cx);
        }
    }

    /// Remembers what is chosen, to put it somewhere else.
    pub fn copy(&mut self) {
        if !self.picked.clips.is_empty() {
            self.copied = self.hands().selection;
        }
    }

    /// Puts what was remembered at the needle.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        let there: Vec<Id> =
            self.copied.iter().filter(|id| place.find(id).is_some()).cloned().collect();
        if there.is_empty() {
            return;
        }
        let text = format!("clip_copy clip={} to={}f", names(&there), self.needle);
        let done = self.run(&text, None, cx);
        self.pick_new(done, cx);
    }

    // ----------------------------------------------------------- choosing

    /// Everything on layers that are not locked.
    pub fn pick_all(&mut self, cx: &mut Context<Self>) {
        let open = self.place().tracks.iter().filter(|t| !t.head.locked);
        let all: Vec<Id> = open.flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
        self.pick(all, false, cx);
    }

    pub(super) fn pick_rows(&mut self, tracks: &[usize], cx: &mut Context<Self>) {
        let place = self.place();
        let all = tracks.iter().filter_map(|t| place.tracks.get(*t)).flat_map(|t| &t.clips);
        let all: Vec<Id> = all.map(|c| c.id.clone()).collect();
        self.pick(all, false, cx);
    }

    // -------------------------------------------------------------- moving

    /// To the next cut, or to the one before.
    pub fn jump(&mut self, on: bool, cx: &mut Context<Self>) {
        let seen = |t: &&Arc<Track>| !t.id.kind.is_sound() && t.id.kind != Kind::Subtitles;
        let mut cuts: BTreeSet<i64> = BTreeSet::from([0, self.last_moment()]);
        let tracks = self.place().tracks.iter().filter(seen);
        cuts.extend(tracks.flat_map(|t| &t.clips).map(|c| c.at));
        let to = if on {
            cuts.range(self.needle + 1..).next()
        } else {
            cuts.range(..self.needle).next_back()
        };
        if let Some(at) = to.copied() {
            cx.emit(LineEvent::Stop);
            cx.emit(LineEvent::Seek { at, drag: false });
            self.sight.show(at as f64, motion(cx));
            cx.notify();
        }
    }

    // ------------------------------------------------------------ comps

    /// Puts what is chosen into a comp.
    pub fn make_comp(&mut self, cx: &mut Context<Self>) {
        match self.chosen() {
            Some(clips) => {
                let done = self.run(&format!("comp_make clip={clips}"), None, cx);
                self.pick_new(done, cx);
            }
            None => self.say("Select the clips for the comp first", cx),
        }
    }

    pub fn tidy(&mut self, cx: &mut Context<Self>) {
        self.run("comp_make tidy=true", None, cx);
    }

    /// Takes the chosen comps apart.
    pub fn unpack(&mut self, cx: &mut Context<Self>) {
        let ids = self.hands().selection;
        let place = self.place();
        let comp = |id: &&Id| place.clip(id).is_some_and(|c| c.comp().is_some());
        let comps: Vec<Id> = ids.iter().filter(comp).cloned().collect();
        if comps.is_empty() {
            return self.say("Select a comp first", cx);
        }
        let done = self.run(&format!("comp_unpack clip={}", names(&comps)), None, cx);
        self.pick_new(done, cx);
    }

    /// Goes into the comp that is chosen, or into the one at the needle.
    pub fn enter(&mut self, cx: &mut Context<Self>) {
        let at = self.needle;
        let place = self.place();
        let chosen = self.lead.iter().chain(&self.picked.clips).filter_map(|id| place.clip(id));
        let there = place.clips().map(|(_, c)| c).filter(|c| c.at <= at && c.end() > at);
        let comp = chosen.chain(there).find_map(|c| Some((c.comp()?.clone(), c.id.clone())));
        match comp {
            Some((comp, by)) => cx.emit(LineEvent::Open { comp, by }),
            None => self.say("There is no comp to open here", cx),
        }
    }

    // ---------------------------------------------------------- the time

    /// A marker at the needle, or the one there goes.
    pub fn mark(&mut self, cx: &mut Context<Self>) {
        let at = self.needle;
        let markers = &self.place().markers;
        let text = match markers.iter().find(|m| m.at == at) {
            Some(m) => format!("marker_remove marker={}", name(&m.id)),
            None => format!("marker_add at={at}f name=\"Marker {}\"", markers.len() + 1),
        };
        self.run(&text, None, cx);
    }

    /// The part that is played or made begins, or ends, at the needle. Again
    /// at the same place: no longer.
    pub fn mark_range(&mut self, start: bool, cx: &mut Context<Self>) {
        let at = self.needle;
        let [from, to] = &mut self.ends;
        let (own, other) = if start { (from, to) } else { (to, from) };
        *own = if *own == Some(at) { None } else { Some(at) };
        let turned = |o: i64| if start { o <= at } else { o >= at };
        if own.is_some() && other.is_some_and(turned) {
            *other = None;
        }
        cx.emit(LineEvent::Range);
        cx.notify();
    }

    /// Rows of keyframes come and go. When nothing is chosen, those of the
    /// picture at the needle are shown.
    pub fn toggle_keys(&mut self, cx: &mut Context<Self>) {
        self.keys = !self.keys;
        if self.keys && self.lead.is_none() {
            let main = self.place().track(TrackId::PICTURE);
            let there = main.and_then(|t| t.hit(self.needle)).map(|c| c.id.clone());
            if let Some(id) = there {
                self.pick(vec![id], false, cx);
            }
        }
        self.look_at_keys();
        if let Some(track) = self.lanes.as_ref().map(|l| l.track) {
            self.show_row(track, cx);
        }
        cx.notify();
    }

    /// A keyframe with the value that is there anyway.
    pub(super) fn new_key(&mut self, lane: usize, moment: f64, cx: &mut Context<Self>) {
        let Some(lanes) = &self.lanes else { return };
        let (Some(c), Some(lane)) = (self.place().clip(&lanes.clip), lanes.all.get(lane)) else {
            return;
        };
        let at = (moment.round() as i64).clamp(c.at, c.end());
        let value = lane.num.at((at - c.at) as f64);
        let (what, from) = (lane.name.clone(), c.at);
        let text = format!("key_set {} at={at}f {what}={}", name(&lanes.clip), number(value));
        if self.run(&text, None, cx).is_some() {
            self.picked.key = Some((what, at - from));
            cx.notify();
        }
    }

    // --------------------------------------------------------- the layers

    /// Commands for this layer, or for all of its kind that are folded.
    fn which(&self, track: usize, folded: bool) -> Option<String> {
        let id = self.place().tracks.get(track)?.id;
        Some(if folded { id.kind.word().into() } else { layer(id) })
    }

    pub(super) fn set_flag(
        &mut self,
        track: usize,
        folded: bool,
        flag: Flag,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(which) = self.which(track, folded) {
            self.run(&format!("track_set track={which} {}={on}", flag.word()), None, cx);
        }
    }

    /// One more layer. Without `beside` it goes where its kind belongs.
    pub fn add_layer(&mut self, kind: Kind, beside: Option<String>, cx: &mut Context<Self>) {
        self.fold(kind, false, cx);
        let no = self.place().top(kind) + 1;
        let mut text = format!("track_add kind={}", kind.word());
        if let Some(beside) = beside {
            text += &format!("\ntrack_move {} {beside}", layer(TrackId { kind, no }));
        }
        if self.run(&text, None, cx).is_some()
            && let Some(track) =
                self.place().tracks.iter().position(|t| t.id == TrackId { kind, no })
        {
            self.lay_rows();
            self.show_row(track, cx);
        }
    }

    pub(super) fn move_layer(&mut self, track: usize, up: bool, cx: &mut Context<Self>) {
        let tracks = &self.place().tracks;
        let other = if up { track.checked_sub(1) } else { Some(track + 1) };
        let (Some(own), Some(other)) = (tracks.get(track), other.and_then(|o| tracks.get(o)))
        else {
            return;
        };
        let side = if up { "above" } else { "below" };
        self.run(&format!("track_move {} {side}={}", layer(own.id), layer(other.id)), None, cx);
    }

    pub(super) fn remove_layer(&mut self, track: usize, cx: &mut Context<Self>) {
        if let Some(which) = self.which(track, false) {
            self.run(&format!("track_remove {which}"), None, cx);
        }
    }

    /// An effect over everything, for some seconds from here on. It does
    /// nothing yet: its settings are shown.
    pub fn add_effect_layer(&mut self, at: Option<i64>, cx: &mut Context<Self>) {
        let end = self.end();
        let start = at.unwrap_or(self.needle).clamp(0, (end - 30).max(0));
        let long = if at.is_some() || end == 0 { 120 } else { (end - start).clamp(30, 120) };
        let text = format!("layer_add light=0 at={start}f length={long}f fade_in=8f fade_out=8f");
        let done = self.run(&text, None, cx);
        if done.is_some() {
            self.pick_new(done, cx);
            cx.emit(LineEvent::Settings);
        }
    }

    pub(super) fn close_gap(&mut self, at: i64, track: usize, cx: &mut Context<Self>) {
        if let Some(which) = self.which(track, false) {
            self.run(&format!("gap_close at={at}f track={which}"), None, cx);
        }
    }

    /// More than two layers of a kind could go into comps.
    pub(super) fn is_heaped(&self) -> bool {
        let tracks = &self.place().tracks;
        let many = |kind: Kind| tracks.iter().filter(|t| t.id.kind == kind).count() > 2;
        Kind::ALL.into_iter().any(|k| k != Kind::Subtitles && many(k))
    }

    /// How often a comp is used, everywhere in the video.
    pub(crate) fn uses(&self, comp: &Id) -> usize {
        let clips = self.video.places().flat_map(|(_, p)| p.clips()).map(|(_, c)| c);
        clips.filter(|c| matches!(&c.what, What::Comp(k) if k == comp)).count()
    }
}
