//! The process that looks and listens.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bhippi_video::doc::Video;
use bhippi_video::file;
use bhippi_video::seen::Eye;

use super::{Ask, Of, Say, Stamp, Studied, stamp, trouble, written};
use crate::draw::{Painter, words};
use crate::export::hear::Part;
use crate::export::known::Known;
use crate::export::pieces::Pieces;
use crate::export::reads::Reads;
use crate::export::wave::Wave;
use crate::export::{Gate, behind};
use crate::reader::name_of;
use crate::stock::{Stock, Want};
use crate::study::study;
use crate::talk::{Trouble, line};

/// So many pictures are drawn at the same time.
const HANDS: usize = 4;

/// Counts files that are only there for a moment.
pub fn number() -> u64 {
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    NUMBER.fetch_add(1, Ordering::Relaxed)
}

#[derive(Default)]
struct List {
    next: VecDeque<Ask>,
    /// Nobody waits for these any more.
    left: HashSet<u64>,
    over: bool,
}

#[derive(Default)]
struct Desk {
    list: Mutex<List>,
    bell: Condvar,
}

impl Desk {
    fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_left(&self, id: u64) -> bool {
        let l = self.list();
        l.over || l.left.contains(&id)
    }
}

type Tell = Arc<dyn Fn(Say) + Send + Sync>;

pub fn serve(input: impl BufRead, output: impl Write + Send + 'static) {
    behind(false);
    let output = Mutex::new(output);
    let tell: Tell = Arc::new(move |s| {
        let mut out = output.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = out.write_all(line(&s).as_bytes()).and_then(|()| out.flush());
    });
    let desk = Desk::default();
    std::thread::scope(|s| {
        s.spawn(|| work(&desk, &tell));
        for text in input.lines() {
            let Ok(text) = text else { break };
            let Ok(ask) = serde_json::from_str(&text) else { continue };
            let mut l = desk.list();
            match ask {
                Ask::Leave { id } => drop(l.left.insert(id)),
                ask => l.next.push_back(ask),
            }
            drop(l);
            desk.bell.notify_all();
        }
        desk.list().over = true;
        desk.bell.notify_all();
    });
}

fn work(desk: &Desk, tell: &Tell) {
    let mut open: Option<Open> = None;
    loop {
        let mut l = desk.list();
        let ask = loop {
            if l.over {
                return;
            }
            match l.next.pop_front() {
                Some(ask) => break ask,
                None => l = desk.bell.wait(l).unwrap_or_else(PoisonError::into_inner),
            }
        };
        drop(l);
        let (id, made) = match &ask {
            Ask::Look { id, of, at, size, to, without, alone } => {
                let ready = Open::at(&mut open, of, without, tell);
                let hands = if *alone { 1 } else { HANDS };
                (*id, ready.look(of, (at, *size), to, hands, &|| desk.is_left(*id)))
            }
            Ask::Hear { id, of, from, length, to, without } => {
                (*id, hear(of, (*from, *length), to, without, tell))
            }
            Ask::Study { id, files, copies, time, alone } => {
                // Nothing else is open meanwhile: these are other films.
                open = None;
                let until = Instant::now() + Duration::from_millis(*time);
                let stop = || Instant::now() >= until || desk.is_left(*id);
                let hands = if *alone { 1 } else { HANDS };
                let all = studied(files, copies, hands, &stop, tell);
                tell(Say::Studied { id: *id, all });
                tell(Say::Reads { files: Vec::new() });
                continue;
            }
            Ask::Leave { .. } => continue,
        };
        tell(match made {
            Ok(lost) => Say::Done { id, lost },
            Err(why) => Say::Failed { id, why },
        });
        // What it read cannot be why something else goes wrong later.
        tell(Say::Reads { files: Vec::new() });
    }
}

fn video(of: &Of) -> Result<Arc<Video>, Trouble> {
    match file::read(&of.text) {
        Ok(read) => Ok(Arc::new(read.video)),
        Err(e) => Err(trouble("bad_video", e.to_string(), "Mend its text first.")),
    }
}

/// The files of the video that was looked at last. They stay open: mostly
/// the next look is at the same ones.
struct Open {
    base: PathBuf,
    copies: PathBuf,
    without: Vec<PathBuf>,
    stock: Stock,
    /// How each of them was.
    was: HashMap<PathBuf, Stamp>,
}

impl Open {
    fn at<'a>(
        open: &'a mut Option<Self>,
        of: &Of,
        without: &[PathBuf],
        tell: &Tell,
    ) -> &'a mut Self {
        let is = |o: &Self| o.base == of.base && o.copies == of.copies && o.without == without;
        if !open.as_ref().is_some_and(is) {
            *open = None;
        }
        open.get_or_insert_with(|| {
            let tell = tell.clone();
            let reads = Reads::new(move |files| tell(Say::Reads { files: files.to_vec() }));
            let reads = Box::new(move |all: &[PathBuf]| reads.seen(all));
            Self {
                base: of.base.clone(),
                copies: of.copies.clone(),
                without: without.to_vec(),
                stock: Stock::new(&of.base, Some(&of.copies), without, reads),
                was: HashMap::new(),
            }
        })
    }

    /// Those that were written since then are opened anew, and so are those
    /// whose copies may be there by now.
    fn fresh(&mut self, video: &Video) {
        self.stock.again(None);
        for s in &video.sources {
            let path = self.base.join(s.origin.path());
            let now = stamp(&path);
            if self.was.insert(path.clone(), now).is_some_and(|was| was != now) {
                self.stock.again(Some(&path));
            }
        }
    }

    fn look(
        &mut self,
        of: &Of,
        (at, size): (&[f64], [u32; 2]),
        to: &Path,
        hands: usize,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<Option<String>>, Trouble> {
        let video = video(of)?;
        self.fresh(&video);
        words::letters::warm();
        let eye = Eye::new(video.clone());
        let one = size[0] as usize * size[1] as usize * 4;
        let mut all = vec![0; one * at.len()];
        let mut lost: Vec<Option<String>> = vec![None; at.len()];
        let next = AtomicUsize::new(0);
        let places: Vec<_> = all.chunks_exact_mut(one.max(1)).zip(&mut lost).collect();
        let places = Mutex::new(places.into_iter().map(Some).collect::<Vec<_>>());
        std::thread::scope(|s| {
            for _ in 0..hands.min(at.len()) {
                s.spawn(|| {
                    let mut painter = Painter::default();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(at) = at.get(i).filter(|_| !stop()) else { return };
                        let taken = places.lock().unwrap_or_else(PoisonError::into_inner)[i].take();
                        let Some((picture, lost)) = taken else { return };
                        let seen = eye.seen(None, *at, &self.stock);
                        let mut view = self.stock.view(video.rate, Want::Right, false, stop);
                        let sheet = painter.draw(&video, &seen, size, &mut view);
                        *lost = view.lost.take().map(|(path, why)| unseen(&path, why));
                        picture.copy_from_slice(&sheet.bgra);
                    }
                });
            }
        });
        if stop() {
            return Err(trouble("stopped", "Nobody waited for it any more.", ""));
        }
        let write = || {
            let mut file = written(to)?;
            file.write_all(&all)?;
            file.flush()
        };
        write().map_err(|e| trouble("cannot_write", format!("No pictures: {e}."), ""))?;
        Ok(lost)
    }
}

fn unseen(path: &Path, why: Option<bhippi_geom::CommandError>) -> String {
    let name = name_of(path);
    match why {
        Some(e) if e.message.contains(&name) => e.message,
        Some(e) => format!("{name}: {}", e.message),
        None if !path.exists() => format!("{name} is not there."),
        None => format!("{name} cannot be read."),
    }
}

/// Several files at the same time, until `stop` says that it is enough.
fn studied(
    files: &[(PathBuf, f64)],
    copies: &Path,
    hands: usize,
    stop: &(dyn Fn() -> bool + Sync),
    tell: &Tell,
) -> Vec<Option<Studied>> {
    let tell = tell.clone();
    let reads = Reads::new(move |files| tell(Say::Reads { files: files.to_vec() }));
    let all = Mutex::new(vec![None; files.len()]);
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..hands.min(files.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((path, from)) = files.get(i).filter(|_| !stop()) else { return };
                    let _read = reads.one(path);
                    #[cfg(test)]
                    crate::host::deadly(path);
                    let found = match study(path, copies, *from, stop) {
                        Ok((study, cut)) => Studied::Shots(Box::new(study), cut),
                        Err(e) => Studied::Not(trouble(e.code, e.message, &e.fix)),
                    };
                    all.lock().unwrap_or_else(PoisonError::into_inner)[i] = Some(found);
                }
            });
        }
    });
    all.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn hear(
    of: &Of,
    (from, length): (i64, u64),
    to: &Path,
    without: &[PathBuf],
    tell: &Tell,
) -> Result<Vec<Option<String>>, Trouble> {
    let video = video(of)?;
    let tell = tell.clone();
    let reads = Reads::new(move |files| tell(Say::Reads { files: files.to_vec() }));
    let pieces = Arc::new(Pieces::new(&of.copies));
    let known = Arc::new(Known::new(&of.base, &of.copies, pieces, reads).without(without));
    let part = Part { eye: Arc::new(Eye::new(video)), from, length };
    let gate = Gate::default();
    let no = |e: std::io::Error| trouble("cannot_write", format!("No sound: {e}."), "");
    let long = || trouble("too_long", "That is too long for one file.", "Listen to a part of it.");
    let mut file = Wave::new(written(to).map_err(no)?, false, length).map_err(no)?;
    let file = file.as_mut().ok_or_else(long)?;
    let (mut all, mut lost) = (part.mixed(&known, &gate, None), None);
    while let Some((some, why)) = all.some() {
        file.add(&some).map_err(no)?;
        lost = lost.or(why.map(|e| e.message));
    }
    Ok(vec![lost])
}
