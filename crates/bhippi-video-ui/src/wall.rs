//! All videos of a folder on one wall (`docs/video-plan.md` §14.6): those
//! that can be edited on top, then what came out of them, then all other
//! films. Rows of one height, every video in its own shape, the newest first.
//! Moving the mouse along one shows what is in it, a click opens it.
//!
//! Only the rows in view are drawn, and only their pictures are kept. What
//! was found out about a video is remembered, so the wall stands at once the
//! next time.

mod draw;
pub(crate) mod find;
mod made;
mod menu;
mod new;
mod rows;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::copy::{Cache, Entry};
use bhippi_film::reader::Facts;
use bhippi_film::work::{self, Job, State};
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_video::store::stem;
use bhippi_video::{Who, is_video_file};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Pixels, RenderImage,
    ScrollHandle, SharedString, Task, Window, point, prelude::*, px,
};

use crate::{agents, copies, strip};
use find::{Found, Index, Known};
use made::Made;
use rows::Row;

pub use bhippi_film::found::{EXPORTS, FILMS, is_film};
pub(crate) use draw::HEAD;
pub(crate) use find::is_shown;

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

/// Under videos that can be edited, films stand in rows so much lower.
const LOWER: f32 = 0.7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallEvent {
    /// There are more videos than before, or less.
    Found,
    /// This film was chosen.
    Open(PathBuf),
    /// This video, to go on with it.
    Edit(PathBuf),
    /// This film on a timeline: a new video with it.
    Cut(PathBuf),
    /// This file is somewhere else now, or was deleted.
    Moved { from: PathBuf, to: Option<PathBuf> },
    /// A new one, so wide and high.
    New([u32; 2]),
    /// The agents shall make one.
    Ask,
}

/// What lies together on the wall, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    /// Videos that can be edited.
    Made,
    /// What came out of them.
    Exported,
    Films,
}

impl Group {
    fn of(found: &Found) -> Self {
        let last = found.place.rsplit('/').next().unwrap_or_default();
        match () {
            () if is_video_file(&found.path) => Self::Made,
            () if last.eq_ignore_ascii_case(EXPORTS) => Self::Exported,
            () => Self::Films,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Made => "Videos",
            Self::Exported => "Exported",
            Self::Films => "Video files",
        }
    }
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

#[derive(Debug, Clone, PartialEq)]
enum Stand {
    /// It wants a picture, or a newer one.
    Not,
    Coming,
    /// These have to be looked at first.
    Waits(Vec<PathBuf>),
    Here,
    /// There is nothing in it yet.
    Empty,
    /// Nobody can read this file.
    Never,
}

struct Card {
    found: Found,
    group: Group,
    name: SharedString,
    known: Option<Known>,
    /// Since when. While it wants a newer one, the last.
    picture: Option<(Arc<RenderImage>, Instant)>,
    stand: Stand,
}

/// The video the mouse is on, and where along it.
struct Peek {
    film: PathBuf,
    part: f32,
    of: Looks,
}

enum Looks {
    /// When each of a film's pictures begins.
    Film(Vec<(i64, Arc<RenderImage>)>),
    /// One that can be edited is drawn as it is needed: what was drawn last,
    /// and for which part something is being drawn.
    Made { made: Option<Arc<Made>>, last: Option<Arc<RenderImage>>, draws: Option<f32> },
}

/// What came of asking for a picture.
pub(crate) enum Got {
    Picture(Arc<RenderImage>, Option<Box<Known>>),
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
    /// The bytes that previews take. None: not counted yet.
    takes: Option<u64>,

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
    /// What stands over some of the rows, and where.
    heads: Vec<(f32, &'static str)>,
    /// Counts what changes the rows, and for which width and count they are.
    version: u64,
    laid: Option<(f32, u64)>,

    /// Films somebody looked at while a card was asking for its picture.
    looked: Vec<PathBuf>,
    /// Those that cannot be read; nobody asks for them again.
    failed: HashSet<PathBuf>,

    peek: Option<Peek>,
    /// Chosen with the keys: its place among those shown.
    chosen: Option<usize>,
    /// The one that was opened last. From there the keys go on.
    last: Option<PathBuf>,
    /// The chosen one while its place is found anew.
    held: Option<PathBuf>,
    /// This one is to be shown as soon as it is found.
    marks: Option<PathBuf>,
    /// The shapes for a new one are shown.
    news: bool,
    menu: Option<menu::Menu>,
    naming: Option<menu::Naming>,
    said: Option<(SharedString, Task<()>)>,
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
        cx.subscribe(&search, |this, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Changed => {
                this.chosen = None;
                this.anew(cx);
                this.scroll.set_offset(point(px(0.), px(0.)));
            }
            TextInputEvent::Submit(_) => this.open_found(cx),
            TextInputEvent::PasteImage { .. } => {}
        })
        .detach();
        cx.on_release(Self::let_pictures_go).detach();
        // Somebody works on one of them, or does not any more.
        agents::watch_here(cx, |_, cx| cx.notify()).detach();
        let mut this = Self {
            root,
            copies,
            focus: cx.focus_handle(),
            keys: false,
            search,
            order: Order::Newest,
            ordering: false,
            takes: None,
            cards: Vec::new(),
            index: Index::new(),
            found: false,
            walking: false,
            again: false,
            writing: None,
            shown: Vec::new(),
            rows: Vec::new(),
            heads: Vec::new(),
            version: 0,
            laid: None,
            looked: Vec::new(),
            failed: HashSet::new(),
            peek: None,
            chosen: None,
            last: None,
            held: None,
            marks: None,
            news: false,
            menu: None,
            naming: None,
            said: None,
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
        let done = |c: &Card| matches!(c.stand, Stand::Here | Stand::Empty | Stand::Never);
        let laid = self.laid.is_some_and(|(_, version)| version == self.version);
        self.found
            && (laid || self.cards.is_empty())
            && self.in_view(0.0).flat_map(|r| self.of_row(r)).all(|i| done(&self.cards[i]))
    }

    /// How things are, for test runs.
    pub fn state(&self) -> String {
        let has = |c: &&Card| c.picture.is_some();
        format!(
            "{{\"found\":{},\"videos\":{},\"made\":{},\"shown\":{},\"rows\":{},\"pictures\":{},\"known\":{},\"chosen\":{:?}}}",
            self.found,
            self.cards.len(),
            self.cards.iter().filter(|c| c.group == Group::Made).count(),
            self.shown.len(),
            self.rows.len(),
            self.cards.iter().filter(has).count(),
            self.cards.iter().filter(|c| c.known.is_some()).count(),
            self.chosen.map_or(-1, |c| c as i64),
        )
    }

    fn let_pictures_go(&mut self, cx: &mut App) {
        self.unpeek();
        let cards = self.cards.drain(..).filter_map(|c| Some(c.picture?.0));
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
        let chosen = self.chosen.take().and_then(|c| self.shown.get(c));
        let chosen = chosen.map(|i| self.cards[*i].found.path.clone());
        // What a video shows may have come or gone with its films.
        let film = |f: &&Found| !is_video_file(&f.path);
        let same_films =
            self.cards.iter().map(|c| &c.found).filter(film).eq(found.iter().filter(film));
        let mut old: HashMap<PathBuf, Card> =
            self.cards.drain(..).map(|c| (c.found.path.clone(), c)).collect();
        let cards = found.into_iter().map(|f| match old.remove(&f.path) {
            Some(mut same) if same.found == f => {
                if !same_films && same.group == Group::Made && same.stand == Stand::Here {
                    same.stand = Stand::Not;
                }
                same
            }
            was => {
                self.failed.remove(&f.path);
                // One that was written anew keeps its picture until there is
                // another one.
                let (picture, last) = was.map_or((None, None), |c| (c.picture, c.known));
                let known = self.index.get(&f.path).filter(|k| k.is(&f)).cloned().or(last);
                let (name, group) = (name(&f, known.as_ref()), Group::of(&f));
                Card { found: f, group, name, known, picture, stand: Stand::Not }
            }
        });
        self.cards = cards.collect();
        self.old.extend(old.into_values().filter_map(|c| Some(c.picture?.0)));
        self.held = chosen;
        self.anew(cx);
    }

    /// Chooses this one and brings it into view, also when it was made only
    /// just now and is found a moment later.
    pub fn mark(&mut self, film: PathBuf, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.clear(cx));
        self.marks = Some(film);
        self.refresh(cx);
        cx.notify();
    }

    /// Does so, as soon as there is something to choose from.
    fn find_marked(&mut self, window: &mut Window) {
        let Some(film) = &self.marks else { return };
        if self.scroll.bounds().size.height <= px(0.) {
            // It was never drawn: it is known in a moment how high it is.
            return window.request_animation_frame();
        }
        let is_it = |i: &usize| self.cards[*i].found.path == *film;
        if let Some(at) = self.shown.iter().position(is_it) {
            (self.chosen, self.marks) = (Some(at), None);
            self.show_chosen();
        }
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

    /// Those that are searched for, group by group in the order that is
    /// wanted. The cards themselves lie the newest first.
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
        all.sort_by_key(|i| self.cards[*i].group);
        self.shown = all;
    }

    /// The rows of each group, one group under the other. A single one needs
    /// no name.
    fn lay_groups(&mut self, wide: f32) {
        let group = |i: &usize| self.cards[*i].group;
        let groups: Vec<&[usize]> = self.shown.chunk_by(|a, b| group(a) == group(b)).collect();
        let made = groups.first().is_some_and(|g| group(&g[0]) == Group::Made);
        let (mut all, mut heads, mut first, mut top) = (Vec::new(), Vec::new(), 0, 0.0);
        for (n, cards) in groups.iter().enumerate() {
            let own = group(&cards[0]);
            if n > 0 || (groups.len() > 1 && !made) {
                heads.push((top, own.label()));
                top += draw::HEADING;
            }
            let shapes: Vec<f32> = cards.iter().map(|i| self.cards[*i].shape()).collect();
            let target = rows::target(wide) * if made && own != Group::Made { LOWER } else { 1.0 };
            let mut rows = rows::rows(&shapes, wide, target, draw::BELOW);
            for row in &mut rows {
                row.top += top;
                row.cells.iter_mut().for_each(|c| c.film += first);
            }
            top = rows.last().map_or(top, |r| r.top + r.high + draw::BELOW);
            first += cards.len();
            all.extend(rows);
        }
        (self.rows, self.heads) = (all, heads);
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
        if let Some(path) = self.held.take() {
            let is_it = |i: &usize| self.cards[*i].found.path == path;
            self.chosen = self.shown.iter().position(is_it);
        }
        self.lay_groups(wide);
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
                    if job.copies == this.copies && this.looked(&job.path, failed) {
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

    /// Somebody looked at this film, or tried to. True: a card has waited for
    /// it, and asks once more.
    fn looked(&mut self, path: &Path, failed: bool) -> bool {
        if failed {
            self.failed.insert(path.into());
        }
        if self.cards.iter().any(|c| c.stand == Stand::Coming) {
            self.looked.push(path.into());
        } else {
            self.looked.clear();
        }
        let mut any = false;
        for card in &mut self.cards {
            let Stand::Waits(films) = &mut card.stand else { continue };
            films.retain(|p| p != path);
            if films.is_empty() {
                card.stand = Stand::Not;
                any = true;
            }
        }
        any
    }

    /// Fetches pictures for what is in view, and then for what is close.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let busy = |c: &&Card| matches!(c.stand, Stand::Coming | Stand::Waits(_));
        let coming = self.cards.iter().filter(busy).count();
        let near = self.in_view(1.0);
        let of = |rows: Range<usize>| rows.flat_map(|r| self.of_row(r)).collect::<Vec<_>>();
        let mut wanted = of(self.in_view(0.0));
        wanted.extend(of(near));
        wanted.retain(|i| self.cards[*i].stand == Stand::Not);
        let mut left = AT_ONCE.saturating_sub(coming);
        for i in wanted {
            // Some are named twice: seen, and close.
            if left > 0 && self.cards[i].stand == Stand::Not {
                left -= 1;
                self.fetch_one(i, cx);
            }
        }
        self.forget();
    }

    fn fetch_one(&mut self, i: usize, cx: &mut Context<Self>) {
        let card = &mut self.cards[i];
        card.stand = Stand::Coming;
        let found = card.found.clone();
        let known = card.known.clone().filter(|k| k.is(&found));
        let (copies, made) = (self.copies.clone(), card.group == Group::Made);
        if !made && self.failed.contains(&found.path) {
            card.stand = Stand::Never;
            return;
        }
        let failed = if made { self.failed.clone() } else { HashSet::new() };
        let work = cx.background_spawn(async move {
            if made {
                let got = made::fetch(&found, known.as_ref(), copies, failed).await;
                return (found, got);
            }
            let got = match fetch(&found, known.as_ref(), &copies) {
                Some(Got::Picture(image, new)) => match new.map(|k| *k).or(known) {
                    Some(known) => made::Got::Picture(image, known),
                    None => made::Got::Never,
                },
                Some(Got::Later) => made::Got::Later(vec![found.path.clone()]),
                Some(Got::Never) | None => made::Got::Never,
            };
            (found, got)
        });
        cx.spawn(async move |this, cx| {
            let (found, got) = work.await;
            this.update(cx, |this, cx| this.got(&found, got, cx)).ok();
        })
        .detach();
    }

    fn got(&mut self, found: &Found, got: made::Got, cx: &mut Context<Self>) {
        let Some(card) = self.cards.iter_mut().find(|c| c.found == *found) else { return };
        let (image, known, stand) = match got {
            made::Got::Picture(image, known) => (Some(image), Some(known), Stand::Here),
            made::Got::Empty(known) => (None, Some(known), Stand::Empty),
            made::Got::Later(mut waits) => {
                // Some may have been looked at before this was heard of.
                waits.retain(|p| !self.looked.contains(p));
                card.stand = if waits.is_empty() { Stand::Not } else { Stand::Waits(waits) };
                return cx.notify();
            }
            made::Got::Never => (None, None, Stand::Never),
        };
        let since = card.picture.as_ref().map(|(_, since)| *since);
        let fresh = image.map(|image| (image, since.unwrap_or_else(Instant::now)));
        self.old.extend(std::mem::replace(&mut card.picture, fresh).map(|(old, _)| old));
        card.stand = stand;
        if let Some(known) = known.filter(|k| card.known.as_ref() != Some(k)) {
            let shape = card.shape();
            card.name = name(found, Some(&known));
            card.known = Some(known.clone());
            let order = matches!(self.order, Order::Longest | Order::Name);
            if (card.shape() - shape).abs() > 0.001 || order {
                self.version += 1;
            }
            self.index.insert(found.path.clone(), known);
            self.write_soon(cx);
        }
        cx.notify();
    }

    /// Lets go of pictures that are far away.
    fn forget(&mut self) {
        if self.cards.iter().filter(|c| c.picture.is_some()).count() <= KEPT {
            return;
        }
        let near: Vec<usize> = self.in_view(3.0).flat_map(|r| self.of_row(r)).collect();
        for (i, card) in self.cards.iter_mut().enumerate() {
            if card.stand == Stand::Here && !near.contains(&i) {
                card.stand = Stand::Not;
                self.old.extend(card.picture.take().map(|(image, _)| image));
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
                self.draw_peek(cx);
                cx.notify();
            }
            return;
        }
        self.unpeek();
        let Some(card) = self.cards.iter().find(|c| c.found.path == film) else { return };
        let made = card.group == Group::Made;
        let known = card.known.clone();
        let of = match made {
            true => Looks::Made { made: None, last: None, draws: None },
            false => Looks::Film(Vec::new()),
        };
        self.peek = Some(Peek { film: film.into(), part, of });
        cx.notify();
        if made {
            if known.is_some_and(|k| k.facts.end > 0) {
                self.read_peek(film, cx);
            }
            return;
        }
        let Some(key) = known.map(|k| k.key) else { return };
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
                    p.of = Looks::Film(pictures);
                    cx.notify();
                }
                // Never painted: nothing holds them.
                _ => drop(pictures),
            })
            .ok();
        })
        .detach();
    }

    /// Reads the video under the mouse, to draw its pictures.
    fn read_peek(&mut self, film: &Path, cx: &mut Context<Self>) {
        let (copies, failed) = (self.copies.clone(), self.failed.clone());
        let film = film.to_path_buf();
        let at = film.clone();
        let work = cx.background_spawn(async move { Made::read(&at, copies, failed) });
        cx.spawn(async move |this, cx| {
            let read = work.await;
            this.update(cx, |this, cx| {
                let Some(p) = this.peek.as_mut().filter(|p| p.film == film) else { return };
                if let Looks::Made { made, .. } = &mut p.of {
                    *made = read;
                    this.draw_peek(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Draws what is under the mouse, one picture after the other.
    fn draw_peek(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &mut self.peek else { return };
        let Looks::Made { made: Some(made), draws, .. } = &mut p.of else { return };
        if draws.is_some() {
            return;
        }
        let (part, made, film) = (p.part, made.clone(), p.film.clone());
        *draws = Some(part);
        let at = (f64::from(part) * made.end() as f64) as i64;
        let work = cx.background_spawn(async move { made.draw(at.min(made.end() - 1)).await });
        cx.spawn(async move |this, cx| {
            let image = work.await;
            this.update(cx, |this, cx| {
                let peek = this.peek.as_mut().filter(|p| p.film == film);
                let Some(Peek { part: now, of: Looks::Made { last, draws, .. }, .. }) = peek else {
                    return;
                };
                *draws = None;
                let more = *now != part;
                if let Some(image) = image {
                    this.old.extend(last.replace(image));
                    cx.notify();
                }
                if more {
                    this.draw_peek(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn unpeek(&mut self) {
        match self.peek.take().map(|p| p.of) {
            Some(Looks::Film(all)) => self.old.extend(all.into_iter().map(|(_, image)| image)),
            Some(Looks::Made { last, .. }) => self.old.extend(last),
            None => {}
        }
    }

    fn peek_away(&mut self, film: &Path, cx: &mut Context<Self>) {
        if self.peek.as_ref().is_some_and(|p| p.film == film) {
            self.unpeek();
            cx.notify();
        }
    }

    fn open(&mut self, film: &Path, cx: &mut Context<Self>) {
        self.unpeek();
        (self.chosen, self.marks, self.last) = (None, None, Some(film.into()));
        cx.emit(match is_video_file(film) {
            true => WallEvent::Edit(film.into()),
            false => WallEvent::Open(film.into()),
        });
    }

    // ------------------------------------------------------------ the keys

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.key == "escape" && self.naming.take().is_some() {
            // It keeps the name it had.
            window.focus(&self.focus);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let searches = self.search.focus_handle(cx).is_focused(window);
        if k.key == "escape" && searches && !(self.ordering || self.news || self.menu.is_some()) {
            // What was typed goes first, then the field lets go of the keys.
            if self.search.read(cx).text().is_empty() {
                window.focus(&self.focus);
            } else {
                self.search.update(cx, |field, cx| field.clear(cx));
                self.anew(cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // A field has them.
        if k.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        let last = self.shown.len().saturating_sub(1);
        let to = match k.key.as_str() {
            "left" | "right" | "up" | "down" if self.chosen.is_none() => {
                let opened = self.last.as_ref();
                let is_it = |i: &usize| opened == Some(&self.cards[*i].found.path);
                self.shown.iter().position(is_it).unwrap_or(0)
            }
            "left" => self.chosen.map_or(0, |c| c.saturating_sub(1)),
            "right" => self.chosen.map_or(0, |c| (c + 1).min(last)),
            // Above the first row is the search field.
            "up" if Some(self.beside(-1)) == self.chosen => {
                self.chosen = None;
                self.search.read(cx).focus(window);
                cx.stop_propagation();
                cx.notify();
                return;
            }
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
            "escape" if self.ordering || self.news || self.menu.is_some() => {
                (self.ordering, self.news, self.menu) = (false, false, None);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "f2" => {
                let card = self.chosen.and_then(|c| self.shown.get(c)).map(|i| &self.cards[*i]);
                let made = card.filter(|c| c.group == Group::Made);
                if let Some(path) = made.map(|c| c.found.path.clone()) {
                    self.name_card(&path, window, cx);
                    cx.stop_propagation();
                }
                return;
            }
            _ => return,
        };
        if !self.shown.is_empty() {
            (self.chosen, self.marks) = (Some(to), None);
            self.show_chosen();
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Enter while searching: the first one that was found.
    fn open_found(&mut self, cx: &mut Context<Self>) {
        self.sort(cx);
        let searches = !self.search.read(cx).text().trim().is_empty();
        let first = self.shown.first().filter(|_| searches);
        if let Some(path) = first.map(|i| self.cards[*i].found.path.clone()) {
            self.open(&path, cx);
        }
    }

    /// The down key while searching: to what was found.
    fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        if !self.shown.is_empty() {
            (self.chosen, self.marks) = (Some(0), None);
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

/// A film goes by its file's name, a video by its own.
fn name(found: &Found, known: Option<&Known>) -> SharedString {
    if !is_video_file(&found.path) {
        let name = found.path.file_name().unwrap_or_default();
        return name.to_string_lossy().into_owned().into();
    }
    let own = known.and_then(|k| k.name.as_ref()).map(|n| n.name.trim().to_string());
    own.filter(|n| !n.is_empty()).unwrap_or_else(|| stem(&found.path)).into()
}

/// The picture that stands for this video, from where it was kept, or having
/// it made. None when it cannot be.
pub(crate) fn fetch(found: &Found, known: Option<&Known>, copies: &Path) -> Option<Got> {
    let cache = Cache::new(copies, u64::MAX);
    if let Some(known) = known {
        let look = cache.kept(&known.key).inspect(Entry::used).and_then(|e| e.look());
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
            let known = Known::new(found, entry.key(), poster, facts);
            Some(Got::Picture(image, Some(Box::new(known))))
        }
        State::Failed(_) => Some(Got::Never),
        _ => Some(Got::Later),
    }
}

/// So far from the left edge of the wall.
fn along(x: Pixels, left: Pixels, wide: f32) -> f32 {
    f32::from(x - left) / wide.max(1.0)
}
