//! The editor's cameras and how its views share the picture. There is one
//! camera for each [`ViewKind`], outside the authored scene.
use super::{Camera, M4, V3, math};
use crate::control::{ViewCamera, ViewKind, ViewState};
use math::{add, cross, dot, normalize, scale, sub};

/// Pixels between the four views.
pub const GAP: u32 = 2;
/// How far ahead the orbit point is before anything says better.
const AHEAD: f32 = 6.0;

/// The corners of a box in the world.
pub type Bounds = [V3; 2];

pub fn join(a: Option<Bounds>, b: Bounds) -> Option<Bounds> {
    let a = a.unwrap_or(b);
    Some([[0, 1, 2].map(|i| a[0][i].min(b[0][i])), [0, 1, 2].map(|i| a[1][i].max(b[1][i]))])
}

pub fn corners([lo, hi]: Bounds) -> [V3; 8] {
    std::array::from_fn(|i| [0, 1, 2].map(|a| if i >> a & 1 == 0 { lo[a] } else { hi[a] }))
}

/// One camera as it draws: exact rays and places, without inverting
/// matrices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub kind: ViewKind,
    pub pos: V3,
    pub forward: V3,
    pub right: V3,
    pub up: V3,
    pub flat: bool,
    /// Half the height: of the view in metres when flat, else one metre ahead.
    pub half: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    /// Radians; 0 when flat.
    pub fov: f32,
    /// Zoomed into a part of the picture.
    pub zoom: M4,
}

impl Eye {
    fn new(kind: ViewKind, pos: V3, forward: V3, up: V3, aspect: f32) -> Self {
        let view = math::look_to(pos, forward, up);
        Self {
            kind,
            pos,
            forward,
            right: [view[0][0], view[1][0], view[2][0]],
            up: [view[0][1], view[1][1], view[2][1]],
            flat: false,
            half: 1.0,
            aspect,
            near: 0.1,
            far: 500.0,
            fov: 0.0,
            zoom: math::IDENTITY,
        }
    }

    /// Through a camera that stands as `m`.
    pub fn perspective(m: &M4, lens: &Camera, aspect: f32) -> Self {
        let forward = normalize([-m[2][0], -m[2][1], -m[2][2]]);
        let up = normalize([m[1][0], m[1][1], m[1][2]]);
        let fov = lens.fov.to_radians();
        Self {
            half: (fov / 2.0).tan(),
            near: lens.near,
            far: lens.far,
            fov,
            ..Self::new(ViewKind::Persp, [m[3][0], m[3][1], m[3][2]], forward, up, aspect)
        }
    }

    /// The camera of a 2D game.
    pub fn sprites(m: &M4, height: f32, aspect: f32) -> Self {
        let pos = [m[3][0], m[3][1], 100.0];
        Self {
            flat: true,
            half: height / 2.0,
            near: 0.0,
            far: 200.0,
            ..Self::new(ViewKind::Front, pos, [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], aspect)
        }
    }

    /// A flat view of `centre`, deep enough for all of `bounds`.
    fn flat(kind: ViewKind, centre: V3, height: f32, aspect: f32, bounds: Option<Bounds>) -> Self {
        let (forward, up) = axes(kind);
        let mut reach = [-height, height];
        for c in bounds.map(corners).iter().flatten() {
            let d = dot(sub(*c, centre), forward);
            reach = [reach[0].min(d), reach[1].max(d)];
        }
        let room = 1.0 + (reach[1] - reach[0]) * 0.01;
        let pos = add(centre, scale(forward, reach[0] - room));
        Self {
            flat: true,
            half: height / 2.0,
            near: 0.0,
            far: reach[1] - reach[0] + 2.0 * room,
            ..Self::new(kind, pos, forward, up, aspect)
        }
    }

    pub fn view(&self) -> M4 {
        math::look_to(self.pos, self.forward, self.up)
    }

    pub fn proj(&self) -> M4 {
        let proj = if self.flat {
            let (h, w) = (self.half, self.half * self.aspect);
            math::ortho(-w, w, -h, h, self.near, self.far)
        } else {
            math::perspective(self.fov, self.aspect, self.near, self.far)
        };
        math::mul(&self.zoom, &proj)
    }

    /// Where the ray through a place of the picture (-1 to 1, up is +)
    /// starts, and where it goes for each metre ahead.
    pub fn ray(&self, [x, y]: [f32; 2]) -> (V3, V3) {
        let x = (x - self.zoom[3][0]) / self.zoom[0][0] * self.half * self.aspect;
        let y = (y - self.zoom[3][1]) / self.zoom[1][1] * self.half;
        let aside = add(scale(self.right, x), scale(self.up, y));
        if self.flat {
            (add(self.pos, aside), self.forward)
        } else {
            (self.pos, add(self.forward, aside))
        }
    }

    /// The place a depth of the picture stands for.
    pub fn at_depth(&self, ndc: [f32; 2], depth: f32) -> V3 {
        let (n, f) = (self.near, self.far);
        let ahead = if self.flat { n + depth * (f - n) } else { n * f / (f - depth * (f - n)) };
        let (from, way) = self.ray(ndc);
        add(from, scale(way, ahead))
    }

    /// How far ahead a place is.
    pub fn ahead(&self, p: V3) -> f32 {
        dot(sub(p, self.pos), self.forward)
    }

    /// A place on the picture, -1 to 1; none when it is behind the camera.
    pub fn on(&self, p: V3) -> Option<[f32; 2]> {
        let ahead = self.ahead(p);
        if !self.flat && ahead <= self.near * 0.5 {
            return None;
        }
        let d = sub(p, self.pos);
        let h = if self.flat { self.half } else { self.half * ahead };
        let (x, y) = (dot(d, self.right) / (h * self.aspect), dot(d, self.up) / h);
        Some([x * self.zoom[0][0] + self.zoom[3][0], y * self.zoom[1][1] + self.zoom[3][1]])
    }

    /// The same by how far a place is, whichever way the eye looks.
    pub fn pixel_at(&self, p: V3, height: u32) -> f32 {
        let off = sub(p, self.pos);
        let far = if self.flat { 1.0 } else { dot(off, off).sqrt().max(self.near) };
        2.0 * self.half * far / self.zoom[1][1] / height.max(1) as f32
    }

    /// Metres one pixel covers at a place, in a view `height` pixels high.
    pub fn pixel(&self, p: V3, height: u32) -> f32 {
        let deep = if self.flat { 1.0 } else { self.ahead(p).abs().max(self.near) };
        2.0 * self.half * deep / self.zoom[1][1] / height.max(1) as f32
    }
}

/// Which way a flat view looks, and what is up in it.
fn axes(kind: ViewKind) -> (V3, V3) {
    match kind {
        ViewKind::Top => ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
        ViewKind::Side => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ViewKind::Front | ViewKind::Persp => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
    }
}

/// The views' layout and every camera.
#[derive(Clone, Debug)]
pub struct Views {
    list: Vec<ViewState>,
    active: usize,
    /// The perspective camera once it left the game's own.
    free: Option<M4>,
    /// The game's camera as last drawn.
    pub(super) game: Option<M4>,
    pub(super) lens: Camera,
    distance: Option<f32>,
    /// Middle and height of the flat views.
    flat: [Option<(V3, f32)>; 3],
    /// A host that knows of views said how it wants them.
    chosen: bool,
}

impl Default for Views {
    fn default() -> Self {
        Self {
            list: vec![ViewState::default()],
            active: 0,
            free: None,
            game: None,
            lens: Camera::default(),
            distance: None,
            flat: [None; 3],
            chosen: false,
        }
    }
}

fn slot(kind: ViewKind) -> Option<usize> {
    match kind {
        ViewKind::Persp => None,
        ViewKind::Top => Some(0),
        ViewKind::Front => Some(1),
        ViewKind::Side => Some(2),
    }
}

impl Views {
    /// One view or four; anything else is cut or filled up to that.
    pub fn set(&mut self, mut list: Vec<ViewState>, active: usize) {
        let n = if list.len() > 1 { 4 } else { 1 };
        list.resize(n, ViewState::default());
        self.active = active.min(n - 1);
        self.list = list;
        self.chosen = true;
    }

    pub fn list(&self) -> &[ViewState] {
        &self.list
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn chosen(&self) -> bool {
        self.chosen
    }

    /// Only the game's picture shows its HUD.
    pub fn shows_hud(&self) -> bool {
        self.list.len() == 1 && self.list[0].kind == ViewKind::Persp
    }

    /// Back to the cameras of a scene just opened.
    pub fn forget_cameras(&mut self) {
        *self = Self {
            list: std::mem::take(&mut self.list),
            active: self.active,
            chosen: self.chosen,
            ..Default::default()
        };
    }

    /// Each view's part of the picture: x, y, width, height.
    pub fn rects(&self, w: u32, h: u32) -> Vec<[u32; 4]> {
        if self.list.len() == 1 || w < GAP + 2 || h < GAP + 2 {
            return vec![[0, 0, w, h]];
        }
        let (l, t) = ((w - GAP) / 2, (h - GAP) / 2);
        let (x, y) = (l + GAP, t + GAP);
        vec![[0, 0, l, t], [x, 0, w - x, t], [0, y, l, h - y], [x, y, w - x, h - y]]
    }

    /// The view a place of the picture is in; the gap belongs to the one before.
    pub fn at(&self, w: u32, h: u32, [x, y]: [u32; 2]) -> usize {
        let rects = self.rects(w, h);
        let Some(last) = rects.get(3) else { return 0 };
        usize::from(x >= last[0]) + 2 * usize::from(y >= last[1])
    }

    pub(super) fn eye(&self, i: usize, aspect: f32, bounds: Option<Bounds>) -> Eye {
        let kind = self.list[i.min(self.list.len() - 1)].kind;
        if let Some(s) = slot(kind) {
            let (centre, height) = self.flat[s].unwrap_or(([0.0; 3], 12.0));
            return Eye::flat(kind, centre, height, aspect, bounds);
        }
        let mut lens = self.lens.clone();
        if self.free.is_some() {
            // Editing goes nearer and further than the game's camera does.
            let d = self.distance();
            lens.near = lens.near.min(d * 0.05).max(0.001);
            lens.far = lens.far.max(d * 8.0);
        }
        let m = self.free.or(self.game).unwrap_or(math::IDENTITY);
        Eye::perspective(&m, &lens, aspect)
    }

    fn distance(&self) -> f32 {
        self.distance.unwrap_or(AHEAD)
    }

    /// How far ahead of the perspective camera the point worked on is.
    pub fn ahead(&self) -> f32 {
        self.distance()
    }

    /// What the views show before anyone moved them: `all` of the scene in
    /// the flat ones, and orbiting around what stands before the camera.
    pub(super) fn settle(&mut self, all: Option<Bounds>, places: impl Iterator<Item = V3>) {
        if self.distance.is_none() && !self.list.is_empty() {
            let m = self.free.or(self.game).unwrap_or(math::IDENTITY);
            let eye = Eye::perspective(&m, &self.lens, 1.6);
            let mut ahead: Vec<f32> = places
                .filter(|p| eye.on(*p).is_some_and(|n| n[0].abs() < 0.6 && n[1].abs() < 0.6))
                .map(|p| eye.ahead(p))
                .filter(|d| d.is_finite())
                .collect();
            ahead.sort_by(f32::total_cmp);
            self.distance = ahead.get(ahead.len() / 3).map(|d| d.clamp(1.0, 60.0));
        }
        for v in &self.list {
            let Some(s) = slot(v.kind) else { continue };
            if self.flat[s].is_none() {
                let [lo, hi] = all.unwrap_or([[-5.0; 3], [5.0; 3]]);
                let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f32::max);
                let mut centre = scale(add(lo, hi), 0.5);
                if size > 40.0 {
                    // A far backdrop would leave the part worked on a speck.
                    let m = self.free.or(self.game).unwrap_or(math::IDENTITY);
                    let eye = Eye::perspective(&m, &self.lens, 1.6);
                    let ahead = add(eye.pos, scale(eye.forward, self.distance()));
                    centre = [0, 1, 2].map(|i| ahead[i].clamp(lo[i], hi[i]));
                }
                self.flat[s] = Some((centre, (size * 1.25).clamp(4.0, 40.0)));
            }
        }
    }

    /// Moves a view's camera: see `Command::Navigate`. `at` is a place of
    /// the whole picture of `size` pixels, 0 to 1.
    #[allow(clippy::too_many_arguments)]
    pub fn navigate(
        &mut self,
        view: usize,
        turn: [f32; 2],
        travel: [f32; 3],
        orbit: bool,
        zoom: f32,
        at: Option<[f32; 2]>,
        size: (u32, u32),
    ) {
        let known = turn.iter().chain(&travel).chain([&zoom]).chain(at.iter().flatten());
        let Some(state) = self.list.get(view).copied() else { return };
        if !known.into_iter().all(|x| x.is_finite()) || zoom <= 0.0 {
            return;
        }
        let rect = self.rects(size.0, size.1).get(view).copied().unwrap_or([0, 0, 1, 1]);
        let aspect = rect[2].max(1) as f32 / rect[3].max(1) as f32;
        // The place in the view, -1 to 1.
        let at = at.map_or([0.0; 2], |[x, y]| {
            let x = (x * size.0 as f32 - rect[0] as f32) / rect[2].max(1) as f32;
            let y = (y * size.1 as f32 - rect[1] as f32) / rect[3].max(1) as f32;
            [(x * 2.0 - 1.0).clamp(-1.0, 1.0), (1.0 - y * 2.0).clamp(-1.0, 1.0)]
        });
        if let Some(s) = slot(state.kind) {
            let (mut centre, height) = self.flat[s].unwrap_or(([0.0; 3], 12.0));
            let (forward, up) = axes(state.kind);
            let right = cross(forward, up);
            let aside = |x: f32, y: f32| add(scale(right, x), scale(up, y));
            centre = add(centre, aside(travel[0] * height, travel[1] * height));
            let next = (height * zoom).clamp(0.01, 100_000.0);
            let kept = (height - next) / 2.0;
            centre = add(centre, aside(at[0] * kept * aspect, at[1] * kept));
            self.flat[s] = Some((centre, next));
            return;
        }
        let Some(m) = self.free.or(self.game) else { return };
        let old = normalize([-m[2][0], -m[2][1], -m[2][2]]);
        let yaw = old[0].atan2(-old[2]) + turn[0];
        let pitch = (old[1].clamp(-1., 1.).asin() - turn[1]).clamp(-1.56, 1.56);
        let dir = [yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()];
        let world_up = [0., 1., 0.];
        let right = normalize(cross(dir, world_up));
        let up = cross(right, dir);
        let distance = self.distance();
        let mut eye = [m[3][0], m[3][1], m[3][2]];
        if orbit {
            eye = add(eye, scale(sub(old, dir), distance));
        }
        // Orbiting hands slide along the picture; flying rises straight up.
        let rise = if orbit { up } else { world_up };
        eye = add(
            eye,
            add(scale(right, travel[0]), add(scale(rise, travel[1]), scale(dir, travel[2]))),
        );
        if zoom != 1.0 {
            let next = (distance * zoom).clamp(0.02, 20_000.0);
            let half = (self.lens.fov.to_radians() / 2.0).tan();
            let aside = add(scale(right, at[0] * half * aspect), scale(up, at[1] * half));
            eye = add(eye, scale(add(dir, aside), distance - next));
            self.distance = Some(next);
        }
        self.free = Some(math::invert(&math::look_to(eye, dir, world_up)));
    }

    /// Moves the cameras so that `what` fills them: of one view, or of all.
    pub fn frame(&mut self, what: Bounds, view: Option<usize>, size: (u32, u32)) {
        let middle = scale(add(what[0], what[1]), 0.5);
        let half = scale(sub(what[1], what[0]), 0.5);
        if !middle.iter().chain(&half).all(|v| v.is_finite()) {
            return;
        }
        let rects = self.rects(size.0, size.1);
        for (i, rect) in rects.iter().enumerate() {
            if view.is_some_and(|v| v != i) {
                continue;
            }
            let aspect = rect[2].max(1) as f32 / rect[3].max(1) as f32;
            let kind = self.list[i].kind;
            if let Some(s) = slot(kind) {
                let (forward, up) = axes(kind);
                let across = |a: V3| (0..3).map(|k| (a[k] * half[k]).abs()).sum::<f32>();
                let tall = across(up).max(across(cross(forward, up)) / aspect);
                self.flat[s] = Some((middle, (tall * 2.0 * 1.25).max(0.05)));
                continue;
            }
            let Some(m) = self.free.or(self.game) else { continue };
            let dir = normalize([-m[2][0], -m[2][1], -m[2][2]]);
            let radius = dot(half, half).sqrt().max(0.02);
            let t = (self.lens.fov.to_radians() / 2.0).tan();
            let narrow = (t * aspect.min(1.0)).atan();
            let distance = radius / narrow.sin() * 1.05;
            let eye = sub(middle, scale(dir, distance));
            self.free = Some(math::invert(&math::look_to(eye, dir, [0.0, 1.0, 0.0])));
            self.distance = Some(distance);
        }
    }

    /// The cameras as the host is told of them.
    pub fn cameras(&self, eyes: &[Eye], size: (u32, u32)) -> Vec<ViewCamera> {
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let rects = self.rects(size.0, size.1);
        let told = eyes.iter().zip(rects).map(|(e, r)| {
            let [x, y, rw, rh] = r.map(|v| v as f32);
            ViewCamera {
                kind: e.kind,
                rect: [x / w, y / h, rw / w, rh / h],
                right: e.right,
                up: e.up,
                forward: e.forward,
                position: e.pos,
                ortho_height: if e.flat { e.half * 2.0 } else { 0.0 },
                fov: e.fov.to_degrees(),
                distance: self.distance(),
            }
        });
        told.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: V3, b: V3) -> bool {
        sub(a, b).iter().all(|d| d.abs() < 1e-3)
    }

    fn four() -> Views {
        let mut v = Views { game: Some(math::IDENTITY), ..Default::default() };
        let of = |kind| ViewState { kind, ..Default::default() };
        v.set([ViewKind::Top, ViewKind::Persp, ViewKind::Front, ViewKind::Side].map(of).into(), 1);
        v
    }

    #[test]
    fn empty_space_navigation_works_without_a_selection() {
        let mut v = Views { game: Some(math::IDENTITY), ..Default::default() };
        let mut go = |turn, travel| {
            v.navigate(0, turn, travel, false, 1.0, None, (100, 100));
            v.free.unwrap()
        };
        let m = go([0.; 2], [0., 0., 2.]);
        assert!((m[3][2] + 2.).abs() < 1e-5);
        let m = go([std::f32::consts::FRAC_PI_2, 0.], [0., 1., 1.]);
        assert!((m[3][0] - 1.).abs() < 1e-5 && (m[3][1] - 1.).abs() < 1e-5);
        assert!(go([0., 100.], [0.; 3]).iter().flatten().all(|v| v.is_finite()));
    }

    /// Maya's flat views: what is right and up in each.
    #[test]
    fn flat_views_look_as_in_maya() {
        let v = four();
        let see = |i: usize, p| v.eye(i, 1.0, None).on(p).unwrap();
        let (top, front, side) = (0, 2, 3);
        assert!(see(top, [1., 0., 0.])[0] > 0.1 && see(top, [0., 0., -1.])[1] > 0.1);
        assert!(see(front, [1., 0., 0.])[0] > 0.1 && see(front, [0., 1., 0.])[1] > 0.1);
        assert!(see(side, [0., 0., -1.])[0] > 0.1 && see(side, [0., 1., 0.])[1] > 0.1);
        for (i, way) in [(top, [0., -1., 0.]), (front, [0., 0., -1.]), (side, [-1., 0., 0.])] {
            let e = v.eye(i, 1.0, Some([[-50.0; 3], [80.0; 3]]));
            assert_eq!(e.forward, way);
            for c in corners([[-50.0; 3], [80.0; 3]]) {
                let z = math::point(&math::mul(&e.proj(), &e.view()), c)[2];
                assert!((0.0..=1.0).contains(&z), "everything lies between near and far");
            }
        }
    }

    #[test]
    fn rays_depths_and_matrices_agree() {
        let mut v = four();
        v.navigate(1, [0.4, 0.3], [1., 2., 3.], false, 1.0, None, (800, 600));
        let p = [3.5, -2.0, -14.0];
        for i in 0..4 {
            let mut e = v.eye(i, 1.4, Some([[-20.0; 3], [20.0; 3]]));
            e.zoom = [[2., 0., 0., 0.], [0., 2., 0., 0.], [0., 0., 1., 0.], [0.3, -0.2, 0., 1.]];
            let ndc = math::point(&math::mul(&e.proj(), &e.view()), p);
            let on = e.on(p).unwrap();
            assert!((on[0] - ndc[0]).abs() < 1e-3 && (on[1] - ndc[1]).abs() < 1e-3);
            let back = e.at_depth(on, ndc[2]);
            assert!(dot(sub(back, p), sub(back, p)).sqrt() < 0.02, "{i}: {back:?}");
        }
    }

    #[test]
    fn zooming_keeps_the_place_under_the_pointer() {
        let mut v = four();
        let size = (802, 602);
        for (view, at) in [(0, [0.2, 0.1]), (1, [0.9, 0.4]), (2, [0.1, 0.9]), (3, [0.6, 0.6])] {
            let r = v.rects(size.0, size.1)[view];
            let aspect = r[2] as f32 / r[3] as f32;
            let ndc = [
                (at[0] * size.0 as f32 - r[0] as f32) / r[2] as f32 * 2.0 - 1.0,
                1.0 - (at[1] * size.1 as f32 - r[1] as f32) / r[3] as f32 * 2.0,
            ];
            let before = v.eye(view, aspect, None);
            let (from, way) = before.ray(ndc);
            let p = add(from, scale(way, v.distance()));
            v.navigate(view, [0.; 2], [0.; 3], false, 0.5, Some(at), size);
            let after = v.eye(view, aspect, None);
            let on = after.on(p).unwrap();
            assert!((on[0] - ndc[0]).abs() < 1e-3 && (on[1] - ndc[1]).abs() < 1e-3, "{view}");
            let halved = if before.flat { after.half / before.half } else { v.distance() / AHEAD };
            assert!((halved - 0.5).abs() < 1e-4);
        }
    }

    #[test]
    fn panning_a_flat_view_moves_by_its_height_and_never_turns() {
        let mut v = four();
        v.navigate(0, [1.0, 1.0], [0.5, 0.25, 9.0], false, 1.0, None, (802, 602));
        assert!(near(v.flat[0].unwrap().0, [6.0, 0.0, -3.0]));
        assert_eq!(v.eye(0, 1.0, None).forward, [0., -1., 0.]);
        assert!(v.flat[1].is_none() && v.free.is_none(), "only that view moved");
    }

    #[test]
    fn framing_fits_the_bounds_in_every_view() {
        let mut v = four();
        let what = [[10., 2., -3.], [14., 3., -1.]];
        v.frame(what, None, (802, 602));
        for i in 0..4 {
            let e = v.eye(i, 400. / 300., None);
            let on: Vec<_> = corners(what).iter().map(|c| e.on(*c).unwrap()).collect();
            assert!(on.iter().flatten().all(|c| c.abs() < 1.0), "view {i}: {on:?}");
            assert!(on.iter().flatten().any(|c| c.abs() > 0.4), "view {i} is close enough");
        }
    }

    #[test]
    fn four_views_leave_a_gap_and_cover_the_rest() {
        let v = four();
        for (w, h) in [(800, 600), (801, 601), (1283, 719)] {
            let r = v.rects(w, h);
            assert_eq!(r[1][0] - r[0][2], GAP);
            assert_eq!(r[2][1] - r[0][3], GAP);
            assert_eq!((r[3][0] + r[3][2], r[3][1] + r[3][3]), (w, h));
            for (i, [x, y, rw, rh]) in r.into_iter().enumerate() {
                assert_eq!(v.at(w, h, [x, y]), i);
                assert_eq!(v.at(w, h, [x + rw - 1, y + rh - 1]), i);
            }
        }
    }
}
