//! The splash's mouse cursor: a white arrow with a dark edge and a soft
//! shadow, drawn once.

use super::timeline::clamp01;

/// The arrow's corners, its tip at 0,0 (as large as Windows' own, a little
/// more).
const ARROW: [(f32, f32); 7] =
    [(0., 0.), (0., 16.2), (3.9, 12.5), (6.5, 18.4), (9., 17.3), (6.5, 11.6), (11.8, 11.6)];
const ZOOM: f32 = 1.25;
/// Room round it, at 100 %.
const ROOM: f32 = 8.;
/// The picture's side, at 100 %.
const SIDE: f32 = 40.;

/// How far (`x`, `y`) is from the arrow's edge, negative inside.
fn away(x: f32, y: f32) -> f32 {
    let (mut near, mut inside) = (f32::MAX, false);
    for i in 0..ARROW.len() {
        let ((ax, ay), (bx, by)) = (ARROW[i], ARROW[(i + 1) % ARROW.len()]);
        let (dx, dy) = (bx - ax, by - ay);
        let k = clamp01(((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy));
        near = near.min((x - ax - dx * k).hypot(y - ay - dy * k));
        inside ^= (ay > y) != (by > y) && x < ax + dx * (y - ay) / dy;
    }
    if inside { -near } else { near }
}

/// The cursor as premultiplied BGRA: its side in pixels, where its tip is
/// (across and down alike), and the picture.
pub fn picture(scale: f32) -> (usize, i32, Vec<u8>) {
    let side = (SIDE * scale).round() as usize;
    let k = ZOOM * scale;
    let mut out = vec![0u8; side * side * 4];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = ((i % side) as f32 + 0.5 - ROOM * scale) / k;
        let y = ((i / side) as f32 + 0.5 - ROOM * scale) / k;
        let d = away(x, y);
        let shade = 0.42 * clamp01(1. - away(x, y - 1.6).max(0.) / 5.).powi(2);
        let body = clamp01(0.5 - (d - 0.55) * k);
        let white = clamp01(0.5 - (d + 0.55) * k);
        let alpha = body + shade * (1. - body);
        for (c, dark) in [20., 18., 16.].into_iter().enumerate() {
            px[c] = (body * dark * (1. - white) + 255. * white) as u8;
        }
        px[3] = (alpha.max(white) * 255.).round() as u8;
    }
    (side, (ROOM * scale).round() as i32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_is_white_with_a_dark_edge_and_clear_corners() {
        for scale in [1., 1.5, 2.] {
            let (side, tip, out) = picture(scale);
            let px = |x: f32, y: f32| {
                let at = |v: f32| (tip as f32 + v * scale) as usize;
                let i = at(y) * side + at(x);
                out.as_chunks::<4>().0[i]
            };
            assert_eq!(px(3., 10.), [255; 4]);
            let edge = px(0., 10.);
            assert!(edge[0] < 200 && edge[3] > 200, "{edge:?}");
            assert_eq!(out[out.len() - 1], 0);
            assert!(out.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
        }
    }
}
