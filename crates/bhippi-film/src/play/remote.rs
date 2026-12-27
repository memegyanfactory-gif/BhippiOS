//! A player in a process of its own. When a film kills it, it is started
//! again and stands where it was; a film that does so twice is not opened a
//! third time. A video goes on without the file that did it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bhippi_video::doc::Video;
use bhippi_video::file;
use bhippi_video::patch::Patch;

use crate::host::{Heard, Host, Program, Word};
use crate::talk::{Ask, Said, Say, Trouble, line};

/// A video may take the player down so often, when nobody knows why.
const DEATHS: u32 = 2;
/// Deaths so long ago do not count any more.
const LONG: Duration = Duration::from_secs(120);

pub struct Remote {
    host: Arc<Mutex<Option<Host<Out>>>>,
    kept: Arc<Mutex<Kept>>,
}

/// What it has to be told when it starts again.
struct Kept {
    /// The number of the last one that was opened.
    number: u64,
    what: What,
    /// So often this one took it down, and when that was.
    deaths: u32,
    died: Option<Instant>,
    /// Once too often.
    off: bool,
    at: i64,
    rest: Vec<Ask>,
}

enum What {
    Nothing,
    Film(PathBuf, Option<PathBuf>),
    Video(Box<Whole>),
}

/// A video, and what the player knows of it.
struct Whole {
    now: Arc<Video>,
    base: PathBuf,
    copies: Option<PathBuf>,
    comp: Option<String>,
    /// As it was told, and in how many changes since it was opened.
    text: String,
    version: u64,
    /// These files took it down.
    without: Vec<PathBuf>,
    /// These are being read.
    reads: Vec<PathBuf>,
}

/// What goes to the player, in its order. A video becomes text when its turn
/// comes: whoever changed it does not wait for that, and of several changes
/// that wait only the last one is told.
enum Out {
    Ask(Ask),
    /// All of the video.
    Video(Arc<Mutex<Kept>>),
    /// What is different by now, in the one with this number.
    Change(Arc<Mutex<Kept>>, u64),
}

impl Word for Out {
    fn replaces(&self, before: &Self) -> bool {
        use Ask::{Room, Seek, Volume};
        match (self, before) {
            (Out::Ask(a), Out::Ask(b)) => matches!(
                (a, b),
                (Seek { .. }, Seek { .. })
                    | (Room { .. }, Room { .. })
                    | (Volume { .. }, Volume { .. })
            ),
            (Out::Change(_, a), Out::Change(_, b)) => a == b,
            // All of it, as it is when it is told.
            (Out::Video(_), Out::Video(_) | Out::Change(..)) => true,
            _ => false,
        }
    }

    fn line(self) -> String {
        let ask = match self {
            Out::Ask(ask) => Some(ask),
            Out::Video(k) => locked(&k).whole(),
            Out::Change(k, number) => changed(&k, number),
        };
        ask.map_or(String::new(), |a| line(&a))
    }
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    /// `hear` is called by a thread of its own.
    pub fn start(program: Program, mut hear: impl FnMut(Said) + Send + 'static) -> Self {
        let kept = Arc::new(Mutex::new(Kept::new()));
        let host = Arc::new(Mutex::new(None));
        let (own, to) = (Arc::downgrade(&kept), Arc::downgrade(&host));
        let begun = Host::start(program, move |heard| {
            let (Some(kept), Some(host)) = (own.upgrade(), to.upgrade()) else { return };
            let own = Self { host, kept };
            match heard {
                Heard::Begun { again: false } => {}
                Heard::Begun { again: true } => own.again(&mut hear),
                Heard::Said(said) => {
                    let said: Said = said;
                    if own.heard(&said) {
                        hear(said);
                    }
                }
                Heard::Lost(why) => {
                    let film = locked(&own.kept).number;
                    let error = Trouble {
                        code: "player_lost".into(),
                        message: format!("The video player does not run. {why}"),
                        fix: "Open the video once more. If that does not help, start Bhippi again."
                            .into(),
                    };
                    hear(Said { film, say: Say::Failed { error } });
                }
            }
        });
        *locked(&host) = Some(begun);
        Self { host, kept }
    }

    /// Never waits.
    pub fn ask(&self, ask: Ask) {
        locked(&self.kept).note(&ask);
        self.say(Out::Ask(ask));
    }

    /// Opens a video that is being made. The paths in it begin at `base`;
    /// `film` is a number for it, `comp` the one of its comps that is seen.
    pub fn video(
        &self,
        film: u64,
        video: Arc<Video>,
        (base, copies): (&Path, Option<&Path>),
        comp: Option<&str>,
        at: i64,
    ) {
        let whole = Whole {
            now: video,
            base: base.into(),
            copies: copies.map(Path::to_path_buf),
            comp: comp.map(str::to_string),
            text: String::new(),
            version: 0,
            without: Vec::new(),
            reads: Vec::new(),
        };
        locked(&self.kept).opened(film, at, What::Video(Box::new(whole)));
        self.say(Out::Video(self.kept.clone()));
    }

    /// The video looks like this now.
    pub fn change(&self, video: Arc<Video>) {
        let mut k = locked(&self.kept);
        let (number, off) = (k.number, k.off);
        let What::Video(w) = &mut k.what else { return };
        w.now = video;
        // What took the player down may be gone by now.
        k.off = false;
        drop(k);
        let own = self.kept.clone();
        self.say(if off { Out::Video(own) } else { Out::Change(own, number) });
    }

    fn say(&self, out: Out) {
        if let Some(host) = &*locked(&self.host) {
            host.say(out);
        }
    }

    /// Notes what it says. Whether others are to hear it too.
    fn heard(&self, said: &Said) -> bool {
        let mut k = locked(&self.kept);
        if said.film != k.number {
            // Of the one that was there before.
            return true;
        }
        match &said.say {
            Say::Shown(s) => k.at = s.at,
            Say::Playing { at, .. } | Say::Heard { at, .. } => k.at = *at,
            Say::Reads { files } => {
                if let What::Video(w) = &mut k.what {
                    w.reads.clone_from(files);
                }
                return false;
            }
            Say::Behind => {
                drop(k);
                self.say(Out::Video(self.kept.clone()));
                return false;
            }
            _ => {}
        }
        true
    }

    /// It died and runs again.
    fn again(&self, hear: &mut impl FnMut(Said)) {
        let mut k = locked(&self.kept);
        k.died();
        let (number, at, off) = (k.number, k.at, k.off);
        k.rest.iter().for_each(|a| self.say(Out::Ask(a.clone())));
        let (open, fix) = match &k.what {
            What::Nothing => return,
            What::Film(path, copies) => {
                let (path, copies) = (path.clone(), copies.clone());
                let fix = "It may be damaged. Converting it to MP4 usually helps.";
                (Out::Ask(Ask::Open { film: number, path, copies, at }), fix)
            }
            What::Video(_) => (
                Out::Video(self.kept.clone()),
                "Take back the last change, then it is tried again.",
            ),
        };
        drop(k);
        if off {
            let (code, message) = ("player_died".into(), "This video stops the player.".into());
            let error = Trouble { code, message, fix: fix.into() };
            return hear(Said { film: number, say: Say::Failed { error } });
        }
        // It does not play on by itself: that may be what killed it.
        hear(Said { film: number, say: Say::Playing { on: false, at } });
        self.say(open);
    }
}

/// What the player has to change to have it as it is now.
fn changed(kept: &Mutex<Kept>, number: u64) -> Option<Ask> {
    let mut k = locked(kept);
    if k.number != number {
        return None;
    }
    let What::Video(w) = &mut k.what else { return None };
    let (now, old) = (w.now.clone(), std::mem::take(&mut w.text));
    // Whoever changes it once more does not wait for this.
    drop(k);
    let text = file::write(&now);
    let patch = Patch::between(&old, &text);
    let mut k = locked(kept);
    let same = k.number == number;
    let What::Video(w) = &mut k.what else { return None };
    if !same {
        return None;
    }
    w.text = text;
    if patch.is_empty() {
        return None;
    }
    w.version += 1;
    let (version, mut json) = (w.version, String::new());
    patch.write(&mut json);
    Some(Ask::Change { version, patch: json })
}

impl Kept {
    fn new() -> Self {
        let what = What::Nothing;
        Self { number: 0, what, deaths: 0, died: None, off: false, at: 0, rest: Vec::new() }
    }

    fn opened(&mut self, number: u64, at: i64, what: What) {
        (self.number, self.at, self.what) = (number, at, what);
        (self.deaths, self.died, self.off) = (0, None, false);
        // It belongs to the one before.
        self.rest.retain(|a| !matches!(a, Ask::Round { .. }));
    }

    /// All of the video, and the player knows it from then on.
    fn whole(&mut self) -> Option<Ask> {
        let (film, at) = (self.number, self.at);
        let What::Video(w) = &mut self.what else { return None };
        (w.text, w.version) = (file::write(&w.now), 0);
        w.reads.clear();
        Some(Ask::Video {
            film,
            text: w.text.clone(),
            base: w.base.clone(),
            copies: w.copies.clone(),
            comp: w.comp.clone(),
            at,
            without: w.without.clone(),
        })
    }

    /// It took the player down. Is it to be opened once more?
    fn died(&mut self) {
        if self.died.is_some_and(|t| t.elapsed() > LONG) {
            self.deaths = 0;
        }
        self.died = Some(Instant::now());
        let most = match &mut self.what {
            What::Nothing => return,
            What::Film(..) => 1,
            // One of those that were being read did it. They are still seen
            // from their copies.
            What::Video(w) if !w.reads.is_empty() => return w.without.append(&mut w.reads),
            What::Video(_) => DEATHS,
        };
        self.deaths += 1;
        self.off = self.deaths > most;
    }

    fn note(&mut self, ask: &Ask) {
        match ask {
            Ask::Open { film, path, copies, at } => {
                self.opened(*film, *at, What::Film(path.clone(), copies.clone()));
            }
            Ask::Close | Ask::Quit => self.what = What::Nothing,
            Ask::Seek { at, .. } => self.at = *at,
            Ask::Comp { comp, at } => {
                self.at = *at;
                if let What::Video(w) = &mut self.what {
                    w.comp.clone_from(comp);
                }
            }
            Ask::Files { path: Some(path) } => {
                // Another one by now: it gets another chance.
                if let What::Video(w) = &mut self.what {
                    w.without.retain(|p| p != path);
                }
            }
            Ask::Room { .. } | Ask::Volume { .. } | Ask::Speed { .. } | Ask::Round { .. } => {
                let same = |a: &Ask| std::mem::discriminant(a) == std::mem::discriminant(ask);
                self.rest.retain(|a| !same(a));
                self.rest.push(ask.clone());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use bhippi_video::time::Rate;

    use super::*;

    fn video(name: &str) -> Arc<Video> {
        Arc::new(Video::new(name, [64, 64], Rate::USUAL))
    }

    fn whole(k: &Arc<Mutex<Kept>>) -> Option<(String, Vec<PathBuf>)> {
        match locked(k).whole() {
            Some(Ask::Video { text, without, .. }) => Some((text, without)),
            None => None,
            _ => panic!("something else"),
        }
    }

    #[test]
    fn changes_are_told_once_and_from_what_is_known() {
        let host = Arc::new(Mutex::new(None));
        let own = Remote { host, kept: Arc::new(Mutex::new(Kept::new())) };
        own.video(7, video("one"), (Path::new("x"), None), None, 5);
        let mut text = whole(&own.kept).unwrap().0;
        for (version, name) in [(1, "two"), (2, "three")] {
            own.change(video("not told"));
            own.change(video(name));
            let Some(Ask::Change { version: v, patch }) = changed(&own.kept, 7) else { panic!() };
            assert_eq!(v, version);
            let patch = Patch::read(&bhippi_video::json::read(&patch).unwrap()).unwrap();
            text = patch.apply(&text).unwrap();
            assert_eq!(text, file::write(&video(name)));
            assert_eq!(changed(&own.kept, 7), None, "it is known by now");
        }
        // Another one is open: nothing of this one is told any more.
        own.video(8, video("four"), (Path::new("x"), None), None, 0);
        assert_eq!(changed(&own.kept, 7), None);
    }

    #[test]
    fn it_is_given_up_and_tried_again() {
        let host = Arc::new(Mutex::new(None));
        let own = Remote { host, kept: Arc::new(Mutex::new(Kept::new())) };
        own.video(1, video("one"), (Path::new("x"), None), None, 0);
        // The file that was being read is left out, as often as that happens.
        for name in ["a.mp4", "b.mp4", "c.mp4", "d.mp4"] {
            let files = vec![PathBuf::from(name)];
            assert!(!own.heard(&Said { film: 1, say: Say::Reads { files } }));
            locked(&own.kept).died();
        }
        assert!(!locked(&own.kept).off);
        assert_eq!(whole(&own.kept).unwrap().1.len(), 4);
        own.ask(Ask::Files { path: Some("b.mp4".into()) });
        assert_eq!(whole(&own.kept).unwrap().1.len(), 3);
        // Nobody knows why: not for ever.
        let died = || {
            locked(&own.kept).died();
            locked(&own.kept).off
        };
        assert_eq!([died(), died(), died()], [false, false, true]);
        own.change(video("another"));
        assert!(!locked(&own.kept).off, "the change may have helped");
        assert!(died());
        // A film twice.
        own.ask(Ask::Open { film: 2, path: "a.mp4".into(), copies: None, at: 0 });
        assert_eq!([died(), died()], [false, true]);
        own.ask(Ask::Close);
        assert!(died(), "nothing is open: nothing changes");
    }
}
