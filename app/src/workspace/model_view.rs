//! The 3D file viewer: a 3D file shown in the side view, lit by a studio
//! HDRI that is never drawn, matte by default, on the pane's own colour.
//! Drag to orbit, right- or middle-drag to pan, the wheel zooms, a
//! double-click frames the model again. It renders only when something
//! changes (engine plan §9, G1.10), on a background thread, with the
//! engine's renderer (`bhippi-engine`); the file is read by
//! `bhippi-formats` (our own readers, the pure-Rust FBX reader included).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use bhippi_engine::{View, Viewer, built_in_environment, hdri};
use bhippi_formats::Stats;
use bhippi_ui::theme::{RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme};
use gpui::{
    Bounds, Context, Corners, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Render, RenderImage, ScrollWheelEvent, SharedString, Window, canvas, div, prelude::*,
    px,
};

/// Where the picture was last laid out, and the window's scale.
type Placed = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

enum Load {
    Loading,
    Failed(String),
    Ready,
}

pub struct ModelView {
    load: Load,
    viewer: Option<Arc<Mutex<Viewer>>>,
    /// The camera now, and the framing a double-click returns to.
    view: Option<View>,
    home: Option<View>,
    frame: Option<Arc<RenderImage>>,
    /// Pictures no longer shown; their textures are freed on the next draw.
    stale: Vec<Arc<RenderImage>>,
    busy: bool,
    again: bool,
    drag: Option<(MouseButton, Point<Pixels>)>,
    /// Where the picture was last laid out, and the window's scale.
    area: Placed,
    light: usize,
    stats: Option<Stats>,
    warnings: Vec<String>,
    background: [f32; 3],
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

impl ModelView {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let task = cx.background_spawn(async move {
            let model = bhippi_formats::read(&path).map_err(|e| e.to_string())?;
            let bounds = model.bounds().ok_or("The file holds no geometry to show.")?;
            let mut viewer = Viewer::new()?;
            viewer.set_environment(&built_in_environment(hdri::BUILT_IN[0].0)?);
            viewer.set_model(&model);
            Ok::<_, String>((viewer, bounds, model.stats.clone(), model.warnings.clone()))
        });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            this.update(cx, |this, cx| {
                match loaded {
                    Ok((viewer, bounds, stats, warnings)) => {
                        let (w, h) = this.pixel_size().unwrap_or((800, 600));
                        let mut view = View::framing(bounds, w, h);
                        view.background = this.background;
                        this.home = Some(view);
                        this.view = Some(view);
                        this.viewer = Some(Arc::new(Mutex::new(viewer)));
                        this.stats = Some(stats);
                        this.warnings = warnings;
                        this.load = Load::Ready;
                        this.request_render(cx);
                    }
                    Err(e) => this.load = Load::Failed(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            load: Load::Loading,
            viewer: None,
            view: None,
            home: None,
            frame: None,
            stale: Vec::new(),
            busy: false,
            again: false,
            drag: None,
            area: Rc::new(Cell::new(None)),
            light: 0,
            stats: None,
            warnings: Vec::new(),
            background: [0.012, 0.012, 0.014],
        }
    }

    /// The picture's size in device pixels, from the last layout.
    fn pixel_size(&self) -> Option<(u32, u32)> {
        let (b, scale) = self.area.get()?;
        let w = (f32::from(b.size.width) * scale).round().max(1.0) as u32;
        let h = (f32::from(b.size.height) * scale).round().max(1.0) as u32;
        Some((w, h))
    }

    /// Renders the current view on the background thread; a change while
    /// one is being drawn is drawn right after it.
    fn request_render(&mut self, cx: &mut Context<Self>) {
        let (Some(viewer), Some(view)) = (self.viewer.clone(), self.view) else { return };
        if self.busy {
            self.again = true;
            return;
        }
        self.busy = true;
        let task = cx.background_spawn(async move {
            let mut v = viewer.lock().map_err(|_| "renderer unavailable".to_string())?;
            v.render(&view)
        });
        cx.spawn(async move |this, cx| {
            let frame = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match frame {
                    Ok(frame) => {
                        if let Some(buf) =
                            image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)
                        {
                            let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
                            this.stale.extend(this.frame.replace(picture));
                        }
                    }
                    Err(e) => this.load = Load::Failed(e),
                }
                if this.again {
                    this.again = false;
                    this.request_render(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut View)) {
        if let Some(view) = self.view.as_mut() {
            f(view);
            self.request_render(cx);
        }
    }

    fn mouse_down(&mut self, button: MouseButton, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if button == MouseButton::Left && e.click_count >= 2 {
            if let (Some(home), Some(view)) = (self.home, self.view.as_mut()) {
                *view = View { width: view.width, height: view.height, ..home };
                self.request_render(cx);
            }
            return;
        }
        self.drag = Some((button, e.position));
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((button, last)) = self.drag else { return };
        if e.pressed_button.is_none() {
            self.drag = None;
            return;
        }
        let dx = f32::from(e.position.x - last.x);
        let dy = f32::from(e.position.y - last.y);
        self.drag = Some((button, e.position));
        self.change(cx, |v| match button {
            MouseButton::Left => {
                v.yaw -= dx * 0.008;
                v.pitch = (v.pitch + dy * 0.008).clamp(-1.5, 1.5);
            }
            _ => {
                // Pan in the view plane.
                let (sy, cy) = v.yaw.sin_cos();
                let (sp, cp) = v.pitch.sin_cos();
                let right = [cy, 0.0, -sy];
                let up = [-sp * sy, cp, -sp * cy];
                let k = v.distance * 0.0016;
                for i in 0..3 {
                    v.target[i] += (-dx * right[i] + dy * up[i]) * k;
                }
            }
        });
    }

    fn wheel(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
        self.change(cx, |v| v.distance = (v.distance * (-dy * 0.0015).exp()).clamp(1e-4, 1e6));
    }

    fn cycle_light(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.clone() else { return };
        self.light = (self.light + 1) % hdri::BUILT_IN.len();
        let name = hdri::BUILT_IN[self.light].0;
        if let (Ok(env), Ok(mut v)) = (built_in_environment(name), viewer.lock()) {
            v.set_environment(&env);
        }
        self.request_render(cx);
        cx.notify();
    }

    fn details(&self) -> Option<String> {
        let s = self.stats.as_ref()?;
        let mut parts = vec![
            format!("{} triangles", group(s.triangles)),
            format!("{} vertices", group(s.vertices)),
            format!("{} mesh{}", s.meshes, if s.meshes == 1 { "" } else { "es" }),
            format!("{} material{}", s.materials, if s.materials == 1 { "" } else { "s" }),
        ];
        if s.textures > 0 {
            parts.push(format!("{} texture{}", s.textures, if s.textures == 1 { "" } else { "s" }));
        }
        if s.bones > 0 {
            parts.push(format!("{} bones", s.bones));
        }
        if s.clips > 0 {
            parts.push(format!("{} animation{}", s.clips, if s.clips == 1 { "" } else { "s" }));
        }
        parts.push(size_text(s.file_bytes));
        Some(parts.join(" \u{b7} "))
    }
}

fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn size_text(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / f64::from(1u32 << 20)),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} bytes"),
    }
}

fn toggle(
    id: &'static str,
    label: impl Into<SharedString>,
    on: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .px(px(SPACE_SM))
        .py(px(SPACE_XS))
        .rounded(px(RADIUS_SM))
        .text_size(px(TEXT_META))
        .cursor_pointer()
        .text_color(if on { theme.text } else { theme.text_muted })
        .when(on, |d| d.bg(theme.bg_active))
        .hover(move |s| s.bg(hover))
        .child(label.into())
}

impl Render for ModelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        // The background follows the pane's colour.
        let bg = theme.bg;
        let background = [linear(bg.r), linear(bg.g), linear(bg.b)];
        if background != self.background {
            self.background = background;
            if let Some(home) = self.home.as_mut() {
                home.background = background;
            }
            self.change(cx, |v| v.background = background);
        }
        // Follow the layout size.
        if let (Some((w, h)), Some(view)) = (self.pixel_size(), self.view)
            && (view.width, view.height) != (w, h)
        {
            self.change(cx, |v| {
                v.width = w;
                v.height = h;
            });
        }
        let area = self.area.clone();
        let picture = self.frame.clone();
        let stage = div()
            .id("model-view-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .bg(bg)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.mouse_down(MouseButton::Left, e, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.mouse_down(MouseButton::Right, e, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.mouse_down(MouseButton::Middle, e, cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.mouse_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| this.wheel(e, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let first = area.get().is_none();
                        area.set(Some((bounds, window.scale_factor())));
                        if let Some(picture) = picture {
                            let _ =
                                window.paint_image(bounds, Corners::default(), picture, 0, false);
                        }
                        if first {
                            window.refresh();
                        }
                    },
                )
                .size_full(),
            );
        let message = match &self.load {
            Load::Loading => Some("Opening the model\u{2026}".to_string()),
            Load::Failed(e) => Some(e.clone()),
            Load::Ready => None,
        };
        let stage = stage.children(message.map(|m| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(m)
        }));
        let ready = matches!(self.load, Load::Ready);
        let true_material = self.view.is_some_and(|v| v.true_material);
        let light = hdri::BUILT_IN[self.light].1;
        let controls = ready.then(|| {
            div()
                .absolute()
                .top(px(SPACE_SM))
                .right(px(SPACE_SM))
                .flex()
                .gap(px(SPACE_XS))
                .child(
                    toggle("model-true-material", "True material", true_material, &theme)
                        .tooltip(bhippi_ui::kit::tooltip(
                            "Show the file's own shine (metal, gloss)",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.change(cx, |v| v.true_material = !v.true_material);
                            cx.notify();
                        })),
                )
                .child(
                    toggle("model-light", light, false, &theme)
                        .tooltip(bhippi_ui::kit::tooltip("Change the studio light"))
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_light(cx))),
                )
        });
        let footer = self.details().map(|d| {
            div()
                .flex_none()
                .px(px(SPACE_SM))
                .py(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(d)
                .children(
                    self.warnings
                        .first()
                        .map(|w| div().text_color(theme.text_muted).child(format!("Note: {w}"))),
                )
        });
        div().size_full().flex().flex_col().child(stage.children(controls)).children(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_sizes_read_well() {
        assert_eq!(group(1234567), "1,234,567");
        assert_eq!(group(12), "12");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
    }
}
