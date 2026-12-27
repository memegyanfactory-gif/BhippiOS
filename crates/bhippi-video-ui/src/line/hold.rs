//! What a hand does with a clip: every place of the mouse becomes the
//! command that would bring the clip there. It is tried out while the mouse
//! moves and goes into the history when it is let go, so what is seen
//! while pulling is exactly what one gets, and a hand can do nothing that an
//! agent cannot do as well.

use std::collections::HashSet;
use std::fmt::Write;
use std::sync::Arc;

use bhippi_video::json::number;
use bhippi_video::{Clip, Ease, Id, Key, Kind, Place, Prop, Rate, TrackId};

use super::rows::Row;
use super::ruler::code;
use super::under::{Scene, stick};

/// What is held.
#[derive(Debug, Clone, PartialEq)]
pub enum Grip {
    /// These clips, by this one.
    Clips {
        all: Vec<Id>,
        by: Id,
    },
    /// One end of a clip.
    End {
        clip: Id,
        start: bool,
    },
    /// Another part of its source.
    Inside(Id),
    /// How long it comes or goes.
    Fade {
        clip: Id,
        start: bool,
    },
    /// How long a transition is: the clips beside it.
    Length {
        between: [Id; 2],
    },
    Marker(Id),
    /// A keyframe of this clip, and what it belongs to.
    Key {
        clip: Id,
        name: Arc<str>,
        key: Key,
    },
}

/// How it is held.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct With {
    /// Sticks to what is close.
    pub snap: bool,
    /// Everything after it moves along.
    pub ripple: bool,
    /// What is moved stays, and a copy of it goes there.
    pub copy: bool,
    /// Linked clips stay where they are.
    pub alone: bool,
    /// Pictures from one beat to the next, to stick to.
    pub beat: Option<f64>,
}

/// Where what is moved would go.
#[derive(Debug, Clone, PartialEq)]
pub enum Onto {
    Same,
    /// This layer of the timeline.
    Track(usize),
    /// One of its own: at this height, between what is there.
    New {
        line: f32,
        kind: Kind,
    },
}

/// Clips that hang on the mouse.
#[derive(Debug, Clone, PartialEq)]
pub struct Lift {
    pub ids: Arc<HashSet<Id>>,
    pub by: i64,
    /// Those of this layer go there; linked ones stay on theirs.
    pub from: usize,
    pub onto: Onto,
}

/// What the hand means where it is now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Aim {
    /// Nothing: it would stay as it is.
    pub text: String,
    /// It sticks here.
    pub snap: Option<i64>,
    pub lift: Option<Lift>,
}

pub struct Hold {
    pub grip: Grip,
    /// The moment and the height at which it was taken.
    from: (f64, f32),
    /// The mouse has moved far enough to mean it.
    on: bool,
    /// Everything that moves, linked clips too.
    all: Arc<HashSet<Id>>,
    points: Vec<i64>,
    /// What the points were looked up for.
    seen: Option<(f64, f64, f32, With)>,
}

impl Hold {
    pub fn new(grip: Grip, place: &Place, with: With, at: (f64, f32)) -> Self {
        let all = match &grip {
            Grip::Clips { all, .. } if with.alone => all.iter().cloned().collect(),
            Grip::Clips { all, .. } => linked(place, all).into_iter().collect(),
            Grip::End { clip, .. }
            | Grip::Inside(clip)
            | Grip::Fade { clip, .. }
            | Grip::Key { clip, .. } => HashSet::from([clip.clone()]),
            Grip::Length { .. } | Grip::Marker(_) => HashSet::new(),
        };
        Self { grip, from: at, on: false, all: Arc::new(all), points: Vec::new(), seen: None }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The mouse is here now. A little trembling means nothing yet.
    pub fn begins(&mut self, scene: &Scene, x: f64, y: f32) -> bool {
        let far = scene.span.wide(scene.span.frame(x) - self.from.0).abs();
        let down = matches!(self.grip, Grip::Clips { .. }) && (y - self.from.1).abs() >= 5.0;
        self.on |= far >= 3.0 || down;
        self.on
    }

    /// What is meant with the mouse at this place.
    pub fn aim(
        &mut self,
        scene: &Scene,
        (x, y): (f64, f32),
        wide: f64,
        needle: i64,
        with: With,
    ) -> Aim {
        if with.snap {
            let now = (scene.span.left, scene.span.each, scene.rows.top, with);
            if self.seen != Some(now) {
                // A marker and a keyframe do not stick to themselves.
                let own = match &self.grip {
                    Grip::Marker(m) => {
                        scene.place.markers.iter().find(|q| q.id == *m).map(|q| q.at)
                    }
                    _ => None,
                };
                self.points = scene.points(wide, needle, with.beat, &self.all);
                self.points.retain(|p| Some(*p) != own);
                self.seen = Some(now);
            }
        } else {
            self.points.clear();
            self.seen = None;
        }
        let go = scene.span.frame(x) - self.from.0;
        let place = scene.place;
        match &self.grip {
            Grip::Clips { all, by } => self.moved(scene, (all, by), go, y, with),
            Grip::End { clip, start } => {
                let Some(c) = place.clip(clip) else { return Aim::default() };
                let edge = if *start { c.at } else { c.end() };
                let (to, snap) = self.stuck(edge + go.round() as i64, 8.0 * scene.span.each);
                // One picture stays at least.
                let by = if *start {
                    (to - edge).min(c.length - 1)
                } else {
                    (to - edge).max(1 - c.length)
                };
                let end = if *start { "start" } else { "end" };
                let ripple = if with.ripple { " ripple=true" } else { "" };
                let text = format!("clip_trim {} {end}={by}f{ripple}", name(clip));
                Aim { text: when(by != 0, text), snap, lift: None }
            }
            Grip::Inside(clip) => {
                let Some(c) = place.clip(clip) else { return Aim::default() };
                // What is seen goes with the hand.
                let by =
                    go.round() * c.value(Prop::Speed, 0.0) * if c.reverse { 1.0 } else { -1.0 };
                let text = format!("clip_slip {} by={}f", name(clip), number(by));
                Aim { text: when(by != 0.0, text), ..Aim::default() }
            }
            Grip::Fade { clip, start } => {
                let Some(c) = place.clip(clip) else { return Aim::default() };
                let was = if *start { c.fade_in } else { c.fade_out };
                let long = was as f64 + if *start { go } else { -go };
                let long = (long.round() as i64).clamp(0, c.length * 9 / 10);
                let end = if *start { "fade_in" } else { "fade_out" };
                let text = format!("clip_set {} {end}={long}f", name(clip));
                Aim { text: when(long != was, text), ..Aim::default() }
            }
            Grip::Length { between: [a, b] } => {
                let (Some(a), Some(b)) = (place.clip(a), place.clip(b)) else {
                    return Aim::default();
                };
                let half = (scene.span.frame(x) - a.end() as f64).abs();
                let most = (a.length.min(b.length) * 8 / 10).max(2);
                let long = ((half * 2.0).round() as i64).clamp(2, most);
                let text = format!("transition_set after={} length={long}f", name(&a.id));
                Aim { text, ..Aim::default() }
            }
            Grip::Marker(id) => {
                let Some(m) = place.markers.iter().find(|m| m.id == *id) else {
                    return Aim::default();
                };
                let (to, snap) = self.stuck(m.at + go.round() as i64, 8.0 * scene.span.each);
                let to = to.max(0);
                let text = format!("marker_set {} at={to}f", name(id));
                Aim { text: when(to != m.at, text), snap, lift: None }
            }
            Grip::Key { clip, name: what, key } => {
                let Some(c) = place.clip(clip) else { return Aim::default() };
                let (to, snap) =
                    self.stuck(c.at + key.at + go.round() as i64, 6.0 * scene.span.each);
                let to = to.clamp(c.at, c.end());
                let mut text = format!(
                    "key_remove {id} what={what} at={}f\nkey_set {id} at={to}f {what}={} ease=",
                    c.at + key.at,
                    number(key.value),
                    id = name(clip),
                );
                match key.ease {
                    Ease::Curve(c) => {
                        let _ = write!(text, "[{}, {}, {}, {}]", c[0], c[1], c[2], c[3]);
                    }
                    ease => text.push_str(ease.word()),
                }
                Aim { text: when(to != c.at + key.at, text), snap, lift: None }
            }
        }
    }

    /// This moment, or one that it sticks to.
    fn stuck(&self, at: i64, close: f64) -> (i64, Option<i64>) {
        match stick(&self.points, [at], close) {
            Some((p, _)) => (p, Some(p)),
            None => (at, None),
        }
    }

    fn moved(&self, scene: &Scene, (all, by): (&[Id], &Id), go: f64, y: f32, with: With) -> Aim {
        let place = scene.place;
        let Some((from, i)) = place.find(by) else { return Aim::default() };
        let held = &place.tracks[from].clips[i];
        let moving: Vec<&Clip> = if self.all.len() > 60 {
            vec![held]
        } else {
            place.clips().filter(|(_, c)| self.all.contains(&c.id)).map(|(_, c)| &**c).collect()
        };
        let first = if self.all.len() > 60 {
            place.clips().filter(|(_, c)| self.all.contains(&c.id)).map(|(_, c)| c.at).min()
        } else {
            moving.iter().map(|c| c.at).min()
        };
        let first = first.unwrap_or(0);
        let mut step = (go.round() as i64).max(-first);
        let ends = moving.iter().flat_map(|c| [c.at + step, c.end() + step]);
        let mut snap = None;
        if let Some((p, more)) = stick(&self.points, ends, 9.0 * scene.span.each)
            && first + step + more >= 0
        {
            step += more;
            snap = Some(p);
        }
        // Up and down only when all of them come from one layer, or are
        // linked with one that does.
        let on: Vec<Id> = all
            .iter()
            .filter(|id| place.tracks[from].clips.iter().any(|c| c.id == **id))
            .cloned()
            .collect();
        let one = on.len() == all.len()
            || !with.alone && linked(place, &on).into_iter().collect::<HashSet<_>>() == *self.all;
        let kind = place.tracks[from].id.kind;
        let onto = if one { self.onto(scene, from, held, y) } else { Onto::Same };
        let lift = Lift { ids: self.all.clone(), by: step, from, onto: onto.clone() };
        let over = if with.alone { " alone=true over=true" } else { " over=true" };
        let mut text = String::new();
        let (which, track, after) = match onto {
            Onto::Same => (all, String::new(), String::new()),
            Onto::Track(t) => {
                (&on[..], format!(" track={}", layer(place.tracks[t].id)), String::new())
            }
            Onto::New { line, kind: new } => {
                let id = TrackId { kind: new, no: place.top(new) + 1 };
                let main = place.tracks.iter().position(|t| t.id == TrackId::PICTURE);
                let beside = scene.rows.between(line, kind, main.unwrap_or(0));
                let beside = super::hold::beside(place, beside.map_or(0, |(_, at)| at));
                let id = layer(id);
                (&on[..], format!(" track={id}"), format!("\ntrack_move {id} {beside}"))
            }
        };
        if step != 0 || !track.is_empty() {
            let which = names(which);
            if with.copy {
                let to = place
                    .clips()
                    .filter(|(_, c)| all.contains(&c.id))
                    .map(|(_, c)| c.at)
                    .min()
                    .unwrap_or(0)
                    + step;
                let _ = write!(text, "clip_copy {which} to={to}f{track}{after}");
            } else {
                let by = if step == 0 { String::from(" by=0f") } else { format!(" by={step}f") };
                let _ = write!(text, "clip_move {which}{by}{track}{over}{after}");
            }
        }
        Aim { text, snap, lift: Some(lift) }
    }

    /// The layer under the mouse, if the clip may lie there.
    fn onto(&self, scene: &Scene, from: usize, held: &Clip, y: f32) -> Onto {
        let place = scene.place;
        let kind = place.tracks[from].id.kind;
        let main = place.tracks.iter().position(|t| t.id == TrackId::PICTURE).unwrap_or(0);
        if (y - self.from.1).abs() > 7.0
            && let Some((line, _)) = scene.rows.between(y, kind, main)
        {
            let kind = if kind == Kind::Picture { Kind::Overlay } else { kind };
            return Onto::New { line, kind };
        }
        let fits = |r: &&Row| {
            let t = &place.tracks[r.track];
            let (to, layer) = (t.id.kind, held.what == bhippi_video::What::Layer);
            !r.is_folded() && !t.head.locked && goes(kind, to) && !(layer && to != Kind::Overlay)
        };
        match scene.rows.at(y, 2.0).filter(fits) {
            Some(r) if r.track != from => Onto::Track(r.track),
            _ => Onto::Same,
        }
    }

    /// The moment to look at while it is held. None: where the needle is.
    pub fn peek(&self, old: &Place, new: &Place, needle: i64) -> Option<i64> {
        match &self.grip {
            Grip::End { clip, start } => {
                let (track, i) = new.find(clip)?;
                let c = &new.tracks[track].clips[i];
                let heard = new.tracks[track].id.kind.is_sound();
                (!heard).then_some(if *start { c.at } else { c.end() - 1 })
            }
            Grip::Inside(clip) => {
                let c = old.clip(clip)?;
                (needle < c.at || needle >= c.end()).then_some(c.at)
            }
            _ => None,
        }
    }

    /// What is said beside the mouse.
    pub fn note(&self, old: &Place, new: &Place, aim: &Aim, rate: Rate) -> Option<String> {
        let seconds = |n: i64| format!("{:.1} s", rate.seconds(n));
        let signed = |n: i64| if n < 0 { '−' } else { '+' };
        match &self.grip {
            Grip::Clips { .. } => {
                let by = aim.lift.as_ref()?.by;
                Some(format!("{}{}", signed(by), code(rate, by.abs())))
            }
            Grip::End { clip, .. } => {
                let (a, b) = (old.clip(clip)?, new.clip(clip)?);
                let by = b.length - a.length;
                Some(format!("{}   {}{} f", seconds(b.length), signed(by), by.abs()))
            }
            Grip::Inside(clip) => {
                let from = new.clip(clip)?.from.round() as i64;
                Some(format!("From {}", code(rate, from)))
            }
            Grip::Fade { clip, start } => {
                let c = new.clip(clip)?;
                let (way, long) = if *start { ("in", c.fade_in) } else { ("out", c.fade_out) };
                Some(format!("Fade {way} {}", seconds(long)))
            }
            Grip::Length { between: [a, _] } => {
                let all = new.tracks.iter().flat_map(|t| &t.transitions);
                let long = all.clone().find(|t| t.between[0] == *a)?.length;
                Some(seconds(long))
            }
            Grip::Marker(id) => {
                let m = new.markers.iter().find(|m| m.id == *id)?;
                Some(code(rate, m.at))
            }
            Grip::Key { clip, name, key } => {
                let c = new.clip(clip)?;
                let lanes = super::lanes::Lanes::of(new, clip)?;
                let list = lanes.all.iter().find(|l| l.name == *name)?.num.list();
                let own = |k: &&Key| k.value == key.value && k.ease == key.ease;
                let near = list.iter().filter(own).min_by_key(|k| (k.at - key.at).abs());
                // It stands somewhere else now: say where the mouse has brought it.
                let at = aim.moved_key().or(near.map(|k| c.at + k.at))?;
                Some(code(rate, at))
            }
        }
    }
}

impl Aim {
    /// Where a keyframe goes, read from its own command.
    pub fn moved_key(&self) -> Option<i64> {
        let to = self.text.split("\nkey_set ").nth(1)?.split(" at=").nth(1)?;
        to.split('f').next()?.parse().ok()
    }
}

/// May something from the one kind of layer lie on the other?
pub fn goes(from: Kind, to: Kind) -> bool {
    let words = |k| matches!(k, Kind::Titles | Kind::Subtitles);
    from == to
        || (from.is_picture() && to.is_picture())
        || (from.is_sound() && to.is_sound())
        || (words(from) && words(to))
}

fn when(it: bool, text: String) -> String {
    if it { text } else { String::new() }
}

/// These clips and the ones that belong to them, such as a voice and its
/// subtitle.
pub fn linked(place: &Place, ids: &[Id]) -> Vec<Id> {
    let own: HashSet<&Id> = ids.iter().collect();
    let clips = || place.clips().map(|(_, c)| c);
    let links: HashSet<&Id> =
        clips().filter(|c| own.contains(&c.id)).filter_map(|c| c.link.as_ref()).collect();
    let mut all = ids.to_vec();
    if !links.is_empty() {
        let more = place.tracks.iter().filter(|t| !t.head.locked).flat_map(|t| &t.clips);
        let more = more.filter(|c| c.link.as_ref().is_some_and(|l| links.contains(l)));
        all.extend(more.filter(|c| !own.contains(&c.id)).map(|c| c.id.clone()));
    }
    all
}

/// A name as commands read it.
pub fn name(id: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    if !id.is_empty() && id.chars().all(plain) {
        return id.into();
    }
    let mut out = String::new();
    bhippi_video::json::quote(&mut out, id);
    out
}

/// Several of them.
pub fn names(ids: &[Id]) -> String {
    match ids {
        [one] => name(one),
        all => format!("[{}]", all.iter().map(|i| name(i)).collect::<Vec<_>>().join(", ")),
    }
}

/// Where a new layer comes that will be this one from the top, as
/// `track_move` reads it.
pub fn beside(place: &Place, at: usize) -> String {
    match (place.tracks.get(at), place.tracks.last()) {
        (Some(t), _) => format!("above={}", layer(t.id)),
        (None, Some(last)) => format!("below={}", layer(last.id)),
        (None, None) => String::new(),
    }
}

/// A layer with its number, so that no other one of its kind is meant.
pub fn layer(id: TrackId) -> String {
    format!("\"{} {}\"", id.kind.word(), id.no)
}

#[cfg(test)]
mod tests {
    use bhippi_video::{NoWorld, Video, run};

    use super::super::lanes::Lanes;
    use super::super::rows::{GAP, Room, Rows};
    use super::super::span::Span;
    use super::*;

    const SNAP: With = With { snap: true, ripple: false, copy: false, alone: false, beat: None };
    const FREE: With = With { snap: false, ..SNAP };

    struct Try {
        video: Arc<Video>,
        rows: Rows,
        span: Span,
        lanes: Option<Lanes>,
    }

    impl Try {
        fn new(text: &str) -> Self {
            let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
            let video = run(&empty, &NoWorld, text).unwrap().video;
            let mut rows = Rows::default();
            rows.lay(&video.main, &Room { high: 360.0, open: true, ..Room::default() });
            Self { video, rows, span: Span { left: 0.0, each: 0.5 }, lanes: None }
        }

        fn scene(&self) -> Scene<'_> {
            Scene {
                place: &self.video.main,
                rows: &self.rows,
                span: self.span,
                lanes: self.lanes.as_ref(),
            }
        }

        fn y(&self, clip: &str) -> f32 {
            let (t, _) = self.video.main.find(clip).unwrap();
            let (y, h) = self.rows.slot(t).unwrap();
            y + h / 2.0
        }

        /// Takes it at one place and brings it to another.
        fn pull(
            &self,
            grip: Grip,
            from: (f64, f32),
            to: (f64, f32),
            with: With,
        ) -> (Aim, Arc<Video>) {
            let scene = self.scene();
            let mut hold = Hold::new(grip, &self.video.main, with, from);
            let x = self.span.x(to.0);
            assert!(hold.begins(&scene, x, to.1));
            let aim = hold.aim(&scene, (x, to.1), 900.0, 0, with);
            if aim.text.is_empty() {
                return (aim, self.video.clone());
            }
            let new = run(&self.video, &NoWorld, &aim.text)
                .unwrap_or_else(|e| panic!("{}: {e:?}", aim.text))
                .video;
            assert!(hold.note(&self.video.main, &new.main, &aim, Rate::USUAL).is_some());
            (aim, new)
        }
    }

    fn words() -> Try {
        Try::new(
            "title_add A at=0 length=60f id=a\n\
             title_add B at=90f length=60f id=b\n\
             title_add C at=300f length=60f id=c\n\
             subtitle_add Low at=0 length=60f id=low",
        )
    }

    fn at(v: &Video, id: &str) -> (i64, i64, String) {
        let (t, i) = v.main.find(id).unwrap();
        let c = &v.main.tracks[t].clips[i];
        (c.at, c.length, v.main.tracks[t].id.to_string())
    }

    #[test]
    fn a_clip_goes_where_it_is_pulled() {
        let t = words();
        let grip = || Grip::Clips { all: vec!["a".into()], by: "a".into() };
        let y = t.y("a");
        // It sticks to the end of B.
        let (aim, v) = t.pull(grip(), (10.0, y), (163.0, y), SNAP);
        assert_eq!((aim.snap, at(&v, "a").0), (Some(150), 150));
        let (aim, v) = t.pull(grip(), (10.0, y), (163.0, y), FREE);
        assert_eq!((aim.snap, at(&v, "a").0), (None, 153));
        // Not further than the start, and what is under it gives way.
        let (_, v) = t.pull(grip(), (10.0, y), (-900.0, y), FREE);
        assert_eq!(at(&v, "a").0, 0);
        let (_, v) = t.pull(grip(), (0.0, y), (70.0, y), FREE);
        assert_eq!((at(&v, "a").0, at(&v, "b").0), (70, 130));
        // What hangs on the mouse is where it will lie.
        assert_eq!(aim.lift.unwrap().by, 153);
    }

    #[test]
    fn onto_another_layer_or_a_new_one() {
        let t = words();
        let grip = || Grip::Clips { all: vec!["a".into(), "b".into()], by: "a".into() };
        let y = t.y("a");
        // Words lie on subtitles too, but not on pictures.
        let (_, v) = t.pull(grip(), (0.0, y), (100.0, t.y("low")), FREE);
        assert_eq!(at(&v, "a"), (100, 60, "subtitles".into()));
        assert_eq!(at(&v, "b"), (190, 60, "subtitles".into()));
        let main = t.video.main.tracks.iter().position(|t| t.id == TrackId::PICTURE).unwrap();
        let (my, mh) = t.rows.slot(main).unwrap();
        let (aim, _) = t.pull(grip(), (0.0, y), (100.0, my + mh / 2.0), FREE);
        assert_eq!(aim.lift.unwrap().onto, Onto::Same);
        // Between two rows there comes a new one.
        let titles = t.video.main.find("a").unwrap().0;
        let line = t.rows.slot(titles).unwrap().0 - GAP / 2.0;
        let (aim, v) = t.pull(grip(), (0.0, y), (5.0, line), FREE);
        assert_eq!(at(&v, "a"), (5, 60, "titles 2".into()));
        assert_eq!(v.main.tracks[titles].id.to_string(), "titles 2");
        assert!(matches!(aim.lift.unwrap().onto, Onto::New { kind: Kind::Titles, .. }));
        // Emptied again, it goes: nobody asked for it to stay.
        let v = run(&v, &NoWorld, "clip_move [a, b] track=\"titles 1\"").unwrap().video;
        assert_eq!(v.main.tracks.iter().filter(|t| t.id.kind == Kind::Titles).count(), 1);
    }

    #[test]
    fn a_copy_leaves_the_first_where_it_is() {
        let t = words();
        let grip = Grip::Clips { all: vec!["b".into()], by: "b".into() };
        let y = t.y("b");
        let (_, v) = t.pull(grip, (90.0, y), (170.0, y), With { copy: true, ..FREE });
        assert_eq!((v.main.count(), at(&v, "b").0), (5, 90));
        assert!(v.main.clips().any(|(_, c)| c.at == 170));
    }

    #[test]
    fn ends_are_pulled() {
        let t = words();
        let y = t.y("b");
        let end = |start| Grip::End { clip: "b".into(), start };
        let (_, v) = t.pull(end(true), (90.0, y), (100.0, y), FREE);
        assert_eq!(at(&v, "b"), (100, 50, "titles".into()));
        let (_, v) = t.pull(end(false), (150.0, y), (120.0, y), FREE);
        assert_eq!(at(&v, "b").1, 30);
        // Taken a little beside the edge it does not jump there.
        let (aim, v) = t.pull(end(false), (147.0, y), (157.0, y), FREE);
        assert_eq!((aim.text.as_str(), at(&v, "b").1), ("clip_trim b end=10f", 70));
        // One picture stays.
        let (_, v) = t.pull(end(true), (90.0, y), (900.0, y), FREE);
        assert_eq!(at(&v, "b"), (149, 1, "titles".into()));
        let ripple = With { ripple: true, ..FREE };
        let (_, v) = t.pull(end(false), (150.0, y), (140.0, y), ripple);
        assert_eq!(at(&v, "c").0, 290);
        // It sticks to where the next one starts.
        let (aim, v) = t.pull(end(false), (150.0, y), (297.0, y), SNAP);
        assert_eq!((aim.snap, at(&v, "b").1), (Some(300), 210));
    }

    #[test]
    fn fades_and_markers() {
        let t = Try::new("title_add A at=0 length=60f id=a\nmarker_add at=100f name=Drop");
        let y = t.y("a");
        let (_, v) =
            t.pull(Grip::Fade { clip: "a".into(), start: true }, (4.0, y), (19.0, y), FREE);
        assert_eq!(v.main.clip("a").unwrap().fade_in, 15);
        let (_, v) =
            t.pull(Grip::Fade { clip: "a".into(), start: false }, (60.0, y), (-90.0, y), FREE);
        assert_eq!(v.main.clip("a").unwrap().fade_out, 54);
        let id = t.video.main.markers[0].id.clone();
        let (aim, v) = t.pull(Grip::Marker(id), (100.0, 5.0), (62.0, 5.0), SNAP);
        assert_eq!((aim.snap, v.main.markers[0].at), (Some(60), 60));
    }

    #[test]
    fn a_keyframe_keeps_what_it_is() {
        let mut t = Try::new(
            "title_add A at=30f length=60f id=a\n\
             key_set a at=30f x=0.2\n\
             key_set a at=60f x=0.8 ease=snap",
        );
        t.lanes = Lanes::of(&t.video.main, "a");
        let key = t.lanes.as_ref().unwrap().all[0].num.list()[1];
        let grip = Grip::Key { clip: "a".into(), name: "x".into(), key };
        let (_, v) = t.pull(grip, (60.0, 0.0), (75.0, 0.0), FREE);
        let keys = Lanes::of(&v.main, "a").unwrap().all[0].num.list().to_vec();
        assert_eq!((keys.len(), keys[1].at, keys[1].value, keys[1].ease), (2, 45, 0.8, Ease::Snap));
    }

    #[test]
    fn linked_clips_go_along() {
        let t = Try::new(
            "title_add A at=0 length=60f id=a\n\
             subtitle_add Low at=0 length=60f id=low\n\
             clip_link [a, low]",
        );
        let grip = || Grip::Clips { all: vec!["a".into()], by: "a".into() };
        let y = t.y("a");
        let (aim, v) = t.pull(grip(), (0.0, y), (30.0, y), FREE);
        assert_eq!((at(&v, "a").0, at(&v, "low").0), (30, 30));
        assert_eq!(aim.lift.unwrap().ids.len(), 2);
        let (_, v) = t.pull(grip(), (0.0, y), (30.0, y), With { alone: true, ..FREE });
        assert_eq!((at(&v, "a").0, at(&v, "low").0), (30, 0));
    }

    #[test]
    fn names_are_written_so_that_commands_read_them() {
        assert_eq!(name("lake-1"), "lake-1");
        assert_eq!(name("my clip"), "\"my clip\"");
        assert_eq!(names(&["a".into(), "b c".into()]), "[a, \"b c\"]");
    }
}
