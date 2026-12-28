//! What others do with a video, written down, for trials and pictures: the
//! workshop and the app's demo screens play the file `BHIPPI_SMOKE_OTHERS`,
//! one step at every `wait others` of their scripted hands. Agents take the
//! same way here that real ones take.
//!
//! A line `@venus` begins a step that Venus does, `@*mercury` one of the
//! agent that leads, `@` one that is done by hand. A first line `in <file>`
//! names another video than the one that is shown. The rest are commands, or
//! one word for what else an agent does: `rest`, `works titles`,
//! `looks 120 300`, `listens 0 300`, `checks`, `reads`, `exports`.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use bhippi_film::live::{Does, Order, Which};
use bhippi_video::Who;
use gpui::{App, Entity};

use super::{chat_of, rest, videos, who};
use crate::cut::{Cut, Hands};

/// Each of them is one step.
pub fn steps(text: &str, lead: &str) -> Vec<(Who, String)> {
    let mut all = vec![(Who::you(), String::new())];
    for line in text.lines() {
        let Some(name) = line.strip_prefix('@') else {
            let (_, last) = all.last_mut().expect("there is one");
            last.push_str(line);
            last.push('\n');
            continue;
        };
        let does = match name.trim() {
            "" => Who::you(),
            name if name.starts_with('*') => who(lead, lead, &name[1..]),
            name => who(&name.to_lowercase(), lead, name),
        };
        all.push((does, String::new()));
    }
    all.retain(|(_, text)| !text.trim().is_empty());
    all
}

pub struct Others {
    steps: VecDeque<(Who, String)>,
    /// Videos nobody shows.
    far: Vec<Entity<Cut>>,
    /// An agent waits for its answer.
    doing: Option<Receiver<Result<(), String>>>,
}

impl Others {
    /// Those of the file `BHIPPI_SMOKE_OTHERS`, sent out by this chat.
    pub fn told(lead: &str) -> Self {
        let file = std::env::var("BHIPPI_SMOKE_OTHERS").unwrap_or_default();
        let text = std::fs::read_to_string(file).unwrap_or_default();
        Self { steps: steps(&text, lead).into(), far: Vec::new(), doing: None }
    }

    /// Does the next step. True once it is done, `None` when there is none or
    /// it cannot be done. `videos` is where the files lie that are named.
    pub fn next(
        &mut self,
        shown: Option<Entity<Cut>>,
        videos: &Path,
        copies: &Path,
        cx: &mut App,
    ) -> Option<bool> {
        if let Some(doing) = &self.doing {
            let done = match doing.try_recv() {
                Err(TryRecvError::Empty) => return Some(false),
                done => done.ok()?,
            };
            self.doing = None;
            return done.map_err(|why| println!("{why}")).ok().map(|()| true);
        }
        let (who, step) = self.steps.front()?.clone();
        let named = step.strip_prefix("in ").and_then(|s| s.split_once('\n'));
        let (cut, text) = match named {
            None => (shown?, step.trim()),
            Some((file, text)) => {
                let cut = Cut::open(&videos.join(file.trim()), copies.into(), cx);
                if !self.far.contains(&cut) {
                    self.far.push(cut.clone());
                }
                (cut, text.trim())
            }
        };
        if !cut.read(cx).is_open() {
            return Some(false);
        }
        let done = self.does(&cut, &who, text, cx);
        self.steps.pop_front();
        done
    }

    fn does(&mut self, cut: &Entity<Cut>, who: &Who, text: &str, cx: &mut App) -> Option<bool> {
        let Some(chat) = chat_of(who) else {
            // By hand.
            let done = cut.update(cx, |cut, cx| cut.run(who, &Hands::default(), text, None, cx));
            return done
                .map_err(|why| println!("{} {}", why.location, why.message))
                .ok()
                .map(|_| true);
        };
        let (word, rest_of) = text.split_once(' ').unwrap_or((text, ""));
        let at: Vec<i64> = rest_of.split(' ').filter_map(|n| n.parse().ok()).collect();
        let which = {
            let cut = cut.read(cx);
            Which { file: cut.path().into(), project: cut.base().into() }
        };
        let does = match word {
            "rest" => {
                rest(chat, cx);
                return Some(true);
            }
            "looks" => Some(Does::Looks { comp: None, at }),
            "listens" if at.len() == 2 => {
                Some(Does::Listens { comp: None, from: at[0], to: at[1] })
            }
            "checks" => Some(Does::Checks),
            "reads" => Some(Does::Reads),
            "exports" => Some(Does::Exports),
            _ => None,
        };
        let live = videos(cx);
        if let Some(does) = does {
            live.does(&which, who, does);
            return Some(true);
        }
        // Whoever asks for the rest waits for the window: not in its thread.
        let (tell, doing) = mpsc::channel();
        let (who, text) = (who.clone(), text.to_string());
        thread::spawn(move || {
            let done = match text.strip_prefix("works ") {
                Some(on) => live.works(&which, &who, Some(on)),
                None => live.now(&which, &who, None).and_then(|_| {
                    let order =
                        Order { who, text, knows: None, open: None, dry: false, reach: None };
                    live.run(&which, &order).map(|_| ())
                }),
            };
            let _ = tell.send(done.map_err(|why| format!("{} {}", why.location, why.message)));
        });
        self.doing = Some(doing);
        Some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_done_by_whoever_is_named() {
        let text = "a\n@*Mercury\nb\nc\n@Venus\nin x.video.json\nrest\n@\nd";
        let all = steps(text, "7");
        let said: Vec<_> = all.iter().map(|(w, t)| (&*w.key, &*w.name, &**t)).collect();
        let you = Who::you();
        assert_eq!(
            said,
            vec![
                (&*you.key, &*you.name, "a\n"),
                ("chat-7", "Mercury", "b\nc\n"),
                ("chat-7/venus", "Venus", "in x.video.json\nrest\n"),
                (&*you.key, &*you.name, "d\n"),
            ]
        );
    }
}
