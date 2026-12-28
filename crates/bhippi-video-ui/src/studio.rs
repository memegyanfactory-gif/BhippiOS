//! All videos of a project in one pane (`docs/video-plan.md` §14.1): the wall
//! with everything there is, the desk with the video somebody works on, or a
//! film to look at, one in the place of the other.
//!
//! Whoever shows it only has to give it room and listen: everything that
//! needs no chat happens in here.

use std::path::{Path, PathBuf};
use std::time::Instant;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, icon_button_sm, outline_button, tooltip};
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::status::motion;
use bhippi_ui::theme::{ICON, SPACE_MD, TEXT_HEADING, Theme, active_theme, with_alpha};
use bhippi_ui::videos::Beside;
use bhippi_video::Rate;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, NavigationDirection, Render, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};

use crate::cut::{Cut, CutEvent};
use crate::desk::{Desk, DeskEvent};
use crate::film_view::{FilmEvent, FilmView};
use crate::jobs::{self, Jobs, JobsEvent};
use crate::parts::not_the_second;
use crate::wall::{self, Wall, WallEvent};

/// Where the videos of a project are.
pub const VIDEOS: &str = "videos";
/// So long something takes to come in the place of something else.
const COMES: f32 = 0.16;

#[derive(Debug, Clone)]
pub enum StudioEvent {
    /// Another video is open now, or all of them are shown.
    Shown,
    /// There are more videos than before, or less.
    Found,
    /// The agents shall make one.
    Make,
    /// Something at the desk that needs the app.
    Desk(DeskEvent),
    /// The same for a film.
    Film(FilmEvent),
}

pub struct Studio {
    folder: PathBuf,
    copies: PathBuf,
    wall: Entity<Wall>,
    desk: Option<(Entity<Desk>, Subscription)>,
    /// The desk is covered by the wall: it is still as it was left.
    away: bool,
    film: Option<(Entity<FilmView>, Subscription)>,
    /// A new video is being made of a film.
    makes: Option<Task<()>>,
    /// The files that are being made.
    jobs: Entity<Jobs>,
    /// How the timeline of a desk is laid out.
    kept: (Option<f32>, Option<bool>),
    /// How round the pane is, its header with it: at the top left, the top
    /// right, the bottom right and the bottom left.
    corners: [f32; 4],
    /// The video that was open the last time is being looked for.
    looks: Option<Subscription>,
    /// Since when something else is shown, while that still comes,
    since: Option<Instant>,
    /// and also after that.
    came: Instant,
    _watch: [Subscription; 2],
}

impl EventEmitter<StudioEvent> for Studio {}

impl Studio {
    /// `folder` is the one of the project, `copies` where the copies of its
    /// films are kept.
    pub fn new(folder: PathBuf, copies: PathBuf, cx: &mut Context<Self>) -> Self {
        let wall = cx.new(|cx| Wall::new(folder.clone(), copies.clone(), cx));
        let jobs = cx.new(|cx| Jobs::new(folder.clone(), cx));
        let watch = [
            cx.subscribe(&wall, |this, _, e: &WallEvent, cx| this.wall_says(e, cx)),
            cx.subscribe(&jobs, |this, _, e: &JobsEvent, cx| this.jobs_say(e, cx)),
        ];
        Self {
            folder,
            copies,
            wall,
            desk: None,
            away: false,
            film: None,
            makes: None,
            jobs,
            kept: (None, None),
            corners: [0.; 4],
            looks: None,
            since: None,
            came: Instant::now(),
            _watch: watch,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn wall(&self) -> &Entity<Wall> {
        &self.wall
    }

    /// The desk, while it is shown.
    pub fn desk(&self) -> Option<&Entity<Desk>> {
        let shown = !self.away && self.film.is_none();
        self.desk.as_ref().filter(|_| shown).map(|(desk, _)| desk)
    }

    /// What a chat beside it is told about the video that is open.
    pub fn beside(&self, cx: &App) -> Beside {
        let desk = self.desk().map(|desk| desk.read(cx));
        Beside {
            name: desk.map(|desk| desk.name(cx).to_string()),
            at: desk.and_then(|desk| desk.clock(cx)),
        }
    }

    /// The film that is looked at.
    pub fn film(&self) -> Option<&Entity<FilmView>> {
        self.film.as_ref().map(|(film, _)| film)
    }

    /// The file of the video that is open.
    pub fn shown(&self, cx: &App) -> Option<PathBuf> {
        self.desk().map(|desk| desk.read(cx).cut().read(cx).path().to_path_buf())
    }

    /// The user holds something in the video: a clip, the pen.
    pub fn is_in_hand(&self, cx: &App) -> bool {
        self.desk().is_some_and(|desk| desk.read(cx).is_in_hand(cx))
    }

    /// Something in it has the whole screen.
    pub fn is_full(&self, cx: &App) -> bool {
        self.desk().is_some_and(|d| d.read(cx).is_full())
            || self.film().is_some_and(|f| f.read(cx).is_full())
    }

    /// The keys belong to whatever is shown.
    pub fn take_keys(&mut self, cx: &mut Context<Self>) {
        if let Some(film) = self.film() {
            film.update(cx, |film, cx| film.take_keys(cx));
        } else if let Some(desk) = self.desk() {
            desk.update(cx, |desk, cx| desk.take_keys(cx));
        } else {
            self.wall.update(cx, |wall, cx| wall.take_keys(cx));
        }
    }

    /// How high the timeline is and whether it is shown, from one start to
    /// the next.
    pub fn kept(&self) -> (Option<f32>, Option<bool>) {
        self.kept
    }

    pub fn keep(&mut self, kept: (Option<f32>, Option<bool>), cx: &mut Context<Self>) {
        self.kept = kept;
        if let Some((desk, _)) = &self.desk {
            desk.update(cx, |desk, _| desk.keep(kept));
        }
    }

    /// How round the pane is, its header with it: at the top left, the top
    /// right, the bottom right and the bottom left.
    pub fn set_corners(&mut self, corners: [f32; 4], cx: &mut Context<Self>) {
        if self.corners != corners {
            self.corners = corners;
            if let Some((desk, _)) = &self.desk {
                desk.update(cx, |desk, cx| desk.set_corners(corners, cx));
            }
            cx.notify();
        }
    }

    /// The files of the project may be others by now. While something else is
    /// shown that can wait: the wall looks when it comes back.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.desk().is_none() && self.film().is_none() {
            self.wall.update(cx, |wall, cx| wall.refresh(cx));
        }
    }

    /// For trials: whether something is there by now.
    pub fn there(&self, what: &str, cx: &App) -> Option<bool> {
        if what == "wall" {
            let shown = self.desk().is_none() && self.film().is_none();
            return Some(shown && self.wall.read(cx).is_whole());
        }
        // Files are being made, and all of them are ready.
        if ["makes", "made"].contains(&what) {
            return Some(crate::exports::is_busy() == (what == "makes"));
        }
        let desk = self.desk().and_then(|desk| desk.read(cx).there(what, cx));
        let film = self.film().and_then(|film| film.read(cx).there(what));
        desk.or(film).or(Some(false))
    }

    /// For trials: what it shows and does.
    pub fn state(&self, cx: &App) -> String {
        match (self.film(), self.desk()) {
            (Some(film), _) => film.read(cx).state(),
            (_, Some(desk)) => desk.read(cx).state(cx),
            _ => self.wall.read(cx).state(),
        }
    }

    /// The pane is closed.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        if let Some((desk, _)) = &self.desk {
            desk.update(cx, |desk, cx| desk.put_away(cx));
        }
        self.film = None;
    }

    // ---------------------------------------------------- what is shown

    /// Shows this video on the desk.
    pub fn open(&mut self, path: &Path, cx: &mut Context<Self>) {
        let cut = Cut::open(path, self.copies.clone(), cx);
        self.open_cut(cut, cx);
    }

    pub fn open_cut(&mut self, cut: Entity<Cut>, cx: &mut Context<Self>) {
        self.lay_out(cut, cx);
        self.comes(cx);
    }

    /// Shows a video nobody has clicked on: the one that was open the last
    /// time, or one that somebody works on. The keyboard stays where it is.
    /// Without its file all videos are shown.
    pub fn bring(&mut self, path: &Path, cx: &mut Context<Self>) {
        let cut = Cut::open(path, self.copies.clone(), cx);
        let opens = !cut.read(cx).is_open() && cut.read(cx).shut().is_none();
        self.looks = opens.then(|| {
            cx.subscribe(&cut, |this, cut, e: &CutEvent, cx| {
                if matches!(e, CutEvent::Open) {
                    this.looks = None;
                    if cut.read(cx).shut().is_some() {
                        this.leave_desk(cx);
                        this.shows(cx);
                    }
                }
            })
        });
        self.lay_out(cut, cx);
        self.shows(cx);
    }

    fn lay_out(&mut self, cut: Entity<Cut>, cx: &mut Context<Self>) {
        self.film = None;
        let same = |(desk, _): &&(Entity<Desk>, _)| *desk.read(cx).cut() == cut;
        if self.desk.as_ref().filter(same).is_none() {
            self.leave_desk(cx);
            let desk = cx.new(|cx| Desk::new(cut, cx));
            let corner = self.jobs.clone().into();
            let corners = self.corners;
            desk.update(cx, |desk, cx| {
                desk.keep(self.kept);
                desk.set_corner(corner);
                desk.set_corners(corners, cx);
            });
            let watch = cx.subscribe(&desk, |this, _, e: &DeskEvent, cx| this.desk_says(e, cx));
            self.desk = Some((desk, watch));
        }
        self.away = false;
    }

    fn leave_desk(&mut self, cx: &mut Context<Self>) {
        if let Some((desk, _)) = self.desk.take() {
            desk.update(cx, |desk, cx| desk.put_away(cx));
        }
    }

    /// Plays a film that was just made.
    fn watch(&mut self, film: &Path, cx: &mut Context<Self>) {
        self.look_at(film, cx);
        if let Some(film) = self.film() {
            film.update(cx, |film, cx| film.play(true, cx));
        }
    }

    /// Shows a film that is there as it is.
    pub fn look_at(&mut self, film: &Path, cx: &mut Context<Self>) {
        let (path, copies) = (film.to_path_buf(), self.copies.clone());
        let film = cx.new(|cx| FilmView::new(path, copies, cx));
        let told = cx.subscribe(&film, |this, _, e: &FilmEvent, cx| {
            if let FilmEvent::Saved(_) = e {
                this.refresh(cx);
            }
            cx.emit(StudioEvent::Film(e.clone()));
        });
        self.film = Some((film, told));
        self.comes(cx);
    }

    /// All videos.
    pub fn show_wall(&mut self, cx: &mut Context<Self>) {
        let film = self.film.take();
        if let Some((desk, _)) = self.desk.as_ref().filter(|_| film.is_none()) {
            desk.update(cx, |desk, cx| desk.put_away(cx));
        }
        self.away = true;
        self.refresh(cx);
        self.comes(cx);
    }

    /// From a film to where one was before: at the desk, or at the wall.
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.away || self.desk.is_none() || self.film.take().is_none() {
            return self.show_wall(cx);
        }
        self.comes(cx);
    }

    fn comes(&mut self, cx: &mut Context<Self>) {
        self.looks = None;
        self.shows(cx);
        self.take_keys(cx);
    }

    fn shows(&mut self, cx: &mut Context<Self>) {
        self.came = Instant::now();
        self.since = Some(self.came);
        let film = self.film.is_some();
        self.jobs.update(cx, |jobs, cx| jobs.step_aside(film, cx));
        cx.emit(StudioEvent::Shown);
        cx.notify();
    }

    // -------------------------------------------------------- new ones

    fn videos(&self) -> PathBuf {
        self.folder.join(VIDEOS)
    }

    /// A new video, so wide and high.
    pub fn make(&mut self, size: [u32; 2], cx: &mut Context<Self>) {
        let made =
            Cut::make(&self.videos(), "New video", (size, Rate::USUAL), self.copies.clone(), cx);
        match made {
            Ok(cut) => self.open_cut(cut, cx),
            Err(why) => self.say(why, cx),
        }
    }

    /// A new video with this film in it.
    pub fn make_of(&mut self, film: &Path, cx: &mut Context<Self>) {
        let work = Cut::of_film(&self.videos(), film, self.copies.clone(), cx);
        self.makes = Some(cx.spawn(async move |this, cx| {
            let made = work.await;
            this.update(cx, |this, cx| {
                this.makes = None;
                match made {
                    Ok(cut) => this.open_cut(cut, cx),
                    Err(why) => this.say(why, cx),
                }
            })
            .ok();
        }));
    }

    fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        match self.desk() {
            Some(desk) => desk.update(cx, |desk, cx| desk.say(text, cx)),
            None => self.wall.update(cx, |wall, cx| wall.say(text, cx)),
        }
    }

    // --------------------------------------------------- what is told

    fn wall_says(&mut self, e: &WallEvent, cx: &mut Context<Self>) {
        match e {
            WallEvent::Found => cx.emit(StudioEvent::Found),
            WallEvent::Open(path) => self.look_at(path, cx),
            WallEvent::Edit(path) => self.open(path, cx),
            WallEvent::Cut(path) => self.make_of(path, cx),
            WallEvent::New(size) => self.make(*size, cx),
            WallEvent::Ask => cx.emit(StudioEvent::Make),
            WallEvent::Moved { from, to } => self.moved(from, to.as_deref(), cx),
        }
    }

    /// A video got another name, or was deleted: here, or somewhere else.
    pub fn moved(&mut self, from: &Path, to: Option<&Path>, cx: &mut Context<Self>) {
        let own = |(d, _): &&(Entity<Desk>, _)| d.read(cx).cut().read(cx).path() == from;
        if to.is_none() && self.desk.as_ref().filter(own).is_some() {
            let seen = self.desk().is_some();
            self.leave_desk(cx);
            if seen {
                self.shows(cx);
            }
        }
        // The path of a new name counts from now on.
        cx.emit(StudioEvent::Shown);
        self.refresh(cx);
    }

    fn jobs_say(&mut self, e: &JobsEvent, cx: &mut Context<Self>) {
        match e {
            JobsEvent::Made => self.refresh(cx),
            JobsEvent::Watch(path) => self.watch(path, cx),
            JobsEvent::Show(path) => {
                self.show_wall(cx);
                self.wall.update(cx, |wall, cx| wall.mark(path.clone(), cx));
            }
        }
    }

    fn desk_says(&mut self, e: &DeskEvent, cx: &mut Context<Self>) {
        match e {
            DeskEvent::Wall => return self.show_wall(cx),
            DeskEvent::Kept => {
                if let Some((desk, _)) = &self.desk {
                    self.kept = desk.read(cx).kept();
                }
            }
            DeskEvent::Saved(_) => self.refresh(cx),
            _ => {}
        }
        cx.emit(StudioEvent::Desk(e.clone()));
    }

    // ------------------------------------------------------ the header

    /// What stands in the header of the pane. None: only its own name.
    pub fn head(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(desk) = self.desk() {
            return Some(desk.update(cx, |desk, cx| desk.head(theme, cx)));
        }
        let film = self.film()?.read(cx).path().to_path_buf();
        let name = film.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let from =
            self.desk.as_ref().filter(|_| !self.away).map(|(desk, _)| desk.read(cx).name(cx));
        let back = from.map_or("All videos".into(), |name| format!("Back to {name}"));
        let row = div()
            .size_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .child(
                icon_button_sm("video-film-back", Icon::ArrowLeft, theme)
                    .tooltip(tooltip(back))
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
            .child(icon(Icon::Film).flex_none().size(px(ICON)).text_color(theme.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(name),
            )
            .child(
                outline_button("video-film-edit", Some(Icon::Scissors), "Edit", theme)
                    .tooltip(tooltip("Edit on a timeline: a new video with this film in it"))
                    .on_click(cx.listener(move |this, _, _, cx| this.make_of(&film, cx))),
            );
        Some(row.into_any_element())
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Whatever is shown had it first and had no use for it.
        if e.keystroke.key == "escape" && self.film.is_some() {
            self.back(cx);
            cx.stop_propagation();
        }
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let since = self.since.map_or(1.0, |s| s.elapsed().as_secs_f32() / COMES);
        let there = if motion(cx) && since < 1.0 {
            window.request_animation_frame();
            ease_out_cubic(since)
        } else {
            self.since = None;
            1.0
        };
        // The desk shows them in a corner of its picture.
        let top = match (self.film(), self.desk()) {
            (None, None) => Some(wall::HEAD + 4.),
            (Some(_), _) => Some(jobs::AWAY),
            _ => None,
        };
        let jobs = top.map(|top| jobs::corner(self.jobs.clone().into(), top));
        let body = match (self.film(), self.desk()) {
            (Some(film), _) => film.clone().into_any_element(),
            (_, Some(desk)) => desk.clone().into_any_element(),
            _ => self.wall.clone().into_any_element(),
        };
        let [.., right, left] = self.corners.map(px);
        div()
            .id("video-studio")
            .size_full()
            .bg(theme.bg)
            .rounded_br(right)
            .rounded_bl(left)
            .capture_any_mouse_down(not_the_second(self.came))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    if this.film.is_some() || this.desk().is_some() {
                        this.back(cx);
                    }
                }),
            )
            .relative()
            .child(body)
            // It comes out of the ground. What is kept of its painting is not
            // painted again while it does.
            .when(there < 1.0, |d| {
                let veil = div().rounded_br(right).rounded_bl(left);
                d.child(veil.absolute().inset_0().bg(with_alpha(theme.bg, 1.0 - there)))
            })
            .children(jobs)
    }
}
