//! Videos and sounds in the Files panel (`docs/video-plan.md` §14.6 and
//! §14.7): the wall of all videos in the folder in front, one of them in its
//! viewer, and what a viewer asks of the app. The viewer and the wall
//! themselves are in `bhippi-video-ui`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::theme::Theme;
use bhippi_video_ui::{FilmEvent, FilmView, Wall, WallEvent, copies, exports};
use gpui::{AnyElement, App, AppContext as _, Context, Entity, Window, prelude::*};

use super::files::{ShownModel, ShownView};
use super::video_pane::Go;
use super::{PaneTab, Workspace};

/// Setting: how loud films are, and whether they are quiet: `0.8 on`.
const LOUDNESS_KEY: &str = "video.loudness";
/// So long the panel waits for the first videos before it says that nothing
/// is open.
const WAITS: Duration = Duration::from_millis(350);

/// Whether a file opens in the viewer for videos and sounds.
pub(super) fn is_film_file(path: &Path) -> bool {
    bhippi_video_ui::is_film(path) || bhippi_video_ui::is_sound(path)
}

fn loudness_text((loud, quiet): (f32, bool)) -> String {
    format!("{loud:.2} {}", if quiet { "off" } else { "on" })
}

fn read_loudness(text: &str) -> Option<(f32, bool)> {
    let (loud, quiet) = text.split_once(' ')?;
    let loud = loud.parse::<f32>().ok().filter(|l| (0.0..=1.0).contains(l))?;
    Some((loud, quiet == "off"))
}

/// What goes into the message box before the question: the file itself is
/// attached.
fn question(name: &str, place: &str) -> String {
    if place.is_empty() { format!("About {name}:") } else { format!("In {name} at {place}:") }
}

/// Where copies of films are that belong to no project.
fn loose_copies() -> PathBuf {
    crate::diagnostics::data_dir().unwrap_or_else(std::env::temp_dir).join("cache/video")
}

impl Workspace {
    /// Films are as loud as they were the last time, and exports that were
    /// ready are still listed.
    pub(super) fn load_film_prefs(&self) {
        exports::set_notes(&self.data_dir.join("video"));
        let text = crate::prefs::get(&self.store, LOUDNESS_KEY);
        if let Some((loud, quiet)) = text.as_deref().and_then(read_loudness) {
            bhippi_video_ui::set_loudness(loud, quiet);
        }
    }

    /// From time to time, when nobody waits for anything: previews and pieces
    /// of exports that nobody needed for weeks go, in every project.
    pub(super) fn start_tidying_videos(&mut self, cx: &mut Context<Self>) {
        const FIRST: Duration = Duration::from_secs(3 * 60);
        const AGAIN: Duration = Duration::from_secs(12 * 3_600);
        cx.spawn(async move |this, cx| {
            let mut wait = FIRST;
            loop {
                cx.background_executor().timer(wait).await;
                wait = AGAIN;
                let folders = this.update(cx, |this, _| {
                    let own = this.projects.iter().map(|p| copies::folder(Path::new(&p.path)));
                    own.chain([loose_copies()]).collect::<Vec<_>>()
                });
                let Ok(folders) = folders else { break };
                cx.background_spawn(async move { folders.iter().for_each(|f| copies::tidy(f)) })
                    .await;
            }
        })
        .detach();
    }

    /// A viewer for this film or sound. Its copies are kept with the project;
    /// those of a file that belongs to none, with the app.
    pub(super) fn film_view(
        &self,
        file: PathBuf,
        project: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Entity<FilmView> {
        let kept = match project {
            Some(project) => copies::folder(project),
            None => loose_copies(),
        };
        let film = cx.new(|cx| FilmView::new(file, kept, cx));
        cx.subscribe(&film, |this, _, event, cx| this.film_says(event, cx)).detach();
        film
    }

    pub(super) fn film_says(&mut self, event: &FilmEvent, cx: &mut Context<Self>) {
        match event {
            // The browser's page, a window of its own, steps aside.
            FilmEvent::Full(_) => cx.notify(),
            FilmEvent::Saved(_) => self.refresh_browser(cx),
            FilmEvent::Loud => self.keep_loudness(),
            // The film goes to the chat in front, with the moment that is
            // meant; the user writes on from there.
            FilmEvent::Ask { path, place, .. } => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.tell_chat(&question(&name, place), vec![path.clone()], false, cx);
            }
        }
    }

    pub(super) fn keep_loudness(&self) {
        self.keep_pref(LOUDNESS_KEY, &loudness_text(bhippi_video_ui::loudness()));
    }

    /// The film in the Files panel.
    fn shown_film(&self) -> Option<&Entity<FilmView>> {
        match &self.browser.model {
            Some(ShownModel { view: ShownView::Film(film), .. }) => Some(film),
            _ => None,
        }
    }

    /// A film has the whole screen.
    pub fn is_film_full(&self, cx: &App) -> bool {
        let films = self.shown_film().into_iter().chain(self.side_film());
        films.into_iter().any(|film| film.read(cx).is_full()) || self.is_video_full(cx)
    }

    /// For demo runs: whether this much of the film or the wall is there.
    pub fn smoke_film_there(&self, what: &str, cx: &App) -> Option<bool> {
        if what == "job" {
            return self.video.job;
        }
        if let Some(there) = self.smoke_video_there(what, cx) {
            return Some(there);
        }
        if what == "wall" {
            return Some(self.wall_shown(cx).is_some_and(|wall| wall.read(cx).is_whole()));
        }
        match self.shown_film().or(self.side_film()) {
            Some(film) => film.read(cx).there(what),
            // One that is just being opened, or a panel that opens by itself.
            None => matches!(what, "picture" | "strip" | "desk" | "line").then_some(false),
        }
    }

    pub fn smoke_film_state(&self, cx: &App) -> Option<String> {
        if let Some(state) = self.smoke_video_state(cx) {
            return Some(state);
        }
        let film = self.shown_film().or(self.side_film()).map(|f| f.read(cx).state());
        film.or_else(|| Some(self.wall_shown(cx)?.read(cx).state()))
    }

    /// Smoke: videos in the Files panel (`docs/video-plan.md` VE1.9):
    /// `files-videos` (all of them), `files-video` (one of them, large),
    /// `files-video-tree` (opened from the list of files), `files-sound` and
    /// `files-video-side` (beside the chat). They are the films of our
    /// tests, or copies of those in the folder `BHIPPI_SMOKE_FILMS`.
    pub fn demo_films(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.focused_dir() else { return };
        let own = concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/bhippi-film/tests/films");
        let from = std::env::var_os("BHIPPI_SMOKE_FILMS").map_or_else(|| own.into(), PathBuf::from);
        let to = dir.join("videos");
        let _ = std::fs::create_dir_all(&to);
        for file in std::fs::read_dir(from).into_iter().flatten().flatten() {
            let path = file.path();
            if is_film_file(&path) {
                let _ = std::fs::copy(&path, to.join(file.file_name()));
            }
        }
        let first = |sound: bool| {
            let mut all: Vec<PathBuf> = std::fs::read_dir(&to)
                .into_iter()
                .flatten()
                .flatten()
                .map(|f| f.path())
                .filter(|p| is_film_file(p) && bhippi_video_ui::is_sound(p) == sound)
                .collect();
            all.sort();
            all.into_iter().next()
        };
        let Some(file) = first(show == "files-sound") else { return };
        if show == "files-video-side" {
            let card = bhippi_ui::file_cards::FileCard {
                path: file.to_string_lossy().into_owned(),
                action: bhippi_ui::file_cards::FileAction::Created,
                counts: None,
                lines: Vec::new(),
                proposed: false,
            };
            self.open_file_view(card, Some(dir), cx);
            return;
        }
        self.show_panel(PaneTab::Files, window, cx);
        self.refresh_browser(cx);
        if show != "files-videos" {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            self.open_file(&format!("videos/{name}"), window, cx);
            self.browser.wide = show == "files-video";
        }
    }

    // ----------------------------------------------------------- the wall

    /// Nothing else is open in the Files panel, or the wall lies before it.
    fn wall_in_front(&self, cx: &App) -> bool {
        self.browser.model.is_none() && (self.browser.wall_open || !self.is_editing(cx))
    }

    fn is_editing(&self, cx: &App) -> bool {
        self.browser.editor.as_ref().is_some_and(|e| e.read(cx).has_tabs())
    }

    /// The wall when it is what the Files panel shows: asked for, or for
    /// want of anything else when there are videos.
    pub(super) fn wall_shown(&self, cx: &App) -> Option<Entity<Wall>> {
        let wall = self.browser.wall.as_ref().filter(|_| self.wall_in_front(cx))?;
        (self.browser.wall_open || wall.read(cx).count() > 0).then(|| wall.clone())
    }

    /// Made when it may be seen for the first time.
    pub(super) fn ensure_wall(&mut self, cx: &mut Context<Self>) {
        if self.browser.wall.is_some() || !self.wall_in_front(cx) {
            return;
        }
        let Some(dir) = self.browser.dir.clone() else { return };
        let kept = copies::folder(&dir);
        let wall = cx.new(|cx| Wall::new(dir, kept, cx));
        cx.subscribe(&wall, |this, _, event: &WallEvent, cx| match event {
            WallEvent::Found => cx.notify(),
            WallEvent::Open(path) => {
                let Some(dir) = this.browser.dir.clone() else { return };
                let shown = path.strip_prefix(&dir).unwrap_or(path);
                let shown = shown.to_string_lossy().replace('\\', "/");
                this.show_film(shown, path.clone(), &dir, cx);
                // The list of files is not needed to come back.
                this.browser.wide = true;
            }
            // Everything that has a timeline is in the Video panel.
            WallEvent::Edit(path) => this.go_to_video(Go::Open(path.clone()), cx),
            WallEvent::Cut(path) => this.go_to_video(Go::Of(path.clone()), cx),
            WallEvent::New(size) => this.go_to_video(Go::New(*size), cx),
            WallEvent::Ask => this.ask_for_video(cx),
            WallEvent::Moved { from, to } => this.video_moved(from, to.as_deref(), cx),
        })
        .detach();
        self.browser.wall = Some(wall);
        self.browser.wall_since = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAITS).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// The folder is being looked through, and that only just began.
    pub(super) fn wall_may_come(&self, cx: &App) -> bool {
        let looks = self.browser.wall.as_ref().is_some_and(|w| !w.read(cx).is_ready());
        looks && self.browser.wall_since.is_some_and(|since| since.elapsed() < WAITS)
    }

    /// One video or sound in the Files panel, ready for its keys.
    pub(super) fn show_film(
        &mut self,
        path: String,
        file: PathBuf,
        project: &Path,
        cx: &mut Context<Self>,
    ) {
        let film = self.film_view(file.clone(), Some(project), cx);
        film.update(cx, |film, cx| film.take_keys(cx));
        self.browser.model = Some(ShownModel { path, abs: file, view: ShownView::Film(film) });
        self.browser.wide = false;
        cx.notify();
    }

    /// The film button of the Files panel: all videos, or back to what was
    /// open.
    pub(super) fn toggle_wall(&mut self, cx: &mut Context<Self>) {
        self.browser.wall_open = self.wall_shown(cx).is_none();
        self.browser.model = None;
        self.browser.wide = false;
        self.ensure_wall(cx);
        self.wall_comes(cx);
    }

    /// Closes what is open; the wall behind it looks for new videos.
    pub(super) fn close_shown(&mut self, cx: &mut Context<Self>) {
        self.browser.model = None;
        self.browser.wide = false;
        self.wall_comes(cx);
    }

    fn wall_comes(&mut self, cx: &mut Context<Self>) {
        if let Some(wall) = self.wall_shown(cx) {
            wall.update(cx, |wall, cx| {
                wall.refresh(cx);
                wall.take_keys(cx);
            });
        }
        cx.notify();
    }

    /// The wall is what comes to light when the film is closed.
    pub(super) fn wall_behind(&self, cx: &App) -> bool {
        let videos = self.browser.wall.as_ref().is_some_and(|w| w.read(cx).count() > 0);
        videos && (self.browser.wall_open || !self.is_editing(cx))
    }

    /// New files came: the wall looks too when somebody sees it.
    pub(super) fn refresh_wall(&self, cx: &mut Context<Self>) {
        if self.is_panel_open(PaneTab::Files)
            && let Some(wall) = self.browser.wall.clone().filter(|_| self.wall_in_front(cx))
        {
            wall.update(cx, |wall, cx| wall.refresh(cx));
        }
    }

    pub(super) fn wall_button(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let on = self.wall_shown(cx).is_some();
        kit::toggle_button_sm("files-videos", Icon::Film, on, theme)
            .tooltip(kit::tooltip("All videos"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_wall(cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use bhippi_ui::file_cards::FileKind;

    use super::*;

    #[test]
    fn loudness_comes_back() {
        for l in [(1.0, false), (0.35, true), (0.0, true)] {
            assert_eq!(read_loudness(&loudness_text(l)), Some(l));
        }
        for bad in ["", "1", "2 on", "-1 on", "x off", "NaN on"] {
            assert_eq!(read_loudness(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_question_names_the_file_and_the_moment() {
        assert_eq!(question("lake.mp4", "00:04:06"), "In lake.mp4 at 00:04:06:");
        assert_eq!(question("lake.mp4", ""), "About lake.mp4:");
    }

    /// The chat's cards name the same files videos and sounds as the viewer
    /// that opens them.
    #[test]
    fn cards_and_viewer_agree() {
        for end in bhippi_video_ui::FILMS {
            let name = format!("a/clip.{end}");
            assert_eq!(FileKind::of(&name), FileKind::Video, "{name}");
            assert!(is_film_file(Path::new(&name)));
        }
        for end in bhippi_video_ui::SOUNDS {
            let name = format!("a/song.{end}");
            assert_eq!(FileKind::of(&name), FileKind::Sound, "{name}");
            assert!(is_film_file(Path::new(&name)));
        }
        for name in ["a/app.ts", "a/anim.gif", "a/note.md", "a/video"] {
            assert!(!is_film_file(Path::new(name)), "{name}");
            assert!(!matches!(FileKind::of(name), FileKind::Video | FileKind::Sound), "{name}");
        }
    }
}
