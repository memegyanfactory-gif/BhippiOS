//! The ways from one clip to the next (`draw::ways`), as passes of the
//! graphics card.

use std::f64::consts::PI;

use windows::core::Result;

use super::gear::{Kind, Pane};
use super::shades::Shade;
use super::{NONE, Work, four};
use crate::draw::ways::{Glitch, pan, soft};

/// So many pixels at most are added up for one, each way: what is smeared
/// farther is made thinner first.
const SMEARED: f64 = 32.0;

impl Work<'_> {
    /// Both have the same size. `part` says how far it is: 0 is all of the
    /// first one, 1 all of the second.
    pub(super) fn between(&self, kind: &str, part: f64, a: Pane, b: Pane) -> Result<Pane> {
        if part <= 0.0 || part >= 1.0 {
            return Ok(if part <= 0.0 { a } else { b });
        }
        let clear = a.clear || b.clear;
        let e = soft(0.0, 1.0, part);
        // For all that only happens on the way.
        let mid = (part * PI).sin();
        let (first, second) = (a.view()?, b.view()?);
        let mut n = NONE;
        n[0] = first.size();
        let [w, h] = a.size.map(f64::from);
        let mut ways = |shade: Shade, some: &[[f64; 4]]| {
            n[1..].iter_mut().zip(some).for_each(|(to, v)| *to = four(*v));
            self.sized(shade, a.size, Kind::Bgra, clear, &[&first, &second], &n)
        };
        let one = |v: f64| [[v, 0.0, 0.0, 0.0]];
        match kind {
            "dip" => {
                let from = if part < 0.5 { &a } else { &b };
                let mut n = NONE;
                n[1][0] = soft(0.0, 1.0, (part - 0.5).abs() * 2.0) as f32;
                self.sized(Shade::Dip, a.size, Kind::Bgra, false, &[&from.view()?], &n)
            }
            "push" => ways(Shade::Push, &one((e * w).round())),
            "slide" => {
                let (by, back) = (((1.0 - e) * w).round(), (e * 0.25 * w).round());
                ways(Shade::Slide, &[[e, by, back, 0.0]])
            }
            "wipe" => ways(Shade::Wipe, &one(e)),
            "zoom" => {
                // From so large on, and smeared up to so much larger.
                let [a, b] = [[1.0 + 1.1 * e, 0.18 * mid], [0.55 + 0.45 * e, 0.14 * mid]];
                let step = |v: [f64; 2]| ((v[0] + v[1]) / v[0]).powf(1.0 / 7.0);
                let much = soft(0.3, 0.7, part);
                ways(Shade::Zoom, &[[much, a[0], b[0], 0.0], [step(a), step(b), 0.0, 0.0]])
            }
            "iris" => {
                let edge = e * ((w / h).hypot(1.0) * 0.5 + 0.074) - 0.012;
                ways(Shade::Iris, &[[1.0 - 0.35 * e, edge - 0.012, edge + 0.012, 0.0]])
            }
            "glitch" => {
                let all = Glitch::new(part, mid, a.size[0]);
                let mut some = [[0.0; 4]; 10];
                some[0][0] = all.apart as f64;
                // (The first of them lies at `n[2]`, the others at `n[8]`.)
                for (i, by) in all.by.iter().enumerate() {
                    some[1 + i / 4][i % 4] = *by as f64;
                }
                for (i, second) in all.second.iter().enumerate() {
                    some[7 + i / 4][i % 4] = f64::from(u8::from(*second));
                }
                ways(Shade::Glitch, &some)
            }
            "burn" => {
                let (edge, light) = (e * 1.5 - 0.25, mid * 1.1);
                ways(Shade::Burn, &[[edge, light, 0.0, 0.0], [1.0 / h, 0.0, 0.0, 0.0]])
            }
            "whip" => {
                let (wide, first_one) = pan(e, mid, a.size[0]);
                let k = (wide as f64 / SMEARED).ceil().max(1.0);
                let (thin_a, thin_b) = (self.thin(&a, k)?, self.thin(&b, k)?);
                let (first, second) = (thin_a.view()?, thin_b.view()?);
                let mut n = NONE;
                n[0] = first.size();
                n[1] = four([k, first_one as f64, wide as f64, 0.0]);
                self.sized(Shade::Whip, a.size, Kind::Bgra, clear, &[&first, &second], &n)
            }
            _ => ways(Shade::Dissolve, &one(e)),
        }
    }

    /// So many pixels beside each other become one.
    fn thin(&self, from: &Pane, k: f64) -> Result<Pane> {
        let view = from.view()?;
        let mut n = NONE;
        (n[0], n[1][0]) = (view.size(), k as f32);
        let size = [(f64::from(from.size[0]) / k).ceil() as u32, from.size[1]];
        self.sized(Shade::Thin, size, Kind::Fine, from.clear, &[&view], &n)
    }
}
