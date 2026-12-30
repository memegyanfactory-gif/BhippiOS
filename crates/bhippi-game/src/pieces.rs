//! Makes the models a world from a file stands on (engine plan G3.54). A
//! project holds the world's file only; the program carries what its pieces
//! are made from. They are made while the game already runs, each with its
//! versions for farther off, and come in by themselves. What was made once is
//! kept on this PC for the next project.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bhippi_engine::land::{Land, Landscape};
use bhippi_formats::far;

use crate::library_vehicles;
use crate::packed::{BUILDINGS, PLANTS, VEHICLES};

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
        if let Some(found) = v.get("landscape")
            && let Ok(found) = serde_json::from_value(found.clone())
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

/// What the worlds of a project lack, the ones first that show the most where
/// a person begins.
fn wanted(root: &Path) -> Vec<Wanted> {
    let mut out: Vec<Wanted> = Vec::new();
    for of in worlds(root) {
        let Ok(land) = Land::load(root, &of.file) else { continue };
        let from = land.views.first().map_or([0.0; 3], |v| v.at);
        // How near the nearest one is, and how many there are.
        let mut near: HashMap<&str, (f32, usize)> = HashMap::new();
        let mut put = |id, [x, _, z]: [f32; 3]| {
            let n = near.entry(id).or_insert((f32::MAX, 0));
            *n = (n.0.min((x - from[0]).hypot(z - from[2])), n.1 + 1);
        };
        for set in &land.sets {
            set.at.iter().for_each(|seat| put(set.id.as_str(), seat.at));
        }
        land.moving.iter().for_each(|way| put(way.id.as_str(), way.at(way.start).0));
        let far = |id: &str| near.get(id).map_or(f32::MAX, |(d, n)| d / (*n as f32).sqrt());
        let mut missing: Vec<&str> = land.pieces();
        missing.sort_by(|a, b| far(a).total_cmp(&far(b)));
        for id in missing {
            let to = root.join(&of.pieces).join(format!("{id}.glb"));
            if !to.is_file() && !out.iter().any(|w| w.to == to) {
                out.push(Wanted { id: id.to_string(), to });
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
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, to)
}

/// Makes one piece, or gets it from what is kept.
fn one(wanted: &Wanted, kept: Option<&Path>) -> Result<(), String> {
    let into = wanted.to.parent().ok_or("a piece lies in a folder")?;
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let names = files(&wanted.id);
    let model = names.last().cloned().unwrap_or_default();
    if let Some(kept) = kept.filter(|k| k.join(&model).is_file()) {
        let copied = names.iter().try_for_each(|name| {
            let part = into.join(format!("{name}.part"));
            std::fs::copy(kept.join(name), &part)?;
            std::fs::rename(&part, into.join(name))
        });
        if copied.is_ok() {
            return Ok(());
        }
    }
    let bytes = make(&wanted.id, PICTURES)?;
    // The reader goes by a file's ending.
    let whole = into.join(format!(".{}.whole.glb", wanted.id));
    let read = std::fs::write(&whole, &bytes)
        .map_err(|e| e.to_string())
        .and_then(|()| bhippi_formats::read(&whole).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&whole);
    let mut made = far::versions(&mut read?)?;
    made.push(bytes);
    let mut to: Vec<&Path> = vec![into];
    to.extend(kept.filter(|k| std::fs::create_dir_all(k).is_ok()));
    for folder in to {
        for (name, bytes) in names.iter().zip(&made) {
            if let Err(e) = put(bytes, &folder.join(name))
                && folder == into
            {
                return Err(e.to_string());
            }
        }
    }
    Ok(())
}

/// Projects whose pieces are being made.
static BUSY: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Starts to make what the worlds of a project lack, below other work and
/// where the user sees and can stop it. Does nothing for a project without
/// one, and when it is at it already.
pub fn start(root: &Path) {
    let root = root.to_path_buf();
    let work = move || {
        let wanted = wanted(&root);
        if wanted.is_empty() {
            return;
        }
        let busy = |f: &dyn Fn(&mut HashSet<PathBuf>) -> bool| {
            f(BUSY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
        };
        if !busy(&|b| b.insert(root.clone())) {
            return;
        }
        for (id, e) in all(&wanted) {
            // The game shows all others; who looks for this one finds why.
            let note = format!("{id}: {e}\n");
            let _ = std::fs::write(root.join("world").join(format!("{id}.missing.txt")), note);
        }
        busy(&|b| b.remove(&root));
    };
    let _ = std::thread::Builder::new().name("pieces".into()).spawn(work);
}

/// Makes them, a few at a time; tells what went wrong.
fn all(wanted: &[Wanted]) -> Vec<(String, String)> {
    let work = bhippi_governor::begin(format!("Make {} models of the world", wanted.len()));
    let _in = work.enter();
    let kept = kept();
    if let Some(kept) = &kept {
        tidy(kept);
    }
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let failed = Mutex::new(Vec::new());
    let handle = bhippi_governor::current();
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let workers = bhippi_governor::threads((cores / 3).clamp(1, 3)).clamp(1, 3);
    let worker = || {
        let _in = handle.as_ref().map(|h| h.enter());
        while bhippi_governor::breathe().is_ok() {
            let Some(of) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) else { return };
            // A maker that stops must not take the others with it.
            let made = std::panic::AssertUnwindSafe(|| one(of, kept.as_deref()));
            let made = std::panic::catch_unwind(made).unwrap_or(Err("its maker stopped".into()));
            if let Err(e) = made {
                failed.lock().unwrap_or_else(|e| e.into_inner()).push((of.id.clone(), e));
            }
            bhippi_governor::progress(done.fetch_add(1, Ordering::Relaxed) + 1, wanted.len());
        }
    };
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(worker);
        }
    });
    failed.into_inner().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_gets_what_it_lacks_and_the_next_one_gets_it_at_once() {
        let dir = std::env::temp_dir().join(format!("bhippi-world-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = r#"{"size":[80,80],"views":[{"n":"One","at":[0,2,0],"to":[0,2,9]}],"sets":[
            {"id":"stump","at":[[30,null,0]]},{"id":"nobody-knows-it","at":[[0,null,0]]},
            {"id":"post-box","at":[[2,null,0]]}]}"#;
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
        let one = project("one");
        let lacks = wanted(&one);
        let ids: Vec<&str> = lacks.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["nobody-knows-it", "post-box", "stump"], "the nearest first");
        let failed = all(&lacks);
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert!(failed[0].1.contains("no piece `nobody-knows-it`"), "{failed:?}");
        let there = |root: &Path, id: &str| {
            files(id).iter().all(|f| {
                let file = root.join("assets/pieces").join(f);
                bhippi_formats::read(&file).is_ok_and(|m| m.stats.triangles > 0)
            })
        };
        assert!(there(&one, "post-box") && there(&one, "stump"));
        assert_eq!(wanted(&one).len(), 1);
        // Nothing half made lies about.
        let left = std::fs::read_dir(one.join("assets/pieces")).unwrap().count();
        assert_eq!(left, 2 * files("x").len());
        let two = project("two");
        let started = std::time::Instant::now();
        all(&wanted(&two));
        assert!(started.elapsed().as_secs_f32() < 2.0, "kept from the first time");
        assert!(there(&two, "post-box") && there(&two, "stump"));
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
