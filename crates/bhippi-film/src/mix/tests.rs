use bhippi_video::commands::{NoWorld, run};
use bhippi_video::doc::{Facts, Origin, Video};
use bhippi_video::seen::Eye;
use bhippi_video::time::Rate;

use super::*;

/// One second.
const S: i64 = 48_000;

/// What each source sounds like.
fn sound(id: &str, i: i64) -> Stereo {
    let tone = |hz: f64| ((i as f64 / S as f64 * hz * std::f64::consts::TAU).sin() * 0.4) as f32;
    if !(0..60 * S).contains(&i) {
        return [0.0; 2];
    }
    match id {
        // Every sample says which one it is.
        "count" => [(i % 4_801) as f32 / 9_602.0, -((i % 3_001) as f32) / 6_002.0],
        "low" => [tone(110.0); 2],
        "high" => [tone(880.0); 2],
        "loud" => [tone(220.0) * 2.4; 2],
        _ => [0.25, 0.25],
    }
}

struct Made(Arc<str>);
impl Reel for Made {
    fn read(&self, from: i64, out: &mut [Stereo]) {
        out.iter_mut().enumerate().for_each(|(i, s)| *s = sound(&self.0, from + i as i64));
    }
}

struct Here;
impl Reels for Here {
    fn reel(&mut self, s: &Arc<Source>) -> Option<Arc<dyn Reel>> {
        (&*s.id != "gone").then(|| Arc::new(Made(s.id.clone())) as Arc<dyn Reel>)
    }
}

fn video(rate: Rate, commands: &str) -> Arc<Video> {
    let mut v = Video::new("t", [1920, 1080], rate);
    for id in ["count", "low", "high", "loud", "still", "gone"] {
        v.sources.push(Arc::new(Source {
            id: id.into(),
            origin: Origin::File(format!("{id}.wav")),
            facts: Facts { seconds: Some(60.0), picture: None, sound: true },
            notes: String::new(),
            name: None,
            extra: vec![],
        }));
    }
    run(&Arc::new(v), &NoWorld, commands).unwrap_or_else(|e| panic!("{e}")).video
}

fn ear(v: &Arc<Video>) -> Arc<Ear> {
    Arc::new(Ear::new(Arc::new(Eye::new(v.clone())), None))
}

fn mixer(v: &Arc<Video>) -> (Mixer, Arc<Next>) {
    let next = Arc::<Next>::default();
    (Mixer::new(ear(v), Box::new(Here), next.clone()), next)
}

/// From this second to that one, in pieces of so many samples.
fn heard(v: &Arc<Video>, from: f64, to: f64, piece: usize) -> Vec<Stereo> {
    let (mut m, _) = mixer(v);
    let [from, to] = [from, to].map(|s| (s * S as f64) as i64);
    let mut out = vec![[9.0; 2]; (to - from) as usize];
    for (i, part) in out.chunks_mut(piece).enumerate() {
        m.read(from + (i * piece) as i64, part);
    }
    out
}

/// The same from the end to the beginning.
fn backwards(v: &Arc<Video>, from: f64, to: f64, piece: usize) -> Vec<Stereo> {
    let (mut m, _) = mixer(v);
    let [from, to] = [from, to].map(|s| (s * S as f64) as i64);
    let mut out = vec![[9.0; 2]; (to - from) as usize];
    for (i, part) in out.chunks_mut(piece).enumerate().rev() {
        m.read(from + (i * piece) as i64, part);
    }
    out
}

#[track_caller]
fn alike(a: &[Stereo], b: &[Stereo]) {
    assert_eq!(a.len(), b.len());
    let far = |(a, b): (&Stereo, &Stereo)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
    let worst = a.iter().zip(b).map(far).enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
    let (i, most) = worst.unwrap();
    assert!(most < 1e-5, "sample {i}: {:?} and {:?}", a[i], b[i]);
}

fn steepest(s: &[Stereo]) -> f32 {
    s.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
}

fn loudest(s: &[Stereo]) -> f32 {
    s.iter().flatten().fold(0.0, |m, v| m.max(v.abs()))
}

/// How often it goes up through zero, a second.
fn pitch(s: &[Stereo]) -> f64 {
    let up = s.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count();
    up as f64 / s.len() as f64 * S as f64
}

#[test]
fn every_sample_in_its_place() {
    for rate in ["30", "29.97", "23.976", "25", "60", "59.94", "12.5"] {
        let rate = Rate::read(rate).unwrap();
        let v =
            video(rate, "clip_add source=count at=1s length=2s from=5s fade_in=0 fade_out=0 id=a");
        let (_, a) = v.clip("a").unwrap();
        let [at, long, from] = [a.at as f64, a.length as f64, a.from]
            .map(|n| (n * S as f64 / rate.per_second()).round() as i64);
        let all = heard(&v, 0.5, 4.0, 480);
        let want: Vec<Stereo> = (S / 2..4 * S)
            .map(|i| match i - at {
                l if l >= 0 && l < long => sound("count", l + from),
                _ => [0.0; 2],
            })
            .collect();
        alike(&all, &want);
    }
}

#[test]
fn whatever_is_asked_in_whatever_order() {
    let v = video(
        Rate::USUAL,
        "clip_add source=count at=0 length=20s volume=0.5 fade_in=1s id=a\nclip_add source=low at=3s length=9s track=voice pan=0.4\nclip_add source=high at=1s length=2s track=effects\ntrack_set effects volume=0.3",
    );
    let all = heard(&v, 0.0, 14.0, 480);
    for piece in [1, 77, 2_880, 40_000, 200_000] {
        if piece > 1 {
            alike(&heard(&v, 0.0, 14.0, piece), &all);
            alike(&backwards(&v, 0.0, 14.0, piece), &all);
        }
    }
    // Jumping about, and a little back again and again as another speed does.
    let (mut m, _) = mixer(&v);
    for i in 0..400i64 {
        let from = if i < 100 { (i * 7_919 * 37) % (12 * S) } else { i * 1_100 };
        let mut out = vec![[0.0; 2]; 2_880];
        m.read(from, &mut out);
        alike(&out, &all[from as usize..][..2_880]);
    }
}

#[test]
fn several_at_once_and_what_nobody_has() {
    let v = video(
        Rate::USUAL,
        "clip_add source=low at=0 length=4s\nclip_add source=high at=0 length=4s track=voice\nclip_add source=gone at=0 length=4s track=effects",
    );
    let want: Vec<Stereo> =
        (0..S).map(|i| [0, 1].map(|s| sound("low", i)[s] + sound("high", i)[s])).collect();
    alike(&heard(&v, 0.0, 1.0, 480), &want);
}

#[test]
fn never_too_loud() {
    // Alone it goes to 0.96, twice to 1.92.
    let v = video(
        Rate::USUAL,
        "clip_add source=still at=0 length=6s id=s\nclip_add source=loud at=2s length=1s track=voice\nclip_add source=loud at=2.5s length=0.5s track=effects",
    );
    let all = heard(&v, 0.0, 6.0, 480);
    let most = loudest(&all);
    assert!(most <= MOST + 1e-4 && most > MOST * 0.97, "{most}");
    // Quiet before anything loud is heard, and as it was half a second later.
    assert!(steepest(&all[..2 * S as usize]) < 0.002, "{}", steepest(&all[..2 * S as usize]));
    alike(&all[..S as usize], &vec![[0.25; 2]; S as usize]);
    let after = all[(3.6 * S as f64) as usize][0];
    assert!((after - 0.25).abs() < 0.003, "{after}");
}

#[test]
fn faster_and_slower_and_backwards() {
    for speed in [0.4, 0.75, 1.5, 3.0] {
        let v =
            video(Rate::USUAL, &format!("clip_add source=low at=0 length=6s speed={speed} id=a"));
        for v in [&v, &run(&v, &NoWorld, "clip_reverse a").unwrap().video] {
            let all = heard(v, 0.0, 5.0, 480);
            assert!((pitch(&all[4_800..]) / 110.0 - 1.0).abs() < 0.02, "{speed}: {}", pitch(&all));
            assert!(steepest(&all) < 0.4 * 110.0 / S as f32 * 6.284 * 1.5, "{speed}");
            // The other way round it sounds as smooth.
            let all = backwards(v, 0.0, 5.0, 480);
            assert!((pitch(&all[4_800..]) / 110.0 - 1.0).abs() < 0.02, "{speed}: {}", pitch(&all));
            assert!(steepest(&all) < 0.4 * 110.0 / S as f32 * 6.284 * 1.8, "{speed} back");
        }
    }
    // Exactly the same samples, from the last one to the first.
    let v = video(
        Rate::USUAL,
        "clip_add source=count at=0 length=2s from=1s fade_out=0 id=a\nclip_reverse a",
    );
    let want: Vec<Stereo> = (0..2 * S).map(|i| sound("count", 3 * S - 1 - i)).collect();
    alike(&heard(&v, 0.0, 2.0, 480), &want);
    // Too fast to be understood.
    let v = video(Rate::USUAL, "clip_add source=low at=0 length=1s speed=20");
    assert_eq!(loudest(&heard(&v, 0.0, 1.0, 480)), 0.0);
}

/// Slower and faster within one clip: a knock in the source comes when the
/// document says.
#[test]
fn a_speed_that_changes() {
    let v = video(
        Rate::USUAL,
        "clip_add source=high at=0 length=8s id=a\nkey_set a at=0 speed=0.5\nkey_set a at=6s speed=2.5",
    );
    let all = heard(&v, 0.0, 8.0, 480);
    for part in all[4_800..].as_chunks::<24_000>().0 {
        assert!((pitch(part) / 880.0 - 1.0).abs() < 0.02, "{}", pitch(part));
    }
    assert!(steepest(&all) < 0.4 * 880.0 / S as f32 * 6.284 * 1.5);
}

#[test]
fn another_version_while_it_plays() {
    let v = video(Rate::USUAL, "clip_add source=low at=0 length=20s id=a volume=0.2");
    let louder = run(&v, &NoWorld, "clip_set a volume=1").unwrap().video;
    let without = run(&v, &NoWorld, "clip_remove a").unwrap().video;
    for forwards in [true, false] {
        let (mut m, next) = mixer(&v);
        let mut all = vec![[0.0; 2]; 4 * S as usize];
        let n = all.len() / 480;
        for i in 0..n {
            match i {
                100 => next.put(ear(&louder)),
                250 => next.put(ear(&without)),
                _ => {}
            }
            let i = if forwards { i } else { n - 1 - i };
            m.read((S * 5) + i as i64 * 480, &mut all[i * 480..][..480]);
        }
        let some = |from: usize| if forwards { from * 480 } else { all.len() - from * 480 - 4_800 };
        assert!((loudest(&all[some(50)..][..4_800]) - 0.08).abs() < 0.001);
        assert!((loudest(&all[some(150)..][..4_800]) - 0.4).abs() < 0.001);
        assert_eq!(loudest(&all[some(300)..][..4_800]), 0.0);
        assert!(steepest(&all) < 0.4 * 110.0 / S as f32 * 6.284 * 1.4, "{}", steepest(&all));
    }
}

#[test]
fn two_hundred_at_once() {
    let v = video(
        Rate::USUAL,
        "clip_add source=still count=2000 every=0.5f length=3.5s volume=0.004 fade_in=8f fade_out=10f",
    );
    let from = std::time::Instant::now();
    let all = heard(&v, 5.0, 15.0, 480);
    let s = from.elapsed().as_secs_f64();
    assert!(loudest(&all) > 0.1, "{}", loudest(&all));
    println!("ten seconds of 210 sounds at once: {:.0} ms", s * 1000.0);
    // The reels here are slow, and tests run side by side.
    assert!(s < 5.0, "{s}");
}
