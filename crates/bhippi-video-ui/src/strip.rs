//! What lies under the picture: all of a film side by side in small
//! pictures, and its sound as a wave. Made from its copies, away from the
//! thread that draws.

use std::sync::Arc;

use bhippi_film::copy::{Entry, Strip, Waves};
use bhippi_film::picture::Small;
use bhippi_film::play::within;
use bhippi_film::sound::RATE;
use bhippi_film::ticks;
use gpui::RenderImage;

use crate::stage::drawable;

/// One bar of the wave with its gap, in points.
pub const BAR: f32 = 3.;

/// What there is of a film by now.
#[derive(Clone, Default)]
pub struct Reel {
    /// A few pictures of all of it.
    pub look: Option<Arc<Strip>>,
    /// Every one.
    pub all: Option<Arc<Strip>>,
    /// Two a second, small, for the timeline.
    pub thumbs: Option<Arc<Strip>>,
    pub waves: Option<Arc<Waves>>,
}

impl Reel {
    /// Reads from the disk: not for the thread that draws.
    pub fn open(entry: &Entry) -> Self {
        Self {
            look: entry.look().map(Arc::new),
            all: Strip::open(&entry.pictures()).ok().map(Arc::new),
            thumbs: Strip::open(&entry.thumbs()).ok().map(Arc::new),
            waves: Waves::open(&entry.waves()).ok().map(Arc::new),
        }
    }

    /// The one at this moment, or the closest there is.
    pub fn near(&self, at: i64, room: [u32; 2]) -> Option<Arc<RenderImage>> {
        let from = self.all.as_ref().or(self.look.as_ref())?;
        picture(from, from.shown(at), room)
    }
}

/// This one of a copy's pictures, no larger than the room.
pub fn picture(from: &Strip, i: usize, room: [u32; 2]) -> Option<Arc<RenderImage>> {
    let small = from.picture(i)?.small(within(from.size, room));
    drawable(small.size, small.bgra)
}

/// All of the film side by side, as one picture of this size.
pub fn row(look: &Strip, size: [u32; 2]) -> Option<Arc<RenderImage>> {
    let [w, h] = size.map(|n| n as usize);
    let mut out = vec![0; w * h * 4];
    let mut last: Option<(usize, Small)> = None;
    for (from, to, at) in cells(look.size, size, look.end) {
        let i = look.shown(at);
        let cell = [to - from, size[1]];
        let old = last.take().filter(|(k, s)| *k == i && s.size == cell);
        let (_, small) = match old {
            Some(same) => last.insert(same),
            None => last.insert((i, look.picture(i)?.small(cell))),
        };
        let (from, wide) = (from as usize * 4, cell[0] as usize * 4);
        let seen = wide.min(w * 4 - from);
        let rows = out.chunks_exact_mut(w * 4).zip(small.bgra.chunks_exact(wide));
        rows.for_each(|(out, row)| out[from..from + seen].copy_from_slice(&row[..seen]));
    }
    drawable(size, out)
}

/// Where each picture goes, from left to right, and which moment it shows:
/// the one in its middle. The last one may reach over the end.
fn cells(shape: [u32; 2], size: [u32; 2], end: i64) -> Vec<(u32, u32, i64)> {
    let [w, h] = size.map(|n| f64::from(n.max(1)));
    let wide = (h * f64::from(shape[0]) / f64::from(shape[1].max(1))).max(6.0);
    let edge = |k: u32| (f64::from(k) * wide).round() as u32;
    (0..)
        .take_while(|k| edge(*k) < size[0])
        .map(|k| {
            let middle = ((f64::from(k) + 0.5) * wide / w).min(1.0);
            (edge(k), edge(k + 1), (end as f64 * middle) as i64)
        })
        .collect()
}

/// How loud it is in so many equal parts of the film.
pub fn bars(waves: &Waves, end: i64, count: usize) -> Vec<f32> {
    let each = end as f64 / count.max(1) as f64;
    let up = lift(waves);
    (0..count).map(|i| tall(waves, up, i as f64 * each, each)).collect()
}

/// How tall the wave is painted for so long from this moment on, from 0 to 1
/// as the eye likes it.
pub fn tall(waves: &Waves, up: f32, from: f64, long: f64) -> f32 {
    let sample = |t: f64| t / ticks::SECOND as f64 * f64::from(RATE);
    let [low, high, loud] = waves.between(sample(from), sample(from + long));
    let peak = high.max(-low);
    ((loud * 1.7 + peak * 0.25) * up).min(1.0).powf(0.7)
}

/// What is quiet all the way is painted a little larger.
pub fn lift(waves: &Waves) -> f32 {
    let [low, high, _] = waves.between(0.0, waves.samples as f64);
    (0.9 / high.max(-low).max(0.01)).clamp(1.0, 2.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fill_the_row_and_keep_their_shape() {
        let end = ticks::SECOND * 100;
        for (shape, size) in
            [([320, 180], [940, 52]), ([180, 320], [941, 52]), ([320, 24], [60, 52])]
        {
            let all = cells(shape, size, end);
            assert_eq!(all[0].0, 0);
            for pair in all.windows(2) {
                assert_eq!(pair[0].1, pair[1].0, "no gap");
                assert!(pair[0].2 <= pair[1].2);
            }
            let last = all[all.len() - 1];
            assert!(last.0 < size[0] && last.1 >= size[0], "{last:?}");
            assert!(last.2 <= end);
            let want = f64::from(size[1]) * f64::from(shape[0]) / f64::from(shape[1]);
            assert!((f64::from(all[0].1 - all[0].0) - want).abs() < 1.0);
        }
    }
}
