//! What a game loads: the frames side by side in one PNG, the numbers the
//! scene needs to use them, and SVG for vector pictures. Also a picture's
//! facts, so whoever drew it can check it without eyes.

use serde_json::{Value, json};

use crate::args::hex_of;
use crate::doc::{DrawDoc, MEDIA, Medium};
use crate::pic::{Blend, Colour, Pic};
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
        for (n, s) in doc.shapes(i, frame).iter().enumerate() {
            out.push_str(&s.svg(&format!("f{i}-{n}")));
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    Some(out)
}

pub fn png(p: &Pic) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, p.w as u32, p.h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(p.px.as_flattened()).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// The picture in numbers, and what looks wrong with it.
pub fn facts(doc: &DrawDoc) -> (Value, Vec<String>) {
    let mut problems = Vec::new();
    let frames: Vec<Pic> = (0..doc.frames()).map(|f| doc.frame(f, 1.0)).collect();
    let all: std::collections::BTreeMap<Colour, usize> =
        frames.iter().flat_map(Pic::colours).fold(Default::default(), |mut m, (c, n)| {
            *m.entry(c).or_default() += n;
            m
        });
    let mut used: Vec<(Colour, usize)> = all.into_iter().collect();
    used.sort_by_key(|c| std::cmp::Reverse(c.1));
    let empty: Vec<usize> = (0..frames.len()).filter(|f| frames[*f].is_empty()).collect();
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
        let same = (c.from..c.to).all(|f| frames.get(f) == frames.get(f + 1));
        if c.to > c.from && same {
            problems.push(format!("still_clip: every frame of `{}` is the same", c.name));
        }
        // A jump of a walking figure shows at its feet.
        let feet: Vec<usize> =
            (c.from..=c.to).filter_map(|f| frames.get(f)?.bounds().map(|b| b[1] + b[3])).collect();
        let (lo, hi) = (feet.iter().min(), feet.iter().max());
        if let (Some(lo), Some(hi)) = (lo, hi)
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
    let mut out = json!({
        "size": doc.size(), "kind": MEDIA[doc.medium() as usize],
        "layers": doc.layers().iter().map(|l| json!({
            "name": l.name, "visible": l.visible, "opacity": l.opacity, "blend": l.blend.name(),
        })).collect::<Vec<_>>(),
        "frames": doc.frames(),
        "clips": doc.clips().iter().map(|c| json!({
            "name": c.name, "from": c.from, "to": c.to, "fps": c.fps, "looping": c.looping,
        })).collect::<Vec<_>>(),
        "drawn": frames.iter().take(ROW * 2).map(|f| f.bounds()).collect::<Vec<_>>(),
    });
    let (parts, at) = (doc.placed(doc.place().1), doc.place().1);
    if !parts.is_empty() {
        let tenths = |v: f32| (f64::from(v) * 10.0).round() / 10.0;
        let round = |p: [f32; 2]| p.map(tenths);
        let parts: Vec<Value> = parts
            .iter()
            .map(|p| {
                let mut one = json!({
                    "name": p.name, "joint": round(p.joint), "turn": tenths(p.turn),
                });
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

/// Parts whose joint lies beside their drawing, or beside what they hang on:
/// they come off when they turn.
fn loose(doc: &DrawDoc) -> Vec<String> {
    let long = doc.size()[0].max(doc.size()[1]) as f32;
    let most = (long / 100.0).max(1.0);
    let mut out = Vec::new();
    for (i, l) in doc.layers().iter().enumerate() {
        let Some(p) = &l.part else { continue };
        let up = p.on.as_ref().and_then(|n| doc.layers().iter().position(|l| l.name == *n));
        for (k, what) in [(Some(i), "its own drawing"), (up, "the part it hangs on")] {
            let Some(k) = k else { continue };
            let off = distance(&doc.at_rest(k), p.joint);
            if off.is_some_and(|d| d > most) {
                out.push(format!(
                    "loose_joint: the joint of `{}` at [{}, {}] lies {:.0} pixels beside {what} (`{}`); it comes off when it turns",
                    l.name,
                    p.joint[0],
                    p.joint[1],
                    off.unwrap_or_default(),
                    doc.layers()[k].name,
                ));
            }
        }
    }
    out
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
