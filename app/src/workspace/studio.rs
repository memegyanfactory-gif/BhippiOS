//! Model mode and Paint mode (engine plan G3.13): one asset of the game,
//! turned with the mouse, its faces picked by clicking, edited with tools
//! that write the same command lists agents write (`bhippi_game::studio`).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use bhippi_engine::world::EngineError;
use bhippi_game::studio::{self, Facts, Look, Marks, Stamp, Studio, View};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::tooltip;
use bhippi_ui::theme::{
    RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    Bounds, Context, Corners, Div, Entity, EventEmitter, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage,
    ScrollWheelEvent, Window, canvas, div, prelude::*, px,
};

use super::game_pane::{button, card, divider, fact, menu_row, own_presses};

/// The asset opened first in a project that has none.
const FIRST: &str = "workpiece";
/// The steps tools work by, in metres.
const AMOUNTS: [f32; 8] = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0];
/// The largest side the view is drawn at.
const MOST: f32 = 1400.;
/// How often the lists are looked at for an agent's edits.
const WATCH: std::time::Duration = std::time::Duration::from_millis(800);
/// How far the mouse moves before a press is a turn, not a click.
const SLOP: f32 = 4.;

/// Solids to add: each stands on the ground, in the middle or beside what
/// is there (`beside`).
const SOLIDS: [(&str, Icon, &str, &str); 3] = [
    ("add-box", Icon::Cube, "Add a block", "box position=[0, 0, 0.5] size=[1, 1, 1]"),
    (
        "add-cylinder",
        Icon::Cylinder,
        "Add a cylinder",
        "cylinder position=[0, 0, 0.5] radius=0.5 depth=1 segments=32",
    ),
    (
        "add-sphere",
        Icon::Sphere,
        "Add a ball",
        "sphere position=[0, 0, 0.5] radius=0.5 segments=24 rings=12",
    ),
];

/// Fill colours: name, colour, roughness.
const FILLS: [(&str, [f32; 3], f32); 6] = [
    ("clay", [0.70, 0.30, 0.18], 0.7),
    ("sand", [0.80, 0.70, 0.50], 0.8),
    ("leaf", [0.28, 0.50, 0.22], 0.6),
    ("sky", [0.18, 0.42, 0.72], 0.45),
    ("chalk", [0.88, 0.87, 0.84], 0.65),
    ("coal", [0.10, 0.10, 0.11], 0.55),
];

/// The starter smart materials (`material_apply`).
const MATERIALS: [(&str, &str); 6] = [
    ("painted_metal_worn", "Worn painted metal"),
    ("rusty_iron", "Rusty iron"),
    ("worn_plastic", "Worn plastic"),
    ("dusty_stone", "Dusty stone"),
    ("polished_gold", "Polished gold"),
    ("rubber", "Rubber"),
];

/// Where the stage was last laid out, and the window's scale.
type Area = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// The user went back to the scene.
pub struct StudioClosed;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Assets,
    Materials,
}

struct Press {
    at: Point<Pixels>,
    look: Look,
    turning: bool,
    adding: bool,
    double: bool,
}

pub struct StudioView {
    root: PathBuf,
    studio: Option<Arc<Studio>>,
    paint: bool,
    look: Look,
    edges: bool,
    selected: Vec<u32>,
    facts: Facts,
    /// The lists as last read; another stamp means an agent wrote them.
    stamp: Stamp,
    view: Option<Arc<View>>,
    picture: Option<Arc<RenderImage>>,
    /// Pictures no longer shown, still in the window's atlas.
    stale: Vec<Arc<RenderImage>>,
    /// The stage, and the window's scale.
    area: Area,
    /// The side last asked for, in pixels.
    asked: u32,
    drawing: bool,
    /// Something changed while a picture was being drawn.
    again: bool,
    editing: bool,
    error: Option<String>,
    /// Which of `AMOUNTS`.
    amount: usize,
    /// The theme's background and accent, as last drawn with.
    colours: (gpui::Rgba, gpui::Rgba),
    press: Option<Press>,
    menu: Option<Menu>,
    command: Entity<TextInput>,
    new_name: Entity<TextInput>,
    focus: FocusHandle,
}

impl EventEmitter<StudioClosed> for StudioView {}

fn placeholder(paint: bool) -> &'static str {
    if paint {
        "Any command: layer_set layer=clay opacity=0.5"
    } else {
        "Any command: box position=[0, 0, 2] size=[1, 1, 1]"
    }
}

fn line_input(hint: &'static str, cx: &mut Context<StudioView>) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(cx);
        input.set_placeholder(hint, cx);
        input.set_max_lines(1, cx);
        input
    })
}

impl StudioView {
    pub fn new(root: PathBuf, paint: bool, cx: &mut Context<Self>) -> Self {
        let command = line_input(placeholder(paint), cx);
        cx.subscribe(&command, |this, _, event, cx| {
            if let TextInputEvent::Submit(text) = event {
                let text = text.trim().to_string();
                if !text.is_empty() {
                    this.run(vec![text], cx);
                }
            }
        })
        .detach();
        let new_name = line_input("Name of a new asset", cx);
        cx.subscribe(&new_name, |this, input, event, cx| {
            if let TextInputEvent::Submit(text) = event
                && let Some(name) = studio::file_name(text)
            {
                input.update(cx, |input, cx| input.clear(cx));
                this.open(&name, cx);
            }
        })
        .detach();
        let first = studio::assets(&root).into_iter().next().unwrap_or_else(|| FIRST.into());
        let mut this = Self {
            root,
            studio: None,
            paint,
            look: Look::default(),
            edges: true,
            selected: Vec::new(),
            facts: Facts::default(),
            stamp: Stamp::default(),
            view: None,
            picture: None,
            stale: Vec::new(),
            area: Rc::new(Cell::new(None)),
            asked: 0,
            drawing: false,
            again: false,
            editing: false,
            error: None,
            amount: 4,
            colours: Default::default(),
            press: None,
            menu: None,
            command,
            new_name,
            focus: cx.focus_handle(),
        };
        this.open(&first, cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH).await;
                let Ok(studio) = this.read_with(cx, |this, _| this.studio.clone()) else { break };
                let Some(studio) = studio else { continue };
                let asked = studio.clone();
                let stamp = cx.background_spawn(async move { asked.stamp() }).await;
                let seen = this.update(cx, |this, cx| this.written(&studio, stamp, cx));
                if seen.is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// Opens another asset, or a new one.
    fn open(&mut self, name: &str, cx: &mut Context<Self>) {
        self.menu = None;
        self.selected.clear();
        self.error = None;
        match Studio::open(&self.root, name) {
            Ok(s) => self.studio = Some(Arc::new(s)),
            Err(e) => self.error = Some(e.message),
        }
        self.reload(cx);
    }

    /// The lists on disk are these now: an agent's edit is shown, and the
    /// faces chosen before it may not be there any more.
    fn written(&mut self, studio: &Arc<Studio>, stamp: Stamp, cx: &mut Context<Self>) {
        let open = self.studio.as_ref().is_some_and(|s| Arc::ptr_eq(s, studio));
        if open && !self.editing && self.press.is_none() && stamp != self.stamp {
            self.selected.clear();
            self.reload(cx);
        }
    }

    /// Reads the facts and draws, with no edit.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.job(|_| Ok(()), |_, (), _| {}, cx);
    }

    /// The smoke run: a block with a face chosen, or a material on it.
    pub fn demo(&mut self, paint: bool, cx: &mut Context<Self>) {
        // The first look at the asset may still be going on.
        self.editing = false;
        self.job(
            move |s| {
                if s.facts()?.faces == 0 {
                    s.run(false, &[SOLIDS[0].3.to_string()])?;
                    s.run(false, &["inset faces=[2] fraction=0.3".into()])?;
                }
                if paint {
                    s.run(true, &[fill("clay", FILLS[0].1, FILLS[0].2)])?;
                    s.run(true, &["material_apply name=painted_metal_worn".into()])?;
                }
                s.face_ids()
            },
            move |this, faces, _| {
                if !paint {
                    // The one that was inset, at the front.
                    this.selected = faces.into_iter().filter(|f| *f == 2).collect();
                }
            },
            cx,
        );
    }

    /// The pictures held, for the window to let go of.
    pub fn take_pictures(&mut self) -> Vec<Arc<RenderImage>> {
        self.stale.extend(self.picture.take());
        std::mem::take(&mut self.stale)
    }

    /// Work on the asset off the UI thread, one piece at a time; then the
    /// facts and the picture follow.
    fn job<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Studio) -> Result<T, EngineError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(studio) = self.studio.clone() else { return };
        if self.editing {
            return;
        }
        self.editing = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asked = studio.clone();
            let (result, stamp, facts) = cx
                .background_spawn(async move {
                    let result = work(&studio);
                    // Before the facts: what is written after it is new.
                    let stamp = studio.stamp();
                    (result, stamp, studio.facts())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.editing = false;
                // Another asset was opened meanwhile.
                if !this.studio.as_ref().is_some_and(|s| Arc::ptr_eq(s, &asked)) {
                    return this.reload(cx);
                }
                this.stamp = stamp;
                match facts {
                    Ok(f) => this.facts = f,
                    Err(e) => this.error = Some(e.message),
                }
                match result {
                    Ok(v) => done(this, v, cx),
                    Err(e) => this.error = Some(e.message),
                }
                this.redraw(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs commands of the mode in front. A typed one leaves the box when
    /// it ran; refused, it stays to be put right.
    fn run(&mut self, commands: Vec<String>, cx: &mut Context<Self>) {
        let paint = self.paint;
        // These keep every face's id; after the others the numbers are new.
        let keeps = paint
            || commands.iter().all(|c| {
                ["move_faces", "turn_faces", "scale_faces"].iter().any(|k| c.starts_with(k))
            });
        let typed = commands.first().cloned().unwrap_or_default();
        self.job(
            move |s| s.run(paint, &commands),
            move |this, (), cx| {
                if !keeps {
                    this.selected.clear();
                }
                this.command.update(cx, |input, cx| {
                    if input.text().trim() == typed {
                        input.clear(cx);
                    }
                });
            },
            cx,
        );
    }

    /// Adds a solid and chooses it, so the arrow keys move it.
    fn add(&mut self, command: &'static str, cx: &mut Context<Self>) {
        self.job(
            move |s| {
                let before = s.face_ids()?;
                s.run(false, &[beside(command, s.free_place()?)])?;
                Ok(s.face_ids()?.into_iter().filter(|f| !before.contains(f)).collect())
            },
            |this, new: Vec<u32>, _| this.selected = new,
            cx,
        );
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let paint = self.paint;
        self.job(move |s| s.undo(paint), |this, (), _| this.selected.clear(), cx);
    }

    fn on_faces(&mut self, command: &str, rest: String, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.run(vec![format!("{command} faces={:?} {rest}", self.selected)], cx);
        }
    }

    fn metres(&self) -> f32 {
        AMOUNTS[self.amount]
    }

    fn move_by(&mut self, by: [f32; 3], cx: &mut Context<Self>) {
        let by = by.map(|v| v * self.metres());
        self.on_faces("move_faces", format!("by={by:?}"), cx);
    }

    fn bevel(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        let (faces, width) = (self.selected.clone(), self.metres());
        self.job(
            move |s| {
                let edges = s.outline(&faces)?;
                s.run(false, &[format!("bevel edges={edges:?} width={width}")])
            },
            |this, (), _| this.selected.clear(),
            cx,
        );
    }

    fn remove_faces(&mut self, cx: &mut Context<Self>) {
        self.on_faces("remove_faces", String::new(), cx);
    }

    fn set_mode(&mut self, paint: bool, cx: &mut Context<Self>) {
        self.paint = paint;
        self.menu = None;
        self.error = None;
        self.command.update(cx, |input, cx| {
            input.clear(cx);
            input.set_placeholder(placeholder(paint), cx);
        });
        self.redraw(cx);
        cx.notify();
    }

    /// A layer name that is not taken.
    fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.facts.layers.iter().any(|l| l.name == n);
        if !taken(base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base}_{i}")).find(|n| !taken(n)).unwrap_or_default()
    }

    /// The side of the picture the stage has room for.
    fn side(&self) -> Option<u32> {
        let (bounds, scale) = self.area.get()?;
        let side = f32::from(bounds.size.width.min(bounds.size.height)) * scale;
        (side >= 16.).then_some(side.min(MOST) as u32)
    }

    /// Draws the view again, off the UI thread; asked for while one is being
    /// drawn, once more after it.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        let (Some(studio), Some(side)) = (self.studio.clone(), self.side()) else { return };
        self.asked = side;
        if self.drawing {
            self.again = true;
            return;
        }
        self.drawing = true;
        self.again = false;
        // While turning, half the size keeps up with the hand.
        let turning = self.press.as_ref().is_some_and(|p| p.turning);
        let size = if turning { (side / 2).max(16) } else { side };
        let (bg, accent) = self.colours;
        let look = Look { background: [bg.r, bg.g, bg.b], ..self.look };
        let marks = Marks {
            edges: self.edges && !self.paint,
            selected: if self.paint { Vec::new() } else { self.selected.clone() },
            colour: [accent.r, accent.g, accent.b],
        };
        cx.spawn(async move |this, cx| {
            let drawn = cx
                .background_spawn(async move {
                    let view = studio.draw(size, &look, &marks)?;
                    Ok::<_, EngineError>(view.map(|view| {
                        let mut bgra = view.image.clone();
                        bgra.pixels_mut().for_each(|p| p.0.swap(0, 2));
                        clear_rim(&mut bgra);
                        let frame = RenderImage::new(vec![image::Frame::new(bgra)]);
                        (Arc::new(view), Arc::new(frame))
                    }))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.drawing = false;
                this.stale.extend(this.picture.take());
                this.view = None;
                match drawn {
                    Ok(Some((view, picture))) => {
                        this.view = Some(view);
                        this.picture = Some(picture);
                    }
                    Ok(None) => {}
                    Err(e) => this.error = Some(e.message),
                }
                if this.again {
                    this.redraw(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ----- the mouse and the keys -----

    fn face_under(&self, at: Point<Pixels>) -> Option<u32> {
        let (bounds, _) = self.area.get()?;
        let square = square(bounds);
        let part = |v: Pixels, from: Pixels, of: Pixels| f32::from(v - from) / f32::from(of);
        self.view.as_ref()?.face_at(
            part(at.x, square.origin.x, square.size.width),
            part(at.y, square.origin.y, square.size.height),
        )
    }

    fn pressed(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        self.menu = None;
        self.press = Some(Press {
            at: e.position,
            look: self.look,
            turning: false,
            adding: e.modifiers.shift,
            double: e.click_count == 2,
        });
        cx.notify();
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.press.is_some() && e.pressed_button != Some(MouseButton::Left) {
            // Let go outside the window.
            return self.released(None, cx);
        }
        let Some(press) = self.press.as_mut() else { return };
        let (dx, dy) = (f32::from(e.position.x - press.at.x), f32::from(e.position.y - press.at.y));
        press.turning |= dx.hypot(dy) > SLOP;
        if press.turning {
            self.look.yaw = press.look.yaw - dx * 0.4;
            self.look.pitch = (press.look.pitch + dy * 0.4).clamp(-89., 89.);
            self.redraw(cx);
        }
    }

    fn released(&mut self, e: Option<&MouseUpEvent>, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        let click = e.filter(|_| !press.turning && !self.paint && !self.editing);
        if let Some(e) = click {
            match (self.face_under(e.position), press.double) {
                (Some(f), true) => {
                    // It may have to read the asset again first.
                    self.job(move |s| s.part_of(f), |this, part, _| this.selected = part, cx);
                }
                (Some(f), _) if press.adding => match self.selected.iter().position(|s| *s == f) {
                    Some(i) => {
                        self.selected.remove(i);
                    }
                    None => self.selected.push(f),
                },
                (Some(f), _) => self.selected = vec![f],
                (None, _) if !press.adding => self.selected.clear(),
                _ => {}
            }
        }
        if press.turning || click.is_some() {
            self.redraw(cx);
        }
        cx.notify();
    }

    fn zoomed(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let lines = f32::from(e.delta.pixel_delta(px(20.)).y) / 20.;
        self.look.distance = (self.look.distance * 0.92f32.powf(lines)).clamp(1.6, 12.);
        self.redraw(cx);
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        if e.keystroke.modifiers.control && key == "z" {
            return self.undo(cx);
        }
        if self.paint {
            return;
        }
        match key {
            "escape" => {
                self.selected.clear();
                self.redraw(cx);
                cx.notify();
            }
            "left" => self.move_by([-1., 0., 0.], cx),
            "right" => self.move_by([1., 0., 0.], cx),
            "up" => self.move_by([0., 1., 0.], cx),
            "down" => self.move_by([0., -1., 0.], cx),
            "pageup" => self.move_by([0., 0., 1.], cx),
            "pagedown" => self.move_by([0., 0., -1.], cx),
            "delete" => self.remove_faces(cx),
            _ => {}
        }
    }

    // ----- what is drawn -----

    fn top(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let name = self.studio.as_ref().map_or_else(String::new, |s| s.name().to_string());
        let hover = theme.bg_hover;
        let picker = card(theme).p(px(SPACE_XS)).min_w_0().child(
            div()
                .id("studio-asset")
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .h(px(28.))
                .px(px(SPACE_XS))
                .max_w(px(200.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .text_size(px(TEXT_UI))
                .child(icon(Icon::Cube).size(px(14.)).text_color(theme.text_muted))
                .child(div().min_w_0().truncate().child(name))
                .child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_muted))
                .tooltip(tooltip("Open another asset or start a new one"))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Assets, cx))),
        );
        let mode = card(theme)
            .flex()
            .p(px(SPACE_XS))
            .gap(px(2.))
            .child(
                button("studio-model", Icon::Wireframe, !self.paint, theme)
                    .tooltip(tooltip("Model mode"))
                    .on_click(cx.listener(|this, _, _, cx| this.set_mode(false, cx))),
            )
            .child(
                button("studio-paint", Icon::Palette, self.paint, theme)
                    .tooltip(tooltip("Paint mode"))
                    .on_click(cx.listener(|this, _, _, cx| this.set_mode(true, cx))),
            );
        let leave = card(theme).p(px(SPACE_XS)).child(
            button("studio-close", Icon::Close, false, theme)
                .tooltip(tooltip("Back to the scene"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(StudioClosed))),
        );
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .child(picker)
            .child(mode)
            .child(div().flex_1())
            .when(self.editing, |d| {
                d.child(icon(Icon::Loader).size(px(14.)).text_color(theme.text_muted))
            })
            .child(leave)
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        cx.notify();
    }

    /// A tool for the chosen faces: faint, and saying so, without any.
    fn face_tool(
        &self,
        (id, glyph, tip): (&'static str, Icon, String),
        theme: &Theme,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<Div> {
        let ready = !self.selected.is_empty();
        button(id, glyph, false, theme)
            .when(!ready, |b| b.opacity(0.4))
            .tooltip(tooltip(if ready { tip } else { format!("{tip}: click a face first") }))
            .on_click(cx.listener(move |this, _, _, cx| act(this, cx)))
    }

    fn model_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut solids = group(theme);
        for (id, glyph, tip, command) in SOLIDS {
            solids = solids.child(
                button(id, glyph, false, theme)
                    .tooltip(tooltip(tip))
                    .on_click(cx.listener(move |this, _, _, cx| this.add(command, cx))),
            );
        }
        solids = solids.child(divider(theme));
        for (id, glyph, tip, command) in [
            ("union", Icon::Union, "Join overlapping parts into one solid", "union"),
            (
                "mirror",
                Icon::Mirror,
                "Add the mirror image, left to right",
                "mirror axis=x merge=0.001",
            ),
            ("smooth", Icon::Smooth, "Smooth the whole shape once", "subdivide levels=1"),
        ] {
            solids =
                solids.child(button(id, glyph, false, theme).tooltip(tooltip(tip)).on_click(
                    cx.listener(move |this, _, _, cx| this.run(vec![command.into()], cx)),
                ));
        }
        let by = self.metres();
        let faces = group(theme)
            .child(self.face_tool(
                ("extrude", Icon::Extrude, format!("Extrude by {by} m")),
                theme,
                cx,
                |this, cx| this.on_faces("extrude", format!("distance={}", this.metres()), cx),
            ))
            .child(self.face_tool(("inset", Icon::Inset, "Inset".into()), theme, cx, |this, cx| {
                this.on_faces("inset", "fraction=0.25".into(), cx)
            }))
            .child(self.face_tool(
                ("bevel", Icon::Bevel, format!("Bevel the edges round it by {by} m")),
                theme,
                cx,
                Self::bevel,
            ))
            .child(self.face_tool(
                (
                    "raise",
                    Icon::ArrowUp,
                    format!("Raise by {by} m (Page Up; arrows move sideways)"),
                ),
                theme,
                cx,
                |this, cx| this.move_by([0., 0., 1.], cx),
            ))
            .child(self.face_tool(
                ("lower", Icon::ArrowDown, format!("Lower by {by} m (Page Down)")),
                theme,
                cx,
                |this, cx| this.move_by([0., 0., -1.], cx),
            ))
            .child(self.face_tool(
                ("delete", Icon::Trash, "Delete the faces (Delete)".into()),
                theme,
                cx,
                Self::remove_faces,
            ))
            .child(divider(theme))
            .child(
                button("less", Icon::ChevronLeft, false, theme)
                    .tooltip(tooltip("Smaller steps"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.amount = this.amount.saturating_sub(1);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .w(px(42.))
                    .flex()
                    .justify_center()
                    .text_size(px(TEXT_META))
                    .child(format!("{by} m")),
            )
            .child(
                button("more", Icon::ChevronRight, false, theme)
                    .tooltip(tooltip("Larger steps"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.amount = (this.amount + 1).min(AMOUNTS.len() - 1);
                        cx.notify();
                    })),
            );
        let rest = group(theme)
            .child(
                button("edges", Icon::Grid, self.edges, theme)
                    .tooltip(tooltip("Show the edges of the faces"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.edges = !this.edges;
                        this.redraw(cx);
                        cx.notify();
                    })),
            )
            .child(self.undo_button(theme, cx));
        self.tools(cx).child(solids).child(faces).child(rest)
    }

    /// The row of tools. A press there puts the keys in the stage, so the
    /// arrows move what a tool just made.
    fn tools(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_wrap().gap(px(SPACE_XS)).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, _| {
                window.focus(&this.focus);
                window.prevent_default();
            }),
        )
    }

    fn undo_button(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let steps = if self.paint { self.facts.paint_steps } else { self.facts.model_steps };
        button("undo", Icon::Undo, false, theme)
            .when(steps == 0, |b| b.opacity(0.4))
            .tooltip(tooltip("Undo (Ctrl+Z)"))
            .on_click(cx.listener(|this, _, _, cx| this.undo(cx)))
    }

    fn paint_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut maps = group(theme);
        for (id, glyph, on, tip, command) in [
            (
                "unwrap",
                Icon::Checker,
                self.facts.unwrapped,
                "Unwrap: lay the surface out flat for painting",
                "uv_unwrap resolution=512",
            ),
            (
                "bake",
                Icon::Flame,
                self.facts.baked,
                "Bake: find edges and corners, for wear and dirt",
                "bake",
            ),
        ] {
            maps =
                maps.child(button(id, glyph, on, theme).tooltip(tooltip(tip)).on_click(
                    cx.listener(move |this, _, _, cx| this.run(vec![command.into()], cx)),
                ));
        }
        let mut colours = group(theme).gap(px(SPACE_XS)).pl(px(SPACE_SM));
        for (name, c, rough) in FILLS {
            colours = colours.child(
                div()
                    .id(name)
                    .size(px(18.))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .bg(gpui::Rgba { r: c[0], g: c[1], b: c[2], a: 1. })
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .tooltip(tooltip(format!("Fill with {name}")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let line = fill(&this.free_name(name), c, rough);
                        this.run(vec![line], cx)
                    })),
            );
        }
        colours = colours.child(divider(theme)).child(
            button("materials", Icon::Sparkles, self.menu == Some(Menu::Materials), theme)
                .tooltip(tooltip("Put on a smart material"))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Materials, cx))),
        );
        let rest = group(theme).child(self.undo_button(theme, cx));
        self.tools(cx).child(maps).child(colours).child(rest)
    }

    fn menu(&self, menu: Menu, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().p(px(SPACE_XS)).min_w(px(210.));
        match menu {
            Menu::Assets => {
                let mut names = div()
                    .id("studio-assets-list")
                    .flex()
                    .flex_col()
                    .max_h(px(240.))
                    .overflow_y_scroll();
                let open = self.studio.as_ref().map(|s| s.name().to_string());
                for name in studio::assets(&self.root) {
                    let on = open.as_deref() == Some(name.as_str());
                    let id = gpui::SharedString::from(format!("asset-{name}"));
                    names = names.child(
                        menu_row(id, Icon::Cube, &name, on, theme)
                            .on_click(cx.listener(move |this, _, _, cx| this.open(&name, cx))),
                    );
                }
                list = list.child(names).child(
                    div()
                        .mt(px(SPACE_XS))
                        .h(px(30.))
                        .px(px(SPACE_SM))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.bg)
                        .text_size(px(TEXT_UI))
                        .child(icon(Icon::Plus).size(px(13.)).text_color(theme.text_muted))
                        .child(div().flex_1().min_w_0().child(self.new_name.clone())),
                );
            }
            Menu::Materials => {
                for (name, label) in MATERIALS {
                    list = list.child(menu_row(name, Icon::Palette, label, false, theme).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            let folder = this.free_name(name);
                            this.run(vec![format!("material_apply name={name} as={folder}")], cx)
                        }),
                    ));
                }
            }
        }
        own_presses(card(theme).id("studio-menu").child(list))
    }

    /// The layers, the top one first.
    fn layers(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .id("studio-layers")
            .flex()
            .flex_col()
            .p(px(SPACE_XS))
            .w(px(200.))
            .max_h(px(200.))
            .overflow_y_scroll()
            .child(
                div()
                    .px(px(SPACE_XS))
                    .pb(px(2.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("Layers"),
            );
        for (i, l) in self.facts.layers.iter().enumerate().rev() {
            let (shown, name, gone) = (l.visible, l.name.clone(), l.name.clone());
            let (eye, tip) = if shown { (Icon::Eye, "Hide") } else { (Icon::EyeOff, "Show") };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(SPACE_XS))
                    .text_size(px(TEXT_UI))
                    .when(!shown, |d| d.text_color(theme.text_muted))
                    .child(div().flex_1().min_w_0().truncate().child(l.name.clone()))
                    .child(
                        button(("layer-eye", i), eye, false, theme).tooltip(tooltip(tip)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let line = format!("layer_set layer={name} visible={}", !shown);
                                this.run(vec![line], cx)
                            }),
                        ),
                    )
                    .child(
                        button(("layer-trash", i), Icon::Trash, false, theme)
                            .tooltip(tooltip("Remove"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run(vec![format!("layer_remove layer={gone}")], cx)
                            })),
                    ),
            );
        }
        own_presses(card(theme).id("studio-layers-card").child(list))
    }

    fn stage(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (area, picture) = (self.area.clone(), self.picture.clone());
        let view = cx.entity_id();
        let empty = self.facts.faces == 0 && !self.editing && !self.drawing;
        let hint = if self.paint {
            "Model something first, then paint it"
        } else {
            "Add a block, a cylinder or a ball to start"
        };
        div()
            .id("studio-stage")
            .track_focus(&self.focus)
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.moved(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.released(Some(e), cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.released(None, cx)),
            )
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| this.zoomed(e, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.key(e, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let now = Some((bounds, window.scale_factor()));
                        if area.replace(now) != now {
                            // A refresh asked for while painting is ignored.
                            window.on_next_frame(move |_, cx| cx.notify(view));
                        }
                        if let Some(picture) = picture {
                            let at = square(bounds);
                            let _ = window.paint_image(at, Corners::all(px(0.)), picture, 0, false);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when(empty, |d| {
                d.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        card(theme)
                            .flex()
                            .items_center()
                            .gap(px(SPACE_SM))
                            .px(px(SPACE_MD))
                            .py(px(SPACE_SM))
                            .text_size(px(TEXT_UI))
                            .text_color(theme.text_muted)
                            .child(icon(Icon::Cube).size(px(14.)).text_color(theme.text_muted))
                            .child(hint),
                    ),
                )
            })
            .when(self.paint && !self.facts.layers.is_empty(), |d| {
                d.child(div().absolute().left_0().bottom_0().child(self.layers(theme, cx)))
            })
    }

    fn bottom(&self, theme: &Theme) -> Div {
        let f = &self.facts;
        let [w, h, d] = f.size_m;
        let pair = |label, value| fact(label, value, theme).gap(px(SPACE_XS));
        let mut facts = div().flex().flex_wrap().gap_x(px(SPACE_MD)).gap_y(px(2.)).px(px(SPACE_XS));
        if f.faces > 0 {
            facts = facts
                .child(pair("Size", format!("{w:.2} × {h:.2} × {d:.2} m")))
                .child(pair("Faces", f.faces.to_string()));
            if !self.paint && !self.selected.is_empty() {
                facts = facts.child(pair("Chosen", self.selected.len().to_string()));
            }
        }
        // A refusal first; else what the checks found.
        let message = match (&self.error, f.problems.as_slice()) {
            (Some(e), _) => Some((e.clone(), theme.danger)),
            (None, []) => None,
            (None, [one]) => Some((one.clone(), theme.text_muted)),
            (None, [one, more @ ..]) => {
                Some((format!("{one} (and {} more)", more.len()), theme.text_muted))
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .child(facts)
            .when_some(message, |d, (text, colour)| {
                d.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(SPACE_XS))
                        .px(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(colour)
                        .child(
                            icon(Icon::AlertTriangle).mt(px(2.)).size(px(12.)).text_color(colour),
                        )
                        .child(div().flex_1().min_w_0().child(text)),
                )
            })
            .child(
                card(theme)
                    .h(px(32.))
                    .px(px(SPACE_SM))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .child(icon(Icon::Terminal).size(px(13.)).text_color(theme.text_muted))
                    .child(
                        div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(self.command.clone()),
                    ),
            )
    }
}

/// The picture's place: the largest square in the middle of the stage.
fn square(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let side = bounds.size.width.min(bounds.size.height);
    let origin = gpui::point(
        bounds.origin.x + (bounds.size.width - side) / 2.,
        bounds.origin.y + (bounds.size.height - side) / 2.,
    );
    Bounds::new(origin, gpui::size(side, side))
}

/// Makes the outermost pixels clear: drawn larger while turning, they would
/// mix with what lies beside the picture in the atlas and show as a line.
fn clear_rim(picture: &mut image::RgbaImage) {
    let (w, h) = picture.dimensions();
    for (x, y, p) in picture.enumerate_pixels_mut() {
        if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
            p.0[3] = 0;
        }
    }
}

/// One of `SOLIDS` at `x` instead of the middle.
fn beside(command: &str, x: f32) -> String {
    command.replacen("position=[0,", &format!("position=[{x},"), 1)
}

fn fill(name: &str, c: [f32; 3], rough: f32) -> String {
    format!("layer_add_fill name={name} base_color={c:?} roughness={rough} metallic=0")
}

fn group(theme: &Theme) -> Div {
    card(theme).flex().items_center().p(px(SPACE_XS)).gap(px(2.))
}

impl Render for StudioView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in std::mem::take(&mut self.stale) {
            cx.drop_image(old, Some(window));
        }
        let colours = (theme.bg, theme.accent);
        if self.colours != colours {
            self.colours = colours;
            self.redraw(cx);
        }
        // The stage was laid out at another size.
        if self.press.is_none() && self.side().is_some_and(|s| s != self.asked) {
            self.redraw(cx);
        }
        let tools =
            if self.paint { self.paint_tools(&theme, cx) } else { self.model_tools(&theme, cx) };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .p(px(SPACE_SM))
            .gap(px(SPACE_XS))
            .child(self.top(&theme, cx))
            .child(tools)
            // In a row of its own it grows to the width; all it holds floats.
            .child(div().flex_1().min_h_0().flex().child(self.stage(&theme, cx)))
            .child(self.bottom(&theme))
            .when_some(self.menu, |d, menu| {
                let top = if menu == Menu::Assets { 50. } else { 92. };
                d.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .left(px(SPACE_SM))
                        .child(self.menu(menu, &theme, cx)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_square_and_in_the_middle() {
        let b = Bounds::new(gpui::point(px(10.), px(20.)), gpui::size(px(300.), px(100.)));
        let s = square(b);
        assert_eq!((s.origin.x, s.origin.y, s.size.width), (px(110.), px(20.), px(100.)));
    }

    /// Every button's command is one the asset tools take.
    #[test]
    fn every_button_runs() {
        let root = std::env::temp_dir().join(format!("bhippi-studio-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for (id, _, _, command) in SOLIDS {
            let s = Studio::open(&root, id).unwrap();
            s.run(false, &[command.to_string()]).unwrap();
            assert!((s.facts().unwrap().size_m[1] - 1.).abs() < 0.01, "{id} is a metre high");
            // A second one stands clear of it.
            s.run(false, &[beside(command, s.free_place().unwrap())]).unwrap();
            assert!((s.facts().unwrap().size_m[0] - 2.2).abs() < 0.03, "{id} is beside it");
        }
        let s = Studio::open(&root, SOLIDS[0].0).unwrap();
        for (name, c, rough) in FILLS {
            s.run(true, &[fill(name, c, rough)]).unwrap();
        }
        for (name, _) in MATERIALS {
            s.run(true, &[format!("material_apply name={name} as={name}")]).unwrap();
        }
        assert_eq!(s.facts().unwrap().layers.len(), FILLS.len() + MATERIALS.len());
        let _ = std::fs::remove_dir_all(&root);
    }
}
