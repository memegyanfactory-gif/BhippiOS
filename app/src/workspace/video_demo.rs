//! The Video panel for the smoke run (`docs/video-plan.md` §14):
//! `video-none` (no videos yet), `video-wall`, `video-empty` (a new one),
//! `video-edit`, `video-comps`, `video-no-timeline`, `video-note`,
//! `video-text`, `video-export`; `-window` after a name puts the panel into
//! its own window. `video-work` is a chat that begins to work, with no panel
//! open yet. Shown is a small video made of our tests' films, or the one that
//! `BHIPPI_SMOKE_VIDEO` names, with the project it lies in.
//!
//! `video-chat` is a chat that does a whole job with the real tools: the file
//! `BHIPPI_SMOKE_JOB` has a line for each thing it does (`video_run {…}`,
//! `say …`, `user …`, `more video_build {…}` through `more_tools`). It has no
//! agent behind it; what the tools answer goes through the chat as an
//! agent's does. The scripted hands wait for its end with `wait job`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bhippi_core::CoreUpdate;
use bhippi_mcp::rpc::{Caller, ToolSet as _};
use bhippi_protocol::{AgentEvent, ChatStatus, ToolKind};
use bhippi_video::{Rate, Who};
use bhippi_video_tools::{Place, VideoTools};
use bhippi_video_ui::agents;
use bhippi_video_ui::cut::{Cut, Hands};
use bhippi_video_ui::{copies, studio::VIDEOS};
use gpui::{Context, Task, Window};

use super::video_pane::Go;
use super::{PaneTab, Workspace};

const FILMS: [&str; 5] = ["numbers.mp4", "tv.mov", "late.mp4", "numbers.webm", "sound.m4a"];

/// Every kind of thing that can lie on a timeline, once.
const SMALL: &str = r#"
clip_add source=["../media/numbers.mp4", "../media/tv.mov", "../media/late.mp4"]
transition_add kind=dissolve at=2s length=12f
clip_add source="../media/numbers.webm" at=1s length=2s x=0.3 y=-0.3 scale=0.3 id=small
clip_add source="../media/sound.m4a" at=0 track=music
layer_add look=ember at=4s length=2s
title_add text="Eight fields" at=2.5s length=2s style=rise
title_add text="Counting" at=0.4s length=1.4s style=lower
subtitle_add text="It counts from zero." at=0.3 length=1.5s
subtitle_add text="Then it goes on." at=2.2 length=1.6s
comp_make name="Corner" clip=small
marker_add at=2s name="Second film"
note_add say="Can this stand a little longer?" at=1s box=[0.2, 0.3, 0.7, 0.7]
"#;

/// The project of the video that shall be shown, copied into this one.
fn brought(video: &Path, to: &Path) -> std::io::Result<PathBuf> {
    let from = video.parent().and_then(Path::parent).unwrap_or(video);
    for folder in ["media", VIDEOS] {
        copy(&from.join(folder), &to.join(folder))?;
    }
    Ok(to.join(VIDEOS).join(video.file_name().unwrap_or_default()))
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for file in std::fs::read_dir(from)? {
        let file = file?;
        let (path, to) = (file.path(), to.join(file.file_name()));
        if path.is_dir() {
            copy(&path, &to)?;
        } else {
            std::fs::copy(&path, &to)?;
        }
    }
    Ok(())
}

impl Workspace {
    pub fn demo_video(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.focused_dir() else { return };
        let what = show.trim_start_matches("video-");
        let (what, alone) = match what.strip_suffix("-window") {
            Some(what) => (what.to_string(), true),
            None => (what.to_string(), false),
        };
        let video = if what == "none" { Task::ready(None) } else { self.demo_file(&dir, cx) };
        if let Some(chat) = self.focused_chat_id().filter(|_| what == "chat") {
            return self.demo_job(chat, dir, video, cx);
        }
        if let Some(chat) = self.focused_chat_id().filter(|_| what == "work") {
            self.follow_previews(&chat, ChatStatus::Idle, ChatStatus::Running, cx);
            return video.detach();
        }
        let shown = cx.spawn_in(window, async move |this, cx| {
            let video = video.await;
            let there = this.update_in(cx, |this, window, cx| {
                this.show_panel(PaneTab::Video, window, cx);
                if alone {
                    this.pop_out(PaneTab::Video, cx);
                }
                match (what.as_str(), video) {
                    ("none" | "wall", _) | (_, None) => return false,
                    ("empty", _) => this.go_to_video(Go::New([1920, 1080]), cx),
                    (_, Some(video)) => this.go_to_video(Go::Open(video), cx),
                }
                true
            });
            if !there.unwrap_or(false) {
                return;
            }
            // Nothing can be opened in it before it is read.
            for _ in 0..200 {
                let read = this.update(cx, |this, cx| this.smoke_video_there("desk", cx));
                if !matches!(read, Ok(Some(false))) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(50)).await;
            }
            let _ = this.update_in(cx, |this, window, cx| this.demo_open(&what, window, cx));
        });
        shown.detach();
    }

    /// A chat does the job that `BHIPPI_SMOKE_JOB` tells.
    fn demo_job(
        &mut self,
        chat: String,
        dir: PathBuf,
        video: Task<Option<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        let file = std::env::var("BHIPPI_SMOKE_JOB").unwrap_or_default();
        let script = std::fs::read_to_string(&file).unwrap_or_default();
        if script.is_empty() {
            eprintln!("BHIPPI_SMOKE_JOB names no file with a job");
        }
        let lead = chat.clone();
        let tools = VideoTools::new(
            agents::videos(cx),
            agents::glances(),
            Arc::new(move |_: &str| Some(Place::new(&dir))),
        );
        let tools = tools.with_who(Arc::new(move |chat, name| agents::who(chat, &lead, name)));
        let name = self.chats.iter().find(|c| c.id == chat).map(|c| c.planet_name.clone());
        let caller = Caller { chat_id: Some(chat.clone()), name: name.unwrap_or_default() };
        self.video.job = Some(false);
        // The tools wait for the window: not in its thread.
        let (tell, hear) = async_channel::unbounded::<AgentEvent>();
        cx.spawn(async move |this, cx| {
            video.await;
            std::thread::spawn(move || job(&script, &tools, &caller, &tell));
            while let Ok(event) = hear.recv().await {
                let update = CoreUpdate { chat_id: chat.clone(), event, seq: None };
                let _ = this.update(cx, |this, cx| {
                    this.on_core_update(update, cx);
                    cx.notify();
                });
            }
            let _ = this.update(cx, |this, _| this.video.job = Some(true));
        })
        .detach();
    }

    /// The video that is shown: brought from somewhere else, or made here.
    fn demo_file(&self, dir: &Path, cx: &mut Context<Self>) -> Task<Option<PathBuf>> {
        if let Some(video) = std::env::var_os("BHIPPI_SMOKE_VIDEO") {
            let there = brought(Path::new(&video), dir);
            if let Err(err) = &there {
                eprintln!("BHIPPI_SMOKE_VIDEO: {err}");
            }
            return Task::ready(there.ok());
        }
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/bhippi-film/tests/films");
        let media = dir.join("media");
        let _ = std::fs::create_dir_all(&media);
        for film in FILMS {
            let _ = std::fs::copy(from.join(film), media.join(film));
        }
        let folder = dir.join(VIDEOS);
        let made =
            Cut::make(&folder, "Numbers", ([960, 640], Rate::USUAL), copies::folder(dir), cx);
        cx.spawn(async move |_, cx| {
            let cut = made.map_err(|err| eprintln!("no video: {err}")).ok()?;
            let films = FILMS.map(|film| Path::new("../media").join(film)).to_vec();
            let known = cx.update(|cx| cut.update(cx, |cut, cx| cut.know(films, cx))).ok()?;
            for (path, why) in known.await {
                eprintln!("{}: {why}", path.display());
            }
            let done = cx.update(|cx| {
                cut.update(cx, |cut, cx| cut.run(&Who::you(), &Hands::default(), SMALL, None, cx))
            });
            if let Ok(Err(why)) = done {
                eprintln!("{} {}", why.location, why.message);
            }
            // It is written a moment after a change.
            cx.background_executor().timer(Duration::from_millis(900)).await;
            cx.update(|cx| cut.read(cx).path().to_path_buf()).ok()
        })
    }

    /// Opens on the desk what a screen is about.
    fn demo_open(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(studio) = self.smoke_studio().cloned() else { return };
        if what == "no-timeline" {
            studio.update(cx, |studio, cx| studio.keep((None, Some(false)), cx));
        }
        let Some(desk) = studio.read(cx).desk().cloned() else { return };
        let video = desk.read(cx).cut().read(cx).video().clone();
        desk.update(cx, |desk, cx| match what {
            "comps" => {
                for comp in &video.comps {
                    desk.open_comp(comp.id.clone(), None, cx);
                }
            }
            "note" => {
                if let Some(note) = video.main.notes.first() {
                    desk.open_note(&note.id, cx);
                }
            }
            "text" => desk.show_text(true, window, cx),
            "export" => desk.open_export(window, cx),
            _ => {}
        });
    }
}

/// Does it line by line, at the pace of somebody who reads and thinks.
fn job(
    script: &str,
    tools: &VideoTools,
    caller: &Caller,
    tell: &async_channel::Sender<AgentEvent>,
) {
    let tell = |event| drop(tell.send_blocking(event));
    let think = |ms| std::thread::sleep(Duration::from_millis(ms));
    tell(AgentEvent::Status { status: ChatStatus::Running });
    let lines = script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    for (n, line) in lines.enumerate() {
        let id = format!("job-{n}");
        let (what, rest) = line.split_once(' ').unwrap_or((line, "{}"));
        let text = || rest.replace("\\n", "\n");
        match what {
            "user" => {
                let turn = AgentEvent::UserMessage { message_id: id, text: text(), files: vec![] };
                tell(turn);
                continue;
            }
            "say" => {
                tell(AgentEvent::MessageDone { message_id: id, text: text() });
                think(300);
                continue;
            }
            "stands" => {
                think(rest.parse().unwrap_or(1_000));
                continue;
            }
            _ => {}
        }
        let through = what == "more";
        let (tool, given) =
            if through { rest.split_once(' ').unwrap_or((rest, "{}")) } else { (what, rest) };
        let given: serde_json::Value = match serde_json::from_str(given) {
            Ok(given) => given,
            Err(err) => {
                eprintln!("{tool}: {err}");
                continue;
            }
        };
        let (title, input) = match through {
            true => ("more_tools", serde_json::json!({ "name": tool, "arguments": given })),
            false => (tool, given.clone()),
        };
        tell(AgentEvent::ToolStart {
            tool_call_id: id.clone(),
            kind: ToolKind::Mcp,
            title: format!("bhippi: {title}"),
            input: Some(input.to_string()),
        });
        let answer = tools.call(caller, tool, &given);
        let Some(answer) = answer else {
            eprintln!("there is no {tool}");
            continue;
        };
        let part = |part: &serde_json::Value| match part["text"].as_str() {
            Some(text) => text.to_string(),
            None => bhippi_adapters::tool_images::image_text(part),
        };
        let output: Vec<String> = answer.content.iter().map(part).collect();
        tell(AgentEvent::ToolEnd {
            tool_call_id: id,
            ok: !answer.is_error,
            output: Some(output.join("\n")),
        });
        think(500);
    }
    tell(AgentEvent::Status { status: ChatStatus::Done });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The small video is one that can be made: every command in it is right.
    #[test]
    fn the_small_video_can_be_made() {
        struct Films;
        impl bhippi_video::World for Films {
            fn file(&self, path: &str) -> Result<(String, bhippi_video::Facts), String> {
                let sound = path.ends_with(".m4a");
                let picture = (!sound).then_some([96, 64]);
                let seconds = Some(2.0);
                Ok((path.into(), bhippi_video::Facts { seconds, picture, sound: true }))
            }
        }
        let video = std::sync::Arc::new(bhippi_video::Video::default());
        let done = bhippi_video::run(&video, &Films, SMALL).map_err(|e| (e.location, e.message));
        let video = done.unwrap().video;
        assert_eq!((video.comps.len(), video.main.notes.len()), (1, 1));
    }
}
