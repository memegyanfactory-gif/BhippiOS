//! The full-screen image viewer, as in Claude's app: over the whole window
//! a dimmed backdrop, the image fitted in the middle, a close × top right,
//! "‹ 129 of 131 ›" at the bottom to page through every image of the chat
//! and the step it came from at bottom left. The wheel zooms (around the
//! pointer), a drag pans, ←/→ page, Esc, × or a click on the backdrop
//! closes. "Open in side view", "Copy image" and "Open folder" sit top right.
//!
//! The host (the app window) owns it and draws it last; it paints over
//! everything wherever it sits in the tree.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point,
    Render, ScrollWheelEvent, SharedString, StyledImage as _, Window, anchored, div, img, point,
    prelude::*, px, rgba,
};

use crate::icons::{Icon, icon};
use crate::image_load::{VIEW_SIDE, clipboard_format, use_scaled};
use crate::images::{ChatImage, fit_size, position_label};
use crate::kit::Ellipsis as _;
use crate::theme::{FONT_UI, ICON, ICON_SM, RADIUS, RADIUS_LG, TEXT_META, TEXT_UI};

/// Room kept around the image (top bar, bottom bar, side arrows).
const MARGIN_TOP: f32 = 64.;
const MARGIN_BOTTOM: f32 = 72.;
const MARGIN_SIDE: f32 = 80.;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 8.;

/// What the viewer asks its host for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageViewerEvent {
    Close,
    /// Show this image in the app's side view (the viewer closes).
    OpenInSideView(PathBuf),
}

pub struct ImageViewer {
    images: Vec<ChatImage>,
    index: usize,
    /// 1 = fitted to the window.
    zoom: f32,
    /// The image's shift from the centre, from panning and zooming.
    offset: Point<Pixels>,
    /// A pan in progress: where the pointer went down and the offset then.
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    focus: FocusHandle,
    /// "Copied" shows for a moment after Copy image.
    copied: Option<Instant>,
    /// After Save as…: saved (shown for a moment) or why it failed.
    saved: Option<Result<(), String>>,
    /// The right-click menu on the picture, at this point.
    menu: Option<Point<Pixels>>,
}

impl EventEmitter<ImageViewerEvent> for ImageViewer {}

impl Focusable for ImageViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// White at `alpha` (the viewer is dark in both themes, like Claude's).
fn white(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 1., alpha)
}

impl ImageViewer {
    /// A viewer on `images`, showing `index` first. Never empty: with no
    /// images it shows the "Image not found" tile.
    pub fn new(images: Vec<ChatImage>, index: usize, cx: &mut Context<Self>) -> Self {
        let index = index.min(images.len().saturating_sub(1));
        Self {
            images,
            index,
            zoom: 1.,
            offset: Point::default(),
            drag: None,
            focus: cx.focus_handle(),
            copied: None,
            saved: None,
            menu: None,
        }
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn len(&self) -> usize {
        self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    pub fn current(&self) -> Option<&ChatImage> {
        self.images.get(self.index)
    }

    /// Shows the image `by` steps away (wrapping round), fitted.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.images.len() as isize;
        if n < 2 {
            return;
        }
        self.index = (self.index as isize + by).rem_euclid(n) as usize;
        self.reset_zoom();
        cx.notify();
    }

    fn reset_zoom(&mut self) {
        self.zoom = 1.;
        self.offset = Point::default();
        self.drag = None;
    }

    /// Zooms by `factor` keeping the point under `at` (window
    /// coordinates; `center` is the image area's middle) where it is.
    fn zoom_by(&mut self, factor: f32, at: Point<Pixels>, center: Point<Pixels>) {
        let new = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (new - self.zoom).abs() < f32::EPSILON {
            return;
        }
        let k = new / self.zoom;
        let rel = at - center - self.offset;
        self.offset -= point(rel.x * (k - 1.), rel.y * (k - 1.));
        self.zoom = new;
        if (self.zoom - 1.).abs() < 0.01 {
            self.reset_zoom();
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(ImageViewerEvent::Close);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(image) = self.current() else { return };
        let path = image.path.clone();
        let Some(format) = clipboard_format(&path) else { return };
        match std::fs::read(&path) {
            Ok(bytes) => {
                crate::outside::copy(
                    cx,
                    ClipboardItem::new_image(&gpui::Image::from_bytes(format, bytes)),
                );
                self.copied = Some(Instant::now());
                cx.notify();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1600)).await;
                    this.update(cx, |this, cx| {
                        this.copied = None;
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Err(err) => eprintln!("could not copy the image: {err}"),
        }
    }

    /// Save as…: a copy wherever the user picks in the system dialog.
    fn save_as(&mut self, cx: &mut Context<Self>) {
        let Some(image) = self.current() else { return };
        let saving = crate::save_as::save_copy(image.path.clone(), cx);
        cx.spawn(async move |this, cx| {
            // Closing the dialog changes nothing.
            let Some(result) = saving.await else { return };
            let failed = result.is_err();
            this.update(cx, |this, cx| {
                this.saved = Some(result.map(|_| ()));
                cx.notify();
            })
            .ok();
            let stay = if failed { 6000 } else { 1800 };
            cx.background_executor().timer(Duration::from_millis(stay)).await;
            this.update(cx, |this, cx| {
                this.saved = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_folder(&self) {
        if bhippi_protocol::hands_tied() {
            return;
        }
        let Some(image) = self.current() else { return };
        let path = &image.path;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            let target = if path.exists() {
                format!("/select,\"{}\"", path.display())
            } else {
                match path.parent() {
                    Some(dir) => format!("\"{}\"", dir.display()),
                    None => return,
                }
            };
            let _ = std::process::Command::new("explorer.exe").raw_arg(target).spawn();
        }
        #[cfg(not(windows))]
        if let Some(dir) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let center = area_center(window);
        match event.keystroke.key.as_str() {
            "escape" => self.close(cx),
            "left" | "pageup" => self.step(-1, cx),
            "right" | "pagedown" | "space" => self.step(1, cx),
            "+" | "=" => self.zoom_by(1.25, center, center),
            "-" => self.zoom_by(0.8, center, center),
            "0" => self.reset_zoom(),
            "c" if event.keystroke.modifiers.control => self.copy(cx),
            "s" if event.keystroke.modifiers.control => self.save_as(cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let dy = f32::from(event.delta.pixel_delta(px(20.)).y);
        if dy == 0. {
            return;
        }
        let factor = (dy * 0.0025).exp();
        self.zoom_by(factor, event.position, area_center(window));
        cx.stop_propagation();
        cx.notify();
    }

    fn on_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((start, from)) = self.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        self.offset = from + (event.position - start);
        cx.notify();
    }
}

/// The middle of the area the image is fitted in.
fn area_center(window: &Window) -> Point<Pixels> {
    let vp = window.viewport_size();
    let top = px(MARGIN_TOP);
    let bottom = vp.height - px(MARGIN_BOTTOM);
    point(vp.width / 2., (top + bottom) / 2.)
}

/// A round button on the dark backdrop.
fn round_button(id: impl Into<SharedString>, glyph: Icon, side: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded_full()
        .bg(white(0.10))
        .text_color(white(0.92))
        .cursor_pointer()
        .hover(|s| s.bg(white(0.20)))
        .child(icon(glyph).size(px(ICON)).text_color(white(0.92)))
}

/// A text button on the dark backdrop ("Copy image").
fn text_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(RADIUS))
        .bg(white(0.10))
        .text_size(px(TEXT_UI))
        .text_color(white(0.92))
        .cursor_pointer()
        .hover(|s| s.bg(white(0.20)))
        .child(icon(glyph).size(px(ICON_SM)).text_color(white(0.92)))
        .child(label.into())
}

impl Render for ImageViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        let scale = window.scale_factor().max(0.5);
        let total = self.images.len();
        let current = self.current().cloned();
        let center = area_center(window);
        let area = (
            (f32::from(vp.width) - 2. * MARGIN_SIDE).max(80.),
            (f32::from(vp.height) - MARGIN_TOP - MARGIN_BOTTOM).max(80.),
        );

        // The picture (or its loading or missing look).
        let loaded = current.as_ref().map(|c| use_scaled(&c.path, VIEW_SIDE, window, cx));
        let picture: AnyElement = match loaded {
            Some(Some(Ok(image))) => {
                let size = image.size(0);
                let natural =
                    (i32::from(size.width) as f32 / scale, i32::from(size.height) as f32 / scale);
                let (w, h) = fit_size(natural, area);
                let (w, h) = (w * self.zoom, h * self.zoom);
                let left = center.x - px(w / 2.) + self.offset.x;
                let top = center.y - px(h / 2.) + self.offset.y;
                let grab = self.zoom > 1.;
                div()
                    .id("image-viewer-picture")
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(px(w))
                    .h(px(h))
                    .when(grab, |d| d.cursor_grab())
                    .when(self.drag.is_some(), |d| d.cursor_grabbing())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu = None;
                            this.drag = Some((event.position, this.offset));
                        }),
                    )
                    // A right click: Save as…, Copy, Open folder.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu = Some(event.position);
                            cx.notify();
                        }),
                    )
                    .child(
                        img(gpui::ImageSource::Render(image))
                            .size_full()
                            .rounded(px(4.))
                            .object_fit(ObjectFit::Fill),
                    )
                    .into_any_element()
            }
            Some(None) => centered_note(center, "Loading…").into_any_element(),
            Some(Some(Err(_))) | None => {
                let (title, name) = match &current {
                    Some(c) if !c.path.exists() => ("Image not found", Some(c.name())),
                    Some(c) => ("Can't open this image", Some(c.name())),
                    None => ("Image not found", None),
                };
                missing_tile(center, title, name).into_any_element()
            }
        };

        // Top right: actions and close.
        let copied = self.copied.is_some();
        let saved = self.saved.clone();
        let path = current.as_ref().map(|c| c.path.clone());
        let top_bar = div()
            .absolute()
            .top(px(16.))
            .right(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .when_some(path, |bar, path| {
                bar.child(
                    text_button("image-viewer-side", Icon::PanelRight, "Open in side view")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ImageViewerEvent::OpenInSideView(path.clone()));
                        })),
                )
                .child(
                    text_button(
                        "image-viewer-copy",
                        if copied { Icon::Check } else { Icon::Copy },
                        if copied { "Copied" } else { "Copy image" },
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.copy(cx);
                    })),
                )
                .child(
                    text_button(
                        "image-viewer-save",
                        match &saved {
                            Some(Ok(())) => Icon::Check,
                            Some(Err(_)) => Icon::AlertCircle,
                            None => Icon::Download,
                        },
                        match &saved {
                            Some(Ok(())) => "Saved",
                            Some(Err(_)) => "Could not save",
                            None => "Save as…",
                        },
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.save_as(cx);
                    })),
                )
                .child(
                    text_button("image-viewer-folder", Icon::Folder, "Open folder").on_click(
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_folder();
                        }),
                    ),
                )
            })
            .child(round_button("image-viewer-close", Icon::Close, 36.).on_click(cx.listener(
                |this, _, _, cx| {
                    cx.stop_propagation();
                    this.close(cx);
                },
            )));

        // Side arrows.
        let arrows = (total > 1).then(|| {
            let y = center.y - px(20.);
            [
                round_button("image-viewer-prev", Icon::ChevronLeft, 40.)
                    .absolute()
                    .left(px(20.))
                    .top(y)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.step(-1, cx);
                    })),
                round_button("image-viewer-next", Icon::ChevronRight, 40.)
                    .absolute()
                    .right(px(20.))
                    .top(y)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.step(1, cx);
                    })),
            ]
        });

        // Bottom: caption at left, "‹ n of m ›" in the middle, zoom at right.
        let pager = (total > 0).then(|| {
            let small = |id: &'static str, glyph: Icon| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(white(0.16)))
                    .child(icon(glyph).size(px(ICON_SM)).text_color(white(0.85)))
            };
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(32.))
                .px(px(6.))
                .rounded_full()
                .bg(white(0.10))
                .text_size(px(TEXT_UI))
                .text_color(white(0.92))
                .child(small("image-viewer-pager-prev", Icon::ChevronLeft).on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.step(-1, cx);
                    },
                )))
                .child(
                    div()
                        .min_w(px(64.))
                        .flex()
                        .justify_center()
                        .child(position_label(self.index, total)),
                )
                .child(small("image-viewer-pager-next", Icon::ChevronRight).on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.step(1, cx);
                    },
                )))
        });
        let caption = current.as_ref().map(|c| {
            div()
                .flex_1()
                .min_w_0()
                .ellipsis()
                .text_size(px(TEXT_UI))
                .text_color(white(0.80))
                .child(c.caption.clone())
        });
        let zoomed = (self.zoom - 1.).abs() > 0.01;
        let zoom_label = div().flex_1().flex().justify_end().when(zoomed, |d| {
            d.child(
                div()
                    .id("image-viewer-zoom")
                    .px(px(10.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(white(0.10))
                    .text_size(px(TEXT_META))
                    .text_color(white(0.85))
                    .cursor_pointer()
                    .hover(|s| s.bg(white(0.20)))
                    .child(format!("{:.0}%", self.zoom * 100.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.reset_zoom();
                        cx.notify();
                    })),
            )
        });
        let bottom = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(18.))
            .px(px(24.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(div().flex_1().min_w_0().flex().children(caption))
            .children(pager)
            .child(zoom_label);

        let root = div()
            .id("image-viewer")
            .track_focus(&self.focus)
            .key_context("ImageViewer")
            .relative()
            .w(vp.width)
            .h(vp.height)
            .occlude()
            .font_family(FONT_UI)
            .bg(rgba(0x0000_00d6))
            .on_key_down(cx.listener(Self::on_key))
            .on_scroll_wheel(cx.listener(Self::on_wheel))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.drag = None;
                }),
            )
            // A click on the backdrop (not the picture or a button) closes.
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
            .child(picture)
            .child(top_bar)
            .children(self.menu.map(|at| {
                let row = |id: &'static str, glyph: Icon, label: &'static str| {
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(30.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(TEXT_UI))
                        .text_color(white(0.92))
                        .hover(|s| s.bg(white(0.14)))
                        .child(icon(glyph).size(px(ICON_SM)).text_color(white(0.7)))
                        .child(label)
                };
                crate::layer(
                    gpui::anchored().position(at).snap_to_window_with_margin(px(8.)).child(
                        div()
                            .id("image-viewer-menu")
                            .occlude()
                            .flex()
                            .flex_col()
                            .w(px(180.))
                            .p(px(4.))
                            .rounded(px(RADIUS))
                            .border_1()
                            .border_color(white(0.14))
                            .bg(gpui::rgb(0x1b1d21))
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.menu = None;
                                cx.notify();
                            }))
                            .child(row("image-menu-save", Icon::Download, "Save as…").on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.menu = None;
                                    this.save_as(cx);
                                    cx.notify();
                                }),
                            ))
                            .child(row("image-menu-copy", Icon::Copy, "Copy image").on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.menu = None;
                                    this.copy(cx);
                                    cx.notify();
                                }),
                            ))
                            .child(row("image-menu-folder", Icon::Folder, "Open folder").on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.menu = None;
                                    this.open_folder();
                                    cx.notify();
                                }),
                            )),
                    ),
                )
                .with_priority(2)
            }))
            .children(arrows.into_iter().flatten())
            .child(bottom);
        crate::layer(anchored().position(point(px(0.), px(0.))).child(root)).with_priority(100)
    }
}

/// Words in the middle of the area ("Loading…").
fn centered_note(center: Point<Pixels>, text: &str) -> impl IntoElement {
    div()
        .absolute()
        .left(center.x - px(100.))
        .top(center.y - px(12.))
        .w(px(200.))
        .flex()
        .justify_center()
        .text_size(px(TEXT_UI))
        .text_color(white(0.7))
        .child(text.to_string())
}

/// The tidy tile shown for a missing or unreadable file.
fn missing_tile(center: Point<Pixels>, title: &str, name: Option<String>) -> impl IntoElement {
    let (w, h) = (320., 200.);
    div()
        .id("image-viewer-missing")
        .absolute()
        .left(center.x - px(w / 2.))
        .top(center.y - px(h / 2.))
        .w(px(w))
        .h(px(h))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(white(0.14))
        .bg(white(0.06))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(Icon::FileImage).size(px(28.)).text_color(white(0.55)))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(white(0.9))
                .child(title.to_string()),
        )
        .children(name.map(|name| {
            div()
                .max_w(px(w - 40.))
                .ellipsis()
                .text_size(px(TEXT_META))
                .text_color(white(0.55))
                .child(name)
        }))
}
