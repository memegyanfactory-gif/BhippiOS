//! Agents at an open video. They come through [`crate::agents`], from other
//! threads, and work with the same steps as the mouse. What they may not do is
//! change a clip over somebody's head: one the user has in hand, or one that
//! is another one than they think.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use bhippi_film::live::{Does, Now, Order, Ran, Sees, Undone, Works};
use bhippi_video::{CommandError, Facts, Id, Said, StepId, Video, Who, World, outline, several};
use gpui::{App, Context, Entity};

use super::{Around, Cut, CutEvent, Cuts, Hands, footage, key, now};
use crate::agents;
use crate::who::is_agent;

/// So long after the user touched a clip it is theirs alone, in
/// milliseconds.
const HOLDS: i64 = 5_000;
/// So many clips are said of when somebody else has them.
const NAMED: usize = 6;
/// Folders in which a file is looked for that is named without one.
const MEDIA: &str = "media";

/// What an agent did in one step, for whoever shows it.
#[derive(Debug, Clone)]
pub struct Act {
    pub who: Who,
    pub label: String,
    /// What each command did. Empty when steps were taken back.
    pub said: Vec<Said>,
    pub clips: Vec<Id>,
    pub was: Arc<Video>,
    pub now: Arc<Video>,
}

/// What somebody shows of the video, asked when it is needed.
pub(crate) type Sight = Rc<dyn Fn(&App) -> Option<Sees>>;

/// So many that show it are remembered. Those before them are long gone.
const SIGHTS: usize = 4;

/// Everything a cut knows of them.
#[derive(Default)]
pub(super) struct Guests {
    /// The last one that shows it comes first.
    sights: VecDeque<Sight>,
    works: Vec<Works>,
    /// When the user had these clips in hand last.
    touched: HashMap<Id, i64>,
}

/// A file that is not in the video may have changed since it was looked into
/// the last time: an agent makes its pictures again and again.
struct Fresh<'a> {
    around: Around<'a>,
    order: &'a Order,
    known: &'a HashSet<PathBuf>,
}

impl World for Fresh<'_> {
    fn playhead(&self) -> i64 {
        self.around.playhead()
    }

    fn selection(&self) -> Vec<Id> {
        self.around.selection()
    }

    fn open(&self) -> Option<Id> {
        self.around.open()
    }

    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let cut = self.around.cut;
        let there = cut.file_named(path);
        if cut.watches(&there) {
            return self.around.file(path);
        }
        if !self.order.reaches(&there) {
            return Err(format!(
                "{path} lies outside of what this chat may use. Copy it into the project first, or \
                 ask the user to attach it"
            ));
        }
        if self.known.contains(&there) || !there.is_file() {
            return self.around.file(path);
        }
        Err(format!("{path} was not looked at yet"))
    }

    fn text(&self, path: &str) -> Result<String, String> {
        self.around.text(path)
    }
}

fn trouble(code: &'static str, message: String, fix: &str) -> CommandError {
    CommandError {
        code,
        location: "video_run".into(),
        message,
        did_you_mean: Vec::new(),
        fix: fix.into(),
    }
}

impl Cut {
    /// Whoever shows it on the screen says here what is seen.
    pub(crate) fn set_sight(&mut self, sight: Sight) {
        self.guests.sights.push_front(sight);
        self.guests.sights.truncate(SIGHTS);
    }

    /// What the user has before them of this video. None: it is not on the
    /// screen. Not to be asked while one of its views is changed.
    pub(crate) fn sees(cut: &Entity<Self>, cx: &App) -> Option<Sees> {
        let sights = cut.read(cx).guests.sights.clone();
        sights.iter().find_map(|sight| sight(cx))
    }

    /// Every video that is open somewhere.
    pub(crate) fn all(cx: &mut App) -> Vec<Entity<Self>> {
        let all = &cx.default_global::<Cuts>().0;
        all.values().filter_map(|cut| cut.upgrade()).collect()
    }

    /// Whoever shows it may want to show how an agent does this.
    pub(super) fn shown_to(
        &self,
        who: &Who,
        label: &str,
        said: Vec<Said>,
        clips: &[Id],
        was: &Arc<Video>,
        cx: &mut Context<Self>,
    ) {
        if !is_agent(who) {
            return;
        }
        agents::works_at(who, self.path(), self.video(), clips, cx);
        let act = Act {
            who: who.clone(),
            label: label.into(),
            said,
            clips: clips.into(),
            was: was.clone(),
            now: self.video().clone(),
        };
        cx.emit(CutEvent::Act(Arc::new(act)));
    }

    /// These clips are in the user's hand right now.
    pub(crate) fn touch<'a>(&mut self, clips: impl IntoIterator<Item = &'a Id>) {
        let at = now();
        self.guests.touched.retain(|_, t| at - *t < HOLDS);
        self.guests.touched.extend(clips.into_iter().map(|id| (id.clone(), at)));
    }

    pub fn works(&self) -> &[Works] {
        &self.guests.works
    }

    /// Somebody says what they work on, or that they do not any more.
    pub fn works_on(&mut self, who: &Who, on: Option<&str>, cx: &mut Context<Self>) {
        let was = self.guests.works.len();
        self.guests.works.retain(|w| w.who.key != who.key);
        if let Some(on) = on.map(str::trim).filter(|on| !on.is_empty()) {
            self.guests.works.push(Works { who: who.clone(), on: on.into() });
        } else if was == self.guests.works.len() {
            return;
        }
        cx.emit(CutEvent::Works);
        cx.notify();
    }

    /// An agent looks at it, or does something else that changes nothing.
    pub(crate) fn does(&mut self, who: &Who, does: Does, cx: &mut Context<Self>) {
        agents::comes(who, self.path(), cx);
        cx.emit(CutEvent::Does(who.clone(), does));
    }

    /// How it stands, for somebody who does not see it.
    pub(crate) fn told(cut: &Entity<Self>, cx: &App) -> Result<Now, CommandError> {
        let this = cut.read(cx);
        let Some(history) = this.history() else { return Err(this.not_open()) };
        let [gone, unfit] = this.lost();
        let why = |id: &Id| this.footage(id).and_then(|f| f.why()).map(|w| w.to_string());
        let gone = gone.into_iter().map(|id| {
            let path = this.footage(&id).map(|f| f.path.display().to_string()).unwrap_or_default();
            (id, format!("{path} is not there"))
        });
        let unfit = unfit.into_iter().map(|id| (why(&id).unwrap_or_default(), id));
        let lost = gone.chain(unfit.map(|(why, id)| (id, why))).collect();
        Ok(Now {
            video: this.video().clone(),
            step: history.head(),
            base: this.base().into(),
            copies: this.copies().into(),
            trouble: this.trouble().map(|t| t.long()),
            lost,
            copying: this.copying().map_or(0, |c| c.1),
            news: None,
            user: Self::sees(cut, cx),
            works: this.guests.works.clone(),
        })
    }

    /// What commands of somebody go by who does not see the timeline: the
    /// user's playhead and choice, and the comp they work in themselves.
    fn hands(order: &Order, sees: Option<&Sees>) -> Hands {
        let here = sees.filter(|s| s.comp == order.open);
        Hands {
            playhead: here.map_or(0, |s| s.at),
            selection: sees.map(|s| s.chosen.clone()).unwrap_or_default(),
            open: order.open.clone(),
        }
    }

    /// The files these commands name that have to be looked into. What is
    /// `known` has been just now.
    pub(crate) fn to_know(
        &self,
        order: &Order,
        sees: Option<&Sees>,
        known: &HashSet<PathBuf>,
    ) -> Vec<PathBuf> {
        let hands = Self::hands(order, sees);
        let fresh = Fresh { around: Around { hands: &hands, cut: self }, order, known };
        let there = |path: &str| {
            let path = self.file_named(path);
            order.reaches(&path) && path.is_file()
        };
        let all = several::files_to_know(self.video(), &fresh, &there, &order.text);
        all.iter().map(|path| self.file_named(path)).collect()
    }

    /// Does what an agent says, as one step, or says why not.
    pub(crate) fn serve(
        &mut self,
        order: &Order,
        sees: Option<&Sees>,
        known: &HashSet<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Result<Ran, CommandError> {
        if !self.is_open() {
            return Err(self.not_open());
        }
        let hands = Self::hands(order, sees);
        let was = self.video().clone();
        let fresh = Fresh { around: Around { hands: &hands, cut: self }, order, known };
        let tried = bhippi_video::run(&was, &fresh, &order.text)?;
        let news = self.news(&order.who, order.knows);
        if order.dry || !tried.changed {
            return Ok(Ran { was, done: tried, step: self.head(), news });
        }
        self.may(order, &several::touches(&was, &tried))?;
        let done = self.run(&order.who, &hands, &order.text, None, cx)?;
        Ok(Ran { was, done, step: self.head(), news })
    }

    /// What others did since this one knew the video.
    pub(crate) fn news(&mut self, who: &Who, knows: Option<StepId>) -> Option<String> {
        several::news(self.store_mut()?.history_mut(), knows?, &who.key)
    }

    /// Whether somebody may change these clips now.
    fn may(&mut self, order: &Order, clips: &[Id]) -> Result<(), CommandError> {
        let at = now();
        let held = |id: &&Id| self.guests.touched.get(*id).is_some_and(|t| at - t < HOLDS);
        let mine: Vec<Id> = clips.iter().filter(held).cloned().collect();
        if !mine.is_empty() {
            let message = format!("The user is working on {} right now.", self.names(&mine));
            let fix = "Nothing was done. Do something else first, or ask again in a few seconds \
                       and look at it before you change it.";
            return Err(trouble("in_hand", message, fix));
        }
        let Some(knows) = order.knows else { return Ok(()) };
        let Some(store) = self.store_mut() else { return Ok(()) };
        let changed = several::changed_since(store.history_mut(), knows, clips, &order.who.key);
        let Some((_, who)) = changed.first() else { return Ok(()) };
        let who = several::called(who).to_string();
        let ids: Vec<Id> = changed.into_iter().map(|(id, _)| id).collect();
        let now = self.lines_of(&ids);
        let message = format!(
            "{who} changed {} since you last read this video. Now it is:\n{now}",
            self.names(&ids)
        );
        let fix = "Nothing was done. Decide again with that; sent once more it is done.";
        Err(trouble("changed_meanwhile", message, fix))
    }

    fn names(&self, clips: &[Id]) -> String {
        let video = self.video();
        let name = |id: &Id| match video.clip(id) {
            Some((_, clip)) => format!("{} ({id})", video.label(clip)),
            None => id.to_string(),
        };
        let mut all: Vec<String> = clips.iter().take(NAMED).map(name).collect();
        if clips.len() > NAMED {
            all.push(format!("{} more", clips.len() - NAMED));
        }
        all.join(", ")
    }

    /// How these clips are now, in the words of `video_read`.
    fn lines_of(&self, clips: &[Id]) -> String {
        let video = self.video();
        let line = |id: &Id| match outline::clip(video, id) {
            Some(line) => line,
            None => format!("{id} was removed"),
        };
        clips.iter().take(NAMED).map(line).collect::<Vec<_>>().join("\n")
    }

    /// Takes back an agent's own last steps.
    pub(crate) fn take_back(
        &mut self,
        who: &Who,
        steps: usize,
        cx: &mut Context<Self>,
    ) -> Result<Undone, CommandError> {
        let was = self.video().clone();
        let mut labels = Vec::new();
        for _ in 0..steps {
            let Some(moved) = self.undo(who, cx)? else { break };
            labels.push(moved.label);
        }
        Ok(Undone { was, video: self.video().clone(), step: self.head(), labels })
    }

    /// Where its history stands.
    fn head(&self) -> StepId {
        self.history().map_or(0, |h| h.head())
    }

    /// What is different since a step, in words.
    pub(crate) fn since(&mut self, step: StepId) -> Result<String, CommandError> {
        let shut = self.not_open();
        let store = self.store_mut().ok_or(shut)?;
        outline::since(store.history_mut(), step)
    }

    /// The file somebody means who may think of the project's folder and not
    /// of the video's.
    pub(crate) fn file_named(&self, path: &str) -> PathBuf {
        let from = |folder: &Path| footage::there(folder, path);
        let first = from(&self.base);
        let root = self.root();
        let others = [root.to_path_buf(), self.base.join(MEDIA), root.join(MEDIA)];
        if self.files.contains_key(&key(&first)) || first.is_file() {
            return first;
        }
        others.iter().map(|f| from(f)).find(|p| p.is_file()).unwrap_or(first)
    }
}
