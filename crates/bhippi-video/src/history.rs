//! Every step of a video: who did what and when, and the way back. Several
//! people and agents work on one video; each of them takes back their own
//! last step, and what the others did stays.
//!
//! Steps form a tree. Going back and changing something else begins another
//! version, and the old one stays. Only a history that grew past 48 MB lets
//! its oldest steps go ([`crate::store`]). A step that is not the newest is
//! taken back by merging: what it changed is undone in the video as it is
//! now ([`crate::merge`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use bhippi_geom::CommandError;

use crate::args::error;
use crate::commands::{self, Done, World};
use crate::doc::{Id, Video};
use crate::file;
use crate::merge::{self, Shift, Time};
use crate::patch::{self, Patch};
use crate::time::Rate;

/// A step's number, never given twice in one video.
pub type StepId = u32;

/// Steps with the same name this close together are one (a slider that is dragged).
const JOIN_MS: i64 = 1500;
/// So many steps keep their whole video in memory; older ones are made again when asked for.
const KEEP: usize = 400;

/// Who changes the video.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Who {
    /// `you`, `chat-12/venus`, `text`.
    pub key: Arc<str>,
    pub name: Arc<str>,
}

impl Who {
    pub fn new(key: &str, name: &str) -> Self {
        Self { key: key.into(), name: name.into() }
    }
    /// The person at this PC.
    pub fn you() -> Self {
        Self::new("you", "You")
    }
    /// Somebody who changed the file itself.
    pub fn text() -> Self {
        Self::new("text", "The file")
    }
}

#[derive(Debug, Clone)]
pub struct Step {
    pub id: StepId,
    /// The step before it; the first one has none.
    pub after: Option<StepId>,
    pub who: Who,
    /// Milliseconds since 1970.
    pub time: i64,
    /// "Moved: lake".
    pub label: String,
    /// The commands as they were given.
    pub commands: String,
    /// The clips it changed.
    pub clips: Vec<Id>,
    /// The steps it takes back.
    pub undoes: Vec<StepId>,
    /// Made by undo or redo themselves, so the next undo goes past it.
    pub(crate) quiet: bool,
    /// The time it put in or took out, counted in pictures of `rate`.
    pub(crate) shifts: Vec<Shift>,
    pub(crate) rate: Rate,
    pub(crate) join: Option<String>,
    pub(crate) video: Option<Arc<Video>>,
    /// The way from the text of the step before it to its own.
    pub(crate) patch: Option<Arc<Patch>>,
    /// The patch begins with an empty text: this step needs none before it.
    pub(crate) whole: bool,
    /// Of its text; only counts together with the patch.
    pub(crate) hash: u64,
    /// Is it on disk as it is now?
    pub(crate) kept: bool,
}

/// What undo or redo did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The steps that were taken back or done again, by their labels.
    pub label: String,
    pub steps: Vec<StepId>,
    /// The clips that are different now.
    pub clips: Vec<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    /// This step was the newest and was left.
    Step(StepId),
    /// This step took something back.
    Back(StepId),
}

/// What a new step is made of.
struct New {
    who: Who,
    video: Arc<Video>,
    label: String,
    commands: String,
    clips: Vec<Id>,
    undoes: Vec<StepId>,
    quiet: bool,
    shifts: Vec<Shift>,
    join: Option<String>,
}

#[derive(Debug, Clone)]
pub struct History {
    pub(crate) steps: BTreeMap<StepId, Step>,
    head: StepId,
    /// The video at `head`; it never gives an ID twice, whatever was taken back.
    now: Arc<Video>,
    next: u64,
    again: HashMap<Arc<str>, Vec<Again>>,
    /// May the next step join the newest one?
    open: bool,
}

type Res<T> = Result<T, CommandError>;

/// A short number for a text (FNV-1a), to tell whether it is still the same.
pub(crate) fn hash(text: &str) -> u64 {
    text.bytes()
        .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

fn gone(id: StepId) -> CommandError {
    error("not_found", "step", format!("There is no step {id} in this video."), "")
}

impl History {
    /// The history of a video that has none yet.
    pub fn new(video: Video, time: i64) -> Self {
        let video = Arc::new(video);
        let first = Step {
            id: 0,
            after: None,
            who: Who::new("start", "Start"),
            time,
            label: "Start".into(),
            commands: String::new(),
            clips: Vec::new(),
            undoes: Vec::new(),
            quiet: false,
            shifts: Vec::new(),
            rate: video.rate,
            join: None,
            video: Some(Arc::clone(&video)),
            patch: None,
            whole: true,
            hash: 0,
            kept: false,
        };
        Self::of(BTreeMap::from([(0, first)]), 0, video)
    }

    pub(crate) fn of(steps: BTreeMap<StepId, Step>, head: StepId, now: Arc<Video>) -> Self {
        let next = now.next;
        Self { steps, head, now, next, again: HashMap::new(), open: false }
    }

    /// The video as it is now.
    pub fn video(&self) -> &Arc<Video> {
        &self.now
    }
    pub fn head(&self) -> StepId {
        self.head
    }
    pub fn step(&self, id: StepId) -> Option<&Step> {
        self.steps.get(&id)
    }
    /// All of them, the oldest first, branches too.
    pub fn steps(&self) -> impl DoubleEndedIterator<Item = &Step> {
        self.steps.values()
    }
    /// From the newest step of this version back to the start.
    pub fn path(&self) -> impl Iterator<Item = &Step> {
        std::iter::successors(self.step(self.head), |s| self.step(s.after?))
    }
    /// The last step of every version.
    pub fn versions(&self) -> Vec<StepId> {
        let before: HashSet<StepId> = self.steps.values().filter_map(|s| s.after).collect();
        self.steps.keys().filter(|id| !before.contains(id) || **id == self.head).copied().collect()
    }

    /// The video as it was after a step.
    pub fn at(&mut self, id: StepId) -> Option<Arc<Video>> {
        if let Some(v) = &self.steps.get(&id)?.video {
            return Some(Arc::clone(v));
        }
        // Back to a step whose text is known, and from there on again.
        let (mut way, mut here) = (vec![id], id);
        let (mut last, mut lines) = loop {
            let s = self.steps.get(&here)?;
            if s.whole {
                break (None, patch::lines(""));
            }
            here = s.after?;
            let before = self.steps.get(&here)?;
            if let Some(v) = &before.video {
                let text = file::write(v);
                // Another version of Bhippi may have written it differently.
                if before.patch.is_none() || before.hash == hash(&text) {
                    break (Some(Arc::clone(v)), patch::lines(&text));
                }
            }
            way.push(here);
        };
        for (left, id) in way.iter().enumerate().rev() {
            let s = self.steps.get_mut(id)?;
            s.patch.as_ref()?.change(&mut lines)?;
            // The ones right before are often asked for next.
            if left < 4 && s.video.is_none() {
                let text = patch::text(&lines);
                if hash(&text) != s.hash {
                    return None;
                }
                let mut v = file::read(&text).ok()?.video;
                if let Some(last) = &last {
                    merge::share(&mut v, last);
                }
                s.video = Some(Arc::new(v));
            }
            if s.video.is_some() {
                last.clone_from(&s.video);
            }
        }
        last
    }

    /// The text of the video after a step, just as it was written then.
    pub(crate) fn text(&self, id: StepId) -> Option<String> {
        // Back to one whose text is known, and from there on again.
        let (mut way, mut here) = (Vec::new(), id);
        let mut lines = loop {
            let s = self.steps.get(&here)?;
            if let Some(v) = &s.video {
                let text = file::write(v);
                if s.patch.is_none() || s.hash == hash(&text) {
                    break patch::lines(&text);
                }
            }
            way.push(here);
            if s.whole {
                break patch::lines("");
            }
            here = s.after?;
        };
        for id in way.iter().rev() {
            self.steps.get(id)?.patch.as_ref()?.change(&mut lines)?;
        }
        Some(patch::text(&lines))
    }

    /// Lets go of everything before a step of this version, and of the
    /// versions that began there. That step becomes the first one.
    pub(crate) fn begin_at(&mut self, id: StepId) -> bool {
        if id == self.head || !self.path().any(|s| s.id == id) || self.at(id).is_none() {
            return false;
        }
        let mut stay = HashSet::from([id]);
        for s in self.steps.values() {
            if s.after.is_some_and(|a| stay.contains(&a)) {
                stay.insert(s.id);
            }
        }
        self.steps.retain(|k, _| stay.contains(k));
        if let Some(s) = self.steps.get_mut(&id) {
            (s.after, s.patch, s.whole, s.kept) = (None, None, true, false);
        }
        true
    }

    fn show(&mut self, id: StepId) -> Res<()> {
        let mut v = self.at(id).ok_or_else(|| gone(id))?;
        self.next = self.next.max(v.next);
        if v.next < self.next {
            Arc::make_mut(&mut v).next = self.next;
        }
        self.now = v;
        self.head = id;
        self.open = false;
        Ok(())
    }

    fn push(&mut self, new: New, time: i64) -> StepId {
        self.next = self.next.max(new.video.next);
        self.now = Arc::clone(&new.video);
        if let Some(s) = self.steps.get_mut(&self.head)
            && self.open
            && new.join.is_some()
            && s.join == new.join
            && s.who == new.who
            && (0..=JOIN_MS).contains(&(time - s.time))
        {
            s.time = time;
            s.label = new.label;
            s.commands = new.commands;
            s.shifts = merge::counted_in(&s.shifts, s.rate, new.video.rate);
            s.shifts.extend(new.shifts);
            s.rate = new.video.rate;
            for c in new.clips {
                if !s.clips.contains(&c) {
                    s.clips.push(c);
                }
            }
            (s.video, s.patch, s.whole, s.kept) = (Some(new.video), None, false, false);
            return self.head;
        }
        let id = self.steps.keys().next_back().map_or(0, |i| i + 1);
        let step = Step {
            id,
            after: Some(self.head),
            who: new.who,
            time,
            label: new.label,
            commands: new.commands,
            clips: new.clips,
            undoes: new.undoes,
            quiet: new.quiet,
            shifts: new.shifts,
            rate: new.video.rate,
            join: new.join,
            video: Some(new.video),
            patch: None,
            whole: false,
            hash: 0,
            kept: false,
        };
        self.steps.insert(id, step);
        self.head = id;
        self.open = true;
        self.forget();
        id
    }

    /// Lets go of old videos that can be made again.
    fn forget(&mut self) {
        let here = self.steps.values().filter(|s| s.video.is_some()).count();
        let (head, mut much) = (self.head, here.saturating_sub(KEEP));
        for s in self.steps.values_mut() {
            if much == 0 {
                break;
            }
            if s.video.is_some() && s.patch.is_some() && s.kept && s.after.is_some() && s.id != head
            {
                s.video = None;
                much -= 1;
            }
        }
    }

    /// Runs commands on the video as one step. `join`: steps with the same
    /// name right after each other are one.
    pub fn run(
        &mut self,
        who: &Who,
        world: &dyn World,
        text: &str,
        join: Option<&str>,
        time: i64,
    ) -> Res<Done> {
        let done = commands::run(&self.now, world, text)?;
        if done.changed {
            let mut clips: Vec<Id> = Vec::new();
            for c in done.said.iter().flat_map(|s| s.clips.iter().chain(&s.gone)).take(500) {
                if !clips.contains(c) {
                    clips.push(Arc::clone(c));
                }
            }
            let new = New {
                who: who.clone(),
                video: Arc::clone(&done.video),
                label: done.label.clone(),
                commands: text.trim().to_string(),
                clips,
                undoes: Vec::new(),
                quiet: false,
                shifts: done.shifts.clone(),
                join: join.map(str::to_string),
            };
            self.push(new, time);
            self.again.remove(&who.key);
        }
        Ok(done)
    }

    // ----- back and again -----

    /// The steps of this version that still count, the newest first, without
    /// those that only took something back.
    fn counting<'a>(&'a self, more: &[StepId]) -> impl Iterator<Item = &'a Step> + 'a {
        let mut gone: HashSet<StepId> = more.iter().copied().collect();
        self.path().filter(move |s| {
            if gone.contains(&s.id) {
                return false;
            }
            gone.extend(&s.undoes);
            !s.quiet && s.after.is_some()
        })
    }

    /// All that can still be taken back, the newest first.
    pub fn that_count(&self) -> impl Iterator<Item = &Step> {
        self.counting(&[])
    }

    /// The steps of one of them that still count, the newest first.
    pub fn steps_of<'a>(&'a self, who: &'a str) -> impl Iterator<Item = &'a Step> + 'a {
        self.counting(&[]).filter(move |s| &*s.who.key == who)
    }

    /// What `undo` would take back.
    pub fn undo_next(&self, who: &str) -> Option<&Step> {
        self.counting(&[]).find(|s| &*s.who.key == who)
    }

    /// What `redo` would do again.
    pub fn redo_next(&self, who: &str) -> Option<&Step> {
        let id = match self.again.get(who)?.last()? {
            Again::Step(id) => *id,
            Again::Back(id) => *self.step(*id)?.undoes.last()?,
        };
        self.step(id)
    }

    /// The time that was put in or taken out after a step of this version.
    fn since(&self, id: StepId, counted: Rate) -> Vec<Shift> {
        let mut steps: Vec<&Step> = self.path().take_while(|s| s.id != id).collect();
        if steps.last().is_none_or(|s| s.after.is_none()) {
            return Vec::new();
        }
        steps.reverse();
        steps.iter().flat_map(|s| merge::counted_in(&s.shifts, s.rate, counted)).collect()
    }

    /// What a step changed, taken out of `theirs`, where `more` time was put
    /// in or taken out already.
    fn without(&mut self, id: StepId, theirs: &Video, more: &[Shift]) -> Res<(Video, Vec<Shift>)> {
        let step = self.step(id).ok_or_else(|| gone(id))?;
        let (after, shifts) = (step.after.ok_or_else(|| gone(id))?, merge::back(&step.shifts));
        let (base, mine) = (self.at(id), self.at(after));
        let (Some(base), Some(mine)) = (base, mine) else { return Err(gone(id)) };
        let mut later = self.since(id, theirs.rate);
        later.extend_from_slice(more);
        let ours = Time { shifts: &shifts, counted: base.rate };
        let v =
            merge::merge(&base, &mine, theirs, ours, Time { shifts: &later, counted: theirs.rate });
        let shifts = merge::counted_in(&shifts, base.rate, v.rate);
        sound(v).map(|v| (v, shifts))
    }

    fn take_back(
        &mut self,
        ids: &[StepId],
        by: &Who,
        quiet: bool,
        time: i64,
    ) -> Res<Option<Moved>> {
        let was = Arc::clone(&self.now);
        let (mut v, mut shifts) = ((*was).clone(), Vec::new());
        for id in ids {
            let before = v.rate;
            let (new, more) = self.without(*id, &v, &shifts)?;
            shifts = merge::counted_in(&shifts, before, new.rate);
            shifts.extend(more);
            v = new;
        }
        let clips = merge::different(&was, &v);
        if v.same(&was) {
            return Ok(None);
        }
        let label = self.names(ids);
        let new = New {
            who: by.clone(),
            video: Arc::new(v),
            label: format!("Took back {label}"),
            commands: String::new(),
            clips: clips.clone(),
            undoes: ids.to_vec(),
            quiet,
            shifts,
            join: None,
        };
        self.push(new, time);
        self.open = false;
        Ok(Some(Moved { label, steps: ids.to_vec(), clips }))
    }

    fn names(&self, ids: &[StepId]) -> String {
        match ids {
            [id] => format!("\"{}\"", self.step(*id).map_or("", |s| &s.label)),
            _ => format!("{} steps", ids.len()),
        }
    }

    /// Takes back somebody's own last step that still counts, whatever the
    /// others have done since. None when there is nothing to take back.
    pub fn undo(&mut self, who: &Who, time: i64) -> Res<Option<Moved>> {
        let mut ids: Vec<StepId> = Vec::new();
        loop {
            let Some(s) = self.counting(&ids).find(|s| s.who.key == who.key) else {
                return Ok(None);
            };
            let (id, after) = (s.id, s.after);
            let stack = Arc::clone(&who.key);
            if id == self.head
                && let Some(after) = after
            {
                let was = Arc::clone(&self.now);
                self.show(after)?;
                self.again.entry(stack).or_default().push(Again::Step(id));
                let clips = merge::different(&was, &self.now);
                return Ok(Some(Moved { label: self.names(&[id]), steps: vec![id], clips }));
            }
            ids.push(id);
            // Nothing left of it by now? Then the one before it goes too.
            if let Some(moved) = self.take_back(&ids, who, true, time)? {
                self.again.entry(stack).or_default().push(Again::Back(self.head));
                return Ok(Some(moved));
            }
        }
    }

    /// Does again what this person took back last.
    pub fn redo(&mut self, who: &Who, time: i64) -> Res<Option<Moved>> {
        while let Some(last) = self.again.get_mut(&who.key).and_then(Vec::pop) {
            let was = Arc::clone(&self.now);
            let (id, target) = match last {
                Again::Step(id) => (id, id),
                Again::Back(id) => (id, self.step(id).and_then(|s| s.after).unwrap_or(id)),
            };
            let Some(step) = self.step(id).cloned() else { continue };
            let steps = if step.quiet { step.undoes.clone() } else { vec![id] };
            let label = self.names(&steps);
            let direct = match last {
                Again::Step(_) => step.after == Some(self.head),
                Again::Back(_) => id == self.head,
            };
            if direct {
                self.show(target)?;
                let clips = merge::different(&was, &self.now);
                return Ok(Some(Moved { label, steps, clips }));
            }
            if let Again::Back(_) = last {
                if !self.path().any(|s| s.id == id) {
                    continue;
                }
                if let Some(m) = self.take_back(&[id], who, true, time)? {
                    return Ok(Some(Moved { label, steps, ..m }));
                }
                continue;
            }
            // Others went on from the step before it.
            let Some(after) = step.after else { continue };
            let (Some(base), Some(mine)) = (self.at(after), self.at(id)) else { continue };
            let later = self.since(after, was.rate);
            let ours = Time { shifts: &step.shifts, counted: mine.rate };
            let v =
                merge::merge(&base, &mine, &was, ours, Time { shifts: &later, counted: was.rate });
            let v = sound(v)?;
            let clips = merge::different(&was, &v);
            if v.same(&was) {
                continue;
            }
            let new = New {
                who: who.clone(),
                shifts: merge::counted_in(&step.shifts, mine.rate, v.rate),
                video: Arc::new(v),
                label: step.label.clone(),
                commands: step.commands.clone(),
                clips: clips.clone(),
                undoes: Vec::new(),
                quiet: false,
                join: None,
            };
            self.push(new, time);
            self.open = false;
            return Ok(Some(Moved { label, steps, clips }));
        }
        Ok(None)
    }

    /// Takes back these steps and nothing else, as one step of `by`. Used by
    /// the history view and to take back all that an agent did.
    pub fn undo_steps(&mut self, ids: &[StepId], by: &Who, time: i64) -> Res<Option<Moved>> {
        let counting: HashSet<StepId> = self.counting(&[]).map(|s| s.id).collect();
        let mut ids: Vec<StepId> = ids.to_vec();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.dedup();
        for id in &ids {
            let Some(s) = self.step(*id) else { return Err(gone(*id)) };
            if !counting.contains(id) {
                let why = if s.after.is_none() {
                    "The start cannot be taken back.".to_string()
                } else if self.path().any(|p| p.id == *id) {
                    format!("The step \"{}\" is taken back already.", s.label)
                } else {
                    format!("The step \"{}\" belongs to another version.", s.label)
                };
                return Err(error("cannot", "step", why, ""));
            }
        }
        if ids.is_empty() {
            return Ok(None);
        }
        let moved = self.take_back(&ids, by, false, time)?;
        if moved.is_some() {
            self.again.remove(&by.key);
        }
        Ok(moved)
    }

    /// Shows the video as it was after a step. What comes next begins there;
    /// the steps after it stay as a version of their own.
    pub fn go(&mut self, id: StepId) -> Res<Moved> {
        let was = Arc::clone(&self.now);
        self.show(id)?;
        self.again.clear();
        let clips = merge::different(&was, &self.now);
        Ok(Moved { label: self.names(&[id]), steps: vec![id], clips })
    }

    // ----- the file, changed by somebody else -----

    /// The file was changed as text. `base` is the step it was saved at.
    pub fn outside(&mut self, base: StepId, mine: Video, time: i64) -> Res<Option<Moved>> {
        let from = match base == self.head {
            true => Arc::clone(&self.now),
            false => self.at(base).ok_or_else(|| gone(base))?,
        };
        let moved = self.typed(&Who::text(), (base, &from), mine, None, time);
        self.open = false;
        moved
    }

    /// The video as somebody wrote it. `base` is what they began with, the
    /// step and the video: what they changed there is done to the video as it
    /// is now. `join` as in [`History::run`]. None: nothing is different.
    pub fn typed(
        &mut self,
        who: &Who,
        (base, from): (StepId, &Arc<Video>),
        mut mine: Video,
        join: Option<&str>,
        time: i64,
    ) -> Res<Option<Moved>> {
        let was = Arc::clone(&self.now);
        merge::share(&mut mine, from);
        let v = if Arc::ptr_eq(from, &was) {
            mine.next = mine.next.max(self.next);
            mine
        } else {
            let later = self.since(base, was.rate);
            let mine = merge::apart(from, mine, &was, self.next);
            let ours = Time { shifts: &[], counted: mine.rate };
            merge::merge(from, &mine, &was, ours, Time { shifts: &later, counted: was.rate })
        };
        let v = sound(v)?;
        if v.same(&was) {
            return Ok(None);
        }
        let clips = merge::different(&was, &v);
        let new = New {
            who: who.clone(),
            video: Arc::new(v),
            label: String::new(),
            commands: String::new(),
            clips: clips.iter().take(500).cloned().collect(),
            undoes: Vec::new(),
            quiet: false,
            shifts: Vec::new(),
            join: join.map(str::to_string),
        };
        let id = self.push(new, time);
        self.again.remove(&who.key);
        let mut label = String::from("Changed as text");
        if let Some(step) = self.steps.get_mut(&id) {
            // Of all that is in this step by now.
            match step.clips.len().max(clips.len()) {
                0 => {}
                1 => label.push_str(": 1 clip"),
                n => label.push_str(&format!(": {n} clips")),
            }
            step.label.clone_from(&label);
        }
        Ok(Some(Moved { label, steps: vec![id], clips }))
    }
}

/// A last look before anything that was put together is shown to anybody.
fn sound(v: Video) -> Res<Video> {
    match v.broken() {
        None => Ok(v),
        Some(why) => Err(error(
            "cannot",
            "step",
            format!("This does not fit what was changed since: {why}."),
            "The history has the video as it was at every step.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::{
        At, Dice, Did, by_chance, empty, film, from_number, many, rounds, seen, shrink, talk,
        unlike,
    };
    use std::time::Instant;

    fn venus() -> Who {
        Who::new("chat-1/venus", "Venus")
    }

    fn of(v: &Arc<Video>) -> History {
        History::new((**v).clone(), 0)
    }

    /// Steps an hour apart, so none of them join.
    fn go(h: &mut History, who: &Who, t: &str) -> Done {
        let time = h.step(h.head()).map_or(0, |s| s.time) + 3_600_000;
        let done = h.run(who, &At(0), t, None, time).unwrap_or_else(|e| panic!("{t}\n→ {e}"));
        assert_eq!(h.video().broken(), None, "{t}");
        done
    }

    fn undo(h: &mut History, who: &Who) -> Option<Moved> {
        let m = h.undo(who, 0).unwrap_or_else(|e| panic!("undo of {}: {e}", who.name));
        assert_eq!(h.video().broken(), None, "undo of {}", who.name);
        m
    }

    fn redo(h: &mut History, who: &Who) -> Option<Moved> {
        let m = h.redo(who, 0).unwrap_or_else(|e| panic!("redo of {}: {e}", who.name));
        assert_eq!(h.video().broken(), None, "redo of {}", who.name);
        m
    }

    #[track_caller]
    fn same(a: &Video, b: &Video) {
        if let Some(e) = unlike(a, b) {
            panic!("{e}");
        }
    }

    #[test]
    fn everybody_takes_back_their_own_last_step() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        let start = seen(h.video());
        go(&mut h, &you, "title_add \"MINE\" id=mine at=1s length=2s");
        go(&mut h, &venus, "title_add \"HERS\" id=hers at=7s length=2s");
        go(&mut h, &you, "clip_move mine to=2s");
        go(&mut h, &venus, "clip_set hers size=1.5");
        let all = seen(h.video());
        // Mine moves back, hers stays as she left it.
        let m = undo(&mut h, &you).unwrap();
        assert_eq!((&*m.label, &m.clips[..]), ("\"Moved: MINE\"", &["mine".into()][..]));
        assert!(seen(h.video()).contains("mine@30+60"), "{}", seen(h.video()));
        assert_eq!(h.video().clip("hers").unwrap().1.value(crate::table::Prop::Size, 0.0), 1.5);
        assert!(undo(&mut h, &you).is_some());
        assert!(h.video().clip("mine").is_none() && h.video().clip("hers").is_some());
        assert_eq!(undo(&mut h, &you), None, "nothing of mine is left");
        // And hers one after the other.
        assert!(undo(&mut h, &venus).is_some());
        assert!(undo(&mut h, &venus).is_some());
        assert_eq!(undo(&mut h, &venus), None);
        assert_eq!(seen(h.video()), start);
        for who in [&venus, &you, &venus, &you] {
            assert!(redo(&mut h, who).is_some());
        }
        assert_eq!(seen(h.video()), all);
        assert_eq!((redo(&mut h, &you), redo(&mut h, &venus)), (None, None));
        // Something new of mine: there is nothing to do again, for me.
        undo(&mut h, &you);
        undo(&mut h, &venus);
        go(&mut h, &you, "clip_move mine to=3s");
        assert_eq!(redo(&mut h, &you), None);
        assert!(redo(&mut h, &venus).is_some());
    }

    #[test]
    fn what_others_added_moves_with_the_time_around_it() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        go(&mut h, &venus, "title_add \"EARLY\" id=early at=1s length=1s");
        // Two seconds go in at 4 s.
        go(&mut h, &you, "clip_add source=camp at=4s length=2s insert=true id=camp");
        go(
            &mut h,
            &venus,
            "title_add \"LATE\" id=late at=9s length=1s\nmarker_add at=10s name=here",
        );
        go(&mut h, &venus, "clip_set early text=FIRST");
        undo(&mut h, &you);
        assert_eq!(
            seen(h.video()),
            "titles:early@30+30 titles:hello@135+60 titles:late@210+30 \
             picture:lake@0+120 picture:canoe@120+90 picture:forest@210+60"
        );
        assert_eq!(h.video().main.markers[0].at, 240);
        assert_eq!(h.video().clip("early").unwrap().1.text(), Some("FIRST"));
        redo(&mut h, &you);
        assert_eq!(h.video().clip("late").unwrap().1.at, 270);
        assert_eq!(h.video().main.markers[0].at, 300);
        // A ripple cut the other way round.
        go(&mut h, &you, "clip_trim canoe end=-1s ripple=true");
        go(&mut h, &venus, "clip_move late by=1s");
        undo(&mut h, &you);
        assert_eq!(
            h.video().clip("late").unwrap().1.at,
            300,
            "her second stays, my second is back"
        );
    }

    #[test]
    fn a_clip_that_two_have_changed() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        go(
            &mut h,
            &you,
            "clip_set hello size=2 x=0.1 text=MINE\neffect_add lake kind=wave amount=0.1",
        );
        go(
            &mut h,
            &venus,
            "clip_set hello size=3 text=HERS y=0.2\neffect_set lake kind=wave size=0.9",
        );
        undo(&mut h, &you);
        use crate::table::Prop;
        let c = h.video().clip("hello").unwrap().1;
        assert_eq!(c.text(), Some("HERS"));
        assert_eq!((c.value(Prop::Size, 0.0), c.value(Prop::Y, 0.0)), (3.0, 0.2));
        assert_eq!(c.num(Prop::X), None, "that was mine alone");
        let lake = h.video().clip("lake").unwrap().1;
        assert!(lake.effects.is_empty(), "without mine there was no effect to change");
        // Taken back too: what I made and she changed is gone.
        let mut h = of(&film());
        go(&mut h, &you, "title_add \"MINE\" id=mine at=8s length=1s");
        go(&mut h, &venus, "clip_set mine text=HERS");
        go(&mut h, &venus, "clip_remove lake");
        undo(&mut h, &you);
        assert!(h.video().clip("mine").is_none() && h.video().clip("lake").is_none());
        redo(&mut h, &you);
        assert_eq!(h.video().clip("mine").unwrap().1.text(), Some("HERS"));
        // She removed what I had moved: nothing of my step is left, so the one before goes.
        let mut h = of(&film());
        go(&mut h, &you, "clip_set lake scale=1.2");
        go(&mut h, &you, "clip_move hello by=1s");
        go(&mut h, &venus, "clip_remove hello");
        let m = undo(&mut h, &you).unwrap();
        assert_eq!(m.steps.len(), 2);
        assert_eq!(h.video().clip("lake").unwrap().1.num(Prop::Scale), None);
        redo(&mut h, &you);
        assert!(h.video().clip("lake").unwrap().1.num(Prop::Scale).is_some());
    }

    #[test]
    fn a_place_that_is_taken_by_now() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        go(&mut h, &you, "clip_remove canoe");
        go(&mut h, &venus, "clip_add source=camp at=4s length=2s id=camp");
        undo(&mut h, &you);
        // Both are there; mine comes back on a layer of its own.
        let v = h.video();
        assert_eq!(v.clip("camp").map(|(_, c)| (c.at, c.length)), Some((120, 60)));
        assert_eq!(v.clip("canoe").map(|(_, c)| (c.at, c.length)), Some((120, 90)));
        // One that I made shorter and cannot get its room back takes what is free.
        let mut h = of(&film());
        go(&mut h, &you, "clip_trim canoe end=-2s ripple=false");
        go(&mut h, &venus, "clip_add source=camp at=6s length=1s track=picture id=camp");
        undo(&mut h, &you);
        let c = |h: &History, id: &str| {
            let (t, c) = h.video().main.clips().find(|(_, c)| &*c.id == id).unwrap();
            (t.kind, c.at, c.length)
        };
        use crate::doc::Kind::Picture;
        assert_eq!(c(&h, "canoe"), (Picture, 120, 60));
        assert_eq!(c(&h, "camp"), (Picture, 180, 30));
    }

    #[test]
    fn comps_and_undo() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        let start = seen(h.video());
        go(&mut h, &you, "comp_make clip=[canoe, forest, hello] name=Trip");
        go(&mut h, &venus, "title_add \"IN\" id=inside at=1s length=1s in=Trip");
        go(&mut h, &venus, "clip_set lake scale=1.1");
        undo(&mut h, &you);
        let v = h.video();
        assert!(v.comps.is_empty(), "{}", seen(v));
        // What she put into it lies where it was seen.
        assert_eq!(v.clip("inside").unwrap().1.at, 150);
        assert_eq!(v.clip("canoe").unwrap().1.at, 120);
        redo(&mut h, &you);
        assert_eq!(h.video().comps.len(), 1);
        // She uses it once more: it stays, and mine come back as copies.
        let mut h = of(&film());
        go(&mut h, &you, "comp_make clip=[canoe, forest, hello] name=Trip");
        go(&mut h, &venus, "clip_add source=Trip at=20s id=again");
        undo(&mut h, &you);
        let v = h.video();
        assert_eq!(v.comps.len(), 1);
        assert_eq!(v.comps[0].place.count(), 3);
        assert!(v.clip("again").is_some());
        assert_eq!(
            seen(v).split(' ').filter(|c| c.contains('@')).count(),
            start.split(' ').filter(|c| c.contains('@')).count() + 1
        );
        // A comp got longer from both sides: the clip that shows all of it follows.
        let mut h = of(&film());
        go(&mut h, &venus, "comp_make clip=[forest] name=End");
        go(&mut h, &you, "clip_add source=camp at=end length=3s in=End");
        go(&mut h, &venus, "title_add \"X\" at=4s length=2s in=End");
        let all = |h: &History| {
            let (_, c) = h.video().main.clips().find(|(_, c)| c.comp().is_some()).unwrap();
            c.length
        };
        assert_eq!(all(&h), 180);
        undo(&mut h, &you);
        assert_eq!(all(&h), 180, "her title still ends at 6 s");
        undo(&mut h, &venus);
        assert_eq!(all(&h), 60);
    }

    #[test]
    fn other_pictures_a_second() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        go(&mut h, &you, "clip_add source=camp at=4s length=2s insert=true id=camp");
        go(&mut h, &venus, "video_set fps=60");
        go(&mut h, &venus, "title_add \"LATE\" id=late at=8s length=1s");
        undo(&mut h, &you);
        let v = h.video();
        assert_eq!(v.rate.per_second(), 60.0);
        assert_eq!(v.clip("canoe").unwrap().1.at, 240);
        assert_eq!(v.clip("late").unwrap().1.at, 360);
        let mut h = of(&film());
        go(&mut h, &you, "video_set fps=60");
        go(&mut h, &venus, "title_add \"LATE\" id=late at=8s length=1s");
        undo(&mut h, &you);
        assert_eq!(h.video().rate, crate::time::Rate::USUAL);
        let c = h.video().clip("late").unwrap().1;
        assert_eq!((c.at, c.length), (240, 30));
    }

    #[test]
    fn all_of_one_and_only_one_step() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&talk());
        let start = Arc::clone(h.video());
        go(&mut h, &venus, "subtitles_style big");
        go(&mut h, &you, "title_add \"MINE\" id=mine at=1s length=2s");
        go(&mut h, &venus, "words_cut \"dry\"");
        go(&mut h, &venus, "marker_add at=1s name=hers");
        let with = Arc::clone(h.video());
        let hers: Vec<StepId> = h.steps_of(&venus.key).map(|s| s.id).collect();
        assert_eq!(hers, [4, 3, 1]);
        let m = h.undo_steps(&hers, &you, 0).unwrap().unwrap();
        assert_eq!(m.label, "3 steps");
        let mut only = of(&start);
        go(&mut only, &you, "title_add \"MINE\" id=mine at=1s length=2s");
        same(h.video(), only.video());
        // That was a step of mine, so Ctrl+Z brings hers back.
        assert_eq!(h.steps_of(&venus.key).count(), 0);
        undo(&mut h, &you);
        same(h.video(), &with);
        assert_eq!(h.steps_of(&venus.key).count(), 3);
        redo(&mut h, &you);
        same(h.video(), only.video());
        // The same step cannot be taken back twice, nor one of another version.
        let e = h.undo_steps(&[3], &you, 0).unwrap_err();
        assert!(e.message.contains("already"), "{e}");
        assert!(h.undo_steps(&[0], &you, 0).unwrap_err().message.contains("start"));
        h.go(1).unwrap();
        let e = h.undo_steps(&[2], &you, 0).unwrap_err();
        assert!(e.message.contains("another version"), "{e}");
    }

    #[test]
    fn versions_are_branches() {
        let you = Who::you();
        let mut h = of(&film());
        go(&mut h, &you, "clip_set lake scale=1.5");
        go(&mut h, &you, "clip_set lake scale=2");
        h.go(1).unwrap();
        assert_eq!(h.video().clip("lake").unwrap().1.value(crate::table::Prop::Scale, 0.0), 1.5);
        assert_eq!(redo(&mut h, &you), None);
        go(&mut h, &you, "clip_set lake scale=3");
        assert_eq!(h.versions(), [2, 3]);
        assert_eq!(h.path().map(|s| s.id).collect::<Vec<_>>(), [3, 1, 0]);
        h.go(2).unwrap();
        assert_eq!(h.video().clip("lake").unwrap().1.value(crate::table::Prop::Scale, 0.0), 2.0);
        // An ID is not given twice, whatever was left behind.
        go(&mut h, &you, "clip_add source=camp");
        let a = h.video().next;
        h.go(0).unwrap();
        assert_eq!(h.video().next, a);
        assert!(h.go(77).is_err());
    }

    #[test]
    fn a_dragged_slider_is_one_step() {
        let you = Who::you();
        let mut h = of(&film());
        for i in 0..40 {
            let t = format!("clip_set lake scale={:.2}", 1.0 + i as f64 / 100.0);
            h.run(&you, &At(0), &t, Some("lake/scale"), 1000 + i * 30).unwrap();
        }
        assert_eq!(h.steps().count(), 2);
        assert_eq!(h.step(1).unwrap().commands, "clip_set lake scale=1.39");
        undo(&mut h, &you);
        assert_eq!(h.video().clip("lake").unwrap().1.num(crate::table::Prop::Scale), None);
        // A pause, another slider and somebody else begin a step of their own.
        let mut one = |who: &Who, key: &str, time: i64, v: f64| {
            h.run(who, &At(0), &format!("clip_set lake scale={v}"), Some(key), time).unwrap();
            h.steps().count()
        };
        assert_eq!(one(&you, "a", 10_000, 1.1), 3);
        assert_eq!(one(&you, "a", 11_000, 1.2), 3);
        assert_eq!(one(&you, "a", 13_000, 1.3), 4);
        assert_eq!(one(&you, "b", 13_100, 1.4), 5);
        assert_eq!(one(&venus(), "b", 13_200, 1.5), 6);
    }

    #[test]
    fn the_file_changed_by_somebody_else() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        go(&mut h, &venus, "title_add \"HERS\" id=hers at=8s length=1s");
        let saved = h.head();
        let text = file::write(h.video());
        // Nothing but another look.
        let read = |t: &str| file::read(t).unwrap().video;
        assert_eq!(h.outside(saved, read(&text), 0).unwrap(), None);
        let changed = text.replace("\"text\": \"HERS\"", "\"text\": \"THEIRS\"");
        let m = h.outside(saved, read(&changed), 0).unwrap().unwrap();
        assert_eq!(m.label, "Changed as text: 1 clip");
        assert_eq!(h.video().clip("hers").unwrap().1.text(), Some("THEIRS"));
        assert_eq!(h.step(h.head()).unwrap().who, Who::text());
        undo(&mut h, &Who::text());
        // The pane went on while the text was being written: both stay.
        go(&mut h, &you, "clip_set lake scale=2");
        go(&mut h, &you, "title_add \"NEW\" id=clash at=1s length=1s");
        let line = changed.lines().find(|l| l.contains("\"hers\"")).unwrap();
        let other = line
            .replace("hers", "clash")
            .replace("THEIRS", "OTHER")
            .replace("\"at\": 240", "\"at\": 300");
        let more = changed.replace(line, &format!("{},\n{other}", line.trim_end_matches(',')));
        let m = h.outside(saved, read(&more), 0).unwrap().unwrap();
        assert_eq!(m.clips.len(), 2, "{m:?}");
        let v = h.video();
        assert_eq!(v.broken(), None);
        assert_eq!(v.clip("clash").unwrap().1.text(), Some("NEW"));
        assert_eq!(v.clip("hers").unwrap().1.text(), Some("THEIRS"));
        assert!(v.main.clips().any(|(_, c)| c.text() == Some("OTHER") && c.at == 300));
        assert!(v.clip("lake").unwrap().1.num(crate::table::Prop::Scale).is_some());
    }

    #[test]
    fn what_is_typed_is_a_step_of_the_one_who_typed() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&film());
        go(&mut h, &venus, "title_add \"HERS\" id=hers at=8s length=1s");
        let read = |t: &str| file::read(t).unwrap().video;
        let mut base = (h.head(), Arc::clone(h.video()));
        let text = file::write(h.video());
        let steps = h.steps().count();
        // One run of typing is one step, whatever is read on the way.
        let mut now = 50_000;
        let mut write = |h: &mut History, base: &mut (StepId, Arc<Video>), text: &str| {
            now += 700;
            let m = h.typed(&you, (base.0, &base.1), read(text), Some("text"), now).unwrap();
            *base = (h.head(), Arc::clone(h.video()));
            m.map(|m| m.label)
        };
        assert_eq!(write(&mut h, &mut base, &text), None);
        for word in ["O", "OU", "OUR", "OURS"] {
            let text = text.replace("\"HERS\"", &format!("\"{word}\""));
            let label = write(&mut h, &mut base, &text);
            assert_eq!(label.as_deref(), Some("Changed as text: 1 clip"));
        }
        assert_eq!(h.steps().count(), steps + 1);
        let more = text.replace("\"HERS\"", "\"OURS\"").replace("\"at\": 240", "\"at\": 250");
        let more = more.replacen("\"length\": ", "\"opacity\": 0.5, \"length\": ", 1);
        assert_eq!(write(&mut h, &mut base, &more).as_deref(), Some("Changed as text: 2 clips"));
        assert_eq!(h.steps().count(), steps + 1);
        assert_eq!(undo(&mut h, &you).unwrap().label, "\"Changed as text: 2 clips\"");
        assert_eq!(h.video().clip("hers").unwrap().1.text(), Some("HERS"));
        assert_eq!(redo(&mut h, &you).unwrap().label, "\"Changed as text: 2 clips\"");

        // Somebody else goes on while it is typed: both stay.
        let (base, text) = ((h.head(), Arc::clone(h.video())), file::write(h.video()));
        go(&mut h, &venus, "clip_set lake scale=2");
        let text = text.replace("\"OURS\"", "\"MINE\"");
        h.typed(&you, (base.0, &base.1), read(&text), Some("text"), 1 << 40).unwrap().unwrap();
        assert_eq!(h.video().clip("hers").unwrap().1.text(), Some("MINE"));
        assert!(h.video().clip("lake").unwrap().1.num(crate::table::Prop::Scale).is_some());
        // What came next by hand can not be done again after typing.
        undo(&mut h, &you);
        let base = (h.head(), Arc::clone(h.video()));
        let text = file::write(h.video()).replace("\"OURS\"", "\"LAST\"");
        h.typed(&you, (base.0, &base.1), read(&text), Some("text"), 1 << 41).unwrap().unwrap();
        assert_eq!(redo(&mut h, &you), None);
    }

    /// A list of commands by chance that fits what comes before each of them.
    fn some_commands(d: &mut Dice, n: usize) -> Vec<Did> {
        let mut v = empty();
        let mut list = Vec::new();
        for _ in 0..n {
            let (next, text, playhead) = (v.next, by_chance(d, &v), d.to(600) as i64);
            if let Ok(done) = commands::run(&v, &At(playhead), &text) {
                v = done.video;
            }
            list.push(Did { who: 0, next, playhead, text });
        }
        list
    }

    /// Runs one line of a list; `undo` and `redo` are lines too.
    fn line(h: &mut History, who: &[Who], d: &Did) -> Res<Option<Moved>> {
        h.now = from_number(&h.now, d.next);
        h.next = h.now.next;
        match &*d.text {
            "undo" => h.undo(&who[d.who], 0),
            "redo" => h.redo(&who[d.who], 0),
            t => {
                // What cannot be done changes nothing.
                let _ = h.run(&who[d.who], &At(d.playhead), t, None, 0);
                Ok(None)
            }
        }
    }

    fn there_and_back(list: &[Did]) -> Option<String> {
        let you = [Who::you()];
        let mut h = of(&empty());
        let first = Arc::clone(h.video());
        for d in list {
            let _ = line(&mut h, &you, d);
        }
        let last = Arc::clone(h.video());
        for (back, want) in [(true, first), (false, last)] {
            loop {
                let r = if back { h.undo(&you[0], 0) } else { h.redo(&you[0], 0) };
                match r {
                    Err(e) => return Some(e.to_string()),
                    Ok(None) => break,
                    Ok(Some(_)) => {}
                }
            }
            if let Some(e) = unlike(h.video(), &want) {
                return Some(format!("{}: {e}", if back { "back" } else { "forward" }));
            }
        }
        None
    }

    /// Back to the exact first file, and forward to the exact last one.
    #[test]
    fn undoing_ten_thousand_commands() {
        for seed in rounds(100) {
            let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let list = some_commands(&mut d, 100);
            if there_and_back(&list).is_some() {
                panic!("seed {seed}: {}", shrink(list, &there_and_back));
            }
        }
    }

    fn one_side_only(list: &[Did]) -> Option<String> {
        let mut v = empty();
        for d in list {
            v = from_number(&v, d.next);
            let Ok(done) = commands::run(&v, &At(d.playhead), &d.text) else { continue };
            let new = done.video;
            let (there, back) = (done.shifts.clone(), merge::back(&done.shifts));
            let none = Vec::new();
            for (what, b, m, t, want, shifts, later) in [
                ("only mine", &v, &new, &v, &new, &there, &none),
                ("only theirs", &v, &v, &new, &new, &none, &there),
                ("both the same", &v, &new, &new, &new, &none, &none),
                ("only mine, back", &new, &v, &new, &v, &back, &none),
            ] {
                let time = |shifts| Time { shifts, counted: new.rate };
                let got = merge::merge(b, m, t, time(shifts), time(later));
                if let Some(e) = got.broken().or_else(|| unlike(&got, want)) {
                    return Some(format!("{what}, {}: {e}", d.text));
                }
            }
            v = new;
        }
        None
    }

    /// One side changed nothing, or both did the same: there is nothing to guess.
    #[test]
    fn merging_what_only_one_side_changed() {
        for seed in rounds(60) {
            let mut d = Dice(seed.wrapping_mul(0xA24B_AED4_963E_E407));
            let list = some_commands(&mut d, 60);
            if one_side_only(&list).is_some() {
                panic!("seed {seed}: {}", shrink(list, &one_side_only));
            }
        }
    }

    fn writers() -> [Who; 3] {
        [Who::you(), venus(), Who::new("chat-2/mars", "Mars")]
    }

    /// Everything that was made is there, unless the one who made it took it back.
    fn nothing_is_lost(list: &[Did]) -> Option<String> {
        let ids = |v: &Video| -> HashSet<Id> {
            v.places().flat_map(|(_, p)| p.clips()).map(|(_, c)| Arc::clone(&c.id)).collect()
        };
        let mut h = of(&empty());
        for d in list {
            let before = Arc::clone(h.video());
            let r = line(&mut h, &writers(), d);
            if let Some(e) = h.video().broken() {
                return Some(e);
            }
            match r {
                Err(e) => return Some(format!("refused: {e}")),
                Ok(None) if &*d.text == "undo" || &*d.text == "redo" => {
                    if let Some(e) = unlike(h.video(), &before) {
                        return Some(format!("it says that nothing changed: {e}"));
                    }
                }
                Ok(Some(m)) if &*d.text == "undo" => {
                    let (mut come, mut go) = (HashSet::new(), HashSet::new());
                    let mut rates = vec![before.rate, h.video().rate];
                    for s in &m.steps {
                        let after = h.step(*s)?.after?;
                        let (a, b) = (h.at(after)?, h.at(*s)?);
                        rates.extend([a.rate, b.rate]);
                        let (a, b) = (ids(&a), ids(&b));
                        come.extend(a.difference(&b).cloned());
                        go.extend(b.difference(&a).cloned());
                    }
                    // With fewer pictures a second, very short clips may have to go.
                    if rates.iter().any(|r| *r != rates[0]) {
                        continue;
                    }
                    let now = ids(h.video());
                    let lost: Vec<Id> = ids(&before)
                        .difference(&now)
                        .filter(|i| !go.contains(*i))
                        .cloned()
                        .collect();
                    let missing: Vec<Id> =
                        come.difference(&now).filter(|i| !go.contains(*i)).cloned().collect();
                    if !lost.is_empty() || !missing.is_empty() {
                        return Some(format!(
                            "undo of {}: lost {lost:?}, not back {missing:?}",
                            m.label
                        ));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Somebody puts time in or takes it out after me: what I take back goes
    /// to where its moment is now.
    #[test]
    fn taking_back_follows_the_time_of_others() {
        let mut h = of(&film());
        let you = Who::you();
        let at = |h: &History, id: &str| h.video().clip(id).map(|(_, c)| (c.at, c.length));
        go(&mut h, &you, "clip_move lake to=300f");
        go(&mut h, &venus(), "clip_trim canoe length=300f ripple=true");
        assert_eq!((at(&h, "canoe"), at(&h, "lake")), (Some((120, 300)), Some((510, 120))));
        h.undo(&you, 0).unwrap().unwrap();
        assert_eq!(at(&h, "lake"), Some((0, 120)), "back before the canoe, where nothing moved");
        // Something that was removed comes back between the same two clips.
        go(&mut h, &you, "clip_remove forest; marker_add \"Here\" at=500f");
        go(&mut h, &you, "marker_remove \"Here\"");
        go(&mut h, &venus(), "clip_trim canoe length=90f ripple=true");
        h.undo(&you, 0).unwrap().unwrap();
        assert_eq!(h.video().main.markers[0].at, 290);
        h.undo(&you, 0).unwrap().unwrap();
        assert_eq!(at(&h, "forest"), Some((210, 60)), "{}", seen(h.video()));
        // And done again after more has moved.
        go(&mut h, &venus(), "clip_trim canoe length=100f ripple=true");
        h.redo(&you, 0).unwrap().unwrap();
        assert_eq!((at(&h, "forest"), h.video().main.markers[0].at), (None, 300));
    }

    /// Three at once, each of them now and then taking something back.
    #[test]
    fn three_writers_by_chance() {
        let mut merged = 0;
        for seed in rounds(60) {
            let mut d = Dice(seed.wrapping_mul(0x9FB2_1C65_1E98_DF25));
            let mut h = of(&empty());
            let mut list: Vec<Did> = Vec::new();
            for _ in 0..80 {
                let text = match d.to(10) {
                    0 | 1 => "undo".to_string(),
                    2 => "redo".to_string(),
                    _ => by_chance(&mut d, h.video()),
                };
                let one = Did { who: d.to(3), next: h.next, playhead: d.to(600) as i64, text };
                merged += usize::from(matches!(line(&mut h, &writers(), &one), Ok(Some(_))));
                list.push(one);
            }
            if nothing_is_lost(&list).is_some() {
                panic!("seed {seed}: {}", shrink(list, &nothing_is_lost));
            }
        }
        assert!(merged > 500, "{merged}");
    }

    /// Everybody on layers of their own: without one of them, the video is
    /// what the others alone would have made.
    #[test]
    fn as_if_one_had_never_been_there() {
        for seed in rounds(40) {
            let mut d = Dice(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93));
            let mut start = of(&film());
            for p in 0..3 {
                for i in 0..4 {
                    go(
                        &mut start,
                        &Who::you(),
                        &format!(
                            "title_add \"{p}{i}\" id=c{p}{i} at={}s length=1s track=\"titles {}\"",
                            i * 3,
                            p + 2
                        ),
                    );
                }
            }
            let start = Arc::clone(start.video());
            let who = [Who::you(), venus(), Who::new("m", "Mars")];
            let mut h = of(&start);
            let mut steps: Vec<(usize, String)> = Vec::new();
            for _ in 0..40 {
                let p = d.to(3);
                let c = format!("c{p}{}", d.to(4));
                let t = match d.to(6) {
                    0 => format!("clip_set {c} scale={}", 1 + d.to(9)),
                    1 => format!("clip_set {c} text=T{} x=0.{}", d.to(99), d.to(9)),
                    2 => format!("clip_move {c} by={}f", d.to(20) as i64 - 10),
                    3 => format!("clip_trim {c} end={}f ripple=false", d.to(20) as i64 - 10),
                    4 => format!("effect_add {c} kind={}", d.of(&["glow", "blur", "spot"])),
                    _ => format!("clip_set {c} fade_in={}f fade_out={}f", d.to(9), d.to(9)),
                };
                if h.run(&who[p], &At(0), &t, None, 0).is_ok() {
                    steps.push((p, t));
                }
            }
            let p = d.to(3);
            let all: Vec<StepId> = h.steps_of(&who[p].key).map(|s| s.id).collect();
            h.undo_steps(&all, &who[(p + 1) % 3], 0).unwrap();
            let mut only = of(&start);
            for (q, t) in steps.iter().filter(|(q, _)| *q != p) {
                go(&mut only, &who[*q], t);
            }
            same(h.video(), only.video());
        }
    }

    #[test]
    fn a_big_video_stays_quick() {
        let (you, venus) = (Who::you(), venus());
        let mut h = of(&many());
        let n = h.video().tally().clips;
        go(&mut h, &you, "clip_add source=camp at=2s length=1s insert=true id=camp");
        go(&mut h, &venus, "title_add \"X\" at=30s id=x");
        let at = Instant::now();
        undo(&mut h, &you);
        let took = at.elapsed();
        assert_eq!(h.video().tally().clips, n + 1);
        eprintln!("{n} clips, a ripple taken back under a later step: {took:?}");
    }
}
