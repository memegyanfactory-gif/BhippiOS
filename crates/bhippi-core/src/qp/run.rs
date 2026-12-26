//! The rules of a quality pass, without any side effects: what a finished
//! turn means for a run ([`Run::absorb`]), what comes next ([`Run::next`]),
//! and what the button shows ([`Run::view`]).

use std::path::Path;
use std::time::Duration;

use bhippi_protocol::qp::{self, QpPause, QpState, QpView, REVIEW_TAG};
use bhippi_protocol::{AgentEvent, ToolKind, parse_relayed};
use serde::{Deserialize, Serialize};

use super::guides::{self, Kind};
use super::reply;

/// One yes/no check of the benchmark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub text: String,
    pub met: bool,
}

/// Where a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// On; the passes start when a request is done.
    #[default]
    Waiting,
    /// The next step comes as soon as the chat is free.
    Due,
    /// The next pass is with the agent.
    Working,
    /// A fresh reviewer looks before the next pass.
    Reviewing,
    /// Stands still until the user goes on.
    Paused(QpPause),
    Done {
        early: bool,
    },
}

/// A chat's quality pass.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    /// The passes chosen.
    pub total: u32,
    /// The passes behind it.
    pub finished: u32,
    pub phase: Phase,
    /// While waiting: it was switched on while the agent worked, so the
    /// turn that runs now leads to the passes, whatever it makes.
    pub armed: bool,
    /// What the user asked for, in their words.
    pub request: String,
    pub kind: Option<Kind>,
    /// The benchmark, as the last pass left it.
    pub checks: Vec<Check>,
    /// Passes in a row that would change nothing more.
    pub content: u32,
    /// What the last fresh review found, for the next pass.
    pub findings: Vec<String>,
    /// The last fresh review found nothing worth changing.
    pub confirmed: bool,
    /// Fresh reviews so far, and after which pass the last one was.
    pub reviews: u32,
    pub reviewed_after: Option<u32>,
    /// The reviewer's chat while it looks.
    pub reviewer: Option<String>,
    /// Files the work touched, the newest last.
    pub files: Vec<String>,
    /// The chat works for another agent, which wants a report at the end.
    pub reports: bool,
    /// When the phase or the pass last changed (Unix ms).
    pub since: i64,
}

/// What comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Pass,
    Review,
    Finish { early: bool },
}

/// Most characters of the request kept.
const REQUEST_MAX: usize = 800;
/// Most files remembered.
const FILES_MAX: usize = 16;
/// A reply at least this long is a result by itself (a text, a plan).
const LONG_REPLY: usize = 280;

/// Fresh reviews a run may have.
pub const fn reviews_allowed(total: u32) -> u32 {
    match total {
        0..=5 => 0,
        6..=11 => 2,
        _ => 4,
    }
}

/// The passes a fresh reviewer looks before.
const fn reviewed_passes(total: u32) -> &'static [u32] {
    match total {
        0..=5 => &[],
        6..=11 => &[4],
        _ => &[4, 7, 10],
    }
}

/// Whose turn it was.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cause {
    /// A pass (its number).
    Pass(u32),
    /// A message of the user's own: its words.
    Own(String),
    /// Bhippi's follow-ups, or the agent went on by itself.
    Other,
}

fn cause(message: &str) -> Cause {
    if let Some(pass) = qp::parse(message) {
        // Old QA passes name no stage: nobody waits for them.
        return if pass.stage.is_empty() { Cause::Other } else { Cause::Pass(pass.pass) };
    }
    own_words(message).map_or(Cause::Other, Cause::Own)
}

/// A user message in the user's own words: without the frame Bhippi puts
/// around a sub-chat's brief or another chat's message. `None` for messages
/// Bhippi itself sends.
pub fn own_words(message: &str) -> Option<String> {
    let text = message.trim();
    let sent_by_bhippi = [
        crate::landing::FOLLOW_UP_TAG,
        crate::report::ASK_TAG,
        "[Bhippi]",
        REVIEW_TAG,
        "/compact",
        "/clear",
    ];
    if text.is_empty() || sent_by_bhippi.iter().any(|t| text.starts_with(t)) || is_pass(text) {
        return None;
    }
    if let Some(relayed) = parse_relayed(text) {
        return Some(relayed.body.trim().to_string());
    }
    if text.starts_with("# Sub-chat brief")
        && let Some((_, brief)) = text.split_once("## Brief\n")
    {
        return Some(brief.trim().to_string());
    }
    Some(text.to_string())
}

fn is_pass(text: &str) -> bool {
    qp::parse(text).is_some()
}

/// Cuts `text` to `max` characters.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{}…", kept.trim_end())
}

/// `new` after `old`, both kept readable within [`REQUEST_MAX`].
fn extend(old: &str, new: &str) -> String {
    let new = new.trim();
    if new.is_empty() || old.ends_with(new) {
        return old.to_string();
    }
    if old.is_empty() {
        return cut(new, REQUEST_MAX);
    }
    let new = cut(new, REQUEST_MAX / 2);
    let room = REQUEST_MAX.saturating_sub(new.chars().count());
    format!("{} → then: {new}", cut(old, room))
}

/// What the user asked for last, from the chat's visible events. A short
/// last message ("ok, go on") brings the ones before it along.
pub fn request_of(events: &[AgentEvent]) -> String {
    const SHORT: usize = 60;
    const MOST: usize = 3;
    let mut parts: Vec<String> = Vec::new();
    for event in events.iter().rev() {
        let AgentEvent::UserMessage { text, files, .. } = event else { continue };
        let words = match own_words(text) {
            Some(words) => words,
            None if text.trim().is_empty() && !files.is_empty() => {
                format!("(only files: {})", files.join(", "))
            }
            None => continue,
        };
        parts.insert(0, words);
        let length: usize = parts.iter().map(|p| p.chars().count()).sum();
        if length >= SHORT || parts.len() >= MOST {
            break;
        }
    }
    parts.iter().fold(String::new(), |request, part| extend(&request, part))
}

/// What a finished turn was, as far as a run cares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnEnd {
    /// The message it answered; empty when the agent went on by itself.
    pub message: String,
    /// What the user added while it ran and the agent took in.
    pub added: Vec<String>,
    /// Its last finished reply.
    pub reply: String,
    /// Files it wrote or changed.
    pub files: Vec<String>,
    /// It changed or ran something, not only read and talked.
    pub made: bool,
    /// A big piece of work: it made something and took its time.
    pub big: bool,
}

impl TurnEnd {
    /// Reads the turn that just ended. `message`: what it answered; the
    /// chat's stored events hold a message that waited for its turn in the
    /// middle of the turn before. `big`: how long big work takes at least.
    pub fn read(
        message: Option<&str>,
        timed: &[(AgentEvent, i64)],
        cwd: &Path,
        big: Duration,
    ) -> Self {
        let events: Vec<AgentEvent> = timed.iter().map(|(e, _)| e.clone()).collect();
        let turn = crate::landing::last_turn(&events);
        let start = events.len() - turn.len();
        // The ending status may follow the turn's last event.
        let start = if turn.is_empty() { start } else { offset(&events, turn).unwrap_or(start) };
        let millis = |at: usize| timed.get(at).map_or(0, |(_, ms)| *ms);
        let took = timed.last().map_or(0, |(_, ms)| *ms) - millis(start);
        let facts = crate::landing::facts(turn);
        let read: Vec<&str> = turn
            .iter()
            .filter_map(|e| match e {
                AgentEvent::MessageRead { message_id } => Some(message_id.as_str()),
                _ => None,
            })
            .collect();
        let added = turn
            .iter()
            .filter_map(|e| match e {
                AgentEvent::UserMessage { message_id, text, .. }
                    if read.contains(&message_id.as_str()) && Some(text.as_str()) != message =>
                {
                    own_words(text)
                }
                _ => None,
            })
            .collect();
        let made = !facts.edited.is_empty()
            || !facts.deleted.is_empty()
            || turn.iter().any(|e| {
                matches!(
                    e,
                    AgentEvent::ToolStart {
                        kind: ToolKind::Edit | ToolKind::Bash | ToolKind::Mcp,
                        ..
                    }
                )
            });
        let files = shown_files(&facts.edited, cwd);
        Self {
            message: message.unwrap_or_default().to_string(),
            added,
            reply: facts.reply,
            files,
            made,
            big: made && took >= big.as_millis() as i64,
        }
    }

    /// The agent asked something instead of making something.
    fn asks(&self) -> bool {
        !self.made && self.reply.trim_end().trim_end_matches(['*', '_', ')', '"']).ends_with('?')
    }

    /// There is something the passes could improve.
    fn has_result(&self) -> bool {
        !self.asks() && (self.made || self.reply.chars().count() >= LONG_REPLY)
    }
}

/// Where `turn`, a part of `events`, starts in it.
fn offset(events: &[AgentEvent], turn: &[AgentEvent]) -> Option<usize> {
    let (all, part) = (events.as_ptr_range(), turn.as_ptr_range());
    (all.start <= part.start && part.end <= all.end)
        .then(|| (part.start as usize - all.start as usize) / size_of::<AgentEvent>())
}

/// Files as the chat's folder sees them, without the passes' own proof and
/// Bhippi's notes.
pub fn shown_files(files: &[String], cwd: &Path) -> Vec<String> {
    let shown = |file: &String| {
        let path = Path::new(file);
        let inside = path.strip_prefix(cwd).unwrap_or(path);
        let text = inside.to_string_lossy().replace('\\', "/");
        (!text.is_empty() && !text.contains(".bhippi/")).then_some(text)
    };
    files.iter().filter_map(shown).collect()
}

impl Run {
    /// A new run that waits for its request.
    pub fn new(total: u32) -> Self {
        Self { total: qp::passes(total), ..Self::default() }
    }

    /// More happens without the user doing anything.
    pub fn is_on(&self) -> bool {
        self.view_state().is_on()
    }

    /// Passes follow the turn that runs or just ended: what it says is not
    /// yet the chat's last word.
    pub fn goes_on(&self) -> bool {
        self.armed || matches!(self.phase, Phase::Due | Phase::Working | Phase::Reviewing)
    }

    /// Changes how many passes it has; never fewer than it already needs.
    pub fn set_total(&mut self, total: u32) {
        let running = u32::from(self.phase == Phase::Working);
        self.total = qp::passes(total).max(self.finished + running);
    }

    /// Goes on from where it stands.
    pub fn resume(&mut self) {
        self.phase = match self.phase {
            Phase::Paused(QpPause::SwitchedOff) => Phase::Working,
            Phase::Paused(_) => Phase::Due,
            other => other,
        };
    }

    /// The agent's words no longer hold (`/clear`, an earlier message): what
    /// is on starts over with the next request, the rest is over (`false`).
    pub fn start_over(&mut self) -> bool {
        let on = self.is_on();
        *self = Self { reports: self.reports, ..Self::new(self.total) };
        on
    }

    /// The passes start again at 1 for more work.
    fn restart(&mut self) {
        self.finished = 0;
        self.content = 0;
        self.findings.clear();
        self.confirmed = false;
        self.reviews = 0;
        self.reviewed_after = None;
        self.reviewer = None;
        self.phase = Phase::Due;
    }

    /// Adds what the user said to what they want.
    fn add_words(&mut self, words: &str) {
        self.request = extend(&self.request, words);
    }

    pub fn add_files(&mut self, files: &[String]) {
        for file in files {
            self.files.retain(|f| f != file);
            self.files.push(file.clone());
        }
        let extra = self.files.len().saturating_sub(FILES_MAX);
        self.files.drain(..extra);
    }

    /// A turn ended without an error: what that means here. `false`: the
    /// run is over and can be forgotten.
    pub fn absorb(&mut self, turn: &TurnEnd) -> bool {
        self.add_files(&turn.files);
        for words in &turn.added {
            self.add_words(words);
        }
        let cause = cause(&turn.message);
        match (self.phase, cause) {
            (Phase::Paused(QpPause::SwitchedOff), Cause::Pass(_)) => return false,
            (Phase::Working, Cause::Pass(pass)) => {
                self.finished = pass.max(self.finished).min(self.total);
                self.take_reply(&turn.reply);
                self.phase = Phase::Due;
            }
            // The pass was sent already and comes after this message.
            (Phase::Working, Cause::Own(words)) => self.add_words(&words),
            (Phase::Waiting, Cause::Own(words)) => {
                self.add_words(&words);
                let known = std::mem::take(&mut self.armed);
                if turn.has_result() || (known && !turn.asks()) {
                    self.phase = Phase::Due;
                }
            }
            (Phase::Waiting, _) => {
                if std::mem::take(&mut self.armed) && !self.request.is_empty() {
                    self.phase = Phase::Due;
                }
            }
            (Phase::Due | Phase::Reviewing, Cause::Own(words)) => {
                self.add_words(&words);
                if turn.big {
                    self.restart();
                }
            }
            // The user went on with something else.
            (Phase::Paused(reason), Cause::Own(_)) if reason != QpPause::SwitchedOff => {
                return !turn.made;
            }
            _ => {}
        }
        true
    }

    /// Takes over what a pass says at its end.
    fn take_reply(&mut self, text: &str) {
        let read = reply::read_pass(text);
        if let Some(kind) = read.kind {
            self.kind = Some(kind);
        } else if self.kind.is_none() {
            self.kind = Some(Kind::guess(&self.request, &self.files));
        }
        if !read.checks.is_empty() {
            self.checks = read.checks;
        }
        let nothing_left = read.nothing_left && self.checks.iter().all(|c| c.met);
        self.content = if nothing_left { self.content + 1 } else { 0 };
        self.findings.clear();
        self.confirmed = false;
    }

    /// Takes over a fresh review (`None`: it did not come to one).
    pub fn take_review(&mut self, text: Option<&str>) {
        let review = text.map(reply::read_review).unwrap_or_default();
        self.confirmed = review.nothing_left;
        if !review.points.is_empty() {
            self.content = 0;
        }
        self.findings = review.points;
        self.reviews += 1;
        self.reviewed_after = Some(self.finished);
        self.reviewer = None;
        if self.phase == Phase::Reviewing {
            self.phase = Phase::Due;
        }
    }

    /// What comes next once the chat is free.
    pub fn next(&self) -> Step {
        if self.finished >= self.total {
            return Step::Finish { early: false };
        }
        let looked = self.reviewed_after == Some(self.finished);
        let may_look = !looked && self.reviews < reviews_allowed(self.total);
        if self.finished > 0 && self.content > 0 {
            // The maker's word alone is not enough: a fresh look has to
            // agree, or (without reviewers) a second pass.
            if looked && self.confirmed {
                return Step::Finish { early: true };
            }
            if may_look {
                return Step::Review;
            }
            if self.content >= 2 {
                return Step::Finish { early: true };
            }
        }
        if may_look && reviewed_passes(self.total).contains(&(self.finished + 1)) {
            return Step::Review;
        }
        Step::Pass
    }

    /// The pass it is at.
    fn pass(&self) -> u32 {
        match self.phase {
            Phase::Waiting => 0,
            Phase::Done { .. } => self.finished,
            _ => (self.finished + 1).min(self.total),
        }
    }

    pub fn met(&self) -> u32 {
        self.checks.iter().filter(|c| c.met).count() as u32
    }

    fn view_state(&self) -> QpState {
        match self.phase {
            Phase::Waiting => QpState::Waiting,
            Phase::Due | Phase::Working => QpState::Working,
            Phase::Reviewing => QpState::Reviewing,
            Phase::Paused(why) => QpState::Paused(why),
            Phase::Done { early } => QpState::Done { early },
        }
    }

    pub fn view(&self) -> QpView {
        let pass = self.pass();
        let kind = self.kind.unwrap_or(Kind::Other);
        QpView {
            state: self.view_state(),
            total: self.total,
            pass,
            stage: if pass == 0 { String::new() } else { guides::name(kind, pass, self.total) },
            met: self.met(),
            checks: self.checks.len() as u32,
            reviewer: self.reviewer.clone(),
            since: self.since,
        }
    }
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::ChatStatus;

    use super::*;

    fn own(message: &str) -> TurnEnd {
        TurnEnd { message: message.into(), made: true, ..TurnEnd::default() }
    }

    /// The end of the pass `run` is at.
    fn passed(run: &Run, reply: &str) -> TurnEnd {
        TurnEnd {
            message: guides::pass_message(run, "proof"),
            reply: reply.into(),
            made: true,
            big: true,
            ..TurnEnd::default()
        }
    }

    /// A run whose request is done.
    fn due(total: u32) -> Run {
        let mut run = Run::new(total);
        assert!(run.absorb(&own("Make a wooden chair")));
        assert_eq!(run.phase, Phase::Due);
        run
    }

    const OPEN: &str = "Kind: 3d object\nBenchmark:\n- [x] a\n- [ ] b";
    const CONTENT: &str = "Benchmark:\n- [x] a\n- [x] b\nNothing left to improve";

    /// Runs `run` to its end; the agent answers `reply` to every pass and
    /// every review with `review`. Returns the steps taken.
    fn play(run: &mut Run, reply: &str, review: &str) -> String {
        let mut steps = String::new();
        for _ in 0..40 {
            match run.next() {
                Step::Pass => {
                    steps.push('p');
                    let turn = passed(run, reply);
                    run.phase = Phase::Working;
                    assert!(run.absorb(&turn));
                }
                Step::Review => {
                    steps.push('r');
                    run.phase = Phase::Reviewing;
                    run.take_review(Some(review));
                }
                Step::Finish { early } => {
                    steps.push(if early { 'E' } else { 'F' });
                    return steps;
                }
            }
            assert_eq!(run.phase, Phase::Due);
        }
        panic!("it never ends: {steps}");
    }

    #[test]
    fn all_chosen_passes_run_while_something_is_open() {
        let points = "1. Legs · thin · thicker";
        assert_eq!(play(&mut due(3), OPEN, points), "pppF");
        assert_eq!(play(&mut due(6), OPEN, points), "ppprpppF");
        assert_eq!(play(&mut due(12), OPEN, points), "ppprppprppprpppF");
    }

    #[test]
    fn it_ends_early_only_with_a_second_opinion() {
        // Two passes in a row for 3x.
        assert_eq!(play(&mut due(3), CONTENT, ""), "ppE");
        // A fresh reviewer who agrees for the longer ones.
        assert_eq!(play(&mut due(6), CONTENT, "Nothing left to improve"), "prE");
        assert_eq!(play(&mut due(12), CONTENT, "Nothing left to improve"), "prE");
        // One who does not agree keeps it going, but not for ever.
        assert_eq!(play(&mut due(6), CONTENT, "1. Legs · thin · thicker"), "prprppE");
    }

    #[test]
    fn open_checks_outweigh_the_agents_word() {
        let boast = "Benchmark:\n- [x] a\n- [ ] b\nNothing left to improve";
        assert_eq!(play(&mut due(3), boast, ""), "pppF");
    }

    #[test]
    fn a_pass_brings_kind_and_benchmark() {
        let mut run = due(3);
        let turn = passed(&run, OPEN);
        run.phase = Phase::Working;
        run.absorb(&turn);
        assert_eq!((run.finished, run.met(), run.checks.len()), (1, 1, 2));
        let view = run.view();
        assert_eq!((view.pass, view.total, view.stage.as_str()), (2, 3, "Form and detail"));
        // A pass that writes no list keeps the benchmark as it was.
        let turn = passed(&run, "I made the legs thicker.");
        run.phase = Phase::Working;
        run.absorb(&turn);
        assert_eq!((run.finished, run.checks.len()), (2, 2));
    }

    #[test]
    fn an_empty_chat_waits_for_something_to_improve() {
        let mut run = Run::new(3);
        // Small talk, and a question back.
        run.absorb(&TurnEnd {
            message: "hi".into(),
            reply: "Hello! What shall we make?".into(),
            ..TurnEnd::default()
        });
        assert_eq!(run.phase, Phase::Waiting);
        run.absorb(&TurnEnd {
            message: "a chair".into(),
            reply: format!("{} Which style?", "Some ideas. ".repeat(60)),
            ..TurnEnd::default()
        });
        assert_eq!(run.phase, Phase::Waiting);
        run.absorb(&own("modern"));
        assert_eq!(run.phase, Phase::Due);
        assert_eq!(run.request, "hi → then: a chair → then: modern");
        // A long text is a result too.
        let mut run = Run::new(3);
        run.absorb(&TurnEnd {
            message: "write a poem".into(),
            reply: "A line of a poem.\n".repeat(30),
            ..TurnEnd::default()
        });
        assert_eq!(run.phase, Phase::Due);
    }

    #[test]
    fn switched_on_while_the_agent_works_it_starts_after_that_turn() {
        let mut run = Run { armed: true, request: "Make a chair".into(), ..Run::new(6) };
        assert!(run.goes_on());
        // Even one that Bhippi asked for, or whose reply is short.
        let mut other = run.clone();
        other.absorb(&TurnEnd { message: "[Landing check] …".into(), ..TurnEnd::default() });
        assert_eq!((other.phase, other.request.as_str()), (Phase::Due, "Make a chair"));
        run.absorb(&TurnEnd {
            message: "Make a chair".into(),
            reply: "Done.".into(),
            ..TurnEnd::default()
        });
        assert_eq!((run.phase, run.request.as_str()), (Phase::Due, "Make a chair"));
    }

    #[test]
    fn a_message_in_between_goes_on_or_starts_again() {
        let mut run = due(6);
        run.finished = 3;
        run.checks = vec![Check { text: "a".into(), met: true }];
        run.absorb(&own("make the legs darker"));
        assert_eq!((run.finished, run.phase), (3, Phase::Due));
        assert!(run.request.ends_with("then: make the legs darker"), "{}", run.request);
        // Two minutes of new work: from the start, with the benchmark kept.
        run.absorb(&TurnEnd { big: true, ..own("now build a table that fits it") });
        assert_eq!((run.finished, run.checks.len()), (0, 1));
        // Bhippi's own messages change nothing.
        run.finished = 2;
        for text in ["[Landing check] x", "[Bhippi] Results", "/compact", ""] {
            run.absorb(&TurnEnd { big: true, ..own(text) });
        }
        assert_eq!((run.finished, run.phase), (2, Phase::Due));
    }

    #[test]
    fn a_message_sent_before_the_pass_does_not_count_as_the_pass() {
        let mut run = due(3);
        run.phase = Phase::Working;
        run.absorb(&own("also add a cushion"));
        assert_eq!((run.phase, run.finished), (Phase::Working, 0));
        assert!(run.request.contains("cushion"));
        // Said while a pass ran and read by the agent: it belongs to the goal.
        let turn = TurnEnd { added: vec!["in red".into()], ..passed(&run, OPEN) };
        run.absorb(&turn);
        assert!(run.request.ends_with("then: in red"));
        assert_eq!(run.finished, 1);
    }

    #[test]
    fn switched_off_it_ends_with_the_running_pass() {
        let mut run = due(3);
        let turn = passed(&run, OPEN);
        run.phase = Phase::Paused(QpPause::SwitchedOff);
        assert!(run.absorb(&own("something else")), "the pass still runs");
        let mut back = run.clone();
        assert!(!run.absorb(&turn));
        // Switched on again before that, it goes on as if nothing happened.
        back.resume();
        assert_eq!(back.phase, Phase::Working);
        assert!(back.absorb(&turn));
        assert_eq!(back.finished, 1);
    }

    #[test]
    fn paused_it_ends_when_the_user_makes_something_else() {
        let mut run = due(3);
        run.phase = Phase::Paused(QpPause::Stopped);
        assert!(run.absorb(&TurnEnd { made: false, ..own("why so slow?") }));
        let mut on = run.clone();
        on.resume();
        assert_eq!(on.phase, Phase::Due);
        assert!(!run.absorb(&own("build a table")));
    }

    #[test]
    fn the_number_of_passes_can_change_on_the_way() {
        let mut run = due(12);
        run.finished = 4;
        run.phase = Phase::Working;
        run.set_total(3);
        assert_eq!(run.total, 5, "the running pass becomes the last");
        run.set_total(6);
        assert_eq!(run.total, 6);
        let view = run.view();
        assert_eq!((view.pass, view.total), (5, 6));
    }

    #[test]
    fn clearing_the_chat_keeps_the_light_on_for_the_next_request() {
        let mut run = due(6);
        run.finished = 2;
        assert!(run.start_over());
        assert_eq!((run.phase, run.finished, run.total), (Phase::Waiting, 0, 6));
        assert!(run.request.is_empty());
        let mut done = Run { phase: Phase::Done { early: false }, ..due(3) };
        assert!(!done.start_over());
    }

    #[test]
    fn a_review_that_failed_is_not_asked_for_again() {
        let mut run = due(6);
        run.finished = 3;
        run.kind = Some(Kind::Object);
        assert_eq!(run.next(), Step::Review);
        run.phase = Phase::Reviewing;
        run.take_review(None);
        assert_eq!((run.next(), run.phase), (Step::Pass, Phase::Due));
        assert!(run.findings.is_empty());
    }

    #[test]
    fn the_request_is_the_users_last_words() {
        let user = |text: &str| AgentEvent::UserMessage {
            message_id: "m".into(),
            text: text.into(),
            files: Vec::new(),
        };
        let long = "Build a small web page that shows the weather for the next five days";
        assert_eq!(request_of(&[user("hello"), user(long)]), long);
        assert_eq!(
            request_of(&[user(long), user("ok, go on"), user("[Landing check] fix it")]),
            format!("{long} → then: ok, go on")
        );
        let pass = guides::pass_message(&due(3), "p");
        assert_eq!(request_of(&[user(long), user(&pass), user("[QA pass 1 of 2] x")]), long);
        assert_eq!(request_of(&[]), "");
        let brief = crate::subchats::child_brief("Venus", true, "Write the parser", None);
        assert_eq!(request_of(&[user(&brief)]), "Write the parser");
        let relayed = bhippi_protocol::relay_message("c", "Venus", "Paint the legs");
        assert_eq!(request_of(&[user(&relayed)]), "Paint the legs");
        let huge = request_of(&[user(&"word ".repeat(900)), user("and blue")]);
        assert!(huge.chars().count() <= 820 && huge.ends_with("and blue"), "{huge}");
    }

    #[test]
    fn a_turn_is_read_from_the_stored_events() {
        let at = |ms: i64, event: AgentEvent| (event, ms);
        let user = |id: &str, text: &str| AgentEvent::UserMessage {
            message_id: id.into(),
            text: text.into(),
            files: Vec::new(),
        };
        let status = |status| AgentEvent::Status { status };
        let edit = |path: &str| AgentEvent::FileChanged {
            path: path.into(),
            change: bhippi_protocol::FileChange::Modified,
        };
        let cwd = Path::new("C:/work/chair");
        let timed = [
            at(0, user("u1", "Make a chair")),
            at(10, status(ChatStatus::Running)),
            at(150_000, edit("C:/work/chair/models/chair.glb")),
            at(151_000, edit(".bhippi/qp/venus/before.png")),
            // Read on the way, and one that waits for its own turn.
            at(152_000, user("u2", "in oak")),
            at(153_000, AgentEvent::MessageRead { message_id: "u2".into() }),
            at(154_000, user("u3", "and then a table")),
            at(
                160_000,
                AgentEvent::MessageDone { message_id: "m".into(), text: "Here it is.".into() },
            ),
            at(161_000, status(ChatStatus::Idle)),
        ];
        let two_minutes = Duration::from_secs(120);
        let turn = TurnEnd::read(Some("Make a chair"), &timed, cwd, two_minutes);
        assert_eq!(turn.added, ["in oak"]);
        assert_eq!(turn.files, ["models/chair.glb"]);
        assert_eq!((turn.big, turn.made, turn.reply.as_str()), (true, true, "Here it is."));
        // The next turn answers the message that was stored during this one.
        let mut later = timed.to_vec();
        later.push(at(162_000, AgentEvent::MessageRead { message_id: "u3".into() }));
        later.push(at(162_010, status(ChatStatus::Running)));
        later.push(at(170_000, status(ChatStatus::Idle)));
        let turn = TurnEnd::read(Some("and then a table"), &later, cwd, two_minutes);
        assert_eq!(
            (turn.message.as_str(), turn.big, turn.made),
            ("and then a table", false, false)
        );
        assert!(turn.added.is_empty() && turn.reply.is_empty());
    }

    #[test]
    fn a_run_survives_in_the_store() {
        let mut run = due(12);
        run.phase = Phase::Paused(QpPause::Closed);
        run.kind = Some(Kind::Character);
        run.checks = vec![Check { text: "Skin is not plastic".into(), met: false }];
        let json = serde_json::to_string(&run).unwrap();
        assert_eq!(serde_json::from_str::<Run>(&json).unwrap(), run);
        // One written by an older or newer version still reads.
        let old: Run = serde_json::from_str(r#"{"total":6,"new_field":1}"#).unwrap();
        assert_eq!((old.total, old.phase), (6, Phase::Waiting));
    }
}
