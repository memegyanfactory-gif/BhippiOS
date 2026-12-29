//! What an agent works on is shown where it can be seen, while the work goes
//! on (`docs/video-plan.md` §13.8): a video in the Video panel, a game in the
//! Game panel, a phone app in the Mobile panel, pages in the Browser. One
//! panel at a time opens by itself and never under the user's hands; what
//! the user closes or chooses stays so until that work is done.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bhippi_protocol::{AgentEvent, ChatStatus};
use bhippi_video_ui::agents;
use gpui::{AppContext as _, Context, Task};

use super::panel_layout as pl;
use super::{PaneTab, PanelKey, Workspace};

/// One panel makes way for the next at the earliest after this.
const KEEPS: Duration = Duration::from_secs(10);
/// The user's hands have to be still for so long.
const STILL: Duration = Duration::from_millis(1500);
/// What could not open yet is looked at again so often.
const AGAIN: Duration = Duration::from_millis(600);
/// While files are written the folder is looked at so often.
const LOOKS: Duration = Duration::from_secs(5);

/// What a folder holds that can be seen in a panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Made {
    game: bool,
    app: bool,
    video: bool,
    /// Nothing is built here: no code, at most material.
    free: bool,
}

/// What says that a program is built in a folder.
const PROGRAM: [&str; 18] = [
    "package.json",
    "cargo.toml",
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "cmakelists.txt",
    "makefile",
    "pubspec.yaml",
    "composer.json",
    "gemfile",
    "index.html",
    "src",
    "lib",
    "app",
];

impl Made {
    fn of(folder: &Path) -> Self {
        let games = bhippi_game::find::games(folder);
        let builds = std::fs::read_dir(folder).into_iter().flatten().flatten().any(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            PROGRAM.contains(&&*name) || name.ends_with(".sln") || name.ends_with(".csproj")
        });
        Self {
            game: !games.is_empty(),
            app: bhippi_mobile::project_in(folder).is_some_and(|p| p.is_phone_app()),
            video: bhippi_video_tools::has_video(folder),
            free: !builds,
        }
    }

    /// What is wished for belongs into this folder.
    fn suits(self, tab: PaneTab) -> bool {
        self.free
            || match tab {
                PaneTab::Video => self.video,
                PaneTab::Game => self.game,
                PaneTab::Mobile => self.app,
                _ => false,
            }
    }

    /// The panels that show what was not there before.
    fn since(self, before: Self) -> Vec<PaneTab> {
        let all = [
            (self.video && !before.video, PaneTab::Video),
            (self.game && !before.game, PaneTab::Game),
            (self.app && !before.app, PaneTab::Mobile),
        ];
        all.into_iter().filter(|(new, _)| *new).map(|(_, tab)| tab).collect()
    }
}

const MAKES: [&str; 26] = [
    "make", "making", "create", "build", "edit", "cut", "produce", "render", "animate", "generate",
    "compose", "design", "develop", "do", "start", "begin", "turn", "want", "need", "give", "add",
    "put", "finish", "write", "code", "try",
];
const VIDEOS: [&str; 19] = [
    "video",
    "videos",
    "trailer",
    "trailers",
    "teaser",
    "montage",
    "movie",
    "film",
    "reel",
    "reels",
    "shorts",
    "tiktok",
    "vlog",
    "slideshow",
    "footage",
    "clip",
    "clips",
    "subtitles",
    "captions",
];
const GAMES: [&str; 7] =
    ["game", "games", "platformer", "shooter", "roguelike", "rpg", "metroidvania"];
const PHONES: [&str; 11] = [
    "phone", "mobile", "android", "ios", "iphone", "ipad", "apk", "flutter", "kotlin", "swift",
    "expo",
];
/// With one of these it is about a program, whatever else is named.
const PROGRAMS: [&str; 26] = [
    "website",
    "websites",
    "site",
    "web",
    "webpage",
    "page",
    "pages",
    "api",
    "server",
    "backend",
    "script",
    "program",
    "plugin",
    "extension",
    "library",
    "bot",
    "database",
    "component",
    "cli",
    "software",
    "function",
    "bug",
    "test",
    "tests",
    "crate",
    "package",
];
/// Behind a video word these make a part of a program of it.
const PARTS: [&str; 20] = [
    "app",
    "apps",
    "player",
    "editor",
    "section",
    "call",
    "calls",
    "chat",
    "converter",
    "downloader",
    "feature",
    "tab",
    "panel",
    "pane",
    "button",
    "upload",
    "stream",
    "streaming",
    "tool",
    "engine",
];
const QUESTIONS: [&str; 14] = [
    "what", "why", "how", "who", "when", "where", "which", "is", "are", "does", "did", "was",
    "explain", "should",
];

/// The panel for what somebody plainly asks to be made. `None` when it is not
/// plain: then the work itself shows it.
fn wish(text: &str) -> Option<PaneTab> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let words: Vec<&str> = words.take(60).collect();
    if QUESTIONS.contains(words.first()?) || words.iter().any(|w| PROGRAMS.contains(w)) {
        return None;
    }
    let made = words.iter().position(|w| MAKES.contains(w))?;
    // The first thing that is named behind it is what shall be made.
    for (i, word) in words.iter().enumerate().skip(made + 1) {
        let next = words.get(i + 1).copied().unwrap_or_default();
        if VIDEOS.contains(word) && GAMES.contains(&next) || GAMES.contains(word) {
            return (!PARTS.contains(&next)).then_some(PaneTab::Game);
        }
        if VIDEOS.contains(word) {
            return (!PARTS.contains(&next)).then_some(PaneTab::Video);
        }
        if matches!(*word, "app" | "apk") {
            return words.iter().any(|w| PHONES.contains(w)).then_some(PaneTab::Mobile);
        }
    }
    None
}

/// The panels to open after a turn: `before` is what there was when it began
/// (`None`: not known), `used` the panels whose tools were used, `shown`
/// whether panels were opened for this folder already.
fn to_open(before: Option<Made>, now: Made, used: &[PaneTab], shown: bool) -> Vec<PaneTab> {
    let made = before.map(|b| now.since(b)).unwrap_or_default();
    let there =
        [(now.game, PaneTab::Game), (now.app, PaneTab::Mobile), (now.video, PaneTab::Video)];
    let there = there.into_iter().filter(|(is, _)| *is).map(|(_, tab)| tab);
    let worked = there.clone().any(|tab| used.contains(&tab));
    if made.is_empty() && (shown || !worked) {
        return Vec::new();
    }
    // A game and an app of one folder belong together. A video stands for
    // itself.
    let runs = |tab: &PaneTab| *tab != PaneTab::Video;
    let of = |tab: &PaneTab| made.contains(tab) || used.contains(tab);
    let any = there.clone().any(|tab| runs(&tab) && of(&tab));
    there.filter(|tab| if runs(tab) { any } else { of(tab) }).collect()
}

/// The video that is worked at, for one piece of work.
struct AtVideo {
    file: PathBuf,
    /// The chat that works at it.
    chat: String,
    since: Instant,
}

/// A piece of work: what a chat that leads was asked to do, with all those it
/// sent out for it.
#[derive(Default)]
struct Work {
    /// What there was when it began.
    before: Option<Made>,
    looked: Option<Instant>,
    /// The chats that work on it right now.
    busy: HashSet<String>,
    /// Panels whose tools were used, or that show what is made.
    used: Vec<PaneTab>,
    /// Those that shall open.
    wants: Vec<PaneTab>,
    /// Those the user closed meanwhile.
    closed: Vec<PaneTab>,
    video: Option<AtVideo>,
    /// The user has another video open and keeps it.
    chosen: bool,
}

#[derive(Default)]
pub(super) struct Previews {
    /// By the chat that leads.
    work: HashMap<String, Work>,
    /// What the user said last, until the turn begins.
    said: HashMap<String, String>,
    /// Folders whose panels were opened after a turn.
    shown: HashSet<PathBuf>,
    /// The panel that opened by itself last.
    own: Option<(PaneTab, Instant)>,
    /// The video that was brought last.
    brought: Option<PathBuf>,
    typed: Option<Instant>,
    waits: Option<Task<()>>,
}

impl Previews {
    /// Other panels are there now: none of them opened by itself.
    pub(super) fn forget_own(&mut self) {
        self.own = None;
    }
}

fn works(status: ChatStatus) -> bool {
    matches!(status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
}

impl Workspace {
    /// The chat that leads what this one does: itself, unless it is a
    /// sub-chat.
    pub(super) fn leads(&self, chat: &str) -> String {
        let find = |id: &str| self.chats.iter().find(|c| c.id == id);
        let mut at = find(chat);
        for _ in 0..16 {
            let parent = at.filter(|c| c.origin.is_subchat()).and_then(|c| {
                let parent = find(c.parent_chat_id.as_deref()?)?;
                (parent.project_id == c.project_id).then_some(parent)
            });
            let Some(parent) = parent else { break };
            at = Some(parent);
        }
        at.map_or_else(|| chat.to_string(), |c| c.id.clone())
    }

    fn front_lead(&self) -> Option<String> {
        self.focused_chat_id().map(|id| self.leads(&id))
    }

    // ------------------------------------------------------ what happens

    /// The user says this in a chat.
    pub(super) fn note_wish(&mut self, chat: &str, text: &str) {
        self.previews.said.insert(chat.into(), text.into());
    }

    /// A key was pressed somewhere in the window.
    pub fn typed(&mut self) {
        self.previews.typed = Some(Instant::now());
    }

    /// A turn began or ended.
    pub(super) fn follow_previews(
        &mut self,
        chat: &str,
        before: ChatStatus,
        after: ChatStatus,
        cx: &mut Context<Self>,
    ) {
        if works(before) == works(after) {
            return;
        }
        let (lead, began) = (self.leads(chat), works(after));
        let said = self.previews.said.remove(chat);
        if began && lead == chat {
            self.previews.work.insert(lead.clone(), Work::default());
        }
        let work = self.previews.work.entry(lead.clone()).or_default();
        if began {
            work.busy.insert(chat.into());
        } else {
            work.busy.remove(chat);
            agents::rest(chat, cx);
        }
        let Some(folder) = self.chat_folder(chat) else { return };
        let chat = chat.to_string();
        cx.spawn(async move |this, cx| {
            let at = folder.clone();
            let now = cx.background_spawn(async move { Made::of(&at) }).await;
            let _ = this.update(cx, |this, cx| {
                if !began {
                    return this.turn_ended(&chat, &lead, folder, now, cx);
                }
                let work = this.previews.work.entry(lead).or_default();
                work.before.get_or_insert(now);
                let wish = said.and_then(|text| wish(&text)).filter(|tab| now.suits(*tab));
                if let Some(tab) = wish {
                    this.show_work(&chat, tab, cx);
                }
            });
        })
        .detach();
    }

    /// What is new in the folder opens, and what was worked on, once.
    fn turn_ended(
        &mut self,
        chat: &str,
        lead: &str,
        folder: PathBuf,
        now: Made,
        cx: &mut Context<Self>,
    ) {
        let work = self.previews.work.entry(lead.into()).or_default();
        let was = work.before;
        if chat == lead {
            work.before = Some(now);
        }
        let shown = self.previews.shown.contains(&folder);
        let mut tabs = to_open(was, now, &work.used, shown);
        tabs.retain(|tab| !work.closed.contains(tab));
        if tabs.is_empty() {
            return;
        }
        for tab in tabs {
            if !work.wants.contains(&tab) {
                work.wants.push(tab);
            }
        }
        self.previews.shown.insert(folder);
        self.open_wanted(cx);
    }

    /// An agent finished a step: what it wrote may be there to be seen. While
    /// it works the folder is looked at now and then.
    pub(super) fn look_for_new(&mut self, chat: &str, event: &AgentEvent, cx: &mut Context<Self>) {
        if !matches!(event, AgentEvent::ToolEnd { .. } | AgentEvent::FileChanged { .. }) {
            return;
        }
        let lead = self.leads(chat);
        let Some(work) = self.previews.work.get_mut(&lead) else { return };
        if work.before.is_none() || work.looked.is_some_and(|at| at.elapsed() < LOOKS) {
            return;
        }
        work.looked = Some(Instant::now());
        let Some(folder) = self.chat_folder(chat) else { return };
        let chat = chat.to_string();
        cx.spawn(async move |this, cx| {
            let now = cx.background_spawn(async move { Made::of(&folder) }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(work) = this.previews.work.get_mut(&lead) else { return };
                let new = work.before.map(|was| now.since(was)).unwrap_or_default();
                if let Some(tab) = new.first() {
                    work.before = Some(now);
                    this.show_work(&chat, *tab, cx);
                }
            });
        })
        .detach();
    }

    /// An agent uses the browser; which one is not said.
    pub(super) fn agent_browses(&mut self, cx: &mut Context<Self>) {
        let known: Vec<String> = self
            .surface_work
            .iter()
            .filter(|(_, _, tab, ..)| *tab == PaneTab::Browser)
            .map(|(chat, ..)| chat.clone())
            .collect();
        let Some(front) = self.front_lead() else { return };
        let busy = self.previews.work.get(&front).is_some_and(|w| !w.busy.is_empty());
        if known.iter().any(|chat| self.leads(chat) == front) || known.is_empty() && busy {
            self.show_work(&front, PaneTab::Browser, cx);
        }
    }

    // -------------------------------------------------------- panels

    /// What this chat does can be seen in that panel.
    pub(super) fn show_work(&mut self, chat: &str, tab: PaneTab, cx: &mut Context<Self>) {
        let work = self.previews.work.entry(self.leads(chat)).or_default();
        if !work.used.contains(&tab) {
            work.used.push(tab);
            // The dot on the panel's button.
            cx.notify();
        }
        if !work.closed.contains(&tab) && work.wants != [tab] {
            work.wants = vec![tab];
        }
        self.open_wanted(cx);
    }

    /// Opens what the chat in front works on, as soon as that disturbs
    /// nobody. Another chat's waits until it is in front.
    pub(super) fn open_wanted(&mut self, cx: &mut Context<Self>) {
        let Some(lead) = self.front_lead() else { return };
        let open = self.panels.tools.clone();
        let Some(work) = self.previews.work.get_mut(&lead) else { return };
        work.wants.retain(|tab| !open.contains(tab));
        let Some(&tab) = work.wants.first() else { return };
        if !crate::prefs::panels_open(&self.store) {
            return work.wants.clear();
        }
        // The user has made this screen what it is: the dot is enough.
        if self.mission_focused() || self.filled().is_some() {
            return;
        }
        if self.has_hands_full(cx) {
            return self.try_again(AGAIN, cx);
        }
        let own = self.previews.own.filter(|(own, _)| self.panels.tools.contains(own));
        if let Some((_, since)) = own.filter(|(_, since)| since.elapsed() < KEEPS) {
            return self.try_again(KEEPS.saturating_sub(since.elapsed()) + AGAIN, cx);
        }
        // Whatever opened by itself before makes way, unless the user has
        // begun to use it.
        let gives = own.map(|(own, _)| own).filter(|own| {
            self.panels.focus != Some(PanelKey::Tool(*own)) && !self.panels.popped.contains_key(own)
        });
        let (w, h) = self.panels.settled;
        let more = self.panel_keys().len() + 1;
        let fits = pl::fit_grid(more, w, h).is_none_or(|fit| !fit.scrolls());
        if let Some(old) = gives {
            let focus = self.panels.focus.clone();
            self.leave_panel(old, cx);
            self.swap_tool(old, tab, cx);
            self.panels.focus = focus;
        } else if fits {
            self.panels.tools.push(tab);
        } else {
            // No room: the dot is enough.
            if let Some(work) = self.previews.work.get_mut(&lead) {
                work.wants.clear();
            }
            return;
        }
        self.previews.own = Some((tab, Instant::now()));
        self.refresh_pane_headers(cx);
        self.bring_video(cx);
        cx.notify();
        // One that was made together with it.
        self.try_again(AGAIN, cx);
    }

    /// The user types, draws, drags or talks: nothing moves now.
    pub(super) fn has_hands_full(&self, cx: &mut Context<Self>) -> bool {
        self.previews.typed.is_some_and(|at| at.elapsed() < STILL)
            || cx.has_active_drag()
            || self.focused_view().is_some_and(|chat| chat.read(cx).is_dictating())
            || self.is_video_in_hand(cx)
    }

    fn try_again(&mut self, after: Duration, cx: &mut Context<Self>) {
        if self.previews.waits.is_some() {
            return;
        }
        self.previews.waits = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                this.previews.waits = None;
                this.open_wanted(cx);
            });
        }));
    }

    /// The user opened or closed a panel: so it stays while this work goes on.
    pub(super) fn panel_chosen(&mut self, tab: PaneTab, open: bool) {
        self.previews.own.take_if(|(own, _)| *own == tab);
        let Some(work) = self.front_lead().and_then(|l| self.previews.work.get_mut(&l)) else {
            return;
        };
        work.wants.retain(|t| *t != tab);
        work.closed.retain(|t| *t != tab);
        if !open {
            work.closed.push(tab);
        }
    }

    /// Agents of the chat in front work on something this panel would show.
    pub fn is_worked_at(&self, tab: PaneTab) -> bool {
        let work = self.front_lead().and_then(|lead| self.previews.work.get(&lead));
        work.is_some_and(|w| !w.busy.is_empty() && w.used.contains(&tab))
            && !self.is_panel_visible(tab)
            && !self.panels.popped.contains_key(&tab)
    }

    // --------------------------------------------------------- videos

    /// This chat works at that video.
    pub(super) fn agent_at_video(&mut self, chat: &str, file: &Path, cx: &mut Context<Self>) {
        let work = self.previews.work.entry(self.leads(chat)).or_default();
        let new = match &work.video {
            None => true,
            Some(at) if at.file == file => false,
            // It goes on to another one, or whoever worked at the one before
            // is done.
            Some(at) => {
                at.since.elapsed() >= KEEPS && (at.chat == chat || !work.busy.contains(&at.chat))
            }
        };
        if new {
            let (file, chat) = (file.to_path_buf(), chat.to_string());
            work.video = Some(AtVideo { file, chat, since: Instant::now() });
        }
        self.show_work(chat, PaneTab::Video, cx);
        if new {
            self.bring_video(cx);
        }
    }

    /// The Video panel shows the video that is worked at.
    pub(super) fn bring_video(&mut self, cx: &mut Context<Self>) {
        if !self.is_panel_open(PaneTab::Video) {
            return;
        }
        let work = self.front_lead().and_then(|lead| self.previews.work.get(&lead));
        let Some(file) =
            work.filter(|w| !w.chosen).and_then(|w| Some(w.video.as_ref()?.file.clone()))
        else {
            return;
        };
        self.previews.brought = Some(file.clone());
        self.show_video(&file, cx);
    }

    /// The Video panel shows something else now.
    pub(super) fn video_chosen(&mut self, shown: Option<&Path>) {
        if shown == self.previews.brought.as_deref() {
            return;
        }
        let Some(work) = self.front_lead().and_then(|l| self.previews.work.get_mut(&l)) else {
            return;
        };
        let works_at = work.video.as_ref().map(|at| &*at.file);
        work.chosen = works_at.is_some() && works_at != shown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PaneTab::{Game, Mobile, Video};

    #[test]
    fn what_was_made_opens_where_it_runs() {
        let none = Made::default();
        let game = Made { game: true, ..none };
        let app = Made { app: true, ..none };
        let both = Made { app: true, ..game };
        assert_eq!(to_open(Some(none), game, &[], false), vec![Game]);
        assert_eq!(to_open(Some(none), app, &[], false), vec![Mobile]);
        assert_eq!(to_open(Some(none), both, &[], false), vec![Game, Mobile]);
        // A game added to an app: both run from the folder now.
        assert_eq!(to_open(Some(app), both, &[], true), vec![Game, Mobile]);
        // Worked on with the engine's tools: once, then the user's choice.
        assert_eq!(to_open(Some(game), game, &[Game], false), vec![Game]);
        assert!(to_open(Some(game), game, &[Game], true).is_empty());
        // Nothing to do with either, or nothing known of before.
        assert!(to_open(Some(game), game, &[], false).is_empty());
        assert!(to_open(None, game, &[], false).is_empty());
        assert!(to_open(Some(none), none, &[Game], false).is_empty());
        // A video stands for itself: the game beside it stays closed.
        let film = Made { video: true, ..game };
        assert_eq!(to_open(Some(game), film, &[], false), vec![Video]);
        assert_eq!(to_open(Some(film), film, &[Video], false), vec![Video]);
        assert_eq!(to_open(Some(film), film, &[Game], false), vec![Game]);
    }

    #[test]
    fn plain_wishes_are_understood() {
        for (text, tab) in [
            ("make a trailer from these clips", Video),
            ("Can you make a 30 second video about my trip?", Video),
            ("pls edit the footage into a short montage", Video),
            ("I want a TikTok from the beach recordings", Video),
            ("add subtitles to interview.mp4", Video),
            ("make a trailer for my game", Video),
            ("build a platformer with a fox", Game),
            ("make a video game where you drive a truck", Game),
            ("create a game about a movie star", Game),
            ("Build me an Android app that counts steps", Mobile),
            ("i need an app for my phone", Mobile),
        ] {
            assert_eq!(wish(text), Some(tab), "{text}");
        }
        for text in [
            "",
            "hi",
            "what is a video codec",
            "how do I make a video?",
            "fix the video player on the page",
            "make a website for my game",
            "add a video section to my app",
            "build a video editor",
            "make a to do app",
            "write a script that converts videos",
            "make the tests pass",
            "make it faster",
        ] {
            assert_eq!(wish(text), None, "{text}");
        }
    }

    #[test]
    fn a_wish_has_to_suit_the_folder() {
        let dir = std::env::temp_dir().join(format!("bhippi-wish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("videos")).unwrap();
        std::fs::write(dir.join("beach.mp4"), "").unwrap();
        let clips = Made::of(&dir);
        assert!(clips.free && clips.suits(Video) && clips.suits(Game));
        // A program is built here: words alone open nothing.
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        let program = Made::of(&dir);
        assert!(!program.suits(Video) && !program.suits(Game));
        // Unless it holds a video already.
        std::fs::write(dir.join("videos/intro.video.json"), "{}").unwrap();
        let both = Made::of(&dir);
        assert!(both.suits(Video) && !both.suits(Game));
        assert_eq!(both.since(program), vec![Video]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
