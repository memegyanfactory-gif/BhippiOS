//! A video that is open: its file with every step back and forth, and what
//! is known of the films in it. All panes that show it and all agents that
//! change it use the same one, so there is one history and nobody writes
//! over anybody.
//!
//! Nothing here waits for the disk. A change is there at once and is written
//! a moment later; if the app is stopped before that, the history brings it
//! back.
//!
//! Its own file and those of its films are watched. What somebody else writes
//! is there a moment later, as a step like any other.

mod files;
pub mod footage;
mod guests;
mod lost;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bhippi_film::live::Does;
use bhippi_film::work::{Job, State};
use bhippi_video::doc::{Facts, Origin};
use bhippi_video::file::LookInto;
use bhippi_video::json::{Wrong, quote};
use bhippi_video::names::plain;
use bhippi_video::store::{Draft, Look, Seen, Unread};
use bhippi_video::{
    Clip, CommandError, Done, History, Id, Moved, StepId, Store, Video, Who, World,
};
use gpui::{
    App, Context, Entity, EventEmitter, Global, SharedString, Subscription, Task, WeakEntity,
    prelude::*,
};

use crate::copies;
use crate::line::hold::name;
use footage::{Footage, Stamp};
pub use guests::Act;
use guests::Guests;
use lost::Lost;

/// After so long without another change it is written.
const RESTS: Duration = Duration::from_millis(350);
/// So often it looks whether somebody else has written the file.
const LOOKS: Duration = Duration::from_millis(1_200);
/// So many films are looked at each time; with more of them they take turns.
const FILMS: usize = 100;
/// What the video says of the length of a file may be wrong by so many
/// seconds: not every program measures the same.
const SLACK: f64 = 0.25;

pub enum CutEvent {
    /// It is open, or cannot be opened.
    Open,
    /// It looks different now: who did it, and to which clips. `gone`: those
    /// that were deleted, not only taken back or put somewhere else.
    Changed { who: Arc<str>, clips: Vec<Id>, gone: Vec<Arc<Clip>> },
    /// An agent did this. Comes right before the video looks different.
    Act(Arc<Act>),
    /// Somebody else works on something now.
    Works,
    /// An agent does something that changes nothing.
    Does(Who, Does),
    /// There is more to see of this source, or its copy is further.
    Footage(Id),
    /// It was saved, or could not be; the text of its file has a mistake.
    Said,
}

/// What somebody has to know about its file. A click can help with each.
#[derive(Debug, Clone, PartialEq)]
pub enum FileTrouble {
    /// It cannot be written, and why.
    Unsaved(SharedString),
    /// Somebody wrote a text into it that cannot be used.
    Mistake(Wrong),
    /// It was taken away.
    Gone,
}

impl FileTrouble {
    pub fn short(&self) -> &'static str {
        match self {
            Self::Unsaved(_) => "Not saved",
            Self::Mistake(_) => "A mistake in its text",
            Self::Gone => "Its file is gone",
        }
    }

    /// All of it, with what a click does.
    pub fn long(&self) -> String {
        let end = |text: &str| text.trim_end_matches('.').to_string();
        match self {
            Self::Unsaved(why) => format!("{}. Click to try again.", end(why)),
            Self::Mistake(why) => {
                format!("{}. The video stays as it was. Click to see it.", end(&why.to_string()))
            }
            Self::Gone => "Somebody took it away. Click to write it again.".into(),
        }
    }
}

/// The clips somebody deleted with these commands, as they were. What a trim
/// or another clip took away is not among them.
pub(crate) fn deleted(done: &Done, was: &Video) -> Vec<Arc<Clip>> {
    const DELETE: [&str; 4] = ["clip_remove", "track_remove", "comp_remove", "source_remove"];
    let said = done.said.iter().filter(|s| DELETE.contains(&s.command));
    let gone: HashSet<&Id> = said.flat_map(|s| &s.gone).collect();
    if gone.is_empty() {
        return Vec::new();
    }
    let all = was.places().flat_map(|(_, p)| p.clips());
    all.map(|(_, c)| c).filter(|c| gone.contains(&c.id)).cloned().collect()
}

/// What commands have to know about the one who gives them.
#[derive(Debug, Clone, Default)]
pub struct Hands {
    pub playhead: i64,
    pub selection: Vec<Id>,
    /// The comp that is open.
    pub open: Option<Id>,
}

enum Stand {
    Opening,
    Open(Box<Store>),
    Shut(SharedString),
}

pub struct Cut {
    path: PathBuf,
    /// Its files are found from here on.
    base: PathBuf,
    copies: PathBuf,
    stand: Stand,
    footage: HashMap<Id, Footage>,
    /// What was looked up for commands, by the whole path in small letters.
    files: HashMap<String, Facts>,
    /// Waits, or writes.
    saves: Option<Task<()>>,
    /// Why it could not be saved.
    unsaved: Option<SharedString>,
    /// Its file was taken away.
    gone: bool,
    guests: Guests,
    _watch: Task<()>,
    _looks: Task<()>,
    _quits: Subscription,
}

/// Every video that is open somewhere.
#[derive(Default)]
struct Cuts(HashMap<String, WeakEntity<Cut>>);

impl Global for Cuts {}

impl EventEmitter<CutEvent> for Cut {}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The comps and the films that are in a comp, itself among them, however
/// deep.
pub(crate) fn made_of<'a>(video: &'a Video, id: &'a str) -> [Vec<&'a Id>; 2] {
    let (mut comps, mut films): (Vec<&Id>, Vec<&Id>) = Default::default();
    let mut next: Vec<&Id> = video.comp(id).map(|c| &c.id).into_iter().collect();
    while let Some(id) = next.pop() {
        let Some(comp) = video.comp(id).filter(|_| !comps.contains(&id)) else { continue };
        comps.push(id);
        for (_, c) in comp.place.clips() {
            films.extend(c.source().filter(|s| !films.contains(s)));
            next.extend(c.comp());
        }
    }
    [comps, films]
}

/// One name for one file, however it was written.
pub(crate) fn key(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let text = path.to_string_lossy();
    if cfg!(windows) { text.to_lowercase().replace('/', "\\") } else { text.into_owned() }
}

/// What commands see of the world.
struct Around<'a> {
    hands: &'a Hands,
    cut: &'a Cut,
}

impl World for Around<'_> {
    fn playhead(&self) -> i64 {
        self.hands.playhead
    }

    fn selection(&self) -> Vec<Id> {
        self.hands.selection.clone()
    }

    fn open(&self) -> Option<Id> {
        self.hands.open.clone()
    }

    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let there = self.cut.file_named(path);
        match self.cut.files.get(&key(&there)) {
            Some(facts) => Ok((footage::written(&self.cut.base, &there), *facts)),
            None if there.is_file() => Err(format!("{path} was not looked at yet")),
            None => Err(format!("There is no file {path}")),
        }
    }

    fn text(&self, path: &str) -> Result<String, String> {
        let there = self.cut.file_named(path);
        std::fs::read_to_string(there).map_err(|e| format!("{path} cannot be read: {}", plain(&e)))
    }
}

impl Cut {
    /// The video in this file: the one that is open already, or it is read
    /// now. `copies` is where the copies of its films are kept.
    pub fn open(path: &Path, copies: PathBuf, cx: &mut App) -> Entity<Self> {
        if let Some(open) = Self::there(path, cx) {
            return open;
        }
        let cut = cx.new(|cx| Self::new(path, copies, Stand::Opening, cx));
        cx.default_global::<Cuts>().0.insert(key(path), cut.downgrade());
        let (from, into) = (path.to_path_buf(), cut.read(cx).looks_into());
        let read = cx.background_spawn(async move { Store::open_with(&from, Some(into), now()) });
        cut.update(cx, |_, cx| {
            cx.spawn(async move |this, cx| {
                let read = read.await;
                let _ = this.update(cx, |this, cx| {
                    match read {
                        Ok((store, _)) => {
                            this.stand = Stand::Open(Box::new(store));
                            this.tend(cx);
                            this.save_soon(cx);
                        }
                        Err(why) => this.stand = Stand::Shut(why.to_string().into()),
                    }
                    cx.emit(CutEvent::Open);
                    cx.notify();
                });
            })
            .detach();
        });
        cut
    }

    /// A video that is not on the disk yet; it is written with the first change.
    pub fn fresh(path: &Path, video: Video, copies: PathBuf, cx: &mut App) -> Entity<Self> {
        let store = Box::new(Store::create(path, video, now()));
        let cut = cx.new(|cx| Self::new(path, copies, Stand::Open(store), cx));
        cx.default_global::<Cuts>().0.insert(key(path), cut.downgrade());
        cut.update(cx, |this, cx| {
            let into = this.looks_into();
            if let Some(store) = this.store_mut() {
                store.look_into(into);
            }
            this.tend(cx);
            this.save_soon(cx);
        });
        cut
    }

    /// The one that is open already.
    pub fn there(path: &Path, cx: &mut App) -> Option<Entity<Self>> {
        cx.default_global::<Cuts>().0.get(&key(path))?.upgrade()
    }

    fn new(path: &Path, copies: PathBuf, stand: Stand, cx: &mut Context<Self>) -> Self {
        let told = copies::watch();
        let watch = cx.spawn(async move |this, cx| {
            while let Ok((job, state)) = told.recv().await {
                if this.update(cx, |this, cx| this.further(&job, &state, cx)).is_err() {
                    return;
                }
            }
        });
        let looks = cx.spawn(async move |this, cx| {
            for turn in 0.. {
                cx.background_executor().timer(LOOKS).await;
                let look = |this: &Self, _: &App| {
                    Some((this.store()?.peek(), this.films(turn), this.path.clone()))
                };
                let Ok(look) = this.read_with(cx, look) else { return };
                let Some((peek, films, path)) = look else { continue };
                let stamp = |(id, path): (Id, PathBuf)| (id, footage::stamp(&path), path);
                let seen = async move { (peek.run(), films.into_iter().map(stamp).collect()) };
                let (seen, films) = cx.background_spawn(seen).await;
                let told = this.update(cx, |this, cx| {
                    // It got another name in the meantime.
                    if this.path == path {
                        this.outside(seen, cx);
                    }
                    this.watched(films, cx);
                });
                if told.is_err() {
                    return;
                }
            }
        });
        // The last changes are written before it is let go, and before the
        // app ends.
        cx.on_release(|this, _| this.save_the_rest()).detach();
        let quits = cx.on_app_quit(|this, _| {
            this.save_the_rest();
            async {}
        });
        Self {
            base: path.parent().unwrap_or(path).to_path_buf(),
            path: path.into(),
            copies,
            stand,
            footage: HashMap::new(),
            files: HashMap::new(),
            saves: None,
            unsaved: None,
            gone: false,
            guests: Guests::default(),
            _watch: watch,
            _looks: looks,
            _quits: quits,
        }
    }

    /// Writes at once what is not on the disk yet. For those who go now.
    pub fn save_the_rest(&mut self) {
        if let Stand::Open(store) = &mut self.stand
            && !store.is_saved()
        {
            let _ = store.save(now());
        }
    }

    // ------------------------------------------------------- what it is

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn copies(&self) -> &Path {
        &self.copies
    }

    /// The folder of its project. The copies lie in there; a video that
    /// belongs to none has only its own.
    pub fn root(&self) -> &Path {
        let inside = self.copies.ends_with(".bhippi/cache/video");
        let project = inside.then(|| self.copies.ancestors().nth(3)).flatten();
        project.unwrap_or(&self.base)
    }

    pub fn is_open(&self) -> bool {
        matches!(self.stand, Stand::Open(_))
    }

    /// Why it cannot be opened.
    pub fn shut(&self) -> Option<&SharedString> {
        match &self.stand {
            Stand::Shut(why) => Some(why),
            _ => None,
        }
    }

    fn store(&self) -> Option<&Store> {
        match &self.stand {
            Stand::Open(store) => Some(store),
            _ => None,
        }
    }

    fn store_mut(&mut self) -> Option<&mut Store> {
        match &mut self.stand {
            Stand::Open(store) => Some(store),
            _ => None,
        }
    }

    /// As it is now. An empty one until it is open.
    pub fn video(&self) -> &Arc<Video> {
        static NONE: LazyLock<Arc<Video>> = LazyLock::new(Arc::default);
        self.store().map_or(&NONE, |s| s.video())
    }

    pub fn history(&self) -> Option<&History> {
        self.store().map(Store::history)
    }

    pub fn is_saved(&self) -> bool {
        self.unsaved.is_none() && self.store().is_none_or(Store::is_saved)
    }

    pub fn trouble(&self) -> Option<FileTrouble> {
        if let Some(why) = &self.unsaved {
            return Some(FileTrouble::Unsaved(why.clone()));
        }
        if let Some(wrong) = self.store().and_then(Store::wrong) {
            return Some(FileTrouble::Mistake(wrong.clone()));
        }
        self.gone.then_some(FileTrouble::Gone)
    }

    /// Its text has a mistake, and nobody knows a version without one.
    pub fn is_blank(&self) -> bool {
        self.store().is_some_and(Store::is_blank)
    }

    /// The text in its file, when that is of no use.
    pub fn unread(&self) -> Option<&Unread> {
        self.store()?.unread()
    }

    /// What was typed into its text and still has a mistake.
    pub fn draft(&self) -> Option<&Draft> {
        self.store()?.draft()
    }

    /// This is typed now and has a mistake: it is kept until it is right.
    pub fn keep_draft(&mut self, draft: Option<Draft>, cx: &mut Context<Self>) {
        if let Some(store) = self.store_mut() {
            store.keep_draft(draft);
            if !store.is_saved() {
                self.save_soon(cx);
            }
        }
    }

    /// Its file is written once more, whatever is in it now.
    pub fn write_again(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = self.store_mut() {
            store.write_again();
            self.save_soon(cx);
        }
    }

    /// Somebody has put this text of its file right here.
    pub fn mended(&mut self, text: &Arc<str>, cx: &mut Context<Self>) {
        if let Some(store) = self.store_mut() {
            store.mended(text);
            self.save_soon(cx);
        }
    }

    pub fn footage(&self, source: &str) -> Option<&Footage> {
        self.footage.get(source)
    }

    /// The sources whose files are not there, and those whose files cannot be
    /// used, as far as any clip shows them.
    pub fn lost(&self) -> [Vec<Id>; 2] {
        let mut out: [Vec<Id>; 2] = Default::default();
        for s in &self.video().sources {
            let Some(f) = self.footage.get(&s.id).filter(|f| f.used) else { continue };
            if f.missing {
                out[0].push(s.id.clone());
            } else if f.why().is_some() {
                out[1].push(s.id.clone());
            }
        }
        out
    }

    /// How far its copies are together, and of how many films. None: nothing
    /// is being made.
    pub fn copying(&self) -> Option<(f32, usize)> {
        let parts: Vec<f32> = self.footage.values().filter_map(|f| f.copying).collect();
        let all = parts.len();
        (all > 0).then(|| (parts.iter().sum::<f32>() / all as f32, all))
    }

    // -------------------------------------------------------- changing it

    /// Does what the commands say, as one step of this person or agent.
    /// `join`: steps with the same name right after each other are one.
    pub fn run(
        &mut self,
        who: &Who,
        hands: &Hands,
        text: &str,
        join: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Done, CommandError> {
        if !self.is_open() {
            return Err(self.not_open());
        }
        // The world looks at this cut, and the history is a part of it.
        let Stand::Open(mut store) = std::mem::replace(&mut self.stand, Stand::Opening) else {
            return Err(self.not_open());
        };
        let was = store.video().clone();
        let around = Around { hands, cut: self };
        let done = store.history_mut().run(who, &around, text, join, now());
        self.stand = Stand::Open(store);
        let done = done?;
        if !Arc::ptr_eq(&was, self.video()) {
            let clips: Vec<Id> = done.said.iter().flat_map(|s| s.clips.iter().cloned()).collect();
            self.shown_to(who, &done.label, done.said.clone(), &clips, &was, cx);
            self.changed(who, clips, deleted(&done, &was), cx);
        }
        Ok(done)
    }

    /// What it would look like after these commands. Nothing is kept.
    pub fn try_out(&self, hands: &Hands, text: &str) -> Result<Done, CommandError> {
        bhippi_video::run(self.video(), &Around { hands, cut: self }, text)
    }

    /// Takes back somebody's own last step.
    pub fn undo(
        &mut self,
        who: &Who,
        cx: &mut Context<Self>,
    ) -> Result<Option<Moved>, CommandError> {
        self.moves(who, cx, |h| h.undo(who, now()))
    }

    pub fn redo(
        &mut self,
        who: &Who,
        cx: &mut Context<Self>,
    ) -> Result<Option<Moved>, CommandError> {
        self.moves(who, cx, |h| h.redo(who, now()))
    }

    /// Takes back these steps and nothing else.
    pub fn undo_steps(
        &mut self,
        steps: &[StepId],
        who: &Who,
        cx: &mut Context<Self>,
    ) -> Result<Option<Moved>, CommandError> {
        self.moves(who, cx, |h| h.undo_steps(steps, who, now()))
    }

    /// Goes to how it was after a step. What comes next begins there.
    pub fn go(
        &mut self,
        step: StepId,
        who: &Who,
        cx: &mut Context<Self>,
    ) -> Result<Option<Moved>, CommandError> {
        self.moves(who, cx, |h| h.go(step).map(Some))
    }

    /// How it was after a step.
    pub fn at(&mut self, step: StepId) -> Option<Arc<Video>> {
        self.store_mut()?.history_mut().at(step)
    }

    /// The video as it was typed here. `base`: the step and the video it was
    /// typed from; what others did since then stays. What is typed without a
    /// pause is one step.
    pub fn typed(
        &mut self,
        base: (StepId, &Arc<Video>),
        video: Video,
        cx: &mut Context<Self>,
    ) -> Result<Option<Moved>, CommandError> {
        let you = Who::you();
        if let Some(store) = self.store_mut().filter(|s| s.is_blank()) {
            let moved = store.begin(video, now());
            self.changed(&you, moved.clips.clone(), Vec::new(), cx);
            return Ok(Some(moved));
        }
        self.moves(&you, cx, |h| h.typed(&you, base, video, Some("text"), now()))
    }

    fn moves(
        &mut self,
        who: &Who,
        cx: &mut Context<Self>,
        go: impl FnOnce(&mut History) -> Result<Option<Moved>, CommandError>,
    ) -> Result<Option<Moved>, CommandError> {
        if !self.is_open() {
            return Err(self.not_open());
        }
        let Some(store) = self.store_mut() else { return Ok(None) };
        let was = store.video().clone();
        let moved = go(store.history_mut())?;
        if let Some(moved) = &moved {
            let clips = moved.clips.clone();
            self.shown_to(who, &moved.label, Vec::new(), &clips, &was, cx);
            self.changed(who, clips, Vec::new(), cx);
        }
        Ok(moved)
    }

    fn not_open(&self) -> CommandError {
        CommandError {
            code: "not_open",
            location: self.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            message: "The video is not open yet.".into(),
            did_you_mean: Vec::new(),
            fix: "Try again in a moment.".into(),
        }
    }

    fn changed(&mut self, who: &Who, clips: Vec<Id>, gone: Vec<Arc<Clip>>, cx: &mut Context<Self>) {
        if *who == Who::you() {
            self.touch(&clips);
        }
        self.tend(cx);
        self.save_soon(cx);
        cx.emit(CutEvent::Changed { who: who.key.clone(), clips, gone });
        cx.notify();
    }

    // --------------------------------------------------------- its file

    fn save_soon(&mut self, cx: &mut Context<Self>) {
        if self.saves.is_some() {
            return;
        }
        self.saves = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RESTS).await;
                let job = this.update(cx, |this, _| this.store_mut().and_then(Store::job));
                let Ok(Some(job)) = job else { break };
                let written = cx.background_spawn(async move { job.run() }).await;
                let more = this.update(cx, |this, cx| {
                    let Some(store) = this.store_mut() else { return false };
                    let done = store.done(written);
                    let more = done.is_ok() && !store.is_saved();
                    let told = done.err().map(|why| SharedString::from(why.to_string()));
                    this.gone &= told.is_some();
                    this.unsaved = told;
                    cx.emit(CutEvent::Said);
                    cx.notify();
                    more
                });
                if !more.unwrap_or(false) {
                    break;
                }
            }
            let _ = this.update(cx, |this, _| this.saves = None);
        }));
    }

    /// Somebody may have written the file.
    fn outside(&mut self, seen: Seen, cx: &mut Context<Self>) {
        let was = self.trouble();
        let Some(store) = self.store_mut() else { return };
        let look = store.seen(seen, now());
        // It may be another text with the same mistake.
        let unread = matches!(look, Look::Broken(_) | Look::Refused(_));
        match look {
            Look::Changed(moved) => {
                self.gone = false;
                self.changed(&Who::text(), moved.clips, Vec::new(), cx);
            }
            Look::Gone => self.gone = true,
            Look::Same => {
                // It could not be written before: once more.
                if self.unsaved.is_some() {
                    self.save_soon(cx);
                }
            }
            _ => self.gone = false,
        }
        if unread || self.trouble() != was {
            cx.emit(CutEvent::Said);
            cx.notify();
        }
    }

    // -------------------------------------------------------- its films

    /// Looks into files that a text names. It waits, so it is for another
    /// thread.
    pub fn looks_into(&self) -> Arc<LookInto> {
        footage::looks_into(&self.base, &self.copies)
    }

    /// What is in a file that was looked into.
    pub fn facts(&self, path: &Path) -> Option<Facts> {
        let there = footage::there(&self.base, &path.to_string_lossy());
        self.files.get(&key(&there)).copied()
    }

    /// Looks into these files, so that commands can name them. Says for each
    /// that could not be read why.
    pub fn know(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Vec<(PathBuf, String)>> {
        let mut new: Vec<PathBuf> = Vec::new();
        for path in paths {
            let path = footage::there(&self.base, &path.to_string_lossy());
            // The others may have changed since.
            if !self.watches(&path) && !new.contains(&path) {
                new.push(path);
            }
        }
        let copies = self.copies.clone();
        cx.spawn(async move |this, cx| {
            let all: Vec<_> = new
                .into_iter()
                .map(|path| {
                    let look = footage::facts(path.clone(), copies.clone());
                    (path, cx.background_spawn(look))
                })
                .collect();
            let mut bad = Vec::new();
            for (path, look) in all {
                match look.await {
                    Ok(facts) => {
                        let put = |this: &mut Self, _: &mut Context<Self>| {
                            this.files.insert(key(&path), facts);
                        };
                        let _ = this.update(cx, put);
                    }
                    Err(why) => {
                        let drop = |this: &mut Self, _: &mut Context<Self>| {
                            this.files.remove(&key(&path));
                        };
                        let _ = this.update(cx, drop);
                        bad.push((path, why));
                    }
                }
            }
            bad
        })
    }

    /// It is a file of the video, so what is known of it is always right.
    pub fn watches(&self, path: &Path) -> bool {
        let path = key(&footage::there(&self.base, &path.to_string_lossy()));
        self.footage.values().any(|f| !f.missing && f.why().is_none() && key(&f.path) == path)
    }

    /// Looks for the files that are missing in this folder, and uses those it
    /// finds from now on, as one step. Says whose they were.
    pub fn find_lost(&mut self, folder: PathBuf, cx: &mut Context<Self>) -> Task<Vec<Id>> {
        let video = self.video().clone();
        let [gone, _] = self.lost();
        let lost = gone.into_iter().filter_map(|id| {
            let (was, facts) = (self.footage.get(&id)?.path.clone(), video.source(&id)?.facts);
            Some(Lost { id, was, facts })
        });
        let looks = lost::search(folder, self.copies.clone(), lost.collect());
        let looks = cx.background_spawn(looks);
        cx.spawn(async move |this, cx| {
            let found = looks.await;
            let used = this.update(cx, |this, cx| {
                for (_, path, facts) in &found {
                    this.files.insert(key(path), *facts);
                }
                let all: Vec<_> = found.into_iter().map(|(id, path, _)| (id, path)).collect();
                if this.relink(&all, cx).is_ok() {
                    return all.into_iter().map(|(id, _)| id).collect();
                }
                // One of them does not fit: the others do.
                let one = |a: &(Id, PathBuf)| this.relink(std::slice::from_ref(a), cx).is_ok();
                all.into_iter().filter(one).map(|(id, _)| id).collect()
            });
            used.unwrap_or_default()
        })
    }

    /// These sources come from these files from now on, which somebody has
    /// looked into.
    pub fn relink(
        &mut self,
        all: &[(Id, PathBuf)],
        cx: &mut Context<Self>,
    ) -> Result<(), CommandError> {
        if all.is_empty() {
            return Ok(());
        }
        let one = |(id, path): &(Id, PathBuf)| relink(id, &footage::written(&self.base, path));
        let text: String = all.iter().map(one).collect();
        self.run(&Who::you(), &Hands::default(), &text, None, cx).map(|_| ())
    }

    /// Cares for the copies of all its films: those that are new, and those
    /// that are used now and were not before.
    fn tend(&mut self, cx: &mut Context<Self>) {
        let video = self.video().clone();
        let mut there: HashSet<&Id> = HashSet::new();
        let mut look: Vec<(Id, PathBuf)> = Vec::new();
        for s in &video.sources {
            let Origin::File(file) = &s.origin else { continue };
            there.insert(&s.id);
            let path = footage::there(&self.base, file);
            self.files.entry(key(&path)).or_insert(s.facts);
            if self.footage.get(&s.id).is_none_or(|f| f.path != path) {
                self.footage.insert(s.id.clone(), Footage::new(path.clone()));
                look.push((s.id.clone(), path));
            }
        }
        self.footage.retain(|id, _| there.contains(id));
        if self.footage.values().any(|f| !f.used) {
            let clips = video.places().flat_map(|(_, p)| p.clips());
            let used: HashSet<&Id> = clips.filter_map(|(_, c)| c.source()).collect();
            for (id, f) in &mut self.footage {
                if !f.used && used.contains(id) {
                    f.used = true;
                    look.retain(|(l, _)| l != id);
                    look.push((id.clone(), f.path.clone()));
                }
            }
        }
        for (id, path) in look {
            self.find(id, path, cx);
        }
    }

    fn find(&mut self, id: Id, path: PathBuf, cx: &mut Context<Self>) {
        let whole = self.footage.get(&id).is_some_and(|f| f.used);
        let (copies, from) = (self.copies.clone(), path.clone());
        let found = cx.background_spawn(async move { footage::find(from, copies, whole) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                let Some(f) = this.footage.get_mut(&id).filter(|f| f.path == path) else { return };
                let facts = match &found.state {
                    Some(State::Done(facts)) => Some(footage::known(facts)),
                    _ => None,
                };
                f.found(found);
                if let Some(facts) = facts {
                    this.correct(&id, facts, SLACK, cx);
                }
                cx.emit(CutEvent::Footage(id));
                cx.notify();
            });
        })
        .detach();
    }

    /// The files to be looked at this time.
    fn films(&self, turn: usize) -> Vec<(Id, PathBuf)> {
        let turns = self.footage.len().div_ceil(FILMS).max(1);
        let now = self.footage.iter().skip(turn % turns).step_by(turns);
        now.map(|(id, f)| (id.clone(), f.path.clone())).collect()
    }

    /// How they are right now.
    fn watched(&mut self, films: Vec<(Id, Stamp, PathBuf)>, cx: &mut Context<Self>) {
        for (id, now, path) in films {
            let film = self.footage.get_mut(&id).filter(|f| f.path == path);
            if film.is_some_and(|f| f.sees(now)) {
                self.renew(id, path, cx);
            }
        }
    }

    /// It could not be used before; perhaps it can be now.
    pub fn look_again(&mut self, id: &Id, cx: &mut Context<Self>) {
        if let Some(path) = self.footage.get(id).map(|f| f.path.clone()) {
            self.renew(id.clone(), path, cx);
        }
    }

    /// This file is another one now, was taken away, or has come back.
    fn renew(&mut self, id: Id, path: PathBuf, cx: &mut Context<Self>) {
        let Some(f) = self.footage.get_mut(&id) else { return };
        f.renew();
        if f.missing {
            cx.emit(CutEvent::Footage(id));
            cx.notify();
            return;
        }
        copies::forget(&path, &self.copies);
        let look = cx.background_spawn(footage::facts(path.clone(), self.copies.clone()));
        cx.spawn(async move |this, cx| {
            let facts = look.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(facts) = facts {
                    let frame = 1.0 / this.video().rate.per_second();
                    this.correct(&id, facts, frame, cx);
                }
                this.find(id, path, cx);
            });
        })
        .detach();
    }

    /// What is in a file. When the video says something else of it, that is
    /// put right, as a step one can see in the history.
    fn correct(&mut self, id: &Id, facts: Facts, slack: f64, cx: &mut Context<Self>) {
        let Some(f) = self.footage.get_mut(id) else { return };
        f.unfit = None;
        self.files.insert(key(&f.path), facts);
        let Some(source) = self.video().source(id) else { return };
        let Origin::File(file) = &source.origin else { return };
        if !footage::differs(&source.facts, &facts, slack) {
            return;
        }
        let text = relink(id, file);
        if let Err(why) = self.run(&Who::text(), &Hands::default(), &text, None, cx)
            && let Some(f) = self.footage.get_mut(id)
        {
            f.unfit = Some(why.message.as_str().into());
        }
    }

    /// Something is further. It may be one of ours.
    fn further(&mut self, job: &Job, state: &State, cx: &mut Context<Self>) {
        if job.copies != self.copies {
            return;
        }
        let mut told = Vec::new();
        for (id, f) in self.footage.iter_mut().filter(|(_, f)| f.path == job.path) {
            let more = f.hear(job.kind, state);
            told.push((id.clone(), more));
        }
        for (id, more) in told {
            if let State::Done(facts) = state {
                self.correct(&id, footage::known(facts), SLACK, cx);
            }
            if more {
                self.read(id.clone(), cx);
            }
            cx.emit(CutEvent::Footage(id));
            cx.notify();
        }
    }

    /// Takes what there is of its copies by now.
    fn read(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(f) = self.footage.get(&id) else { return };
        let (path, copies) = (f.path.clone(), self.copies.clone());
        let from = path.clone();
        let reel = cx.background_spawn(async move { footage::read(&from, &copies) });
        cx.spawn(async move |this, cx| {
            let reel = reel.await;
            let _ = this.update(cx, |this, cx| {
                let Some(f) = this.footage.get_mut(&id).filter(|f| f.path == path) else { return };
                f.reel = reel;
                cx.emit(CutEvent::Footage(id));
                cx.notify();
            });
        })
        .detach();
    }
}

/// The command that says from which file a source comes.
fn relink(id: &Id, file: &str) -> String {
    let mut text = format!("source_relink {} file=", name(id));
    quote(&mut text, file);
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_video::{NoWorld, Rate};

    /// A video after these commands, and what the last of them deleted.
    fn after(all: &[&str]) -> (Arc<Video>, Vec<String>) {
        let mut video = Arc::new(Video::new("t", [1920, 1080], Rate::USUAL));
        let mut gone = Vec::new();
        for text in all {
            let done = bhippi_video::run(&video, &NoWorld, text).unwrap_or_else(|e| panic!("{e}"));
            gone = deleted(&done, &video).iter().map(|c| c.id.to_string()).collect();
            video = done.video;
        }
        gone.sort();
        (video, gone)
    }

    #[test]
    fn only_what_somebody_deletes_counts_as_deleted() {
        let two =
            ["title_add ONE id=one at=0 length=60f", "title_add TWO id=two at=60f length=60f"];
        let gone = |last: &str| after(&[two[0], two[1], last]).1;
        assert_eq!(gone("clip_remove one"), ["one"]);
        assert_eq!(gone("clip_remove [one, two]"), ["one", "two"]);
        assert_eq!(gone("track_remove titles"), ["one", "two"]);
        // Another clip takes the place of it, or an end is pulled over it.
        let (video, none) = after(&[two[0], two[1], "clip_move one to=60f over=true"]);
        assert!(video.clip("two").is_none() && none.is_empty(), "{none:?}");
        assert!(gone("clip_trim one length=30f").is_empty());
        // It lives in a comp now.
        let (video, none) = after(&[two[0], two[1], "comp_make name=Both clip=[one, two]"]);
        assert!(video.comps.len() == 1 && none.is_empty(), "{none:?}");
    }

    #[test]
    fn a_comp_is_made_of_all_that_is_in_it() {
        let one = ["title_add ONE id=one at=0 length=60f", "comp_make name=Inner clip=one"];
        let (video, _) = after(&one);
        let (_, inner) = video.main.clips().find(|(_, c)| c.comp().is_some()).unwrap();
        let outer = format!("comp_make name=Outer clip={}", inner.id);
        let (video, _) = after(&[one[0], one[1], &outer]);
        let named = |name: &str| video.comps.iter().find(|c| c.name == name).unwrap();
        let (inner, outer) = (&named("Inner").id, &named("Outer").id);
        assert_eq!(made_of(&video, outer), [vec![outer, inner], vec![]]);
        assert_eq!(made_of(&video, inner), [vec![inner], vec![]]);
        assert!(made_of(&video, "nobody").iter().all(|all| all.is_empty()));
    }
}
