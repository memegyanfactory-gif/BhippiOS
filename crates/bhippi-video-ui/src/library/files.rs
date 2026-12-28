//! The films, pictures and sounds that lie in the project, with a picture or
//! a wave for each that is in view.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::copy::{Cache, Waves};
use bhippi_film::reader::{is_picture, is_sound};
use bhippi_film::work::{self, Job, State};
use bhippi_video::Kind;
use bhippi_video::commands::sound_layer;
use gpui::{Context, RenderImage, SharedString, prelude::*};

use super::Library;
use crate::wall::find::{self, Found, Index, Known};
use crate::wall::{Got, ROOM, fetch};
use crate::{copies, strip};

/// So many are fetched at a time.
const AT_ONCE: usize = 4;
/// So many pictures are kept that are not in view.
const KEPT: usize = 120;
/// The project is not gone through again sooner than this.
const PAUSE: Duration = Duration::from_secs(3);
const MOST: usize = 4_000;
/// Smaller pictures are signs and buttons, not something for a video.
const SMALL: u64 = 6_000;
/// The bars of a wave.
pub const BARS: usize = 64;

pub struct File {
    pub found: Found,
    pub name: SharedString,
}

impl File {
    fn new(found: Found) -> Self {
        let name = found.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Self { found, name: name.into() }
    }
}

/// What can be shown of a file.
#[derive(Default)]
pub enum Seen {
    #[default]
    Not,
    Coming,
    Picture(Arc<RenderImage>),
    Wave(Arc<[f32]>),
    /// Nobody can read it.
    Never,
}

#[derive(Default)]
pub struct About {
    pub seen: Seen,
    /// How long it is, in ticks. 0: not known, or it has no length.
    pub end: i64,
    known: Option<Known>,
}

/// The film the mouse is on.
struct Peek {
    path: PathBuf,
    part: f32,
    pictures: Vec<(i64, Arc<RenderImage>)>,
}

pub struct Files {
    root: PathBuf,
    copies: PathBuf,
    pub films: Vec<File>,
    pub pictures: Vec<File>,
    /// Music, voices and the rest, in this order.
    pub sounds: [Vec<File>; 3],
    /// It was gone through at least once.
    pub ready: bool,
    walks: bool,
    walked: Option<Instant>,
    about: HashMap<PathBuf, About>,
    /// What the wall in Files has found out.
    index: Index,
    peek: Option<Peek>,
}

impl Files {
    pub fn new(root: PathBuf, copies: PathBuf) -> Self {
        Self {
            root,
            copies,
            films: Vec::new(),
            pictures: Vec::new(),
            sounds: Default::default(),
            ready: false,
            walks: false,
            walked: None,
            about: HashMap::new(),
            index: Index::new(),
            peek: None,
        }
    }

    pub fn about(&self, path: &Path) -> Option<&About> {
        self.about.get(path)
    }

    /// Where along this film the mouse is, and what is there.
    pub fn peek(&self, path: &Path) -> Option<(f32, Option<Arc<RenderImage>>)> {
        let p = self.peek.as_ref().filter(|p| p.path == path)?;
        let end = self.about.get(path).map_or(0, |a| a.end);
        let at = (f64::from(p.part) * end as f64) as i64;
        let i = p.pictures.partition_point(|(from, _)| *from <= at).saturating_sub(1);
        Some((p.part, p.pictures.get(i).map(|(_, image)| image.clone())))
    }

    pub fn images(&mut self) -> Vec<Arc<RenderImage>> {
        let peek = self.peek.take().into_iter().flat_map(|p| p.pictures).map(|(_, i)| i);
        let all = self.about.drain().filter_map(|(_, a)| a.seen.image());
        peek.chain(all).collect()
    }

    /// For trials.
    pub fn is_whole(&self) -> bool {
        self.ready && !self.about.values().any(|a| matches!(a.seen, Seen::Coming))
    }

    fn take(&mut self, found: Vec<Found>) {
        (self.films, self.pictures, self.sounds) = Default::default();
        for f in found {
            if is_sound(&f.path) {
                let list = match layer_of(&f) {
                    Kind::Music => 0,
                    Kind::Voice => 1,
                    _ => 2,
                };
                self.sounds[list].push(File::new(f));
            } else if is_picture(&f.path) {
                self.pictures.push(File::new(f));
            } else {
                self.films.push(File::new(f));
            }
        }
    }
}

impl Seen {
    fn image(self) -> Option<Arc<RenderImage>> {
        if let Self::Picture(image) = self { Some(image) } else { None }
    }
}

/// Which layer a sound will go to, by its name and by how long it can be:
/// nobody opens a thousand sounds for that.
fn layer_of(f: &Found) -> Kind {
    let name = f.path.file_stem().unwrap_or_default().to_string_lossy();
    let end = f.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let a_second = match end.as_str() {
        "wav" | "aif" | "aiff" => 176_400.0,
        "flac" => 100_000.0,
        _ => 20_000.0,
    };
    sound_layer(&name, Some(f.weight as f64 / a_second))
}

fn wanted(path: &Path, weight: u64) -> bool {
    is_sound(path) || (is_picture(path) && weight >= SMALL) || find::named(path, || weight)
}

/// What came of asking for a sound.
enum Heard {
    Wave(Arc<[f32]>, i64),
    Later,
    Never,
}

/// Reads the disk.
fn hear(path: &Path, copies: &Path) -> Heard {
    let job = Job { kind: work::Kind::Look, path: path.into(), copies: copies.into() };
    match copies::want(&job) {
        State::Done(facts) => {
            let waves = work::entry(copies, path).and_then(|e| Waves::open(&e.waves()).ok());
            waves.map_or(Heard::Never, |w| {
                Heard::Wave(strip::bars(&w, facts.end, BARS).into(), facts.end)
            })
        }
        State::Failed(_) => Heard::Never,
        _ => Heard::Later,
    }
}

impl Library {
    /// Goes through the project once more, if the last time is a while ago.
    pub fn look_for_files(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.files;
        if f.walks || f.walked.is_some_and(|w| w.elapsed() < PAUSE) {
            return;
        }
        f.walks = true;
        let (root, copies, first) = (f.root.clone(), f.copies.clone(), !f.ready);
        let work = cx.background_spawn(async move {
            let index = if first { find::load(&copies) } else { Index::new() };
            (find::gather(&root, MOST, wanted), index)
        });
        cx.spawn(async move |this, cx| {
            let (found, index) = work.await;
            let _ = this.update(cx, |this, cx| {
                let f = &mut this.files;
                (f.walks, f.ready, f.walked) = (false, true, Some(Instant::now()));
                if first {
                    f.index = index;
                }
                f.take(found);
                this.anew(cx);
            });
        })
        .detach();
    }

    /// Is told when a picture or a wave was made.
    pub(super) fn listen_for_copies(&self, cx: &mut Context<Self>) {
        let told = copies::watch();
        cx.spawn(async move |this, cx| {
            while let Ok((job, state)) = told.recv().await {
                if job.kind != work::Kind::Look || !state.over() {
                    continue;
                }
                let failed = matches!(state, State::Failed(_));
                let told = this.update(cx, |this, cx| {
                    if job.copies != this.files.copies {
                        return;
                    }
                    let about = this.files.about.get_mut(&job.path);
                    if let Some(a) = about.filter(|a| matches!(a.seen, Seen::Coming)) {
                        a.seen = if failed { Seen::Never } else { Seen::Not };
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

    /// Fetches what these need that are in view, and lets go of the rest.
    pub(super) fn fetch(&mut self, seen: &[Found], cx: &mut Context<Self>) {
        let coming = |a: &About| matches!(a.seen, Seen::Coming);
        let mut left =
            AT_ONCE.saturating_sub(self.files.about.values().filter(|a| coming(a)).count());
        for f in seen {
            let not = self.files.about.get(&f.path).is_none_or(|a| matches!(a.seen, Seen::Not));
            if left > 0 && not {
                left -= 1;
                self.fetch_one(f.clone(), cx);
            }
        }
        let here = |a: &About| matches!(a.seen, Seen::Picture(..));
        if self.files.about.values().filter(|a| here(a)).count() > KEPT {
            for (path, a) in &mut self.files.about {
                if here(a) && !seen.iter().any(|f| f.path == *path) {
                    self.old.extend(std::mem::take(&mut a.seen).image());
                }
            }
        }
    }

    fn fetch_one(&mut self, found: Found, cx: &mut Context<Self>) {
        let f = &mut self.files;
        let about = f.about.entry(found.path.clone()).or_default();
        about.seen = Seen::Coming;
        let copies = f.copies.clone();
        let path = found.path.clone();
        if is_sound(&path) {
            let work = cx.background_spawn(async move { hear(&found.path, &copies) });
            return cx
                .spawn(async move |this, cx| {
                    let heard = work.await;
                    let _ = this.update(cx, |this, cx| {
                        let Some(a) = this.files.about.get_mut(&path) else { return };
                        match heard {
                            Heard::Wave(wave, end) => (a.seen, a.end) = (Seen::Wave(wave), end),
                            Heard::Later => return,
                            Heard::Never => a.seen = Seen::Never,
                        }
                        cx.notify();
                    });
                })
                .detach();
        }
        let known = about.known.clone().or_else(|| f.index.get(&path).cloned());
        let known = known.filter(|k| k.is(&found));
        let work = cx.background_spawn(async move {
            let got = fetch(&found, known.as_ref(), &copies).unwrap_or(Got::Never);
            (got, known)
        });
        cx.spawn(async move |this, cx| {
            let (got, was) = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(a) = this.files.about.get_mut(&path) else { return };
                match got {
                    Got::Picture(image, known) => {
                        a.known = known.map(|k| *k).or(was);
                        a.end = a.known.as_ref().map_or(0, |k| k.facts.end);
                        let old = std::mem::replace(&mut a.seen, Seen::Picture(image));
                        this.old.extend(old.image());
                    }
                    Got::Later => return,
                    Got::Never => a.seen = Seen::Never,
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------- along a film

    /// The mouse is on this film, so far along it.
    pub(super) fn peek(&mut self, path: &Path, part: f32, cx: &mut Context<Self>) {
        let part = part.clamp(0.0, 1.0);
        if let Some(p) = self.files.peek.as_mut().filter(|p| p.path == path) {
            if p.part != part {
                p.part = part;
                cx.notify();
            }
            return;
        }
        self.unpeek();
        self.files.peek = Some(Peek { path: path.into(), part, pictures: Vec::new() });
        cx.notify();
        let about = self.files.about.get(path).filter(|a| a.end > 0);
        let Some(key) = about.and_then(|a| a.known.as_ref()).map(|k| k.key.clone()) else { return };
        let (copies, path) = (self.files.copies.clone(), path.to_path_buf());
        let work = cx.background_spawn(async move {
            let look = Cache::new(copies, u64::MAX).kept(&key)?.look()?;
            let one = |i| Some((look.time(i), strip::picture(&look, i, ROOM)?));
            Some((0..look.count()).filter_map(one).collect::<Vec<_>>())
        });
        cx.spawn(async move |this, cx| {
            let Some(pictures) = work.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.files.peek.as_mut().filter(|p| p.path == path) {
                    p.pictures = pictures;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn unpeek(&mut self) {
        if let Some(p) = self.files.peek.take() {
            self.old.extend(p.pictures.into_iter().map(|(_, image)| image));
        }
    }

    pub(super) fn peek_away(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.files.peek.as_ref().is_some_and(|p| p.path == path) {
            self.unpeek();
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, weight: u64) -> Found {
        Found { path: PathBuf::from(name), place: String::new(), weight, changed: 0 }
    }

    #[test]
    fn sounds_are_sorted_by_their_name_and_weight() {
        let kind = |name: &str, weight| layer_of(&found(name, weight));
        assert_eq!(kind("voice 01.wav", 900_000), Kind::Voice);
        assert_eq!(kind("Quiet song.mp3", 200_000), Kind::Music);
        // Two minutes of anything is music.
        assert_eq!(kind("night.mp3", 2_400_000), Kind::Music);
        assert_eq!(kind("door.wav", 200_000), Kind::Effects);
    }

    #[test]
    fn signs_and_buttons_are_not_on_the_shelf() {
        assert!(wanted(Path::new("a/photo.jpg"), 40_000));
        assert!(!wanted(Path::new("a/arrow.png"), 900));
        assert!(wanted(Path::new("a/click.wav"), 900));
        assert!(wanted(Path::new("a/film.mp4"), 900));
        assert!(!wanted(Path::new("a/notes.txt"), 40_000));
    }

    #[test]
    fn everything_finds_its_list() {
        let mut f = Files::new("a".into(), "b".into());
        let all = ["one.mp4", "two.png", "score.mp3", "voice.wav", "hit.wav", "three.mkv"];
        f.take(all.map(|n| found(n, 9_000)).into());
        assert_eq!([f.films.len(), f.pictures.len()], [2, 1]);
        assert_eq!(f.sounds.each_ref().map(Vec::len), [1, 1, 1]);
        assert_eq!(f.films[1].name, "three");
    }
}
