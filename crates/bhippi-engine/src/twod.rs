//! The 2D core (engine plan G2.14): sprites, atlases, the 2D camera,
//! square tilemaps and sprite animation. 2D physics is `physics2d`.
//!
//! Components:
//! - "sprite" ([`Sprite`]): an image (or one cell of a grid atlas), size,
//!   tint, flip and draw order.
//! - "sprite-animation" ([`SpriteAnimation`]): named clips of atlas cells
//!   played at a rate; [`animate`] advances them each fixed step.
//! - "camera-2d" ([`Camera2d`]): zoom, a target to follow with smoothing,
//!   and bounds; [`follow`] moves it each fixed step.
//! - "tilemap" ([`Tilemap`]): a grid of tile numbers drawn from a tileset;
//!   solid tiles become merged box colliders ([`Tilemap::solid_boxes`]).
//!
//! Units are world units (metres); `pixels_per_unit` converts art sizes.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::world::{Entity, Registry, SceneComponent, Transform, World};

/// A grid atlas: an image cut into equal cells, numbered left to right,
/// top to bottom from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub columns: u32,
    pub rows: u32,
}

impl Grid {
    /// The cell's texture rectangle (u, v, width, height, 0–1).
    pub fn uv(&self, cell: u32) -> [f32; 4] {
        let (c, r) = (self.columns.max(1), self.rows.max(1));
        let cell = cell % (c * r);
        let (w, h) = (1.0 / c as f32, 1.0 / r as f32);
        [(cell % c) as f32 * w, (cell / c) as f32 * h, w, h]
    }
}

/// An image drawn at its entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Sprite {
    /// The image, relative to the project (`assets/...png`).
    pub image: String,
    /// Cut the image into a grid and show one cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<Grid>,
    pub cell: u32,
    /// Size in world units; [0, 0] = the image (or cell) at `pixels_per_unit`.
    pub size: [f32; 2],
    pub pixels_per_unit: f32,
    /// Which point of the sprite sits on the entity (0–1; [0.5, 0.5] = centre).
    pub pivot: [f32; 2],
    /// RGBA 0–1 multiplied with the image.
    pub tint: [f32; 4],
    pub flip_x: bool,
    pub flip_y: bool,
    /// Higher draws on top.
    pub order: i32,
}

impl Default for Sprite {
    fn default() -> Self {
        Self {
            image: String::new(),
            grid: None,
            cell: 0,
            size: [0.0, 0.0],
            pixels_per_unit: 100.0,
            pivot: [0.5, 0.5],
            tint: [1.0; 4],
            flip_x: false,
            flip_y: false,
            order: 0,
        }
    }
}

impl SceneComponent for Sprite {
    fn check(&self) -> Result<(), String> {
        if self.image.trim().is_empty() {
            return Err("image is empty: give the picture, e.g. \"assets/player.png\"".into());
        }
        if !(self.pixels_per_unit.is_finite() && self.pixels_per_unit > 0.0) {
            return Err("pixels_per_unit must be above 0".into());
        }
        if let Some(g) = self.grid
            && (g.columns == 0 || g.rows == 0)
        {
            return Err("grid needs at least 1 column and 1 row".into());
        }
        Ok(())
    }
}

impl Sprite {
    /// The texture rectangle to draw, flips applied (negative width/height).
    pub fn uv(&self) -> [f32; 4] {
        let mut uv = self.grid.map_or([0.0, 0.0, 1.0, 1.0], |g| g.uv(self.cell));
        if self.flip_x {
            uv[0] += uv[2];
            uv[2] = -uv[2];
        }
        if self.flip_y {
            uv[1] += uv[3];
            uv[3] = -uv[3];
        }
        uv
    }

    /// World size for an image of `image_px` pixels.
    pub fn world_size(&self, image_px: [u32; 2]) -> [f32; 2] {
        if self.size[0] > 0.0 && self.size[1] > 0.0 {
            return self.size;
        }
        let (c, r) = self.grid.map_or((1, 1), |g| (g.columns.max(1), g.rows.max(1)));
        [
            image_px[0] as f32 / c as f32 / self.pixels_per_unit,
            image_px[1] as f32 / r as f32 / self.pixels_per_unit,
        ]
    }
}

/// One named run of atlas cells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub cells: Vec<u32>,
    /// Cells per second.
    pub fps: f32,
    #[serde(default = "yes")]
    pub looping: bool,
}

fn yes() -> bool {
    true
}

/// Plays clips on the entity's sprite.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SpriteAnimation {
    pub clips: BTreeMap<String, Clip>,
    /// The clip playing (scripts switch it: "idle", "run", "jump").
    pub clip: String,
    pub playing: bool,
    /// Seconds into the clip (kept by the engine).
    pub time: f32,
}

impl SceneComponent for SpriteAnimation {
    fn check(&self) -> Result<(), String> {
        for (name, c) in &self.clips {
            if c.cells.is_empty() {
                return Err(format!("clip \"{name}\" has no cells"));
            }
            if !(c.fps.is_finite() && c.fps > 0.0) {
                return Err(format!("clip \"{name}\": fps must be above 0"));
            }
        }
        if !self.clip.is_empty() && !self.clips.contains_key(&self.clip) {
            let near =
                crate::world::did_you_mean(&self.clip, self.clips.keys().map(String::as_str));
            return Err(match near.first() {
                Some(n) => format!("no clip \"{}\"; did you mean \"{n}\"?", self.clip),
                None => format!(
                    "no clip \"{}\"; clips: {}",
                    self.clip,
                    self.clips.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
            });
        }
        Ok(())
    }
}

impl SpriteAnimation {
    /// The cell to show at the current time, and whether a non-looping clip ended.
    pub fn cell(&self) -> Option<(u32, bool)> {
        let c = self.clips.get(&self.clip)?;
        let n = c.cells.len();
        let i = (self.time * c.fps).floor().max(0.0) as usize;
        Some(if c.looping { (c.cells[i % n], false) } else { (c.cells[i.min(n - 1)], i >= n) })
    }
}

/// Advances every playing sprite animation by `dt` and sets its sprite's cell.
pub fn animate(world: &mut World, dt: f32) {
    let ents: Vec<Entity> = world.query::<SpriteAnimation>().map(|(e, _)| e).collect();
    for e in ents {
        let Some(anim) = world.get::<SpriteAnimation>(e).cloned() else { continue };
        if !anim.playing {
            continue;
        }
        let mut next = anim.clone();
        next.time += dt;
        let Some((cell, ended)) = next.cell() else { continue };
        if ended {
            next.playing = false;
        }
        world.insert(e, next);
        if let Some(s) = world.get::<Sprite>(e)
            && s.cell != cell
        {
            let mut s = s.clone();
            s.cell = cell;
            world.insert(e, s);
        }
    }
}

/// The 2D view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Camera2d {
    /// World units visible from top to bottom.
    pub view_height: f32,
    /// The entity (by name) to follow; empty = stay put.
    pub follow: String,
    /// 0 = snap to the target, towards 1 = slower catch-up.
    pub smoothing: f32,
    /// Keep the view's centre inside [min_x, min_y, max_x, max_y] (all 0 = no limit).
    pub bounds: [f32; 4],
    /// Background colour, RGBA 0–1.
    pub clear_color: [f32; 4],
}

impl Default for Camera2d {
    fn default() -> Self {
        Self {
            view_height: 10.0,
            follow: String::new(),
            smoothing: 0.1,
            bounds: [0.0; 4],
            clear_color: [0.1, 0.1, 0.12, 1.0],
        }
    }
}

impl SceneComponent for Camera2d {
    fn check(&self) -> Result<(), String> {
        if !(self.view_height.is_finite() && self.view_height > 0.0) {
            return Err("view_height must be above 0".into());
        }
        if !(0.0..1.0).contains(&self.smoothing) {
            return Err("smoothing is from 0 up to (not including) 1".into());
        }
        Ok(())
    }
}

/// Moves each 2D camera toward its target (frame-rate independent).
pub fn follow(world: &mut World, dt: f32) {
    let cams: Vec<(Entity, Camera2d)> =
        world.query::<Camera2d>().map(|(e, c)| (e, c.clone())).collect();
    for (e, cam) in cams {
        if cam.follow.is_empty() {
            continue;
        }
        let Some(target) = world.entities().find(|t| world.name_of(*t) == cam.follow) else {
            continue;
        };
        let goal = world.world_matrix(target)[3];
        let Some(t) = world.get::<Transform>(e).cloned() else { continue };
        // Smoothing is the share of the gap left after 1/60 s.
        let keep = cam.smoothing.powf(dt * 60.0);
        let mut x = goal[0] + (t.translation[0] - goal[0]) * keep;
        let mut y = goal[1] + (t.translation[1] - goal[1]) * keep;
        let [x0, y0, x1, y1] = cam.bounds;
        if x1 > x0 || y1 > y0 {
            x = x.clamp(x0, x1.max(x0));
            y = y.clamp(y0, y1.max(y0));
        }
        if [x, y] != [t.translation[0], t.translation[1]] {
            world.insert(e, Transform { translation: [x, y, t.translation[2]], ..t });
        }
    }
}

/// A grid of square tiles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Tilemap {
    /// The tileset image and its grid; tile n is cell n − 1 (0 = empty).
    pub tileset: String,
    pub grid: Grid,
    /// Tile size in world units.
    pub tile_size: f32,
    pub width: u32,
    pub height: u32,
    /// `width × height` tile numbers, row by row from the top; 0 = empty.
    pub tiles: Vec<u32>,
    /// Tile numbers that block movement.
    pub solid: Vec<u32>,
}

impl SceneComponent for Tilemap {
    fn check(&self) -> Result<(), String> {
        if self.tiles.len() != (self.width * self.height) as usize {
            return Err(format!(
                "tiles has {} entries; width × height is {} ({} × {})",
                self.tiles.len(),
                self.width * self.height,
                self.width,
                self.height
            ));
        }
        if !(self.tile_size.is_finite() && self.tile_size > 0.0) {
            return Err("tile_size must be above 0".into());
        }
        Ok(())
    }
}

impl Tilemap {
    pub fn at(&self, x: u32, y: u32) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.tiles[(y * self.width + x) as usize]
    }

    /// Solid tiles merged into as few boxes as rows and columns allow:
    /// (centre x, centre y, half width, half height) in the map's space,
    /// row 0 at the top, y up.
    pub fn solid_boxes(&self) -> Vec<[f32; 4]> {
        let solid = |x: u32, y: u32| {
            let t = self.at(x, y);
            t != 0 && self.solid.contains(&t)
        };
        let mut used = vec![false; self.tiles.len()];
        let mut out = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                if used[(y * self.width + x) as usize] || !solid(x, y) {
                    continue;
                }
                // Widest run in this row, then as many rows down as match it.
                let mut w = 1;
                while x + w < self.width
                    && solid(x + w, y)
                    && !used[(y * self.width + x + w) as usize]
                {
                    w += 1;
                }
                let mut h = 1;
                'grow: while y + h < self.height {
                    for dx in 0..w {
                        if !solid(x + dx, y + h) || used[((y + h) * self.width + x + dx) as usize] {
                            break 'grow;
                        }
                    }
                    h += 1;
                }
                for dy in 0..h {
                    for dx in 0..w {
                        used[((y + dy) * self.width + x + dx) as usize] = true;
                    }
                }
                let s = self.tile_size;
                out.push([
                    (x as f32 + w as f32 / 2.0) * s,
                    -(y as f32 + h as f32 / 2.0) * s,
                    w as f32 * s / 2.0,
                    h as f32 * s / 2.0,
                ]);
            }
        }
        out
    }

    /// Every tile to draw: (x, y of its top-left corner, texture rectangle).
    pub fn draw_list(&self) -> Vec<([f32; 2], [f32; 4])> {
        let mut out = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                let t = self.at(x, y);
                if t != 0 {
                    out.push((
                        [x as f32 * self.tile_size, -(y as f32) * self.tile_size],
                        self.grid.uv(t - 1),
                    ));
                }
            }
        }
        out
    }
}

/// Gives each tilemap's solid tiles fixed box colliders, as child entities
/// named `<map>/solid-<n>` (runtime only; Stop restores the saved scene).
pub fn build_tile_colliders(world: &mut World) {
    use crate::physics::{BodyKind, RigidBody};
    use crate::physics2d::{Collider2d, Shape2d};
    let maps: Vec<(Entity, Tilemap)> =
        world.query::<Tilemap>().map(|(e, m)| (e, m.clone())).collect();
    for (map, tm) in maps {
        let base = world.name_of(map);
        for (i, [cx, cy, hx, hy]) in tm.solid_boxes().into_iter().enumerate() {
            let e = world.spawn();
            world.insert(e, crate::world::Name(format!("{base}/solid-{i}")));
            world.insert(e, Transform { translation: [cx, cy, 0.0], ..Default::default() });
            world.insert(e, RigidBody { kind: BodyKind::Fixed, ..Default::default() });
            world.insert(
                e,
                Collider2d {
                    shape: Shape2d::Box { half_extents: [hx, hy] },
                    friction: 0.5,
                    restitution: 0.0,
                    density: 1.0,
                    sensor: false,
                },
            );
            let _ = world.set_parent(e, Some(map), None);
        }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register::<Sprite>("sprite");
    registry.register::<SpriteAnimation>("sprite-animation");
    registry.register::<Camera2d>("camera-2d");
    registry.register::<Tilemap>("tilemap");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_cells_and_flips_map_to_texture_rectangles() {
        let g = Grid { columns: 4, rows: 2 };
        assert_eq!(g.uv(0), [0.0, 0.0, 0.25, 0.5]);
        assert_eq!(g.uv(5), [0.25, 0.5, 0.25, 0.5]);
        let s = Sprite {
            image: "a.png".into(),
            grid: Some(g),
            cell: 1,
            flip_x: true,
            ..Default::default()
        };
        assert_eq!(s.uv(), [0.5, 0.0, -0.25, 0.5]);
        assert_eq!(s.world_size([400, 200]), [1.0, 1.0], "100 px cells at 100 px per unit");
    }

    #[test]
    fn animations_step_cells_loop_and_end() {
        let mut w = World::new();
        let e = w.spawn();
        w.insert(
            e,
            Sprite {
                image: "a.png".into(),
                grid: Some(Grid { columns: 4, rows: 1 }),
                ..Default::default()
            },
        );
        let mut clips = BTreeMap::new();
        clips.insert("run".to_string(), Clip { cells: vec![0, 1, 2], fps: 10.0, looping: true });
        clips.insert("die".to_string(), Clip { cells: vec![3], fps: 10.0, looping: false });
        w.insert(e, SpriteAnimation { clips, clip: "run".into(), playing: true, time: 0.0 });
        animate(&mut w, 0.15);
        assert_eq!(w.get::<Sprite>(e).unwrap().cell, 1);
        animate(&mut w, 0.2);
        assert_eq!(w.get::<Sprite>(e).unwrap().cell, 0, "looped past the end");
        let mut a = w.get::<SpriteAnimation>(e).unwrap().clone();
        a.clip = "die".into();
        a.time = 0.0;
        w.insert(e, a);
        animate(&mut w, 0.2);
        assert_eq!(w.get::<Sprite>(e).unwrap().cell, 3);
        assert!(!w.get::<SpriteAnimation>(e).unwrap().playing, "a one-shot stops at its end");
        let bad =
            SpriteAnimation { clip: "rnu".into(), ..w.get::<SpriteAnimation>(e).unwrap().clone() };
        assert!(bad.check().unwrap_err().contains("did you mean \"run\""));
    }

    #[test]
    fn the_camera_follows_smoothly_within_bounds() {
        let mut w = World::new();
        let player = w.spawn();
        w.insert(player, crate::world::Name("player".into()));
        w.insert(player, Transform { translation: [10.0, 0.0, 0.0], ..Default::default() });
        let cam = w.spawn();
        w.insert(cam, Transform::default());
        w.insert(cam, Camera2d { follow: "player".into(), smoothing: 0.5, ..Default::default() });
        follow(&mut w, 1.0 / 60.0);
        assert!(
            (w.get::<Transform>(cam).unwrap().translation[0] - 5.0).abs() < 1e-4,
            "half the gap per 1/60 s"
        );
        for _ in 0..60 {
            follow(&mut w, 1.0 / 60.0);
        }
        assert!((w.get::<Transform>(cam).unwrap().translation[0] - 10.0).abs() < 1e-3);
        w.insert(
            cam,
            Camera2d {
                follow: "player".into(),
                smoothing: 0.0,
                bounds: [0.0, 0.0, 4.0, 4.0],
                ..Default::default()
            },
        );
        follow(&mut w, 1.0 / 60.0);
        assert_eq!(w.get::<Transform>(cam).unwrap().translation[0], 4.0, "held inside bounds");
    }

    #[test]
    fn solid_tiles_merge_into_few_boxes() {
        // A floor 6 wide and a 2×2 block above its right end.
        #[rustfmt::skip]
        let tm = Tilemap {
            tileset: "t.png".into(), grid: Grid { columns: 4, rows: 4 }, tile_size: 1.0, width: 6, height: 3,
            tiles: vec![
                0, 0, 0, 0, 2, 2,
                0, 0, 0, 0, 2, 2,
                1, 1, 1, 1, 1, 1,
            ],
            solid: vec![1, 2],
        };
        tm.check().unwrap();
        let boxes = tm.solid_boxes();
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        assert!(boxes.contains(&[5.0, -1.5, 1.0, 1.5]), "the 2×2 block with the floor under it");
        assert!(boxes.contains(&[2.0, -2.5, 2.0, 0.5]), "the floor left of it");
        assert_eq!(tm.draw_list().len(), 10);
        let bad = Tilemap { width: 5, ..tm };
        assert!(bad.check().unwrap_err().contains("width × height"));
    }

    #[test]
    fn tile_colliders_stand_in_the_physics_world() {
        let mut w = World::new();
        let map = w.spawn();
        w.insert(map, crate::world::Name("level".into()));
        w.insert(map, Transform::default());
        w.insert(
            map,
            Tilemap {
                tileset: "t.png".into(),
                grid: Grid { columns: 1, rows: 1 },
                tile_size: 1.0,
                width: 3,
                height: 1,
                tiles: vec![1, 1, 1],
                solid: vec![1],
            },
        );
        build_tile_colliders(&mut w);
        let solid: Vec<Entity> =
            w.query::<crate::physics2d::Collider2d>().map(|(e, _)| e).collect();
        assert_eq!(solid.len(), 1);
        assert_eq!(w.name_of(solid[0]), "level/solid-0");
        assert_eq!(w.parent(solid[0]), Some(map));
    }
}
