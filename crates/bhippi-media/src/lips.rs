//! Whether a mouth goes with the voice of its film: `motion_look`, view
//! `lips`. How far it is open in every frame, drawn or filmed, against how
//! loud the voice is then, syllable by syllable.

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::Args;
use crate::canvas::{self, resized};
use crate::chart::{ABOVE, BESIDE, BLUE, ORANGE, Plot, UNDER};
use crate::clip::Frames;
use crate::files::{png, store};
use crate::planes::shared;
use crate::voice::{self, Hill, Lower};
use crate::{Answer, Place, Problem, decode, short};

/// Steps of red, green and blue that are told apart.
const STEPS: usize = 9;
/// Frames by which the mouth may come later or earlier.
const REACH: i64 = 12;
/// Pixels along the longer side that are enough to measure with.
const LONG: f64 = 240.0;
/// From here on a mouth counts as open.
const OPEN: f64 = 0.3;

/// How much of a picture has each colour, as shares of it. A colour between
/// two steps counts for both, so that a little noise changes little.
fn colours(p: &Pic) -> Vec<f32> {
    let mut out = vec![0f32; STEPS * STEPS * STEPS];
    let one = 1.0 / p.px.len().max(1) as f32;
    for c in &p.px {
        let step = |v: u8| {
            let at = f32::from(v) / 255.0 * (STEPS - 1) as f32;
            let low = (at as usize).min(STEPS - 2);
            (low, at - low as f32)
        };
        let all = [c[0], c[1], c[2]].map(step);
        for k in 0..8 {
            let (mut at, mut share) = (0, one);
            for (i, (low, up)) in all.into_iter().enumerate() {
                let high = (k >> i) & 1;
                at = at * STEPS + low + high;
                share *= if high == 1 { up } else { 1.0 - up };
            }
            out[at] += share;
        }
    }
    out
}

/// The middle one.
fn middle(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// The frames in which no voice is heard, nor just before or after.
fn quiet(heard: &[f64]) -> Vec<usize> {
    let n = heard.len();
    let near =
        |i: usize| heard[i.saturating_sub(3)..(i + 4).min(n)].iter().copied().fold(0.0, f64::max);
    let all: Vec<usize> = (0..n).filter(|i| near(*i) < 0.05).collect();
    if all.len() >= 3 {
        return all;
    }
    // It is never silent for long: the quietest fifth.
    let mut by: Vec<usize> = (0..n).collect();
    by.sort_by(|a, b| heard[*a].total_cmp(&heard[*b]));
    by.truncate((n / 5).max(1));
    by
}

/// How far something opens in each picture, 0 to 1, and how much of the
/// picture that is at its widest. Open is what has colours that are not there
/// while it is `quiet`; where they lie does not matter, so a head may move.
fn opened(all: &[Vec<f32>], quiet: &[usize]) -> (Vec<f64>, f64) {
    let usual: Vec<f32> = (0..STEPS.pow(3))
        .map(|b| {
            let mut v: Vec<f32> = quiet.iter().map(|q| all[*q][b]).collect();
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        })
        .collect();
    let new = |h: &Vec<f32>| -> f64 {
        h.iter().zip(&usual).map(|(a, b)| f64::from((a - b).max(0.0))).sum()
    };
    let new: Vec<f64> = all.iter().map(new).collect();
    let shut = middle(&mut quiet.iter().map(|q| new[*q]).collect::<Vec<_>>());
    let mut sorted = new.clone();
    sorted.sort_by(f64::total_cmp);
    let wide = sorted[(sorted.len() * 97 / 100).min(sorted.len() - 1)] - shut;
    let part = |v: &f64| ((v - shut) / wide.max(1e-9)).clamp(0.0, 1.0);
    (new.iter().map(part).collect(), wide)
}

/// How alike two rows of numbers rise and fall: 1 the same, 0 not at all.
fn alike(pairs: &[(f64, f64)]) -> f64 {
    let n = pairs.len().max(1) as f64;
    let mean = |of: fn(&(f64, f64)) -> f64| pairs.iter().map(of).sum::<f64>() / n;
    let (a, b) = (mean(|p| p.0), mean(|p| p.1));
    let [mut ab, mut aa, mut bb] = [0.0; 3];
    for (x, y) in pairs {
        ab += (x - a) * (y - b);
        aa += (x - a).powi(2);
        bb += (y - b).powi(2);
    }
    if aa * bb > 0.0 { ab / (aa * bb).sqrt() } else { 0.0 }
}

/// By how many frames what is seen comes after what is heard (below 0:
/// before it), and how alike both are then.
fn late(seen: &[f64], heard: &[f64]) -> (i64, f64) {
    let n = seen.len() as i64;
    let reach = REACH.min(n / 3);
    let at = |lag: i64| {
        let heard = |i: i64| usize::try_from(i - lag).ok().and_then(|i| heard.get(i));
        alike(&(0..n).filter_map(|i| Some((seen[i as usize], *heard(i)?))).collect::<Vec<_>>())
    };
    // A laugh is nearly as alike one "ha" further on: the nearer one is meant.
    let worth = |lag: &i64| at(*lag) - 0.015 * lag.abs() as f64;
    let best = (-reach..=reach).max_by(|a, b| worth(a).total_cmp(&worth(b))).unwrap_or(0);
    (best, at(best))
}

/// A syllable and the mouth that goes with it.
struct Met {
    /// When it is loudest, in frames from the first one's beginning.
    top: f64,
    /// The frame in which the mouth is widest.
    frame: usize,
    open: f64,
    /// How far it closes before it, and whether the voice does too.
    before: Option<(f64, bool)>,
}

impl Met {
    /// How many frames the mouth comes after the voice.
    fn after(&self) -> f64 {
        self.frame as f64 + 0.5 - self.top
    }
}

fn met(hills: &[Hill], seen: &[f64], heard: &[f64], fps: f64, lag: i64) -> Vec<Met> {
    let tops: Vec<f64> = hills.iter().map(|h| h.at * fps).collect();
    let last = seen.len() - 1;
    let low = |v: &[f64], a: usize, b: usize| {
        v[a.min(b)..=b.max(a).min(last)].iter().copied().fold(1.0, f64::min)
    };
    let mut out: Vec<Met> = Vec::new();
    for (k, top) in tops.iter().enumerate() {
        // Half way to its neighbours, there where the mouth is.
        let from = k.checked_sub(1).map_or(top - 6.0, |j| (tops[j] + top) / 2.0) + lag as f64;
        let to = tops.get(k + 1).map_or(top + 6.0, |t| (t + top) / 2.0) + lag as f64;
        let place = |v: f64| (v.max(0.0) as usize).min(last);
        let (from, to) = (place(from), place(to));
        let open = seen[from..=to].iter().copied().fold(0.0, f64::max);
        // Held open for long, the frame nearest to the loudest moment counts.
        let far = |f: &usize| (*f as f64 + 0.5 - top - lag as f64).abs();
        let widest = (from..=to).filter(|f| seen[*f] >= open - 0.06);
        let frame = widest.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(from);
        let before = out.last().map(|b: &Met| {
            let voice = low(heard, place(b.top), place(*top));
            (low(seen, b.frame, frame), voice < 0.15)
        });
        out.push(Met { top: *top, frame, open, before });
    }
    out
}

/// Runs of frames in which the mouth is open and no voice near.
fn alone(seen: &[f64], heard: &[f64], lag: i64) -> Vec<[usize; 2]> {
    let wide = lag.unsigned_abs() as usize + 2;
    let silent = |i: usize| {
        heard[i.saturating_sub(wide)..(i + wide + 1).min(heard.len())].iter().all(|v| *v < 0.05)
    };
    let mut out: Vec<[usize; 2]> = Vec::new();
    for i in (0..seen.len()).filter(|i| seen[*i] > OPEN + 0.1 && silent(*i)) {
        match out.last_mut() {
            Some(run) if run[1] + 1 == i => run[1] = i,
            _ => out.push([i, i]),
        }
    }
    out.retain(|r| r[1] > r[0]);
    out
}

/// What there is to say of it. `first`: the number of the first frame.
fn said(all: &[Met], near: f64, runs: &[[usize; 2]], fps: f64, first: usize) -> Value {
    let begins = (first as f64 - 1.0) / fps;
    let second = |top: f64| short(begins + top / fps, 2);
    let on: Vec<&Met> = all.iter().filter(|m| m.open >= OPEN).collect();
    let mut v = json!({
        "opens_on": format!("{} of {} syllables", on.len(), all.len()),
        "alike": short(near, 2),
        "each": "second in which it is loudest, frame in which the mouth is widest, how wide (0 to 1), ms it comes after that second (below 0: before)",
        "all": all.iter().map(|m| {
            json!([second(m.top), first + m.frame, short(m.open, 2), short(m.after() / fps * 1000.0, 0)])
        }).collect::<Vec<_>>(),
    });
    if !on.is_empty() {
        let mean = on.iter().map(|m| m.after()).sum::<f64>() / on.len() as f64;
        let ms = mean / fps * 1000.0;
        let how = format!("{} frames ({} ms)", short(mean.abs(), 1), short(ms.abs(), 0));
        v["comes"] = match mean {
            m if m.abs() < 0.5 => format!("with the voice, within {how}"),
            m if m < 0.0 => format!("{how} before the voice"),
            _ => format!("{how} after the voice"),
        }
        .into();
        v["notice"] = "People notice a mouth that comes over about 45 ms after its sound, or 125 ms before it.".into();
    }
    let shut: Vec<Value> = all.iter().filter(|m| m.open < OPEN).map(|m| second(m.top)).collect();
    if !shut.is_empty() {
        v["stays_shut_at_seconds"] = json!(shut);
    }
    let held = |m: &&Met| m.before.is_some_and(|(seen, pause)| pause && seen > 0.5);
    let held: Vec<Value> = all.iter().filter(held).map(|m| second(m.top)).collect();
    if !held.is_empty() {
        v["not_closed_before_seconds"] = json!(held);
    }
    if !runs.is_empty() {
        let run = |r: &[usize; 2]| format!("{}-{}", first + r[0], first + r[1]);
        v["open_without_a_voice_in_frames"] =
            runs.iter().take(12).map(run).collect::<Vec<_>>().join(", ").into();
    }
    v
}

/// The mouth in each frame with a bar as long as the voice is loud, and both
/// as lines under them.
fn drawn(all: &[Pic], from: usize, [seen, heard]: [&[f64]; 2], tops: &[f64], first: usize) -> Pic {
    const TALL: i32 = 8;
    let n = all.len();
    let [w, h] = [all[0].w as f64, all[0].h as f64];
    let fit = |c: usize| {
        let rows = n.div_ceil(c) as f64;
        ((1400.0 / c as f64 - 12.0) / w).min((900.0 / rows - 48.0) / h)
    };
    let columns = (1..=n).max_by(|a, b| fit(*a).total_cmp(&fit(*b))).unwrap_or(1);
    let z = fit(columns).clamp(0.02, 4.0);
    let size = [w, h].map(|v| ((v * z).round() as usize).max(1));
    let top_in = |i: usize| tops.iter().any(|t| (*t).max(0.0) as usize == i);
    let tiles: Vec<(String, Pic)> = all
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let i = from + k;
            let mut out = canvas::blank(size[0], size[1] + TALL as usize + 3, canvas::GROUND);
            let p = resized(p, [0.0, 0.0, w, h], size[0], size[1]);
            out.lay(&p, [0, 0], 1.0, Default::default());
            let (y, long) = (size[1] as i32 + 3, size[0] as f64);
            canvas::bar(&mut out, 0, y, size[0] as i32, TALL, [52, 56, 62, 255]);
            canvas::bar(&mut out, 0, y, (long * heard[i]).round() as i32, TALL, BLUE);
            let mark = if top_in(i) { "  loudest" } else { "" };
            (format!("{}{mark}", first + i), out)
        })
        .collect();
    let sheet = canvas::sheet(&tiles, columns);
    let (wide, tall) = (sheet.w.clamp(640, 1400) as i32, 110);
    let mut p = canvas::blank(wide as usize, (tall + ABOVE + UNDER) as usize, canvas::GROUND);
    let x = |i: f64| first as f64 + i;
    let plot = Plot {
        at: [BESIDE, ABOVE, wide - BESIDE - 14, tall],
        x: [x(from as f64) - 0.5, x((from + n) as f64) - 0.5],
        y: [0.0, 1.05],
        kind: Default::default(),
    };
    plot.frame(
        &mut p,
        "Blue: how loud the voice is. Orange: how far the mouth is open. Upright: each syllable at its loudest",
        true,
    );
    let shown = |t: &&f64| (from as f64..(from + n) as f64).contains(*t);
    for t in tops.iter().filter(shown) {
        plot.moment(&mut p, x(t - 0.5), "", [104, 110, 118, 255]);
    }
    for (row, colour) in [(heard, BLUE), (seen, ORANGE)] {
        let points: Vec<[f64; 2]> = (from..from + n).map(|i| [x(i as f64), row[i]]).collect();
        plot.line(&mut p, &points, 2.2, colour);
    }
    canvas::stacked(&[&sheet, &p])
}

pub fn look(a: &Args, place: &Place) -> Result<Answer, Problem> {
    for (name, why) in [("with", "a second row"), ("track", "a thing to follow")] {
        if a.has(name) {
            let m = format!("view lips looks at a mouth alone, without {why}.");
            return Err(a.wrong(name, m, "Leave it out."));
        }
    }
    let films = a.texts("files");
    if !matches!(films[..], [one] if crate::clip::is_video(one)) {
        return Err(a.wrong(
            "files",
            "view lips needs one film; single pictures have no time of their own.",
            "Write them as a film first, with `export` of draw_run or with FFmpeg.",
        ));
    }
    // Said now, not after the work.
    if let Some(save) = a.text("save") {
        place.write(save, &[".png"], a.flag("replace"))?;
    }
    let frames = Frames::timed(place, &films, a.number("from"), a.number("to"))?;
    let Some([left, top, w, h]) = a.area("area", frames.size)? else {
        return Err(a.wrong(
            "area",
            "view lips needs the place of the mouth, [left, top, width, height].",
            "Look at a frame first, then give a box in which the mouth stays in every frame, with a little skin around it.",
        ));
    };
    let (n, fps) = (frames.count, frames.fps.unwrap_or(24.0));
    let begins = (frames.first as f64 - 1.0) / fps;
    let ends = begins + n as f64 / fps;

    let path = place.read(a.text("sound").unwrap_or(films[0]))?;
    let mut sound = decode::open(&path, begins, Some(ends))?;
    let mut low = Lower::new(f64::from(sound.reader.rate), 16_000.0);
    sound.each(begins, Some(ends), |s| low.hear(s.iter().sum::<f32>() / s.len().max(1) as f32));
    let rate = low.rate;
    let low = low.done();
    let level = voice::levels(&low, rate);
    let hills = match level.is_empty() {
        true => Vec::new(),
        false => voice::hills(&level, &voice::pitch(&low, rate, 60.0, 900.0)),
    };
    if n < 4 || hills.is_empty() {
        return Err(a.wrong(
            "sound",
            "No syllable is heard while these frames are seen.",
            "Give another part with from and to, or the voice alone as `sound`.",
        ));
    }
    let mut heard = voice::mouth(&level, &hills, fps);
    heard.resize(n, 0.0);

    let part = |i: usize| -> Result<Pic, Problem> {
        Ok(frames.get(i)?.cut(left as i32, top as i32, w as usize, h as usize))
    };
    let k = (LONG / w.max(h)).min(1.0);
    let small = [w, h].map(|v| ((v * k).round() as usize).max(1));
    let measured =
        shared(n, |i| part(i).map(|p| colours(&resized(&p, [0.0, 0.0, w, h], small[0], small[1]))));
    let measured = measured.into_iter().collect::<Result<Vec<_>, _>>()?;
    let (seen, wide) = opened(&measured, &quiet(&heard));

    let mut out = Answer::default();
    out.fact("frames", format!("{} to {}", frames.first, frames.first + n - 1));
    out.fact("fps", short(fps, 3));
    out.fact("widest_percent_of_area", short(wide * 100.0, 1));
    if wide < 0.012 {
        out.say(
            "note",
            "Nothing opens in this area: give the place of the mouth, a box close around it.",
        );
    }
    let (lag, near) = late(&seen, &heard);
    let all = met(&hills, &seen, &heard, fps, lag);
    out.fact("mouth", said(&all, near, &alone(&seen, &heard, lag), fps, frames.first));
    if n <= 150 {
        out.fact("open", seen.iter().map(|v| short(*v, 2)).collect::<Vec<_>>());
    }

    let many = a.whole("frames", 1, 96, 72)?.min(n);
    // Every frame counts here: a run of them from the first syllable on.
    let start = (hills[0].at * fps - 6.0).max(0.0) as usize;
    let from = start.min(n - many);
    let shown = (from..from + many).map(part).collect::<Result<Vec<_>, _>>()?;
    let tops: Vec<f64> = hills.iter().map(|h| h.at * fps).collect();
    let pic = drawn(&shown, from, [&seen, &heard], &tops, frames.first);
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&pic)?)?;
        out.fact("saved", place.named(&path));
    }
    let which = match many == n {
        true => "Every frame".to_string(),
        false => format!(
            "Frames {} to {} (from and to choose others)",
            frames.first + from,
            frames.first + from + many - 1
        ),
    };
    out.show(
        format!("{which}, the area alone; the bar under each is as long as the voice is loud."),
        pic,
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use bhippi_draw::DrawDoc;

    use super::*;

    /// A face whose mouth is open by these amounts, while the head goes up
    /// and down and a strand of hair hangs into the picture.
    fn faces(open: &[f64]) -> Vec<Pic> {
        let amounts: Vec<String> = open.iter().map(|v| format!("{v:.2}")).collect();
        let nods: Vec<String> = (0..open.len()).map(|i| format!("0, {}", (i * 5) % 9)).collect();
        let text = format!(
            "canvas size=[160, 120] kind=vector\nlayer_add name=face\nrect at=[-40, -40] size=[240, 200] color=#ffe3cf\npath d=\"M 0 0 L 40 0 L 18 46 Z\" color=#262a3f\nlayer_add name=mouth\npath d=\"M 50 50 C 60 54 100 54 110 50 C 100 56 60 56 50 50 Z\" color=#7d1f33 stroke=#1b1626 width=3\nlayer_add name=wide\npath d=\"M 50 46 C 60 54 100 54 110 46 C 108 100 52 100 50 46 Z\" color=#7d1f33 stroke=#1b1626 width=3\npart layer=face joint=[80, 100]\npart layer=mouth joint=[80, 50] on=face\nframe_add count={} copy=0\nmorph layer=mouth to=wide amounts=[{}] step=1\nposes layer=face by=[{}] step=1",
            open.len() - 1,
            amounts.join(", "),
            nods.join(", ")
        );
        let doc = DrawDoc::from_text(&text, None).unwrap();
        (0..open.len()).map(|f| doc.frame(f, 1.0)).collect()
    }

    /// Three syllables with a pause after the second one.
    const OPENS: [f64; 24] = [
        0.0, 0.0, 0.0, 0.0, 0.3, 0.9, 1.0, 0.5, 0.1, 0.6, 0.8, 0.3, 0.0, 0.0, 0.0, 0.0, 0.4, 0.9,
        0.9, 0.4, 0.1, 0.0, 0.0, 0.0,
    ];

    #[test]
    fn a_mouth_is_measured_while_the_head_moves() {
        let all: Vec<Vec<f32>> = faces(&OPENS).iter().map(colours).collect();
        assert!((all[0].iter().sum::<f32>() - 1.0).abs() < 1e-3);
        let (seen, wide) = opened(&all, &quiet(&OPENS));
        assert!((0.08..0.3).contains(&wide), "{wide}");
        let near: Vec<(f64, f64)> = seen.iter().copied().zip(OPENS).collect();
        assert!(alike(&near) > 0.98, "{near:.2?}");
        assert!(near.iter().all(|(a, b)| (a - b).abs() < 0.16), "{near:.2?}");
    }

    #[test]
    fn a_mouth_that_comes_late_is_told_by_how_much() {
        for lag in [-4i64, -1, 0, 2, 5] {
            let seen: Vec<f64> = (0..24)
                .map(|i| usize::try_from(i - lag).ok().and_then(|i| OPENS.get(i)).copied())
                .map(|v| v.unwrap_or(0.0))
                .collect();
            let (found, near) = late(&seen, &OPENS);
            assert!(found == lag && near > 0.97, "{lag}: {found}, {near}");
            let hill =
                |at: f64| Hill { at, from: at - 0.1, to: at + 0.1, under: 0.0, voiced: true };
            let hills = [6.5, 10.5, 17.9].map(|f| hill(f / 24.0));
            let all = met(&hills, &seen, &OPENS, 24.0, found);
            for m in &all {
                assert!(
                    (m.after() - lag as f64).abs() < 0.95 && m.open > 0.7,
                    "{lag}: {}",
                    m.after()
                );
            }
            assert_eq!(all[1].before.map(|b| b.1), Some(true), "the voice rests between them");
        }
    }

    #[test]
    fn a_mouth_that_moves_alone_is_named() {
        let mut heard = OPENS;
        heard[14..].fill(0.0);
        assert_eq!(alone(&OPENS, &heard, 0), [[17, 18]]);
        assert!(alone(&OPENS, &OPENS, 0).is_empty());
    }
}
