//! One frame laid together from its layers: what shows only inside others,
//! what is the shadow of others, and what lies over what.

use std::cell::RefCell;
use std::rc::Rc;

use crate::doc::{Cel, DrawDoc, Medium};
use crate::pic::{Blend, Colour, Pic};
use crate::shape::{self, Shape};

/// A layer without a drawing of its own: the outline of others in one colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    pub of: Vec<String>,
    /// How far right and down it falls.
    pub by: [f32; 2],
    pub color: Colour,
    /// How far its edge fades, in pixels.
    pub soft: f32,
}

/// What a layer shows: the part of the picture that holds it, and where the
/// top left corner of that lies.
#[derive(Debug, Clone)]
pub(crate) struct Bit {
    pub at: [i32; 2],
    pub pic: Pic,
}

impl Bit {
    fn none() -> Self {
        Bit { at: [0; 2], pic: Pic::new(0, 0) }
    }

    fn cover(&self, x: i32, y: i32) -> f32 {
        self.pic.get(x - self.at[0], y - self.at[1]).map_or(0.0, |p| f32::from(p[3]) / 255.0)
    }

    /// Seen only where others are painted.
    fn cut(mut self, to: &[Rc<Bit>]) -> Self {
        let w = self.pic.w;
        for (i, p) in self.pic.px.iter_mut().enumerate().filter(|(_, p)| p[3] > 0) {
            let (x, y) = (self.at[0] + (i % w) as i32, self.at[1] + (i / w) as i32);
            // What two of them cover by half is covered by three quarters.
            let open = to.iter().fold(1.0, |open, b| open * (1.0 - b.cover(x, y)));
            p[3] = (f32::from(p[3]) * (1.0 - open)).round() as u8;
        }
        self
    }
}

pub(crate) struct Stage<'a> {
    doc: &'a DrawDoc,
    frame: usize,
    scale: f32,
    size: [usize; 2],
    /// So far beside the picture things are drawn too: they throw shadows in.
    more: i32,
    /// The layers that were drawn already.
    seen: RefCell<Vec<Option<Rc<Bit>>>>,
}

impl<'a> Stage<'a> {
    pub fn new(doc: &'a DrawDoc, frame: usize, scale: f32) -> Self {
        let size = doc.size().map(|s| ((s as f32 * scale).round() as usize).max(1));
        let thrown = doc.layers().iter().filter_map(|l| l.shadow.as_ref());
        let far = thrown.map(|s| s.by[0].abs().max(s.by[1].abs()) + s.soft).fold(0.0, f32::max);
        let more = (far * scale).ceil() as i32;
        Self { doc, frame, scale, size, more, seen: RefCell::new(vec![None; doc.layers().len()]) }
    }

    /// All of a layer, also what lies outside of those it is inside of.
    fn whole(&self, layer: usize) -> Bit {
        let Some(l) = self.doc.layers().get(layer) else { return Bit::none() };
        if let Some(s) = &l.shadow {
            return self.shadow(s);
        }
        let Some(drawing) = self.doc.drawing(layer, self.frame) else { return Bit::none() };
        let Cel::Pixels(p) = &*drawing else {
            return self.shapes(&self.doc.shapes(layer, self.frame));
        };
        let (way, hard) = (self.doc.way(layer, self.frame), self.doc.medium() == Medium::Pixel);
        let moved = match way.stiff() {
            Some(m) if m == crate::parts::Map::STAY => None,
            Some(map) => Some(p.warped(map, p.w, p.h, hard)),
            None => Some(p.bent(|q| way.back(q), hard)),
        };
        let pic = match moved {
            Some(m) if self.scale == 1.0 => m,
            None if self.scale == 1.0 => (**p).clone(),
            m => m.as_ref().unwrap_or(p).scaled(self.size[0], self.size[1]),
        };
        Bit { at: [0; 2], pic }
    }

    /// Only the part of the picture that holds the shapes.
    fn shapes(&self, all: &[Shape]) -> Bit {
        // What is painted on others reaches no further than they do.
        let reach = all
            .iter()
            .filter(|s| !s.inside)
            .map(|s| s.reach(self.scale))
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
        let Some([l, t, r, b]) = reach else { return Bit::none() };
        let within =
            |v: f32, side: usize| (v as i32).clamp(-self.more, self.size[side] as i32 + self.more);
        let at = [within(l.floor(), 0), within(t.floor(), 1)];
        let end = [within(r.ceil(), 0), within(b.ceil(), 1)];
        if end[0] <= at[0] || end[1] <= at[1] {
            return Bit::none();
        }
        let size = [0, 1].map(|k| (end[k] - at[k]) as usize);
        Bit { at, pic: shape::draw_on(all.iter(), at, size, self.scale, true) }
    }

    fn shadow(&self, s: &Shadow) -> Bit {
        let layers = self.doc.layers();
        let of = s.of.iter().filter_map(|n| layers.iter().position(|l| l.name == *n));
        let of: Vec<(Rc<Bit>, f32)> =
            of.map(|i| (self.shown(i), layers[i].opacity)).filter(|(b, _)| b.pic.w > 0).collect();
        let hard = self.doc.medium() == Medium::Pixel;
        let mut by = s.by.map(|v| v * self.scale);
        if hard {
            by = by.map(f32::round);
        }
        let soft = if hard { 0.0 } else { s.soft * self.scale };
        let room = soft.ceil() as i32 + 1;
        let ends = |k: usize| {
            let side = |b: &Bit| [b.pic.w, b.pic.h][k] as i32;
            let lo = of.iter().map(|(b, _)| b.at[k]).min()?;
            let hi = of.iter().map(|(b, _)| b.at[k] + side(b)).max()?;
            let lo = (lo + by[k].floor() as i32 - room).max(-room);
            Some((lo, (hi + by[k].ceil() as i32 + room).min(self.size[k] as i32 + room)))
        };
        let (Some((l, r)), Some((t, b))) = (ends(0), ends(1)) else { return Bit::none() };
        if r <= l || b <= t {
            return Bit::none();
        }
        let (w, h) = ((r - l) as usize, (b - t) as usize);
        // Between whole pixels it is mixed from the four round it.
        let (ix, iy) = (by[0].floor(), by[1].floor());
        let (fx, fy) = (by[0] - ix, by[1] - iy);
        let cover = |x: i32, y: i32| {
            1.0 - of.iter().fold(1.0, |open, (b, o)| open * (1.0 - b.cover(x, y) * o))
        };
        let mut mask: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = (l + (i % w) as i32 - ix as i32, t + (i / w) as i32 - iy as i32);
                if fx == 0.0 && fy == 0.0 {
                    return cover(x, y);
                }
                let row = |y: i32| cover(x, y) * (1.0 - fx) + cover(x - 1, y) * fx;
                row(y) * (1.0 - fy) + row(y - 1) * fy
            })
            .collect();
        if soft > 0.0 {
            blur(&mut mask, w, h, soft);
        }
        let mut pic = Pic::new(w, h);
        let [cr, cg, cb, ca] = s.color;
        for (p, m) in pic.px.iter_mut().zip(mask) {
            *p = [cr, cg, cb, (f32::from(ca) * m).round() as u8];
        }
        Bit { at: [l, t], pic }
    }

    /// What is seen of a layer before others are laid over it.
    pub fn shown(&self, layer: usize) -> Rc<Bit> {
        let known = self.seen.borrow().get(layer).cloned().flatten();
        if let Some(b) = known {
            return b;
        }
        let own = self.whole(layer);
        let windows: Vec<Rc<Bit>> =
            self.doc.windows(layer).into_iter().map(|w| self.shown(w)).collect();
        let bit = Rc::new(if windows.is_empty() { own } else { own.cut(&windows) });
        if let Some(s) = self.seen.borrow_mut().get_mut(layer) {
            *s = Some(bit.clone());
        }
        bit
    }

    /// The same as a whole picture.
    pub fn one(&self, layer: usize) -> Pic {
        let bit = self.shown(layer);
        let mut out = Pic::new(self.size[0], self.size[1]);
        out.lay(&bit.pic, bit.at, 1.0, Blend::Normal);
        out
    }

    /// What a layer shows inside `under`, not yet cut to that one; nothing
    /// when it does not lie inside that one alone.
    fn within(&self, layer: usize, under: usize) -> Option<Bit> {
        let [window] = self.doc.windows(layer)[..] else { return None };
        if window == under {
            return Some(self.whole(layer));
        }
        let through = self.within(window, under)?;
        Some(self.whole(layer).cut(&[Rc::new(through)]))
    }

    /// Every shown layer over the others.
    pub fn laid(&self) -> Pic {
        let layers = self.doc.layers();
        let mut out = Pic::new(self.size[0], self.size[1]);
        let mut lay = |one: Option<(usize, Bit)>| {
            if let Some((i, b)) = one {
                out.lay(&b.pic, b.at, layers[i].opacity, layers[i].blend);
            }
        };
        // A layer and those inside it right above become one picture first:
        // laid on one by one, its colour would shine through at the rim.
        let mut open: Option<(usize, Bit)> = None;
        for (i, l) in layers.iter().enumerate().filter(|(_, l)| l.visible) {
            if let Some((under, bit)) = &mut open
                && let Some(top) = self.within(i, *under)
            {
                let at = [0, 1].map(|k| top.at[k] - bit.at[k]);
                bit.pic.lay_inside(&top.pic, at, l.opacity, l.blend);
                continue;
            }
            lay(open.replace((i, (*self.shown(i)).clone())));
        }
        lay(open);
        out
    }
}

/// Three means over a row, one after another, are nearly a bell curve.
fn blur(mask: &mut [f32], w: usize, h: usize, soft: f32) {
    let r = (soft / 2.0).max(0.05);
    let line = |get: &dyn Fn(usize) -> f32, n: usize| -> Vec<f32> {
        let mut now: Vec<f32> = (0..n).map(get).collect();
        for _ in 0..3 {
            let mut sum = vec![0.0f64; n + 1];
            for (i, v) in now.iter().enumerate() {
                sum[i + 1] = sum[i] + f64::from(*v);
            }
            // The sum up to a place between two pixels.
            let upto = |x: f32| {
                let x = x.clamp(0.0, n as f32);
                let (i, part) = (x as usize, f64::from(x.fract()));
                sum[i] + if i < n { (sum[i + 1] - sum[i]) * part } else { 0.0 }
            };
            now = (0..n)
                .map(|i| {
                    let mid = i as f32 + 0.5;
                    ((upto(mid + r) - upto(mid - r)) / f64::from(2.0 * r)) as f32
                })
                .collect();
        }
        now
    };
    for y in 0..h {
        let row = line(&|x| mask[y * w + x], w);
        mask[y * w..(y + 1) * w].copy_from_slice(&row);
    }
    for x in 0..w {
        for (y, v) in line(&|y| mask[y * w + x], h).into_iter().enumerate() {
            mask[y * w + x] = v;
        }
    }
}
