//! The subtitles of a film as a file beside it.

use bhippi_video::doc::{Clip, DEEPEST, Id, Kind, Place, Video, What};
use bhippi_video::subtitles::{Line, srt};

/// What an `.srt` file says for this part of the video, in pictures. None:
/// there are no subtitles in it.
pub fn beside(video: &Video, [from, to]: [i64; 2]) -> Option<String> {
    let part = [from as f64, to as f64];
    let mut all = Vec::new();
    find(video, &video.main, &|at| at, part, 0, &mut all);
    all.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let second = |at: f64| (at - part[0]) / video.rate.per_second();
    let line = |([a, b], text): ([f64; 2], &str)| Line {
        from: second(a),
        to: second(b),
        text: text.into(),
    };
    let all: Vec<Line> = all.into_iter().map(line).collect();
    (!all.is_empty()).then(|| srt(&all))
}

type Found<'a> = ([f64; 2], &'a str);

/// `on`: when a moment of this place is on the main timeline; `part`: what is
/// seen of it there.
fn find<'a>(
    video: &'a Video,
    place: &'a Place,
    on: &dyn Fn(f64) -> f64,
    part: [f64; 2],
    deep: usize,
    all: &mut Vec<Found<'a>>,
) {
    for t in place.tracks.iter().filter(|t| !t.head.hidden && !t.id.kind.is_sound()) {
        for c in &t.clips {
            let ends = [on(c.at as f64), on(c.end() as f64)];
            let ends = [ends[0].min(ends[1]).max(part[0]), ends[0].max(ends[1]).min(part[1])];
            // Less than a picture of it is nothing anybody can read.
            if ends[1] - ends[0] < 1.0 - 1e-6 {
                continue;
            }
            match &c.what {
                What::Text(text) if t.id.kind == Kind::Subtitles => all.push((ends, text)),
                What::Comp(id) if deep < DEEPEST => {
                    let inside = |at: f64| on(c.at as f64 + moment(c, at));
                    let comp = |id: &Id| video.comps.iter().find(|c| c.id == *id);
                    if let Some(comp) = comp(id) {
                        find(video, &comp.place, &inside, ends, deep + 1, all);
                    }
                }
                _ => {}
            }
        }
    }
}

/// When a moment of its source is seen, in pictures from the clip's begin. Its
/// speed may change on the way, so this is found step by step.
fn moment(c: &Clip, at: f64) -> f64 {
    let (mut a, mut b) = (0.0, c.length as f64);
    if c.reverse {
        (a, b) = (b, a);
    }
    for _ in 0..50 {
        let middle = (a + b) / 2.0;
        // Backwards a picture is seen until the one before it comes.
        let seen = c.source_at(middle) + if c.reverse { 1.0 } else { 0.0 };
        if seen < at { a = middle } else { b = middle }
    }
    (a + b) / 2.0
}

#[cfg(test)]
mod tests {
    use bhippi_video::commands::{World, run};
    use bhippi_video::doc::Facts;
    use bhippi_video::time::Rate;
    use std::sync::Arc;

    use super::*;

    struct Nothing;

    impl World for Nothing {
        fn file(&self, path: &str) -> Result<(String, Facts), String> {
            Err(format!("no {path}"))
        }
    }

    #[test]
    fn subtitles_are_found_through_comps() {
        // The comp begins at two seconds with its second one, twice as fast.
        let commands = "comp_make name=K at=2s
comp_open K
subtitle_add text=Never at=0 length=0.9s
subtitle_add text=Inside at=2s length=2s
subtitle_add text=Cut at=6s length=9s
comp_close
clip_trim K length=9s
clip_slip K from=1s
speed_set K 2
clip_trim K length=3s
subtitle_add text=One at=0 length=2s
subtitle_add text=Last at=9s length=1s";
        let video = Arc::new(Video::new("t", [640, 360], Rate::USUAL));
        let made = run(&video, &Nothing, commands).unwrap_or_else(|e| panic!("{e}"));
        println!("{}", bhippi_video::file::write(&made.video));
        let of = |part| beside(&made.video, part).unwrap_or_default();
        let all = of([0, 300]);
        let all: Vec<String> = all.split("\n\n").map(|l| l.replace('\n', " ")).collect();
        assert_eq!(
            all,
            [
                "1 00:00:00,000 --> 00:00:02,000 One",
                "2 00:00:02,500 --> 00:00:03,500 Inside",
                "3 00:00:04,500 --> 00:00:05,000 Cut",
                "4 00:00:09,000 --> 00:00:10,000 Last",
                ""
            ]
        );
        // Only a part of it: times begin there.
        assert_eq!(of([90, 285]).lines().nth(1), Some("00:00:00,000 --> 00:00:00,500"));
        assert_eq!(beside(&made.video, [160, 260]), None);
    }
}
