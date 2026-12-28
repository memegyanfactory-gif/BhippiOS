//! How many bits a file gets, and so about how large it will be.

use bhippi_video::doc::Video;
use bhippi_video::time::Rate;

use super::{File, Format, Quality};

/// Bits for one pixel of one picture at 30 a second: small, good, best.
const PIXEL: [f64; 3] = [0.05, 0.095, 0.19];
/// Sound, in bits a second: the steps Windows' encoder knows.
const SOUND: [u32; 4] = [96_000, 128_000, 160_000, 192_000];
/// Bytes for one pixel of a GIF: small, good, best. Measured with the shots of
/// a trailer; still ones need half of it, noise three times as much.
const GIF: [f64; 3] = [0.14, 0.2, 0.28];
/// Boxes and lists of a file, for each second.
const AROUND: f64 = 1_100.0;
/// A megabyte as shops and websites count it.
const MB: f64 = 1e6;

/// Which of three steps a quality is closest to.
fn step(q: Quality) -> usize {
    match q {
        Quality::Small => 0,
        Quality::Good => 1,
        _ => 2,
    }
}

/// How much less a codec needs for the same.
fn saves(f: Format) -> f64 {
    match f {
        Format::Hevc | Format::Webm => 0.72,
        Format::Av1 => 0.6,
        _ => 1.0,
    }
}

/// How much more an old one takes, and the packets around it.
fn older(f: Format) -> f64 {
    match f {
        Format::Avi => 1.7,
        Format::Wmv | Format::Mpg => 2.0,
        Format::Ts => 1.06,
        _ => 1.0,
    }
}

/// What the pictures and the sound of a file get, in bits a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bits {
    pub picture: u32,
    pub sound: u32,
}

impl Bits {
    /// `seconds`: how long it is, for those that have to fit somewhere.
    pub fn of(file: &File, rate: Rate, seconds: f64) -> Self {
        let q = file.quality;
        if !file.format.has_picture() {
            let near = |k: f64| SOUND.into_iter().rev().find(|s| f64::from(*s) <= k);
            let sound = match q {
                Quality::Rate(k) => near(f64::from(k) * 1e3),
                Quality::Under(mb) => near(mb * MB * 8.0 / seconds.max(0.1) - AROUND),
                _ => Some([SOUND[0], SOUND[2], SOUND[3]][step(q)]),
            };
            return Self { picture: 0, sound: sound.unwrap_or(SOUND[0]) };
        }
        let [w, h] = file.sized().map(f64::from);
        // Twice as many pictures lie closer together and need less each.
        let usual =
            |i: usize| w * h * (rate.per_second() * 30.0).sqrt() * PIXEL[i] * saves(file.format);
        // Below this an encoder leaves out pictures.
        let least = (w * h * rate.per_second() * 0.004).max(20_000.0);
        let sound = [SOUND[0], SOUND[2], SOUND[3]][step(q)];
        let (picture, sound) = match q {
            Quality::Rate(k) => (f64::from(k) * 1e3, sound),
            Quality::Under(mb) => {
                let all = mb * MB * 8.0 / seconds.max(0.1) - AROUND;
                // The sound gets about an eighth of it.
                let near = |s: &u32| f64::from(*s) <= all / 8.0;
                let sound = SOUND.into_iter().rev().find(near).unwrap_or(SOUND[0]);
                ((all - f64::from(sound)) * 0.94, sound)
            }
            _ => (usual(step(q)), sound),
        };
        // More than this nobody sees, and few devices play.
        let most = (usual(2) * 4.0).clamp(4e6, 400e6);
        let most = if matches!(q, Quality::Under(_)) { usual(2) } else { most };
        Self { picture: picture.clamp(least, most.max(least)) as u32, sound }
    }
}

/// About how many bytes a file will have. Right within a factor of two for
/// most films; a still picture stays far below it, and noise far above.
pub fn weigh(file: &File, video: &Video) -> u64 {
    let [from, to] = file.part.unwrap_or([0, video.main.end()]);
    let seconds = video.rate.seconds((to - from).max(0));
    let rate = file.rated(video.rate);
    let [w, h] = file.sized().map(f64::from);
    let pictures = seconds * rate.per_second();
    let pixels = w * h * pictures;
    let bits = Bits::of(file, rate, seconds);
    let sound = |bits: f64| if file.format.has_sound() { seconds * bits / 8.0 } else { 0.0 };
    // The larger a picture, the less there is in each of its pixels.
    let detail = (1920.0 * 1080.0 / (w * h).max(1.0)).powf(0.3).clamp(0.5, 3.0);
    let all = match file.format {
        Format::Gif => 1_000.0 + pixels * GIF[step(file.quality)],
        Format::Webp => 1_000.0 + pixels * [0.02, 0.035, 0.07][step(file.quality)] * detail,
        Format::Apng => 1_000.0 + pixels * 0.9,
        Format::Png => pixels * 0.55 * detail,
        Format::Jpeg => pixels * [0.12, 0.2, 0.4][step(file.quality)] * detail,
        Format::Wav | Format::Aiff => 68.0 + sound(48_000.0 * 48.0),
        Format::Wav16 => 44.0 + sound(48_000.0 * 32.0),
        Format::Flac => sound(48_000.0 * 48.0) * 0.6,
        // 220 million bits a second for Full HD at 30 is the most.
        Format::ProRes => pixels * 3.0 / 8.0 + sound(48_000.0 * 48.0),
        Format::Dnxhr => pixels * [0.09, 0.29, 0.44][step(file.quality)] + sound(48_000.0 * 48.0),
        Format::Lossless => pixels * 0.35 * detail + sound(48_000.0 * 48.0) * 0.6,
        f if f.is_sound() => sound(f64::from(bits.sound) + AROUND),
        f => sound(f64::from(bits.picture) * older(f) + f64::from(bits.sound) + AROUND),
    };
    let all = match file.quality {
        Quality::Under(mb) if !file.format.is_folder() => all.min(mb * MB),
        _ => all,
    };
    all as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(quality: Quality) -> File {
        let mut f = File::new("a.mp4", [1920, 1080], Format::H264);
        f.quality = quality;
        f
    }

    #[test]
    fn better_is_larger_and_newer_is_smaller() {
        let rate = |q| Bits::of(&film(q), Rate::USUAL, 36.0).picture;
        assert_eq!(rate(Quality::Good), 5_909_760);
        assert!(rate(Quality::Small) < rate(Quality::Good) && rate(Quality::Good) < 6_000_000);
        assert_eq!(rate(Quality::Rate(9_000)), 9_000_000);
        let fast = Bits::of(&film(Quality::Good), Rate::new(60, 1).unwrap(), 36.0).picture;
        assert!(fast > rate(Quality::Good) * 13 / 10 && fast < rate(Quality::Good) * 15 / 10);
        let mut hevc = film(Quality::Good);
        hevc.format = Format::Hevc;
        assert!(Bits::of(&hevc, Rate::USUAL, 36.0).picture < rate(Quality::Good) * 3 / 4);
    }

    #[test]
    fn it_fits_under_a_size() {
        for (mb, seconds) in [(25.0, 36.0), (8.0, 60.0), (100.0, 600.0)] {
            let b = Bits::of(&film(Quality::Under(mb)), Rate::USUAL, seconds);
            let all = f64::from(b.picture + b.sound) * seconds / 8.0 / MB;
            assert!(all < mb * 0.97 && (all > mb * 0.85 || b.picture > 11_000_000), "{all} {b:?}");
        }
        // No more than the best there is, however much room.
        let b = Bits::of(&film(Quality::Under(4_000.0)), Rate::USUAL, 10.0);
        assert_eq!(b.picture, Bits::of(&film(Quality::Best), Rate::USUAL, 10.0).picture);
        // Too little room: as little as it can be.
        let b = Bits::of(&film(Quality::Under(0.1)), Rate::USUAL, 600.0);
        assert_eq!((b.picture, b.sound), (248_832, 96_000));
    }
}
