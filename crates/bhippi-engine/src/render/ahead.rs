//! Models made before they are drawn, several at once: files, textures and
//! all. One after the other a game of 90 models kept one core busy for
//! seconds while the others had nothing to do.
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::GameRenderer;

/// Half the machine and at most eight: the app and the agents go on. Each
/// has one model's pictures unpacked at a time, so memory stays small.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 8))
}

/// Makes them all, and gives them in their order.
fn make_all<T: Send>(
    files: &[&str],
    make: impl Fn(&str) -> Result<T, String> + Sync,
) -> Vec<Result<T, String>> {
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Result<T, String>>>> =
        files.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads().min(files.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    // A reader that breaks off is a fault of that file only.
                    let one =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(file)))
                            .unwrap_or_else(|_| Err("The file could not be read.".into()));
                    if let Ok(mut place) = out[i].lock() {
                        *place = Some(one);
                    }
                }
            });
        }
    });
    let whole = |m: Mutex<Option<_>>| m.into_inner().ok().flatten();
    out.into_iter()
        .map(|m| whole(m).unwrap_or_else(|| Err("The file was not read.".into())))
        .collect()
}

impl GameRenderer {
    /// Loads those of the models that are not here yet.
    pub(super) fn load_models<'a>(&mut self, files: impl Iterator<Item = &'a str>) {
        let mut asked = HashSet::new();
        let new: Vec<&str> =
            files.filter(|f| !self.models.contains_key(*f) && asked.insert(*f)).collect();
        // A single one is made where it is loaded.
        if new.len() < 2 {
            return;
        }
        let made = make_all(&new, |file| self.maker.model(&self.project.join(file)));
        for (file, model) in new.into_iter().zip(made) {
            self.take_model(file, model);
        }
    }
}

#[cfg(test)]
mod tests {
    use bhippi_formats::Model;

    use super::*;

    #[test]
    fn each_file_gets_its_own_answer_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let tri = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        for i in 0..20 {
            let more = "v 0 0 1\nf 1 2 4\n".repeat(i % 3);
            std::fs::write(dir.path().join(format!("{i}.obj")), format!("{tri}{more}")).unwrap();
        }
        let mut names: Vec<String> = (0..20).map(|i| format!("{i}.obj")).collect();
        names.insert(7, "gone.obj".into());
        let files: Vec<&str> = names.iter().map(String::as_str).collect();
        let read =
            |file: &str| bhippi_formats::read(&dir.path().join(file)).map_err(|e| e.to_string());
        let all = make_all(&files, read);
        assert_eq!(all.len(), 21);
        assert!(all[7].is_err(), "a missing file is told, the others are read");
        for (name, got) in files.iter().zip(&all).filter(|(n, _)| **n != "gone.obj") {
            let one = read(name).unwrap();
            let got = got.as_ref().unwrap();
            let count = |m: &Model| m.meshes.iter().map(|x| x.indices.len()).sum::<usize>();
            assert_eq!(count(got), count(&one), "{name}");
        }
    }

    #[test]
    fn one_that_breaks_off_does_not_take_the_others_along() {
        let files = ["a", "b", "c"];
        let all = make_all(&files, |f| if f == "b" { panic!("broken") } else { Ok(f.len()) });
        assert_eq!((all[0].is_ok(), all[1].is_ok(), all[2].is_ok()), (true, false, true));
    }
}
