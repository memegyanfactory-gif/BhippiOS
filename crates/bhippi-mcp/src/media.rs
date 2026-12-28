//! The picture, film and sound tools of `bhippi-media` for every chat (media
//! plan M10): the same for each provider, and all of them a choice. None is
//! listed at first; `more_tools` reaches them, and a chat that has used one
//! gets its family listed from the next session on.
//!
//! Files: what the chat may use anyway. Its folder and what is attached to
//! it; with Bypass the whole computer; in Plan mode nothing is written.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bhippi_core::ChatHub;
use bhippi_media::{Answer, Place, Problem, TOOLS, files};
use bhippi_protocol::PermissionMode;
use serde_json::{Value, json};

use crate::ChatOps;
use crate::rpc::{Caller, ToolOutput, ToolSet, tool_def};

/// Where a chat may look and write; `None` when it is not known.
pub type PlaceOf = Arc<dyn Fn(&str) -> Option<Place> + Send + Sync>;
/// Whether the chat's model can see pictures.
pub type Sees = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub struct MediaTools {
    place: PlaceOf,
    sees: Sees,
}

impl MediaTools {
    pub fn new(place: PlaceOf) -> Self {
        Self { place, sees: Arc::new(|_| true) }
    }

    /// The tools over the app's chats: each one's own folder, attachments,
    /// mode and model, asked anew at every call.
    pub fn for_chats(hub: ChatHub, ops: Arc<dyn ChatOps>) -> Self {
        let models = hub.clone();
        Self::new(Arc::new(move |chat: &str| {
            let mode = hub.chat(chat).ok()?.mode;
            Some(Place {
                folder: ops.chat_folder(chat)?,
                attached: ops.video_attachments(chat),
                open: mode == PermissionMode::FullAuto,
                look_only: mode == PermissionMode::Plan,
            })
        }))
        .with_vision(Arc::new(move |chat: &str| models.chat_has_vision(chat)))
    }

    /// Answers for a model that sees no pictures leave them out.
    pub fn with_vision(mut self, sees: Sees) -> Self {
        self.sees = sees;
        self
    }
}

/// The family a tool is listed with, once a chat has used one of it. The
/// guide belongs to none: reading it is not using a tool.
pub fn family(tool: &str) -> Option<&'static str> {
    TOOLS.iter().find(|t| t.name == tool).map(|t| t.family).filter(|f| !f.is_empty())
}

/// Every tool as `tools/list` gives it.
pub fn definitions() -> Vec<Value> {
    let one = |t: &bhippi_media::Tool| {
        let mut schema = t.schema();
        let need: Vec<&str> = t.params.iter().filter(|p| p.must).map(|p| p.name).collect();
        tool_def(t.name, t.about, schema["properties"].take(), &need)
    };
    TOOLS.iter().map(one).collect()
}

/// What was found, as content blocks: the numbers, then each picture with
/// its caption in front.
pub fn output(answer: &Answer, sees: bool) -> ToolOutput {
    let mut facts = answer.facts.clone();
    if !sees && !answer.shown.is_empty() {
        let note = "Not sent, as this model cannot see pictures. The numbers hold what was found.";
        facts.insert("pictures".into(), note.into());
    }
    let mut text = vec![];
    if !answer.words.is_empty() {
        text.push(answer.words.clone());
    }
    if !facts.is_empty() {
        text.push(Value::Object(facts).to_string());
    }
    let mut out = ToolOutput::text(text.join("\n"));
    // Some providers refuse a text without a letter.
    if text.is_empty() && sees && !answer.shown.is_empty() {
        out.content.clear();
    }
    for shown in answer.shown.iter().filter(|_| sees) {
        match files::sent(&shown.pic) {
            Ok((bytes, kind)) => {
                out.content.push(json!({ "type": "text", "text": shown.caption }));
                out.content.push(
                    json!({ "type": "image", "data": STANDARD.encode(bytes), "mimeType": kind }),
                );
            }
            Err(e) => out.content.push(json!({ "type": "text", "text": refusal(&e) })),
        }
    }
    out
}

/// What went wrong and what to do about it.
pub fn refusal(e: &Problem) -> String {
    json!({ "error": e.code, "message": e.message, "fix": e.fix }).to_string()
}

impl ToolSet for MediaTools {
    fn list(&self, _: &Caller) -> Vec<Value> {
        Vec::new()
    }

    fn unlisted(&self, caller: &Caller) -> Vec<Value> {
        if caller.chat_id.is_some() { definitions() } else { Vec::new() }
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        TOOLS.iter().find(|t| t.name == name)?;
        let chat = caller.chat_id.as_deref()?;
        let Some(place) = (self.place)(chat) else {
            return Some(ToolOutput::error("This chat has no folder to work in."));
        };
        // One bad picture must not end the server's thread without an answer.
        let done = catch_unwind(AssertUnwindSafe(|| bhippi_media::call(name, args, &place)));
        Some(match done {
            Ok(Some(Ok(answer))) => output(&answer, (self.sees)(chat)),
            Ok(Some(Err(e))) => ToolOutput::error(refusal(&e)),
            Ok(None) => return None,
            Err(_) => ToolOutput::error(format!(
                "{name} broke off because of a fault of its own. Your files are as they were. Try \
                 other values or a smaller part, or do it your own way."
            )),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_draw::Pic;

    /// A folder with a picture (a dark square on white) and a server's view
    /// of it.
    fn tools(
        place: impl Fn(Place) -> Place + Send + Sync + 'static,
    ) -> (tempfile::TempDir, MediaTools) {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Pic { w: 60, h: 40, px: vec![[255; 4]; 2400] };
        for y in 10..30 {
            for x in 20..40 {
                p.px[y * 60 + x] = [30, 40, 60, 255];
            }
        }
        std::fs::write(dir.path().join("box.png"), files::png(&p).unwrap()).unwrap();
        let folder = dir.path().to_path_buf();
        (dir, MediaTools::new(Arc::new(move |_| Some(place(Place::new(&folder))))))
    }

    fn chat() -> Caller {
        Caller { chat_id: Some("c1".into()), name: "Mars".into() }
    }

    #[test]
    fn a_picture_comes_with_its_numbers_and_only_for_models_that_see() {
        let (_dir, set) = tools(|p| p);
        let args = json!({ "file": "box.png", "area": [10, 5, 40, 30] });
        let out = set.call(&chat(), "picture_look", &args).unwrap();
        assert!(!out.is_error, "{:?}", out.content[0]);
        assert!(serde_json::from_str::<Value>(out.content[0]["text"].as_str().unwrap()).is_ok());
        let kinds: Vec<&str> = out.content.iter().map(|c| c["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["text", "text", "image"]);
        assert_eq!(out.content[2]["mimeType"], "image/png");
        let sent = STANDARD.decode(out.content[2]["data"].as_str().unwrap()).unwrap();
        assert!(sent.starts_with(b"\x89PNG"));

        let blind = set.with_vision(Arc::new(|_| false));
        let out = blind.call(&chat(), "picture_look", &args).unwrap();
        assert_eq!(out.content.len(), 1);
        assert!(out.content[0]["text"].as_str().unwrap().contains("cannot see pictures"));
    }

    #[test]
    fn plan_mode_looks_but_writes_nothing() {
        let (dir, set) = tools(|p| Place { look_only: true, ..p });
        let look = json!({ "file": "box.png" });
        assert!(!set.call(&chat(), "picture_look", &look).unwrap().is_error);
        let save = json!({ "file": "box.png", "save": "out/view.png" });
        let out = set.call(&chat(), "picture_look", &save).unwrap();
        assert!(out.is_error && out.content[0]["text"].as_str().unwrap().contains("Plan mode"));
        assert!(!dir.path().join("out").exists());
    }

    #[test]
    fn only_the_chats_own_files_unless_it_may_use_the_whole_computer() {
        let other = tempfile::tempdir().unwrap();
        let (dir, set) = tools(|p| p);
        let far = other.path().join("far.png");
        std::fs::copy(dir.path().join("box.png"), &far).unwrap();
        let args = json!({ "file": far.to_str().unwrap() });
        let out = set.call(&chat(), "picture_look", &args).unwrap();
        assert!(out.is_error && out.content[0]["text"].as_str().unwrap().contains("outside"));
        let to = json!({ "file": "box.png", "save": other.path().join("v.png").to_str().unwrap() });
        assert!(set.call(&chat(), "picture_look", &to).unwrap().is_error);
        let seen = far.clone();
        let (_dir, set) = tools(move |p| Place { attached: vec![seen.clone()], ..p });
        assert!(!set.call(&chat(), "picture_look", &args).unwrap().is_error, "attached files");
        let (_dir, set) = tools(|p| Place { open: true, ..p });
        assert!(!set.call(&chat(), "picture_look", &args).unwrap().is_error, "Bypass");
    }

    #[test]
    fn nobody_else_gets_them() {
        let (_dir, set) = tools(|p| p);
        assert!(set.list(&chat()).is_empty(), "nothing is paid for by every chat");
        assert_eq!(set.unlisted(&chat()).len(), TOOLS.len());
        let nobody = Caller::anonymous();
        assert!(set.unlisted(&nobody).is_empty());
        assert!(set.call(&nobody, "picture_look", &json!({ "file": "box.png" })).is_none());
        assert!(set.call(&chat(), "picture_paint", &json!({})).is_none());
    }

    /// What a schema holds that some provider refuses or guesses at: Gemini
    /// and OpenAI-style models want one plain type everywhere, the items of
    /// every list, and no unions or references.
    #[test]
    fn every_tool_suits_every_provider() {
        for d in definitions() {
            let name = d["name"].as_str().unwrap();
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            assert!(name.len() <= 50 && name.chars().all(plain), "{name}");
            // OpenAI-style function descriptions end at 1024 characters.
            assert!(d["description"].as_str().unwrap().len() <= 1024, "{name}: too long");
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
}
