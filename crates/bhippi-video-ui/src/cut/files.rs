//! A video as a file among others: a new one, another name, a copy, and the
//! bin. One that is open somewhere stays open and goes on where its file is
//! then.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_film::reader::Kind;
use bhippi_film::work;
use bhippi_ui::outside;
use bhippi_video::json::quote;
use bhippi_video::names::plain;
use bhippi_video::store::{Look, history_path, stem};
use bhippi_video::{NoWorld, Rate, Store, Video, Who, names};
use gpui::{App, Context, Entity, Task, prelude::*};

use super::{Cut, CutEvent, Cuts, Hands, footage, key, now};
use crate::agents;

/// So often, and after so long, something is tried again while the file is
/// being written or somebody else reads it.
const TRIES: usize = 80;
const WAITS: Duration = Duration::from_millis(60);

type Done<T> = Result<T, String>;

const BUSY: &str = "Its file is in use. Try again in a moment.";

impl Cut {
    /// A new video in this folder, so wide and high, with so many pictures a
    /// second. When its name is taken it gets a number.
    pub fn make(
        folder: &Path,
        name: &str,
        (size, rate): ([u32; 2], Rate),
        copies: PathBuf,
        cx: &mut App,
    ) -> Done<Entity<Self>> {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("No video can be made in {}: {}", folder.display(), plain(&e)))?;
        let path = names::free(folder, name);
        let video = Video::new(&stem(&path), size, rate);
        Ok(Self::fresh(&path, video, copies, cx))
    }

    /// A new video with this film in it, as large as the film and as fast.
    pub fn of_film(
        folder: &Path,
        film: &Path,
        copies: PathBuf,
        cx: &mut App,
    ) -> Task<Done<Entity<Self>>> {
        let (folder, film) = (folder.to_path_buf(), film.to_path_buf());
        let name = film.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (path, there) = (film.clone(), copies.clone());
        let look = cx.background_spawn(async move {
            footage::facts(path.clone(), there.clone()).await?;
            Ok::<_, String>(work::entry(&there, &path).and_then(|e| e.facts()))
        });
        cx.spawn(async move |cx| {
            let facts = look.await?.filter(|f| f.kind != Kind::Sound);
            let size = facts.as_ref().map_or([1920, 1080], |f| even(f.size));
            let rate = facts.filter(|f| f.kind == Kind::Film && f.rate >= 1.0);
            let rate = rate.and_then(|f| Rate::near(f.rate)).unwrap_or(Rate::USUAL);
            let gone = |_| "The window was closed.".to_string();
            let made = cx.update(|cx| Self::make(&folder, &name, (size, rate), copies, cx));
            let cut = made.map_err(gone)??;
            let known = cut.update(cx, |cut, cx| cut.know(vec![film.clone()], cx));
            known.map_err(gone)?.await;
            let mut text = String::from("clip_add at=0 source=");
            quote(&mut text, &film.to_string_lossy());
            let put = |cut: &mut Self, cx: &mut Context<Self>| {
                cut.run(&Who::you(), &Hands::default(), &text, None, cx).map(|_| ())
            };
            cut.update(cx, put).map_err(gone)?.map_err(|why| why.message)?;
            Ok(cut)
        })
    }

    /// Another name for the video in this file, and for the file. Says where
    /// it is then.
    pub fn rename(path: &Path, name: &str, cx: &mut App) -> Task<Done<PathBuf>> {
        let mut set = String::from("video_set name=");
        quote(&mut set, name.trim());
        let (path, name) = (path.to_path_buf(), name.trim().to_string());
        let Some(cut) = Self::there(&path, cx).filter(|c| c.read(cx).is_open()) else {
            return cx.background_spawn(async move { renamed(&path, &name, &set) });
        };
        let done =
            cut.update(cx, |cut, cx| cut.run(&Who::you(), &Hands::default(), &set, None, cx));
        if let Err(why) = done {
            return Task::ready(Err(why.message));
        }
        Self::once_saved(cut, cx, move |cut, cx| match names::rename(&cut.path, &name) {
            Err(e) if names::is_busy(&e) => None,
            Err(e) => Some(Err(format!("It cannot be renamed: {}", plain(&e)))),
            Ok(to) => {
                cut.moved_to(&to, cx);
                Some(Ok(to))
            }
        })
    }

    /// Tries this as soon as everything is on the disk, and again while it
    /// says None.
    fn once_saved<T: 'static>(
        cut: Entity<Self>,
        cx: &mut App,
        mut act: impl FnMut(&mut Self, &mut Context<Self>) -> Option<Done<T>> + 'static,
    ) -> Task<Done<T>> {
        cx.spawn(async move |cx| {
            for _ in 0..TRIES {
                let done = cut.update(cx, |cut, cx| {
                    let rests = cut.saves.is_none() && cut.is_saved();
                    if rests { act(cut, cx) } else { None }
                });
                match done {
                    Ok(Some(done)) => return done,
                    Ok(None) => cx.background_executor().timer(WAITS).await,
                    Err(_) => break,
                }
            }
            Err(BUSY.into())
        })
    }

    /// Its files are there now. Everybody who has it open goes on with it.
    fn moved_to(&mut self, to: &Path, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.path, to.into());
        if let Some(store) = self.store_mut() {
            store.moved_to(to);
        }
        let own = cx.weak_entity();
        let all = &mut cx.default_global::<Cuts>().0;
        all.remove(&key(&was));
        all.insert(key(to), own);
        agents::moved(&was, to, cx);
        cx.emit(CutEvent::Said);
        cx.notify();
    }

    /// A copy of the video in this file, beside it. Says where.
    pub fn twin(path: &Path, cx: &mut App) -> Task<Done<PathBuf>> {
        let open = Self::there(path, cx).map(|c| c.read(cx));
        let open = open.filter(|c| c.is_open() && !c.is_blank()).map(|c| c.video().clone());
        let path = path.to_path_buf();
        cx.background_spawn(async move {
            let video = match open {
                Some(video) => video,
                None => read(&path)?.video().clone(),
            };
            names::twin(&path, &video).map_err(|e| format!("It cannot be copied: {}", plain(&e)))
        })
    }

    /// The video in this file goes into the bin of the system, with its
    /// history. Whoever has it open still sees it.
    pub fn delete(path: &Path, cx: &mut App) -> Task<Done<()>> {
        let files = [path.to_path_buf(), history_path(path)];
        let bin = move || {
            let files: Vec<PathBuf> = files.iter().filter(|f| f.is_file()).cloned().collect();
            outside::to_bin(&files)
        };
        let Some(cut) = Self::there(path, cx).filter(|c| c.read(cx).is_open()) else {
            return cx.background_spawn(async move { bin() });
        };
        // What it is about to write must not bring the file back.
        let saved = Self::once_saved(cut, cx, |_, _| Some(Ok(())));
        cx.background_spawn(async move {
            saved.await?;
            bin()
        })
    }
}

/// Films may have odd sides, videos not; and there is an end to how large
/// they are.
fn even(size: [u32; 2]) -> [u32; 2] {
    let most = f64::from(size[0].max(size[1]));
    let less = (8_192.0 / most.max(1.0)).min(1.0);
    size.map(|n| ((f64::from(n) * less / 2.0).round() as u32 * 2).max(16))
}

/// The video in this file, which nobody has open.
fn read(path: &Path) -> Done<Store> {
    let (store, look) = Store::open(path, now()).map_err(|e| e.to_string())?;
    match look {
        Look::Broken(why) => Err(format!("There is a mistake in its text. {why}")),
        Look::Refused(why) => Err(why),
        _ => Ok(store),
    }
}

fn renamed(path: &Path, name: &str, set: &str) -> Done<PathBuf> {
    let mut store = read(path)?;
    let run = store.history_mut().run(&Who::you(), &NoWorld, set, None, now());
    run.map_err(|e| e.message)?;
    store.save(now()).map_err(|e| e.to_string())?;
    for _ in 0..TRIES {
        match names::rename(path, name) {
            Err(e) if names::is_busy(&e) => std::thread::sleep(WAITS),
            done => return done.map_err(|e| format!("It cannot be renamed: {}", plain(&e))),
        }
    }
    Err(BUSY.into())
}
