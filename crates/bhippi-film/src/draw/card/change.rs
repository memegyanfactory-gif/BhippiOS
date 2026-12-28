//! The effects (`draw::effects`), as passes of the graphics card.

use std::f64::consts::TAU;

use bhippi_video::seen::Fx;
use windows::core::Result;

use super::gear::{Kind, Pane, View};
use super::shades::Shade;
use super::{NONE, Work, four, on, taken};
use crate::draw::effects::{Key, NOISE, dice, shaken, split_parts};
use crate::draw::soft::{SHINE, parts, steps};

/// A picture and the smaller ones that were made of it: each half as large as
/// the one before.
struct Halves<'a> {
    first: &'a Pane,
    more: Vec<Pane>,
}

impl<'a> Halves<'a> {
    fn new(first: &'a Pane) -> Self {
        Self { first, more: Vec::new() }
    }

    /// The one that was halved so often.
    fn get(&mut self, w: &Work<'_>, times: usize) -> Result<&Pane> {
        while self.more.len() < times {
            let from = self.more.last().unwrap_or(self.first);
            let view = from.view()?;
            let mut n = NONE;
            n[0] = view.size();
            let size = from.size.map(|n| n.div_ceil(2));
            let next = w.sized(Shade::Halve, size, Kind::Fine, from.clear, &[&view], &n)?;
            self.more.push(next);
        }
        Ok(if times == 0 { self.first } else { &self.more[times - 1] })
    }
}

impl Work<'_> {
    /// None: it stays as it is.
    pub(super) fn effect(&self, s: &Pane, e: &Fx, now: f64) -> Result<Option<Pane>> {
        let Fx::Known { info, nums } = e else { return Ok(None) };
        let n = |i: usize| nums.get(i).copied().unwrap_or(info.knobs[i].usual);
        let much = n(0);
        let view = s.view()?;
        let one = |shade: Shade, some: &[[f64; 4]]| {
            let mut n = NONE;
            n[0] = view.size();
            n[1..].iter_mut().zip(some).for_each(|(to, v)| *to = four(*v));
            self.made(shade, s, &[&view], &n)
        };
        let [w, h] = s.size.map(f64::from);
        let new = match info.id {
            "mirror" => one(Shade::Mirror, &[[much.round(), 0.0, 0.0, 0.0]])?,
            "flip" => {
                let way = much.round();
                let is = |b: bool| f64::from(on(b));
                one(Shade::Flip, &[[is(way != 1.0), is(way != 0.0), 0.0, 0.0]])?
            }
            "bars" => {
                let (across, whole) = if much > w / h { (true, h) } else { (false, w) };
                let stays = if across { w / much } else { h * much };
                let bar = ((whole - stays) / 2.0).max(0.0);
                one(Shade::Bars, &[[f64::from(on(!across)), bar, whole, 0.0]])?
            }
            "posterise" => one(Shade::Posterise, &[[much.round().max(2.0), 0.0, 0.0, 0.0]])?,
            _ if much == 0.0 => return Ok(None),
            "glow" => self.glow(s, &view, much)?,
            "blur" => {
                let (soft, times) = self.blurred(&mut Halves::new(s), 0.0225 * much * h)?;
                let soft = soft.view()?;
                let mut n = NONE;
                let per = (1.0 / times) as f32;
                n[1] = [0.0, 0.0, per, per];
                (n[2], n[3]) = (soft.size(), [1.0, 1.0, 0.0, 0.0]);
                self.made(Shade::Stretch, s, &[&soft], &n)?
            }
            "sharpen" => {
                let (soft, times) = self.blurred(&mut Halves::new(s), h * 0.0018)?;
                let soft = soft.view()?;
                let mut n = NONE;
                n[0] = soft.size();
                n[1] = four([much * 1.8, 1.0 / times, 1.0 / times, 0.0]);
                self.made(Shade::Sharpen, s, &[&view, &soft], &n)?
            }
            "grain" => {
                let picture = (now * 24.0 + 1e-6).floor().max(0.0) as u32;
                let from = [0, 1].map(|i| f64::from(dice(picture * 2 + i) % NOISE as u32));
                let mut n = NONE;
                n[1] = four([much, (h / 620.0).max(1.0), 0.0, 0.0]);
                n[2] = four([from[0], from[1], 0.0, 0.0]);
                self.made(Shade::Grain, s, &[&view, &self.gear.noise], &n)?
            }
            "vignette" => one(Shade::Vignette, &[[much, 0.0, 0.0, 0.0]])?,
            "split" => {
                let [red, blue] = split_parts(much).map(|p| taken(&view, p, s.size));
                let mut n = NONE;
                (n[0], n[1], n[2]) = (view.size(), red.0, blue.0);
                n[3] = [red.1[0], red.1[1], blue.1[0], blue.1[1]];
                self.made(Shade::Split, s, &[&view], &n)?
            }
            "pixelate" => {
                // From 220 squares over the height down to 16.
                let side = (h / (220.0 - 204.0 * much.sqrt())).max(1.0);
                let mut n = NONE;
                n[0] = view.size();
                n[1][0] = side as f32;
                let many = [w, h].map(|v| (v / side).ceil() as u32);
                let small = self.sized(Shade::Squares, many, Kind::Bgra, s.clear, &[&view], &n)?;
                self.made(Shade::Pixelate, s, &[&small.view()?], &n)?
            }
            "leak" => one(Shade::Leak, &[[much, 0.5 + 0.5 * (now * 0.5).sin(), 0.0, 0.0]])?,
            "shake" => self.stretched(s, shaken(much, now, s.size), s.size)?,
            "spot" => one(Shade::Spot, &[[much, n(1), n(2), n(3)]])?,
            "wave" => {
                // So many times round, that nothing is lost in small numbers.
                let turns = [1.0, 0.83].map(|by| (n(2) * now * by * TAU).rem_euclid(TAU) / TAU);
                let long = n(1).max(0.02) * h;
                one(Shade::Wave, &[[long, much * h, 0.0, 0.0], [turns[0], turns[1], 0.0, 0.0]])?
            }
            "green_screen" => {
                let key = Key::new(much as f32, n(1) as f32, n(2) as f32, n(3) as f32);
                let mut n = NONE;
                n[1] = [key.way[0], key.way[1], key.from, key.to];
                n[2][0] = key.spill;
                self.sized(Shade::GreenScreen, s.size, Kind::Bgra, true, &[&view], &n)?
            }
            _ => return Ok(None),
        };
        Ok(Some(new))
    }

    /// Out of focus: `wide` is one standard deviation, in pixels of the first
    /// one. And how many of those one pixel of it is.
    fn blurred(&self, all: &mut Halves<'_>, wide: f64) -> Result<(Pane, f64)> {
        let (times, left) = steps(all.first.size, wide);
        let from = all.get(self, times)?;
        // What each pixel gets from the ones at its sides, two at a time.
        let by: Vec<f32> = parts(left).iter().map(|v| f32::from(*v) / 65_536.0).collect();
        let mut n = NONE;
        for (i, two) in by[1..].chunks(2).enumerate() {
            let sum: f32 = two.iter().sum();
            let far = (i * 2 + 1) as f32 + two.get(1).copied().unwrap_or(0.0) / sum.max(1e-9);
            n[2 + i / 2][i % 2 * 2..][..2].copy_from_slice(&[far, sum]);
        }
        let pairs = by[1..].len().div_ceil(2) as f32;
        let mut once = |from: &Pane, way: [f32; 2]| {
            let view = from.view()?;
            (n[0], n[1]) = (view.size(), [way[0], way[1], by[0] * 2.0, pairs]);
            self.sized(Shade::Blur, from.size, Kind::Fine, from.clear, &[&view], &n)
        };
        let across = once(from, [1.0, 0.0])?;
        Ok((once(&across, [0.0, 1.0])?, f64::from(1u32 << times)))
    }

    /// Bright places shine over what is around them.
    fn glow(&self, s: &Pane, view: &View, much: f64) -> Result<Pane> {
        // Nobody sees how fine a shine is: a quarter of the size will do.
        let size = s.size.map(|n| n.div_ceil(4));
        let mut n = NONE;
        n[0] = view.size();
        let small = self.sized(Shade::Quarter, size, Kind::Fine, s.clear, &[view], &n)?;
        let mut halves = Halves::new(&small);
        let (mut soft, mut n) = (Vec::with_capacity(4), NONE);
        for (i, (wide, part)) in SHINE.into_iter().enumerate() {
            let wide = wide * f64::from(s.size[1]) / 4.0;
            let (pane, times) = self.blurred(&mut halves, wide)?;
            let view = pane.view()?;
            n[i] = four([f64::from(part), 1.0 / times, 1.0 / times, 0.0]);
            n[4 + i] = view.size();
            soft.push((view, pane));
        }
        let from: Vec<&View> = soft.iter().map(|s| &s.0).collect();
        let shine = self.sized(Shade::Shine, size, Kind::Fine, s.clear, &from, &n)?.view()?;
        // How bright all of it is: from the smallest one there is.
        let longest = size[0].max(size[1]);
        let times = (0..).find(|k| longest.div_ceil(1 << k) <= 64).unwrap_or(0);
        let tiny = halves.get(self, times)?.view()?;
        let mut n = NONE;
        n[0] = tiny.size();
        let bright =
            self.sized(Shade::Brightness, [1, 1], Kind::Number, false, &[&tiny], &n)?.view()?;
        let mut n = NONE;
        n[0] = shine.size();
        n[1] = [much as f32, on(s.clear), 0.25, 0.25];
        self.made(Shade::Glow, s, &[view, &shine, &bright], &n)
    }
}
