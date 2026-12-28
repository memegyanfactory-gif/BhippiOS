//! A video that is being made, in one pane (`docs/video-plan.md` §14): its
//! picture, the bar under it and the timeline.
//!
//! - [`play`]: the player behind the picture, and where it is;
//! - [`picture`]: the picture with what lies over it;
//! - [`touch`]: moving and sizing things right in it;
//! - [`fall`]: what is deleted falls to dust in it;
//! - [`lost`]: films that are not there, and finding them;
//! - [`notes`]: drawing on it, and saying what should change;
//! - [`bar`], [`tools`], [`head`]: the buttons;
//! - [`sides`]: what is open beside the picture;
//! - [`shapes`]: how wide and high the video is;
//! - [`low`], [`short`]: how high the timeline is, and what is there when it
//!   is away;
//! - [`tabs`]: the comps that are open;
//! - [`mates`]: the pointers of the agents that work on it;
//! - [`text`]: the video as text, in the place of the timeline;
//! - [`past`]: every step that was done, and back to any of them;
//! - [`export`]: the window for making files of it;
//! - [`keys`]: what the keys do.

mod about;
pub use about::Moment;
mod bar;
mod export;
mod fall;
mod head;
mod keys;
mod lost;
mod low;
pub(crate) mod mates;
mod notes;
mod past;
mod picture;
mod play;
pub(crate) mod shapes;
mod short;
mod sides;
mod tabs;
mod text;
mod tools;
mod touch;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::draw::words::letters;
use bhippi_film::live::Sees;
use bhippi_film::talk::Ask;
use bhippi_film::ticks;
use bhippi_ui::layer;
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::status::motion;
use bhippi_ui::text_input::TextInput;
use bhippi_ui::theme::{Theme, active_theme};
use bhippi_video::{Id, Moved, Video, Who};
use gpui::{
    AnyElement, AnyView, AnyWindowHandle, App, Bounds, Context, DragMoveEvent, Entity,
    EventEmitter, ExternalPaths, FocusHandle, Focusable, MouseButton, MouseDownEvent, Pixels,
    SharedString, Subscription, Task, Window, anchored, div, point, prelude::*, px,
};

use crate::cut::{Cut, CutEvent};
use crate::library::{Library, LibraryEvent};
use crate::line::{Line, LineEvent, timeline};
use crate::parts::{Slide, pulling};
use crate::settings::{Settings, SettingsEvent};
use crate::sheet::Sheet;
use crate::text::{Text, TextEvent};
use crate::thing::Thing;
use crate::{agents, exports};
use bhippi_ui::room::in_room;
use low::Low;
use play::Player;
use tabs::Tabs;
use touch::Touch;

/// The bar under the picture.
const BAR: f32 = 58.;
/// What can be pulled between the bar and the timeline.
const GRIP: f32 = 9.;
/// The timeline of another comp comes in so long, in seconds, and from so far.
const COMES: f32 = 0.17;
const COMES_FROM: f32 = 5.;
/// Something is said at least so long, and a little longer for each letter.
const SAYS: Duration = Duration::from_millis(1_500);
const READS: Duration = Duration::from_millis(38);
/// When saving takes longer than this, the header says so.
const LATE: Duration = Duration::from_millis(1_500);
/// Turning into full screen and back takes the window a moment.
const TURNS: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeskEvent {
    /// Over the whole screen, or back.
    Full(bool),
    /// Put this clip into the chat.
    Ask(Id),
    /// Put these notes, with their drawings, into the message box. `send`:
    /// they go to the agent at once.
    Notes { ids: Vec<Id>, send: bool },
    /// All videos of the project.
    Wall,
    /// Louder or quieter from now on.
    Loud,
    /// How it is laid out has changed: [`Desk::kept`].
    Kept,
    /// The picture was saved as this file.
    Saved(PathBuf),
}

/// What is open over the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    Shapes,
    Keys,
    Comps,
    Past,
}

pub struct Desk {
    cut: Entity<Cut>,
    line: Entity<Line>,
    library: Entity<Library>,
    settings: Entity<Settings>,
    text: Entity<Text>,
    sides: sides::Sides,
    player: Player,
    focus: FocusHandle,
    /// Takes the keys when it is drawn next.
    keys: bool,
    /// It is on the screen.
    shown: bool,

    /// Where the picture is in the window, and where the pane is.
    frame: Rc<Cell<Bounds<Pixels>>>,
    at: Rc<Cell<Bounds<Pixels>>>,
    /// The shape that was drawn last, how large that was, and since when it
    /// turns into another one, from which size.
    shape: ([u32; 2], [f32; 2]),
    morph: Option<([f32; 2], Instant)>,
    guides: bool,
    touch: Touch,
    notes: notes::Notes,
    /// What was deleted a moment ago, while it falls apart.
    falls: fall::Falls,
    /// The video became too short for where the needle stood: there, and
    /// where it stands since.
    cut_off: Option<[i64; 2]>,

    low: Low,
    tabs: Tabs,
    mates: mates::Mates,
    /// The timeline shows another place since then; true: one further in.
    switched: Option<(Instant, bool)>,

    open: Option<Open>,
    /// What this press of the mouse has closed: its button does not open it
    /// once more.
    shut: Option<Open>,
    /// The list of all steps, while it is open.
    past: Option<(Entity<past::Past>, Subscription)>,
    /// The window for exports, while it is open.
    export: Option<(Entity<Sheet>, Subscription)>,
    /// What others show in a corner of the picture.
    corner: Option<AnyView>,
    /// How round the pane around it is, its header with it.
    corners: [f32; 4],
    said: Option<SharedString>,
    says: Option<Task<()>>,
    /// Something is not in the file yet, since then.
    unsaved: Option<Instant>,
    /// Films that are missing are looked for right now.
    seeks: bool,
    /// The text is shown with the next picture: it has to be mended first.
    asks_text: bool,
    /// The field for a time, while one is typed.
    typed: Option<(Entity<TextInput>, [Subscription; 2])>,
    /// The field for any shape, while the menu is open.
    any_shape: Option<Entity<TextInput>>,
    wrong_shape: bool,

    /// The mouse is on the button for the sound, or on the line over it.
    over_loud: [bool; 2],
    loud: Slide,
    zoom: Slide,
    short: short::Short,

    full: bool,
    /// The window it has made fill the screen.
    fills: Option<AnyWindowHandle>,
    turned: Option<Instant>,
    stirred: Instant,
    stirring: Option<Task<()>>,
    /// In full screen the bar has gone, because the mouse rests.
    rests: bool,

    _watch: [Subscription; 6],
    _quits: Subscription,
}

impl EventEmitter<DeskEvent> for Desk {}

impl Focusable for Desk {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Desk {
    pub fn new(cut: Entity<Cut>, cx: &mut Context<Self>) -> Self {
        let line = cx.new(|cx| Line::new(cut.clone(), cx));
        let library = cx.new(|cx| Library::new(cut.clone(), line.clone(), cx));
        let settings = cx.new(|cx| Settings::new(cut.clone(), line.clone(), cx));
        let text = cx.new(|cx| Text::new(cut.clone(), line.clone(), cx));
        let watch = [
            cx.subscribe(&text, |this, _, e: &TextEvent, cx| this.text_says(e, cx)),
            cx.subscribe(&library, |this, _, e: &LibraryEvent, cx| this.library_says(e, cx)),
            cx.subscribe(&settings, |this, _, e: &SettingsEvent, cx| this.settings_say(e, cx)),
            cx.subscribe(&cut, |this, _, e: &CutEvent, cx| this.cut_says(e, cx)),
            cx.subscribe(&line, |this, _, e: &LineEvent, cx| this.line_says(e, cx)),
            agents::watch_here(cx, |this, cx| this.mates_changed(cx)),
        ];
        cx.on_release(|this, cx| {
            let images = this.player.old.drain(..).chain(this.player.painted.take());
            images.chain(this.falls.clear()).for_each(|i| cx.drop_image(i, None));
            if let Some(window) = this.fills.take() {
                let _ = window.update(cx, |_, window, _| window.toggle_fullscreen());
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async { letters::warm() }).await;
            let _ = this.update(cx, |this, cx| {
                this.touch.fonts = true;
                cx.notify();
            });
        })
        .detach();
        // The app ends: what is half done is put into the video first.
        let quits = cx.on_app_quit(|this, cx| {
            this.put_away(cx);
            this.cut.update(cx, |cut, _| cut.save_the_rest());
            async {}
        });
        let asks_text = cut.read(cx).is_blank();
        let desk = cx.weak_entity();
        let sight = move |cx: &App| desk.upgrade()?.read(cx).sees(cx);
        cut.update(cx, |cut, _| cut.set_sight(Rc::new(sight)));
        Self {
            cut,
            line,
            library,
            settings,
            text,
            sides: Default::default(),
            player: Player::default(),
            falls: Default::default(),
            cut_off: None,
            focus: cx.focus_handle(),
            keys: false,
            shown: false,
            frame: Rc::default(),
            at: Rc::default(),
            shape: Default::default(),
            morph: None,
            guides: false,
            touch: Touch::default(),
            notes: Default::default(),
            low: Low::default(),
            tabs: Tabs::default(),
            mates: Default::default(),
            switched: None,
            open: None,
            shut: None,
            past: None,
            export: None,
            corner: None,
            corners: [0.; 4],
            said: None,
            says: None,
            unsaved: None,
            seeks: false,
            asks_text,
            typed: None,
            any_shape: None,
            wrong_shape: false,
            over_loud: [false; 2],
            loud: Slide::default(),
            zoom: Slide::default(),
            short: short::Short::default(),
            full: false,
            fills: None,
            turned: None,
            stirred: Instant::now(),
            stirring: None,
            rests: false,
            _watch: watch,
            _quits: quits,
        }
    }

    pub fn cut(&self) -> &Entity<Cut> {
        &self.cut
    }

    pub fn line(&self) -> &Entity<Line> {
        &self.line
    }

    /// The keys belong to it from now on.
    pub fn take_keys(&mut self, cx: &mut Context<Self>) {
        self.keys = true;
        cx.notify();
    }

    /// The user draws on the picture, or holds something in it or on the
    /// timeline.
    pub fn is_in_hand(&self, cx: &App) -> bool {
        self.draws() || self.touch.is_held() || self.short.is_held() || self.line.read(cx).is_held()
    }

    pub fn is_full(&self) -> bool {
        self.full
    }

    /// The pane is put away: what is being typed or drawn is put into the
    /// video.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        self.leave_drawing(cx);
        (self.keys, self.shown, self.export) = (false, false, None);
        self.library.update(cx, |l, cx| l.written(cx));
        self.settings.update(cx, |s, cx| s.let_go(cx));
        self.text.update(cx, |t, cx| t.let_go(cx));
    }

    /// What the user has before them, for an agent.
    fn sees(&self, cx: &App) -> Option<Sees> {
        let line = self.line.read(cx);
        // Where following an agent has led is not where the user is.
        let left = self.mates.along.left.clone();
        let (at, comp) = left.unwrap_or_else(|| (line.needle(), line.comp().cloned()));
        self.shown.then(|| Sees {
            at,
            plays: self.player.plays,
            comp,
            chosen: line.hands().selection,
            note: line.note().cloned(),
        })
    }

    /// These clips are in the user's hand: no agent changes them now.
    fn holds(&self, cx: &mut Context<Self>) {
        let chosen = self.line.read(cx).picked().clips.clone();
        self.cut.update(cx, |cut, _| cut.touch(&chosen));
    }

    /// How high the timeline was made by hand, and whether it was shown or
    /// hidden by hand: kept from one video and one start to the next.
    pub fn kept(&self) -> (Option<f32>, Option<bool>) {
        self.low.kept()
    }

    pub fn keep(&mut self, kept: (Option<f32>, Option<bool>)) {
        self.low.keep(kept);
    }

    /// Shows this in the upper right corner of the picture.
    pub(crate) fn set_corner(&mut self, view: AnyView) {
        self.corner = Some(view);
    }

    /// How round the pane around it is, its header with it: at the top left,
    /// the top right, the bottom right and the bottom left.
    pub(crate) fn set_corners(&mut self, corners: [f32; 4], cx: &mut Context<Self>) {
        self.corners = corners;
        if let Some((sheet, _)) = &self.export {
            sheet.update(cx, |sheet, cx| sheet.set_corners(corners, cx));
        }
    }

    /// For trials: whether something is there by now.
    pub fn there(&self, what: &str, cx: &App) -> Option<bool> {
        match what {
            "desk" => {
                let empty = self.cut.read(cx).is_open() && self.line.read(cx).place().is_empty();
                Some(empty || self.player.painted.is_some())
            }
            "line" => Some(self.line.read(cx).is_whole(cx)),
            "shelf" => Some(self.library.read(cx).is_whole(cx) && !self.sides.move_now()),
            "settings" => Some(self.settings.read(cx).is_whole(cx) && !self.sides.move_now()),
            "draws" => Some(self.draws()),
            "text" => Some(self.text.read(cx).is_whole(cx)),
            "export" => Some(self.export.as_ref().is_some_and(|(e, _)| e.read(cx).is_whole())),
            "plays" => Some(self.player.plays),
            "stands" => Some(!self.player.plays),
            _ => None,
        }
    }

    /// For trials: what it is doing.
    pub fn state(&self, cx: &App) -> String {
        let line = self.line.read(cx);
        let clips = line.place().count();
        let comp = line.comp().map_or("main", |c| c);
        let history = self.cut.read(cx).history();
        let step = history.and_then(|h| h.path().next()).map_or("", |s| &s.label);
        format!(
            "at {} of {} in {comp}, plays {}, speed {}, {clips} clips, {} chosen, {} notes, late {}, draws {}, text {}, last \"{step}\"",
            line.needle(),
            line.end(),
            self.player.plays,
            self.speed(),
            line.picked().clips.len(),
            line.place().notes.len(),
            self.player.late,
            self.notes.state(),
            self.text.read(cx).state(cx),
        )
    }

    // ------------------------------------------------- what others tell it

    fn cut_says(&mut self, e: &CutEvent, cx: &mut Context<Self>) {
        match e {
            CutEvent::Open => self.asks_text = self.cut.read(cx).is_blank(),
            CutEvent::Changed { gone, .. } => {
                let video = self.cut.read(cx).video().clone();
                self.player.change(video);
                self.deleted(gone, cx);
                self.is_it_late(cx);
                self.keep_tabs(cx);
                if self.line.read(cx).place().is_empty() {
                    self.leave_drawing(cx);
                }
                // It may be shorter now.
                let (at, last) = (self.at(cx), self.line.read(cx).last_moment());
                if at > last {
                    self.go_to(last, false, cx);
                    self.cut_off = Some([at, last]);
                }
                self.say_round(cx);
            }
            CutEvent::Footage(id) => {
                let film = self.cut.read(cx).footage(id);
                // While its copy is made nothing new can be read.
                let path = film.filter(|f| f.copying.is_none()).map(|f| f.path.clone());
                if path.is_some() {
                    self.player.ask(Ask::Files { path });
                }
            }
            CutEvent::Said => {
                if self.cut.read(cx).is_saved() {
                    self.unsaved = None;
                }
            }
            CutEvent::Act(act) => self.agent_did(act, cx),
            CutEvent::Does(who, does) => self.agent_does(who, does, cx),
            CutEvent::Works => self.show_areas(cx),
        }
        cx.notify();
    }

    /// Says so when saving takes long.
    fn is_it_late(&mut self, cx: &mut Context<Self>) {
        if self.unsaved.is_some() {
            return;
        }
        self.unsaved = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LATE + Duration::from_millis(20)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    fn line_says(&mut self, e: &LineEvent, cx: &mut Context<Self>) {
        match e {
            LineEvent::Seek { at, drag } => {
                if *drag {
                    exports::make_way();
                }
                self.go_to(*at, *drag, cx);
            }
            LineEvent::Stop => self.play(false, cx),
            LineEvent::Try(trial) => {
                exports::make_way();
                self.try_out(trial.as_ref(), cx);
            }
            LineEvent::Open { comp, by } => self.open_comp(comp.clone(), Some(by.clone()), cx),
            LineEvent::Ask(id) => cx.emit(DeskEvent::Ask(id.clone())),
            LineEvent::Find(id) => self.find_files(Some(id.clone()), cx),
            LineEvent::Range => self.say_round(cx),
            LineEvent::Say(text) => self.say(text.clone(), cx),
            LineEvent::Touched => self.keys = true,
            LineEvent::Settings => self.ask_settings(cx),
            LineEvent::Note(id) if self.line.read(cx).note() == Some(id) => {
                self.close_note(cx);
            }
            LineEvent::Note(id) => self.open_note(id, cx),
            LineEvent::Picked => self.holds(cx),
        }
        cx.notify();
    }

    /// The picture shows what it would be like if the hand let go now.
    fn try_out(&mut self, trial: Option<&(Arc<Video>, Option<i64>)>, cx: &mut Context<Self>) {
        let rate = self.rate(cx);
        if trial.is_some() {
            self.holds(cx);
        }
        self.touch.tried = trial.map(|(video, _)| video.clone());
        let p = &mut self.player;
        match trial {
            Some((video, moment)) => {
                p.change(video.clone());
                if let Some(at) = moment {
                    p.peek = Some(*at);
                    p.ask(Ask::Seek { at: ticks::begin(*at, rate), drag: true });
                }
            }
            None => {
                p.change(self.cut.read(cx).video().clone());
                if p.peek.take().is_some() {
                    let at = self.at(cx);
                    self.player.ask(Ask::Seek { at: ticks::begin(at, rate), drag: false });
                }
            }
        }
    }

    /// Something to be read for a moment, at the lower edge of the picture.
    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        let long = SAYS + READS * text.chars().count() as u32;
        self.said = Some(text);
        self.says = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(long).await;
            let _ = this.update(cx, |this, cx| {
                this.said = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn saved(&mut self, how: Result<PathBuf, String>, cx: &mut Context<Self>) {
        match how {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.say(format!("Saved as {name}"), cx);
                cx.emit(DeskEvent::Saved(path));
            }
            Err(why) => self.say(format!("The picture was not saved. {why}"), cx),
        }
    }

    // ---------------------------------------------------- back and forth

    pub(self) fn undo(&mut self, back: bool, cx: &mut Context<Self>) {
        let moved = self.cut.update(cx, |cut, cx| {
            let you = Who::you();
            if back { cut.undo(&you, cx) } else { cut.redo(&you, cx) }
        });
        let word = if back { "Undone" } else { "Again" };
        match moved {
            Ok(Some(Moved { label, .. })) => {
                self.say(format!("{word}: {label}"), cx);
                self.stand_again(cx);
            }
            Ok(None) => {}
            Err(why) => self.say(why.message, cx),
        }
    }

    /// What the needle stood in is there again: it goes back into it.
    fn stand_again(&mut self, cx: &mut Context<Self>) {
        let Some([was, put]) = self.cut_off else { return };
        let comp = self.line.read(cx).comp().cloned();
        let end = self.cut.read(cx).video().place(comp.as_deref()).map_or(0, |p| p.end());
        if self.at(cx) == put && was < end {
            // The timeline and the player have to know first that it is as
            // long as it was.
            self.line.update(cx, |line, cx| line.catch_up(cx));
            self.player.change(self.cut.read(cx).video().clone());
            self.go_to(was, false, cx);
        }
    }

    // ------------------------------------------------------ what is open

    fn toggle(&mut self, what: Open, cx: &mut Context<Self>) {
        // The press that ends here has closed it already.
        if self.shut.take() == Some(what) {
            return;
        }
        self.open = if self.open == Some(what) { None } else { Some(what) };
        cx.notify();
    }

    /// The mouse was pressed beside what is open.
    fn press_beside(&mut self, cx: &mut Context<Self>) {
        self.shut = self.open.take();
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let some = self.open.take().is_some();
        if some {
            self.keys = true;
            cx.notify();
        }
        some
    }

    /// Shows or hides the timeline.
    fn switch_low(&mut self, cx: &mut Context<Self>) {
        let on = !self.low.is_shown();
        self.low.show(on);
        cx.emit(DeskEvent::Kept);
        cx.notify();
    }

    // ------------------------------------------------------- full screen

    /// Over the whole screen, or back.
    pub fn fill(&mut self, full: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.full == full || self.turned.is_some_and(|t| t.elapsed() < TURNS) {
            return;
        }
        (self.full, self.open, self.rests) = (full, None, false);
        self.turned = Some(Instant::now());
        // A window that has the whole screen anyway keeps it.
        if full && !window.is_fullscreen() {
            window.toggle_fullscreen();
            self.fills = Some(window.window_handle());
        } else if !full && self.fills.take().is_some() {
            window.toggle_fullscreen();
        }
        self.keys = true;
        cx.emit(DeskEvent::Full(full));
        self.stir(cx);
        cx.notify();
    }

    /// The mouse moved: in full screen the bar comes back, and goes again
    /// when it rests.
    fn stir(&mut self, cx: &mut Context<Self>) {
        const STILL: Duration = Duration::from_millis(2_200);
        self.stirred = Instant::now();
        if std::mem::take(&mut self.rests) {
            cx.notify();
        }
        if !self.full || self.stirring.is_some() {
            return;
        }
        self.stirring = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STILL / 4).await;
                let over = this.update(cx, |this, cx| {
                    if this.full && this.stirred.elapsed() < STILL {
                        return false;
                    }
                    let busy = this.over_loud.contains(&true)
                        || this.open.is_some()
                        || this.short.is_held();
                    this.rests = this.full && this.player.plays && !busy;
                    if this.rests || !this.full {
                        this.stirring = None;
                        cx.notify();
                    }
                    this.rests || !this.full
                });
                if over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// Something from the shelves is pulled down, where the timeline would be
    /// if it were not hidden.
    fn pulls_down(
        &mut self,
        e: &DragMoveEvent<Thing>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.at.get();
        let low = pane.contains(&e.event.position)
            && e.event.position.y > pane.top() + pane.size.height * 0.6;
        if low && !self.low.is_shown() {
            self.low.need();
            cx.notify();
        }
        if low {
            self.show_text(false, window, cx);
        }
    }

    // ------------------------------------------------------------ laying out

    /// All of it, in a pane of this size.
    fn all(
        &mut self,
        [w, h]: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(why) = self.cut.read(cx).shut().cloned() {
            return self.cannot_open(why, [w, h], theme, cx);
        }
        // They say anew where they are.
        self.mates.rail.take();
        self.mates.main_tab.take();
        if self.full {
            return self.over_all([w, h], theme, window, cx);
        }
        let laid = self.low.lay([w, h], motion(cx));
        let low = (laid.high * laid.part).round();
        let thin = (short::HIGH * (1. - laid.part)).round();
        if laid.moves {
            window.request_animation_frame();
        }
        let middle = (h - BAR - low - thin).max(0.);
        let line = (laid.part > 0.).then(|| {
            let line = self.lower_part([w, laid.high], theme, window, cx);
            div().flex_none().w_full().h(px(low)).overflow_hidden().child(line)
        });
        let short = (thin > 0.).then(|| {
            let line = self.short_line(theme, cx);
            div().flex_none().h(px(thin)).mx(px(10.)).overflow_hidden().child(line)
        });
        let grip = (laid.part == 1.).then(|| {
            let grip = self.grip(theme, cx);
            grip.top(px(middle + BAR - 4.))
        });
        let place = self.at.clone();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(gpui::canvas(move |b, _, _| place.set(b), |_, (), _, _| {}).absolute().inset_0())
            .child(self.middle([w, middle], theme, window, cx))
            .children(short)
            .child(self.bar(w, theme, window, cx))
            .children(line)
            .children(grip)
            .children(self.mates_layer(cx))
            .children(self.export_window([w, h]))
            .into_any_element()
    }

    /// Tabs, tools and the timeline.
    fn lower_part(
        &mut self,
        [w, high]: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tabs = self.tab_row(w, theme, window, cx);
        let tools = self.tools(w, theme, cx);
        // Another comp comes in from below, the one around it from above.
        let (mut off, mut seen) = (0., 1.);
        if let Some((since, into)) = self.switched {
            let t = since.elapsed().as_secs_f32() / COMES;
            if t < 1. {
                let t = ease_out_cubic(t);
                off = (1. - t) * if into { COMES_FROM } else { -COMES_FROM };
                seen = 0.15 + 0.85 * t;
                window.request_animation_frame();
            } else {
                self.switched = None;
            }
            // What is kept of its painting is as faint as it was then.
            self.line.update(cx, |_, cx| cx.notify());
        }
        let all = if self.text.read(cx).is_open() {
            self.text.clone().into_any_element()
        } else {
            timeline(&self.line).into_any_element()
        };
        div().w_full().h(px(high)).flex().flex_col().children(tabs).child(tools).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .top(px(off))
                .when(seen < 1., |d| d.opacity(seen))
                .child(all),
        )
    }

    /// The edge of the timeline, to make it higher or lower.
    fn grip(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let held = self.low.pull.is_some();
        let pull = held.then(|| {
            let (view, done) = (cx.entity(), cx.entity());
            pulling(
                move |at, _, cx| {
                    view.update(cx, |this, cx| {
                        let pane = f32::from(this.at.get().size.height);
                        this.low.pulled(at.y.into(), pane);
                        cx.notify();
                    });
                },
                move |_, cx| {
                    done.update(cx, |this, cx| {
                        this.low.pull = None;
                        cx.emit(DeskEvent::Kept);
                        cx.notify();
                    });
                },
            )
        });
        let ink = crate::parts::lifted(theme, 0.1);
        div()
            .id("video-grip")
            .group("video-grip")
            .absolute()
            .left_0()
            .right_0()
            .h(px(GRIP))
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .child(
                div()
                    .w(px(44.))
                    .h(px(3.))
                    .rounded(px(2.))
                    .bg(ink)
                    .when(!held, |d| d.invisible().group_hover("video-grip", |s| s.visible())),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count == 2 {
                        this.low.even();
                        cx.emit(DeskEvent::Kept);
                    } else {
                        let pane = this.at.get();
                        let high =
                            this.low.lay([pane.size.width.into(), pane.size.height.into()], false);
                        this.low.pull = Some([e.position.y.into(), high.high]);
                    }
                    cx.notify();
                }),
            )
            .children(pull)
    }
}

impl Render for Desk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.player.old.drain(..) {
            cx.drop_image(image, Some(window));
        }
        let field = self.notes.takes_keys();
        if std::mem::take(&mut self.keys) && field.is_none() {
            window.focus(&self.focus);
        }
        if let Some(field) = field {
            window.focus(&field.focus_handle(cx));
        }
        self.shown = true;
        if self.open != Some(Open::Past) {
            self.past = None;
        }
        if std::mem::take(&mut self.asks_text) {
            self.show_text(true, window, cx);
        }
        if self.player.plays {
            exports::make_way();
        }
        let shown = self.low.is_shown() && !self.full && !self.text.read(cx).is_open();
        let glides = self.follow(cx) && shown;
        let works = self.mates_go_on(cx);
        if glides || works || self.player.sounds() {
            window.request_animation_frame();
        }
        let view = cx.entity();
        let all = in_room(move |room, window, cx| {
            let theme = active_theme(window, cx);
            let room = [room.width, room.height].map(f32::from);
            view.update(cx, |this, cx| this.all(room, &theme, window, cx))
        });
        let desk = div()
            .id("video-desk")
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.shut = None;
                this.touched(cx);
            }))
            .on_key_down(cx.listener(|this, e, window, cx| {
                this.touched(cx);
                this.key(e, window, cx);
            }))
            .on_drag_move(cx.listener(Self::pulls_down))
            // Files from the desktop may be let go anywhere.
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                this.put(Thing::Files(files.paths().into()), cx);
            }))
            .child(all.size_full());
        if !self.full {
            return desk.size_full().into_any_element();
        }
        // Over everything else in the window, wherever its pane is.
        let room = window.viewport_size();
        let desk = desk.w(room.width).h(room.height).occlude();
        let over = layer(anchored().position(point(px(0.), px(0.))).child(desk)).with_priority(90);
        div().size_full().child(over).into_any_element()
    }
}
