//! What the quality pass (docs/qp-plan.md) says next, to try its texts by
//! hand on any agent:
//!
//! ```text
//! cargo run -p bhippi-core --example qp_texts -- 3 request.txt answer.txt pass-1.txt
//! ```
//!
//! The first file is what the user asked, the second what the agent answered,
//! every further one what it answered to the pass before. The engine's own
//! rules read them; the next pass's message comes out, or how the run ends.

use bhippi_core::qp::{Phase, Run, Step, TurnEnd, guides};

/// The folder for proof pictures in the messages.
const PROOF: &str = ".bhippi/qp/trial";

fn main() {
    let mut args = std::env::args().skip(1);
    let total = args.next().and_then(|n| n.parse().ok()).unwrap_or(3);
    let mut texts = args.map(|path| match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("cannot read {path}: {err}");
            std::process::exit(2);
        }
    });
    let mut run = Run::new(total);
    let turn = |message: String, reply: String| TurnEnd {
        message,
        reply,
        made: true,
        ..TurnEnd::default()
    };
    let request = texts.next().unwrap_or_default();
    run.absorb(&turn(request.trim().into(), texts.next().unwrap_or_default()));
    for reply in texts {
        run.phase = Phase::Working;
        run.absorb(&turn(guides::pass_message(&run, PROOF), reply));
    }
    let view = run.view();
    eprintln!(
        "{} of {} passes done, {} of {} checks",
        run.finished, run.total, view.met, view.checks
    );
    match run.next() {
        Step::Pass => println!("{}", guides::pass_message(&run, PROOF)),
        Step::Review => println!("{}", guides::review_brief(&run, PROOF)),
        Step::Finish { early } => eprintln!("finished{}", if early { " early" } else { "" }),
    }
}
