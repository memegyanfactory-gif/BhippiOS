//! A drawing of `draw_run` as its maker has to see it: enlarged, with rulers
//! in its own pixels and the joints of its parts; and laid over its reference,
//! with how far its outlines lie from the edges there.

use bhippi_draw::{DrawDoc, Pic, shape};
use serde_json::{Value, json};

use crate::canvas::{self, CYAN, LONGEST, TEXT, View, YELLOW};
use crate::field::Edges;
use crate::geo::{P, add, mul, side, stepped, sub, unit};
use crate::planes::shared;
use crate::{Answer, short};

/// Largest side at which shapes are drawn for a look at them.
const FINEST: f64 = 4096.0;
/// Most parts whose names are written beside their joints.
const NAMED: usize = 14;

/// What to look at.
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub frame: usize,
    /// Left, top, width and height in the drawing's own pixels.
    pub area: Option<[f64; 4]>,
    /// Lines every so many pixels.
    pub grid: Option<f64>,
    /// Without the rings at its joints and the lines to their tips.
    pub bare: bool,
}

/// One frame with rulers and joints, and beside it the same over the
/// reference, when the frame has one.
pub fn seen(doc: &DrawDoc, look: Look) -> Answer {
    let mut out = Answer::default();
    let size = doc.size();
    let over = doc.reference(look.frame).is_some();
    let long = if over { (LONGEST - 90.0) / 2.0 } else { 900.0 };
    let view = View::new(size, look.area, Some(long));
    let (large, fine) = finer(doc, &view);
    let mut own = large.of(&doc.frame(look.frame, fine as f32));
    let joints = !look.bare && joints(doc, look.frame, &view, &mut own);
    let mut words = format!("Frame {}: {}.", look.frame, view.said(size));
    if joints {
        words.push_str(" Rings: joints, with lines to the tips.");
    }
    let pic = match doc.over_reference(look.frame, fine as f32, 0.6) {
        Some(both) => {
            words.push_str(" Right: over the reference.");
            canvas::beside(&[own, large.of(&both)], &view, look.grid)
        }
        None => canvas::with_rulers(&own, &view, look.grid),
    };
    out.show(words, pic);
    if let Some(off) = against(doc, look.frame) {
        out.fact("against_reference", off);
    }
    out
}

/// Shapes are drawn again at the size they are shown in, so that they are
/// sharp: the view onto that larger picture, and how much larger it is.
fn finer(doc: &DrawDoc, view: &View) -> (View, f64) {
    let long = doc.size().into_iter().max().unwrap_or(1) as f64;
    let fine = match doc.is_vector() {
        true => view.scale.clamp(1.0, (FINEST / long).max(1.0)),
        false => 1.0,
    };
    (View { area: view.area.map(|v| v * fine), scale: view.scale / fine }, fine)
}

/// The same part of several frames beside each other, as large as fits, with
/// their numbers and seconds above them.
pub fn several(doc: &DrawDoc, frames: &[usize], area: Option<[f64; 4]>) -> Answer {
    let size = doc.size();
    let [.., w, h] = area.unwrap_or([0.0, 0.0, size[0] as f64, size[1] as f64]);
    // As many in a row as make each of them largest.
    let fit = |columns: usize| {
        let rows = frames.len().div_ceil(columns);
        let wide = ((LONGEST - 12.0) / columns as f64 - 12.0) / w;
        wide.min(((LONGEST - 12.0) / rows as f64 - 36.0) / h)
    };
    let columns = (1..=frames.len()).max_by(|a, b| fit(*a).total_cmp(&fit(*b))).unwrap_or(1);
    let view = View::new(size, area, Some((fit(columns) * w.max(h)).max(1.0)));
    let (large, fine) = finer(doc, &view);
    let fps = doc.clips().first().map(|c| c.fps);
    let tiles = shared(frames.len(), |i| {
        let f = frames[i];
        let name = match fps {
            Some(fps) => format!("{f}   {:.2} s", f as f32 / fps),
            None => f.to_string(),
        };
        (name, large.of(&doc.frame(f, fine as f32)))
    });
    let mut out = Answer::default();
    let words = format!("{} of its {} frames: {}.", frames.len(), doc.frames(), view.said(size));
    out.show(words, canvas::sheet(&tiles, columns));
    out
}

/// Rings at the joints, lines to the tips, names beside them.
fn joints(doc: &DrawDoc, frame: usize, view: &View, on: &mut Pic) -> bool {
    let parts = doc.placed(frame);
    let put = |p: [f32; 2]| view.put(p.map(f64::from));
    for p in &parts {
        if let Some(tip) = p.tip {
            canvas::line(on, &[put(p.joint), put(tip)], false, 4.0, [0, 0, 0, 150]);
            canvas::line(on, &[put(p.joint), put(tip)], false, 2.0, YELLOW);
            canvas::dot(on, put(tip), 3.5, YELLOW);
        }
        canvas::ring(on, put(p.joint), 5.0, 4.0, [0, 0, 0, 170]);
        canvas::ring(on, put(p.joint), 5.0, 2.0, CYAN);
    }
    if parts.len() <= NAMED {
        for p in &parts {
            let [x, y] = put(p.joint);
            canvas::label(on, [x + 10.0, y], &p.name, TEXT);
        }
    }
    !parts.is_empty()
}

/// How far a point of an outline is from the reference's edge, if one is near.
struct Off {
    at: P,
    layer: usize,
    px: Option<f64>,
}

/// The outlines that show in a frame against the edges of its reference:
/// each point looks for the nearest edge across the line. Shapes only; what
/// is drawn as pixels has no outline to ask.
fn against(doc: &DrawDoc, frame: usize) -> Option<Value> {
    let under = solid(doc.over_reference(frame, 1.0, 0.0)?);
    let edges = Edges::all(&under, 1.0);
    let clear = (edges.strength().part(0.98) * 0.25).max(2.5);
    let own = doc.frame(frame, 1.0);
    let drawn = Edges::all(&own, 1.0);
    let [w, h] = doc.size().map(|v| v as f64);
    let reach = (w.max(h) * 0.03).clamp(6.0, 40.0);
    let mut all: Vec<Off> = Vec::new();
    for (layer, _) in doc.layers().iter().enumerate().filter(|(_, l)| l.visible) {
        for s in doc.shapes(layer, frame) {
            for (points, closed) in shape::rows(&s.path) {
                let points: Vec<P> = points.iter().map(|p| p.map(f64::from)).collect();
                let line = stepped(&points, closed, 2.0);
                for (i, at) in line.iter().enumerate() {
                    let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
                    let n = side(unit(sub(b, a)));
                    let here = (0.0..w).contains(&at[0]) && (0.0..h).contains(&at[1]);
                    // Outlines under other shapes do not show, and need not fit.
                    let half = s.stroke.map_or(0.0, |s| f64::from(s.1) / 2.0);
                    let shows =
                        [-half, half].iter().any(|k| drawn.across(add(*at, mul(n, *k)), n) > 4.0);
                    if here && shows {
                        let met = edges.met(sub(*at, mul(n, reach)), n, reach * 2.0, clear);
                        let px = met.iter().map(|m| (m.0 - reach).abs()).reduce(f64::min);
                        all.push(Off { at: *at, layer, px });
                    }
                }
            }
        }
    }
    let of = |part: &[&Off]| -> Option<(f64, f64, P)> {
        let near: Vec<(f64, P)> = part.iter().filter_map(|o| Some((o.px?, o.at))).collect();
        let worst = near.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        Some((near.iter().map(|o| o.0).sum::<f64>() / near.len() as f64, worst.0, worst.1))
    };
    if all.is_empty() {
        return None;
    }
    let every: Vec<&Off> = all.iter().collect();
    let share = |n: usize| short(n as f64 / all.len() as f64 * 100.0, 0);
    let Some((mean, worst, at)) = of(&every) else {
        return Some(json!({ "no_edge_near_percent": 100, "looked_within_px": short(reach, 0) }));
    };
    let layers: serde_json::Map<String, Value> = doc
        .layers()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let own: Vec<&Off> = all.iter().filter(|o| o.layer == i).collect();
            Some((l.name.clone(), short(of(&own)?.0, 1)))
        })
        .take(20)
        .collect();
    Some(json!({
        "outlines_off_px": { "mean": short(mean, 2), "worst": short(worst, 1), "worst_at": at.map(|v| short(v, 0)) },
        "more_than_3_px_percent": share(all.iter().filter(|o| o.px.is_some_and(|p| p > 3.0)).count()),
        "no_edge_near_percent": share(all.iter().filter(|o| o.px.is_none()).count()),
        "mean_by_layer": layers,
    }))
}

/// A picture without see-through parts: faint is as good as strong here.
fn solid(mut p: Pic) -> Pic {
    p.px.iter_mut().filter(|c| c[3] > 0).for_each(|c| c[3] = 255);
    p
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_draw::Wanted;

    use super::*;
    use crate::files;

    /// The picture that is drawn after: a disc and a bar on a light ground.
    const THERE: &str = "canvas size=[240, 160] kind=vector
rect at=[0, 0] size=[240, 160] color=#ece7dc
circle center=[80, 80] radius=40 color=#7a3b2e
rect at=[150, 40] size=[50, 90] color=#2f6b66";

    fn drawn(lines: &str) -> DrawDoc {
        let there = DrawDoc::from_text(THERE, None).unwrap().frame(0, 1.0);
        let loader = Arc::new(move |_: &Wanted| Ok(vec![there.clone()]));
        let text = format!("canvas size=[240, 160] kind=vector\nreference file=there.png\n{lines}");
        DrawDoc::from_text(&text, Some(loader)).unwrap()
    }

    #[test]
    fn a_drawing_says_how_far_it_lies_from_its_reference() {
        let off = |lines: &str| {
            let a = seen(&drawn(lines), Look::default());
            let o = a.facts["against_reference"].clone();
            let n = |k: &str| o["outlines_off_px"][k].as_f64().unwrap();
            (n("mean"), n("worst"), o)
        };
        let right = "circle center=[80, 80] radius=40 stroke=#ffd400 width=2\nrect at=[150, 40] size=[50, 90] stroke=#ffd400 width=2";
        let (mean, worst, o) = off(right);
        assert!(mean < 0.2 && worst < 1.5, "{o}");
        assert_eq!(o["no_edge_near_percent"], 0, "{o}");
        // Three pixels too far right: nothing off at the top, three at the side.
        let (mean, worst, o) = off("circle center=[83, 80] radius=40 color=#7a3b2e");
        assert!((mean - 1.9).abs() < 0.3 && (worst - 3.0).abs() < 0.4, "{o}");
        let at = o["outlines_off_px"]["worst_at"].clone();
        assert!((at[1].as_f64().unwrap() - 80.0).abs() < 8.0, "{o}");
        // The part that is wrong is named; what lies on nothing is counted.
        let two = "layer_add name=disc\ncircle center=[80, 80] radius=40 color=#7a3b2e\nlayer_add name=bar\nrect at=[155, 40] size=[50, 90] color=#2f6b66";
        let (.., o) = off(two);
        assert!(o["mean_by_layer"]["disc"].as_f64().unwrap() < 0.3, "{o}");
        assert!(o["mean_by_layer"]["bar"].as_f64().unwrap() > 1.5, "{o}");
        let nothing = drawn("circle center=[215, 20] radius=6 color=#7a3b2e");
        assert_eq!(
            seen(&nothing, Look::default()).facts["against_reference"]["no_edge_near_percent"],
            100
        );
    }

    /// A drawing with parts shows rings exactly where its joints are.
    #[test]
    fn joints_are_shown_where_they_are() {
        let doc = DrawDoc::from_text(
            "canvas size=[100, 100] kind=vector
rect at=[45, 40] size=[10, 40] color=#3a5a9c
layer_add name=arm
rect at=[48, 42] size=[4, 24] color=#c98
part layer=arm joint=[50, 44] tip=[50, 66]
pose layer=arm turn=-90",
            None,
        )
        .unwrap();
        let a = seen(&doc, Look::default());
        let pic = &a.shown[0].pic;
        if let Some(dir) = std::env::var_os("BHIPPI_SHOW") {
            let to = std::path::Path::new(&dir).join("joints.png");
            std::fs::write(to, files::png(pic).unwrap()).unwrap();
        }
        // The arm points right: its tip lies 22 pixels beside the joint.
        let yellow = |x: f64, y: f64| {
            let at = [x * 9.0 + canvas::LEFT as f64, y * 9.0 + canvas::TOP as f64];
            pic.get(at[0] as i32, at[1] as i32)
                .is_some_and(|c| c[0] > 200 && c[1] > 160 && c[2] < 90)
        };
        assert!(yellow(72.0, 44.0) && yellow(60.0, 44.0) && !yellow(72.0, 50.0));
        assert!(a.shown[0].caption.contains("joints"));
        assert!(!a.facts.contains_key("against_reference"));
        // Without them for whoever wants to see the drawing.
        let a = seen(&doc, Look { bare: true, ..Look::default() });
        assert!(!a.shown[0].caption.contains("joints"));
        assert!(!a.shown[0].pic.px.iter().any(|c| c[0] > 200 && c[1] > 160 && c[2] < 90));
    }

    /// The same part of some frames beside each other: each shows its own
    /// frame, enlarged alike.
    #[test]
    fn some_frames_are_shown_beside_each_other() {
        let doc = DrawDoc::from_text(
            "canvas size=[1280, 720] kind=vector
layer_add name=ball
circle center=[600, 300] radius=20 color=#f00
part layer=ball joint=[600, 300]
frame_add count=9 copy=0
poses layer=ball by=[0, 0, 90, 0]
clip name=roll from=0 to=9 fps=10",
            None,
        )
        .unwrap();
        let of = |frames: &[usize]| {
            let a = several(&doc, frames, Some([560.0, 260.0, 160.0, 80.0]));
            (a.shown[0].caption.clone(), a.shown[0].pic.clone())
        };
        let (words, one) = of(&[0]);
        assert!(words.contains("1 of its 10 frames") && words.contains("x 560 to 720"), "{words}");
        let (_, pic) = of(&[0, 9]);
        assert!(pic.w <= LONGEST as usize && pic.h <= LONGEST as usize, "{} x {}", pic.w, pic.h);
        assert!(one.w >= pic.w / 2);
        if let Some(dir) = std::env::var_os("BHIPPI_SHOW") {
            let to = std::path::Path::new(&dir).join("several.png");
            std::fs::write(to, files::png(&pic).unwrap()).unwrap();
        }
        // Two tiles, one under the other: the ball at a quarter, then at 130 of 160.
        let tall = pic.h / 2;
        let red = |tile: usize| {
            let row = (tile * tall + tall / 2) * pic.w;
            let all: Vec<usize> = (0..pic.w)
                .filter(|x| pic.px[row + x][0] > 200 && pic.px[row + x][1] < 60)
                .collect();
            (all[0] + all[all.len() - 1]) as f64 / 2.0 / pic.w as f64
        };
        assert!(
            (red(0) - 0.25).abs() < 0.02 && (red(1) - 0.81).abs() < 0.02,
            "{} {}",
            red(0),
            red(1)
        );
    }

    /// Zoomed in, shapes are drawn anew and the rulers count the drawing.
    #[test]
    fn a_part_is_shown_sharp_and_where_the_rulers_say() {
        let doc = DrawDoc::from_text(
            "canvas size=[1000, 800] kind=vector\ncircle center=[500, 400] radius=6 color=#f00",
            None,
        )
        .unwrap();
        let look =
            Look { area: Some([480.0, 380.0, 40.0, 40.0]), grid: Some(10.0), ..Look::default() };
        let pic = &seen(&doc, look).shown[0].pic;
        let scale = 22.0;
        let red = |x: f64, y: f64| {
            let at = [
                (x - 480.0) * scale + canvas::LEFT as f64,
                (y - 380.0) * scale + canvas::TOP as f64,
            ];
            pic.get(at[0] as i32, at[1] as i32).is_some_and(|c| c[0] > 180 && c[1] < 90)
        };
        assert!(red(500.3, 400.3) && red(505.2, 400.3) && red(500.3, 394.8));
        assert!(!red(506.8, 400.3) && !red(504.8, 404.8), "the rim is round");
    }
}
