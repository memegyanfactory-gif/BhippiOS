//! Settings › Providers › Open Models › Get models: open models on Hugging
//! Face with a search and picks on the left, and the chosen one on the right:
//! which of its versions fit this PC, downloading one, using it in a chat.
//!
//! Nothing is asked of Hugging Face before the page is opened.

use std::rc::Rc;
use std::time::Duration;

use bhippi_core::SharedStore;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Ellipsis as _, Segment};
use bhippi_ui::limits::{LocalPhase, bar, download_text, tokens_short};
use bhippi_ui::logos::model_logo;
use bhippi_ui::markdown::{self, Block, MarkdownStyle, PageLayout, PageState};
use bhippi_ui::scrollbar::{Axis, for_handle};
use bhippi_ui::theme::{
    CONTROL_H, FONT_UI, ICON_SM, ICON_XS, RADIUS, RADIUS_SM, SPACE_2XS, SPACE_LG, SPACE_MD,
    SPACE_SM, SPACE_XL, SPACE_XS, TEXT_CAPS, TEXT_HEADING, TEXT_META, TEXT_TITLE, TEXT_UI, Theme,
    mono_font,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FontWeight, Rgba, ScrollHandle, SharedString,
    Stateful, Subscription, Window, div, font, prelude::*, px, relative,
};

use super::settings::{button, danger_button, icon_button, input_box, note};
use super::{Shell, glass};
use crate::local_models::hub::{self, Detail, Fit, Found, Memory, PICKS, Sort, Version};
use crate::local_models::{self, LocalModel, server};
use crate::prefs;

/// The list's width; in a narrow window its share of the page.
const LIST_W: f32 = 330.;
const LIST_SHARE: f32 = 0.4;
/// A version's name keeps this much, or its buttons go to a second line.
const VERSION_W: f32 = 200.;
const LOGO: f32 = 32.;
/// Typing goes on: the search waits this long.
const PAUSE: Duration = Duration::from_millis(350);

enum Load<T> {
    Waiting,
    Here(T),
    Failed(String),
}

impl<T> From<Result<T, String>> for Load<T> {
    fn from(result: Result<T, String>) -> Self {
        match result {
            Ok(value) => Self::Here(value),
            Err(why) => Self::Failed(why),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Versions,
    About,
}

struct Open {
    id: String,
    detail: Load<Detail>,
    about: Load<Rc<Vec<Block>>>,
    page: PageState,
    scroll: ScrollHandle,
    tab: Tab,
}

pub enum ShopEvent {
    Close,
    /// Get this model; it is in the list already.
    Download(&'static LocalModel),
    /// Take it for the chat in front.
    Use(&'static LocalModel),
    /// Open models run through OpenCode, which is not on this PC.
    GetOpenCode,
}

pub struct ModelShop {
    store: SharedStore,
    input: Entity<TextInput>,
    sort: Sort,
    list: Load<Vec<Found>>,
    /// The number of the last search: older answers are not shown.
    asked: u64,
    open: Option<Open>,
    /// The model whose deletion is being asked about, by id.
    removing: Option<&'static str>,
    memory: Option<Memory>,
    scroll: ScrollHandle,
    no_opencode: bool,
    /// Made-up answers for screenshots.
    demo: bool,
    _typed: Subscription,
}

impl EventEmitter<ShopEvent> for ModelShop {}

impl ModelShop {
    pub fn new(store: SharedStore, no_opencode: bool, demo: bool, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search Hugging Face", cx);
            input.set_max_lines(1, cx);
            input
        });
        let typed = cx.subscribe(&input, |this: &mut Self, _, event, cx| match event {
            TextInputEvent::Submit(_) => this.search(Duration::ZERO, cx),
            TextInputEvent::Changed => this.search(PAUSE, cx),
            TextInputEvent::PasteImage { .. } => {}
        });
        let mut this = Self {
            store,
            input,
            sort: Sort::default(),
            list: Load::Waiting,
            asked: 0,
            open: None,
            removing: None,
            memory: None,
            scroll: ScrollHandle::new(),
            no_opencode,
            demo,
            _typed: typed,
        };
        // Asking for the graphics card starts a small program.
        let memory = cx.background_executor().spawn(async { Memory::here() });
        cx.spawn(async move |this, cx| {
            let memory = memory.await;
            let _ = this.update(cx, |this, cx| {
                this.memory = Some(memory);
                // Unless the user opened one already.
                if this.open.is_none() {
                    this.show(hub::best_pick(memory).to_string(), cx);
                }
                cx.notify();
            });
        })
        .detach();
        this.search(Duration::ZERO, cx);
        this
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    fn search(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.asked += 1;
        let (asked, sort) = (self.asked, self.sort);
        let what = self.input.read(cx).text().trim().to_string();
        self.scroll.set_offset(gpui::Point::default());
        if self.demo {
            self.list = Load::Here(demo::list(&what));
            cx.notify();
            return;
        }
        // The old answer stays while more is typed.
        if !matches!(self.list, Load::Here(_)) || after.is_zero() {
            self.list = Load::Waiting;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            if !this.update(cx, |this, _| this.asked == asked).unwrap_or(false) {
                return;
            }
            let found =
                cx.background_executor().spawn(async move { hub::search(&what, sort) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.list = found.into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(open) = &self.open
            && open.id == id
            && !matches!(open.detail, Load::Failed(_))
        {
            return;
        }
        self.removing = None;
        self.open = Some(Open {
            id: id.clone(),
            detail: Load::Waiting,
            about: Load::Waiting,
            page: PageState::new(),
            scroll: ScrollHandle::new(),
            tab: Tab::Versions,
        });
        cx.notify();
        if self.demo {
            if let Some(open) = &mut self.open {
                open.detail = Load::Here(demo::detail(&id));
                open.about = Load::Here(Rc::new(markdown::parse(demo::ABOUT)));
            }
            return;
        }
        // Both at once: the versions do not wait for the page.
        let asked = id.clone();
        let detail = cx.background_executor().spawn(async move { hub::detail(&asked) });
        cx.spawn(async move |this, cx| {
            let detail = detail.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = this.open.as_mut().filter(|open| open.id == id) {
                    open.detail = detail.into();
                    cx.notify();
                }
            });
        })
        .detach();
        self.get_about(cx);
    }

    /// Gets the open model's own page.
    fn get_about(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        open.about = Load::Waiting;
        let id = open.id.clone();
        cx.notify();
        let asked = id.clone();
        let about = cx.background_executor().spawn(async move { hub::readme(&asked) });
        cx.spawn(async move |this, cx| {
            let about = about.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = this.open.as_mut().filter(|open| open.id == id) {
                    open.about = about.map(|text| Rc::new(markdown::parse(&text))).into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn download(&mut self, version: usize, cx: &mut Context<Self>) {
        let Some(Open { detail: Load::Here(detail), .. }) = &self.open else { return };
        let Some((model, save)) = local_models::add(detail, version) else { return };
        if let Some(json) = save {
            self.save(&json);
        }
        if !self.demo {
            cx.emit(ShopEvent::Download(model));
        }
        cx.notify();
    }

    fn remove(&mut self, model: &'static LocalModel, cx: &mut Context<Self>) {
        self.removing = None;
        if let Some(json) = local_models::remove(model) {
            self.save(&json);
        }
        cx.notify();
    }

    fn save(&self, json: &str) {
        if let Err(why) = prefs::set(&self.store, local_models::SETTING, json) {
            crate::diagnostics::log(&format!("saving the open models: {why}"));
        }
    }

    // ------------------------------------------------------------ the list

    fn render_list(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = glass::theme();
        let searching = !self.input.read(cx).text().trim().is_empty();
        let mut rows: Vec<AnyElement> = Vec::new();
        if !searching {
            rows.push(caption("Good to start with", &theme));
            // The best one for this PC stands first.
            let best = self.memory.map(hub::best_pick);
            let mut picks: Vec<_> = PICKS.iter().collect();
            picks.sort_by_key(|(id, _)| Some(*id) != best);
            for (id, why) in picks {
                rows.push(self.row(id, (*why).to_string(), None, cx));
            }
        }
        let title = match (searching, self.sort) {
            (true, _) => "Found",
            (false, Sort::Trending) => "Popular now",
            (false, Sort::Downloads) => "Most downloaded",
            (false, Sort::Newest) => "Newest",
        };
        rows.push(caption(title, &theme));
        match &self.list {
            Load::Waiting => {
                rows.push(state_line(Icon::Loader, "Looking on Hugging Face…", &theme))
            }
            Load::Failed(why) => {
                rows.push(state_line(Icon::AlertCircle, why.clone(), &theme));
                rows.push(
                    div()
                        .px(px(SPACE_MD))
                        .child(icon_button("shop-again", Icon::Refresh, "Try again").on_click(
                            cx.listener(|this, _, _, cx| this.search(Duration::ZERO, cx)),
                        ))
                        .into_any_element(),
                );
            }
            Load::Here(found) if found.is_empty() => {
                rows.push(state_line(Icon::Search, "No chat model with that name.", &theme));
            }
            Load::Here(found) => {
                for f in found {
                    if searching || PICKS.iter().all(|(id, _)| *id != f.id) {
                        rows.push(self.row(&f.id, numbers(f), Some(f), cx));
                    }
                }
            }
        }
        let bar = for_handle("shop-list-bar", Axis::Vertical, &self.scroll, &theme, window, cx);
        let sorts = [Sort::Trending, Sort::Downloads, Sort::Newest];
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(relative(LIST_SHARE))
            .max_w(px(LIST_W))
            .h_full()
            .min_h_0()
            .gap(px(SPACE_MD))
            .child(
                input_box(self.input.clone(), LIST_W)
                    .w_full()
                    .h(px(CONTROL_H))
                    .gap(px(SPACE_SM))
                    // The glass stands before the text.
                    .flex_row_reverse()
                    .child(icon(Icon::Search).size(px(ICON_SM)).text_color(theme.text_faint)),
            )
            .child(kit::segmented(
                "shop-sort",
                // Short words: the list can be narrow.
                [("Trending", "Popular now"), ("Top", "Most downloaded"), ("New", "Newest first")]
                    .map(|(label, hint)| Segment {
                        hint: Some(hint.into()),
                        ..Segment::label(label)
                    }),
                sorts.iter().position(|s| *s == self.sort).unwrap_or(0),
                &theme,
                cx.listener(move |this, ix: &usize, _, cx| {
                    this.sort = sorts[*ix];
                    this.search(Duration::ZERO, cx);
                }),
            ))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("shop-list")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w_full()
                                    .gap(px(SPACE_2XS))
                                    .pr(px(SPACE_LG))
                                    .pb(px(SPACE_XL))
                                    .children(rows),
                            ),
                    )
                    .children(bar),
            )
    }

    fn row(
        &self,
        id: &str,
        line: String,
        found: Option<&Found>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = glass::theme();
        let chosen = self.open.as_ref().is_some_and(|open| open.id == id);
        let here = local_models::models()
            .into_iter()
            .any(|m| m.hub_id() == id && has_files(&server::facts(m).phase));
        let best = self.memory.map(hub::best_pick) == Some(id);
        let hover = theme.bg_hover;
        let mark = |glyph, tip: &'static str, color| {
            div()
                .id(SharedString::from(format!("shop-mark-{tip}-{id}")))
                .flex_none()
                .tooltip(kit::tooltip(tip))
                .child(icon(glyph).size(px(ICON_XS)).text_color(color))
        };
        let shown = id.to_string();
        div()
            .id(SharedString::from(format!("shop-row-{id}")))
            .flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_LG))
            .p(px(SPACE_MD))
            .rounded(px(RADIUS))
            .cursor_pointer()
            .when(chosen, |r| r.bg(theme.bg_active))
            .when(!chosen, |r| r.hover(move |s| s.bg(hover)))
            .child(logo(id, LOGO, &theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_2XS))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_SM))
                            .child(
                                div()
                                    .min_w_0()
                                    .ellipsis()
                                    .text_size(px(TEXT_UI))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(local_models::short_name(id)),
                            )
                            .when(best, |r| {
                                r.child(mark(
                                    Icon::Star,
                                    "Best for this PC: its memory and graphics card were looked at",
                                    theme.warn,
                                ))
                            })
                            .when(here, |r| {
                                r.child(mark(Icon::CircleCheck, "On this PC", theme.success))
                            })
                            .when(found.is_some_and(|f| f.gated), |r| {
                                r.child(mark(
                                    Icon::Lock,
                                    "Needs a sign-in on Hugging Face",
                                    theme.text_faint,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .ellipsis()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(line),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.show(shown.clone(), cx)))
            .into_any_element()
    }

    // ------------------------------------------------------------ one model

    fn render_open(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = glass::theme();
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .rounded(px(RADIUS))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden();
        let Some(open) = &self.open else { return panel };
        let owner = open.id.split('/').next().unwrap_or_default().to_string();
        let page = format!("https://huggingface.co/{}", open.id);
        let head = div()
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .child(logo(&open.id, 44., &theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_2XS))
                    .child(
                        div()
                            .ellipsis()
                            .text_size(px(TEXT_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(local_models::short_name(&open.id)),
                    )
                    .child(note(format!("by {owner}"))),
            )
            .child(
                kit::icon_button_sm("shop-web", Icon::ExternalLink, &theme)
                    .tooltip(kit::tooltip("Open its page on Hugging Face"))
                    .on_click(move |_, _, cx| bhippi_ui::outside::open_url(cx, &page)),
            );
        let top = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(SPACE_XL))
            .p(px(SPACE_XL))
            .border_b_1()
            .border_color(theme.border)
            .child(head);
        let detail =
            match &open.detail {
                Load::Waiting => {
                    return panel.child(top).child(state_line(
                        Icon::Loader,
                        "Getting its versions…",
                        &theme,
                    ));
                }
                Load::Failed(why) => {
                    let id = open.id.clone();
                    return panel
                        .child(top)
                        .child(state_line(Icon::AlertCircle, why.clone(), &theme))
                        .child(div().px(px(SPACE_XL)).child(
                            icon_button("shop-detail-again", Icon::Refresh, "Try again").on_click(
                                cx.listener(move |this, _, _, cx| this.show(id.clone(), cx)),
                            ),
                        ));
                }
                Load::Here(detail) => detail,
            };
        let tabs = kit::segmented(
            "shop-tab",
            [
                Segment { icon: Some(Icon::Download), ..Segment::label("Versions") },
                Segment { icon: Some(Icon::FileText), ..Segment::label("About") },
            ],
            usize::from(open.tab == Tab::About),
            &theme,
            cx.listener(|this, ix: &usize, _, cx| {
                if let Some(open) = &mut this.open {
                    open.tab = if *ix == 0 { Tab::Versions } else { Tab::About };
                    cx.notify();
                }
            }),
        )
        .w_full()
        .max_w(px(240.));
        let top = top.child(can_do(&detail.found, &theme)).child(facts(detail, &theme)).child(tabs);
        let body = match open.tab {
            Tab::Versions => self.render_versions(open, detail, window, cx).into_any_element(),
            Tab::About => match &open.about {
                Load::Waiting => state_line(Icon::Loader, "Getting its page…", &theme),
                Load::Failed(why) => div()
                    .child(state_line(Icon::AlertCircle, why.clone(), &theme))
                    .child(
                        div().flex().px(px(SPACE_XL)).child(
                            icon_button("shop-about-again", Icon::Refresh, "Try again")
                                .on_click(cx.listener(|this, _, _, cx| this.get_about(cx))),
                        ),
                    )
                    .into_any_element(),
                Load::Here(blocks) => {
                    let style = MarkdownStyle {
                        theme,
                        font: font(FONT_UI),
                        mono: mono_font(cx),
                        font_size: px(TEXT_UI),
                        code_font_size: px(TEXT_META),
                        line_height: 1.6,
                        text_system: cx.text_system().clone(),
                        streaming: false,
                        on_local_link: None,
                    };
                    let layout = PageLayout { max_width: None, pad_x: SPACE_XL, pad_y: SPACE_XL };
                    markdown::markdown_page(
                        "shop-about",
                        &open.page,
                        blocks.clone(),
                        style,
                        layout,
                        window,
                        cx,
                    )
                    .into_any_element()
                }
            },
        };
        panel.child(top).child(div().flex().flex_col().flex_1().min_h_0().child(body))
    }

    fn render_versions(
        &self,
        open: &Open,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = glass::theme();
        let best = self.memory.and_then(|memory| {
            hub::best(&detail.versions, memory, local_models::tuned_version(&detail.found.id))
        });
        let none_fits = self.memory.is_some() && best.is_none() && !detail.versions.is_empty();
        let eyes = detail.eyes.as_ref().map_or(0, |e| e.size);
        let mut order: Vec<usize> = (0..detail.versions.len()).collect();
        // The one to take first, then the others from small to big.
        order.sort_by_key(|ix| best != Some(*ix));
        let rows: Vec<AnyElement> = order
            .into_iter()
            .map(|ix| {
                let version = &detail.versions[ix];
                let fit = self.memory.map(|m| m.fit(version.size()));
                self.version(detail, ix, version, eyes, fit, best == Some(ix), cx)
            })
            .collect();
        let handle = &open.scroll;
        let bar = for_handle("shop-versions-bar", Axis::Vertical, handle, &theme, window, cx);
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("shop-versions")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(handle)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .p(px(SPACE_MD))
                            .when(none_fits, |d| {
                                d.child(state_line(
                                    Icon::Info,
                                    "No version of this model fits this PC.",
                                    &theme,
                                ))
                            })
                            .children(rows),
                    ),
            )
            .children(bar)
    }

    #[allow(clippy::too_many_arguments)]
    fn version(
        &self,
        detail: &Detail,
        ix: usize,
        version: &Version,
        eyes: u64,
        fit: Option<Fit>,
        best: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = glass::theme();
        let size = version.size() + eyes;
        let model = local_models::by_repo(&detail.found.id, &version.quant);
        let facts = model.map(server::facts);
        let phase = facts.as_ref().map_or(LocalPhase::Missing, |f| f.phase.clone());
        let id = |what: &str| format!("shop-{what}-{}-{ix}", detail.found.id);
        let get = |label: &'static str, glyph| {
            icon_button(id("get"), glyph, label)
                .on_click(cx.listener(move |this, _, _, cx| this.download(ix, cx)))
        };
        let asks_first = loses_files(&phase);
        let bin = model.filter(|m| m.file.is_some()).map(|m| {
            kit::icon_button_sm(id("remove"), Icon::Trash, &theme)
                .tooltip(kit::tooltip("Delete it from this PC"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if asks_first {
                        this.removing = Some(m.id);
                        cx.notify();
                    } else {
                        this.remove(m, cx);
                    }
                }))
        });
        let asks = model.is_some_and(|m| self.removing == Some(m.id));
        let mut trouble = None;
        let controls = div().flex().flex_none().items_center().gap(px(SPACE_SM));
        let controls = match (&phase, model) {
            (_, Some(m)) if asks => {
                let (delete, keep) = delete_question(m);
                controls
                    .child(delete.on_click(cx.listener(move |this, _, _, cx| this.remove(m, cx))))
                    .child(keep.on_click(cx.listener(|this, _, _, cx| {
                        this.removing = None;
                        cx.notify();
                    })))
            }
            (LocalPhase::Downloading(_), Some(m)) => controls.child(
                icon_button(id("stop"), Icon::Stop, "Cancel")
                    .tooltip(kit::tooltip("Stop; the next try goes on from here"))
                    .on_click(move |_, _, _| {
                        std::thread::spawn(move || server::cancel_download(m));
                    }),
            ),
            (LocalPhase::Failed(why), Some(m)) => {
                trouble = Some(why.clone());
                let there = local_models::files(m).is_some();
                let again = if there {
                    icon_button(id("load"), Icon::Refresh, "Try again").on_click(move |_, _, _| {
                        std::thread::spawn(move || server::load(m));
                    })
                } else {
                    get("Try again", Icon::Refresh)
                };
                controls.children(bin).child(again)
            }
            (LocalPhase::Off | LocalPhase::Loading | LocalPhase::Ready, Some(m)) => {
                controls.children(bin).child(
                    icon_button(id("use"), Icon::Message, "Use in chat")
                        .tooltip(kit::tooltip("Take it for the chat in front"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ShopEvent::Use(m)))),
                )
            }
            _ if detail.found.gated => controls.child(note("Sign-in needed")),
            _ if fit == Some(Fit::TooBig) => controls,
            _ => controls.child(get("Download", Icon::Download)),
        };
        let progress = match &phase {
            LocalPhase::Downloading(mib) => {
                let whole = facts.as_ref().and_then(|f| f.size_mib);
                let part = whole.map_or(0., |all| *mib as f64 / all.max(1) as f64 * 100.);
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_LG))
                        .child(bar(part, theme.progress, &theme).flex_1())
                        .child(note(format!(
                            "{} \u{b7} {} of {}",
                            download_text(*mib, whole),
                            gigabytes(mib << 20),
                            gigabytes(size)
                        ))),
                )
            }
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(SPACE_MD))
            .px(px(SPACE_LG))
            .py(px(SPACE_LG))
            .rounded(px(RADIUS_SM))
            .when(best, |r| r.bg(theme.bg_hover))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(SPACE_LG))
                    .gap_y(px(SPACE_MD))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(VERSION_W))
                            .gap(px(SPACE_XS))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(SPACE_MD))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .ellipsis()
                                            .text_size(px(TEXT_HEADING))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(version.quant.clone()),
                                    )
                                    .when(best, |r| {
                                        r.child(kit::chip(Some(Icon::Star), "Best here", &theme))
                                    }),
                            )
                            .children(fit.map(|fit| fit_line(fit, &theme))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(SPACE_LG))
                            .ml_auto()
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text_muted)
                                    .child(gigabytes(size)),
                            )
                            .child(controls),
                    ),
            )
            .children(progress)
            .children(
                trouble
                    .map(|why| div().text_size(px(TEXT_META)).text_color(theme.danger).child(why)),
            )
            .into_any_element()
    }
}

impl Render for ModelShop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = glass::theme();
        let back = kit::icon_button_sm("shop-back", Icon::ArrowLeft, &theme)
            .tooltip(kit::tooltip("Back to Providers"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShopEvent::Close)));
        let missing =
            self.no_opencode.then(|| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(SPACE_LG))
                    .p(px(SPACE_LG))
                    .rounded(px(RADIUS))
                    .bg(theme.warn_soft)
                    .child(icon(Icon::Info).size(px(ICON_SM)).text_color(theme.warn))
                    .child(div().flex_1().min_w_0().child(
                        "Open models work in chats through OpenCode, which is not on this PC.",
                    ))
                    .child(
                        button("shop-opencode", "Get OpenCode")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShopEvent::GetOpenCode))),
                    )
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(SPACE_XL))
            .child(
                div().flex().flex_none().items_center().gap(px(SPACE_MD)).child(back).child(
                    div()
                        .text_size(px(TEXT_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Get models"),
                ),
            )
            .children(missing)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(SPACE_XL))
                    .child(self.render_list(window, cx))
                    .child(self.render_open(window, cx)),
            )
    }
}

// ---------------------------------------------------------------- small parts

fn has_files(phase: &LocalPhase) -> bool {
    matches!(phase, LocalPhase::Off | LocalPhase::Loading | LocalPhase::Ready)
}

/// Deleting the model now would throw a download away.
pub(super) fn loses_files(phase: &LocalPhase) -> bool {
    !matches!(phase, LocalPhase::Missing | LocalPhase::Downloading(0))
}

/// In place of a model's buttons after its trash was pressed: do it, or keep
/// the model.
pub(super) fn delete_question(model: &LocalModel) -> (Stateful<Div>, Stateful<Div>) {
    let own = hub::folder(model.hub_id());
    let (label, tip) = match local_models::files(model) {
        Some(files) if !files.model.starts_with(&own) => {
            ("Take off the list".to_string(), "Its files stay: another program keeps them")
        }
        Some(_) if model.size > 0 => (
            format!("Delete {}", gigabytes(model.size)),
            "Its files are deleted for good; to use it again it must be downloaded again",
        ),
        _ => ("Delete".to_string(), "What was downloaded of it is deleted for good"),
    };
    let delete = danger_button(format!("model-delete-{}", model.id), label);
    let keep =
        kit::icon_button_sm(format!("model-keep-{}", model.id), Icon::Close, &glass::theme());
    (delete.tooltip(kit::tooltip(tip)), keep.tooltip(kit::tooltip("Keep it")))
}

fn logo(id: &str, size: f32, theme: &Theme) -> AnyElement {
    match model_logo(id) {
        Some(logo) => logo.on_tile(size).into_any_element(),
        None => {
            let name = id.rsplit('/').next().unwrap_or(id);
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(size))
                .rounded(px(size * 0.28))
                .bg(theme.bg_active)
                .text_size(px(size * 0.42))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child(name.chars().next().unwrap_or('?').to_uppercase().to_string())
                .into_any_element()
        }
    }
}

fn caption(text: &'static str, theme: &Theme) -> AnyElement {
    div()
        .px(px(SPACE_MD))
        .pt(px(SPACE_MD))
        .pb(px(SPACE_XS))
        .text_size(px(TEXT_CAPS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_faint)
        .child(text)
        .into_any_element()
}

fn state_line(glyph: Icon, text: impl Into<SharedString>, theme: &Theme) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .p(px(SPACE_XL))
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(icon(glyph).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
        .child(div().flex_1().min_w_0().child(text))
        .into_any_element()
}

/// What the model was made for.
fn can_do(found: &Found, theme: &Theme) -> Div {
    let tip = |id: &'static str, glyph, text: &'static str, tip: &'static str| {
        div().id(id).tooltip(kit::tooltip(tip)).child(kit::chip(Some(glyph), text, theme))
    };
    let tools = match found.tools {
        Some(true) => tip(
            "shop-tools",
            Icon::Kit,
            "Uses tools",
            "It was made to use tools: files, commands, the browser",
        ),
        Some(false) => tip(
            "shop-tools",
            Icon::AlertTriangle,
            "No tools",
            "It was not made to use tools: it can talk, but hardly work on files",
        ),
        None => tip(
            "shop-tools",
            Icon::Info,
            "Tools not known",
            "Its files do not say whether it was made to use tools",
        ),
    };
    div()
        .flex()
        .flex_wrap()
        .gap(px(SPACE_SM))
        .child(tools)
        .when(found.sees, |r| {
            r.child(tip("shop-sees", Icon::Eye, "Sees pictures", "It can look at pictures"))
        })
        .when(found.experts, |r| {
            r.child(tip(
                "shop-experts",
                Icon::Layers,
                "Experts",
                "Only a part of it works on each word, so it also runs well from the PC's memory",
            ))
        })
}

/// Label over value, side by side.
fn facts(detail: &Detail, theme: &Theme) -> Div {
    let found = &detail.found;
    let some = |known: bool, text: String| if known { text } else { "Not said".into() };
    let pairs = [
        ("Parameters", some(found.params > 0, short(found.params))),
        ("Context", some(found.context > 0, tokens_short(found.context.into()))),
        ("Licence", some(!detail.licence.is_empty(), detail.licence.clone())),
        ("Downloads", short(found.downloads)),
        ("Likes", short(found.likes)),
        ("Updated", found.updated.clone()),
    ];
    div().flex().flex_wrap().gap_x(px(SPACE_XL * 1.5)).gap_y(px(SPACE_MD)).children(
        pairs.into_iter().map(|(label, value)| {
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_2XS))
                .child(div().text_size(px(TEXT_CAPS)).text_color(theme.text_faint).child(label))
                .child(div().text_size(px(TEXT_UI)).child(value))
        }),
    )
}

fn fit_line(fit: Fit, theme: &Theme) -> Div {
    let (glyph, color, text): (_, Rgba, _) = match fit {
        Fit::Card => (Icon::Zap, theme.success, "Fits your graphics card: fast"),
        Fit::Shared => (Icon::Layers, theme.text_muted, "Shared with the PC's memory: slower"),
        Fit::TooBig => (Icon::AlertTriangle, theme.warn, "Too big for this PC"),
    };
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_SM))
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(icon(glyph).size(px(ICON_XS)).text_color(color))
        .child(text)
}

fn numbers(found: &Found) -> String {
    let owner = found.id.split('/').next().unwrap_or_default();
    let mut parts = vec![owner.to_string()];
    if found.params > 0 {
        parts.push(short(found.params));
    }
    parts.push(format!("{} downloads", short(found.downloads)));
    parts.join(" \u{b7} ")
}

/// "35.1B", "1.2M", "940".
fn short(number: u64) -> String {
    let n = number as f64;
    let (value, unit) = match number {
        1_000_000_000.. => (n / 1e9, "B"),
        1_000_000.. => (n / 1e6, "M"),
        1_000.. => (n / 1e3, "K"),
        _ => return number.to_string(),
    };
    if value < 100. { format!("{value:.1}{unit}") } else { format!("{value:.0}{unit}") }
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

// ---------------------------------------------------------------- in the shell

impl Shell {
    pub(super) fn open_model_shop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model_shop(false, cx);
        if let Some((shop, _)) = &self.settings.shop {
            let input = shop.read(cx).input().clone();
            window.focus(&gpui::Focusable::focus_handle(&input, cx));
        }
    }

    /// The page with made-up answers, for screenshots.
    pub fn demo_model_shop(&mut self, cx: &mut Context<Self>) {
        self.open_settings(super::settings::Section::Providers, cx);
        self.model_shop(true, cx);
    }

    /// Get models, from a chat's picker that has none to offer.
    pub fn get_open_models(&mut self, cx: &mut Context<Self>) {
        self.open_settings(super::settings::Section::Providers, cx);
        self.model_shop(false, cx);
    }

    fn model_shop(&mut self, demo: bool, cx: &mut Context<Self>) {
        let agents = self.provider_agents(cx);
        let runner = agents.iter().find(|a| a.id == local_models::AGENT);
        let missing = !demo && runner.is_none_or(|a| a.install.is_none());
        let store = self.store.clone();
        let shop = cx.new(|cx| ModelShop::new(store, missing, demo, cx));
        let events = cx.subscribe(&shop, |this, _, event, cx| match event {
            ShopEvent::Close => {
                this.settings.shop = None;
                cx.notify();
            }
            ShopEvent::Download(model) => this.download_local_model(model, cx),
            ShopEvent::Use(model) => this.use_local_model(model, cx),
            ShopEvent::GetOpenCode => {
                this.settings.shop = None;
                this.settings.provider = Some("opencode".into());
                cx.notify();
            }
        });
        self.settings.shop = Some((shop, events));
        cx.notify();
    }

    /// Gives the model to the chat in front, which loads it, and shows it.
    fn use_local_model(&mut self, model: &'static LocalModel, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let Some(chat) = workspace.read(cx).open_chats().1 else {
            self.settings.shop = None;
            self.settings.notice = Some((
                super::settings::Section::Providers,
                format!("Open a chat and pick {} there.", model.name),
            ));
            cx.notify();
            return;
        };
        workspace.update(cx, |w, cx| {
            let choice = Some(Some(model.choice()));
            w.choose(&chat, Some(local_models::AGENT), choice, None, None, None, cx);
        });
        self.close_settings(cx);
    }
}

/// Made-up answers, so that a screenshot needs no internet.
mod demo {
    use super::{Detail, Found, PICKS, Version};
    use crate::local_models::hub::Part;

    pub const ABOUT: &str = "# An example\n\nThis is what a model's own page looks like: **who** \
        made it, what it is good at and how to use it.\n\n- Writes code\n- Reads long texts\n\n\
        | Test | Points |\n|---|---|\n| Example A | 71 |\n| Example B | 64 |\n";

    fn found(id: &str, params: u64) -> Found {
        Found {
            id: id.to_string(),
            downloads: 1_240_000 / (params / 1_000_000_000).max(1),
            likes: 310,
            updated: "2026-12-01".into(),
            params,
            context: 262_144,
            tools: Some(true),
            sees: true,
            experts: id.contains("A3B"),
            ..Default::default()
        }
    }

    pub fn list(what: &str) -> Vec<Found> {
        let others = [
            ("example/DeepSeek-Example-14B-GGUF", 14_000_000_000),
            ("example/Mistral-Example-24B-GGUF", 24_000_000_000),
            ("example/Nemotron-Example-9B-GGUF", 9_000_000_000),
            ("example/Gemma-Example-12B-GGUF", 12_000_000_000),
            ("example/A-Very-Long-Name-Of-A-Model-That-Does-Not-Fit-7B-GGUF", 7_000_000_000),
        ];
        let picks = PICKS.iter().map(|(id, _)| (*id, 9_000_000_000));
        picks
            .chain(others)
            .filter(|(id, _)| id.to_lowercase().contains(&what.to_lowercase()))
            .map(|(id, params)| found(id, params))
            .collect()
    }

    pub fn detail(id: &str) -> Detail {
        let version = |quant: &str, gb: f64| Version {
            quant: quant.into(),
            parts: vec![Part {
                path: format!("{quant}.gguf"),
                size: (gb * 1e9) as u64,
                sha256: None,
            }],
        };
        Detail {
            found: found(id, 9_000_000_000),
            versions: vec![
                version("UD-Q2_K_XL", 4.1),
                version("UD-Q4_K_M", 5.7),
                version("UD-Q6_K_XL", 8.8),
                version("Q8_0", 21.5),
                version("BF16", 118.),
            ],
            eyes: None,
            guesser: None,
            licence: "apache-2.0".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_to_read() {
        assert_eq!(short(940), "940");
        assert_eq!(short(1_240), "1.2K");
        assert_eq!(short(35_100_000_000), "35.1B");
        assert_eq!(short(240_000_000), "240M");
        assert_eq!(gigabytes(5_700_000_000), "5.7 GB");
    }

    #[test]
    fn a_download_is_not_thrown_away_without_a_question() {
        assert!(!loses_files(&LocalPhase::Missing));
        assert!(!loses_files(&LocalPhase::Downloading(0)));
        assert!(loses_files(&LocalPhase::Downloading(900)));
        assert!(loses_files(&LocalPhase::Failed("cut off".into())), "a part may be there");
        assert!(loses_files(&LocalPhase::Ready));
    }

    #[test]
    fn every_pick_is_a_model_with_a_readable_name() {
        for (id, why) in PICKS {
            assert!(hub::valid_id(id), "{id}");
            assert!(!local_models::short_name(id).contains("GGUF") && !why.is_empty());
        }
    }
}
