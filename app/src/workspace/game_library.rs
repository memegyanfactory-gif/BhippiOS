//! The Game pane's Library panel (engine plan §12, G3.20): ready models and
//! materials as pictures, found by words and by kind; the chosen one shows
//! its size, triangles and licence, and goes into the project with one
//! press. Packs are read in the background when the panel opens; after that
//! it works only when something is pressed or typed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bhippi_engine::world::StableId;
use bhippi_game::library::{self, Item, ItemKind, Library, Source};
use bhippi_game::library_online;
use bhippi_game::materials;
use bhippi_game::pieces::online;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{Context, Entity, Image, ImageFormat, Render, Window, div, img, prelude::*, px};

/// Tiles drawn at first, and as many more with each press.
const TILES: usize = 60;
const COLUMNS: u16 = 3;
const PICTURE: f32 = 88.;

/// How high the chosen model is shown.
const VIEW: f32 = 210.;

/// What the list is narrowed to.
const KINDS: [(Option<ItemKind>, Icon, &str); 4] = [
    (None, Icon::Grid, "Everything"),
    (Some(ItemKind::Model), Icon::Cube, "Models"),
    (Some(ItemKind::Material), Icon::Palette, "Materials"),
    (Some(ItemKind::Texture), Icon::FileImage, "Textures"),
];

/// An item on its way from the panel to the viewport.
#[derive(Clone)]
pub(super) struct LibraryDrag {
    /// Its full id.
    pub id: String,
    pub kind: ItemKind,
    /// The material that it is: that goes on an object.
    pub look: Option<String>,
    name: String,
    picture: Option<Arc<Image>>,
}
impl Render for LibraryDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let picture = match &self.picture {
            Some(p) => img(p.clone()).size(px(32.)).rounded(px(4.)).into_any_element(),
            None => {
                icon(glyph_of(self.kind)).size(px(16.)).text_color(theme.accent).into_any_element()
            }
        };
        super::game_pane::drag_card(picture, self.name.clone(), &theme)
    }
}

/// Packs as read, with a picture for each item by its full id.
struct Shelf {
    library: Library,
    pictures: Pictures,
}

type Pictures = std::collections::HashMap<String, Arc<Image>>;

fn image_of(bytes: Vec<u8>) -> Arc<Image> {
    let format = if bytes.starts_with(b"\x89PNG") {
        ImageFormat::Png
    } else if bytes.starts_with(b"RIFF") {
        ImageFormat::Webp
    } else {
        ImageFormat::Jpeg
    };
    Arc::new(Image::from_bytes(format, bytes))
}

fn read_shelf(project: Option<&Path>) -> Arc<Shelf> {
    let library = Library::open(own_library().as_deref(), project);
    let pictures = library
        .items()
        .filter_map(|(p, i)| Some((library::full_id(p, i), image_of(p.picture(i)?))))
        .collect();
    Arc::new(Shelf { library, pictures })
}

enum Note {
    /// Since when, whether it has to be made first, and what of its download
    /// is here.
    Adding(Instant, bool, Arc<Came>),
    /// To this PC only.
    Fetching(Arc<Came>),
    Added(String),
    /// A material, on this object.
    Laid(String),
    Failed(String),
}

/// How many bytes of how many of a download are here.
#[derive(Default)]
struct Came([AtomicU64; 2]);

impl Came {
    fn tell(&self, done: u64, of: u64) {
        self.0[0].store(done, Ordering::Relaxed);
        self.0[1].store(of, Ordering::Relaxed);
    }

    /// None before the first of them, and when none are to come.
    fn now(&self) -> Option<(u64, u64)> {
        let [done, of] = [&self.0[0], &self.0[1]].map(|n| n.load(Ordering::Relaxed));
        (of > 0).then_some((done.min(of), of))
    }
}

/// Where the finished model of a chosen item can be had.
#[derive(Clone, Copy, PartialEq)]
enum Finished {
    /// The website has it: bytes.
    There(u64),
    Here,
}

/// The object that is chosen in the scene, for a material to lie on.
#[derive(Clone, PartialEq)]
pub(super) struct OnObject {
    pub id: StableId,
    pub name: String,
    /// Its model's file in the project; none for a simple shape.
    pub model: Option<String>,
}

/// A material is to be laid on an object, or on one part of its model.
#[derive(Clone)]
pub(super) struct Lay {
    pub look: String,
    pub id: StableId,
    pub part: Option<String>,
}

pub struct LibraryPanel {
    folder: Option<PathBuf>,
    /// `None` while the packs are being read.
    shelf: Option<Arc<Shelf>>,
    search: Entity<TextInput>,
    kind: Option<ItemKind>,
    /// The shelf one looks at, by its path; empty for all of them.
    place: String,
    shown: usize,
    chosen: Option<String>,
    /// The chosen model to turn and look at, by its id.
    turning: Option<(String, Entity<super::model_view::ModelView>)>,
    finished: Option<Finished>,
    note: Option<Note>,
    /// Pictures that came from the website since the shelf was read.
    late: Pictures,
    /// What a material would be laid on: the object, how its model's parts
    /// are called, and the part, if not all of it.
    on: Option<OnObject>,
    parts: Vec<String>,
    part: Option<String>,
}

/// The user's own library, for every project.
pub fn own_library() -> Option<PathBuf> {
    crate::diagnostics::data_dir().map(|d| d.join("library"))
}

impl LibraryPanel {
    pub fn new(folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search the library", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&search, |this, _, event, cx| {
            if let TextInputEvent::Changed = event {
                this.shown = TILES;
                cx.notify();
            }
        })
        .detach();
        let from = folder.clone();
        cx.spawn(async move |this, cx| {
            let project = from.clone();
            let mut shelf =
                cx.background_spawn(async move { read_shelf(project.as_deref()) }).await;
            let show = |this: &gpui::WeakEntity<Self>, shelf: &Arc<Shelf>, cx: &mut _| {
                let shelf = shelf.clone();
                gpui::WeakEntity::update(this, cx, |this: &mut Self, cx| {
                    this.shelf = Some(shelf);
                    cx.notify();
                })
            };
            if show(&this, &shelf, cx).is_err() {
                return;
            }
            // What the website has got since then joins the shelves.
            if cx.background_spawn(async { online::newest() }).await {
                shelf = cx.background_spawn(async move { read_shelf(from.as_deref()) }).await;
                if show(&this, &shelf, cx).is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                if let Some(id) = this.chosen.clone().filter(|_| this.finished.is_none()) {
                    this.look_up(id, cx);
                }
            })
            .ok();
            // The pictures of what is only there, a few at a time.
            let away: Vec<String> = library_online::without_picture(&shelf.library)
                .into_iter()
                .map(|(p, i)| library::full_id(p, i))
                .collect();
            for some in away.chunks(12) {
                let (some, shelf) = (some.to_vec(), shelf.clone());
                let came = cx
                    .background_spawn(async move {
                        let one = |id: &String| {
                            let (p, i) = shelf.library.find(id).ok()?;
                            Some((id.clone(), image_of(p.thumbnail(i)?)))
                        };
                        some.iter().filter_map(one).collect::<Vec<_>>()
                    })
                    .await;
                // The website does not answer: next time.
                if came.is_empty() {
                    break;
                }
                let on = this.update(cx, |this, cx| {
                    this.late.extend(came);
                    cx.notify();
                });
                if on.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            folder,
            shelf: None,
            search,
            kind: None,
            place: String::new(),
            shown: TILES,
            chosen: None,
            turning: None,
            finished: None,
            note: None,
            late: Pictures::new(),
            on: None,
            parts: Vec::new(),
            part: None,
        }
    }

    fn picture(&self, shelf: &Shelf, id: &str) -> Option<Arc<Image>> {
        shelf.pictures.get(id).or_else(|| self.late.get(id)).cloned()
    }

    pub fn chosen(&self) -> Option<String> {
        self.chosen.clone()
    }

    /// Shows an item's details.
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        self.chosen = Some(id.into());
        self.note = None;
        self.finished = None;
        self.turning = None;
        self.look_up(id.into(), cx);
        cx.notify();
    }

    /// Whether the website has the finished model; then the small one is
    /// fetched to turn it. Nothing waits for that.
    fn look_up(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(shelf) = &self.shelf else { return };
        let Ok((pack, item)) = shelf.library.find(&id) else { return };
        if !comes(pack, item) {
            return;
        }
        let name = item.id.clone();
        cx.spawn(async move |this, cx| {
            let of = name.clone();
            let state = cx.background_spawn(async move { finished(&of) }).await;
            let still = this.update(cx, |this, cx| {
                let still = this.chosen.as_deref() == Some(id.as_str());
                if still {
                    this.finished = state;
                    cx.notify();
                }
                still
            });
            if state.is_none() || !still.unwrap_or(false) {
                return;
            }
            let small = cx.background_spawn(async move { online::quick(&name) }).await;
            let Ok(file) = small else { return };
            let _ = this.update(cx, |this, cx| {
                if this.chosen.as_deref() == Some(id.as_str()) {
                    let view = cx.new(|cx| super::model_view::ModelView::small(file, cx));
                    this.turning = Some((id, view));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Gets the finished model onto this PC, for every project.
    fn fetch(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(shelf) = self.shelf.clone().filter(|_| !self.busy()) else { return };
        let Ok((_, item)) = shelf.library.find(&id) else { return };
        let (name, came) = (item.id.clone(), Arc::new(Came::default()));
        self.note = Some(Note::Fetching(came.clone()));
        self.count(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { online::fetch(&name, &|n, of| came.tell(n, of)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let still = this.chosen.as_deref() == Some(id.as_str());
                this.note = match done {
                    Ok(_) => {
                        if still {
                            this.finished = Some(Finished::Here);
                        }
                        None
                    }
                    Err(e) => Some(Note::Failed(e)),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Another object is chosen in the scene, or none.
    pub(super) fn aim(&mut self, on: Option<OnObject>, cx: &mut Context<Self>) {
        if self.on == on {
            return;
        }
        (self.on, self.part) = (on, None);
        self.parts.clear();
        self.forget_laid();
        cx.notify();
        let model = self.on.as_ref().and_then(|on| on.model.clone());
        let Some(file) = self.folder.as_ref().zip(model).map(|(root, m)| root.join(m)) else {
            return;
        };
        let of = self.on.clone();
        cx.spawn(async move |this, cx| {
            let parts = cx.background_spawn(async move { materials::parts_of(&file) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.on == of {
                    this.parts = parts;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Another object is chosen, or a step was undone: what was said of the
    /// material laid last may not be so any more.
    pub(super) fn forget_laid(&mut self) {
        if matches!(self.note, Some(Note::Laid(_))) {
            self.note = None;
        }
    }

    /// Lays the chosen material on the object, or on the part of it.
    fn lay(&mut self, look: String, cx: &mut Context<Self>) {
        let Some(on) = &self.on else { return };
        let what = self.part.clone().map_or(on.name.clone(), |p| format!("{}, {p}", on.name));
        cx.emit(Lay { look, id: on.id, part: self.part.clone() });
        self.note = Some(Note::Laid(what));
        cx.notify();
    }

    fn busy(&self) -> bool {
        matches!(self.note, Some(Note::Adding(..) | Note::Fetching(_)))
    }

    /// Opens a shelf.
    pub fn go_to(&mut self, place: &str, cx: &mut Context<Self>) {
        self.place = place.into();
        self.shown = TILES;
        cx.notify();
    }

    /// Says that an item is on its way. The seconds count on while one is
    /// made; nothing runs otherwise.
    fn adding(&mut self, id: &str, library: &Library, cx: &mut Context<Self>) -> Arc<Came> {
        let made = library.find(id).is_ok_and(|(p, i)| p.is_made(i));
        if self.chosen.as_deref() != Some(id) {
            self.choose(id, cx);
        }
        let came = Arc::new(Came::default());
        self.note = Some(Note::Adding(Instant::now(), made, came.clone()));
        cx.notify();
        if made {
            self.count(cx);
        }
        came
    }

    /// Shows how far it is, twice a second, as long as something is on its way.
    fn count(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let goes_on = this.update(cx, |this, cx| {
                    let on = this.busy();
                    if on {
                        cx.notify();
                    }
                    on
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Copies the chosen item into the project, off the UI thread: a model
    /// kept as its recipe is made first.
    fn add(&mut self, id: String, cx: &mut Context<Self>) {
        let (Some(root), Some(shelf)) = (self.folder.clone(), self.shelf.clone()) else { return };
        if self.busy() {
            return;
        }
        let came = self.adding(&id, &shelf.library, cx);
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    add_free(&root, &shelf.library, &id, &|n, of| came.tell(n, of))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // A download on the way stays on this PC.
                if done.is_ok() && matches!(this.finished, Some(Finished::There(_))) {
                    this.look_again(cx);
                }
                this.note = Some(match done {
                    Ok(file) => Note::Added(file),
                    Err(e) => Note::Failed(format!("{} {}", e.message, e.fix)),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks once more whether the chosen one is on this PC.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(shelf)) = (self.chosen.clone(), self.shelf.clone()) else { return };
        let Ok((_, item)) = shelf.library.find(&id) else { return };
        let name = item.id.clone();
        cx.spawn(async move |this, cx| {
            let state = cx.background_spawn(async move { finished(&name) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.chosen.as_deref() == Some(id.as_str()) {
                    this.finished = state;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Brings a dropped item into the project and says so (`Imported`), also
    /// when the panel closes meanwhile.
    pub(super) fn import(&mut self, id: String, cx: &mut Context<Self>) {
        let (Some(root), Some(shelf)) = (self.folder.clone(), self.shelf.clone()) else { return };
        self.adding(&id, &shelf.library, cx);
        let panel = cx.entity();
        cx.spawn(async move |_, cx| {
            let to = root.clone();
            let files = cx
                .background_spawn(async move { library::add_to_place(&to, &shelf.library, &id) })
                .await
                .map_err(|e| format!("{} {}", e.message, e.fix));
            let _ = panel.update(cx, |this, cx| {
                this.note = Some(match &files {
                    Ok((file, _)) => Note::Added(file.clone()),
                    Err(e) => Note::Failed(e.clone()),
                });
                cx.emit(Imported { root, files });
                cx.notify();
            });
        })
        .detach();
    }

    fn search_box(&self, theme: &Theme) -> impl IntoElement {
        div()
            .h(px(30.))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .child(icon(Icon::Search).size(px(13.)).text_color(theme.text_muted))
            .child(div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(self.search.clone()))
    }

    fn kinds(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(1.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border);
        for (kind, glyph, label) in KINDS {
            row = row.child(
                super::game_pane::button(label, glyph, self.kind == kind, theme)
                    .size(px(26.))
                    .tooltip(bhippi_ui::kit::tooltip(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kind = kind;
                        this.shown = TILES;
                        cx.notify();
                    })),
            );
        }
        row
    }

    fn message(glyph: Icon, text: &str, theme: &Theme) -> gpui::AnyElement {
        div()
            .flex_1()
            .min_h(px(120.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(SPACE_XS))
            .child(icon(glyph).size(px(18.)).text_color(theme.text_muted))
            .child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child(text.to_string()),
            )
            .into_any_element()
    }

    /// Where one is, each part a way back; nothing at the start.
    fn path(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.place.is_empty() {
            return None;
        }
        let hover = theme.bg_hover;
        let mut row = div().flex_none().flex().items_center().gap(px(2.)).min_w_0().child(
            super::game_pane::button("library-back", Icon::ArrowLeft, false, theme)
                .size(px(26.))
                .tooltip(bhippi_ui::kit::tooltip("Back"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let up = this.place.rsplit_once('/').map_or("", |(up, _)| up).to_string();
                    this.go_to(&up, cx);
                })),
        );
        let ends = self.place.match_indices('/').map(|(i, _)| i).chain([self.place.len()]);
        let steps: Vec<String> =
            [String::new()].into_iter().chain(ends.map(|e| self.place[..e].to_string())).collect();
        let last = steps.len() - 1;
        for (n, path) in steps.into_iter().enumerate() {
            let name = if path.is_empty() { "Library".into() } else { shelf_name(&path) };
            if n > 0 {
                row =
                    row.child(icon(Icon::ChevronRight).size(px(12.)).text_color(theme.text_muted));
            }
            row = row.child(
                div()
                    .id(("library-step", n))
                    .px(px(SPACE_XS))
                    .py(px(2.))
                    .rounded(px(RADIUS_SM))
                    .truncate()
                    .text_size(px(TEXT_META))
                    .text_color(if n == last { theme.text } else { theme.text_muted })
                    .when(n < last, |d| {
                        d.cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |this, _, _, cx| this.go_to(&path, cx)))
                    })
                    .child(name),
            );
        }
        Some(row)
    }

    /// A shelf as a tile: the picture of its first item, name and number.
    fn shelf_tile(
        &self,
        shelf: &Shelf,
        path: &str,
        count: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let first = shelf.library.items().filter(|(_, i)| within(&i.category, path));
        let picture = (first.filter(|(_, i)| self.kind.is_none_or(|k| i.kind == k)))
            .find_map(|(p, i)| self.picture(shelf, &library::full_id(p, i)));
        let picture = match picture {
            Some(p) => img(p).size_full().rounded(px(4.)).into_any_element(),
            None => {
                icon(Icon::Folder).size(px(24.)).text_color(theme.text_muted).into_any_element()
            }
        };
        let (hover, to) = (theme.bg_hover, path.to_string());
        div()
            .id(gpui::SharedString::from(format!("shelf-{path}")))
            .min_w_0()
            .p(px(3.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(
                div()
                    .size(px(PICTURE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .bg(theme.bg)
                    .child(picture),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .px(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(TEXT_META))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.text)
                            .child(shelf_name(path)),
                    )
                    .child(div().flex_none().text_color(theme.text_muted).child(count.to_string())),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(&to, cx)))
    }

    fn tiles(&self, shelf: &Shelf, theme: &Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        let query = self.search.read(cx).text().to_string();
        let mut found = shelf.library.search(&query, self.kind, None);
        found.retain(|(_, i)| self.place.is_empty() || within(&i.category, &self.place));
        // Without words: the shelves below first, then what stands right here.
        let below = if query.trim().is_empty() {
            let kind = self.kind;
            shelves_in(&shelf.library, &self.place, |i| kind.is_none_or(|k| i.kind == k))
        } else {
            Vec::new()
        };
        found.retain(|(_, i)| !below.iter().any(|(b, _)| within(&i.category, b)));
        let shelves: Vec<_> = (below.iter())
            .map(|(path, n)| self.shelf_tile(shelf, path, *n, theme, cx).into_any_element())
            .collect();
        if found.is_empty() && shelves.is_empty() {
            return if query.trim().is_empty() {
                Self::message(
                    Icon::Archive,
                    "None yet. Ask an agent to keep one in the library, and it shows here.",
                    theme,
                )
            } else {
                Self::message(Icon::Search, "Nothing fits. Try another word.", theme)
            };
        }
        let more = found.len().saturating_sub(self.shown);
        let hover = theme.bg_hover;
        let grid = div().grid().grid_cols(COLUMNS).gap(px(SPACE_XS)).children(shelves).children(
            found.iter().take(self.shown).map(|(p, i)| {
                let id = library::full_id(p, i);
                let look = materials::of(p, i).map(str::to_string);
                let on = self.chosen.as_deref() == Some(id.as_str());
                let picture = match self.picture(shelf, &id) {
                    Some(p) => img(p).size_full().rounded(px(4.)).into_any_element(),
                    None => icon(glyph_of(i.kind))
                        .size(px(24.))
                        .text_color(theme.text_muted)
                        .into_any_element(),
                };
                div()
                    .id(gpui::SharedString::from(format!("library-{id}")))
                    .min_w_0()
                    .p(px(3.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(if on { theme.accent } else { gpui::transparent_black().into() })
                    .when(on, |d| d.bg(theme.bg_active))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(
                        div()
                            .size(px(PICTURE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .bg(theme.bg)
                            .child(picture),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text)
                            .truncate()
                            .child(i.name.clone()),
                    )
                    .when(
                        look.is_some()
                            || matches!(
                                i.kind,
                                ItemKind::Model | ItemKind::Sprite | ItemKind::Texture
                            ),
                        |d| {
                            let drag = LibraryDrag {
                                id: id.clone(),
                                kind: i.kind,
                                look,
                                name: i.name.clone(),
                                picture: self.picture(shelf, &id),
                            };
                            d.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(&id, cx)))
            }),
        );
        div()
            .id("library-tiles")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(grid)
            .when(more > 0, |d| {
                d.child(
                    div()
                        .id("library-more")
                        .mt(px(SPACE_XS))
                        .py(px(SPACE_XS))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(SPACE_XS))
                        .rounded(px(RADIUS_SM))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(icon(Icon::ChevronDown).size(px(13.)).text_color(theme.text_muted))
                        .child(format!("Show more ({more} left)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shown += TILES;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    /// The chosen item: facts, and the button that puts it in the project.
    fn details(&self, shelf: &Shelf, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let id = self.chosen.clone()?;
        let (pack, item) = shelf.library.find(&id).ok()?;
        let fact = |label, value: String| super::game_pane::fact(label, value, theme);
        let from = match pack.source {
            Source::BuiltIn if item.online.is_some() => "Our website",
            Source::BuiltIn => "Built in",
            Source::Yours => "Yours",
            Source::Project => "This project",
        };
        let look = materials::of(pack, item).map(str::to_string);
        let can_add = self.folder.is_some() && !self.busy();
        let load = self.finished.map(|f| self.load_button(f, &id, theme, cx));
        // Its picture at once, then the model itself.
        let turning = self.turning.as_ref().filter(|(of, _)| *of == id).map(|(_, v)| v.clone());
        let large = (look.is_some() || comes(pack, item)).then(|| {
            div()
                .flex_none()
                .h(px(VIEW))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg)
                .map(|d| match (turning, self.picture(shelf, &id)) {
                    (Some(view), _) => d.child(div().size_full().child(view)),
                    (None, Some(p)) => {
                        d.child(img(p).h_full().object_fit(gpui::ObjectFit::Contain))
                    }
                    (None, None) => {
                        d.child(icon(Icon::Cube).size(px(24.)).text_color(theme.text_muted))
                    }
                })
        });
        let on_object = look.as_ref().map(|_| self.on_object(theme, cx));
        let add = match look {
            Some(look) => self.lay_button(look, theme, cx),
            None => super::game_pane::button("library-add", Icon::Plus, can_add, theme)
                .when(!can_add, |b| b.opacity(0.5).cursor_default())
                .tooltip(bhippi_ui::kit::tooltip(if self.folder.is_some() {
                    "Add to this project"
                } else {
                    "Open a project to add it"
                }))
                .when(can_add, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| this.add(id.clone(), cx)))
                }),
        };
        let bar = match &self.note {
            Some(Note::Adding(_, _, came) | Note::Fetching(came)) => came.now(),
            _ => None,
        };
        let bar = bar.filter(|(n, of)| n < of).map(|(n, of)| {
            div().h(px(3.)).rounded_full().bg(theme.bg_active).child(
                div()
                    .h_full()
                    .rounded_full()
                    .bg(theme.accent)
                    .w(gpui::relative(n as f32 / of as f32)),
            )
        });
        let note = self.note.as_ref().map(|n| {
            let (glyph, color, text) = match n {
                Note::Adding(since, true, came) => {
                    let text = came.now().filter(|(n, of)| n < of).map_or_else(
                        || {
                            let seconds = since.elapsed().as_secs();
                            format!("Making it: {seconds} s. You can go on working.")
                        },
                        came_text,
                    );
                    (Icon::Loader, theme.text_muted, text)
                }
                Note::Fetching(came) => {
                    let text = came.now().map_or("Asking the website…".into(), came_text);
                    (Icon::Loader, theme.text_muted, text)
                }
                Note::Adding(..) => (Icon::Loader, theme.text_muted, "Adding…".to_string()),
                Note::Added(f) => (Icon::CircleCheck, theme.accent_green, format!("Added {f}")),
                Note::Laid(on) => (Icon::CircleCheck, theme.accent_green, format!("On {on}")),
                Note::Failed(e) => (Icon::AlertTriangle, theme.danger, e.clone()),
            };
            div()
                .flex()
                .items_start()
                .gap(px(SPACE_XS))
                .child(div().pt(px(1.)).child(icon(glyph).size(px(13.)).text_color(color)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text)
                        .child(text),
                )
        });
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .p(px(SPACE_SM))
                .border_t_1()
                .border_color(theme.border)
                .children(large)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .child(icon(glyph_of(item.kind)).size(px(14.)).text_color(theme.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(TEXT_UI))
                                .text_color(theme.text)
                                .child(item.name.clone()),
                        )
                        .children(load)
                        .child(add),
                )
                .children(on_object)
                .when_some(item.size_m, |d, [x, y, z]| {
                    d.child(fact("Width × height × depth", format!("{x:.2} × {y:.2} × {z:.2} m")))
                })
                .when_some(item.triangles, |d, n| d.child(fact("Triangles", n.to_string())))
                .when_some(self.finished, |d, f| {
                    let (label, value) = match f {
                        Finished::There(bytes) => ("Download", size_text(bytes)),
                        Finished::Here => ("Finished model", "On this PC".into()),
                    };
                    d.child(fact(label, value))
                })
                .child(fact("From", from.into()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .text_size(px(TEXT_META))
                        .child(div().text_color(theme.text_muted).child("Licence"))
                        .child(div().text_color(theme.text).child(pack.licence(item).to_string())),
                )
                .children(bar)
                .children(note),
        )
    }

    /// Lays the chosen material on the object that is chosen in the scene.
    fn lay_button(
        &self,
        look: String,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let can = self.on.is_some();
        super::game_pane::button("library-lay", Icon::Bucket, can, theme)
            .when(!can, |b| b.opacity(0.5).cursor_default())
            .tooltip(bhippi_ui::kit::tooltip(if can {
                "Lay it on the chosen object"
            } else {
                "Choose an object in the scene first, or drag the material onto one"
            }))
            .when(can, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| this.lay(look.clone(), cx)))
            })
    }

    /// The object a material would be laid on, and which part of it.
    fn on_object(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let name = self.on.as_ref().map_or("Choose one in the scene".into(), |on| on.name.clone());
        let hover = theme.bg_hover;
        let pill = |n: usize, part: Option<&String>| {
            let (on, part) = (self.part.as_ref() == part, part.cloned());
            div()
                .id(("library-part", n))
                .px(px(6.))
                .py(px(1.))
                .rounded_full()
                .border_1()
                .border_color(if on { theme.accent } else { theme.border })
                .when(on, |d| d.bg(theme.bg_active))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .text_color(if on { theme.text } else { theme.text_muted })
                .child(part.as_deref().map_or("All of it".into(), part_name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.part = part.clone();
                    cx.notify();
                }))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .child(super::game_pane::fact("Object", name, theme))
            .when(self.parts.len() > 1, |d| {
                d.child(
                    div()
                        .id("library-parts")
                        .max_h(px(96.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .gap(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .child(pill(0, None))
                        .children(self.parts.iter().enumerate().map(|(n, p)| pill(n + 1, Some(p)))),
                )
            })
    }

    /// Download, or the sign that it is on this PC.
    fn load_button(
        &self,
        f: Finished,
        id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match f {
            Finished::Here => div()
                .id("library-here")
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(bhippi_ui::kit::tooltip("On this PC"))
                .child(icon(Icon::CircleCheck).size(px(14.)).text_color(theme.accent_green))
                .into_any_element(),
            Finished::There(bytes) => {
                let (can, id) = (!self.busy(), id.to_string());
                super::game_pane::button("library-load", Icon::Download, false, theme)
                    .when(!can, |b| b.opacity(0.5).cursor_default())
                    .tooltip(bhippi_ui::kit::tooltip(format!("Download ({})", size_text(bytes))))
                    .when(can, |b| {
                        b.on_click(cx.listener(move |this, _, _, cx| this.fetch(id.clone(), cx)))
                    })
                    .into_any_element()
            }
        }
    }
}

/// Whether the website can have the finished model of an item.
fn comes(pack: &library::Loaded, item: &library::Item) -> bool {
    pack.is_made(item)
        || (pack.source == Source::BuiltIn && pack.id == "website" && item.online.is_some())
}

fn finished(name: &str) -> Option<Finished> {
    let bytes = online::size_now(name)?;
    Some(online::here(name).map_or(Finished::There(bytes), |_| Finished::Here))
}

fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb < 10. { format!("{mb:.1} MB") } else { format!("{mb:.0} MB") }
}

fn came_text((n, of): (u64, u64)) -> String {
    format!("Downloading: {} of {}", size_text(n), size_text(of))
}

/// "glass_clear" as "Glass clear".
fn part_name(name: &str) -> String {
    let words = name.replace(['_', '-'], " ");
    let mut letters = words.chars();
    letters.next().map_or(words.clone(), |c| c.to_uppercase().chain(letters).collect())
}

/// Whether a shelf's path is this one or below it.
fn within(category: &str, path: &str) -> bool {
    category.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The shelves right below one of them. "plants" is the shelf of that name,
/// not also "nature/plants", as it is for a search.
fn shelves_in(
    library: &Library,
    place: &str,
    fits: impl Fn(&Item) -> bool,
) -> Vec<(String, usize)> {
    library.shelves_below(place, |i| (place.is_empty() || within(&i.category, place)) && fits(i))
}

/// The last part of a shelf's path as people read it.
fn shelf_name(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or(path);
    match last {
        "offroad" => return "Off-road".into(),
        "army" => return "Army".into(),
        "space" => return "Space".into(),
        "flying" => return "Flying cars".into(),
        "machines" => return "Work machines".into(),
        _ => {}
    }
    let words = last.replace(['-', '_'], " ");
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn glyph_of(kind: ItemKind) -> Icon {
    match kind {
        ItemKind::Model => Icon::Cube,
        ItemKind::Material => Icon::Palette,
        ItemKind::Texture | ItemKind::Sprite => Icon::FileImage,
        ItemKind::Tiles => Icon::Grid,
        ItemKind::Sound => Icon::Mic,
        ItemKind::Font => Icon::Type,
        ItemKind::Graph => Icon::Branch,
    }
}

/// Adds an item under its own name, or with a number when that is taken.
pub(super) fn add_free(
    root: &Path,
    library: &Library,
    id: &str,
    told: &dyn Fn(u64, u64),
) -> Result<String, bhippi_engine::world::EngineError> {
    let (pack, item) = library.find(id)?;
    let mut name = item.id.clone();
    for n in 2..100 {
        match library::add_told(root, pack, item, &name, told) {
            Err(e) if e.code == "file_exists" => name = format!("{}-{n}", item.id),
            Err(e) => return Err(e),
            Ok(files) => return Ok(files.into_iter().next().unwrap_or_default()),
        }
    }
    library::add_told(root, pack, item, &name, told)
        .map(|f| f.into_iter().next().unwrap_or_default())
}

/// A dropped item's files are in the project at `root`, or why not.
pub(super) struct Imported {
    pub root: PathBuf,
    pub files: Result<library::ToPlace, String>,
}

impl gpui::EventEmitter<Imported> for LibraryPanel {}
impl gpui::EventEmitter<Lay> for LibraryPanel {}

impl Render for LibraryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let body = div().flex_1().min_h_0().flex().flex_col();
        let Some(shelf) = self.shelf.clone() else {
            return body.child(Self::message(Icon::Loader, "Reading the library…", &theme));
        };
        let refused = shelf.library.refused.iter().map(|e| {
            div()
                .flex()
                .items_start()
                .gap(px(SPACE_XS))
                .child(
                    div()
                        .pt(px(1.))
                        .child(icon(Icon::AlertTriangle).size(px(13.)).text_color(theme.danger)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(format!(
                            "Pack {} is not used. {}",
                            e.location.split('/').next().unwrap_or_default(),
                            e.message
                        )),
                )
        });
        body.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(SPACE_SM))
                .p(px(SPACE_SM))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .child(div().flex_1().min_w_0().child(self.search_box(&theme)))
                        .child(self.kinds(&theme, cx)),
                )
                .children(refused)
                .children(self.path(&theme, cx))
                .child(self.tiles(&shelf, &theme, cx)),
        )
        .children(self.details(&shelf, &theme, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every item is reached through the shelves, and counted once.
    #[test]
    fn the_shelves_lead_to_everything() {
        let library = Library::open(None, None);
        fn count(library: &Library, place: &str) -> usize {
            let below = shelves_in(library, place, |_| true);
            let here = (library.items())
                .filter(|(_, i)| within(&i.category, place) || place.is_empty())
                .filter(|(_, i)| !below.iter().any(|(b, _)| within(&i.category, b)))
                .count();
            for (path, n) in &below {
                assert_eq!(count(library, path), *n, "{path}");
            }
            here + below.iter().map(|b| b.1).sum::<usize>()
        }
        assert_eq!(count(&library, ""), library.items().count());
        assert!(library.shelves_below("vehicles", |_| true).len() >= 14);
        assert_eq!(shelf_name("vehicles/offroad"), "Off-road");
        assert_eq!(shelf_name("furniture/coffee-tables"), "Coffee tables");
        assert!(within("a/bc", "a") && !within("a/bc", "a/b"));
    }

    /// Pressing Add twice keeps both.
    #[test]
    fn an_item_added_twice_gets_a_number() {
        let root = std::env::temp_dir().join(format!("bhippi-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let library = Library::open(None, Some(&root));
        let add = || add_free(&root, &library, "starter/raw-wood", &|_, _| {}).unwrap();
        assert_eq!(add(), "assets/models/raw-wood.paint.txt");
        assert_eq!(add(), "assets/models/raw-wood-2.paint.txt");
        let _ = std::fs::remove_dir_all(&root);
    }
}
