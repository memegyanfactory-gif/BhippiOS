//! Every tool the way a chat uses it, on short films in a project of its own.

mod plain;

use std::fs;
use std::io::{BufWriter, stdin, stdout};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bhippi_film::glance::{self, Glances};
use bhippi_film::host::Program;
use bhippi_film::live::{Does, Sees, Videos as _, Which};
use bhippi_mcp::budget::{estimate_tokens, tool_tokens};
use bhippi_mcp::rpc::{Caller, ToolSet as _};
use bhippi_media::Place;
use bhippi_video::Who;
use plain::Plain;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::{CORE, GUIDANCE, ONE_LINE, TOOLS, VideoTools, definitions};

const BE: &str = "BHIPPI_VIDEO_TOOLS_TEST";

/// The process that draws, started by the other tests.
#[test]
#[ignore = "is started by the others"]
fn as_another_process() {
    if std::env::var_os(BE).is_none() {
        return;
    }
    println!();
    glance::serve(stdin().lock(), BufWriter::new(stdout()));
    std::process::exit(0);
}

fn glances() -> Arc<Glances> {
    static ONE: OnceLock<Arc<Glances>> = OnceLock::new();
    let args = ["--exact", "tests::as_another_process", "--ignored", "--nocapture"];
    let program = Program {
        exe: std::env::current_exe().unwrap(),
        args: args.map(String::from).into(),
        env: vec![(BE.into(), "1".into())],
        limit: Some(90),
        quiet: true,
    };
    ONE.get_or_init(|| Arc::new(Glances::new(program))).clone()
}

/// A project with films, its videos, and the tools as the app offers them.
struct Desk {
    folder: TempDir,
    videos: Arc<Plain>,
    tools: VideoTools,
}

/// What a call gave.
struct Said {
    words: String,
    pictures: usize,
    refused: bool,
}

impl Said {
    #[track_caller]
    fn has(&self, all: &[&str]) -> &Self {
        for one in all {
            assert!(self.words.contains(one), "no \"{one}\" in:\n{}", self.words);
        }
        self
    }

    #[track_caller]
    fn lacks(&self, one: &str) -> &Self {
        assert!(!self.words.contains(one), "\"{one}\" in:\n{}", self.words);
        self
    }

    #[track_caller]
    fn shows(&self, count: usize) -> &Self {
        assert_eq!(self.pictures, count, "{}", self.words);
        self
    }
}

impl Desk {
    /// With these of the short test films, in `media`.
    fn new(films: &[&str]) -> Self {
        Self::with(films, |place| place)
    }

    fn with(films: &[&str], change: impl Fn(Place) -> Place + Send + Sync + 'static) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bhippi-film/tests/films");
        fs::create_dir_all(folder.path().join("media")).unwrap();
        for film in films {
            fs::copy(from.join(film), folder.path().join("media").join(film)).unwrap();
        }
        let videos = Arc::new(Plain::default());
        let root = folder.path().to_path_buf();
        let place = Arc::new(move |_: &str| Some(change(Place::new(&root))));
        let tools = VideoTools::new(videos.clone(), glances(), place);
        Self { folder, videos, tools }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn chat(id: &str) -> Caller {
        Caller { chat_id: Some(id.into()), name: "Venus".into() }
    }

    fn by(&self, chat: &str, tool: &str, args: Value) -> Said {
        let done = self.tools.call(&Self::chat(chat), tool, &args).expect("there is this tool");
        let text = done.content.iter().filter_map(|c| c["text"].as_str());
        Said {
            words: text.collect::<Vec<_>>().join("\n"),
            pictures: done.content.iter().filter(|c| c["type"] == "image").count(),
            refused: done.is_error,
        }
    }

    #[track_caller]
    fn ask(&self, tool: &str, args: Value) -> Said {
        let said = self.by("1", tool, args);
        assert!(!said.refused, "{tool}: {}", said.words);
        said
    }

    #[track_caller]
    fn refused(&self, tool: &str, args: Value) -> Said {
        let said = self.by("1", tool, args);
        assert!(said.refused, "{tool}: {}", said.words);
        said
    }

    /// A video that was begun by the chat.
    #[track_caller]
    fn begun(films: &[&str], commands: &str) -> Self {
        let desk = Self::new(films);
        desk.ask("video_run", json!({ "new": "Trip", "commands": commands, "look": false }));
        desk
    }

    fn which(&self, name: &str) -> Which {
        Which { file: self.at("videos").join(name), project: self.folder.path().into() }
    }

    fn trip(&self) -> Which {
        self.which("Trip.video.json")
    }
}

#[test]
fn every_tool_suits_every_provider() {
    for d in definitions(&TOOLS) {
        let name = d["name"].as_str().unwrap();
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        assert!(
            name.starts_with("video_") && name.len() <= 50 && name.chars().all(plain),
            "{name}"
        );
        assert!(d["description"].as_str().unwrap().len() <= 1024, "{name}: too long");
        assert_eq!(bhippi_mcp::more_tools::group(name), Some(bhippi_mcp::more_tools::VIDEOS));
        let schema = &d["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        for (p, s) in schema["properties"].as_object().unwrap() {
            let ty = s["type"].as_str().unwrap_or_else(|| panic!("{name}.{p}: no single type"));
            assert!(ty != "array" || s["items"]["type"].is_string(), "{name}.{p}: items");
            let known = ["type", "items", "enum", "description"];
            let odd = s.as_object().unwrap().keys().find(|k| !known.contains(&k.as_str()));
            assert_eq!(odd, None, "{name}.{p}");
            assert!(s["description"].as_str().is_some_and(|d| !d.is_empty()), "{name}.{p}");
        }
    }
}

/// What they cost with every request (video plan §13.2).
#[test]
fn they_cost_little() {
    let core = tool_tokens(&definitions(&TOOLS[..CORE]));
    let all = tool_tokens(&definitions(&TOOLS));
    assert!(core < 1_100, "{core} for the ones that are always listed");
    assert!(all < 2_000, "{all} for all of them");
    assert!(estimate_tokens(ONE_LINE) < 60 && estimate_tokens(GUIDANCE) < 200);
}

#[test]
fn they_are_listed_where_there_is_a_video() {
    let desk = Desk::new(&[]);
    let chat = Desk::chat("1");
    let names = |all: Vec<Value>| all.len();
    assert_eq!(names(desk.tools.list(&chat)), 0);
    assert_eq!(names(desk.tools.unlisted(&chat)), 11);
    assert_eq!(desk.tools.instructions(&chat).as_deref(), Some(ONE_LINE));
    desk.ask("video_run", json!({ "new": "Trip" })).has(&["videos/Trip.video.json", "empty"]);
    for chat in [chat, Desk::chat("another one")] {
        assert_eq!(names(desk.tools.list(&chat)), CORE);
        assert_eq!(names(desk.tools.unlisted(&chat)), 11 - CORE);
        assert_eq!(desk.tools.instructions(&chat).as_deref(), Some(GUIDANCE));
    }
    assert_eq!(names(desk.tools.unlisted(&Caller::anonymous())), 0);
    assert!(desk.tools.call(&Desk::chat("1"), "picture_look", &json!({})).is_none());
}

#[test]
fn a_whole_job() {
    let desk = Desk::new(&["cut.mp4", "ten.mp4", "sound.m4a"]);
    desk.ask("video_status", json!({})).has(&["no video yet", "media/cut.mp4", "video_build"]);

    // What there is, and what is in it.
    let all = desk.ask("video_find", json!({}));
    all.has(&["3 files", "media/cut.mp4", "media/sound.m4a", "LUFS", "describe=["]).shows(1);
    let cut = desk.ask("video_find", json!({ "file": ["media/cut.mp4"] }));
    cut.has(&["shots", "\n  2  0:0"]).shows(1);
    let see = json!({ "describe": ["media/cut.mp4 2: a red canoe", "media/ten.mp4: ten colours"] });
    desk.ask("video_find", see).has(&["2 descriptions"]);
    let found = desk.by("another chat", "video_find", json!({ "query": "Canoes" }));
    found.has(&["1 found", "media/cut.mp4  2", "a red canoe"]).lacks("ten colours");
    desk.ask("video_find", json!({ "query": "canoe, no red" })).has(&["Nothing here"]);

    // A first cut, and what it is like.
    let build = json!({
        "name": "Trip",
        "shots": ["media/cut.mp4 look=ember", "media/ten.mp4 length=1.5"],
        "music": "media/sound.m4a",
        "titles": ["\"TRIP\" at=0 length=1 y=0.3"],
    });
    let built = desk.ask("video_build", build);
    built.has(&["videos/Trip.video.json", "clip_add source=\"media/ten.mp4\"", "look=ember"]);
    built.has(&["title_add \"TRIP\"", "track=music"]).shows(1);
    desk.ask("video_read", json!({})).has(&["s1 source=cut", "s2 source=ten", "\"TRIP\""]);
    desk.ask("video_look", json!({ "what": "cuts" })).shows(1);
    desk.ask("video_look", json!({ "at": ["s2"] })).has(&["s2"]).shows(1);
    desk.ask("video_hear", json!({})).has(&["LUFS", "music"]).shows(1);

    // Changes: tried out, done, taken back.
    let change = json!({ "commands": "clip_set s2 look=teal", "dry_run": true });
    desk.ask("video_run", change).has(&["Nothing was changed", "look=teal"]).shows(1);
    desk.ask("video_read", json!({})).lacks("teal");
    let done = desk.ask("video_run", json!({ "commands": "clip_set s2 look=teal" }));
    done.has(&["Trip.video.json, step 2: 1 command done (+1 -1).", "s2"]).shows(1);
    desk.ask("video_look", json!({ "what": "before" })).has(&["step 1"]).shows(1);
    desk.ask("video_run", json!({ "undo": 1 })).has(&["step 1: 1 step taken back (+1 -1)"]);
    desk.ask("video_read", json!({})).lacks("teal");
    desk.ask("video_run", json!({ "undo": 9 })).has(&["taken back"]);
    desk.ask("video_run", json!({ "undo": 1 })).has(&["no step of yours"]);
}

#[test]
fn a_comp_can_be_looked_into() {
    let desk = Desk::begun(&["numbers.mp4"], TWO);
    desk.ask("video_run", json!({ "commands": "comp_make name=Opening clip=[a, b]" }));
    let inside = desk.ask("video_look", json!({ "in": "Opening", "at": ["0:00.2"] }));
    inside.shows(1).lacks("missing");
    desk.ask("video_look", json!({ "in": "Opening", "what": "cuts" }));
    desk.ask("video_check", json!({})).has(&["nothing wrong"]);
}

#[test]
fn versions_side_by_side() {
    let desk = Desk::begun(&["cut.mp4"], "clip_add source=media/cut.mp4 id=a");
    let versions = json!({ "versions": ["clip_set a look=teal", "clip_set a look=mono"] });
    desk.ask("video_try", versions).has(&["1: ", "2: ", "keep="]).shows(1);
    desk.ask("video_read", json!({})).lacks("look=");
    desk.ask("video_try", json!({ "keep": 2 })).has(&["step 2: 1 command done"]);
    desk.ask("video_read", json!({})).has(&["look=mono"]);
    let bad = json!({ "versions": ["clip_set a look=teal", "clip_set nobody look=mono"] });
    desk.ask("video_try", bad).has(&["1: Changed", "2: does not work.", "nobody"]).shows(1);
}

/// Two chats and the user at one video.
#[test]
fn nobody_works_over_somebody_elses_head() {
    let add = "clip_add source=media/ten.mp4 id=a length=1s\nclip_add source=media/ten.mp4 id=b";
    let desk = Desk::begun(&["ten.mp4"], add);
    desk.by("2", "video_read", json!({ "video": "Trip" })).has(&["\n  0:00 1s a"]);
    let user = Who::you();
    desk.videos.by(&desk.trip(), &user, "clip_set a light=0.5").unwrap();

    // The first change to that clip is answered with how it is now.
    let light = json!({ "commands": "clip_set a contrast=0.2", "look": false });
    let said = desk.by("2", "video_run", light.clone());
    assert!(said.refused);
    said.has(&["The user changed a", "light=0.5"]);
    // Sent once more it is done.
    assert!(!desk.by("2", "video_run", light).refused);

    // The first chat hears of both and works on another clip meanwhile.
    let other = desk.ask("video_run", json!({ "commands": "clip_set b look=mono", "look": false }));
    other.has(&["Others changed it", "Venus", "step 4: 1 command done"]);
    desk.ask("video_status", json!({})).lacks("Others changed it");
    // Taking back is only for one's own steps.
    desk.by("2", "video_run", json!({ "undo": 5, "look": false }));
    desk.ask("video_read", json!({})).has(&["light=0.5", "look=mono"]).lacks("contrast");
}

#[test]
fn it_knows_what_the_user_means() {
    let add = "clip_add source=media/ten.mp4 id=a name=Colours\nnote_add \"Make it warmer\" clip=a";
    let desk = Desk::begun(&["ten.mp4"], add);
    let sees = Sees { at: 12, chosen: vec!["a".into()], ..Sees::default() };
    *desk.videos.user.lock().unwrap() = Some(sees);
    let status = desk.ask("video_status", json!({ "working_on": "the colours" }));
    status.has(&["The user looks at 0:00.4", "Colours (a)", "Make it warmer"]).shows(1);
    desk.ask("video_run", json!({ "commands": "clip_set selected warmth=0.3", "look": false }));
    desk.ask("video_read", json!({})).has(&["warmth=0.3"]);
    desk.by("2", "video_status", json!({})).has(&["Venus", "the colours"]);
    desk.ask("video_look", json!({ "what": "notes" })).has(&["Make it warmer"]).shows(1);
}

#[test]
fn which_video_is_meant() {
    let desk = Desk::new(&[]);
    desk.refused("video_read", json!({})).has(&["no video"]);
    desk.ask("video_run", json!({ "new": "Trip" }));
    desk.ask("video_run", json!({ "new": "Trailer" }));
    // The one it worked on last.
    desk.ask("video_read", json!({})).has(&["Trailer"]);
    desk.ask("video_read", json!({ "video": "trip" })).has(&["videos/Trip.video.json"]);
    desk.ask("video_read", json!({})).has(&["videos/Trip.video.json"]);
    // Another chat has to say it, unless the user has one before them.
    let which = desk.by("2", "video_read", json!({}));
    assert!(which.refused);
    which.has(&["which_video", "Trip", "Trailer"]);
    desk.by("2", "video_read", json!({ "video": "Tripp" })).has(&["Did you mean", "Trip"]);
    desk.videos.shown.lock().unwrap().push(desk.which("Trailer.video.json").file);
    desk.by("2", "video_read", json!({})).has(&["videos/Trailer.video.json"]);
}

#[test]
fn in_plan_mode_nothing_is_changed() {
    let desk = Desk::with(&["ten.mp4"], |place| Place { look_only: true, ..place });
    let new = json!({ "new": "Trip", "commands": "clip_add source=media/ten.mp4" });
    desk.refused("video_run", new).has(&["plan_mode"]);
    desk.videos
        .make(desk.folder.path(), &desk.at("videos"), "Trip", [640, 360], bhippi_video::Rate::USUAL)
        .unwrap();
    let add = json!({ "commands": "clip_add source=media/ten.mp4 id=a" });
    desk.refused("video_run", add).has(&["plan_mode", "dry_run"]);
    let dry = json!({ "commands": "clip_add source=media/ten.mp4 id=a", "dry_run": true });
    desk.ask("video_run", dry).has(&["Nothing was changed"]).shows(1);
    for tool in ["video_export", "video_build"] {
        let shots =
            if tool == "video_build" { json!({ "shots": ["media/ten.mp4"] }) } else { json!({}) };
        desk.refused(tool, shots).has(&["plan_mode"]);
    }
    desk.refused("video_check", json!({ "fix": true })).has(&["plan_mode"]);
    desk.refused("video_run", json!({ "undo": 1 })).has(&["plan_mode"]);
}

#[test]
fn files_from_elsewhere_stay_there() {
    let away = tempfile::tempdir().unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bhippi-film/tests/films/ten.mp4");
    let film = away.path().join("private.mp4");
    fs::copy(&from, &film).unwrap();
    let add =
        json!({ "commands": format!("clip_add source=\"{}\"", film.display()).replace('\\', "/") });
    let desk = Desk::begun(&[], "marker_add x at=0");
    desk.refused("video_run", add.clone()).has(&["outside"]);
    // Unless the user attached it, or lets the chat do everything.
    let attached = film.clone();
    let desk = Desk::with(&[], move |place| Place { attached: vec![attached.clone()], ..place });
    desk.ask("video_run", json!({ "new": "Trip" }));
    desk.ask("video_run", add.clone()).has(&["Added"]);
    let desk = Desk::with(&[], |place| Place { open: true, ..place });
    desk.ask("video_run", json!({ "new": "Trip" }));
    desk.ask("video_run", add).has(&["Added"]);
}

/// A helper in a worktree: its films are copied into the project, where the
/// video is.
#[test]
fn what_a_helper_made_elsewhere_comes_along() {
    let desk = Desk::begun(&["ten.mp4"], "clip_add source=media/ten.mp4 id=a");
    let (own, root) = (tempfile::tempdir().unwrap(), desk.folder.path().to_path_buf());
    let films = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bhippi-film/tests/films");
    fs::create_dir_all(own.path().join("media/new")).unwrap();
    for (film, to) in [("cut.mp4", "media/ten.mp4"), ("cut.mp4", "media/new/cut.mp4")] {
        fs::copy(films.join(film), own.path().join(to)).unwrap();
    }
    let folder = own.path().to_path_buf();
    let place = Arc::new(move |_: &str| Some(Place::new(&root)));
    let tools = VideoTools::new(desk.videos.clone(), glances(), place)
        .with_own(Arc::new(move |_| Some(folder.clone())));
    let ask = |args: Value| {
        let done = tools.call(&Desk::chat("9"), "video_run", &args).unwrap();
        let words = done.content.iter().filter_map(|c| c["text"].as_str()).collect::<String>();
        assert!(!done.is_error, "{words}");
        words
    };
    // Looked at from there, and nothing is copied for that.
    ask(json!({ "commands": "clip_add source=media/new/cut.mp4 id=b", "dry_run": true }));
    assert!(!desk.at("media/new/cut.mp4").exists());
    // Another film of the same name stands beside the one that is there.
    ask(
        json!({ "commands": "clip_add source=media/new/cut.mp4 id=b\nclip_add source=media/ten.mp4 id=c" }),
    );
    assert!(desk.at("media/new/cut.mp4").is_file());
    let read = desk.ask("video_read", json!({}));
    read.has(&["1.3s b source=cut", "1.3s c source=ten-2"]);
    // The next time it is known.
    ask(json!({ "commands": "clip_add source=media/ten.mp4 id=d" }));
    assert!(!desk.at("media/ten-3.mp4").exists());
}

#[test]
fn a_model_without_eyes_gets_words() {
    let desk = Desk::begun(&["cut.mp4"], "clip_add source=media/cut.mp4 id=a");
    let place = {
        let root = desk.folder.path().to_path_buf();
        Arc::new(move |_: &str| Some(Place::new(&root)))
    };
    let tools =
        VideoTools::new(desk.videos.clone(), glances(), place).with_vision(Arc::new(|_| false));
    let call = |tool: &str, args: Value| tools.call(&Desk::chat("1"), tool, &args).unwrap();
    for (tool, args) in [
        ("video_look", json!({ "at": ["a"] })),
        ("video_look", json!({ "what": "cuts" })),
        ("video_find", json!({})),
        ("video_run", json!({ "commands": "clip_set a look=mono" })),
        ("video_check", json!({})),
    ] {
        let done = call(tool, args);
        assert!(done.content.iter().all(|c| c["type"] == "text"), "{tool}");
        let words = done.content.iter().filter_map(|c| c["text"].as_str()).collect::<String>();
        assert!(words.len() > 20, "{tool}: {words}");
    }
}

/// Every answer has something in it that all providers accept.
#[test]
fn no_text_is_empty() {
    let desk = Desk::begun(&["cut.mp4"], "clip_add source=media/cut.mp4 id=a");
    for (tool, args) in [
        ("video_look", json!({})),
        ("video_look", json!({ "what": "movement" })),
        ("video_status", json!({})),
        ("video_docs", json!({})),
        ("video_hear", json!({})),
    ] {
        let done = desk.tools.call(&Desk::chat("1"), tool, &args).unwrap();
        let empty = |c: &Value| c["type"] == "text" && c["text"].as_str().is_none_or(str::is_empty);
        assert!(!done.content.is_empty() && !done.content.iter().any(empty), "{tool}: {done:?}");
    }
}

// ------------------------------------------------------------ the checks

const TWO: &str = "clip_add source=media/numbers.mp4 id=a length=1s\nclip_add source=media/numbers.mp4 id=b at=1s length=20f from=1.2s";

/// What a video with this has to put right, and whether it is right after
/// `fix=true`.
#[track_caller]
fn wrong(commands: &str, says: &str, cured: bool) {
    let desk = Desk::begun(&["numbers.mp4", "sound.m4a"], &format!("{TWO}\n{commands}"));
    let said = desk.ask("video_check", json!({}));
    said.has(&["looks wrong", "can stay", says]);
    let after = desk.ask("video_check", json!({ "fix": true }));
    match cured {
        true => {
            after.has(&[": nothing wrong."]);
            desk.ask("video_check", json!({})).has(&[": nothing wrong."]);
        }
        false => {
            after.has(&["looks wrong", says]);
        }
    }
}

#[test]
fn a_good_video_passes() {
    let add = "video_set size=96x64\nclip_add source=media/numbers.mp4";
    let desk = Desk::begun(&["numbers.mp4"], add);
    desk.ask("video_check", json!({})).has(&[": nothing wrong."]).lacks("Worth a look");
    desk.ask("video_status", json!({})).has(&["video_export"]);
}

#[test]
fn a_gap_is_closed_with_more_of_a_shot() {
    wrong("clip_trim a length=20f", "Nothing is seen for 0.33 s", true);
    let desk = Desk::begun(&["numbers.mp4"], &format!("{TWO}\nclip_trim a length=20f"));
    desk.ask("video_check", json!({ "fix": true })).has(&["Trimmed: a"]);
    desk.ask("video_read", json!({})).has(&["0:00 1s a", "0:01 0.67s b"]);
}

#[test]
fn words_outside_come_in() {
    wrong("title_add \"HELLO THERE\" at=0 length=1.4s y=1.02", "reaches out of the picture", true);
}

/// Somebody spoke for so long, and forgot to stop the recording.
fn recorded(to: &Path, speaks: f64, all: f64) {
    let rate = 24_000_u32;
    let wave = |i: u32| {
        let t = f64::from(i) / f64::from(rate);
        if t < speaks { ((t * 1_400.0).sin() * 9_000.0) as i16 } else { 0 }
    };
    let sound: Vec<u8> =
        (0..(all * f64::from(rate)) as u32).flat_map(|i| wave(i).to_le_bytes()).collect();
    let long = sound.len() as u32;
    let mut file = b"RIFF".to_vec();
    file.extend((long + 36).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(rate.to_le_bytes());
    file.extend((rate * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(long.to_le_bytes());
    file.extend(sound);
    fs::write(to, file).unwrap();
}

#[test]
fn a_silent_end_can_go() {
    let desk = Desk::begun(&["numbers.mp4"], TWO);
    recorded(&desk.at("media/voice.wav"), 1.2, 3.2);
    desk.ask("video_run", json!({ "commands": "clip_add source=media/voice.wav at=0 id=v" }));
    desk.ask("video_check", json!({})).has(&["v goes on in silence for 1.53 s", "fix=true"]);
    desk.ask("video_check", json!({ "fix": true })).has(&["Trimmed: v", ": nothing wrong."]);
    // A first cut leaves it out from the beginning.
    let shots =
        json!({ "name": "Told", "shots": ["media/numbers.mp4"], "voice": ["media/voice.wav"] });
    desk.ask("video_build", shots).has(&["track=voice at=12f id=vo1 length=45f"]);
}

#[test]
fn what_only_somebody_can_decide_stays() {
    let two = "title_add ONE at=0 length=1.5s y=.5\ntitle_add TWO at=0 length=1.5s y=.5 track=\"titles 2\"";
    wrong(two, "stand over each other", false);
}

#[test]
fn a_file_that_is_gone_is_said() {
    let desk = Desk::begun(
        &["numbers.mp4", "ten.mp4"],
        &format!("{TWO}\nclip_add source=media/ten.mp4 id=c"),
    );
    fs::remove_file(desk.at("media/ten.mp4")).unwrap();
    desk.ask("video_check", json!({})).has(&["looks wrong", "ten.mp4", "is not there"]);
    desk.ask("video_status", json!({})).has(&["ten.mp4"]);
}

#[test]
fn exports_are_told() {
    let desk = Desk::begun(&["numbers.mp4"], TWO);
    let sizes = json!({ "sizes": ["16:9", "9:16"] });
    let said = desk.ask("video_export", sizes);
    said.has(&["16x9.mp4", "9x16.mp4", "ready", "video_check has not looked at this step"]);
    desk.ask("video_status", json!({})).has(&["9x16.mp4: ready"]);
    desk.refused("video_export", json!({ "sizes": ["round"] })).has(&["round"]);
}

#[test]
fn whoever_watches_sees_what_is_done() {
    let desk = Desk::begun(&["numbers.mp4"], TWO);
    let seen = |tool: &str, args: Value| {
        desk.videos.seen.lock().unwrap().clear();
        desk.ask(tool, args);
        std::mem::take(&mut *desk.videos.seen.lock().unwrap())
    };
    let looks = |at: &[i64]| Does::Looks { comp: None, at: at.into() };
    assert_eq!(seen("video_look", json!({ "at": ["12f", "0:01"] })), [looks(&[12, 30])]);
    assert_eq!(seen("video_read", json!({})), [Does::Reads]);
    assert_eq!(seen("video_check", json!({})), [Does::Checks]);
    let hears = seen("video_hear", json!({ "from": "0:00", "to": "0:01" }));
    assert_eq!(hears, [Does::Listens { comp: None, from: 0, to: 30 }]);
    assert_eq!(seen("video_export", json!({ "sizes": ["1:1"] })), [Does::Exports]);
    // Asking how it stands is nothing to look at.
    assert_eq!(seen("video_status", json!({})), []);
}

#[test]
fn a_mistake_says_what_is_right() {
    let desk = Desk::begun(&["numbers.mp4"], TWO);
    let near = |commands: &str| desk.refused("video_run", json!({ "commands": commands }));
    near("clip_set a lok=ember").has(&["look"]);
    near("clip_set a look=embers").has(&["ember"]);
    near("clip_sett a look=ember").has(&["clip_set"]);
    near("marker_add Drop at=b").has(&["with:b"]);
    near("clip_add source=media/number.mp4").has(&["number.mp4"]);
    near("").has(&["needs commands"]);
    desk.refused("video_look", json!({ "at": ["0:99:99:99:99"] })).has(&["no moment"]);
    desk.refused("video_docs", json!({ "topic": "transitoin_add" })).has(&["transition_add"]);
}
