//! Clips that were deleted a moment ago fall to dust (`docs/video-plan.md`
//! §14.13): each piece is a part of the clip's own small pictures, or has the
//! colour the clip had there.

use std::sync::Arc;
use std::time::Instant;

use bhippi_film::ticks::SECOND;
use bhippi_video::{Clip, Kind, Prop, What};
use gpui::{Hsla, Rgba};

use super::brush::{Box4, Brush};
use super::cards::{Board, Card, Lane};
use super::shades::part;
use crate::dust::{self, Bit, Chance, Ink};
use crate::strip;

/// The pieces drift so far, in points.
const FAR: f32 = 34.0;
/// Of more than these at once only the pieces are painted, not what still
/// stands of each clip.
const FEW: usize = 40;

/// A clip that falls.
pub struct Fall {
    pub clip: Arc<Clip>,
    pub since: Instant,
    /// Which change it belongs to.
    pub act: u32,
    /// Where it lay.
    lane: Lane,
    across: [f32; 2],
    /// How large the pieces are.
    each: f32,
    bits: Option<Vec<(Bit, Ink)>>,
}

/// Where a clip lay that is gone now.
pub struct Lay {
    pub clip: Arc<Clip>,
    pub kind: Kind,
    /// Its layer, from the top, and how high that is.
    pub y: f32,
    pub h: f32,
    /// From the left, and how wide.
    pub across: [f32; 2],
    /// Nobody saw or heard it.
    pub off: bool,
}

impl Lay {
    /// What of it could be seen on a timeline so wide.
    fn seen(&self, wide: f32) -> f32 {
        let [x, w] = self.across;
        (x + w).min(wide) - x.max(0.0)
    }
}

/// Lets them all fall at once, `since` then, as a part of this change. What
/// is too small to break is left out.
pub fn falls(all: Vec<Lay>, wide: f32, since: Instant, act: u32) -> Vec<Fall> {
    let all: Vec<Lay> = all.into_iter().filter(|l| l.seen(wide) >= 1.5 && l.h >= 5.0).collect();
    let each = dust::size(all.iter().map(|l| l.seen(wide) * l.h).sum());
    let fall = |l: Lay| Fall {
        clip: l.clip,
        since,
        act,
        lane: Lane { kind: l.kind, locked: false, y: l.y, h: l.h, off: l.off },
        across: l.across,
        each,
        bits: None,
    };
    all.into_iter().take(dust::MOST / 2).map(fall).collect()
}

impl<'a> Board<'a> {
    /// `clips`: those of `all`, in the same order.
    pub fn falls(&mut self, b: &mut Brush, clips: &'a [Arc<Clip>], all: &mut [Fall]) {
        let whole = all.len() <= FEW;
        let mut chance = Chance::default();
        for (clip, fall) in clips.iter().zip(all.iter_mut()) {
            let t = self.now.saturating_duration_since(fall.since).as_secs_f32();
            let card = self.card(clip, &fall.lane, fall.across, [0.0; 2]);
            if fall.bits.is_none() {
                fall.bits = Some(self.pieces(b, &card, fall.each, &mut chance));
            }
            let stands = dust::standing(t);
            if whole && stands > 0.0 {
                let [x, y, w, h] = seen(&card, b);
                b.within([x, y - 1.0, w * stands, h + 2.0], |b| self.paint(b, &[card], true));
            }
        }
        b.layer(|b| {
            for fall in all.iter() {
                let t = self.now.saturating_duration_since(fall.since).as_secs_f32();
                for (bit, ink) in fall.bits.iter().flatten() {
                    let Some((at, much)) = bit.now(t, whole) else { continue };
                    match ink {
                        Ink::Colour(c) => b.round(at, 0.8, Hsla { a: c.a * much, ..*c }),
                        Ink::Picture(image, some) => {
                            b.faint(much, |b| b.picture(at, [0.8; 2], image.clone(), *some));
                        }
                    }
                }
            }
        });
    }

    fn pieces(
        &mut self,
        b: &mut Brush,
        card: &Card,
        each: f32,
        chance: &mut Chance,
    ) -> Vec<(Bit, Ink)> {
        let bits = chance.bits(seen(card, b), each, FAR);
        let word = self.word(b, card);
        let edge = self.shades.of(card.kind).edge;
        // Where each of its small pictures is, and what of it is seen there.
        let mut shots = Vec::new();
        self.shots(b, card, &mut |_, tile, image| {
            shots.extend(image.map(|i| (tile, i)));
        });
        let mut ink = |bit: &Bit| {
            let [x, y, w, h] = bit.at;
            let [mx, my] = [x + w / 2.0, y + h / 2.0];
            // Letters are half ink and half ground.
            let named = word.as_ref().filter(|w| w.holds(mx, my));
            if let Some(word) = named.filter(|_| chance.next() < 0.5) {
                return Ink::Colour(part(word.ink, 0.8 * card.much));
            }
            match shots.iter().find(|(t, _)| t.x <= mx && t.x + t.wide >= mx) {
                Some((tile, image)) => Ink::Picture(image.clone(), tile.part(card, image, bit.at)),
                None if x < card.b[0] + 1.0 => Ink::Colour(part(edge, card.much)),
                None => Ink::Colour(part(self.colour(card, bit.at), card.much)),
            }
        };
        bits.iter().map(|bit| (*bit, ink(bit))).collect()
    }

    /// The colour a clip has around here.
    fn colour(&self, card: &Card, [bx, by, bw, bh]: Box4) -> Rgba {
        let shade = self.shades.of(card.kind);
        let ground = match card.c.what {
            What::Layer => self.shades.layer,
            What::Code(_) => self.shades.code,
            _ => shade.fill,
        };
        let film = card.c.source().and_then(|id| self.films.get(id));
        let film = film.filter(|_| card.kind.is_sound());
        let Some((film, waves)) = film.and_then(|f| Some((f, f.waves.as_ref()?))) else {
            return ground;
        };
        let ([x, y, _, h], c) = (card.b, card.c);
        let ticks = |l: f64| c.source_at(l) / self.video.rate.per_second() * SECOND as f64;
        let from = f64::from((bx - x).max(0.0)) * self.scene.span.each;
        let (a, z) = (ticks(from), ticks(from + f64::from(bw) * self.scene.span.each));
        let loud = c.value(Prop::Volume, from).clamp(0.0, 1.25) as f32;
        let high = strip::tall(waves, film.up, a.min(z), (z - a).abs()) * loud * h * 0.76;
        let off = (by + bh / 2.0 - (y + h * 0.54)).abs();
        if off * 2.0 < high { shade.wave } else { ground }
    }
}

/// What of a clip is on the timeline.
fn seen(card: &Card, b: &Brush) -> Box4 {
    let [x, y, w, h] = card.b;
    let (from, to) = (x.max(0.0), (x + w).min(b.wide()));
    [from, y, (to - from).max(0.0), h]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(x: f32, w: f32, h: f32) -> Lay {
        let clip = Clip::new("a".into(), What::Text(Default::default()), 0, 10);
        Lay { clip: Arc::new(clip), kind: Kind::Titles, y: 40.0, h, across: [x, w], off: false }
    }

    #[test]
    fn what_is_seen_decides_how_small_the_pieces_are() {
        let now = Instant::now();
        // A small one alone: as small as they get.
        let one = falls(vec![lay(100.0, 60.0, 24.0)], 900.0, now, 0);
        assert_eq!((one.len(), one[0].each), (1, dust::size(0.0)));
        // Far longer than the timeline: only what is seen counts.
        let long = falls(vec![lay(-4_000.0, 9_000.0, 60.0)], 900.0, now, 0);
        assert_eq!(long[0].each, dust::size(900.0 * 60.0));
        // Beside it, or too thin to see.
        let none = vec![lay(950.0, 80.0, 24.0), lay(10.0, 1.0, 24.0), lay(10.0, 80.0, 3.0)];
        assert!(falls(none, 900.0, now, 0).is_empty());
        let many = falls((0..5_000).map(|_| lay(10.0, 90.0, 24.0)).collect(), 900.0, now, 0);
        assert!(many.len() <= dust::MOST);
    }
}
