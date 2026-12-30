//! Questions about the meshes in the scene: their bounds, which of them a
//! rectangle of the picture touches, and their vertices and edges. A mesh's
//! numbers come back from the GPU the first time they are asked for.
use std::collections::HashSet;

use wgpu::util::DeviceExt as _;

use super::views::{Bounds, Eye, corners, join};
use super::{GameRenderer, M4, MeshRenderer, Part, Primitive, V3, Vertex, math, studio};
use crate::world::{Entity, World};

/// A mesh on the CPU.
pub(super) struct Numbers {
    pub positions: Vec<V3>,
    pub indices: Vec<u32>,
}

/// The mesh parts of a scene's entity.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct PartKey {
    pub model: Option<String>,
    pub primitive: Option<Primitive>,
    pub part: usize,
}

/// Where a box of a mesh is in the world, its corners turned with it.
fn placed(b: Bounds, m: &M4) -> Option<Bounds> {
    corners(b).into_iter().map(|c| math::point(m, c)).fold(None, |a, p| join(a, [p, p]))
}

impl GameRenderer {
    /// The parts an entity draws, and where.
    pub(super) fn parts_of(&mut self, world: &World, e: Entity) -> Vec<PartKey> {
        let Some(mesh) = world.get::<MeshRenderer>(e).filter(|m| m.visible) else {
            return Vec::new();
        };
        let (model, primitive) = (mesh.model.clone(), mesh.primitive);
        let count = match (&model, primitive) {
            (Some(file), _) => {
                self.load_model(file);
                self.models.get(file).and_then(|m| m.as_ref()).map_or(0, |m| m.parts.len())
            }
            (None, p) => usize::from(p.is_some()),
        };
        let primitive = primitive.filter(|_| model.is_none());
        (0..count).map(|part| PartKey { model: model.clone(), primitive, part }).collect()
    }

    fn part_mut(&mut self, k: &PartKey) -> Option<&mut Part> {
        match (&k.model, k.primitive) {
            (Some(f), _) => self.models.get_mut(f)?.as_mut()?.parts.get_mut(k.part),
            (None, Some(p)) => self.shapes.get_mut(&p)?.parts.get_mut(k.part),
            _ => None,
        }
    }

    pub(super) fn part(&self, k: &PartKey) -> Option<&Part> {
        self.part_of(k.model.as_deref(), k.primitive, k.part)
    }

    /// Brings the numbers of these parts to the CPU, in one go.
    pub(super) fn fetch(&mut self, keys: &HashSet<PartKey>) {
        let missing: Vec<&PartKey> =
            keys.iter().filter(|k| self.part(k).is_some_and(|p| p.numbers.is_none())).collect();
        if missing.is_empty() {
            return;
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let copies: Vec<[wgpu::Buffer; 2]> = missing
            .iter()
            .filter_map(|k| self.part(k))
            .map(|p| {
                [&p.vertices, &p.indices].map(|from| {
                    let to = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("mesh numbers"),
                        size: from.size(),
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    });
                    encoder.copy_buffer_to_buffer(from, 0, &to, 0, from.size());
                    to
                })
            })
            .collect();
        self.queue.submit([encoder.finish()]);
        for b in copies.iter().flatten() {
            b.map_async(wgpu::MapMode::Read, .., |_| {});
        }
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        for (k, [vertices, indices]) in missing.into_iter().zip(copies) {
            let read = |b: &wgpu::Buffer| b.get_mapped_range(..).map(|d| d.to_vec()).ok();
            let (Some(v), Some(i)) = (read(&vertices), read(&indices)) else { continue };
            let count = self.part(k).map_or(0, |p| p.count as usize);
            // A copy has the numbers of the mesh it is like.
            let place = self.part(k).and_then(|p| p.copy).map(|(_, place)| place);
            let positions = v
                .as_chunks::<{ size_of::<Vertex>() }>()
                .0
                .iter()
                .map(|v| bytemuck::pod_read_unaligned(&v[..12]))
                .map(|p| place.map_or(p, |m| math::point(&m, p)));
            let indices =
                i.as_chunks::<4>().0.iter().map(|n| bytemuck::pod_read_unaligned(n)).take(count);
            let numbers = Numbers { positions: positions.collect(), indices: indices.collect() };
            if let Some(p) = self.part_mut(k) {
                p.numbers = Some(numbers);
            }
        }
    }

    /// Makes the line lists of these parts.
    pub(super) fn make_edges(&mut self, keys: &HashSet<PartKey>) {
        let missing: HashSet<PartKey> = keys
            .iter()
            .filter(|k| self.part(k).is_some_and(|p| p.edges.is_none()))
            .cloned()
            .collect();
        self.fetch(&missing);
        for k in &missing {
            let Some(n) = self.part(k).and_then(|p| p.numbers.as_ref()) else { continue };
            let mut lines = studio::edges(&n.positions, &n.indices);
            let count = lines.len() as u32;
            lines.resize(lines.len().max(2), 0);
            let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh edges"),
                contents: bytemuck::cast_slice(&lines),
                usage: wgpu::BufferUsages::INDEX,
            });
            if let Some(p) = self.part_mut(k) {
                p.edges = Some((buffer, count));
            }
        }
    }

    /// The box around everything an entity and what is below it draws; what
    /// draws nothing counts with its place when `points`.
    pub fn bounds_below(&mut self, world: &World, top: Entity, points: bool) -> Option<Bounds> {
        let (mut out, mut stack) = (None, vec![top]);
        while let Some(e) = stack.pop() {
            stack.extend_from_slice(world.children(e));
            match self.bounds_of(world, e) {
                Some(b) => out = join(out, b),
                None if points => {
                    let m = world.world_matrix(e);
                    let p = [m[3][0], m[3][1], m[3][2]];
                    out = join(out, [p, p]);
                }
                None => {}
            }
        }
        out
    }

    fn bounds_of(&mut self, world: &World, e: Entity) -> Option<Bounds> {
        let keys = self.parts_of(world, e);
        let m = world.world_matrix(e);
        keys.iter().filter_map(|k| placed(self.part(k)?.bounds, &m)).fold(None, join)
    }

    /// The box around all meshes of the scene.
    pub fn scene_bounds(&mut self, world: &World) -> Option<Bounds> {
        let all: Vec<Entity> = world.query::<MeshRenderer>().map(|(e, _)| e).collect();
        all.into_iter()
            .filter_map(|e| self.bounds_of(world, e))
            .filter(|b| b.iter().flatten().all(|v| v.is_finite()))
            .fold(None, join)
    }

    /// The lowest point of an entity and what is below it, to the vertex.
    pub fn lowest(&mut self, world: &World, top: Entity) -> Option<f32> {
        let (mut out, mut stack) = (None::<f32>, vec![top]);
        while let Some(e) = stack.pop() {
            stack.extend_from_slice(world.children(e));
            let keys = self.parts_of(world, e);
            self.fetch(&keys.iter().cloned().collect());
            let m = world.world_matrix(e);
            for n in keys.iter().filter_map(|k| self.part(k)?.numbers.as_ref()) {
                for p in &n.positions {
                    let y = math::point(&m, *p)[1];
                    out = Some(out.map_or(y, |o| o.min(y)));
                }
            }
        }
        out
    }

    /// Every vertex of the scene's visible meshes, without those of `hide`.
    pub fn vertices(&mut self, world: &World, hide: &HashSet<Entity>) -> Vec<V3> {
        let all: Vec<Entity> =
            world.query::<MeshRenderer>().map(|(e, _)| e).filter(|e| !hide.contains(e)).collect();
        let parts: Vec<(Entity, Vec<PartKey>)> =
            all.into_iter().map(|e| (e, self.parts_of(world, e))).collect();
        self.fetch(&parts.iter().flat_map(|(_, k)| k.iter().cloned()).collect());
        let mut out = Vec::new();
        for (e, keys) in &parts {
            let m = world.world_matrix(*e);
            for n in keys.iter().filter_map(|k| self.part(k)?.numbers.as_ref()) {
                out.extend(n.positions.iter().map(|p| math::point(&m, *p)));
            }
        }
        out
    }

    /// The entities whose meshes touch a rectangle of a view (`lo` and `hi`
    /// corners from -1 to 1), also where something hides them.
    pub(super) fn touching(
        &mut self,
        world: &World,
        eye: &Eye,
        lo: [f32; 2],
        hi: [f32; 2],
    ) -> Vec<Entity> {
        let all: Vec<Entity> = world.query::<MeshRenderer>().map(|(e, _)| e).collect();
        let mut out = Vec::new();
        for e in all {
            let m = world.world_matrix(e);
            for k in self.parts_of(world, e) {
                let Some(b) = self.part(&k).map(|p| p.bounds) else { continue };
                let on: Option<Vec<[f32; 2]>> =
                    corners(b).iter().map(|c| eye.on(math::point(&m, *c))).collect();
                if let Some(on) = &on {
                    let outside = (0..2).any(|a| {
                        on.iter().all(|p| p[a] < lo[a]) || on.iter().all(|p| p[a] > hi[a])
                    });
                    if outside {
                        continue;
                    }
                    let inside = |p: &[f32; 2]| (0..2).all(|a| p[a] >= lo[a] && p[a] <= hi[a]);
                    if on.iter().all(inside) {
                        out.push(e);
                        break;
                    }
                }
                self.fetch(&HashSet::from([k.clone()]));
                let Some(n) = self.part(&k).and_then(|p| p.numbers.as_ref()) else { continue };
                let hit = n.indices.as_chunks::<3>().0.iter().any(|t| {
                    let at = t.map(|i| n.positions.get(i as usize).copied().unwrap_or_default());
                    touches(eye, at.map(|p| math::point(&m, p)), lo, hi)
                });
                if hit {
                    out.push(e);
                    break;
                }
            }
        }
        out
    }
}

/// Whether a triangle's picture and a rectangle share a point.
fn touches(eye: &Eye, t: [V3; 3], lo: [f32; 2], hi: [f32; 2]) -> bool {
    // Only what is before the camera.
    let edge = if eye.flat { f32::MIN } else { eye.near };
    let deep = t.map(|p| eye.ahead(p));
    let mut on: Vec<[f32; 2]> = Vec::with_capacity(4);
    for i in 0..3 {
        let j = (i + 1) % 3;
        if deep[i] >= edge {
            on.extend(eye.on(t[i]));
        }
        if (deep[i] >= edge) != (deep[j] >= edge) {
            let f = (edge - deep[i]) / (deep[j] - deep[i]);
            on.extend(eye.on(math::add(t[i], math::scale(math::sub(t[j], t[i]), f))));
        }
    }
    if on.is_empty() {
        return false;
    }
    let square = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    let apart = |n: [f32; 2]| {
        let along = |p: &[f32; 2]| p[0] * n[0] + p[1] * n[1];
        let span = |v: &[[f32; 2]]| {
            v.iter().map(along).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)))
        };
        let (a, b) = (span(&on), span(&square));
        a.1 < b.0 || b.1 < a.0
    };
    if apart([1.0, 0.0]) || apart([0.0, 1.0]) {
        return false;
    }
    !(0..on.len()).any(|i| {
        let (p, q) = (on[i], on[(i + 1) % on.len()]);
        apart([p[1] - q[1], q[0] - p[0]])
    })
}

#[cfg(test)]
mod tests {
    use super::super::Camera;
    use super::*;

    #[test]
    fn a_triangle_touches_a_rectangle_only_where_it_shows() {
        let eye =
            Eye::perspective(&math::IDENTITY, &Camera { fov: 90.0, ..Default::default() }, 1.);
        // Its picture covers the lower left half of -0.5..0.5.
        let t = [[-5., -5., -10.], [5., -5., -10.], [-5., 5., -10.]];
        assert!(touches(&eye, t, [-0.1, -0.1], [0.1, 0.1]));
        assert!(touches(&eye, t, [-0.9, -0.9], [0.9, 0.9]), "all inside");
        assert!(touches(&eye, t, [-0.4, -0.4], [-0.39, -0.39]), "a point inside it");
        assert!(!touches(&eye, t, [0.2, 0.2], [0.4, 0.4]), "its box, not it");
        assert!(!touches(&eye, t.map(|p| [p[0], p[1], 10.]), [-1., -1.], [1., 1.]), "behind");
        // Through the camera's plane: only the part in front counts.
        let floor = [[-9., -1., -20.], [9., -1., -20.], [0., -1., 20.]];
        assert!(touches(&eye, floor, [-0.1, -0.6], [0.1, -0.5]));
        assert!(!touches(&eye, floor, [-0.1, 0.1], [0.1, 0.5]), "not above the horizon");
    }
}
