//! What lies on the shelves of the library, and what becomes of it in the
//! video: the commands that put it there. They are the ones agents write
//! too, so a shelf can do nothing that they cannot do.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_film::reader::is_sound;
use bhippi_video::commands::sound_layer;
use bhippi_video::table::{EffectInfo, Named};
use bhippi_video::{Clip, Facts, Id, Kind, Place, Prop, Track, TrackId, Video, What};

use crate::line::hold::{layer, name};

/// Something that can be put into a video.
#[derive(Debug, Clone, PartialEq)]
pub enum Thing {
    /// Files, from the project or from anywhere on this PC.
    Files(Arc<[PathBuf]>),
    Comp(Id),
    Title(&'static Named),
    Look(&'static Named),
    Effect(&'static EffectInfo),
    /// From one clip to the next.
    Way(&'static Named),
}

/// Where it is put.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Spot {
    /// At this moment, wherever there is room.
    Time(i64),
    Layer(TrackId, i64),
    /// On a layer of its own beside another one, as `above="picture 1"`.
    New(Kind, String, i64),
    /// On this clip: looks and effects.
    Clip(Id),
    /// On the cut after this clip.
    Cut(Id),
}

impl Spot {
    fn at(&self) -> i64 {
        match self {
            Self::Time(at) | Self::Layer(_, at) | Self::New(_, _, at) => *at,
            Self::Clip(_) | Self::Cut(_) => 0,
        }
    }
}

/// The video it is put into, and who puts it there.
#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    pub video: &'a Video,
    /// The layers that are shown: of the video, or of the open comp.
    pub place: &'a Place,
    pub comp: Option<&'a Id>,
    pub needle: i64,
    /// The clip that was chosen last.
    pub chosen: Option<&'a Id>,
    /// What is known of a file.
    pub facts: &'a dyn Fn(&Path) -> Option<Facts>,
}

/// What is to be done, and the moment that shows it, if the needle does not.
#[derive(Debug, PartialEq)]
pub(crate) struct Put {
    pub text: String,
    pub look: Option<i64>,
}

type Why = &'static str;

const NO_PICTURE: Why = "Move the playhead onto a picture first";
const NO_CUT: Why = "Transitions go on a cut between two clips";

impl Thing {
    /// What people read.
    pub fn name(&self, video: &Video) -> String {
        match self {
            Self::Files(all) => match &**all {
                [one] => one.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                all => format!("{} files", all.len()),
            },
            Self::Comp(id) => video.comp(id).map_or_else(String::new, |c| c.name.clone()),
            Self::Title(n) | Self::Look(n) | Self::Way(n) => n.name.into(),
            Self::Effect(e) => e.name.into(),
        }
    }

    /// Goes onto a clip, or lies over all of them as a layer.
    pub fn is_effect(&self) -> bool {
        matches!(self, Self::Look(_) | Self::Effect(_))
    }

    /// The kind of layer it lies on. None: on none.
    pub(crate) fn kind(&self, a: &Around) -> Option<Kind> {
        Some(match self {
            Self::Files(all) => match all.iter().find(|p| a.is_seen(p)) {
                Some(_) => Kind::Picture,
                None => a.sound(all.first()?),
            },
            Self::Comp(id) if a.video.comp_is_seen(id) => Kind::Overlay,
            Self::Comp(_) => Kind::Effects,
            Self::Title(_) => Kind::Titles,
            Self::Look(_) | Self::Effect(_) => Kind::Overlay,
            Self::Way(_) => return None,
        })
    }

    /// Why it cannot be put here at all.
    pub(crate) fn why_not(&self, a: &Around) -> Option<Why> {
        let Self::Comp(id) = self else { return None };
        if a.comp.is_some_and(|open| a.video.holds(id, open)) {
            return Some("A comp cannot be inside itself");
        }
        let empty = a.video.comp(id).is_none_or(|c| c.place.is_empty());
        empty.then_some("This comp is empty. Open it and fill it first.")
    }

    /// Somebody clicked it: it goes where the needle is. `over`: effects lie
    /// over everything, as a layer.
    pub(crate) fn click(&self, a: &Around, over: bool) -> Result<Put, Why> {
        let end = a.place.end();
        let second = a.video.rate.frames(1.0);
        match self {
            Self::Look(_) | Self::Effect(_) if over => {
                let at = a.needle.clamp(0, (end - second).max(0));
                let text = self.over(a, &Spot::Time(at), (end - at).max(second));
                // It comes in softly: at its first picture there is nothing.
                Ok(Put { text, look: Some(at + second * 2 / 3) })
            }
            Self::Look(_) | Self::Effect(_) => {
                let clip = a.picture().ok_or(NO_PICTURE)?;
                self.land(a, &Spot::Clip(clip.id.clone()))
            }
            Self::Way(_) => {
                let main = a.place.track(TrackId::PICTURE).ok_or(NO_CUT)?;
                let (before, _) = cut_near(main, a.needle as f64).ok_or(NO_CUT)?;
                self.land(a, &Spot::Cut(before))
            }
            _ => {
                // On the last picture it means: go on after it.
                let seen = matches!(self.kind(a), Some(Kind::Picture | Kind::Overlay));
                let at = if seen && a.needle >= end - 1 { end } else { a.needle };
                let text = self.put(a, &Spot::Time(at))?;
                let look = match self {
                    // Words need a moment to come in.
                    Self::Title(_) => Some(at + second),
                    _ => (seen && at != a.needle).then_some(at),
                };
                Ok(Put { text, look })
            }
        }
    }

    /// Somebody brought it to this place.
    pub(crate) fn land(&self, a: &Around, spot: &Spot) -> Result<Put, Why> {
        let text = self.put(a, spot)?;
        let look = match spot {
            Spot::Clip(id) => a.place.clip(id).and_then(|c| a.shows(c.at, c.length)),
            Spot::Cut(id) => a.place.clip(id).map(|c| c.end()),
            _ => None,
        };
        Ok(Put { text, look })
    }

    /// How long it would be, as far as one knows.
    pub(crate) fn long(&self, a: &Around) -> i64 {
        let rate = a.video.rate;
        match self {
            Self::Files(all) => {
                let seen = all.iter().any(|p| a.is_seen(p));
                let some = all.iter().filter(|p| a.is_seen(p) == seen);
                let long = |p: &PathBuf| (a.facts)(p).and_then(|f| f.seconds).unwrap_or(4.0);
                some.map(|p| rate.frames(long(p))).sum()
            }
            Self::Comp(id) => a.video.comp(id).map_or(1, |c| c.place.end()),
            Self::Title(_) => rate.frames(3.0),
            _ => rate.frames(4.0),
        }
    }

    /// The commands that put it there.
    pub(crate) fn put(&self, a: &Around, spot: &Spot) -> Result<String, Why> {
        if let Some(why) = self.why_not(a) {
            return Err(why);
        }
        let mut text = match self {
            Self::Files(all) => {
                let (seen, heard): (Vec<_>, Vec<_>) = all.iter().partition(|p| a.is_seen(p));
                let both = !seen.is_empty() && !heard.is_empty();
                let one = |files: Vec<&PathBuf>, on: &str| {
                    let files: Vec<String> = files.into_iter().map(|p| quoted(p)).collect();
                    format!("clip_add source=[{}] at={}f{on}", files.join(", "), spot.at())
                };
                let on = track(a, spot);
                // The layer that was meant is for the pictures; sounds that
                // come along find their own.
                let mut lines = Vec::new();
                if !seen.is_empty() {
                    lines.push(one(seen, &on));
                }
                if !heard.is_empty() {
                    lines.push(one(heard, if both { "" } else { &on }));
                }
                lines.join("\n")
            }
            Self::Comp(id) => {
                format!("clip_add source={} at={}f{}", name(id), spot.at(), track(a, spot))
            }
            Self::Title(style) => {
                let words = match style.id {
                    "track" => "\"YOUR TITLE\"",
                    "lower" => "\"Your title\" sub=\"One line about it\" x=0.07 y=0.8 size=5.4",
                    _ => "\"Your title\"",
                };
                let (at, on) = (spot.at(), track(a, spot));
                format!("title_add {words} style={} at={at}f{on}", style.id)
            }
            Self::Look(look) => match spot {
                Spot::Clip(id) => {
                    let has = a.place.clip(id).is_some_and(|c| c.num(Prop::Amount).is_some());
                    let all = if has { "" } else { " amount=1" };
                    format!("clip_set {} look={}{all}", name(id), look.id)
                }
                _ => self.over(a, spot, a.video.rate.frames(4.0)),
            },
            Self::Effect(e) => match spot {
                Spot::Clip(id) => format!("effect_add {} kind={}", name(id), e.id),
                _ => self.over(a, spot, a.video.rate.frames(4.0)),
            },
            Self::Way(way) => {
                let Spot::Cut(before) = spot else { return Err(NO_CUT) };
                // One that is there keeps its length.
                let tracks = a.place.tracks.iter().flat_map(|t| &t.transitions);
                let there = tracks.clone().any(|t| t.between[0] == *before);
                let what = if there { "transition_set" } else { "transition_add" };
                format!("{what} after={} kind={}", name(before), way.id)
            }
        };
        if let Spot::New(kind, beside, _) = spot {
            text += &format!("\ntrack_move {} {beside}", layer(a.next(*kind)));
        }
        Ok(text)
    }

    /// A layer over everything, for at most as long as there is something.
    fn over(&self, a: &Around, spot: &Spot, most: i64) -> String {
        let rate = a.video.rate;
        let what = match self {
            Self::Look(l) => format!("{} amount=1", l.id),
            Self::Effect(e) => e.id.into(),
            _ => return String::new(),
        };
        let (long, soft) = (most.clamp(1, rate.frames(4.0)), rate.frames(0.27));
        let (at, on) = (spot.at(), track(a, spot));
        format!(
            "layer_add look={what} at={at}f length={long}f fade_in={soft}f fade_out={soft}f{on}"
        )
    }
}

impl<'a> Around<'a> {
    /// There is something to see in this file.
    fn is_seen(&self, path: &Path) -> bool {
        (self.facts)(path).map_or_else(|| !is_sound(path), |f| f.picture.is_some())
    }

    /// Which layer a sound belongs on.
    fn sound(&self, path: &Path) -> Kind {
        let seconds = (self.facts)(path).and_then(|f| f.seconds);
        sound_layer(&path.to_string_lossy(), seconds)
    }

    /// The number the next layer of this kind gets.
    fn next(&self, kind: Kind) -> TrackId {
        TrackId { kind, no: self.place.top(kind) + 1 }
    }

    /// The clip an effect is meant for: the chosen one, or what is seen at
    /// the needle.
    pub fn picture(&self) -> Option<&'a Arc<Clip>> {
        let chosen = self.chosen.and_then(|id| self.place.find(id));
        let chosen = chosen.map(|(t, i)| (&self.place.tracks[t], i));
        if let Some((t, i)) = chosen
            && t.id.kind.is_picture()
            && !t.head.locked
        {
            return Some(&t.clips[i]);
        }
        let seen = |t: &&Arc<Track>| t.id.kind.is_picture() && !t.head.hidden && !t.head.locked;
        let at = |t: &'a Arc<Track>| t.hit(self.needle).filter(|c| c.what != What::Layer);
        let main = self.place.track(TrackId::PICTURE);
        main.filter(|t| seen(t))
            .and_then(at)
            .or_else(|| self.place.tracks.iter().filter(seen).find_map(at))
    }

    /// Where to look to see something that lasts so long, if the needle is
    /// not in it.
    pub fn shows(&self, at: i64, long: i64) -> Option<i64> {
        let within = self.needle >= at && self.needle < at + long;
        (!within).then(|| at + (long / 2).min(self.video.rate.frames(0.67)))
    }
}

/// The layer it is put on, as commands read it.
fn track(a: &Around, spot: &Spot) -> String {
    match spot {
        Spot::Layer(id, _) => format!(" track={}", layer(*id)),
        Spot::New(kind, ..) => format!(" track={}", layer(a.next(*kind))),
        _ => String::new(),
    }
}

/// The cut closest to a moment, where one picture ends and the next begins:
/// the clip before it, and when it is.
pub(crate) fn cut_near(t: &Track, at: f64) -> Option<(Id, i64)> {
    let film = |c: &Clip| matches!(c.what, What::Source(_) | What::Comp(_));
    let cuts = t.clips.windows(2).filter(|w| w[0].end() == w[1].at && film(&w[0]) && film(&w[1]));
    let far = |cut: i64| (cut as f64 - at).abs();
    let near = cuts.min_by(|a, b| far(a[1].at).total_cmp(&far(b[1].at)))?;
    Some((near[0].id.clone(), near[1].at))
}

fn quoted(path: &Path) -> String {
    let mut out = String::new();
    bhippi_video::json::quote(&mut out, &path.to_string_lossy().replace('\\', "/"));
    out
}

#[cfg(test)]
mod tests {
    use bhippi_video::table::{EFFECTS, LOOKS, TITLES, TRANSITIONS, by_name};
    use bhippi_video::{Rate, World, run};

    use super::*;

    fn facts(path: &Path) -> Option<Facts> {
        let seconds = |s: f64| Facts { seconds: Some(s), ..Facts::default() };
        Some(match path.file_name()?.to_str()? {
            "a.mp4" | "b.mp4" => Facts { picture: Some([1920, 1080]), sound: true, ..seconds(4.0) },
            "photo.png" => Facts { picture: Some([800, 600]), ..Facts::default() },
            "song.mp3" => Facts { sound: true, ..seconds(180.0) },
            "hit.wav" | "talk.mp4" => Facts { sound: true, ..seconds(1.0) },
            _ => return None,
        })
    }

    struct Folder;
    impl World for Folder {
        fn file(&self, path: &str) -> Result<(String, Facts), String> {
            Ok((path.into(), facts(Path::new(path)).ok_or("no such file")?))
        }
    }

    /// Two clips of four seconds, one after the other.
    fn film() -> Arc<Video> {
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        let text = "clip_add source=a.mp4 at=0 id=one\nclip_add source=b.mp4 at=120f id=two";
        run(&empty, &Folder, text).unwrap().video
    }

    fn around(video: &Video, needle: i64) -> Around<'_> {
        Around { video, place: &video.main, comp: None, needle, chosen: None, facts: &facts }
    }

    /// What lies where, without the numbers in the names.
    fn seen(v: &Video) -> Vec<String> {
        let one = |(t, c): (TrackId, &Arc<Clip>)| {
            let name = c.id.split('-').next().unwrap_or_default();
            format!("{t}:{name}@{}+{}", c.at, c.length)
        };
        v.main.clips().map(one).collect()
    }

    fn done(v: &Arc<Video>, text: &str) -> Arc<Video> {
        run(v, &Folder, text).unwrap_or_else(|e| panic!("{text}: {e:?}")).video
    }

    fn files(all: &[&str]) -> Thing {
        Thing::Files(all.iter().map(PathBuf::from).collect())
    }

    /// What is there after a click that was not there before.
    fn clicked(
        v: &Arc<Video>,
        thing: &Thing,
        needle: i64,
        over: bool,
    ) -> (Vec<String>, Option<i64>) {
        let put = thing.click(&around(v, needle), over).unwrap();
        let (old, new) = (seen(v), seen(&done(v, &put.text)));
        (new.into_iter().filter(|c| !old.contains(c)).collect(), put.look)
    }

    #[test]
    fn a_click_puts_it_at_the_needle_and_covers_nothing() {
        let v = film();
        // The main picture is taken there: it lies above it.
        assert_eq!(clicked(&v, &files(&["a.mp4"]), 60, false).0, ["overlay:a@60+120"]);
        // At the last picture it goes on after it, and is looked at.
        assert_eq!(
            clicked(&v, &files(&["a.mp4"]), 239, false),
            (vec!["picture:a@240+120".into()], Some(240))
        );
        // Sounds find their layer; several files follow each other.
        assert_eq!(clicked(&v, &files(&["song.mp3"]), 30, false).0, ["music:song@30+210"]);
        assert_eq!(
            clicked(&v, &files(&["hit.wav", "photo.png", "a.mp4"]), 239, false).0,
            ["picture:photo@240+120", "picture:a@360+120", "effects:hit@240+30"]
        );
        // A film with nothing to see is a sound.
        assert_eq!(clicked(&v, &files(&["talk.mp4"]), 0, false).0, ["effects:talk@0+30"]);
        let titles = |id| Thing::Title(by_name(TITLES, id).unwrap());
        // It is seen at once, not only after it has come in.
        assert_eq!(clicked(&v, &titles("rise"), 10, false).1, Some(40));
        let v = done(&v, &titles("lower").click(&around(&v, 10), false).unwrap().text);
        let lower = v.main.clips().find(|(_, c)| c.is_text()).unwrap().1;
        assert_eq!((lower.value(Prop::Size, 0.0), lower.at), (5.4, 10));
    }

    #[test]
    fn effects_go_onto_a_clip_or_over_all() {
        let v = film();
        let glow = Thing::Effect(EFFECTS.iter().find(|e| e.id == "glow").unwrap());
        let ember = Thing::Look(by_name(LOOKS, "ember").unwrap());
        let put = glow.click(&around(&v, 130), false).unwrap();
        assert_eq!((put.text.as_str(), put.look), ("effect_add two kind=glow", None));
        assert!(done(&v, &put.text).main.clip("two").unwrap().effect("glow").is_some());
        // The chosen clip, even if the needle is elsewhere: then it goes there.
        let one = Id::from("one");
        let a = Around { chosen: Some(&one), ..around(&v, 130) };
        assert_eq!(
            ember.click(&a, false).unwrap(),
            Put { text: "clip_set one look=ember amount=1".into(), look: Some(20) }
        );
        let new = (vec!["overlay:ember@200+40".into()], Some(220));
        assert_eq!(clicked(&v, &ember, 200, true), new);
        // At the very end there is still a second of it.
        assert_eq!(clicked(&v, &glow, 239, true).0, ["overlay:glow@210+30"]);
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        assert_eq!(glow.click(&around(&empty, 0), false), Err(NO_PICTURE));
        // On the layer that was meant, or on a new one.
        let new = Spot::New(Kind::Overlay, "above=\"picture 1\"".into(), 30);
        let w = done(&v, &ember.put(&around(&v, 0), &new).unwrap());
        assert_eq!(seen(&w)[0], "overlay 2:ember@30+120");
        let on = Spot::Layer(TrackId { kind: Kind::Overlay, no: 2 }, 150);
        assert!(done(&w, &glow.put(&around(&w, 0), &on).unwrap()).main.clips().count() == 4);
    }

    #[test]
    fn a_way_goes_onto_the_nearest_cut() {
        let v = film();
        let way = |id| Thing::Way(by_name(TRANSITIONS, id).unwrap());
        let put = way("wipe").click(&around(&v, 10), false).unwrap();
        assert_eq!(put.look, Some(120));
        let v = done(&v, &put.text);
        let v = done(&v, "transition_set after=one length=40f");
        // Another one on the same cut: it stays as long as it was.
        let v = done(&v, &way("iris").click(&around(&v, 200), false).unwrap().text);
        let all = &v.main.track(TrackId::PICTURE).unwrap().transitions;
        assert_eq!((all.len(), &*all[0].kind, all[0].length), (1, "iris", 40));
        let gap = done(&v, "clip_move two by=1s");
        assert_eq!(way("iris").click(&around(&gap, 0), false), Err(NO_CUT));
    }

    #[test]
    fn a_comp_never_goes_into_itself() {
        let v = film();
        let v = done(&v, "comp_make name=Inner clip=one\ncomp_make name=Outer where=all");
        let id = |name: &str| v.comps.iter().find(|c| c.name == name).unwrap().id.clone();
        let (inner, outer) = (id("Inner"), id("Outer"));
        let a =
            Around { place: v.place(Some(&inner)).unwrap(), comp: Some(&inner), ..around(&v, 0) };
        assert!(Thing::Comp(outer.clone()).click(&a, false).is_err());
        assert!(Thing::Comp(inner.clone()).why_not(&a).is_some());
        let there = clicked(&v, &Thing::Comp(inner), 239, false).0;
        assert!(there.len() == 1 && there[0].ends_with("@240+120"), "{there:?}");
        let v = done(&v, "comp_make name=Nothing");
        let nothing = v.comps.last().unwrap().id.clone();
        assert!(Thing::Comp(nothing).click(&around(&v, 0), false).unwrap_err().contains("empty"));
    }
}
