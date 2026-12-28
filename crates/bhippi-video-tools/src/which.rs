//! The videos of a project, and which of them an agent means.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use bhippi_film::found::gather_within;
use bhippi_film::live::Which;
use bhippi_geom::command::did_you_mean;
use bhippi_media::Problem;
use bhippi_media::args::{Args, Kind, Param, may};
use bhippi_video::store::stem;
use bhippi_video::{SUFFIX, is_video_file};

use crate::Ask;

/// Every tool that works on a video takes this.
pub const VIDEO: Param = may("video", Kind::Text, "Usual: the one you work on");

/// A large project is not gone through to its end.
const WITHIN: Duration = Duration::from_millis(1_200);
/// Only to know whether there is one.
const SHORT: Duration = Duration::from_millis(80);
const MOST: usize = 200;
/// So many are named in an answer.
const NAMED: usize = 12;

/// Every video that can be edited, the newest first.
pub fn all(project: &Path) -> Vec<PathBuf> {
    let found = gather_within(project, MOST, WITHIN, |path, _| is_video_file(path));
    found.into_iter().map(|f| f.path).collect()
}

/// Whether there is one in the first folders.
pub fn has_one(project: &Path) -> bool {
    !gather_within(project, 0, SHORT, |path, _| is_video_file(path)).is_empty()
}

/// How a file is named to an agent: from the project's folder on.
pub fn named(project: &Path, file: &Path) -> String {
    file.strip_prefix(project).unwrap_or(file).to_string_lossy().replace('\\', "/")
}

/// Without `..` in it, so that a file is known by one path.
pub fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// Only the file's own name.
pub fn last_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Names in a row, and how many more there are.
pub fn listed(project: &Path, all: &[PathBuf]) -> String {
    let mut out: Vec<String> = all.iter().take(NAMED).map(|f| named(project, f)).collect();
    if all.len() > NAMED {
        out.push(format!("{} more", all.len() - NAMED));
    }
    out.join(", ")
}

impl Ask<'_> {
    /// The video that is named; or else the one this chat worked on last; or
    /// else the one the user has open; or else the only one.
    pub fn which(&self, args: &Args) -> Result<Which, Problem> {
        if let Some(name) = args.text("video") {
            return self.called(name.trim());
        }
        if let Some(which) = self.last() {
            return Ok(which);
        }
        if let [one] = &self.videos().shown(self.project())[..] {
            return Ok(self.at(one));
        }
        let all = all(self.project());
        match &all[..] {
            [] => Err(Problem::new(
                "no_video",
                "This project has no video yet.",
                "video_run new=\"Name\" commands=… begins one; video_status says how.",
            )),
            [one] => Ok(self.at(one)),
            _ => Err(Problem::new(
                "which_video",
                format!("There are {} videos: {}.", all.len(), listed(self.project(), &all)),
                "Say which one with video=…",
            )),
        }
    }

    /// The one this chat worked on last, as long as it is there.
    pub fn last(&self) -> Option<Which> {
        let last = self.tools.memory().get(self.chat).and_then(|m| m.last.clone());
        last.filter(|f| f.is_file()).map(|f| self.at(&f))
    }

    pub fn at(&self, file: &Path) -> Which {
        let project = self.project();
        // With Bypass it may lie anywhere: then its own folder is what it
        // belongs to.
        let own = || {
            let folder = file.parent().unwrap_or(project);
            let is_videos = folder.file_name().is_some_and(|n| n == "videos");
            if is_videos { folder.parent().unwrap_or(folder) } else { folder }
        };
        let project = if file.starts_with(project) { project } else { own() };
        Which { file: file.into(), project: project.into() }
    }

    /// By its file, or by its name in any case.
    fn called(&self, name: &str) -> Result<Which, Problem> {
        let project = self.project();
        let ends = if is_video_file(Path::new(name)) { "" } else { SUFFIX };
        let there = [project.join(name), project.join(format!("{name}{ends}"))];
        let there = there.into_iter().find(|f| is_video_file(f) && f.is_file());
        if let Some(file) = there {
            let inside = file.starts_with(project) && !name.contains("..");
            if inside || self.place.open {
                return Ok(self.at(&file));
            }
            let message = format!("{name} is outside this chat's folder.");
            return Err(Problem::new("outside", message, "video_status names the videos here."));
        }
        let all = all(project);
        let low = name.trim_end_matches(SUFFIX).to_lowercase().replace('_', " ");
        let plain = |f: &PathBuf| stem(f).to_lowercase().replace(['_', '-'], " ");
        let low = low.replace('-', " ");
        let same: Vec<&PathBuf> = all.iter().filter(|f| plain(f) == low).collect();
        let like: Vec<&PathBuf> = all.iter().filter(|f| plain(f).contains(&low)).collect();
        match (&same[..], &like[..]) {
            ([one], _) | ([], [one]) => Ok(self.at(one)),
            _ => {
                let names: Vec<String> = all.iter().map(|f| stem(f)).collect();
                let near = did_you_mean(name, names.iter().map(String::as_str));
                let fix = match (near.first(), all.is_empty()) {
                    (Some(near), _) => format!("Did you mean \"{near}\"?"),
                    (None, true) => "video_run new=\"Name\" commands=… begins one.".into(),
                    (None, false) => format!("There are: {}.", listed(project, &all)),
                };
                let message = match like.len() {
                    0 => format!("There is no video \"{name}\"."),
                    n => format!("{n} videos are called like \"{name}\"."),
                };
                Err(Problem::new("not_found", message, fix))
            }
        }
    }
}
