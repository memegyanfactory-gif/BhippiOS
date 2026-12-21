//! What floats on the picture of the Model editor: one bar on top, the
//! manipulators at the left, the tools for what is chosen below. A wide
//! editor has a side panel with the same tools by name instead.

use bhippi_game::studio::Mode;
use gpui::{DragMoveEvent, Stateful};

use super::super::splitter::{Edge, OVER, Span, grip};
use super::acts::at_hand;
use super::*;

/// From this size on it is laid out with a side panel, as the scene is.
const ROOM: (f32, f32) = (980., 540.);
pub(super) const SIDE: Span = Span { least: 200., most: 420., usual: 248. };
const SIDE_EDGE: Edge = Edge("edge-studio");
const BAR: f32 = 40.;
/// Below the picture's last line: the facts and the views' names.
pub(super) const LOW: f32 = 38.;

impl StudioView {
    fn wide(&self) -> bool {
        let (w, h) = self.room.get();
        w >= ROOM.0 && h >= ROOM.1
    }

    pub(super) fn toggle_typing(&mut self, cx: &mut Context<Self>) {
        self.typing ^= true;
        self.to_command = self.typing;
        if !self.typing {
            // The stage has the keys again.
            self.focused = false;
        }
        cx.notify();
    }

    /// Keeps the editor's size; crossing a step of the layout draws again.
    fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (room, view) = (self.room.clone(), cx.entity_id());
        canvas(
            move |b, window, _| {
                let now = (f32::from(b.size.width), f32::from(b.size.height));
                if room.replace(now) != now {
                    window.on_next_frame(move |_, cx| cx.notify(view));
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// Something over the picture. A press there leaves the keys with the
    /// picture.
    fn over_it(&self, what: Div, cx: &mut Context<Self>) -> Div {
        let what = what.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, _| {
                window.focus(&this.focus);
                window.prevent_default();
            }),
        );
        own_presses(div().child(what))
    }

    pub(super) fn laid_out(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let wide = self.wide();
        let stage = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .child(self.stage(theme, cx))
            .when(!wide, |d| {
                let bar = card(theme).child(self.bar(theme, cx));
                d.child(
                    self.over_it(bar, cx)
                        .absolute()
                        .top(px(SPACE_SM))
                        .left(px(SPACE_SM))
                        .right(px(SPACE_SM)),
                )
            })
            .when(!self.paint, |d| {
                let top = if wide { SPACE_SM } else { SPACE_SM * 2. + BAR };
                d.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .left(px(SPACE_SM))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(SPACE_XS))
                        .child(self.over_it(self.rail(theme, cx), cx))
                        .child(self.over_it(self.adder(theme, cx), cx)),
                )
            })
            .when(self.paint && !wide && !self.facts.layers.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(SPACE_SM))
                        .top(px(SPACE_SM * 2. + BAR))
                        .child(self.layers(theme, cx)),
                )
            })
            .when(!wide && !self.paint && self.stack_floating(), |d| {
                // Without the side panel the Modifiers panel floats at the
                // right (G4.26).
                d.child(
                    own_presses(
                        card(theme)
                            .id("stack-float")
                            .w(px(256.))
                            .max_h(px(460.))
                            .overflow_y_scroll()
                            .pt(px(SPACE_XS))
                            .child(self.modifiers_panel(theme, cx)),
                    )
                    .absolute()
                    .right(px(SPACE_SM))
                    .top(px(SPACE_SM * 2. + BAR)),
                )
            })
            .when(self.rig_open && !self.paint, |d| {
                let top = if wide { SPACE_SM } else { SPACE_SM * 2. + BAR };
                d.child(
                    own_presses(self.rig_panel(theme, cx)).absolute().left(px(50.)).top(px(top)),
                )
            })
            .children(self.notes(wide, theme))
            .child(self.facts_chip(theme, cx))
            .child(self.low(wide, theme, cx));
        let mut row = div().flex_1().min_h_0().w_full().flex().child(stage);
        if wide {
            row = row.child(if self.side_open {
                self.side(theme, cx).into_any_element()
            } else {
                self.strip(theme, cx).into_any_element()
            });
        }
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.measure(cx))
            .when(wide, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w_full()
                        .bg(theme.bg_raised)
                        .border_b_1()
                        .border_color(theme.border)
                        .child(self.bar(theme, cx)),
                )
            })
            .child(row)
            .when_some(self.menu, |d, menu| {
                let at = div().absolute();
                let at = match menu {
                    Menu::Assets => at.top(px(SPACE_SM * 2. + BAR)).left(px(SPACE_SM)),
                    Menu::Materials => at.bottom(px(LOW + BAR + SPACE_SM)).left_0().right_0(),
                };
                d.child(
                    at.flex()
                        .justify_center()
                        .when(menu == Menu::Assets, |d| d.justify_start())
                        .child(self.menu(menu, theme, cx)),
                )
            })
            .child(self.marking.clone())
    }

    // ---------------------------------------------------------- the bar

    fn bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let (w, _) = self.room.get();
        let wide = self.wide();
        let name = self.studio.as_ref().map_or_else(String::new, |s| s.name().to_string());
        let hover = theme.bg_hover;
        let picker = div()
            .id("studio-asset")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_XS))
            .h(px(30.))
            .px(px(6.))
            .max_w(px(if w < 520. { 110. } else { 200. }))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(self.menu == Some(Menu::Assets), |d| d.bg(theme.bg_active))
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_UI))
            .child(icon(Icon::Cube).flex_none().size(px(15.)).text_color(theme.text_muted))
            .when(w >= 400., |d| d.child(div().min_w_0().truncate().child(name)))
            .child(icon(Icon::ChevronDown).flex_none().size(px(12.)).text_color(theme.text_muted))
            .tooltip(tooltip("The model: open another, start a new one, shape or paint"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Assets, cx)));
        let steps = if self.paint { self.facts.paint_steps } else { self.facts.model_steps };
        let again = self.future.last().is_some_and(|f| f.paint == self.paint);
        let history = row()
            .child(
                button("undo", Icon::Undo, false, theme)
                    .when(steps == 0, |b| b.opacity(0.36))
                    .tooltip(tooltip("Undo (Z)"))
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
            )
            .child(
                button("redo", Icon::Redo, false, theme)
                    .when(!again, |b| b.opacity(0.36))
                    .tooltip(tooltip("Redo (Shift+Z)"))
                    .on_click(cx.listener(|this, _, _, cx| this.redo(cx))),
            );
        let modes = if self.paint { self.maps(theme, cx) } else { self.kinds(theme, cx) };
        let mut left = row().flex_1().min_w_0().child(picker);
        if w >= 620. {
            left = left
                .child(divider(theme))
                .child(
                    button("studio-model", Icon::Pencil, !self.paint, theme)
                        .tooltip(tooltip("Shape the model"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_mode(false, cx))),
                )
                .child(
                    button("studio-paint", Icon::Palette, self.paint, theme)
                        .tooltip(tooltip("Paint the model"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_mode(true, cx))),
                );
        }
        let mut right = row().flex_1().justify_end();
        if wide {
            left = left.child(divider(theme)).child(history);
            right = right.child(self.looks(theme, cx)).child(divider(theme));
        } else {
            right = right.child(history).child(divider(theme));
        }
        right = right
            .when(!self.paint, |d| {
                d.child(
                    button("studio-more", Icon::More, false, theme)
                        .tooltip(tooltip("Select, frame, mirror and more"))
                        .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                            let menu = this.more_menu();
                            this.open_menu(menu, e.position(), true, cx);
                        })),
                )
            })
            .child(
                button("studio-close", Icon::Close, false, theme)
                    .tooltip(tooltip("Back to the scene"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(StudioClosed))),
            );
        // Soft selection, symmetry, snapping and pivot (G4.24), with room.
        let moving = (!self.paint && w >= 760.)
            .then(|| row().child(divider(theme)).child(self.moving_bar(theme, cx)));
        div()
            .h(px(BAR - 2.))
            .px(px(3.))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .child(left)
            .child(modes)
            .children(moving)
            .child(right)
    }

    pub(super) fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        cx.notify();
    }

    /// A button for one of the tools; faint, and saying what it needs,
    /// while it cannot run.
    pub(super) fn tool_button(
        &self,
        id: &'static str,
        on: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let a = act(id).expect("a listed tool");
        let ready = self.usable(a);
        button(id, a.icon, on, theme)
            .when(!ready, |b| b.opacity(0.36))
            .tooltip(tooltip(tip(a, ready)))
            .on_click(cx.listener(move |this, _, _, cx| this.act(id, cx)))
    }

    /// What a click chooses: one control of four parts.
    fn kinds(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut parts = row()
            .gap(px(0.))
            .p(px(1.))
            .rounded(px(RADIUS_SM + 1.))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border);
        for (id, mode) in [
            ("mode-object", Mode::Object),
            ("mode-vertex", Mode::Vertex),
            ("mode-edge", Mode::Edge),
            ("mode-face", Mode::Face),
        ] {
            parts = parts
                .child(self.tool_button(id, self.mode == mode, theme, cx).size(px(26.)).w(px(30.)));
        }
        parts
    }

    /// How the view in front is drawn, the grid, and one view or four.
    fn looks(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let pane = &self.views[self.active];
        let mut looks = row();
        for (shading, glyph, label, key) in SHADINGS {
            looks = looks.child(
                button(("shade", shading as usize), glyph, pane.shading == shading, theme)
                    .tooltip(tooltip(format!("{label} ({key})")))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_shading(shading, cx))),
            );
        }
        looks
            .child(divider(theme))
            .child(
                button("wire-over", Icon::WireOnShaded, pane.wire, theme)
                    .tooltip(tooltip("Wireframe on shaded (Alt+5)"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_wire(cx))),
            )
            .child(
                button("grid", Icon::Checker, self.grid, theme)
                    .tooltip(tooltip("Grid"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_grid(cx))),
            )
            .child(
                button("four", Icon::QuadView, self.quad, theme)
                    .tooltip(tooltip("Four views (tap Space)"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_quad(cx))),
            )
    }

    // ------------------------------------------------------ at the left

    fn rail(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut column = card(theme).flex().flex_col().items_center().p(px(SPACE_XS)).gap(px(2.));
        for (tool, id, glyph, tip) in [
            (Tool::Select, "tool-select", Icon::SelectArrow, "Select (Q)"),
            (Tool::Move, "tool-move", Icon::Move, "Move (W)"),
            (Tool::Rotate, "tool-rotate", Icon::RotateObject, "Rotate (E)"),
            (Tool::Scale, "tool-scale", Icon::ScaleObject, "Scale (R)"),
        ] {
            let on = self.manip_tool == tool && !self.looping;
            column = column.child(
                button(id, glyph, on, theme)
                    .tooltip(tooltip(tip))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tool(tool, cx))),
            );
        }
        column = column.child(
            button("rig-toggle", Icon::Bone, self.rig_open, theme)
                .tooltip(tooltip("Skeleton and vertex weights"))
                .on_click(cx.listener(|this, _, _, cx| this.rig_action("rig-toggle", cx))),
        );
        if !self.wide() {
            column = column.child(
                button("stack-toggle", Icon::Layers, self.stack_floating(), theme)
                    .tooltip(tooltip("Modifiers"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_stack_float(cx))),
            );
        }
        let clear = self.views[self.active].is_clear();
        column.child(div().w(px(18.)).h(px(1.)).my(px(3.)).bg(theme.border)).child(
            button("through", Icon::SeeThrough, self.goes_through(self.active), theme)
                .tooltip(tooltip(if clear {
                    "Nothing is hidden in this shading: a rectangle takes everything"
                } else if self.through {
                    "Select through: a rectangle takes what is hidden too"
                } else {
                    "Select through is off: a rectangle takes only what is seen"
                }))
                .on_click(cx.listener(|this, _, _, cx| this.act("through", cx))),
        )
    }

    fn rig_panel(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let rig = self.model.as_ref().map(|m| &m.mesh().rig);
        let bones = rig.map_or(&[][..], |r| r.bones());
        let setup = rig.map(|r| r.setup());
        // The IK chain ending at the chosen bone, if any.
        let chain = setup.and_then(|s| s.chains.iter().find(|c| c.tip == self.bone_index));
        let pressed = |id: &str| match id {
            "rig-start" => self.joint_start.is_some(),
            "rig-ik" => chain.is_some_and(|c| c.ik),
            _ => false,
        };
        let btn = |id: &'static str, glyph, tip: &'static str| {
            button(id, glyph, pressed(id), theme)
                .tooltip(tooltip(tip))
                .on_click(cx.listener(move |this, _, _, cx| this.rig_action(id, cx)))
        };
        let fact = |name: &'static str, value: usize| {
            div()
                .flex_1()
                .flex()
                .justify_between()
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(name))
                .child(
                    div().text_size(px(TEXT_META)).text_color(theme.text).child(value.to_string()),
                )
        };
        let counts =
            setup.map_or([0; 3], |s| [s.chains.len(), s.constraints.len(), s.shapes.len()]);
        let label = |text: &'static str| {
            div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text)
        };
        let name = bones.get(self.bone_index).map_or("New skeleton", |b| b.name.as_str());
        let tab = self.rig_tab;
        let tabs = [
            (Icon::Bone, "Skeleton: add, move, name, mirror and remove bones"),
            (Icon::Bucket, "Vertex weights: bind and paint"),
            (Icon::IkChain, "Pose: drag bones in the view, IK, constraints"),
            (Icon::Layers, "Shape keys"),
        ];
        let mut bar = row().gap(px(2.));
        for (k, (glyph, tip)) in tabs.into_iter().enumerate() {
            bar = bar.child(
                button(("rig-tab", k), glyph, tab == k, theme).tooltip(tooltip(tip)).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.rig_tab = k;
                        cx.notify();
                    }),
                ),
            );
        }
        let rule = || div().h(px(1.)).bg(theme.border);
        let mut panel = card(theme)
            .w(px(202.))
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .p(px(SPACE_SM))
            .child(
                row()
                    .child(btn(
                        "rig-prev",
                        Icon::ChevronLeft,
                        "Previous bone (or click a bone in the view)",
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(TEXT_UI))
                            .text_color(theme.text)
                            .child(name.to_owned()),
                    )
                    .child(btn("rig-next", Icon::ChevronRight, "Next bone")),
            )
            .child(bar)
            .child(rule());
        panel = match tab {
            0 => panel
                .child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(TEXT_UI))
                                .child(self.bone_name.clone()),
                        )
                        .child(btn("rig-name", Icon::Pencil, "Rename the selected bone")),
                )
                .child(label(if self.joint_start.is_some() {
                    "Select the end, then press +"
                } else if bones.is_empty() {
                    "Select a start point, or build a humanoid"
                } else {
                    "Joints go to the selection's center"
                }))
                .child(
                    row()
                        .child(btn(
                            "rig-start",
                            Icon::PickVertex,
                            "Set start at selection center · click again to clear",
                        ))
                        .child(btn(
                            "rig-add",
                            Icon::Plus,
                            "Add bone to selection center from start or current tip · clears weights",
                        ))
                        .child(btn(
                            "rig-head",
                            Icon::ArrowDown,
                            "Move bone start to selection center · clears weights",
                        ))
                        .child(btn(
                            "rig-tail",
                            Icon::ArrowUp,
                            "Move bone tip to selection center · clears weights",
                        ))
                        .child(btn("rig-reflect", Icon::Mirror, "Mirror bone across X · clears weights"))
                        .child(btn(
                            "rig-remove",
                            Icon::Trash,
                            "Remove this bone · children move to its parent, weights too",
                        )),
                )
                .child(row().child(btn(
                    "rig-humanoid",
                    Icon::Humanoid,
                    "Humanoid rig sized to the model, with arm and leg IK · needs no bones yet",
                )).child(label("Humanoid rig"))),
            1 => panel
                .child(
                    row()
                        .child(btn(
                            "rig-bind",
                            Icon::SnapMagnet,
                            "Bind automatic weights · replaces painted weights",
                        ))
                        .child(btn(
                            "rig-paint",
                            Icon::Bucket,
                            "Add 25% influence to selected vertices, then normalize",
                        ))
                        .child(btn(
                            "rig-erase",
                            Icon::Eraser,
                            "Subtract 25% influence from selected vertices, then normalize",
                        ))
                        .child(btn("rig-smooth", Icon::Smooth, "Smooth selected weights"))
                        .child(btn("rig-mirror", Icon::Mirror, "Copy selected weights across X")),
                )
                .child(
                    row()
                        .child(label("0"))
                        .children([0x2143c5, 0x467dc4, 0x83db80, 0xd98f46, 0xf63a20].map(
                            |color| div().flex_1().h(px(5.)).rounded_sm().bg(gpui::rgb(color)),
                        ))
                        .child(label("1")),
                )
                .child(label("Colours show the chosen bone's weight")),
            2 => panel
                .child(label("Drag a bone to turn it; IK bones move the target"))
                .child(
                    row()
                        .child(btn(
                            "rig-ik",
                            Icon::IkChain,
                            if chain.is_some() {
                                "Switch this chain between IK and FK without a jump"
                            } else {
                                "Add an IK chain ending at this bone (two bones if it has a parent)"
                            },
                        ))
                        .child(btn(
                            "rig-target",
                            Icon::Target,
                            "Move the IK target to the selection center",
                        ))
                        .child(btn("rig-turn", Icon::RotateObject, "Turn the bone 15° about X (FK)"))
                        .child(btn("rig-rest", Icon::Rewind, "Put the bone back at rest"))
                        .child(btn("rig-unchain", Icon::Trash, "Remove this bone's IK chain (keeps the pose)")),
                )
                .child(rule())
                .children(self.rig_lists(2, theme, cx)),
            _ => panel.children(self.rig_lists(3, theme, cx)),
        };
        panel.child(rule()).child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    row()
                        .gap(px(SPACE_MD))
                        .child(fact("Bones", bones.len()))
                        .child(div().w(px(1.)).h(px(10.)).bg(theme.border))
                        .child(fact("IK chains", counts[0])),
                )
                .child(
                    row()
                        .gap(px(SPACE_MD))
                        .child(fact("Constraints", counts[1]))
                        .child(div().w(px(1.)).h(px(10.)).bg(theme.border))
                        .child(fact("Shape keys", counts[2])),
                ),
        )
    }

    /// The constraints on the chosen bone and the model's shape keys, each
    /// with what can be done to it (G5.2).
    fn rig_lists(&self, tab: usize, theme: &Theme, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(rig) = self.model.as_ref().map(|m| &m.mesh().rig) else { return Vec::new() };
        let bones = rig.bones();

        let label = |text: &'static str| {
            div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text)
        };
        let name_of = |i: usize| bones.get(i).map_or("?".to_string(), |b| b.name.clone());
        let line = |text: String, muted: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .gap(px(SPACE_XS))
                .child(div().truncate().text_size(px(TEXT_META)).text_color(theme.text).child(text))
                .child(
                    div()
                        .truncate()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(muted),
                )
        };
        let mut out = Vec::new();
        if tab == 2 && !bones.is_empty() {
            let act = |id: &'static str, glyph, tip: &'static str| {
                button(id, glyph, false, theme)
                    .tooltip(tooltip(tip))
                    .on_click(cx.listener(move |this, _, _, cx| this.rig_list_action(id, None, cx)))
            };
            let mut group = div()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .child(label("Constraints on this bone"))
                .child(
                    row()
                        .child(act("con-prev", Icon::ChevronLeft, "Previous source bone"))
                        .child(line("from".into(), name_of(self.bone_source)))
                        .child(act("con-next", Icon::ChevronRight, "Next source bone")),
                )
                .child(
                    row()
                        .child(act("con-rotation", Icon::Copy, "Copy the source bone's rotation"))
                        .child(act(
                            "con-location",
                            Icon::StandOn,
                            "Stand on the source bone's head",
                        ))
                        .child(act("con-look", Icon::Eye, "Point at the source bone's head"))
                        .child(act(
                            "con-limit",
                            Icon::Lock,
                            "Limit its own rotation to ±45° on each axis",
                        )),
                );
            for (k, c) in rig.setup().constraints.iter().enumerate() {
                if c.bone != self.bone_index {
                    continue;
                }
                let detail = match c.source() {
                    Some(src) => format!("{} · {}", c.kind().replace('_', " "), name_of(src)),
                    None => c.kind().replace('_', " "),
                };
                group = group.child(
                    row().child(line(c.name.clone(), detail)).child(
                        button(("con-remove", k), Icon::Trash, false, theme)
                            .tooltip(tooltip("Remove this constraint"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rig_list_action("con-remove", Some(k), cx)
                            })),
                    ),
                );
            }
            out.push(group);
        }
        if tab != 3 {
            return out;
        }
        let mut keys = div().flex().flex_col().gap(px(SPACE_XS)).child(
            row().child(div().flex_1().child(label("Choose a key, then move vertices"))).child(
                button("key-add", Icon::Plus, false, theme)
                    .tooltip(tooltip("Add a shape key; choose it to sculpt by moving vertices"))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.rig_list_action("key-add", None, cx)),
                    ),
            ),
        );
        for (k, key) in rig.setup().shapes.iter().enumerate() {
            let editing = self.shape_edit.as_deref() == Some(key.name.as_str());
            let small = |id: &'static str, glyph, on: bool, tip: &'static str| {
                button((id, k), glyph, on, theme).tooltip(tooltip(tip)).on_click(
                    cx.listener(move |this, _, _, cx| this.rig_list_action(id, Some(k), cx)),
                )
            };
            keys = keys.child(
                row()
                    .child(small(
                        "key-sculpt",
                        Icon::Pencil,
                        editing,
                        "Sculpt this key: vertex moves go into it",
                    ))
                    .child(line(key.name.clone(), format!("{:.1}", key.value)))
                    .child(small("key-less", Icon::ChevronLeft, false, "Less of it (−0.1)"))
                    .child(small("key-more", Icon::ChevronRight, false, "More of it (+0.1)"))
                    .child(small("key-remove", Icon::Trash, false, "Remove this shape key")),
            );
        }
        out.push(keys);
        out
    }

    /// The constraint and shape-key buttons.
    fn rig_list_action(&mut self, id: &str, at: Option<usize>, cx: &mut Context<Self>) {
        if self.editing {
            return self.say("Waiting for the previous edit", cx);
        }
        let Some(rig) = self.model.as_ref().map(|m| m.mesh().rig.clone()) else { return };
        let bones = rig.bones();
        let setup = rig.setup();
        let n = bones.len();
        let i = self.bone_index;
        let fresh = |stem: &str, taken: &dyn Fn(&str) -> bool| {
            (1..).map(|k| format!("{stem}_{k}")).find(|c| !taken(c)).unwrap()
        };
        let con = |stem: &str| fresh(stem, &|c| setup.constraints.iter().any(|x| x.name == c));
        let line = match id {
            "con-prev" | "con-next" if n > 0 => {
                self.bone_source =
                    (self.bone_source + if id == "con-prev" { n - 1 } else { 1 }) % n;
                return cx.notify();
            }
            "con-rotation" | "con-location" | "con-look" if self.bone_source == i => {
                return self.say("Choose another bone as the source", cx);
            }
            "con-rotation" => {
                format!("copy_rotation label={} bone={i} from={}", con("CopyRot"), self.bone_source)
            }
            "con-location" => {
                format!("copy_location label={} bone={i} from={}", con("CopyLoc"), self.bone_source)
            }
            "con-look" => {
                format!("look_at label={} bone={i} to={}", con("LookAt"), self.bone_source)
            }
            "con-limit" => format!(
                "limit_rotation label={} bone={i} min=[-45, -45, -45] max=[45, 45, 45]",
                con("Limit")
            ),
            "con-remove" => {
                let Some(c) = at.and_then(|k| setup.constraints.get(k)) else { return };
                format!("remove_constraint label={}", c.name)
            }
            "key-add" => {
                let name = fresh("Key", &|c| setup.shapes.iter().any(|x| x.name == c));
                self.shape_edit = Some(name.clone());
                format!("shape_key label={name} value=1")
            }
            "key-sculpt" => {
                let Some(key) = at.and_then(|k| setup.shapes.get(k)) else { return };
                let on = self.shape_edit.as_deref() != Some(key.name.as_str());
                self.shape_edit = on.then(|| key.name.clone());
                if on {
                    self.set_tool(Tool::Move, cx);
                    self.say("Move vertices to sculpt the key; choose it again to stop", cx);
                }
                return cx.notify();
            }
            "key-less" | "key-more" => {
                let Some(key) = at.and_then(|k| setup.shapes.get(k)) else { return };
                let step = if id == "key-less" { -0.1 } else { 0.1 };
                let value = ((key.value + step) * 10.).round() / 10.;
                format!("shape_key label={} value={}", key.name, value.clamp(-10., 10.))
            }
            "key-remove" => {
                let Some(key) = at.and_then(|k| setup.shapes.get(k)) else { return };
                if self.shape_edit.as_deref() == Some(key.name.as_str()) {
                    self.shape_edit = None;
                }
                format!("remove_shape_key label={}", key.name)
            }
            _ => return,
        };
        self.run_pose_lines(vec![line], cx);
    }

    pub(super) fn rig_action(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "rig-toggle" {
            self.rig_open = !self.rig_open;
            if self.rig_open {
                self.set_tool(Tool::Select, cx);
                self.set_kind(Mode::Vertex, cx);
            } else {
                self.remark(cx);
            }
            return;
        }
        if self.editing {
            return self.say("Waiting for the previous edit", cx);
        }
        if let Some(lines) = self.pose_lines(id, self.pivot.map(studio::modelling), cx) {
            if lines.is_empty() {
                return;
            }
            let chosen = self.chosen.clone();
            let before = self.facts.model_steps;
            let mode = self.mode;
            self.dial = None;
            return self.job(
                move |s| s.model_edit(0, &lines, &chosen, After::Same),
                move |this, done, _| {
                    let Some(chosen) = done else { return };
                    let steps = this.facts.model_steps.saturating_sub(before);
                    this.past.push(Past { steps, chosen, mode });
                    this.future.clear();
                },
                cx,
            );
        }
        let Some(model) = &self.model else { return self.say("Add a mesh first", cx) };
        let mesh = model.mesh();
        let bones = mesh.rig.bones();
        let n = bones.len();
        let i = self.bone_index;
        if matches!(id, "rig-prev" | "rig-next") && n > 0 {
            self.bone_index = (i + if id == "rig-prev" { n - 1 } else { 1 }) % n;
            self.bone_name.update(cx, |input, cx| input.clear(cx));
            self.joint_start = None;
            return self.remark(cx);
        }
        let point = self.pivot.map(studio::modelling);
        if id == "rig-start" {
            if self.joint_start.take().is_none() {
                let Some(p) = point else { return self.say("Select vertices for the start", cx) };
                self.joint_start = Some(p);
            }
            return cx.notify();
        }
        let name = self.bone_name.read(cx).text().trim().to_owned();
        if !name.is_empty() && !name.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) {
            return self.say("Use letters, digits, dots, underscores or hyphens", cx);
        }
        let mut lines = Vec::new();
        let append = matches!(id, "rig-add" | "rig-reflect");
        let label = if name.is_empty() {
            (n + 1..)
                .map(|k| format!("Bone_{k}"))
                .find(|candidate| !bones.iter().any(|b| b.name == *candidate))
                .unwrap()
        } else {
            name.clone()
        };
        let bone = bones.get(i);
        if id == "rig-add" {
            let Some(head) = self.joint_start.or_else(|| bone.map(|b| b.tail)) else {
                return self.say("Set the start point first", cx);
            };
            let Some(tail) = point else { return self.say("Select vertices for the end", cx) };
            let parent = if n == 0 { 0 } else { i + 1 };
            lines.push(format!(
                "bone index={n} label={label} parent={parent} head={head:?} tail={tail:?}"
            ));
        } else if let Some(b) = bone {
            let parent = b.parent.map_or(0, |p| p + 1);
            match id {
                "rig-name" | "rig-head" | "rig-tail" => {
                    let (mut head, mut tail, mut label) = (b.head, b.tail, b.name.clone());
                    if id == "rig-name" {
                        if name.is_empty() {
                            return self.say("Enter a bone name", cx);
                        }
                        label = name;
                    } else {
                        let Some(p) = point else {
                            return self.say("Select vertices to position the joint", cx);
                        };
                        if id == "rig-head" { head = p } else { tail = p }
                    }
                    lines.push(format!(
                        "bone index={i} label={label} parent={parent} head={head:?} tail={tail:?}"
                    ));
                }
                "rig-reflect" => {
                    let reflect = |[x, y, z]: [f32; 3]| [-x, y, z];
                    let parent = if let Some(p) = b.parent {
                        let Some(j) = bones.iter().position(|other| {
                            other.head == reflect(bones[p].head)
                                && other.tail == reflect(bones[p].tail)
                        }) else {
                            return self.say("Mirror the parent bone first", cx);
                        };
                        j + 1
                    } else {
                        0
                    };
                    lines.push(format!("mirror_bone index={i} label={label} parent={parent}"));
                }
                "rig-bind" => lines.push("bind_weights".into()),
                _ => {
                    let points = self.chosen.in_mode(self.mode).points(mesh);
                    if points.is_empty() {
                        return self.say("Select vertices to paint", cx);
                    }
                    let vertices = studio::listed(&points);
                    lines.push(match id {
                        "rig-paint" => {
                            format!("weight_paint vertices={vertices} index={i} delta=0.25")
                        }
                        "rig-erase" => {
                            format!("weight_paint vertices={vertices} index={i} delta=-0.25")
                        }
                        "rig-smooth" => format!("weight_smooth vertices={vertices}"),
                        "rig-mirror" => format!("weight_mirror vertices={vertices}"),
                        _ => return,
                    });
                }
            }
        } else {
            return self.say("Add a bone first", cx);
        }
        let chosen = self.chosen.clone();
        let before = self.facts.model_steps;
        let mode = self.mode;
        self.dial = None;
        let rename = id == "rig-name";
        self.job(
            move |s| s.model_edit(0, &lines, &chosen, After::Same),
            move |this, done, cx| {
                let Some(chosen) = done else { return };
                let steps = this.facts.model_steps.saturating_sub(before);
                this.past.push(Past { steps, chosen, mode });
                this.future.clear();
                if append {
                    this.bone_index = n;
                    this.joint_start = None;
                }
                if append || rename {
                    this.bone_name.update(cx, |input, cx| input.clear(cx));
                }
            },
            cx,
        );
    }

    /// The pose group's lines (G5.2): None when `id` is not one of its
    /// buttons, empty when it refused (and said why).
    fn pose_lines(
        &mut self,
        id: &str,
        point: Option<[f32; 3]>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<String>> {
        use bhippi_game::studio::geom::rig_pose::{IDENTITY, from_euler, mul, to_euler};
        if !matches!(
            id,
            "rig-humanoid"
                | "rig-ik"
                | "rig-target"
                | "rig-turn"
                | "rig-rest"
                | "rig-remove"
                | "rig-unchain"
        ) {
            return None;
        }
        let mesh = self.model.as_ref()?.mesh().clone();
        let rig = &mesh.rig;
        let bones = rig.bones();
        let refuse = |this: &mut Self, why: &'static str, cx: &mut Context<Self>| {
            this.say(why, cx);
            Some(Vec::new())
        };
        if id == "rig-humanoid" {
            if !bones.is_empty() {
                return refuse(self, "The humanoid rig needs a model without bones", cx);
            }
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in mesh.vertices() {
                let p = mesh.position(v).unwrap_or_default();
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let h = hi[2] - lo[2];
            if h.is_nan() || h <= 1e-4 {
                return refuse(self, "Add a body first", cx);
            }
            let joints = humanoid_joints(lo[2], h, hi[0].max(-lo[0]), (lo[1] + hi[1]) / 2.);
            let flat: Vec<String> = joints.iter().flatten().map(|x| x.to_string()).collect();
            return Some(vec![format!("humanoid joints=[{}]", flat.join(", "))]);
        }
        let i = self.bone_index;
        let Some(b) = bones.get(i) else { return refuse(self, "Add a bone first", cx) };
        let setup = rig.setup();
        let chain = setup.chains.iter().position(|c| c.tip == i);
        Some(match id {
            "rig-ik" => match chain {
                Some(k) => {
                    vec![format!("ik_switch index={k} ik={}", u8::from(!setup.chains[k].ik))]
                }
                None => {
                    let length = if b.parent.is_some() { 2 } else { 1 };
                    let root = b.parent.map_or(b.head, |p| bones[p].head);
                    let span = |a: [f32; 3], c: [f32; 3]| {
                        (0..3).map(|k| (a[k] - c[k]).powi(2)).sum::<f32>().sqrt()
                    };
                    let reach = span(root, b.head) + span(b.head, b.tail);
                    // Bend the way the joint already bends; straight bends back (+Y).
                    let axis = std::array::from_fn::<f32, 3, _>(|k| b.tail[k] - root[k]);
                    let rel = std::array::from_fn::<f32, 3, _>(|k| b.head[k] - root[k]);
                    let along = (0..3).map(|k| rel[k] * axis[k]).sum::<f32>()
                        / (0..3).map(|k| axis[k] * axis[k]).sum::<f32>().max(1e-12);
                    let side: [f32; 3] = std::array::from_fn(|k| rel[k] - axis[k] * along);
                    let l = span(side, [0.; 3]);
                    let dir = if l > 1e-5 { side.map(|x| x / l) } else { [0., 1., 0.] };
                    let pole: [f32; 3] = std::array::from_fn(|k| b.head[k] + dir[k] * reach);
                    let n = setup.chains.len();
                    vec![format!(
                        "ik_chain index={n} label=IK_{} tip={i} length={length} target={:?} pole={pole:?}",
                        b.name, b.tail
                    )]
                }
            },
            "rig-target" => {
                let Some(k) = chain else {
                    return refuse(self, "Add an IK chain to this bone first", cx);
                };
                let Some(p) = point else {
                    return refuse(self, "Select vertices for the target", cx);
                };
                vec![format!("ik_target index={k} target={p:?}")]
            }
            "rig-turn" => {
                let now = setup.local.get(i).copied().unwrap_or(IDENTITY);
                let turned = mul(from_euler([15., 0., 0.]), now);
                let e = to_euler(turned).map(|x| (x * 1e3).round() / 1e3);
                vec![format!("pose_bone index={i} rotation={e:?}")]
            }
            "rig-unchain" => {
                let Some(k) = chain else {
                    return refuse(self, "This bone ends no IK chain", cx);
                };
                vec![format!("remove_ik_chain index={k}")]
            }
            "rig-remove" => {
                let n = bones.len();
                if self.bone_index + 1 >= n {
                    self.bone_index = n.saturating_sub(2);
                }
                vec![format!("remove_bone index={i}")]
            }
            _ => vec![format!("pose_bone index={i} rotation=[0.0, 0.0, 0.0]")],
        })
    }

    fn adder(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        card(theme).p(px(SPACE_XS)).child(
            button("add-solid", Icon::Plus, false, theme)
                .tooltip(tooltip("Add a solid (Shift + right button)"))
                .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                    let menu = this.solids_menu();
                    this.open_menu(menu, e.position(), true, cx);
                })),
        )
    }

    // --------------------------------------------------------- messages

    fn notes(&self, wide: bool, theme: &Theme) -> Option<Div> {
        let mut notes = div()
            .absolute()
            .left(px(56.))
            .right(px(56.))
            .top(px(if wide { SPACE_SM } else { SPACE_SM * 2. + BAR }))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(SPACE_XS));
        // What a drag does now: snap, soft selection, symmetry (G4.24).
        let moving = self.moving_pill(theme);
        let mut any = moving.is_some();
        notes = notes.children(moving);
        let mut say = |d: Div, glyph: Option<Icon>, text: SharedString, colour: gpui::Rgba| {
            any = true;
            let note = pill(theme)
                .h_auto()
                .min_h(px(24.))
                .max_w_full()
                .py(px(3.))
                .text_color(colour)
                .children(glyph.map(|g| icon(g).flex_none().size(px(12.)).text_color(colour)))
                // Wraps between words, never letter by letter.
                .child(div().flex_shrink_0().max_w(px(320.)).whitespace_normal().child(text));
            d.child(note)
        };
        if self.looping {
            notes = say(notes, None, "Drag on an edge to cut a loop. Esc ends".into(), theme.text);
        }
        if self.welding {
            let text = "Drag a vertex onto the one to weld it to. Esc ends".into();
            notes = say(notes, Some(Icon::TargetWeld), text, theme.text);
        }
        if let Some((text, _)) = &self.note {
            notes = say(notes, Some(Icon::AlertTriangle), text.clone(), theme.text_muted);
        }
        if let Some(e) = &self.error {
            notes = say(notes, Some(Icon::AlertTriangle), e.clone().into(), theme.danger);
        }
        any.then_some(notes)
    }

    /// What the checks found, in one line.
    fn found(&self) -> Option<String> {
        let mut all = self.facts.problems.iter().chain(&self.problems);
        let first = all.next()?;
        let more = all.count();
        Some(if more == 0 { first.clone() } else { format!("{first} (and {more} more)") })
    }

    // ----------------------------------------------------------- below

    fn chosen_text(&self) -> Option<String> {
        let chosen = self.chosen.in_mode(self.mode);
        let parts: Vec<String> = [
            (chosen.vertices.len(), "vertex", "vertices"),
            (chosen.edges.len(), "edge", "edges"),
            (chosen.faces.len(), "face", "faces"),
        ]
        .into_iter()
        .filter(|p| p.0 > 0)
        .map(|(n, one, many)| format!("{n} {}", if n == 1 { one } else { many }))
        .collect();
        (!parts.is_empty() && !self.paint).then(|| parts.join(", "))
    }

    /// The smallest true thing to say: what is chosen, else how large it
    /// is; with room, all of it.
    fn facts_chip(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let f = &self.facts;
        let (w, _) = self.room.get();
        let panel = self.wide() && self.side_open;
        let [x, y, z] = f.size_m;
        let mut chip = pill(theme).overflow_hidden().whitespace_nowrap();
        let mut facts: Vec<(&str, String)> = Vec::new();
        let chosen = self.chosen_text();
        if let Some(text) = &chosen {
            facts.push(("", text.clone()));
        }
        // Two views side by side leave no room for more.
        let tight = w < if self.quad { 900. } else { 700. };
        if f.faces > 0 && (!tight || (chosen.is_none() && !self.quad)) {
            facts.push(("", format!("{x:.2} × {y:.2} × {z:.2} m")));
        }
        if f.faces > 0 && !tight {
            facts.push(("Faces", f.faces.to_string()));
            facts.push(("Vertices", f.vertices.to_string()));
        }
        // The side panel says it already.
        let some = !facts.is_empty() && !panel;
        for (i, (label, value)) in facts.into_iter().enumerate() {
            chip = chip.child(
                div()
                    .flex()
                    .gap(px(SPACE_XS))
                    .when(i > 0, |d| d.ml(px(SPACE_SM)))
                    .when(!label.is_empty(), |d| d.child(label.to_string()))
                    .child(
                        div()
                            .when(i == 0 && chosen.is_some(), |d| d.text_color(theme.text))
                            .child(value),
                    ),
            );
        }
        let hover = theme.bg_hover;
        div()
            .absolute()
            .left(px(SPACE_SM))
            .bottom(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .when(!self.paint, |d| {
                let object = self.mode == Mode::Object;
                let (glyph, label) = if object {
                    (Icon::WholePart, "Object Mode")
                } else {
                    (Icon::PickVertex, "Edit Mode")
                };
                d.child(own_presses(
                    pill(theme)
                        .id("studio-toggle-mode")
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(icon(glyph).size(px(13.)).text_color(if object {
                            theme.text
                        } else {
                            theme.accent
                        }))
                        .child(label)
                        .tooltip(tooltip("Switch Object / Edit (Tab or F8)"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus);
                            let next = if this.mode == Mode::Object {
                                this.component
                            } else {
                                Mode::Object
                            };
                            this.set_kind(next, cx);
                        })),
                ))
            })
            .when(!panel, |d| {
                d.child(own_presses(
                    pill(theme)
                        .id("studio-type")
                        .px(px(5.))
                        .cursor_pointer()
                        .when(self.typing, |d| d.border_color(theme.accent))
                        .hover(move |s| s.bg(hover))
                        .child(icon(Icon::Terminal).size(px(13.)).text_color(if self.typing {
                            theme.accent
                        } else {
                            theme.text_muted
                        }))
                        .tooltip(tooltip("Type a command (:)"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_typing(cx))),
                ))
            })
            .when(some, |d| d.child(chip))
            .when_some(self.found(), |d, text| {
                d.child(
                    own_presses(
                        pill(theme)
                            .id("studio-found")
                            .px(px(5.))
                            .child(icon(Icon::AlertTriangle).size(px(13.)).text_color(theme.warn)),
                    )
                    .tooltip(tooltip(text)),
                )
            })
    }

    /// Under the picture's middle: the last tool's number, the tools for
    /// what is chosen, and the command line when it is open.
    fn low(&self, wide: bool, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let panel = wide && self.side_open;
        let holding = self.press.as_ref().is_some_and(Press::holds);
        let mut low = div()
            .absolute()
            .left(px(SPACE_SM))
            .right(px(SPACE_SM))
            .bottom(px(LOW))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(SPACE_XS));
        if self.paint {
            if !panel {
                low = low.child(self.over_it(self.fills(theme, cx), cx));
            }
        } else if !holding {
            if let Some(card) = self.cut_card(theme, cx) {
                low = low.child(self.over_it(card, cx));
            }
            if let Some(dial) = &self.dial {
                low = low.child(self.over_it(self.dial_card(dial, theme, cx), cx));
            }
            if !panel && self.chosen_text().is_some() {
                let mut tools = group(theme);
                for id in at_hand(self.mode) {
                    let on = self.tool_on(id);
                    tools = tools.child(self.tool_button(id, on, theme, cx));
                }
                if self.mode != Mode::Multi {
                    tools = tools.child(divider(theme)).child(
                        button("tools-more", Icon::More, false, theme)
                            .tooltip(tooltip("More tools"))
                            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                                let menu = this.rest_menu();
                                this.open_menu(menu, e.position(), true, cx);
                            })),
                    );
                }
                low = low.child(self.over_it(tools, cx));
            }
        }
        if self.typing && !panel {
            low = low.child(own_presses(self.command_line(theme, cx)).w_full().max_w(px(560.)));
        }
        low
    }

    fn command_line(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        card(theme)
            .h(px(32.))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && this.typing {
                    this.toggle_typing(cx);
                    cx.stop_propagation();
                }
            }))
            .child(icon(Icon::Terminal).flex_none().size(px(13.)).text_color(theme.text_muted))
            .child(div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(self.command.clone()))
    }

    /// The last tool's number: drag it, or step it with the arrows.
    fn dial_card(&self, d: &Dial, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let whole = d.name == "Levels" || d.name == "Divisions";
        let text = match (whole, d.unit) {
            (true, _) => format!("{:.0}", d.value.round().max(1.)),
            (_, "") => format!("{:.2}", d.value),
            (_, unit) => format!("{:.3} {unit}", d.value),
        };
        let step = if whole { 1. } else { d.fine * 10. };
        let hover = theme.bg_hover;
        let turn = |id, glyph, tip: &'static str, by: f32, cx: &mut Context<Self>| {
            button(id, glyph, false, theme).size(px(26.)).tooltip(tooltip(tip)).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(v) = this.dial.as_ref().map(|d| d.value) {
                        this.turn_dial(v + by, cx);
                    }
                }),
            )
        };
        let value = div()
            .id("dial-value")
            .h(px(26.))
            .min_w(px(72.))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if d.held.is_some() { theme.accent } else { theme.border })
            .bg(theme.bg)
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_UI))
            .child(text)
            .tooltip(tooltip("Drag to change"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    if let Some(d) = &mut this.dial {
                        d.held = Some((e.position.x, d.value));
                    }
                    cx.notify();
                }),
            );
        let room = self.room.get().0 >= 420.;
        group(theme)
            .pl(px(SPACE_SM))
            .gap(px(SPACE_XS))
            .text_size(px(TEXT_UI))
            .child(d.label)
            .when(room, |r| {
                let name = div().text_size(px(TEXT_META)).text_color(theme.text_muted);
                r.child(name.child(d.name))
            })
            .child(turn("dial-less", Icon::ChevronLeft, "Less", -step, cx))
            .child(value)
            .child(turn("dial-more", Icon::ChevronRight, "More", step, cx))
            .when_some(d.second.clone(), |r, second| {
                // The tool's second whole number, stepped by its arrows.
                let step2 = |id, glyph, tip: &'static str, by: f32, cx: &mut Context<Self>| {
                    button(id, glyph, false, theme).size(px(26.)).tooltip(tooltip(tip)).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let now = this.dial.as_ref().and_then(|d| d.second.as_ref());
                            if let Some(v) = now.map(|s| s.value.get()) {
                                this.turn_second(v + by, cx);
                            }
                        }),
                    )
                };
                let shown = div()
                    .h(px(26.))
                    .min_w(px(36.))
                    .px(px(SPACE_SM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .text_size(px(TEXT_UI))
                    .child(format!("{:.0}", second.value.get()));
                r.child(divider(theme))
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(second.name),
                    )
                    .child(step2("dial2-less", Icon::ChevronLeft, "Turn back one step", -1., cx))
                    .child(shown)
                    .child(step2("dial2-more", Icon::ChevronRight, "Turn on one step", 1., cx))
            })
            .child(
                button("dial-close", Icon::Close, false, theme)
                    .size(px(26.))
                    .tooltip(tooltip("Done"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dial = None;
                        cx.notify();
                    })),
            )
    }

    // ----------------------------------------------------------- paint

    fn maps(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut maps = row();
        for (id, glyph, on, tip, command) in [
            (
                "unwrap",
                Icon::Layout,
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
        maps
    }

    /// Colours to fill with, and the smart materials.
    fn fills(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut colours = group(theme).gap(px(6.)).pl(px(SPACE_SM));
        for (name, c, rough) in FILLS {
            colours = colours.child(
                div()
                    .id(name)
                    .size(px(20.))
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
        colours.child(divider(theme)).child(
            button("materials", Icon::Sparkles, self.menu == Some(Menu::Materials), theme)
                .tooltip(tooltip("Put on a smart material"))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Materials, cx))),
        )
    }

    // ------------------------------------------------------- the side

    /// A wide editor's side: the tools by name, the solids, the model's
    /// facts and the command line.
    fn side(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let title = |text: &'static str| {
            div()
                .flex_none()
                .h(px(34.))
                .px(px(SPACE_MD))
                .flex()
                .items_center()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(div().flex_1().child(text))
        };
        let line = || div().flex_none().h(px(1.)).w_full().bg(theme.border);
        let fold = button("side-fold", Icon::ChevronsRight, false, theme)
            .size(px(24.))
            .tooltip(tooltip("Fold this side away"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.side_open = false;
                cx.notify();
            }));
        let mut list =
            div().id("studio-side-list").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
        if self.paint {
            list = list
                .child(title("Fill").pr(px(SPACE_XS)).child(fold))
                .child(div().px(px(SPACE_SM)).pb(px(SPACE_SM)).child(self.fills(theme, cx)))
                .child(line())
                .child(div().p(px(SPACE_SM)).child(self.layers(theme, cx)));
        } else {
            list = list.child(
                title(match self.mode {
                    Mode::Object => "Object tools",
                    Mode::Vertex => "Vertex tools",
                    Mode::Edge => "Edge tools",
                    Mode::Face => "Face tools",
                    Mode::Multi => "Tools",
                })
                .pr(px(SPACE_XS))
                .child(fold),
            );
            let mut tools = div().px(px(SPACE_XS)).pb(px(SPACE_SM)).flex().flex_col();
            for id in tools_for(self.mode).iter().filter(|id| !id.is_empty()) {
                tools = tools.child(self.tool_row(id, theme, cx));
            }
            let mut solids = div().px(px(SPACE_SM)).pb(px(SPACE_SM)).flex().flex_wrap().gap(px(2.));
            for id in studio::SOLIDS {
                solids = solids.child(self.tool_button(id, false, theme, cx));
            }
            list = list
                .child(tools)
                .child(line())
                .child(title("Modifiers"))
                .child(self.modifiers_panel(theme, cx))
                .child(line())
                .child(title("Add"))
                .child(solids);
        }
        let f = &self.facts;
        let [w, h, d] = f.size_m;
        let facts = div()
            .px(px(SPACE_MD))
            .pb(px(SPACE_SM))
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .when(!self.paint, |x| {
                let chosen = self.chosen_text().unwrap_or_else(|| "Nothing".into());
                x.child(fact("Chosen", chosen, theme))
            })
            .child(fact("Size", format!("{w:.2} × {h:.2} × {d:.2} m"), theme))
            .child(fact("Faces", f.faces.to_string(), theme))
            .child(fact("Vertices", f.vertices.to_string(), theme));
        div()
            .relative()
            .flex_none()
            .w(px(SIDE.fit(self.side_width, self.room.get().0 - 420.)))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_raised)
            .border_l_1()
            .border_color(theme.border)
            .child(list)
            .child(line())
            .child(title("Model"))
            .child(facts)
            .child(div().flex_none().p(px(SPACE_SM)).child(self.command_line(theme, cx)))
            .child(grip(SIDE_EDGE, true, theme).left(px(OVER)).on_click(cx.listener(
                |this, e: &ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        this.side_width = SIDE.usual;
                        cx.notify();
                    }
                },
            )))
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<Edge>, _, cx| {
                if *e.drag(cx) == SIDE_EDGE {
                    let to = f32::from(e.bounds.right() - e.event.position.x);
                    let to = SIDE.drag(to, this.room.get().0 - 420.);
                    this.side_open = to.is_some();
                    this.side_width = to.unwrap_or(SIDE.usual);
                    cx.notify();
                }
            }))
    }

    fn tool_row(
        &self,
        id: &'static str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let a = act(id).expect("a listed tool");
        let ready = self.usable(a);
        let row_id = SharedString::from(format!("row-{id}"));
        menu_row(row_id, a.icon, a.label, self.tool_on(id), theme)
            .when(!ready, |r| r.opacity(0.4))
            .tooltip(tooltip(tip(a, ready)))
            .when(!a.key.is_empty(), |r| {
                r.child(div().flex_1())
                    .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(a.key))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.act(id, cx)))
    }

    /// The side when folded.
    fn strip(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .w(px(36.))
            .h_full()
            .pt(px(SPACE_XS))
            .flex()
            .flex_col()
            .items_center()
            .bg(theme.bg_raised)
            .border_l_1()
            .border_color(theme.border)
            .child(
                button("side-unfold", Icon::ChevronsLeft, false, theme)
                    .tooltip(tooltip("Show the tools by name"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.side_open = true;
                        cx.notify();
                    })),
            )
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(2.))
}

/// The humanoid rig's 14 joints for a body standing on `floor`, `h` tall,
/// reaching `half` to each side of X = 0 and centred on `depth` (Y). Arms
/// out to the side when the body is wide (a T pose), else hanging down.
fn humanoid_joints(floor: f32, h: f32, half: f32, depth: f32) -> [[f32; 3]; 14] {
    let at = |x: f32, y: f32, z: f32| [x * h, depth + y * h, floor + z * h];
    let mut j = [
        at(0., 0., 0.53),
        at(0., 0., 0.62),
        at(0., 0., 0.74),
        at(0., 0., 0.84),
        at(0., 0., 0.88),
        at(0., 0., 1.0),
        at(0.1, 0., 0.82),
        at(0.13, 0.01, 0.63),
        at(0.15, 0., 0.47),
        at(0.16, 0., 0.4),
        at(0.06, 0., 0.5),
        at(0.06, -0.01, 0.28),
        at(0.06, 0., 0.04),
        at(0.06, -0.08, 0.),
    ];
    if half > 0.35 * h {
        let (s, end) = (0.1 * h, 0.95 * half);
        for (k, f) in [(7, 0.5), (8, 0.85), (9, 1.)] {
            j[k] =
                [s + (end - s) * f, depth + if k == 7 { 0.01 * h } else { 0. }, floor + 0.82 * h];
        }
    }
    j
}
