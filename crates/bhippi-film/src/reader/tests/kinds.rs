//! Every kind of file people have comes in: made of the test film by FFmpeg,
//! where that is installed, and read as any other.

use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use super::*;
use crate::export::tests::Folder;
use crate::found::is_film;

/// What its name ends with, and how it is made. All pictures are 144 × 96, as
/// some of these only know sizes that can be divided by sixteen.
const FILMS: &[(&str, &str)] = &[
    ("avi", "-c:v mpeg4 -q:v 2 -c:a libmp3lame"),
    ("xvid.avi", "-c:v mpeg4 -bf 2 -q:v 2 -c:a libmp3lame"),
    ("x264.avi", "-c:v libx264 -crf 10 -bf 3 -c:a libmp3lame"),
    ("divx", "-c:v msmpeg4 -q:v 2 -c:a libmp3lame -f avi"),
    ("mjpeg.avi", "-c:v mjpeg -q:v 2 -c:a pcm_s16le"),
    ("wmv", "-c:v wmv2 -q:v 2 -c:a wmav2"),
    ("asf", "-c:v wmv1 -q:v 2 -c:a wmav2"),
    ("mpg", "-c:v mpeg2video -q:v 2 -c:a mp2 -f vob"),
    ("mpeg", "-c:v mpeg1video -q:v 2 -c:a mp2 -f mpeg"),
    ("vob", "-c:v mpeg2video -q:v 2 -c:a ac3 -f vob"),
    ("m2ts", "-c:v libx264 -crf 10 -c:a ac3 -f mpegts -mpegts_m2ts_mode 1"),
    (
        "late.m2ts",
        "-c:v libx264 -crf 10 -c:a ac3 -bsf:v setts=pts=PTS+0.4/TB:dts=DTS+0.4/TB -f mpegts",
    ),
    ("flv", "-c:v flv1 -q:v 2 -c:a libmp3lame -ar 44100"),
    ("f4v", "-c:v libx264 -crf 10 -c:a aac -f mp4"),
    ("m4v", "-c:v libx264 -crf 10 -c:a aac -f mp4"),
    ("3gp", "-c:v mpeg4 -q:v 2 -c:a aac -f 3gp"),
    ("3g2", "-c:v libx264 -crf 10 -c:a aac -f 3g2"),
    ("ogv", "-c:v libtheora -q:v 10 -c:a libvorbis"),
    ("ogm", "-c:v libtheora -q:v 10 -c:a libvorbis -f ogg"),
    ("mxf", "-c:v mpeg2video -q:v 2 -c:a pcm_s16le -f mxf"),
    ("mkv", "-c:v ffv1 -c:a flac"),
    ("mk3d", "-c:v libx264 -crf 10 -c:a libopus -f matroska"),
    ("webm", "-c:v libvpx -crf 4 -b:v 4M -c:a libvorbis"),
    ("av1.webm", "-c:v libsvtav1 -preset 10 -crf 10 -c:a libopus"),
    ("mov", "-c:v prores_ks -c:a pcm_s16le"),
    ("dnxhr.mov", "-c:v dnxhd -profile:v dnxhr_hq -pix_fmt yuv422p -s 288x192 -c:a pcm_s24le"),
    ("qt", "-c:v qtrle -c:a pcm_s16le -f mov"),
    ("nut", "-c:v ffv1 -c:a pcm_s16le -f nut"),
    ("ivf", "-c:v libvpx-vp9 -crf 10 -b:v 0 -an -f ivf"),
    ("y4m", "-an -f yuv4mpegpipe"),
    ("h264", "-c:v libx264 -crf 10 -bf 0 -an -f h264"),
    ("hevc", "-c:v libx265 -crf 8 -x265-params bframes=0:log-level=error -an -f hevc"),
    ("m2v", "-c:v mpeg2video -q:v 2 -an -f mpeg2video"),
    ("rm", "-c:v rv20 -q:v 2 -c:a ac3 -f rm"),
    ("wtv", "-c:v mpeg2video -q:v 2 -c:a mp2 -f wtv"),
];

const SOUNDS: &[(&str, &str)] = &[
    ("mp3", "-c:a libmp3lame"),
    ("mp2", "-c:a mp2"),
    ("wav", "-c:a pcm_f32le"),
    ("w64", "-c:a pcm_s16le"),
    ("ogg", "-c:a libvorbis"),
    ("oga", "-c:a flac"),
    ("opus", "-c:a libopus"),
    ("weba", "-c:a libopus -f webm"),
    ("flac", "-c:a flac"),
    ("m4a", "-c:a alac"),
    ("m4b", "-c:a aac -f ipod"),
    ("m4r", "-c:a aac -f ipod"),
    ("aac", "-c:a aac -f adts"),
    ("mka", "-c:a ac3 -f matroska"),
    ("wma", "-c:a wmav2"),
    ("aif", "-c:a pcm_s24be"),
    ("aifc", "-c:a pcm_s16le -f aiff"),
    ("au", "-c:a pcm_s16be"),
    ("ac3", "-c:a ac3"),
    ("eac3", "-c:a eac3"),
    ("dts", "-c:a dca -strict -2"),
    ("amr", "-c:a libopencore_amrnb -ar 8000 -ac 1"),
    ("caf", "-c:a pcm_s16be"),
    ("wv", "-c:a wavpack"),
    ("tta", "-c:a tta"),
];

const PICTURES: &[(&str, &str)] = &[
    ("tif", "-c:v tiff"),
    ("tga", "-c:v targa"),
    ("bmp", "-c:v bmp"),
    ("webp", "-c:v libwebp -lossless 1"),
    ("ppm", "-c:v ppm"),
    ("qoi", "-c:v qoi"),
    ("exr", "-c:v exr -pix_fmt gbrpf32le"),
    ("hdr", "-c:v hdr -pix_fmt gbrpf32le"),
    ("dpx", "-c:v dpx -pix_fmt gbrp10be"),
    ("pcx", "-c:v pcx"),
    ("jxl", "-c:v libjxl -distance 0"),
    ("jp2", "-c:v libopenjpeg"),
    ("avif", "-c:v libsvtav1 -crf 5 -still-picture 1 -f avif"),
];

/// Runs FFmpeg. False: this one cannot make it.
fn made(exe: &Path, args: &str, to: &Path) -> bool {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films/numbers.mp4");
    let mut run = Command::new(exe);
    run.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"]).arg(from);
    run.args(args.split_whitespace()).arg(to);
    let out = run.output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() && !said.contains("Unknown encoder") {
        panic!("{}: {said}", to.display());
    }
    out.status.success()
}

/// Does something with each of them, several at the same time. What goes wrong
/// is said of all.
fn each<T: Sync>(all: &[T], what: impl Fn(&T) -> Result<(), String> + Sync) {
    let (next, wrong) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some(one) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = what(one) {
                        wrong.lock().unwrap().push(e);
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

fn same(what: &str, is: bool) -> Result<(), String> {
    if is { Ok(()) } else { Err(what.into()) }
}

#[test]
fn every_kind_of_film_comes_in() {
    let Some(exe) = ffmpeg() else { return };
    let here = Folder::new("films-in", &[]);
    each(FILMS, |(end, how)| {
        let path = here.at(&format!("a.{end}"));
        let how = format!("-vf scale=144:96:flags=neighbor -pix_fmt yuv420p {how}");
        let rgb = ["qtrle"].iter().any(|c| how.contains(c));
        let how = if rgb { how.replace("yuv420p", "rgb24") } else { how };
        let how = how.replace("yuv420p -c:v prores_ks", "yuv422p10le -c:v prores_ks");
        let how = how.replace("yuv420p -c:v mjpeg", "yuvj420p -c:v mjpeg");
        if !made(&exe, &how, &path) {
            println!("{end}: this FFmpeg does not make it");
            return Ok(());
        }
        same(&format!("{end}: the name is not known"), is_film(&path))?;
        let mut film = Film::open(&path).map_err(|e| format!("{end}: {e:?}"))?;
        film.rewind().map_err(|e| format!("{end}: {e:?}"))?;
        let (mut all, mut times) = (Vec::new(), Vec::new());
        while let Some((at, p)) = film.step().map_err(|e| format!("{end}: {e:?}"))? {
            all.push(number(&p));
            times.push(at);
        }
        let late = ticks::seconds(times[0]) - if end.starts_with("late") { 0.4 } else { 0.0 };
        same(&format!("{end}: the pictures are {late:.3} s late"), late.abs() < 0.045)?;
        let want: Vec<usize> = (0..60).collect();
        same(&format!("{end} by {:?}: {all:?}", film.facts.by), all == want)?;
        // And some of them out of their order.
        for n in [41, 7, 58, 0, 23] {
            let found = film.at(times[n]).map_err(|e| format!("{end}: {e:?}"))?;
            let is = found.map(|(_, p)| number(&p));
            same(&format!("{end}: {is:?} instead of {n}"), is == Some(n))?;
        }
        if !how.contains("-an") {
            let (mut tones, mut last, mut at, mut quiet) = (0, 0.0, 0, 0);
            sound::decode(&path, |some, _| {
                for s in some {
                    (at, quiet) = (at + 1, quiet + 1);
                    if s[0].abs() > 0.2 {
                        if quiet > 9_600 {
                            last = f64::from(at) / 48_000.0;
                        }
                        (tones, quiet) = (tones + 1, 0);
                    }
                }
                true
            })
            .map_err(|e| format!("{end}: {e:?}"))?;
            same(&format!("{end}: nothing is heard"), tones > 500)?;
            // The second one comes after a second, when no pictures are late.
            let far = last - ticks::seconds(times[30] - times[0]);
            same(&format!("{end}: the sound is {far:.3} s late"), far.abs() < 0.045)?;
        }
        Ok(())
    });
}

#[test]
fn every_kind_of_sound_comes_in() {
    let Some(exe) = ffmpeg() else { return };
    let here = Folder::new("sounds-in", &[]);
    each(SOUNDS, |(end, how)| {
        let path = here.at(&format!("a.{end}"));
        if !made(&exe, &format!("-vn {how}"), &path) {
            println!("{end}: this FFmpeg does not make it");
            return Ok(());
        }
        same(&format!("{end}: the name is not known"), is_sound(&path))?;
        let facts = look(&path).map_err(|e| format!("{end}: {e:?}"))?;
        same(&format!("{end}: {:?}", facts.kind), facts.kind == Kind::Sound)?;
        let (mut n, mut tones) = (0, 0);
        sound::decode(&path, |some, _| {
            n += some.len();
            tones += some.iter().filter(|s| s[0].abs() > 0.1).count();
            true
        })
        .map_err(|e| format!("{end}: {e:?}"))?;
        let long = n as f64 / f64::from(sound::RATE);
        same(&format!("{end}: {long:.3} s, {tones} loud"), tones > 500)?;
        same(&format!("{end}: {long:.3} s long"), (1.95..2.2).contains(&long))
    });
}

#[test]
fn every_kind_of_picture_comes_in() {
    let Some(exe) = ffmpeg() else { return };
    let here = Folder::new("pictures-in", &[]);
    each(PICTURES, |(end, how)| {
        let path = here.at(&format!("a.{end}"));
        let how =
            format!("-vf select=eq(n\\,37),scale=144:96:flags=neighbor -frames:v 1 -an {how}");
        if !made(&exe, &how, &path) {
            println!("{end}: this FFmpeg does not make it");
            return Ok(());
        }
        same(&format!("{end}: the name is not known"), is_picture(&path))?;
        let mut film = Film::open(&path).map_err(|e| format!("{end}: {e:?}"))?;
        same(&format!("{end}: {:?}", film.facts), film.facts.kind == Kind::Still)?;
        let found = film.at(0).map_err(|e| format!("{end}: {e:?}"))?;
        let is = found.map(|(_, p)| (number(&p), p.size));
        same(&format!("{end}: {is:?}"), is == Some((37, [144, 96])))
    });
}

/// Lines have no size of their own: they are made large enough for 4K.
#[test]
fn drawings_made_of_lines_are_sharp() {
    let here = Folder::new("lines-in", &[]);
    let path = here.at("a.svg");
    let text = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="18">
        <rect width="16" height="18" fill="#ff0000"/></svg>"##;
    std::fs::write(&path, text).unwrap();
    let film = Film::open(&path).unwrap();
    assert_eq!((film.facts.kind, film.facts.size), (Kind::Still, [3_840, 2_160]));
}
