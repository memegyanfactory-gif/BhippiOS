//! The cutting tools in the views (plan G4.22): the knife (click points,
//! Enter cuts, Esc gives up), Maya's multi-cut (edge to edge; Ctrl+click
//! puts in a loop), bisect (two clicks draw the plane's line; keep a side,
//! fill the cut), vertex slide, and the loop cut's number of loops (wheel
//! or a typed digit). Each cut runs as one command, so it is one undo step
//! and agents can write the same line.

use bhippi_game::studio::geom::{EdgeId, VertexId};
use bhippi_game::studio::{After, Kind, Mode, modelling, pick};
use bhippi_ui::icons::Icon;
use bhippi_ui::kit::tooltip;
use gpui::{Context, Div, Modifiers, Pixels, Point, ScrollWheelEvent, div, prelude::*, px};

use super::super::game_pane::{button, divider};
use super::super::manip::{self, Lens, V2, V3};
use super::{StudioView, group, stage};
use bhippi_ui::theme::{SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme};

/// Pixels from a vertex or an edge that still take it.
const SNAP: f32 = 10.;
/// How near the middle of an edge (as a share of it) snaps to the middle.
const MIDDLE: f32 = 0.12;

/// The cutting tool in hand.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Cutter {
    /// Points on the model, in the view's space.
    Knife(Vec<V3>),
    /// Places on edges: the edge and how far along it.
    Multi(Vec<(u32, f32)>),
    /// The first end of the line, in window pixels, and its view.
    Bisect(Option<(usize, V2)>),
    /// The vertex that slides.
    VertexSlide(u32),
}

/// Which side a bisect keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keep {
    Both,
    Above,
    Below,
}

/// The cutting tools' state.
pub(super) struct Cuts {
    pub tool: Option<Cutter>,
    /// The knife cuts through the whole model.
    pub through: bool,
    pub keep: Keep,
    pub fill: bool,
    /// Loops a loop cut makes.
    pub loops: u32,
    /// Where the pointer is: its view and window place.
    hover: Option<(usize, V2)>,
    /// What the next click would add, in the view's space.
    next: Option<Next>,
    /// The cut as it would be, in the view's space.
    lines: Vec<[V3; 2]>,
}

impl Default for Cuts {
    fn default() -> Self {
        Self {
            tool: None,
            through: false,
            keep: Keep::Both,
            fill: true,
            loops: 1,
            hover: None,
            next: None,
            lines: Vec::new(),
        }
    }
}

/// A place under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Next {
    at: V3,
    /// On an edge: the edge and how far along it (0 or 1: its vertices).
    edge: Option<(u32, f32)>,
}

fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot2(a: V2, b: V2) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn round(v: f32) -> f32 {
    (v * 1e5).round() / 1e5
}

fn listed(points: &[V3]) -> String {
    let all: Vec<String> = points.iter().flatten().map(|c| round(*c).to_string()).collect();
    format!("[{}]", all.join(", "))
}

fn point_text(p: V3) -> String {
    listed(&[p])
}

impl StudioView {
    // ------------------------------------------------------------- state

    /// Whether a tool's button shows as held down.
    pub(super) fn tool_on(&self, id: &str) -> bool {
        match (id, &self.cut.tool) {
            ("loop", _) => self.looping,
            ("target-weld", _) => self.welding,
            ("knife", Some(Cutter::Knife(_))) => true,
            ("multi-cut", Some(Cutter::Multi(_))) => true,
            ("bisect", Some(Cutter::Bisect(_))) => true,
            ("vertex-slide", Some(Cutter::VertexSlide(_))) => true,
            _ => false,
        }
    }

    /// Takes up a cutting tool by its act id; false for other ids. Again
    /// puts it down.
    pub(super) fn start_cut(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let tool = match id {
            "knife" => Cutter::Knife(Vec::new()),
            "multi-cut" => Cutter::Multi(Vec::new()),
            "bisect" => Cutter::Bisect(None),
            "vertex-slide" => match self.chosen.vertices.iter().next() {
                Some(v) if self.chosen.vertices.len() == 1 => Cutter::VertexSlide(*v),
                _ => {
                    self.say("Choose one vertex first (F9)", cx);
                    return true;
                }
            },
            _ => return false,
        };
        let again = self.tool_on(id);
        self.drop_cut(cx);
        if !again {
            self.looping = false;
            self.hot_edge = None;
            if matches!(tool, Cutter::Multi(_)) && self.mode != Mode::Multi {
                self.mode = Mode::Edge;
            }
            self.cut.tool = Some(tool);
        }
        self.remark(cx);
        true
    }

    /// Puts the cutting tool down, its points with it.
    pub(super) fn drop_cut(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.cut;
        if c.tool.take().is_some() || !c.lines.is_empty() {
            c.lines.clear();
            c.next = None;
            cx.notify();
        }
    }

    // ----------------------------------------------------------- picking

    /// The lens of a view, in window pixels.
    fn cut_lens(&self, view: usize) -> Option<Lens> {
        let rect = self.rects().into_iter().find(|(i, _)| *i == view)?.1;
        Some(stage::lens(&self.views[view].frame.as_ref()?.camera, rect))
    }

    /// A component under a window place: its id.
    fn cut_pick(&self, view: usize, at: V2, kind: Kind, reach: f32) -> Option<u32> {
        let (_, scale) = self.area.get()?;
        let rect = self.rects().into_iter().find(|(i, _)| *i == view)?.1;
        let pixel = [
            (at[0] - f32::from(rect.origin.x)) * scale,
            (at[1] - f32::from(rect.origin.y)) * scale,
        ];
        let (model, shape) = (self.model.as_ref()?, self.shape.as_ref()?);
        let pane = &self.views[view];
        let frame = pane.frame.as_ref()?;
        pick::at(&model.geometry, shape, pixel, reach * scale, kind, frame, pane.is_clear())
    }

    /// Where on the model a click would go: a vertex, a point on an edge
    /// (its middle when near it), or with `faces` a point on a face.
    fn cut_place(&self, view: usize, at: V2, faces: bool) -> Option<Next> {
        let (model, shape) = (self.model.as_ref()?, self.shape.as_ref()?);
        let lens = self.cut_lens(view)?;
        let mesh = model.mesh();
        let pos = |v: VertexId| shape.pos.get(v.index()).copied();
        if let Some(v) = self.cut_pick(view, at, Kind::Vertex, SNAP) {
            let edge = mesh.outgoing(VertexId(v)).next().map(|h| {
                let e = h.edge();
                (e.0, if mesh.edge_vertices(e).0 == VertexId(v) { 0. } else { 1. })
            });
            return Some(Next { at: pos(VertexId(v))?, edge });
        }
        if let Some(e) = self.cut_pick(view, at, Kind::Edge, SNAP) {
            let (a, b) = mesh.edge_vertices(EdgeId(e));
            let (pa, pb) = (pos(a)?, pos(b)?);
            let (sa, sb) = (lens.project(pa)?, lens.project(pb)?);
            let d = sub2(sb, sa);
            let t = (dot2(sub2(at, sa), d) / dot2(d, d).max(1e-3)).clamp(0., 1.);
            // Even on screen is not even along an edge that runs away.
            let (za, zb) = (
                manip::dot(manip::sub(pa, lens.position), lens.forward),
                manip::dot(manip::sub(pb, lens.position), lens.forward),
            );
            let t = if lens.ortho_height > 0. || za <= 0. || zb <= 0. {
                t
            } else {
                t * zb / ((1. - t) * za + t * zb)
            };
            let t = if (t - 0.5).abs() < MIDDLE { 0.5 } else { t.clamp(0.02, 0.98) };
            let at = manip::add(pa, manip::mul(manip::sub(pb, pa), t));
            return Some(Next { at, edge: Some((e, t)) });
        }
        if !faces {
            return None;
        }
        let f = self.cut_pick(view, at, Kind::Face, 0.)?;
        let corners: Vec<V3> =
            mesh.face_vertices(bhippi_game::studio::geom::FaceId(f)).filter_map(pos).collect();
        let n = corners
            .windows(3)
            .next()
            .map(|w| manip::cross(manip::sub(w[1], w[0]), manip::sub(w[2], w[0])))?;
        let (o, d) = lens.ray(at);
        let along = manip::dot(d, n);
        if along.abs() < 1e-9 {
            return None;
        }
        let t = manip::dot(manip::sub(corners[0], o), n) / along;
        Some(Next { at: manip::add(o, manip::mul(d, t)), edge: None })
    }

    /// The way the view looks, in its space.
    fn cut_view(&self, view: usize) -> Option<V3> {
        Some(self.cut_lens(view)?.forward)
    }

    // ------------------------------------------------------------- mouse

    /// The pointer moved over a view with a cutting tool in hand.
    pub(super) fn cut_hover(&mut self, view: usize, p: Point<Pixels>, cx: &mut Context<Self>) {
        let at = [f32::from(p.x), f32::from(p.y)];
        let Some(tool) = self.cut.tool.clone() else { return };
        let next = match &tool {
            Cutter::Knife(_) => self.cut_place(view, at, true),
            Cutter::Multi(_) => self.cut_place(view, at, false).filter(|n| n.edge.is_some()),
            _ => None,
        };
        let mut lines = Vec::new();
        if let Some(model) = self.model.clone() {
            let mesh = model.mesh();
            match &tool {
                Cutter::Knife(points) => {
                    let mut all = points.clone();
                    all.extend(next.map(|n| n.at));
                    if all.len() >= 2
                        && let Some(look) = self.cut_view(view)
                    {
                        lines = model.knife_lines(&all, look, self.cut.through);
                    }
                    // Where it has been clicked, as a guide.
                    lines.extend(all.windows(2).map(|w| [w[0], w[1]]));
                }
                Cutter::Multi(stops) => {
                    let place = |&(e, t): &(u32, f32)| {
                        let (a, b) = mesh.edge_vertices(EdgeId(e));
                        let [a, b] = [a, b].map(|v| mesh.position(v).unwrap_or_default());
                        manip::add(a, manip::mul(manip::sub(b, a), t))
                    };
                    let mut all: Vec<V3> = stops.iter().map(place).collect();
                    all.extend(next.and_then(|n| n.edge).map(|s| place(&s)));
                    lines = all.windows(2).map(|w| [w[0], w[1]]).collect();
                }
                Cutter::VertexSlide(v) => {
                    if let Some((w, t)) = self.slide_at(view, *v, at) {
                        let [a, b] =
                            [*v, w].map(|v| mesh.position(VertexId(v)).unwrap_or_default());
                        let to = manip::add(a, manip::mul(manip::sub(b, a), t));
                        lines.push([a, b]);
                        lines.push([to, to]);
                    }
                }
                Cutter::Bisect(_) => {}
            }
        }
        let hover = Some((view, at));
        if (hover, next, &lines) != (self.cut.hover, self.cut.next, &self.cut.lines) {
            self.cut.hover = hover;
            self.cut.next = next;
            self.cut.lines = lines;
            self.hot_view = view;
            cx.notify();
        }
    }

    /// A press with a cutting tool in hand. True when it was taken.
    pub(super) fn cut_press(
        &mut self,
        view: usize,
        p: Point<Pixels>,
        m: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tool) = self.cut.tool.clone() else { return false };
        let at = [f32::from(p.x), f32::from(p.y)];
        match tool {
            Cutter::Knife(mut points) => {
                if let Some(n) = self.cut_place(view, at, true) {
                    points.push(n.at);
                    self.cut.tool = Some(Cutter::Knife(points));
                }
            }
            Cutter::Multi(mut stops) => {
                let Some((e, t)) = self.cut_place(view, at, false).and_then(|n| n.edge) else {
                    return true;
                };
                if m.control {
                    // As in Maya: a loop through the edge clicked.
                    self.cut_loop(e, t.clamp(0.02, 0.98), cx);
                    return true;
                }
                // Clicking the last place again ends the path.
                if stops.last() == Some(&(e, t)) {
                    return self.finish_cut(cx);
                }
                stops.push((e, t));
                self.cut.tool = Some(Cutter::Multi(stops));
            }
            Cutter::Bisect(None) => self.cut.tool = Some(Cutter::Bisect(Some((view, at)))),
            Cutter::Bisect(Some((first, from))) => {
                if first == view && dot2(sub2(at, from), sub2(at, from)) > 16. {
                    self.bisect(view, from, at, cx);
                }
                self.cut.tool = Some(Cutter::Bisect(None));
            }
            Cutter::VertexSlide(v) => {
                if let Some((w, t)) = self.slide_at(view, v, at) {
                    let line = format!("vertex_slide vertex={v} toward={w} amount={}", round(t));
                    let make: super::Make = std::rc::Rc::new(move |_| vec![line.clone()]);
                    self.tool("Vertex slide", None, make, After::Same, None, cx);
                }
                self.cut.tool = None;
            }
        }
        self.cut_hover(view, p, cx);
        cx.notify();
        true
    }

    /// The neighbour a vertex would slide towards, and how far: the edge
    /// on screen nearest the pointer's way from the vertex.
    fn slide_at(&self, view: usize, v: u32, at: V2) -> Option<(u32, f32)> {
        let (model, shape) = (self.model.as_ref()?, self.shape.as_ref()?);
        let lens = self.cut_lens(view)?;
        let mesh = model.mesh();
        let from = lens.project(*shape.pos.get(v as usize)?)?;
        let way = sub2(at, from);
        let mut best: Option<(f32, u32, f32)> = None;
        for h in mesh.outgoing(VertexId(v)) {
            let w = mesh.to(h);
            let Some(to) = shape.pos.get(w.index()).and_then(|q| lens.project(*q)) else {
                continue;
            };
            let d = sub2(to, from);
            let long = dot2(d, d).max(1e-3);
            let t = (dot2(way, d) / long).clamp(0., 1.);
            let off = sub2(way, [d[0] * t, d[1] * t]);
            let miss = dot2(off, off);
            if t > 0. && best.is_none_or(|b| miss < b.0) {
                best = Some((miss, w.0, t));
            }
        }
        best.map(|(_, w, t)| (w, t))
    }

    /// A bisect along the line from `a` to `b` (window pixels): the plane
    /// holds the line and the way the view looks.
    fn bisect(&mut self, view: usize, a: V2, b: V2, cx: &mut Context<Self>) {
        let Some(lens) = self.cut_lens(view) else { return };
        let ((oa, da), (ob, db)) = (lens.ray(a), lens.ray(b));
        let (point, mut normal) = if lens.ortho_height > 0. {
            (oa, manip::cross(manip::sub(ob, oa), da))
        } else {
            (oa, manip::cross(da, db))
        };
        if manip::dot(normal, normal) < 1e-12 {
            return;
        }
        // Above the line on screen (left when it stands upright) is in front:
        // a point a little that way, as deep as the line's middle.
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let up = if dx.abs() > dy.abs() * 0.05 { [dy, -dx] } else { [-1., 0.] };
        let up = if up[1] > 0. || (up[1] == 0. && up[0] > 0.) { [-up[0], -up[1]] } else { up };
        let long = dot2(up, up).sqrt().max(1e-6);
        let middle = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        let aside = [middle[0] + up[0] / long * 20., middle[1] + up[1] / long * 20.];
        let Some(on) = manip::meet(lens.ray(middle), point, normal) else { return };
        let Some(toward) = manip::meet(lens.ray(aside), on, lens.forward) else { return };
        if manip::dot(manip::sub(toward, on), normal) < 0. {
            normal = manip::mul(normal, -1.);
        }
        let n = manip::norm(normal);
        let keep = match self.cut.keep {
            Keep::Both => 0,
            Keep::Above => 1,
            Keep::Below => 2,
        };
        let fill = u8::from(self.cut.fill && keep != 0);
        let line = format!(
            "bisect point={} normal={} keep={keep} fill={fill}",
            point_text(modelling(point)),
            point_text(modelling(n)),
        );
        let make: super::Make = std::rc::Rc::new(move |_| vec![line.clone()]);
        self.tool("Bisect", None, make, After::Nothing, None, cx);
    }

    /// Runs the knife or the multi-cut's path.
    pub(super) fn finish_cut(&mut self, cx: &mut Context<Self>) -> bool {
        let view = self.cut.hover.map_or(self.active, |h| h.0);
        let line = match &self.cut.tool {
            Some(Cutter::Knife(points)) if points.len() >= 2 => {
                let Some(look) = self.cut_view(view) else { return true };
                let points: Vec<V3> = points.iter().map(|p| modelling(*p)).collect();
                format!(
                    "knife_path points={} view={} through={}",
                    listed(&points),
                    point_text(modelling(look)),
                    u8::from(self.cut.through)
                )
            }
            Some(Cutter::Multi(stops)) if stops.len() >= 2 => {
                let all: Vec<String> =
                    stops.iter().map(|(e, t)| format!("{e}, {}", round(*t))).collect();
                format!("multi_cut stops=[{}]", all.join(", "))
            }
            Some(Cutter::Knife(_) | Cutter::Multi(_)) => {
                self.say("Click two places or more first", cx);
                return true;
            }
            _ => return false,
        };
        let label = if line.starts_with("knife") { "Knife" } else { "Multi-cut" };
        // The tool stays in hand for the next cut.
        let fresh = match self.cut.tool {
            Some(Cutter::Knife(_)) => Cutter::Knife(Vec::new()),
            _ => Cutter::Multi(Vec::new()),
        };
        self.cut.tool = Some(fresh);
        self.cut.lines.clear();
        if self.mode != Mode::Multi {
            self.mode = Mode::Edge;
        }
        let make: super::Make = std::rc::Rc::new(move |_| vec![line.clone()]);
        self.tool(label, None, make, After::NewEdges, None, cx);
        true
    }

    // -------------------------------------------------------- keys, wheel

    /// The cutting tools' keys. True when the key was one.
    pub(super) fn cut_key(&mut self, key: &str, m: Modifiers, cx: &mut Context<Self>) -> bool {
        let plain = !m.control && !m.platform && !m.alt;
        if key == "k" && plain && !self.paint && self.model.is_some() {
            self.start_cut("knife", cx);
            return true;
        }
        if self.looping
            && plain
            && let Some(n) = key.parse::<u32>().ok().filter(|n| (1..=9).contains(n))
        {
            self.cut.loops = n;
            cx.notify();
            return true;
        }
        let Some(tool) = self.cut.tool.clone() else { return false };
        match key {
            "enter" => return self.finish_cut(cx),
            "escape" => {
                let fresh = match tool {
                    Cutter::Knife(p) if !p.is_empty() => Some(Cutter::Knife(Vec::new())),
                    Cutter::Multi(s) if !s.is_empty() => Some(Cutter::Multi(Vec::new())),
                    Cutter::Bisect(Some(_)) => Some(Cutter::Bisect(None)),
                    _ => None,
                };
                match fresh {
                    Some(t) => {
                        self.cut.tool = Some(t);
                        self.cut.lines.clear();
                        cx.notify();
                    }
                    None => self.drop_cut(cx),
                }
            }
            "backspace" => match tool {
                Cutter::Knife(mut p) => {
                    p.pop();
                    self.cut.tool = Some(Cutter::Knife(p));
                }
                Cutter::Multi(mut s) => {
                    s.pop();
                    self.cut.tool = Some(Cutter::Multi(s));
                }
                _ => {}
            },
            "c" if plain && matches!(tool, Cutter::Knife(_)) => self.cut.through ^= true,
            _ => return false,
        }
        if let Some((view, at)) = self.cut.hover {
            self.cut_hover(view, gpui::point(px(at[0]), px(at[1])), cx);
        }
        cx.notify();
        true
    }

    /// The wheel while a loop is about to be cut sets how many. True when
    /// it was taken.
    pub(super) fn cut_wheel(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) -> bool {
        if !self.looping || e.modifiers.alt {
            return false;
        }
        let lines = f32::from(e.delta.pixel_delta(px(20.)).y) / 20.;
        if lines.abs() < 0.5 {
            return true;
        }
        let up = lines > 0.;
        self.cut.loops = if up { self.cut.loops + 1 } else { self.cut.loops.saturating_sub(1) }
            .clamp(1, bhippi_game::studio::geom::cut::MAX_LOOPS);
        cx.notify();
        true
    }

    // -------------------------------------------------------------- show

    /// The loop or loops about to be cut, in the view's space.
    pub(super) fn loop_preview(&self, edge: u32, t: f32) -> Vec<[V3; 2]> {
        let Some(model) = &self.model else { return Vec::new() };
        if self.cut.loops <= 1 {
            model.loop_lines(edge, t)
        } else {
            model.loop_cuts_lines(edge, self.cut.loops, (t * 2. - 1.).clamp(-0.98, 0.98))
        }
    }

    /// What lies over a view while a cutting tool is in hand: the cut as
    /// it would be, the places clicked and the one under the pointer.
    pub(super) fn cut_over(
        &self,
        view: usize,
        lens: &Lens,
        lines: &mut Vec<[V2; 2]>,
        dots: &mut Vec<V2>,
    ) {
        let Some(tool) = &self.cut.tool else { return };
        let on = |p: V3| lens.project(p);
        for [a, b] in &self.cut.lines {
            match (on(*a), on(*b)) {
                (Some(a), Some(b)) if a == b => dots.push(a),
                (Some(a), Some(b)) => lines.push([a, b]),
                _ => {}
            }
        }
        if let Cutter::Knife(points) = tool {
            dots.extend(points.iter().filter_map(|p| on(*p)));
        }
        if self.cut.hover.is_some_and(|h| h.0 == view) {
            dots.extend(self.cut.next.and_then(|n| on(n.at)));
            if let (Cutter::Bisect(Some((first, from))), Some((_, now))) = (tool, self.cut.hover)
                && *first == view
            {
                lines.push([*from, now]);
                dots.push(*from);
            }
        }
    }

    /// The card for the tool in hand: what it does, its keys, its options.
    pub(super) fn cut_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (label, hint) = match &self.cut.tool {
            Some(Cutter::Knife(p)) => ("Knife", knife_hint(p.len())),
            Some(Cutter::Multi(s)) => ("Multi-cut", multi_hint(s.len())),
            Some(Cutter::Bisect(None)) => ("Bisect", "Click the line's start"),
            Some(Cutter::Bisect(Some(_))) => ("Bisect", "Click the line's end"),
            Some(Cutter::VertexSlide(_)) => ("Vertex slide", "Point along an edge, click"),
            None if self.looping => ("Edge loop", "Wheel: loops · drag slides"),
            None => return None,
        };
        let muted = theme.text_muted;
        let toggle = |id: &'static str, glyph, on: bool, tip: &'static str| {
            button(id, glyph, on, theme).size(px(26.)).tooltip(tooltip(tip))
        };
        let mut card = group(theme)
            .pl(px(SPACE_SM))
            .gap(px(SPACE_XS))
            .text_size(px(TEXT_UI))
            .child(label)
            .child(
                div().min_w_0().truncate().text_size(px(TEXT_META)).text_color(muted).child(hint),
            );
        match &self.cut.tool {
            Some(Cutter::Knife(_)) => {
                card = card.child(divider(theme)).child(
                    toggle("cut-through", Icon::SeeThrough, self.cut.through, "Cut through (C)")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cut.through ^= true;
                            cx.notify();
                        })),
                );
            }
            Some(Cutter::Bisect(_)) => {
                card = card.child(divider(theme));
                for (id, glyph, keep, tip) in [
                    ("keep-both", Icon::Bisect, Keep::Both, "Keep both sides"),
                    ("keep-above", Icon::KeepFront, Keep::Above, "Keep the side above the line"),
                    ("keep-below", Icon::KeepBack, Keep::Below, "Keep the side below the line"),
                ] {
                    card = card.child(toggle(id, glyph, self.cut.keep == keep, tip).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.cut.keep = keep;
                            cx.notify();
                        }),
                    ));
                }
                let can_fill = self.cut.keep != Keep::Both;
                card = card.child(divider(theme)).child(
                    toggle("cut-fill", Icon::FillCut, self.cut.fill && can_fill, "Fill the cut")
                        .when(!can_fill, |b| b.opacity(0.36))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cut.fill ^= true;
                            cx.notify();
                        })),
                );
            }
            None => {
                let loops = self.cut.loops;
                let step = |id, glyph, tip: &'static str, by: i32, cx: &mut Context<Self>| {
                    button(id, glyph, false, theme).size(px(26.)).tooltip(tooltip(tip)).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let n = this.cut.loops as i32 + by;
                            this.cut.loops = n.clamp(1, 64) as u32;
                            cx.notify();
                        }),
                    )
                };
                card = card
                    .child(divider(theme))
                    .child(step("loops-less", Icon::ChevronLeft, "Fewer loops", -1, cx))
                    .child(div().min_w(px(28.)).flex().justify_center().child(loops.to_string()))
                    .child(step("loops-more", Icon::ChevronRight, "More loops", 1, cx));
            }
            _ => {}
        }
        Some(
            card.child(
                button("cut-done", Icon::Close, false, theme)
                    .size(px(26.))
                    .tooltip(tooltip("Put the tool down (Esc)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.looping {
                            this.set_tool(this.manip_tool, cx);
                        }
                        this.drop_cut(cx);
                    })),
            ),
        )
    }
}

fn knife_hint(points: usize) -> &'static str {
    match points {
        0 => "Click on the model to start",
        1 => "Click the next point",
        _ => "Enter cuts · Esc stops",
    }
}

fn multi_hint(stops: usize) -> &'static str {
    match stops {
        0 => "Click an edge · Ctrl: loop",
        1 => "Click the next edge",
        _ => "Enter cuts · Esc stops",
    }
}

impl StudioView {
    /// The model was edited: ids may be new, so places clicked go.
    pub(super) fn cut_model_changed(&mut self) {
        self.cut.lines.clear();
        self.cut.next = None;
        self.cut.tool = match self.cut.tool.take() {
            Some(Cutter::Knife(_)) => Some(Cutter::Knife(Vec::new())),
            Some(Cutter::Multi(_)) => Some(Cutter::Multi(Vec::new())),
            Some(Cutter::Bisect(_)) => Some(Cutter::Bisect(None)),
            Some(Cutter::VertexSlide(_)) | None => None,
        };
    }
}
