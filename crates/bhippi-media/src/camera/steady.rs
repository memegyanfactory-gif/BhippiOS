//! Taking the shaking out of a film: how the picture as a whole moved, evened
//! out or taken away, and each frame laid back by what is left over.

use bhippi_draw::Pic;
use serde_json::json;

use super::Shot;
use crate::args::Args;
use crate::canvas::{self, MUTED};
use crate::chart::{self, Plot};
use crate::film::{Film, seen_from};
use crate::geo::{P, far};
use crate::planes::shared;
use crate::point::{How, Pose};
use crate::tracks::{Points, agreed};
use crate::{Answer, Place, Problem, short};

fn shifted(by: P) -> Pose {
    Pose([[1.0, 0.0, by[0]], [0.0, 1.0, by[1]], [0.0, 0.0, 1.0]])
}

const SAME: Pose = Pose([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

/// The film is enlarged by so much at most, so that no empty edges show.
const LARGEST: f64 = 1.35;

/// How the picture as a whole lies in each frame, from the first one on; a
/// frame is measured against one long before it as long as enough of the same
/// points are seen, so that nothing adds up. Frames in which nothing can be
/// followed (a smear, a flash) lie between their neighbours; which ones those
/// are is said too.
fn gone(points: &Points, how: How) -> Option<(Vec<Pose>, Vec<usize>)> {
    let near = (points.size[0].max(points.size[1]) as f64 / 640.0).max(1.0);
    let mut out = vec![SAME];
    let mut key = 0usize;
    let mut lost: Vec<usize> = Vec::new();
    for i in 1..points.count {
        let step = |key: usize| {
            let pairs: Vec<(P, P)> =
                points.tracks.iter().filter_map(|t| Some((t.on(key)?, t.on(i)?))).collect();
            let found = agreed(&pairs, &vec![1.0; pairs.len()], how, near)?;
            Some((pairs.len(), found))
        };
        let good = |f: &(usize, crate::tracks::Agreed)| f.0 >= 40 && f.1.covers > 0.45;
        let mut now = step(key).filter(good);
        if now.is_none() {
            // The frame before it that shares most with it.
            let some = (0..i)
                .rev()
                .filter(|k| !lost.contains(k))
                .take(40)
                .filter_map(|k| Some((k, step(k)?)))
                .filter(|f| f.1.0 >= 8 && f.1.1.covers > 0.3);
            if let Some((k, f)) = some.max_by(|a, b| {
                (a.1.0 as f64 * a.1.1.covers).total_cmp(&(b.1.0 as f64 * b.1.1.covers))
            }) {
                (key, now) = (k, Some(f));
            }
        }
        let bridge = points.bridges.iter().find(|b| b.1 == i && !lost.contains(&b.0));
        match (now, bridge) {
            (Some((_, f)), _) => out.push(f.pose.of(&out[key])),
            (None, Some((from, _, by))) => {
                key = i;
                out.push(shifted(*by).of(&out[*from]));
            }
            (None, None) => {
                lost.push(i);
                out.push(out[i - 1]);
            }
        }
    }
    if lost.len() * 4 > points.count {
        return None;
    }
    // Lost ones: by the leap that seemed likeliest when it leads on to where
    // the next known one is; else between the two that are known.
    let mid = points.size.map(|v| (v as f64 - 1.0) / 2.0);
    let known = |k: &usize| !lost.contains(k);
    let mut i = 0;
    while i < points.count {
        if known(&i) {
            i += 1;
            continue;
        }
        let end = (i..points.count).find(known).unwrap_or(points.count);
        let near_one = |a: usize, b: usize| -> Option<Pose> {
            let pairs: Vec<(P, P)> =
                points.tracks.iter().filter_map(|t| Some((t.on(a)?, t.on(b)?))).collect();
            let found = agreed(&pairs, &vec![1.0; pairs.len()], how, near)
                .filter(|f| pairs.len() >= 8 && f.covers > 0.3)
                .map(|f| f.pose);
            found.or_else(|| points.leaps[b].map(shifted))
        };
        let mut way = vec![out[i - 1]];
        for k in i..=end.min(points.count - 1) {
            let Some(p) = near_one(k - 1, k) else { break };
            way.push(p.of(&way[way.len() - 1]));
        }
        let (a, whole) = (parts(&out[i - 1], mid), way.len() == end - i + 2);
        let b = if end < points.count { parts(&out[end], mid) } else { a };
        let miss: [f64; 4] = if whole {
            let w = parts(&way[way.len() - 1], mid);
            std::array::from_fn(|k| b[k] - w[k])
        } else {
            [f64::INFINITY; 4]
        };
        let good = miss[0].hypot(miss[1]) < 0.08 * mid[0].max(mid[1])
            || end == points.count && way.len() > end - i;
        for k in i..end {
            let t = (k + 1 - i) as f64 / (end + 1 - i) as f64;
            out[k] = if good {
                let w = parts(&way[k + 1 - i], mid);
                put_together(
                    std::array::from_fn(|n| {
                        w[n] + if end < points.count { t * miss[n] } else { 0.0 }
                    }),
                    mid,
                )
            } else {
                put_together(std::array::from_fn(|n| a[n] * (1.0 - t) + b[n] * t), mid)
            };
        }
        i = end;
    }
    Some((out, lost))
}

/// Where the middle goes, the turn and the size of a move.
fn parts(p: &Pose, mid: P) -> [f64; 4] {
    let (o, x) = (p.put(mid), p.put([mid[0] + 1.0, mid[1]]));
    let d = [x[0] - o[0], x[1] - o[1]];
    [o[0] - mid[0], o[1] - mid[1], d[1].atan2(d[0]), d[0].hypot(d[1]).ln()]
}

fn put_together([x, y, turn, size]: [f64; 4], mid: P) -> Pose {
    let (s, c) = (turn.sin() * size.exp(), turn.cos() * size.exp());
    Pose([
        [c, -s, mid[0] + x - c * mid[0] + s * mid[1]],
        [s, c, mid[1] + y - s * mid[0] - c * mid[1]],
        [0.0, 0.0, 1.0],
    ])
}

/// Evened by a bell curve; past the ends the way goes on as it went.
fn evened(v: &[f64], wide: f64) -> Vec<f64> {
    let n = v.len() as i64;
    let reach = (3.0 * wide).ceil() as i64;
    let at = |i: i64| -> f64 {
        if i < 0 {
            2.0 * v[0] - v[(-i).min(n - 1) as usize]
        } else if i >= n {
            2.0 * v[(n - 1) as usize] - v[(2 * (n - 1) - i).max(0) as usize]
        } else {
            v[i as usize]
        }
    };
    (0..n)
        .map(|i| {
            let (sum, all) = (-reach..=reach).fold((0.0, 0.0), |(s, a), k| {
                let w = (-0.5 * (k as f64 / wide).powi(2)).exp();
                (s + w * at(i + k), a + w)
            });
            sum / all
        })
        .collect()
}

/// How each frame lies against the first one when also the perspective is
/// taken away that a turning camera gives the picture's rims; only where that
/// brings the points clearly nearer to their places. `ways` is what is known
/// without it.
fn straightened(points: &Points, ways: &[Pose], lost: &[usize]) -> Vec<Pose> {
    let near = (points.size[0].max(points.size[1]) as f64 / 640.0).max(1.0);
    let back: Vec<Option<Pose>> = ways.iter().map(Pose::back).collect();
    // Where each point belongs: the middle of all places it is seen at.
    let home: Vec<Option<P>> = points
        .tracks
        .iter()
        .map(|t| {
            let all: Vec<P> = t
                .seen()
                .filter(|s| !lost.contains(&s.0))
                .filter_map(|(i, p, _)| Some(back[i].as_ref()?.put(p)))
                .collect();
            (all.len() >= 5).then(|| {
                std::array::from_fn(|k| {
                    let mut v: Vec<f64> = all.iter().map(|p| p[k]).collect();
                    let h = v.len() / 2;
                    *v.select_nth_unstable_by(h, f64::total_cmp).1
                })
            })
        })
        .collect();
    let mut out = ways.to_vec();
    let mut home = home;
    for _ in 0..3 {
        let found = shared(points.count, |i| {
            if lost.contains(&i) {
                return None;
            }
            let pairs: Vec<(P, P)> = points
                .tracks
                .iter()
                .zip(&home)
                .filter_map(|(t, h)| Some(((*h)?, t.on(i)?)))
                .collect();
            if pairs.len() < 40 {
                return None;
            }
            let flat = agreed(&pairs, &vec![1.0; pairs.len()], How::Flat, 1.5 * near)?;
            let off = |m: &Pose| {
                let mut v: Vec<f64> = pairs.iter().map(|(a, b)| far(m.put(*a), *b)).collect();
                let k = v.len() / 2;
                *v.select_nth_unstable_by(k, f64::total_cmp).1
            };
            (flat.covers > 0.45 && off(&flat.pose) < 0.8 * off(&ways[i])).then_some(flat.pose)
        });
        // Only when it holds for most frames: else the picture would jump
        // from one way of seeing it to the other.
        if found.iter().flatten().count() * 4 < 3 * (points.count - lost.len()) {
            return ways.to_vec();
        }
        for (o, f) in out.iter_mut().zip(found) {
            if let Some(f) = f {
                *o = f;
            }
        }
        let back: Vec<Option<Pose>> = out.iter().map(Pose::back).collect();
        for (h, t) in home.iter_mut().zip(&points.tracks).filter(|(h, _)| h.is_some()) {
            let all: Vec<P> = t
                .seen()
                .filter(|s| !lost.contains(&s.0))
                .filter_map(|(i, p, _)| Some(back[i].as_ref()?.put(p)))
                .collect();
            *h = Some(std::array::from_fn(|k| {
                all.iter().map(|p| p[k]).sum::<f64>() / all.len() as f64
            }));
        }
    }
    // The first frame stays as it is.
    let Some(first) = out[0].back() else { return ways.to_vec() };
    out.iter().map(|p| p.of(&first)).collect()
}

/// For each frame: where a pixel of the steadied picture lies in the old one.
pub(super) fn steadied(
    points: &Points,
    smooth: Option<f64>,
) -> Option<(Vec<Pose>, f64, Vec<usize>)> {
    let mid = points.size.map(|v| (v as f64 - 1.0) / 2.0);
    let (ways, lost) = gone(points, How::Size)?;
    let from: Vec<Pose> = match smooth {
        None => straightened(points, &ways, &lost),
        Some(wide) => {
            let mut all: Vec<[f64; 4]> = ways.iter().map(|p| parts(p, mid)).collect();
            // Turns past half a circle go on counting.
            for i in 1..all.len() {
                let d = all[i][2] - all[i - 1][2];
                all[i][2] -= (d / std::f64::consts::TAU).round() * std::f64::consts::TAU;
            }
            let calm: Vec<Vec<f64>> = (0..4)
                .map(|k| evened(&all.iter().map(|p| p[k]).collect::<Vec<_>>(), wide))
                .collect();
            all.iter()
                .enumerate()
                .map(|(i, p)| {
                    Some(
                        put_together(*p, mid).of(&put_together(
                            std::array::from_fn(|k| calm[k][i]),
                            mid,
                        )
                        .back()?),
                    )
                })
                .collect::<Option<Vec<_>>>()?
        }
    };
    // Enlarged so much that no edge comes into the picture.
    let [w, h] = points.size.map(|v| v as f64 - 1.0);
    let rim: Vec<P> = (0..=8)
        .flat_map(|k| {
            let t = f64::from(k) / 8.0;
            [[t * w, 0.0], [t * w, h], [0.0, t * h], [w, t * h]]
        })
        .collect();
    let small = |size: f64| {
        Pose([
            [1.0 / size, 0.0, mid[0] * (1.0 - 1.0 / size)],
            [0.0, 1.0 / size, mid[1] * (1.0 - 1.0 / size)],
            [0.0, 0.0, 1.0],
        ])
    };
    let fits = |size: f64| {
        from.iter().all(|p| {
            rim.iter().all(|r| {
                let q = p.of(&small(size)).put(*r);
                q[0] >= -0.5 && q[1] >= -0.5 && q[0] <= w + 0.5 && q[1] <= h + 0.5
            })
        })
    };
    let (mut lo, mut hi) = (1.0, LARGEST);
    if fits(1.0) {
        hi = 1.0;
    }
    while fits(hi) && hi - lo > 0.0005 {
        let size = 0.5 * (lo + hi);
        if fits(size) { hi = size } else { lo = size }
    }
    Some((from.iter().map(|p| p.of(&small(hi))).collect(), hi, lost))
}

/// How much the ground trembles: each point against the middle of where it was
/// just before and just after, in pixels.
fn trembles(points: &Points, from: Option<&[Pose]>) -> f64 {
    let mut all = Vec::new();
    let back: Option<Vec<Option<Pose>>> = from.map(|f| f.iter().map(Pose::back).collect());
    for t in &points.tracks {
        let at = |i: usize| -> Option<P> {
            let p = t.on(i)?;
            match &back {
                Some(b) => Some(b[i].as_ref()?.put(p)),
                None => Some(p),
            }
        };
        for i in t.from + 1..t.last() {
            if let (Some(a), Some(b), Some(c)) = (at(i - 1), at(i), at(i + 1)) {
                all.push(far(b, [0.5 * (a[0] + c[0]), 0.5 * (a[1] + c[1])]));
            }
        }
    }
    if all.is_empty() {
        return 0.0;
    }
    let k = all.len() / 2;
    *all.select_nth_unstable_by(k, f64::total_cmp).1
}

/// How far points wander from where they are first seen.
fn wanders(points: &Points, from: &[Pose]) -> [f64; 2] {
    let back: Vec<Option<Pose>> = from.iter().map(Pose::back).collect();
    let mut all: Vec<f64> = points
        .tracks
        .iter()
        .filter(|t| t.at.len() > 5)
        .flat_map(|t| {
            let first = back[t.from].as_ref().map(|b| b.put(t.at[0]));
            let back = &back;
            t.seen().filter_map(move |(i, p, _)| Some(far(back[i].as_ref()?.put(p), first?)))
        })
        .collect();
    all.sort_by(f64::total_cmp);
    if all.is_empty() { [0.0; 2] } else { [all[all.len() / 2], all[all.len() * 9 / 10]] }
}

pub(super) fn run(a: &Args, place: &Place, shot: &Shot) -> Result<Answer, Problem> {
    let f = &shot.frames;
    let still = a.text("steady") == Some("still");
    let seconds = a.within("seconds", 0.1, 5.0, 0.7)?;
    let wide = seconds * f.fps.unwrap_or(24.0) / 2.0;
    let found = steadied(&shot.points, (!still).then_some(wide));
    let (from, size, lost) = found.ok_or_else(|| {
        Problem::new(
            "not_found",
            "The movement of the picture could not be followed through all frames.",
            "Try a shorter part, or leave out what moves by itself (leave_out).",
        )
    })?;
    let mut out = Answer::default();
    let number = |i: usize| f.first + i;
    out.fact("frames", json!({ "from": f.first, "to": number(f.count - 1), "size": f.size }));
    if let Some(next) = shot.next {
        out.fact("next_shot_begins", json!(format!("frame {next}; only the shot before it was steadied. Ask again with from={next} for the next one.")));
    }
    out.fact("trembles_px", json!({ "before": short(trembles(&shot.points, None), 3), "after": short(trembles(&shot.points, Some(&from)) / size, 3), "about": "how much the ground jerks from frame to frame" }));
    if !lost.is_empty() {
        out.fact(
            "nothing_to_follow_in",
            json!(lost.iter().map(|i| number(*i)).collect::<Vec<_>>()),
        );
    }
    if still {
        let [usual, most] = wanders(&shot.points, &from);
        out.fact("stands_within_px", json!({ "usual": short(usual / size, 2), "nine_of_ten": short(most / size, 2), "about": "how far points of the ground wander from their place; much more than 1 means the camera moved through the scene, which steadying a flat picture cannot take away" }));
    }
    out.fact("enlarged", short(size, 4));
    if size >= LARGEST - 1e-6 {
        out.fact("edges", "The camera moves so far that the edges of some frames would be empty even when enlarged by 35 %; there the edge of the picture goes on. Use steady=smooth, fewer seconds, or a shorter part.");
    }
    out.show("Before and after: one upright and one level line of pixels through all frames, side by side in time. Steady things make straight lines", slices(shot, &from)?);
    out.show(
        "How the middle of the picture goes, before (blue) and after (orange), in pixels",
        ways(shot, &from),
    );
    if let Some(name) = a.text("out") {
        let mut film = Film::begin(place, name, a.flag("replace"), f, shot.video)?;
        for (i, from) in from.iter().enumerate() {
            film.add(&seen_from(&f.get(i)?, from))?;
        }
        out.fact("film", film.done()?);
    } else {
        out.fact("tip", "Nothing was written. Give out=NAME.mp4 for the steadied film with its sound, or a folder for PNG frames.");
    }
    Ok(out)
}

/// Lines of pixels through time, before and after.
fn slices(shot: &Shot, from: &[Pose]) -> Result<Pic, Problem> {
    let f = &shot.frames;
    let [w, h] = f.size;
    const TALL: usize = 230;
    let long = 470;
    let read = shared(f.count, |i| -> Result<[Vec<[u8; 4]>; 4], Problem> {
        let p = f.get(i)?;
        let at = |q: P| -> [u8; 4] {
            let (k, s) = crate::planes::corners(w, h, q[0] as f32, q[1] as f32);
            let c: [f32; 3] =
                std::array::from_fn(|c| (0..4).map(|n| f32::from(p.px[k[n]][c]) * s[n]).sum());
            [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]
        };
        // A part of the picture as tall as the slice, at its own size.
        let off = |all: usize| (all.saturating_sub(TALL) / 2) as f64;
        let up = |k: usize| [w as f64 * 0.5, off(h) + k as f64];
        let across = |k: usize| [off(w) + k as f64, h as f64 * 0.5];
        let line = |g: &dyn Fn(usize) -> P, m: Option<&Pose>| {
            (0..TALL).map(|k| at(m.map_or(g(k), |m| m.put(g(k))))).collect()
        };
        Ok([
            line(&up, None),
            line(&up, Some(&from[i])),
            line(&across, None),
            line(&across, Some(&from[i])),
        ])
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    let tiles: Vec<(String, Pic)> =
        ["before, upright line", "after", "before, level line", "after"]
            .iter()
            .enumerate()
            .map(|(which, name)| {
                let mut p = canvas::blank(long, TALL, canvas::GROUND);
                for x in 0..long {
                    let i = x * f.count / long;
                    (0..TALL).for_each(|y| p.px[y * long + x] = read[i][which][y]);
                }
                (name.to_string(), p)
            })
            .collect();
    Ok(canvas::sheet(&tiles, 2))
}

fn ways(shot: &Shot, from: &[Pose]) -> Pic {
    let f = &shot.frames;
    let mid = shot.middle();
    let before = gone(&shot.points, How::Size).unwrap_or_default().0;
    let (wide, tall) = (440i32, 130i32);
    let mut out = canvas::blank(2 * (wide as usize + 70), tall as usize + 62, canvas::GROUND);
    for (k, name) in ["to the right", "downward"].iter().enumerate() {
        let line = |p: &dyn Fn(usize) -> Option<Pose>| -> Vec<[f64; 2]> {
            (0..f.count)
                .filter_map(|i| Some([(f.first + i) as f64, p(i)?.put(mid)[k] - mid[k]]))
                .collect()
        };
        // Where a place of the first frame lies, before and after.
        let old = line(&|i| before.get(i).copied());
        let new = line(&|i| Some(from.get(i)?.back()?.of(before.get(i)?)));
        let shift = new.first().map_or(0.0, |p| p[1]);
        let new: Vec<[f64; 2]> = new.iter().map(|p| [p[0], p[1] - shift]).collect();
        let (lo, hi) =
            old.iter().chain(&new).fold((-1.0f64, 1.0f64), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let plot = Plot {
            at: [chart::BESIDE + k as i32 * (wide + 70), chart::ABOVE + 6, wide, tall],
            x: [f.first as f64, (f.first + f.count - 1) as f64],
            y: [lo - 0.05 * (hi - lo), hi + 0.05 * (hi - lo)],
            kind: Default::default(),
        };
        plot.frame(&mut out, name, true);
        plot.line(&mut out, &old, 1.4, chart::BLUE);
        plot.line(&mut out, &new, 1.8, chart::ORANGE);
    }
    let low = out.h as f32 - 6.0;
    canvas::text(&mut out, [(wide + 70) as f32 - 100.0, low], 12.5, "frames", MUTED);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::Track;

    #[test]
    fn shaking_goes_and_the_way_stays() {
        // A slow pan that shakes: the ground's points as they were followed.
        let mid = [319.5, 179.5];
        let shake = |i: usize| -> [f64; 4] {
            let t = i as f64;
            let jerk = |a: f64| 5.0 * ((t * a).sin() + (t * a * 2.7 + 1.0).sin());
            [1.5 * t + jerk(1.9), jerk(2.3), 0.004 * (t * 2.1).sin(), 0.003 * (t * 1.7).cos()]
        };
        let count = 60;
        let ways: Vec<Pose> = (0..count).map(|i| put_together(shake(i), mid)).collect();
        let tracks = (0..200)
            .map(|k| {
                let p = [f64::from(k % 20) * 32.0, f64::from(k / 20) * 36.0];
                Track {
                    from: 0,
                    at: ways.iter().map(|w| w.put(p)).collect(),
                    off: vec![0.05; count],
                }
            })
            .collect();
        let points = Points {
            count,
            size: [640, 360],
            tracks,
            leaps: vec![None; count],
            bridges: Vec::new(),
        };
        let (still, _, _) = steadied(&points, None).unwrap();
        assert!(wanders(&points, &still)[1] < 0.02);
        let (calm, size, _) = steadied(&points, Some(6.0)).unwrap();
        let (before, after) = (trembles(&points, None), trembles(&points, Some(&calm)));
        assert!(before > 3.0 && after < 0.08 * before, "{before} -> {after}");
        assert!(size > 1.0 && size < 1.2, "{size}");
        // The slow pan itself is still there.
        let back = calm[count - 1].back().unwrap().of(&ways[count - 1]);
        let gone = parts(&back, mid)[0] - parts(&calm[0].back().unwrap().of(&ways[0]), mid)[0];
        assert!((gone / size - 1.5 * 59.0).abs() < 12.0, "{gone}");
    }
}
