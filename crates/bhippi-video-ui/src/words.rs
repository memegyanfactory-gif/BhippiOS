//! Numbers of a film as people read them.

use bhippi_film::reader::{Facts, Kind, SoundFacts};
use bhippi_film::ticks::{self, SECOND};

/// Shapes that have a name of their own, and how far from it still counts.
const SHAPES: [([u32; 2], &str); 15] = [
    ([16, 9], "16:9"),
    ([9, 16], "9:16"),
    ([1, 1], "1:1"),
    ([4, 5], "4:5"),
    ([5, 4], "5:4"),
    ([4, 3], "4:3"),
    ([3, 4], "3:4"),
    ([3, 2], "3:2"),
    ([2, 3], "2:3"),
    ([2, 1], "2:1"),
    ([1, 2], "1:2"),
    ([16, 10], "16:10"),
    ([21, 9], "21:9"),
    ([47, 20], "2.35:1"),
    ([64, 27], "21:9"),
];
const CLOSE: f64 = 0.012;

/// Keys as they are written on this computer: `Ctrl+Shift+G`, or `⇧⌘G`.
pub fn keys(keys: &str) -> String {
    if cfg!(target_os = "macos") { on_mac(keys) } else { keys.into() }
}

/// There the signs come first, in this order, and with nothing between.
fn on_mac(keys: &str) -> String {
    let (mut rest, mut with) = (keys, [false; 3]);
    let names = ["Alt+", "Shift+", "Ctrl+"];
    while let Some(i) = names.iter().position(|n| rest.starts_with(n)) {
        with[i] = true;
        rest = &rest[names[i].len()..];
    }
    let signs = ["⌥", "⇧", "⌘"].into_iter().zip(with).filter(|(_, on)| *on);
    let signs: String = signs.map(|(sign, _)| sign).collect();
    signs
        + match rest {
            "Del" => "⌫",
            "Enter" => "↩",
            key => key,
        }
}

/// `0:36`, `12:04`, `1:02:03`.
pub fn length(at: i64) -> String {
    let s = ticks::seconds(at.max(0)).round() as i64;
    let (h, m, s) = (s / 3_600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Where a film stands, to the picture: minutes, seconds, pictures. When
/// they come unevenly there are hundredths in place of pictures.
pub fn place(at: i64, facts: &Facts) -> String {
    let (head, rest) = place_parts(at, facts);
    head + &rest
}

/// The same in two parts: minutes and seconds, and what comes after them.
pub fn place_parts(at: i64, facts: &Facts) -> (String, String) {
    let at = at.max(0);
    let (s, rest) = (at / SECOND, at % SECOND);
    let head = match (s / 3_600, s / 60 % 60, s % 60) {
        (0, m, s) => format!("{m:02}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    };
    if facts.uneven || facts.kind != Kind::Film || facts.rate < 1.0 {
        return (head, format!(".{:02}", rest * 100 / SECOND));
    }
    // A hair more: a picture never begins a little before itself.
    let n = (rest as f64 * facts.rate / SECOND as f64 + 0.01) as i64;
    let most = facts.rate.ceil() as i64 - 1;
    let wide = most.to_string().len().max(2);
    (head, format!(":{:0wide$}", n.min(most)))
}

/// The day of a moment, both in seconds since 1970: `Today`, `Yesterday`,
/// `23 Dec`, `23 Dec 2025`.
pub fn day(then: i64, now: i64) -> String {
    day_at(then, now, local())
}

/// By how many seconds the clock here is ahead of the one of the world.
pub(crate) fn local() -> i64 {
    i64::from(chrono::Local::now().offset().local_minus_utc())
}

fn day_at(then: i64, now: i64, offset: i64) -> String {
    use chrono::Datelike as _;
    let date = |at: i64| chrono::DateTime::from_timestamp(at + offset, 0).map(|d| d.date_naive());
    let (Some(then), Some(now)) = (date(then), date(now)) else { return String::new() };
    match (now - then).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if then.year() == now.year() => then.format("%-d %b").to_string(),
        _ => then.format("%-d %b %Y").to_string(),
    }
}

/// `48 MB`, `9.6 MB`, `640 KB`.
pub fn weight(bytes: u64) -> String {
    let b = bytes as f64;
    match b {
        b if b < 1e6 => format!("{:.0} KB", (b / 1e3).max(1.0)),
        b if b < 9.95e6 => format!("{:.1} MB", b / 1e6),
        b if b < 999.5e6 => format!("{:.0} MB", b / 1e6),
        b => format!("{:.1} GB", b / 1e9),
    }
}

/// `16:9`, `9:16`, `2.35:1`.
pub fn shape(size: [u32; 2]) -> String {
    let [w, h] = size.map(|n| f64::from(n.max(1)));
    let ratio = w / h;
    let off = |[a, b]: [u32; 2]| (ratio * f64::from(b) / f64::from(a) - 1.0).abs();
    let near = SHAPES.iter().map(|(s, name)| (off(*s), name)).min_by(|a, b| a.0.total_cmp(&b.0));
    match near.filter(|(off, _)| *off < CLOSE) {
        Some((_, name)) => (*name).into(),
        None if ratio >= 1.0 => format!("{}:1", plain(ratio)),
        None => format!("1:{}", plain(1.0 / ratio)),
    }
}

/// `1920 × 1080`.
pub fn size(size: [u32; 2]) -> String {
    format!("{} × {}", size[0], size[1])
}

/// `30 fps`, `29.97 fps`, `about 28 fps, uneven`.
pub fn rate(facts: &Facts) -> Option<String> {
    if facts.kind != Kind::Film || facts.rate <= 0.0 {
        return None;
    }
    Some(if facts.uneven {
        format!("about {:.0} fps, uneven", facts.rate)
    } else {
        format!("{} fps", plain(facts.rate))
    })
}

/// `H.264`, `HEVC, 10 bit`.
pub fn picture(facts: &Facts) -> Option<String> {
    if facts.kind == Kind::Sound {
        return None;
    }
    Some(match facts.bits {
        0..=8 => facts.codec.clone(),
        bits => format!("{}, {bits} bit", facts.codec),
    })
}

/// `AAC, stereo`.
pub fn sound(sound: Option<&SoundFacts>) -> String {
    let Some(s) = sound else { return "None".into() };
    let many = match s.channels {
        1 => "mono".to_string(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} channels"),
    };
    if s.codec.is_empty() { many } else { format!("{}, {many}", s.codec) }
}

/// `44.1 kHz`.
pub fn samples(rate: u32) -> String {
    format!("{} kHz", plain(f64::from(rate) / 1e3))
}

/// Two places after the point at most, and none that say nothing.
fn plain(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').into()
}

/// How fast it goes: `1×`, `0.25×`, `−2×`.
pub fn speed(speed: f64) -> String {
    let sign = if speed < 0.0 { "\u{2212}" } else { "" };
    format!("{sign}{}×", plain(speed.abs()))
}

/// A name for a picture out of a film: `lake 0-12-04`.
pub fn picture_name(film: &str, at: i64, facts: &Facts) -> String {
    format!("{film} {}", place(at, facts).replace([':', '.'], "-"))
}

#[cfg(test)]
mod tests {
    use bhippi_film::reader::By;

    use super::*;

    #[test]
    fn days_as_people_say_them() {
        // 28 December 2026, 05:30 in India.
        let (now, there) = (1_798_416_000, 5 * 3_600 + 1_800);
        let day = |hours: i64| day_at(now - hours * 3_600, now, there);
        assert_eq!([day(0), day(5), day(6)], ["Today", "Today", "Yesterday"]);
        assert_eq!([day(-3), day(29), day(30)], ["Today", "Yesterday", "26 Dec"]);
        assert_eq!([day(24 * 27), day(24 * 370)], ["1 Dec", "23 Dec 2025"]);
    }

    fn facts(rate: f64, uneven: bool) -> Facts {
        Facts {
            kind: Kind::Film,
            size: [1920, 1080],
            rate,
            uneven,
            pictures: None,
            end: 0,
            codec: "HEVC".into(),
            bits: 10,
            sound: None,
            by: By::Windows,
        }
    }

    #[test]
    fn keys_as_a_mac_writes_them() {
        for (keys, want) in [
            ("S", "S"),
            ("Ctrl+Shift+G", "\u{21e7}\u{2318}G"),
            ("Shift+Del", "\u{21e7}\u{232b}"),
            ("Ctrl+C V", "\u{2318}C V"),
            ("Alt+Ctrl+Enter", "\u{2325}\u{2318}\u{21a9}"),
            ("+", "+"),
            ("Shift++", "\u{21e7}+"),
            ("", ""),
        ] {
            assert_eq!(on_mac(keys), want, "{keys}");
        }
    }

    #[test]
    fn lengths_and_weights() {
        let at = |s: f64| ticks::from_seconds(s);
        assert_eq!(length(at(35.7)), "0:36");
        assert_eq!(length(at(724.0)), "12:04");
        assert_eq!(length(at(3_723.0)), "1:02:03");
        assert_eq!(length(-5), "0:00");
        for (b, want) in [
            (300, "1 KB"),
            (640_000, "640 KB"),
            (9_600_000, "9.6 MB"),
            (48_100_000, "48 MB"),
            (2_340_000_000, "2.3 GB"),
        ] {
            assert_eq!(weight(b), want);
        }
    }

    #[test]
    fn every_picture_has_its_own_place() {
        for (rate, n) in [(24.0, 24), (30_000.0 / 1_001.0, 30), (60.0, 60), (120.0, 120)] {
            let f = facts(rate, false);
            let at = |i: i64| (i as f64 * SECOND as f64 / rate).round() as i64;
            let all: Vec<String> = (0..n * 3).map(|i| place(at(i), &f)).collect();
            for pair in all.windows(2) {
                assert!(pair[0] < pair[1], "{rate}: {pair:?}");
            }
        }
        assert_eq!(place(ticks::from_seconds(9.2), &facts(30.0, false)), "00:09:06");
        assert_eq!(place(ticks::from_seconds(3_609.5), &facts(24.0, false)), "1:00:09:12");
        assert_eq!(place(ticks::from_seconds(9.25), &facts(28.4, true)), "00:09.25");
        assert_eq!(place(0, &facts(120.0, false)), "00:00:000");
    }

    #[test]
    fn shapes_have_names() {
        for (s, want) in [
            ([1920, 1080], "16:9"),
            ([1080, 1920], "9:16"),
            ([854, 480], "16:9"),
            ([1080, 1350], "4:5"),
            ([2560, 1080], "21:9"),
            ([2560, 1600], "16:10"),
            ([1920, 817], "2.35:1"),
            ([500, 1500], "1:3"),
            ([720, 720], "1:1"),
        ] {
            assert_eq!(shape(s), want, "{s:?}");
        }
    }

    #[test]
    fn what_is_in_it() {
        assert_eq!(rate(&facts(30_000.0 / 1_001.0, false)).unwrap(), "29.97 fps");
        assert_eq!(rate(&facts(30.0, false)).unwrap(), "30 fps");
        assert_eq!(rate(&facts(27.8, true)).unwrap(), "about 28 fps, uneven");
        assert_eq!(picture(&facts(30.0, false)).unwrap(), "HEVC, 10 bit");
        let s = |channels| SoundFacts { codec: "AAC".into(), rate: 48_000, channels };
        assert_eq!(sound(Some(&s(2))), "AAC, stereo");
        assert_eq!(sound(Some(&s(6))), "AAC, 5.1");
        assert_eq!(sound(None), "None");
        assert_eq!(speed(-0.5), "\u{2212}0.5×");
        assert_eq!(speed(1.0), "1×");
        let at = ticks::from_seconds(12.0);
        assert_eq!(picture_name("lake", at, &facts(30.0, false)), "lake 00-12-00");
    }
}
