//! What an agent does to a video, in the chat's words: "Edit `Dusk Camp`
//! +10 −5", "Look at `0:04, 0:12`", "Check `Dusk Camp`".
//!
//! The names of the tools come in several forms ([`server_tool`]). What came
//! out is read from the line with which every answer about one video begins:
//! `videos/Dusk Camp.video.json, step 2: 3 commands done (+10 -5).`
//!
//! Pure data: no GPUI.

use bhippi_protocol::ToolKind;
use serde_json::{Map, Value};

use crate::file_cards::{FileAction, FileCard};
use crate::steps::{DetailLine, MAX_SUBJECT, StepLabel, one_line, server_tool};
use crate::transcript::{ToolCall, ToolState};

/// What a chat knows of the videos it stands beside: the one that is open on
/// its timeline, and where the playhead is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Beside {
    pub name: Option<String>,
    /// As it is said: `0:14`.
    pub at: Option<String>,
}

/// One suggestion of the `/` menu where videos are made. What is sent is a
/// plain message, as the user could have written it: how it is done is the
/// agent's own choice.
#[derive(Debug, PartialEq, Eq)]
pub struct Ask {
    pub name: &'static str,
    pub hint: Option<&'static str>,
    pub about: &'static str,
    pub also: &'static [&'static str],
}

/// The one that opens the window for exports and asks nobody.
pub const EXPORT: &str = "export-video";

pub const ASKS: &[Ask] = &[
    Ask {
        name: "first-cut",
        hint: Some("[what about]"),
        about: "A first cut from the footage in this project",
        also: &["trailer"],
    },
    Ask {
        name: "shape",
        hint: Some("[9:16]"),
        about: "Another shape, with everything that matters in view",
        also: &["reframe"],
    },
    Ask { name: "looks", hint: None, about: "Four looks side by side", also: &[] },
    Ask {
        name: "subtitles",
        hint: Some("[style]"),
        about: "Subtitles for everything that is said",
        also: &["captions"],
    },
    Ask { name: "check-video", hint: None, about: "Gaps, reading speed, edges, sound", also: &[] },
    Ask { name: EXPORT, hint: None, about: "Save it in any shape and size", also: &[] },
];

impl Ask {
    /// The message, about the video that is open. None: nobody is asked.
    pub fn words(&self, video: Option<&str>, more: &str) -> Option<String> {
        let video = video.map_or("the video".to_string(), |name| format!("\"{name}\""));
        let more = more.trim();
        Some(match self.name {
            "first-cut" if more.is_empty() => "Make a first cut from the footage in this project. \
                 Choose the best parts, and a length that suits them."
                .into(),
            "first-cut" => format!("Make a first cut from the footage in this project: {more}"),
            "shape" => format!(
                "Make a copy of {video} in {}, and place every shot so that what matters stays \
                 in the picture.",
                if more.is_empty() { "9:16" } else { more }
            ),
            "looks" => format!(
                "Show me four looks for {video} side by side, at the moment I have open. \
                 Keep none of them before I choose."
            ),
            "subtitles" if more.is_empty() => {
                format!("Give {video} subtitles for everything that is said.")
            }
            "subtitles" => {
                format!("Give {video} subtitles for everything that is said, in this style: {more}")
            }
            "check-video" => format!(
                "Check {video}: gaps, reading speed, what is cut off at the edges, and the sound. \
                 Tell me what you find before you change anything."
            ),
            _ => return None,
        })
    }
}

/// What the text file of a video ends with.
const SUFFIX: &str = ".video.json";
/// So many names before "and 3 more".
const NAMED: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    Status,
    Find,
    Run,
    Read,
    Look,
    Check,
    Docs,
    Build,
    Hear,
    Try,
    Export,
}

/// How a step counts in the line that sums several up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counts {
    /// It looked at the video or listened to it.
    Look,
    /// It had it checked.
    Check,
    /// It read its text.
    Read,
    /// It went through the footage.
    Find,
    /// Anything else.
    Other,
}

/// One use of a video tool, and what it was given.
struct Call {
    does: Does,
    given: Map<String, Value>,
}

impl Call {
    fn of(tool: &ToolCall) -> Option<Self> {
        if !matches!(tool.kind, ToolKind::Mcp | ToolKind::Other) {
            return None;
        }
        let (name, given) = server_tool(&tool.title, tool.input.as_deref())?;
        Some(Self { does: does(&name)?, given })
    }

    fn has(&self, key: &str) -> bool {
        self.given.get(key).is_some_and(|v| !v.is_null() && *v != Value::Bool(false))
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.given.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())
    }

    /// One text or several, each on one line.
    fn texts(&self, key: &str) -> Vec<String> {
        match self.given.get(key) {
            Some(Value::String(one)) if !one.trim().is_empty() => vec![one_line(one, MAX_SUBJECT)],
            Some(Value::Array(all)) => {
                all.iter().filter_map(Value::as_str).map(|t| one_line(t, MAX_SUBJECT)).collect()
            }
            Some(Value::Number(n)) => vec![n.to_string()],
            _ => Vec::new(),
        }
    }

    /// The video it is about, as people call it, when that is known already.
    fn video(&self, head: Option<&Head<'_>>) -> Option<String> {
        let named = || self.text("video").or(self.text("new")).or(self.text("name"));
        head.map(|h| h.file).or_else(named).map(called)
    }
}

fn does(name: &str) -> Option<Does> {
    Some(match name {
        "video_status" => Does::Status,
        "video_find" => Does::Find,
        "video_run" => Does::Run,
        "video_read" => Does::Read,
        "video_look" => Does::Look,
        "video_check" => Does::Check,
        "video_docs" => Does::Docs,
        "video_build" => Does::Build,
        "video_hear" => Does::Hear,
        "video_try" => Does::Try,
        "video_export" => Does::Export,
        _ => return None,
    })
}

/// Whether this title is one of the video tools.
pub fn is_tool(title: &str, input: Option<&str>) -> bool {
    server_tool(title, input).is_some_and(|(name, _)| does(&name).is_some())
}

/// "Dusk Camp" of `videos/Dusk Camp.video.json`.
fn called(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(SUFFIX).unwrap_or(name).to_string()
}

/// `lake.mp4, canoe.mp4 and 3 more`.
fn few(all: &[String]) -> String {
    let names: Vec<&str> =
        all.iter().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p)).take(NAMED).collect();
    match all.len().saturating_sub(NAMED) {
        0 => names.join(", "),
        more => format!("{} and {more} more", names.join(", ")),
    }
}

/// What the first line of an answer about one video says.
#[derive(Debug, PartialEq, Eq)]
struct Head<'a> {
    file: &'a str,
    /// What follows the step's number.
    rest: &'a str,
    /// Lines of its text that are new and gone, when it was changed.
    lines: Option<(usize, usize)>,
}

fn head(answer: &str) -> Option<Head<'_>> {
    answer.lines().find_map(|line| {
        let (file, rest) = line.split_once(", step ")?;
        file.ends_with(SUFFIX).then_some(())?;
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = rest.strip_prefix(':').unwrap_or(rest).trim();
        Some(Head { file, rest, lines: lines(rest) })
    })
}

/// `(+10 -5)`.
fn lines(text: &str) -> Option<(usize, usize)> {
    text.match_indices("(+").find_map(|(at, _)| {
        let (both, _) = text[at + 2..].split_once(')')?;
        let (new, gone) = both.split_once(" -")?;
        Some((new.parse().ok()?, gone.parse().ok()?))
    })
}

/// Whether this step used one of the video tools.
pub fn is_step(tool: &ToolCall) -> bool {
    Call::of(tool).is_some()
}

/// What the step is called. None: it is none of the video tools.
pub fn label(tool: &ToolCall) -> Option<StepLabel> {
    let call = Call::of(tool)?;
    let head = head(&tool.output);
    let video = call.video(head.as_ref());
    let with = |verb: &str, what: String| StepLabel::with(verb, what);
    // "Edit `Dusk Camp`", or "Edit the video" while nobody knows which.
    let about = |verb: &str| match &video {
        Some(name) => with(verb, name.clone()),
        None => StepLabel::text(format!("{verb} the video")),
    };
    let mut label = match call.does {
        Does::Status => match &video {
            Some(_) => about("Look over"),
            None => StepLabel::text("Look over the videos"),
        },
        Does::Find if call.has("query") => {
            with("Search the footage for", call.texts("query").join(", "))
        }
        Does::Find if call.has("describe") => match call.texts("describe").len() {
            1 => StepLabel::text("Describe a shot"),
            n => StepLabel::text(format!("Describe {n} shots")),
        },
        Does::Find if call.has("file") => with("Look through", few(&call.texts("file"))),
        Does::Find => StepLabel::text("Look through the footage"),
        Does::Run if call.has("undo") => about("Take back a step in"),
        Does::Run if call.has("dry_run") => about("Try out a change of"),
        Does::Run if call.has("new") => about("Begin"),
        Does::Run => about("Edit"),
        Does::Read if call.has("since") => about("Read what changed in"),
        Does::Read => about("Read"),
        Does::Look => match call.text("what") {
            _ if call.has("beside") => with("Compare with", few(&call.texts("beside"))),
            Some("notes") => about("Look at the notes in"),
            Some("cuts") => about("Look at the cuts of"),
            Some("movement") => about("Look at the movement in"),
            Some("before") => about("Compare before and after in"),
            _ if call.has("at") => with("Look at", few(&call.texts("at"))),
            _ => about("Look at"),
        },
        Does::Check if call.has("fix") => about("Check and mend"),
        Does::Check => about("Check"),
        Does::Docs => match few(&call.texts("topic")) {
            topic if topic.is_empty() => StepLabel::text("Read up on video editing"),
            topic => with("Read up on", topic),
        },
        Does::Build => about("Make a first cut of"),
        Does::Hear => about("Listen to"),
        Does::Try if call.has("keep") => {
            with("Keep", format!("version {}", call.texts("keep").join(", ")))
        }
        Does::Try => match call.texts("versions").len() {
            0 | 1 => about("Try a version of"),
            n => StepLabel::text(format!("Try {n} versions side by side")),
        },
        Does::Export => match few(&call.texts("sizes")) {
            sizes if sizes.is_empty() => about("Export"),
            sizes => {
                let what = format!("{} {sizes}", video.unwrap_or_default());
                with("Export", what.trim().to_string())
            }
        },
    };
    label.counts = head.as_ref().and_then(|h| h.lines);
    if tool.state == ToolState::Ok && call.does == Does::Check {
        label.found = head.and_then(|h| found(h.rest));
    }
    Some(label)
}

/// What a check found, in two or three words, and whether all is well.
fn found(rest: &str) -> Option<(bool, String)> {
    if rest.starts_with("nothing wrong") {
        return Some((true, "Nothing wrong".into()));
    }
    let count: usize = rest.split_whitespace().next()?.parse().ok()?;
    Some((false, format!("{count} to look at")))
}

/// The card of the video this step changed: its lines are counted, and a
/// click opens it on its timeline.
pub fn edited(tool: &ToolCall) -> Option<FileCard> {
    let call = Call::of(tool).filter(|_| tool.state == ToolState::Ok)?;
    let begun = matches!(call.does, Does::Build) || call.has("new");
    let action = if begun { FileAction::Created } else { FileAction::Edited };
    let card = |path: &str, counts| FileCard {
        path: path.to_string(),
        action,
        counts,
        lines: Vec::new(),
        proposed: false,
    };
    if let Some(head) = head(&tool.output) {
        return head.lines.map(|lines| card(head.file, Some(lines)));
    }
    // One that is still empty has no step yet.
    let line = tool.output.lines().find_map(|l| l.strip_prefix("Begun: "))?;
    let end = line.find(SUFFIX)? + SUFFIX.len();
    Some(card(&line[..end], None))
}

/// The files that an export made, as its answer names them.
pub fn exported(tool: &ToolCall) -> Vec<String> {
    let done = Call::of(tool)
        .filter(|call| call.does == Does::Export && tool.state == ToolState::Ok)
        .map(|_| tool.output.lines().filter_map(|l| l.trim().split_once(": ready, ")));
    done.into_iter().flatten().map(|(path, _)| path.to_string()).collect()
}

/// The cards of all files a step made or changed.
pub fn cards(tool: &ToolCall) -> Vec<FileCard> {
    let made = exported(tool).into_iter().map(|path| FileCard {
        path,
        action: FileAction::Created,
        counts: None,
        lines: Vec::new(),
        proposed: false,
    });
    edited(tool).into_iter().chain(made).collect()
}

/// The video's name for the line that sums several steps up.
pub fn name_of(card: &FileCard) -> String {
    called(card.name())
}

/// How the step counts, when it changed nothing.
pub fn counts_as(tool: &ToolCall) -> Option<Counts> {
    Some(match Call::of(tool)?.does {
        Does::Look | Does::Hear => Counts::Look,
        Does::Check => Counts::Check,
        Does::Read => Counts::Read,
        Does::Find => Counts::Find,
        _ => Counts::Other,
    })
}

/// The video the step was about, when that is known.
pub fn about(tool: &ToolCall) -> Option<String> {
    Call::of(tool)?.video(head(&tool.output).as_ref())
}

/// What it was given, as somebody would read it: the commands themselves,
/// one a line, and not the package they came in.
pub fn input(tool: &ToolCall) -> Option<(&'static str, Vec<DetailLine>)> {
    let call = Call::of(tool)?;
    let plain = |text: &str| -> Vec<DetailLine> {
        text.trim().lines().map(|l| DetailLine::Plain(l.to_owned())).collect()
    };
    match call.does {
        Does::Run => Some(("Commands", plain(call.text("commands")?))),
        Does::Try => {
            let versions = call.given.get("versions")?.as_array()?;
            let mut out = Vec::new();
            for (n, text) in versions.iter().filter_map(Value::as_str).enumerate() {
                out.push(DetailLine::Meta(format!("Version {}", n + 1)));
                out.extend(plain(text));
            }
            (!out.is_empty()).then_some(("Versions", out))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::summarize;
    use crate::steps::{running_text, step_input, step_label};

    fn call(title: &str, input: &str, answer: &str) -> ToolCall {
        ToolCall {
            tool_call_id: title.into(),
            kind: ToolKind::Mcp,
            title: title.into(),
            input: Some(input.into()),
            output: answer.into(),
            state: ToolState::Ok,
        }
    }

    const DONE: &str =
        "videos/Dusk Camp.video.json, step 2: 3 commands done (+10 -5).\n  1. Added: lake-1";

    #[test]
    fn an_edit_shows_its_lines_whoever_did_it() {
        // Claude and Codex, the raw name, ACP's forms, and through more_tools.
        for title in [
            "bhippi: video_run",
            "mcp__bhippi__video_run",
            "bhippi/video_run (MCP)",
            "video_run (bhippi MCP Server)",
        ] {
            let label = step_label(&call(title, r#"{"commands":"clip_add"}"#, DONE));
            assert_eq!(label.plain(), "Edit Dusk Camp", "{title}");
            assert_eq!(label.counts, Some((10, 5)), "{title}");
        }
        let through = r#"{"name":"video_build","arguments":{"name":"Trip","shots":["a.mp4"]}}"#;
        let built = "videos/Trip.video.json, step 1: a first cut, 0:18 long (+24 -0). These";
        let built = call("bhippi: more_tools", through, built);
        assert_eq!(step_label(&built).plain(), "Make a first cut of Trip");
        let card = edited(&built).unwrap();
        assert_eq!((card.name(), card.action), ("Trip.video.json", FileAction::Created));
        assert_eq!(card.counts, Some((24, 0)));
    }

    #[test]
    fn what_it_does_is_said_while_it_runs() {
        let runs = |tool: &str, input: &str| {
            let mut call = call(&format!("bhippi: {tool}"), input, "");
            call.state = ToolState::Running;
            running_text(&call)
        };
        assert_eq!(runs("video_run", r#"{"commands":"x"}"#), "Editing the video");
        assert_eq!(runs("video_run", r#"{"video":"Dusk Camp"}"#), "Editing Dusk Camp");
        assert_eq!(runs("video_look", r#"{"at":["0:04","s2"]}"#), "Looking at 0:04, s2");
        assert_eq!(runs("video_look", r#"{"what":"cuts"}"#), "Looking at the cuts of the video");
        assert_eq!(runs("video_hear", "{}"), "Listening to the video");
        assert_eq!(runs("video_check", r#"{"fix":true}"#), "Checking and mending the video");
        assert_eq!(runs("video_docs", r#"{"topic":"pacing"}"#), "Reading up on pacing");
        assert_eq!(runs("video_build", r#"{"name":"Trip"}"#), "Making a first cut of Trip");
        assert_eq!(
            runs("video_try", r#"{"versions":["a","b"]}"#),
            "Trying 2 versions side by side"
        );
        assert_eq!(
            runs("video_find", r#"{"file":["media/a.mp4","media/b.mp4","c.mp4","d.mp4"]}"#),
            "Looking through a.mp4, b.mp4, c.mp4 and 1 more"
        );
        assert_eq!(
            runs("video_export", r#"{"video":"Trip","sizes":["16:9","9:16"]}"#),
            "Exporting Trip 16:9, 9:16"
        );
        assert_eq!(runs("video_status", "{}"), "Looking over the videos");
    }

    #[test]
    fn a_check_says_what_it_found() {
        let check = |rest: &str| {
            let said = format!("Others changed it.\nvideos/Trip.video.json, step 7: {rest}");
            step_label(&call("bhippi: video_check", "{}", &said)).found
        };
        assert_eq!(check("nothing wrong."), Some((true, "Nothing wrong".into())));
        let two = check("2 things look wrong. What is meant so can stay.");
        assert_eq!(two, Some((false, "2 to look at".into())));
        assert_eq!(check("0:04"), None);
    }

    #[test]
    fn steps_are_summed_up() {
        let look = call("bhippi: video_look", "{}", "videos/Dusk Camp.video.json, step 2");
        let steps = [
            call("bhippi: video_run", "{}", DONE),
            look.clone(),
            call("bhippi: video_run", "{}", DONE),
            look,
            call("bhippi: video_check", "{}", "videos/Dusk Camp.video.json, step 3: nothing"),
            call("bhippi: video_docs", "{}", "Pages"),
        ];
        assert_eq!(
            summarize(&steps).text(),
            "Edited Dusk Camp +20 \u{2212}10, looked twice, checked it, used 1 tool"
        );
        // One that was not edited is called by its name once.
        let look_again = |tool: &ToolCall| ToolCall { state: ToolState::Running, ..tool.clone() };
        let find = call("bhippi: video_find", "{}", "8 files");
        let check = steps[4].clone();
        assert_eq!(
            summarize(&[find, steps[1].clone(), steps[1].clone(), check.clone()]).text(),
            "Looked through the footage, looked at Dusk Camp twice, checked it"
        );
        assert_eq!(summarize(&[check]).text(), "Checked Dusk Camp");
        assert_eq!(summarize(&[look_again(&steps[1])]).text(), "Looking at Dusk Camp");
        let read = call("bhippi: video_read", "{}", "videos/Dusk Camp.video.json, step 2\nclips");
        assert_eq!(summarize(&[read]).text(), "Read Dusk Camp");
    }

    #[test]
    fn a_trial_and_a_failure_change_nothing() {
        let dry = "Nothing was changed. This is what 1 command would do:";
        assert!(edited(&call("bhippi: video_run", r#"{"dry_run":true}"#, dry)).is_none());
        let mut bad = call("bhippi: video_run", "{}", DONE);
        bad.state = ToolState::Failed;
        assert!(edited(&bad).is_none());
        let begun = "Begun: videos/New one.video.json. It is empty: 1920x1080, 30 fps.";
        let card = edited(&call("bhippi: video_run", r#"{"new":"New one"}"#, begun)).unwrap();
        assert_eq!((name_of(&card), card.counts), ("New one".to_string(), None));
        // Neither other tools nor a program that is only called so.
        assert!(!is_step(&call("bhippi: video_frames", "{}", "")));
        let mut shell = call("video_run", "{}", DONE);
        shell.kind = ToolKind::Bash;
        assert!(!is_step(&shell));
    }

    #[test]
    fn files_of_an_export_are_shown() {
        let said = "Exported:\n  videos/exports/Dusk Camp 16x9.mp4: ready, 1920x1080, 29.1 MB\n  \
                    videos/exports/Dusk Camp 9x16.mp4: failed. The disk is full.";
        let export = call("bhippi: video_export", r#"{"sizes":["16:9","9:16"]}"#, said);
        assert_eq!(exported(&export), ["videos/exports/Dusk Camp 16x9.mp4"]);
        let [card] = &cards(&export)[..] else { panic!("one card") };
        assert_eq!((card.name(), card.action), ("Dusk Camp 16x9.mp4", FileAction::Created));
        // The list of a later look makes none.
        assert!(exported(&call("bhippi: video_status", "{}", said)).is_empty());
    }

    #[test]
    fn a_suggestion_is_a_plain_message() {
        let words = |name: &str, video, more: &str| {
            ASKS.iter().find(|ask| ask.name == name).unwrap().words(video, more)
        };
        let shape = words("shape", Some("Dusk Camp"), "").unwrap();
        assert!(shape.starts_with("Make a copy of \"Dusk Camp\" in 9:16, and place every shot"));
        assert!(
            words("shape", None, " 4:5 ").unwrap().starts_with("Make a copy of the video in 4:5,")
        );
        assert!(words("first-cut", None, "30 s, calm").unwrap().ends_with("project: 30 s, calm"));
        assert_eq!(words(EXPORT, Some("Dusk Camp"), ""), None);
        for ask in ASKS.iter().filter(|ask| ask.name != EXPORT) {
            let text = ask.words(None, "").unwrap();
            assert!(!text.contains("  ") && !text.contains('\n'), "{text}");
        }
    }

    #[test]
    fn commands_are_read_as_commands() {
        let given = r#"{"commands":"clip_add source=a.mp4\ntitle_add \"DUSK\"","look":false}"#;
        let (what, lines) = step_input(&call("bhippi: video_run", given, DONE)).unwrap();
        assert_eq!(what, "Commands");
        assert_eq!(lines[1], DetailLine::Plain("title_add \"DUSK\"".into()));
        let given = r#"{"versions":["clip_set a look=teal","clip_set a look=mono"]}"#;
        let (_, lines) = step_input(&call("bhippi: video_try", given, "")).unwrap();
        assert_eq!(lines[2], DetailLine::Meta("Version 2".into()));
    }
}
