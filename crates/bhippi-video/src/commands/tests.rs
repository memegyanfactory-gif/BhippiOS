use std::collections::HashMap;

use super::*;
use crate::doc::{Origin, Source, Word};
use crate::time::Rate;

pub(crate) struct At(pub i64);
impl World for At {
    fn playhead(&self) -> i64 {
        self.0
    }
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        if path.contains("nothing") {
            return Err(format!("There is no file {path}"));
        }
        let sound = path.ends_with(".mp3");
        let facts = Facts {
            seconds: (path.ends_with(".mp4") || sound).then_some(20.0),
            picture: (!sound).then_some([1920, 1080]),
            sound,
        };
        Ok((path.replace('\\', "/"), facts))
    }
    fn text(&self, path: &str) -> Result<String, String> {
        if path.ends_with(".srt") {
            Ok("1\n00:00:01,000 --> 00:00:02,500\nHello there\n\n2\n00:00:03,000 --> 00:00:04,000\nAgain\n".into())
        } else {
            Err(format!("There is no file {path}"))
        }
    }
}

fn source(id: &str, seconds: Option<f64>, picture: bool, sound: bool) -> Arc<Source> {
    let end = if picture { "mp4" } else { "wav" };
    Arc::new(Source {
        id: id.into(),
        origin: Origin::File(format!("media/{id}.{end}")),
        facts: Facts { seconds, picture: picture.then_some([1920, 1080]), sound },
        notes: String::new(),
        name: None,
        extra: vec![],
    })
}

/// A video with sources and nothing on the timeline.
pub(crate) fn empty() -> Arc<Video> {
    let mut v = Video::new("t", [1920, 1080], Rate::USUAL);
    for id in ["lake", "canoe", "forest", "camp", "stars", "lantern", "ocean", "road", "aurora"] {
        v.sources.push(source(id, Some(30.0), true, id == "lake"));
    }
    v.sources.push(source("still", None, true, false));
    for (id, s) in [
        ("crickets", 12.0),
        ("water", 8.0),
        ("fire", 9.0),
        ("birds", 7.0),
        ("song", 120.0),
        ("voice-1", 5.0),
        ("voice-2", 4.0),
    ] {
        v.sources.push(source(id, Some(s), false, true));
    }
    Arc::new(v)
}

/// lake 0–4 s, canoe 4–7 s, forest 7–9 s on the main picture; a title over canoe.
pub(crate) fn film() -> Arc<Video> {
    go(&empty(), "clip_add source=lake length=4s id=lake\nclip_add source=canoe length=3s id=canoe\nclip_add source=forest length=2s id=forest\nclip_add text=HELLO at=4.5s length=2s id=hello").video
}

fn go(v: &Arc<Video>, t: &str) -> Done {
    go_at(v, 0, t)
}

fn go_at(v: &Arc<Video>, playhead: i64, t: &str) -> Done {
    let d = run(v, &At(playhead), t).unwrap_or_else(|e| panic!("{t}\n→ {e}"));
    assert_eq!(d.video.broken(), None, "{t}");
    d
}

fn no(v: &Arc<Video>, t: &str) -> CommandError {
    let before = Arc::clone(v);
    let e = run(v, &At(0), t).err().unwrap_or_else(|| panic!("this should fail: {t}"));
    assert!(Arc::ptr_eq(&before, v));
    e
}

/// `picture:lake@0+120 …`, layers from top to bottom.
pub(crate) fn seen(v: &Video) -> String {
    place(&v.main)
}

fn place(p: &Place) -> String {
    let all = p.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t.id, c)));
    all.map(|(t, c)| format!("{t}:{}@{}+{}", c.id, c.at, c.length)).collect::<Vec<_>>().join(" ")
}

fn clip<'a>(v: &'a Video, id: &str) -> &'a Clip {
    v.clip(id).unwrap_or_else(|| panic!("no clip {id}")).1
}

#[test]
fn every_command_is_there_once_and_explained() {
    let mut names: Vec<&str> = COMMANDS.iter().map(|c| c.spec.name).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
    for c in COMMANDS {
        let s = &c.spec;
        assert!(s.about.ends_with('.') && s.about.len() > 12, "{}", s.name);
        let mut p: Vec<&str> = s.params.iter().map(|p| p.name).collect();
        let n = p.len();
        p.sort_unstable();
        p.dedup();
        assert_eq!(p.len(), n, "{} has a setting twice", s.name);
        // A setting of its own may not hide one of all clips.
        if s.also == Also::Settings {
            for p in s.params {
                let same = Prop::read(p.name).is_some() || table::effect(p.name).is_some();
                assert!(!same, "{} {}", s.name, p.name);
            }
        }
    }
}

#[test]
fn adding_never_covers_anything() {
    let v = film();
    assert_eq!(
        seen(&v),
        "titles:hello@135+60 picture:lake@0+120 picture:canoe@120+90 picture:forest@210+60"
    );
    // Over the shots, a layer of its own; twice, two.
    let v = go(
        &v,
        "clip_add source=stars at=1s length=2s id=a\nclip_add source=stars at=2s length=2s id=b",
    )
    .video;
    assert!(seen(&v).contains("overlay 2:b@60+60 overlay:a@30+60"), "{}", seen(&v));
    // Another title at the same time, and sound where it belongs.
    let v = go(&v, "clip_add text=TWO at=5s id=two; clip_add source=fire at=0 length=2s id=f; clip_add source=song id=s; clip_add source=voice-1 at=0 id=v").video;
    let s = seen(&v);
    assert!(s.contains("titles 2:two@150+90"), "{s}");
    assert!(
        s.contains("voice:v@0+150") && s.contains("music:s@0+270") && s.contains("effects:f@0+60"),
        "{s}"
    );
    // `over` cuts away, `insert` pushes.
    let w = go(&v, "clip_add source=road at=1s length=1s over=true id=r").video;
    assert!(seen(&w).contains("picture:lake@0+30 picture:r@30+30 picture:lake-"), "{}", seen(&w));
    let w = go(&v, "clip_add source=road at=1s length=1s insert=true id=r track=picture").video;
    let s = seen(&w);
    assert!(
        s.contains("picture:r@30+30 picture:lake-")
            && s.contains("picture:canoe@150+90")
            && s.contains("titles:hello@165+60"),
        "{s}"
    );
    // The song under it goes on in one piece.
    assert!(s.contains("music:s@0+270"), "{s}");
}

#[test]
fn many_at_once() {
    let v = empty();
    // Several go one after the other.
    let w = go(&v, "clip_add source=lake,canoe,forest length=2s").video;
    assert_eq!(seen(&w), "picture:lake-1@0+60 picture:canoe-2@60+60 picture:forest-3@120+60");
    // With a rhythm they lie over one another and all end together.
    let w = go(&v, "clip_add source=lake,canoe every=1s count=3 until=5s").video;
    assert_eq!(seen(&w), "overlay 2:lake-3@60+90 overlay:canoe-2@30+120 picture:lake-1@0+150");
    // A length of its own: `until` says how many.
    let w = go(&v, "clip_add source=fire every=1s until=5s length=1s").video;
    assert_eq!(w.main.count(), 5);
    // To the end of the video.
    let w = go(&w, "clip_add source=birds every=2s length=1s track=voice").video;
    assert_eq!(w.main.of_kind(Kind::Voice).len(), 3);
    // Words with their number.
    let w = go(&v, "clip_add text=\"Step {n}\" count=3 every=1s length=1s").video;
    let t: Vec<&str> = w.main.of_kind(Kind::Titles).iter().filter_map(|(_, c)| c.text()).collect();
    assert_eq!(t, ["Step 1", "Step 2", "Step 3"]);
    let w = go(&v, "clip_add text=\"a|b\\|c|d\" at=n*2s length=1s").video;
    let t: Vec<&str> = w.main.of_kind(Kind::Titles).iter().filter_map(|(_, c)| c.text()).collect();
    assert_eq!(t, ["a", "b|c", "d"]);
    // A wall of pictures from the middle outwards.
    let w = go(&v, "clip_add source=lake,canoe grid=3x3 order=center every=1s until=20s").video;
    assert_eq!(w.main.count(), 9);
    let first = w.main.clips().find(|(_, c)| c.at == 0).unwrap().1;
    assert_eq!((first.value(Prop::X, 0.0), first.value(Prop::Y, 0.0)), (0.0, 0.0));
    assert!((first.value(Prop::Scale, 0.0) - 0.306667).abs() < 1e-6);
    // Each beat gets one.
    let w = go(
        &film(),
        "marker_add at=0:01,0:03,0:06 name=Beat\nclip_add source=fire at=markers length=5f",
    )
    .video;
    let at: Vec<i64> = w.main.of_kind(Kind::Effects).iter().map(|(_, c)| c.at).collect();
    assert_eq!(at, [30, 90, 180]);
}

#[test]
fn ties_hold_when_things_move() {
    let v = go(&film(), "clip_add text=NEXT at=after:lake+6f length=1s id=next track=titles\nclip_add source=fire at=with:canoe length=1s id=f\nmarker_add at=8s name=\"Music opens up\"\nclip_add text=M at=marker:\"Music opens up\"-1s length=1s id=m\nclip_add text=B at=before:canoe length=1s id=b").video;
    let at = |v: &Video, id: &str| clip(v, id).at;
    assert_eq!((at(&v, "next"), at(&v, "f"), at(&v, "m"), at(&v, "b")), (126, 120, 210, 90));
    let w = go(&v, "clip_trim lake end=-1s ripple=true").video;
    assert_eq!(
        (at(&w, "canoe"), at(&w, "next"), at(&w, "f"), at(&w, "m"), at(&w, "b")),
        (90, 96, 90, 180, 60)
    );
    let w = go(&v, "marker_set \"Music opens up\" at=2s").video;
    assert_eq!(at(&w, "m"), 30);
    // Moved by itself it keeps its new distance.
    let w = go(&v, "clip_move next by=1s\nclip_move lake to=1s over=true").video;
    assert_eq!(at(&w, "next"), 186);
    // A word that is said.
    let mut q = (*film()).clone();
    q.main.clip_mut("lake").unwrap().words =
        [("Such", 0.0), ("dry", 1.0), ("wood,", 1.5), ("dry", 2.5)]
            .map(|(t, at)| Word { text: t.into(), at })
            .into();
    let w = go(&Arc::new(q), "clip_add text=WOOD at=on:word(\"wood\") length=1s id=w\nclip_add text=DRY at=on:word(\"dry\", 2)-3f length=1s id=d").video;
    assert_eq!((at(&w, "w"), at(&w, "d")), (45, 72));
}

/// What lies in a stretch of time that goes is gone, unless it hangs on
/// something that stays.
/// Found by chance: each of them pushed the next one along, for ever.
#[test]
fn ties_never_make_a_ring() {
    let v = go(&film(), "clip_move canoe to=after:lake\nclip_move forest to=after:canoe\nclip_move lake to=after:forest").video;
    // The one that something was tied to last stays; the others hang on it.
    let (lake, canoe, forest) = (clip(&v, "lake"), clip(&v, "canoe"), clip(&v, "forest"));
    assert!(forest.tied.is_none(), "{}", seen(&v));
    assert_eq!((lake.at, canoe.at), (forest.end(), lake.end()), "{}", seen(&v));
    // The same written by hand in the file.
    let ring = crate::file::write(&v).replace(
        "\"at\": 210, \"length\": 60",
        "\"at\": 210, \"length\": 60, \"tied\": { \"after\": \"canoe\" }",
    );
    let r = crate::file::read(&ring).unwrap();
    assert_eq!(r.hints.len(), 1, "{:?}", r.hints);
    assert!(r.hints[0].message.contains("hang on it"), "{:?}", r.hints);
}

#[test]
fn a_tie_is_stronger_than_a_cut() {
    let v = go(&film(), "clip_add text=A at=before:canoe length=20f id=a; clip_add text=B at=with:a length=10f id=b; clip_add text=C at=3.2s length=10f id=c; clip_add text=D at=with:c length=5f id=d").video;
    let w = go(&v, "clip_trim lake end=-1s ripple=true").video;
    assert_eq!((clip(&w, "a").at, clip(&w, "a").length, clip(&w, "b").at), (70, 20, 70));
    assert!(w.clip("c").is_none() && w.clip("d").is_none(), "{}", seen(&w));
}

#[test]
fn words_without_a_name() {
    let v = film();
    let same = |a: &str, b: &str| assert_eq!(seen(&go(&v, a).video), seen(&go(&v, b).video), "{a}");
    same("speed_set canoe 0.5", "speed_set clip=canoe speed=0.5");
    same("speed_set where=\"track=picture\" 2", "speed_set where=\"track=picture\" speed=2");
    same("clip_move hello 0:20", "clip_move clip=hello to=0:20");
    same("title_add HI 0:20 id=x", "title_add text=HI at=0:20 id=x");
    assert_eq!(no(&v, "clip_remove canoe lake").code, "bad_syntax");
    assert_eq!(no(&v, "speed_set canoe 2 3").code, "bad_syntax");
    for (name, second) in crate::args::SECOND {
        let c = COMMANDS.iter().find(|c| c.spec.name == *name).unwrap_or_else(|| panic!("{name}"));
        let p = c.spec.params.iter().position(|p| p.name == *second);
        assert!(p.is_some_and(|p| p > 0), "{name} {second}");
    }
}

#[test]
fn setting_one_or_many() {
    let v = film();
    let w = go(&v, "clip_set where=\"track=picture\" look=ember scale=1+0.1*n glow=0.4 fade_in=6f")
        .video;
    let s: Vec<f64> =
        ["lake", "canoe", "forest"].map(|i| clip(&w, i).value(Prop::Scale, 0.0)).into();
    assert_eq!(s, [1.0, 1.1, 1.2]);
    assert_eq!(clip(&w, "canoe").say(Say::Look), Some("ember"));
    assert_eq!(clip(&w, "canoe").effect("glow").unwrap().value("amount", 0.0), 0.4);
    assert_eq!(clip(&w, "canoe").fade_in, 6);
    // From what it is now; 0 takes a simple effect away.
    let w = go(&w, "clip_set where=\"look=ember\" scale=was*2 glow=0 look=none").video;
    assert_eq!(clip(&w, "canoe").value(Prop::Scale, 0.0), 2.2);
    assert!(clip(&w, "canoe").effects.is_empty() && clip(&w, "canoe").says.is_empty());
    // Everything at once: what does not fit one is left out there.
    let w = go(&w, "clip_set where=all opacity=0.5 volume=0.5").video;
    assert_eq!(clip(&w, "hello").value(Prop::Opacity, 0.0), 0.5);
    assert!(clip(&w, "hello").num(Prop::Volume).is_none());
    let w = go(&w, "clip_set hello text=\"BYE {n}\" colour=gold size=12").video;
    assert_eq!(
        (clip(&w, "hello").text(), clip(&w, "hello").say(Say::Colour)),
        (Some("BYE 1"), Some("#e8b84a"))
    );
    // The same again changes nothing.
    assert!(!go(&w, "clip_set hello size=12").changed);
    assert!(go(&w, "clip_set hello size=13").changed);
}

#[test]
fn moving() {
    let v = film();
    let w = go(&v, "clip_move hello to=0:01").video;
    assert_eq!(clip(&w, "hello").at, 30);
    let w = go(&v, "clip_move forest by=1s").video;
    assert_eq!(clip(&w, "forest").at, 240);
    // Into another one: it gets a layer above.
    let d = go(&v, "clip_move forest to=1s");
    assert!(seen(&d.video).contains("overlay:forest@30+60"), "{}", seen(&d.video));
    assert!(d.said[0].text.contains("another one"), "{}", d.said[0].text);
    // Another order; the title over canoe goes with it.
    let d = go(&v, "clip_move canoe before=lake");
    assert_eq!(
        seen(&d.video),
        "titles:hello@15+60 picture:canoe@0+90 picture:lake@90+120 picture:forest@210+60"
    );
    assert!(d.said[0].text.contains("came along"));
    let w = go(&v, "clip_move lake after=forest").video;
    assert_eq!(
        seen(&w),
        "titles:hello@15+60 picture:canoe@0+90 picture:forest@90+60 picture:lake@150+120"
    );
    // Linked clips come along, unless they are told not to.
    let v = go(&v, "clip_add source=voice-1 at=4s length=2s id=v\nclip_link [v, hello]").video;
    let w = go(&v, "clip_move v by=1s").video;
    assert_eq!((clip(&w, "v").at, clip(&w, "hello").at), (150, 165));
    let w = go(&v, "clip_move v by=1s alone=true").video;
    assert_eq!((clip(&w, "v").at, clip(&w, "hello").at), (150, 135));
    // Many, each at its own time; and never before the start.
    let w = go(&v, "clip_move where=\"track=picture\" to=n*10s").video;
    assert_eq!((clip(&w, "lake").at, clip(&w, "canoe").at, clip(&w, "forest").at), (0, 300, 600));
    let w = go(&v, "clip_move [lake, canoe] by=-5s").video;
    assert_eq!((clip(&w, "lake").at, clip(&w, "canoe").at), (0, 120));
    // To another layer, also one that is new.
    let w = go(&v, "clip_move hello track=\"titles 2\"").video;
    assert!(seen(&w).starts_with("titles 2:hello@135+60"), "{}", seen(&w));
    let w = go(&v, "clip_move canoe track=overlay").video;
    assert!(seen(&w).contains("overlay:canoe@120+90"), "{}", seen(&w));
    // `at` means `to` here, but not both of them.
    let w = go(&film(), "clip_move canoe at=20s").video;
    assert!(w.same(&go(&film(), "clip_move canoe to=20s").video));
    let w = go(&film(), "clip_copy canoe at=20s").video;
    assert!(w.same(&go(&film(), "clip_copy canoe to=20s").video));
    assert_eq!(no(&film(), "clip_move canoe at=20s to=21s").code, "twice");
    assert_eq!(no(&film(), "motion_add canoe at=20s x=1").code, "unknown_setting");
}

#[test]
fn trimming_knows_what_the_source_has() {
    let v = go(&film(), "clip_slip canoe by=2s").video;
    assert_eq!(clip(&v, "canoe").from, 60.0);
    let w = go(&v, "clip_trim canoe start=1s").video;
    assert_eq!(
        (clip(&w, "canoe").at, clip(&w, "canoe").length, clip(&w, "canoe").from),
        (150, 60, 90.0)
    );
    // Backwards there is the clip before it.
    let d = go(&v, "clip_trim canoe start=-1s");
    assert_eq!(clip(&d.video, "canoe").at, 120);
    assert!(d.said[0].text.contains("could not go as far"), "{}", d.said[0].text);
    // With ripple there is room, and it takes from the source.
    let w = go(&v, "clip_trim canoe start=-1s ripple=true").video;
    assert_eq!(
        seen(&w),
        "titles:hello@165+60 picture:lake@0+120 picture:canoe@120+120 picture:forest@240+60"
    );
    assert_eq!(clip(&w, "canoe").from, 30.0);
    let w = go(&v, "clip_trim canoe start=1s ripple=true").video;
    assert_eq!(
        seen(&w),
        "titles:hello@120+45 picture:lake@0+120 picture:canoe@120+60 picture:forest@180+60"
    );
    let w = go(&v, "clip_trim canoe length=1s ripple=true").video;
    assert!(seen(&w).contains("picture:canoe@120+30 picture:forest@150+60"), "{}", seen(&w));
    // To the end of the source and not further.
    let d = go(&v, "clip_trim forest length=100s");
    assert_eq!(clip(&d.video, "forest").length, 900);
    assert!(d.said[0].text.contains("could not go as far"));
    // Many at once, by a sum with what they are now.
    let w = go(&v, "clip_trim where=\"track=picture\" length=was*0.5 ripple=true").video;
    assert!(
        seen(&w).ends_with("picture:lake@0+60 picture:canoe@60+45 picture:forest@105+30"),
        "{}",
        seen(&w)
    );
    let w = go(&v, "clip_remove canoe; clip_trim lake length=to:next").video;
    assert_eq!(clip(&w, "lake").length, 210);
}

#[test]
fn cutting_sliding_rolling() {
    let v = film();
    let d = go(&v, "clip_split at=5s");
    assert_eq!(d.said[0].clips.len(), 2);
    let w = go(&v, "clip_split at=1s,2s clip=lake").video;
    assert!(
        seen(&w).contains("picture:lake@0+30 picture:lake-1@30+30 picture:lake-2@60+60"),
        "{}",
        seen(&w)
    );
    assert_eq!(clip(&w, "lake-2").from, 60.0);
    let v = go(&v, "clip_slip where=\"track=picture\" by=5s").video;
    let w = go(&v, "clip_roll after=lake by=1s").video;
    assert!(seen(&w).ends_with("picture:lake@0+150 picture:canoe@150+60 picture:forest@210+60"));
    assert_eq!(clip(&w, "canoe").from, 180.0);
    let w = go(&v, "clip_roll at=0:04 to=3s").video;
    assert!(seen(&w).ends_with("picture:lake@0+90 picture:canoe@90+120 picture:forest@210+60"));
    let w = go(&v, "clip_slide canoe by=-10f").video;
    assert!(seen(&w).ends_with("picture:lake@0+110 picture:canoe@110+90 picture:forest@200+70"));
    assert_eq!((clip(&w, "canoe").from, clip(&w, "forest").from), (150.0, 140.0));
    // Backwards too.
    let r = go(&v, "clip_reverse lake").video;
    let w = go(&r, "clip_split at=1s clip=lake").video;
    let (a, b) = (clip(&w, "lake"), clip(&w, "lake-1"));
    let whole = clip(&r, "lake");
    assert_eq!(a.source_at(0.0), whole.source_at(0.0));
    assert_eq!(b.source_at(0.0), whole.source_at(30.0));
}

#[test]
fn removing_and_gaps() {
    let v = film();
    let w = go(&v, "clip_remove canoe").video;
    assert_eq!(seen(&w), "titles:hello@135+60 picture:lake@0+120 picture:forest@210+60");
    let d = go(&v, "clip_remove canoe close=true");
    assert_eq!(seen(&d.video), "picture:lake@0+120 picture:forest@120+60");
    assert!(d.said[0].text.contains("One clip that lay wholly in that time"), "{}", d.said[0].text);
    let w = go(&w, "gap_close").video;
    assert_eq!(seen(&w), "picture:lake@0+120 picture:forest@120+60");
    let w = go(&v, "clip_remove where=all").video;
    assert!(w.main.is_empty());
    // A voice takes its line along.
    let w = go(&v, "clip_add source=voice-1 at=0 id=v; subtitle_add \"Hello\" at=0 length=2s id=l; clip_link [v, l]; clip_remove v").video;
    assert!(w.clip("l").is_none());
}

#[test]
fn copies_replacements_links() {
    let v = go(&film(), "clip_set canoe look=ember scale=1.2").video;
    let w = go(&v, "clip_copy canoe count=2 to=20s").video;
    let l: Vec<i64> = w
        .main
        .clips()
        .filter(|(_, c)| c.source().is_some_and(|s| &**s == "canoe"))
        .map(|(_, c)| c.at)
        .collect();
    assert_eq!(l, [120, 600, 690]);
    let w = go(&v, "clip_replace canoe source=stars").video;
    let c = clip(&w, "canoe");
    assert_eq!(
        (c.at, c.length, c.say(Say::Look), c.value(Prop::Scale, 0.0)),
        (120, 90, Some("ember"), 1.2)
    );
    assert_eq!(c.source().map(|s| &**s), Some("stars"));
    // The sound of a picture becomes a clip of its own.
    let w = go(&v, "clip_unlink lake").video;
    assert!(seen(&w).contains("effects:lake-sound-"), "{}", seen(&w));
    assert_eq!(clip(&w, "lake").value(Prop::Volume, 0.0), 0.0);
    assert_eq!(no(&v, "clip_unlink canoe").code, "does_not_fit");
}

#[test]
fn speed_keeps_the_same_part() {
    let v = film();
    let w = go(&v, "speed_set canoe 0.5").video;
    let c = clip(&w, "canoe");
    assert_eq!((c.length, c.travel(c.length as f64)), (180, 90.0));
    assert_eq!(clip(&w, "forest").at, 300);
    let w = go(&w, "speed_set canoe speed=2").video;
    assert_eq!((clip(&w, "canoe").length, clip(&w, "forest").at), (45, 165));
    let w = go(&v, "speed_set canoe length=6s").video;
    assert_eq!(clip(&w, "canoe").value(Prop::Speed, 0.0), 0.5);
    let w = go(&v, "speed_set canoe speed=2 keep=true").video;
    assert_eq!((clip(&w, "canoe").length, clip(&w, "forest").at), (90, 210));
    // Through clip_set and for many at once.
    let w = go(&v, "clip_set where=\"track=picture\" speed=2").video;
    assert!(
        seen(&w).ends_with("picture:lake@0+60 picture:canoe@60+45 picture:forest@105+30"),
        "{}",
        seen(&w)
    );
    let d = go(&v, "clip_freeze lake at=2s length=1s");
    let id = &d.said[0].clips[0];
    let c = clip(&d.video, id);
    assert_eq!((c.at, c.length, c.from, c.value(Prop::Speed, 0.0)), (60, 30, 60.0, 0.0));
    assert_eq!(clip(&d.video, "canoe").at, 150);
}

#[test]
fn keyframes_and_paths() {
    let v = film();
    let d = go(&v, "key_set lake at=start scale=1");
    assert!(d.said[0].text.contains("one keyframe"), "{}", d.said[0].text);
    let w = go(&d.video, "key_set lake at=0:02 scale=1.2 ease=steady").video;
    assert_eq!(clip(&w, "lake").value(Prop::Scale, 30.0), 1.1);
    let w = go(&w, "key_set lake at=50% scale=was+1").video;
    assert_eq!(clip(&w, "lake").value(Prop::Scale, 60.0), 2.2);
    let w = go(
        &v,
        "key_set canoe scale=[[0, 1], [1s, 1.5, steady], [end, 2]] blur=[[start, 1], [10f, 0]]",
    )
    .video;
    let c = clip(&w, "canoe");
    assert_eq!((c.value(Prop::Scale, 15.0), c.value(Prop::Scale, 90.0)), (1.25, 2.0));
    assert_eq!(c.effect("blur").unwrap().value("amount", 10.0), 0.0);
    let w = go(&w, "key_remove canoe what=scale").video;
    assert!(clip(&w, "canoe").num(Prop::Scale).is_none());
    assert!(clip(&w, "canoe").moves());
    let w = go(&w, "key_remove canoe").video;
    assert!(!clip(&w, "canoe").moves());
    // To a place: it starts from where it is.
    let w = go(&v, "motion_add canoe from=5s to=6s x=0.5 opacity=0").video;
    let c = clip(&w, "canoe");
    assert_eq!(
        (
            c.value(Prop::X, 0.0),
            c.value(Prop::X, 30.0),
            c.value(Prop::X, 60.0),
            c.value(Prop::X, 80.0)
        ),
        (0.0, 0.0, 0.5, 0.5)
    );
    assert_eq!(c.value(Prop::Opacity, 45.0), 0.5);
    // Along a path, for each its own.
    let w = go(&v, "motion_add where=\"track=picture\" x=0.1*n+0.3*sin(6.283185*t) step=5f").video;
    let c = clip(&w, "canoe");
    assert!((c.value(Prop::X, 90.0 / 4.0) - 0.4).abs() < 0.02, "{}", c.value(Prop::X, 22.5));
    assert_eq!(c.num(Prop::X).unwrap().list().len(), 19);
    // One after the other.
    let w =
        go(&v, "motion_add where=\"track=picture\" from=start to=start+10f delay=0.1*n opacity=0")
            .video;
    let k = clip(&w, "forest").num(Prop::Opacity).unwrap().list();
    assert_eq!((k[0].at, k[1].at, k[1].value), (6, 16, 0.0));
    let w = go(&v, "key_set canoe at=end-1s scale=2; key_set canoe at=\"50% + 3f\" x=0.2").video;
    let c = clip(&w, "canoe");
    assert_eq!(
        (c.num(Prop::Scale).unwrap().list()[0].at, c.num(Prop::X).unwrap().list()[0].at),
        (60, 48)
    );
}

#[test]
fn a_list_moves() {
    let keys = |v: &Video, id: &str, p: Prop| -> Vec<(i64, f64, Ease)> {
        let n = clip(v, id).num(p).unwrap_or_else(|| panic!("{id} has no {p:?}"));
        n.list().iter().map(|k| (k.at, k.value, k.ease)).collect()
    };
    let even = Ease::default();
    // Only the values: spread evenly, each clip by its own length.
    let v = go(&empty(), "clip_add source=lake,canoe length=2s+n*1s scale=[1, 1.5, 1.2]").video;
    assert_eq!(keys(&v, "lake-1", Prop::Scale), [(0, 1.0, even), (30, 1.5, even), (60, 1.2, even)]);
    assert_eq!(
        keys(&v, "canoe-2", Prop::Scale),
        [(0, 1.0, even), (45, 1.5, even), (90, 1.2, even)]
    );
    // With times, in any order, with an ease, and with parts of the clip.
    let v =
        go(&film(), "clip_set lake scale=[[1s, 1.3, snap], [0, 1], [end, 1.1]] opacity=0.5").video;
    assert_eq!(
        keys(&v, "lake", Prop::Scale),
        [(0, 1.0, even), (30, 1.3, Ease::Snap), (120, 1.1, even)]
    );
    assert!(keys(&v, "lake", Prop::Opacity).is_empty());
    let v = go(&v, "clip_set lake,canoe x=[[25%, 0], [75%, 0.2]]").video;
    // The canoe is 90 pictures long.
    assert_eq!(keys(&v, "canoe", Prop::X), [(23, 0.0, even), (68, 0.2, even)]);
    // An effect by its short word, a whole layer, and off again with one value.
    let v =
        go(&v, "clip_set lake blur=[0, 0.4]\nlayer_add look=ember amount=[0, 1] at=0 length=2s");
    let blur = &clip(&v.video, "lake").effects[0].nums[0].1;
    assert_eq!((blur.at(0.0), blur.at(120.0)), (0.0, 0.4));
    let layer = v.video.main.clips().find(|(_, c)| matches!(c.what, What::Layer)).unwrap().1;
    assert_eq!(keys(&v.video, &layer.id, Prop::Amount).len(), 2);
    let v = go(&v.video, "clip_set lake scale=1.1 blur=0").video;
    assert_eq!(clip(&v, "lake").num(Prop::Scale), Some(&Num::Still(1.1)));
    // What cannot be: said with what would be right.
    for (t, code, part) in [
        ("clip_set lake scale=[1, big]", "bad_value", "`big` is not a number"),
        ("clip_set lake scale=[[0, 1, snap, 3]]", "bad_value", "[when, value, ease]"),
        ("clip_set lake scale=[[0, 1], 2]", "bad_value", "[when, value]"),
        ("clip_set lake opacity=[0, 7]", "out_of_range", "opacity goes from 0 to 1"),
        ("clip_set lake scale=[[0, 1, wobble]]", "bad_value", "wobble"),
        ("clip_set lake speed=[1, 2]", "bad_value", "key_set"),
    ] {
        let e = no(&film(), t);
        let all = format!("{} {}", e.message, e.fix);
        assert!(e.code == code && all.contains(part), "{t}: {} {all}", e.code);
    }
}

#[test]
fn steps_are_called_by_what_changed() {
    let v = go(&film(), "effect_add canoe blur").video;
    for (text, label) in [
        ("clip_set lake opacity=0.5", "Opacity: lake"),
        ("clip_set lake x=0.1 y=0.2", "Place: lake"),
        ("clip_set lake scale=[1, 1.2]", "Size: lake"),
        ("clip_set lake look=ember", "Look: lake"),
        ("clip_set lake glow=0.4", "Glow: lake"),
        ("clip_set lake look=ember amount=0.5", "Look: lake"),
        ("clip_set lake look=ember light=0.5", "Changed: lake"),
        ("clip_set lake speed=2", "Speed: lake"),
        ("clip_set lake fade_in=6f", "Fade in: lake"),
        ("clip_set lake fade_in=6f opacity=0.5", "Changed: lake"),
        ("clip_set hello text=BYE", "Text: BYE"),
        ("clip_set hello style=pop weight=0 spacing=0", "Style: HELLO"),
        ("effect_add lake glow", "Glow: lake"),
        ("effect_set canoe blur amount=0.2", "Blur: canoe"),
        ("clip_set lake opacity=0.5\nclip_remove canoe", "Changed: lake and one more"),
    ] {
        assert_eq!(go(&v, text).label, label, "{text}");
    }
}

#[test]
fn a_name_with_a_line_stands_low_at_the_left() {
    let v = film();
    let place = |v: &Video, id: &str| {
        let c = clip(v, id);
        [Prop::X, Prop::Y, Prop::Size].map(|p| c.value(p, 0.0))
    };
    let w = go(
        &v,
        "title_add Mira sub=Guide style=lower at=0 length=1s id=a\n\
                    title_add Tom style=lower y=0.2 at=2s length=1s id=b",
    )
    .video;
    assert_eq!((place(&w, "a"), place(&w, "b")), ([0.07, 0.8, 5.5], [0.07, 0.2, 5.5]));
    // Another style, and it stands where titles stand; what was chosen stays.
    let w = go(&w, "clip_set [a, b] style=rise").video;
    assert_eq!((place(&w, "a"), place(&w, "b")), ([0.5, 0.45, 8.0], [0.5, 0.2, 8.0]));
    let w = go(&w, "clip_set a x=0.3\nclip_set a style=lower").video;
    assert_eq!(place(&w, "a"), [0.3, 0.8, 5.5]);
}

#[test]
fn effects_and_layers() {
    let v = film();
    let w = go(&v, "effect_add where=\"track=picture\" kind=spot x=0.2+0.1*n radius=0.5").video;
    let e = clip(&w, "canoe").effect("spot").unwrap();
    assert!((e.value("x", 0.0) - 0.3).abs() < 1e-9);
    assert_eq!((e.value("radius", 0.0), e.value("amount", 0.0)), (0.5, 0.5));
    let w = go(&w, "effect_set canoe kind=spot at=start amount=0; effect_set canoe kind=spot at=end amount=1; effect_add canoe glow; effect_set canoe glow to=1").video;
    let c = clip(&w, "canoe");
    assert_eq!(&*c.effects[0].kind, "glow");
    assert_eq!(c.effect("spot").unwrap().value("amount", 45.0), 0.5);
    let w = go(&w, "effect_set canoe spot off=true").video;
    assert!(clip(&w, "canoe").effect("spot").unwrap().off);
    let w = go(&w, "effect_remove where=all spot").video;
    assert!(w.main.clips().all(|(_, c)| c.effect("spot").is_none()));
    let w = go(
        &v,
        "layer_add ember amount=0.35 length=6s id=warm; layer_add glow=0.3 at=1s length=to:end",
    )
    .video;
    let s = seen(&w);
    assert!(s.contains("overlay 2:layer-1@30+240 overlay:warm@0+180"), "{s}");
    assert_eq!(clip(&w, "warm").value(Prop::Amount, 0.0), 0.35);
    let w =
        go(&v, "layer_add vignette length=2s; layer_add \"Film grain\" amount=0.6 blur=0.1").video;
    assert_eq!(clip(&w, "vignette-1").effect("vignette").unwrap().value("amount", 0.0), 0.4);
    let c = clip(&w, "grain-2");
    assert_eq!((c.effects.len(), c.effect("grain").unwrap().value("amount", 0.0)), (2, 0.6));
    assert_eq!(c.num(Prop::Amount), None);
    assert_eq!(no(&v, "layer_add vignete").code, "bad_value");
    // On a layer that is named, as long as there is room.
    let w = go(&v, "layer_add ember length=2s id=x\nlayer_add mono length=1s id=y").video;
    assert!(seen(&w).contains("overlay 2:y@0+30"));
    let w = go(&w, "layer_add faded at=3s length=1s id=z track=\"overlay 2\"").video;
    assert!(seen(&w).contains("overlay 2:y@0+30 overlay 2:z@90+30"), "{}", seen(&w));
    assert_eq!(no(&w, "layer_add glow length=2s track=\"overlay 2\"").code, "taken");
    assert_eq!(no(&w, "layer_add glow track=titles").code, "does_not_fit");
}

#[test]
fn transitions_sit_on_cuts() {
    let v = film();
    let of = |v: &Video| -> Vec<(String, i64)> {
        v.main
            .tracks
            .iter()
            .flat_map(|t| &t.transitions)
            .map(|x| (x.kind.to_string(), x.length))
            .collect()
    };
    let w = go(&v, "transition_add").video;
    assert_eq!(of(&w), [("dissolve".to_string(), 18), ("dissolve".to_string(), 18)]);
    let w = go(&v, "transition_add whip between=[canoe, lake] length=10s").video;
    assert_eq!(of(&w), [("whip".to_string(), 72)]);
    let w = go(&w, "transition_set at=0:04.5 kind=dip length=12f").video;
    assert_eq!(of(&w), [("dip".to_string(), 12)]);
    // The cut is gone, and with it the transition.
    let x = go(&w, "clip_move canoe by=20s").video;
    assert_eq!(of(&x), []);
    let x = go(&w, "clip_split at=1s clip=lake").video;
    assert_eq!(of(&x).len(), 1);
    assert_eq!(of(&go(&w, "transition_remove").video), []);
    assert_eq!(no(&v, "transition_add at=0:01.5").code, "not_found");
    assert_eq!(no(&v, "transition_set kind=dip").code, "not_found");
}

#[test]
fn comps_from_commands() {
    let v = film();
    let d = go(&v, "comp_make name=Opening where=\"track=picture\"");
    assert_eq!(d.video.comps.len(), 1);
    assert_eq!(d.video.main.count(), 2);
    let v = d.video;
    // Work inside it by its name, or by opening it.
    let w = go(
        &v,
        "clip_set in=Opening where=all look=mono\ncomp_open Opening\nclip_trim lake length=1s\ncomp_close\nclip_add text=X at=0 id=x",
    );
    assert_eq!(w.open, Some(None));
    assert_eq!(clip(&w.video, "lake").length, 30);
    assert_eq!(clip(&w.video, "canoe").say(Say::Look), Some("mono"));
    assert!(w.video.main.clip("x").is_some());
    let w = go(&v, "comp_open Opening; clip_add text=IN at=0 id=in");
    assert!(w.video.comps[0].place.clip("in").is_some());
    assert!(matches!(&w.open, Some(Some(_))));
    // Used twice, then with a comp of its own.
    let w = go(&v, "clip_add source=Opening id=again").video;
    assert_eq!(clip(&w, "again").length, 270);
    let w = go(&w, "comp_own again; comp_rename \"Opening 2\" to=Ending").video;
    let names: Vec<&str> = w.comps.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Opening", "Ending"]);
    // Taken apart, everything is back.
    let w = go(&v, "comp_unpack Opening").video;
    assert_eq!(seen(&w), seen(&film()));
    assert!(w.comps.is_empty());
    // An empty one that is filled; its clip gets as long as what is in it.
    let w = go(&v, "comp_make name=Empty at=20s\nclip_add in=Empty source=stars length=7s").video;
    let long = w.main.clips().find(|(_, c)| c.at == 600).unwrap().1.length;
    assert_eq!(long, 210);
    // Never inside itself.
    let e = no(&v, "clip_add in=Opening source=Opening");
    assert_eq!(e.code, "inside_itself");
    let d = go(&v, "comp_remove Opening");
    assert_eq!((seen(&d.video), d.said[0].gone.len()), ("titles:hello@135+60".into(), 1));
}

#[test]
fn subtitles() {
    let v = empty();
    let w = go(&v, "clip_add source=voice-1 at=1s id=a; clip_add source=voice-2 at=8s id=b\nsubtitles_from_text \"There is a lake that no map shows.\\nYou reach it at dusk, by canoe.\"").video;
    let l = w.main.of_kind(Kind::Subtitles);
    assert_eq!(l.len(), 2);
    assert_eq!((l[0].1.at, l[0].1.end(), l[1].1.at, l[1].1.end()), (30, 180, 240, 360));
    assert_eq!(l[0].1.words.len(), 8);
    let w = go(&v, "subtitles_import media/de.srt track=\"subtitles 2\"").video;
    assert_eq!(seen(&w), "subtitles 2:line-1@30+45 subtitles 2:line-2@90+30");
    let w = go(&w, "subtitle_split line-1 before=there").video;
    assert_eq!(
        (clip(&w, "line-1").text(), clip(&w, "line-3").text()),
        (Some("Hello"), Some("there"))
    );
    let w = go(&w, "subtitle_merge [line-1, line-3]").video;
    assert_eq!(clip(&w, "line-1").text(), Some("Hello there"));
    assert_eq!((clip(&w, "line-1").at, clip(&w, "line-1").end()), (30, 75));
    let w = go(&w, "subtitles_style word at=0.8").video;
    assert_eq!((w.subtitles.as_str(), w.subtitles_at), ("word", Some(0.8)));
    // Without any voice they are spread.
    let w = go(&v, "subtitles_from_text \"One. Two is a little longer than one.\" at=2s until=6s")
        .video;
    let l = w.main.of_kind(Kind::Subtitles);
    assert_eq!((l[0].1.at, l.last().unwrap().1.end()), (60, 180));
}

/// Everybody speaks: the voice, a line of subtitles, a picture under it, music.
pub(crate) fn talk() -> Arc<Video> {
    let mut v = (*go(&empty(), "clip_add source=lake length=5s id=lake\nclip_add source=canoe length=3s id=canoe\nclip_add source=voice-1 at=0 id=v\nclip_add source=song at=0 id=song\nsubtitle_add \"Find um dry wood um before dark\" at=0 length=5s id=l").video).clone();
    let words: Arc<[Word]> = [
        ("Find", 0.0),
        ("um", 1.0),
        ("dry", 1.5),
        ("wood", 2.0),
        ("um", 3.0),
        ("before", 3.5),
        ("dark", 4.0),
    ]
    .map(|(t, at)| Word { text: t.into(), at })
    .into();
    v.main.clip_mut("v").unwrap().words = Arc::clone(&words);
    v.main.clip_mut("l").unwrap().words = words;
    Arc::new(v)
}

#[test]
fn cutting_by_words() {
    let v = talk();
    let d = go(&v, "words_cut um");
    let w = &d.video;
    assert_eq!(d.said[0].count, 2);
    assert_eq!(clip(w, "l").text(), Some("Find dry wood before dark"));
    let at: Vec<f64> = clip(w, "l").words.iter().map(|w| w.at).collect();
    assert_eq!(at, [0.0, 1.0, 1.5, 2.5, 3.0]);
    assert_eq!(clip(w, "l").length, 120);
    assert_eq!(clip(w, "canoe").at, 120);
    // Picture and voice have cuts there, the music has none.
    assert_eq!(w.main.of_kind(Kind::Voice).len(), 3);
    assert_eq!(w.main.of_kind(Kind::Music).len(), 1);
    assert_eq!(w.main.of_kind(Kind::Music)[0].1.length, 210);
    let w = go(&v, "words_cut \"um\" nth=2").video;
    assert_eq!(clip(&w, "l").text(), Some("Find um dry wood before dark"));
    let w = go(&v, "words_cut \"before dark|find\"").video;
    assert_eq!(clip(&w, "l").text(), Some("um dry wood um"));
    let e = no(&v, "words_cut woood");
    assert_eq!(e.did_you_mean, ["wood"]);
    let e = no(&film(), "words_cut um");
    assert!(e.message.contains("No clip has words"), "{e}");
}

#[test]
fn layers_by_command() {
    let v = film();
    let w = go(&v, "track_add titles count=2 name=Credits").video;
    assert_eq!(w.main.top(Kind::Titles), 3);
    let w = go(&w, "clip_move hello track=\"Credits 2\"; track_set Credits hidden=true; track_set titles locked=true").video;
    assert!(seen(&w).starts_with("titles 3:hello"), "{}", seen(&w));
    assert!(w.main.tracks.iter().filter(|t| t.id.kind == Kind::Titles).all(|t| t.head.locked));
    let e = no(&w, "clip_set hello size=9");
    assert_eq!(e.code, "locked");
    // What is locked stays; the rest is done and it is said.
    let d = go(&w, "clip_set where=all opacity=0.5");
    assert!(d.said[0].text.contains("on locked layers stayed"), "{}", d.said[0].text);
    let w = go(&v, "track_add overlay; track_move titles below=overlay").video;
    let order: Vec<String> = w.main.tracks.iter().map(|t| t.id.to_string()).collect();
    assert_eq!(order[..5], ["subtitles", "overlay 2", "overlay", "titles", "picture"]);
    let w = go(&w, "track_move music below=effects").video;
    assert_eq!(w.main.tracks.last().unwrap().id.kind, Kind::Music);
    assert_eq!(no(&w, "track_move music above=picture").code, "does_not_fit");
    assert_eq!(no(&w, "track_move titles below=voice").code, "does_not_fit");
    assert_eq!(no(&w, "track_move picture above=titles").code, "does_not_fit");
    let d = go(&w, "track_remove titles");
    // What went with it is named, so that it can be shown.
    assert_eq!((&*d.said[0].gone, &*d.label), (&["hello".into()][..], "Layer removed: HELLO"));
    assert!(d.video.clip("hello").is_none());
    let w = go(&v, "sound_duck by=9").video;
    assert_eq!(w.main.track(TrackId::first(Kind::Music)).unwrap().head.duck, Some(-9.0));
    let w = go(&w, "sound_duck by=0").video;
    assert_eq!(w.main.track(TrackId::first(Kind::Music)).unwrap().head.duck, None);
}

#[test]
fn the_video_itself() {
    let v = go(&film(), "transition_add after=lake; motion_add lake x=0.5; clip_slip canoe from=1s; marker_add at=5s name=M; clip_add text=T at=after:canoe+15f length=1s id=t").video;
    let w = go(&v, "video_set fps=60 name=\"Dusk Camp\" background=#101014 loudness=-14").video;
    assert_eq!(
        (w.rate.per_second(), w.name.as_str(), w.loudness),
        (60.0, "Dusk Camp", Some(-14.0))
    );
    assert_eq!(
        (clip(&w, "canoe").at, clip(&w, "canoe").length, clip(&w, "canoe").from),
        (240, 180, 60.0)
    );
    assert_eq!((w.main.markers[0].at, clip(&w, "t").at), (300, 450));
    assert_eq!(w.main.tracks.iter().flat_map(|t| &t.transitions).next().unwrap().length, 36);
    // There and back again is the same.
    let b = go(&w, "video_set fps=30 name=t background=black loudness=off").video;
    assert_eq!(seen(&b), seen(&v));
    assert_eq!(clip(&b, "lake").nums, clip(&v, "lake").nums);
    // 24 pictures a second: what touched still touches.
    let w = go(&v, "video_set fps=24").video;
    assert_eq!(clip(&w, "lake").end(), clip(&w, "canoe").at);
    let v = go(&v, "subtitle_add Hi at=0").video;
    let w = go(&v, "frame_to 9:16").video;
    assert_eq!((w.size, w.subtitles.as_str()), ([1080, 1920], "big"));
    let w = go(&v, "frame_to 19:6").video;
    assert_eq!(w.size, [3420, 1080]);
}

#[test]
fn files_become_sources() {
    let v = empty();
    let d = go(
        &v,
        "clip_add source=\"media/New Shot.mp4\" length=2s\nclip_add source=\"media/New Shot.mp4\" length=2s\nclip_add source=music/theme.mp3",
    );
    let w = &d.video;
    assert!(w.source("new-shot").is_some() && w.source("theme").is_some());
    assert_eq!(w.sources.len(), v.sources.len() + 2);
    let w = go(w, "source_note new-shot \"0:02 is best\" name=Dusk; source_add scene=game/lantern.scene.json id=lamp").video;
    assert_eq!(w.source("new-shot").unwrap().label(), "Dusk");
    let l = go(&w, "clip_add source=lamp id=l").video;
    assert_eq!(clip(&l, "l").length, 120);
    assert_eq!(no(&w, "source_remove Dusk").code, "in_use");
    let d = go(&w, "source_remove Dusk clips=true");
    assert_eq!(d.video.main.of_kind(Kind::Picture).len(), 0);
    let gone = &d.said[0].gone;
    assert!(gone.len() == 2 && gone.iter().all(|id| d.video.clip(id).is_none()), "{gone:?}");
    let e = no(&w, "clip_add source=media/nothing.mp4");
    assert_eq!(e.code, "no_file");
    // A shorter file: its clips are put right.
    let d =
        go(&go(&v, "clip_add source=lake id=l").video, "source_relink lake file=media/short.mp4");
    assert_eq!(clip(&d.video, "l").length, 600);
    assert_eq!((&*d.label, &d.said[0].clips[..]), ("New file: lake", &["l".into()][..]));
    // The same file, which may be another one by now.
    let d = go(&d.video, "source_relink lake file=media/short.mp4");
    assert!(!d.changed);
    assert_eq!((&*d.label, d.said[0].clips.len()), ("Read again: short", 0));
}

#[test]
fn a_note_with_everything_that_can_be_drawn() {
    let v = film();
    let text = "note_add \"Brighter here\" at=5s marks=[{box: [0.5, 0.6, 0.1, 0.1]}, \
        { \"arrow\": [0.1, 0.2, 0.4, 0.5], \"ink\": \"#ff5d5d\" }, \
        {pen: [0.1, 0.1, 0.2, 0.1, 0.3, 0.1, 0.4, 0.1]}, {words: \"softer, please\", at: [0.2, 0.3]}]";
    let d = go(&v, text);
    assert_eq!(d.label, "Note: Brighter here");
    let n = &d.video.main.notes[0];
    let written: Vec<String> = n.marks.iter().map(crate::json::Node::write).collect();
    assert_eq!(
        written,
        [
            "{ \"box\": [0.5, 0.6, 0.1, 0.1] }",
            "{ \"arrow\": [0.1, 0.2, 0.4, 0.5], \"ink\": \"#ff5d5d\" }",
            // A straight stroke needs only its ends.
            "{ \"pen\": [0.1, 0.1, 0.4, 0.1] }",
            "{ \"words\": \"softer, please\", \"at\": [0.2, 0.3] }",
        ]
    );
    assert_eq!(crate::marks::all(&n.marks).len(), 4);
    // It is in the file as it is here, with its answer.
    let done = go(&d.video, "note_done all answer=\"It is.\"").video;
    let read = crate::file::read(&crate::file::write(&done)).unwrap();
    assert_eq!((&*read.video.main.notes, &read.hints[..]), (&*done.main.notes, &[][..]));
    // The drawing alone says enough; nothing at all does not.
    let d = go(&v, "note_add at=5s marks=[{box: [0.5, 0.6, 0.1, 0.1]}]");
    assert_eq!((&*d.label, &*d.video.main.notes[0].say), ("Note: 0:05", ""));
    assert_eq!(run(&v, &NoWorld, "note_add at=5s").unwrap_err().code, "missing");
    let e = run(&v, &NoWorld, "note_add x at=0 marks=[{star: [1, 2]}]").unwrap_err();
    assert_eq!((e.code, &*e.location), ("bad_value", "line 1: note_add marks"));
}

#[test]
fn markers_and_notes() {
    let v = film();
    let w = go(&v, "note_add \"Brighter here\" at=5s box=[0.5, 0.6, 0.1, 0.1]\nnote_add \"Whole thing is slow\" at=20s").video;
    let n = &w.main.notes[0];
    assert_eq!(
        (n.clip.as_deref(), n.at, n.marks[0].write()),
        (Some("canoe"), 30, "{ \"box\": [0.5, 0.6, 0.1, 0.1] }".into())
    );
    assert_eq!(w.main.notes[1].clip, None);
    let id = n.id.to_string();
    let d = go(&w, &format!("note_done {id} answer=\"The fire is brighter\""));
    assert_eq!(d.label, "Note done: Brighter here");
    let w = d.video;
    let n = &w.main.notes[0];
    assert_eq!((n.done, &*n.answer), (true, "The fire is brighter"));
    // Open again it waits for another answer.
    let d = go(&w, &format!("note_done {id} done=false"));
    assert_eq!(d.label, "Note open again: Brighter here");
    let n = &d.video.main.notes[0];
    assert_eq!((n.done, &*n.answer), (false, ""));
    let d = go(&w, "note_remove done");
    assert_eq!(d.label, "Note removed: Brighter here");
    let w = d.video;
    assert_eq!(w.main.notes.len(), 1);
    // It goes with its clip.
    let w = go(&go(&v, "note_add x clip=canoe").video, "clip_remove canoe").video;
    assert!(w.main.notes.is_empty());
    let w = go(
        &v,
        "marker_add at=cuts name=Cut; marker_set \"Cut 1\" name=First; marker_remove \"Cut 2\"",
    )
    .video;
    assert_eq!(w.main.markers.len(), 1);
    let d = go(&v, "marker_add at=1s name=Drop");
    assert_eq!(d.label, "Marker: Drop");
    assert_eq!(go(&d.video, "marker_remove Drop").label, "Marker removed: Drop");
    assert_eq!((w.main.markers[0].at, w.main.markers[0].name.as_str()), (120, "First"));
}

#[test]
fn a_step_is_named_with_whole_words() {
    let v = film();
    let label = |say: &str| go(&v, &format!("note_add \"{say}\" at=5s")).label;
    let long = "Bring the canoe closer and make the water calmer";
    assert_eq!(label(long), "Note: Bring the canoe closer and\u{2026}");
    // One end of a word is as good as another when there is only one.
    assert_eq!(label(&"o".repeat(40)), format!("Note: {}\u{2026}", "o".repeat(28)));
    assert_eq!(
        label("Bring the canoe,  closer, now it is"),
        "Note: Bring the canoe, closer, now\u{2026}"
    );
    assert_eq!(label("exactly twenty-eight letters"), "Note: exactly twenty-eight letters");
}

#[test]
fn all_or_nothing_and_said_where() {
    let v = film();
    let e = no(&v, "clip_set lake look=ember\n\nclip_set lakke look=mono");
    assert_eq!((e.code, e.location.as_str()), ("not_found", "line 3: clip_set clip"));
    assert_eq!(e.did_you_mean, ["lake"]);
    // What each wrong command is answered with.
    for (t, code, part) in [
        ("", "empty", "no command"),
        ("clip_ad source=lake", "unknown_command", "no command `clip_ad`"),
        ("clip_add source=lake atx=3", "unknown_setting", "no setting `atx`"),
        ("clip_add", "missing", "what to add"),
        ("clip_add source=laake", "not_found", "laake"),
        ("clip_add source=lake text=x", "bad_value", "Either source= or text="),
        ("clip_add source=lake scale=90", "out_of_range", "scale goes from"),
        ("clip_add source=lake look=embr", "bad_value", "no look `embr`"),
        ("clip_add source=lake size=9", "does_not_fit", "`size` cannot be set on pictures"),
        ("clip_add source=lake track=voice2", "not_found", "no layer"),
        ("clip_add source=canoe track=voice", "does_not_fit", "cannot go on voice"),
        ("clip_add source=lake track=\"overlay 5\"", "not_found", "The highest one is \"overlay\""),
        ("clip_add source=lake track=picture at=0", "", ""),
        ("clip_add text=x track=titles at=4s id=hello", "taken", "clip \"hello\" already"),
        ("clip_add text=x at=after:nobody", "not_found", "nobody"),
        ("clip_add text=x at=sometime", "bad_value", "sometime"),
        ("clip_add text=x length=-1s", "bad_value", "longer than nothing"),
        ("clip_add source=lake every=0", "bad_value", "longer than nothing"),
        ("clip_add source=lake count=99999", "bad_value", "whole number"),
        ("clip_add source=lake grid=3", "bad_value", "columns by rows"),
        ("clip_add source=lake,crickets", "does_not_fit", "two commands"),
        ("clip_set look=ember", "missing", "which clips"),
        ("clip_set lake", "missing", "what to set"),
        ("clip_set where=\"track=picture and\" glow=0.2", "", ""),
        ("clip_set where=\"nonsense\" glow=0.2", "not_found", "is not clear"),
        ("clip_set where=\"longer than 1h\" glow=0.2", "", ""),
        ("clip_set where=\"longer than 500s\" glow=0.2", "not_found", "No clip fits"),
        ("clip_set hello volume=0.5", "does_not_fit", "`volume` cannot be set on titles"),
        ("clip_set lake text=x", "does_not_fit", "None of these has words"),
        ("clip_set selected glow=0.2", "not_found", "No clip is selected"),
        ("clip_move lake", "missing", "where to"),
        ("clip_move lake to=1s by=1s", "bad_value", "not both"),
        ("clip_move lake to=after:lake", "bad_value", "hang on itself"),
        ("clip_move lake track=titles", "does_not_fit", "cannot go on titles"),
        ("clip_move hello before=lake", "does_not_fit", "not on the main picture"),
        ("clip_split at=100s", "not_found", "nothing to cut"),
        ("clip_trim lake length=0", "bad_value", "Nothing would be left"),
        ("speed_set hello 2", "does_not_fit", "has no speed"),
        ("speed_set lake 0", "out_of_range", "0.01"),
        ("key_set lake at=0:05 scale=2", "out_of_range", "None of these clips is there"),
        ("key_set lake at=0 scale=x", "bad_value", "x"),
        ("key_set lake at=0", "missing", "what moves"),
        ("motion_add lake from=2s to=1s x=1", "bad_value", "before it starts"),
        ("effect_add lake kind=glwo", "bad_value", "no effect"),
        ("effect_add lake kind=glow size=3", "unknown_setting", "no `size`"),
        ("effect_set lake kind=glow amount=0.2", "not_found", "None of these has"),
        ("transition_add dissolv", "bad_value", "no kind"),
        ("transition_add dissolve track=titles", "not_found", "no cut there"),
        ("comp_open Nowhere", "not_found", "Nowhere"),
        ("comp_make", "missing", "which clips"),
        ("clip_set in=Nowhere lake glow=1", "not_found", "Nowhere"),
        ("video_set fps=0", "bad_value", "not possible"),
        ("frame_to blob", "bad_value", "not a shape"),
        ("subtitles_style wrd", "bad_value", "no style"),
        ("marker_remove x", "not_found", "no marker"),
        ("note_done x", "not_found", "no note"),
        ("clip_add source=lake lead=x", "bad_value", "x"),
        ("clip_add text=x y=1/0", "bad_value", "no answer"),
        ("clip_set lake scale=1 scale=2", "bad_syntax", "twice"),
    ] {
        if code.is_empty() {
            // This one is fine, or says something else on another line.
            let _ = run(&v, &At(0), t);
            continue;
        }
        let e = no(&v, t);
        assert_eq!(e.code, code, "{t} → {e}");
        assert!(e.message.contains(part), "{t} → {e}");
    }
}

#[test]
fn it_says_what_it_did() {
    let v = film();
    let d = go(&v, "clip_add source=lake at=0:20 length=3s");
    assert_eq!(d.said[0].text, "Added: lake-1 (picture, 0:20 to 0:23)");
    assert_eq!(d.label, "Added: lake");
    let d =
        go(&v, "clip_set where=\"track=picture\" look=ember; clip_split at=1s; clip_remove canoe");
    assert_eq!(d.label, "Changed: 3 clips and 2 more");
    assert_eq!(d.said.iter().map(|s| s.line).collect::<Vec<_>>(), [1, 1, 1]);
}

/// The list the mockup of the page runs (its `93_many.js`), word for word
/// apart from the names of the sources.
const MANY: &[&str] = &[
    "clip_add source=lake at=0 length=11s track=picture
clip_add source=stars at=11s length=10.6s track=picture
clip_add source=camp at=21.6s length=8s track=picture
clip_add source=canoe,forest,lantern,ocean,camp,aurora at=29.6s count=11 every=12f length=12f start=2+n track=picture
clip_add source=lake at=34s length=2s track=picture
clip_set where=\"track=picture and before 29.6s\" light=-0.3 blur=0.3",
    "clip_add source=lake,canoe,forest,camp,stars,lantern,ocean,road grid=10x10 order=center at=6f every=1.5f until=21.6s start=0.9*rnd fade_in=10f",
    "motion_add where=\"track=overlay\" from=9.6s to=11.2s delay=0.008*n x=0.46*sqrt(n/count)*cos(2.4*n) y=0.42*sqrt(n/count)*sin(2.4*n) scale=0.045+0.05*sqrt(n/count)
motion_add where=\"track=overlay\" from=12s to=20.4s x=0.46*sqrt(n/count)*cos(2.4*n+1.1*t) y=0.42*sqrt(n/count)*sin(2.4*n+1.1*t)
motion_add where=\"track=overlay\" from=20.4s to=21.5s x=0 y=0 scale=0.004 ease=in
comp_make name=\"Picture wall\" where=\"track=overlay\"",
    "layer_add look=ember amount=0.35 at=0 length=29.6s",
    "clip_add text=\"lake|dusk|canoe|paddle|pines|ember\" count=60 grid=6x10 order=random at=21.8s every=2f until=29.6s x=0.14+0.144*col+0.02*rnd y=0.09+0.09*row size=2.6+1.8*rnd opacity=0.45+0.55*rnd fade_out=14f
comp_make name=\"Word field\" where=\"track=titles\"
clip_add text=\"DUSK CAMP\" at=30.4s length=5.4s style=track size=13",
    "clip_add source=still at=21.6s length=8s",
    "clip_add source=crickets,water,fire,birds count=1900 every=0.5f length=3.2s start=0.7*rnd volume=0.032 fade_in=8f fade_out=10f
comp_make name=\"Night sounds\" where=\"track=effects\"",
];

pub(crate) fn many() -> Arc<Video> {
    let mut v = empty();
    for t in MANY {
        v = go(&v, t).video;
    }
    v
}

#[test]
fn two_thousand_clips_from_eight_lines() {
    let v = many();
    let t = v.tally();
    assert_eq!((t.comps, t.clips), (3, 2078), "{t:?}");
    let wall = v.comps.iter().find(|c| c.name == "Picture wall").unwrap();
    assert_eq!(wall.place.count(), 100);
    // 1.5 pictures apart, on the frame below each.
    let mut at: Vec<i64> = wall.place.clips().map(|(_, c)| c.at).collect();
    at.sort_unstable();
    assert_eq!((at[0], at[1], at[2], at[99]), (0, 2, 3, 149));
    let words = v.comps.iter().find(|c| c.name == "Word field").unwrap();
    assert_eq!(words.place.count(), 60);
    // As text and back it is the same video.
    let text = crate::file::write(&v);
    let back = crate::file::read(&text).unwrap();
    assert!(back.hints.is_empty(), "{:?}", back.hints);
    assert!(back.video.same(&v));
}

#[test]
fn comps_lie_in_one_another_only_so_deep() {
    let mut v = film();
    let mut inner = String::from("lake");
    for n in 1..=DEEPEST {
        v = go(&v, &format!("comp_make name=\"C{n}\" clip=\"{inner}\"")).video;
        inner = v.main.clips().find(|(_, c)| c.comp().is_some()).unwrap().1.id.to_string();
        assert_eq!(v.depth(), n);
    }
    let e = no(&v, &format!("comp_make name=More clip={inner}"));
    assert_eq!((e.code, v.broken()), ("too_deep", None));
    // Next to it there is room, and a file that says otherwise is refused.
    let w = go(&v, "comp_make name=Beside clip=canoe").video;
    assert_eq!((w.depth(), w.comps.len()), (DEEPEST, DEEPEST + 1));
    let text = crate::file::write(&w);
    let first = w.comps.iter().find(|c| c.name == "Beside").unwrap();
    let deep = w.comps.iter().find(|c| c.name == format!("C{DEEPEST}")).unwrap();
    // The comp beside now shows the deepest one instead of the canoe.
    let line = text.lines().find(|l| l.contains("\"canoe\"") && l.contains("\"track\"")).unwrap();
    let more = line.replace("\"source\": \"canoe\"", &format!("\"comp\": \"{}\"", deep.id));
    assert_ne!(line, more, "{line}");
    let e = crate::file::read(&text.replace(line, &more)).unwrap_err();
    assert!(e.message.contains("more than 12 deep"), "{} {}", first.id, e.message);
}

/// To draw a comp, or to look into it, it becomes a video that can be written
/// and read, with nothing in it twice.
#[test]
fn a_comp_as_a_video_of_its_own() {
    let v = go(&film(), "comp_make name=Inner clip=lake").video;
    let inner = v.comps[0].id.clone();
    let holds = v.main.clips().find(|(_, c)| c.comp() == Some(&inner)).unwrap().1.id.clone();
    let v = go(&v, &format!("comp_make name=Outer clip={holds}")).video;
    let outer = v.comps.iter().find(|c| c.name == "Outer").unwrap().id.clone();
    for (comp, inside) in [(&outer, 1), (&inner, 0)] {
        let alone = v.alone(comp).unwrap();
        assert_eq!((alone.comps.len(), alone.broken()), (inside, None), "{comp}");
        assert_eq!(alone.main.count(), v.comp(comp).unwrap().place.count());
        let read = crate::file::read(&crate::file::write(&alone)).unwrap().video;
        assert!(read.same(&alone));
    }
    assert!(v.alone("nothing").is_none());
}

// ----- by chance -----

pub(crate) struct Dice(pub u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn to(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub(crate) fn of<'a>(&mut self, l: &[&'a str]) -> &'a str {
        l[self.to(l.len())]
    }
}

/// So many runs of a test by chance; `BHIPPI_ROUNDS=20` makes it twenty times as many.
pub(crate) fn rounds(usual: u64) -> std::ops::RangeInclusive<u64> {
    let more = std::env::var("BHIPPI_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    1..=usual * more
}

/// One command by chance, most of them ones that work.
pub(crate) fn by_chance(d: &mut Dice, v: &Video) -> String {
    let places: Vec<Option<String>> = v.places().map(|(k, _)| k.map(|k| k.to_string())).collect();
    let here = places[d.to(places.len())].clone();
    let p = v.place(here.as_deref()).unwrap();
    let all: Vec<String> = p.clips().map(|(_, c)| c.id.to_string()).collect();
    let one = |d: &mut Dice| {
        if all.is_empty() { "nobody".to_string() } else { all[d.to(all.len())].clone() }
    };
    let clip = one(d);
    // A kind of layer that has something on it.
    let full: Vec<&str> =
        p.tracks.iter().filter(|t| !t.clips.is_empty()).map(|t| t.id.kind.word()).collect();
    let which = match d.to(6) {
        0 => format!("clip=[{}, {}]", clip, one(d)),
        1 if !full.is_empty() => format!("where=\"track={}\"", d.of(&full)),
        2 => format!("where=\"longer than {}f\"", d.to(200)),
        _ => format!("clip={clip}"),
    };
    let when = match d.to(7) {
        0 => "start".into(),
        1 => "end".into(),
        2 => format!("after:{}", one(d)),
        3 => format!("with:{}+{}f", one(d), d.to(30)),
        4 => format!("before:{}", one(d)),
        _ => format!("{}f", d.to(900)),
    };
    let by = format!("{}f", d.to(120) as i64 - 60);
    let src = d.of(&[
        "lake",
        "canoe",
        "forest",
        "still",
        "crickets",
        "song",
        "voice-1",
        "water",
        "lake,canoe,forest",
    ]);
    let comp = |d: &mut Dice| match v.comps.len() {
        0 => "Nobody".to_string(),
        n => v.comps[d.to(n)].name.clone(),
    };
    let word =
        d.of(&["dry wood", "um", "One. Two. Three is long, and goes on for a while.", "HELLO"]);
    // An empty timeline is filled first.
    let mut t = match if all.len() < 3 { d.to(12) } else { d.to(62) } {
        0..=5 => format!("clip_add source={src} at={when} length={}f", 1 + d.to(200)),
        6 => format!(
            "clip_add source={src} count={} every={}f length={}f",
            1 + d.to(9),
            1 + d.to(40),
            1 + d.to(80)
        ),
        7 => format!("clip_add source={src} at={when} length={}f over=true", 1 + d.to(90)),
        8 => format!("clip_add source={src} at={when} length={}f insert=true", 1 + d.to(90)),
        9 | 10 => format!("title_add \"{word}\" at={when}"),
        11 => format!("clip_add source=\"{}\" at={when}", comp(d)),
        12..=14 => format!("clip_move {which} by={by}"),
        15 => format!("clip_move {which} to={when}"),
        16 => format!("clip_move {clip} {}={}", d.of(&["before", "after"]), one(d)),
        17 => format!("clip_move {which} to={when} over=true"),
        18 => format!(
            "clip_move {which} track=\"{} {}\"",
            d.of(&["titles", "overlay", "voice", "music"]),
            1 + d.to(3)
        ),
        19 | 20 => format!("clip_trim {which} start={by} ripple={}", d.of(&["true", "false"])),
        21 | 22 => format!("clip_trim {which} end={by} ripple={}", d.of(&["true", "false"])),
        23 => format!(
            "clip_trim {which} length={}",
            d.of(&["to:next", "to:end", "was*0.5", "3s", "1f"])
        ),
        24..=26 => format!("clip_split at={when}"),
        27 => format!("clip_split at={when} {which}"),
        28 => format!("clip_slip {which} by={by}"),
        29 => format!("clip_slide {clip} by={by}"),
        30 => format!("clip_roll after={clip} by={by}"),
        31..=33 => format!("clip_remove {which} close={}", d.of(&["true", "false", "false"])),
        34 => format!("clip_copy {which} count={}", 1 + d.to(3)),
        35 => format!("clip_copy {which} to={when}"),
        36 => format!("clip_replace {clip} source={src}"),
        37 => format!("clip_link {which}"),
        38 => format!("clip_unlink {which}"),
        39 => format!("clip_freeze {clip} at={when} length={}f", 1 + d.to(40)),
        40 => "gap_close".into(),
        41 | 42 => format!(
            "speed_set {which} speed={} keep={}",
            d.of(&["0.5", "2", "0.3", "1.7", "1"]),
            d.of(&["true", "false"])
        ),
        43 => format!("speed_set {which} length={}f", 1 + d.to(200)),
        44 => format!("clip_reverse {which}"),
        45 => format!(
            "key_set {which} at={}% {}",
            d.to(101),
            d.of(&["scale=1.3", "speed=0.4", "speed=3", "x=was+0.1", "blur=0.4", "volume=0.2"])
        ),
        46 => format!(
            "motion_add {which} {}",
            d.of(&[
                "x=0.3*cos(6*t)",
                "opacity=0 from=start to=50%",
                "scale=2 ease=snap",
                "speed=2"
            ])
        ),
        47 => format!("key_remove {which}"),
        48 => format!("effect_add {which} kind={}", d.of(&["glow", "wave", "spot"])),
        49 => format!(
            "clip_set {which} {}",
            d.of(&[
                "look=ember",
                "speed=0.7",
                "fade_in=20f fade_out=20f",
                "volume=0.3",
                "text=X",
                "glow=0.2 scale=0.5"
            ])
        ),
        50 => format!(
            "transition_add {}",
            d.of(&["", "whip length=40f", "track=overlay", "track=voice"])
        ),
        51 => format!("comp_make {which}"),
        52 => format!("comp_make name=\"C {}\" at={when}", d.to(9)),
        53 => d
            .of(&[
                "comp_make tidy=true",
                "track_add titles",
                "track_remove \"titles 2\"",
                "track_remove effects",
            ])
            .into(),
        54 => format!("comp_unpack {which}"),
        55 => d.of(&["comp_own where=comps", "comp_unpack where=comps"]).into(),
        56 => format!("comp_remove \"{}\"", comp(d)),
        57 => format!("subtitles_from_text \"{word}\""),
        58 => format!("words_cut \"{}\"", d.of(&["um", "dry", "two"])),
        59 => format!("video_set fps={}", d.of(&["24", "25", "30", "60", "29.97", "12"])),
        60 => format!("note_add \"x\" at={when}; marker_add at={when}"),
        _ => d
            .of(&[
                "track_set titles locked=true",
                "track_set titles locked=false",
                "track_set picture locked=true",
                "track_set picture locked=false",
                "subtitle_merge where=\"track=subtitles\"",
                "track_move overlay above=titles",
            ])
            .into(),
    };
    if let Some(k) = here
        && !t.contains(';')
        && !t.starts_with("video_set")
    {
        t.push_str(&format!(" in={k}"));
    }
    t
}

/// One command of a run by chance. `next` is the number the next new clip
/// got: with it, clips keep their names when others are left out.
#[derive(Debug, Clone)]
pub(crate) struct Did {
    pub who: usize,
    pub next: u64,
    pub playhead: i64,
    pub text: String,
}

/// Leaves out whatever is not needed for the mistake, so that a few lines
/// are left to look at. `bad` says what is wrong after a list, or nothing.
pub(crate) fn shrink(mut list: Vec<Did>, bad: &dyn Fn(&[Did]) -> Option<String>) -> String {
    let mut n = list.len().div_ceil(2);
    loop {
        let (before, mut i) = (list.len(), 0);
        while i < list.len() {
            let mut less = list.clone();
            less.drain(i..(i + n).min(list.len()));
            if bad(&less).is_some() { list = less } else { i += n }
        }
        if n == 1 && list.len() == before {
            break;
        }
        n = (n / 2).max(1);
    }
    let why = bad(&list).unwrap_or_default();
    let lines: Vec<String> =
        list.iter().map(|d| format!("{} @{} #{}: {}", d.who, d.playhead, d.next, d.text)).collect();
    format!("{why}\nafter:\n{}", lines.join("\n"))
}

/// The same video, but the next new clip gets this number.
pub(crate) fn from_number(v: &Arc<Video>, next: u64) -> Arc<Video> {
    let mut v = (**v).clone();
    v.next = v.next.max(next);
    Arc::new(v)
}

/// The first line that is different in two videos.
pub(crate) fn unlike(got: &Video, want: &Video) -> Option<String> {
    if got.same(want) {
        return None;
    }
    let (a, b) = (crate::file::write(got), crate::file::write(want));
    let lines: Vec<String> = a
        .lines()
        .zip(b.lines())
        .filter(|(a, b)| a != b && !a.contains("next_id"))
        .take(6)
        .map(|(a, b)| format!("  got {a}\n want {b}"))
        .collect();
    Some(format!(
        "not the same ({} and {} lines):\n{}",
        a.lines().count(),
        b.lines().count(),
        lines.join("\n")
    ))
}

fn keeps_its_rules(list: &[Did]) -> Option<String> {
    let mut v = empty();
    for d in list {
        let at = from_number(&v, d.next);
        let Ok(r) = run(&at, &At(d.playhead), &d.text) else { continue };
        if let Some(e) = r.video.broken() {
            return Some(e);
        }
        if r.changed == r.video.same(&v) {
            return Some("`changed` is wrong".into());
        }
        v = r.video;
    }
    let text = crate::file::write(&v);
    match crate::file::read(&text) {
        Err(e) => Some(format!("its text cannot be read: {e}")),
        Ok(mut back) => {
            // Read or not, a number that was given once is not given again.
            if back.video.next < v.next {
                return Some("it would give a name twice".into());
            }
            back.video.next = v.next;
            unlike(&back.video, &v)
                .or((crate::file::write(&back.video) != text).then(|| "its text changes".into()))
                .map(|e| format!("read again: {e}"))
        }
    }
}

/// Whatever comes, in whatever order: the video keeps its rules, and a
/// command that fails changes nothing.
#[test]
fn ten_thousand_commands_by_chance() {
    let (mut worked, mut failed) = (0, 0);
    let mut codes: HashMap<&str, (usize, String)> = HashMap::new();
    for seed in rounds(100) {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut v = empty();
        let mut list: Vec<Did> = Vec::new();
        for _ in 0..100 {
            let text = by_chance(&mut d, &v);
            let playhead = d.to(600) as i64;
            list.push(Did { who: 0, next: v.next, playhead, text: text.clone() });
            match run(&v, &At(playhead), &text) {
                Ok(r) => {
                    worked += 1;
                    v = r.video;
                }
                Err(e) => {
                    failed += 1;
                    codes.entry(e.code).or_insert((0, format!("{text} → {e}"))).0 += 1;
                }
            }
        }
        if keeps_its_rules(&list).is_some() {
            panic!("seed {seed}: {}", shrink(list, &keeps_its_rules));
        }
    }
    assert!(
        worked > failed * 2,
        "too many fail to be a good test: {worked} worked, {failed} failed\n{codes:#?}"
    );
}
