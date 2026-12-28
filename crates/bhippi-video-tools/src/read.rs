//! `video_read`: the timeline in words, written as commands take them.

use bhippi_film::live::Does;
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::StepId;
use bhippi_video::outline::{self, Ask as Part};

use crate::which::{VIDEO, named};
use crate::{Ask, Tool, problem, tool};

pub const TOOL: Tool = tool(
    "video_read",
    "The timeline in words, as video_run writes it: clips with ID, time and settings. A large one comes as an outline first.",
    &[
        VIDEO,
        may("in", Kind::Text, "A comp"),
        may("track", Kind::Text, "titles, \"voice 2\""),
        may("from", Kind::Text, "0:10"),
        may("to", Kind::Text, "0:20"),
        may("where", Kind::Text, "Such as \"longer than 4s\""),
        may("since", Kind::Whole, "Only what changed after this step"),
    ],
    run,
);

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let which = ask.which(args)?;
    let now = ask.now(&which)?;
    ask.does(&which, Does::Reads);
    let file = named(ask.project(), &which.file);
    if let Some(step) = args.number("since") {
        let step = StepId::try_from(step.max(0.0) as u64).unwrap_or(StepId::MAX);
        let words = ask.videos().since(&which, step).map_err(problem)?;
        let words = format!("{file}, step {}\n{words}", now.step);
        return Ok(Answer { words, ..Answer::default() });
    }
    let part = Part {
        track: args.text("track"),
        from: args.text("from"),
        to: args.text("to"),
        pick: args.text("where"),
    };
    // Without a name the comp it works in is meant, as for commands.
    let open = ask.known(&which).open;
    let comp = args.text("in").or(open.as_deref());
    let words = outline::read(&now.video, comp, &part).map_err(problem)?;
    let words = format!("{file}, step {}\n{words}", now.step);
    Ok(Answer { words, ..Answer::default() })
}
