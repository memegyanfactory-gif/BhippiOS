//! Pictures as numbers (engine plan §6.4, §6.6): what an agent needs to
//! know about a render without trusting its own eyes. [`check`] finds the
//! faults agents were seen to miss or find late (nothing drawn, too dark,
//! burnt out, the subject cut off by the frame, missing-texture pink);
//! [`compare`] puts a reference beside a render, panel by panel for
//! turnaround sheets, and says how far apart shape and colour are and where.
//!
//! Plain image maths on any PNG or JPEG, whatever program made it. No GPU.

use image::{GrayImage, Luma, Rgba, RgbaImage, imageops};
use serde::Serialize;

/// A colour counts as background when no channel is further than this from
/// the background colour (0–255).
const BACKGROUND_TOLERANCE: i32 = 24;
/// Side of the square both subjects are scaled into before comparing.
const CANVAS: u32 = 128;

/// One fault in a picture, with what to do about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub code: &'static str,
    pub message: String,
    pub fix: &'static str,
}

/// Where the subject sits, as shares of the picture (0–1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Subject {
    /// Share of the picture's pixels that belong to the subject.
    pub coverage: f32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Width over height of the subject's box.
    pub aspect: f32,
    /// Edges of the frame the subject runs into.
    pub touches: Vec<&'static str>,
}

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub width: u32,
    pub height: u32,
    /// Mean brightness 0–1 (of the subject when there is one, else of everything).
    pub brightness: f32,
    /// Share of those pixels that are nearly black.
    pub dark: f32,
    /// Share of those pixels that are nearly white.
    pub burnt: f32,
    /// Spread of brightness (standard deviation, 0–1).
    pub contrast: f32,
    /// The backdrop's mean colour, when the picture has a studio backdrop.
    pub background: Option<[u8; 3]>,
    pub subject: Option<Subject>,
    pub problems: Vec<Problem>,
}

fn luma(p: &Rgba<u8>) -> f32 {
    (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0
}

/// What is behind the subject: nothing (a transparent picture), or a studio
/// backdrop. Real backdrops are not one colour: they fade from top to
/// bottom and often end in a floor strip, so the backdrop is kept as the
/// colour at the left and right end of every row, blended across the row.
enum Backdrop {
    Clear,
    Rows(Vec<([f32; 3], [f32; 3])>),
}

impl Backdrop {
    fn at(&self, x: u32, y: u32, width: u32) -> Rgba<u8> {
        match self {
            Backdrop::Clear => Rgba([0, 0, 0, 0]),
            Backdrop::Rows(rows) => {
                let (l, r) = rows[y as usize];
                let t = if width > 1 { x as f32 / (width - 1) as f32 } else { 0.0 };
                Rgba([
                    (l[0] + (r[0] - l[0]) * t) as u8,
                    (l[1] + (r[1] - l[1]) * t) as u8,
                    (l[2] + (r[2] - l[2]) * t) as u8,
                    255,
                ])
            }
        }
    }

    /// The backdrop's mean colour; `None` when it is transparent.
    fn colour(&self) -> Option<[u8; 3]> {
        let Backdrop::Rows(rows) = self else { return None };
        let n = (rows.len() * 2).max(1) as f32;
        let mut sum = [0f32; 3];
        for (l, r) in rows {
            for c in 0..3 {
                sum[c] += l[c] + r[c];
            }
        }
        Some([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8])
    }
}

fn median(values: &mut [u8]) -> u8 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn near(a: &[f32; 3], b: &[f32; 3]) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() <= BACKGROUND_TOLERANCE as f32)
}

/// The backdrop, when the picture has one: at least 85 % of the frame's
/// border must fit it. `None` for a picture that fills its frame (a scene,
/// a photo).
fn background(img: &RgbaImage) -> Option<Backdrop> {
    let (w, h) = img.dimensions();
    if w < 4 || h < 4 {
        return None;
    }
    let band = (w.min(h) / 50).max(1);
    let on_border = |x: u32, y: u32| x < band || y < band || x >= w - band || y >= h - band;
    let border: Vec<(u32, u32)> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| on_border(x, y))
        .collect();
    let clear = border.iter().filter(|&&(x, y)| img.get_pixel(x, y)[3] < 8).count();
    if clear * 100 >= border.len() * 85 {
        return Some(Backdrop::Clear);
    }
    // The colour at each end of every row (median across the band).
    let end = |y: u32, from: u32| -> [f32; 3] {
        let mut out = [0f32; 3];
        for (c, o) in out.iter_mut().enumerate() {
            let mut v: Vec<u8> = (from..from + band).map(|x| img.get_pixel(x, y)[c]).collect();
            *o = median(&mut v) as f32;
        }
        out
    };
    let raw: Vec<([f32; 3], [f32; 3])> = (0..h).map(|y| (end(y, 0), end(y, w - band))).collect();
    // A subject that leaves the frame at one side must not become backdrop:
    // each side is smoothed over a tall window, which drops such a stretch.
    // A band of one colour right across the frame (a floor strip) is kept.
    let window = (h as usize / 8).max(1);
    let smooth = |right: bool, y: usize| -> [f32; 3] {
        let (from, to) = (y.saturating_sub(window), (y + window + 1).min(raw.len()));
        let mut out = [0f32; 3];
        for (c, o) in out.iter_mut().enumerate() {
            let mut v: Vec<u8> =
                raw[from..to].iter().map(|r| if right { r.1[c] } else { r.0[c] } as u8).collect();
            *o = median(&mut v) as f32;
        }
        out
    };
    let rows: Vec<([f32; 3], [f32; 3])> = raw
        .iter()
        .enumerate()
        .map(|(y, (l, r))| if near(l, r) { (*l, *r) } else { (smooth(false, y), smooth(true, y)) })
        .collect();
    let backdrop = Backdrop::Rows(rows);
    let same = border
        .iter()
        .filter(|&&(x, y)| !differs(img.get_pixel(x, y), &backdrop.at(x, y, w)))
        .count();
    (same * 100 >= border.len() * 85).then_some(backdrop)
}

/// Whether a pixel is not background.
fn differs(p: &Rgba<u8>, bg: &Rgba<u8>) -> bool {
    if bg[3] == 0 {
        return p[3] >= 8;
    }
    if p[3] < 8 {
        return false;
    }
    (0..3).any(|c| (p[c] as i32 - bg[c] as i32).abs() > BACKGROUND_TOLERANCE)
}

/// The subject's pixels (255) against the backdrop.
fn mask(img: &RgbaImage, bg: &Backdrop) -> GrayImage {
    let w = img.width();
    GrayImage::from_fn(w, img.height(), |x, y| {
        Luma([if differs(img.get_pixel(x, y), &bg.at(x, y, w)) { 255 } else { 0 }])
    })
}

/// The box around the mask's pixels: (x0, y0, x1, y1), ends exclusive.
fn bounds(mask: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in mask.enumerate_pixels() {
        if p[0] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

fn subject(mask: &GrayImage) -> Option<Subject> {
    let (w, h) = mask.dimensions();
    let (x0, y0, x1, y1) = bounds(mask)?;
    let filled = mask.pixels().filter(|p| p[0] > 0).count();
    // An edge is "touched" when the subject covers over 1 % of it: a stray
    // pixel of noise does not count.
    let on = |pixels: &mut dyn Iterator<Item = (u32, u32)>, len: u32| {
        pixels.filter(|&(x, y)| mask.get_pixel(x, y)[0] > 0).count() as u32 * 100 > len
    };
    let mut touches = Vec::new();
    if on(&mut (0..h).map(|y| (0, y)), h) {
        touches.push("left");
    }
    if on(&mut (0..w).map(|x| (x, 0)), w) {
        touches.push("top");
    }
    if on(&mut (0..h).map(|y| (w - 1, y)), h) {
        touches.push("right");
    }
    if on(&mut (0..w).map(|x| (x, h - 1)), w) {
        touches.push("bottom");
    }
    Some(Subject {
        coverage: filled as f32 / (w * h) as f32,
        left: x0 as f32 / w as f32,
        top: y0 as f32 / h as f32,
        right: x1 as f32 / w as f32,
        bottom: y1 as f32 / h as f32,
        aspect: (x1 - x0) as f32 / (y1 - y0) as f32,
        touches,
    })
}

/// Looks at one picture for the faults a render can have.
pub fn check(img: &RgbaImage) -> Check {
    let (w, h) = img.dimensions();
    let bg = background(img);
    let mask = bg.as_ref().map(|bg| mask(img, bg));
    let subject = mask.as_ref().and_then(subject);
    // Light is judged on the subject when we can tell it from the
    // background (a white backdrop is not a burnt-out render).
    let judged: Vec<f32> = match (&mask, &subject) {
        (Some(m), Some(_)) => img
            .enumerate_pixels()
            .filter(|(x, y, _)| m.get_pixel(*x, *y)[0] > 0)
            .map(|(_, _, p)| luma(p))
            .collect(),
        _ => img.pixels().map(luma).collect(),
    };
    let n = judged.len().max(1) as f32;
    let brightness = judged.iter().sum::<f32>() / n;
    let dark = judged.iter().filter(|l| **l < 0.04).count() as f32 / n;
    let burnt = judged.iter().filter(|l| **l > 0.97).count() as f32 / n;
    let contrast = (judged.iter().map(|l| (l - brightness).powi(2)).sum::<f32>() / n).sqrt();
    let pink = img.pixels().filter(|p| p[3] >= 8 && p[0] > 200 && p[1] < 70 && p[2] > 200).count()
        as f32
        / (w * h).max(1) as f32;

    let mut problems = Vec::new();
    let mut add = |code, message: String, fix| problems.push(Problem { code, message, fix });
    let empty = bg.is_some() && subject.as_ref().is_none_or(|s| s.coverage < 0.002);
    // A frame that is one near-black colour: unlit as likely as empty.
    let backdrop = bg.as_ref().and_then(Backdrop::colour).map(|c| Rgba([c[0], c[1], c[2], 255]));
    let black = empty && backdrop.as_ref().is_some_and(|b| luma(b) < 0.08);
    if black {
        add(
            "too_dark",
            "The picture is black: no light reaches the camera, or nothing was drawn.".into(),
            "Add or raise the light and the exposure; check the objects are in the camera's view.",
        );
    } else if empty {
        add(
            "nothing_drawn",
            "The picture is only its background: nothing was drawn.".into(),
            "Check that the objects are visible to the render, inside the camera's view and not hidden or on another layer.",
        );
    } else {
        if brightness < 0.08 || dark > 0.85 {
            add(
                "too_dark",
                format!(
                    "Too dark to judge: mean brightness {:.0} %, {:.0} % nearly black.",
                    brightness * 100.0,
                    dark * 100.0
                ),
                "Raise the light or the exposure, or remove what blocks the light.",
            );
        }
        if burnt > 0.4 {
            add(
                "burnt_out",
                format!("{:.0} % of the subject is pure white: detail is lost.", burnt * 100.0),
                "Lower the light or the exposure.",
            );
        }
        if contrast < 0.02 {
            add(
                "flat",
                "Almost one brightness everywhere: no shading can be seen.".into(),
                "Add a key light from the side, or check that materials and normals are applied.",
            );
        }
        if pink > 0.005 {
            add(
                "missing_texture",
                format!("{:.1} % of the picture is the pink of a missing texture.", pink * 100.0),
                "Find the image files the materials point to and fix their paths.",
            );
        }
    }
    if let (Some(s), false) = (&subject, empty) {
        if !s.touches.is_empty() {
            add(
                "cut_off",
                format!("The subject runs out of the frame at the {}.", s.touches.join(", ")),
                "Move the camera back or re-frame so the whole subject has a margin.",
            );
        }
        if s.coverage < 0.03 && s.touches.is_empty() {
            add(
                "too_small",
                format!("The subject fills only {:.1} % of the picture.", s.coverage * 100.0),
                "Move the camera closer or use a longer lens.",
            );
        }
        if let Some(bg) = &backdrop
            && (brightness - luma(bg)).abs() < 0.15
            && contrast < 0.08
        {
            add(
                "blends_into_background",
                "The subject is nearly as bright as the background and is hard to read.".into(),
                "Use a backdrop that contrasts with the subject, or add a rim light.",
            );
        }
    }
    Check {
        width: w,
        height: h,
        brightness,
        dark,
        burnt,
        contrast,
        background: bg.as_ref().and_then(Backdrop::colour),
        subject,
        problems,
    }
}

/// One horizontal band of a compared panel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Band {
    /// "top", "upper middle", "lower middle" or "bottom".
    pub part: &'static str,
    /// Overlap of the two outlines here, 0–1 (1 = the same outline).
    pub shape: f32,
    /// Colour difference where both have something, 0–1 (0 = the same).
    pub colour: f32,
}

/// One panel (one view) of a comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Panel {
    pub panel: u32,
    /// `outline`: both subjects were cut from plain backgrounds, scaled to
    /// the same height and compared. `whole_picture`: a background was not
    /// plain, so the frames were compared as they are.
    pub method: &'static str,
    /// 0–100 from outline overlap (60 %) and colour (40 %), where the
    /// agreement any two figures have counts as 0. It measures silhouette
    /// and flat colour only: faces, folds and fine detail are for eyes.
    pub score: f32,
    pub shape: f32,
    pub colour: f32,
    /// Width over height of each subject (outline method).
    pub reference_aspect: Option<f32>,
    pub render_aspect: Option<f32>,
    pub bands: Vec<Band>,
    /// The band that differs most.
    pub worst: &'static str,
}

/// What [`compare`] found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub score: f32,
    pub panels: Vec<Panel>,
    /// Faults of the render itself, per panel, from [`check`].
    pub render_problems: Vec<Problem>,
}

const PARTS: [&str; 4] = ["top", "upper middle", "lower middle", "bottom"];

/// The subject cut out, scaled to the canvas height and centred.
fn normalised(img: &RgbaImage, bg: &Backdrop) -> Option<(RgbaImage, GrayImage, f32)> {
    let m = mask(img, bg);
    let (x0, y0, x1, y1) = bounds(&m)?;
    let (bw, bh) = (x1 - x0, y1 - y0);
    let new_w = ((bw as f32 * CANVAS as f32 / bh as f32).round() as u32).max(1);
    let colour = imageops::resize(
        &imageops::crop_imm(img, x0, y0, bw, bh).to_image(),
        new_w,
        CANVAS,
        imageops::FilterType::Triangle,
    );
    let shape = imageops::resize(
        &imageops::crop_imm(&m, x0, y0, bw, bh).to_image(),
        new_w,
        CANVAS,
        imageops::FilterType::Nearest,
    );
    let offset = (CANVAS as i64 - new_w as i64) / 2;
    let mut out_colour = RgbaImage::new(CANVAS, CANVAS);
    let mut out_shape = GrayImage::new(CANVAS, CANVAS);
    for y in 0..CANVAS {
        for x in 0..CANVAS {
            let sx = x as i64 - offset;
            if sx >= 0 && (sx as u32) < new_w {
                out_colour.put_pixel(x, y, *colour.get_pixel(sx as u32, y));
                out_shape.put_pixel(x, y, *shape.get_pixel(sx as u32, y));
            }
        }
    }
    Some((out_colour, out_shape, bw as f32 / bh as f32))
}

fn colour_distance(a: &Rgba<u8>, b: &Rgba<u8>) -> f32 {
    (0..3).map(|c| (a[c] as f32 - b[c] as f32).abs()).sum::<f32>() / (3.0 * 255.0)
}

fn panel(index: u32, reference: &RgbaImage, render: &RgbaImage) -> Panel {
    let cut = |img: &RgbaImage| background(img).and_then(|bg| normalised(img, &bg));
    let (method, a, b) = match (cut(reference), cut(render)) {
        (Some(a), Some(b)) => ("outline", a, b),
        _ => {
            // No plain background to cut from: compare the frames as they are.
            let whole = |img: &RgbaImage| {
                (
                    imageops::resize(img, CANVAS, CANVAS, imageops::FilterType::Triangle),
                    GrayImage::from_pixel(CANVAS, CANVAS, Luma([255])),
                    img.width() as f32 / img.height() as f32,
                )
            };
            ("whole_picture", whole(reference), whole(render))
        }
    };
    let mut bands = Vec::new();
    let (mut both_all, mut either_all, mut colour_all) = (0u32, 0u32, 0f32);
    for (i, part) in PARTS.iter().enumerate() {
        let (mut both, mut either, mut colour) = (0u32, 0u32, 0f32);
        let rows = CANVAS / PARTS.len() as u32;
        for y in i as u32 * rows..(i as u32 + 1) * rows {
            for x in 0..CANVAS {
                let (ia, ib) = (a.1.get_pixel(x, y)[0] > 0, b.1.get_pixel(x, y)[0] > 0);
                if ia || ib {
                    either += 1;
                }
                if ia && ib {
                    both += 1;
                    colour += colour_distance(a.0.get_pixel(x, y), b.0.get_pixel(x, y));
                }
            }
        }
        both_all += both;
        either_all += either;
        colour_all += colour;
        bands.push(Band {
            part,
            // A band where neither has anything agrees.
            shape: if either == 0 { 1.0 } else { both as f32 / either as f32 },
            colour: if both == 0 {
                if either == 0 { 0.0 } else { 1.0 }
            } else {
                colour / both as f32
            },
        });
    }
    let shape = if either_all == 0 { 1.0 } else { both_all as f32 / either_all as f32 };
    let colour = if both_all == 0 { 1.0 } else { colour_all / both_all as f32 };
    // Calibrated on the owner's sheets of 2026-12-13 (engine plan §6.6): two
    // different standing figures already overlap about half and differ by a
    // fifth in colour, so that much agreement is worth nothing.
    let rate = |shape: f32, colour: f32| {
        let shape = ((shape - 0.4) / 0.6).clamp(0.0, 1.0);
        let colour = (1.0 - colour / 0.25).clamp(0.0, 1.0);
        100.0 * (0.6 * shape + 0.4 * colour)
    };
    let worst = bands
        .iter()
        .min_by(|x, y| rate(x.shape, x.colour).total_cmp(&rate(y.shape, y.colour)))
        .map_or(PARTS[0], |b| b.part);
    let outline = method == "outline";
    Panel {
        panel: index,
        method,
        score: rate(shape, colour),
        shape,
        colour,
        reference_aspect: outline.then_some(a.2),
        render_aspect: outline.then_some(b.2),
        bands,
        worst,
    }
}

/// Splits a picture into `n` equal columns (the views of a turnaround sheet).
fn columns(img: &RgbaImage, n: u32) -> Vec<RgbaImage> {
    let w = img.width() / n;
    (0..n).map(|i| imageops::crop_imm(img, i * w, 0, w.max(1), img.height()).to_image()).collect()
}

/// Compares a render with its reference, column by column when both are
/// sheets of `panels` views in the same order.
pub fn compare(reference: &RgbaImage, render: &RgbaImage, panels: u32) -> Comparison {
    let n = panels.clamp(1, 12).min(reference.width()).min(render.width()).max(1);
    let (refs, rends) = (columns(reference, n), columns(render, n));
    let mut out = Vec::new();
    let mut render_problems = Vec::new();
    for (i, (a, b)) in refs.iter().zip(&rends).enumerate() {
        out.push(panel(i as u32 + 1, a, b));
        for mut p in check(b).problems {
            if n > 1 {
                p.message = format!("Panel {}: {}", i + 1, p.message);
            }
            render_problems.push(p);
        }
    }
    let score = out.iter().map(|p| p.score).sum::<f32>() / out.len().max(1) as f32;
    Comparison { score, panels: out, render_problems }
}

/// The reference (left) and the render (right) at the same height on one
/// sheet, for the user and for agents that see images. `max_height` keeps
/// it a size a model can read.
pub fn side_by_side(reference: &RgbaImage, render: &RgbaImage, max_height: u32) -> RgbaImage {
    const GAP: u32 = 8;
    let h = reference.height().max(render.height()).clamp(1, max_height.max(1));
    let fit = |img: &RgbaImage| {
        let w = ((img.width() as u64 * h as u64) / img.height().max(1) as u64).max(1) as u32;
        imageops::resize(img, w, h, imageops::FilterType::Triangle)
    };
    let (a, b) = (fit(reference), fit(render));
    let mut sheet = RgbaImage::from_pixel(a.width() + GAP + b.width(), h, Rgba([96, 96, 96, 255]));
    imageops::overlay(&mut sheet, &a, 0, 0);
    imageops::overlay(&mut sheet, &b, (a.width() + GAP) as i64, 0);
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

    fn canvas(w: u32, h: u32, bg: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(w, h, bg)
    }

    fn rect(img: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, c: Rgba<u8>) {
        for y in y0..y1 {
            for x in x0..x1 {
                img.put_pixel(x, y, c);
            }
        }
    }

    /// A shaded figure: a head and a body, darker to the right.
    fn figure(bg: Rgba<u8>, body: [u8; 3]) -> RgbaImage {
        let mut img = canvas(200, 300, bg);
        for y in 40..260 {
            let (x0, x1) = if y < 100 { (80, 120) } else { (60, 140) };
            for x in x0..x1 {
                let shade = 1.0 - (x - 60) as f32 / 160.0;
                let c = body.map(|v| (v as f32 * shade) as u8);
                img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
            }
        }
        img
    }

    fn codes(c: &Check) -> Vec<&'static str> {
        c.problems.iter().map(|p| p.code).collect()
    }

    #[test]
    fn a_good_render_has_no_problems_and_a_measured_subject() {
        let c = check(&figure(WHITE, [200, 120, 80]));
        assert_eq!(codes(&c), Vec::<&str>::new());
        assert_eq!(c.background, Some([255, 255, 255]));
        let s = c.subject.unwrap();
        assert!((s.top - 40.0 / 300.0).abs() < 0.01 && (s.bottom - 260.0 / 300.0).abs() < 0.01);
        assert!((s.left - 0.3).abs() < 0.01 && (s.right - 0.7).abs() < 0.01);
        assert!(s.touches.is_empty());
    }

    /// C19: a studio backdrop that fades from top to bottom is a backdrop.
    #[test]
    fn a_good_render_on_a_graded_backdrop_has_no_problems() {
        let key = Rgba([1, 2, 3, 255]);
        let mut img = figure(key, [230, 150, 110]);
        let h = img.height();
        for (_, y, p) in img.enumerate_pixels_mut() {
            if *p == key {
                let v = (110 - y * 60 / h) as u8;
                *p = Rgba([v, v, v + 4, 255]);
            }
        }
        let c = check(&img);
        assert_eq!(codes(&c), Vec::<&str>::new());
        let s = c.subject.unwrap();
        assert!((s.top - 40.0 / 300.0).abs() < 0.02 && (s.left - 0.3).abs() < 0.02, "{s:?}");
    }

    #[test]
    fn an_empty_render_is_reported_as_nothing_drawn_only() {
        assert_eq!(codes(&check(&canvas(64, 64, Rgba([40, 40, 40, 255])))), ["nothing_drawn"]);
        assert_eq!(codes(&check(&canvas(64, 64, Rgba([0, 0, 0, 0])))), ["nothing_drawn"]);
    }

    #[test]
    fn a_dark_scene_is_too_dark_and_a_white_backdrop_is_not_burnt() {
        // A scene that fills the frame (no plain border), nearly black.
        let mut dark = canvas(64, 64, Rgba([0, 0, 0, 255]));
        for (x, y, p) in dark.enumerate_pixels_mut() {
            *p = Rgba([((x * 7 + y * 3) % 12) as u8, ((x + y) % 9) as u8, (x % 5) as u8, 255]);
        }
        assert!(codes(&check(&dark)).contains(&"too_dark"));
        // White backdrop, well-lit subject: the backdrop is not counted.
        assert!(!codes(&check(&figure(WHITE, [200, 120, 80]))).contains(&"burnt_out"));
        // The subject itself pure white on grey is burnt out.
        let mut burnt = canvas(100, 100, Rgba([90, 90, 90, 255]));
        rect(&mut burnt, 30, 30, 70, 70, WHITE);
        assert!(codes(&check(&burnt)).contains(&"burnt_out"));
    }

    #[test]
    fn a_subject_leaving_the_frame_is_cut_off_with_the_edge_named() {
        let mut img = canvas(100, 100, WHITE);
        for y in 0..60 {
            for x in 30..70 {
                img.put_pixel(x, y, Rgba([(x * 3) as u8, 60, (y * 4) as u8, 255]));
            }
        }
        let c = check(&img);
        let cut = c.problems.iter().find(|p| p.code == "cut_off").expect("cut_off");
        assert!(cut.message.contains("top"), "{}", cut.message);
        assert_eq!(c.subject.unwrap().touches, ["top"]);
    }

    #[test]
    fn small_subjects_missing_textures_and_pale_on_pale_are_named() {
        let mut small = canvas(200, 200, WHITE);
        for y in 95..105 {
            for x in 95..105 {
                small.put_pixel(x, y, Rgba([(x * 2) as u8, 30, (y * 2) as u8, 255]));
            }
        }
        assert!(codes(&check(&small)).contains(&"too_small"));

        let mut pink = figure(WHITE, [200, 120, 80]);
        rect(&mut pink, 70, 150, 130, 200, Rgba([255, 0, 255, 255]));
        assert!(codes(&check(&pink)).contains(&"missing_texture"));

        // Silver hair on a pale backdrop: readable only just.
        let mut pale = canvas(100, 100, Rgba([235, 235, 235, 255]));
        rect(&mut pale, 30, 30, 70, 70, Rgba([200, 200, 205, 255]));
        assert!(codes(&check(&pale)).contains(&"blends_into_background"));
    }

    #[test]
    fn the_same_figure_scores_100_whatever_its_framing_and_backdrop() {
        let a = figure(WHITE, [200, 120, 80]);
        // The same figure, smaller in a larger frame, on another backdrop.
        let small = imageops::resize(&a, 100, 150, imageops::FilterType::Nearest);
        let mut b = canvas(400, 300, Rgba([20, 40, 90, 255]));
        for (x, y, p) in small.enumerate_pixels() {
            if *p != WHITE {
                b.put_pixel(x + 200, y + 100, *p);
            }
        }
        let c = compare(&a, &b, 1);
        assert_eq!(c.panels[0].method, "outline");
        assert!(c.score > 95.0, "score {}", c.score);
        assert!(c.render_problems.is_empty(), "{:?}", c.render_problems);
    }

    #[test]
    fn a_different_shape_or_colour_scores_lower_and_the_worst_part_is_named() {
        let reference = figure(WHITE, [200, 120, 80]);
        let same = compare(&reference, &reference, 1).score;
        let recoloured = compare(&reference, &figure(WHITE, [40, 90, 220]), 1);
        assert!(recoloured.panels[0].shape > 0.99);
        assert!(recoloured.score < same - 5.0, "{} vs {same}", recoloured.score);

        // The render is missing its head: the top band is the worst.
        let mut headless = figure(WHITE, [200, 120, 80]);
        rect(&mut headless, 80, 40, 120, 100, WHITE);
        // Keep the same height by leaving one row of the head.
        rect(&mut headless, 80, 40, 120, 41, Rgba([200, 120, 80, 255]));
        let c = compare(&reference, &headless, 1);
        assert_eq!(c.panels[0].worst, "top");
        assert!(c.score < same - 3.0, "{} vs {same}", c.score);
    }

    #[test]
    fn sheets_are_compared_view_by_view() {
        // Three views side by side; only the middle one differs.
        let sheet = |middle: [u8; 3]| {
            let mut s = canvas(600, 300, WHITE);
            for (i, body) in [[200, 120, 80], middle, [200, 120, 80]].into_iter().enumerate() {
                imageops::overlay(&mut s, &figure(WHITE, body), i as i64 * 200, 0);
            }
            s
        };
        let c = compare(&sheet([200, 120, 80]), &sheet([30, 200, 60]), 3);
        assert_eq!(c.panels.len(), 3);
        assert!(c.panels[0].score > 99.0 && c.panels[2].score > 99.0);
        assert!(c.panels[1].score < 95.0, "{}", c.panels[1].score);
    }

    #[test]
    fn full_frame_pictures_fall_back_to_the_whole_picture() {
        let noise = |seed: u32| {
            RgbaImage::from_fn(64, 64, |x, y| {
                let v = (x * 31 + y * 17 + seed * 101) % 255;
                Rgba([v as u8, (v * 3 % 255) as u8, (v * 7 % 255) as u8, 255])
            })
        };
        let c = compare(&noise(1), &noise(1), 1);
        assert_eq!(c.panels[0].method, "whole_picture");
        assert!(c.score > 99.0);
        assert!(compare(&noise(1), &noise(2), 1).score < 99.0);
    }

    #[test]
    fn the_sheet_holds_both_pictures_at_one_height() {
        let s = side_by_side(&canvas(200, 400, WHITE), &canvas(300, 300, WHITE), 200);
        assert_eq!(s.height(), 200);
        assert_eq!(s.width(), 100 + 8 + 200);
    }
}
