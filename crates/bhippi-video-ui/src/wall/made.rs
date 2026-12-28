//! Videos that can be edited, as cards on the wall. Nothing was ever filmed
//! of them: their pictures are drawn like the tiles of the library, from the
//! looks of the films in them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bhippi_film::copy::{Cache, Strip};
use bhippi_film::play::within;
use bhippi_film::reader::{By, Facts, Kind};
use bhippi_film::ticks;
use bhippi_film::work::{self, Job, State};
use bhippi_video::doc::{Origin, Source};
use bhippi_video::seen::{Eye, Seen};
use bhippi_video::store::last_by;
use bhippi_video::{Id, Video, file};
use gpui::RenderImage;

use super::ROOM;
use super::find::{Found, Known, Name};
use crate::copies;
use crate::cut::footage::there;
use crate::little::{Little, Show, draw};
use crate::stage::locked;

/// So many moments are looked at to find the one that stands for all of it,
/// and so large.
const TRIES: usize = 12;
const TRY: [u32; 2] = [96, 96];

/// A video as it lies in its file, and the looks of what is in it as far as
/// somebody needed them.
pub(super) struct Made {
    video: Arc<Video>,
    eye: Eye,
    base: PathBuf,
    copies: PathBuf,
    /// Films that cannot be read.
    failed: HashSet<PathBuf>,
    strips: Mutex<HashMap<Id, Option<Arc<Strip>>>>,
}

/// What came of asking for its picture.
pub(super) enum Got {
    Picture(Arc<RenderImage>, Known),
    /// There is nothing in it yet.
    Empty(Known),
    /// These are being looked at first.
    Later(Vec<PathBuf>),
    /// Its text has a mistake.
    Never,
}

impl Made {
    /// Reads the disk.
    pub fn read(path: &Path, copies: PathBuf, failed: HashSet<PathBuf>) -> Option<Arc<Self>> {
        let text = std::fs::read_to_string(path).ok()?;
        let video = Arc::new(file::read(&text).ok()?.video);
        let base = path.parent().unwrap_or(path).to_path_buf();
        Some(Arc::new(Self {
            eye: Eye::new(video.clone()),
            video,
            base,
            copies,
            failed,
            strips: Mutex::default(),
        }))
    }

    /// How many pictures it has.
    pub fn end(&self) -> i64 {
        self.video.main.end()
    }

    /// So many of the files its clips show are not there.
    fn missing(&self) -> usize {
        let clips = self.video.places().flat_map(|(_, place)| place.clips());
        let used: HashSet<&Id> = clips.filter_map(|(_, c)| c.source()).collect();
        let gone = |s: &&Arc<Source>| {
            matches!(s.origin, Origin::File(_))
                && used.contains(&s.id)
                && !there(&self.base, s.origin.path()).is_file()
        };
        self.video.sources.iter().filter(gone).count()
    }

    /// The looks of all that is seen at these moments, or which of them have
    /// to be made first. What cannot be read is left out.
    fn shows(&self, seen: &[Seen]) -> Result<Vec<(Id, Show)>, Vec<PathBuf>> {
        let mut needed: BTreeSet<&Id> = BTreeSet::new();
        let mut sources: Vec<&Arc<Source>> = Vec::new();
        for s in seen {
            s.sources(&mut |_, source, _| {
                if needed.insert(&source.id) {
                    sources.push(source);
                }
            });
        }
        let mut strips = locked(&self.strips);
        let mut waits = Vec::new();
        let mut shows = Vec::new();
        for source in sources {
            if !strips.contains_key(&source.id) {
                match self.strip(source) {
                    Ok(strip) => drop(strips.insert(source.id.clone(), strip)),
                    Err(path) => waits.push(path),
                }
            }
            if let Some(Some(strip)) = strips.get(&source.id) {
                shows.push((source.id.clone(), Show::Film(strip.clone())));
            }
        }
        if waits.is_empty() { Ok(shows) } else { Err(waits) }
    }

    /// The pictures of one film: all of them where there is a copy, or a few.
    fn strip(&self, source: &Source) -> Result<Option<Arc<Strip>>, PathBuf> {
        let path = there(&self.base, source.origin.path());
        let Ok(entry) = Cache::new(self.copies.clone(), u64::MAX).entry(&path) else {
            return Ok(None);
        };
        let open = || Strip::open(&entry.pictures()).ok().or_else(|| entry.look()).map(Arc::new);
        if let Some(strip) = open() {
            return Ok(Some(strip));
        }
        if self.failed.contains(&path) {
            return Ok(None);
        }
        let kind = work::Kind::Look;
        match copies::want(&Job { kind, path: path.clone(), copies: self.copies.clone() }) {
            State::Done(_) => Ok(open()),
            State::Failed(_) => Ok(None),
            _ => Err(path),
        }
    }

    /// This picture of it.
    pub async fn draw(&self, at: i64) -> Option<Arc<RenderImage>> {
        let shows = self.shows(&[self.eye.seen(None, at as f64, &())]).ok()?;
        let little = Little::of(self.video.clone(), None, shows);
        draw(little, at as f64, within(self.video.size, ROOM)).await
    }

    /// The picture that tells the most, rather from the front: the end gives
    /// things away.
    async fn best(&self) -> Result<i64, Vec<PathBuf>> {
        let end = self.end();
        let at = |i: usize| ((2 * i + 1) as i64 * end) / (2 * TRIES) as i64;
        let mut all: Vec<i64> = (0..TRIES).map(at).collect();
        all.dedup();
        let seen: Vec<Seen> = all.iter().map(|at| self.eye.seen(None, *at as f64, &())).collect();
        let little = Little::of(self.video.clone(), None, self.shows(&seen)?);
        let size = within(self.video.size, TRY);
        let mut best = (0, f32::MIN);
        for (i, at) in all.iter().enumerate() {
            let Some(image) = draw(little.clone(), *at as f64, size).await else { continue };
            let worth = image.as_bytes(0).map_or(0.0, |b| worth(b, size[0] as usize));
            let good = worth * (1.0 - 0.35 * i as f32 / all.len() as f32);
            if good > best.1 {
                best = (*at, good);
            }
        }
        Ok(best.0)
    }

    /// What a card says of it, as if it were a film.
    fn known(&self, found: &Found, poster: i64, missing: usize) -> Known {
        let v = &self.video;
        let rate = v.rate.per_second();
        let facts = Facts {
            kind: Kind::Film,
            size: v.size,
            rate,
            uneven: false,
            pictures: None,
            end: ticks::begin(self.end(), v.rate),
            codec: String::new(),
            bits: 8,
            sound: None,
            by: By::Windows,
        };
        // Not everything that is written there was done by somebody.
        let by = last_by(&found.path).filter(|(who, _)| !["text", "start"].contains(&&*who.key));
        let by = by.map(|(who, _)| who.name.to_string()).filter(|b| !b.is_empty());
        let name = Name { name: v.name.to_string(), by, missing };
        Known::new(found, String::new(), poster as usize, facts).named(name)
    }
}

/// How much there is to see: light and dark, and edges.
fn worth(bgra: &[u8], wide: usize) -> f32 {
    let pixels = bgra.as_chunks::<4>().0;
    let light: Vec<f32> = pixels
        .iter()
        .map(|p| f32::from(p[0]) * 0.07 + f32::from(p[1]) * 0.72 + f32::from(p[2]) * 0.21)
        .collect();
    let n = light.len().max(1) as f32;
    let mean = light.iter().sum::<f32>() / n;
    let spread = light.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n;
    let along = light.chunks(wide.max(1)).flat_map(|r| r.windows(2).map(|a| (a[0] - a[1]).abs()));
    let down = light.iter().zip(light.iter().skip(wide)).map(|(a, b)| (a - b).abs());
    let edges = along.chain(down).sum::<f32>() / n;
    let colour: f32 = pixels
        .iter()
        .map(|p| f32::from(p[..3].iter().max().unwrap_or(&0) - p[..3].iter().min().unwrap_or(&0)))
        .sum::<f32>()
        / n;
    // Neither black nor blown out.
    let middle = 1.0 - ((mean - 110.0).abs() / 136.0).powi(2);
    middle * (spread.sqrt() / 64.0 + edges / 24.0 + colour / 96.0)
}

/// Its picture, and what is known of it. Reads the disk.
pub(super) async fn fetch(
    found: &Found,
    known: Option<&Known>,
    copies: PathBuf,
    failed: HashSet<PathBuf>,
) -> Got {
    let Some(made) = Made::read(&found.path, copies, failed) else { return Got::Never };
    let missing = made.missing();
    if made.end() == 0 {
        return Got::Empty(made.known(found, 0, missing));
    }
    // With other files there another picture may tell more.
    let known = match known.filter(|k| k.missing() == missing) {
        Some(known) => known.clone(),
        None => match made.best().await {
            Ok(at) => made.known(found, at, missing),
            Err(waits) => return Got::Later(waits),
        },
    };
    let at = known.poster as i64;
    if let Err(waits) = made.shows(&[made.eye.seen(None, at as f64, &())]) {
        return Got::Later(waits);
    }
    made.draw(at).await.map_or(Got::Never, |image| Got::Picture(image, known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_on_a_picture_tells_more_than_black() {
        let size = 32;
        let paint = |f: &dyn Fn(usize, usize) -> [u8; 3]| -> f32 {
            let all: Vec<u8> = (0..size * size)
                .flat_map(|i| {
                    let [r, g, b] = f(i % size, i / size);
                    [b, g, r, 255]
                })
                .collect();
            worth(&all, size)
        };
        let black = paint(&|_, _| [0; 3]);
        let white = paint(&|_, _| [255; 3]);
        let sky = |y: usize| [90 - y as u8, 70, 90 + 2 * y as u8];
        let evening = paint(&|_, y| sky(y));
        let titled = paint(&|x, y| if y == 16 && x % 4 < 2 { [250; 3] } else { sky(y) });
        assert!(black <= 0.01 && white <= 0.6, "{black} {white}");
        assert!(evening > white && titled > evening, "{evening} {titled}");
    }
}
