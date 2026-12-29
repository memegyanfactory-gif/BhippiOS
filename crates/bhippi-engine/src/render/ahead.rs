//! Models read before they are drawn, several at once: files, textures and
//! all. One after the other a game of 90 models kept one core busy for
//! seconds while the others had nothing to do.
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bhippi_formats::Model;

use super::GameRenderer;

/// Read in groups, so that a large game never has all its pictures unpacked
/// in memory at the same time.
const AT_ONCE: usize = 16;

pub(super) type Read = Result<Model, String>;

/// A model with its textures as pixels.
pub(super) fn read(path: &Path) -> Read {
    let mut model = bhippi_formats::read(path).map_err(|e| e.to_string())?;
    model.decode_textures();
    Ok(model)
}

/// Half the machine and at most eight: the app and the agents go on.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 8))
}

/// Reads them all, in their order.
fn read_all(project: &Path, files: &[&str]) -> Vec<Read> {
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Read>>> = files.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads().min(files.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    let path = project.join(file);
                    // A reader that breaks off is a fault of that file only.
                    let one = std::panic::catch_unwind(|| read(&path))
                        .unwrap_or_else(|_| Err("The file could not be read.".into()));
                    if let Ok(mut place) = out[i].lock() {
                        *place = Some(one);
                    }
                }
            });
        }
    });
    let whole = |m: Mutex<Option<Read>>| m.into_inner().ok().flatten();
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
        // A single one is read where it is loaded.
        if new.len() < 2 {
            return;
        }
        for some in new.chunks(AT_ONCE) {
            let project = self.project.clone();
            for (file, model) in some.iter().zip(read_all(&project, some)) {
                self.take_model(file, model);
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
        let all = read_all(dir.path(), &files);
        assert_eq!(all.len(), 21);
        assert!(all[7].is_err(), "a missing file is told, the others are read");
        for (name, got) in files.iter().zip(&all).filter(|(n, _)| **n != "gone.obj") {
            let one = read(&dir.path().join(name)).unwrap();
            let got = got.as_ref().unwrap();
            let count = |m: &Model| m.meshes.iter().map(|x| x.indices.len()).sum::<usize>();
            assert_eq!(count(got), count(&one), "{name}");
        }
    }
}
