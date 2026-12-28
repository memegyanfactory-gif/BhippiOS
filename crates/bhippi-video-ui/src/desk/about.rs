//! What goes into the message box when somebody wants something done with a
//! clip, a note or the picture that is shown: where it is, so that an agent
//! finds it. The file of the video goes along, so only the place in it has to
//! be said.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_film::glance::Of;
use bhippi_film::picture::fitted;
use bhippi_video::{Id, Note, Place, Video, file};
use gpui::App;

use super::Desk;
use super::notes::moment;
use crate::agents::glances;

/// The longer side of a picture in a message.
const LONG: u32 = 1280;
/// So long it may take to draw it.
const WITHIN: Duration = Duration::from_secs(20);

/// The picture under the playhead, still to be drawn.
pub struct Moment {
    of: Of,
    at: i64,
    size: [u32; 2],
    name: String,
    /// `In "Dusk Camp" at 0:14.2:`
    pub words: String,
}

impl Moment {
    /// Draws it into a file of this folder. That takes a while: not for the
    /// thread of a window.
    pub fn keep(&self, folder: &Path) -> Result<PathBuf, String> {
        let shots = glances().look(&self.of, &[self.at as f64], self.size, WITHIN);
        let shot = shots.map_err(|t| t.message)?.pop().ok_or("There is no picture here.")?;
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        shot.keep(&folder.join(format!("{}.png", self.name))).map_err(|t| t.message)
    }
}

impl Desk {
    /// Where the playhead is, as one says it: `0:14`. None: there is nothing
    /// to be seen yet.
    pub fn clock(&self, cx: &App) -> Option<String> {
        let line = self.line.read(cx);
        let there = self.cut.read(cx).is_open() && line.end() > 0;
        there.then(|| moment(self.cut.read(cx).video().rate, line.needle()))
    }

    /// What is seen now, for a message.
    pub fn this_moment(&self, cx: &App) -> Option<Moment> {
        self.clock(cx)?;
        let (line, cut) = (self.line.read(cx), self.cut.read(cx));
        let at = line.needle().clamp(0, line.end() - 1);
        this_moment(cut.video(), line.comp(), at, cut.base(), cut.copies())
    }

    /// `In "Dusk Camp" at 0:14, the clip "Camp" (c_camp):`
    pub fn about_clip(&self, id: &Id, cx: &App) -> Option<String> {
        about_clip(self.cut.read(cx).video(), id)
    }

    /// `In "Dusk Camp" at 0:15 (note-12): Make the fire brighter`, or one
    /// line for each of several notes.
    pub fn about_notes(&self, ids: &[Id], cx: &App) -> Option<String> {
        about_notes(self.cut.read(cx).video(), ids)
    }
}

/// ` in the comp "Fireside"`, for what is not on the main timeline.
fn within(video: &Video, comp: Option<&Id>) -> String {
    let name = comp.map(|id| video.comp(id).map_or(&**id, |c| &c.name));
    name.map_or_else(String::new, |name| format!(" in the comp \"{name}\""))
}

fn this_moment(
    video: &Video,
    comp: Option<&Id>,
    at: i64,
    base: &Path,
    copies: &Path,
) -> Option<Moment> {
    let text = match comp {
        Some(comp) => file::write(&video.alone(comp)?),
        None => file::write(video),
    };
    let time = video.rate.short(at);
    let of = Of { text, base: base.into(), copies: copies.into() };
    Some(Moment {
        of,
        at,
        size: fitted(video.size, LONG),
        // No system has names with a colon.
        name: bhippi_video::names::clean(&format!("{} {}", video.name, time.replace(':', "-"))),
        words: format!("In \"{}\"{} at {time}:", video.name, within(video, comp)),
    })
}

fn about_clip(video: &Video, id: &Id) -> Option<String> {
    let (comp, clip) = video.clip(id)?;
    let at = moment(video.rate, clip.at);
    let (inside, name) = (within(video, comp), video.label(clip));
    Some(format!("In \"{}\"{inside} at {at}, the clip \"{name}\" ({id}):", video.name))
}

fn about_notes(video: &Video, ids: &[Id]) -> Option<String> {
    let find = |id: &Id| -> Option<(Option<&Id>, &Place, &Note)> {
        video.places().find_map(|(comp, place)| {
            place.notes.iter().find(|n| n.id == *id).map(|n| (comp, place, &**n))
        })
    };
    let all: Vec<_> = ids.iter().filter_map(find).collect();
    let line = |(comp, place, note): &(Option<&Id>, &Place, &Note), said: &str| {
        let at = moment(video.rate, place.when(note));
        let said = if note.say.is_empty() { said } else { &*note.say };
        format!("{at}{} ({}): {said}", within(video, *comp), note.id).trim_end().to_string()
    };
    match &all[..] {
        [] => None,
        [one] => Some(format!("In \"{}\" at {}", video.name, line(one, ""))),
        all => {
            let lines: Vec<String> = all.iter().map(|n| line(n, "see my drawing")).collect();
            Some(format!("In \"{}\":\n{}", video.name, lines.join("\n")))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{NoWorld, run};

    use super::*;

    fn video(commands: &str) -> Video {
        let empty = Video { name: "Dusk Camp".into(), ..Default::default() };
        let done = run(&Arc::new(empty), &NoWorld, commands).unwrap();
        Video::clone(&done.video)
    }

    fn notes(v: &Video) -> Vec<Id> {
        v.places().flat_map(|(_, p)| p.notes.iter().map(|n| n.id.clone())).collect()
    }

    #[test]
    fn a_clip_is_named_with_its_place() {
        let v = video("title_add \"Night falls\" at=2 length=3 id=falls");
        let said = about_clip(&v, &"falls".into()).unwrap();
        assert_eq!(said, "In \"Dusk Camp\" at 0:02, the clip \"Night falls\" (falls):");
        assert_eq!(about_clip(&v, &"nothing".into()), None);
    }

    #[test]
    fn a_picture_says_where_it_is_from() {
        let v = video(
            "title_add \"Night falls\" at=2 length=3 id=falls\n\
             comp_make name=\"Opening\" clip=falls",
        );
        let of = |comp: Option<&Id>| this_moment(&v, comp, 75, "a".as_ref(), "b".as_ref()).unwrap();
        let one = of(None);
        assert_eq!(
            (one.words.as_str(), one.name.as_str()),
            ("In \"Dusk Camp\" at 0:02.5:", "Dusk Camp 0-02.5")
        );
        assert_eq!(one.size, [1280, 720]);
        let inside = of(Some(&v.comps[0].id));
        assert_eq!(inside.words, "In \"Dusk Camp\" in the comp \"Opening\" at 0:02.5:");
        // Of a comp its own picture is drawn.
        let drawn = file::read(&inside.of.text).unwrap().video;
        assert_eq!((drawn.main.count(), drawn.comps.len()), (v.comps[0].place.count(), 0));
        assert!(drawn.main.clip("falls").is_some());
    }

    #[test]
    fn a_clip_in_a_comp_says_so() {
        let v = video(
            "title_add \"Night falls\" at=2 length=3 id=falls\n\
             comp_make name=\"Opening\" clip=falls",
        );
        let said = about_clip(&v, &"falls".into()).unwrap();
        assert!(said.starts_with("In \"Dusk Camp\" in the comp \"Opening\" at 0:0"), "{said}");
    }

    #[test]
    fn notes_say_what_was_written() {
        let v = video(
            "title_add \"Night falls\" at=0 length=30 id=falls\n\
             note_add say=\"Brighter here\" at=15 box=[0.5, 0.5, 0.1, 0.1]\n\
             note_add say=\"\" at=21 box=[0.1, 0.1, 0.1, 0.1]",
        );
        let ids = notes(&v);
        assert_eq!(ids.len(), 2);
        let one = about_notes(&v, &ids[..1]).unwrap();
        assert_eq!(one, format!("In \"Dusk Camp\" at 0:15 ({}): Brighter here", ids[0]));
        let without = about_notes(&v, &ids[1..]).unwrap();
        assert_eq!(without, format!("In \"Dusk Camp\" at 0:21 ({}):", ids[1]));
        let both = about_notes(&v, &ids).unwrap();
        assert_eq!(
            both,
            format!(
                "In \"Dusk Camp\":\n0:15 ({}): Brighter here\n0:21 ({}): see my drawing",
                ids[0], ids[1]
            )
        );
        assert_eq!(about_notes(&v, &["gone".into()]), None);
    }
}
