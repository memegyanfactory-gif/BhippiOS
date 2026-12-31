//! Makes the models a world from a file stands on (engine plan G3.54, G3.56).
//! A project holds the world's file only; the program carries what its pieces
//! are made from. What shows from where somebody is gets its model while the
//! game already runs, the nearest first, each with its versions for farther
//! off, and comes in by itself. What was made once is kept on this PC for the
//! next project.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use bhippi_engine::land::{Land, Landscape, MAKING, WANTED};
use bhippi_engine::world::SceneComponent as _;
use bhippi_formats::far;

use crate::library::Library;
use crate::library_vehicles;
use crate::packed::{BUILDINGS, PLANTS, VEHICLES};

pub mod online;

/// Sides of their largest pictures in pixels: a world has a hundred of them.
const PICTURES: u32 = 1024;
/// Changes with the makers and their settings.
const KEY: &str = env!("BHIPPI_PIECES_KEY");

/// Makes a piece of the library: a vehicle, a building, a street, a plant.
pub fn make(id: &str, pictures: u32) -> Result<Vec<u8>, String> {
    let vehicle = format!("{id}{}", library_vehicles::FILE);
    if let Ok(settings) = VEHICLES.text(&vehicle) {
        let spec = bhippi_vehicle::read_with(&settings, &|name: &str| VEHICLES.text(name))?;
        return bhippi_vehicle::make_at(&spec, pictures)?.glb();
    }
    if let Ok(settings) = BUILDINGS.text(&format!("{id}{}", bhippi_building::FILE)) {
        // Buildings use some kits of the vehicles.
        let fetch = |name: &str| BUILDINGS.text(name).or_else(|e| VEHICLES.text(name).or(Err(e)));
        let (_, spec) = bhippi_building::spec(&settings, &fetch)?;
        return bhippi_vehicle::make_at(&spec, pictures)?.glb();
    }
    let fetch = |name: &str| PLANTS.text(name);
    let settings = fetch(&format!("plants/{id}{}", bhippi_plant::FILE))
        .map_err(|_| format!("the library has no piece `{id}`"))?;
    let spec = bhippi_plant::read_with(&settings, &fetch)?;
    bhippi_plant::make(&spec, false, &fetch)?.glb()
}

/// A world of a project: its file, and the folder with its pieces.
fn worlds(root: &Path) -> Vec<Landscape> {
    fn look(v: &serde_json::Value, out: &mut Vec<Landscape>) {
        // One that names a folder outside the project is none.
        if let Some(found) = v.get("landscape")
            && let Ok(found) = serde_json::from_value::<Landscape>(found.clone())
            && found.check().is_ok()
            && !out.contains(&found)
        {
            out.push(found);
        }
        match v {
            serde_json::Value::Array(all) => all.iter().for_each(|v| look(v, out)),
            serde_json::Value::Object(all) => all.values().for_each(|v| look(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for file in std::fs::read_dir(root.join("scenes")).into_iter().flatten().flatten() {
        let text = std::fs::read_to_string(file.path()).unwrap_or_default();
        // Most scenes have none: they need not be read twice.
        if text.contains("\"landscape\"")
            && let Ok(scene) = serde_json::from_str(&text)
        {
            look(&scene, &mut out);
        }
    }
    out
}

/// A piece to be made: its name and where its model goes.
#[derive(Debug, PartialEq)]
struct Wanted {
    id: String,
    to: PathBuf,
}

/// Whether a piece shows from so many metres off: it is worth its model when
/// it is nearer than a dozen times its size.
fn shows(id: &str, metres: f32) -> bool {
    static SIZES: LazyLock<HashMap<String, f32>> = LazyLock::new(|| {
        let largest = |size: [f32; 3]| size.into_iter().fold(0.0, f32::max);
        let all = Library::open(None, None);
        all.items().filter_map(|(_, i)| Some((i.id.clone(), largest(i.size_m?)))).collect()
    });
    metres < 30.0 + 12.0 * SIZES.get(id).copied().unwrap_or(8.0)
}

/// What the worlds of a project lack around somebody, the ones first that show
/// the most. Where that is the running game notes (`WANTED`); before it has,
/// it is where a person begins. `whole`: all they lack, wherever it stands.
fn wanted(root: &Path, worlds: &[Landscape], whole: bool) -> Vec<Wanted> {
    let mut out: Vec<Wanted> = Vec::new();
    for of in worlds {
        let folder = root.join(&of.pieces);
        let noted = std::fs::read_to_string(folder.join(WANTED)).ok().filter(|_| !whole);
        let near: Vec<(String, f32)> = if let Some(noted) = noted {
            let line = |l: &str| l.rsplit_once(' ').map(|(id, m)| (id.into(), m.parse().ok()));
            noted.lines().filter_map(line).filter_map(|(id, m)| Some((id, m?))).collect()
        } else {
            let Ok(land) = Land::load(root, &of.file) else { continue };
            let from = land.views.first().map_or([0.0; 3], |v| v.at);
            let all: Vec<String> = land.pieces().into_iter().map(String::from).collect();
            land.nearest(from, &all).into_iter().map(|(id, m)| (id.to_string(), m)).collect()
        };
        for (id, metres) in near {
            let to = folder.join(format!("{id}.glb"));
            let new = !id.contains(['/', '\\', ':']) && !out.iter().any(|w| w.to == to);
            if new && (whole || shows(&id, metres)) && !to.is_file() {
                out.push(Wanted { id, to });
            }
        }
    }
    out
}

/// The files of a piece: its versions for farther off, then the model itself.
/// Who finds the model finds them all.
fn files(id: &str) -> Vec<String> {
    let model = format!("{id}.glb");
    (1..=far::STEPS).map(|step| far::beside(&model, step)).chain([model.clone()]).collect()
}

/// Where made pieces are kept on this PC.
fn kept() -> Option<PathBuf> {
    let base = if cfg!(test) {
        std::env::temp_dir().join(format!("bhippi-pieces-{}", std::process::id()))
    } else {
        crate::tools::tools_dir()?.parent()?.join("pieces")
    };
    Some(base.join(KEY))
}

/// Removes what earlier versions of the program have kept.
fn tidy(kept: &Path) {
    let Some(all) = kept.parent() else { return };
    for old in std::fs::read_dir(all).into_iter().flatten().flatten().map(|e| e.path()) {
        if old.is_dir() && old != kept {
            let _ = std::fs::remove_dir_all(old);
        }
    }
}

/// Copies through a file of another name: nobody finds half a file.
fn put(bytes: &[u8], to: &Path) -> std::io::Result<()> {
    let part = to.with_extension("glb.part");
    let mut file = std::fs::File::create(&part)?;
    file.write_all(bytes)?;
    // On the disk before it gets its name: the PC may lose its power.
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, to)
}

/// A piece from the website with its versions for farther off (`files`): the
/// finished one when it is on this PC already, else the one for a world.
fn finished(id: &str) -> Option<Vec<(String, Vec<u8>)>> {
    let from = online::here(id).or_else(|| online::light(id))?;
    let mut made = far::versions(&mut bhippi_formats::read(&from).ok()?).ok()?;
    made.push(std::fs::read(from).ok()?);
    Some(files(id).into_iter().zip(made).collect())
}

/// Makes a piece with its versions for farther off (`files`).
fn whole_piece(id: &str, pictures: u32) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bytes = make(id, pictures)?;
    // The reader goes by a file's ending.
    let name = format!("bhippi-piece-{}-{id}.glb", std::process::id());
    let whole = std::env::temp_dir().join(name);
    let read = std::fs::write(&whole, &bytes)
        .map_err(|e| e.to_string())
        .and_then(|()| bhippi_formats::read(&whole).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&whole);
    let mut made = far::versions(&mut read?)?;
    made.push(bytes);
    Ok(files(id).into_iter().zip(made).collect())
}

/// Makes one piece, or gets it from what is kept or from the website.
fn one(wanted: &Wanted, kept: Option<&Path>) -> Result<(), String> {
    let into = wanted.to.parent().ok_or("a piece lies in a folder")?;
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let names = files(&wanted.id);
    let model = names.last().cloned().unwrap_or_default();
    if let Some(kept) = kept.filter(|k| k.join(&model).is_file()) {
        let copy = |name: &String| put(&std::fs::read(kept.join(name))?, &into.join(name));
        let copied = names.iter().try_for_each(copy);
        if copied.is_ok() {
            return Ok(());
        }
    }
    let made = match finished(&wanted.id) {
        Some(made) => made,
        None => whole_piece(&wanted.id, PICTURES)?,
    };
    let mut to: Vec<&Path> = vec![into];
    to.extend(kept.filter(|k| std::fs::create_dir_all(k).is_ok()));
    for folder in to {
        for (name, bytes) in &made {
            if let Err(e) = put(bytes, &folder.join(name))
                && folder == into
            {
                return Err(e.to_string());
            }
        }
    }
    Ok(())
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

/// The models being made at this moment, for whichever game.
static AT_IT: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Making what the worlds of a project lack.
struct Job<'a> {
    root: &'a Path,
    worlds: &'a [Landscape],
    whole: bool,
    /// What could not be made: it is not tried again.
    failed: &'a Mutex<HashSet<PathBuf>>,
    /// Nobody waits for it any longer.
    over: &'a AtomicBool,
}

impl Job<'_> {
    /// Tells the running game how many are still to come (`MAKING`).
    fn tell(&self, left: usize) {
        for of in self.worlds {
            let folder = self.root.join(&of.pieces);
            let _ = std::fs::create_dir_all(&folder);
            let _ = std::fs::write(folder.join(MAKING), left.to_string());
        }
    }

    fn left(&self) -> Vec<Wanted> {
        let mut left = wanted(self.root, self.worlds, self.whole);
        let failed = lock(self.failed);
        left.retain(|w| !failed.contains(&w.to));
        left
    }

    /// The one to be made next, and how many are left with it. Somebody may
    /// have gone somewhere else since the last one.
    fn next(&self) -> Option<(Wanted, usize)> {
        let mut at_it = lock(&AT_IT);
        let left = self.left();
        let many = left.len();
        self.tell(many);
        let next = left.into_iter().find(|w| !at_it.contains(&w.to))?;
        at_it.insert(next.to.clone());
        Some((next, many))
    }

    /// Makes them, a few at a time, until nothing is left; tells what went
    /// wrong. `None`: the user has stopped it.
    fn run(&self) -> Option<Vec<(String, String)>> {
        let work = bhippi_governor::begin(if self.whole {
            "Make all models of the world"
        } else {
            "Make the models around you"
        });
        let _in = work.enter();
        let kept = kept();
        if let Some(kept) = &kept {
            tidy(kept);
        }
        let (done, stopped) = (AtomicUsize::new(0), AtomicBool::new(false));
        let wrong = Mutex::new(Vec::new());
        let handle = bhippi_governor::current();
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let workers = bhippi_governor::threads((cores / 3).clamp(1, 3)).clamp(1, 3);
        let worker = || {
            let _in = handle.as_ref().map(|h| h.enter());
            while !self.over.load(Ordering::Relaxed) {
                if bhippi_governor::breathe().is_err() {
                    return stopped.store(true, Ordering::Relaxed);
                }
                let Some((of, left)) = self.next() else { return };
                // A maker that stops must not take the others with it.
                let made = std::panic::AssertUnwindSafe(|| one(&of, kept.as_deref()));
                let made = std::panic::catch_unwind(made);
                lock(&AT_IT).remove(&of.to);
                let made = made.unwrap_or(Err("its maker stopped".into()));
                if let Err(e) = made
                    && bhippi_governor::breathe().is_ok()
                {
                    lock(self.failed).insert(of.to);
                    lock(&wrong).push((of.id, e));
                }
                let done = done.fetch_add(1, Ordering::Relaxed) + 1;
                bhippi_governor::progress(done, done + left - 1);
            }
        };
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(worker);
            }
        });
        self.tell(0);
        (!stopped.into_inner()).then(|| wrong.into_inner().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Gives the worlds of a project the models they lack around whoever is in
/// them, for as long as it is held: below other work, and where the user sees
/// and can stop it.
pub struct Maker {
    root: PathBuf,
    over: Arc<AtomicBool>,
    /// The project was opened once more: its scenes may have changed.
    again: Arc<AtomicBool>,
}

impl Drop for Maker {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

impl Maker {
    /// A project is opened: goes on with the one that is at it already.
    pub fn open(this: &mut Option<Self>, root: &Path) {
        match this {
            Some(m) if m.root == root => m.again.store(true, Ordering::Relaxed),
            _ => *this = Some(Self::start(root)),
        }
    }

    fn start(root: &Path) -> Self {
        let out = Self { root: root.into(), over: Arc::default(), again: Arc::new(true.into()) };
        let (root, over, again) = (out.root.clone(), out.over.clone(), out.again.clone());
        let work = move || {
            let (mut of, failed) = (Vec::new(), Mutex::default());
            let clean = |of: &[Landscape]| {
                for (w, note) in of.iter().flat_map(|w| [(w, WANTED), (w, MAKING)]) {
                    let _ = std::fs::remove_file(root.join(&w.pieces).join(note));
                }
            };
            while !over.load(Ordering::Relaxed) {
                if again.swap(false, Ordering::Relaxed) {
                    of = worlds(&root);
                    // Where somebody was the last time says nothing now.
                    clean(&of);
                }
                let job =
                    Job { root: &root, worlds: &of, whole: false, failed: &failed, over: &over };
                if job.left().is_empty() {
                    // Tells the game that somebody is here to make them.
                    if of.iter().any(|w| !root.join(&w.pieces).join(MAKING).is_file()) {
                        job.tell(0);
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                let Some(wrong) = job.run() else { break };
                for (id, e) in wrong {
                    let _ = std::fs::write(told(&root, &id), format!("{id}: {e}\n"));
                }
                // What is left now somebody else is making (`finish`).
                std::thread::sleep(Duration::from_millis(200));
            }
            clean(&of);
        };
        let _ = std::thread::Builder::new().name("pieces".into()).spawn(work);
        out
    }
}

/// Who looks for a piece that could not be made finds why.
fn told(root: &Path, id: &str) -> PathBuf {
    root.join("world").join(format!("{id}.missing.txt"))
}

/// Makes every model the worlds of a project lack.
fn whole(root: &Path) {
    let worlds = worlds(root);
    let (failed, over) = (Mutex::default(), AtomicBool::new(false));
    let job = Job { root, worlds: &worlds, whole: true, failed: &failed, over: &over };
    for (id, e) in job.run().into_iter().flatten() {
        let _ = std::fs::write(told(root, &id), format!("{id}: {e}\n"));
    }
    for of in &worlds {
        let _ = std::fs::remove_file(root.join(&of.pieces).join(MAKING));
    }
}

/// How many models the worlds of a project lack, wherever they stand, but for
/// those that cannot be made. A game that goes to others should have them all,
/// or they come only while it is played: if there are any they are made now,
/// beside other work.
pub fn finish(root: &Path) -> usize {
    static AT_IT: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    // What failed a while ago is tried again: this PC may be online by now.
    let failed = |id: &str| {
        let when = std::fs::metadata(told(root, id)).and_then(|m| m.modified());
        when.is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(600))
    };
    let lacks = wanted(root, &worlds(root), true);
    let left = lacks.iter().filter(|w| !failed(&w.id)).count();
    if left > 0 && lock(&AT_IT).insert(root.into()) {
        let root = root.to_path_buf();
        let work = move || {
            whole(&root);
            lock(&AT_IT).remove(&root);
        };
        let _ = std::thread::Builder::new().name("pieces".into()).spawn(work);
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_gets_what_shows_and_the_next_one_gets_it_at_once() {
        let dir = std::env::temp_dir().join(format!("bhippi-world-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = r#"{"size":[2400,80],"views":[{"n":"One","at":[0,2,0],"to":[0,2,9]}],"sets":[
            {"id":"stump","at":[[30,null,0]]},{"id":"nobody-knows-it","at":[[0,null,0]]},
            {"id":"post-box","at":[[2,null,0]]},{"id":"stone-boulder-s","at":[[900,null,0]]}]}"#;
        let scene = r#"{"version":1,"entities":[{"id":1,"name":"World","components":{
            "landscape":{"file":"world/town.json","pieces":"assets/pieces"}}}]}"#;
        let project = |name: &str| {
            let root = dir.join(name);
            for (file, text) in [("scenes/main.scene.json", scene), ("world/town.json", world)] {
                std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
                std::fs::write(root.join(file), text).unwrap();
            }
            root
        };
        let lacks = |root: &Path| -> Vec<String> {
            wanted(root, &worlds(root), false).into_iter().map(|w| w.id).collect()
        };
        let run = |root: &Path| {
            let (failed, over) = (Mutex::default(), AtomicBool::new(false));
            let worlds = worlds(root);
            Job { root, worlds: &worlds, whole: false, failed: &failed, over: &over }.run().unwrap()
        };
        let one = project("one");
        assert_eq!(lacks(&one), ["nobody-knows-it", "post-box", "stump"], "the nearest first");
        let failed = run(&one);
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert!(failed[0].1.contains("no piece `nobody-knows-it`"), "{failed:?}");
        let there = |root: &Path, id: &str| {
            files(id).iter().all(|f| {
                let file = root.join("assets/pieces").join(f);
                bhippi_formats::read(&file).is_ok_and(|m| m.stats.triangles > 0)
            })
        };
        assert!(there(&one, "post-box") && there(&one, "stump"));
        assert_eq!(lacks(&one).len(), 1);
        // Nothing half made lies about.
        let left = std::fs::read_dir(one.join("assets/pieces")).unwrap().flatten();
        let left = left.filter(|e| e.file_name() != MAKING).count();
        assert_eq!(left, 2 * files("x").len());
        // Somebody has gone over there, where one more stands.
        std::fs::write(one.join("assets/pieces").join(WANTED), "stone-boulder-s 4\nstump 870")
            .unwrap();
        assert_eq!(lacks(&one), ["stone-boulder-s"]);
        let two = project("two");
        let started = std::time::Instant::now();
        run(&two);
        assert!(started.elapsed().as_secs_f32() < 2.0, "kept from the first time");
        assert!(there(&two, "post-box") && there(&two, "stump"));
        // A game that goes to others needs every model.
        assert_eq!(finish(&two), 2);
        let long = started + Duration::from_secs(300);
        while finish(&two) > 0 {
            assert!(std::time::Instant::now() < long);
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(there(&two, "stone-boulder-s"));
        assert!(told(&two, "nobody-knows-it").is_file());
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(kept().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn the_program_carries_every_maker_and_what_it_reads() {
        for (packed, end, least) in [
            (&VEHICLES, library_vehicles::FILE, 300),
            (&BUILDINGS, bhippi_building::FILE, 60),
            (&PLANTS, bhippi_plant::FILE, 40),
        ] {
            let names = packed.names(end);
            assert!(names.len() > least, "{end}: {}", names.len());
        }
        for id in BUILDINGS.names(bhippi_building::FILE) {
            let text = BUILDINGS.text(&format!("{id}{}", bhippi_building::FILE)).unwrap();
            let fetch =
                |name: &str| BUILDINGS.text(name).or_else(|e| VEHICLES.text(name).or(Err(e)));
            if let Err(e) = bhippi_building::read_with(&text, &fetch) {
                panic!("{id}: {e}");
            }
        }
        for id in PLANTS.names(bhippi_plant::FILE) {
            let id = id.trim_start_matches("plants/");
            let fetch = |name: &str| PLANTS.text(name);
            let text = fetch(&format!("plants/{id}{}", bhippi_plant::FILE)).unwrap();
            bhippi_plant::read_with(&text, &fetch).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        assert_eq!(KEY.len(), 16);
    }
}
