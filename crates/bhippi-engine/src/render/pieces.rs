//! Draws the pieces of a world from a file (engine plan G3.54, G3.54b): each
//! kind once with all its places, in the version that goes with how large it
//! is on the picture (`bhippi_formats::far`), and only what may show. Their
//! places never change, so what the GPU needs of them is sent once and stays
//! at the front of the objects; a picture only names the ones it draws.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, mpsc};

use bhippi_formats::LampFunction;
use bhippi_formats::far::{self, LOTS};

use super::gather::{Draw, Group, Scene};
use super::ground::GroundMesh;
use super::lamps::{self, Source};
use super::math::{self, M4, V3};
use super::paint::{self, Kind};
use super::views::Eye;
use super::{
    GameRenderer, GpuModel, Light, LightKind, MeshRenderer, ObjectU, objects_buffer, round, screen,
};
use crate::day::Hour;
use crate::land::close::Stands;
use crate::land::{Land, Landscape};
use crate::world::{Entity, StableId, World};

/// The model itself, and those for farther off.
pub(crate) const VERSIONS: usize = far::STEPS + 1;
/// Smaller than this on the picture, in pixels from its middle, it is left out.
const LEAST: f32 = 1.1;
/// How far from the eye things in a world throw shadows.
pub(super) const SHADOWS: f32 = 240.0;
/// Video memory for the models of a world, in bytes. A town has more kinds of
/// pieces than any card has room for; so many are never seen at once.
pub(super) const ROOM: u64 = 2560 << 20;
/// So many pictures after it was last needed a model may go.
pub(super) const UNSEEN: u64 = 600;
/// How many street lamps throw light at a time, and how far.
const LAMPS: usize = 10;
const LAMP_REACH: f32 = 24.0;
/// How many lamps in rooms do, and how many of those throw shadows.
const ROOMS: usize = 6;
const ROOMS_CAST: usize = 3;

/// Which version is drawn for a radius of so many pixels.
pub(super) fn version(pixels: f32) -> usize {
    far::UNTIL.iter().take_while(|until| pixels <= **until).count()
}

/// The files of a model's versions, the nearest first. Where one is missing
/// the one before it stands in.
pub(crate) fn files(project: &Path, file: &str) -> [Arc<str>; VERSIONS] {
    let mut last: Arc<str> = file.into();
    std::array::from_fn(|step| {
        if step > 0 {
            let beside = far::beside(file, step);
            if project.join(&beside).is_file() {
                last = beside.into();
            }
        }
        last.clone()
    })
}

/// A version of a kind of piece on the GPU.
struct Ready {
    file: Arc<str>,
    /// Number of its first object; for each place all its parts follow.
    first: u32,
    parts: Vec<PartOf>,
    /// Its model is there. It may have gone while nobody saw it; its objects
    /// stay.
    here: bool,
    /// The number of the last picture that needed it.
    seen: u64,
}

struct PartOf {
    material: Option<usize>,
    kind: Kind,
    blend: bool,
    cut: bool,
    painted: bool,
    glass: bool,
    shiny: bool,
    /// The light it gives at night, and the rooms it comes from.
    lamp: Option<([f32; 3], Option<usize>)>,
}

struct KindOf {
    id: String,
    /// Nobody has made its model yet.
    awaited: bool,
    files: [Arc<str>; VERSIONS],
    ready: [Option<Ready>; VERSIONS],
    failed: bool,
    /// Around it, in its own metres; once a version is there.
    round: Option<(V3, f32)>,
    /// Its places in `Pieces::seats`.
    seats: std::ops::Range<usize>,
    /// Where it throws light from, when it is a street lamp, and the light.
    light: Option<(V3, [f32; 3])>,
}

/// Of what waits on its way.
const NOWHERE: (usize, usize) = (usize::MAX, 0);

struct SeatOf {
    /// Its set and its number there.
    of: (usize, usize),
    m: M4,
    scale: f32,
    paint: Option<[f32; 3]>,
}

/// What shines at night.
struct Shines {
    object: u32,
    light: [f32; 3],
    /// Of a window: 0 to 1, how early it has a light and how late still.
    chance: Option<f32>,
}

/// Which windows of a house have a light together: `far::LOTS`, and all of
/// those of a ship.
pub(super) fn window(material: &str) -> Option<usize> {
    if material.starts_with("lamp_window") {
        return Some(LOTS.len());
    }
    LOTS.iter().position(|l| *l == material)
}

/// A world's pieces and ground.
pub(super) struct Pieces {
    key: (String, String),
    pub land: Arc<Land>,
    /// `Made::turn` of what is known to be there.
    turn: u64,
    entity: Entity,
    pub ground: Option<GroundMesh>,
    kinds: Vec<KindOf>,
    seats: Vec<SeatOf>,
    /// What the GPU has of all places, and how much of it is there already.
    pub still: Vec<ObjectU>,
    sent: usize,
    /// Those that give light at night.
    lit: Vec<Shines>,
    /// Those that are entities by now, as somebody is near.
    close: HashSet<(usize, usize)>,
    /// How much of a night it is for them, and how many windows are lit.
    night: [f32; 2],
    /// The ways' starts are among the seats: nothing moves yet.
    standing: bool,
}

/// Reads models on threads of its own.
pub(super) struct Loader {
    ask: Arc<(Mutex<Asked>, Condvar)>,
    got: mpsc::Receiver<(String, Result<GpuModel, String>)>,
    waiting: HashSet<String>,
}

#[derive(Default)]
struct Asked {
    files: VecDeque<String>,
    stop: bool,
}

impl Loader {
    fn new(r: &GameRenderer) -> Self {
        let ask: Arc<(Mutex<Asked>, Condvar)> = Arc::default();
        let (give, got) = mpsc::channel();
        for i in 0..3 {
            let (ask, give) = (ask.clone(), give.clone());
            let (maker, project) = (r.maker.clone(), r.project.clone());
            let work = move || {
                loop {
                    let file = {
                        let (asked, more) = &*ask;
                        let mut asked = asked.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if asked.stop {
                                return;
                            }
                            if let Some(file) = asked.files.pop_front() {
                                break file;
                            }
                            asked = more.wait(asked).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let model = maker.model(&project.join(&file), super::maker::AMONG_MANY);
                    if give.send((file, model)).is_err() {
                        return;
                    }
                }
            };
            let thread = std::thread::Builder::new().name(format!("models {i}"));
            if thread.spawn(work).is_err() {
                break;
            }
        }
        Self { ask, got, waiting: HashSet::new() }
    }

    /// Asks for a file; the small ones for far away go first.
    fn ask(&mut self, file: &str, first: bool) {
        if !self.waiting.insert(file.to_string()) {
            return;
        }
        let (asked, more) = &*self.ask;
        let mut asked = asked.lock().unwrap_or_else(|e| e.into_inner());
        if first {
            asked.files.push_front(file.to_string());
        } else {
            asked.files.push_back(file.to_string());
        }
        more.notify_one();
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        let (asked, more) = &*self.ask;
        asked.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        more.notify_all();
    }
}

impl Pieces {
    fn new(
        project: &Path,
        entity: Entity,
        of: &Landscape,
        land: Arc<Land>,
        standing: bool,
    ) -> Self {
        let mut s = Self {
            key: (of.file.clone(), of.pieces.clone()),
            land: land.clone(),
            turn: 0,
            entity,
            ground: None,
            kinds: Vec::new(),
            seats: Vec::new(),
            still: Vec::new(),
            sent: 0,
            lit: Vec::new(),
            close: HashSet::new(),
            night: [0.0; 2],
            standing,
        };
        // Each kind once, with all its places.
        let mut all: Vec<(&str, Vec<SeatOf>)> = Vec::new();
        let mut known: HashMap<&str, usize> = HashMap::new();
        let mut put = |id, seat| {
            let k = *known.entry(id).or_insert_with(|| {
                all.push((id, Vec::new()));
                all.len() - 1
            });
            all[k].1.push(seat);
        };
        for (s, set) in land.sets.iter().enumerate() {
            for (i, seat) in set.at.iter().enumerate() {
                let (m, scale, paint) = (seat.matrix(), seat.scale, seat.paint);
                put(&set.id, SeatOf { of: (s, i), m, scale, paint });
            }
        }
        for way in land.moving.iter().filter(|_| standing) {
            let m = way.matrix(way.start);
            put(&way.id, SeatOf { of: NOWHERE, m, scale: 1.0, paint: way.paint });
        }
        for (id, seats) in all {
            let first = s.seats.len();
            s.seats.extend(seats);
            s.kinds.push(KindOf {
                id: id.to_string(),
                awaited: true,
                files: files(project, &format!("{}/{id}.glb", of.pieces)),
                ready: Default::default(),
                failed: true,
                round: None,
                seats: first..s.seats.len(),
                light: None,
            });
        }
        s
    }
}

impl GameRenderer {
    /// Puts what other threads have read into the models, a few at a time.
    fn take_loaded(&mut self) {
        let Some(loader) = &mut self.loader else { return };
        while let Ok((file, model)) = loader.got.try_recv() {
            loader.waiting.remove(&file);
            let model = match model {
                Ok(model) => Some(model),
                Err(e) => {
                    let line = format!("model {file}: {e}");
                    if !self.errors.contains(&line) {
                        self.errors.push(line);
                    }
                    None
                }
            };
            self.models.insert(file, model);
        }
    }

    /// Whether a model is there. One that is not is read now, or, in a
    /// running game, on another thread.
    pub(super) fn have(&mut self, file: &str, first: bool) -> bool {
        match self.needed.get_mut(file) {
            Some(last) => *last = self.looks,
            None => _ = self.needed.insert(file.to_string(), self.looks),
        }
        if self.models.contains_key(file) {
            return true;
        }
        if self.patient {
            self.load_model(file);
            return true;
        }
        if self.loader.is_none() {
            self.loader = Some(Loader::new(self));
        }
        if let Some(loader) = &mut self.loader {
            loader.ask(file, first);
        }
        false
    }

    /// Whether files are still being read for the picture.
    pub fn loading(&self) -> bool {
        self.loader.as_ref().is_some_and(|l| !l.waiting.is_empty())
    }

    /// Whether a still picture would look different after a while: files are
    /// being read, or pieces of the world are still to be made.
    pub fn awaits(&self) -> bool {
        let missing = |p: &Pieces| p.kinds.iter().any(|k| k.awaited);
        self.loading()
            || self.pieces.as_ref().is_some_and(missing)
            || self.layers.as_ref().is_some_and(|l| l.grows)
    }

    /// Looks which world there is, and which versions of its pieces this eye
    /// needs, and gets them. True when what the GPU has of them has changed.
    pub(super) fn ready_pieces(
        &mut self,
        world: &World,
        eye: &Eye,
        height: u32,
        hour: Option<&Hour>,
        rain: f32,
    ) -> bool {
        self.looks += 1;
        self.take_loaded();
        let found = world.query::<Landscape>().next().map(|(e, l)| (e, l.clone()));
        let Some((entity, of)) = found else {
            return self.pieces.take().is_some();
        };
        let standing = world.query::<crate::land::Rides>().next().is_none();
        let land = match Land::load(&self.project, &of.file) {
            Ok(land) => land,
            Err(e) => {
                if !self.errors.contains(&e) {
                    self.errors.push(e);
                }
                return self.pieces.take().is_some();
            }
        };
        let mut pieces = match self.pieces.take() {
            Some(p)
                if Arc::ptr_eq(&p.land, &land)
                    && p.key.1 == of.pieces
                    && p.standing == standing =>
            {
                p
            }
            old => {
                let mut p = Pieces::new(&self.project, entity, &of, land.clone(), standing);
                p.ground = match old {
                    Some(old) if Arc::ptr_eq(&old.land, &land) => old.ground,
                    _ => Some(self.new_ground(&land)),
                };
                p
            }
        };
        pieces.entity = entity;
        let made = land.made(&self.project, &of);
        // Whoever makes them begins with what one would see from here.
        if !self.patient && !made.missing.is_empty() {
            land.want(&self.project, &of, eye.pos);
        }
        if pieces.turn != made.turn {
            pieces.turn = made.turn;
            self.versions.clear();
            for kind in pieces.kinds.iter_mut().filter(|k| k.awaited && made.has(&k.id)) {
                (kind.awaited, kind.failed) = (false, false);
                kind.files = files(&self.project, &format!("{}/{}.glb", of.pieces, kind.id));
            }
        }
        let before = pieces.still.len();
        // Those near by are drawn as entities as soon as their models are there.
        let near: Vec<_> = world
            .query::<Stands>()
            .filter_map(|(e, s)| {
                let file = world.get::<MeshRenderer>(e)?.model.clone()?;
                Some(((s.set, s.seat), file))
            })
            .collect();
        let close = near.into_iter().filter(|(_, f)| self.have(f, true)).map(|n| n.0).collect();
        let mut changed = before == 0 || close != pieces.close;
        pieces.close = close;
        for k in 0..pieces.kinds.len() {
            changed |= self.ready_kind(&mut pieces, k, eye, height);
        }
        if self.looks.is_multiple_of(64) {
            changed |= self.let_go(&mut pieces);
        }
        let steps = |v: f32, n: f32| (v * n).round() / n;
        let night = hour.map_or([0.0; 2], |h| [steps(h.night, 24.0), steps(h.awake, 200.0)]);
        if pieces.night != night || pieces.still.len() != before {
            pieces.night = night;
            let Pieces { still, lit, .. } = &mut pieces;
            for of in lit.iter() {
                // One light goes out after the other.
                let on = of.chance.map_or(1.0, |c| ((night[1] - c) * 50.0).clamp(0.0, 1.0));
                let glow = of.light.map(|v| v * night[0] * on);
                still[of.object as usize].emissive[..3].copy_from_slice(&glow);
            }
            pieces.sent = 0;
        }
        if let Some(ground) = &mut pieces.ground {
            self.ground_time(ground, of.time, rain);
        }
        let size = std::mem::size_of::<ObjectU>() as u64;
        let need = pieces.still.len() as u64 * size;
        if need > self.objects.size() / 2 {
            let room = (pieces.still.len() * 2).next_power_of_two().max(4096);
            self.objects = objects_buffer(&self.device, room);
            self.bind_objects();
            pieces.sent = 0;
        }
        changed |= pieces.still.len() != before;
        self.pieces = Some(pieces);
        self.send_pieces();
        changed
    }

    /// Hands what the GPU has not got yet of the pieces to it.
    pub(super) fn send_pieces(&mut self) {
        let Some(pieces) = &mut self.pieces else { return };
        // They belong to one buffer; another one gets them all.
        if self.still_in.as_ref() != Some(&self.objects) {
            pieces.sent = 0;
            self.still_in = Some(self.objects.clone());
        }
        if pieces.sent < pieces.still.len() {
            let rest = &pieces.still[pieces.sent..];
            let from = pieces.sent * std::mem::size_of::<ObjectU>();
            self.queue.write_buffer(&self.objects, from as u64, bytemuck::cast_slice(rest));
            pieces.sent = pieces.still.len();
        }
    }

    /// The versions of a model for farther off; most have none.
    fn versions_of(&mut self, file: &str) -> Option<[Arc<str>; VERSIONS]> {
        if let Some(known) = self.versions.get(file) {
            return known.clone();
        }
        let all = files(&self.project, file);
        let more = all.iter().any(|f| **f != *file).then_some(all);
        self.versions.insert(file.to_string(), more.clone());
        more
    }

    /// Whether a model is all there is of it: it is drawn as it is from
    /// everywhere, so it is needed whole and at once.
    pub(super) fn single(&mut self, file: &str) -> bool {
        self.versions_of(file).is_none()
    }

    /// The file of a model that goes with how large it is on the picture, and
    /// whether that is the model itself: most have no other versions.
    pub(super) fn for_distance(
        &mut self,
        file: &str,
        m: &M4,
        (eye, height): (&Eye, u32),
        marked: bool,
    ) -> (Arc<str>, bool) {
        let Some(files) = self.versions_of(file) else { return (file.into(), true) };
        // The smallest one says how large it is.
        let last = files[VERSIONS - 1].clone();
        self.have(&last, true);
        let Some(Some(small)) = self.models.get(&*last) else {
            return (last, false);
        };
        let (at, radius) = round(small.bounds, m);
        let want = version(radius / eye.pixel_at(at, height));
        let want = if marked { want.min(1) } else { want };
        if self.have(&files[want], false) {
            return (files[want].clone(), want == 0);
        }
        let there = |v: &usize| self.models.contains_key(&*files[*v]);
        let v = (want..VERSIONS).find(there).unwrap_or(VERSIONS - 1);
        (files[v].clone(), false)
    }

    /// The file that says where a model's lamps are and throw their light
    /// from: the first version for farther off, when there is one. None while
    /// it is still being read.
    pub(super) fn lamps_of(&mut self, file: &str) -> Option<Arc<str>> {
        let with: Arc<str> = match self.versions_of(file) {
            Some(files) => files[1].clone(),
            None => file.into(),
        };
        self.have(&with, false).then_some(with)
    }

    /// The versions of one kind that this eye needs. True when one is new.
    fn ready_kind(&mut self, pieces: &mut Pieces, k: usize, eye: &Eye, height: u32) -> bool {
        if pieces.kinds[k].failed {
            return false;
        }
        let mut changed = false;
        if pieces.kinds[k].round.is_none() {
            // The smallest one first: it says how large it is.
            let file = pieces.kinds[k].files[VERSIONS - 1].clone();
            if !self.have(&file, true) {
                return false;
            }
            changed |= self.take_version(pieces, k, VERSIONS - 1);
            if pieces.kinds[k].failed {
                return changed;
            }
        }
        let kind = &pieces.kinds[k];
        let Some((middle, radius)) = kind.round else { return changed };
        // What the nearest of them needs, and with that all in between.
        let mut nearest = VERSIONS;
        for seat in &pieces.seats[kind.seats.clone()] {
            let at = math::point(&seat.m, middle);
            let pixels = radius * seat.scale / eye.pixel_at(at, height);
            if pixels > LEAST {
                nearest = nearest.min(version(pixels).max(1));
            }
        }
        for v in (nearest..VERSIONS).rev() {
            // The model itself is not drawn from here: the first version has
            // all that shows of it.
            let file = pieces.kinds[k].files[v].clone();
            if let Some(ready) = &mut pieces.kinds[k].ready[v] {
                ready.seen = self.looks;
                // It had gone, and somebody has come back.
                if !ready.here && self.have(&file, false) {
                    ready.here = self.models.get(&*file).is_some_and(Option::is_some);
                    changed |= ready.here;
                }
                continue;
            }
            if self.have(&file, false) {
                changed |= self.take_version(pieces, k, v);
            }
        }
        changed
    }

    /// Lets models go that no picture has needed for a while, when there are
    /// more than there is room for. Who comes back gets them again.
    fn let_go(&mut self, pieces: &mut Pieces) -> bool {
        let bytes = |m: &Option<GpuModel>| m.as_ref().map_or(0, GpuModel::bytes);
        let mut all: u64 = self.models.values().map(bytes).sum();
        let (room, unseen) = self.room;
        if all <= room {
            return false;
        }
        // When each file was last needed. The smallest version stays: it says
        // how large a piece is, and stands in for the others.
        let mut last: HashMap<&Arc<str>, u64> = HashMap::new();
        for kind in &pieces.kinds {
            for (v, file) in kind.files[..VERSIONS - 1].iter().enumerate() {
                if *file != kind.files[VERSIONS - 1] && self.models.contains_key(&**file) {
                    let own = self.needed.get(&**file).copied().unwrap_or(0);
                    let seen = kind.ready[v].as_ref().map_or(0, |r| r.seen).max(own);
                    let known = last.entry(file).or_insert(0);
                    *known = seen.max(*known);
                }
            }
        }
        let mut old: Vec<(u64, Arc<str>)> = last
            .into_iter()
            .filter(|(_, seen)| seen + unseen < self.looks)
            .map(|(file, seen)| (seen, file.clone()))
            .collect();
        old.sort();
        let mut gone: HashSet<Arc<str>> = HashSet::new();
        for (_, file) in old {
            // Some more than it must be, so that it is not done all the time.
            if all <= room / 5 * 4 {
                break;
            }
            if let Some(model) = self.models.remove(&*file) {
                all = all.saturating_sub(bytes(&model));
                gone.insert(file);
            }
        }
        for ready in pieces.kinds.iter_mut().flat_map(|k| k.ready.iter_mut().flatten()) {
            ready.here &= !gone.contains(&ready.file);
        }
        !gone.is_empty()
    }

    /// Makes the objects of all places for a version that has been read.
    fn take_version(&mut self, pieces: &mut Pieces, k: usize, v: usize) -> bool {
        let file = pieces.kinds[k].files[v].clone();
        let Some(Some(model)) = self.models.get(&*file) else {
            pieces.kinds[k].failed = true;
            return false;
        };
        let kind = &mut pieces.kinds[k];
        if kind.round.is_none() {
            kind.round = Some(round(model.bounds, &math::IDENTITY));
            kind.light = street_light(model);
        }
        let first = pieces.still.len() as u32;
        let limit = screen::shine_limit(true);
        let gives =
            |f| model.materials.iter().any(|m| m.lamp.is_some_and(|l| l.gives(f).is_some()));
        let drives = gives(LampFunction::Beam) || gives(LampFunction::Tail);
        let parts: Vec<PartOf> = model
            .parts
            .iter()
            .map(|p| {
                let m = p.material.and_then(|i| model.materials.get(i));
                let finish = m.and_then(|m| m.finish);
                // What stands about has its lamps off; there may be somebody in it.
                let day = m
                    .filter(|m| !drives || m.window.is_some())
                    .and_then(|m| Some((m.lamp?.gives(LampFunction::Day)?, m.window)));
                let glass = m.is_some_and(|m| m.transmission > 0.0 && m.metallic < 1.0);
                PartOf {
                    material: p.material,
                    kind: Kind { skinned: false, tiled: p.tiles.is_some() },
                    blend: m.is_some_and(|m| m.color[3] < 0.999),
                    cut: m.is_some_and(|m| m.cutoff > 0.0),
                    painted: finish.is_some(),
                    glass,
                    // Only near by one sees what is mirrored in it.
                    shiny: v <= 1
                        && !glass
                        && m.is_some_and(|m| {
                            m.gloss < limit || finish.is_some_and(|f| f.mirrors_below(limit))
                        }),
                    lamp: day,
                }
            })
            .collect();
        let core = paint::core(model.bounds, [0.0; 4]);
        for s in kind.seats.clone() {
            let seat = &pieces.seats[s];
            let turned = |m: &M4| math::transpose(&math::invert(m));
            let whole = turned(&seat.m);
            for (part, of) in model.parts.iter().zip(&parts) {
                // One that is like an earlier part has that one's vertices.
                let (stands, normal) = match &part.copy {
                    Some((_, place)) => {
                        let stands = math::mul(&seat.m, place);
                        (stands, turned(&stands))
                    }
                    None => (seat.m, whole),
                };
                let m = part.material.and_then(|i| model.materials.get(i));
                let finish = m.and_then(|m| m.finish);
                let mut color = m.map_or([0.8, 0.8, 0.8, 1.0], |m| m.color);
                let mut clean = [0.0; 4];
                if let Some(anew) =
                    seat.paint.zip(finish).and_then(|(to, f)| f.repainted(to.map(math::linear)))
                {
                    let [r, g, b] = anew.0;
                    (color, clean) = ([r, g, b, color[3]], anew.1);
                }
                let [clear, thick] = m
                    .map_or([0; 2], |m| screen::glass(m.transmission, m.ior, part.bounds, &seat.m));
                let object = pieces.still.len() as u32;
                let glow = match of.lamp {
                    // Lamps are off by day.
                    Some((light, window)) => {
                        // The same windows are dark each time.
                        let chance = window.filter(|_| kind.light.is_none()).map(|w| {
                            let n = (s as u32 * 8 + w as u32 + 7).wrapping_mul(0x85eb_ca6b);
                            ((n ^ (n >> 15)).wrapping_mul(0xc2b2_ae35) >> 16) as f32 / 65536.0
                        });
                        let much = if kind.light.is_some() { 7.0 } else { 1.0 };
                        let light = light.map(|v| v * much);
                        pieces.lit.push(Shines { object, light, chance });
                        [0.0; 3]
                    }
                    None if m.is_some_and(|m| m.lamp.is_some()) => [0.0; 3],
                    None => m.map_or([0.0; 3], |m| m.emissive),
                };
                let none = if of.lamp.is_some() { paint::NO_SIGNAL } else { paint::NO_LAMP };
                pieces.still.push(ObjectU {
                    lamp: [0.0, 0.0, 0.0, none],
                    maps: m.map_or([1.0, 0.0, 0.0, 0.0], |m| m.rough),
                    clean,
                    coat: finish.map_or([0.0; 4], |f| f.coat),
                    worn: finish.map_or([0.0; 4], |f| f.worn(0)),
                    core: if finish.is_some() { core } else { [0; 4] },
                    model: stands,
                    normal,
                    color,
                    material: [
                        m.map_or(0.0, |m| m.metallic),
                        m.map_or(0.6, |m| m.roughness),
                        m.map_or(0.0, |m| m.tiles),
                        m.map_or(0.0, |m| m.bump),
                    ],
                    emissive: [glow[0], glow[1], glow[2], m.map_or(0.0, |m| -m.strands)],
                    // All of them are the world's own number in the IDs.
                    skin: [0, 1, clear, thick],
                    soft: m.map_or([0.0; 4], |m| [m.soft[0], m.soft[1], m.soft[2], m.cutoff]),
                });
            }
        }
        for of in parts.iter().filter(|p| p.painted) {
            self.painted.ready(&self.device, &self.layouts, of.kind);
        }
        let seen = self.looks;
        pieces.kinds[k].ready[v] = Some(Ready { file, first, parts, here: true, seen });
        true
    }

    /// Adds what of the world's pieces this eye may see, or whose shadow it
    /// may see, to a scene.
    pub(super) fn draw_pieces(
        &self,
        scene: &mut Scene,
        eye: &Eye,
        height: u32,
        sides: &[[f32; 4]],
    ) {
        scene.draws.truncate(scene.own.0);
        scene.groups.truncate(scene.own.1);
        let Some(pieces) = &self.pieces else { return };
        for kind in &pieces.kinds {
            let Some((middle, radius)) = kind.round else { continue };
            let mut groups = [usize::MAX; VERSIONS];
            for s in kind.seats.clone() {
                let seat = &pieces.seats[s];
                if pieces.close.contains(&seat.of) {
                    continue;
                }
                let at = math::point(&seat.m, middle);
                let radius = radius * seat.scale;
                let seen = sides.iter().all(|s| math::dot([s[0], s[1], s[2]], at) + s[3] > -radius);
                let off = math::sub(at, eye.pos);
                let far = math::dot(off, off).sqrt() - radius;
                let shadow = far < SHADOWS;
                if !seen && !shadow {
                    continue;
                }
                let pixels = radius / eye.pixel_at(at, height);
                if pixels < LEAST {
                    continue;
                }
                let want = version(pixels).max(1);
                // While it is being read the next one stands in.
                let there = |v: &usize| kind.ready[*v].as_ref().is_some_and(|r| r.here);
                let v = (want..VERSIONS).find(there).or_else(|| (0..want).rev().find(there));
                let Some((v, ready)) = v.and_then(|v| Some((v, kind.ready[v].as_ref()?))) else {
                    continue;
                };
                if groups[v] == usize::MAX {
                    groups[v] = scene.groups.len();
                    scene.groups.extend(ready.parts.iter().enumerate().map(|(part, p)| Group {
                        model: Some(ready.file.clone()),
                        primitive: None,
                        part,
                        material: p.material,
                    }));
                }
                let n = ready.parts.len();
                let first = ready.first + ((s - kind.seats.start) * n) as u32;
                for (i, part) in ready.parts.iter().enumerate() {
                    if !seen && part.blend {
                        continue;
                    }
                    scene.draws.push(Draw {
                        entity: pieces.entity,
                        group: groups[v] + i,
                        object: first + i as u32,
                        id: 0,
                        blend: part.blend,
                        cut: part.cut,
                        shadow: shadow && !part.glass,
                        at,
                        depth: 0.0,
                        skinned: false,
                        tiled: part.kind.tiled,
                        morphed: None,
                        round: Some((at, radius)),
                        seen,
                        painted: part.painted,
                        marked: false,
                        dented: false,
                        glass: part.glass,
                        shiny: part.shiny,
                        look: None,
                    });
                }
            }
        }
    }

    /// The lamps of a world that light what is around the eye at night: those
    /// in the rooms of the houses near by, and those of the street.
    pub(super) fn night_lamps(&self, world: &World, eye: &Eye) -> Vec<Source> {
        let Some(pieces) = self.pieces.as_ref().filter(|p| p.night[0] > 0.02) else {
            return Vec::new();
        };
        let mut out = self.room_lamps(world, eye, pieces.night[0]);
        let most = LAMPS - out.len().min(LAMPS / 2);
        out.extend(self.street_lamps(pieces, eye, most));
        out
    }

    /// The lamps in the rooms nearest to the eye.
    fn room_lamps(&self, world: &World, eye: &Eye, night: f32) -> Vec<Source> {
        let mut found: Vec<(f32, V3, f32, V3)> = Vec::new();
        for (e, _) in world.query::<Stands>() {
            let file = world.get::<MeshRenderer>(e).and_then(|m| m.model.as_deref());
            let Some(Some(model)) = file.and_then(|f| self.models.get(f)) else { continue };
            let m = world.world_matrix(e);
            for room in &model.rooms {
                let [lo, hi] = room.at;
                let middle = math::scale(math::add(lo, hi), 0.5);
                let at = math::point(&m, middle);
                let off = math::sub(at, eye.pos);
                // Another floor is as good as farther off.
                let far = math::dot(off, off).sqrt() + (off[1].abs() - 1.6).max(0.0) * 3.0;
                let below = middle[1] - lo[1] + 0.05;
                found.push((far, at, below, room.hue));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let end = found.get(ROOMS).map_or(f32::MAX, |f| f.0);
        found.truncate(ROOMS);
        let lights = found.into_iter().enumerate().flat_map(|(i, (far, at, below, color))| {
            let there = ((end - far) / (end * 0.2)).clamp(0.0, 1.0) * night;
            let round = Source {
                light: Light {
                    kind: LightKind::Point,
                    color,
                    intensity: 2.4 * there,
                    range: 4.6,
                    shadows: false,
                    ..Light::default()
                },
                at,
                ahead: [0.0, -1.0, 0.0],
                kind: lamps::POINT,
                baked: false,
            };
            // What it throws down casts shadows and stays in its room.
            let down = (i < ROOMS_CAST).then(|| Source {
                light: Light {
                    kind: LightKind::Spot,
                    color,
                    intensity: 5.0 * there,
                    range: 8.0,
                    inner_angle: 55.0,
                    outer_angle: 78.0,
                    shadows: true,
                    size: Some(0.1),
                    ..Light::default()
                },
                at: [at[0], at[1] - below, at[2]],
                kind: lamps::SPOT,
                ..round.clone()
            });
            let less = if down.is_some() { 0.35 } else { 1.0 };
            let mut round = round;
            round.light.intensity *= less;
            [Some(round), down].into_iter().flatten()
        });
        lights.collect()
    }

    /// The street lamps near the eye.
    fn street_lamps(&self, pieces: &Pieces, eye: &Eye, most: usize) -> Vec<Source> {
        let mut found: Vec<(f32, V3, [f32; 3])> = Vec::new();
        for kind in &pieces.kinds {
            let Some((from, light)) = kind.light else { continue };
            for seat in &pieces.seats[kind.seats.clone()] {
                let at = math::point(&seat.m, from);
                // Those ahead count more than those behind.
                let off = math::sub(at, eye.pos);
                let ahead = math::dot(off, eye.forward);
                let far = math::dot(off, off).sqrt() - ahead.clamp(-14.0, 14.0);
                if far < 90.0 {
                    found.push((far, at, light));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The last ones fade, so that none comes or goes at once.
        let end = found.get(most).map_or(90.0, |f| f.0).max(1.0);
        found.truncate(most);
        found
            .into_iter()
            .map(|(far, at, color)| {
                let there = ((end - far) / (end * 0.25)).clamp(0.0, 1.0);
                Source {
                    // Its hood keeps the light on the street.
                    light: Light {
                        kind: LightKind::Spot,
                        color,
                        intensity: 85.0 * pieces.night[0] * there,
                        range: LAMP_REACH,
                        inner_angle: 38.0,
                        outer_angle: 74.0,
                        shadows: false,
                        ..Light::default()
                    },
                    at,
                    ahead: [0.0, -1.0, 0.0],
                    kind: lamps::SPOT,
                    baked: false,
                }
            })
            .collect()
    }
}

/// Where a street lamp throws its light from: something slim that has a lamp
/// high up, and nothing that moves.
fn street_light(model: &GpuModel) -> Option<(V3, [f32; 3])> {
    let [lo, hi] = model.bounds;
    let slim = (hi[0] - lo[0]).min(hi[2] - lo[2]) < 1.4;
    if !slim || hi[1] - lo[1] < 2.4 {
        return None;
    }
    let mut found: Option<(V3, V3, [f32; 3])> = None;
    for part in &model.parts {
        let lamp = part.material.and_then(|i| model.materials.get(i)?.lamp);
        let Some(day) = lamp.and_then(|l| l.gives(LampFunction::Day)) else {
            continue;
        };
        let [a, b] = part.bounds;
        found = Some(match found {
            Some((c, d, light)) => {
                let least = [0, 1, 2].map(|k| a[k].min(c[k]));
                (least, [0, 1, 2].map(|k| b[k].max(d[k])), light)
            }
            None => (a, b, day),
        });
    }
    let (a, b, day) = found?;
    let most = day.into_iter().fold(1e-3, f32::max);
    let middle = math::scale(math::add(a, b), 0.5);
    (middle[1] - lo[1] > 2.0).then(|| ([middle[0], a[1] - 0.05, middle[2]], day.map(|v| v / most)))
}

/// The id every place of the world has in the IDs.
pub(super) fn id_of(world: &World, pieces: Option<&Pieces>) -> Option<Option<StableId>> {
    pieces.map(|p| world.stable_id(p.entity))
}
