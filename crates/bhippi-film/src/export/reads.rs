//! Which sources are being read right now. Some films take the process down
//! that reads them: then somebody outside has to know which one it was.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Tell = Box<dyn Fn(&[PathBuf]) + Send + Sync>;

pub struct Reads {
    now: Mutex<Now>,
    tell: Tell,
}

#[derive(Default)]
struct Now {
    /// Read for their pictures.
    seen: Vec<PathBuf>,
    /// Looked at, or heard.
    others: Vec<PathBuf>,
    said: Vec<PathBuf>,
}

impl Reads {
    /// `tell` hears all of them whenever there is a new one, before that one
    /// is read.
    pub fn new(tell: impl Fn(&[PathBuf]) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { now: Mutex::default(), tell: Box::new(tell) })
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Those that are read for their pictures now.
    pub fn seen(&self, files: &[PathBuf]) {
        let mut now = self.now();
        now.seen = files.to_vec();
        self.say(now);
    }

    /// This one is read for as long as what it gives is there.
    pub fn one(self: &Arc<Self>, path: &Path) -> Read {
        let mut now = self.now();
        now.others.push(path.into());
        self.say(now);
        Read(self.clone(), path.into())
    }

    /// They change with every picture: only a new one is worth a word.
    fn say(&self, mut now: MutexGuard<'_, Now>) {
        let Now { seen, others, said } = &mut *now;
        if seen.iter().chain(&*others).all(|f| said.contains(f)) {
            return;
        }
        *said = seen.iter().chain(&*others).cloned().collect();
        said.sort_unstable();
        said.dedup();
        (self.tell)(said);
    }
}

pub struct Read(Arc<Reads>, PathBuf);

impl Drop for Read {
    fn drop(&mut self) {
        let mut now = self.0.now();
        if let Some(i) = now.others.iter().position(|p| *p == self.1) {
            now.others.swap_remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_is_said_and_an_old_one_is_not() {
        let said = Arc::new(Mutex::new(Vec::new()));
        let to = said.clone();
        let names = |all: &[PathBuf]| -> String {
            all.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" ")
        };
        let reads = Reads::new(move |all| to.lock().unwrap().push(names(all)));
        let path = PathBuf::from;
        for files in [vec!["a"], vec![], vec!["a"], vec!["a", "b"], vec!["b"], vec!["a"]] {
            reads.seen(&files.into_iter().map(path).collect::<Vec<_>>());
        }
        let c = reads.one(Path::new("c"));
        reads.seen(&[path("a"), path("b")]);
        drop(c);
        reads.seen(&[path("d")]);
        assert_eq!(*said.lock().unwrap(), ["a", "a b", "a c", "a b c", "d"]);
    }
}
