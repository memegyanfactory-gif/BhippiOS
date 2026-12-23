//! The splash's window as pixels: the card with rounded corners and a
//! hairline edge, floating on its own soft shadow, as premultiplied BGRA for
//! a layered window. Everything but the card's inside is worked out once.

/// Room for the shadow round the card, the corners' radius and how far the
/// shadow falls, at 100 %.
const MARGIN: f32 = 34.;
pub const RADIUS: f32 = 14.;
const DROP: f32 = 8.;

pub struct Stage {
    /// The whole window, and the card inside it, in device pixels.
    pub w: usize,
    pub h: usize,
    pub margin: usize,
    card_w: usize,
    card_h: usize,
    /// The shadow alone (premultiplied black: only alpha counts).
    shadow: Vec<u8>,
    /// The card's edge pixels: where, how much of the card covers them
    /// (0–1), and how much of the light hairline lies on them.
    edge: Vec<(u32, f32, f32)>,
}

/// How far (`x`, `y`) lies outside a rounded box from 0,0 to `w`,`h`
/// (negative inside).
fn outside(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let (cx, cy) = (w / 2., h / 2.);
    let (dx, dy) = ((x - cx).abs() - (cx - radius), (y - cy).abs() - (cy - radius));
    dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius
}

impl Stage {
    pub fn new(card_w: usize, card_h: usize, scale: f32) -> Self {
        let margin = (MARGIN * scale).round() as usize;
        let (w, h) = (card_w + 2 * margin, card_h + 2 * margin);
        let (cw, ch) = (card_w as f32, card_h as f32);
        let mut shadow = vec![0u8; w * h * 4];
        let mut edge = Vec::new();
        let reach = MARGIN * scale;
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (x as f32 + 0.5 - margin as f32, y as f32 + 0.5 - margin as f32);
                let d = outside(px, py, cw, ch, RADIUS * scale);
                if d < -2. * scale {
                    continue;
                }
                let away = outside(px, py - DROP * scale, cw, ch, RADIUS * scale).max(0.);
                let fall = (1. - away / reach).clamp(0., 1.);
                let cover = (0.5 - d).clamp(0., 1.);
                if cover < 1. {
                    shadow[(y * w + x) * 4 + 3] = (fall * fall * fall * 0.52 * 255.) as u8;
                }
                if cover > 0. {
                    // A one-pixel light line just inside the edge.
                    let line = (1. - (d + 0.5 * scale).abs() / scale.max(1.)).clamp(0., 1.);
                    if cover < 1. || line > 0. {
                        edge.push(((y * w + x) as u32, cover, line * 0.16));
                    }
                }
            }
        }
        Self { w, h, margin, card_w, card_h, shadow, edge }
    }

    /// The shadow, before the first card is drawn on it.
    pub fn set(&self, out: &mut [u8]) {
        if out.len() == self.shadow.len() {
            out.copy_from_slice(&self.shadow);
        }
    }

    /// Gives the card just drawn in the middle of `out` (`w` × `h` × 4) its
    /// round corners and its edge.
    pub fn trim(&self, out: &mut [u8]) {
        if out.len() != self.shadow.len() {
            return;
        }
        // The square corners go back to shadow where the card does not
        // reach.
        let corner = (self.margin / 2).min(self.card_w / 2).min(self.card_h / 2);
        for y in (0..corner).chain(self.card_h - corner..self.card_h) {
            for x in (0..corner).chain(self.card_w - corner..self.card_w) {
                let at = ((y + self.margin) * self.w + x + self.margin) * 4;
                if self.shadow[at + 3] != 0 {
                    out[at..at + 4].copy_from_slice(&self.shadow[at..at + 4]);
                }
            }
        }
        for &(at, cover, line) in &self.edge {
            let at = at as usize;
            let (x, y) = (at % self.w, at / self.w);
            let (cx, cy) = (x.wrapping_sub(self.margin), y.wrapping_sub(self.margin));
            if cx >= self.card_w || cy >= self.card_h {
                continue;
            }
            let under = self.shadow[at * 4 + 3] as f32 / 255.;
            for c in 0..3 {
                let ink = out[at * 4 + c] as f32;
                out[at * 4 + c] = ((ink + (255. - ink) * line) * cover) as u8;
            }
            out[at * 4 + 3] = ((cover + under * (1. - cover)) * 255.).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_whole_its_corners_are_round_and_the_shadow_fades_out() {
        for scale in [1., 1.5, 2.] {
            let (cw, ch) = ((200. * scale) as usize, (120. * scale) as usize);
            let stage = Stage::new(cw, ch, scale);
            let card: Vec<u8> =
                std::iter::repeat_n([40, 80, 120, 255], cw * ch).flatten().collect();
            let mut out = vec![9u8; stage.w * stage.h * 4];
            stage.set(&mut out);
            // Drawn twice, as a second frame is.
            for _ in 0..2 {
                for (y, row) in card.chunks_exact(cw * 4).enumerate() {
                    let at = ((y + stage.margin) * stage.w + stage.margin) * 4;
                    out[at..at + row.len()].copy_from_slice(row);
                }
                stage.trim(&mut out);
            }
            let px = |x: usize, y: usize| {
                let at = (y * stage.w + x) * 4;
                [out[at], out[at + 1], out[at + 2], out[at + 3]]
            };
            let m = stage.margin;
            assert_eq!(px(m + cw / 2, m + ch / 2), [40, 80, 120, 255]);
            // The window's own corner is clear, the card's corner is shadow.
            assert_eq!(px(0, 0), [0, 0, 0, 0]);
            let corner = px(m, m);
            assert!(corner[2] == 0 && corner[3] < 200, "{corner:?}");
            // Below the card there is more shadow than above it.
            assert!(px(m + cw / 2, m + ch + 4)[3] > px(m + cw / 2, m - 5)[3]);
            // Premultiplied: no colour is brighter than its alpha.
            assert!(out.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
        }
    }
}
