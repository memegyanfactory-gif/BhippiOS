//! How long the editor's picture takes after the camera moved, as the app
//! sees it: from the command on the pipe to the picture in shared memory;
//! then where that time goes. Give it a copy of a game, never the original.
//! cargo run -p bhippi-player --release --example camera_bench -- ROOT [FRAMES] [part...]
//! BENCH_PLAYER: another build of this, to be measured instead.
//! Parts: moves, stream, resize, stages (all without one).
use bhippi_engine::control::{Command, Event, Mode, Shading, ViewKind, ViewState};
use bhippi_engine::files::prefab;
use bhippi_engine::frames::FrameReader;
use bhippi_engine::render::{GameRenderer, Selection};
use bhippi_engine::world::StableId;
use bhippi_game::{PlayerHost, PlayerOptions};
use std::time::{Duration, Instant};
use std::{env, fs, path::Path};

/// The player's largest picture.
const MOST: (u32, u32) = (3840, 2160);
const SIZES: [(u32, u32); 2] = [(1600, 900), (1920, 1080)];

fn one() -> Vec<ViewState> {
    vec![ViewState::default()]
}

fn four() -> Vec<ViewState> {
    let of = |kind, shading| ViewState { kind, shading, wire_over: false, grid: true };
    vec![
        of(ViewKind::Top, Shading::Solid),
        of(ViewKind::Persp, Shading::Lit),
        of(ViewKind::Front, Shading::Solid),
        of(ViewKind::Side, Shading::Solid),
    ]
}

fn turn(view: usize) -> Command {
    let (turn, travel) = ([0.002, 0.0], [0.001, 0.0, 0.0]);
    Command::Navigate { turn, travel, orbit: true, view, zoom: 1.0, at: None }
}

fn choose(ids: &[StableId]) -> Command {
    Command::SceneSelect { id: None, widget: None, ids: ids.to_vec(), mode: Default::default() }
}

fn median(mut ms: Vec<f64>) -> String {
    ms.sort_by(f64::total_cmp);
    let at = |part: f64| ms.get((ms.len().saturating_sub(1) as f64 * part) as usize).copied();
    format!("{:5.1} ms median {:5.1} ms 95%", at(0.5).unwrap_or(0.0), at(0.95).unwrap_or(0.0))
}

struct Bench {
    host: PlayerHost,
    reader: FrameReader,
    /// The last picture's size.
    size: (u32, u32),
    under: Option<StableId>,
    asks: Option<StableId>,
}

impl Bench {
    fn send(&mut self, c: Command) {
        self.host.send(c).expect("the player runs");
    }

    /// Takes a new picture when there is one.
    fn look(&mut self) -> Option<u64> {
        while let Some(e) = self.host.recv(Duration::ZERO) {
            match e {
                Event::SceneSelection { camera_only: false, .. } => {
                    if let Some(id) = self.asks {
                        self.send(Command::SceneInspect { id });
                        self.send(Command::SceneTree);
                    }
                }
                Event::Under { id, .. } => self.under = id,
                Event::Error { error } => println!("  {}: {}", error.code, error.message),
                _ => {}
            }
        }
        let f = self.reader.read()?;
        self.size = (f.width, f.height);
        Some(f.sequence)
    }

    /// Milliseconds until the next picture.
    fn next(&mut self, limit: f64) -> Option<f64> {
        let start = Instant::now();
        loop {
            if self.look().is_some() {
                return Some(start.elapsed().as_secs_f64() * 1e3);
            }
            if start.elapsed().as_secs_f64() > limit {
                return None;
            }
            std::thread::yield_now();
        }
    }

    /// Until nothing new came for a while.
    fn settle(&mut self) {
        while self.next(0.4).is_some() {}
    }
}

fn main() {
    let a: Vec<String> = env::args().skip(1).collect();
    if a.first().is_some_and(|a| a == "--mode") {
        return bhippi_player::run(a); // started by itself, below
    }
    let Some(root) = a.first().map(|r| fs::canonicalize(r).expect("the game's folder")) else {
        return println!("ROOT [FRAMES] [part...]");
    };
    let frames: usize = a.get(1).and_then(|n| n.parse().ok()).unwrap_or(40);
    let wants = |part: &str| a.len() < 3 || a[2..].iter().any(|p| p == part);
    let game: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("game.json")).expect("game.json"))
            .expect("game.json");
    let file = game["start_scene"].as_str().expect("a start scene").to_string();
    let scene = fs::read_to_string(root.join(&file)).expect("the scene");
    if wants("moves") || wants("stream") || wants("resize") {
        pipe(&root, &scene, frames, &wants);
    }
    if wants("stages") {
        stages(&root, &file, &scene, frames);
    }
}

/// Everything with a mesh, in the file's order.
fn meshes(scene: &str) -> Vec<StableId> {
    let scene: serde_json::Value = serde_json::from_str(scene).expect("the scene");
    let all = scene["entities"].as_array().expect("entities");
    let drawn = all.iter().filter(|e| e["components"].get("mesh").is_some());
    drawn.filter_map(|e| e["id"].as_u64().map(StableId)).collect()
}

fn pipe(root: &Path, scene: &str, frames: usize, wants: &dyn Fn(&str) -> bool) {
    let name = format!("Local\\bhippi-camera-bench-{}", std::process::id());
    // Another build of this bench to compare with, else this one.
    let player = env::var_os("BENCH_PLAYER").map(Into::into);
    let player = player.unwrap_or_else(|| env::current_exe().expect("a path"));
    let host = PlayerHost::spawn(PlayerOptions {
        extra: vec!["--frames".into(), name.clone()],
        load_limit: None,
        ..PlayerOptions::new(player, Mode::Editor)
    })
    .expect("the player starts");
    let reader = FrameReader::open(&name, MOST.0, MOST.1).expect("shared memory");
    let mut b = Bench { host, reader, size: (0, 0), under: None, asks: None };
    b.send(Command::Resize { width: SIZES[0].0, height: SIZES[0].1 });
    b.send(Command::Load { project: root.to_path_buf(), seed: None });
    println!("first picture after {:.0} ms", b.next(120.0).expect("a picture"));
    b.settle();
    let all = meshes(scene);
    // One thing near the middle, else the first.
    for (x, y) in [(800, 405), (560, 450), (1040, 450)] {
        if b.under.is_none() {
            b.send(Command::SceneUnder { sequence: 0, pixel: [x, y] });
            let start = Instant::now();
            while b.under.is_none() && start.elapsed().as_millis() < 300 {
                b.look();
            }
        }
    }
    let lead = b.under.unwrap_or(all[0]);
    let many: Vec<StableId> = all.iter().copied().step_by(14).take(200).chain([lead]).collect();
    println!("{} meshes; one selected: {}; many: {}", all.len(), lead.0, many.len());
    for (w, h) in SIZES {
        b.send(Command::Resize { width: w, height: h });
        for (views, layout, moved) in
            [(one(), "one lit view", 0), (four(), "four views, lit moves", 1)]
        {
            b.send(Command::Views { views, active: moved });
            let none: &[StableId] = &[];
            for (ids, what) in
                [(none, "nothing"), (&[lead], "one"), (&many, "many"), (&[lead], "asking")]
            {
                // As a host with its object list and inspector open asked.
                b.asks = (what == "asking").then_some(lead);
                b.send(choose(ids));
                b.settle();
                if wants("moves") {
                    let mut ms = Vec::new();
                    for i in 0..frames + 5 {
                        b.send(turn(moved));
                        let t = b.next(5.0).expect("a picture");
                        if i >= 5 {
                            ms.push(t);
                        }
                    }
                    let sharp = b.next(0.5).map_or("none".into(), |t| format!("{t:.0} ms"));
                    let m = median(ms);
                    println!("{w}x{h} {layout}, {what:7} selected: {m}, one more after {sharp}");
                }
                if wants("stream") {
                    stream(&mut b, moved, &format!("{w}x{h} {layout}, {what:7} selected"));
                }
            }
        }
    }
    if wants("resize") {
        b.send(Command::Views { views: one(), active: 0 });
        b.send(choose(&[lead]));
        b.settle();
        for (w, h) in [(2560, 1400), (900, 600), (1600, 900)] {
            b.send(Command::Resize { width: w, height: h });
            let ms = b.next(30.0).expect("a picture");
            println!("resize to {w}x{h}: {ms:.0} ms, right size {}", b.size == (w, h));
            b.settle();
        }
        // An edge dragged for half a second.
        for i in 0..30 {
            b.send(Command::Resize { width: 1600 - i * 13, height: 900 });
            std::thread::sleep(Duration::from_millis(16));
            b.look();
        }
        let start = Instant::now();
        while b.size != (1600 - 29 * 13, 900) && start.elapsed().as_secs() < 60 {
            b.look();
        }
        println!("dragged edge: right {:.0} ms after the last size", ms_since(start));
        b.settle();
    }
    b.send(Command::Quit);
    while b.host.recv(Duration::from_secs(5)).is_some_and(|e| e != Event::Bye) {}
}

fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e3
}

/// A hand on the mouse: 125 moves a second for half a second.
fn stream(b: &mut Bench, view: usize, name: &str) {
    let start = Instant::now();
    let (mut sent, mut pictures) = (0u32, 0u32);
    while start.elapsed().as_millis() < 500 {
        if start.elapsed().as_millis() >= u128::from(sent * 8) {
            b.send(turn(view));
            sent += 1;
        }
        pictures += u32::from(b.look().is_some());
        std::thread::yield_now();
    }
    let rate = f64::from(pictures) / start.elapsed().as_secs_f64();
    let late = b.next(0.1).unwrap_or(0.0);
    println!("{name}: {rate:.0} pictures a second, the last {late:.0} ms after");
    b.settle();
}

/// The same moves inside the renderer, by stage.
fn stages(root: &Path, file: &str, scene: &str, frames: usize) {
    let read = prefab::from_project(root);
    let world = prefab::load(scene, &bhippi_engine::registry(), file, &read).expect("the scene");
    let mut r = GameRenderer::new(root).expect("a renderer");
    r.selection = Some(Selection::default());
    let all = meshes(scene);
    for (w, h) in SIZES {
        for (views, layout, moved) in [(one(), "one lit view", 0), (four(), "four views", 1)] {
            for (ids, what) in [(&all[..0], "nothing"), (&all[100..101], "one")] {
                // As the player draws them: into the same memory each time.
                let mut out = vec![0; w as usize * h as usize * 4];
                for i in 0..frames + 5 {
                    let s = r.selection.as_mut().expect("made above");
                    if i == 0 {
                        s.views.set(views.clone(), moved);
                        s.choose(ids.first().copied(), &[]);
                    }
                    (s.keep, s.quick) = (i > 0, i > 0);
                    s.views.navigate(
                        moved,
                        [0.002, 0.0],
                        [0.001, 0.0, 0.0],
                        true,
                        1.0,
                        None,
                        (w, h),
                    );
                    if i == 5 {
                        r.stages = Default::default();
                        r.stages.on = true;
                    }
                    r.render_into(&world, &[], &[], (w, h), &mut out).expect("a picture");
                }
                let line = |s: &[(&str, f64)]| {
                    let each = s.iter().map(|(n, t)| format!("{n} {:.2}", t / frames as f64));
                    each.collect::<Vec<_>>().join(", ")
                };
                println!("{w}x{h} {layout}, {what} selected, ms a picture");
                println!("  CPU: {}", line(&r.stages.cpu));
                println!("  GPU: {}", line(&r.stages.gpu));
            }
        }
    }
}
