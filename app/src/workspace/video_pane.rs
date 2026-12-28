//! The Video panel (`docs/video-plan.md` §14): the videos of the folder in
//! front, the desk one of them is edited on, and what both ask of the app.
//! The panel itself is `bhippi_video_ui::Studio`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_ui::icons::Icon;
use bhippi_ui::theme::Theme;
use bhippi_ui::videos::Beside;
use bhippi_ui::{ChatRequest, ChatView};
use bhippi_video_ui::agents::play::Others;
use bhippi_video_ui::desk::Moment;
use bhippi_video_ui::studio::VIDEOS;
use bhippi_video_ui::{DeskEvent, Studio, StudioEvent, agents, copies, exports};
use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, StyleRefinement, Subscription,
    Task, Window, prelude::*,
};

use super::tasks_pane::{stop_square, summary_row};
use super::{PaneTab, PanelKey, Workspace};

/// Setting: how high the timeline is and whether it is shown: `320 on`; `-`
/// for what nobody has changed.
const TIMELINE_KEY: &str = "video.timeline";
/// Setting, one for each folder: the video that is open there.
const OPEN_KEY: &str = "video.open";
/// So many folders keep what they show.
const MOST: usize = 4;
/// So long a closed panel stays as it was left.
const STAYS: Duration = Duration::from_secs(5 * 60);

/// How often the list of exports in the background is said anew.
const READS: Duration = Duration::from_millis(250);

/// What the Video panel shall show.
pub(super) enum Go {
    Open(PathBuf),
    /// A new video, so wide and high.
    New([u32; 2]),
    /// A new video with this film in it.
    Of(PathBuf),
}

#[derive(Default)]
pub(super) struct VideoPane {
    /// One for each folder; the one in front is the last.
    studios: Vec<(Entity<Studio>, Subscription)>,
    /// The panel is closed: they go after a while.
    rests: Option<Task<()>>,
    /// What agents do in a demo run.
    others: Option<Others>,
    /// Whether the job of a demo run is done.
    pub(super) job: Option<bool>,
}

/// What an agent does with this tool, for the header of the panel.
pub(super) fn work(tool: &str) -> &'static str {
    match tool {
        "video_status" | "video_read" => "Reading the video",
        "video_build" => "Making the first cut",
        "video_run" => "Editing",
        "video_look" => "Looking at it",
        "video_hear" => "Listening",
        "video_find" => "Searching",
        "video_try" => "Trying versions",
        "video_check" => "Checking",
        "video_export" => "Exporting",
        _ => "Video tool",
    }
}

type Kept = (Option<f32>, Option<bool>);

fn timeline_text((high, shown): Kept) -> String {
    let high = high.map_or("-".into(), |h| format!("{h:.0}"));
    let shown = shown.map_or("-", |on| if on { "on" } else { "off" });
    format!("{high} {shown}")
}

fn read_timeline(text: &str) -> Option<Kept> {
    let (high, shown) = text.split_once(' ')?;
    let high = high.parse::<f32>().ok().filter(|h| (1.0..=4_000.0).contains(h));
    let shown = match shown {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    Some((high, shown))
}

fn open_key(folder: &Path) -> String {
    format!("{OPEN_KEY}:{}", folder.display())
}

impl Workspace {
    /// The folder whose videos are shown: the one of the chat in front, or of
    /// the one that sent it out. With no chat there, the one that was shown
    /// last, or the project's.
    fn video_folder(&self, cx: &App) -> Option<PathBuf> {
        let chat = self.focused_chat_id().and_then(|id| self.chat_folder(&self.leads(&id)));
        let last = || self.video.studios.last().map(|(s, _)| s.read(cx).folder().to_path_buf());
        chat.or_else(last).or_else(|| {
            let id = self.panel_project_id()?;
            self.projects.iter().find(|p| p.id == id).map(|p| PathBuf::from(&p.path))
        })
    }

    /// The videos of the folder in front, made when they are seen for the
    /// first time. `last`: a new one shows the video that was open there the
    /// last time.
    fn studio_in_front(&mut self, last: bool, cx: &mut Context<Self>) -> Option<Entity<Studio>> {
        let folder = self.video_folder(cx)?;
        let at = self.video.studios.iter().position(|(s, _)| s.read(cx).folder() == folder);
        if at.is_none_or(|at| at + 1 < self.video.studios.len()) {
            // Another one was in front until now.
            self.put_videos_away(cx);
            let one = match at {
                Some(at) => self.video.studios.remove(at),
                None => self.new_studio(&folder, last, cx),
            };
            self.video.studios.push(one);
            if self.video.studios.len() > MOST {
                drop(self.video.studios.remove(0));
            }
        }
        self.video.studios.last().map(|(studio, _)| studio.clone())
    }

    fn new_studio(
        &self,
        folder: &Path,
        last: bool,
        cx: &mut Context<Self>,
    ) -> (Entity<Studio>, Subscription) {
        let read = |key: &str| crate::prefs::get(&self.store, key);
        let kept = read(TIMELINE_KEY).as_deref().and_then(read_timeline);
        let open = last.then(|| read(&open_key(folder))).flatten().filter(|p| !p.is_empty());
        let studio = cx.new(|cx| {
            let mut studio = Studio::new(folder.into(), copies::folder(folder), cx);
            if let Some(kept) = kept {
                studio.keep(kept, cx);
            }
            if let Some(open) = open {
                studio.bring(&folder.join(open), cx);
            }
            studio
        });
        let watch = cx.subscribe(&studio, |this, studio, event: &StudioEvent, cx| {
            this.studio_says(&studio, event, cx);
        });
        (studio, watch)
    }

    fn put_videos_away(&self, cx: &mut Context<Self>) {
        if let Some((studio, _)) = self.video.studios.last() {
            studio.update(cx, |studio, cx| studio.put_away(cx));
        }
    }

    /// The panel's content.
    pub(super) fn video_view(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        self.video.rests = None;
        let corners = self.tool_corners(PaneTab::Video);
        let Some(studio) = self.studio_in_front(true, cx) else {
            return bhippi_ui::empty::empty_state(
                Icon::Film,
                "No project open",
                "Open a project to see its videos here.",
                theme,
            );
        };
        studio.update(cx, |studio, cx| studio.set_corners(corners, cx));
        // A chat that writes does not draw the videos anew.
        AnyView::from(studio).cached(StyleRefinement::default().size_full()).into_any_element()
    }

    /// What stands in the panel's header while a video or a film is open.
    pub(super) fn video_head(
        &mut self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let studio = self.studio_in_front(true, cx)?;
        studio.update(cx, |studio, cx| studio.head(theme, cx))
    }

    /// The panel was closed. It stays as it was left for a while, for somebody
    /// who opens it again.
    pub(super) fn videos_closed(&mut self, cx: &mut Context<Self>) {
        self.put_videos_away(cx);
        self.video.rests = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, _| this.video.studios.clear());
        }));
    }

    /// New files came.
    pub(super) fn refresh_videos(&self, cx: &mut Context<Self>) {
        if self.is_panel_open(PaneTab::Video)
            && let Some((studio, _)) = self.video.studios.last()
        {
            studio.update(cx, |studio, cx| studio.refresh(cx));
        }
    }

    /// A video got another name or was deleted somewhere else.
    pub(super) fn video_moved(&self, from: &Path, to: Option<&Path>, cx: &mut Context<Self>) {
        for (studio, _) in &self.video.studios {
            studio.update(cx, |studio, cx| studio.moved(from, to, cx));
        }
    }

    /// Something in the panel has the whole screen.
    pub(super) fn is_video_full(&self, cx: &App) -> bool {
        self.video.studios.last().is_some_and(|(studio, _)| studio.read(cx).is_full(cx))
    }

    /// The keys belong to the panel.
    pub(super) fn video_takes_keys(&self, cx: &mut Context<Self>) {
        if let Some((studio, _)) = self.video.studios.last() {
            studio.update(cx, |studio, cx| studio.take_keys(cx));
        }
    }

    // ----------------------------------------------------- agents at work

    /// Hears from now on which videos agents work at.
    pub(super) fn watch_agents(cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        agents::watch(
            move |who, file, cx| {
                if let Some(chat) = agents::chat_of(who) {
                    let _ = this.update(cx, |this, cx| this.agent_at_video(chat, file, cx));
                }
            },
            cx,
        );
    }

    // --------------------------------------------------------- exports

    /// The list of what runs in the background follows the exports.
    pub(super) fn watch_exports(cx: &mut Context<Self>) {
        let news = exports::watch();
        cx.spawn(async move |this, cx| {
            while news.recv().await.is_ok() {
                // Nobody reads faster than that.
                cx.background_executor().timer(READS).await;
                while news.try_recv().is_ok() {}
                let told = this.update(cx, |this, cx| {
                    if this.is_panel_visible(PaneTab::Session)
                        || this.is_panel_visible(PaneTab::Tasks)
                    {
                        cx.notify();
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// What is being exported in this chat's project, as rows among what
    /// runs in the background.
    pub(super) fn export_rows(
        &self,
        chat: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let folder = self.chat_folder(&self.leads(chat));
        let jobs = folder.map(|folder| exports::running(&folder)).unwrap_or_default();
        let row = |job: exports::Job| {
            let (id, how) = (job.one.id, job.how());
            let name = format!("Export {}", job.name);
            let stop = stop_square(format!("export-stop-{id}").into(), theme);
            let stop = stop.on_click(move |_, _, cx| {
                cx.stop_propagation();
                exports::stop(id);
            });
            summary_row(format!("export-{id}"), Icon::Upload, name, how, theme)
                .child(stop)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.go_to_video(Go::Open(job.video.clone()), cx);
                }))
                .into_any_element()
        };
        jobs.into_iter().map(row).collect()
    }

    /// The one an agent works at, without taking the keys from anybody.
    pub(super) fn show_video(&mut self, file: &Path, cx: &mut Context<Self>) {
        let ours = self.video_folder(cx).is_some_and(|folder| file.starts_with(folder));
        let Some(studio) = self.studio_in_front(false, cx).filter(|_| ours) else { return };
        if studio.read(cx).shown(cx).as_deref() != Some(file) {
            studio.update(cx, |studio, cx| studio.bring(file, cx));
        }
    }

    /// The user holds something there: a clip, the pen.
    pub(super) fn is_video_in_hand(&self, cx: &App) -> bool {
        self.video.studios.last().is_some_and(|(studio, _)| studio.read(cx).is_in_hand(cx))
    }

    // --------------------------------------------- from other places here

    /// Shows this in the Video panel. From the Files panel, which showed the
    /// videos until now, it takes over the place.
    pub(super) fn go_to_video(&mut self, go: Go, cx: &mut Context<Self>) {
        let Some(studio) = self.studio_in_front(false, cx) else { return };
        studio.update(cx, |studio, cx| match go {
            Go::Open(path) => studio.open(&path, cx),
            Go::New(size) => studio.make(size, cx),
            Go::Of(film) => studio.make_of(&film, cx),
        });
        let video = PanelKey::Tool(PaneTab::Video);
        if !self.is_panel_open(PaneTab::Video) {
            if self.is_panel_visible(PaneTab::Files) {
                return self.swap_tool(PaneTab::Files, PaneTab::Video, cx);
            }
            self.panels.tools.push(PaneTab::Video);
        }
        if self.filled.as_ref().is_some_and(|key| *key != video) {
            self.set_filled(None, cx);
        }
        self.panels.focus = Some(video);
        if let Some(window) = self.panels.popped.get(&PaneTab::Video) {
            window.update(cx, |_, window, _| window.activate_window()).ok();
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// The agents shall make a video: the user says in the chat which.
    pub(super) fn ask_for_video(&mut self, cx: &mut Context<Self>) {
        self.tell_chat("Make a video:", Vec::new(), false, cx);
    }

    /// Puts words and files into the message box of the chat in front, where
    /// the user writes on, or sends them right away.
    pub(super) fn tell_chat(
        &mut self,
        text: &str,
        files: Vec<PathBuf>,
        send: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.focused_view() else {
            self.error = Some("Open a chat first: this goes into its message box.".into());
            cx.notify();
            return;
        };
        self.tell(&chat, text, files, send, cx);
    }

    fn tell(
        &mut self,
        chat: &Entity<ChatView>,
        text: &str,
        files: Vec<PathBuf>,
        send: bool,
        cx: &mut Context<Self>,
    ) {
        if send {
            chat.update(cx, |chat, cx| chat.send_for_user(text, files, cx));
        } else {
            chat.update(cx, |chat, cx| {
                chat.add_attachments(files, cx);
                chat.insert_text(text, cx);
            });
            let chat = chat.clone();
            cx.defer(move |cx| {
                if let Some(window) = cx.active_window() {
                    let _ =
                        window.update(cx, |_, window, cx| chat.read(cx).focus_input(window, cx));
                }
            });
        }
        // It has to be seen.
        if self.tool_filled() {
            self.set_filled(None, cx);
        }
        cx.notify();
    }

    // --------------------------------------------- what a chat asks for

    /// What the menus of this chat may offer: the videos of the chat that
    /// leads it. None: it stands beside none.
    pub(super) fn beside(&self, chat: &str, cx: &App) -> Option<Beside> {
        let folder = self.chat_folder(&self.leads(chat))?;
        let open = self.is_panel_open(PaneTab::Video);
        let studio = self.video.studios.last().map(|(studio, _)| studio.read(cx));
        match studio.filter(|s| open && s.folder() == folder) {
            Some(studio) => Some(studio.beside(cx)),
            None => folder.join(VIDEOS).is_dir().then(Beside::default),
        }
    }

    /// The picture, the pen, or the window for exports.
    pub(super) fn video_wanted(
        &mut self,
        chat: &str,
        what: &ChatRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let studio = self.studio_in_front(true, cx);
        let desk = studio.as_ref().and_then(|s| s.read(cx).desk()).cloned();
        if !self.is_panel_open(PaneTab::Video) || desk.is_none() {
            self.show_panel(PaneTab::Video, window, cx);
        }
        let Some(desk) = desk else {
            if let Some(studio) = studio {
                let wall = studio.read(cx).wall().clone();
                wall.update(cx, |wall, cx| wall.say("Open the video this is about", cx));
            }
            return;
        };
        match what {
            ChatRequest::VideoDraw => desk.update(cx, |desk, cx| desk.draw(true, cx)),
            ChatRequest::VideoExport => {
                desk.update(cx, |desk, cx| desk.open_export(window, cx));
            }
            _ => {
                let view = self.chat_view(chat).cloned();
                if let Some((view, moment)) = view.zip(desk.read(cx).this_moment(cx)) {
                    self.show_moment(view, moment, cx);
                }
            }
        }
    }

    /// Draws the picture behind the scenes and puts it into the message box.
    fn show_moment(&self, chat: Entity<ChatView>, moment: Moment, cx: &mut Context<Self>) {
        let words = format!("{} ", moment.words);
        let folder = bhippi_protocol::media_dir("images");
        let drawn = cx.background_spawn(async move { moment.keep(&folder) });
        cx.spawn(async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update(cx, |this, cx| match drawn {
                Ok(picture) => this.tell(&chat, &words, vec![picture], false, cx),
                Err(why) => {
                    this.error = Some(format!("The picture could not be made. {why}").into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // --------------------------------------------------- what is told

    fn studio_says(
        &mut self,
        studio: &Entity<Studio>,
        event: &StudioEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            StudioEvent::Shown => {
                self.keep_open_video(studio.read(cx), cx);
                let shown = studio.read(cx).shown(cx);
                self.video_chosen(shown.as_deref());
            }
            StudioEvent::Found => self.files_changed(cx),
            StudioEvent::Make => self.ask_for_video(cx),
            StudioEvent::Film(event) => self.film_says(event, cx),
            StudioEvent::Desk(event) => self.desk_says(studio, event, cx),
        }
    }

    fn files_changed(&mut self, cx: &mut Context<Self>) {
        if self.is_panel_open(PaneTab::Files) {
            self.refresh_browser(cx);
        }
    }

    fn desk_says(&mut self, studio: &Entity<Studio>, event: &DeskEvent, cx: &mut Context<Self>) {
        let desk = studio.read(cx).desk().map(|desk| desk.read(cx));
        let file = || desk.map(|d| d.cut().read(cx).path().to_path_buf()).into_iter().collect();
        match event {
            // The browser's page, a window of its own, steps aside.
            DeskEvent::Full(_) => cx.notify(),
            DeskEvent::Loud => self.keep_loudness(),
            DeskEvent::Kept => {
                self.keep_pref(TIMELINE_KEY, &timeline_text(studio.read(cx).kept()));
            }
            DeskEvent::Saved(_) => self.files_changed(cx),
            DeskEvent::Ask(id) => {
                if let Some(text) = desk.and_then(|d| d.about_clip(id, cx)) {
                    let file = file();
                    self.tell_chat(&text, file, false, cx);
                }
            }
            DeskEvent::Notes { ids, send } => {
                if let Some(text) = desk.and_then(|d| d.about_notes(ids, cx)) {
                    let file = file();
                    self.tell_chat(&text, file, *send, cx);
                }
            }
            // The panel goes there itself.
            DeskEvent::Wall => {}
        }
    }

    /// The next time this folder is in front, its video is open again.
    fn keep_open_video(&self, studio: &Studio, cx: &App) {
        // A film is only looked at.
        if studio.film().is_some() {
            return;
        }
        let shown = studio.shown(cx).unwrap_or_default();
        let shown = shown.strip_prefix(studio.folder()).unwrap_or(&shown);
        self.keep_pref(&open_key(studio.folder()), &shown.to_string_lossy());
    }

    pub(super) fn keep_pref(&self, key: &str, text: &str) {
        if let Err(err) = crate::prefs::set(&self.store, key, text) {
            crate::diagnostics::log(&format!("could not keep {key}: {err}"));
        }
    }

    // --------------------------------------------------- for demo runs

    /// Whether this much of the panel is there; `None` while it is not open.
    pub(super) fn smoke_video_there(&self, what: &str, cx: &App) -> Option<bool> {
        self.smoke_studio()?.read(cx).there(what, cx)
    }

    /// Others do the next of their steps (`agents::play`), sent out by the
    /// chat in front.
    pub fn smoke_others(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        let project = self.video_folder(cx)?;
        let desk = self.smoke_studio().and_then(|studio| studio.read(cx).desk());
        let shown = desk.map(|desk| desk.read(cx).cut().clone());
        let lead = self.focused_chat_id()?;
        let others = self.video.others.get_or_insert_with(|| Others::told(&lead));
        others.next(shown, &project.join(VIDEOS), &copies::folder(&project), cx)
    }

    pub(super) fn smoke_video_state(&self, cx: &App) -> Option<String> {
        Some(self.smoke_studio()?.read(cx).state(cx))
    }

    pub(super) fn smoke_studio(&self) -> Option<&Entity<Studio>> {
        let open = self.is_panel_open(PaneTab::Video);
        self.video.studios.last().filter(|_| open).map(|(studio, _)| studio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timeline_comes_back_as_it_was() {
        for kept in [(Some(320.), Some(true)), (None, Some(false)), (Some(80.), None), (None, None)]
        {
            assert_eq!(read_timeline(&timeline_text(kept)), Some(kept));
        }
        assert_eq!(read_timeline("NaN maybe"), Some((None, None)));
        assert_eq!(read_timeline(""), None);
    }

    /// Every tool for videos says in the panel's header what is going on.
    #[test]
    fn work_is_named() {
        assert_eq!(work("video_run"), "Editing");
        assert_eq!(work("video_something"), "Video tool");
    }
}
