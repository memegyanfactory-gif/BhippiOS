//! What the editor shows over the game: its views with their cameras, what
//! is selected, and the last picture of each view. The IDs in a picture are
//! local to it; only stable IDs survive a new draw.
use std::collections::HashMap;

use super::views::{Bounds, Eye, Views};
use super::{M4, V3, math, studio};
use crate::control::{Gizmo, GizmoPlace, Shading, ViewCamera, ViewState};
use crate::world::{StableId, World};

/// Between the four views (BGRA).
const BETWEEN: [u8; 4] = [24, 22, 21, 255];

/// What a view's picture was drawn from besides the scene. The same again
/// needs no drawing.
#[derive(Clone, PartialEq)]
pub(super) struct Key {
    pub state: ViewState,
    pub rect: [u32; 4],
    pub eye: Eye,
    /// Marks of selected things are coloured: only where edges or marks show.
    pub chosen: Vec<(StableId, bool)>,
    pub depth: bool,
}

/// One view as last drawn. While things move it has a picture, but no IDs.
pub struct Shot {
    pub(super) key: Option<Key>,
    pub(super) eye: Eye,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) bgra: Vec<u8>,
    pub(super) ids: Vec<Option<StableId>>,
    pub(super) pixels: Vec<u32>,
    pub(super) depths: Vec<f32>,
    /// Edges have IDs of their own, over the faces'.
    pub(super) wires: bool,
}

impl Default for Shot {
    fn default() -> Self {
        let game = Eye::perspective(&math::IDENTITY, &Default::default(), 1.0);
        Self {
            key: None,
            eye: game,
            width: 0,
            height: 0,
            bgra: Vec::new(),
            ids: Vec::new(),
            pixels: Vec::new(),
            depths: Vec::new(),
            wires: false,
        }
    }
}

impl Shot {
    pub fn eye(&self) -> &Eye {
        &self.eye
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn named(&self, key: u32) -> Option<StableId> {
        self.ids
            .get((key & !(studio::EDGE | studio::MARK)).checked_sub(1)? as usize)
            .copied()
            .flatten()
    }

    /// The object at a pixel of the view; among edges the nearest one within
    /// a few pixels comes first.
    pub fn at(&self, [x, y]: [u32; 2]) -> Option<StableId> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let key = |x: i64, y: i64| {
            let inside = x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64;
            inside.then(|| self.pixels.get((y * self.width as i64 + x) as usize)).flatten().copied()
        };
        let (x, y) = (i64::from(x), i64::from(y));
        if self.wires {
            let around = (-4..=4i64).flat_map(|dy| (-4..=4i64).map(move |dx| (dx, dy)));
            let edge = around
                .filter(|(dx, dy)| dx * dx + dy * dy <= 20)
                .filter_map(|(dx, dy)| {
                    let k = key(x + dx, y + dy).filter(|k| k & studio::EDGE != 0)?;
                    Some((dx * dx + dy * dy, k))
                })
                .min_by_key(|(d, _)| *d);
            if let Some((_, k)) = edge {
                return self.named(k);
            }
        }
        self.named(key(x, y)?)
    }

    /// A pixel of the view as a place from -1 to 1, up being +.
    pub fn ndc(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [x / self.width.max(1) as f32 * 2.0 - 1.0, 1.0 - y / self.height.max(1) as f32 * 2.0]
    }

    /// A place of the world in pixels of the view.
    pub fn pixel(&self, p: V3) -> Option<[f32; 2]> {
        let [x, y] = self.eye.on(p)?;
        Some([(x * 0.5 + 0.5) * self.width as f32, (0.5 - y * 0.5) * self.height as f32])
    }

    /// What is drawn at a pixel of the view, in the world. Needs depths.
    pub fn surface(&self, pixel: [u32; 2]) -> Option<V3> {
        if pixel[0] >= self.width || pixel[1] >= self.height {
            return None;
        }
        let depth = *self.depths.get((pixel[1] * self.width + pixel[0]) as usize)?;
        let ndc = self.ndc(pixel.map(|v| v as f32 + 0.5));
        (depth < 1.0).then(|| self.eye.at_depth(ndc, depth))
    }
}

#[derive(Default)]
pub struct Selection {
    pub views: Views,
    /// Nothing but the views and the selection changed since the last
    /// picture: views that look the same keep theirs. Holds for one draw.
    pub keep: bool,
    /// More pictures follow at once: views that have to be drawn anew get no
    /// IDs, which the one after the last of them (without this) brings.
    /// Holds for one draw.
    pub quick: bool,
    selected: Option<StableId>,
    others: Vec<StableId>,
    focus: Option<M4>,
    /// Ask the next picture for its depths too (something is being placed).
    pub want_depth: bool,
    pub(super) size: (u32, u32),
    pub(super) shots: Vec<Shot>,
    /// Everything in the scene, for the flat views.
    pub(super) bounds: Option<Bounds>,
    /// All views in one picture as last shown, without those just drawn.
    pub(super) sheet: Vec<u8>,
    /// Their outlines in it.
    pub(super) lined: Vec<(StableId, bool)>,
    /// How many views the last draw drew anew.
    pub(super) drawn: usize,
}

impl Selection {
    /// Moves the first view's camera, outside the authored scene.
    pub fn navigate(&mut self, turn: [f32; 2], travel: [f32; 3], orbit: bool) {
        self.views.navigate(0, turn, travel, orbit, 1.0, None, self.size);
        self.focus = None;
    }

    /// Back from the zoom of `apply(None)`.
    pub fn unfocus(&mut self) {
        self.focus = None;
    }

    /// The views drawn anew for the last picture.
    pub fn drawn(&self) -> usize {
        self.drawn
    }

    /// Each view's camera in the last picture.
    pub fn cameras(&self) -> Vec<ViewCamera> {
        let eyes: Vec<Eye> = self.shots.iter().map(|s| s.eye).collect();
        self.views.cameras(&eyes, self.size)
    }

    fn rects(&self) -> Vec<[u32; 4]> {
        self.views.rects(self.size.0, self.size.1)
    }

    /// The view at a pixel of the picture, and the pixel in it.
    pub fn local(&self, pixel: [u32; 2]) -> (usize, [u32; 2]) {
        let i = self.views.at(self.size.0, self.size.1, pixel);
        let r = self.rects()[i];
        (i, [pixel[0].wrapping_sub(r[0]), pixel[1].wrapping_sub(r[1])])
    }

    pub fn shot(&self, view: usize) -> Option<&Shot> {
        self.shots.get(view)
    }

    /// The handles of the object that leads, in the active view.
    pub fn gizmo(&self, world: &World) -> Option<Gizmo> {
        let id = self.selected?;
        let e = world.entity(id)?;
        let parent = world.parent(e).map_or(math::IDENTITY, |p| world.world_matrix(p));
        let model = world.world_matrix(e);
        let active = if self.shots.len() > 1 { self.views.active() } else { 0 };
        let place = self.place(active, &model, &parent)?;
        Some(Gizmo {
            id,
            transform: world.get(e).copied().unwrap_or_default(),
            pivot: place.pivot,
            parent_axes: place.parent_axes,
            local_axes: place.local_axes,
            view: active,
            world: [model[3][0], model[3][1], model[3][2]],
            parent: [0, 1, 2].map(|c| [parent[c][0], parent[c][1], parent[c][2]]),
        })
    }

    /// The same handles in every view.
    pub fn places(&self, world: &World) -> Vec<GizmoPlace> {
        let Some(e) = self.selected.and_then(|id| world.entity(id)) else { return Vec::new() };
        let parent = world.parent(e).map_or(math::IDENTITY, |p| world.world_matrix(p));
        let model = world.world_matrix(e);
        (0..self.shots.len()).filter_map(|i| self.place(i, &model, &parent)).collect()
    }

    fn place(&self, view: usize, model: &M4, parent: &M4) -> Option<GizmoPlace> {
        let shot = self.shots.get(view)?;
        let rect = *self.rects().get(view)?;
        let matrix = math::mul(&shot.eye.proj(), &shot.eye.view());
        let centre = [model[3][0], model[3][1], model[3][2]];
        let (w, h) = (self.size.0.max(1) as f32, self.size.1.max(1) as f32);
        let part = rect.map(|v| v as f32);
        let project = |p| {
            let [x, y, _] = math::point(&matrix, p);
            [(part[0] + (0.5 + x * 0.5) * part[2]) / w, (part[1] + (0.5 - y * 0.5) * part[3]) / h]
        };
        let pivot = project(centre);
        let axes = |m: &M4| {
            [0, 1, 2].map(|a| {
                let dir = math::normalize([m[a][0], m[a][1], m[a][2]]);
                let q = project(math::add(centre, math::scale(dir, 0.01)));
                [q[0] - pivot[0], q[1] - pivot[1]]
            })
        };
        let on = shot.eye.on(centre);
        Some(GizmoPlace {
            pivot,
            parent_axes: axes(parent),
            local_axes: axes(model),
            visible: on.is_some_and(|p| p.iter().all(|v| v.abs() <= 1.0)),
        })
    }

    /// History refers to persistent IDs, never to frame-local indices.
    pub fn restore(&mut self, id: StableId) {
        self.choose(Some(id), &[]);
    }

    pub fn clear(&mut self) {
        self.choose(None, &[]);
    }

    /// The object that leads, and what else is selected.
    pub fn choose(&mut self, lead: Option<StableId>, others: &[StableId]) {
        if self.selected != lead {
            self.focus = None;
        }
        self.selected = lead;
        if self.others != others {
            self.others = others.to_vec();
        }
    }

    /// What is selected, with everything below it; true for the lead's.
    pub(super) fn chosen(&self, world: &World) -> HashMap<StableId, bool> {
        let mut out = HashMap::new();
        for (id, lead) in
            self.others.iter().map(|o| (*o, false)).chain(self.selected.map(|s| (s, true)))
        {
            let mut stack: Vec<_> = world.entity(id).into_iter().collect();
            while let Some(e) = stack.pop() {
                out.extend(world.stable_id(e).map(|s| (s, lead)));
                stack.extend_from_slice(world.children(e));
            }
        }
        out
    }

    /// Where something dropped at `pixel` stands: on the surface there, else
    /// on the ground (y = 0). `None` towards the sky. `flat` is the plane
    /// z = 0 of a 2D scene. Needs a picture drawn with `want_depth`.
    pub fn surface(&self, pixel: [u32; 2], flat: bool) -> Option<[f32; 3]> {
        let (view, local) = self.local(pixel);
        let shot = self.shots.get(view)?;
        if shot.depths.is_empty() || local[0] >= shot.width || local[1] >= shot.height {
            return None;
        }
        let (from, way) = shot.eye.ray(shot.ndc(local.map(|v| v as f32 + 0.5)));
        let meet = |axis: usize| {
            let t = -from[axis] / way[axis];
            (t.is_finite() && t > 0.0).then(|| math::add(from, math::scale(way, t)))
        };
        let at = if flat { meet(2) } else { shot.surface(local).or_else(|| meet(1)) }?;
        // What the preview says is what is saved, to the centimetre.
        let at = at.map(|v| (f64::from(v) * 100.0).round() as f32 / 100.0 + 0.0);
        at.iter().all(|v| v.is_finite() && v.abs() < 10_000.0).then_some(at)
    }

    /// The place of a point on the whole picture, 0 to 1 from its top left,
    /// as the view at `pixel` shows it.
    pub fn on_picture(&self, at: [f32; 3], pixel: [u32; 2]) -> [f32; 2] {
        let (view, _) = self.local(pixel);
        let (rect, size) = (self.rects()[view], [self.size.0, self.size.1]);
        let on = self.shots.get(view).and_then(|s| s.pixel(at)).unwrap_or([0.0; 2]);
        [0, 1].map(|i| (rect[i] as f32 + on[i]) / size[i].max(1) as f32)
    }

    pub fn has_depth(&self) -> bool {
        !self.shots.is_empty() && self.shots.iter().all(|s| !s.depths.is_empty())
    }

    pub fn selected(&self) -> Option<StableId> {
        self.selected
    }

    pub fn others(&self) -> &[StableId] {
        &self.others
    }

    pub(super) fn zoom(&self) -> M4 {
        self.focus.unwrap_or(math::IDENTITY)
    }

    /// The object at a pixel of the picture, and the view it is in.
    pub fn under(&self, pixel: [u32; 2]) -> (usize, Option<StableId>) {
        let (view, local) = self.local(pixel);
        (view, self.shots.get(view).and_then(|s| s.at(local)))
    }

    /// Return whether the editor needs a new frame.
    pub fn apply(&mut self, pixel: Option<[u32; 2]>) -> bool {
        if self.shots.is_empty() {
            return false;
        }
        if let Some([x, y]) = pixel {
            if x >= self.size.0 || y >= self.size.1 {
                return false;
            }
            let next = self.under([x, y]).1;
            let changed = self.selected != next || !self.others.is_empty();
            self.selected = next;
            self.others.clear();
            return changed;
        }
        // F again restores the scene camera. The simulation is never mutated.
        if self.focus.take().is_some() {
            return true;
        }
        let Some(selected) = self.selected else {
            return false;
        };
        let shot = &self.shots[0];
        let (w, h) = (shot.width as usize, shot.height as usize);
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (i, key) in shot.pixels.iter().enumerate() {
            if shot.named(*key) == Some(selected) {
                left = left.min(i % w);
                top = top.min(i / w);
                right = right.max(i % w + 1);
                bottom = bottom.max(i / w + 1);
            }
        }
        if right <= left || bottom <= top {
            return false;
        }
        let mut m = math::IDENTITY;
        let zoom = 0.75 * (w as f32 / (right - left) as f32).min(h as f32 / (bottom - top) as f32);
        m[0][0] = zoom;
        m[1][1] = zoom;
        m[3][0] = zoom * (1.0 - (left + right) as f32 / w as f32);
        m[3][1] = zoom * ((top + bottom) as f32 / h as f32 - 1.0);
        self.focus = Some(m);
        true
    }

    /// Maya's green (and white) where the host knows of several views.
    pub(super) fn lead_colour(&self) -> [u8; 4] {
        if self.views.chosen() { [163, 255, 67, 255] } else { [35, 185, 255, 255] }
    }

    /// Every pixel has an ID to pick by.
    pub fn has_ids(&self) -> bool {
        !self.shots.is_empty() && self.shots.iter().all(|s| !s.pixels.is_empty())
    }

    /// All views in one picture, with the outline of what is selected. Only
    /// the views `fresh` changed since the last time, unless `all`.
    pub(super) fn compose(
        &mut self,
        chosen: &HashMap<StableId, bool>,
        fresh: &[bool],
        all: bool,
        out: &mut [u8],
    ) {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if let [one] = self.shots.as_slice() {
            // A view just drawn is in `out` already.
            if !fresh[0] {
                out.copy_from_slice(&one.bgra);
            }
            self.sheet.clear();
            return self.outline(one, chosen, out, (0, 0), w);
        }
        let mut sheet = std::mem::take(&mut self.sheet);
        let all = all || sheet.len() != out.len();
        if all {
            sheet.resize(out.len(), 0);
            for p in sheet.as_chunks_mut::<4>().0 {
                *p = BETWEEN;
            }
        }
        debug_assert_eq!(sheet.len(), w * h * 4);
        for (i, (shot, [x, y, sw, sh])) in self.shots.iter().zip(self.rects()).enumerate() {
            if !all && !fresh[i] {
                continue;
            }
            let [x, y, sw, sh] = [x, y, sw, sh].map(|v| v as usize);
            for row in 0..sh {
                let to = ((y + row) * w + x) * 4;
                let from = row * sw * 4;
                sheet[to..to + sw * 4].copy_from_slice(&shot.bgra[from..from + sw * 4]);
            }
            self.outline(shot, chosen, &mut sheet, (x, y), w);
        }
        out.copy_from_slice(&sheet);
        self.sheet = sheet;
    }

    fn outline(
        &self,
        shot: &Shot,
        chosen: &HashMap<StableId, bool>,
        out: &mut [u8],
        (ox, oy): (usize, usize),
        stride: usize,
    ) {
        let wires = shot.key.as_ref().is_some_and(|k| k.state.shading == Shading::Wire);
        // Without IDs the GPU drew it already.
        if wires || chosen.is_empty() || shot.pixels.is_empty() {
            return;
        }
        // 0 for what is not selected, 1 for the lead, 2 for the rest.
        let mut class = vec![0u8; shot.ids.len() + 1];
        for (c, id) in class[1..].iter_mut().zip(&shot.ids) {
            *c = match id.and_then(|id| chosen.get(&id)) {
                Some(true) => 1,
                Some(false) => 2,
                None => 0,
            };
        }
        if class.iter().all(|c| *c == 0) {
            return;
        }
        let lead = self.lead_colour();
        let (w, h) = (shot.width as usize, shot.height as usize);
        // Marks have colours of their own and cut nothing out of an outline.
        const MARK: u8 = 3;
        let at = |i: usize| {
            let key = shot.pixels[i] & !studio::EDGE;
            let mark = key & studio::MARK != 0;
            if mark { MARK } else { class.get(key as usize).copied().unwrap_or(0) }
        };
        for i in 0..shot.pixels.len() {
            let own = at(i);
            if own == 0 || own == MARK {
                continue;
            }
            let (x, y) = (i % w, i / w);
            if (1..=2).any(|d| {
                x < d
                    || y < d
                    || x + d >= w
                    || y + d >= h
                    || [i - d, i + d, i - w * d, i + w * d].iter().any(|&j| {
                        let next = at(j);
                        next != own && next != MARK
                    })
            }) {
                let to = ((oy + y) * stride + ox + x) * 4;
                let color = if own == 1 { lead } else { [255; 4] };
                out[to..to + 4].copy_from_slice(&color);
            }
        }
    }
}
