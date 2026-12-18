//! Moving many points well and choosing cleverly in the Model editor
//! (engine plan G4.24 and G4.25): soft selection, live symmetry, snapping
//! to vertices, edges, faces and the grid, where the pivot sits, numbers
//! typed during a drag, and the choosing tools (linked, similar, checker,
//! sharp edges, hide and reveal). The kernel does the work
//! (`bhippi_geom::soft`, `bhippi_game::studio::{choose, moving}`); this is
//! the state, the menus, the bar's buttons and the pill over the picture.

use std::sync::Arc;
use std::time::Instant;

use bhippi_game::studio::choose::{self, Hidden, Like};
use bhippi_game::studio::geom::ops::Axis;
use bhippi_game::studio::geom::soft::{self, Falloff, Plan, Soft};
use bhippi_game::studio::geom::{FaceId, VertexId};
use bhippi_game::studio::moving::{self, Pivot};
use bhippi_game::studio::{How, Ids};
use bhippi_ui::marking::{Mark, MarkMenu, MarkRow};

use super::*;

/// Where a dragged point can be caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SnapTo {
    Grid,
    Vertex,
    Edge,
    Face,
}

impl SnapTo {
    pub const ALL: [SnapTo; 4] = [SnapTo::Grid, SnapTo::Vertex, SnapTo::Edge, SnapTo::Face];

    pub fn name(self) -> &'static str {
        match self {
            SnapTo::Grid => "grid",
            SnapTo::Vertex => "vertex",
            SnapTo::Edge => "edge",
            SnapTo::Face => "face",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SnapTo::Grid => "Grid",
            SnapTo::Vertex => "Vertex",
            SnapTo::Edge => "Edge",
            SnapTo::Face => "Face",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            SnapTo::Grid => Icon::Grid,
            SnapTo::Vertex => Icon::PickVertex,
            SnapTo::Edge => Icon::PickEdge,
            SnapTo::Face => Icon::PickFace,
        }
    }

    /// The key held for it, as in Maya (C is Maya's curve snap).
    pub fn key(self) -> &'static str {
        match self {
            SnapTo::Grid => "X",
            SnapTo::Vertex => "V",
            SnapTo::Edge => "C",
            SnapTo::Face => "",
        }
    }
}

/// How dragged points move: soft selection, symmetry, snapping kept on,
/// the pivot, and what is hidden.
pub(super) struct Points {
    pub soft: bool,
    /// Metres.
    pub radius: f32,
    pub falloff: Falloff,
    /// The view's axis of the mirror plane.
    pub mirror: Option<usize>,
    /// Snapping kept on (the held keys add to it).
    pub snaps: [bool; 4],
    pub pivot: Pivot,
    pub hidden: Hidden,
    /// Face slots when hiding: a tool that numbers faces afresh shows all.
    pub hidden_slots: usize,
    /// B went down then; a tap toggles soft selection, held the wheel
    /// sizes the radius.
    pub b_down: Option<Instant>,
    pub b_wheeled: bool,
}

impl Default for Points {
    fn default() -> Self {
        Self {
            soft: false,
            radius: 0.,
            falloff: Falloff::Smooth,
            mirror: None,
            snaps: [false; 4],
            pivot: Pivot::Selection,
            hidden: Hidden::default(),
            hidden_slots: 0,
            b_down: None,
            b_wheeled: false,
        }
    }
}

const AXES: [&str; 3] = ["X", "Y", "Z"];
/// Within this many degrees, normals count as the same.
const LIKE_DEGREES: f64 = 5.;
/// Within this share, areas and lengths count as the same.
const LIKE_SHARE: f64 = 0.05;
/// Edges whose faces meet at more than this are sharp.
const SHARP_DEGREES: f64 = 30.;

impl StudioView {
    // ------------------------------------------------------ soft edits

    /// The soft edit as set now, on the shown (Y up) mesh; `None` when a
    /// drag is a plain one.
    pub(super) fn soft(&self) -> Option<Soft> {
        let p = &self.points;
        if !p.soft && p.mirror.is_none() {
            return None;
        }
        Some(Soft {
            radius: if p.soft { f64::from(p.radius) } else { 0. },
            falloff: p.falloff,
            mirror: p.mirror.map(|k| [Axis::X, Axis::Y, Axis::Z][k]),
        })
    }

    pub(super) fn soft_plan(&self, points: &[u32]) -> Option<Arc<Plan>> {
        let soft = self.soft()?;
        let model = self.model.as_ref()?;
        let ids: Vec<VertexId> = points.iter().map(|v| VertexId(*v)).collect();
        soft::plan(model.mesh(), &ids, &soft).ok().map(Arc::new)
    }

    /// The command for a drag's `line` (`move_points …`), soft when soft
    /// selection or symmetry is on: then the lists' mirror axis.
    pub(super) fn soft_line(&self, line: String) -> String {
        let Some(s) = self.soft() else { return line };
        let symmetry = soft::symmetry_name(self.points.mirror.map(moving::list_axis));
        format!(
            "soft_{line} radius={} falloff={} symmetry={symmetry}",
            (s.radius * 1e4).round() / 1e4,
            s.falloff.name()
        )
    }

    /// The weights soft selection would give, by vertex slot, to show.
    pub(super) fn soft_marks(&self) -> Vec<f32> {
        if !self.points.soft || self.paint || self.mode == Mode::Object {
            return Vec::new();
        }
        let Some(model) = &self.model else { return Vec::new() };
        let points: Vec<u32> =
            self.chosen.in_mode(self.mode).points(model.mesh()).into_iter().collect();
        if points.is_empty() {
            return Vec::new();
        }
        let Some(plan) = self.soft_plan(&points) else { return Vec::new() };
        let mut out = vec![0.; model.geometry.slots()[0]];
        for (v, w) in plan.direct.iter().chain(&plan.mirrored).chain(&plan.middle) {
            if let Some(o) = out.get_mut(v.index()) {
                *o = *w as f32;
            }
        }
        out
    }

    /// A radius that suits the model when soft selection is first used.
    fn first_radius(&self) -> f32 {
        let size = self.model.as_ref().map_or(1., |m| {
            let g = &m.geometry;
            (0..3).map(|k| g.hi[k] - g.lo[k]).fold(0., f32::max)
        });
        acts::handy(size * 2.5)
    }

    pub(super) fn toggle_soft(&mut self, cx: &mut Context<Self>) {
        self.points.soft ^= true;
        if self.points.soft && self.points.radius <= 0. {
            self.points.radius = self.first_radius();
        }
        self.say(if self.points.soft { "Soft selection on" } else { "Soft selection off" }, cx);
        self.remark(cx);
    }

    /// The wheel while dragging (or with B held) sizes the radius.
    pub(super) fn size_radius(&mut self, lines: f32, cx: &mut Context<Self>) {
        let r = self.points.radius.max(1e-3) * 1.1f32.powf(-lines);
        self.points.radius = (r * 1e4).round() / 1e4;
        self.points.b_wheeled = true;
        cx.notify();
    }

    // -------------------------------------------------------- snapping

    /// What a drag snaps to now: held keys first, then what is kept on.
    pub(super) fn snap_to(&self) -> Option<SnapTo> {
        let h = self.holds;
        let held = [h.grid, h.vertex, h.edge, false];
        let on = |k: usize| held[k] || self.points.snaps[k];
        [1, 2, 3, 0].into_iter().find(|k| on(*k)).map(|k| SnapTo::ALL[k])
    }

    // -------------------------------------------------------- hiding

    /// Hides the faces the choice touches; with `rest`, all the others.
    fn hide(&mut self, rest: bool, cx: &mut Context<Self>) {
        let Some(model) = self.model.clone() else { return };
        let mesh = model.mesh();
        let chosen = self.chosen.in_mode(self.mode);
        if chosen.is_empty() {
            return self.say("Choose something first", cx);
        }
        let h = &self.points.hidden;
        self.points.hidden = if rest { h.hide_rest(mesh, &chosen) } else { h.hide(mesh, &chosen) };
        self.points.hidden_slots = mesh.face_slots();
        let n = self.points.hidden.faces.len();
        self.say(format!("{n} faces hidden (Alt+H shows them)"), cx);
        self.remark(cx);
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        if self.points.hidden.is_empty() {
            return;
        }
        // What comes back is chosen, as in Blender.
        let back = std::mem::take(&mut self.points.hidden);
        if let Some(k) = self.mode.kind().filter(|_| self.mode != Mode::Object)
            && let Some(model) = &self.model
        {
            let ids = Chosen::one(Kind::Face, back.faces).to(k, model.mesh());
            self.chosen.kind_mut(k).extend(ids);
        }
        self.remark(cx);
    }

    /// After an edit: a tool that numbered the faces afresh shows all again.
    pub(super) fn keep_hidden(&mut self) {
        let Some(model) = &self.model else { return };
        if self.points.hidden.is_empty() {
            return;
        }
        let mesh = model.mesh();
        if mesh.face_slots() != self.points.hidden_slots {
            self.points.hidden = Hidden::default();
        } else {
            self.points.hidden = Hidden::of(mesh, std::mem::take(&mut self.points.hidden.faces));
        }
    }

    /// The marks for what is hidden, by slot.
    pub(super) fn hidden_marks(&self, marks: &mut Marks, slots: [usize; 3]) {
        let h = &self.points.hidden;
        if h.is_empty() {
            return;
        }
        let list = |n: usize, ids: &Ids| {
            let mut out = vec![false; n];
            ids.iter().for_each(|i| {
                if let Some(o) = out.get_mut(*i as usize) {
                    *o = true;
                }
            });
            out
        };
        marks.hidden_vertices = list(slots[0], &h.vertices);
        marks.hidden_edges = list(slots[1], &h.edges);
        marks.hidden_faces = list(slots[2], &h.faces);
    }

    // -------------------------------------------------------- choosing

    /// L: everything joined to what is under the pointer; with Shift it
    /// goes instead.
    pub(super) fn pick_linked(&mut self, take: bool, cx: &mut Context<Self>) {
        let Some(found) = self.under_pointer() else { return };
        let Some(model) = self.model.clone() else { return };
        let mesh = model.mesh();
        let (kind, ids) = if self.mode == Mode::Object {
            (Kind::Face, Chosen::one(found.0, [found.1]).parts(mesh))
        } else {
            (found.0, choose::linked(found.0, mesh, found.1))
        };
        let how = if take { How::Remove } else { How::Add };
        how.change(self.chosen.kind_mut(kind), ids);
        self.remark(cx);
    }

    /// Ctrl+click on what is not chosen yet, after a pick of the same kind:
    /// the shortest way there is added (Blender's pick shortest path).
    pub(super) fn pick_path(&mut self, kind: Kind, id: u32) -> Option<Ids> {
        let (last_kind, from) = self.last_pick?;
        if last_kind != kind || from == id || !self.chosen.kind(kind).contains(&from) {
            return None;
        }
        let model = self.model.as_ref()?;
        choose::shortest_path(kind, model.mesh(), from, id)
    }

    /// The choosing tools of G4.25; false for an id that is not one.
    pub(super) fn choose_more(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        match id {
            "hide" => self.hide(false, cx),
            "hide-rest" => self.hide(true, cx),
            "reveal" => self.reveal(cx),
            "linked-under" => self.pick_linked(false, cx),
            _ => return self.choose_like(id, cx),
        }
        true
    }

    /// Similar, checker and sharp edges.
    fn choose_like(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(model) = self.model.clone() else { return false };
        let mesh = model.mesh();
        let now = self.chosen.in_mode(self.mode);
        let kind = self.mode.kind().unwrap_or(Kind::Face);
        let (kind, ids) = match id {
            "like-normal" | "like-area" | "like-length" => {
                let like = match id {
                    "like-normal" => Like::Normal,
                    "like-area" => Like::Area,
                    _ => Like::Length,
                };
                if !Like::for_kind(kind).contains(&like) {
                    self.say(
                        match like {
                            Like::Length => "Similar length is for edges (F10)",
                            Like::Area => "Similar area is for faces (F11)",
                            Like::Normal => "Similar normal is for faces or vertices",
                        },
                        cx,
                    );
                    return true;
                }
                let tolerance = if like == Like::Normal { LIKE_DEGREES } else { LIKE_SHARE };
                (kind, choose::similar(kind, mesh, now.kind(kind), like, tolerance))
            }
            "checker" => (kind, choose::checker(kind, mesh, now.kind(kind))),
            "sharp-edges" => (Kind::Edge, choose::sharp_edges(mesh, SHARP_DEGREES)),
            _ => return false,
        };
        if kind == Kind::Edge && self.mode != Mode::Multi {
            self.mode = Mode::Edge;
        }
        let mut next = Chosen::default();
        *next.kind_mut(kind) = ids;
        self.put(next);
        self.remark(cx);
        true
    }

    // ------------------------------------------------------- the menus

    /// The settings of G4.24 by id; false for an id that is not one.
    pub(super) fn points_act(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if id == "soft" {
            self.toggle_soft(cx);
            return true;
        }
        if id == "radius-up" || id == "radius-down" {
            if !self.points.soft {
                self.toggle_soft(cx);
            }
            self.size_radius(if id == "radius-up" { -2. } else { 2. }, cx);
            self.remark(cx);
            return true;
        }
        if let Some(f) = id.strip_prefix("falloff-").and_then(Falloff::parse) {
            self.points.falloff = f;
            if !self.points.soft {
                self.toggle_soft(cx);
            }
            self.remark(cx);
            return true;
        }
        if let Some(axis) = id.strip_prefix("sym-") {
            self.points.mirror = ["x", "y", "z"].iter().position(|a| *a == axis);
            cx.notify();
            return true;
        }
        if let Some(snap) = id.strip_prefix("snap-") {
            if let Some(k) = SnapTo::ALL.iter().position(|s| s.name() == snap) {
                let on = !self.points.snaps[k];
                // One at a time, as Maya's snap buttons.
                self.points.snaps = [false; 4];
                self.points.snaps[k] = on;
            } else {
                self.points.snaps = [false; 4];
            }
            cx.notify();
            return true;
        }
        if let Some(p) = id.strip_prefix("pivot-") {
            self.points.pivot = match p {
                "origin" => Pivot::Origin,
                "floor" => Pivot::Floor,
                _ => Pivot::Selection,
            };
            self.remark(cx);
            return true;
        }
        false
    }

    pub(super) fn soft_menu(&self) -> MarkMenu {
        let p = &self.points;
        let mut menu = MarkMenu::new("Soft selection")
            .row(Mark::new("soft", "Soft selection", Icon::SoftPick).key("B").checked(p.soft))
            .line();
        for f in Falloff::ALL {
            let label = match f {
                Falloff::Smooth => "Smooth falloff",
                Falloff::Sphere => "Sphere falloff",
                Falloff::Linear => "Linear falloff",
                Falloff::Sharp => "Sharp falloff",
                Falloff::Constant => "Constant falloff",
            };
            let on = p.soft && p.falloff == f;
            menu = menu
                .row(Mark::new(format!("falloff-{}", f.name()), label, Icon::SoftPick).checked(on));
        }
        menu.line()
            .row(Mark::new("radius-up", "Larger radius", Icon::Expand).key("B + wheel"))
            .row(Mark::new("radius-down", "Smaller radius", Icon::Shrink).key("B + wheel"))
    }

    pub(super) fn symmetry_menu(&self) -> MarkMenu {
        let m = self.points.mirror;
        let mut menu = MarkMenu::new("Symmetry")
            .row(Mark::new("sym-none", "No symmetry", Icon::CircleDashed).checked(m.is_none()));
        for (k, axis) in AXES.iter().enumerate() {
            let label = format!("Symmetry across {axis}");
            let id = format!("sym-{}", axis.to_ascii_lowercase());
            menu = menu.row(Mark::new(id, label, Icon::Mirror).checked(m == Some(k)));
        }
        menu
    }

    pub(super) fn snap_menu(&self) -> MarkMenu {
        let mut menu = MarkMenu::new("Snap");
        for (k, s) in SnapTo::ALL.into_iter().enumerate() {
            let label = format!("Snap to {}", s.label().to_lowercase());
            let mark = Mark::new(format!("snap-{}", s.name()), label, s.icon())
                .checked(self.points.snaps[k]);
            let mark =
                if s.key().is_empty() { mark } else { mark.key(format!("hold {}", s.key())) };
            menu = menu.row(mark);
        }
        menu.line().row(Mark::new("snap-off", "No snapping", Icon::CircleDashed))
    }

    pub(super) fn pivot_menu(&self) -> MarkMenu {
        let mut menu = MarkMenu::new("Pivot");
        for (p, id, glyph) in [
            (Pivot::Selection, "pivot-selection", Icon::Bounds),
            (Pivot::Origin, "pivot-origin", Icon::AxisUp),
            (Pivot::Floor, "pivot-floor", Icon::StandOn),
        ] {
            menu = menu.row(Mark::new(id, p.label(), glyph).checked(self.points.pivot == p));
        }
        menu
    }

    /// The same four as rows of another menu (the bar's More menu).
    pub(super) fn moving_rows(&self) -> Vec<MarkRow> {
        let rows = |m: MarkMenu| -> Vec<Mark> {
            m.list
                .into_iter()
                .filter_map(|r| if let MarkRow::Item(m) = r { Some(m) } else { None })
                .collect()
        };
        vec![
            MarkRow::Sub {
                label: "Soft selection".into(),
                icon: Icon::SoftPick,
                rows: rows(self.soft_menu()),
            },
            MarkRow::Sub {
                label: "Symmetry".into(),
                icon: Icon::Mirror,
                rows: rows(self.symmetry_menu()),
            },
            MarkRow::Sub {
                label: "Snap".into(),
                icon: Icon::SnapMagnet,
                rows: rows(self.snap_menu()),
            },
            MarkRow::Sub {
                label: "Pivot".into(),
                icon: Icon::Bounds,
                rows: rows(self.pivot_menu()),
            },
        ]
    }

    /// The bar's group: soft selection, symmetry, snapping and pivot, each
    /// an icon that lights up when on and opens its menu.
    pub(super) fn moving_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let p = &self.points;
        let open = |make: fn(&Self) -> MarkMenu| {
            cx.listener(move |this: &mut Self, e: &ClickEvent, _, cx: &mut Context<Self>| {
                let menu = make(this);
                this.open_menu(menu, e.position(), true, cx);
            })
        };
        let soft_tip = if p.soft {
            format!(
                "Soft selection: {} m, {} (B; wheel while dragging sizes it)",
                p.radius,
                p.falloff.name()
            )
        } else {
            "Soft selection (B)".to_string()
        };
        let sym_tip = match p.mirror {
            Some(k) => format!("Symmetry across {}", AXES[k]),
            None => "Symmetry: moving a point moves its mirror".into(),
        };
        let snap = self.snap_to();
        let snap_tip = match snap {
            Some(s) => format!("Snapping to {} (hold X, V or C)", s.label().to_lowercase()),
            None => "Snap to grid, vertex, edge or face (hold X, V or C)".into(),
        };
        let pivot_glyph = match p.pivot {
            Pivot::Selection => Icon::Bounds,
            Pivot::Origin => Icon::AxisUp,
            Pivot::Floor => Icon::StandOn,
        };
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                button("move-soft", Icon::SoftPick, p.soft, theme)
                    .tooltip(tooltip(soft_tip))
                    .on_click(open(Self::soft_menu)),
            )
            .child(
                button("move-sym", Icon::Mirror, p.mirror.is_some(), theme)
                    .tooltip(tooltip(sym_tip))
                    .on_click(open(Self::symmetry_menu)),
            )
            .child(
                button(
                    "move-snap",
                    snap.map_or(Icon::SnapMagnet, SnapTo::icon),
                    snap.is_some(),
                    theme,
                )
                .tooltip(tooltip(snap_tip))
                .on_click(open(Self::snap_menu)),
            )
            .child(
                button("move-pivot", pivot_glyph, p.pivot != Pivot::Selection, theme)
                    .tooltip(tooltip(p.pivot.label()))
                    .on_click(open(Self::pivot_menu)),
            )
    }

    /// Over the picture: what a drag does now (snap, soft, symmetry), and
    /// a number being typed. Nothing when all are off.
    pub(super) fn moving_pill(&self, theme: &Theme) -> Option<Div> {
        if self.paint || self.mode == Mode::Object && self.snap_to().is_none() {
            return None;
        }
        let p = &self.points;
        let mut parts: Vec<(Icon, String, String)> = Vec::new();
        if let Some(s) = self.snap_to() {
            parts.push((s.icon(), "Snap".into(), s.label().into()));
        }
        if p.soft {
            parts.push((
                Icon::SoftPick,
                "Soft".into(),
                format!("{} m · {}", p.radius, p.falloff.name()),
            ));
        }
        if let Some(k) = p.mirror {
            parts.push((Icon::Mirror, "Symmetry".into(), AXES[k].into()));
        }
        if !self.points.hidden.is_empty() {
            let n = self.points.hidden.faces.len();
            parts.push((Icon::EyeOff, "Hidden".into(), format!("{n} faces")));
        }
        if parts.is_empty() {
            return None;
        }
        // Each part stays whole; a narrow pane wraps between parts.
        let mut row = pill(theme).h_auto().min_h(px(24.)).py(px(3.)).flex_wrap().max_w_full();
        for (i, (glyph, label, value)) in parts.into_iter().enumerate() {
            let part = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_XS))
                .when(i > 0, |d| d.pl(px(SPACE_XS)).border_l_1().border_color(theme.border))
                .child(icon(glyph).size(px(13.)).text_color(theme.accent))
                .child(label)
                .child(div().text_color(theme.text).child(value));
            row = row.child(part);
        }
        Some(row)
    }

    /// What is under the pointer in the view it is over.
    fn under_pointer(&self) -> Option<(Kind, u32)> {
        let p = self.pointer;
        let (view, _) = self.rects().into_iter().find(|(_, r)| r.contains(&p))?;
        self.under(view, p)
    }

    /// A face's plane where a sight line meets it, in a view's picture.
    pub(super) fn on_face(&self, view: usize, at: Point<Pixels>, skip: &[u32]) -> Option<[f32; 3]> {
        let frame = self.views[view].frame.as_ref()?;
        let (Some(model), Some(shape)) = (&self.model, &self.shape) else { return None };
        let [x, y] = self.pixel(view, at)?;
        let face = frame.face_at(x, y)?;
        let mesh = model.mesh();
        if !mesh.has_face(FaceId(face)) || self.points.hidden.faces.contains(&face) {
            return None;
        }
        let ring: Vec<[f32; 3]> = mesh
            .face_vertices(FaceId(face))
            .filter_map(|v| shape.pos.get(v.index()).copied())
            .collect();
        if mesh.face_vertices(FaceId(face)).any(|v| skip.contains(&v.0)) || ring.len() < 3 {
            return None;
        }
        // Newell's normal and the middle.
        let mut n = [0f32; 3];
        let mut mid = [0f32; 3];
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
            (0..3).for_each(|k| mid[k] += a[k] / ring.len() as f32);
        }
        let (o, d) = frame.camera.ray(x, y);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let along = dot(n, d);
        if along.abs() < 1e-9 {
            return None;
        }
        let t = dot(n, [mid[0] - o[0], mid[1] - o[1], mid[2] - o[2]]) / along;
        Some([o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t])
    }

    /// The nearest point on an edge to the pointer, on screen within reach.
    pub(super) fn on_edge(&self, lens: &Lens, at: V2, skip: &[u32]) -> Option<[f32; 3]> {
        let (Some(model), Some(shape)) = (&self.model, &self.shape) else { return None };
        let depth = |p: [f32; 3]| {
            let v = manip::sub(p, lens.position);
            manip::dot(v, lens.forward).max(1e-4)
        };
        let mut best: Option<(f32, [f32; 3])> = None;
        for e in &model.geometry.edges {
            if skip.contains(&e.a)
                || skip.contains(&e.b)
                || self.points.hidden.edges.contains(&e.id)
            {
                continue;
            }
            let (Some(&p), Some(&q)) = (shape.pos.get(e.a as usize), shape.pos.get(e.b as usize))
            else {
                continue;
            };
            let (Some(a), Some(b)) = (lens.project(p), lens.project(q)) else { continue };
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-6))
                .clamp(0., 1.);
            let away = (a[0] + dx * t - at[0]).hypot(a[1] + dy * t - at[1]);
            if away < 28. && best.is_none_or(|b| away < b.0) {
                // Even on screen is not even along an edge running away.
                let s = if lens.ortho_height > 0. {
                    t
                } else {
                    let (za, zb) = (depth(p), depth(q));
                    t * za / ((1. - t) * zb + t * za)
                };
                best = Some((away, [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * s)));
            }
        }
        best.map(|b| b.1)
    }
}

/// Only what is shown can be picked.
pub(super) fn visible(hidden: &Hidden, found: Option<(Kind, u32)>) -> Option<(Kind, u32)> {
    found.filter(|(k, id)| !hidden.hides(*k, *id))
}
