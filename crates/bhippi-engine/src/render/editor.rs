//! The editor's views drawn into one picture, each only when it changed,
//! and what the editor asks of them.
use std::collections::{HashMap, HashSet};

use super::selection::Key;
use super::{GameRenderer, Look, MeshRenderer, Placed, Selection, Shot, particles};
use crate::control::{Shading, ViewKind, ViewState};
use crate::twod::Camera2d;
use crate::world::{Entity, StableId, World};

impl GameRenderer {
    pub(super) fn render_views(
        &mut self,
        s: &mut Selection,
        world: &World,
        particles: &[particles::Sprite],
        hud: &[Placed],
        size: (u32, u32),
        out: &mut [u8],
    ) -> Result<(), String> {
        let two_d = world.query::<Camera2d>().next().is_some();
        let same = std::mem::take(&mut s.keep);
        let keep = same && s.size == size;
        let quick = std::mem::take(&mut s.quick) && !two_d && !s.want_depth;
        if two_d && s.views.list().len() > 1 {
            s.views.set(vec![ViewState::default()], 0);
        }
        s.size = size;
        let (game, matrix, lens) = self.game_eye(world, 1.0);
        if !two_d {
            s.views.game = Some(matrix);
            s.views.lens = lens;
        }
        if !same || s.shots.is_empty() {
            let flat = s.views.list().iter().any(|v| v.kind != ViewKind::Persp);
            s.bounds = if flat && !two_d { self.scene_bounds(world) } else { None };
        }
        let places = world.query::<MeshRenderer>().map(|(e, _)| {
            let m = world.world_matrix(e);
            [m[3][0], m[3][1], m[3][2]]
        });
        s.views.settle(s.bounds, places);

        let chosen = s.chosen(world);
        let mut named: Vec<(StableId, bool)> = chosen.iter().map(|(k, v)| (*k, *v)).collect();
        named.sort();
        let rects = s.views.rects(size.0, size.1);
        // Too small for four: the first view alone.
        let hud = if s.views.shows_hud() || two_d { hud } else { &[] };
        let none = HashSet::new();
        let [b, g, r, _] = s.lead_colour().map(|v| f32::from(v) / 255.0);
        // Pictures of views that stay are there to be used again.
        let alone = rects.len() == 1;
        let mut fresh = vec![false; rects.len()];
        s.shots.truncate(rects.len());
        s.drawn = 0;
        for (i, rect) in rects.iter().enumerate() {
            let (w, h) = (rect[2].max(1), rect[3].max(1));
            let aspect = w as f32 / h as f32;
            let mut state = s.views.list()[i];
            let mut eye = if two_d { game } else { s.views.eye(i, aspect, s.bounds) };
            if two_d {
                eye.aspect = aspect;
                state = ViewState::default();
            }
            if rects.len() == 1 {
                eye.zoom = s.zoom();
            }
            let coloured = state.wire_over
                || state.grid
                || matches!(state.shading, Shading::Wire | Shading::Xray);
            let key = Key {
                state,
                rect: *rect,
                eye,
                chosen: if coloured { named.clone() } else { Vec::new() },
                depth: s.want_depth,
            };
            if keep && s.shots.get(i).is_some_and(|s| s.key.as_ref() == Some(&key)) {
                continue;
            }
            let look = Look {
                size: (w, h),
                eye,
                state,
                editor: true,
                pick: !quick,
                colour: true,
                depth: s.want_depth,
                hide: &none,
                // After the first view of a new scene it is known too.
                keep: same || s.drawn > 0,
                outline: quick.then_some([r, g, b]),
                chosen: &chosen,
            };
            if i == s.shots.len() {
                s.shots.push(Shot::default());
            }
            let last = std::mem::take(&mut s.shots[i]);
            let whole = (alone && quick).then_some(&mut *out);
            let mut shot = self.shoot(world, particles, hud, &look, last, whole)?;
            if alone && !quick {
                out.copy_from_slice(&shot.bgra);
            }
            // Without IDs it is drawn again when things stand still.
            shot.key = (!quick).then_some(key);
            s.drawn += 1;
            fresh[i] = true;
            s.shots[i] = shot;
        }
        self.stages.start();
        let all = !keep || s.lined != named;
        s.compose(&chosen, &fresh, all, out);
        s.lined = named;
        self.stages.mark("compose and outline");
        Ok(())
    }

    /// The IDs and depths of a view as last drawn, without `hide`: what
    /// lies under the pointer while those are dragged over it.
    pub fn without(
        &mut self,
        world: &World,
        view: usize,
        hide: &HashSet<Entity>,
    ) -> Result<Shot, String> {
        let drawn = self.selection.as_ref().and_then(|s| s.shots.get(view));
        let last = drawn.ok_or("The view was not drawn yet.")?;
        let state = last.key.as_ref().map(|k| k.state).unwrap_or_default();
        let look = Look {
            size: (last.width, last.height),
            eye: last.eye,
            state: ViewState { grid: false, wire_over: false, shading: Shading::Solid, ..state },
            editor: true,
            pick: true,
            colour: false,
            depth: true,
            hide,
            keep: false,
            outline: None,
            chosen: &HashMap::new(),
        };
        let shot = self.shoot(world, &[], &[], &look, Shot::default(), None);
        // `world` may stand otherwise than it was last drawn.
        self.scene = None;
        shot
    }

    /// What a rectangle of the picture (x, y, width, height in pixels)
    /// touches in the view it starts in, in tree order.
    pub fn pick_box(&mut self, world: &World, rect: [u32; 4]) -> Vec<StableId> {
        let Some(s) = self.selection.take() else { return Vec::new() };
        let (view, [x, y]) = s.local([rect[0], rect[1]]);
        let mut hit: HashSet<Entity> = HashSet::new();
        if let Some(shot) = s.shot(view) {
            let end = [(x + rect[2]).min(shot.width), (y + rect[3]).min(shot.height)];
            let (a, b) = (shot.ndc([x as f32, y as f32]), shot.ndc(end.map(|v| v as f32)));
            let (lo, hi) = ([a[0], b[1]], [b[0], a[1]]);
            hit.extend(self.touching(world, shot.eye(), lo, hi));
            let key = shot.key.as_ref();
            let flat_game = world.query::<Camera2d>().next().is_some();
            if flat_game {
                // Sprites and tiles: what shows in the rectangle.
                for py in y..end[1] {
                    for px in x..end[0] {
                        hit.extend(shot.at([px, py]).and_then(|id| world.entity(id)));
                    }
                }
            } else if key.is_some_and(|k| k.state.grid) {
                // The marks of what has no mesh.
                for id in shot.ids.iter().flatten() {
                    let Some(e) = world.entity(*id) else { continue };
                    let m = world.world_matrix(e);
                    let on = shot.eye.on([m[3][0], m[3][1], m[3][2]]);
                    if world.get::<MeshRenderer>(e).is_none()
                        && on.is_some_and(|p| (0..2).all(|i| p[i] >= lo[i] && p[i] <= hi[i]))
                    {
                        hit.insert(e);
                    }
                }
            }
        }
        self.selection = Some(s);
        world
            .walk()
            .into_iter()
            .filter(|e| hit.contains(e))
            .filter_map(|e| world.stable_id(e))
            .collect()
    }
}
