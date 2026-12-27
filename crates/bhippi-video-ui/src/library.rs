//! The shelves beside the picture (`docs/video-plan.md` §14.4): everything a
//! video can be made of. A click puts something where the playhead is, and
//! everything can be pulled onto the timeline.
//!
//! - [`rows`]: where everything lies on a shelf;
//! - [`crate::tiles`]: little pictures of what one gets, drawn like the video;
//! - [`files`]: the films, pictures and sounds of the project;
//! - [`listen`]: a sound is played;
//! - [`lines`]: the subtitles, to be read and written;
//! - [`draw`]: how it all looks.

mod draw;
mod files;
mod lines;
mod listen;
mod rows;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bhippi_film::ticks;
use bhippi_ui::icons::Icon;
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_video::table::{EFFECTS, LOOKS, Named, SUBTITLES, TITLES, TRANSITIONS};
use bhippi_video::{Id, Video};
use gpui::{
    App, Context, Entity, EventEmitter, Focusable as _, Font, LineFragment, Pixels, Point,
    RenderImage, ScrollHandle, SharedString, Subscription, Task, Window, prelude::*, px,
};

use crate::cut::{Cut, CutEvent};
use crate::line::Line;
use crate::thing::Thing;
use crate::tiles::{Base, Key, Tiles};
use crate::words;
use files::{File, Files};
use lines::Lines;
use listen::Listen;
use rows::Rows;

/// What the shelves hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    Media,
    Text,
    Subtitles,
    Looks,
    Ways,
    Sound,
}

impl Shelf {
    pub const ALL: [Self; 6] =
        [Self::Media, Self::Text, Self::Subtitles, Self::Looks, Self::Ways, Self::Sound];

    pub fn icon(self) -> Icon {
        match self {
            Self::Media => Icon::Film,
            Self::Text => Icon::Type,
            Self::Subtitles => Icon::Subtitles,
            Self::Looks => Icon::Sparkles,
            Self::Ways => Icon::Transition,
            Self::Sound => Icon::Wave,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Media => "Media",
            Self::Text => "Text",
            Self::Subtitles => "Subtitles",
            Self::Looks => "Effects and looks",
            Self::Ways => "Transitions",
            Self::Sound => "Sound",
        }
    }
}

/// So long the playhead rests before the tiles take up what is there.
const RESTS: Duration = Duration::from_millis(400);

pub enum LibraryEvent {
    /// Another shelf is open now, or none.
    Shelf,
    /// This comp is to be opened.
    Open(Id),
    NewComp,
    /// Where this comp is used is to be shown.
    Use(Id),
    Say(SharedString),
    /// A sound is listened to: the video stops.
    Listens,
    /// The keys go back to the pane.
    Keys,
}

/// The name of a group, and a button beside it.
struct Group {
    name: SharedString,
    more: Option<More>,
}

/// What the button beside the name of a group does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum More {
    NewComp,
    /// Another line of subtitles, or all of them from a file.
    Lines,
}

/// Something one can click or pull.
struct Item {
    name: SharedString,
    /// In a few words, for the tooltip.
    about: SharedString,
    what: What,
}

enum What {
    /// Its picture is drawn.
    Drawn(Key, Thing),
    /// How all subtitles look.
    Style(&'static Named),
    File(File2),
}

/// A file of the project: which list it is in, and which one there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct File2(Kind, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Film,
    Picture,
    Sound(usize),
}

/// How the open shelf is laid out.
#[derive(Default)]
struct Laid {
    /// For which width, and which state of everything.
    of: Option<(f32, u64)>,
    rows: Rows,
    groups: Vec<Group>,
    hints: Vec<SharedString>,
    items: Vec<Item>,
}

pub struct Library {
    cut: Entity<Cut>,
    line: Entity<Line>,
    copies: PathBuf,
    shelf: Option<Shelf>,
    /// What is drawn: it stays while the shelves go away.
    shown: Option<Shelf>,
    search: Entity<TextInput>,
    /// Each shelf stays where it was.
    scrolls: [ScrollHandle; Shelf::ALL.len()],
    /// Effects lie over everything, as a layer.
    over_all: bool,
    /// They are what it was opened for: it goes down to them.
    to_effects: bool,
    tiles: Entity<Tiles>,
    /// The playhead moved: once it rests, the tiles take up what is there.
    settles: Option<Task<()>>,
    files: Files,
    listens: Option<Listen>,
    lines: Lines,
    /// Counts what changes the rows.
    version: u64,
    laid: Laid,
    /// Which comp was clicked with the right button, and where.
    menu: Option<(Point<Pixels>, Id)>,
    /// The item under the mouse.
    hover: Option<usize>,
    /// The video that was looked at last, and where it stands.
    video: Arc<Video>,
    at: i64,
    plays: bool,
    old: Vec<Arc<RenderImage>>,
    _watch: [Subscription; 3],
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    pub fn new(cut: Entity<Cut>, line: Entity<Line>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search", cx);
            input.set_max_lines(1, cx);
            input.set_compact(true);
            input
        });
        let tiles = cx.new(|cx| Tiles::new(cut.clone(), cx));
        let watch = [
            cx.subscribe(&search, |this, _, e: &TextInputEvent, cx| match e {
                TextInputEvent::Changed => {
                    this.scroll().set_offset(Default::default());
                    this.anew(cx);
                }
                TextInputEvent::Submit(_) => cx.emit(LibraryEvent::Keys),
                TextInputEvent::PasteImage { .. } => {}
            }),
            cx.subscribe(&cut, |this, _, e: &CutEvent, cx| this.cut_says(e, cx)),
            cx.observe(&tiles, |_, _, cx| cx.notify()),
        ];
        cx.on_release(|this, cx| {
            let own = this.files.images().into_iter();
            own.chain(this.old.drain(..)).for_each(|i| cx.drop_image(i, None));
        })
        .detach();
        let (copies, root, video) = {
            let c = cut.read(cx);
            let copies = c.copies().to_path_buf();
            // The copies lie in the project; without one the video's own
            // folder is all there is.
            let project =
                copies.ends_with(".bhippi/cache/video").then(|| copies.ancestors().nth(3));
            let root = project.flatten().unwrap_or(c.base()).to_path_buf();
            (copies, root, c.video().clone())
        };
        let this = Self {
            cut,
            line,
            files: Files::new(root, copies.clone()),
            copies,
            shelf: None,
            shown: None,
            search,
            scrolls: std::array::from_fn(|_| ScrollHandle::new()),
            over_all: false,
            to_effects: false,
            tiles,
            settles: None,
            listens: None,
            lines: Lines::default(),
            version: 0,
            laid: Laid::default(),
            menu: None,
            hover: None,
            video,
            at: 0,
            plays: false,
            old: Vec::new(),
            _watch: watch,
        };
        this.listen_for_copies(cx);
        this
    }

    pub fn shelf(&self) -> Option<Shelf> {
        self.shelf
    }

    /// Opens a shelf, or closes them all.
    pub fn open(&mut self, shelf: Option<Shelf>, cx: &mut Context<Self>) {
        if self.shelf == shelf {
            return;
        }
        self.written(cx);
        self.be_quiet(cx);
        (self.shelf, self.menu, self.hover) = (shelf, None, None);
        if shelf.is_some() {
            self.shown = shelf;
            self.show_all(cx);
            self.video = self.cut.read(cx).video().clone();
            self.at = self.line.read(cx).needle();
            self.take_base(cx);
            self.tiles.update(cx, |t, cx| t.count_comps(cx));
            self.read_lines(cx);
        }
        if matches!(shelf, Some(Shelf::Media | Shelf::Sound)) {
            self.look_for_files(cx);
        }
        self.anew(cx);
        cx.emit(LibraryEvent::Shelf);
    }

    /// The effects, to be put on what is chosen.
    pub fn show_effects(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_text("", cx));
        self.open(Some(Shelf::Looks), cx);
        (self.over_all, self.to_effects) = (false, true);
        self.anew(cx);
    }

    /// Whether effects lie over everything.
    pub fn is_over_all(&self) -> bool {
        self.over_all
    }

    /// Escape. False: there was nothing to close. After it the keys belong
    /// to the pane again.
    pub fn give_up(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.menu.take().is_some() {
            cx.notify();
            return true;
        }
        if self.shelf.is_some() && self.search.focus_handle(cx).is_focused(window) {
            self.show_all(cx);
            return true;
        }
        self.give_up_writing(cx)
    }

    /// Nothing is searched for any more.
    fn show_all(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| {
            if !s.text().is_empty() {
                s.set_text("", cx);
            }
        });
        self.anew(cx);
    }

    /// Where the playhead is now.
    pub fn moved(&mut self, at: i64, plays: bool, cx: &mut Context<Self>) {
        if self.shelf.is_none() || (self.at, self.plays) == (at, plays) {
            return;
        }
        (self.at, self.plays) = (at, plays);
        if self.shelf == Some(Shelf::Subtitles) {
            self.light_line(at, cx);
        }
        if plays {
            // It would only be another one in the next moment.
            self.be_quiet(cx);
        } else {
            self.settle(cx);
        }
    }

    /// The playhead went somewhere else, or something was changed: once it
    /// rests, the tiles take up what is there.
    fn settle(&mut self, cx: &mut Context<Self>) {
        self.settles = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            let _ = this.update(cx, |this, cx| {
                if !this.plays && this.shelf.is_some() {
                    this.take_base(cx);
                }
            });
        }));
    }

    fn take_base(&mut self, cx: &mut Context<Self>) {
        let base = Base::here(self.line.read(cx), cx);
        self.tiles.update(cx, |t, cx| t.stand_on(base, cx));
    }

    /// Another place is shown on the timeline.
    pub fn switched(&mut self, cx: &mut Context<Self>) {
        if self.shelf.is_some() {
            self.read_lines(cx);
            self.settle(cx);
            self.anew(cx);
        }
    }

    fn cut_says(&mut self, e: &CutEvent, cx: &mut Context<Self>) {
        if self.shelf.is_none() {
            return;
        }
        match e {
            CutEvent::Changed { .. } | CutEvent::Open => {
                let new = self.cut.read(cx).video().clone();
                let old = std::mem::replace(&mut self.video, new.clone());
                let same = old.comps.len() == new.comps.len()
                    && old.comps.iter().zip(&new.comps).all(|(a, b)| Arc::ptr_eq(a, b));
                if !same {
                    self.tiles.update(cx, |t, cx| t.count_comps(cx));
                }
                self.read_lines(cx);
                self.settle(cx);
                self.anew(cx);
            }
            // Its pictures may be there now.
            CutEvent::Footage(_) if self.shelf == Some(Shelf::Media) => {
                self.tiles.update(cx, |t, cx| t.count_comps(cx));
                cx.notify();
            }
            CutEvent::Footage(_) => self.settle(cx),
            CutEvent::Said => {}
        }
    }

    /// For trials: whether everything in view has its picture.
    pub fn is_whole(&self, cx: &App) -> bool {
        let [all, done] = self.tiles.read(cx).count();
        let files = matches!(self.shelf, Some(Shelf::Media | Shelf::Sound));
        self.shelf.is_some()
            && self.laid.of.is_some_and(|of| of.1 == self.version)
            && all == done
            && (!files || self.files.is_whole())
    }

    fn scroll(&self) -> &ScrollHandle {
        let i = Shelf::ALL.iter().position(|s| Some(*s) == self.shown);
        &self.scrolls[i.unwrap_or_default()]
    }

    /// Something else is on the shelf.
    fn anew(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        cx.notify();
    }

    fn file(&self, file: File2) -> Option<&File> {
        let list = match file.0 {
            Kind::Film => &self.files.films,
            Kind::Picture => &self.files.pictures,
            Kind::Sound(i) => &self.files.sounds[i],
        };
        list.get(file.1)
    }

    // -------------------------------------------------- what is on a shelf

    /// Lays the open shelf out, if anything has changed.
    fn lay(&mut self, wide: f32, font: &Font, window: &Window, cx: &App) {
        let of = Some((wide, self.version));
        let Some(shelf) = self.shown.filter(|_| self.laid.of != of) else { return };
        let search = self.search.read(cx).text().trim().to_lowercase();
        let mut l = Laid { of, ..Laid::default() };
        match shelf {
            Shelf::Media => self.lay_media(&mut l, &search, wide),
            Shelf::Text => {
                let all =
                    named(TITLES, &search, |n| What::Drawn(Key::Title(n.id), Thing::Title(n)));
                l.add_tiles(None, all, wide);
            }
            Shelf::Subtitles => {
                l.add_tiles(None, named(SUBTITLES, &search, What::Style), wide);
                self.lay_lines(&mut l, &search, wide, font, window, cx);
            }
            Shelf::Looks => {
                l.rows.switch();
                let looks = named(LOOKS, &search, |n| What::Drawn(Key::Look(n.id), Thing::Look(n)));
                // Nothing at all is not worth a tile.
                let looks = looks.into_iter().filter(|i| i.name != LOOKS[0].name).collect();
                l.add_tiles(Some("Looks"), looks, wide);
                let effects = EFFECTS.iter().filter(|e| fits(e.name, &search)).map(|e| Item {
                    name: e.name.into(),
                    about: e.about.into(),
                    what: What::Drawn(Key::Effect(e.id), Thing::Effect(e)),
                });
                l.add_tiles(Some("Effects"), effects.collect(), wide);
            }
            Shelf::Ways => {
                let all =
                    named(TRANSITIONS, &search, |n| What::Drawn(Key::Way(n.id), Thing::Way(n)));
                l.add_tiles(None, all, wide);
            }
            Shelf::Sound => {
                for (i, name) in ["Music", "Voices", "Effects"].into_iter().enumerate() {
                    let list = self.files.sounds[i].iter().enumerate();
                    let all = list.filter(|(_, f)| fits(&f.name, &search));
                    let all = all.map(|(k, f)| file_item(f, File2(Kind::Sound(i), k)));
                    l.add_sounds(name, all.collect());
                }
                if l.items.is_empty() && search.is_empty() && self.files.ready {
                    l.hints.push(
                        "Sounds in this project show up here. You can also drop some on the timeline from anywhere on this PC."
                            .into(),
                    );
                }
            }
        }
        let some = l.rows.all.iter().any(|r| {
            matches!(r.what, rows::What::Tiles(_) | rows::What::Sound(_) | rows::What::Line(_))
        });
        if !some && l.hints.is_empty() && !search.is_empty() {
            l.hints.push("Nothing with that name".into());
        }
        // The hints come last, but for the one under the comps, which has its
        // place already.
        let from = l.rows.all.iter().filter(|r| matches!(r.what, rows::What::Hint(_))).count();
        for i in from..l.hints.len() {
            let count = lines_of(&l.hints[i], wide, font, window);
            l.rows.hint(i, count);
        }
        self.laid = l;
        if shelf == Shelf::Looks && std::mem::take(&mut self.to_effects) {
            let last = |r: &&rows::Row| matches!(r.what, rows::What::Group(_));
            let top = self.laid.rows.all.iter().rev().find(last).map_or(0., |r| r.top);
            self.scroll().set_offset(gpui::point(gpui::px(0.), gpui::px(-top)));
        }
    }

    fn lay_media(&self, l: &mut Laid, search: &str, wide: f32) {
        let rate = self.video.rate;
        let mut comps: Vec<_> = self.video.comps.iter().filter(|c| fits(&c.name, search)).collect();
        comps.sort_by_cached_key(|c| c.name.to_lowercase());
        let items = comps.iter().map(|c| Item {
            name: c.name.clone().into(),
            about: match c.place.count() {
                0 => "Empty".into(),
                1 => "1 clip".into(),
                n => format!("{n} clips, {}", words::length(ticks::begin(c.place.end(), rate)))
                    .into(),
            },
            what: What::Drawn(Key::Comp(c.id.clone()), Thing::Comp(c.id.clone())),
        });
        let items: Vec<Item> = items.collect();
        if !items.is_empty() || search.is_empty() {
            let none = items.is_empty();
            l.add_group("Comps in this video", Some(More::NewComp));
            l.tiles(items, wide);
            if none {
                let text = format!(
                    "Select clips and press {} to keep them together in one.",
                    words::keys("Ctrl+G")
                );
                l.hints.push(text.into());
                l.rows.hint(0, 2);
            }
        }
        for (name, kind, list) in [
            ("Videos", Kind::Film, &self.files.films),
            ("Pictures", Kind::Picture, &self.files.pictures),
        ] {
            let all = list.iter().enumerate().filter(|(_, f)| fits(&f.name, search));
            let all = all.map(|(i, f)| file_item(f, File2(kind, i)));
            l.add_tiles(Some(name), all.collect(), wide);
        }
        let nothing = self.files.films.is_empty() && self.files.pictures.is_empty();
        if nothing && search.is_empty() && self.files.ready {
            l.add_group("Videos and pictures", None);
            l.hints.push(
                "Those in this project show up here. You can also drop some on the timeline from anywhere on this PC."
                    .into(),
            );
        }
    }

    fn lay_lines(
        &mut self,
        l: &mut Laid,
        search: &str,
        wide: f32,
        font: &Font,
        window: &Window,
        cx: &App,
    ) {
        l.add_group("Lines", Some(More::Lines));
        let mut some = false;
        for i in 0..self.lines.all.len() {
            if fits(&self.lines.all[i].text, search) {
                let high = self.line_high(i, wide - lines::TIME - 8., font, window, cx);
                l.rows.line(i, high);
                some = true;
            }
        }
        if !some && search.is_empty() {
            l.hints.push("No subtitles yet. Add a line, or read them from a file.".into());
        }
    }
}

impl Laid {
    fn add_group(&mut self, name: &'static str, more: Option<More>) {
        self.rows.group(self.groups.len());
        self.groups.push(Group { name: name.into(), more });
    }

    fn tiles(&mut self, items: Vec<Item>, wide: f32) {
        let from = self.items.len();
        self.items.extend(items);
        self.rows.tiles(from..self.items.len(), wide);
    }

    /// A group with its tiles, or nothing when there are none.
    fn add_tiles(&mut self, name: Option<&'static str>, items: Vec<Item>, wide: f32) {
        if items.is_empty() {
            return;
        }
        if let Some(name) = name {
            self.add_group(name, None);
        }
        self.tiles(items, wide);
    }

    fn add_sounds(&mut self, name: &'static str, items: Vec<Item>) {
        if items.is_empty() {
            return;
        }
        self.add_group(name, None);
        let from = self.items.len();
        self.items.extend(items);
        self.rows.sounds(from..self.items.len());
    }
}

/// Whether something is found under this name.
fn fits(name: &str, search: &str) -> bool {
    search.is_empty() || name.to_lowercase().contains(search)
}

fn named(list: &'static [Named], search: &str, what: impl Fn(&'static Named) -> What) -> Vec<Item> {
    let some = list.iter().filter(|n| fits(n.name, search));
    some.map(|n| Item { name: n.name.into(), about: n.about.into(), what: what(n) }).collect()
}

fn file_item(f: &File, file: File2) -> Item {
    let whole = f.found.path.file_name().unwrap_or_default().to_string_lossy();
    let place = &f.found.place;
    let about = if place.is_empty() { whole.into_owned() } else { format!("{place}/{whole}") };
    Item { name: f.name.clone(), about: about.into(), what: What::File(file) }
}

/// How many lines a hint takes.
fn lines_of(text: &str, wide: f32, font: &Font, window: &Window) -> usize {
    let mut wraps = window.text_system().line_wrapper(font.clone(), px(12.));
    wraps.wrap_line(&[LineFragment::Text { text }], px(wide - 6.)).count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_without_anything_is_left_out() {
        let mut l = Laid::default();
        l.add_tiles(Some("Looks"), Vec::new(), 244.);
        l.add_sounds("Music", Vec::new());
        assert!(l.rows.all.is_empty() && l.groups.is_empty());
        l.add_tiles(Some("Looks"), named(LOOKS, "moon", What::Style), 244.);
        assert_eq!((l.items.len(), l.groups.len(), l.rows.all.len()), (1, 1, 2));
    }

    #[test]
    fn everything_is_found_by_its_name() {
        assert!(fits("Lake at dusk", ""));
        assert!(fits("Lake at Dusk", "dusk"));
        assert!(!fits("Lake at dusk", "night"));
        assert_eq!(named(TITLES, "typ", What::Style).len(), 1);
    }
}
