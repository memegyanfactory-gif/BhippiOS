//! A film that is not where it was, or cannot be used (`docs/video-plan.md`
//! §14.8): what is said in the place of its picture, and how it is found
//! again. The project is gone through first; only for what is not there
//! somebody is asked.

use std::path::PathBuf;

use bhippi_ui::icons::Icon;
use bhippi_ui::kit::tooltip;
use bhippi_ui::theme::{SPACE_MD, Theme};
use bhippi_video::doc::Place;
use bhippi_video::{Id, TrackId, Video, What};
use gpui::{
    AnyElement, App, Context, IntoElement, PathPromptOptions, SharedString, div, prelude::*, px,
};

use super::Desk;
use super::picture::card;
use crate::cut::Cut;
use crate::film_view::draw::action;

/// Comps in comps are looked into as deep as this.
const DEEP: usize = 12;

/// The film whose picture the main layer shows at this moment.
fn shown<'a>(video: &'a Video, place: &'a Place, at: f64, deep: usize) -> Option<&'a Id> {
    let main = place.track(TrackId::PICTURE).filter(|t| !t.head.hidden)?;
    let clip = main.hit(at.floor() as i64)?;
    match &clip.what {
        What::Source(id) => Some(id),
        What::Comp(id) if deep > 0 => {
            let inside = clip.source_at(at - clip.at as f64);
            shown(video, &video.comp(id)?.place, inside, deep - 1)
        }
        _ => None,
    }
}

/// "lake.mp4", "lake.mp4 and camp.mp4", "lake.mp4, camp.mp4 and 3 more".
fn names(cut: &Cut, all: &[Id]) -> String {
    let name = |id: &Id| -> String {
        let path = cut.footage(id).and_then(|f| f.path.file_name());
        path.map_or_else(|| id.to_string(), |n| n.to_string_lossy().into_owned())
    };
    match all {
        [] => String::new(),
        [one] => name(one),
        [a, b] => format!("{} and {}", name(a), name(b)),
        [a, b, c] => format!("{}, {} and {}", name(a), name(b), name(c)),
        [a, b, more @ ..] => format!("{}, {} and {} more", name(a), name(b), more.len()),
    }
}

fn files(n: usize) -> String {
    if n == 1 { "1 file".into() } else { format!("{n} files") }
}

/// What the header says of the films, and what a click on it does.
pub(super) struct Said {
    pub short: String,
    pub long: String,
}

impl Desk {
    /// None: all films are there and can be used.
    pub(super) fn films_say(&self, cx: &App) -> Option<Said> {
        let cut = self.cut.read(cx);
        let [gone, bad] = cut.lost();
        let (short, long) = if self.seeks {
            (format!("Looking for {}", files(gone.len())), names(cut, &gone))
        } else if !gone.is_empty() {
            let are = if gone.len() == 1 { "is" } else { "are" };
            let long =
                format!("{} {are} not where the video says. Click to find", names(cut, &gone));
            let it = if gone.len() == 1 { "it" } else { "them" };
            (format!("{} missing", files(gone.len())), format!("{long} {it}."))
        } else {
            let first = bad.first()?;
            let why = cut.footage(first).and_then(|f| f.why()).map_or("", |w| w);
            let long = format!("{}: {why} Click to use another file.", names(cut, &bad[..1]));
            (format!("{} cannot be used", files(bad.len())), long)
        };
        Some(Said { short, long })
    }

    /// What stands in the picture when its film is not there.
    pub(super) fn hole(
        &self,
        room: [f32; 3],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let cut = self.cut.read(cx);
        let line = self.line.read(cx);
        let id = shown(cut.video(), line.place(), line.needle() as f64, DEEP)?.clone();
        let film = cut.footage(&id)?;
        let name = names(cut, std::slice::from_ref(&id));
        let [gone, _] = cut.lost();
        let (title, text, label) = if film.missing {
            let others = gone.iter().filter(|g| **g != id).count();
            let text = match others {
                0 => "It was moved, renamed or deleted.".to_string(),
                1 => "It was moved, renamed or deleted, and so was one more.".into(),
                n => format!("It was moved, renamed or deleted, and so were {n} more."),
            };
            let label =
                if others == 0 { "Find it".into() } else { format!("Find all {}", others + 1) };
            (format!("{name} is missing"), text, label)
        } else {
            let why = film.why()?.to_string();
            (format!("{name} cannot be shown"), why, "Use another file".into())
        };
        let whole = film.path.to_string_lossy().into_owned();
        let again = (!film.missing).then(|| {
            let id = id.clone();
            action("video-look-again", Icon::Refresh, "Try again", theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.cut.update(cx, |c, cx| c.look_again(&id, cx));
                },
            ))
        });
        let act = if self.seeks {
            action("video-seeks", Icon::Search, "Looking for it", theme).opacity(0.5)
        } else {
            action("video-find", Icon::Search, label, theme)
                .tooltip(tooltip(whole))
                .on_click(cx.listener(move |this, _, _, cx| this.find_files(Some(id.clone()), cx)))
        };
        let acts = div().flex().flex_wrap().justify_center().gap(px(SPACE_MD));
        let acts = acts.children(again).child(act).into_any_element();
        Some(card(&title, text, Some(acts), room, theme).into_any_element())
    }

    // ----------------------------------------------------------- finding it

    /// Looks for all that is missing in the project. What is not there
    /// somebody has to show, `first` before the others.
    pub(super) fn find_files(&mut self, first: Option<Id>, cx: &mut Context<Self>) {
        if self.seeks {
            return;
        }
        let [gone, bad] = self.cut.read(cx).lost();
        let first = first.or_else(|| gone.first().or(bad.first()).cloned());
        let Some(first) = first else { return };
        if gone.is_empty() || bad.contains(&first) {
            // It is there and of no use: which other one is only for people
            // to say.
            return self.pick_file(first, cx);
        }
        let root = self.cut.read(cx).root().to_path_buf();
        let looks = self.cut.update(cx, |c, cx| c.find_lost(root, cx));
        self.seeks = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = looks.await;
            let _ = this.update(cx, |this, cx| {
                this.seeks = false;
                cx.notify();
                let [gone, _] = this.cut.read(cx).lost();
                let next = if gone.contains(&first) { Some(first) } else { gone.first().cloned() };
                match next {
                    Some(next) => {
                        let name = names(this.cut.read(cx), std::slice::from_ref(&next));
                        this.say(
                            match found.len() {
                                0 => format!("{name} is not in this project. Where is it?"),
                                n => format!("Found {}. Where is {name}?", files(n)),
                            },
                            cx,
                        );
                        this.pick_file(next, cx);
                    }
                    None => this.say_found(&found, cx),
                }
            });
        })
        .detach();
    }

    fn say_found(&mut self, found: &[Id], cx: &mut Context<Self>) {
        if !found.is_empty() {
            let text = format!("Found {}", names(self.cut.read(cx), found));
            self.say(text, cx);
        }
    }

    /// Somebody shows where it is, or takes another one for it. The rest of
    /// what is missing may lie beside it.
    fn pick_file(&mut self, id: Id, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use this".into()),
        };
        let picked = bhippi_ui::outside::prompt_for_paths(cx, options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let known = this
                .update(cx, |this, cx| this.cut.update(cx, |c, cx| c.know(vec![path.clone()], cx)));
            let Ok(known) = known else { return };
            let bad = known.await;
            let _ = this.update(cx, |this, cx| this.use_file(id, path, bad, cx));
        })
        .detach();
    }

    fn use_file(
        &mut self,
        id: Id,
        path: PathBuf,
        bad: Vec<(PathBuf, String)>,
        cx: &mut Context<Self>,
    ) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some((_, why)) = bad.first() {
            return self.say(format!("{name} cannot be used. {why}"), cx);
        }
        let beside = path.parent().map(|p| p.to_path_buf());
        let used = self.cut.update(cx, |c, cx| c.relink(&[(id.clone(), path)], cx));
        if let Err(why) = used {
            return self.say(SharedString::from(why.message), cx);
        }
        let more = !self.cut.read(cx).lost()[0].is_empty();
        let Some(folder) = beside.filter(|_| more) else {
            return self.say(format!("{name} is used now"), cx);
        };
        let looks = self.cut.update(cx, |c, cx| c.find_lost(folder, cx));
        cx.spawn(async move |this, cx| {
            let mut found = looks.await;
            let _ = this.update(cx, |this, cx| {
                found.insert(0, id);
                this.say_found(&found, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_video::Rate;
    use std::sync::Arc;

    #[test]
    fn it_is_the_film_that_would_be_seen() {
        let mut video = Arc::new(Video::new("t", [1920, 1080], Rate::USUAL));
        let film = "source_add file=a.mp4 id=a\nsource_add file=b.mp4 id=b";
        struct Files;
        impl bhippi_video::World for Files {
            fn file(&self, path: &str) -> Result<(String, bhippi_video::Facts), String> {
                let facts = bhippi_video::Facts {
                    seconds: Some(10.0),
                    picture: Some([960, 540]),
                    sound: false,
                };
                Ok((path.into(), facts))
            }
        }
        for text in [
            film,
            "clip_add source=a at=0 length=60f id=one track=picture",
            "clip_add source=b at=60f length=60f id=two track=picture",
            "clip_add source=b at=0 length=60f id=over track=overlay",
            "comp_make name=Inner clip=two",
        ] {
            video = bhippi_video::run(&video, &Files, text).unwrap_or_else(|e| panic!("{e}")).video;
        }
        let at = |n: f64| shown(&video, &video.main, n, DEEP).map(|id| id.to_string());
        assert_eq!(at(10.0).as_deref(), Some("a"), "not what lies over it");
        assert_eq!(at(70.0).as_deref(), Some("b"), "also inside a comp");
        assert_eq!(at(130.0), None);
    }
}
