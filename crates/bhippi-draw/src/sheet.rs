//! What a game loads: the frames side by side in one PNG, the numbers the
//! scene needs to use them, and SVG for vector pictures. Also a picture's
//! facts, so whoever drew it can check it without eyes.

use serde_json::{Value, json};

use crate::alive::differ;
use crate::args::hex_of;
use crate::doc::{Cel, DrawDoc, Layer, MEDIA, Medium};
use crate::parts::Pose;
use crate::pic::{Blend, Colour, Pic};
use crate::shape::Shape;
use crate::tiles;

/// Most frames in one row of a sheet.
const ROW: usize = 8;
/// Most colours one answer lists.
const COLOURS: usize = 24;
/// A seam over this is seen in the game.
pub const SEEN: f32 = 0.06;

/// The cells of the sheet: columns and rows.
pub fn grid(doc: &DrawDoc) -> [usize; 2] {
    if let Some(t) = doc.tile() {
        return doc.size().map(|s| s / t);
    }
    let n = doc.frames().max(1);
    [n.min(ROW), n.div_ceil(ROW)]
}

/// Longest side of a sheet that a game can load.
const LOADS: usize = 8192;
/// Most frames that are looked at to tell what is wrong with a film.
const LOOKED: usize = 480;

/// Whether the frames are too many, or too large, for one sheet of a game: a
/// film, written with `export`.
pub fn is_film(doc: &DrawDoc) -> bool {
    let [columns, rows] = grid(doc);
    let [w, h] = doc.size();
    doc.tile().is_none() && doc.frames() > 1 && (w * columns).max(h * rows) > LOADS
}

/// Frames of a film from the first to the last, evenly apart, at most this
/// wide: the number of each and its picture.
pub fn overview(doc: &DrawDoc, most: usize, wide: usize) -> Vec<(usize, Pic)> {
    let n = doc.frames().min(most.max(2));
    let scale = (wide as f32 / doc.size()[0].max(1) as f32).min(1.0);
    let at = |i: usize| (i * (doc.frames() - 1) + (n - 1) / 2) / (n - 1).max(1);
    (0..n).map(|i| (at(i), doc.frame(at(i), scale))).collect()
}

/// Every frame in one picture; a tileset is one already.
pub fn sheet(doc: &DrawDoc, scale: f32) -> Pic {
    if doc.tile().is_some() {
        return doc.frame(0, scale);
    }
    let [columns, rows] = grid(doc);
    let first = doc.frame(0, scale);
    if doc.frames() <= 1 {
        return first;
    }
    let (w, h) = (first.w, first.h);
    let mut out = Pic::new(w * columns, h * rows);
    for f in 0..doc.frames() {
        let pic = doc.frame(f, scale);
        let at = [((f % columns) * w) as i32, ((f / columns) * h) as i32];
        out.lay(&pic, at, 1.0, Blend::Normal);
    }
    out
}

/// What a scene needs to show the sheet: ready-made components.
pub fn info(doc: &DrawDoc, image: &str) -> Value {
    let [columns, rows] = grid(doc);
    let cell = doc.tile().map_or(doc.size(), |t| [t, t]);
    let grid = json!({ "columns": columns, "rows": rows });
    if doc.tile().is_some() {
        return json!({
            "image": image, "cell_px": cell, "grid": grid,
            "tilemap": { "tileset": image, "grid": grid, "tile_size": 1.0 },
        });
    }
    let clips: serde_json::Map<String, Value> = doc
        .clips()
        .iter()
        .map(|c| {
            let cells: Vec<usize> = (c.from..=c.to).collect();
            (c.name.clone(), json!({ "cells": cells, "fps": c.fps, "looping": c.looping }))
        })
        .collect();
    let mut sprite = json!({ "image": image });
    if columns * rows > 1 {
        sprite["grid"] = grid.clone();
    }
    let mut out = json!({ "image": image, "cell_px": cell, "grid": grid, "sprite": sprite });
    if let Some(first) = doc.clips().first() {
        out["sprite-animation"] = json!({ "clips": clips, "clip": first.name, "playing": true });
    }
    out
}

/// One frame of a vector picture as SVG; `None` for pixels.
pub fn svg(doc: &DrawDoc, frame: usize) -> Option<String> {
    if !doc.is_vector() {
        return None;
    }
    let [w, h] = doc.size();
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n"
    );
    for (i, l) in doc.layers().iter().enumerate().filter(|(_, l)| l.visible) {
        let blend = match l.blend {
            Blend::Normal => String::new(),
            Blend::Add => " style=\"mix-blend-mode:plus-lighter\"".into(),
            b => format!(" style=\"mix-blend-mode:{}\"", b.name()),
        };
        out.push_str(&format!("<g id=\"{}\" opacity=\"{}\"{blend}>\n", l.name, l.opacity));
        out.push_str(&layer(doc, i, frame, &format!("f{i}")));
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    Some(out)
}

/// What is drawn is seen only where `on` is painted.
fn masked(on: &str, id: &str, drawn: &str) -> String {
    format!(
        "<mask id=\"{id}\" style=\"mask-type:alpha\">\n{on}</mask>\n<g mask=\"url(#{id})\">\n{drawn}</g>\n"
    )
}

/// What a layer shows, as SVG; every name in it begins with `id`.
fn layer(doc: &DrawDoc, i: usize, frame: usize, id: &str) -> String {
    let layers = doc.layers();
    let own = match &layers[i].shadow {
        None => shapes(&doc.shapes(i, frame), id),
        Some(s) => {
            let of = s.of.iter().filter_map(|n| layers.iter().position(|l| l.name == *n));
            let of: String =
                of.enumerate().map(|(k, o)| layer(doc, o, frame, &format!("{id}s{k}"))).collect();
            let [r, g, b, a] = s.color;
            let soft = if s.soft > 0.0 {
                format!("<feGaussianBlur stdDeviation=\"{}\"/>", s.soft / 2.0)
            } else {
                String::new()
            };
            format!(
                "<filter id=\"{id}-c\" x=\"-20%\" y=\"-20%\" width=\"140%\" height=\"140%\"><feFlood flood-color=\"{}\" flood-opacity=\"{:.3}\"/><feComposite in2=\"SourceAlpha\" operator=\"in\"/>{soft}</filter>\n<g filter=\"url(#{id}-c)\" transform=\"translate({} {})\">\n{of}</g>\n",
                hex_of([r, g, b, 255]),
                f32::from(a) / 255.0,
                s.by[0],
                s.by[1]
            )
        }
    };
    let windows = doc.windows(i);
    if windows.is_empty() {
        return own;
    }
    let on: String = windows
        .into_iter()
        .enumerate()
        .map(|(k, w)| layer(doc, w, frame, &format!("{id}w{k}")))
        .collect();
    masked(&on, &format!("{id}-w"), &own)
}

/// Shapes one over the other; those painted only on what is there are cut to
/// all that lies under them.
fn shapes(all: &[Shape], id: &str) -> String {
    let one = |(n, s): (usize, &Shape), id: &str| s.svg(&format!("{id}-{n}"));
    let mut out = String::new();
    let mut n = 0;
    while let Some(s) = all.get(n) {
        if !s.inside {
            out.push_str(&one((n, s), id));
            n += 1;
            continue;
        }
        let end = all[n..].iter().position(|s| !s.inside).map_or(all.len(), |k| n + k);
        let under = all[..n].iter().enumerate().filter(|(_, s)| !s.inside);
        let under: String = under.map(|s| one(s, &format!("{id}u{n}"))).collect();
        let drawn: String = all.iter().enumerate().take(end).skip(n).map(|s| one(s, id)).collect();
        out.push_str(&masked(&under, &format!("{id}-u{n}"), &drawn));
        n = end;
    }
    out
}

/// What the picture beside a list says of itself, so that no other one is
/// written over.
const MADE: &str = "Bhippi draw_run";

/// Whether a .png was written by [`own_png`]; its first bytes are enough.
pub fn is_own(png: &[u8]) -> bool {
    png.windows(MADE.len()).take(200).any(|w| w == MADE.as_bytes())
}

/// The picture beside a list.
pub fn own_png(p: &Pic) -> Result<Vec<u8>, String> {
    encoded(p, Some(MADE))
}

pub fn png(p: &Pic) -> Result<Vec<u8>, String> {
    encoded(p, None)
}

fn encoded(p: &Pic, made: Option<&str>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, p.w as u32, p.h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    if let Some(made) = made {
        e.add_text_chunk("Software".into(), made.into()).map_err(|e| e.to_string())?;
    }
    let mut w = e.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(p.px.as_flattened()).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// The picture in numbers, and what looks wrong with it.
pub fn facts(doc: &DrawDoc) -> (Value, Vec<String>) {
    let mut problems = Vec::new();
    let film = is_film(doc);
    // The frames of a film are looked at small, and not every one of many.
    let (every, size) = match film {
        true => (doc.frames().div_ceil(LOOKED), 160.0 / doc.size()[0].max(doc.size()[1]) as f32),
        false => (1, 1.0),
    };
    let numbers: Vec<usize> = (0..doc.frames()).step_by(every).collect();
    let frames: Vec<Pic> = numbers.iter().map(|f| doc.frame(*f, size.min(1.0))).collect();
    let all: std::collections::BTreeMap<Colour, usize> =
        frames.iter().flat_map(Pic::colours).fold(Default::default(), |mut m, (c, n)| {
            *m.entry(c).or_default() += n;
            m
        });
    let mut used: Vec<(Colour, usize)> = all.into_iter().collect();
    used.sort_by_key(|c| std::cmp::Reverse(c.1));
    let empty: Vec<usize> =
        numbers.iter().zip(&frames).filter(|(_, p)| p.is_empty()).map(|(f, _)| *f).collect();
    if !empty.is_empty() {
        problems.push(format!("empty_frame: nothing is drawn in frame {}", list(&empty)));
    }
    if doc.medium() == Medium::Pixel && !doc.palette().is_empty() {
        let off: Vec<String> = used
            .iter()
            .filter(|(c, _)| !doc.palette().contains(c))
            .take(6)
            .map(|(c, _)| hex_of(*c))
            .collect();
        if !off.is_empty() {
            problems.push(format!(
                "off_palette: {} not in the palette; use p0, p1, … or run quantize",
                off.join(", ")
            ));
        }
    }
    for c in doc.clips() {
        let own: Vec<&Pic> = numbers
            .iter()
            .zip(&frames)
            .filter(|(f, _)| (c.from..=c.to).contains(*f))
            .map(|(_, p)| p)
            .collect();
        if own.len() > 1 && own.windows(2).all(|w| w[0] == w[1]) {
            problems.push(format!("still_clip: every frame of `{}` is the same", c.name));
        }
        // A jump of a walking figure shows at its feet.
        let feet: Vec<usize> = own.iter().filter_map(|p| p.bounds().map(|b| b[1] + b[3])).collect();
        let (lo, hi) = (feet.iter().min(), feet.iter().max());
        if let (Some(lo), Some(hi)) = (lo, hi)
            && !film
            && (hi - lo) * 4 > doc.size()[1]
        {
            problems.push(format!(
                "jumping_clip: the lowest pixel of `{}` moves {} pixels between frames; meant for a jump only",
                c.name,
                hi - lo
            ));
        }
    }
    problems.extend(loose(doc));
    problems.extend(unseen(doc));
    problems.extend(still(doc));
    for (i, l) in doc.layers().iter().enumerate() {
        for m in &l.morphs {
            let own = match l.cels.first() {
                Some(Cel::Shapes(s)) => s,
                _ => continue,
            };
            if let Some(why) = doc.other(i, m).and_then(|to| differ(own, &to)) {
                problems.push(format!(
                    "cannot_change: `{}` no longer becomes `{}`, as one was drawn on: {why}",
                    doc.layers()[i].name,
                    m.to
                ));
            }
        }
    }
    let mut out = json!({
        "size": doc.size(), "kind": MEDIA[doc.medium() as usize],
        // Only what is not as usual: an agent reads this after every step.
        "layers": doc.layers().iter().map(|l| {
            let mut one = json!({ "name": l.name });
            if !l.visible {
                one["hidden"] = json!(true);
            }
            if l.opacity != 1.0 {
                one["opacity"] = json!(l.opacity);
            }
            if l.blend != Blend::Normal {
                one["blend"] = json!(l.blend.name());
            }
            if !l.inside.is_empty() {
                one["inside"] = json!(l.inside);
            }
            if let Some(s) = &l.shadow {
                one["shadow_of"] = json!(s.of);
            }
            if !l.morphs.is_empty() {
                one["becomes"] = json!(l.morphs.iter().map(|m| &m.to).collect::<Vec<_>>());
            }
            one
        }).collect::<Vec<_>>(),
        "frames": doc.frames(),
        "clips": doc.clips().iter().map(|c| json!({
            "name": c.name, "from": c.from, "to": c.to, "fps": c.fps, "looping": c.looping,
        })).collect::<Vec<_>>(),
    });
    if film {
        let fps = doc.clips().first().map_or(24.0, |c| c.fps);
        out["film"] = json!({
            "seconds": (doc.frames() as f32 / fps * 1000.0).round() / 1000.0,
            "about": "Too large for one sheet of a game. The .png beside the list only shows some of its frames; `export` writes it as a .mp4 or a folder.",
        });
    } else {
        out["drawn"] = json!(frames.iter().take(ROW * 2).map(|f| f.bounds()).collect::<Vec<_>>());
    }
    let (parts, at) = (doc.placed(doc.place().1), doc.place().1);
    if !parts.is_empty() {
        let tenths = |v: f32| (f64::from(v) * 10.0).round() / 10.0;
        let round = |p: [f32; 2]| p.map(tenths);
        let parts: Vec<Value> = parts
            .iter()
            .map(|p| {
                let mut one = json!({ "name": p.name, "joint": round(p.joint) });
                if tenths(p.turn) != 0.0 {
                    one["turn"] = json!(tenths(p.turn));
                }
                if let Some(on) = &p.on {
                    one["on"] = json!(on);
                }
                if let Some(tip) = p.tip {
                    one["tip"] = json!(round(tip));
                }
                one
            })
            .collect();
        out["parts"] = json!({ "frame": at, "standing": parts });
    }
    if doc.medium() == Medium::Pixel {
        out["colors"] = json!(used.len());
        out["most_used"] =
            used.iter().take(COLOURS).map(|(c, _)| json!(hex_of(*c))).collect::<Value>();
    }
    if let (Some(t), Some(p)) = (doc.tile(), frames.first()) {
        let [columns, rows] = grid(doc);
        let seams: Vec<f32> = (0..columns * rows)
            .map(|i| {
                let tile = p.cut(((i % columns) * t) as i32, ((i / columns) * t) as i32, t, t);
                (tiles::seam(&tile) * 100.0).round() / 100.0
            })
            .collect();
        out["tiles"] = json!({ "size": t, "columns": columns, "rows": rows, "seams": seams });
        out["tiles"]["about_seams"] =
            json!("0 repeats without a seam; only tiles laid next to themselves need that");
    }
    (out, problems)
}

/// Parts that are posed later than the first frame, and stand like that in
/// all of them: whoever says where a part is at the end means a way there.
fn still(doc: &DrawDoc) -> Vec<String> {
    let one = |l: &Layer| {
        let poses = &l.part.as_ref()?.poses;
        let (last, pose) = poses.last_key_value()?;
        let still = poses.values().all(|p| p == pose) && *pose != Pose::default();
        (still && *last > 0 && doc.frames() > 1).then(|| {
            format!(
                "one_pose: `{0}` is posed at frame {last} and stands like that in every frame; say where it begins too, such as `pose layer={0} turn=0 by=[0, 0] frame=0`",
                l.name
            )
        })
    };
    doc.layers().iter().filter_map(one).collect()
}

/// Layers that lie wholly outside of those they are inside of.
fn unseen(doc: &DrawDoc) -> Vec<String> {
    let size = (200.0 / doc.size()[0].max(doc.size()[1]) as f32).min(1.0);
    let step = doc.frames().div_ceil(6).max(1);
    let nothing =
        |i: usize| (0..doc.frames()).step_by(step).all(|f| doc.cel(i, f, size).is_empty());
    let mut out = Vec::new();
    for (i, l) in doc.layers().iter().enumerate().filter(|(_, l)| l.visible) {
        let drawn = l.shadow.is_some() || l.cels.iter().any(|c| !c.is_empty());
        if drawn && !l.inside.is_empty() && nothing(i) {
            out.push(format!(
                "outside: nothing of `{}` shows, as it lies beside what it is inside of ({}); move it, or change it with layer_set inside=…",
                l.name,
                l.inside.join(", ")
            ));
        }
    }
    out
}

/// Parts that touch what they hang on, and come off it when they turn, as
/// their joint lies beside one of the two.
fn loose(doc: &DrawDoc) -> Vec<String> {
    /// Looked at no larger than this.
    const LONG: f32 = 240.0;
    let long = doc.size()[0].max(doc.size()[1]) as f32;
    let scale = (LONG / long).min(1.0);
    let near = (long * scale / 100.0).max(1.0);
    let mut out = Vec::new();
    for (i, l) in doc.layers().iter().enumerate() {
        let Some(p) = &l.part else { continue };
        let up = p.on.as_ref().and_then(|n| doc.layers().iter().position(|l| l.name == *n));
        let Some(up) = up else { continue };
        let joint = p.joint.map(|v| v * scale);
        let (own, on) = (doc.at_rest(i, scale), doc.at_rest(up, scale));
        let beside = [(i, &own, "its own drawing"), (up, &on, "the part it hangs on")]
            .into_iter()
            .filter_map(|(k, pic, what)| Some((k, distance(pic, joint)?, what)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((k, off, what)) = beside.filter(|b| b.1 > near) else { continue };
        if touches(&own, &on, joint, 0.0)
            && [45.0, -45.0, 90.0, -90.0].iter().any(|turn| !touches(&own, &on, joint, *turn))
        {
            out.push(format!(
                "loose_joint: the joint of `{}` at [{}, {}] lies {:.0} pixels beside {what} (`{}`); it comes off when it turns",
                l.name,
                p.joint[0],
                p.joint[1],
                off / scale,
                doc.layers()[k].name,
            ));
        }
    }
    out
}

/// Whether a part, turned so many degrees about its joint, lies on another
/// one or next to it.
fn touches(own: &Pic, on: &Pic, joint: [f32; 2], turn: f32) -> bool {
    let (s, c) = turn.to_radians().sin_cos();
    let solid = |x: i32, y: i32| on.get(x, y).is_some_and(|p| p[3] > 60);
    own.px.iter().enumerate().filter(|(_, p)| p[3] > 60).any(|(i, _)| {
        let (dx, dy) = ((i % own.w) as f32 + 0.5 - joint[0], (i / own.w) as f32 + 0.5 - joint[1]);
        let x = (joint[0] + dx * c - dy * s).floor() as i32;
        let y = (joint[1] + dx * s + dy * c).floor() as i32;
        (-1..=1).any(|k| solid(x + k, y) || solid(x, y + k))
    })
}

/// How far a point is from the nearest drawn pixel; `None` for an empty picture.
fn distance(p: &Pic, at: [f32; 2]) -> Option<f32> {
    let gap = |i: usize, at: f32| ((i as f32 + 0.5 - at).abs() - 0.5).max(0.0);
    p.px.iter()
        .enumerate()
        .filter(|(_, c)| c[3] > 0)
        .map(|(i, _)| gap(i % p.w, at[0]).hypot(gap(i / p.w, at[1])))
        .min_by(f32::total_cmp)
}

fn list(n: &[usize]) -> String {
    n.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
}
