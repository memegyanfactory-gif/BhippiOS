//! The looks and editing copies of everything the app shows: one list and
//! one process for all of it ([`make`] is what runs in it), and whoever
//! watches is told how far things are.

use std::io::{BufReader, stdin, stdout};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use async_channel::{Receiver, Sender};
use bhippi_film::host::Program;
use bhippi_film::store;
use bhippi_film::work::{self, Copies, Job, State};

use crate::stage::{limit, locked};

/// How the program is told to make copies.
pub(crate) const COPY: &str = "--video-copy";
/// All copies of a project together take no more than this: about seven
/// hours of film.
const LIMIT: u64 = 6 << 30;
/// And those of files that belong to no project: they lie with the app.
const LOOSE: u64 = 1 << 30;
/// So much stays free on their disk.
const FREE: u64 = 12 << 30;

struct Shared {
    copies: Copies,
    watchers: Mutex<Vec<Sender<(Job, State)>>>,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let program = Program {
            exe: std::env::current_exe().unwrap_or_default(),
            args: vec![COPY.into()],
            env: Vec::new(),
            limit: Some(limit()),
            quiet: true,
        };
        let copies = Copies::new(program, |job, state| {
            let all = shared();
            // Who does not listen any more is forgotten.
            locked(&all.watchers).retain(|w| w.try_send((job.clone(), state.clone())).is_ok());
            if state.over() {
                all.over(job, state);
            }
        });
        Shared { copies, watchers: Mutex::default() }
    })
}

impl Shared {
    fn over(&'static self, job: &Job, state: &State) {
        if job.kind == work::Kind::Copy && matches!(state, State::Done(_)) {
            self.copies.clean(&job.copies, most(&job.copies));
        }
        let _ = std::thread::Builder::new().name("copies rest".into()).spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(60));
            self.copies.rest();
        });
    }
}

/// This process makes copies, until nobody speaks to it any more.
pub(crate) fn make() {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    work::serve(BufReader::new(stdin()), stdout(), (cores / 4).clamp(2, 6));
}

/// Everything that is made from now on, step by step.
pub fn watch() -> Receiver<(Job, State)> {
    let (tell, all) = async_channel::unbounded();
    locked(&shared().watchers).push(tell);
    all
}

/// Has it made if it is not there. Reads a little of the film: not for the
/// thread that draws.
pub fn want(job: &Job) -> State {
    if let Some(facts) = work::there(job) {
        return State::Done(facts);
    }
    prepare(&job.copies);
    shared().copies.want(job)
}

/// A copy somebody needs. When nobody does any more it is given up, unless
/// most of it is done.
pub struct Need(Job);

static NEEDED: Mutex<Vec<Job>> = Mutex::new(Vec::new());

impl Need {
    /// Has it made if it is not there. Reads a little of the film.
    pub fn new(job: Job) -> (Self, State) {
        locked(&NEEDED).push(job.clone());
        let state = want(&job);
        (Self(job), state)
    }
}

impl Drop for Need {
    fn drop(&mut self) {
        let mut all = locked(&NEEDED);
        if let Some(i) = all.iter().position(|j| *j == self.0) {
            all.swap_remove(i);
        }
        let others = all.contains(&self.0);
        drop(all);
        let copies = &shared().copies;
        let most = |s| matches!(s, State::Working { part, .. } if part > 0.5);
        if !others && !copies.state(&self.0).is_some_and(most) {
            copies.leave(&self.0);
        }
    }
}

/// What is made of this file right now is of no use: it is another one.
pub fn forget(path: &Path, copies: &Path) {
    for kind in [work::Kind::Look, work::Kind::Copy] {
        shared().copies.leave(&Job { kind, path: path.into(), copies: copies.into() });
    }
}

/// The bytes copies may take in this folder.
fn most(copies: &Path) -> u64 {
    if copies.ends_with(".bhippi/cache/video") { LIMIT } else { LOOSE }
}

/// The bytes that previews take in this folder, and pieces of exports. Reads
/// it: not for the thread that draws.
pub fn takes(copies: &Path) -> u64 {
    store::size(copies)
}

/// Lets go what nobody needed for weeks. Reads the folder.
pub fn tidy(copies: &Path) {
    if copies.is_dir() {
        store::tidy(copies, most(copies));
    }
}

/// Deletes the previews in this folder; they are made again when somebody
/// looks. Those of films that are open stay, and pieces an export needs.
pub fn clear(copies: &Path) {
    let open: Vec<PathBuf> =
        locked(&NEEDED).iter().filter(|j| j.copies == copies).map(|j| j.path.clone()).collect();
    let project = copies.ancestors().nth(3).unwrap_or(copies);
    let pieces = crate::exports::running(project).is_empty();
    store::clear(copies, open.iter().map(|p| p.as_path()), pieces);
}

/// Whether a whole copy fits beside everything else that is on the disk.
pub fn room(copies: &Path) -> bool {
    free(copies).is_none_or(|free| free > FREE)
}

/// Where the copies of a project's films are kept: with the project, on its
/// disk, and never committed.
pub fn folder(project: &Path) -> PathBuf {
    project.join(".bhippi").join("cache").join("video")
}

/// Makes the folder, and tells Git that it is none of its business.
pub(crate) fn prepare(copies: &Path) {
    let Some(cache) = copies.parent().filter(|_| std::fs::create_dir_all(copies).is_ok()) else {
        return;
    };
    let ignore = cache.join(".gitignore");
    if cache.ends_with(".bhippi/cache") && !ignore.exists() {
        let _ = std::fs::write(ignore, "*\n");
    }
}

/// The bytes that are free on the disk this folder is on, or will be on.
#[cfg(windows)]
fn free(folder: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    let there = folder.ancestors().find(|f| f.is_dir())?;
    let mut free = 0;
    // SAFETY: the name lives as long as the call, which writes one number.
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(there), Some(&raw mut free), None, None).ok()?;
    }
    Some(free)
}

#[cfg(not(windows))]
fn free(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_stay_with_their_project() {
        let root = std::env::temp_dir().join(format!("bhippi-copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let copies = folder(&root);
        prepare(&copies);
        assert!(copies.is_dir());
        let ignore = root.join(".bhippi").join("cache").join(".gitignore");
        assert_eq!(std::fs::read_to_string(&ignore).unwrap(), "*\n");
        // What somebody wrote there stays.
        std::fs::write(&ignore, "video\n").unwrap();
        prepare(&copies);
        assert_eq!(std::fs::read_to_string(&ignore).unwrap(), "video\n");
        #[cfg(windows)]
        assert!(free(&copies.join("not there yet")).unwrap() > 0);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
