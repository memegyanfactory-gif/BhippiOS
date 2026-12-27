//! All videos of a folder on one wall (`docs/video-plan.md` §14.6): rows of
//! one height, every video in its own shape, the newest first. Moving the
//! mouse along one shows what is in it, a click opens it.
//!
//! Only the rows in view are drawn, and only their pictures are kept. What
//! was found out about a video is remembered, so the wall stands at once the
//! next time.

mod draw;
pub(crate) mod find;
mod rows;

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::copy::Cache;
use bhippi_film::reader::Facts;
use bhippi_film::work::{self, Job, State};
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Pixels, RenderImage,
    ScrollHandle, SharedString, Task, Window, point, prelude::*, px,
};

use crate::{copies, strip};
use find::{Found, Index, Known};
use rows::Row;

pub use find::{FILMS, is_film};

/// The most room for one picture, in pixels.
pub(crate) const ROOM: [u32; 2] = [480, 480];
/// So many pictures are fetched at a time.
const AT_ONCE: usize = 6;
/// So many are kept that are not in view.
const KEPT: usize = 160;
/// Between two walks through the folder there is at least so long, and so
/// many times as long as the last one took: an agent at work makes many files.
const PAUSE: Duration = Duration::from_millis(700);
const PAUSES: u32 = 6;
/// What was found out is written down after so long without more of it.
const RESTS: Duration = Duration::from_millis(1_500);
/// What a video looks like before anything is known of it.
const USUAL: f32 = 16. / 9.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallEvent {
    /// There are more videos than before, or less.
    Found,
    /// This one was chosen.
    Open(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Newest,
    Name,
    Longest,
    Largest,
}

impl Order {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Newest, "Newest first"),
        (Self::Name, "Name"),
        (Self::Longest, "Longest first"),
        (Self::Largest, "Largest first"),
    ];
}

enum Picture {
    Not,
    Coming,
    /// Since when.
    Here(Arc<RenderImage>, Instant),
    /// Nobody can read this file.
    Never,
}

struct Card {
    found: Found,
    name: SharedString,
    known: Option<Known>,
    picture: Picture,
}

/// The video the mouse is on, and where along it.
struct Peek {
    film: PathBuf,
    part: f32,
    /// When each of its pictures begins.
    pictures: Vec<(i64, Arc<RenderImage>)>,
}

/// What came of asking for a picture.
pub(crate) enum Got {
    Picture(Arc<RenderImage>, Option<Known>),
    /// It is being made.
    Later,
    Never,
}

pub struct Wall {
    root: PathBuf,
    copies: PathBuf,
    focus: FocusHandle,
    /// It takes the keys when it is drawn next.
    keys: bool,
    search: Entity<TextInput>,
    order: Order,
    ordering: bool,

    cards: Vec<Card>,
    index: Index,
    /// The folder was gone through once.
    found: bool,
    walking: bool,
    again: bool,
    writing: Option<Task<()>>,

    /// The cards that are shown, in order.
    shown: Vec<usize>,
    rows: Vec<Row>,
    /// Counts what changes the rows, and for which width and count they are.
    version: u64,
    laid: Option<(f32, u64)>,

    peek: Option<Peek>,
    /// Chosen with the keys: its place among those shown.
    chosen: Option<usize>,
    scroll: ScrollHandle,
    old: Vec<Arc<RenderImage>>,
}

impl EventEmitter<WallEvent> for Wall {}

impl Focusable for Wall {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Wall {
    /// `copies` is where copies of this folder's films are kept.
    pub fn new(root: PathBuf, copies: PathBuf, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search", cx);
            input.set_max_lines(1, cx);
            input.set_compact(true);
            input
        });
        cx.subscribe(&search, |this, _, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Changed {
                this.anew(cx);
                this.scroll.set_offset(point(px(0.), px(0.)));
            }
        })
        .detach();
        cx.on_release(Self::let_pictures_go).detach();
        let mut this = Self {
            root,
            copies,
            focus: cx.focus_handle(),
            keys: false,
            search,
            order: Order::Newest,
            ordering: false,
            cards: Vec::new(),
            index: Index::new(),
            found: false,
            walking: false,
            again: false,
            writing: None,
            shown: Vec::new(),
            rows: Vec::new(),
            version: 0,
            laid: None,
            peek: None,
            chosen: None,
            scroll: ScrollHandle::new(),
            old: Vec::new(),
        };
        this.listen(cx);
        this.refresh(cx);
        this
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The keys are for the wall from now on.
    pub fn take_keys(&mut self, cx: &mut Context<Self>) {
        self.keys = true;
        cx.notify();
    }

    /// How many videos there are.
    pub fn count(&self) -> usize {
        self.cards.len()
    }

    /// Whether the folder was looked through already.
    pub fn is_ready(&self) -> bool {
        self.found
    }

    /// Every video in view has its picture.
    pub fn is_whole(&self) -> bool {
        let done = |c: &Card| matches!(c.picture, Picture::Here(..) | Picture::Never);
        let laid = self.laid.is_some_and(|(_, version)| version == self.version);
        self.found
            && (laid || self.cards.is_empty())
            && self.in_view(0.0).flat_map(|r| self.of_row(r)).all(|i| done(&self.cards[i]))
    }

    /// How things are, for test runs.
    pub fn state(&self) -> String {
        let has = |c: &&Card| matches!(c.picture, Picture::Here(..));
        format!(
            "{{\"found\":{},\"videos\":{},\"shown\":{},\"rows\":{},\"pictures\":{},\"known\":{},\"chosen\":{:?}}}",
            self.found,
            self.cards.len(),
            self.shown.len(),
            self.rows.len(),
            self.cards.iter().filter(has).count(),
            self.cards.iter().filter(|c| c.known.is_some()).count(),
            self.chosen.map_or(-1, |c| c as i64),
        )
    }

    fn let_pictures_go(&mut self, cx: &mut App) {
        self.unpeek();
        let cards = self.cards.drain(..).filter_map(|c| c.picture.image());
        for image in self.old.drain(..).chain(cards) {
            cx.drop_image(image, None);
        }
    }

    // ----------------------------------------------------------- the list

    /// Looks for videos once more. Costs next to nothing when nothing is
    /// new.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.walking {
            self.again = true;
            return;
        }
        self.walking = true;
        let (root, copies, first) = (self.root.clone(), self.copies.clone(), !self.found);
        cx.spawn(async move |this, cx| {
            if first {
                let root = root.clone();
                let work = cx.background_spawn(async move {
                    let index = find::load(&copies);
                    (find::remembered(&root, &index), index)
                });
                let (found, index) = work.await;
                let told = this.update(cx, |this, cx| {
                    this.index = index;
                    if !found.is_empty() {
                        this.take(found, cx);
                        cx.emit(WallEvent::Found);
                    }
                });
                if told.is_err() {
                    return;
                }
            }
            let work = cx.background_spawn(async move {
                let since = Instant::now();
                (find::walk(&root), since.elapsed())
            });
            let (found, took) = work.await;
            let told = this.update(cx, |this, cx| {
                let first = !std::mem::replace(&mut this.found, true);
                let before = this.cards.len();
                this.take(found, cx);
                if first || before != this.cards.len() {
                    cx.emit(WallEvent::Found);
                }
            });
            if told.is_err() {
                return;
            }
            cx.background_executor().timer(PAUSE.max(took * PAUSES)).await;
            this.update(cx, |this, cx| {
                this.walking = false;
                if std::mem::take(&mut this.again) {
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn take(&mut self, found: Vec<Found>, cx: &mut Context<Self>) {
        if !self.cards.is_empty() && self.cards.iter().map(|c| &c.found).eq(&found) {
            return;
        }
        let mut old: HashMap<PathBuf, Card> =
            self.cards.drain(..).map(|c| (c.found.path.clone(), c)).collect();
        let cards = found.into_iter().map(|f| {
            if old.get(&f.path).is_some_and(|c| c.found == f)
                && let Some(same) = old.remove(&f.path)
            {
                return same;
            }
            let name = f.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let known = self.index.get(&f.path).filter(|k| k.is(&f)).cloned();
            Card { found: f, name: name.into(), known, picture: Picture::Not }
        });
        self.cards = cards.collect();
        self.old.extend(old.into_values().filter_map(|c| c.picture.image()));
        self.chosen = None;
        self.anew(cx);
    }

    /// Others are shown, or in another order.
    fn anew(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        cx.notify();
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        (self.order, self.ordering, self.chosen) = (order, false, None);
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.anew(cx);
    }

    /// Those that are searched for, in the order that is wanted. The cards
    /// themselves lie the newest first.
    fn sort(&mut self, cx: &App) {
        let search = self.search.read(cx).text().trim().to_lowercase();
        let fits = |c: &Card| {
            search.is_empty()
                || c.name.to_lowercase().contains(&search)
                || c.found.place.to_lowercase().contains(&search)
        };
        let mut all: Vec<usize> = (0..self.cards.len()).filter(|i| fits(&self.cards[*i])).collect();
        let length = |i: &usize| self.cards[*i].known.as_ref().map_or(0, |k| k.facts.end);
        match self.order {
            Order::Newest => {}
            Order::Name => all.sort_by_cached_key(|i| self.cards[*i].name.to_lowercase()),
            Order::Longest => all.sort_by_key(|i| std::cmp::Reverse(length(i))),
            Order::Largest => {
                all.sort_by_key(|i| std::cmp::Reverse(self.cards[*i].found.weight));
            }
        }
        self.shown = all;
    }

    /// Lays the rows for this width if anything changed. What is at the top
    /// stays there.
    fn lay(&mut self, wide: f32, cx: &App) {
        if self.laid == Some((wide, self.version)) || wide <= 0.0 {
            return;
        }
        let top = -f32::from(self.scroll.offset().y);
        let first = self.rows.iter().find(|r| r.top + r.high > top).filter(|_| top > 1.0);
        let held = first.and_then(|r| {
            let card = self.cards.get(*self.shown.get(r.cells.first()?.film)?)?;
            Some((card.found.path.clone(), top - r.top))
        });
        self.sort(cx);
        let shapes: Vec<f32> = self.shown.iter().map(|i| self.cards[*i].shape()).collect();
        self.rows = rows::rows(&shapes, wide, rows::target(wide), draw::BELOW);
        self.laid = Some((wide, self.version));
        let Some((path, below)) = held else { return };
        let at =
            |r: &&Row| r.cells.iter().any(|c| self.cards[self.shown[c.film]].found.path == path);
        if let Some(row) = self.rows.iter().find(at) {
            self.scroll.set_offset(point(px(0.), px(-(row.top + below).max(0.0))));
        }
    }

    /// The rows that are seen, and those so many screens above and below.
    fn in_view(&self, more: f32) -> Range<usize> {
        let high = f32::from(self.scroll.bounds().size.height);
        let high = if high > 0.0 { high } else { 1_200.0 };
        let top = -f32::from(self.scroll.offset().y);
        rows::seen(&self.rows, top - more * high, top + high + more * high, draw::BELOW)
    }

    fn of_row(&self, row: usize) -> impl Iterator<Item = usize> + '_ {
        self.rows.get(row).into_iter().flat_map(|r| r.cells.iter().map(|c| self.shown[c.film]))
    }

    // -------------------------------------------------------- the pictures

    /// Is told when a look was made.
    fn listen(&self, cx: &mut Context<Self>) {
        let told = copies::watch();
        cx.spawn(async move |this, cx| {
            while let Ok((job, state)) = told.recv().await {
                let over = job.kind == work::Kind::Look && state.over();
                if !over {
                    continue;
                }
                let failed = matches!(state, State::Failed(_));
                let told = this.update(cx, |this, cx| {
                    let waits = |c: &&mut Card| {
                        c.found.path == job.path && matches!(c.picture, Picture::Coming)
                    };
                    if job.copies != this.copies {
                        return;
                    }
                    if let Some(card) = this.cards.iter_mut().find(waits) {
                        card.picture = if failed { Picture::Never } else { Picture::Not };
                        cx.notify();
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Fetches pictures for what is in view, and then for what is close.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let coming = self.cards.iter().filter(|c| matches!(c.picture, Picture::Coming)).count();
        let near = self.in_view(1.0);
        let of = |rows: Range<usize>| rows.flat_map(|r| self.of_row(r)).collect::<Vec<_>>();
        let mut wanted = of(self.in_view(0.0));
        wanted.extend(of(near));
        wanted.retain(|i| matches!(self.cards[*i].picture, Picture::Not));
        let mut left = AT_ONCE.saturating_sub(coming);
        for i in wanted {
            // Some are named twice: seen, and close.
            if left > 0 && matches!(self.cards[i].picture, Picture::Not) {
                left -= 1;
                self.fetch_one(i, cx);
            }
        }
        self.forget();
    }

    fn fetch_one(&mut self, i: usize, cx: &mut Context<Self>) {
        let card = &mut self.cards[i];
        card.picture = Picture::Coming;
        let (found, known) = (card.found.clone(), card.known.clone());
        let copies = self.copies.clone();
        let work = cx.background_spawn(async move {
            let got = fetch(&found, known.as_ref(), &copies).unwrap_or(Got::Never);
            (found, got)
        });
        cx.spawn(async move |this, cx| {
            let (found, got) = work.await;
            this.update(cx, |this, cx| this.got(&found, got, cx)).ok();
        })
        .detach();
    }

    fn got(&mut self, found: &Found, got: Got, cx: &mut Context<Self>) {
        let Some(card) = self.cards.iter_mut().find(|c| c.found == *found) else { return };
        match got {
            Got::Picture(image, known) => {
                if let Picture::Here(old, _) = &card.picture {
                    self.old.push(old.clone());
                }
                card.picture = Picture::Here(image, Instant::now());
                if let Some(known) = known {
                    let shape = card.shape();
                    card.known = Some(known.clone());
                    if (card.shape() - shape).abs() > 0.001 || self.order == Order::Longest {
                        self.version += 1;
                    }
                    self.index.insert(found.path.clone(), known);
                    self.write_soon(cx);
                }
            }
            Got::Later => return,
            Got::Never => card.picture = Picture::Never,
        }
        cx.notify();
    }

    /// Lets go of pictures that are far away.
    fn forget(&mut self) {
        let here = |c: &Card| matches!(c.picture, Picture::Here(..));
        if self.cards.iter().filter(|c| here(c)).count() <= KEPT {
            return;
        }
        let near: Vec<usize> = self.in_view(3.0).flat_map(|r| self.of_row(r)).collect();
        for i in 0..self.cards.len() {
            if here(&self.cards[i]) && !near.contains(&i) {
                let gone = std::mem::replace(&mut self.cards[i].picture, Picture::Not);
                self.old.extend(gone.image());
            }
        }
    }

    fn write_soon(&mut self, cx: &mut Context<Self>) {
        self.writing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            let what = this.read_with(cx, |this, _| {
                // What is gone from the folder is forgotten.
                let there = |p: &Path| this.cards.iter().any(|c| c.found.path == p);
                let index = this.index.iter().filter(|(p, _)| there(p));
                (this.copies.clone(), index.map(|(p, k)| (p.clone(), k.clone())).collect())
            });
            let Ok((copies, index)) = what else { return };
            // Without it the wall takes a little longer the next time.
            cx.background_spawn(async move { drop(find::save(&copies, &index)) }).await;
        }));
    }

    // ----------------------------------------------------------- the mouse

    fn peek(&mut self, film: &Path, part: f32, cx: &mut Context<Self>) {
        let part = part.clamp(0.0, 1.0);
        if let Some(p) = self.peek.as_mut().filter(|p| p.film == film) {
            if p.part != part {
                p.part = part;
                cx.notify();
            }
            return;
        }
        self.unpeek();
        self.peek = Some(Peek { film: film.into(), part, pictures: Vec::new() });
        cx.notify();
        let card = self.cards.iter().find(|c| c.found.path == film);
        let Some(key) = card.and_then(|c| c.known.as_ref()).map(|k| k.key.clone()) else { return };
        let (copies, film) = (self.copies.clone(), film.to_path_buf());
        let work = cx.background_spawn(async move {
            let look = Cache::new(copies, u64::MAX).kept(&key)?.look()?;
            let one = |i| Some((look.time(i), strip::picture(&look, i, ROOM)?));
            Some((0..look.count()).filter_map(one).collect::<Vec<_>>())
        });
        cx.spawn(async move |this, cx| {
            let Some(pictures) = work.await else { return };
            this.update(cx, |this, cx| match &mut this.peek {
                Some(p) if p.film == film => {
                    p.pictures = pictures;
                    cx.notify();
                }
                // Never painted: nothing holds them.
                _ => drop(pictures),
            })
            .ok();
        })
        .detach();
    }

    fn unpeek(&mut self) {
        if let Some(p) = self.peek.take() {
            self.old.extend(p.pictures.into_iter().map(|(_, image)| image));
        }
    }

    fn peek_away(&mut self, film: &Path, cx: &mut Context<Self>) {
        if self.peek.as_ref().is_some_and(|p| p.film == film) {
            self.unpeek();
            cx.notify();
        }
    }

    fn open(&mut self, film: &Path, cx: &mut Context<Self>) {
        cx.emit(WallEvent::Open(film.into()));
    }

    // ------------------------------------------------------------ the keys

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.modified() {
            return;
        }
        let last = self.shown.len().saturating_sub(1);
        let to = match k.key.as_str() {
            "left" => self.chosen.map_or(0, |c| c.saturating_sub(1)),
            "right" => self.chosen.map_or(0, |c| (c + 1).min(last)),
            "up" => self.beside(-1),
            "down" => self.beside(1),
            "home" => 0,
            "end" => last,
            "enter" => {
                let film = self.chosen.and_then(|c| self.shown.get(c));
                if let Some(film) = film.map(|i| self.cards[*i].found.path.clone()) {
                    self.open(&film, cx);
                    cx.stop_propagation();
                }
                return;
            }
            "escape" if self.ordering => {
                self.ordering = false;
                cx.notify();
                return;
            }
            _ => return,
        };
        if !self.shown.is_empty() {
            self.chosen = Some(to);
            self.show_chosen();
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The one above or below the chosen one.
    fn beside(&self, by: isize) -> usize {
        let Some(chosen) = self.chosen else { return 0 };
        let has = |r: &Row| r.cells.iter().any(|c| c.film == chosen);
        let Some(row) = self.rows.iter().position(has) else { return 0 };
        let middle = |c: &rows::Cell| c.left + c.wide / 2.0;
        let at = self.rows[row].cells.iter().find(|c| c.film == chosen).map_or(0.0, middle);
        let to = row.saturating_add_signed(by).min(self.rows.len() - 1);
        let away = |c: &&rows::Cell| ((middle(c) - at).abs() * 10.0) as i64;
        self.rows[to].cells.iter().min_by_key(away).map_or(chosen, |c| c.film)
    }

    fn show_chosen(&self) {
        let has = |r: &&Row| r.cells.iter().any(|c| Some(c.film) == self.chosen);
        let Some(row) = self.rows.iter().find(has) else { return };
        let high = f32::from(self.scroll.bounds().size.height);
        let top = -f32::from(self.scroll.offset().y);
        let end = row.top + row.high + draw::BELOW;
        let to = if row.top < top { row.top } else { top.max(end - high) };
        self.scroll.set_offset(point(px(0.), px(-to)));
    }
}

impl Card {
    fn shape(&self) -> f32 {
        self.known.as_ref().map_or(USUAL, |k| {
            let [w, h] = k.facts.size.map(|n| n.max(1) as f32);
            w / h
        })
    }

    fn facts(&self) -> Option<&Facts> {
        self.known.as_ref().map(|k| &k.facts)
    }
}

impl Picture {
    fn image(self) -> Option<Arc<RenderImage>> {
        if let Self::Here(image, _) = self { Some(image) } else { None }
    }
}

/// The picture that stands for this video, from where it was kept, or having
/// it made. None when it cannot be.
pub(crate) fn fetch(found: &Found, known: Option<&Known>, copies: &Path) -> Option<Got> {
    let cache = Cache::new(copies, u64::MAX);
    if let Some(known) = known {
        let look = cache.kept(&known.key).and_then(|e| e.look());
        let image = look.and_then(|l| strip::picture(&l, known.poster, ROOM));
        if let Some(image) = image {
            return Some(Got::Picture(image, None));
        }
    }
    let path = found.path.clone();
    match copies::want(&Job { kind: work::Kind::Look, path, copies: copies.into() }) {
        State::Done(facts) => {
            let entry = cache.entry(&found.path).ok()?;
            let poster = entry.poster();
            let image = strip::picture(&entry.look()?, poster, ROOM)?;
            Some(Got::Picture(image, Some(Known::new(found, entry.key(), poster, facts))))
        }
        State::Failed(_) => Some(Got::Never),
        _ => Some(Got::Later),
    }
}

/// So far from the left edge of the wall.
fn along(x: Pixels, left: Pixels, wide: f32) -> f32 {
    f32::from(x - left) / wide.max(1.0)
}
