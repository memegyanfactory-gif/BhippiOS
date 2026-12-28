//! Several at work on one video. Commands of somebody who read it a while ago
//! must not change over another one's head what that one has just made of a
//! clip.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Arc;

use crate::commands::{self, Done, World};
use crate::doc::{Facts, Id, Video};
use crate::history::{History, StepId, Who};
use crate::outline;

/// The clips that were there before and that these commands name: those they
/// changed, moved or took away. What only made room for them is not among
/// them.
pub fn touches(was: &Video, done: &Done) -> Vec<Id> {
    let there: HashSet<&Id> = was.places().flat_map(|(_, p)| p.clips()).map(|c| &c.1.id).collect();
    let mut seen = HashSet::new();
    let said = done.said.iter().flat_map(|s| s.clips.iter().chain(&s.gone));
    said.filter(|id| there.contains(id) && seen.insert(*id)).cloned().collect()
}

/// Of these clips, those that somebody else has changed since `me` knew the
/// video, which was at step `knows`; and who that was.
pub fn changed_since(h: &mut History, knows: StepId, clips: &[Id], me: &str) -> Vec<(Id, Who)> {
    if clips.is_empty() || h.head() == knows {
        return Vec::new();
    }
    let Some(then) = h.at(knows) else { return Vec::new() };
    let now = h.video().clone();
    let other = |id: &Id| {
        let (was, is) = (then.clip(id), now.clip(id));
        // One that came since then was found by reading.
        let same = was.is_none_or(|(p, c)| is.is_some_and(|(q, d)| p == q && **c == **d));
        if same {
            return None;
        }
        let steps = h.path().take_while(|s| s.id != knows);
        let last = steps.into_iter().find(|s| s.clips.contains(id))?;
        (&*last.who.key != me).then(|| (id.clone(), last.who.clone()))
    };
    clips.iter().filter_map(other).collect()
}

/// So many steps and clips of others are named before the rest is counted.
const NAMED: usize = 8;

/// The one who did something, as an agent is told of them.
pub fn called(who: &Who) -> &str {
    match &*who.key {
        "you" => "The user",
        "text" => "Somebody in the file itself",
        _ => &who.name,
    }
}

/// What others did since `me` knew the video, which was at step `knows`, and
/// how the clips are now that they changed. None: nothing.
pub fn news(h: &mut History, knows: StepId, me: &str) -> Option<String> {
    if h.head() == knows {
        return None;
    }
    if !h.path().any(|s| s.id == knows) {
        let head = h.head();
        return Some(format!(
            "Another version of the video is open now, step {head}. Read it again before you go on."
        ));
    }
    let steps: Vec<_> = h.path().take_while(|s| s.id != knows).collect();
    let others: Vec<_> = steps.into_iter().filter(|s| *s.who.key != *me).collect();
    if others.is_empty() {
        return None;
    }
    let mut out = String::from("Others changed it since you last looked:\n");
    for s in others.iter().rev().take(NAMED) {
        let _ = writeln!(out, "  step {} {}: {}", s.id, called(&s.who), s.label);
    }
    if others.len() > NAMED {
        let _ = writeln!(out, "  and {} more steps", others.len() - NAMED);
    }
    let mut seen = HashSet::new();
    let clips = others.iter().rev().flat_map(|s| s.clips.iter());
    let clips: Vec<&Id> = clips.filter(|id| seen.insert(*id)).collect();
    let video = h.video();
    let lines: Vec<String> = clips.iter().filter_map(|id| outline::clip(video, id)).collect();
    if !lines.is_empty() {
        out.push_str("How those clips are now:\n");
        for line in lines.iter().take(NAMED) {
            let _ = writeln!(out, "  {line}");
        }
        if lines.len() > NAMED {
            let _ = writeln!(out, "  and {} more", lines.len() - NAMED);
        }
    }
    Some(out)
}

struct Asks<'a> {
    world: &'a dyn World,
    there: &'a dyn Fn(&str) -> bool,
    asked: RefCell<Vec<String>>,
}

impl World for Asks<'_> {
    fn playhead(&self) -> i64 {
        self.world.playhead()
    }

    fn selection(&self) -> Vec<Id> {
        self.world.selection()
    }

    fn open(&self) -> Option<Id> {
        self.world.open()
    }

    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        self.world.file(path).or_else(|why| {
            if !(self.there)(path) {
                return Err(why);
            }
            let mut asked = self.asked.borrow_mut();
            if !asked.iter().any(|a| a == path) {
                asked.push(path.into());
            }
            // Something of everything, so that as many commands as possible
            // go on and say what else they need.
            let facts = Facts { seconds: Some(36_000.0), picture: Some([1920, 1080]), sound: true };
            Ok((path.into(), facts))
        })
    }

    fn text(&self, path: &str) -> Result<String, String> {
        self.world.text(path)
    }
}

/// The files these commands would use of which the world knows nothing yet,
/// although they are `there`. Once they are known this is asked again: with
/// what is really in them the commands may go on to others.
pub fn files_to_know(
    video: &Arc<Video>,
    world: &dyn World,
    there: &dyn Fn(&str) -> bool,
    text: &str,
) -> Vec<String> {
    let asks = Asks { world, there, asked: RefCell::default() };
    // What is wrong with them they say when they are really done.
    let _ = commands::run(video, &asks, text);
    asks.asked.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::NoWorld;

    fn history() -> History {
        let mut h = History::new(Video::default(), 0);
        let add = "clip_add text=\"one|two|three\" length=2s";
        h.run(&Who::you(), &NoWorld, add, None, 1).unwrap();
        h
    }

    fn agent() -> Who {
        Who::new("chat-3", "Venus")
    }

    fn names(all: &[(Id, Who)]) -> Vec<(&str, &str)> {
        all.iter().map(|(id, who)| (&**id, &*who.name)).collect()
    }

    fn ids(h: &History) -> Vec<Id> {
        h.video().main.clips().map(|(_, c)| c.id.clone()).collect()
    }

    #[test]
    fn what_others_changed_since_is_known() {
        let mut h = history();
        let all = ids(&h);
        let knows = h.head();
        let step = |h: &mut History, who: &Who, text: String| {
            h.run(who, &NoWorld, &text, None, 9_000).unwrap();
        };
        step(&mut h, &Who::you(), format!("clip_set {} size=9", all[1]));
        assert_eq!(names(&changed_since(&mut h, knows, &all, "chat-3")), [(&*all[1], "You")]);
        // Not for the one who did it, and not when it was seen.
        assert_eq!(changed_since(&mut h, knows, &all, "you"), []);
        let head = h.head();
        assert_eq!(changed_since(&mut h, head, &all, "chat-3"), []);
        // Nor when the agent has worked on it itself after that.
        step(&mut h, &agent(), format!("clip_set {} opacity=0.5", all[1]));
        assert_eq!(changed_since(&mut h, knows, &all, "chat-3"), []);
        assert_eq!(names(&changed_since(&mut h, knows, &all, "you")), [(&*all[1], "Venus")]);
        // One that is gone is another one too.
        step(&mut h, &Who::you(), format!("clip_remove {}", all[2]));
        assert_eq!(names(&changed_since(&mut h, knows, &all, "chat-3")), [(&*all[2], "You")]);
    }

    #[test]
    fn an_agent_hears_what_others_did_and_nothing_of_itself() {
        let mut h = history();
        let all = ids(&h);
        let knows = h.head();
        assert_eq!(news(&mut h, knows, "chat-3"), None);
        h.run(&agent(), &NoWorld, "clip_add text=mine", None, 9_000).unwrap();
        assert_eq!(news(&mut h, knows, "chat-3"), None);
        let text = format!("clip_set {} size=9", all[1]);
        h.run(&Who::you(), &NoWorld, &text, None, 19_000).unwrap();
        let said = news(&mut h, knows, "chat-3").unwrap();
        assert!(said.contains("The user: ") && !said.contains("Venus"), "{said}");
        assert!(said.contains(&format!("2s {}", all[1])) && said.contains("size=9"), "{said}");
        // Somebody went back to where it was before this one looked.
        let first = h.path().last().unwrap().id;
        h.go(first).unwrap();
        assert!(news(&mut h, knows, "chat-3").unwrap().starts_with("Another version"));
    }

    #[test]
    fn commands_touch_what_they_name() {
        let h = history();
        let all = ids(&h);
        let run = |text: &str| commands::run(h.video(), &NoWorld, text).unwrap();
        let done = run(&format!(
            "clip_set {} size=9\nclip_set {} opacity=0.4\nclip_remove {}\nclip_add text=new",
            all[0], all[0], all[1]
        ));
        assert_eq!(touches(h.video(), &done), [all[0].clone(), all[1].clone()]);
    }

    #[test]
    fn files_are_asked_for_before_they_are_used() {
        struct Knows(Vec<&'static str>);
        impl World for Knows {
            fn file(&self, path: &str) -> Result<(String, Facts), String> {
                let short = Facts { seconds: Some(3.0), picture: Some([96, 64]), sound: false };
                let known = self.0.contains(&path).then(|| (path.into(), short));
                known.ok_or(format!("{path} was not looked at yet"))
            }
        }
        let video = Arc::new(Video::default());
        let there = |path: &str| path != "gone.mp4";
        let ask = |knows, text: &str| files_to_know(&video, &Knows(knows), &there, text).join(" ");
        let two = "clip_add source=[a.mp4, b.mp4]\nsource_add file=c.wav\nclip_add source=a.mp4";
        assert_eq!(ask(vec![], two), "a.mp4 b.mp4 c.wav");
        assert_eq!(ask(vec!["b.mp4"], two), "a.mp4 c.wav");
        assert_eq!(ask(vec!["a.mp4", "b.mp4", "c.wav"], two), "");
        // It stops where something is wrong, and is asked again after that.
        assert_eq!(ask(vec![], "clip_add source=gone.mp4\nclip_add source=a.mp4"), "");
        assert_eq!(ask(vec![], "clip_add text=hello"), "");
    }
}
