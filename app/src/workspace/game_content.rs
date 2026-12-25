//! The Game pane's content browser: everything the game is made of in one
//! grid, with filter tags (levels, models, HUD, materials, FX …), a search,
//! a path with its history, and the folders as a tree at the side. A double
//! click opens the thing where it is edited; models, pictures and prefabs
//! drag into the scene; a right click renames, copies and deletes.
//!
//! Only the rows on screen are laid out, and only their pictures are drawn:
//! one at a time on a thread of their own, kept in the project's cache.

mod looks;

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use bhippi_game::arrange::{self, Removed};
use bhippi_game::content::{self, Item, Kind, Pictures};
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::SPACE_SM;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Hsla, KeyDownEvent, Modifiers, Pixels, Point,
    RenderImage, UniformListScrollHandle, Window, hsla, prelude::*, px,
};

use super::game_sound::{self, SoundPlayer};
use super::splitter::{Layout, TILE, TREE};

/// Under the picture: the colour line, the name and the kind.
const FOOT: f32 = 42.;
/// The side of a kept picture.
const PICTURE: u32 = 192;
/// After this long without work the viewer for models is let go.
const REST: Duration = Duration::from_secs(4);
/// So many pictures are held for the grid (about 150 KB each).
const MOST_HELD: usize = 600;

/// What the user wants to see, for the Game pane to do.
pub(super) enum Open {
    Level(String),
    /// A model with its lists, in Model mode (its name).
    Model(String),
    File(String),
    /// A level got another name: before, after.
    Moved(String, String),
}

/// The panel's own part of the layout changed.
pub(super) struct Kept;

/// One place in the grid.
#[derive(Clone, Debug, PartialEq)]
enum Entry {
    /// A folder, with how many things lie below it.
    Folder(String, usize),
    /// In `items`.
    Item(usize),
}

/// What a name is being typed for.
#[derive(Clone, PartialEq)]
enum Naming {
    Rename(String),
    /// In this folder.
    NewFolder(String),
}

struct Edit {
    what: Naming,
    input: Entity<TextInput>,
}

/// One line at the foot: what was done, or why not.
struct Notice {
    text: String,
    bad: bool,
    undo: Option<Removed>,
}

type Picture = (Option<SystemTime>, Option<Arc<RenderImage>>);
type Drawn = (String, Option<SystemTime>, Option<image::RgbaImage>);

pub struct ContentPanel {
    root: PathBuf,
    /// `None` until the first look.
    items: Option<Arc<Vec<Item>>>,
    /// What the grid shows, in order.
    shown: Arc<Vec<Entry>>,
    /// Every folder, with how many things lie below it. The first is the
    /// whole project.
    folders: Vec<(String, usize)>,
    /// How many of each kind there are.
    counts: Vec<(Kind, usize)>,
    search: Entity<TextInput>,
    /// What is searched for, in small letters.
    query: String,
    tags: BTreeSet<Kind>,
    /// The folders looked at, and which of them now ("" for all).
    been: Vec<String>,
    now: usize,
    /// The folders open in the tree.
    open: BTreeSet<String>,
    /// The chosen things' paths; the last leads.
    chosen: Vec<String>,
    /// Where a range starts (in `shown`).
    anchor: usize,
    tree: f32,
    tree_open: bool,
    tile: f32,
    list: bool,
    edit: Option<Edit>,
    menu: Option<(Point<Pixels>, Option<String>)>,
    notice: Option<Notice>,
    /// The level in the viewport.
    in_view: String,
    focus: FocusHandle,
    pictures: HashMap<String, Picture>,
    asked: HashSet<String>,
    desk: Arc<Desk>,
    /// Counts the frames, for what to draw first.
    frame: u64,
    /// The pictures held, oldest first.
    held: VecDeque<String>,
    sound: Entity<SoundPlayer>,
    /// Whether the bar for sounds is shown, and what is heard.
    heard: (bool, Option<String>),
    stale: Vec<Arc<RenderImage>>,
    width: Rc<Cell<f32>>,
    slider: Rc<Cell<(f32, f32)>>,
    scroll: UniformListScrollHandle,
    tree_scroll: gpui::ScrollHandle,
}

impl Drop for ContentPanel {
    fn drop(&mut self) {
        self.desk.tell(|o| o.closed = true);
    }
}

impl EventEmitter<Open> for ContentPanel {}
impl EventEmitter<Kept> for ContentPanel {}

/// A picture that is wanted: for which file, as it was when, and in which
/// frame it was asked for.
type Ask = (String, Option<SystemTime>, u64);

/// What the drawing thread has to do. What is on screen comes first; in
/// between, the pictures of all other files are made and kept, so they are
/// there when one scrolls to them.
#[derive(Default)]
struct Orders {
    asks: Vec<Ask>,
    /// Every file, when they have to be gone through (again).
    all: Option<Vec<String>>,
    closed: bool,
}

#[derive(Default)]
struct Desk {
    orders: Mutex<Orders>,
    wake: Condvar,
}

enum Job {
    One(Ask),
    All(Vec<String>),
    Rest,
}

impl Desk {
    fn orders(&self) -> MutexGuard<'_, Orders> {
        self.orders.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell(&self, change: impl FnOnce(&mut Orders)) {
        change(&mut self.orders());
        self.wake.notify_one();
    }

    /// Waits for work; `None` when the panel is gone.
    fn next(&self, rested: bool) -> Option<Job> {
        let mut orders = self.orders();
        loop {
            if orders.closed {
                return None;
            }
            // The newest frame first, and in it from the top.
            if let Some(newest) = orders.asks.iter().map(|a| a.2).max() {
                let n = orders.asks.iter().position(|a| a.2 == newest)?;
                return Some(Job::One(orders.asks.remove(n)));
            }
            if let Some(all) = orders.all.take() {
                return Some(Job::All(all));
            }
            if rested {
                orders = self.wake.wait(orders).unwrap_or_else(|e| e.into_inner());
            } else {
                let (o, late) =
                    self.wake.wait_timeout(orders, REST).unwrap_or_else(|e| e.into_inner());
                orders = o;
                if late.timed_out() && orders.asks.is_empty() && orders.all.is_none() {
                    return Some(Job::Rest);
                }
            }
        }
    }

    fn hurry(&self) -> bool {
        let orders = self.orders();
        orders.closed || !orders.asks.is_empty() || orders.all.is_some()
    }
}

/// The thread that draws: ends when the panel is gone.
fn artist(root: PathBuf, desk: Arc<Desk>) -> async_channel::Receiver<Drawn> {
    let (tell, told) = async_channel::unbounded();
    let _ = std::thread::Builder::new().name("content-pictures".into()).spawn(move || {
        let mut pictures = Pictures::new(root, PICTURE);
        let mut rested = false;
        while let Some(job) = desk.next(rested) {
            rested = false;
            match job {
                Job::One((path, changed, _)) => {
                    let picture = if content::has_picture(&path) {
                        pictures.draw(&path)
                    } else {
                        pictures.read(&path)
                    };
                    if tell.send_blocking((path, changed, picture)).is_err() {
                        return;
                    }
                }
                Job::All(files) => {
                    pictures.fill(&files, &|| desk.hurry(), |_, _| ());
                    // Put aside for something on screen: goes on after it.
                    let mut orders = desk.orders();
                    if !orders.asks.is_empty() && orders.all.is_none() {
                        orders.all = Some(files);
                    }
                }
                Job::Rest => {
                    pictures.rest();
                    rested = true;
                }
            }
        }
    });
    told
}

fn picture_of(mut p: image::RgbaImage) -> Arc<RenderImage> {
    p.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Arc::new(RenderImage::new(vec![image::Frame::new(p)]))
}

/// A frame of the viewport (blue first) as a small picture (red first).
fn shrink(frame: &RenderImage) -> Option<image::RgbaImage> {
    let size = frame.size(0);
    let (w, h) = (size.width.0 as u32, size.height.0 as u32);
    let full = image::RgbaImage::from_raw(w, h, frame.as_bytes(0)?.to_vec())?;
    let k = ((PICTURE * 2) as f32 / w.max(h) as f32).min(1.);
    let (w, h) = ((w as f32 * k) as u32, (h as f32 * k) as u32);
    let mut small = image::imageops::thumbnail(&full, w.max(1), h.max(1));
    small.pixels_mut().for_each(|p| p.0 = [p.0[2], p.0[1], p.0[0], 255]);
    Some(small)
}

impl ContentPanel {
    pub fn new(root: PathBuf, layout: &Layout, cx: &mut Context<Self>) -> Self {
        let open = layout.folders.get(&key(&root)).cloned().unwrap_or_default();
        let search = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search content", cx);
            input.set_max_lines(1, cx);
            input.set_compact(true);
            input
        });
        cx.subscribe(&search, |this, _, event, cx| {
            if let TextInputEvent::Changed = event {
                this.query = this.search.read(cx).text().trim().to_lowercase();
                this.filter(cx);
            }
        })
        .detach();
        let desk = Arc::new(Desk::default());
        let drawn = artist(root.clone(), desk.clone());
        let sound = cx.new(|cx| SoundPlayer::new(root.clone(), cx));
        cx.subscribe(&sound, |this, sound, _: &game_sound::Changed, cx| {
            // The bar draws itself; the tiles change only with play and pause.
            let now = {
                let s = sound.read(cx);
                (s.shown().is_some(), s.playing().map(str::to_string))
            };
            if this.heard != now {
                this.heard = now;
                cx.notify();
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok((path, changed, picture)) = drawn.recv().await {
                let picture = picture.map(picture_of);
                let seen = this.update(cx, |this, cx| {
                    this.hold(path, (changed, picture));
                    cx.notify();
                });
                if seen.is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            root,
            items: None,
            shown: Default::default(),
            folders: Vec::new(),
            counts: Vec::new(),
            search,
            query: String::new(),
            tags: BTreeSet::new(),
            been: vec![String::new()],
            now: 0,
            open: open.into_iter().collect(),
            chosen: Vec::new(),
            anchor: 0,
            tree: layout.tree,
            tree_open: layout.tree_open,
            tile: layout.tile,
            list: layout.list,
            edit: None,
            menu: None,
            notice: None,
            in_view: String::new(),
            focus: cx.focus_handle(),
            pictures: HashMap::new(),
            asked: HashSet::new(),
            desk,
            frame: 0,
            held: VecDeque::new(),
            sound,
            heard: (false, None),
            stale: Vec::new(),
            width: Rc::new(Cell::new(0.)),
            slider: Default::default(),
            scroll: UniformListScrollHandle::new(),
            tree_scroll: gpui::ScrollHandle::new(),
        };
        this.look(cx);
        this
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    /// Lists the files again, away from the interface.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let (items, dirs) = cx
                .background_spawn(async move { (content::list(&root), arrange::folders(&root)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let folders = folders(&items, &dirs);
                if this.items.as_deref() == Some(&items) && this.folders == folders {
                    return;
                }
                // Changed files get a new picture.
                for i in &items {
                    if this.pictures.get(&i.path).is_some_and(|p| p.0 != i.changed) {
                        this.asked.remove(&i.path);
                    }
                }
                this.tags.retain(|t| items.iter().any(|i| i.is(*t)));
                this.folders = folders;
                let count = |k: Kind| items.iter().filter(|i| i.is(k)).count();
                this.counts = Kind::ALL.into_iter().map(|k| (k, count(k))).collect();
                this.counts.retain(|c| c.1 > 0);
                // A folder that is gone: the nearest one above it.
                let mut at = this.folder().to_string();
                while !this.folders.iter().any(|f| f.0 == at) {
                    at = above(&at).to_string();
                }
                let now = this.now;
                this.been[now] = at;
                let there = |p: &String| {
                    items.iter().any(|i| i.path == *p) || this.folders.iter().any(|f| f.0 == *p)
                };
                this.chosen.retain(there);
                let files = items.iter().map(|i| i.path.clone()).collect();
                this.desk.tell(|o| o.all = Some(files));
                this.items = Some(Arc::new(items));
                this.arrange();
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes a level's picture, as the viewport showed it.
    pub fn level_seen(&mut self, path: String, frame: Arc<RenderImage>, cx: &mut Context<Self>) {
        self.in_view.clone_from(&path);
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let picture = cx
                .background_spawn(async move {
                    let small = shrink(&frame)?;
                    Pictures::new(root, PICTURE).keep_for(&file, &small);
                    Some(picture_of(small))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let changed = this
                    .items
                    .as_ref()
                    .and_then(|all| all.iter().find(|i| i.path == path))
                    .and_then(|i| i.changed);
                this.asked.insert(path.clone());
                this.hold(path, (changed, picture));
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps a picture for the grid; those held longest go when there are
    /// many (their files are kept, so they come back at once).
    fn hold(&mut self, path: String, picture: Picture) {
        match self.pictures.insert(path.clone(), picture) {
            Some(old) => self.stale.extend(old.1),
            None => self.held.push_back(path),
        }
        while self.held.len() > MOST_HELD {
            let Some(old) = self.held.pop_front() else { break };
            self.asked.remove(&old);
            self.stale.extend(self.pictures.remove(&old).and_then(|p| p.1));
        }
    }

    /// The pictures held, for the window to let go of.
    pub fn take_pictures(&mut self) -> Vec<Arc<RenderImage>> {
        self.stale.extend(self.pictures.drain().filter_map(|(_, (_, p))| p));
        self.held.clear();
        self.asked.clear();
        std::mem::take(&mut self.stale)
    }

    /// Filters again, from the top.
    fn filter(&mut self, cx: &mut Context<Self>) {
        self.arrange();
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    /// What the grid shows, from the folder, the tags and the words.
    fn arrange(&mut self) {
        let Some(items) = &self.items else { return };
        self.shown = Arc::new(pass(items, &self.folders, &self.tags, self.folder(), &self.query));
    }

    fn toggle_tag(&mut self, tag: Option<Kind>, cx: &mut Context<Self>) {
        match tag {
            None => self.tags.clear(),
            Some(t) => {
                if !self.tags.remove(&t) {
                    self.tags.insert(t);
                }
            }
        }
        self.filter(cx);
    }

    /// Asks for the pictures of the tiles on screen.
    fn want(&mut self, i: usize) {
        let Some(item) = self.items.as_ref().and_then(|all| all.get(i)) else { return };
        let maybe = item.kind == Kind::Level || content::has_picture(&item.path);
        if maybe && self.asked.insert(item.path.clone()) {
            let ask = (item.path.clone(), item.changed, self.frame);
            self.desk.tell(|o| o.asks.push(ask));
        }
    }

    // ---------------------------------------------------------- places

    fn folder(&self) -> &str {
        &self.been[self.now]
    }

    /// Looks into a folder; the way back is kept.
    fn go(&mut self, folder: &str, cx: &mut Context<Self>) {
        if folder != self.folder() {
            self.been.truncate(self.now + 1);
            self.been.push(folder.to_string());
            self.now += 1;
        }
        self.arrived(cx);
    }

    /// Back (or forward) to where one was.
    fn travel(&mut self, back: bool, cx: &mut Context<Self>) {
        let to = if back { self.now.checked_sub(1) } else { Some(self.now + 1) };
        if let Some(to) = to.filter(|t| *t < self.been.len()) {
            self.now = to;
            self.arrived(cx);
        }
    }

    fn arrived(&mut self, cx: &mut Context<Self>) {
        let mut up = above(self.folder()).to_string();
        while !up.is_empty() {
            let next = above(&up).to_string();
            self.open.insert(up);
            up = next;
        }
        self.chosen.clear();
        self.anchor = 0;
        self.edit = None;
        self.filter(cx);
    }

    fn fold(&mut self, folder: &str, open: Option<bool>, cx: &mut Context<Self>) {
        let is = self.open.contains(folder);
        let to = open.unwrap_or(!is) && self.has_folders(folder);
        if to != is {
            if to {
                self.open.insert(folder.to_string());
            } else {
                self.open.remove(folder);
            }
            self.kept(cx);
        }
    }

    fn has_folders(&self, folder: &str) -> bool {
        self.folders.iter().any(|f| !f.0.is_empty() && above(&f.0) == folder)
    }

    /// The rows of the tree: folders whose parents are all open, with how
    /// deep they lie.
    fn tree_rows(&self) -> Vec<(String, usize)> {
        self.folders
            .iter()
            .filter(|(f, _)| {
                let mut up = above(f);
                while !up.is_empty() && self.open.contains(up) {
                    up = above(up);
                }
                up.is_empty()
            })
            .map(|(f, _)| (f.clone(), if f.is_empty() { 0 } else { f.matches('/').count() }))
            .collect()
    }

    fn kept(&self, cx: &mut Context<Self>) {
        cx.emit(Kept);
        cx.notify();
    }

    /// For the smoke run's scripted hands.
    pub fn smoke_facts(&self) -> serde_json::Value {
        let shown: Vec<_> = (0..self.shown.len()).filter_map(|n| self.path_at(n)).collect();
        serde_json::json!({
            "folder": self.folder(), "shown": shown, "chosen": self.chosen,
            "naming": self.edit.is_some(), "menu": self.menu.is_some(),
            "notice": self.notice.as_ref().map(|n| n.text.clone()),
        })
    }

    /// Puts the panel's sizes and open folders into the layout.
    pub fn keep_in(&self, layout: &mut Layout) {
        (layout.tree, layout.tree_open) = (self.tree, self.tree_open);
        (layout.tile, layout.list) = (self.tile, self.list);
        let open: Vec<String> = self.open.iter().cloned().collect();
        if open.is_empty() {
            layout.folders.remove(&key(&self.root));
        } else {
            layout.folders.insert(key(&self.root), open);
        }
    }

    fn resize_tiles(&mut self, to: f32, cx: &mut Context<Self>) {
        let to = TILE.fit(to, f32::INFINITY);
        if to != self.tile {
            self.tile = to;
            self.kept(cx);
        }
    }

    // -------------------------------------------------------- choosing

    fn path_at(&self, n: usize) -> Option<String> {
        Some(match self.shown.get(n)? {
            Entry::Folder(f, _) => f.clone(),
            Entry::Item(i) => self.items.as_ref()?.get(*i)?.path.clone(),
        })
    }

    fn item(&self, path: &str) -> Option<&Item> {
        self.items.as_ref()?.iter().find(|i| i.path == path)
    }

    fn lead(&self) -> Option<&str> {
        self.chosen.last().map(String::as_str)
    }

    fn choose(&mut self, n: usize, m: Modifiers, cx: &mut Context<Self>) {
        let Some(path) = self.path_at(n) else { return };
        if m.shift {
            let range = self.anchor.min(n)..=self.anchor.max(n);
            self.chosen = range.filter_map(|i| self.path_at(i)).filter(|p| *p != path).collect();
            self.chosen.push(path);
        } else if m.secondary() {
            let was = self.chosen.len();
            self.chosen.retain(|p| *p != path);
            if self.chosen.len() == was {
                self.chosen.push(path);
            }
            self.anchor = n;
        } else {
            self.chosen = vec![path];
            self.anchor = n;
        }
        self.notice = None;
        self.offer_sound(cx);
        cx.notify();
    }

    fn columns(&self) -> usize {
        if self.list { 1 } else { columns(self.grid_room(), self.tile).0 }
    }

    /// The grid's width.
    fn grid_room(&self) -> f32 {
        let width = self.width.get();
        if self.tree_shown() { width - self.tree_width() } else { width }
    }

    fn tree_shown(&self) -> bool {
        self.tree_open && self.width.get() >= 420.
    }

    fn tree_width(&self) -> f32 {
        TREE.fit(self.tree, self.width.get() - 260.)
    }

    fn step(&mut self, by: isize, m: Modifiers, cx: &mut Context<Self>) {
        let Some(last) = self.shown.len().checked_sub(1) else { return };
        let at = self
            .lead()
            .and_then(|l| (0..self.shown.len()).find(|n| self.path_at(*n).as_deref() == Some(l)));
        let to = at.map_or(0, |at| (at as isize + by).clamp(0, last as isize) as usize);
        let only = Modifiers { shift: m.shift, ..Default::default() };
        self.choose(to, only, cx);
        self.scroll.scroll_to_item(to / self.columns(), gpui::ScrollStrategy::Center);
    }

    fn open_path(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.folders.iter().any(|f| f.0 == path) {
            return self.go(path, cx);
        }
        let Some(item) = self.item(path) else { return };
        let (kind, path) = (item.kind, item.path.clone());
        if kind == Kind::Sound {
            return self.listen(&path, cx);
        }
        cx.emit(match kind {
            Kind::Level => Open::Level(path),
            _ => Open::File(path),
        });
        cx.notify();
    }

    /// Plays a sound, or pauses it.
    fn listen(&mut self, path: &str, cx: &mut Context<Self>) {
        self.sound.update(cx, |s, cx| s.toggle(path, cx));
    }

    /// The bar for sounds follows what is chosen, while nothing plays.
    fn offer_sound(&mut self, cx: &mut Context<Self>) {
        let lead = self.lead().and_then(|l| self.item(l));
        let lead = lead.filter(|i| i.kind == Kind::Sound).map(|i| i.path.clone());
        self.sound.update(cx, |s, cx| match lead {
            _ if s.playing().is_some() => {}
            Some(path) => s.show(&path, cx),
            None if s.shown().is_some() => s.stop(cx),
            None => {}
        });
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        if self.edit.is_some() {
            if key == "escape" {
                self.edit = None;
                window.focus(&self.focus);
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if !self.focus.is_focused(window) {
            return;
        }
        let row = self.columns() as isize;
        match key {
            "left" if m.alt => self.travel(true, cx),
            "right" if m.alt => self.travel(false, cx),
            "up" if m.alt => self.up(cx),
            "backspace" => self.travel(true, cx),
            // With no file chosen the keys act on the folder, as in a tree.
            "left" | "right" if self.list || self.chosen.is_empty() => {
                let left = key == "left";
                let at = self.folder().to_string();
                let open = self.open.contains(&at);
                match fold_key(left, open, self.has_folders(&at), at.is_empty()) {
                    Fold::Close => self.fold(&at, Some(false), cx),
                    Fold::Open => self.fold(&at, Some(true), cx),
                    Fold::Up => self.up(cx),
                    Fold::Nothing if !self.list => self.step(if left { -1 } else { 1 }, m, cx),
                    Fold::Nothing => {}
                }
            }
            "left" => self.step(-1, m, cx),
            "right" => self.step(1, m, cx),
            "up" => self.step(-row, m, cx),
            "down" => self.step(row, m, cx),
            "home" => self.step(isize::MIN / 2, m, cx),
            "end" => self.step(isize::MAX / 2, m, cx),
            "enter" => {
                if let Some(path) = self.lead().map(str::to_string) {
                    self.open_path(&path, cx);
                }
            }
            "space" if !m.modified() => {
                let sound = self.lead().and_then(|l| self.item(l));
                let sound = sound.filter(|i| i.kind == Kind::Sound).map(|i| i.path.clone());
                let Some(path) = sound else { return };
                self.listen(&path, cx);
            }
            "escape" if self.menu.is_some() => self.menu = None,
            "escape" => self.chosen.clear(),
            "f2" => self.start_rename(window, cx),
            "delete" => self.delete(cx),
            "a" if m.secondary() => {
                self.chosen = (0..self.shown.len()).filter_map(|n| self.path_at(n)).collect();
            }
            "d" if m.secondary() => self.duplicate(cx),
            "z" if m.secondary() => self.undo(cx),
            "=" | "+" if m.secondary() => self.resize_tiles(self.tile + 16., cx),
            "-" if m.secondary() => self.resize_tiles(self.tile - 16., cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        let up = above(self.folder()).to_string();
        self.go(&up, cx);
    }

    // -------------------------------------------------------- changing

    fn said(&mut self, text: String, bad: bool, cx: &mut Context<Self>) {
        self.notice = Some(Notice { text, bad, undo: None });
        cx.notify();
    }

    fn start(&mut self, what: Naming, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_max_lines(1, cx);
            input.set_compact(true);
            input.set_text(text, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let TextInputEvent::Submit(name) = event {
                let name = name.clone();
                this.name(&name, window, cx);
            }
        })
        .detach();
        input.update(cx, |i, _| i.focus(window));
        self.menu = None;
        self.notice = None;
        self.edit = Some(Edit { what, input });
        cx.notify();
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.lead().and_then(|l| self.item(l)).cloned() else { return };
        self.start(Naming::Rename(item.path), &item.name, window, cx);
    }

    fn start_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.folder().to_string();
        self.start(Naming::NewFolder(at), "", window, cx);
    }

    /// The typed name is done.
    fn name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let result = match &edit.what {
            Naming::Rename(path) => arrange::rename(&self.root, path, name).inspect(|to| {
                if path.ends_with(".scene.json") && *path == self.in_view {
                    cx.emit(Open::Moved(path.clone(), to.clone()));
                }
            }),
            Naming::NewFolder(at) => arrange::new_folder(&self.root, at, name).inspect(|_| {
                self.open.insert(at.clone());
            }),
        };
        match result {
            Ok(to) => {
                self.edit = None;
                self.chosen = vec![to];
                window.focus(&self.focus);
                self.look(cx);
            }
            Err(why) => self.said(why, true, cx),
        }
        cx.notify();
    }

    fn duplicate(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let from: Vec<String> =
            self.chosen.iter().filter(|p| self.item(p).is_some()).cloned().collect();
        let mut made = Vec::new();
        for path in from {
            match arrange::duplicate(&self.root, &path) {
                Ok(to) => made.push(to),
                Err(why) => return self.said(why, true, cx),
            }
        }
        if !made.is_empty() {
            self.chosen = made;
            self.look(cx);
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let (files, dirs): (Vec<String>, Vec<String>) =
            self.chosen.iter().cloned().partition(|p| self.item(p).is_some());
        if files.contains(&self.in_view) {
            return self.said("This level is open. Open another one first.".into(), true, cx);
        }
        let what = match files.as_slice() {
            [] => String::new(),
            [one] => self.item(one).map(|i| i.name.clone()).unwrap_or_default(),
            many => format!("{} things", many.len()),
        };
        if !files.is_empty() {
            match arrange::remove(&self.root, &files) {
                Ok(gone) => {
                    let text = format!("Deleted {what}");
                    self.notice = Some(Notice { text, bad: false, undo: Some(gone) });
                }
                Err(why) => return self.said(why, true, cx),
            }
        }
        for dir in dirs {
            if let Err(why) = arrange::remove_folder(&self.root, &dir) {
                self.said(why, true, cx);
            }
        }
        self.chosen.clear();
        self.look(cx);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(gone) = self.notice.take().and_then(|n| n.undo) else { return };
        if let Err(why) = arrange::restore(&self.root, &gone) {
            self.said(why, true, cx);
        }
        self.look(cx);
        cx.notify();
    }
}

/// How a project is named in the kept layout.
fn key(root: &std::path::Path) -> String {
    root.to_string_lossy().replace('\\', "/")
}

/// The folder a folder lies in ("" at the top).
/// What Left or Right does to the folder looked into.
#[derive(Debug, PartialEq)]
enum Fold {
    Close,
    Open,
    Up,
    Nothing,
}

/// Left closes an open folder, then goes to the one above; Right opens a
/// closed one. The top (All content) neither closes nor has an above.
fn fold_key(left: bool, open: bool, has_folders: bool, top: bool) -> Fold {
    match (left, top) {
        (_, true) => Fold::Nothing,
        (true, _) if open && has_folders => Fold::Close,
        (true, _) => Fold::Up,
        (false, _) if has_folders && !open => Fold::Open,
        (false, _) => Fold::Nothing,
    }
}

fn above(folder: &str) -> &str {
    folder.rsplit_once('/').map_or("", |(up, _)| up)
}

/// A folder, or anything in it.
fn below(at: &str, folder: &str) -> bool {
    folder.is_empty() || at.strip_prefix(folder).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// How many tiles stand side by side, and how wide each is; each is at least
/// `tile` wide.
fn columns(width: f32, tile: f32) -> (usize, f32) {
    let room = (width - 2. * SPACE_SM - 8.).max(tile);
    let n = ((room + SPACE_SM) / (tile + SPACE_SM)).floor().max(1.) as usize;
    (n, ((room + SPACE_SM) / n as f32 - SPACE_SM).floor())
}

/// What the grid shows for a folder. With tags or words everything below it
/// that fits; else the folders and things right in it, or all there is for
/// the whole project.
fn pass(
    items: &[Item],
    folders: &[(String, usize)],
    tags: &BTreeSet<Kind>,
    folder: &str,
    query: &str,
) -> Vec<Entry> {
    let narrowed = !tags.is_empty() || !query.is_empty();
    let deep = narrowed || folder.is_empty();
    let fits = |i: &Item| {
        (tags.is_empty() || tags.iter().any(|t| i.is(*t)))
            && (query.is_empty()
                || i.path.to_lowercase().contains(query)
                || i.kind.one().to_lowercase().contains(query))
    };
    let inner = folders
        .iter()
        .filter(|(f, _)| !deep && above(f) == folder && f != folder)
        .map(|(f, n)| Entry::Folder(f.clone(), *n));
    let things = items
        .iter()
        .enumerate()
        .filter(|(_, i)| if deep { below(&i.folder, folder) } else { i.folder == folder })
        .filter(|(_, i)| fits(i))
        .map(|(n, _)| Entry::Item(n));
    inner.chain(things).collect()
}

/// Every folder, each after the one it lies in, with how many things lie
/// below it; the first is the whole project.
fn folders(items: &[Item], dirs: &[String]) -> Vec<(String, usize)> {
    let mut all: BTreeSet<Vec<&str>> = dirs.iter().map(|d| d.split('/').collect()).collect();
    for i in items {
        let mut at = i.folder.as_str();
        while !at.is_empty() {
            all.insert(at.split('/').collect());
            at = above(at);
        }
    }
    let count = |f: &str| items.iter().filter(|i| below(&i.folder, f)).count();
    std::iter::once(String::new())
        .chain(all.into_iter().map(|f| f.join("/")))
        .map(|f| (f.clone(), count(&f)))
        .collect()
}

pub(super) fn glyph(kind: Kind) -> Icon {
    match kind {
        Kind::Level => Icon::SceneTree,
        Kind::Prefab => Icon::Tiles,
        Kind::Model => Icon::Cube,
        Kind::Terrain => Icon::Scatter,
        Kind::Material => Icon::Shine,
        Kind::Shader => Icon::ToneCurve,
        Kind::Texture => Icon::Checker,
        Kind::Sprite => Icon::FileImage,
        Kind::Effect => Icon::Sparkles,
        Kind::Hud => Icon::Layout,
        Kind::Video => Icon::Play,
        Kind::Sound => Icon::VolumeUp,
        Kind::Script => Icon::FileCode,
        Kind::Graph => Icon::Nodes,
        Kind::Font => Icon::Type,
        Kind::Light => Icon::Daylight,
        Kind::Test => Icon::ShieldCheck,
        Kind::Document => Icon::FileText,
        Kind::Data => Icon::Settings,
    }
}

/// A quiet colour for each kind, the same on its tag and its tiles.
fn colour(kind: Kind) -> Hsla {
    let (hue, full) = match kind {
        Kind::Level => (28., 0.62),
        Kind::Prefab => (210., 0.5),
        Kind::Model => (178., 0.45),
        Kind::Terrain => (95., 0.4),
        Kind::Material => (140., 0.45),
        Kind::Shader => (265., 0.5),
        Kind::Texture => (2., 0.5),
        Kind::Sprite => (330., 0.45),
        Kind::Effect => (44., 0.65),
        Kind::Hud => (200., 0.55),
        Kind::Video => (350., 0.5),
        Kind::Sound => (250., 0.45),
        Kind::Script => (222., 0.5),
        Kind::Graph => (290., 0.4),
        Kind::Font => (50., 0.4),
        Kind::Light => (40., 0.5),
        Kind::Test => (155., 0.4),
        Kind::Document => (215., 0.12),
        Kind::Data => (215., 0.12),
    };
    hsla(hue / 360., full, 0.62, 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, kind: Kind, also: Vec<Kind>) -> Item {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        Item {
            path: path.into(),
            name: name.into(),
            kind,
            also,
            folder: folder.into(),
            editable: false,
            files: 1,
            bytes: 0,
            changed: None,
        }
    }

    #[test]
    fn tags_folders_and_words_narrow_one_list() {
        let items = [
            item("scenes/main.scene.json", Kind::Level, vec![]),
            item("assets/models/land.glb", Kind::Model, vec![Kind::Terrain]),
            item("assets/models/props/crate.glb", Kind::Model, vec![]),
            item("assets/models-old/x.glb", Kind::Data, vec![]),
        ];
        let all = BTreeSet::new();
        let folders = folders(&items, &["assets/empty".into()]);
        let names: Vec<(&str, usize)> = folders.iter().map(|f| (f.0.as_str(), f.1)).collect();
        let want = [
            ("", 4),
            ("assets", 3),
            ("assets/empty", 0),
            ("assets/models", 2),
            ("assets/models/props", 1),
            ("assets/models-old", 1),
            ("scenes", 1),
        ];
        assert_eq!(names, want);
        let pass = |tags: &BTreeSet<Kind>, folder: &str, words: &str| -> Vec<String> {
            let name = |e: Entry| match e {
                Entry::Folder(f, _) => format!("{f}/"),
                Entry::Item(i) => items[i].name.clone(),
            };
            super::pass(&items, &folders, tags, folder, words).into_iter().map(name).collect()
        };
        // All at once; a folder shows its folders and its own things.
        assert_eq!(pass(&all, "", "").len(), 4);
        assert_eq!(pass(&all, "assets/models", ""), ["assets/models/props/", "land.glb"]);
        assert_eq!(pass(&all, "assets/empty", ""), [""; 0]);
        // Tags and words look through everything below.
        let some = [Kind::Terrain, Kind::Level].into();
        assert_eq!(pass(&some, "", ""), ["main.scene.json", "land.glb"]);
        assert_eq!(pass(&[Kind::Model].into(), "assets/models", ""), ["land.glb", "crate.glb"]);
        assert_eq!(pass(&[Kind::Model].into(), "", "crate"), ["crate.glb"]);
        assert_eq!(pass(&all, "", "level"), ["main.scene.json"]);
    }

    #[test]
    fn left_and_right_fold_the_folder_tree() {
        // Left: an open folder closes, a closed or empty one goes up.
        assert_eq!(fold_key(true, true, true, false), Fold::Close);
        assert_eq!(fold_key(true, false, true, false), Fold::Up);
        assert_eq!(fold_key(true, true, false, false), Fold::Up);
        // Right: a closed folder with folders opens, else nothing.
        assert_eq!(fold_key(false, false, true, false), Fold::Open);
        assert_eq!(fold_key(false, true, true, false), Fold::Nothing);
        assert_eq!(fold_key(false, false, false, false), Fold::Nothing);
        // All content stays as it is.
        assert_eq!(fold_key(true, true, true, true), Fold::Nothing);
        assert_eq!(fold_key(false, false, true, true), Fold::Nothing);
    }

    #[test]
    fn tiles_fill_the_width() {
        for (width, tile) in [(180., 104.), (268., 72.), (460., 208.), (900., 104.), (1800., 90.)] {
            let (n, side) = columns(width, tile);
            let used = n as f32 * (side + SPACE_SM) - SPACE_SM;
            assert!(used <= width - 2. * SPACE_SM, "{width}: {n} of {side}");
            assert!(side >= tile - 1. && side < 2. * tile + SPACE_SM, "{width}: {n} of {side}");
        }
        assert!(columns(1800., 104.).0 > 12);
    }
}
