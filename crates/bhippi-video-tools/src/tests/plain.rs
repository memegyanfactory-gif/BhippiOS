//! A plain keeper of videos in place of the app's: files, each with its
//! history, written at once. An export is over as soon as it is begun.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use bhippi_film::export::{Done as Made, Export, Order as Job, State, Wish};
use bhippi_film::live::{Does, Now, Order, Ran, Sees, Undone, Videos, Which, Works};
use bhippi_film::reader::{self, Kind};
use bhippi_film::ticks;
use bhippi_video::doc::Origin;
use bhippi_video::history::History;
use bhippi_video::{
    CommandError, Facts, Id, Rate, StepId, Store, Video, Who, World, names, outline, several,
};

type Said<T> = Result<T, CommandError>;

#[derive(Default)]
pub struct Plain {
    all: Mutex<HashMap<PathBuf, Store>>,
    clock: AtomicI64,
    works: Mutex<Vec<Works>>,
    exports: Mutex<Vec<(PathBuf, Export)>>,
    /// What the user has before them.
    pub user: Mutex<Option<Sees>>,
    pub shown: Mutex<Vec<PathBuf>>,
    /// What somebody would have seen.
    pub seen: Mutex<Vec<Does>>,
}

fn error(code: &'static str, message: String) -> CommandError {
    let did_you_mean = Vec::new();
    CommandError { code, location: "video".into(), message, did_you_mean, fix: String::new() }
}

/// `../media/lake.mp4`: a file as the video's folder sees it.
fn written(base: &Path, file: &Path) -> String {
    let parts = |p: &Path| {
        let mut out: Vec<String> = Vec::new();
        for part in p.components() {
            match part {
                Component::ParentDir => drop(out.pop()),
                Component::CurDir => {}
                part => out.push(part.as_os_str().to_string_lossy().into_owned()),
            }
        }
        out
    };
    let (base, file) = (parts(base), parts(file));
    let same = base.iter().zip(&file).take_while(|(a, b)| a.eq_ignore_ascii_case(b)).count();
    let up = std::iter::repeat_n("..", base.len() - same);
    up.chain(file[same..].iter().map(String::as_str)).collect::<Vec<_>>().join("/")
}

/// The project as commands see it.
struct Around<'a> {
    base: &'a Path,
    project: &'a Path,
    order: &'a Order,
    user: Option<&'a Sees>,
}

impl World for Around<'_> {
    fn playhead(&self) -> i64 {
        self.user.map_or(0, |u| u.at)
    }

    fn selection(&self) -> Vec<Id> {
        self.user.map(|u| u.chosen.clone()).unwrap_or_default()
    }

    fn open(&self) -> Option<Id> {
        self.order.open.clone()
    }

    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let from = [self.base, self.project].map(|f| f.join(path));
        let Some(file) = from.iter().find(|f| f.is_file()) else {
            return Err(format!("There is no file {path}"));
        };
        if !self.order.reaches(file) {
            return Err(format!("{path} lies outside of what this chat may use"));
        }
        let facts = reader::look(file).map_err(|e| e.message)?;
        let seconds = (facts.kind != Kind::Still).then(|| ticks::seconds(facts.end));
        let picture = (facts.kind != Kind::Sound).then_some(facts.size);
        let sound = facts.sound.is_some();
        Ok((written(self.base, file), Facts { seconds, picture, sound }))
    }

    fn text(&self, path: &str) -> Result<String, String> {
        std::fs::read_to_string(self.project.join(path)).map_err(|e| e.to_string())
    }
}

impl Plain {
    fn with<T>(&self, which: &Which, job: impl FnOnce(&mut History, i64) -> Said<T>) -> Said<T> {
        let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        let time = self.clock.fetch_add(10_000, Ordering::Relaxed);
        let store = match all.entry(which.file.clone()) {
            Entry::Occupied(there) => there.into_mut(),
            Entry::Vacant(room) => {
                let open = Store::open(&which.file, time);
                room.insert(open.map_err(|e| error("not_found", e.0))?.0)
            }
        };
        let done = job(store.history_mut(), time)?;
        store.save(time).map_err(|e| error("write_failed", e.0))?;
        Ok(done)
    }

    /// Changes it as somebody else would who sits in front of it.
    pub fn by(&self, which: &Which, who: &Who, text: &str) -> Said<()> {
        let order = Order {
            who: who.clone(),
            text: text.into(),
            knows: None,
            open: None,
            dry: false,
            reach: None,
        };
        self.run(which, &order).map(|_| ())
    }
}

impl Videos for Plain {
    fn shown(&self, _: &Path) -> Vec<PathBuf> {
        self.shown.lock().unwrap().clone()
    }

    fn now(&self, which: &Which, who: &Who, knows: Option<StepId>) -> Said<Now> {
        let base = which.file.parent().unwrap_or(&which.project).to_path_buf();
        self.with(which, |h, _| {
            let video = h.video().clone();
            let gone = |s: &Arc<bhippi_video::Source>| match &s.origin {
                Origin::File(path) if !base.join(path).is_file() => {
                    Some((s.id.clone(), format!("{path} is not there")))
                }
                _ => None,
            };
            Ok(Now {
                step: h.head(),
                lost: video.sources.iter().filter_map(gone).collect(),
                video,
                copies: which.project.join(".bhippi/cache/video"),
                base: base.clone(),
                trouble: None,
                copying: 0,
                news: knows.and_then(|k| several::news(h, k, &who.key)),
                user: self.user.lock().unwrap().clone(),
                works: self.works.lock().unwrap().clone(),
            })
        })
    }

    fn make(
        &self,
        _: &Path,
        folder: &Path,
        name: &str,
        size: [u32; 2],
        rate: Rate,
    ) -> Said<PathBuf> {
        std::fs::create_dir_all(folder).map_err(|e| error("cannot_make", e.to_string()))?;
        let file = names::free(folder, name);
        let mut store = Store::create(&file, Video::new(name, size, rate), 0);
        store.save(0).map_err(|e| error("cannot_make", e.0))?;
        Ok(file)
    }

    fn run(&self, which: &Which, order: &Order) -> Said<Ran> {
        let base = which.file.parent().unwrap_or(&which.project);
        let user = self.user.lock().unwrap().clone();
        let world = Around { base, project: &which.project, order, user: user.as_ref() };
        self.with(which, |h, time| {
            let was = h.video().clone();
            let tried = bhippi_video::run(&was, &world, &order.text)?;
            let news = order.knows.and_then(|k| several::news(h, k, &order.who.key));
            if order.dry || !tried.changed {
                return Ok(Ran { was, done: tried, step: h.head(), news });
            }
            if let Some(knows) = order.knows {
                let clips = several::touches(&was, &tried);
                let changed = several::changed_since(h, knows, &clips, &order.who.key);
                if let Some((id, who)) = changed.first() {
                    let who = several::called(who).to_string();
                    let now = outline::clip(h.video(), id).unwrap_or_default();
                    let message = format!("{who} changed {id}. Now it is:\n{now}");
                    return Err(error("changed_meanwhile", message));
                }
            }
            let done = h.run(&order.who, &world, &order.text, None, time)?;
            Ok(Ran { was, done, step: h.head(), news })
        })
    }

    fn undo(&self, which: &Which, who: &Who, steps: usize) -> Said<Undone> {
        self.with(which, |h, time| {
            let was = h.video().clone();
            let mut labels = Vec::new();
            for _ in 0..steps {
                let Some(moved) = h.undo(who, time)? else { break };
                labels.push(moved.label);
            }
            Ok(Undone { was, video: h.video().clone(), step: h.head(), labels })
        })
    }

    fn since(&self, which: &Which, step: StepId) -> Said<String> {
        self.with(which, |h, _| outline::since(h, step))
    }

    fn at(&self, which: &Which, step: StepId) -> Said<Arc<Video>> {
        self.with(which, |h, _| h.at(step).ok_or_else(|| error("not_found", step.to_string())))
    }

    fn works(&self, _: &Which, who: &Who, on: Option<&str>) -> Said<()> {
        let mut works = self.works.lock().unwrap();
        works.retain(|w| w.who.key != who.key);
        works.extend(on.map(|on| Works { who: who.clone(), on: on.into() }));
        Ok(())
    }

    fn does(&self, _: &Which, _: &Who, does: Does) {
        self.seen.lock().unwrap().push(does);
    }

    fn export(&self, which: &Which, sizes: &[[u32; 2]], wish: &Wish) -> Said<u64> {
        let base = which.file.parent().unwrap_or(&which.project).to_path_buf();
        let video = self.with(which, |h, _| Ok(h.video().clone()))?;
        let folder = base.join("exports");
        std::fs::create_dir_all(&folder).map_err(|e| error("cannot_make", e.to_string()))?;
        let files: Vec<_> = sizes
            .iter()
            .map(|size| {
                let several = sizes.len() > 1;
                let name = bhippi_film::export::name(&video.name, *size, several, wish.format);
                wish.file(&video, *size, folder.join(name))
            })
            .collect();
        let made = files.iter().map(|f| {
            let _ = std::fs::write(&f.to, "a film");
            Some(Ok(Made {
                path: f.to.clone(),
                bytes: 6,
                seconds: 1.0,
                size: f.size,
                pictures: 30,
                by: "nobody".into(),
                chip: false,
                kept: [0, 0],
                srt: None,
            }))
        });
        let made = made.collect();
        let mut all = self.exports.lock().unwrap();
        let id = all.len() as u64 + 1;
        let order = Arc::new(Job::new(&video, &base, &which.project.join(".bhippi/cache"), files));
        let export = Export { id, order, state: State::Done, files: made, deaths: 0 };
        all.push((which.file.clone(), export));
        Ok(id)
    }

    fn exports(&self, which: &Which) -> Vec<Export> {
        let all = self.exports.lock().unwrap();
        all.iter().filter(|(file, _)| *file == which.file).map(|(_, e)| e.clone()).collect()
    }
}
