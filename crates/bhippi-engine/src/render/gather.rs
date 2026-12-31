//! What there is to draw in the world, whatever looks at it: gathered once
//! and kept while only cameras and the selection change.
use std::collections::HashMap;

use super::paint::Kind;
use super::{
    GameRenderer, M4, MeshRenderer, Morphed, ObjectU, Primitive, V3, looks, math, objects_buffer,
    objects_group, paint, palette_buffer, posing, round, screen, vertex_buffer,
};
use crate::anim::{self, Parts};
use crate::lamps::{self, Lamps};
use crate::land::close::Stands;
use crate::looks::Looks;
use crate::moves;
use crate::wear::{self, Marks, Wear};
use std::sync::Arc;

use super::views::Eye;
use crate::world::{Entity, StableId, World};

/// Which part is drawn, with which maps.
pub(super) struct Group {
    pub model: Option<Arc<str>>,
    pub primitive: Option<Primitive>,
    pub part: usize,
    /// The model's material, for its maps.
    pub material: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct Draw {
    pub entity: Entity,
    pub group: usize,
    /// Its number in the objects.
    pub object: u32,
    /// Its place in `Scene::ids`; one more is its number in the ID picture.
    pub id: u32,
    pub blend: bool,
    /// Its picture cuts it out.
    pub cut: bool,
    pub shadow: bool,
    pub at: V3,
    /// How far ahead of the camera.
    pub depth: f32,
    /// Bent by its bones.
    pub skinned: bool,
    /// Its tiles lie by UVs of their own.
    pub tiled: bool,
    /// Blend shapes show: the entity's own copy of the part.
    pub morphed: Option<(Entity, usize)>,
    /// Around it in the world: middle and radius. None where bones or
    /// shapes may take it anywhere.
    pub round: Option<(V3, f32)>,
    /// Some of it may be on the picture.
    pub seen: bool,
    /// With lacquer, flakes or wear: drawn by the pipelines of `paint`.
    pub painted: bool,
    /// Its entity has a wear map, and dents in it.
    pub marked: bool,
    pub dented: bool,
    /// Light goes through it, or it mirrors what is around it.
    pub glass: bool,
    pub shiny: bool,
    /// The material of the library on it: its number in `Layers`.
    pub look: Option<u32>,
}

pub(super) struct Scene {
    pub draws: Vec<Draw>,
    pub groups: Vec<Group>,
    /// The entity of each object.
    pub ids: Vec<Option<StableId>>,
    /// How many of the draws and groups are the entities' own; after them
    /// come the pieces of a world, for one eye (`pieces`).
    pub own: (usize, usize),
    /// Some models are there in the version for this eye.
    pub by_distance: bool,
}

impl GameRenderer {
    pub(super) fn bind_objects(&mut self) {
        self.objects_group = objects_group(
            &self.device,
            &self.object_layout,
            &self.objects,
            &self.palette,
            &self.order,
        );
    }

    /// Goes through the world's meshes and hands them to the GPU.
    pub(super) fn gather(
        &mut self,
        world: &World,
        two_d: bool,
        night: f32,
        (eye, height): (&Eye, u32),
    ) -> Scene {
        let mut object_data: Vec<ObjectU> = Vec::new();
        // The pieces of a world lie in front of them, all with one id.
        let before = self.pieces.as_ref().map_or(0, |p| p.still.len()) as u32;
        let mut ids: Vec<Option<StableId>> =
            super::pieces::id_of(world, self.pieces.as_ref()).into_iter().collect();
        let mut by_distance = false;
        let mut draws: Vec<Draw> = Vec::new();
        let mut groups: Vec<Group> = Vec::new();
        // Where each model's parts start in `groups`, and each shape.
        let mut model_groups: HashMap<Arc<str>, usize> = HashMap::new();
        let mut shape_groups: HashMap<Primitive, usize> = HashMap::new();
        let mut bones: Vec<M4> = Vec::new();
        self.frames += 1;
        let any_wear = !two_d && world.query::<Wear>().next().is_some();
        let any_lamps = !two_d && world.query::<Lamps>().next().is_some();
        // Materials of the library on parts. Out of `self`: the models are
        // read while it is asked.
        let any_looks = !two_d && world.query::<Looks>().next().is_some();
        let mut layers = self.layers.take().filter(|_| any_looks);
        if any_looks {
            layers.get_or_insert_with(|| looks::Layers::new(&self.maker, &self.project)).begin();
        }
        // The entities with marks on them, and their models.
        let mut worn: Vec<(Entity, String)> = Vec::new();
        // The kinds of painted things there are.
        let mut painted = [false; 4];
        let mut plain: Vec<String> = Vec::new();
        // Models that cannot show what their entity asks for.
        let mut dark: Vec<String> = Vec::new();
        let mut wrong: Vec<String> = Vec::new();
        if !two_d {
            let mut meshes: Vec<(Entity, MeshRenderer)> =
                world.query::<MeshRenderer>().map(|(e, m)| (e, m.clone())).collect();
            meshes.sort_by_key(|(e, _)| world.stable_id(*e));
            // A world's pieces, and those with versions for farther off, come
            // on threads of their own while pictures are drawn.
            let mut new: Vec<String> = meshes
                .iter()
                .filter(|(e, m)| m.visible && !world.has::<Stands>(*e))
                .filter_map(|(_, m)| m.model.clone())
                .filter(|f| !self.models.contains_key(f))
                .collect();
            new.retain(|f| self.single(f));
            self.load_models(new.iter().map(String::as_str));
            for (e, mr) in meshes {
                if !mr.visible {
                    continue;
                }
                let world_m = world.world_matrix(e);
                let at = [world_m[3][0], world_m[3][1], world_m[3][2]];
                if let Some(file) = mr.model.clone() {
                    // Until its model is there it is one of the many pieces.
                    if world.has::<Stands>(e) && !self.have(&file, true) {
                        continue;
                    }
                    let marked = world.get::<Marks>(e).is_some_and(|m| m.count > 0);
                    let looks = world.get::<Looks>(e);
                    let (file, own) = match looks {
                        // Its parts are named in the file itself.
                        Some(_) => (Arc::from(file.as_str()), true),
                        None => self.for_distance(&file, &world_m, (eye, height), marked),
                    };
                    by_distance |= !own;
                    self.load_model(&file);
                    let Some(Some(model)) = self.models.get(&*file) else { continue };
                    let group = *model_groups.entry(file.clone()).or_insert_with(|| {
                        groups.extend(model.parts.iter().enumerate().map(|(part, p)| Group {
                            model: Some(file.clone()),
                            primitive: None,
                            part,
                            material: p.material,
                        }));
                        groups.len() - model.parts.len()
                    });
                    // Its own wear or that of what it is a part of. Marks are
                    // only made on the first.
                    let owner = if any_wear { wear::owner(world, e) } else { None };
                    let state = owner.and_then(|o| world.get::<Wear>(o));
                    let marks = owner
                        .filter(|o| *o == e)
                        .and_then(|o| world.get::<Marks>(o))
                        .filter(|m| m.count > 0);
                    let levels = state.map_or([0.0; 4], Wear::levels);
                    let dents = marks.is_some_and(|m| m.dented) && state.is_some_and(|w| w.dents);
                    let mut has = if marks.is_some() { paint::HAS_MAP } else { 0 };
                    has |= if dents { paint::HAS_DENTS } else { 0 };
                    has |= if owner.is_some_and(|o| o != e) { paint::TURNS } else { 0 };
                    let wears = |m: &super::GpuMaterial| m.finish.is_some_and(|f| f.wears());
                    if owner == Some(e) && !model.materials.iter().any(wears) {
                        plain.push(file.to_string());
                    } else if marks.is_some() {
                        worn.push((e, file.to_string()));
                    }
                    // What its lamps show: its own, or those of the whole.
                    let shown = if any_lamps { lamps::shown(world, e) } else { None };
                    let shown = shown.map(|s| s.in_light(night));
                    if world.has::<Lamps>(e) && !model.materials.iter().any(|m| m.lamp.is_some()) {
                        dark.push(file.to_string());
                    }
                    let core = paint::core(model.bounds, levels);
                    // The meshes stand in metres already (`Model::root` is
                    // only for posing bones).
                    let m = world_m;
                    let normal = math::transpose(&math::invert(&m));
                    let rig = model.rig.as_ref();
                    let parts = world.get::<Parts>(e).zip(rig);
                    if own && let Some(Err(told)) = parts.map(|(p, rig)| rig.check_parts(p)) {
                        wrong.push(format!("model {file}: {} {}", told.message, told.fix));
                    }
                    // Without an animation a model stands as its file shows it.
                    let shifts = rig.map_or_else(Vec::new, |rig| moves::shifts(world, e, rig));
                    // What hangs on bones, as a tank's tracks do, goes along
                    // with those that moved.
                    let clip = world.get::<anim::Animation>(e);
                    let hangs = || model.parts.iter().any(|p| p.hangs());
                    let posed = clip.is_some() || !shifts.is_empty() && hangs();
                    let pose = rig.filter(|_| posed).map(|rig| {
                        let mut pose = anim::pose(rig, clip);
                        anim::place(rig, &shifts, &mut pose.bones);
                        pose
                    });
                    let moved = rig.map_or_else(Vec::new, |rig| anim::moved(rig, &shifts));
                    for (i, part) in model.parts.iter().enumerate() {
                        let moving = pose.as_ref().zip(part.moving.as_deref());
                        let skin = moving.and_then(|(p, m)| Some((p, m.mesh.skin.as_ref()?)));
                        // Where this part stands, when it left its place.
                        let by = part.node.filter(|_| skin.is_none());
                        let (m, normal) = match by.and_then(|n| *moved.get(n)?) {
                            Some(by) => {
                                let m = math::mul(&m, &by);
                                (m, math::transpose(&math::invert(&m)))
                            }
                            None => (m, normal),
                        };
                        // One that is like an earlier part is drawn with
                        // that one's vertices.
                        let (seat, normal) = match &part.copy {
                            Some((_, place)) => {
                                let seat = math::mul(&m, place);
                                (seat, math::transpose(&math::invert(&seat)))
                            }
                            None => (m, normal),
                        };
                        let first = bones.len() as u32;
                        bones.extend(part.copy.map(|(_, place)| place));
                        if let Some((p, skin)) = skin {
                            bones.extend(skin.bones.iter().zip(&skin.inverse_bind).map(
                                |(&b, bind)| {
                                    let at = p.bones.get(b).unwrap_or(&math::IDENTITY);
                                    math::mul(at, bind)
                                },
                            ));
                        }
                        let morphed = moving.is_some_and(|(p, m)| {
                            let known = self.morphed.get_mut(&(e, i));
                            if let Some(known) = known.filter(|k| k.weights == p.shapes) {
                                known.frame = self.frames;
                                return true;
                            }
                            let Some((at, mut normals)) = posing::morph_mesh(&m.mesh, &p.shapes)
                            else {
                                return false;
                            };
                            if normals.len() != at.len() {
                                normals = bhippi_formats::smooth_normals(&at, &m.mesh.indices);
                            }
                            let copy = Morphed {
                                weights: p.shapes.clone(),
                                vertices: vertex_buffer(&self.device, &at, &normals, &m.mesh.uvs),
                                frame: self.frames,
                            };
                            self.morphed.insert((e, i), copy);
                            true
                        });
                        let mat = part.material.and_then(|i| model.materials.get(i));
                        let mut color = mat.map_or([0.8, 0.8, 0.8, 1.0], |m| m.color);
                        let finish = mat.and_then(|m| m.finish);
                        let mut clean = [0.0; 4];
                        let anew = mr.paint.zip(finish);
                        if let Some(anew) =
                            anew.and_then(|(to, f)| f.repainted(to.map(math::linear)))
                        {
                            let [r, g, b] = anew.0;
                            (color, clean) = ([r, g, b, color[3]], anew.1);
                        }
                        if let Some(t) = mr.tint {
                            let t = math::linear4(t);
                            color = [
                                color[0] * t[0],
                                color[1] * t[1],
                                color[2] * t[2],
                                color[3] * t[3],
                            ];
                        }
                        let [clear, thick] = mat.map_or([0; 2], |mat| {
                            screen::glass(mat.transmission, mat.ior, part.bounds, &m)
                        });
                        // Without `lamps` it glows as its file says.
                        let lamp = mat.and_then(|m| m.lamp);
                        let glow = match lamp.zip(shown) {
                            Some((l, s)) => s.steady(&l),
                            None => mat.map_or([0.0; 3], |m| m.emissive),
                        };
                        let flashes = lamp.zip(shown).and_then(|(l, s)| {
                            let blinks = || s.flash(&l).map(|(c, t)| (c, paint::ROUND + t));
                            s.signal(&l).or_else(blinks)
                        });
                        let none = if lamp.is_some() { paint::NO_SIGNAL } else { paint::NO_LAMP };
                        let ([r, g, b], lit) = flashes.unwrap_or(([0.0; 3], none));
                        let kind = Kind { skinned: skin.is_some(), tiled: part.tiles.is_some() };
                        painted[kind.number()] |= finish.is_some();
                        let marked = marks.is_some() && finish.is_some_and(|f| f.wears());
                        let has = if part.wheel { has | paint::TURNS } else { has };
                        let has = match part.copy {
                            Some(_) => has & !paint::HAS_DENTS | paint::IS_COPY,
                            None => has,
                        };
                        let on = |looks: &Looks| {
                            let laid = looks.on(mat.map_or("", |m| m.name.as_str()))?;
                            let shut =
                                part.material.filter(|_| mat.is_some_and(|m| m.shut.is_some()));
                            let guide = shut.map(|i| (file.clone(), i));
                            let about = round(part.bounds, &m);
                            layers.as_mut()?.ask(laid, guide, about, (eye, height))
                        };
                        let look = looks.and_then(on);
                        ids.push(world.stable_id(e));
                        let mut object = ObjectU {
                            lamp: [r, g, b, lit],
                            maps: mat.map_or([1.0, 0.0, 0.0, 0.0], |m| m.rough),
                            clean,
                            coat: finish.map_or([0.0; 4], |f| f.coat),
                            worn: finish
                                .map_or([0.0; 4], |f| f.worn(if f.wears() { has } else { 0 })),
                            core: if finish.is_some() { core } else { [0; 4] },
                            model: seat,
                            normal,
                            color,
                            material: [
                                mat.map_or(0.0, |m| m.metallic),
                                mat.map_or(0.6, |m| m.roughness),
                                mat.map_or(0.0, |m| m.tiles),
                                mat.map_or(0.0, |m| m.bump),
                            ],
                            emissive: [glow[0], glow[1], glow[2], mat.map_or(0.0, |m| -m.strands)],
                            skin: [first, ids.len() as u32, clear, thick],
                            soft: mat
                                .map_or([0.0; 4], |m| [m.soft[0], m.soft[1], m.soft[2], m.cutoff]),
                        };
                        if look.is_some() {
                            let stands = looks::stands(model.bounds, &world_m);
                            let thick = screen::glass(1.0, 1.0, part.bounds, &m)[1];
                            looks::tell(&mut object, stands, finish, part.copy.is_some(), thick);
                        }
                        object_data.push(object);
                        draws.push(Draw {
                            entity: e,
                            group: group + part.copy.map_or(i, |(first, _)| first),
                            object: before + object_data.len() as u32 - 1,
                            id: ids.len() as u32 - 1,
                            blend: color[3] < 0.999 && look.is_none(),
                            cut: mat.is_some_and(|m| m.cutoff > 0.0) && look.is_none(),
                            shadow: mr.cast_shadows,
                            at,
                            depth: 0.0,
                            skinned: skin.is_some(),
                            tiled: kind.tiled,
                            morphed: morphed.then_some((e, i)),
                            round: (skin.is_none() && !morphed).then(|| round(part.bounds, &m)),
                            seen: true,
                            painted: finish.is_some(),
                            marked,
                            dented: marked && dents && part.copy.is_none() && look.is_none(),
                            glass: false,
                            shiny: false,
                            look,
                        });
                    }
                } else if let Some(p) = mr.primitive {
                    let s = &mr.surface;
                    let color = math::linear4(s.color);
                    let bounds = self.shapes.get(&p).map(|s| s.parts[0].bounds);
                    let bounds = bounds.unwrap_or_default();
                    let [clear, thick] = screen::glass(s.transmission, s.ior, bounds, &world_m);
                    let look = world.get::<Looks>(e).and_then(|looks| {
                        let about = round(bounds, &world_m);
                        layers.as_mut()?.ask(looks.on("")?, None, about, (eye, height))
                    });
                    ids.push(world.stable_id(e));
                    let mut object = ObjectU {
                        model: world_m,
                        normal: math::transpose(&math::invert(&world_m)),
                        color,
                        material: [s.metallic, s.roughness, 0.0, 0.0],
                        emissive: [
                            s.emissive[0],
                            s.emissive[1],
                            s.emissive[2],
                            if mr.ground_grid && p == Primitive::Plane { 1. } else { 0. },
                        ],
                        skin: [0, ids.len() as u32, clear, thick],
                        soft: [0.0; 4],
                        coat: [0.0; 4],
                        worn: [0.0; 4],
                        core: [0; 4],
                        lamp: [0.0, 0.0, 0.0, paint::NO_LAMP],
                        maps: [1.0, 0.0, 0.0, 0.0],
                        clean: [0.0; 4],
                    };
                    if look.is_some() {
                        let stands = looks::stands(bounds, &world_m);
                        let thick = screen::glass(1.0, 1.0, bounds, &world_m)[1];
                        looks::tell(&mut object, stands, None, false, thick);
                    }
                    object_data.push(object);
                    let group = *shape_groups.entry(p).or_insert_with(|| {
                        groups.push(Group {
                            model: None,
                            primitive: Some(p),
                            part: 0,
                            material: None,
                        });
                        groups.len() - 1
                    });
                    draws.push(Draw {
                        entity: e,
                        group,
                        object: before + object_data.len() as u32 - 1,
                        id: ids.len() as u32 - 1,
                        blend: color[3] < 0.999 && look.is_none(),
                        cut: false,
                        shadow: mr.cast_shadows,
                        at,
                        depth: 0.0,
                        skinned: false,
                        tiled: false,
                        morphed: None,
                        round: self.shapes.get(&p).map(|s| round(s.parts[0].bounds, &world_m)),
                        seen: true,
                        painted: false,
                        marked: false,
                        dented: false,
                        glass: false,
                        shiny: false,
                        look,
                    });
                }
            }
        }
        self.layers = layers;
        self.morphed.retain(|_, m| m.frame == self.frames);
        self.paint_marks(world, worn);
        for kind in Kind::ALL {
            if painted[kind.number()] {
                self.painted.ready(&self.device, &self.layouts, kind);
            }
        }
        for file in plain {
            self.report(format!(
                "model {file}: wear does not show on it, because none of its materials say what \
                 surface they are."
            ));
        }
        for file in dark {
            self.report(format!(
                "model {file}: `lamps` does not show on it, because none of its materials say \
                 what lamp they are."
            ));
        }
        wrong.into_iter().for_each(|line| self.report(line));
        if !bones.is_empty() {
            let size = std::mem::size_of_val(bones.as_slice()) as u64;
            if size > self.palette.size() {
                self.palette = palette_buffer(&self.device, bones.len().next_power_of_two());
                self.bind_objects();
            }
            self.queue.write_buffer(&self.palette, 0, bytemuck::cast_slice(&bones));
        }

        let size = std::mem::size_of::<ObjectU>() as u64;
        let front = u64::from(before) * size;
        if front + object_data.len() as u64 * size > self.objects.size() {
            let count = before as usize + object_data.len();
            self.objects = objects_buffer(&self.device, count.next_power_of_two());
            self.bind_objects();
            self.send_pieces();
        }
        if !object_data.is_empty() {
            self.queue.write_buffer(&self.objects, front, bytemuck::cast_slice(&object_data));
        }
        let own = (draws.len(), groups.len());
        Scene { draws, groups, ids, own, by_distance }
    }
}
