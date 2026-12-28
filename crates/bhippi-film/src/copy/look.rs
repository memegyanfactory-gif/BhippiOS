//! A few pictures of a film, to see what is in it: for its card on the wall,
//! for moving over it with the mouse, and for the strip under the viewer.
//! They come from the key pictures, so the largest film is looked at in about
//! a second.

use std::path::Path;
use std::sync::atomic::Ordering;

use super::{Entry, Strip, Wish, cannot_write, pack};
use crate::copy::strip::{StripWriter, Whole};
use crate::jpeg::Writer;
use crate::picture::{Planes, fitted};
use crate::reader::{By, Facts, Film, Kind, trouble};
use bhippi_geom::CommandError;

/// The longer side of these pictures.
const LONG: u32 = 320;
/// How many. FFmpeg starts again for each, so it gets fewer.
const COUNT: (u32, u32) = (32, 16);

/// Takes a look at a film. Gives back what is in it; the pictures are at
/// [`Entry::looks`], the best one is [`Entry::poster`].
pub fn look(path: &Path, to: &Entry, wish: &Wish) -> Result<Facts, CommandError> {
    let mut film = Film::open_for(path, &|f| fitted(f.size, LONG))?;
    let facts = film.facts.clone();
    let size = fitted(facts.size, LONG);
    let write = |e: std::io::Error| cannot_write(path, &e);
    to.begin().map_err(write)?;
    // Made again in no time: nobody has to wait for the disk.
    let begin = Whole::new(&to.looks()).and_then(|to| StripWriter::new(to, size));
    let mut out = begin.map_err(write)?;
    let by = Writer::new(82);

    let most = if facts.by == By::Ffmpeg { COUNT.1 } else { COUNT.0 };
    let count =
        if facts.kind == Kind::Still { 1 } else { facts.pictures.unwrap_or(most).clamp(1, most) };
    let long = facts.end / i64::from(count);
    let mut last = i64::MIN;
    // The best one, and how good it is.
    let mut best = (0, f32::MIN);
    let mut n = 0;
    for i in 0..count {
        wish.stopped(path)?;
        let at = long * i64::from(i) + long / 2;
        // The key picture before it, unless that is far away: some films have
        // a single one. Then it reads on from where it is, which is quicker
        // than going back to that key each time.
        let stop = || wish.stop.load(Ordering::Relaxed);
        let far = |key: i64| key <= last || at - key > long;
        let key = if film.key_at(at).is_some_and(far) { None } else { film.key(at)? };
        let found = match key.filter(|k| !far(k.0)) {
            Some(near) => Some(near),
            None => film.held(at, &stop)?,
        };
        let Some((at, held)) = found.filter(|f| f.0 > last) else { continue };
        let planes = held.with(|p| p.planes(size))?;
        // Rather from the front: the end gives things away.
        let good = worth(&planes) * (1.0 - 0.35 * i as f32 / count as f32);
        if good > best.1 {
            best = (n, good);
        }
        out.push(at, &pack(&by, &planes)).map_err(write)?;
        (last, n) = (at, n + 1);
        (wish.say)((i + 1) as f32 / count as f32);
    }
    if out.is_empty() {
        return Err(trouble("no_picture", path, "There is no picture in it.", ""));
    }
    out.finish(facts.end).map_err(write)?;
    to.note_poster(path, &facts, best.0).map_err(write)?;
    Ok(facts)
}

/// How much there is to see: light and dark, edges and colour. A black or
/// white screen is worth nothing.
fn worth(p: &Planes) -> f32 {
    let [w, _] = p.size.map(|n| n as usize);
    let n = p.y.len().max(1) as f32;
    let mean = p.y.iter().map(|v| f32::from(*v)).sum::<f32>() / n;
    let spread = p.y.iter().map(|v| (f32::from(*v) - mean).powi(2)).sum::<f32>() / n;
    let edges = p.y.windows(2).map(|a| f32::from(a[0].abs_diff(a[1]))).sum::<f32>()
        + p.y.iter().zip(p.y.iter().skip(w)).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>();
    let far = |all: &[u8]| {
        all.iter().map(|v| f32::from(v.abs_diff(128))).sum::<f32>() / all.len().max(1) as f32
    };
    // Neither black nor blown out.
    let light = 1.0 - ((mean - 118.0).abs() / 128.0).powi(2);
    light * (spread.sqrt() / 64.0 + edges / n / 24.0 + (far(&p.u) + far(&p.v)) / 48.0)
}

impl Entry {
    /// The pictures of a look, or None when nobody looked yet.
    pub fn look(&self) -> Option<Strip> {
        Strip::open(&self.looks()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Colours;

    #[test]
    fn a_black_picture_is_no_poster() {
        let size = [64, 32];
        let planes = |y: &dyn Fn(usize) -> u8, c: u8| Planes {
            size,
            y: (0..64 * 32).map(y).collect(),
            u: vec![c; 32 * 16],
            v: vec![128; 32 * 16],
            a: None,
            colours: Colours::usual(32),
        };
        let black = worth(&planes(&|_| 16, 128));
        let white = worth(&planes(&|_| 235, 128));
        let fade = worth(&planes(&|i| 30 + (i % 64) as u8 / 8, 128));
        let scene = worth(&planes(&|i| if i % 64 < 30 { 60 } else { 170 }, 150));
        assert!(black < fade && white < fade && fade < scene, "{black} {white} {fade} {scene}");
    }
}
