//! Moving objects by hand and making new ones in the stopped editor. A drag
//! only shows where things would be; the project changes once, at its end.
use std::collections::{HashMap, HashSet};

use super::scene_edit::Focus;
use super::{Player, no_game};
use bhippi_engine::control::{Create, DragPhase, Shading, Snap, ViewKind};
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::render::math::{self, M4, V3, add, dot, scale, sub};
use bhippi_engine::render::views::Eye;
use bhippi_engine::render::{Selection, Shot};
use bhippi_engine::world::{EngineError, Entity, StableId, Transform, World};
use serde_json::{Value, json};

/// How near the pointer comes to a vertex to snap to it, in pixels.
const REACH: f32 = 12.0;
/// A camera looking down by more than this (sine of 25°) moves things over
/// the ground, else up and down too.
const STEEP: f32 = 0.4226;

type Quat = [f32; 4];

fn turned(a: Quat, b: Quat) -> Quat {
    let ([ax, ay, az, aw], [bx, by, bz, bw]) = (a, b);
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn back(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

fn turn(q: Quat, v: V3) -> V3 {
    let p = turned(turned(q, [v[0], v[1], v[2], 0.0]), back(q));
    [p[0], p[1], p[2]]
}

fn unit(q: Quat) -> Quat {
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if l > 1e-6 { q.map(|v| v / l) } else { [0.0, 0.0, 0.0, 1.0] }
}

/// The rotation whose axes are the columns of `m` (made unit length).
fn rotation(m: [V3; 3]) -> Quat {
    let m = m.map(math::normalize);
    let (xx, yy, zz) = (m[0][0], m[1][1], m[2][2]);
    let q = if xx + yy + zz > 0.0 {
        [m[1][2] - m[2][1], m[2][0] - m[0][2], m[0][1] - m[1][0], 1.0 + xx + yy + zz]
    } else if xx > yy && xx > zz {
        [1.0 + xx - yy - zz, m[0][1] + m[1][0], m[2][0] + m[0][2], m[1][2] - m[2][1]]
    } else if yy > zz {
        [m[0][1] + m[1][0], 1.0 - xx + yy - zz, m[1][2] + m[2][1], m[2][0] - m[0][2]]
    } else {
        [m[2][0] + m[0][2], m[1][2] + m[2][1], 1.0 - xx - yy + zz, m[0][1] - m[1][0]]
    };
    unit(q)
}

fn place(m: &M4) -> V3 {
    [m[3][0], m[3][1], m[3][2]]
}

fn parent_matrix(world: &World, e: Entity) -> M4 {
    world.parent(e).map_or(math::IDENTITY, |p| world.world_matrix(p))
}

/// The rotation an entity gets from what is above it.
fn parent_turn(world: &World, e: Entity) -> Quat {
    let mut q = [0.0, 0.0, 0.0, 1.0];
    let mut at = world.parent(e);
    while let Some(p) = at {
        let own = world.get::<Transform>(p).map_or([0.0, 0.0, 0.0, 1.0], |t| t.rotation);
        q = turned(own, q);
        at = world.parent(p);
    }
    unit(q)
}

fn is_below(world: &World, e: Entity, top: Entity) -> bool {
    std::iter::successors(world.parent(e), |p| world.parent(*p)).any(|p| p == top)
}

/// The selected objects that move by themselves: what is below another
/// selected one goes with it.
fn tops(world: &World, ids: &[StableId]) -> Vec<(Entity, StableId)> {
    let all: Vec<_> = ids.iter().filter_map(|id| Some((world.entity(*id)?, *id))).collect();
    let free = |e: Entity| !all.iter().any(|(top, _)| is_below(world, e, *top));
    all.iter().filter(|(e, _)| free(*e)).copied().collect()
}

/// Where the rest of the selection goes when `lead` changes from
/// `original` to `value`: the same step in the world, turned about the
/// lead's pivot, each scaled by the same factors.
pub(super) fn along(
    world: &World,
    lead: StableId,
    selected: &[StableId],
    original: Transform,
    value: Transform,
) -> Vec<(Entity, StableId, Transform)> {
    let Some(first) = world.entity(lead).filter(|_| selected.contains(&lead)) else {
        return Vec::new();
    };
    let above = parent_matrix(world, first);
    let (p0, p1) =
        (math::point(&above, original.translation), math::point(&above, value.translation));
    let q = parent_turn(world, first);
    let spin = turned(turned(q, turned(value.rotation, back(original.rotation))), back(q));
    let spin = unit(spin);
    let grow = [0, 1, 2].map(|i| {
        let f = value.scale[i] / original.scale[i];
        if f.is_finite() { f } else { 1.0 }
    });
    let still = value.rotation == original.rotation;
    tops(world, selected)
        .into_iter()
        // What is above the lead would move it twice.
        .filter(|(e, _)| *e != first && !is_below(world, first, *e) && !is_below(world, *e, first))
        .map(|(e, id)| {
            let mut t = world.get::<Transform>(e).copied().unwrap_or_default();
            let parent = parent_matrix(world, e);
            let arm = sub(math::point(&parent, t.translation), p0);
            let to = add(p1, if still { arm } else { turn(spin, arm) });
            if to != add(p0, arm) {
                t.translation = tidy(math::point(&math::invert(&parent), to), &parent);
            }
            if !still {
                let q = parent_turn(world, e);
                t.rotation = unit(turned(turned(back(q), turned(spin, q)), t.rotation));
            }
            if value.scale != original.scale {
                t.scale = [0, 1, 2].map(|i| t.scale[i] * grow[i]);
            }
            (e, id, t)
        })
        .collect()
}

/// A place in a parent without digits nobody can see: to a tenth of a
/// millimetre of the world.
fn tidy(p: V3, parent: &M4) -> V3 {
    let size = (0..3).map(|c| dot3(parent[c])).fold(0.0f32, f32::max).sqrt();
    let digits = (4.0 + size.max(1.0).log10().ceil()).min(9.0);
    let by = 10f64.powf(f64::from(digits));
    p.map(|v| ((f64::from(v) * by).round() / by) as f32 + 0.0)
}

fn dot3(c: [f32; 4]) -> f32 {
    c[0] * c[0] + c[1] * c[1] + c[2] * c[2]
}

/// What a drag slides its object over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sheet {
    /// Level with the ground, through the point taken hold of.
    Level,
    /// Facing the camera.
    Facing,
}

fn sheet(eye: &Eye) -> Sheet {
    if !eye.flat && eye.forward[1] < -STEEP { Sheet::Level } else { Sheet::Facing }
}

/// Where the ray through a place of the view meets the sheet through
/// `grab`. Near the horizon it stops at a distance, without a jump.
fn slide(eye: &Eye, ndc: [f32; 2], grab: V3, sheet: Sheet) -> V3 {
    let (from, way) = eye.ray(ndc);
    if sheet == Sheet::Facing {
        // Each step of `way` goes one metre ahead.
        return add(from, scale(way, eye.ahead(grab)));
    }
    let held = sub(grab, from);
    let limit = 20.0 * dot(held, held).sqrt() + 10.0;
    let t = (grab[1] - from[1]) / way[1];
    let flat = [way[0], 0.0, way[2]];
    let length = dot(flat, flat).sqrt();
    let reach = if t.is_finite() && t > 0.0 { (t * length).min(limit) } else { limit };
    let aside = if length > 1e-6 { scale(flat, reach / length) } else { [0.0; 3] };
    [from[0] + aside[0], grab[1], from[2] + aside[2]]
}

/// Where a corner is in the picture, in the world, and how far away.
type Corner = ([f32; 2], V3, f32);

/// Vertices by where they are on the picture.
struct Nearby {
    /// With how far ahead each is.
    cells: HashMap<(i32, i32), Vec<Corner>>,
}

impl Nearby {
    fn new(shot: &Shot, vertices: Vec<V3>, hidden_too: bool) -> Self {
        let eye = shot.eye();
        let mut cells: HashMap<_, Vec<_>> = HashMap::new();
        for v in vertices {
            let Some(p) = shot.pixel(v) else { continue };
            if !p.iter().all(|c| (-REACH..8192.0).contains(c)) {
                continue;
            }
            let shown = || {
                // Around it too: a corner's own pixel may show what is behind.
                let deep = eye.ahead(v);
                let room = 0.02 + deep.abs() * 0.01;
                (-1..=1i32).any(|dy| {
                    (-1..=1i32).any(|dx| {
                        let at = [p[0] as i32 + dx, p[1] as i32 + dy];
                        at.iter().all(|c| *c >= 0)
                            && shot
                                .surface(at.map(|c| c as u32))
                                .is_none_or(|s| deep <= eye.ahead(s) + room)
                    })
                })
            };
            if hidden_too || shown() {
                let cell = ((p[0] / REACH).floor() as i32, (p[1] / REACH).floor() as i32);
                cells.entry(cell).or_default().push((p, v, eye.ahead(v)));
            }
        }
        Self { cells }
    }

    fn at(&self, p: [f32; 2]) -> Option<V3> {
        let cell = ((p[0] / REACH).floor() as i32, (p[1] / REACH).floor() as i32);
        let around = (-1..=1).flat_map(|y| (-1..=1).map(move |x| (cell.0 + x, cell.1 + y)));
        around
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .map(|(q, v, ahead)| ((q[0] - p[0]).hypot(q[1] - p[1]), *ahead, *v))
            .filter(|(d, ..)| *d <= REACH)
            // Of those at one place of the picture the one in front.
            .min_by(|a, b| a.0.round().total_cmp(&b.0.round()).then(a.1.total_cmp(&b.1)))
            .map(|(.., v)| v)
    }
}

/// An object held by the pointer.
pub(super) struct Drag {
    id: StableId,
    view: usize,
    start: [u32; 2],
    /// Where in the world it was taken hold of, and its pivot then.
    grab: V3,
    pivot: V3,
    /// How far its lowest point is below the pivot.
    foot: f32,
    sheet: Sheet,
    moves: Vec<Mover>,
    /// Those and everything below them.
    hide: HashSet<Entity>,
    /// The view without them, and the vertices in it, once a snap asks.
    ground: Option<Shot>,
    nearby: Option<Nearby>,
}

struct Mover {
    e: Entity,
    id: StableId,
    original: Transform,
    parent: M4,
    inverse: M4,
    at: V3,
}

impl Player {
    pub(super) fn drag(
        &mut self,
        id: StableId,
        pixel: [u32; 2],
        phase: DragPhase,
        snap: Snap,
    ) -> Result<(), EngineError> {
        match phase {
            DragPhase::Start => self.take_hold(id, pixel),
            DragPhase::Move => {
                if self.drag.as_ref().is_some_and(|d| d.id == id) {
                    self.carry(pixel, snap)?;
                }
                Ok(())
            }
            DragPhase::End => {
                if self.drag.as_ref().is_none_or(|d| d.id != id) {
                    return Ok(());
                }
                let moved = self.carry(pixel, snap);
                self.drop_drag();
                let moved = moved?;
                let game = self.game.as_mut().ok_or_else(no_game)?;
                if moved.is_empty() {
                    Ok(())
                } else {
                    game.write_transforms(&self.registry, &moved)
                }
            }
            DragPhase::Cancel => {
                self.drop_drag();
                Ok(())
            }
        }
    }

    /// Lets go without changing anything.
    pub(super) fn drop_drag(&mut self) {
        if self.drag.take().is_some()
            && let Some(game) = self.game.as_mut()
            && !game.preview.is_empty()
        {
            game.preview.clear();
            self.dirty = true;
        }
    }

    fn selection(&self) -> Option<&Selection> {
        self.renderer.as_ref()?.selection.as_ref()
    }

    fn take_hold(&mut self, id: StableId, pixel: [u32; 2]) -> Result<(), EngineError> {
        self.drop_drag();
        let game = self.game.as_mut().ok_or_else(no_game)?;
        game.preview.clear();
        let gone = || EngineError::new("scene_edit", "", "The object no longer exists.");
        let world = &game.rt.sim.world;
        let held = world.entity(id).ok_or_else(gone)?;
        if !game.selected.all().contains(&id) {
            game.selected = Focus::entity(id);
            self.partial = true;
        }
        // Below another selected one it is that one that moves.
        let all = tops(world, &game.selected.all());
        let mut hide = HashSet::new();
        let mut stack: Vec<Entity> = all.iter().map(|(e, _)| *e).collect();
        while let Some(e) = stack.pop() {
            hide.insert(e);
            stack.extend_from_slice(world.children(e));
        }
        let moves = all.into_iter().map(|(e, id)| {
            let parent = parent_matrix(world, e);
            Mover {
                e,
                id,
                original: world.get::<Transform>(e).copied().unwrap_or_default(),
                inverse: math::invert(&parent),
                parent,
                at: place(&world.world_matrix(e)),
            }
        });
        let moves: Vec<Mover> = moves.collect();
        let pivot = place(&world.world_matrix(held));
        let Some(renderer) = self.renderer.as_mut() else { return Ok(()) };
        let Some(s) = renderer.selection.as_ref() else { return Ok(()) };
        let (view, local) = s.local(pixel);
        let Some(shot) = s.shot(view) else { return Ok(()) };
        let eye = *shot.eye();
        let ndc = shot.ndc(local.map(|v| v as f32 + 0.5));
        let on_it =
            shot.at(local).and_then(|id| world.entity(id)).is_some_and(|e| hide.contains(&e));
        let failed = |e| EngineError::new("render_failed", "", e);
        let mut grab = None;
        if on_it {
            grab = renderer.without(world, view, &HashSet::new()).map_err(failed)?.surface(local);
        }
        // Held by a handle or an edge: as deep as its pivot.
        let grab = grab.unwrap_or_else(|| slide(&eye, ndc, pivot, Sheet::Facing));
        let foot = renderer.lowest(world, held).map_or(0.0, |y| pivot[1] - y);
        self.drag = Some(Drag {
            id,
            view,
            start: pixel,
            grab,
            pivot,
            foot,
            sheet: sheet(&eye),
            moves,
            hide,
            ground: None,
            nearby: None,
        });
        Ok(())
    }

    /// Shows the held objects where the pointer takes them. Returns where
    /// that is, or nothing when they are where they were.
    fn carry(
        &mut self,
        pixel: [u32; 2],
        snap: Snap,
    ) -> Result<Vec<(StableId, Transform)>, EngineError> {
        let Some(d) = self.drag.as_mut() else { return Ok(Vec::new()) };
        let game = self.game.as_mut().ok_or_else(no_game)?;
        let Some(renderer) = self.renderer.as_mut() else { return Ok(Vec::new()) };
        let Some(s) = renderer.selection.as_ref() else { return Ok(Vec::new()) };
        let rect = s.views.rects(self.size.0, self.size.1).get(d.view).copied().unwrap_or_default();
        let Some(shot) = s.shot(d.view) else { return Ok(Vec::new()) };
        let eye = *shot.eye();
        // Outside the view it was taken in it still follows.
        let at = [0, 1].map(|i| pixel[i] as f32 + 0.5 - rect[i] as f32);
        let ndc = shot.ndc(at);
        let see_through = {
            let shading = s.views.list().get(d.view).map(|v| v.shading);
            matches!(shading, Some(Shading::Wire | Shading::Xray))
        };
        let free = add(d.pivot, sub(slide(&eye, ndc, d.grab, d.sheet), d.grab));
        let mut to = if pixel == d.start && matches!(snap, Snap::None) { d.pivot } else { free };
        if matches!(snap, Snap::Surface | Snap::Vertex)
            && d.ground.as_ref().is_none_or(|g| *g.eye() != eye)
        {
            let world = &game.rt.sim.world;
            let failed = |e| EngineError::new("render_failed", "", e);
            d.ground = Some(renderer.without(world, d.view, &d.hide).map_err(failed)?);
            d.nearby = None;
        }
        match snap {
            Snap::None => {}
            Snap::Grid(step) if step.is_finite() && step > 1e-5 => {
                let axes: &[usize] = match (d.sheet, eye.flat, eye.kind) {
                    (Sheet::Level, ..) | (_, true, ViewKind::Top) => &[0, 2],
                    (_, true, ViewKind::Front) => &[0, 1],
                    (_, true, ViewKind::Side) => &[1, 2],
                    _ => &[0, 1, 2],
                };
                for &a in axes {
                    to[a] = (to[a] / step).round() * step;
                }
            }
            Snap::Grid(_) => {}
            Snap::Surface => {
                let upright = !eye.flat || eye.kind == ViewKind::Top;
                let inside = at.iter().zip(&rect[2..]).all(|(v, r)| *v >= 0.0 && *v < *r as f32);
                let ground = d.ground.as_ref().filter(|_| upright && inside);
                let hit = ground.and_then(|g| g.surface(at.map(|v| v as u32)));
                let hit = hit.or_else(|| {
                    // Beside everything: the ground at y = 0.
                    let (from, way) = eye.ray(ndc);
                    let t = -from[1] / way[1];
                    let p = add(from, scale(way, t));
                    let held = sub(d.grab, from);
                    let near = t.is_finite() && t > 0.0 && t < 20.0 * dot(held, held).sqrt() + 10.0;
                    (upright && near).then_some(p)
                });
                if let Some(h) = hit {
                    to = [h[0], h[1] + d.foot, h[2]];
                }
            }
            Snap::Vertex => {
                if let Some(ground) = d.ground.as_ref() {
                    let world = &game.rt.sim.world;
                    let nearby = d.nearby.get_or_insert_with(|| {
                        Nearby::new(ground, renderer.vertices(world, &d.hide), see_through)
                    });
                    to = nearby.at(at).unwrap_or(to);
                }
            }
        }
        let step = sub(to, d.pivot);
        if !step.iter().all(|v| v.is_finite()) {
            return Ok(Vec::new());
        }
        let mut moved = Vec::new();
        game.preview.clear();
        if step != [0.0; 3] {
            for m in &d.moves {
                let local = math::point(&m.inverse, add(m.at, step));
                let translation = tidy(local, &m.parent);
                if translation != m.original.translation {
                    let t = Transform { translation, ..m.original };
                    game.preview.push((m.e, t));
                    moved.push((m.id, t));
                }
            }
        }
        self.dirty = true;
        Ok(moved)
    }

    /// Makes a shape, light, camera or empty where the pointer is.
    pub(super) fn create(
        &mut self,
        shape: Create,
        pixel: Option<[u32; 2]>,
    ) -> Result<(), EngineError> {
        let game = self.game.as_ref().ok_or_else(no_game)?;
        let flat_game = game.dimension == Dimension::TwoD;
        if flat_game && shape != Create::Empty {
            let why = "A 2D scene takes pictures and prefabs.";
            return Err(EngineError::new("scene_edit", "", why));
        }
        let world = &game.rt.sim.world;
        let active =
            self.selection().map_or(0, |s| if s.shot(1).is_some() { s.views.active() } else { 0 });
        let mut spot = Spot { at: [0.0; 3], on: true, unit: 1.0, lift: false, eye: None };
        if let Some(renderer) = self.renderer.as_mut()
            && let Some(s) = renderer.selection.as_ref()
        {
            let (view, local) = pixel.map_or((active, None), |p| {
                let (view, local) = s.local(p);
                (view, Some(local))
            });
            let shot = renderer.without(world, view, &HashSet::new());
            let shot = shot.map_err(|e| EngineError::new("render_failed", "", e))?;
            spot = Spot::under(&shot, local, self.views.ahead());
        }
        let (name, components) = made(shape, &spot, pixel.is_none());
        let game = self.game.as_mut().ok_or_else(no_game)?;
        game.selected = game.create(&self.registry, name, components)?;
        self.dirty = true;
        Ok(())
    }
}

/// Where something new goes.
struct Spot {
    at: V3,
    /// On a surface or the ground, not in the air.
    on: bool,
    /// The size that fits the view: 1 metre where that can be seen well.
    unit: f32,
    /// On something, where a flat shape would flicker against it.
    lift: bool,
    eye: Option<Eye>,
}

impl Spot {
    fn under(shot: &Shot, local: Option<[u32; 2]>, ahead: f32) -> Self {
        let eye = *shot.eye();
        let (w, h) = shot.size();
        let local = local.unwrap_or([w / 2, h / 2]);
        let (from, way) = eye.ray(shot.ndc(local.map(|v| v as f32 + 0.5)));
        let meet = |axis: usize| {
            let t = -from[axis] / way[axis];
            (t.is_finite() && t > 0.0).then(|| add(from, scale(way, t)))
        };
        // From the front and the side nothing lies under the pointer.
        let upright = !eye.flat || eye.kind == ViewKind::Top;
        let surface = shot.surface(local).filter(|_| upright);
        let found = surface.or_else(|| match (eye.flat, eye.kind) {
            (true, ViewKind::Side) => meet(0),
            (true, ViewKind::Front) => meet(2),
            _ => meet(1),
        });
        // Far away it would be out of reach: before the camera then.
        let found = found.filter(|p| eye.flat || eye.ahead(*p) < ahead * 5.0 + 5.0);
        let at = found.unwrap_or_else(|| add(from, scale(way, ahead)));
        let tall = eye.pixel(at, h) * h as f32;
        let mut unit = 1.0;
        if !(0.03..0.5).contains(&(1.0 / tall)) && tall.is_finite() && tall > 0.0 {
            let want = tall * 0.15;
            let ten = 10f32.powf(want.log10().floor());
            unit = [5.0, 2.0, 1.0].into_iter().find(|n| n * ten <= want).unwrap_or(1.0) * ten;
        }
        Self { at, on: found.is_some(), unit, lift: surface.is_some(), eye: Some(eye) }
    }
}

/// The name and the components of something new. `here` puts a camera where
/// the view looks from.
fn made(shape: Create, spot: &Spot, here: bool) -> (&'static str, Value) {
    let u = spot.unit;
    let mesh = |name: &str| json!({ "mesh": { "primitive": name } });
    // Its name, how far its pivot is above where it stands, its turn, and
    // the rest.
    let down = [-std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2];
    let straight = [0.0, 0.0, 0.0, 1.0];
    let (name, above, rotation_, rest) = match shape {
        Create::Cube => ("cube", 0.5, straight, mesh("cube")),
        Create::Sphere => ("sphere", 0.5, straight, mesh("sphere")),
        Create::Cylinder => ("cylinder", 0.5, straight, mesh("cylinder")),
        Create::Cone => ("cone", 0.5, straight, mesh("cone")),
        Create::Plane => ("plane", 0.0, straight, mesh("plane")),
        Create::Torus => ("torus", 0.15, straight, mesh("torus")),
        Create::Disc => ("disc", 0.0, straight, mesh("disc")),
        Create::Pipe => ("pipe", 0.5, straight, mesh("pipe")),
        Create::Capsule => ("capsule", 0.5, straight, mesh("capsule")),
        Create::DirectionalLight => {
            // Down at 50°, from over the left shoulder.
            let (yaw, pitch) = (-35f32.to_radians() / 2.0, -50f32.to_radians() / 2.0);
            let q = turned([0.0, yaw.sin(), 0.0, yaw.cos()], [pitch.sin(), 0.0, 0.0, pitch.cos()]);
            let light = json!({ "light": { "kind": "directional", "intensity": 3.0 } });
            ("directional-light", 3.0, q, light)
        }
        Create::PointLight => {
            let light = json!({ "light": { "kind": "point", "range": plain(10.0 * u) } });
            ("point-light", 2.0, straight, light)
        }
        Create::SpotLight => {
            let light = json!({ "light": { "kind": "spot", "range": plain(10.0 * u) } });
            ("spot-light", 3.0, down, light)
        }
        Create::Camera => ("camera", 1.6, straight, json!({ "camera": {} })),
        Create::Empty => ("empty", 0.0, straight, json!({})),
    };
    let mut at = spot.at;
    let mut q = rotation_;
    if spot.on {
        at[1] += above * u;
    }
    let sheet = matches!(shape, Create::Plane | Create::Disc);
    if sheet && spot.lift {
        at[1] += 0.01;
    }
    if shape == Create::Camera
        && here
        && let Some(eye) = spot.eye.filter(|e| !e.flat)
    {
        at = eye.pos;
        q = rotation([eye.right, eye.up, scale(eye.forward, -1.0)]);
    }
    let mut transform = json!({ "translation": at.map(plain) });
    if q != straight {
        transform["rotation"] = json!(q.map(|v| (f64::from(v) * 1e6).round() / 1e6));
    }
    let mut components = rest;
    if components.get("mesh").is_some() && u != 1.0 {
        transform["scale"] = json!([u; 3].map(plain));
    }
    components["transform"] = transform;
    (name, components)
}

/// To the centimetre, or finer for small things.
fn plain(v: f32) -> f64 {
    let by = if v.abs() < 0.1 { 1e4 } else { 1e2 };
    (f64::from(v) * by).round() / by + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_engine::render::Camera;

    fn eye(down: f32) -> Eye {
        let (s, c) = (down.to_radians().sin(), down.to_radians().cos());
        let view = math::look_to([0.0, 5.0, 10.0], [0.0, -s, -c], [0.0, 1.0, 0.0]);
        Eye::perspective(&math::invert(&view), &Camera::default(), 1.5)
    }

    #[test]
    fn the_sheet_follows_how_far_down_the_camera_looks() {
        assert_eq!(sheet(&eye(20.0)), Sheet::Facing);
        assert_eq!(sheet(&eye(30.0)), Sheet::Level);
        assert_eq!(sheet(&eye(-60.0)), Sheet::Facing, "from below");
    }

    #[test]
    fn the_point_held_stays_under_the_pointer() {
        for down in [10.0, 40.0] {
            let e = eye(down);
            let grab = [0.4, 1.0, 2.0];
            for to in [[0.0, 0.0], [0.3, -0.4], [-0.5, 0.1]] {
                let p = slide(&e, to, grab, sheet(&e));
                let on = e.on(p).unwrap();
                assert!((on[0] - to[0]).abs() < 1e-3 && (on[1] - to[1]).abs() < 1e-3, "{down}");
                if down > 25.0 {
                    assert_eq!(p[1], 1.0, "over the ground");
                } else {
                    assert!((e.ahead(p) - e.ahead(grab)).abs() < 1e-3, "as far as before");
                }
            }
        }
    }

    /// Up to and over the horizon there is no jump, no flip and no NaN.
    #[test]
    fn the_horizon_is_a_wall() {
        let e = eye(26.0);
        let grab = [0.0, 0.0, 0.0];
        let mut last = slide(&e, [0.0, -1.0], grab, Sheet::Level)[2];
        for i in 0..400 {
            let p = slide(&e, [0.0, -1.0 + i as f32 * 0.005], grab, Sheet::Level);
            assert!(p.iter().all(|v| v.is_finite()) && p[1] == 0.0);
            assert!(p[2] <= last + 1e-3, "never back: {p:?}");
            assert!(p[2] > -260.0, "never endlessly far: {p:?}");
            last = p[2];
        }
    }

    #[test]
    fn a_rotation_comes_back_from_its_axes() {
        for q in [[0.1, 0.7, -0.2, 0.67], [0.9, 0.1, 0.2, -0.1], [0.0, 1.0, 0.0, 0.0]].map(unit) {
            let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|a| turn(q, a));
            let r = rotation(axes);
            let same = q.iter().zip(&r).map(|(a, b)| a * b).sum::<f32>().abs();
            assert!(same > 0.9999, "{q:?} {r:?}");
        }
    }
}
