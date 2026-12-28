//! Writing what was made of a film: a film with its sound, or a folder of
//! pictures; and laying a picture into a frame as if it were part of the scene.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use bhippi_draw::Pic;
use bhippi_draw::pic::{Blend, over};

use crate::clip::{Frames, ONLY_VIDEO, Stopped, ffmpeg, is_video};
use crate::files::{bring, frame, store};
use crate::geo::{P, pieces};
use crate::point::Pose;
use crate::written::corners_to;
use crate::{Place, Problem};

/// The kinds of film that are written.
pub const FILMS: [&str; 2] = [".mp4", ".mov"];

/// Frames on their way into a file or a folder.
pub struct Film {
    place: Place,
    name: String,
    replace: bool,
    size: [usize; 2],
    way: Way,
    count: usize,
}

enum Way {
    /// Pictures `0001.png` and on, numbered as in the film they come from.
    Folder {
        first: usize,
    },
    Film {
        ffmpeg: Running,
        dir: tempfile::TempDir,
        to: PathBuf,
        file: &'static str,
    },
}

/// FFmpeg at work; a film that is given up does not leave it running.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What a film is made with: its size, pictures a second, the number of its
/// first frame, and a film whose sound goes along with where that begins and
/// how long it lasts.
struct With {
    size: [usize; 2],
    fps: f64,
    first: usize,
    sound: Option<(PathBuf, f64, f64)>,
}

impl Film {
    /// `of` is where the frames came from: its rate and its sound go along.
    pub fn begin(
        place: &Place,
        name: &str,
        replace: bool,
        of: &Frames,
        source: &str,
    ) -> Result<Self, Problem> {
        let fps = of.fps.unwrap_or(24.0);
        let sound = is_video(source).then(|| place.read(source)).transpose()?;
        let sound = sound.map(|s| (s, (of.first - 1) as f64 / fps, of.count as f64 / fps));
        Self::start(place, name, replace, With { size: of.size, fps, first: of.first, sound })
    }

    /// A film without sound that comes from no other.
    pub fn silent(
        place: &Place,
        name: &str,
        replace: bool,
        size: [usize; 2],
        fps: f64,
    ) -> Result<Self, Problem> {
        Self::start(place, name, replace, With { size, fps, first: 1, sound: None })
    }

    fn start(place: &Place, name: &str, replace: bool, of: With) -> Result<Self, Problem> {
        let low = name.to_lowercase();
        let Some(end) = FILMS.iter().find(|e| low.ends_with(**e)) else {
            if low.rsplit(['/', '\\']).next().is_some_and(|n| n.contains('.')) {
                return Err(Problem::new(
                    "bad_value",
                    format!("{name} is no kind of film that is written here."),
                    "Write to a .mp4 or .mov file, or to a folder for single PNG frames.",
                ));
            }
            return Ok(Self {
                place: place.clone(),
                name: name.trim_end_matches(['/', '\\']).into(),
                replace,
                size: of.size,
                way: Way::Folder { first: of.first },
                count: 0,
            });
        };
        let to = place.write(name, &FILMS, replace)?;
        let dir =
            tempfile::tempdir().map_err(|e| Problem::new("write_failed", e.to_string(), ""))?;
        let file = if *end == ".mov" { "film.mov" } else { "film.mp4" };
        let [w, h] = of.size;
        let mut cmd = ffmpeg();
        cmd.current_dir(dir.path()).stdin(Stdio::piped());
        cmd.args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{w}x{h}"),
            "-r",
            &format!("{:.6}", of.fps),
            "-i",
            "pipe:0",
        ]);
        if let Some((sound, from, long)) = &of.sound {
            cmd.args(ONLY_VIDEO);
            cmd.args(["-ss", &format!("{from:.6}"), "-t", &format!("{long:.6}")]);
            cmd.arg("-i")
                .arg(sound)
                .args(["-map", "0:v:0", "-map", "1:a:0?", "-c:a", "aac", "-b:a", "256k"]);
        }
        // Films need even sides; a missing row or column is doubled.
        cmd.args([
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "3",
            "-movflags",
            "+faststart",
            file,
        ]);
        let child = cmd.spawn().map_err(|_| Stopped::Missing.problem(name))?;
        let ffmpeg = Running(child);
        Ok(Self {
            place: place.clone(),
            name: name.into(),
            replace,
            size: of.size,
            way: Way::Film { ffmpeg, dir, to, file },
            count: 0,
        })
    }

    pub fn add(&mut self, p: &Pic) -> Result<(), Problem> {
        if [p.w, p.h] != self.size {
            return Err(Problem::new("bad_value", "A frame has another size than the film.", ""));
        }
        match &mut self.way {
            Way::Folder { first } => {
                let to = self.place.write(
                    &format!("{}/{:04}.png", self.name, *first + self.count),
                    &[".png"],
                    self.replace,
                )?;
                store(&to, &frame(p)?)?;
            }
            Way::Film { ffmpeg: Running(child), .. } => {
                let bytes: Vec<u8> = p.px.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
                let gone = child.stdin.as_mut().is_none_or(|i| i.write_all(&bytes).is_err());
                if gone {
                    return Err(Problem::new(
                        "write_failed",
                        "FFmpeg stopped while the film was written.",
                        "Write to a folder instead: out=NAME without an ending gives PNG frames.",
                    ));
                }
            }
        }
        self.count += 1;
        Ok(())
    }

    /// Finishes the file and gives its name.
    pub fn done(self) -> Result<String, Problem> {
        let Way::Film { mut ffmpeg, dir, to, file } = self.way else {
            return Ok(format!("{}/ ({} pictures)", self.name, self.count));
        };
        let child = &mut ffmpeg.0;
        drop(child.stdin.take());
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            match child.try_wait() {
                Ok(Some(s)) if s.success() => break,
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(15)),
                _ => {
                    return Err(Problem::new(
                        "write_failed",
                        "FFmpeg could not finish the film.",
                        "Write to a folder instead: out=NAME without an ending gives PNG frames.",
                    ));
                }
            }
        }
        bring(&dir.path().join(file), &to)?;
        Ok(self.place.named(&to))
    }
}

/// A picture and its halves, to be laid down small without flicker.
pub struct Card {
    sizes: Vec<Pic>,
}

impl Card {
    pub fn new(p: Pic) -> Self {
        let mut sizes = vec![p];
        while let Some(half) = sizes.last().filter(|p| p.w.min(p.h) > 1).map(halved) {
            sizes.push(half);
        }
        Self { sizes }
    }

    pub fn size(&self) -> [usize; 2] {
        [self.sizes[0].w, self.sizes[0].h]
    }

    /// The colour at a place of the largest size, seen as small as it is shown.
    fn at(&self, p: P, small: f64) -> [f32; 4] {
        let level = small.max(1.0).log2().min((self.sizes.len() - 1) as f64);
        let (low, part) = (level.floor() as usize, level.fract() as f32);
        let one = |l: usize| {
            let s = &self.sizes[l.min(self.sizes.len() - 1)];
            let k = [s.w as f64 / self.sizes[0].w as f64, s.h as f64 / self.sizes[0].h as f64];
            let (i, w) = crate::planes::corners(
                s.w,
                s.h,
                (p[0] * k[0] - 0.5) as f32,
                (p[1] * k[1] - 0.5) as f32,
            );
            // See-through pixels have no colour of their own.
            let mut out = [0f32; 4];
            for n in 0..4 {
                let c = s.px[i[n]].map(f32::from);
                let a = w[n] * c[3] / 255.0;
                (0..3).for_each(|k| out[k] += a * c[k]);
                out[3] += a;
            }
            out
        };
        let (a, b) = (one(low), if part > 0.0 { one(low + 1) } else { [0.0; 4] });
        let c: [f32; 4] = std::array::from_fn(|k| a[k] * (1.0 - part) + b[k] * part);
        if c[3] < 1e-4 { [0.0; 4] } else { [c[0] / c[3], c[1] / c[3], c[2] / c[3], c[3]] }
    }

    /// Lays it onto a frame with its corners on four places, from its top left
    /// one round to the right. `cover` says how much of each pixel is free.
    pub fn lay(&self, onto: &mut Pic, corners: [P; 4], blend: Blend, solid: f32) {
        let [w, h] = self.size().map(|v| v as f64);
        let Some(back) = corners_to(corners, [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]) else {
            return;
        };
        let (lo, hi) = corners.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
        });
        let area = crate::geo::surface(&corners);
        let side = if area >= 0.0 { 1.0 } else { -1.0 };
        for y in (lo[1].floor() - 1.0).max(0.0) as usize
            ..(hi[1].ceil() + 2.0).clamp(0.0, onto.h as f64) as usize
        {
            for x in (lo[0].floor() - 1.0).max(0.0) as usize
                ..(hi[0].ceil() + 2.0).clamp(0.0, onto.w as f64) as usize
            {
                let at = [x as f64, y as f64];
                // How much of the pixel lies inside: its distance to each side.
                let inside = pieces(&corners, true)
                    .map(|(a, b)| {
                        let d = [b[0] - a[0], b[1] - a[1]];
                        side * (d[0] * (at[1] - a[1]) - d[1] * (at[0] - a[0]))
                            / d[0].hypot(d[1]).max(1e-9)
                    })
                    .fold(f64::MAX, f64::min);
                let much = (inside + 0.5).clamp(0.0, 1.0) as f32;
                if much <= 0.0 {
                    continue;
                }
                let p = put(&back, at);
                let (px, py) = (put(&back, [at[0] + 1.0, at[1]]), put(&back, [at[0], at[1] + 1.0]));
                let small = ((px[0] - p[0]) * (py[1] - p[1]) - (px[1] - p[1]) * (py[0] - p[0]))
                    .abs()
                    .sqrt();
                let c = self.at([p[0].clamp(0.0, w), p[1].clamp(0.0, h)], small);
                let i = y * onto.w + x;
                let c = [c[0], c[1], c[2], 255.0 * c[3] * much * solid]
                    .map(|v| v.round().clamp(0.0, 255.0) as u8);
                onto.px[i] = over(onto.px[i], c, 1.0, blend);
            }
        }
    }

    /// The same, but behind what a mask shows white.
    pub fn lay_behind(
        &self,
        onto: &mut Pic,
        corners: [P; 4],
        blend: Blend,
        solid: f32,
        front: Option<&Pic>,
    ) {
        let Some(front) = front else { return self.lay(onto, corners, blend, solid) };
        let before = onto.px.clone();
        self.lay(onto, corners, blend, solid);
        for ((p, b), m) in onto.px.iter_mut().zip(before).zip(&front.px) {
            let k = f32::from(m[0]) * f32::from(m[3]) / 65025.0;
            (0..3).for_each(|n| {
                p[n] = (f32::from(p[n]) * (1.0 - k) + f32::from(b[n]) * k).round() as u8
            });
        }
    }
}

/// Masks of what stands in front of a picture: one for each frame of a film,
/// or one for all.
pub fn masks(place: &Place, name: &str, of: &Frames) -> Result<Frames, Problem> {
    let all = Frames::open(place, &[name], None, None)?;
    if all.size == of.size && (all.count == 1 || all.count >= of.count) {
        return Ok(all);
    }
    Err(Problem::new(
        "bad_value",
        format!(
            "{name} does not fit the film: {} pictures of {} by {}.",
            all.count, all.size[0], all.size[1]
        ),
        "One mask for each frame, or a single one for all, as large as the film.",
    ))
}

fn put(m: &Pose, p: P) -> P {
    m.put(p)
}

fn halved(p: &Pic) -> Pic {
    let (w, h) = (p.w.div_ceil(2), p.h.div_ceil(2));
    crate::canvas::resized(p, [0.0, 0.0, p.w as f64, p.h as f64], w, h)
}

/// A frame as seen after a change of view: `from` says where each new pixel
/// lies in the old picture. Outside of it the edge goes on.
pub fn seen_from(p: &Pic, from: &Pose) -> Pic {
    let rows = crate::planes::shared(p.h.div_ceil(48), |part| {
        let mut out = Vec::with_capacity(48 * p.w);
        for y in part * 48..((part + 1) * 48).min(p.h) {
            for x in 0..p.w {
                let [u, v] = from.put([x as f64, y as f64]);
                out.push(between(p, u, v));
            }
        }
        out
    });
    Pic { w: p.w, h: p.h, px: rows.concat() }
}

/// A colour between pixels, smooth and as sharp as before (cubic).
fn between(p: &Pic, u: f64, v: f64) -> [u8; 4] {
    let (u, v) = (u.clamp(0.0, (p.w - 1) as f64), v.clamp(0.0, (p.h - 1) as f64));
    let (x0, y0) = (u.floor(), v.floor());
    let (kx, ky) = (crate::point::cubic((u - x0) as f32), crate::point::cubic((v - y0) as f32));
    let at = |v: f64, k: usize, n: usize| (v as i64 + k as i64 - 1).clamp(0, n as i64 - 1) as usize;
    let mut out = [0f32; 3];
    for (j, ky) in ky.iter().enumerate() {
        let row = at(y0, j, p.h) * p.w;
        for (i, kx) in kx.iter().enumerate() {
            let c = p.px[row + at(x0, i, p.w)];
            (0..3).for_each(|k| out[k] += kx * ky * f32::from(c[k]));
        }
    }
    let c = out.map(|v| v.round().clamp(0.0, 255.0) as u8);
    [c[0], c[1], c[2], 255]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::far;

    #[test]
    fn a_card_lies_where_its_corners_say() {
        // Four coloured quarters, laid down small and leaning.
        let px = (0..64 * 64).map(|i| match (i % 64 < 32, i / 64 < 32) {
            (true, true) => [255, 0, 0, 255],
            (false, true) => [0, 255, 0, 255],
            (false, false) => [0, 0, 255, 255],
            _ => [255, 255, 0, 255],
        });
        let card = Card::new(Pic { w: 64, h: 64, px: px.collect() });
        let mut on = crate::canvas::blank(200, 160, [128, 128, 128, 255]);
        let corners = [[40.0, 30.0], [150.0, 42.0], [140.0, 130.0], [30.0, 110.0]];
        card.lay(&mut on, corners, Blend::Normal, 1.0);
        let m = corners_to([[0.0, 0.0], [64.0, 0.0], [64.0, 64.0], [0.0, 64.0]], corners).unwrap();
        for (p, c) in [
            ([16.0, 16.0], [255, 0, 0]),
            ([48.0, 16.0], [0, 255, 0]),
            ([48.0, 48.0], [0, 0, 255]),
            ([16.0, 48.0], [255, 255, 0]),
        ] {
            let [x, y] = m.put(p).map(|v| v.round() as usize);
            assert_eq!(on.px[y * 200 + x][..3], c);
        }
        // The covered surface is right to a part of a pixel.
        let gray = |c: &[u8; 4]| c[..3] == [128, 128, 128];
        let much = on.px.iter().filter(|c| !gray(c)).count() as f64;
        let (area, round) = (
            crate::geo::surface(&corners).abs(),
            (0..4).map(|k| far(corners[k], corners[(k + 1) % 4])).sum::<f64>(),
        );
        assert!((much - area).abs() < round, "{much} of {area}");
    }

    #[test]
    fn a_frame_seen_from_beside_moves_by_parts_of_pixels() {
        let wave = |x: f64, y: f64| 128.0 + 60.0 * (x * 0.21).sin() + 50.0 * (y * 0.17).cos();
        let p = Pic {
            w: 90,
            h: 70,
            px: (0..90 * 70)
                .map(|i| {
                    let v = wave((i % 90) as f64, (i / 90) as f64).round() as u8;
                    [v, v, v, 255]
                })
                .collect(),
        };
        let q = seen_from(&p, &Pose([[1.0, 0.0, 2.37], [0.0, 1.0, -1.64], [0.0, 0.0, 1.0]]));
        for y in 5..60 {
            for x in 5..80 {
                let e = f64::from(q.px[y * 90 + x][0]) - wave(x as f64 + 2.37, y as f64 - 1.64);
                assert!(e.abs() < 1.6, "{e} at {x},{y}");
            }
        }
    }
}
