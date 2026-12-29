//! The numbers of `sound_look`: what an agent reads beside the graphs.

use serde_json::{Map, Value, json};

use super::Own;
use crate::chart::said;
use crate::hear::{Heard, Tone, db, lufs, note_name, note_of, note_word};
use crate::music::{Note, Piece};
use crate::short;
use crate::voice::{self, Hill, Pitch};

/// Most moments listed at once, and most bars.
const MANY: usize = 40;
const BARS: usize = 100;
/// A chord less sure than this is named by chance as often as not.
pub const CLEARLY: f64 = 0.05;

/// A level of a wave, in dB under the loudest a file can hold.
fn level(v: f64) -> Value {
    short(20.0 * v.max(1e-7).log10(), 1)
}

/// What is said of every sound, and more of what a view is about.
pub fn facts(o: &Own, view: &str, cut_from: bool, cut_to: bool) -> Vec<(String, Value)> {
    let h = &o.heard;
    let places = if h.seconds < 10.0 { 3 } else { 2 };
    let at = |t: f64| short(h.from + t, places);
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut add = |k: &str, v: Value| out.push((k.into(), v));
    add("seconds", short(h.seconds, 3));
    add("sample_rate", short(h.rate, 0));
    add("channels", h.channels.into());
    let Some(whole) = h.loudness() else {
        add("note", "It is silent here.".into());
        return out;
    };
    add("loudness_lufs", short(whole, 1));
    let near = h.over(4);
    if let Some(i) =
        (0..near.len()).max_by(|a, b| near[*a].total_cmp(&near[*b])).filter(|_| h.seconds > 0.8)
    {
        add("loudest", json!({ "lufs": short(near[i], 1), "at": at(i as f64 / 10.0 + 0.2) }));
    }
    if let Some(r) = h.range() {
        add("loudness_range_lu", short(r, 1));
    }
    add("peak_dbfs", level(h.peak));
    add("true_peak_dbfs", level(h.true_peak));
    let parts = h.sounding(0.25);
    let silent = parts.first().is_some_and(|p| p[0] > 0.05)
        || parts.last().is_some_and(|p| p[1] < h.seconds - 0.25)
        || parts.len() > 1;
    if silent {
        add(
            "sounds_from_to",
            parts.iter().take(MANY).map(|p| json!([at(p[0]), at(p[1])])).collect::<Vec<_>>().into(),
        );
    }
    if let Some(q) = h.quiet().filter(|_| h.seconds > 2.0) {
        add("quietest_dbfs", short(db(q), 1));
    }
    if let Some(s) = h.rings() {
        add("dies_away_60_db_in_s", short(s, 2));
    }
    // Where a part was cut out of something longer, nothing begins.
    let mut starts = h.starts();
    starts.retain(|s| !cut_from || s.0 > 0.01);
    // In music its beats and notes say more.
    if !starts.is_empty() && view != "music" {
        add(
            "something_begins_at",
            starts.iter().take(MANY).map(|s| at(s.0)).collect::<Vec<_>>().into(),
        );
        if starts.len() > MANY {
            add("beginnings", starts.len().into());
        }
    }
    let (bright, shares) = h.brightness();
    let names = ["under_150_hz", "150_to_2000", "2000_to_8000", "over_8000"];
    let shares: Map<String, Value> =
        names.into_iter().zip(shares).map(|(n, s)| (n.into(), short(s * 100.0, 1))).collect();
    add("power_percent", shares.into());
    add("middle_of_frequencies_hz", short(bright, 0));
    if let Some(hz) = h.cut_off() {
        add("nothing_above_hz", short(hz, 0));
    }
    if h.channels > 1 {
        let [l, r, both] = h.sides;
        let alike = both / (l * r).sqrt().max(1e-15);
        add(
            "left_right",
            if alike > 0.9999 && (l / r.max(1e-15) - 1.0).abs() < 1e-3 {
                "the same".into()
            } else {
                let mono = db((l + r + 2.0 * both) / 4.0) - db((l + r) / 2.0);
                json!({ "right_louder_by_db": short(db(r) - db(l), 1), "alike_percent": short(alike.max(-1.0) * 100.0, 0), "louder_as_mono_by_db": short(mono, 1) })
            },
        );
    }
    if let Some(p) = o.piece.as_ref().filter(|p| view != "music" && p.has_beat()) {
        add(
            "tempo",
            json!({ "bpm": short(p.pulse.bpm, 2), "steady_percent": short(p.pulse.steady * 100.0, 0), "first_beat": at(p.pulse.beats[0]) }),
        );
        if p.key.is_some() {
            add("key", key(p));
        }
    }
    if view == "made_of" {
        add("tones", tones(h));
        if let Some((hz, share)) = series(&h.tones(30)) {
            add(
                "overtones_of",
                json!({ "hz": short(hz, 2), "note": note_name(hz), "percent_of_its_tones": short(share * 100.0, 0) }),
            );
        }
    }
    add("faults", faults(h, cut_from, cut_to));
    out
}

fn tones(h: &Heard) -> Value {
    let list = h.tones(12);
    // A window spreads a tone over its neighbours: the sum of all is half
    // again as large.
    let all = h.spectrum.iter().sum::<f64>() / 1.5;
    let own: f64 = h.tones(60).iter().map(|t| t.power).sum();
    let one = |t: &Tone| {
        let mut v = json!({ "hz": short(t.hz, 1), "note": note_name(t.hz), "db": short(t.db, 1) });
        if let Some(s) = h.fades(t.hz).filter(|s| *s < 30.0) {
            v["fades_in_s"] = short(s, 2);
        }
        v
    };
    let mut out = json!({ "strongest": list.iter().map(one).collect::<Vec<_>>() });
    // A shorter one has no time to show single tones.
    if h.seconds > 0.4 {
        out["percent_of_all"] = short((own / all.max(1e-15) * 100.0).min(100.0), 0);
    }
    out
}

/// The one note whose overtones most tones are, and the share of their power.
fn series(tones: &[Tone]) -> Option<(f64, f64)> {
    let all: f64 = tones.iter().map(|t| t.power).sum();
    let mut best: Option<(f64, f64)> = None;
    for t in tones.iter().take(5) {
        for k in 1..=6 {
            let f = t.hz / f64::from(k);
            let on = |x: &Tone| {
                let n = (x.hz / f).round();
                (n >= 1.0 && (x.hz / f - n).abs() < 0.03 * n.sqrt()).then_some(n as u32)
            };
            let there = (1..=5).filter(|n| tones.iter().any(|x| on(x) == Some(*n))).count();
            if f < 25.0 || there < 3 {
                continue;
            }
            let share =
                tones.iter().filter(|x| on(x).is_some()).map(|x| x.power).sum::<f64>() / all;
            // Of two that explain as much the higher one is meant.
            if best.is_none_or(|b| share > b.1 + 0.02 || (share > b.1 - 0.02 && f > b.0 * 1.5)) {
                best = Some((f, share));
            }
        }
    }
    best.filter(|b| b.1 > 0.6)
}

pub fn faults(h: &Heard, cut_from: bool, cut_to: bool) -> Value {
    let at = |t: &f64| short(h.from + t, 3);
    let mut out = Map::new();
    let mut add = |k: &str, v: Value| {
        out.insert(k.into(), v);
    };
    if !h.leaps.is_empty() {
        add("clicks_at", h.leaps.iter().take(MANY).map(at).collect::<Vec<_>>().into());
    }
    if h.flat_count > 0 {
        add("clipped_tops", h.flat_count.into());
        add("clipped_at", h.flat.iter().take(12).map(at).collect::<Vec<_>>().into());
    }
    if h.true_peak > 1.0 {
        add("over_the_top_db", level(h.true_peak));
    }
    if let Some((hz, power)) = h.hum() {
        add("hum", json!({ "hz": hz, "dbfs": short(db(power), 1) }));
    }
    if h.offset.abs() > 0.002 {
        add("off_the_middle_percent", short(h.offset * 100.0, 2));
    }
    let f = voice::faults(h);
    if !f.holes.is_empty() {
        let one = |(t, ms): &(f64, usize)| json!({ "at": at(t), "ms": ms });
        add("gaps_inside_a_sound", f.holes.iter().take(MANY).map(one).collect::<Vec<_>>().into());
    }
    if f.cut_start.is_some() && !cut_from {
        add("begins_abruptly", true.into());
    }
    if f.cut_end.is_some() && !cut_to {
        add("ends_abruptly", true.into());
    }
    if out.is_empty() { "none found".into() } else { out.into() }
}

/// A voice's pitch in numbers.
pub fn pitch(l: &Pitch, from: f64) -> Value {
    let Some(([middle, low, high], seconds)) = l.said() else {
        return "Nothing here has a pitch.".into();
    };
    let voiced: Vec<usize> = (0..l.hz.len()).filter(|i| l.hz[*i] > 0.0).collect();
    let each = voiced.len().div_ceil(30).max(1);
    let one = |i: &usize| json!([short(from + (*i as f64 + 0.5) * l.hop, 2), short(l.hz[*i], 1)]);
    json!({
        "usual_hz": short(middle, 1),
        "usual_note": note_name(middle),
        "from_hz": short(low, 1),
        "to_hz": short(high, 1),
        "range_half_tones": short(note_of(high) - note_of(low), 1),
        "seconds_with_pitch": short(seconds, 2),
        "second_and_hz": voiced.iter().step_by(each).map(one).collect::<Vec<_>>(),
    })
}

/// The syllables of a voice: when each is loudest, from when to when it
/// lasts, and how loud it is; for a mouth that has to go with it.
pub fn syllables(all: &[Hill], from: f64) -> Value {
    const MOST: usize = 150;
    if all.len() > MOST {
        return format!("{}: a shorter part says when each one is", all.len()).into();
    }
    let at = |t: f64| short(from + t, 2);
    let one = |h: &Hill| json!([at(h.at), at(h.from), at(h.to), short(-h.under, 0)]);
    json!({
        "count": all.len(),
        "each": "loudest at, from, to (seconds), dB under the loudest one",
        "all": all.iter().map(one).collect::<Vec<_>>(),
    })
}

/// How far a mouth is open in every frame of a film.
pub fn mouth(open: &[f64], fps: f64) -> Value {
    const MOST: usize = 1500;
    if open.len() > MOST {
        return format!("{} frames: ask for a shorter part, or fewer frames a second", open.len())
            .into();
    }
    json!({
        "fps": short(fps, 3),
        "about": "one number a frame, the first at `from`: 0 shut, 1 wide",
        "open": open.iter().map(|v| short(*v, 2)).collect::<Vec<_>>(),
    })
}

/// The key; both when two of them fit as well.
fn key(p: &Piece) -> Value {
    let Some(k) = &p.key else { return Value::Null };
    let name = p.spelled(&k.name);
    match k.or.as_ref().map(|o| p.spelled(o)) {
        Some(or) if p.sister().as_ref() == Some(&or) => {
            format!("{name} or {or}: they have the same notes, and which is home is not clear")
                .into()
        }
        Some(or) => format!("{name} or {or}").into(),
        None => {
            json!({ "name": name, "sure_percent": short(k.sure * 100.0, 0), "same_notes_as": p.sister() })
        }
    }
}

/// What a musician writes down of a piece that began at `from`.
pub fn music(p: &Piece, h: &Heard) -> Value {
    let at = |t: f64| short(h.from + t, 2);
    let percent = |v: f64| short(v * 100.0, 0);
    let mut out = Map::new();
    let mut add = |k: &str, v: Value| {
        out.insert(k.into(), v);
    };
    let q = &p.pulse;
    if q.beats.len() < 4 {
        add("note", "No beat was found, so there are no bars. Give `bpm` when you know it.".into());
    } else {
        if !p.has_beat() {
            add(
                "note",
                "Hardly any beat: this may be no music, or music that flows freely.".into(),
            );
        }
        add("bpm", short(q.bpm, 2));
        // Over eight beats at a time; a click track stays within 1 %.
        let drift: Vec<f64> = q.beats.windows(9).map(|w| 480.0 / (w[8] - w[0])).collect();
        let ends = drift.iter().fold((f64::MAX, f64::MIN), |s, v| (s.0.min(*v), s.1.max(*v)));
        if ends.1 > ends.0 * 1.025 {
            add("bpm_goes_from_to", json!([short(ends.0, 1), short(ends.1, 1)]));
        }
        if let Some((bpm, _)) = q.also.filter(|a| a.1 > 0.7) {
            add("can_also_be_counted_as", short(bpm, 2));
        }
        add("steady_percent", percent(q.steady));
        add("first_beat", short(h.from + q.beats[0], 3));
        add("beats_in_a_bar", q.per_bar.into());
        if let Some(bar) = q.bars.first() {
            add("first_bar", short(h.from + q.beats[*bar], 3));
            add("bars_sure_percent", percent(q.bar_sure));
        }
        if let Some(b) = q.between.as_ref().filter(|b| b.offbeat > 0.0) {
            let feel = match b.offbeat {
                v if v < 0.53 => "straight",
                v if v < 0.6 => "a light swing",
                v if v < 0.69 => "a shuffle",
                _ => "a hard shuffle",
            };
            add(
                "off_beat",
                json!({ "at": short(b.offbeat, 3), "feel": feel, "note": "Of the way from beat to beat: 0.5 is straight, 0.667 a triplet." }),
            );
        }
    }
    if p.key.is_some() {
        add("key", key(p));
    } else if p.cents.is_none() {
        add("key_note", "No key: its tones lie anywhere between the notes, as in speech and noises. Chords and notes are guesses here.".into());
    }
    if let Some(c) = p.cents.filter(|c| c.abs() > 6.0) {
        add("tuned", format!("{c:+.0} hundredths of a half tone from A = 440 Hz").into());
    }
    if p.parts.len() > 1 {
        let one = |x: &crate::music::Part| json!({ "name": x.name, "from": at(x.from), "to": at(x.to), "bars": x.bars, "low_middle_high_db": x.against.map(|d| short(d, 1)), "beginnings": short(x.busy, 2), "low_strikes_on_beats_percent": percent(x.struck) });
        add("parts", p.parts.iter().map(one).collect::<Vec<_>>().into());
        add(
            "parts_note",
            "The same letter: alike. dB and beginnings (1 is usual) against the whole piece."
                .into(),
        );
    }
    let bars = bars(p);
    let names = |v: &[Note], from: f64, to: f64| -> String {
        // What begins in the bar; first what goes on into it.
        let own = v.iter().filter(|n| {
            n.to > from + 0.06 && n.from < to - 0.03 && (n.from >= from - 0.03 || n.to > from + 0.2)
        });
        let own: Vec<String> = own.map(|n| p.spelled(&note_word(n.note))).collect();
        if own.is_empty() { "-".into() } else { own.join(" ") }
    };
    let line = |(i, [from, to]): (usize, &[f64; 2])| {
        let part =
            (h.close.len().min((from * 100.0) as usize), h.close.len().min((to * 100.0) as usize));
        let power = h.close[part.0..part.1].iter().map(|v| f64::from(*v)).sum::<f64>()
            / (part.1 - part.0).max(1) as f64;
        format!(
            "{} | {:.2} s | {} LUFS | {} | {} | {}",
            i + 1,
            h.from + from,
            said(lufs(power).max(-70.0)),
            chords(p, *from, *to),
            names(&p.bass, *from, *to),
            names(&p.tune, *from, *to)
        )
    };
    if !bars.is_empty() {
        add("bars", bars.iter().take(BARS).enumerate().map(line).collect::<Vec<_>>().into());
        add("bars_note", "Number, begin, loudness, chord (? where none is clear), bass, tune. Exact times of every note: `notes`.".into());
        if bars.len() > BARS {
            add(
                "more_bars",
                format!("{BARS} of {} are listed; give `from` for later ones.", bars.len()).into(),
            );
        }
    }
    out.into()
}

/// From where to where each bar goes.
pub fn bars(p: &Piece) -> Vec<[f64; 2]> {
    let q = &p.pulse;
    let starts: Vec<f64> = q.bars.iter().map(|i| q.beats[*i]).collect();
    let long = 60.0 / q.bpm.max(1e-9) * q.per_bar as f64;
    (0..starts.len())
        .map(|i| {
            [
                starts[i],
                starts
                    .get(i + 1)
                    .copied()
                    .unwrap_or((starts[i] + long).min(p.seconds.max(starts[i]))),
            ]
        })
        .collect()
}

/// The chords of a stretch: one, or those it changes to.
fn chords(p: &Piece, from: f64, to: f64) -> String {
    let own = p.chords.iter().filter(|c| c.to.min(to) - c.from.max(from) > 0.15);
    let mut out: Vec<String> = Vec::new();
    for c in own {
        let name =
            if c.name.is_empty() || c.sure < CLEARLY { "?".into() } else { p.spelled(&c.name) };
        if out.last() != Some(&name) {
            out.push(name);
        }
    }
    if out.is_empty() { "?".into() } else { out.join(" ") }
}

/// How a second sound differs from the first.
pub fn apart(a: &Own, b: &Own) -> Value {
    let (x, y) = (&a.heard, &b.heard);
    let mut out = Map::new();
    let mut add = |k: &str, v: Value| {
        out.insert(k.into(), v);
    };
    add("name", b.name.clone().into());
    add("seconds", short(y.seconds, 3));
    let (Some(first), Some(second)) = (x.loudness(), y.loudness()) else {
        add("note", "One of the two is silent here.".into());
        return out.into();
    };
    add("loudness_lufs", short(second, 1));
    add("louder_by_lu", short(second - first, 1));
    add("peak_dbfs", level(y.peak));
    let edges = [0.0, 150.0, 2000.0, 8000.0, 1e6];
    let share = |h: &Heard, k: usize| -> f64 {
        let own = |(i, _): &(usize, &f64)| (edges[k]..edges[k + 1]).contains(&(*i as f64 * h.each));
        db(h.spectrum.iter().enumerate().skip(1).filter(own).map(|p| p.1).sum())
    };
    let names = ["under_150_hz", "150_to_2000", "2000_to_8000", "over_8000"];
    let bands: Map<String, Value> = names
        .into_iter()
        .enumerate()
        .map(|(k, n)| (n.into(), short(share(y, k) - share(x, k), 1)))
        .collect();
    add("louder_by_band_db", bands.into());
    let (lag, alike, gain) = later(a, b);
    add("same_wave_percent", short(alike * 100.0, 0));
    if alike > 0.9 {
        // Loudness counts in fixed blocks and changes a little with each shift.
        add("same_wave_louder_by_db", short(gain, 2));
    }
    if alike > 0.3 {
        add("begins_later_by_s", short(lag, 4));
        add("differs", differs(x, y, lag).into());
    }
    if let (Some(p), Some(q)) =
        (a.piece.as_ref().filter(|p| p.has_beat()), b.piece.as_ref().filter(|p| p.has_beat()))
    {
        add("bpm", json!({ "first": short(p.pulse.bpm, 2), "second": short(q.pulse.bpm, 2) }));
    }
    out.into()
}

/// By how many seconds the second lies later, how alike their waves are, and
/// by how many dB the same wave is louder in it.
fn later(a: &Own, b: &Own) -> (f64, f64, f64) {
    let rate = a.low_rate;
    let other = voice::at_rate(&b.low, b.low_rate, rate);
    let (x, y) = (&a.low, &other[..]);
    // Roughly by how loud they are, each hundredth of a second.
    let levels = |v: &[f32]| -> Vec<f64> {
        let l: Vec<f64> = v
            .chunks((rate / 100.0) as usize)
            .map(|c| {
                db(c.iter().map(|s| f64::from(s * s)).sum::<f64>() / c.len() as f64).max(-70.0)
            })
            .collect();
        let mean = l.iter().sum::<f64>() / l.len().max(1) as f64;
        l.into_iter().map(|v| v - mean).collect()
    };
    let (p, q) = (levels(x), levels(y));
    let most = (p.len().min(q.len()) as i64 / 2).min(1500);
    let together = |lag: i64| -> f64 {
        let at = |i: i64| usize::try_from(i).ok().and_then(|i| q.get(i)).copied();
        let (mut s, mut n) = (0.0, 0);
        for (i, v) in p.iter().enumerate() {
            if let Some(w) = at(i as i64 + lag) {
                (s, n) = (s + v * w, n + 1);
            }
        }
        s / f64::from(n.max(1))
    };
    let rough = (-most..=most).max_by(|a, b| together(*a).total_cmp(&together(*b))).unwrap_or(0);
    // Then by the wave itself, over its loudest three seconds.
    let step = (rate / 100.0) as usize;
    let long = ((3.0 * rate) as usize).min(x.len());
    let loud = |from: usize| x[from..from + long].iter().map(|v| f64::from(v * v)).sum::<f64>();
    let from = (0..=(x.len() - long))
        .step_by(step * 25)
        .max_by(|a, b| loud(*a).total_cmp(&loud(*b)))
        .unwrap_or(0);
    let own = loud(from).max(1e-12);
    let x = &x[from..from + long];
    let there = |lag: i64| {
        (0..long).map(move |i| {
            usize::try_from((from + i) as i64 + lag)
                .ok()
                .and_then(|i| y.get(i))
                .copied()
                .unwrap_or(0.0)
        })
    };
    // How alike, and how large it is in the second.
    let fit = |v: &mut dyn Iterator<Item = f32>| -> (f64, f64) {
        let (s, e) = x
            .iter()
            .zip(v)
            .fold((0.0, 1e-12), |(s, e), (v, w)| (s + f64::from(v * w), e + f64::from(w * w)));
        (s / (own * e).sqrt(), s / own)
    };
    let near = rough * step as i64;
    let best = (near - 2 * step as i64..=near + 2 * step as i64)
        .max_by(|a, b| fit(&mut there(*a)).0.total_cmp(&fit(&mut there(*b)).0))
        .unwrap_or(0);
    let wave: Vec<f32> = there(best).collect();
    let part = voice::finer(&wave, x, rate);
    let (alike, size) = fit(&mut voice::moved(&wave, part).into_iter());
    ((best as f64 + part) / rate, alike.max(0.0), 20.0 * size.abs().max(1e-9).log10())
}

/// Stretches in which the second is louder or quieter: when, and by how much.
fn differs(x: &Heard, y: &Heard, lag: f64) -> Vec<Value> {
    // Two tenths of a second at a time; what is quiet in both does not count.
    let of = |h: &Heard, t: f64| -> f64 {
        let i = (t * 100.0).round();
        let own =
            |i: f64| if i >= 0.0 { h.close.get(i as usize).copied().unwrap_or(0.0) } else { 0.0 };
        lufs((0..20).map(|k| f64::from(own(i + f64::from(k)))).sum::<f64>() / 20.0).max(-60.0)
    };
    let mut out: Vec<(f64, f64, f64, u32)> = Vec::new();
    for k in 0..(x.seconds / 0.2) as usize {
        let t = k as f64 * 0.2;
        let d = of(y, t + lag) - of(x, t);
        if d.abs() < 3.0 {
            continue;
        }
        match out.last_mut() {
            Some(l) if t - l.1 < 0.01 && (l.2 > 0.0) == (d > 0.0) => {
                *l = (l.0, t + 0.2, l.2 + d, l.3 + 1)
            }
            _ => out.push((t, t + 0.2, d, 1)),
        }
    }
    out.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
    out.truncate(12);
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.iter().map(|d| json!({ "from": short(x.from + d.0, 1), "to": short(x.from + d.1, 1), "louder_by_db": short(d.2 / f64::from(d.3), 1) })).collect()
}
