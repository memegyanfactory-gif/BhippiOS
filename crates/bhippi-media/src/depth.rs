//! `depth_map`: how near each place of a picture or film is, and what can be
//! made with that: blur as a lens makes it, haze by distance, layers that move
//! against each other, a small camera move out of one still.

mod lens;
mod near;
mod reel;

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bhippi_draw::Pic;
use bhippi_draw::args::hex;
use image::ImageFormat;
use serde_json::{Value, json};

use crate::args::{Kind, may, must};
use crate::canvas::{self, View, YELLOW};
use crate::clip::is_video;
use crate::field::Field;
use crate::files::{picture, png, store};
use crate::film::Film;
use crate::guess::Net;
use crate::{Answer, Args, Place, Problem, Tool, short};

use lens::hot;
use near::{lifted, stretched};

pub const TOOL: Tool = Tool {
    name: "depth_map",
    family: "pictures",
    about: "How near each place of a picture or film is, from 0 (farthest) to 100 (nearest): worked out on this PC from what is shown, or read from a depth map of another program. Measures places, saves the map (near is white) and makes lens blur, haze, layers or a small camera move with it",
    params: &[
        must("files", Kind::Texts, "One picture; or a film, a folder or a pattern of frames"),
        may("from", Kind::Whole, "First frame of a film, from 1"),
        may("to", Kind::Whole, "Last frame"),
        may(
            "places",
            Kind::Numbers,
            "[x, y, x, y, …]: says how near these are; pixels of the picture",
        ),
        may(
            "known",
            Kind::Numbers,
            "[x, y, metres, …]: two or more known distances, near and far, turn all into metres",
        ),
        may(
            "detail",
            Kind::Word(&["quick", "usual", "fine"]),
            "How closely it looks: quick (usual for films), usual, or fine for thin things (4 times slower)",
        ),
        may(
            "depth",
            Kind::Text,
            "A depth map to use instead: a picture, or for a film its folder or film, as ComfyUI or Blender write them",
        ),
        may("far_is_white", Kind::Flag, "In that map far is white"),
        may("save", Kind::Text, "Write the map: a .png; for a film a folder or .mp4"),
        may("bits", Kind::Whole, "8 or 16 in a saved .png (8)"),
        may(
            "make",
            Kind::Word(&["blur", "haze", "layers", "move"]),
            "blur: as a lens focused on `focus`; haze: more with distance; layers: cut from near to far, filled in behind, to be moved against each other; move: a short film as if the camera moved. The last two take one picture",
        ),
        may(
            "out",
            Kind::Text,
            "Write what is made: a .png, for a film a folder or .mp4; layers: a folder; move: a folder or .mp4. Without it you only see it",
        ),
        may(
            "focus",
            Kind::Numbers,
            "[x, y]: what stays sharp, or still in a move (the middle). In a film [x, y, x2, y2] pulls focus from the first on its first frame to the second on its last",
        ),
        may(
            "strength",
            Kind::Number,
            "blur: radius of the widest blur in pixels (1.2 % of the width); haze: how much of the farthest it hides, 0 to 100 (70)",
        ),
        may("colour", Kind::Text, "Of the haze, as #c8d2dc; else taken from the far parts"),
        may("parts", Kind::Whole, "Layers, 2 to 6 (3)"),
        may(
            "go",
            Kind::Numbers,
            "The camera's move [right, down, in]: how far the nearest things pass the focus, in % of the width ([3, 0, 0]); 1 to 5 looks right",
        ),
        may("count", Kind::Whole, "Frames of the move (48, at 24 a second)"),
        may("replace", Kind::Flag, "Overwrite files these tools did not make"),
    ],
    run,
};

/// The shorter side the network looks at.
fn short_side(a: &Args, usual: &str) -> usize {
    match a.text("detail").unwrap_or(usual) {
        "quick" => 378,
        "fine" => 770,
        _ => crate::guess::USUAL,
    }
}

fn run(a: &Args, place: &Place) -> Result<Answer, Problem> {
    // Said now, not after the work.
    match a.text("make") {
        Some("blur") if !a.has("focus") => {
            return Err(a.wrong(
                "focus",
                "blur needs to know what stays sharp.",
                "Give [x, y] of a place in the picture.",
            ));
        }
        None if a.has("out") => {
            return Err(a.wrong(
                "out",
                "Nothing is made that could go there.",
                "Say with `make` what is made of the picture; `save` writes the map itself.",
            ));
        }
        _ => {}
    }
    let names = a.texts("files");
    if let [one] = names[..]
        && !is_video(one)
        && let [path] = &place.row(one)?[..]
    {
        return still(a, place, one, path);
    }
    reel::run(a, place, &names)
}

/// One picture.
fn still(a: &Args, place: &Place, name: &str, path: &Path) -> Result<Answer, Problem> {
    let (save, out, make) = (a.text("save"), a.text("out"), a.text("make"));
    let single = matches!(make, Some("blur" | "haze"));
    let bits = bits(a)?;
    for name in [save, out.filter(|_| single)].into_iter().flatten() {
        place.write(name, &[".png"], a.flag("replace"))?;
    }
    let p = picture(path)?;
    let size = [p.w, p.h];
    let mut answer = Answer::default();
    let map = match a.text("depth") {
        Some(other) => {
            let own = map_of(&place.read(other)?, other, a.flag("far_is_white"))?;
            fits(&own, size, other)?;
            if [own.w, own.h] == size { own } else { lifted(&own, &p) }
        }
        None => {
            let small = Net::own()?.near(&p, short_side(a, "usual"));
            answer.fact("looked_at", format!("{} × {} pixels", small.w, small.h));
            let (lo, hi) = (small.part(0.002), small.part(0.998));
            if hi - lo < 0.08 * hi.max(0.1) {
                answer.say(
                    "careful",
                    "It looks almost flat: what the map shows may only be what is painted on it.",
                );
            }
            ranged(&lifted(&small, &p), lo, hi)
        }
    };
    let law = law(a, &map, &mut answer)?;
    let places = asked(a, "places", size)?;
    let focus = asked(a, "focus", size)?;
    let mut all = Vec::new();
    for at in &places {
        let near = here(&map, *at);
        let mut one =
            json!({ "x": short(at[0], 1), "y": short(at[1], 1), "near": short(100.0 * near, 1) });
        if let Some(law) = &law {
            one["metres"] = law.said(near);
        }
        all.push(one);
    }
    if !all.is_empty() {
        answer.fact("places", all);
    }
    let [least, most] = ends(&map);
    answer.fact("farthest_at", json!(least));
    answer.fact("nearest_at", json!(most));

    let view = View::new(size, None, Some(side_by_side(size)));
    let mut shown = [view.of(&p), view.of(&hot(&map))];
    for s in &mut shown {
        for (i, at) in places.iter().enumerate() {
            let at = view.put(*at);
            canvas::ring(s, at, 6.0, 2.0, YELLOW);
            canvas::label(s, [at[0] + 9.0, at[1] - 9.0], &format!("{}", i + 1), YELLOW);
        }
    }
    let both = canvas::beside(&shown, &view, None);
    let caption =
        format!("{name} and how near each place is: bright is near ({})", view.said(size));
    answer.show(caption, with_scale(&both, law.as_ref()));

    if let Some(save) = save {
        let to = place.write(save, &[".png"], a.flag("replace"))?;
        store(&to, &written(&map, bits)?)?;
        answer.fact("saved", place.named(&to));
    }
    let Some(make) = make else { return Ok(answer) };
    let sharp = focus.first().map_or(0.0, |f| here(&map, *f));
    match make {
        "layers" => layers(a, place, &p, &map, out, &mut answer)?,
        "move" => moved(a, place, &p, &map, &focus, out, &mut answer)?,
        _ => {
            let made = if make == "blur" {
                if focus.is_empty() {
                    return Err(a.wrong(
                        "focus",
                        "blur needs to know what stays sharp.",
                        "Give [x, y] of a place in the picture.",
                    ));
                }
                let widest = widest(a, size)?;
                lens::blurred(&p, &map, sharp as f32, widest)
            } else {
                let (much, colour) = haze(a, &p, &map)?;
                lens::hazed(&p, &map, much, colour, law.as_ref().map_or(0.08, Law::shift))
            };
            if let Some(out) = out {
                let to = place.write(out, &[".png"], a.flag("replace"))?;
                store(&to, &png(&made)?)?;
                answer.fact("made", place.named(&to));
            }
            let view = View::new(size, None, None);
            let mut made = view.of(&made);
            if let Some(f) = focus.first().filter(|_| make == "blur") {
                canvas::ring(&mut made, view.put(*f), 8.0, 1.5, YELLOW);
            }
            answer.show(format!("With {make}{}", unsaved(out)), made);
        }
    }
    Ok(answer)
}

fn unsaved(out: Option<&str>) -> &'static str {
    if out.is_some() { "" } else { " (only shown: `out` writes it)" }
}

/// How long the longer side of each of two pictures beside each other is.
fn side_by_side(size: [usize; 2]) -> f64 {
    let wide = (canvas::LONGEST - canvas::BESIDE_WIDE as f64) / 2.0;
    let k = (wide / size[0] as f64).min(900.0 / size[1] as f64);
    size[0].max(size[1]) as f64 * k
}

/// Places of the picture that were asked for.
fn asked(a: &Args, name: &str, size: [usize; 2]) -> Result<Vec<[f64; 2]>, Problem> {
    let all = a.points(name)?;
    let outside = |p: &&[f64; 2]| (0..2).any(|k| p[k] < 0.0 || p[k] > size[k] as f64);
    match all.iter().find(outside) {
        Some(p) => {
            let m = format!(
                "{}, {} lies outside the picture of {} by {}.",
                p[0], p[1], size[0], size[1]
            );
            Err(a.wrong(
                name,
                m,
                "Give places in the picture's own pixels, as the rulers show them.",
            ))
        }
        None => Ok(all),
    }
}

fn widest(a: &Args, size: [usize; 2]) -> Result<f32, Problem> {
    a.within("strength", 0.5, 200.0, (0.012 * size[0] as f64).max(2.0)).map(|v| v as f32)
}

/// How much of the farthest place the haze hides, and its colour.
fn haze(a: &Args, p: &Pic, map: &Field) -> Result<(f32, [f32; 3]), Problem> {
    let much = a.within("strength", 0.0, 100.0, 70.0)? as f32 / 100.0;
    let own = a.text("colour").map(|c| {
        hex(c)
            .ok_or_else(|| a.wrong("colour", format!("{c} is no colour."), "Write it as #c8d2dc."))
    });
    let own = own.transpose()?.map(|c| [c[0], c[1], c[2]].map(f32::from));
    Ok((much, own.unwrap_or_else(|| lens::haze_colour(p, map))))
}

/// 8 or 16.
fn bits(a: &Args) -> Result<u32, Problem> {
    match a.number("bits").unwrap_or(8.0) {
        8.0 => Ok(8),
        16.0 => Ok(16),
        v => Err(a.wrong("bits", format!("{v} is not written."), "Give 8 or 16.")),
    }
}

/// From values of any kind to 0 (`lo`) … 1 (`hi`).
fn ranged(f: &Field, lo: f32, hi: f32) -> Field {
    let k = 1.0 / (hi - lo).max(1e-6);
    Field { w: f.w, h: f.h, v: f.v.iter().map(|v| ((v - lo) * k).clamp(0.0, 1.0)).collect() }
}

/// A depth map that another program wrote, 0 to 1, near is 1.
fn map_of(path: &Path, name: &str, far_is_white: bool) -> Result<Field, Problem> {
    // The usual checks of size and kind.
    let seen = picture(path)?;
    let odd =
        seen.px.iter().step_by(7).filter(|c| c[0].abs_diff(c[1]).max(c[1].abs_diff(c[2])) > 12);
    if odd.count() * 7 * 20 > seen.px.len() {
        return Err(Problem::new(
            "bad_value",
            format!("{name} is coloured; a depth map is gray."),
            "Write it from the other program in gray, near white or far white.",
        ));
    }
    let deep = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .ok()
        .and_then(|r| r.decode().ok())
        .filter(|i| i.width() as usize == seen.w && i.height() as usize == seen.h)
        .map(image::DynamicImage::into_luma16);
    let v = match deep {
        Some(i) => i.into_raw().into_iter().map(|v| f32::from(v) / 65535.0).collect(),
        None => seen.px.iter().map(|c| f32::from(c[1]) / 255.0).collect(),
    };
    Ok(turned(Field { w: seen.w, h: seen.h, v }, far_is_white))
}

fn turned(mut f: Field, far_is_white: bool) -> Field {
    if far_is_white {
        f.v.iter_mut().for_each(|v| *v = 1.0 - *v);
    }
    f
}

/// Whether a map belongs to a picture of this size: the same proportions.
fn fits(map: &Field, size: [usize; 2], name: &str) -> Result<(), Problem> {
    let k = (map.w * size[1]) as f64 / (map.h * size[0]) as f64;
    if (0.96..=1.04).contains(&k) && map.w > 1 && map.h > 1 {
        return Ok(());
    }
    Err(Problem::new(
        "bad_value",
        format!(
            "{name} has {} by {} pixels, the picture {} by {}.",
            map.w, map.h, size[0], size[1]
        ),
        "Both must show the same part, in the same proportions.",
    ))
}

/// A map as a file: gray, near is white.
fn written(map: &Field, bits: u32) -> Result<Vec<u8>, Problem> {
    let steps = |most: f32| map.v.iter().map(move |v| (v.clamp(0.0, 1.0) * most).round());
    let (w, h) = (map.w as u32, map.h as u32);
    let mut out = std::io::Cursor::new(Vec::new());
    let done = if bits == 8 {
        let v: Vec<u8> = steps(255.0).map(|v| v as u8).collect();
        image::GrayImage::from_raw(w, h, v).map(|i| i.write_to(&mut out, ImageFormat::Png))
    } else {
        let v: Vec<u16> = steps(65535.0).map(|v| v as u16).collect();
        image::ImageBuffer::<image::Luma<u16>, _>::from_raw(w, h, v)
            .map(|i| i.write_to(&mut out, ImageFormat::Png))
    };
    match done {
        Some(Ok(())) => Ok(out.into_inner()),
        _ => Err(Problem::new("write_failed", "The map could not be written.", "")),
    }
}

/// How near a place is: the middle value round it.
fn here(map: &Field, at: [f64; 2]) -> f64 {
    let r = (map.w.max(map.h) / 500).max(1) as i64;
    let (x, y) = (at[0].floor() as i64, at[1].floor() as i64);
    let mut v: Vec<f32> = (-r..=r)
        .flat_map(|b| (-r..=r).map(move |a| (a, b)))
        .map(|(a, b)| {
            let (x, y) = ((x + a).clamp(0, map.w as i64 - 1), (y + b).clamp(0, map.h as i64 - 1));
            map.v[y as usize * map.w + x as usize]
        })
        .collect();
    let mid = v.len() / 2;
    f64::from(*v.select_nth_unstable_by(mid, f32::total_cmp).1)
}

/// Where the farthest and the nearest place lie.
fn ends(map: &Field) -> [[Value; 2]; 2] {
    let r = (map.w.max(map.h) / 100).max(1);
    let mean = crate::planes::mean_near(&map.v, map.w, map.h, r);
    let at = |better: fn(&f32, &f32) -> bool| {
        let mut best = 0;
        for (i, v) in mean.iter().enumerate() {
            if better(v, &mean[best]) {
                best = i;
            }
        }
        [best % map.w, best / map.w].map(Value::from)
    };
    [at(|a, b| a < b), at(|a, b| a > b)]
}

/// What nearness is in metres: 1 / metres = `a` · near + `b`.
struct Law {
    a: f64,
    b: f64,
}

impl Law {
    fn metres(&self, near: f64) -> Option<f64> {
        let v = self.a * near + self.b;
        (v > 1e-4).then(|| 1.0 / v)
    }
    fn said(&self, near: f64) -> Value {
        match self.metres(near) {
            Some(m) => short(m, if m < 10.0 { 2 } else { 1 }),
            None => "very far".into(),
        }
    }
    /// What nearness lacks to be 1 / distance.
    fn shift(&self) -> f32 {
        (self.b / self.a).clamp(0.01, 2.0) as f32
    }
}

fn law(a: &Args, map: &Field, answer: &mut Answer) -> Result<Option<Law>, Problem> {
    let all = a.numbers("known");
    if all.is_empty() {
        return Ok(None);
    }
    let fix = "Give [x, y, metres, x, y, metres, …], one place near and one far.";
    let (three, rest) = all.as_chunks::<3>();
    if !rest.is_empty() {
        return Err(a.wrong("known", format!("{} numbers do not make threes.", all.len()), fix));
    }
    let inside =
        |k: &[f64; 3]| (0.0..=map.w as f64).contains(&k[0]) && (0.0..=map.h as f64).contains(&k[1]);
    if let Some(k) = three.iter().find(|k| k[2] <= 0.0 || !inside(k)) {
        let m = format!("{}, {} with {} metres cannot be.", k[0], k[1], k[2]);
        return Err(a.wrong("known", m, "Places lie inside the picture, metres are above 0."));
    }
    let of: Vec<(f64, f64)> = three.iter().map(|k| (here(map, [k[0], k[1]]), k[2])).collect();
    if let [(near, metres)] = of[..] {
        if near < 0.05 {
            return Err(a.wrong("known", "That place is the farthest there is.", fix));
        }
        answer.say(
            "careful",
            "One known distance gives only rough metres: a second one, far away, makes them right.",
        );
        return Ok(Some(Law { a: 1.0 / (metres * near), b: 0.0 }));
    }
    // Each place counts by how far off it is in proportion.
    let (mut s, mut t) = ([0f64; 3], [0f64; 2]);
    for (n, m) in &of {
        let (u, v) = (n * m, *m);
        s = [s[0] + u * u, s[1] + u * v, s[2] + v * v];
        t = [t[0] + u, t[1] + v];
    }
    let d = s[0] * s[2] - s[1] * s[1];
    let (lo, hi) = of.iter().fold((f64::MAX, f64::MIN), |(l, h), (n, _)| (l.min(*n), h.max(*n)));
    if hi - lo < 0.02 || d.abs() < 1e-9 {
        return Err(a.wrong("known", "These places look equally near.", fix));
    }
    let law = Law { a: (t[0] * s[2] - t[1] * s[1]) / d, b: (t[1] * s[0] - t[0] * s[1]) / d };
    if law.a <= 0.0 {
        return Err(a.wrong(
            "known",
            "What you say is nearer looks farther in the map.",
            "Check the places and metres; `places` shows what the map says there.",
        ));
    }
    if of.len() > 2 {
        let off = of.iter().map(|(n, m)| law.metres(*n).map_or(1.0, |v| (v / m - 1.0).abs()));
        let off = off.fold(0.0, f64::max);
        answer.fact("known_fit_within", format!("{:.0} %", 100.0 * off));
    }
    Ok(Some(law))
}

/// The picture with the scale of the heat colours under it.
fn with_scale(p: &Pic, law: Option<&Law>) -> Pic {
    let one = |k: u8| {
        let near = f64::from(k) / 100.0;
        let words = match law.map(|l| l.metres(near)) {
            Some(Some(m)) => format!("{k} · {} m", crate::chart::said(m)),
            Some(None) => format!("{k} · very far"),
            None => k.to_string(),
        };
        (f64::from(lens::opened(near as f32)), words)
    };
    crate::chart::scaled(p, ["far", "near"], &[0, 25, 50, 75, 100].map(one))
}

fn layers(
    a: &Args,
    place: &Place,
    p: &Pic,
    map: &Field,
    out: Option<&str>,
    answer: &mut Answer,
) -> Result<(), Problem> {
    let parts = a.whole("parts", 2, 6, 3)?;
    let small = stretched(map, map.w.div_ceil(2), map.h.div_ceil(2));
    let limits = lens::limits(&small, parts);
    let all = lens::layers(p, map, &limits);
    let (mut files, mut tiles) = (Vec::new(), Vec::new());
    for (i, one) in all.iter().enumerate() {
        let near = |k: usize| (100.0 * limits.get(k).copied().unwrap_or(1.0)).round();
        let from = if i + 1 == all.len() { 0.0 } else { near(limits.len() - 1 - i) };
        let to = if i == 0 { 100.0 } else { near(limits.len() - i) };
        if let Some(out) = out {
            let name = format!(
                "{}/{}-{}.png",
                out.trim_end_matches(['/', '\\']),
                i + 1,
                ["near", "far"][usize::from(i + 1 == all.len())]
            );
            let name =
                if i > 0 && i + 1 < all.len() { name.replace("-near", "-middle") } else { name };
            let to = place.write(&name, &[".png"], a.flag("replace"))?;
            store(&to, &png(one)?)?;
            files.push(Value::from(place.named(&to)));
        }
        let view = View::new([p.w, p.h], None, Some(480.0));
        tiles.push((format!("{}: near {from} to {to}", i + 1), view.of(one)));
    }
    if !files.is_empty() {
        answer.fact("made", files);
    }
    answer.say("careful", "Cut by distance alone: what reaches across a limit is in two layers. Other `parts` put the limits elsewhere; one thing cut out exactly is work for roto.");
    answer.show(
        format!("The layers, nearest first{}", unsaved(out)),
        canvas::sheet(&tiles, if tiles.len() == 4 { 2 } else { 3 }),
    );
    Ok(())
}

/// A camera move that is being written, over several calls when it is long.
struct Moving {
    key: u64,
    film: Film,
    done: usize,
}

/// How long one call writes at a move.
const WRITES: Duration = Duration::from_secs(25);
static MOVING: Mutex<Vec<Moving>> = Mutex::new(Vec::new());

impl Moving {
    /// Writes frames until the time is up, at least one; says whether all are
    /// written.
    fn go_on(
        &mut self,
        count: usize,
        until: Instant,
        at: impl Fn(usize) -> Pic,
    ) -> Result<bool, Problem> {
        while self.done < count {
            self.film.add(&at(self.done))?;
            self.done += 1;
            if Instant::now() > until {
                break;
            }
        }
        Ok(self.done == count)
    }
}

fn moved(
    a: &Args,
    place: &Place,
    p: &Pic,
    map: &Field,
    focus: &[[f64; 2]],
    out: Option<&str>,
    answer: &mut Answer,
) -> Result<(), Problem> {
    let go = a.numbers("go");
    let go = match go[..] {
        [] => [3.0, 0.0, 0.0],
        [right, down] => [right, down, 0.0],
        [right, down, inside] => [right, down, inside],
        _ => {
            return Err(a.wrong(
                "go",
                format!("{} numbers.", go.len()),
                "Give [right, down, in] in % of the width.",
            ));
        }
    };
    if go.iter().any(|v| v.abs() > 25.0) {
        return Err(a.wrong(
            "go",
            "That is too far for one picture.",
            "Give at most 25; 1 to 5 looks right.",
        ));
    }
    let count = a.whole("count", 2, 480, 48)?;
    let still = here(map, focus.first().copied().unwrap_or([p.w as f64 / 2.0, p.h as f64 / 2.0]));
    let ready = lens::Still::new(p, map, still as f32);
    // The picture itself is the middle of the way: both ends stay near it.
    let at = |i: usize| {
        let t = i as f32 / (count - 1) as f32;
        let k = near::even(0.0, 1.0, t) - 0.5;
        // The camera goes right, so what is near goes left.
        let part = |v: f64| v as f32 / 100.0 * k;
        ready.seen([-part(go[0]) * p.w as f32, -part(go[1]) * p.w as f32, part(go[2]) * 2.0])
    };
    if let Some(out) = out {
        let key = {
            let mut h = DefaultHasher::new();
            (&place.folder, out, go.map(f64::to_bits), count, still.to_bits()).hash(&mut h);
            (p.w, &p.px).hash(&mut h);
            map.v.iter().for_each(|v| v.to_bits().hash(&mut h));
            h.finish()
        };
        let kept = {
            let mut all = MOVING.lock().unwrap_or_else(|e| e.into_inner());
            all.iter().position(|m| m.key == key).map(|i| all.remove(i))
        };
        let mut now = match kept {
            Some(m) => m,
            None => {
                let film = Film::silent(place, out, a.flag("replace"), [p.w, p.h], 24.0)?;
                Moving { key, film, done: 0 }
            }
        };
        if now.go_on(count, Instant::now() + WRITES, at)? {
            answer.fact("made", now.film.done()?);
        } else {
            answer.fact("so_far", format!("written {} of {count} frames", now.done));
            answer.fact("go_on", "Not finished: call depth_map again with the same values.");
            let mut all = MOVING.lock().unwrap_or_else(|e| e.into_inner());
            all.push(now);
            if all.len() > 2 {
                all.remove(0);
            }
        }
    }
    let view = View::new([p.w, p.h], None, Some(480.0));
    let tiles: Vec<(String, Pic)> = [0, (count - 1) / 2, count - 1]
        .into_iter()
        .map(|i| (format!("frame {}", i + 1), view.of(&at(i))))
        .collect();
    answer.show(format!("The move{}", unsaved(out)), canvas::sheet(&tiles, 3));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_move_goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place::new(dir.path());
        let film = Film::silent(&place, "move", false, [5, 4], 24.0).unwrap();
        let mut m = Moving { key: 0, film, done: 0 };
        let frame = |i: usize| Pic { w: 5, h: 4, px: vec![[10 * i as u8, 20, 30, 255]; 20] };
        // No time is left: one frame a call.
        for all in [false, false, true] {
            assert_eq!(m.go_on(3, Instant::now(), frame).unwrap(), all);
        }
        assert_eq!(m.film.done().unwrap(), "move/ (3 pictures)");
        for i in 0..3 {
            let p = picture(&dir.path().join(format!("move/{:04}.png", i + 1))).unwrap();
            assert_eq!(p.px, frame(i).px);
        }
    }
}
