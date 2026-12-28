//! `video_export`: the finished files, in every shape that is wanted. It is
//! made in the background, so whoever asks may work on.

use std::time::{Duration, Instant};

use bhippi_film::export::{Format, Quality, State, Subtitles, Wish};
use bhippi_film::live::Does;
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::seen::same_shape;
use bhippi_video::table;

use crate::which::{VIDEO, last_name};
use crate::{Ask, Tool, problem, scene, status, tool};

pub const TOOL: Tool = tool(
    "video_export",
    "Makes the finished files, in exports beside the video. A long one goes on in the background; video_status says how far.",
    &[
        VIDEO,
        may("sizes", Kind::Texts, "16:9, 9:16, 4k, 1080x1350"),
        may("quality", Kind::Word(&["small", "good", "best"]), "Usual: good"),
        may("under_mb", Kind::Number, "No file larger"),
        may("file", Kind::Text, KINDS),
        may("fps", Kind::Number, "Usual: the video's"),
        may("subtitles", Kind::Word(&["picture", "file", "none"]), "file: an .srt beside it"),
        may("from", Kind::Text, "Time or clip"),
        may("to", Kind::Text, "Time or clip"),
    ],
    run,
);

/// So long it is waited for a short one.
const WAITS: Duration = Duration::from_secs(30);

/// Every kind of file there is, by the word for it.
const KINDS: &str = "Usual: mp4. hevc av1 mov mkv avi webm wmv mpg ts flv prores dnxhr lossless gif webp apng png jpg mp3 wav m4a aac flac ogg opus aiff wma";

/// A shape in a size that fits the video: as fine as it is itself.
fn size(text: &str, own: [u32; 2]) -> Option<[u32; 2]> {
    let shape = table::shape(text)?;
    if text.contains(['x', '×', '*']) || text.trim().eq_ignore_ascii_case("4k") {
        return Some(shape);
    }
    if same_shape(shape, own) {
        return Some(own);
    }
    let k = f64::from(own[0].min(own[1])) / f64::from(shape[0].min(shape[1]));
    Some(shape.map(|n| ((f64::from(n) * k / 2.0).round() as u32 * 2).clamp(16, 8192)))
}

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    ask.may_change("No file is made")?;
    let which = ask.which(args)?;
    let now = ask.now(&which)?;
    let v = &now.video;
    if v.main.is_empty() {
        let fix = "video_build or video_run puts something on it.";
        return Err(Problem::new("empty", "There is nothing on the timeline to export.", fix));
    }
    let mut sizes: Vec<[u32; 2]> = Vec::new();
    for text in args.texts("sizes") {
        let Some(size) = size(text, v.size) else {
            let fix = "Such as 16:9, 9:16, square, 4k or 1080x1350.";
            return Err(args.wrong("sizes", format!("\"{text}\" is no size."), fix));
        };
        if !sizes.contains(&size) {
            sizes.push(size);
        }
    }
    if sizes.is_empty() {
        sizes.push(v.size);
    }
    let kind = args.text("file").unwrap_or("mp4");
    let format = Format::read(kind).ok_or_else(|| {
        args.wrong("file", format!("\"{kind}\" is no kind of file that is made here."), KINDS)
    })?;
    let mut wish = Wish { format, ..Wish::default() };
    wish.quality = match (args.number("under_mb"), args.text("quality")) {
        (Some(_), _) => Quality::Under(args.within("under_mb", 0.1, 100_000.0, 100.0)?),
        (_, Some("small")) => Quality::Small,
        (_, Some("best")) => Quality::Best,
        _ => Quality::Good,
    };
    if args.number("fps").is_some() {
        let fps = args.within("fps", 1.0, 240.0, 30.0)?;
        let rate = bhippi_video::Rate::near(fps);
        let rate = rate.ok_or_else(|| {
            args.wrong("fps", format!("{fps} does not work."), "24, 25, 30, 50 or 60.")
        })?;
        let (n, d) = rate.parts();
        wish.rate = Some([n, d]);
    }
    wish.subtitles = match args.text("subtitles") {
        Some("file") => Subtitles::Beside,
        Some("none") => Subtitles::None,
        _ => Subtitles::Picture,
    };
    if args.has("from") || args.has("to") {
        wish.part = Some(scene::part(v, &v.main, args.text("from"), args.text("to"))?);
    }
    let id = ask.videos().export(&which, &sizes, &wish).map_err(problem)?;
    ask.does(&which, Does::Exports);

    // A short one is there in a moment.
    let begun = Instant::now();
    let one = loop {
        let one = ask.videos().exports(&which).into_iter().find(|e| e.id == id);
        let over = one.as_ref().is_none_or(|e| e.state.over());
        if over || begun.elapsed() > WAITS {
            break one;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let mut answer = Answer::default();
    let Some(one) = one else {
        answer.words = "The export was taken away before it was ready.".into();
        return Ok(answer);
    };
    let out = &mut answer.words;
    out.push_str(match &one.state {
        State::Done => "Exported:",
        State::Failed(_) => "Not all of it came out:",
        State::Stopped => "The export was stopped:",
        State::Waiting => "It waits for another export:",
        State::Working(_) | State::Paused(_) => {
            "Being made in the background; video_status says how far it is:"
        }
    });
    for (n, file) in one.order.files.iter().enumerate() {
        out.push_str(&format!("\n  {}", status::far(ask, &one, n, last_name(&file.to))));
        if let Some(Some(Ok(done))) = one.files.get(n)
            && let Some(srt) = &done.srt
        {
            out.push_str(&format!(", subtitles in {}", last_name(srt)));
        }
    }
    if ask.known(&which).fine != Some(now.step) {
        out.push_str("\nvideo_check has not looked at this step.");
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_file_is_named() {
        let named: Vec<_> = KINDS.split([' ', '.']).filter_map(Format::read).collect();
        let missing = |f: &Format| !named.contains(f) && *f != Format::Wav16;
        assert_eq!(Format::ALL.into_iter().find(missing), None);
    }

    #[test]
    fn a_shape_is_as_fine_as_the_video() {
        assert_eq!(size("16:9", [1920, 1080]), Some([1920, 1080]));
        assert_eq!(size("9:16", [1920, 1080]), Some([1080, 1920]));
        assert_eq!(size("9:16", [3840, 2160]), Some([2160, 3840]));
        assert_eq!(size("wide", [3840, 2160]), Some([3840, 2160]));
        assert_eq!(size("square", [1280, 720]), Some([720, 720]));
        assert_eq!(size("4k", [1280, 720]), Some([3840, 2160]));
        assert_eq!(size("1080x1350", [1280, 720]), Some([1080, 1350]));
        assert_eq!(size("large", [1280, 720]), None);
    }
}
