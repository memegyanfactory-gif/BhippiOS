//! What was made before is not made again, and what goes wrong is said.

use std::sync::mpsc::channel;
use std::time::Duration;

use super::*;

/// Ten seconds: the film five times, each time as a clip of its own that
/// looks a little different.
pub const FIVE: &str = "source_add file=numbers.mp4 id=n
clip_add source=n at=0 id=a
clip_add source=n at=60f id=b light=0.1
clip_add source=n at=120f id=c light=0.2
clip_add source=n at=180f id=d light=0.3
clip_add source=n at=240f id=e light=-0.1";

fn five() -> Vec<usize> {
    (0..300).map(|n| n % 60).collect()
}

/// Makes these files, unless it takes so long that something hangs.
#[track_caller]
fn in_time(order: Order, gate: Arc<Gate>, tell: Tell) -> Vec<Ended> {
    let (to, from) = channel();
    std::thread::spawn(move || to.send(make(&order, &gate, 3, &tell)));
    from.recv_timeout(Duration::from_secs(60)).expect("it hangs")
}

#[test]
fn a_stopped_export_goes_on_where_it_was() {
    let here = Folder::new("stopped", &["numbers.mp4"]);
    let v = here.video(SMALL, FIVE);
    let film = || File::new(here.at("out/a.mp4"), [1440, 960], Format::H264);
    // Stopped as soon as some pieces are there.
    let gate = Arc::new(Gate::default());
    let (stop, pieces) = (gate.clone(), here.at("cache/pieces"));
    let tell: Tell = Arc::new(move |_| {
        let all = fs::read_dir(&pieces).into_iter().flatten().flatten();
        let whole = all.filter(|e| e.path().extension().is_some_and(|x| x == "piece"));
        if whole.filter(|e| e.metadata().is_ok_and(|m| m.len() > 20_000)).count() >= 2 {
            stop.stop();
        }
    });
    let mut end = in_time(here.order(&v, vec![film()]), gate, tell);
    assert_eq!(wrong(end.remove(0)).code, "stopped");
    assert_eq!(here.list("out"), [""; 0], "no half file is left");
    // A PC that goes dark leaves something half written.
    let mut left: Vec<PathBuf> =
        here.list("cache/pieces").iter().map(|n| here.at("cache/pieces").join(n)).collect();
    left.sort_by_key(|p| fs::metadata(p).unwrap().len());
    let long = fs::metadata(left.last().unwrap()).unwrap().len();
    fs::write(left.last().unwrap(), vec![0; long as usize]).unwrap();

    let d = here.one(&v, film());
    assert!(d.kept[0] >= 1 && d.kept[0] < 5 && d.kept[1] == 5, "{:?}", d.kept);
    assert_eq!(numbers(&d.path, Rate::USUAL), five());
    // The same as one that was made in one go.
    let other = Folder::new("one-go", &["numbers.mp4"]);
    let whole = other.one(&v, File::new(other.at("a.mp4"), [1440, 960], Format::H264));
    assert_eq!((whole.kept, whole.pictures, whole.seconds), ([0, 5], d.pictures, d.seconds));
    // Not to the byte: an encoder that begins anew learns anew how much it needs.
    let off = whole.bytes as f64 / d.bytes as f64;
    assert!((0.7..1.4).contains(&off), "{} and {} bytes", whole.bytes, d.bytes);
    assert!(heard(&whole.path) == heard(&d.path), "the same sound to the last bit");
    // Once more: nothing is made at all, and it is the same file.
    let once = here.one(&v, film());
    assert_eq!((once.kept, once.path), ([5, 5], here.at("out/a 2.mp4")));
    assert!(fs::read(here.at("out/a.mp4")).unwrap() == fs::read(here.at("out/a 2.mp4")).unwrap());
}

#[test]
fn what_comes_again_is_made_once() {
    let here = Folder::new("equal", &["numbers.mp4"]);
    let v = here.video(SMALL, &FIVE.replace(" light=", " name=x"));
    let film = |name: &str| File::new(here.at("out").join(name), SMALL, Format::H264);
    // And two files that differ only in how loud they are.
    let mut loud = film("b.mp4");
    loud.loudness = Some(-14.0);
    let all = here.export(&v, vec![film("a.mp4"), loud]);
    let all: Vec<Done> = all.into_iter().map(done).collect();
    assert_eq!((all[0].kept, all[1].kept), ([0, 5], [5, 5]));
    all.iter().for_each(|d| assert_eq!(numbers(&d.path, Rate::USUAL), five()));
    // One for the pictures and that they were right in a finished film, two
    // sounds, how much louder, and the facts.
    assert_eq!(here.list("cache/pieces").len(), 6);
}

#[test]
fn only_what_changed_is_made_again() {
    let here = Folder::new("changed", &["numbers.mp4"]);
    let v = here.video(SMALL, FIVE);
    let film = || File::new(here.at("a.mp4"), SMALL, Format::H264);
    let kept = |v: &Arc<Video>| {
        let d = here.one(v, film());
        assert_eq!(d.pictures, v.main.end() as u32);
        (d.kept, d.path)
    };
    assert_eq!(kept(&v).0, [0, 5]);
    // Only the sound is another one.
    assert_eq!(kept(&here.changed(&v, "clip_set b volume=0.2")).0, [5, 5]);
    assert_eq!(kept(&here.changed(&v, "clip_set c light=0.5")).0, [4, 5]);
    // A title over the last clip, and words that nobody sees.
    assert_eq!(kept(&here.changed(&v, "title_add Hi at=250f length=20f")).0, [4, 5]);
    // What moves to another place is still the same.
    let (some, path) = kept(&here.changed(&v, "clip_remove b close=true"));
    assert_eq!(some, [4, 4]);
    assert_eq!(numbers(&path, Rate::USUAL), five()[60..]);
    // Another size, another quality: nothing of it can be used.
    let mut other = film();
    other.quality = crate::export::Quality::Best;
    assert_eq!(here.one(&v, other).kept, [0, 5]);
    // Another film under the same name.
    let bytes = fs::read(here.at("numbers.mp4")).unwrap();
    fs::copy(here.at("a.mp4"), here.at("numbers.mp4")).unwrap();
    assert_eq!(kept(&v).0, [0, 5]);
    // And the first one is back.
    fs::write(here.at("numbers.mp4"), bytes).unwrap();
    let all = here.one(&v, film());
    assert!(all.kept == [0, 5] || all.kept == [5, 5], "its time may be another one");
}

#[test]
fn a_broken_source_is_said_with_its_name() {
    let here = Folder::new("broken", &["numbers.mp4", "opus.mp4", "sound.m4a"]);
    let two = here.video(
        SMALL,
        &format!("{ALL}\nclip_add source=opus.mp4 at=60f id=o\nclip_add source=sound.m4a track=music at=0 id=s"),
    );
    let whole = fs::read(here.at("opus.mp4")).unwrap();
    let export = || {
        let files = vec![
            File::new(here.at("out/a.mp4"), SMALL, Format::H264),
            File::new(here.at("out/a.gif"), SMALL, Format::Gif),
        ];
        let ends = in_time(here.order(&two, files), Arc::default(), quiet());
        assert_eq!(here.list("out"), [""; 0]);
        let mut all = ends.into_iter().map(wrong);
        let (a, b) = (all.next().unwrap(), all.next().unwrap());
        assert_eq!(a, b);
        assert!(!a.fix.is_empty(), "{a:?}");
        a
    };
    // Not there.
    fs::remove_file(here.at("opus.mp4")).unwrap();
    let e = export();
    assert_eq!((&*e.code, &*e.message), ("source_missing", "opus.mp4 is not there any more."));
    // Something else, or cut short.
    for bytes in [b"no film at all".to_vec(), Vec::new(), whole[..whole.len() / 2].to_vec()] {
        fs::write(here.at("opus.mp4"), &bytes).unwrap();
        let e = export();
        assert!(e.message.contains("opus.mp4"), "{} bytes: {e:?}", bytes.len());
    }
    fs::write(here.at("opus.mp4"), whole).unwrap();
    fs::write(here.at("sound.m4a"), "no sound at all").unwrap();
    let files = vec![File::new(here.at("out/a.mp4"), SMALL, Format::H264)];
    let e = wrong(in_time(here.order(&two, files), Arc::default(), quiet()).remove(0));
    assert!(e.message.contains("sound.m4a"), "{e:?}");
}

#[test]
fn a_source_that_changes_in_the_middle_ends_it() {
    let here = Folder::new("middle", &["numbers.mp4"]);
    let v = here.video(SMALL, FIVE);
    let path = here.at("numbers.mp4");
    // Its last bytes are of no meaning, but it is another file now.
    let tell: Tell = Arc::new(move |step| {
        if matches!(step, Step::Now(n) if n.picture > 0) {
            let mut all = fs::OpenOptions::new().append(true).open(&path).unwrap();
            std::io::Write::write_all(&mut all, &[0; 8]).unwrap();
        }
    });
    let files = vec![File::new(here.at("out/a.mp4"), [960, 640], Format::H264)];
    let e = wrong(in_time(here.order(&v, files), Arc::default(), tell).remove(0));
    assert_eq!(e.code, "source_changed", "{e:?}");
    assert!(e.message.starts_with("numbers.mp4 changed"), "{e:?}");
    assert_eq!(here.list("out"), [""; 0]);
}

#[test]
fn a_place_nobody_can_write_to_is_said() {
    let here = Folder::new("place", &["numbers.mp4"]);
    let v = here.video(SMALL, ALL);
    fs::write(here.at("file"), "in the way").unwrap();
    let files = vec![
        File::new(here.at("file/a.mp4"), SMALL, Format::H264),
        File::new(here.at("out/a.mp4"), SMALL, Format::H264),
    ];
    let mut all = in_time(here.order(&v, files), Arc::default(), quiet());
    done(all.pop().unwrap());
    assert_eq!(wrong(all.pop().unwrap()).code, "cannot_write");
}
