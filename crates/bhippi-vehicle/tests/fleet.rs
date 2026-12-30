//! What is true of every vehicle in `vehicles/`, whoever made it: each lamp
//! has a step that lights it and a light in the file, road vehicles signal at
//! all four corners, and no name of ours is on any of them. The models are
//! put together but not unwrapped and painted, which takes far longer.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use bhippi_vehicle::spec::Part;
use bhippi_vehicle::{FILE, Lamp, Lamps, Light, Spec};

struct One {
    id: String,
    spec: Spec,
    lamps: Lamps,
}

/// Every vehicle, made once for all tests.
fn fleet() -> &'static [One] {
    static ALL: OnceLock<Vec<One>> = OnceLock::new();
    ALL.get_or_init(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vehicles");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|f| f.to_str().is_some_and(|n| n.ends_with(FILE)))
            .collect();
        files.sort();
        assert!(files.len() >= 15, "only {} vehicles", files.len());
        let make = |f: &std::path::PathBuf| {
            let id = f.file_name().unwrap().to_str().unwrap().trim_end_matches(FILE).to_string();
            let spec = bhippi_vehicle::load(f).unwrap_or_else(|e| panic!("{id}: {e}"));
            let lamps = bhippi_vehicle::lamps(&spec).unwrap_or_else(|e| panic!("{id}: {e}"));
            One { id, spec, lamps }
        };
        let next = AtomicUsize::new(0);
        let work = || -> Vec<One> {
            std::iter::from_fn(|| files.get(next.fetch_add(1, Ordering::Relaxed)).map(make))
                .collect()
        };
        let mut all: Vec<One> = std::thread::scope(|s| {
            let hands: Vec<_> = (0..4).map(|_| s.spawn(work)).collect();
            hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    })
}

fn all_well(faults: &[String]) {
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

/// What a game and the page can switch on, and each lights what has it:
/// daytime lights, dipped and full beam, fog lamps, brakes, reverse gear,
/// indicators, emergency lights, engines.
const STEPS: [&str; 10] =
    ["day", "beam", "high", "fog", "tail", "brake", "reverse", "turn", "flash", "engine"];

#[test]
fn every_lamp_has_a_step_that_lights_it() {
    let mut faults = Vec::new();
    for One { id, lamps, .. } in fleet() {
        for l in &lamps.lamps {
            let mut fault = |what: String| faults.push(format!("{id}: {}: {what}", l.name));
            for (does, light) in &l.gives {
                if !STEPS.contains(does) {
                    fault(format!("no step lights {does}"));
                }
                if light.iter().all(|c| *c <= 0.0) {
                    fault(format!("its {does} is dark"));
                }
            }
            let turns = l.gives.iter().any(|g| g.0 == "turn");
            if turns && l.side == "both" {
                fault("an indicator without a side only flashes with the hazard lights".into());
            }
            // The inner part of a strip that also is the tail lamp may be
            // left out of the signal; what does nothing else may not.
            if turns && (l.still == l.quads || l.gives.len() == 1 && l.still > 0) {
                fault(format!("{} of its {} quads never have their turn", l.still, l.quads));
            }
            let (left, right) = (l.lo[0], l.hi[0]);
            if l.side == "left" && left < -0.05 || l.side == "right" && right > 0.05 {
                fault(format!("it reaches from x {left} to {right}"));
            }
        }
    }
    all_well(&faults);
}

/// A game takes the light a lamp throws, and its glare, from the file's list.
#[test]
fn every_lamp_has_a_light_in_the_list() {
    let mut faults = Vec::new();
    for One { id, lamps, .. } in fleet() {
        for l in &lamps.lamps {
            // Windows and what is left of a signal's way glow by themselves,
            // and so do engines.
            // What stands in a hangar shines on nothing outside.
            let inside = l.name.contains("_in");
            for does in l.gives.iter().map(|g| g.0).filter(|d| !matches!(*d, "day" | "engine")) {
                if inside {
                    continue;
                }
                let on = |x: f32| match l.side {
                    "left" => x > -0.05,
                    "right" => x < 0.05,
                    _ => true,
                };
                let fits = |p: &[f32; 3]| {
                    on(p[0]) && (0..3).all(|k| p[k] > l.lo[k] - 0.15 && p[k] < l.hi[k] + 0.15)
                };
                if !lamps.lights.iter().any(|g| g.group == does && g.p.iter().any(fits)) {
                    faults.push(format!("{id}: {}: no light is listed for its {does}", l.name));
                }
            }
        }
        for g in &lamps.lights {
            if !lamps.lamps.iter().any(|l| l.gives.iter().any(|d| d.0 == g.group)) {
                faults.push(format!("{id}: a light for {}, but no lamp does that", g.group));
            }
        }
    }
    all_well(&faults);
}

/// Who rides with pedals signals with an arm, and clips lamps on.
fn has_pedals(spec: &Spec) -> bool {
    serde_json::to_string(spec).unwrap().contains(r#""i":"crank""#)
}

/// A motorcycle without a number plate is for the race track: no headlamp and
/// no indicators, as a real one.
fn track_only(spec: &Spec) -> bool {
    spec.category == "bikes" && !serde_json::to_string(spec).unwrap().contains(r#""t":"plate""#)
}

/// A kart, a dragster, a record car and a single-seater never see a road: like
/// the real ones they carry no lamps, or a red one at the tail alone.
fn race_only(id: &str) -> bool {
    ["kart", "dragster", "formula-junior", "racer-1930s", "land-speed-car"].contains(&id)
}

/// Which corners a function has a light at.
fn corners(lights: &[Light], does: &str) -> Vec<&'static str> {
    let at = |left: bool, front: bool| {
        lights.iter().filter(|l| l.group == does).any(|l| {
            let (x, ahead) = (l.p[0][0], l.dir[2]);
            (if left { x > 0.02 } else { x < -0.02 })
                && ahead * if front { 1.0 } else { -1.0 } > 0.0
        })
    };
    let all = [(true, true), (false, true), (true, false), (false, false)];
    let names = ["left front", "right front", "left rear", "right rear"];
    (all.into_iter().zip(names)).filter(|((l, f), _)| at(*l, *f)).map(|(_, n)| n).collect()
}

#[test]
fn road_vehicles_signal_at_all_four_corners_and_have_what_a_road_asks_for() {
    let mut faults = Vec::new();
    for One { id, spec, lamps } in fleet() {
        let road = ["sports", "cars", "offroad", "trucks", "bikes"];
        if !road.contains(&spec.category.as_str()) || has_pedals(spec) || race_only(id) {
            continue;
        }
        let turn = corners(&lamps.lights, "turn");
        for corner in ["left front", "right front", "left rear", "right rear"] {
            if !turn.contains(&corner) && !track_only(spec) {
                faults.push(format!("{id}: no indicator at the {corner}"));
            }
        }
        for does in ["beam", "high", "tail", "brake", "reverse"] {
            // Two wheels have no reverse gear, and a race car's beam is one.
            let spared = [("bikes", "reverse"), ("sports", "high")];
            let has = |l: &Lamp| l.gives.iter().any(|g| g.0 == does);
            // A trailer has no head lamps; all its other ones it must have.
            let no_head = track_only(spec) || id.starts_with("trailer-");
            let has = lamps.lamps.iter().any(has) || ["beam", "high"].contains(&does) && no_head;
            if !has && !spared.contains(&(spec.category.as_str(), does)) {
                faults.push(format!("{id}: no lamp for {does}"));
            }
        }
    }
    all_well(&faults);
}

#[test]
fn red_is_to_the_left_and_green_to_the_right() {
    let mut faults = Vec::new();
    for One { id, spec, lamps } in fleet() {
        // What is parked on a deck has position lights of its own, wherever
        // it stands.
        let own = |p: &&Part| !matches!(p, Part::Group { .. });
        let parked = matches!(spec.category.as_str(), "ships" | "boats")
            && lamps.lamps.iter().any(|l| l.name == "lamp_nav_red");
        let bare = parked.then(|| {
            let parts = spec.parts.iter().filter(own).cloned().collect();
            let bare = Spec { parts, nodes: Vec::new(), ..spec.clone() };
            bhippi_vehicle::lamps(&bare).unwrap_or_else(|e| panic!("{id}: {e}"))
        });
        let lamps = bare.as_ref().unwrap_or(lamps);
        let of = |n: &str| lamps.lamps.iter().find(|l| l.name == n);
        let (red, green) = (of("lamp_nav_red"), of("lamp_nav_green"));
        if red.is_some() != green.is_some() {
            faults.push(format!("{id}: a position light on one side alone"));
        }
        if let (Some(red), Some(green)) = (red, green)
            && (red.lo[0] < 0.0 || green.hi[0] > 0.0)
        {
            let (r, g) = ([red.lo[0], red.hi[0]], [green.lo[0], green.hi[0]]);
            faults.push(format!("{id}: red lies at x {r:?}, green at {g:?}"));
        }
    }
    all_well(&faults);
}

/// People use the models as their own: no name of ours is on them or in
/// their files.
#[test]
fn no_name_of_ours_is_on_a_vehicle_or_in_its_file() {
    let mut faults = Vec::new();
    for One { id, spec, .. } in fleet() {
        // What the settings are, not what the vehicle is.
        let own = Spec { format: String::new(), ..spec.clone() };
        let text = serde_json::to_string(&own).unwrap().to_lowercase();
        if let Some(at) = text.find("bhippi") {
            let near: String = text[..at].chars().rev().take(60).collect();
            let near: String = near.chars().rev().collect();
            faults.push(format!("{id}: \"bhippi\" after {near}"));
        }
    }
    all_well(&faults);
    // And a whole file: with a lamp, something that moves, letters, a place
    // to look from, and pictures.
    let spec = bhippi_vehicle::read(
        r##"{"format": "bhippi-vehicle", "name": "Plain", "kind": "Test", "category": "machines",
          "paint": {"color": "#204060", "coat": 1.0},
          "views": [{"n": "Desk", "at": [0, 1.4, 1], "to": [0, 1, 3]}],
          "parts": [
            {"t": "box", "at": [0, 0.5, 0], "size": [1.2, 0.8, 2.4], "r": 0.05, "m": "paint"},
            {"t": "box", "at": [0.4, 0.6, 1.22], "size": [0.1, 0.06, 0.02], "r": 0.01, "m": "lamp_turn", "both": true}],
          "nodes": [{"n": "lid", "at": [0, 0.95, 0], "move": {"kind": "turn", "axis": [1, 0, 0], "range": [0, 60], "name": "Lid"},
            "parts": [{"t": "box", "at": [0, 0.95, 0], "size": [1.0, 0.05, 1.0], "r": 0.01, "m": "steel"}]}]}"##,
    )
    .unwrap();
    let made = bhippi_vehicle::make_at(&spec, 256).unwrap();
    let file = made.glb().unwrap().to_ascii_lowercase();
    let has = |word: &[u8]| file.windows(word.len()).any(|w| w == word);
    // It is there and says what it should.
    assert!(has(b"lamp_turn_left") && has(b"\"desk\"") && has(b"\"lid\""));
    assert!(!has(b"bhippi"), "the written file names its maker");
}
