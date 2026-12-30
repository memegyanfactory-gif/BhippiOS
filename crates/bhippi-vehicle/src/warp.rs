//! Longer, wider, higher: a relative's body grows between two places, and
//! everything beyond them moves along. Sizes of parts stay as they are.

use crate::spec::*;

/// How far a place moves along one way: `[from, to, by]`. The middle stays.
fn grown(list: &[P3], at: f64) -> f64 {
    let far = |v: f64| -> f64 {
        list.iter()
            .map(|[a, b, by]| {
                let (lo, hi) = (a.min(*b), a.max(*b));
                by * ((v - lo) / (hi - lo).max(1e-9)).clamp(0.0, 1.0)
            })
            .sum()
    };
    at + far(at) - far(0.0)
}

struct Warp<'a>(&'a Stretch);

impl Warp<'_> {
    fn x(&self, v: &mut f64) {
        *v = v.signum() * grown(&self.0.x, v.abs());
    }
    fn y(&self, v: &mut f64) {
        *v = grown(&self.0.y, *v);
    }
    fn z(&self, v: &mut f64) {
        *v = grown(&self.0.z, *v);
    }
    fn at(&self, p: &mut P3) {
        self.x(&mut p[0]);
        self.y(&mut p[1]);
        self.z(&mut p[2]);
    }
    /// A place drawn from a side.
    fn seen(&self, side: Side, a: &mut f64, b: &mut f64) {
        match side {
            Side::S => {
                self.z(a);
                self.y(b);
            }
            Side::T => {
                self.x(a);
                self.z(b);
            }
            Side::F | Side::R => {
                self.x(a);
                self.y(b);
            }
        }
    }
    fn seen2(&self, side: Side, p: &mut P2) {
        let [a, b] = p;
        self.seen(side, a, b);
    }
    fn list(&self, p: &mut [f64]) {
        if let [x, y, z, ..] = p {
            self.x(x);
            self.y(y);
            self.z(z);
        }
    }
    fn master(&self, m: &mut MasterSpec) {
        match m {
            MasterSpec::Body(b) => {
                for p in b.plan.iter_mut().chain(&mut b.corners) {
                    self.seen2(Side::T, p);
                }
                for r in &mut b.rows {
                    if let Key::At(z) = &mut r.at {
                        self.z(z);
                    }
                    for p in &mut r.s {
                        if let Some(y) = p.first_mut() {
                            self.y(y);
                        }
                    }
                }
                for t in &mut b.top {
                    // z; foot x y; rail x y z; middle y z; sharpness.
                    for (k, v) in t.iter_mut().enumerate().take(8) {
                        match k {
                            0 | 5 | 7 => self.z(v),
                            1 | 3 => self.x(v),
                            _ => self.y(v),
                        }
                    }
                }
            }
            MasterSpec::Ship(s) => {
                // Places along it; then heights and half breadths.
                let high = [&mut s.keel, &mut s.deck];
                for p in high.into_iter().flatten() {
                    self.z(&mut p[0]);
                    self.y(&mut p[1]);
                }
                let wide = [&mut s.wide, &mut s.water, &mut s.flat];
                for p in wide.into_iter().flatten() {
                    self.z(&mut p[0]);
                    self.x(&mut p[1]);
                }
                let other = [&mut s.flare, &mut s.full, &mut s.sunk];
                other.into_iter().flatten().for_each(|p| self.z(&mut p[0]));
            }
            MasterSpec::Loft(l) => {
                *l = l.drawn();
                for s in &mut l.sections {
                    self.z(&mut s.z);
                    for p in &mut s.p {
                        if let [x, y, ..] = p.as_mut_slice() {
                            self.x(x);
                            self.y(y);
                        }
                    }
                }
            }
        }
    }
    fn curve(&self, c: &mut Curve) {
        for p in &mut c.p {
            match (c.v, p.as_mut_slice()) {
                (None, p) => self.list(p),
                (Some(side), [a, b, ..]) => self.seen(side, a, b),
                _ => {}
            }
        }
    }
    fn air(&self, a: &mut crate::air::Air) {
        use crate::air::Way;
        crate::air::places(a, &mut |w| match w {
            Way::At(p) => self.at(p),
            Way::Z(z) => self.z(z),
            Way::Side(p) => self.seen2(Side::S, p),
            Way::Top(p) => self.seen2(Side::T, p),
        });
    }
    fn part(&self, p: &mut Part) {
        match p {
            Part::Strip { .. } | Part::Lamp { .. } | Part::Grille { .. } => {}
            Part::Tube { p, .. }
            | Part::Bar { p, .. }
            | Part::Sheet { p, .. }
            | Part::Rail { p, .. } => {
                p.iter_mut().for_each(|p| self.at(p));
            }
            Part::Hull { rails, .. } => {
                rails.iter_mut().flatten().for_each(|z| self.z(z));
            }
            Part::Along { p, v, .. } => {
                for p in p {
                    match (*v, p.as_mut_slice()) {
                        (None, p) => self.list(p),
                        (Some(side), [a, b, ..]) => self.seen(side, a, b),
                        _ => {}
                    }
                }
            }
            Part::House(h) => self.at(&mut h.at),
            Part::Pillow(w) => self.at(&mut w.at),
            Part::Drape(w) => self.at(&mut w.at),
            Part::Wall(w) => self.at(&mut w.at),
            Part::Mold(w) => self.at(&mut w.at),
            Part::Rock(w) => self.at(&mut w.at),
            Part::Rim(w) => self.at(&mut w.at),
            Part::Many { at, .. } => {
                for a in at {
                    let mut p = [a[0], a[1], a[2]];
                    self.at(&mut p);
                    a[..3].copy_from_slice(&p);
                }
            }
            Part::Spot(l) => self.at(&mut l.at),
            Part::Surround(_) | Part::Slats(_) | Part::Net(_) => {}
            Part::Fin(f) => {
                for p in &mut f.p {
                    if let [a, b, ..] = p.as_mut_slice() {
                        self.seen(f.v, a, b);
                    }
                }
            }
            Part::Hump(l) => {
                for p in &mut l.p {
                    if let [a, b, ..] = p.as_mut_slice() {
                        self.seen(l.v, a, b);
                    }
                }
            }
            Part::Lip(l) => {
                for p in &mut l.p {
                    if let [a, b, ..] = p.as_mut_slice() {
                        self.seen(l.v, a, b);
                    }
                }
            }
            Part::Cycle(c) => crate::parts::cycle::places(c).into_iter().for_each(|p| self.at(p)),
            Part::Air(a) => self.air(a),
            Part::Loft { s, .. } | Part::Blade { s, .. } => {
                s.iter_mut().for_each(|s| self.list(s));
            }
            Part::Mirror { at, foot, .. } => {
                self.at(at);
                self.at(foot);
            }
            Part::Handle { at, .. } => self.seen2(Side::S, at),
            Part::Ladder { from, to, .. } => {
                self.at(from);
                self.at(to);
            }
            Part::Wiper { foot, tip, .. } => {
                self.seen2(Side::T, foot);
                self.seen2(Side::T, tip);
            }
            Part::Wing { at, feet, .. } => {
                self.at(at);
                feet.iter_mut().for_each(|p| self.at(p));
            }
            Part::Text { v, at, at3, .. } => match at3 {
                Some(p) => self.at(p),
                None => self.seen2(*v, at),
            },
            Part::Decal { v, at, .. } => self.seen2(*v, at),
            Part::Slab { p, v, at, holes, .. } => {
                for p in p.iter_mut().chain(holes) {
                    if let [a, b, ..] = p.as_mut_slice() {
                        self.seen(*v, a, b);
                    }
                }
                match v {
                    Side::S => self.x(at),
                    Side::T => self.y(at),
                    Side::F | Side::R => self.z(at),
                }
            }
            Part::Floor { y, ends, x, .. } => {
                self.y(y);
                ends.iter_mut().for_each(|z| self.z(z));
                self.x(x);
            }
            Part::Box { at, .. }
            | Part::Screen { at, .. }
            | Part::Blob { at, .. }
            | Part::Lathe { at, .. }
            | Part::Exhaust { at, .. }
            | Part::Plate { at, .. }
            | Part::Seat { at, .. }
            | Part::Spare { at, .. }
            | Part::Wheel { at, .. }
            | Part::Steering { at, .. }
            | Part::Group { at, .. } => self.at(at),
        }
    }
}

/// The settings with their stretches worked in.
pub(crate) fn stretched(spec: &Spec) -> Spec {
    let mut s = spec.clone();
    let ways = std::mem::take(&mut s.stretch);
    if ways.x.is_empty() && ways.y.is_empty() && ways.z.is_empty() {
        return s;
    }
    let w = Warp(&ways);
    s.masters.values_mut().for_each(|m| w.master(m));
    s.curves.values_mut().for_each(|c| w.curve(c));
    for p in &mut s.press {
        let side = p.v;
        p.p.iter_mut().chain(&mut p.area).for_each(|q| w.seen2(side, q));
    }
    for a in &mut s.axles {
        w.z(&mut a.z);
        w.x(&mut a.x);
    }
    if let Some(c) = &mut s.cabin {
        for v in [&mut c.floor, &mut c.hip, &mut c.roof, &mut c.dash[1], &mut c.belt[1]] {
            w.y(v);
        }
        for v in [&mut c.seat_x, &mut c.dash[2], &mut c.belt[0], &mut c.roof_x] {
            w.x(v);
        }
        w.z(&mut c.dash[0]);
        c.ends.iter_mut().chain(&mut c.roof_ends).for_each(|z| w.z(z));
        for [z, y, _, x] in &mut c.wells {
            w.z(z);
            w.y(y);
            w.x(x);
        }
        c.rows.iter_mut().for_each(|r| w.z(&mut r.0));
    }
    s.parts.iter_mut().chain(&mut s.inside).for_each(|p| w.part(p));
    s.air.iter_mut().for_each(|a| w.air(a));
    for n in s.nodes.iter_mut().filter(|n| n.of.is_empty() || n.of == "body" || !n.local) {
        w.at(&mut n.at);
        if !n.local {
            n.parts.iter_mut().for_each(|p| w.part(p));
        }
    }
    for l in &mut s.livery {
        let side = l.v.unwrap_or_default();
        l.area.iter_mut().chain(&mut l.p).for_each(|q| w.seen2(side, q));
        w.seen2(side, &mut l.at);
    }
    for v in &mut s.views {
        w.at(&mut v.at);
        w.at(&mut v.to);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_beyond_moves_along_and_the_middle_stays() {
        let list = [[-1.0, -0.5, 0.4], [0.2, 0.6, 0.2]];
        assert_eq!(grown(&list, 0.0), 0.0);
        assert!((grown(&list, 0.4) - 0.5).abs() < 1e-12);
        assert!((grown(&list, 2.0) - 2.2).abs() < 1e-12);
        assert!((grown(&list, -0.75) + 0.95).abs() < 1e-12);
        assert!((grown(&list, -2.0) + 2.4).abs() < 1e-12);
    }

    #[test]
    fn a_longer_body_takes_its_wheels_and_parts_with_it() {
        let text = r#"{"format": "bhippi-vehicle", "axles": [{"z": 1.4}, {"z": -1.4}],
            "stretch": {"z": [[-0.9, -0.3, 0.5]]},
            "parts": [{"t": "box", "at": [0, 1, -2], "size": [1, 1, 1]}]}"#;
        let s = stretched(&crate::read(text).unwrap());
        assert_eq!((s.axles[0].z, s.axles[1].z), (1.4, -1.9));
        let Part::Box { at, size, .. } = &s.parts[0] else { panic!("no box") };
        assert_eq!((*at, *size), ([0.0, 1.0, -2.5], [1.0; 3]));
    }
}
