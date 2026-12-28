//! A chat may work in a folder of its own, a git worktree, while the video is
//! in the project. That folder goes away once its work is merged, so what
//! such a chat puts into the video is copied into the project first.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use bhippi_media::Problem;
use bhippi_video::args;

use crate::Ask;
use crate::which::plain;

impl Ask<'_> {
    /// A file to read, from the chat's own folder or from the project.
    pub fn file(&self, name: &str) -> Result<PathBuf, Problem> {
        match self.own.as_ref().and_then(|own| own.read(name).ok()) {
            Some(path) => Ok(path),
            None => self.place.read(name),
        }
    }

    /// The same one as it goes into the video: in the project, to stay.
    pub fn material(&self, name: &str) -> Result<PathBuf, Problem> {
        let path = self.file(name)?;
        let Some(own) = &self.own else { return Ok(path) };
        match below(&path, &own.folder) {
            Some(rest) => kept(&path, &rest, self.project()),
            None => Ok(path),
        }
    }

    /// Commands with the files they name brought along. A trial leaves them
    /// where they are.
    pub fn brought(&self, commands: &str, dry: bool) -> Result<String, Problem> {
        let Some(own) = &self.own else { return Ok(commands.into()) };
        let mut text = commands.to_string();
        for name in named(commands) {
            let Ok(from) = own.read(&name) else { continue };
            let is = if dry { from } else { self.material(&name)? };
            let new = match below(&is, self.project()) {
                Some(rest) => rest.to_string_lossy().replace('\\', "/"),
                None => plain(&is).to_string_lossy().replace('\\', "/"),
            };
            if new != name {
                text = text.replace(&name, &new);
            }
        }
        Ok(text)
    }
}

/// Every word of the commands that may be a file.
fn named(commands: &str) -> Vec<String> {
    // What is wrong with them they say when they are done.
    let lines = args::read_lines(commands).unwrap_or_default();
    let all = lines.iter().flat_map(|l| l.bare.iter().chain(l.set.iter().map(|(_, raw)| raw)));
    let mut names: Vec<String> = all.flat_map(|raw| raw.parts()).collect();
    names.retain(|n| n.contains(['.', '/', '\\']));
    // Longer ones first: the shorter may be a part of them.
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names.dedup();
    names
}

/// Where a file is within a folder.
fn below(path: &Path, folder: &Path) -> Option<PathBuf> {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    real(path).strip_prefix(real(folder)).ok().map(Path::to_path_buf)
}

/// The file at the same place of the project, or beside another one that has
/// its name there.
fn kept(from: &Path, rest: &Path, project: &Path) -> Result<PathBuf, Problem> {
    let first = project.join(rest);
    let stem = first.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ending = first.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let others = (2..1000).map(|n| first.with_file_name(format!("{stem}-{n}{ending}")));
    for to in std::iter::once(first.clone()).chain(others) {
        if to.exists() {
            if same(from, &to) {
                return Ok(to);
            }
            continue;
        }
        let copied = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| {
            // Under another name until it is whole: others may be looking.
            let half = to.with_extension("part");
            fs::copy(from, &half)?;
            fs::rename(&half, &to)
        });
        return copied.map(|()| to).map_err(|e| {
            let message = format!("{} cannot be copied into the project: {e}.", from.display());
            Problem::new(
                "write_failed",
                message,
                "Put it into the project's media folder yourself.",
            )
        });
    }
    Err(Problem::new(
        "write_failed",
        "There are too many files with this name.",
        "Give it another.",
    ))
}

/// Whether two files hold the same.
fn same(a: &Path, b: &Path) -> bool {
    let long = |p: &Path| p.metadata().map(|m| m.len()).ok();
    if long(a).is_none() || long(a) != long(b) {
        return false;
    }
    let (Ok(mut a), Ok(mut b)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut x, mut y) = (vec![0; 1 << 18], vec![0; 1 << 18]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return true;
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}
