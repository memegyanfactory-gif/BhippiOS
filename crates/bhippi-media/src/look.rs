//! `picture_look`: a picture as it is, enlarged, in grey, in black and white,
//! in one of its colours or as lines, with rulers in its own pixels; and two
//! pictures side by side, over each other or one minus the other.

use bhippi_draw::Pic;
use bhippi_draw::pic::Blend;
use serde_json::json;

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, LONGEST, View, YELLOW, resized, with_rulers};
use crate::chart::scaled;
use crate::field::{Edges, Field, bright, strong};
use crate::files::{picture, png, store};
use crate::{Answer, Place, Problem, hot, short};

pub const VIEWS: &[&str] = &[
    "plain",
    "gray",
    "black_white",
    "lines",
    "thin_lines",
    "red",
    "green",
    "blue",
    "channels",
    "saturation",
    "contrast",
    "alpha",
    "mirror",
    "light",
    "sharpness",
    "grain",
];
pub const MODES: &[&str] = &["side", "over", "difference", "heat", "outline"];

pub const TOOL: Tool = Tool {
    name: "picture_look",
    family: "pictures",
    about: "Shows a picture, or a part of it enlarged, with rulers in its own pixels; as it is, or in a view that brings out faults. With a second picture: beside it, over it, the difference, or its outlines on the first. Returns the picture and numbers.",
    params: &[
        must("file", Kind::Text, "The picture: a path from the chat's folder, or a full path"),
        may(
            "area",
            Kind::Numbers,
            "The part to enlarge: [left, top, width, height] in its own pixels",
        ),
        may(
            "view",
            Kind::Word(VIEWS),
            "plain; gray (light and dark only); black_white (cut at `level`); lines (its edges); thin_lines (hairs, wires, scratches without their ground, in the colour that shows them best); red, green or blue alone; channels (all three and the light, side by side); saturation (how strong colours are: leftovers show); contrast (faint things made plain); alpha; mirror (faults of symmetry show). In heat colours, beside the picture: light (what is lost in black and white is marked), sharpness (how soft the edges are at each place), grain (patches that were pasted, painted over or smoothed show)",
        ),
        may(
            "level",
            Kind::Number,
            "For black_white: white from this brightness, 0 to 100 (found by itself)",
        ),
        may("with", Kind::Text, "A second picture; it is fitted onto the first"),
        may(
            "mode",
            Kind::Word(MODES),
            "With a second picture: side (default), over (half and half), difference (made stronger), heat (the same in heat colours beside the first, the worst places enlarged), outline (the edges of the second in yellow on the first)",
        ),
        may("grid", Kind::Number, "Lines every so many pixels"),
        may("size", Kind::Number, "Longest side of what is shown, 64 to 1568 (1000)"),
        may(
            "save",
            Kind::Text,
            "Also write this view without rulers, at the picture's own size: a .png",
        ),
        may("replace", Kind::Flag, "`save` may write over a file that is there"),
    ],
    run: look,
};

type Shade = fn([u8; 4]) -> f32;

/// The colours a picture is made of, and how light it is.
const COLOURS: [(&str, Shade); 4] = [
    ("red", |c| c[0] as f32),
    ("green", |c| c[1] as f32),
    ("blue", |c| c[2] as f32),
    ("light", bright),
];

/// Hairs, wires and scratches without their ground, light ones above and dark
/// ones below 0, in the colour in which they stand out most from the grain.
fn thin_lines(p: &Pic, out: &mut Answer) -> Field {
    /// Lines up to twice this many pixels thick.
    const THICK: usize = 4;
    let mut all = crate::planes::shared(COLOURS.len(), |k| {
        let lines = Field::of(p, COLOURS[k].1).lines(THICK);
        let size = Field { v: lines.v.iter().map(|v| v.abs()).collect(), ..lines };
        (f64::from(size.part(0.99) / size.part(0.5).max(0.7)), lines)
    });
    let clear: Vec<f64> = all.iter().map(|a| a.0).collect();
    let best = (0..clear.len()).fold(3, |b, k| if clear[k] > 1.02 * clear[b] { k } else { b });
    out.fact("thin_lines_show_best_in", COLOURS[best].0);
    let each = COLOURS.iter().zip(&clear).map(|(c, v)| (c.0.to_string(), short(*v, 1)));
    out.fact("times_stronger_than_the_grain", serde_json::Value::Object(each.collect()));
    all.swap_remove(best).1
}

/// The picture with one view applied, and what it took.
fn viewed(p: &Pic, view: &str, level: Option<f64>, out: &mut Answer) -> Pic {
    let grey = |f: &Field| {
        let one = |v: &f32| {
            let v = v.round().clamp(0.0, 255.0) as u8;
            [v, v, v, 255]
        };
        Pic { w: p.w, h: p.h, px: f.v.iter().map(one).collect() }
    };
    match view {
        "gray" => grey(&Field::of(p, bright)),
        "black_white" => {
            let f = Field::of(p, |c| bright(c) * f32::from(c[3]) / 255.0);
            let level = level.map_or_else(|| f.divide(), |l| (l * 2.55) as f32);
            let cut = Field {
                v: f.v.iter().map(|v| if *v >= level { 255.0 } else { 0.0 }).collect(),
                ..f
            };
            let white = cut.v.iter().filter(|v| **v > 0.0).count() as f64 / cut.v.len() as f64;
            out.fact("level", short(f64::from(level) / 2.55, 1));
            out.fact("white_percent", short(white * 100.0, 1));
            grey(&cut)
        }
        "lines" => {
            let s = Edges::all(p, 1.0).strength();
            let top = s.part(0.995).max(4.0);
            grey(&Field { v: s.v.iter().map(|v| 255.0 - v / top * 255.0).collect(), ..s })
        }
        "thin_lines" => {
            let f = thin_lines(p, out);
            let top = Field { v: f.v.iter().map(|v| v.abs()).collect(), ..f }.part(0.995).max(4.0);
            grey(&Field { v: f.v.iter().map(|v| 128.0 + v / top * 127.0).collect(), ..f })
        }
        "red" | "green" | "blue" => {
            let of =
                COLOURS.iter().find(|c| c.0 == view).map_or(bright as fn([u8; 4]) -> f32, |c| c.1);
            grey(&Field::of(p, of))
        }
        // One picture out of four, in rows of two.
        "channels" => {
            let mut all = canvas::blank(2 * p.w, 2 * p.h, canvas::GROUND);
            for (k, (_, of)) in COLOURS.iter().enumerate() {
                all.lay(
                    &grey(&Field::of(p, of)),
                    [(k % 2 * p.w) as i32, (k / 2 * p.h) as i32],
                    1.0,
                    Blend::Normal,
                );
            }
            all
        }
        "saturation" => {
            grey(&Field::of(p, |c| strong(c) * bright([c[0].max(c[1]).max(c[2]); 4]).min(255.0)))
        }
        "contrast" => {
            let f = Field::of(p, bright);
            let (lo, hi) = (f.part(0.01), f.part(0.99).max(f.part(0.01) + 4.0));
            out.fact(
                "brightness_percent",
                json!([short(f64::from(lo) / 2.55, 1), short(f64::from(hi) / 2.55, 1)]),
            );
            let one = |c: &[u8; 4]| {
                let up = |v: u8| ((f32::from(v) - lo) / (hi - lo) * 255.0).clamp(0.0, 255.0) as u8;
                [up(c[0]), up(c[1]), up(c[2]), c[3]]
            };
            Pic { w: p.w, h: p.h, px: p.px.iter().map(one).collect() }
        }
        "alpha" => grey(&Field::of(p, |c| f32::from(c[3]))),
        "mirror" => p.flipped(true),
        heat if hot::VIEWS.contains(&heat) => hot::of(p, heat, [0.0; 2], out).pic,
        _ => p.clone(),
    }
}

/// The second picture at the size of the first, and what to say about it.
pub fn fitted(p: &Pic, onto: [usize; 2], out: &mut Answer) -> Pic {
    if [p.w, p.h] == onto {
        return p.clone();
    }
    let (a, b) = (p.w as f64 / p.h as f64, onto[0] as f64 / onto[1] as f64);
    let bent = (a / b).max(b / a) > 1.01;
    out.fact(
        "second_fitted",
        format!(
            "it has {} × {} pixels and was made {} × {}{}",
            p.w,
            p.h,
            onto[0],
            onto[1],
            if bent { "; its sides are in another proportion, so it is stretched" } else { "" }
        ),
    );
    resized(p, [0.0, 0.0, p.w as f64, p.h as f64], onto[0], onto[1])
}

/// How far two pictures of one size are apart, pixel by pixel, 0 to 255.
pub fn apart(a: &Pic, b: &Pic) -> Field {
    let one = |(a, b): (&[u8; 4], &[u8; 4])| {
        let of = |c: &[u8; 4], k: usize| {
            if k == 3 { f32::from(c[3]) } else { f32::from(c[k]) * f32::from(c[3]) / 255.0 }
        };
        (0..4).map(|k| (of(a, k) - of(b, k)).abs()).fold(0.0, f32::max)
    };
    Field { w: a.w, h: a.h, v: a.px.iter().zip(&b.px).map(one).collect() }
}

/// Says where two pictures differ, in the first one's pixels.
pub fn tell_difference(f: &Field, from: [f64; 2], out: &mut Answer) {
    let n = f.v.len().max(1) as f64;
    let mean = f.v.iter().map(|v| f64::from(*v)).sum::<f64>() / n / 2.55;
    let seen = 0.06 * 255.0;
    let many = f.v.iter().filter(|v| **v > seen).count() as f64 / n * 100.0;
    out.fact("difference_percent", short(mean, 2));
    out.fact("pixels_changed_percent", short(many, 2));
    let (mut lo, mut hi, mut best) = ([usize::MAX; 2], [0; 2], (0f32, [0; 2]));
    for (i, v) in f.v.iter().enumerate().filter(|(_, v)| **v > seen) {
        let at = [i % f.w, i / f.w];
        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(at[k]), hi[k].max(at[k])));
        if *v > best.0 {
            best = (*v, at);
        }
    }
    if lo[0] != usize::MAX {
        let x = |k: usize, v: usize| from[k] + v as f64;
        out.fact(
            "changed_area",
            json!([x(0, lo[0]), x(1, lo[1]), hi[0] - lo[0] + 1, hi[1] - lo[1] + 1]),
        );
        out.fact("most_at", json!([x(0, best.1[0]), x(1, best.1[1])]));
    }
}

/// The places where two pictures are farthest apart, enlarged under a sheet.
fn enlarged(
    sheet: Pic,
    f: &Field,
    all: &[(String, &Pic); 3],
    from: [f64; 2],
    out: &mut Answer,
) -> Pic {
    let worst = hot::worst(f, 3);
    if worst.is_empty() {
        return sheet;
    }
    let wide = ((sheet.w - 48) / 3).clamp(160, 420);
    let own = (f.w as f64 / 6.0).clamp(24.0, wide as f64);
    let mut tiles = Vec::new();
    let mut facts = Vec::new();
    for (i, (at, levels)) in worst.iter().enumerate() {
        let [x, y] = [0, 1].map(|k| short(from[k] + at[k], 0));
        let percent = f64::from(*levels) / 2.55;
        for (name, p) in all {
            let words = if name.is_empty() {
                format!("{} % apart here", crate::chart::said(percent))
            } else {
                format!("{}: {name} at {x}, {y}", i + 1)
            };
            tiles.push((words, canvas::closer(p, *at, own, [wide, wide * 9 / 16])));
        }
        facts.push(json!({ "x": x, "y": y, "percent": short(percent, 1) }));
    }
    out.fact("worst_places", facts);
    canvas::stacked(&[&sheet, &canvas::sheet(&tiles, 3)])
}

fn look(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let file = a.text("file").unwrap_or_default();
    let p = picture(&place.read(file)?)?;
    let size = [p.w, p.h];
    let mut out = Answer::default();
    out.fact("size", json!(size));
    let long = a.number("size").map(|_| a.within("size", 64.0, LONGEST, 1000.0)).transpose()?;
    let area = a.area("area", size)?;
    let level = a.number("level").map(|_| a.within("level", 0.0, 100.0, 50.0)).transpose()?;
    let grid = a.number("grid").map(|_| a.within("grid", 1.0, 1e6, 0.0)).transpose()?;
    let whole = area.unwrap_or([0.0, 0.0, p.w as f64, p.h as f64]);
    let cut = |p: &Pic| {
        let [x, y, w, h] = whole;
        p.cut(x as i32, y as i32, w as usize, h as usize)
    };
    let view = a.text("view").unwrap_or("plain");
    let warm =
        hot::VIEWS.contains(&view).then(|| hot::of(&cut(&p), view, [whole[0], whole[1]], &mut out));
    let first = match &warm {
        Some(h) => h.pic.clone(),
        None => viewed(&cut(&p), view, level, &mut out),
    };
    // What is shown is a picture of its own; the rulers count from its place.
    let shown_of = |part: &Pic, v: &View| {
        View { area: [0.0, 0.0, part.w as f64, part.h as f64], scale: v.scale }.of(part)
    };
    let mut said = View::new(size, area, long);
    let name = |f: &str| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string();
    let looks = if view == "plain" { String::new() } else { format!(", view {view}") };

    let wide = whole[2] * 2.0 > whole[3] * 2.4;
    let pair = |said: &mut View| {
        if long.is_none() {
            let long = canvas::LONG * if wide { 0.9 } else { 0.62 };
            *said = View::new(size, area, Some(long.min(LONGEST)));
        }
    };
    // The colours of a heat view need their scale.
    let with_scale = |sheet: Pic| match &warm {
        Some(h) => scaled(&sheet, h.ends, &h.at),
        None => sheet,
    };

    let (kept, caption, pic) = match a.text("with") {
        None if warm.is_some() => {
            pair(&mut said);
            let one = |p: &Pic| with_rulers(&shown_of(p, &said), &said, grid);
            let tiles = [(name(file), one(&cut(&p))), (view.to_string(), one(&first))];
            let sheet = with_scale(canvas::sheet(&tiles, if wide { 1 } else { 2 }));
            let what = warm.as_ref().map_or("", |h| h.said);
            (first, format!("{}, and {what}: {}.", name(file), said.said(size)), sheet)
        }
        None if view == "channels" => {
            if long.is_none() {
                let wide = whole[2] > whole[3] * 1.2;
                said = View::new(size, area, Some(canvas::LONG * if wide { 0.75 } else { 0.62 }));
            }
            let (w, h) = (whole[2] as usize, whole[3] as usize);
            let tile = |k: usize| {
                let part = first.cut((k % 2 * w) as i32, (k / 2 * h) as i32, w, h);
                (COLOURS[k].0.to_string(), with_rulers(&shown_of(&part, &said), &said, grid))
            };
            let sheet = canvas::sheet(&[0, 1, 2, 3].map(tile), 2);
            (
                first,
                format!("{}, its colours each on its own: {}.", name(file), said.said(size)),
                sheet,
            )
        }
        Some(_) if view == "channels" => {
            return Err(Problem::new(
                "bad_view",
                "`channels` shows one picture.",
                "Leave out `with`, or take view red, green or blue for both pictures.",
            ));
        }
        None => {
            let ruled = with_rulers(&shown_of(&first, &said), &said, grid);
            (first, format!("{}{looks}: {}.", name(file), said.said(size)), ruled)
        }
        Some(with) => {
            let second = fitted(&picture(&place.read(with)?)?, size, &mut out);
            let plain = cut(&second);
            let shown = cut(&p);
            let f = apart(&shown, &plain);
            tell_difference(&f, [whole[0], whole[1]], &mut out);
            let mut other = Answer::default();
            let second = viewed(&plain, view, level, &mut other);
            if warm.is_some() {
                out.fact("second", serde_json::Value::Object(other.facts));
            }
            let mode = a.text("mode").unwrap_or("side");
            let (made, what) = match mode {
                "over" => {
                    let mut o = first.clone();
                    o.lay(&second, [0, 0], 0.5, Blend::Normal);
                    (o, "both half and half".to_string())
                }
                "difference" => {
                    let up = (255.0 / f.part(0.999).max(1.0)).clamp(1.0, 16.0);
                    let one = |v: &f32| {
                        let v = (v * up).min(255.0) as u8;
                        [v, v, v, 255]
                    };
                    let px = f.v.iter().map(one).collect();
                    (
                        Pic { w: f.w, h: f.h, px },
                        format!("their difference, {up:.1} times as strong"),
                    )
                }
                "heat" => {
                    let top = f.part(0.999).clamp(8.0, 255.0);
                    let px = f.v.iter().map(|v| crate::chart::heat(v / top)).collect();
                    let what = format!(
                        "how far they are apart (black: the same, white: {:.0} % and more)",
                        top / 2.55
                    );
                    (Pic { w: f.w, h: f.h, px }, what)
                }
                "outline" => (first.clone(), "its outlines in yellow".to_string()),
                _ => (first.clone(), String::new()),
            };
            if mode == "side" || mode == "heat" {
                pair(&mut said);
                let one = |p: &Pic| with_rulers(&shown_of(p, &said), &said, grid);
                let heat = mode == "heat";
                let other = if heat {
                    ("how far apart".to_string(), one(&made))
                } else {
                    (name(with), one(&second))
                };
                let sheet =
                    canvas::sheet(&[(name(file), one(&first)), other], if wide { 1 } else { 2 });
                let sheet = if heat {
                    let top = f.part(0.999).clamp(8.0, 255.0);
                    let at = [0.0, 0.25, 0.5, 0.75, 1.0].map(|k| {
                        (k, format!("{} %", crate::chart::said(k * f64::from(top) / 2.55)))
                    });
                    let sheet = scaled(&sheet, ["the same", "apart"], &at);
                    let all = [(name(file), &shown), (name(with), &plain), (String::new(), &made)];
                    enlarged(sheet, &f, &all, [whole[0], whole[1]], &mut out)
                } else {
                    with_scale(sheet)
                };
                let what = if heat { format!(", {what}") } else { String::new() };
                let c =
                    format!("{} and {}{what}{looks}: {}.", name(file), name(with), said.said(size));
                (if heat { made } else { first }, c, sheet)
            } else {
                let mut shown = shown_of(&made, &said);
                if mode == "outline" {
                    // Found at the size they are drawn at, so they stay thin.
                    let e = Edges::all(&shown_of(&plain, &said), 1.2);
                    let least = (e.strength().part(0.98) * 0.35).max(3.0);
                    for (c, on) in shown.px.iter_mut().zip(e.thin(least)) {
                        if on {
                            *c = YELLOW;
                        }
                    }
                }
                let c = format!(
                    "{} with {}, {what}{looks}: {}.",
                    name(file),
                    name(with),
                    said.said(size)
                );
                (made, c, with_rulers(&shown, &said, grid))
            }
        }
    };
    out.fact("scale", short(said.scale, 3));
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&kept)?)?;
        out.fact("saved", place.named(&path));
    }
    out.show(format!("{caption} The rulers count its own pixels."), pic);
    Ok(out)
}
