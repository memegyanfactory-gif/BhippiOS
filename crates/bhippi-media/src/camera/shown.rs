//! What a worked out camera looks like: a grid, boxes and pictures laid into
//! the film, and the scene from above and from the side.

use bhippi_draw::Pic;
use bhippi_draw::pic::Colour;

use super::{Laid, Shot, World};
use crate::Problem;
use crate::canvas::{self, CYAN, MUTED, TEXT, YELLOW};
use crate::chart::{self, Plot};
use crate::clip::small;
use crate::geo::P;
use crate::space::{M, Scene, V, Way, dot, less, long, plus, times, turn};

pub(super) struct Shown<'a> {
    pub shot: &'a Shot<'a>,
    pub scene: &'a Scene,
    pub world: &'a World,
    pub pins: &'a [(String, V)],
    pub laid: &'a [Laid],
}

const SIDES: [[usize; 4]; 6] =
    [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];

impl Shown<'_> {
    /// A line of the scene in a frame, cut off where it goes behind the camera.
    fn line(&self, i: usize, a: V, b: V) -> Option<[P; 2]> {
        let (eye, lens) = (self.scene.eyes[i].as_ref()?, &self.scene.lens[i]);
        let (mut a, mut b) = (eye.see(a), eye.see(b));
        let near = 0.02 / self.world.scale;
        if a[2] < near && b[2] < near {
            return None;
        }
        for (p, q) in [(0, 1), (1, 0)] {
            let v = [a, b];
            if v[p][2] < near {
                let t = (near - v[p][2]) / (v[q][2] - v[p][2]);
                let cut = plus(v[p], times(less(v[q], v[p]), t));
                if p == 0 { a = cut } else { b = cut }
            }
        }
        let mid = self.shot.middle();
        let to = |v: V| lens.put(v).map(|p| [p[0] + mid[0], p[1] + mid[1]]);
        Some([to(a)?, to(b)?])
    }

    /// Where the boxes stand: well apart, on what is seen longest.
    fn spots(&self) -> Vec<(V, f64)> {
        let mid = self.shot.frames.count / 2;
        let Some(eye) = self.scene.eyes[mid].or(self.scene.eyes.iter().flatten().next().copied())
        else {
            return Vec::new();
        };
        let deep = |x: V| dot(eye.r[2], less(x, eye.place()));
        let mut all: Vec<(f64, V)> = self
            .scene
            .spots
            .iter()
            .filter(|s| {
                self.world
                    .floor
                    .is_none_or(|(n, d)| (dot(n, s.at) - d).abs() < 0.01 * deep(s.at).abs())
            })
            .filter(|s| deep(s.at) > 0.0 && (s.angle > 1.0 || self.scene.way != Way::Moving))
            .map(|s| (self.shot.points.tracks[s.track].seen().count() as f64 / (1.0 + s.off), s.at))
            .collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(V, f64)> = Vec::new();
        for (_, x) in all {
            let size = 0.09 * deep(x);
            if out.iter().all(|o| long(less(o.0, x)) > 3.0 * (o.1 + size)) {
                out.push((x, size));
            }
            if out.len() == 4 {
                break;
            }
        }
        out
    }

    /// One frame with everything laid in; `test` adds the grid and the boxes.
    pub fn frame(&self, i: usize, test: bool) -> Result<Pic, Problem> {
        let mut p = self.shot.frames.get(i)?;
        for l in self.laid {
            let c: Vec<P> =
                l.corners.iter().filter_map(|c| self.shot.seen(self.scene, i, *c)).collect();
            let Ok(c) = <[P; 4]>::try_from(c) else { continue };
            let front =
                l.behind.as_ref().map(|f| f.get(if f.count == 1 { 0 } else { i })).transpose()?;
            l.card.lay_behind(&mut p, c, l.blend, l.solid, front.as_ref());
        }
        if test && self.scene.eyes[i].is_some() {
            self.tests(&mut p, i);
        }
        Ok(p)
    }

    fn tests(&self, p: &mut Pic, i: usize) {
        let k = p.w.max(p.h) as f32 / 960.0;
        let on = |q: P| q.map(|v| (v + 0.5) as f32);
        let line = |p: &mut Pic, a: V, b: V, wide: f32, c: Colour| {
            if let Some([a, b]) = self.line(i, a, b) {
                // Far outside nothing needs to be drawn.
                let out = |v: P| v[0].abs().max(v[1].abs()) > 60_000.0;
                if !out(a) && !out(b) {
                    canvas::line(p, &[on(a), on(b)], false, wide * k, c);
                }
            }
        };
        let spots = self.spots();
        if self.world.floor.is_some() && !spots.is_empty() {
            // The grid lies round the middle of what is seen.
            let all: Vec<V> = spots.iter().map(|s| self.world.out(s.0)).collect();
            let c = [0, 2].map(|k| all.iter().map(|s| s[k]).sum::<f64>() / all.len() as f64);
            let step = canvas::even_step(
                1.3 * spots.iter().map(|s| s.1).fold(0.0, f64::max) * self.world.scale,
            );
            let m = c.map(|v| (v / step).round() * step);
            for n in -6..=6 {
                let v = f64::from(n) * step;
                let end = 6.0 * step;
                let c = if n == 0 { [255, 255, 255, 190] } else { [120, 230, 255, 120] };
                line(
                    p,
                    self.world.back([m[0] + v, 0.0, m[1] - end]),
                    self.world.back([m[0] + v, 0.0, m[1] + end]),
                    1.3,
                    c,
                );
                line(
                    p,
                    self.world.back([m[0] - end, 0.0, m[1] + v]),
                    self.world.back([m[0] + end, 0.0, m[1] + v]),
                    1.3,
                    c,
                );
            }
        }
        for s in &self.scene.spots {
            if let Some(at) =
                self.shot.points.tracks[s.track].on(i).and(self.shot.seen(self.scene, i, s.at))
            {
                canvas::dot(p, on(at), 1.7 * k, CYAN);
            }
        }
        for t in &self.scene.others {
            if let Some(at) = self.shot.points.tracks[*t].on(i) {
                canvas::dot(p, on(at), 1.7 * k, YELLOW);
            }
        }
        const SHADES: [Colour; 4] =
            [[255, 120, 60, 255], [70, 190, 255, 255], [120, 220, 110, 255], [235, 120, 235, 255]];
        let Some(eye) = self.scene.eyes[i] else { return };
        for ((x, size), c) in spots.iter().zip(SHADES) {
            let foot = self.world.out(*x);
            let half = 0.5 * size * self.world.scale;
            let up = if self.world.floor.is_some() { [0.0, 2.0 * half] } else { [-half, half] };
            let foot = if self.world.floor.is_some() { [foot[0], 0.0, foot[2]] } else { foot };
            let corner: Vec<V> = (0..8)
                .map(|k| {
                    self.world.back([
                        foot[0] + if k & 1 == 0 { -half } else { half },
                        foot[1] + up[usize::from(k & 2 != 0)],
                        foot[2] + if k & 4 == 0 { -half } else { half },
                    ])
                })
                .collect();
            if corner.iter().any(|c| eye.see(*c)[2] < 0.05 / self.world.scale) {
                continue;
            }
            // The far sides first.
            let mut sides: Vec<(f64, [usize; 4])> = SIDES
                .iter()
                .map(|s| (s.iter().map(|k| eye.see(corner[*k])[2]).sum(), *s))
                .collect();
            sides.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (n, (_, s)) in sides.iter().enumerate() {
                let q: Vec<[f32; 2]> = s
                    .iter()
                    .filter_map(|k| self.shot.seen(self.scene, i, corner[*k]))
                    .map(on)
                    .collect();
                let shade = [0.5, 0.5, 0.5, 0.72, 0.86, 1.0][n];
                let dim = |v: u8| (f32::from(v) * shade) as u8;
                canvas::fill(
                    p,
                    &q,
                    [dim(c[0]), dim(c[1]), dim(c[2]), if n < 3 { 60 } else { 150 }],
                );
                canvas::line(p, &q, true, 1.5 * k, [255, 255, 255, if n < 3 { 90 } else { 230 }]);
            }
        }
        for (name, x) in self.pins {
            if let Some(at) = self.shot.seen(self.scene, i, *x).filter(|q| {
                q[0] > -50.0 && q[1] > -50.0 && q[0] < p.w as f64 + 50.0 && q[1] < p.h as f64 + 50.0
            }) {
                let q = on(at);
                canvas::ring(p, q, 9.0 * k, 3.6 * k, [0, 0, 0, 160]);
                canvas::ring(p, q, 9.0 * k, 1.8 * k, YELLOW);
                canvas::dot(p, q, 1.8 * k, YELLOW);
                canvas::label(p, [q[0] + 14.0 * k, q[1] - 12.0 * k], name, TEXT);
            }
        }
    }

    pub fn sheet(&self, list: &[usize]) -> Result<Pic, Problem> {
        let done = crate::planes::shared(list.len(), |k| {
            self.frame(list[k], self.laid.is_empty()).map(|p| small(&p, 490.0))
        });
        let mut tiles = Vec::new();
        for (i, p) in list.iter().zip(done) {
            tiles.push((
                format!(
                    "{}   points miss by {:.2} px",
                    self.shot.frames.first + i,
                    self.scene.off[*i]
                ),
                p?,
            ));
        }
        let tall = self.shot.frames.size[1] > self.shot.frames.size[0];
        Ok(canvas::sheet(&tiles, if tall { 3 } else { 2 }))
    }

    /// From above, from the side, and how well the points fit.
    pub fn map(&self, stands: &[Option<(V, M)>]) -> Pic {
        let spots: Vec<V> = self.scene.spots.iter().map(|s| self.world.out(s.at)).collect();
        let path: Vec<V> = stands.iter().flatten().map(|s| s.0).collect();
        // What most points and the camera need; single far ones stay outside.
        let range = |k: usize| {
            let mut v: Vec<f64> = spots.iter().map(|s| s[k]).collect();
            v.sort_by(f64::total_cmp);
            let part =
                |t: f64| v.get(((v.len().max(1) - 1) as f64 * t) as usize).copied().unwrap_or(0.0);
            let (lo, hi) =
                path.iter().fold((part(0.04), part(0.96)), |(a, b), p| (a.min(p[k]), b.max(p[k])));
            let room = 0.06 * (hi - lo).max(1e-6);
            [lo - room, hi + room]
        };
        let (x, y, z) = (range(0), range(1), range(2));
        const WIDE: i32 = 420;
        const TALL: i32 = 330;
        let mut out =
            canvas::blank(2 * (WIDE as usize + 66) + 8, TALL as usize + 210, canvas::GROUND);
        // Both sides of a plan count in equal steps.
        let plan = |left: i32, a: [f64; 2], b: [f64; 2]| {
            let each = ((a[1] - a[0]) / f64::from(WIDE)).max((b[1] - b[0]) / f64::from(TALL));
            let of = |v: [f64; 2], px: i32| {
                let (m, half) = (0.5 * (v[0] + v[1]), 0.5 * each * f64::from(px));
                [m - half, m + half]
            };
            Plot {
                at: [left, chart::ABOVE + 6, WIDE, TALL],
                x: of(a, WIDE),
                y: of(b, TALL),
                kind: Default::default(),
            }
        };
        let ahead = [-z[1], -z[0]];
        let above = plan(chart::BESIDE, x, ahead);
        let beside = plan(chart::BESIDE + WIDE + 66, ahead, y);
        above.frame(&mut out, "From above: to the right, and ahead upward", false);
        beside.frame(&mut out, "From the side: ahead to the right, and up", false);
        type Way2 = fn(V) -> [f64; 2];
        let views: [(&Plot, Way2); 2] = [(&above, |v| [v[0], -v[2]]), (&beside, |v| [-v[2], v[1]])];
        for (plot, to) in views {
            let inside = |q: [f32; 2]| {
                let [l, t, w, h] = plot.at.map(|v| v as f32);
                q[0] >= l && q[0] <= l + w && q[1] >= t && q[1] <= t + h
            };
            for s in &spots {
                let q = to(*s);
                let q = plot.put(q[0], q[1]);
                if inside(q) {
                    canvas::dot(&mut out, q, 1.5, [150, 158, 172, 255]);
                }
            }
            let line: Vec<[f32; 2]> =
                path.iter().map(|v| to(*v)).map(|q| plot.put(q[0], q[1])).collect();
            for (k, w) in line.windows(2).enumerate() {
                canvas::line(
                    &mut out,
                    w,
                    false,
                    2.4,
                    chart::ramp(0.42 + 0.58 * k as f32 / line.len() as f32),
                );
            }
            // How far the picture reaches, at the start and at the end.
            let known: Vec<usize> = (0..stands.len()).filter(|i| stands[*i].is_some()).collect();
            for (n, i) in [(0, known.first()), (1, known.last())] {
                let Some((at, m)) = i.and_then(|i| stands[*i]) else { continue };
                let i = if n == 0 { known[0] } else { known[known.len() - 1] };
                let [w, h] = self.shot.frames.size.map(|v| v as f64);
                let f = self.scene.lens[i].f;
                let reach = 0.10 * f64::from(WIDE) * (plot.x[1] - plot.x[0]) / f64::from(WIDE);
                let c = if n == 0 { [90, 140, 220, 255] } else { chart::ORANGE };
                for side in [[-w, -h], [w, -h], [w, h], [-w, h]] {
                    let v = turn(&m, [side[0] / 2.0 / f, side[1] / 2.0 / f, -1.0]);
                    let end = plus(at, times(v, 1.6 * reach / long(v)));
                    let (a, b) = (to(at), to(end));
                    let (a, b) = (plot.put(a[0], a[1]), plot.put(b[0], b[1]));
                    if inside(a) && inside(b) {
                        canvas::line(&mut out, &[a, b], false, 1.3, c);
                    }
                }
                let q = to(at);
                canvas::label(
                    &mut out,
                    {
                        let q = plot.put(q[0], q[1]);
                        [q[0] + 7.0, q[1] + 12.0]
                    },
                    if n == 0 { "start" } else { "end" },
                    TEXT,
                );
            }
        }
        let first = self.shot.frames.first;
        let most = self.scene.off.iter().copied().fold(0.5, f64::max);
        let top = chart::ABOVE + 6 + TALL + 62;
        let miss = Plot {
            at: [chart::BESIDE, top, 2 * WIDE + 66, 90],
            x: [first as f64, (first + self.shot.frames.count - 1) as f64],
            y: [0.0, 1.08 * most],
            kind: Default::default(),
        };
        miss.frame(&mut out, "By how many pixels the points usually miss, frame by frame", true);
        let line: Vec<[f64; 2]> =
            self.scene.off.iter().enumerate().map(|(i, v)| [(first + i) as f64, *v]).collect();
        miss.line(&mut out, &line, 1.6, chart::BLUE);
        let _ = MUTED;
        out
    }
}
