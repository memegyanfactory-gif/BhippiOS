//! Visible scene IDs are local to one published editor frame. Only the
//! stable ID and optional camera framing survive a new draw.
use super::{M4, math};
use crate::world::StableId;

#[derive(Default)]
pub struct Selection {
    pub(crate) ids: Vec<Option<StableId>>,
    pub(crate) pixels: Vec<u32>,
    pub(crate) width: u32,
    selected: Option<StableId>,
    focus: Option<M4>,
    pub(super) view_proj: M4,
    /// Ask the next picture for its depths too (something is being placed).
    pub want_depth: bool,
    pub(super) depths: Vec<f32>,
}

impl Selection {
    pub fn gizmo(&self, world: &crate::world::World) -> Option<crate::control::Gizmo> {
        let id = self.selected?;
        let e = world.entity(id)?;
        let model = world.world_matrix(e);
        let parent = world.parent(e).map_or(math::IDENTITY, |p| world.world_matrix(p));
        let centre = [model[3][0], model[3][1], model[3][2]];
        let project = |p| {
            let [x, y, _] = math::point(&self.view_proj, p);
            [0.5 + x * 0.5, 0.5 - y * 0.5]
        };
        let pivot = project(centre);
        let axes = |m: M4| {
            [0, 1, 2].map(|a| {
                let dir = math::normalize([m[a][0], m[a][1], m[a][2]]);
                let q = project(math::add(centre, math::scale(dir, 0.01)));
                [q[0] - pivot[0], q[1] - pivot[1]]
            })
        };
        Some(crate::control::Gizmo {
            id,
            transform: world.get(e).copied().unwrap_or_default(),
            pivot,
            parent_axes: axes(parent),
            local_axes: axes(model),
        })
    }

    /// History refers to persistent IDs, never to frame-local indices.
    pub fn restore(&mut self, id: StableId) {
        if self.selected != Some(id) {
            self.focus = None;
        }
        self.selected = Some(id);
    }

    pub fn clear(&mut self) {
        self.selected = None;
        self.focus = None;
    }

    /// Where something dropped at `pixel` stands: on the surface there, else
    /// on the ground (y = 0). `None` towards the sky. `flat` is the plane
    /// z = 0 of a 2D scene. Needs a picture drawn with `want_depth`.
    pub fn surface(&self, [x, y]: [u32; 2], flat: bool) -> Option<[f32; 3]> {
        let w = self.width;
        let h = (self.depths.len() as u32).checked_div(w)?;
        if x >= w || y >= h {
            return None;
        }
        let back = math::invert(&self.view_proj);
        let ndc = |z| {
            let (fx, fy) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            math::point(&back, [fx * 2.0 - 1.0, 1.0 - fy * 2.0, z])
        };
        let at = if flat {
            let p = ndc(0.5);
            [p[0], p[1], 0.0]
        } else {
            let depth = self.depths[(y * w + x) as usize];
            if depth < 1.0 {
                ndc(depth)
            } else {
                let (a, b) = (ndc(0.0), ndc(0.9));
                let t = a[1] / (a[1] - b[1]);
                if !(t.is_finite() && t > 0.0) {
                    return None;
                }
                math::add(a, math::scale(math::sub(b, a), t))
            }
        };
        // What the preview says is what is saved, to the centimetre.
        let at = at.map(|v| (f64::from(v) * 100.0).round() as f32 / 100.0 + 0.0);
        at.iter().all(|v| v.is_finite() && v.abs() < 10_000.0).then_some(at)
    }

    /// The place of a point on the picture, 0 to 1 from its top left.
    pub fn on_picture(&self, at: [f32; 3]) -> [f32; 2] {
        let [x, y, _] = math::point(&self.view_proj, at);
        [0.5 + x * 0.5, 0.5 - y * 0.5]
    }

    pub fn has_depth(&self) -> bool {
        !self.depths.is_empty()
    }

    pub fn selected(&self) -> Option<StableId> {
        self.selected
    }

    pub(super) fn projection(&self) -> M4 {
        self.focus.unwrap_or(math::IDENTITY)
    }

    fn at(&self, i: usize) -> Option<StableId> {
        let key = *self.pixels.get(i)?;
        self.ids.get(key.checked_sub(1)? as usize).copied().flatten()
    }

    /// Return whether the editor needs a new frame.
    pub fn apply(&mut self, pixel: Option<[u32; 2]>) -> bool {
        if self.width == 0 {
            return false;
        }
        let w = self.width as usize;
        if let Some([x, y]) = pixel {
            if x >= self.width || y as usize >= self.pixels.len() / w {
                return false;
            }
            let next = self.at(y as usize * w + x as usize);
            let changed = self.selected != next;
            self.selected = next;
            return changed;
        }
        // F again restores the scene camera. The simulation is never mutated.
        if self.focus.take().is_some() {
            return true;
        }
        let Some(selected) = self.selected else {
            return false;
        };
        let h = self.pixels.len() / w;
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for i in 0..self.pixels.len() {
            if self.at(i) == Some(selected) {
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

    pub(super) fn outline(&self, bgra: &mut [u8]) {
        let Some(selected) = self.selected else {
            return;
        };
        let w = self.width as usize;
        let h = self.pixels.len() / w;
        for i in 0..self.pixels.len() {
            if self.at(i) != Some(selected) {
                continue;
            }
            let (x, y) = (i % w, i / w);
            if (1..=2).any(|d| {
                x < d
                    || y < d
                    || x + d >= w
                    || y + d >= h
                    || [i - d, i + d, i - w * d, i + w * d]
                        .iter()
                        .any(|&j| self.at(j) != Some(selected))
            }) {
                bgra[4 * i..4 * i + 4].copy_from_slice(&[35, 185, 255, 255]);
            }
        }
    }
}
