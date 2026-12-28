//! What comes out: every picture, the sound, sizes, shapes, names.

use super::*;
use crate::export::loud::Meter;
use crate::export::{Quality, Subtitles, coder, weigh};
use crate::table;

#[test]
fn every_picture_is_there_once_and_in_order() {
    let here = Folder::new("order", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    let want: Vec<usize> = (0..60).collect();
    // By Windows itself, and by the chip where there is one.
    for (chip, format, size) in [
        (false, Format::H264, [96, 64]),
        (false, Format::H264, [480, 320]),
        (true, Format::H264, [96, 64]),
        (true, Format::H264, [480, 320]),
        (true, Format::Hevc, [240, 160]),
    ] {
        let mut order = here.order(&v, vec![File::new(here.at("a.mp4"), size, format)]);
        order.chip = chip;
        let end = make(&order, &Gate::default(), 4, &quiet()).remove(0);
        if format == Format::Hevc && end.as_ref().is_err_and(|e| e.code == "no_encoder") {
            continue;
        }
        let d = done(end);
        assert_eq!((d.pictures, d.size, d.seconds), (60, size, 2.0));
        assert!(chip || !d.chip);
        assert_eq!(numbers(&d.path, Rate::USUAL), want, "{format:?} {size:?} {}", d.by);
    }
}

#[test]
fn it_begins_and_ends_with_its_sound() {
    let here = Folder::new("together", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    let tv = [30_000, 1_001];
    for rate in [[30, 1], tv, [25, 1], [60, 1], [24, 1], [12, 1]] {
        let mut file = File::new(here.at("a.mp4"), SMALL, Format::H264);
        file.rate = Some(rate);
        let d = here.one(&v, file);
        let rate = Rate::new(rate[0], rate[1]).unwrap();
        let per = rate.per_second();
        assert_eq!(f64::from(d.pictures), (2.0 * per).round());
        // Which picture of the film is seen at each moment.
        let want = |n: u32| ((f64::from(n) * 30.0 / per) + 1e-6) as usize;
        let want: Vec<usize> = (0..d.pictures).map(want).collect();
        assert_eq!(numbers(&d.path, rate), want, "{per}");
        let t = table::read(&d.path).unwrap().unwrap();
        let (film, sound) = (t.video.unwrap(), t.sound.unwrap());
        assert_eq!((film.first, film.end), (0, ticks::begin(d.pictures.into(), rate)));
        assert!(sound.first <= 0, "from the first moment on");
        let after = ticks::seconds(sound.end - film.end);
        assert!((-0.001..0.022).contains(&after), "one packet more at most: {after}");
        same_tones(&here, &heard(&d.path));
    }
}

#[test]
fn a_part_is_exactly_that_part() {
    let here = Folder::new("part", &["numbers.mp4"]);
    // Slowed down and moved: the number still says what is seen.
    let v = here.video(
        SMALL,
        "source_add file=numbers.mp4 id=n
clip_add source=n at=0 from=10f length=30f id=a
clip_add source=n at=30f from=40f length=15f id=b",
    );
    let mut film = File::new(here.at("a.mp4"), SMALL, Format::H264);
    let mut wave = File::new(here.at("a.wav"), SMALL, Format::Wav);
    (film.part, wave.part) = (Some([20, 40]), Some([20, 40]));
    let mut all = here.export(&v, vec![film, wave]).into_iter().map(done);
    let (film, wave) = (all.next().unwrap(), all.next().unwrap());
    let want: Vec<usize> = (30..40).chain(40..50).collect();
    assert_eq!(numbers(&film.path, Rate::USUAL), want);
    // The film's second tone is heard with its picture 30: at once.
    let all = heard(&wave.path);
    assert_eq!(all.len(), 32_000);
    let tones = tones(&all);
    assert!(tones.len() == 1 && tones[0] < 0.001, "{tones:?}");
    assert_eq!((wave.pictures, wave.bytes), (0, 68 + 32_000 * 6));
}

#[test]
fn another_shape_keeps_the_focus_point() {
    let here = Folder::new("focus", &["numbers.mp4"]);
    // Red is at the lower left of the film, blue at the lower right.
    for (focus, blue) in [("0", false), ("1", true)] {
        let v = here.video(SMALL, &format!("{ALL} focus_x={focus}"));
        let d = here.one(&v, File::new(here.at("tall.mp4"), [320, 480], Format::H264));
        assert_eq!(d.size, [320, 480]);
        let mut film = Film::open(&d.path).unwrap();
        let (_, picture) = film.at(0).unwrap().unwrap();
        let picture = picture.small([320, 480]).bgra;
        let at = |x: usize, y: usize| {
            let i = (y * 320 + x) * 4;
            [picture[i + 2], picture[i + 1], picture[i]]
        };
        let ([r, _, b], other) = if blue { (at(260, 420), 60) } else { (at(60, 420), 260) };
        assert!(if blue { b > 150 && r < 90 } else { r > 150 && b < 90 }, "{focus}: {r} {b}");
        let [r, g, b] = at(other, 420);
        assert!(r.abs_diff(b) < 30 && g > 40, "the other corner is out of view");
    }
}

#[test]
fn nothing_is_ever_written_over() {
    let here = Folder::new("names", &["numbers.mp4"]);
    let v = here.video(SMALL, &format!("{ALL} length=12f"));
    fs::create_dir(here.at("out")).unwrap();
    fs::write(here.at("out/t.mp4"), "somebody's own").unwrap();
    let file = |name: &str, format| File::new(here.at("out").join(name), SMALL, format);
    let one = |name, format| here.one(&v, file(name, format)).path;
    assert_eq!(one("t.mp4", Format::H264), here.at("out/t 2.mp4"));
    assert_eq!(one("t.mp4", Format::H264), here.at("out/t 3.mp4"));
    assert_eq!(one("t", Format::Png), here.at("out/t"));
    assert_eq!(one("t", Format::Png), here.at("out/t 2"));
    // Twice the same name in one go.
    let both = here.export(&v, vec![file("t.gif", Format::Gif), file("t.gif", Format::Gif)]);
    let mut both: Vec<PathBuf> = both.into_iter().map(|e| done(e).path).collect();
    both.sort_unstable();
    assert_eq!(both, [here.at("out/t 2.gif"), here.at("out/t.gif")]);
    assert_eq!(fs::read_to_string(here.at("out/t.mp4")).unwrap(), "somebody's own");
    let all = ["t", "t 2", "t 2.gif", "t 2.mp4", "t 3.mp4", "t.gif", "t.mp4"];
    assert_eq!(here.list("out"), all);
    assert_eq!(here.list("out/t").len(), 12);
}

#[test]
fn several_files_of_one_run_are_all_right() {
    let here = Folder::new("several", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    let file = |name: &str, size, format| File::new(here.at("out").join(name), size, format);
    let mut slow = file("slow.mp4", [96, 64], Format::H264);
    slow.rate = Some([15, 1]);
    let all = here.export(
        &v,
        vec![
            file("a.mp4", [96, 64], Format::H264),
            file("b.mp4", [192, 128], Format::H264),
            file("same.mp4", [96, 64], Format::H264),
            slow,
            file("p", [96, 64], Format::Png),
            file("g.gif", [96, 64], Format::Gif),
            file("s.wav", [96, 64], Format::Wav16),
            file("s.m4a", [96, 64], Format::M4a),
        ],
    );
    let all: Vec<Done> = all.into_iter().map(done).collect();
    let every: Vec<usize> = (0..60).collect();
    let second: Vec<usize> = (0..60).step_by(2).collect();
    for d in &all[..3] {
        assert_eq!(numbers(&d.path, Rate::USUAL), every);
    }
    assert_eq!(numbers(&all[3].path, Rate::new(15, 1).unwrap()), second);
    let read = |n: usize| {
        let p = image::open(all[4].path.join(format!("{n:04}.png"))).unwrap().to_rgba8();
        number(&p, [p.width(), p.height()])
    };
    assert_eq!((1..=60).map(read).collect::<Vec<_>>(), every);
    assert_eq!((all[5].pictures, all[5].size), (30, [96, 64]));
    assert_eq!(all[6].bytes, 44 + 96_000 * 4);
    all[6..].iter().for_each(|d| same_tones(&here, &heard(&d.path)));
    assert_eq!(here.list("out").len(), 8, "nothing else is left: {:?}", here.list("out"));
}

#[test]
fn subtitles_are_in_the_picture_beside_it_or_nowhere() {
    let here = Folder::new("words", &["numbers.mp4"]);
    let v = here
        .video([384, 256], &format!("{ALL}\nsubtitle_add text=\"Hello there\" at=15f length=30f"));
    let of = |name: &str, subtitles| {
        let mut f = File::new(here.at("out").join(name), [384, 256], Format::Png);
        (f.subtitles, f.part) = (subtitles, Some([10, 40]));
        f
    };
    let all = [
        of("in", Subtitles::Picture),
        of("beside", Subtitles::Beside),
        of("none", Subtitles::None),
    ];
    let all: Vec<Done> = here.export(&v, all.to_vec()).into_iter().map(done).collect();
    let picture = |d: &Done, n: usize| fs::read(d.path.join(format!("{n:04}.png"))).unwrap();
    // The first five pictures of this part have no words.
    assert!(picture(&all[0], 5) == picture(&all[2], 5));
    assert!(picture(&all[0], 6) != picture(&all[2], 6));
    assert!(picture(&all[1], 6) == picture(&all[2], 6));
    assert_eq!((&all[0].srt, &all[2].srt), (&None, &None));
    let srt = all[1].srt.as_ref().unwrap();
    assert_eq!(srt, &here.at("out/beside.srt"));
    let text = fs::read_to_string(srt).unwrap();
    assert!(
        text.contains("00:00:00,167 --> 00:00:01,000") && text.contains("Hello there"),
        "{text}"
    );
}

#[test]
fn it_is_as_loud_as_it_is_wanted() {
    let here = Folder::new("loud", &["sound.m4a"]);
    // A tone of a twentieth of a second each second is rather quiet.
    let v = here.video(
        SMALL,
        "source_add file=sound.m4a id=s\nclip_add source=s track=music at=0 id=a volume=0.3",
    );
    let file = |name: &str, loudness| {
        let mut f = File::new(here.at(name), SMALL, Format::Wav);
        f.loudness = loudness;
        f
    };
    let all = here.export(
        &v,
        vec![file("own.wav", None), file("a.wav", Some(-23.0)), file("b.wav", Some(-30.0))],
    );
    let loud: Vec<(f64, f64)> = all
        .into_iter()
        .map(|end| {
            let mut m = Meter::default();
            m.hear(&heard(&done(end).path));
            (m.loudness().unwrap(), f64::from(m.peak))
        })
        .collect();
    println!("{loud:?}");
    assert!((loud[1].0 + 23.0).abs() < 0.3 && (loud[2].0 + 30.0).abs() < 0.3, "{loud:?}");
    // The highest peak lies below -1 dB, whatever is wanted.
    assert!(loud.iter().all(|l| l.1 < 0.9), "{loud:?}");
}

#[test]
fn what_is_silent_has_no_sound() {
    let here = Folder::new("silent", &["turned.mp4"]);
    let v = here.video([64, 96], "source_add file=turned.mp4 id=n\nclip_add source=n at=0");
    let film = File::new(here.at("a.mp4"), [64, 96], Format::H264);
    let mut all = here.export(&v, vec![film, File::new(here.at("a.wav"), SMALL, Format::Wav)]);
    let e = wrong(all.pop().unwrap());
    assert_eq!((&*e.code, &*e.message), ("no_sound", "Nothing is heard in this video."));
    let d = done(all.pop().unwrap());
    assert!(table::read(&d.path).unwrap().unwrap().sound.is_none());
    assert_eq!(Film::open(&d.path).unwrap().facts.sound, None);
    assert_eq!(here.list("."), ["a.mp4", "cache", "turned.mp4"]);
}

/// Pictures with as much in them as filmed ones.
fn busy(here: &Folder) {
    let mut r = 7u32;
    let mut small = image::RgbImage::new(160, 90);
    for p in small.pixels_mut() {
        *p = image::Rgb(std::array::from_fn(|_| {
            r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            60 + (r >> 24) as u8 / 2
        }));
    }
    let large = image::imageops::resize(&small, 1280, 720, image::imageops::FilterType::Triangle);
    large.save(here.at("busy.png")).unwrap();
    // As calm as most shots: a sky that gets darker, and a little of that.
    let calm = |x: u32, y: u32| {
        let sky = [150 - y / 8, 120 - y / 12, 90 + y / 16];
        let p = large.get_pixel(x, y).0;
        image::Rgb([0, 1, 2].map(|i| (sky[i] + x / 40 + u32::from(p[i]) / 7) as u8))
    };
    image::RgbImage::from_fn(1280, 720, calm).save(here.at("calm.png")).unwrap();
}

#[test]
fn it_weighs_about_what_was_said_before() {
    let here = Folder::new("weight", &["numbers.mp4"]);
    busy(&here);
    let video = |picture: &str| {
        let clips = "clip_add source=b at=0 length=90f scale=[1, 1.3] x=[0, 0.1] id=a
clip_add source=n at=0 length=60f track=voice";
        let sources = format!("source_add file={picture} id=b\nsource_add file=numbers.mp4 id=n");
        here.video([1280, 720], &format!("{sources}\n{clips}"))
    };
    let weighs = |v: &Arc<Video>, all: &[(Quality, Format, [u32; 2])]| {
        let file = |(quality, format, size): &(Quality, Format, [u32; 2])| {
            let mut f = File::new(here.at("out/x"), *size, *format);
            f.quality = *quality;
            f
        };
        let files: Vec<File> = all.iter().map(file).collect();
        let is = here.export(v, files.clone()).into_iter().map(|e| done(e).bytes);
        for (file, is) in files.iter().zip(is.collect::<Vec<_>>()) {
            let (said, name) = (weigh(file, v), (file.format, file.quality));
            let part = is as f64 / said as f64;
            println!("{name:?}: {is} of {said}, {part:.2}");
            assert!((0.5..2.0).contains(&part), "{name:?}: {part:.2}");
        }
    };
    // An encoder takes what it may have when there is enough to be seen.
    let some = [
        (Quality::Small, Format::H264, [640, 360]),
        (Quality::Good, Format::H264, [640, 360]),
        (Quality::Best, Format::H264, [640, 360]),
        (Quality::Rate(1_500), Format::H264, [1280, 720]),
        (Quality::Good, Format::Wav, [640, 360]),
        (Quality::Good, Format::M4a, [640, 360]),
    ];
    weighs(&video("busy.png"), &some);
    // These grow with what is seen.
    let some = [
        (Quality::Small, Format::Gif, [480, 270]),
        (Quality::Good, Format::Gif, [480, 270]),
        (Quality::Best, Format::Gif, [480, 270]),
        (Quality::Good, Format::Png, [640, 360]),
        (Quality::Good, Format::Png, [1280, 720]),
    ];
    weighs(&video("calm.png"), &some);
}

#[test]
fn it_fits_where_it_has_to() {
    let here = Folder::new("fits", &[]);
    busy(&here);
    let v = here.video(
        [1280, 720],
        "source_add file=busy.png id=b\nclip_add source=b at=0 length=90f scale=[1, 1.5] id=a",
    );
    for (mb, format) in [(0.25, Format::H264), (0.6, Format::Gif)] {
        let mut f = File::new(here.at("out/x"), [640, 360], format);
        f.quality = Quality::Under(mb);
        let d = here.one(&v, f);
        assert!((0.3..=1.0).contains(&(d.bytes as f64 / mb / 1e6)), "{format:?}: {}", d.bytes);
        assert_eq!(d.seconds, 3.0);
    }
    let mut f = File::new(here.at("out/x"), [1280, 720], Format::H264);
    f.quality = Quality::Under(0.002);
    let e = wrong(here.export(&v, vec![f]).remove(0));
    assert_eq!(e.code, "too_large", "{}", e.message);
}

#[test]
fn odd_sizes_and_rates_work() {
    let here = Folder::new("odd", &["numbers.mp4"]);
    let v = here.video(SMALL, &format!("{ALL} length=20f"));
    let mut files = Vec::new();
    for (size, rate) in [
        ([16, 16], None),
        ([18, 500], None),
        ([500, 18], Some([24_000, 1_001])),
        ([170, 98], Some([1, 1])),
        ([96, 64], Some([240, 1])),
        ([130, 130], Some([119_880, 1_000])),
    ] {
        let mut f = File::new(here.at("out/x.mp4"), size, Format::H264);
        f.rate = rate;
        files.push(f);
    }
    for (end, file) in here.export(&v, files.clone()).into_iter().zip(&files) {
        let d = done(end);
        let rate = file.rated(Rate::USUAL);
        let film = Film::open(&d.path).unwrap();
        assert_eq!((film.facts.size, film.facts.pictures), (file.size, Some(d.pictures)));
        assert_eq!(f64::from(d.pictures), (rate.per_second() * 20.0 / 30.0).round().max(1.0));
    }
    // What nobody can make is said, and does not hold up the others.
    let bad = [[15, 16], [16, 8_194], [0, 0]].map(|size| File::new("x.mp4", size, Format::H264));
    let mut all = bad.to_vec();
    all.push(files[0].clone());
    let ends = here.export(&v, all);
    assert!(ends[..3].iter().all(|e| e.as_ref().is_err_and(|e| e.code == "bad_size")));
    assert!(ends[3].is_ok());
}

/// What FFmpeg makes, where it is installed.
#[test]
fn others_go_through_ffmpeg() {
    let here = Folder::new("others", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    let formats = [Format::ProRes, Format::Webm, Format::Lossless, Format::Mp3, Format::Flac];
    let files = formats.map(|f| File::new(here.at("out/x"), [192, 128], f));
    let there = crate::export::other::kinds();
    for (end, format) in here.export(&v, files.to_vec()).into_iter().zip(formats) {
        if !there.as_ref().is_some_and(|t| t.contains(&format)) {
            assert_eq!(wrong(end).code, "no_encoder");
            continue;
        }
        let d = done(end);
        if format.has_picture() {
            let want: Vec<usize> = (0..60).collect();
            let mut film = Film::open(&d.path).unwrap();
            let one = |n: i64| {
                let (_, p) = film.at(ticks::begin(n, Rate::USUAL)).unwrap().unwrap();
                number(&p.small([192, 128]).bgra, [192, 128])
            };
            assert_eq!((0..60).map(one).collect::<Vec<_>>(), want, "{format:?}");
        }
        // They begin with a little of nothing, which not every reader skips:
        // MP3 is late by that all along, Opus only at the very first moment.
        let (is, want) = (tones(&heard(&d.path)), tones(&heard(&here.at("numbers.mp4"))));
        assert_eq!(is.len(), 2, "{format:?}: {is:?}");
        let late = is[0] - want[0];
        let shift = if format == Format::Mp3 { late } else { 0.0 };
        assert!((-0.001..0.06).contains(&late), "{format:?}: {is:?}");
        assert!((is[1] - shift - want[1]).abs() < 0.001, "{format:?}: {is:?}");
    }
}

/// Every kind of file there is goes out, whole and at its size, and only a
/// half of the video goes into one of each.
#[test]
fn every_kind_of_file_goes_out() {
    let here = Folder::new("kinds", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    let there = crate::export::other::kinds();
    let can = |f: Format| {
        let own = matches!(f, Format::Gif | Format::Wav | Format::Wav16) || f.is_folder();
        let ours = own || (cfg!(windows) && matches!(f, Format::H264 | Format::M4a));
        let cased = f.case().is_none() || there.is_some();
        ours || there.as_ref().is_some_and(|t| t.contains(&f)) || (cased && f.case().is_some())
    };
    let all: Vec<Format> = Format::ALL.into_iter().filter(|f| can(*f)).collect();
    let files = all.iter().map(|f| {
        let name = format!("{}.{}", f.word(), f.ending());
        let name = if f.is_folder() { f.word() } else { &name };
        // The smallest it takes is larger than the others here.
        let size = if *f == Format::Dnxhr { [384, 256] } else { [192, 128] };
        let mut file = File::new(here.at("out").join(name), size, *f);
        file.quality = Quality::Best;
        file
    });
    let ends = here.export(&v, files.collect());
    let bad = ends.iter().zip(&all).filter_map(|(e, f)| Some((f, e.as_ref().err()?)));
    let bad: Vec<_> = bad.map(|(f, e)| format!("{f:?}: {} {}", e.code, e.message)).collect();
    assert!(bad.is_empty(), "{bad:#?}");
    for (end, format) in ends.into_iter().zip(&all) {
        let d = done(end);
        let what = format!("{format:?} by {}", d.by);
        if format.is_folder() {
            assert_eq!(std::fs::read_dir(&d.path).unwrap().count(), 60, "{what}");
            continue;
        }
        assert_eq!(d.path.extension().unwrap(), format.ending(), "{what}");
        let mut late = 0.0;
        if format.has_picture() {
            let mut film = Film::open(&d.path).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            let rate = File::new("", [192, 128], *format).rated(Rate::USUAL);
            let every = (30.0 / rate.per_second()).round() as usize;
            let size = if *format == Format::Dnxhr { [384, 256] } else { [192, 128] };
            assert_eq!(film.facts.size, size, "{what}");
            film.rewind().unwrap();
            let mut is = Vec::new();
            while let Some((at, p)) = film.step().unwrap() {
                // Where the sound begins a moment earlier, all wait for it. A
                // GIF counts in hundredths.
                late = ticks::seconds(at - ticks::begin(is.len() as i64, rate));
                assert!((-0.0051..0.05).contains(&late), "{what}: {} by {late}", is.len());
                is.push(number(&p.small([192, 128]).bgra, [192, 128]));
            }
            assert_eq!(is, (0..60).step_by(every).collect::<Vec<_>>(), "{what}");
        }
        if format.has_sound() {
            let (is, want) = (tones(&heard(&d.path)), tones(&heard(&here.at("numbers.mp4"))));
            assert_eq!(is.len(), 2, "{what}: {is:?}");
            // Some begin with a little of nothing that not every reader skips.
            // With pictures it has to be where they are.
            let most = if format.has_picture() { 0.012 } else { 0.08 };
            let far = is[1] - want[1] - late;
            assert!((-0.012..most).contains(&far), "{what}: {is:?}, not {want:?}, {late}");
            // The very first moment is soft in some.
            let far = (is[1] - is[0]) - (want[1] - want[0]);
            assert!(far.abs() < 0.008, "{what}: {is:?}, not {want:?}");
        }
    }
}

/// A Mac, or a Windows without its films: FFmpeg makes what is usual, too.
#[test]
fn a_system_without_encoders_exports_through_ffmpeg() {
    let here = Folder::new("without", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    let film = File::new(here.at("out/a.mp4"), [192, 128], Format::H264);
    let sound = File::new(here.at("out/a.m4a"), [16, 16], Format::M4a);
    let ends = crate::export::run::make_without(&here.order(&v, vec![film, sound]));
    let there = crate::export::other::kinds();
    for (end, format) in ends.into_iter().zip([Format::H264, Format::M4a]) {
        if !there.as_ref().is_some_and(|t| t.contains(&format)) {
            assert_eq!(wrong(end).code, "no_encoder");
            continue;
        }
        let d = done(end);
        assert_eq!((&*d.by, d.chip, d.seconds), ("FFmpeg", false, 2.0));
        if format == Format::H264 {
            assert_eq!(numbers(&d.path, Rate::USUAL), (0..60).collect::<Vec<_>>());
        }
        same_tones(&here, &heard(&d.path));
    }
}

/// Every encoder this PC has, with each of its settings.
#[test]
fn each_way_an_encoder_is_used_gives_the_same_pictures() {
    use crate::export::nv12::{Nv12, Ready};
    use crate::export::stream::Codec;
    let rate = Rate::new(50, 1).unwrap();
    let all = coder::encoders();
    for codec in [Codec::H264, Codec::Hevc, Codec::Av1] {
        for way in coder::ways(&all, codec, true, rate) {
            let wish = coder::Wish { size: [320, 192], rate, bits: 2_000_000 };
            let mut p = match coder::Packer::new(&way, &wish) {
                Ok(p) => p,
                Err(e) => {
                    println!("{way:?}: {e}");
                    continue;
                }
            };
            for i in 0..70u8 {
                let mut s = crate::draw::Sheet::new([320, 192], Some([i, 90, 200 - i]));
                s.bgra[..320 * 48 * 4].fill(if i % 2 == 0 { 20 } else { 230 });
                let first = [(0, 40), (40, 30)].iter().find(|f| f.0 == i).map(|f| f.1);
                let picture = Nv12::of(&s, coder::whole(&way, [320, 192]));
                p.give(Ready::Here(Arc::new(picture)), first).unwrap();
            }
            p.end().unwrap();
            let all = p.take();
            let counts: Vec<usize> = all.iter().map(|p| p.all.len()).collect();
            assert_eq!(counts, [40, 30], "{way:?}");
            assert!(all[0].sets == all[1].sets, "{way:?}: one stream, one description");
        }
    }
}
