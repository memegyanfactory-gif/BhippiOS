//! Commands for clips: add, set, move, trim, cut, copy, speed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Out, Res, Settings, Told, Work, kind_words, place_of};
use crate::args::{Args, Raw};
use crate::doc::{Clip, Id, Kind, Num, Place, Tie, TrackId, What, tidy};
use crate::edit::{Filler, base_of};
use crate::merge::Shift;
use crate::sum::{Here, Sum, Unit, dice};
use crate::table::{Named, Prop, Say};

/// More at once than this is a mistake.
const MOST: usize = 20_000;

/// One thing to add.
struct Item {
    what: What,
    /// Its length in pictures; none when it never ends.
    all: Option<f64>,
    /// Its picture has another shape than the video.
    odd: bool,
    seen: bool,
    heard: bool,
    /// For its ID.
    word: String,
}

fn item(w: &Work<'_>, what: What) -> Item {
    let (all, seen, heard, word) = match &what {
        What::Text(t) => (None, false, false, t.to_string()),
        What::Code(f) => {
            let name = f.rsplit(['/', '\\']).next().unwrap_or(f);
            (None, true, false, name.split('.').next().unwrap_or(name).to_string())
        }
        What::Layer => (None, true, false, "layer".into()),
        What::Comp(k) => (
            w.v.comp(k).map(|c| c.place.end() as f64),
            w.v.comp_is_seen(k),
            w.v.comp_is_heard(k),
            w.v.comp(k).map_or_else(String::new, |c| c.name.clone()),
        ),
        What::Source(s) => match w.v.source(s) {
            Some(q) => (q.frames(w.v.rate), q.has_picture(), q.has_sound(), s.to_string()),
            None => (None, true, true, s.to_string()),
        },
    };
    let odd = match &what {
        What::Source(s) => w.v.source(s).and_then(|s| s.facts.picture),
        _ => None,
    };
    let odd = odd.is_some_and(|s| !crate::seen::same_shape(s, w.v.size));
    Item { what, all, odd, seen, heard, word }
}

/// `"one|two|three"` are three texts; `\|` is the sign itself.
fn texts(t: &str) -> Vec<String> {
    let hidden = t.replace("\\|", "\u{1}");
    hidden.split('|').map(|s| s.trim().replace('\u{1}', "|")).collect()
}

fn items(w: &mut Work<'_>, a: &Args) -> Res<Vec<Item>> {
    let given: Vec<&str> = ["source", "text", "code"].into_iter().filter(|k| a.has(k)).collect();
    match given[..] {
        ["source"] => {
            let mut out = Vec::new();
            for name in a.list("source").unwrap_or_default() {
                let what = w.source(a, "source", &name)?;
                let i = item(w, what);
                if matches!(i.what, What::Comp(_)) && i.all == Some(0.0) {
                    return Err(a.wrong(
                        "empty",
                        "source",
                        format!("The comp \"{}\" is still empty.", i.word),
                        format!("Fill it first: clip_add in=\"{}\" …", i.word),
                    ));
                }
                out.push(i);
            }
            if out.is_empty() { Err(a.missing("source")) } else { Ok(out) }
        }
        ["text"] => {
            Ok(texts(&a.need("text")?).into_iter().map(|t| item(w, What::Text(t.into()))).collect())
        }
        ["code"] => Ok(vec![item(w, What::Code(a.need("code")?.into()))]),
        [] => Err(a.wrong(
            "missing",
            "source",
            "Say what to add.",
            "source=lake, source=\"media/lake.mp4\" or text=\"DUSK CAMP\"",
        )),
        _ => Err(a.wrong(
            "bad_value",
            given[1],
            format!("Either {}= or {}=, not both.", given[0], given[1]),
            "Use two commands.",
        )),
    }
}

fn sound_kind(w: &Work<'_>, what: &What) -> Kind {
    let What::Source(s) = what else { return Kind::Effects };
    let Some(s) = w.v.source(s) else { return Kind::Effects };
    let t = format!("{} {} {}", s.origin.path(), s.notes, s.name.as_deref().unwrap_or(""));
    sound_layer(&t, s.facts.seconds)
}

/// Which sound layer a file belongs on, by what it is called and how many
/// seconds it has.
pub fn sound_layer(called: &str, seconds: Option<f64>) -> Kind {
    let t = called.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|q| t.contains(q));
    if has(&["voice", "narrat", "speech", "dialog", "spoken"]) {
        Kind::Voice
    } else if has(&["music", "song", "score", "soundtrack"]) || seconds.is_some_and(|v| v > 45.0) {
        Kind::Music
    } else {
        Kind::Effects
    }
}

fn usual_kind(w: &Work<'_>, i: &Item, small: bool) -> Kind {
    match &i.what {
        What::Text(_) => Kind::Titles,
        What::Code(_) | What::Layer => Kind::Overlay,
        _ if !i.seen => sound_kind(w, &i.what),
        _ if small => Kind::Overlay,
        What::Comp(k) => {
            let scene = w.v.comp(k).is_some_and(|c| {
                c.place.track(TrackId::PICTURE).is_some_and(|t| !t.clips.is_empty())
            });
            if scene { Kind::Picture } else { Kind::Overlay }
        }
        What::Source(_) => Kind::Picture,
    }
}

fn may_go(kind: Kind, i: &Item) -> bool {
    match i.what {
        What::Text(_) => matches!(kind, Kind::Titles | Kind::Subtitles),
        What::Layer => kind == Kind::Overlay,
        What::Code(_) => kind.is_picture(),
        _ if kind.is_sound() => i.heard,
        _ => kind.is_picture() && i.seen,
    }
}

const ORDERS: &[Named] = &[
    Named { id: "rows", name: "Rows", about: "" },
    Named { id: "center", name: "Centre", about: "" },
    Named { id: "random", name: "Random", about: "" },
];

/// Words that stand for many moments at once.
fn moments(place: &Place, word: &str) -> Option<Vec<i64>> {
    let starts = |k: Kind| place.of_kind(k).iter().map(|(_, c)| c.at).collect();
    Some(match word {
        "cuts" => place.track(TrackId::PICTURE)?.clips.iter().skip(1).map(|c| c.at).collect(),
        "markers" => {
            let mut l: Vec<i64> = place.markers.iter().map(|m| m.at).collect();
            l.sort_unstable();
            l
        }
        "pictures" => starts(Kind::Picture),
        _ => starts(Kind::read(word)?),
    })
}

/// The moments a setting names: one, a list, or `cuts`, `markers`, `voice` …
/// Left out it is the playhead.
pub(super) fn whens(w: &Work<'_>, a: &Args, key: &str) -> Res<Vec<i64>> {
    let Some(t) = a.text(key) else { return Ok(vec![w.world.playhead()]) };
    if let Some(l) = moments(w.place(), &t.trim().to_lowercase()) {
        return Ok(l);
    }
    let l = a.list(key).unwrap_or_default();
    l.iter().map(|t| Ok(w.moment(a, key, t, 0)?.0)).collect()
}

/// When each of many clips starts.
enum Start {
    /// Written out: a time, or what it is tied to.
    Written(String),
    At(f64),
    /// Where the one before it ends.
    Next,
}

pub fn add(w: &mut Work<'_>, a: &Args) -> Out {
    let items = items(w, a)?;
    let set = Settings::read(w, a, &[])?;
    let rate = w.v.rate;
    let grid = match a.text("grid") {
        None => None,
        Some(t) => {
            let parts = t.to_lowercase();
            let g = parts.split_once('x').and_then(|(c, r)| {
                Some((c.trim().parse::<usize>().ok()?, r.trim().parse::<usize>().ok()?))
            });
            match g.filter(|(c, r)| *c > 0 && *r > 0 && c * r <= MOST) {
                Some(g) => Some(g),
                None => {
                    return Err(a.wrong(
                        "bad_value",
                        "grid",
                        format!("`{t}` is not columns by rows."),
                        "Such as grid=10x6",
                    ));
                }
            }
        }
    };
    let count = a.count("count", MOST)?;
    let every = w.span(a, "every")?;
    if every.is_some_and(|e| e <= 0.0) {
        return Err(a.wrong(
            "bad_value",
            "every",
            "every has to be longer than nothing.",
            "Such as every=2s",
        ));
    }
    let small =
        grid.is_some() || set.first(Prop::Scale, count.unwrap_or(1)).is_some_and(|s| s < 1.0);
    let layer = w.layer(a, "track")?;
    if let Some(l) = layer {
        w.need(a, "track", l)?;
    }
    let kind = layer.map_or_else(|| usual_kind(w, &items[0], small), |l| l.kind);
    if let Some(i) = items.iter().find(|i| !may_go(kind, i)) {
        return Err(if layer.is_some() {
            let what = match i.what {
                What::Text(_) => "Words",
                _ if i.seen => "Pictures",
                _ => "Sounds",
            };
            a.wrong(
                "does_not_fit",
                "track",
                format!("{what} cannot go on {}.", kind.word()),
                "Leave track= out and it finds its layer.",
            )
        } else {
            a.wrong("does_not_fit", "source", "Pictures and sounds go in two commands.", "")
        });
    }

    // Where the first one starts when nobody says it.
    let place = w.place();
    let insert = a.switch("insert")?.unwrap_or(false);
    let usual = if grid.is_some() || every.is_some() || kind == Kind::Music {
        0
    } else if kind == Kind::Picture && !insert {
        place.track(TrackId::PICTURE).map_or(0, |t| t.end())
    } else {
        w.world.playhead()
    };

    // How many there are, and when each one starts.
    let at = a.text("at");
    let mut by_sum = None;
    let mut starts: Vec<Start> = Vec::new();
    if let Some(l) = at.as_deref().and_then(|t| moments(place, &t.trim().to_lowercase())) {
        if l.is_empty() {
            return Err(a.wrong(
                "not_found",
                "at",
                format!("There are no {} to put them on.", at.unwrap_or_default()),
                "",
            ));
        }
        starts.extend(l.into_iter().map(|f| Start::At(f as f64)));
        starts.truncate(count.unwrap_or(usize::MAX));
    } else {
        let parts = a.list("at").unwrap_or_default();
        if parts.len() > 1 {
            starts.extend(parts.into_iter().map(Start::Written));
        } else {
            if let Some(t) = &at
                && let Ok(s) = Sum::read(t, Unit::Time(rate))
                && !s.still()
            {
                by_sum = Some(s);
            }
            let first = match (&at, &by_sum) {
                (Some(t), None) => w.moment(a, "at", t, 0)?.0,
                (Some(_), Some(_)) => 0,
                (None, _) => usual,
            };
            let until = match a.text("until") {
                Some(t) => Some(w.moment(a, "until", &t, 0)?.0),
                None => None,
            };
            let total = match (count, grid, every) {
                (Some(n), ..) => n,
                (_, Some(_), _) if items.len() > 1 && matches!(items[0].what, What::Text(_)) => {
                    items.len()
                }
                (_, Some((c, r)), _) => c * r,
                (_, _, Some(step)) if items.len() == 1 => {
                    let end = until.unwrap_or_else(|| w.place().end());
                    if end <= first {
                        return Err(a.wrong(
                            "missing",
                            "count",
                            "It is not clear how many.",
                            "Say count=12, or until=0:20",
                        ));
                    }
                    let n = ((end - first) as f64 / step - 1e-9).ceil().max(1.0);
                    if n > MOST as f64 {
                        return Err(a.wrong(
                            "bad_value",
                            "every",
                            format!("That would be {n} clips; {MOST} at once is the most."),
                            "",
                        ));
                    }
                    n as usize
                }
                _ => items.len(),
            };
            for i in 0..total {
                starts.push(match (every, grid, i) {
                    _ if by_sum.is_some() => Start::At(0.0),
                    (Some(step), ..) => Start::At(first as f64 + i as f64 * step),
                    (None, Some(_), _) => Start::At(first as f64),
                    (None, None, 0) => match &at {
                        Some(t) => Start::Written(t.clone()),
                        None => Start::At(first as f64),
                    },
                    _ => Start::Next,
                });
            }
        }
    }
    let total = starts.len();
    if total > MOST {
        return Err(a.wrong("bad_value", "at", format!("{MOST} at once is the most."), ""));
    }

    // Whose turn it is: row by row, from the middle outwards, or by chance.
    let cell = |n: usize| grid.map_or((n, 0), |(c, r)| (n % c, n / c % r));
    if let Some(o) = a.named("order", ORDERS)?.filter(|o| *o != "rows") {
        let far = |n: usize| {
            if o == "random" {
                return dice(n, "order", 1);
            }
            let (c, r) = cell(n);
            let (cs, rs) = grid.unwrap_or((total, 1));
            let x = (c as f64 + 0.5) / cs as f64 - 0.5;
            let y = (r as f64 + 0.5) / rs as f64 - 0.5;
            x.hypot(y) + n as f64 * 1e-6
        };
        let mut turn: Vec<usize> = (0..total).collect();
        turn.sort_by(|x, y| far(*x).total_cmp(&far(*y)));
        let mut slots: Vec<Option<Start>> = starts.into_iter().map(Some).collect();
        let mut new: Vec<Start> = (0..total).map(|_| Start::Next).collect();
        for (i, n) in turn.into_iter().enumerate() {
            if let Some(s) = slots[i].take() {
                new[n] = s;
            }
        }
        starts = new;
    }

    let until = match a.text("until") {
        Some(t) => Some(w.moment(a, "until", &t, 0)?.0),
        None => None,
    };
    let length_text = a.text("length");
    let length_to = length_text.as_deref().and_then(|t| t.strip_prefix("to:")).map(String::from);
    let length = if length_to.is_some() { None } else { w.sum(a, "length", Unit::Time(rate))? };
    let from = w.sum(a, "from", Unit::Time(rate))?;
    let fade_in = w.sum(a, "fade_in", Unit::Time(rate))?;
    let fade_out = w.sum(a, "fade_out", Unit::Time(rate))?;
    let lead = w.frames(a, "lead")?.unwrap_or(0);
    let reverse = a.switch("reverse")?.unwrap_or(false);
    let wish_id = a.text("id");
    let video_end = w.place().end();
    let mut fitted = vec![false; set.len()];
    let mut before = usual;
    let mut made: Vec<Clip> = Vec::with_capacity(total);
    let mut short = (0, String::new());
    for (n, start) in starts.into_iter().enumerate() {
        let (col, row) = cell(n);
        let here = Here { n, count: total, col, row, ..Here::default() };
        let i = &items[n % items.len()];
        let what = match &i.what {
            What::Text(t) => What::Text(t.replace("{n}", &(n + 1).to_string()).into()),
            q => q.clone(),
        };
        let id = match (&wish_id, total) {
            (Some(k), 1) => w.new_id(a, Some(k), "")?,
            (Some(k), _) => w.ids.make(k),
            _ => w.ids.make(&i.word),
        };
        let mut c = Clip::new(id, what, 0, 1);
        if i.odd && kind == Kind::Overlay {
            // A logo or a phone video over the picture keeps its shape.
            c.set_say(Say::Fit, "whole");
        }
        if let Some((cs, rs)) = grid {
            let (x, y) = ((col as f64 + 0.5) / cs as f64, (row as f64 + 0.5) / rs as f64);
            if c.is_text() {
                c.set(Prop::X, Num::Still(tidy(x)));
                c.set(Prop::Y, Num::Still(tidy(y)));
                c.set(Prop::Size, Num::Still(tidy(45.0 / rs as f64)));
            } else {
                c.set(Prop::X, Num::Still(tidy(x - 0.5)));
                c.set(Prop::Y, Num::Still(tidy(y - 0.5)));
                c.set(Prop::Scale, Num::Still(tidy(0.92 / cs.max(rs) as f64)));
            }
        }
        set.apply(a, &mut c, kind, here, &mut fitted)?;
        c.reverse = reverse;
        let time = |k: &str, s: &Option<Sum>| -> Res<Option<f64>> {
            match s {
                None => Ok(None),
                Some(s) => {
                    let v = w.answer(a, k, s, &Here { key: k, ..here })?;
                    Ok(Some(v * rate.per_second()))
                }
            }
        };
        c.from = tidy(time("from", &from)?.unwrap_or(0.0).max(0.0));
        if let Some(all) = i.all
            && c.from >= all
        {
            return Err(a.wrong(
                "out_of_range",
                "from",
                format!("\"{}\" is only {} long.", i.word, w.secs(all as i64)),
                "",
            ));
        }

        // How long, and when.
        let speed = c.value(Prop::Speed, 0.0);
        let asked = time("length", &length)?.map(|v| v.round() as i64);
        if asked.is_some_and(|l| l < 1) {
            return Err(a.wrong(
                "bad_value",
                "length",
                "length has to be longer than nothing.",
                "",
            ));
        }
        let own = match (&c.what, i.all) {
            (What::Text(_), _) => rate.frames(3.0),
            (_, Some(all)) if speed > 0.0 => {
                (((all - c.from) / speed) + 1e-6).floor().max(1.0) as i64
            }
            _ => rate.frames(4.0),
        };
        let mut long = asked.unwrap_or(own);
        let mut tie = None;
        let at = match start {
            Start::Next => before,
            Start::At(_) if by_sum.is_some() => {
                let s = by_sum.as_ref().map_or(0.0, |s| s.at(&Here { key: "at", ..here }));
                if !s.is_finite() {
                    return Err(a.wrong("bad_value", "at", "This sum has no answer.", ""));
                }
                rate.frames(s + 1e-9)
            }
            Start::At(f) => (f + 1e-6).round() as i64,
            Start::Written(t) => {
                let (at, t) = w.moment(a, "at", &t, long)?;
                tie = t;
                at
            }
        };
        c.at = (at - lead).max(0);
        if let Some(t) = &length_to {
            long = until_when(w, a, t, kind, c.at)? - c.at;
        } else if let Some(u) = until {
            // With a length of its own, `until` only says how many there are.
            long = if asked.is_some() { long.min(u - c.at) } else { u - c.at };
        } else if asked.is_none() && kind == Kind::Music && video_end > c.at {
            long = long.min(video_end - c.at);
        }
        if long < 1 {
            let key = if until.is_some() { "until" } else { "length" };
            return Err(a.wrong(
                "bad_value",
                key,
                format!("Number {} would end before it starts.", n + 1),
                "",
            ));
        }
        c.length = long;
        if let Some(all) = i.all
            && c.shorten(all)
        {
            short.0 += 1;
            short.1 =
                format!("{} has only {} from there, so it is that long", i.word, w.secs(c.length));
        }
        let soft = |v: Option<f64>| v.map(|v| (v.round() as i64).clamp(0, c.length));
        c.fade_in = soft(time("fade_in", &fade_in)?).unwrap_or(0);
        c.fade_out = soft(time("fade_out", &fade_out)?).unwrap_or(if kind.is_sound() {
            (c.length / 4).min(12)
        } else {
            0
        });
        if let Some(t) = &mut tie {
            t.set_by(t.by() - lead);
        }
        c.tied = tie;
        set.keys(a, &mut c, kind, here)?;
        before = c.end();
        made.push(c);
    }
    set.check(a, &fitted, kind_words(kind))?;
    match short {
        (0, _) => {}
        (1, text) => w.note(text),
        (n, _) => {
            w.note(format!("{n} of them are shorter than asked, because their source ends there"))
        }
    }
    let ids: Vec<Id> = made.iter().map(|c| Arc::clone(&c.id)).collect();
    lay(w, a, kind, layer.and_then(|l| l.one), made)?;
    Told::clips(ids)
}

/// `to:next`, `to:end`, `to:0:20`.
pub(super) fn until_when(w: &Work<'_>, a: &Args, t: &str, kind: Kind, at: i64) -> Res<i64> {
    match t.trim().to_lowercase().as_str() {
        "next" => {
            let place = w.place();
            let next = place
                .tracks
                .iter()
                .filter(|t| t.id.kind == kind)
                .filter_map(|t| t.clips.get(t.after(at)).map(|c| c.at))
                .min();
            Ok(next.unwrap_or_else(|| place.end()))
        }
        _ => Ok(w.moment(a, "length", t, 0)?.0),
    }
}

/// Lays new clips down: where there is room, or as `over=` and `insert=` say.
pub(super) fn lay(
    w: &mut Work<'_>,
    a: &Args,
    kind: Kind,
    one: Option<TrackId>,
    mut made: Vec<Clip>,
) -> Res<()> {
    let over = a.spec.params.iter().any(|p| p.name == "over") && a.switch("over")?.unwrap_or(false);
    let insert =
        a.spec.params.iter().any(|p| p.name == "insert") && a.switch("insert")?.unwrap_or(false);
    if over && insert {
        return Err(a.wrong("bad_value", "insert", "Either over= or insert=, not both.", ""));
    }
    made.sort_by_key(|c| c.at);
    let rate = w.v.rate;
    let (from, to) =
        (made.first().map_or(0, |c| c.at), made.iter().map(Clip::end).max().unwrap_or(0));
    let Work { v, ids, here, notes, shifts, .. } = w;
    let place = place_of(v, here.as_ref());
    if let Some(t) = one.and_then(|id| place.track(id)).filter(|t| t.head.locked) {
        return Err(a.wrong(
            "locked",
            "track",
            format!("The layer \"{}\" is locked.", t.id),
            "track_set track=… locked=false",
        ));
    }
    if over {
        let id = one.unwrap_or(TrackId::first(kind));
        for c in made {
            place.carve(id, c.at, c.end(), ids, rate);
            place.lay(id, Arc::new(c));
        }
        return Ok(());
    }
    if insert {
        // What spans the place on this layer is cut there; music under it goes on.
        let id = one.unwrap_or(TrackId::first(kind));
        let through: HashSet<Id> = place
            .track(id)
            .and_then(|t| t.hit(from))
            .filter(|c| c.at < from)
            .map(|c| Arc::clone(&c.id))
            .into_iter()
            .collect();
        if !through.is_empty() {
            place.split(from, Some(&through), ids, rate);
        }
        shifts.push(Shift { place: here.clone(), at: from, by: to - from });
        place.insert_time(from, to - from, &HashSet::new());
    }
    let mut f = Filler::new(place);
    let mut away: HashSet<TrackId> = HashSet::new();
    for c in made {
        let (at, id) = (c.at, Arc::clone(&c.id));
        let own = f.add(kind, one, one.is_some(), Arc::new(c));
        match (own, one) {
            (None, Some(one)) => {
                return Err(a.wrong(
                    "taken",
                    "track",
                    format!("\"{one}\" is taken at {}, so {id} has no room there.", rate.short(at)),
                    "Leave track= out and it finds a free layer, or say insert=true (pushes what follows) or over=true (cuts away what is there).",
                ));
            }
            (Some(t), None) if kind == Kind::Picture && t != TrackId::PICTURE => {
                away.insert(t);
            }
            _ => {}
        }
    }
    f.finish();
    if !away.is_empty() {
        notes.push("The main picture was taken there, so it lies above it".into());
    }
    Ok(())
}

pub fn title_add(w: &mut Work<'_>, a: &Args) -> Out {
    if let Some(l) = w.layer(a, "track")?
        && l.kind != Kind::Titles
    {
        return Err(a.wrong(
            "does_not_fit",
            "track",
            format!("A title cannot go on {}.", l.kind.word()),
            "subtitle_add is for subtitles.",
        ));
    }
    a.need("text")?;
    add(w, a)
}

pub fn set(w: &mut Work<'_>, a: &Args) -> Out {
    let set = Settings::read(w, a, &["speed"])?;
    let rate = w.v.rate;
    let text = a.text("text");
    if matches!(a.get("speed"), Some(Raw::List(_))) {
        return Err(a.wrong(
            "bad_value",
            "speed",
            "Speed that changes over time goes with key_set.",
            "key_set lake speed=[[0, 1], [2s, 0.3]]",
        ));
    }
    let speed = w.sum(a, "speed", Unit::Plain)?;
    let fade_in = w.sum(a, "fade_in", Unit::Time(rate))?;
    let fade_out = w.sum(a, "fade_out", Unit::Time(rate))?;
    if set.is_empty()
        && text.is_none()
        && speed.is_none()
        && fade_in.is_none()
        && fade_out.is_none()
    {
        return Err(a.wrong(
            "missing",
            "",
            "Say what to set.",
            "Such as look=ember, scale=1.1, volume=0.5 or text=\"…\"",
        ));
    }
    let ids = w.chosen(a)?;
    let count = ids.len();
    let mut fitted = vec![false; set.len()];
    let (mut texts_set, mut stopped) = (0, false);
    let mut kinds: HashSet<Kind> = HashSet::new();
    let answer = |k: &str, s: &Sum, n: usize| -> Res<i64> {
        let v = s.at(&Here { n, count, col: n, key: k, ..Here::default() });
        if v.is_finite() {
            Ok(rate.frames(v))
        } else {
            Err(a.wrong("bad_value", k, "This sum has no answer.", ""))
        }
    };
    place_of(&mut w.v, w.here.as_ref()).each(&ids, |n, kind, c| {
        kinds.insert(kind);
        stopped |= c.nums.iter().any(|(p, v)| v.moves() && set.stops(*p));
        let here = Here { n, count, col: n, ..Here::default() };
        set.apply(a, c, kind, here, &mut fitted)?;
        set.keys(a, c, kind, here)?;
        if let Some(t) = &text
            && c.is_text()
        {
            c.what = What::Text(t.replace("{n}", &(n + 1).to_string()).into());
            // The times of the old words do not fit the new ones.
            c.words = Arc::from([]);
            texts_set += 1;
        }
        if let Some(s) = &fade_in {
            c.fade_in = answer("fade_in", s, n)?.clamp(0, c.length);
        }
        if let Some(s) = &fade_out {
            c.fade_out = answer("fade_out", s, n)?.clamp(0, c.length);
        }
        Ok(())
    })?;
    if text.is_some() && texts_set == 0 {
        return Err(a.wrong(
            "does_not_fit",
            "text",
            "None of these has words.",
            "text= is for titles and subtitles.",
        ));
    }
    let mut names: Vec<&str> = kinds.iter().map(|k| kind_words(*k)).collect();
    names.sort_unstable();
    names.dedup();
    if set.fails(&fitted, "style") && kinds.contains(&Kind::Subtitles) {
        return Err(a.wrong(
            "does_not_fit",
            "style",
            "All subtitles have one style.",
            "subtitles_style style=plate",
        ));
    }
    set.check(a, &fitted, &names.join(" and "))?;
    if stopped {
        w.note("Keyframes of these values were replaced by one value");
    }
    let speeds = speed.is_some();
    if let Some(s) = speed {
        let mut fits = 0;
        // From the last to the first, so what moves up is not counted twice.
        for (n, id) in ids.iter().enumerate().rev() {
            let Some(c) = w.place().clip(id) else { continue };
            if !matches!(c.what, What::Source(_) | What::Comp(_)) {
                continue;
            }
            fits += 1;
            let was = c.value(Prop::Speed, 0.0);
            let v = s.at(&Here { n, count, col: n, was, key: "speed", ..Here::default() });
            retime(w, a, id, Pace::Speed(v), false, None)?;
        }
        if fits == 0 {
            return Err(a.wrong(
                "does_not_fit",
                "speed",
                "None of these can be faster or slower.",
                "speed= is for pictures, videos, sounds and comps.",
            ));
        }
    }
    let others = [
        (text.is_some(), "Text"),
        (speeds, "Speed"),
        (fade_in.is_some(), "Fade in"),
        (fade_out.is_some(), "Fade out"),
    ];
    let mut others = others.iter().filter(|(on, _)| *on).map(|(_, name)| *name);
    let did = match (set.is_empty(), others.next(), others.next()) {
        (true, one, None) => one,
        (false, None, _) => set.about(),
        _ => None,
    };
    Ok(Told { count: ids.len(), clips: ids, did, ..Told::default() })
}

/// The chosen clips and those that are linked with them.
fn with_linked(place: &Place, ids: &[Id]) -> Vec<Id> {
    let chosen: HashSet<&Id> = ids.iter().collect();
    let links: HashSet<Id> = place
        .clips()
        .filter(|(_, c)| chosen.contains(&c.id))
        .filter_map(|(_, c)| c.link.clone())
        .collect();
    if links.is_empty() {
        return ids.to_vec();
    }
    let mut out = ids.to_vec();
    for t in place.tracks.iter().filter(|t| !t.head.locked) {
        for c in &t.clips {
            if c.link.as_ref().is_some_and(|l| links.contains(l)) && !chosen.contains(&c.id) {
                out.push(Arc::clone(&c.id));
            }
        }
    }
    out
}

pub fn shift(w: &mut Work<'_>, a: &Args) -> Out {
    let ids = w.chosen(a)?;
    if a.has("before") || a.has("after") {
        return order(w, a, &ids);
    }
    let layer = w.layer(a, "track")?;
    let by = w.frames(a, "by")?;
    let to = a.text("to");
    if to.is_none() && by.is_none() && layer.is_none() {
        return Err(a.wrong(
            "missing",
            "to",
            "Say where to.",
            "to=0:20, by=12f, track=\"titles 2\", before=lake or after=lake",
        ));
    }
    if to.is_some() && by.is_some() {
        return Err(a.wrong("bad_value", "by", "Either to= or by=, not both.", ""));
    }
    if let Some(l) = layer {
        w.need(a, "track", l)?;
    }
    let alone = a.switch("alone")?.unwrap_or(false);
    let over = a.switch("over")?.unwrap_or(false);
    let rate = w.v.rate;
    let place = w.place();
    let all = if alone { ids.clone() } else { with_linked(place, &ids) };
    let chosen: HashMap<&Id, usize> = ids.iter().enumerate().map(|(n, i)| (i, n)).collect();
    let first = place
        .clips()
        .filter(|(_, c)| chosen.contains_key(&c.id))
        .map(|(_, c)| c.at)
        .min()
        .unwrap_or(0);

    // Each its own place, or all by the same step.
    let sum =
        to.as_deref().and_then(|t| Sum::read(t, Unit::Time(rate)).ok()).filter(|s| !s.still());
    let mut tie = None;
    let mut step = by.unwrap_or(0);
    if let (Some(t), None) = (&to, &sum) {
        let long = if ids.len() == 1 { place.clip(&ids[0]).map_or(0, |c| c.length) } else { 0 };
        let (at, t) = w.moment(a, "to", t, long)?;
        step = at - first;
        tie = t.filter(|_| ids.len() == 1);
        if tie.as_ref().and_then(Tie::clip).is_some_and(|c| all.contains(c)) {
            return Err(a.wrong("bad_value", "to", "A clip cannot hang on itself.", ""));
        }
    }
    step = step.max(
        -place
            .clips()
            .filter(|(_, c)| all.contains(&c.id) || chosen.contains_key(&c.id))
            .map(|(_, c)| c.at)
            .min()
            .unwrap_or(0),
    );
    let kind_fits = |from: Kind, to: Kind| {
        from == to
            || (from.is_picture() && to.is_picture())
            || (from.is_sound() && to.is_sound())
            || matches!(
                (from, to),
                (Kind::Titles, Kind::Subtitles) | (Kind::Subtitles, Kind::Titles)
            )
    };
    let which: HashSet<Id> = all.iter().cloned().collect();
    let Work { v, ids: names, here, .. } = w;
    let place = place_of(v, here.as_ref());
    let mut taken = place.take(&which);
    if let Some(l) = layer {
        for (t, c) in &taken {
            if chosen.contains_key(&c.id)
                && (!kind_fits(t.kind, l.kind)
                    || (c.what == What::Layer && l.kind != Kind::Overlay))
            {
                return Err(a.wrong(
                    "does_not_fit",
                    "track",
                    format!("{} is on {} and cannot go on {}.", c.id, t.kind.word(), l.kind.word()),
                    "",
                ));
            }
        }
    }
    for (t, c) in &mut taken {
        let c = Arc::make_mut(c);
        let n = chosen.get(&c.id).copied();
        c.at = match (&sum, n) {
            (Some(s), Some(n)) => {
                let v = s.at(&Here { n, count: ids.len(), col: n, key: "to", ..Here::default() });
                if !v.is_finite() {
                    return Err(a.wrong("bad_value", "to", "This sum has no answer.", ""));
                }
                rate.frames(v).max(0)
            }
            _ => c.at + step,
        };
        if n.is_some() {
            if tie.is_some() {
                c.tied = tie.clone();
            }
            if let Some(l) = layer {
                *t = l.one.unwrap_or(TrackId {
                    kind: l.kind,
                    no: if t.kind == l.kind { t.no } else { 0 },
                });
            }
        }
    }
    taken.sort_by_key(|(_, c)| c.at);
    if over {
        for (t, c) in taken {
            let id = if place.track(t).is_some() { t } else { TrackId::first(t.kind) };
            place.carve(id, c.at, c.end(), names, rate);
            place.lay(id, c);
        }
        return Told::clips(ids);
    }
    let strict = layer.and_then(|l| l.one).filter(|t| *t != TrackId::PICTURE);
    let mut f = Filler::new(place);
    let mut away = 0;
    for (t, c) in taken {
        let (id, at, mine) = (Arc::clone(&c.id), c.at, chosen.contains_key(&c.id));
        let only = mine && strict.is_some();
        match f.add(t.kind, Some(t), only, c) {
            Some(new) if new != t && t.no > 0 && mine => away += 1,
            Some(_) => {}
            None => {
                return Err(a.wrong(
                    "taken",
                    "track",
                    format!("\"{t}\" is taken at {}, so {id} has no room there.", rate.short(at)),
                    "Leave the number out, or say over=true.",
                ));
            }
        }
    }
    f.finish();
    if away > 0 {
        w.note(if away == 1 {
            "Its layer was taken there, so it lies on another one".to_string()
        } else {
            format!("{away} of them lie on another layer, because theirs was taken")
        });
    }
    Told::clips(ids)
}

/// Another order for the main pictures. What lies wholly over a shot goes
/// with it; music and everything longer stays.
fn order(w: &mut Work<'_>, a: &Args, ids: &[Id]) -> Out {
    let key = if a.has("before") { "before" } else { "after" };
    if a.has("to") || a.has("by") || a.has("track") || (a.has("before") && a.has("after")) {
        return Err(a.wrong(
            "bad_value",
            key,
            format!("{key}= changes the order and takes no other place."),
            "",
        ));
    }
    let target = w.look().clip(&a.need(key)?).map_err(|m| a.miss(key, m))?;
    let place = w.place();
    let Some(main) = place.track(TrackId::PICTURE) else { return Err(a.missing(key)) };
    let on_main = |id: &Id| main.clips.iter().any(|c| c.id == *id);
    if let Some(id) = ids.iter().chain([&target]).find(|i| !on_main(i)) {
        return Err(a.wrong(
            "does_not_fit",
            key,
            format!("{id} is not on the main picture."),
            "Use to= for clips on other layers.",
        ));
    }
    if ids.contains(&target) {
        return Err(a.wrong("bad_value", key, "A clip cannot stand before or after itself.", ""));
    }
    if main.head.locked {
        return Err(a.wrong(
            "locked",
            "clip",
            "The main picture is locked.",
            "track_set picture locked=false",
        ));
    }
    // Each shot with the empty time behind it.
    let shots: Vec<(Arc<Clip>, i64)> = main
        .clips
        .iter()
        .enumerate()
        .map(|(i, c)| (Arc::clone(c), main.clips.get(i + 1).map_or(c.end(), |n| n.at) - c.at))
        .collect();
    let start = shots.first().map_or(0, |(c, _)| c.at);
    let (moving, mut rest): (Vec<_>, Vec<_>) =
        shots.iter().cloned().partition(|(c, _)| ids.contains(&c.id));
    let at =
        rest.iter().position(|(c, _)| c.id == target).unwrap_or(0) + usize::from(key == "after");
    rest.splice(at..at, moving);
    let mut new: HashMap<Id, i64> = HashMap::new();
    let mut now = start;
    for (c, long) in &rest {
        new.insert(Arc::clone(&c.id), now - c.at);
        now += long;
    }
    // What belongs to a shot: it starts in it and does not go on past it.
    let mut with: HashMap<Id, i64> = HashMap::new();
    let near = 6;
    for t in place.tracks.iter().filter(|t| t.id != TrackId::PICTURE && !t.head.locked) {
        for c in &t.clips {
            let host = shots.iter().find(|(s, long)| {
                c.at >= s.at - near && c.at < s.at + long && c.end() <= s.at + long + near
            });
            if let Some((s, _)) = host
                && let Some(by) = new.get(&s.id).filter(|by| **by != 0)
            {
                with.insert(Arc::clone(&c.id), *by);
            }
        }
    }
    let place = w.place_mut();
    let shots: Vec<Arc<Clip>> = rest
        .into_iter()
        .map(|(mut c, _)| {
            let by = new.get(&c.id).copied().unwrap_or(0);
            if by != 0 {
                Arc::make_mut(&mut c).at += by;
            }
            c
        })
        .collect();
    if let Some(t) = place.track_mut(TrackId::PICTURE) {
        t.clips = shots;
    }
    let mut taken = place.take(&with.keys().cloned().collect());
    for (_, c) in &mut taken {
        let by = with.get(&c.id).copied().unwrap_or(0);
        let c = Arc::make_mut(c);
        c.at = (c.at + by).max(0);
    }
    taken.sort_by_key(|(_, c)| c.at);
    let along = taken.len();
    let mut f = Filler::new(place);
    for (t, c) in taken {
        f.add(t.kind, Some(t), false, c);
    }
    f.finish();
    if along > 0 {
        w.note(if along == 1 {
            "One clip over them came along".to_string()
        } else {
            format!("{along} clips over them came along")
        });
    }
    Told::clips(ids.to_vec())
}

pub fn trim(w: &mut Work<'_>, a: &Args) -> Out {
    let (start, end) = (w.frames(a, "start")?, w.frames(a, "end")?);
    let length = a.text("length");
    if start.is_none() && end.is_none() && length.is_none() {
        return Err(a.wrong("missing", "length", "Say how.", "length=2s, start=6f or end=-12f"));
    }
    if end.is_some() && length.is_some() {
        return Err(a.wrong("bad_value", "end", "Either length= or end=, not both.", ""));
    }
    let ripple = a.switch("ripple")?.unwrap_or(false);
    let ids = w.chosen(a)?;
    let rate = w.v.rate;
    let mut order: Vec<(i64, Id)> =
        ids.iter().filter_map(|i| Some((w.place().clip(i)?.at, Arc::clone(i)))).collect();
    order.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut short: Vec<Id> = Vec::new();
    for (n, (_, id)) in order.iter().enumerate() {
        let Some((t, i)) = w.place().find(id) else { continue };
        let track = &w.place().tracks[t];
        let c = Arc::clone(&track.clips[i]);
        let before = if i > 0 { track.clips[i - 1].end() } else { 0 };
        let next = track.clips.get(i + 1).map_or(i64::MAX, |n| n.at);
        let kind = track.id.kind;
        let skip = HashSet::from([Arc::clone(id)]);
        if let Some(want) = start {
            let mut n = want.min(c.length - 1);
            if n < 0 {
                let room = if ripple { i64::MAX } else { c.at - before };
                let most = room.min(w.spare(&c, true).unwrap_or(i64::MAX));
                n = n.max(-most);
            }
            if n != want {
                short.push(Arc::clone(id));
            }
            if ripple && n < 0 {
                w.time_in(c.at, -n, &skip);
            }
            if let Some(c) = w.place_mut().clip_mut(id) {
                c.cut_head(n, rate);
                if ripple {
                    c.at -= n;
                }
            }
            if ripple && n > 0 {
                w.time_out(c.at, c.at + n, &skip);
            }
        }
        let Some(c) = w.place().clip(id).cloned() else { continue };
        let want = if let Some(t) = &length {
            match t.strip_prefix("to:") {
                Some("next") if next < i64::MAX => next - c.at,
                Some(to) => until_when(w, a, to, kind, c.at)? - c.at,
                None => {
                    let s = Sum::read(t, Unit::Time(rate))
                        .map_err(|e| a.wrong("bad_value", "length", e, "Such as length=2s"))?;
                    let here = Here {
                        n: ids.len() - 1 - n,
                        count: ids.len(),
                        was: rate.seconds(c.length),
                        key: "length",
                        ..Here::default()
                    };
                    rate.frames(w.answer(a, "length", &s, &here)?)
                }
            }
        } else {
            c.length + end.unwrap_or(0)
        };
        if want < 1 {
            return Err(a.wrong(
                "bad_value",
                if length.is_some() { "length" } else { "end" },
                format!("Nothing would be left of {id}."),
                "clip_remove takes it away.",
            ));
        }
        let mut long = want;
        if want > c.length {
            let room = if ripple { i64::MAX } else { next - c.at };
            let most = w.spare(&c, false).map_or(i64::MAX, |s| c.length + s);
            long = want.min(room).min(most).max(c.length);
        }
        if long != want {
            short.push(Arc::clone(id));
        }
        let more = long - c.length;
        if ripple && more > 0 {
            w.time_in(c.end(), more, &skip);
        }
        if let Some(c) = w.place_mut().clip_mut(id) {
            c.cut_tail(-more);
        }
        if ripple && more < 0 {
            w.time_out(c.end() + more, c.end(), &skip);
        }
    }
    short.dedup();
    if let [one] = &short[..] {
        w.note(format!(
            "{one} could not go as far as asked: its source ends there, or another clip begins"
        ));
    } else if !short.is_empty() {
        w.note(format!("{} of them could not go as far as asked", short.len()));
    }
    Told::clips(ids)
}

pub fn split(w: &mut Work<'_>, a: &Args) -> Out {
    let which: Option<HashSet<Id>> = if a.has("clip") || a.has("where") {
        Some(w.chosen(a)?.into_iter().collect())
    } else {
        None
    };
    let at = whens(w, a, "at")?;
    let rate = w.v.rate;
    let Work { v, ids, here, .. } = w;
    let place = place_of(v, here.as_ref());
    let mut which = which;
    let mut made = Vec::new();
    for f in &at {
        let new = place.split(*f, which.as_ref(), ids, rate);
        if let Some(q) = &mut which {
            q.extend(new.iter().cloned());
        }
        made.extend(new);
    }
    if made.is_empty() {
        let t = at.first().map_or(String::new(), |f| rate.short(*f));
        return Err(a.wrong(
            "not_found",
            "at",
            format!("There is nothing to cut through at {t}."),
            "At an edge there is a cut already. video_read shows the times.",
        ));
    }
    let text = format!("Split: the new right halves are {}", list_of(&made));
    Told::both(made, text)
}

/// "a, b, c and 12 more".
pub(crate) fn list_of(ids: &[Id]) -> String {
    let head: Vec<&str> = ids.iter().take(6).map(|i| &**i).collect();
    let more = ids.len().saturating_sub(6);
    if more > 0 { format!("{} and {more} more", head.join(", ")) } else { head.join(", ") }
}

pub fn slip(w: &mut Work<'_>, a: &Args) -> Out {
    let by = w.span(a, "by")?;
    let from = w.span(a, "from")?;
    if by.is_none() == from.is_none() {
        return Err(a.wrong(
            "missing",
            "by",
            "Say how far.",
            "by=1s shows a later part, from=0:04 the part that starts there",
        ));
    }
    let ids = w.chosen(a)?;
    let mut stuck = 0;
    for id in &ids {
        let Some(c) = w.place().clip(id).cloned() else { continue };
        if !matches!(c.what, What::Source(_) | What::Comp(_)) {
            return Err(a.wrong(
                "does_not_fit",
                "clip",
                format!("{id} has no other part to show."),
                "",
            ));
        }
        let want = from.unwrap_or(c.from + by.unwrap_or(0.0));
        // A comp that got shorter may end before its clip: that one may stay as it is.
        let last =
            w.v.frames_of(&c).map_or(f64::MAX, |all| (all - c.travel(c.length as f64)).max(c.from));
        let new = tidy(want.clamp(0.0, last));
        if (new - want).abs() > 0.5 {
            stuck += 1;
        }
        if let Some(c) = w.place_mut().clip_mut(id) {
            c.from = new;
        }
    }
    if stuck > 0 {
        w.note("Its source has no more on that side, so it went as far as it could");
    }
    Told::clips(ids)
}

pub fn slide(w: &mut Work<'_>, a: &Args) -> Out {
    let by = w.frames(a, "by")?.ok_or_else(|| a.missing("by"))?;
    let ids = w.chosen(a)?;
    let [id] = &ids[..] else {
        return Err(a.wrong("bad_value", "clip", "One clip at a time.", ""));
    };
    let Some((t, i)) = w.place().find(id) else { return Err(a.missing("clip")) };
    let l = &w.place().tracks[t].clips;
    let c = Arc::clone(&l[i]);
    let prev = i.checked_sub(1).map(|i| Arc::clone(&l[i])).filter(|p| p.end() == c.at);
    let next = l.get(i + 1).filter(|n| n.at == c.end()).map(Arc::clone);
    let (Some(p), Some(n)) = (prev, next) else {
        return Err(a.wrong(
            "does_not_fit",
            "clip",
            format!("{id} has no neighbour touching it on both sides."),
            "clip_move moves it.",
        ));
    };
    let most = if by > 0 {
        (n.length - 1).min(w.spare(&p, false).unwrap_or(i64::MAX))
    } else {
        (p.length - 1).min(w.spare(&n, true).unwrap_or(i64::MAX))
    };
    let go = by.clamp(-most, most);
    if go == 0 {
        return Err(a.wrong("out_of_range", "by", "The clips beside it have no more to show.", ""));
    }
    if go != by {
        let far = w.secs(go.abs());
        w.note(format!("It went {far}; the clips beside it have no more"));
    }
    let rate = w.v.rate;
    let place = w.place_mut();
    if let Some(p) = place.clip_mut(&p.id) {
        p.cut_tail(-go);
    }
    if let Some(n) = place.clip_mut(&n.id) {
        n.cut_head(go, rate);
    }
    if let Some(c) = place.clip_mut(id) {
        c.at += go;
    }
    Told::clips(ids)
}

/// A cut: the clip before it, the one after it, and when it is.
pub(crate) type Cut = (Id, Id, i64);

/// The cuts a command means: near a time, between two clips, after one, or all.
pub(crate) fn cuts(w: &Work<'_>, a: &Args) -> Res<Vec<Cut>> {
    let place = w.place();
    let named = |n: &str, key: &str| w.look().clip(n).map_err(|m| a.miss(key, m));
    let between = match a.list("between") {
        None => None,
        Some(l) if l.len() == 2 => Some((named(&l[0], "between")?, named(&l[1], "between")?)),
        Some(_) => {
            return Err(a.wrong(
                "bad_value",
                "between",
                "Name the two clips beside the cut.",
                "between=[lake, canoe]",
            ));
        }
    };
    let after = match a.text("after") {
        None => None,
        Some(t) => Some(named(&t, "after")?),
    };
    let layer = match w.old_layer(a, "track")? {
        Some(l) => l,
        None => {
            // The layer of the clips that were named.
            let clip = between.as_ref().map(|b| &b.0).or(after.as_ref());
            let id = clip
                .and_then(|c| place.find(c))
                .map_or(TrackId::PICTURE, |(t, _)| place.tracks[t].id);
            crate::find::Layer { kind: id.kind, one: Some(id) }
        }
    };
    let mut all: Vec<Cut> = place
        .tracks
        .iter()
        .filter(|t| layer.one.map_or(t.id.kind == layer.kind, |o| o == t.id))
        .flat_map(|t| t.clips.windows(2))
        .filter(|w| w[0].end() == w[1].at)
        .map(|w| (Arc::clone(&w[0].id), Arc::clone(&w[1].id), w[1].at))
        .collect();
    all.sort_by_key(|c| c.2);
    let rate = w.v.rate;
    if let Some(t) = a.text("at") {
        let f = w.moment(a, "at", &t, 0)?.0;
        let near = all.iter().min_by_key(|c| (c.2 - f).abs());
        return match near {
            Some(c) if (c.2 - f).abs() <= rate.whole() => Ok(vec![c.clone()]),
            _ => {
                let near = near.map_or(String::new(), |c| {
                    format!(" The nearest one is at {}.", rate.short(c.2))
                });
                Err(a.wrong(
                    "not_found",
                    "at",
                    format!("There is no cut at {}.{near}", rate.short(f)),
                    "",
                ))
            }
        };
    }
    if let Some((x, y)) = between {
        all.retain(|c| (c.0 == x && c.1 == y) || (c.0 == y && c.1 == x));
        if all.is_empty() {
            return Err(a.wrong(
                "not_found",
                "between",
                format!("{x} and {y} do not touch."),
                "Two clips on one layer, one right after the other, make a cut.",
            ));
        }
    } else if let Some(x) = after {
        all.retain(|c| c.0 == x);
        if all.is_empty() {
            return Err(a.wrong(
                "not_found",
                "after",
                format!("Nothing touches the end of {x}."),
                "",
            ));
        }
    }
    if all.is_empty() {
        return Err(a.wrong(
            "not_found",
            "",
            "There is no cut there.",
            "Two clips on one layer, one right after the other, make a cut.",
        ));
    }
    Ok(all)
}

pub fn roll(w: &mut Work<'_>, a: &Args) -> Out {
    if !(a.has("at") || a.has("between") || a.has("after")) {
        return Err(a.wrong(
            "missing",
            "at",
            "Say which cut.",
            "at=0:04, between=[lake, canoe] or after=lake",
        ));
    }
    let cut = cuts(w, a)?.remove(0);
    let by = match (w.frames(a, "by")?, a.text("to")) {
        (Some(n), None) => n,
        (None, Some(t)) => w.moment(a, "to", &t, 0)?.0 - cut.2,
        _ => return Err(a.wrong("missing", "by", "Say where to: by=12f or to=0:20.", "")),
    };
    let place = w.place();
    let (Some(x), Some(y)) = (place.clip(&cut.0).cloned(), place.clip(&cut.1).cloned()) else {
        return Err(a.missing("at"));
    };
    let most = if by > 0 {
        (y.length - 1).min(w.spare(&x, false).unwrap_or(i64::MAX))
    } else {
        (x.length - 1).min(w.spare(&y, true).unwrap_or(i64::MAX))
    };
    let go = by.clamp(-most, most);
    if go == 0 && by != 0 {
        return Err(a.wrong(
            "out_of_range",
            "by",
            "The clips beside this cut have no more to show.",
            "",
        ));
    }
    if go != by {
        let far = w.secs(go.abs());
        w.note(format!("It went {far}; there is no more to show on that side"));
    }
    let rate = w.v.rate;
    let place = w.place_mut();
    if let Some(x) = place.clip_mut(&x.id) {
        x.cut_tail(-go);
    }
    if let Some(y) = place.clip_mut(&y.id) {
        y.cut_head(go, rate);
    }
    let text =
        format!("The cut between {} and {} is at {} now", cut.0, cut.1, rate.short(cut.2 + go));
    Told::both(vec![cut.0, cut.1], text)
}

pub fn remove(w: &mut Work<'_>, a: &Args) -> Out {
    let close = a.switch("close")?.unwrap_or(false);
    let ids = w.chosen(a)?;
    let mut which: HashSet<Id> = ids.iter().cloned().collect();
    let place = w.place();
    // A voice takes its subtitle along; the other way round it stays.
    let links: HashSet<Id> = place
        .clips()
        .filter(|(t, c)| t.kind == Kind::Voice && which.contains(&c.id))
        .filter_map(|(_, c)| c.link.clone())
        .collect();
    let words: Vec<Id> = place
        .clips()
        .filter(|(t, c)| {
            t.kind == Kind::Subtitles
                && !which.contains(&c.id)
                && c.link.as_ref().is_some_and(|l| links.contains(l))
        })
        .map(|(_, c)| Arc::clone(&c.id))
        .collect();
    let along = words.len();
    which.extend(words);
    let all = place.count();
    let names = list_of(&ids);
    let place = w.place_mut();
    let gone = place.take(&which);
    let mut more = 0;
    if close {
        // The time of the main pictures, or of all when there are none.
        let main = gone.iter().any(|(t, _)| *t == TrackId::PICTURE);
        let mut holes: Vec<(i64, i64)> = gone
            .iter()
            .filter(|(t, _)| !main || *t == TrackId::PICTURE)
            .map(|(_, c)| (c.at, c.end()))
            .collect();
        holes.sort_unstable();
        let mut one: Vec<(i64, i64)> = Vec::new();
        for (x, y) in holes {
            match one.last_mut() {
                Some(l) if x <= l.1 => l.1 = l.1.max(y),
                _ => one.push((x, y)),
            }
        }
        for (x, y) in one.into_iter().rev() {
            w.time_out(x, y, &HashSet::new());
        }
        more = all - gone.len() - w.place().count();
    }
    if along > 0 {
        w.note(if along == 1 {
            "Its subtitle went too".to_string()
        } else {
            format!("{along} subtitles went too")
        });
    }
    if more > 0 {
        w.note(if more == 1 {
            "One clip that lay wholly in that time went too".to_string()
        } else {
            format!("{more} clips that lay wholly in that time went too")
        });
    }
    Told::gone(ids, format!("Removed {names}"))
}

pub fn copy(w: &mut Work<'_>, a: &Args) -> Out {
    let ids = w.chosen(a)?;
    let count = a.count("count", MOST)?.unwrap_or(1);
    if count * ids.len() > MOST {
        return Err(a.wrong("bad_value", "count", format!("{MOST} at once is the most."), ""));
    }
    let layer = w.layer(a, "track")?;
    if let Some(l) = layer {
        w.need(a, "track", l)?;
    }
    let chosen: HashSet<&Id> = ids.iter().collect();
    let list: Vec<(TrackId, Arc<Clip>)> = w
        .place()
        .clips()
        .filter(|(_, c)| chosen.contains(&c.id))
        .map(|(t, c)| (t, Arc::clone(c)))
        .collect();
    let from = list.iter().map(|(_, c)| c.at).min().unwrap_or(0);
    let to = list.iter().map(|(_, c)| c.end()).max().unwrap_or(0);
    let start = match a.text("to") {
        Some(t) => w.moment(a, "to", &t, to - from)?.0.max(0),
        None => to,
    };
    let every = w.span(a, "every")?.unwrap_or((to - from) as f64);
    if every <= 0.0 && count > 1 {
        return Err(a.wrong("bad_value", "every", "every has to be longer than nothing.", ""));
    }
    if let Some(l) = layer
        && let Some((t, c)) = list.iter().find(|(_, c)| !may_go(l.kind, &item(w, c.what.clone())))
    {
        return Err(a.wrong(
            "does_not_fit",
            "track",
            format!("{} is on {} and cannot go on {}.", c.id, t.kind.word(), l.kind.word()),
            "",
        ));
    }
    let Work { v, ids: names, here, .. } = w;
    let place = place_of(v, here.as_ref());
    let mut new: Vec<(TrackId, Clip)> = Vec::with_capacity(list.len() * count);
    for i in 0..count {
        let by = start - from + (i as f64 * every).round() as i64;
        let mut links: HashMap<Id, Id> = HashMap::new();
        for (t, c) in &list {
            let mut c = (**c).clone();
            c.id = names.make(&base_of(&c.id));
            c.at += by;
            c.tied = None;
            c.link =
                c.link.map(|l| Arc::clone(links.entry(l).or_insert_with(|| names.make("link"))));
            let t = layer.map_or(*t, |l| l.one.unwrap_or(TrackId { kind: l.kind, no: t.no }));
            new.push((t, c));
        }
    }
    new.sort_by_key(|(_, c)| c.at);
    let made: Vec<Id> = new.iter().map(|(_, c)| Arc::clone(&c.id)).collect();
    let mut f = Filler::new(place);
    for (t, c) in new {
        f.add(t.kind, Some(t), false, Arc::new(c));
    }
    f.finish();
    Told::clips(made)
}

pub fn replace(w: &mut Work<'_>, a: &Args) -> Out {
    let what = w.source(a, "source", &a.need("source")?)?;
    let from = w.span(a, "from")?;
    let new = item(w, what.clone());
    let ids = w.chosen(a)?;
    let place = w.place();
    for id in &ids {
        if let Some((t, i)) = place.find(id) {
            let track = place.tracks[t].id;
            if !may_go(track.kind, &new) || matches!(track.kind, Kind::Titles | Kind::Subtitles) {
                return Err(a.wrong(
                    "does_not_fit",
                    "source",
                    format!("\"{}\" cannot be on {}.", new.word, track.kind.word()),
                    "",
                ));
            }
            if matches!(place.tracks[t].clips[i].what, What::Layer) {
                return Err(a.wrong(
                    "does_not_fit",
                    "clip",
                    format!("{id} is an effect layer."),
                    "",
                ));
            }
        }
    }
    let mut short = 0;
    w.place_mut().each(&ids, |_, _, c| {
        c.what = what.clone();
        c.from = tidy(from.unwrap_or(0.0).max(0.0));
        c.words = Arc::from([]);
        c.set_say(Say::Name, "");
        if let Some(all) = new.all {
            if c.from >= all {
                return Err(a.wrong(
                    "out_of_range",
                    "from",
                    format!("\"{}\" is not that long.", new.word),
                    "",
                ));
            }
            let long = c.length;
            c.fit(all);
            short += usize::from(c.length < long);
        }
        Ok(())
    })?;
    if short > 0 {
        w.note(format!(
            "\"{}\" is shorter than what was there, so {} shorter now",
            new.word,
            if short == 1 { "the clip is".to_string() } else { format!("{short} clips are") }
        ));
    }
    Told::clips(ids)
}

pub fn link(w: &mut Work<'_>, a: &Args) -> Out {
    let ids = w.chosen(a)?;
    if ids.len() < 2 {
        return Err(a.wrong(
            "bad_value",
            "clip",
            "It takes two or more to link.",
            "clip_link clip=[voice-1, lake-2]",
        ));
    }
    let l = w.ids.make("link");
    w.place_mut().each(&ids, |_, _, c| -> Res<()> {
        c.link = Some(Arc::clone(&l));
        Ok(())
    })?;
    Told::clips(ids)
}

pub fn unlink(w: &mut Work<'_>, a: &Args) -> Out {
    let ids = w.chosen(a)?;
    let to = match w.layer(a, "track")? {
        Some(l) if !l.kind.is_sound() => {
            return Err(a.wrong(
                "does_not_fit",
                "track",
                "Sound goes on voice, music or effects.",
                "",
            ));
        }
        Some(l) => {
            w.need(a, "track", l)?;
            Some(l)
        }
        None => None,
    };
    let mut sounds: Vec<(Clip, Kind)> = Vec::new();
    let mut loose = 0;
    for id in &ids {
        let Some((t, i)) = w.place().find(id) else { continue };
        let kind = w.place().tracks[t].id.kind;
        let c = Arc::clone(&w.place().tracks[t].clips[i]);
        if c.link.is_some() {
            loose += 1;
            if let Some(c) = w.place_mut().clip_mut(id) {
                c.link = None;
            }
            continue;
        }
        let silent = matches!(c.num(Prop::Volume), Some(Num::Still(v)) if *v == 0.0);
        let has =
            c.source().and_then(|s| w.v.source(s)).is_some_and(|s| s.facts.sound || s.unknown());
        if !kind.is_picture() || !has || silent {
            continue;
        }
        let mut s = c.only_sound();
        s.id = w.ids.make(&format!("{}-sound", base_of(id)));
        if let Some(c) = w.place_mut().clip_mut(id) {
            c.set(Prop::Volume, Num::Still(0.0));
            c.set(Prop::Pan, Num::Still(0.0));
        }
        let kind = to.map_or_else(
            || if c.words.is_empty() { Kind::Effects } else { Kind::Voice },
            |l| l.kind,
        );
        sounds.push((s, kind));
    }
    if loose == 0 && sounds.is_empty() {
        return Err(a.wrong(
            "does_not_fit",
            "clip",
            "These are not linked and have no sound of their own.",
            "",
        ));
    }
    let made: Vec<Id> = sounds.iter().map(|(s, _)| Arc::clone(&s.id)).collect();
    sounds.sort_by_key(|(s, _)| s.at);
    let mut f = Filler::new(w.place_mut());
    for (s, kind) in sounds {
        f.add(kind, to.and_then(|l| l.one), false, Arc::new(s));
    }
    f.finish();
    if made.is_empty() { Told::clips(ids) } else { Told::clips(made) }
}

pub fn freeze(w: &mut Work<'_>, a: &Args) -> Out {
    let at = match a.text("at") {
        Some(t) => w.moment(a, "at", &t, 0)?.0,
        None => w.world.playhead(),
    };
    let long = w.frames(a, "length")?.unwrap_or(w.v.rate.whole());
    if long < 1 {
        return Err(a.wrong("bad_value", "length", "length has to be longer than nothing.", ""));
    }
    let rate = w.v.rate;
    let c = if a.has("clip") {
        let id = w.chosen(a)?.remove(0);
        w.place().clip(&id).cloned()
    } else {
        w.place().track(TrackId::PICTURE).and_then(|t| t.hit(at)).cloned()
    };
    let Some(c) = c.filter(|c| c.at <= at && c.end() > at) else {
        return Err(a.wrong(
            "not_found",
            "at",
            format!("There is no picture at {}.", rate.short(at)),
            "Say which clip, and a time inside it.",
        ));
    };
    let Some((t, _)) = w.place().find(&c.id) else { return Err(a.missing("clip")) };
    let track = w.place().tracks[t].id;
    if !track.kind.is_picture() || !matches!(c.what, What::Source(_) | What::Comp(_)) {
        return Err(a.wrong(
            "does_not_fit",
            "clip",
            format!("{} is not a picture that moves.", c.id),
            "",
        ));
    }
    if w.place().tracks[t].head.locked {
        return Err(a.wrong("locked", "clip", format!("{} is on a locked layer.", c.id), ""));
    }
    let l = (at - c.at) as f64;
    let mut still = (*c).clone();
    still.id = w.ids.make(&base_of(&c.id));
    still.at = at;
    still.length = long;
    still.from = tidy(c.source_at(l).max(0.0));
    still.reverse = false;
    still.fade_in = 0;
    still.fade_out = 0;
    still.link = None;
    still.tied = None;
    still.words = Arc::from([]);
    for (p, _) in &c.nums {
        still.set(*p, Num::Still(tidy(c.value(*p, l))));
    }
    still.set(Prop::Speed, Num::Still(0.0));
    for e in &mut still.effects {
        for (_, n) in &mut e.nums {
            *n = Num::Still(tidy(n.at(l)));
        }
    }
    let id = Arc::clone(&still.id);
    let Work { v, ids, here, .. } = w;
    if at > c.at {
        let one = HashSet::from([Arc::clone(&c.id)]);
        place_of(v, here.as_ref()).split(at, Some(&one), ids, rate);
    }
    w.time_in(at, long, &HashSet::new());
    w.place_mut().lay(track, Arc::new(still));
    Told::clips(vec![id])
}

pub fn gap_close(w: &mut Work<'_>, a: &Args) -> Out {
    let layer = w.old_layer(a, "track")?;
    let track = layer.map_or(TrackId::PICTURE, |l| l.one.unwrap_or(TrackId::first(l.kind)));
    let near = match a.text("at") {
        Some(t) => Some(w.moment(a, "at", &t, 0)?.0),
        None => None,
    };
    let Some(t) = w.place().track(track) else { return Err(a.missing("track")) };
    if t.head.locked {
        return Err(a.wrong("locked", "track", format!("The layer \"{track}\" is locked."), ""));
    }
    let mut gaps: Vec<(i64, i64)> = Vec::new();
    let mut end = 0;
    for c in &t.clips {
        if c.at > end {
            gaps.push((end, c.at));
        }
        end = c.end();
    }
    if let Some(f) = near {
        gaps.retain(|(x, y)| (*x..*y).contains(&f));
    }
    if gaps.is_empty() {
        return Err(a.wrong("not_found", "at", "There is no gap there.", ""));
    }
    let long: i64 = gaps.iter().map(|(x, y)| y - x).sum();
    for (x, y) in gaps.iter().rev() {
        if track == TrackId::PICTURE {
            w.time_out(*x, *y, &HashSet::new());
        } else if let Some(t) = w.place_mut().track_mut(track) {
            for c in &mut t.clips {
                if c.at >= *y {
                    Arc::make_mut(c).at -= y - x;
                }
            }
        }
    }
    let text = format!(
        "Closed {} of {} in all",
        if gaps.len() == 1 { "a gap".to_string() } else { format!("{} gaps", gaps.len()) },
        w.secs(long)
    );
    Told::say(gaps.len(), text)
}

/// How fast a clip should play.
pub(crate) enum Pace {
    Speed(f64),
    /// As fast as it takes to be this long.
    Length(i64),
}

/// Another speed. The same part is seen, so the clip gets another length;
/// or it keeps its length and shows more or less.
pub(crate) fn retime(
    w: &mut Work<'_>,
    a: &Args,
    id: &Id,
    pace: Pace,
    keep: bool,
    ripple: Option<bool>,
) -> Res<()> {
    let Some((t, i)) = w.place().find(id) else { return Ok(()) };
    let track = &w.place().tracks[t];
    let (on, c) = (track.id, Arc::clone(&track.clips[i]));
    let next = track.clips.get(i + 1).map(|n| n.at);
    let whole = c.travel(c.length as f64);
    let speed = match pace {
        Pace::Speed(v) => v,
        Pace::Length(l) => whole / l.max(1) as f64,
    };
    if !(0.01..=100.0).contains(&speed) {
        return Err(a.wrong(
            "out_of_range",
            "speed",
            format!("speed goes from 0.01 to 100, not to {}.", crate::json::number(tidy(speed))),
            "clip_freeze holds a picture still.",
        ));
    }
    let mut n = (*c).clone();
    n.set(Prop::Speed, Num::Still(tidy(speed)));
    let mut long = if keep {
        c.length
    } else {
        match pace {
            Pace::Length(l) => l,
            Pace::Speed(_) => (whole / speed).round() as i64,
        }
    };
    long = long.max(1);
    n.length = long;
    if keep {
        if let Some(all) = w.v.frames_of(&c) {
            n.fit(all);
        }
    } else {
        let by = long as f64 / c.length as f64;
        n.nums = n
            .nums
            .iter()
            .map(|(p, v)| (*p, if *p == Prop::Speed { v.clone() } else { v.stretched(by) }))
            .collect();
        for e in &mut n.effects {
            for (_, v) in &mut e.nums {
                *v = v.stretched(by);
            }
        }
        n.words =
            n.words.iter().map(|q| crate::doc::Word { at: tidy(q.at * by), ..q.clone() }).collect();
        n.fade_in = n.fade_in.min(long);
        n.fade_out = n.fade_out.min(long);
    }
    let ripple = ripple.unwrap_or(on == TrackId::PICTURE && next.is_some());
    let (end, mut diff) = (c.end(), n.length - c.length);
    let skip = HashSet::from([Arc::clone(id)]);
    if diff > 0
        && !ripple
        && let Some(next) = next
        && c.at + n.length > next
    {
        n.length = next - c.at;
        diff = n.length - c.length;
        w.note(format!("{id} is cut off where the next clip begins; ripple=true makes room"));
    }
    if ripple && diff > 0 {
        w.time_in(end, diff, &skip);
    }
    if let Some(c) = w.place_mut().clip_mut(id) {
        *c = n;
    }
    if ripple && diff < 0 {
        w.time_out(end + diff, end, &skip);
    }
    Ok(())
}

pub fn speed_set(w: &mut Work<'_>, a: &Args) -> Out {
    let speed = w.sum(a, "speed", Unit::Plain)?;
    let length = w.frames(a, "length")?;
    let keep = a.switch("keep")?.unwrap_or(false);
    let ripple = a.switch("ripple")?;
    if speed.is_none() == length.is_none() {
        return Err(a.wrong(
            "missing",
            "speed",
            "Say how fast, or how long.",
            "speed=0.5 or length=4s",
        ));
    }
    if length.is_some_and(|l| l < 1) {
        return Err(a.wrong("bad_value", "length", "length has to be longer than nothing.", ""));
    }
    let ids = w.chosen(a)?;
    let mut order: Vec<(usize, Id, i64)> = ids
        .iter()
        .enumerate()
        .filter_map(|(n, i)| Some((n, Arc::clone(i), w.place().clip(i)?.at)))
        .collect();
    order.sort_by_key(|(_, _, at)| std::cmp::Reverse(*at));
    for (n, id, _) in order {
        let Some(c) = w.place().clip(&id) else { continue };
        if !matches!(c.what, What::Source(_) | What::Comp(_)) {
            return Err(a.wrong(
                "does_not_fit",
                "clip",
                format!("{id} has no speed."),
                "speed is for videos, sounds and comps.",
            ));
        }
        let was = c.value(Prop::Speed, 0.0);
        let pace = match (&speed, length) {
            (Some(s), _) => Pace::Speed(w.answer(
                a,
                "speed",
                s,
                &Here { n, count: ids.len(), was, key: "speed", ..Here::default() },
            )?),
            (None, l) => Pace::Length(l.unwrap_or(1)),
        };
        retime(w, a, &id, pace, keep, ripple)?;
    }
    Told::clips(ids)
}

pub fn reverse(w: &mut Work<'_>, a: &Args) -> Out {
    let on = a.switch("on")?;
    let ids = w.chosen(a)?;
    w.place_mut().each(&ids, |_, _, c| {
        if !matches!(c.what, What::Source(_) | What::Comp(_)) {
            return Err(a.wrong(
                "does_not_fit",
                "clip",
                format!("{} cannot play backwards.", c.id),
                "",
            ));
        }
        c.reverse = on.unwrap_or(!c.reverse);
        Ok(())
    })?;
    Told::clips(ids)
}
