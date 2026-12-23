//! The start-up's steps as the splash tells them: what is being done right
//! now and for how long, how far along it is, and what went wrong. Each real
//! step in `main.rs` reports here through [`super::boot`]; nothing is made up
//! and nothing is paced for show.
//!
//! Times are seconds since the process started.

/// A step of the start-up, in the order it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepId {
    /// The database (`bhippi.db`) is opened and brought up to date.
    Data,
    /// The session runtime: adapters, and chats left running last time end.
    Sessions,
    /// GPUI starts and the app window is made (hidden).
    Window,
    /// The built-in browser and the MCP server agents talk to.
    Server,
    /// Projects, chats and their panes are loaded into the workspace.
    Projects,
    /// The agent CLIs installed on this computer are looked for.
    Agents,
    /// The shell (title bar, side panel, panes) is built and drawn once.
    Panels,
}

impl StepId {
    pub const ALL: [Self; 7] = [
        Self::Data,
        Self::Sessions,
        Self::Window,
        Self::Server,
        Self::Projects,
        Self::Agents,
        Self::Panels,
    ];

    /// The steps the app waits for, one line each on the splash. The agents
    /// are looked for beside them and go on in the app.
    pub const SHOWN: [Self; 6] =
        [Self::Data, Self::Sessions, Self::Window, Self::Server, Self::Projects, Self::Panels];

    fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }

    /// The step's name in the log.
    pub fn label(self) -> &'static str {
        match self {
            Self::Data => "Your data",
            Self::Sessions => "Sessions",
            Self::Window => "Window",
            Self::Server => "MCP server",
            Self::Projects => "Projects",
            Self::Agents => "Agents",
            Self::Panels => "Panels",
        }
    }

    /// What the splash says while the step runs.
    fn doing(self) -> &'static str {
        match self {
            Self::Data => "Opening your data",
            Self::Sessions => "Starting the sessions",
            Self::Window => "Creating the window",
            Self::Server => "Starting the MCP server",
            Self::Projects => "Loading your projects",
            Self::Agents => "Looking for your agents",
            Self::Panels => "Preparing the panels",
        }
    }

    /// One sentence for a step that is taking long: what Bhippi is waiting
    /// on, in plain words.
    fn holding(self) -> &'static str {
        match self {
            Self::Data => "Opening the chat database. A large one takes longer.",
            Self::Sessions => "Starting the session runtime and closing turns left open.",
            Self::Window => "Waiting for the graphics system to make the window.",
            Self::Server => "Starting the built-in browser and the MCP server.",
            Self::Projects => "Loading your projects and chats from the database.",
            Self::Agents => "Asking each agent CLI for its version. This goes on in the app.",
            Self::Panels => "Building the panels and drawing the first frame.",
        }
    }
}

/// After this long a running step is called slow and explained.
pub const SLOW: f32 = 2.5;

#[derive(Debug, Clone, PartialEq)]
enum State {
    Waiting,
    Active {
        since: f32,
    },
    Done {
        took: f32,
        /// What it found, for the log.
        note: String,
    },
    /// Still running when the app was ready: it goes on in the app.
    Later,
    Failed {
        why: String,
    },
}

/// How a step's line looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Not started.
    Waiting,
    Active,
    /// Running for longer than [`SLOW`].
    Slow,
    Done,
    Failed,
}

/// What the splash says at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// "Loading your projects".
    pub line: &'static str,
    /// How long that has been going on, once it is worth reading: "0.6 s".
    pub time: String,
    pub look: Look,
}

/// Every step's state.
#[derive(Debug, Clone)]
pub struct Steps {
    states: [State; 7],
}

impl Default for Steps {
    fn default() -> Self {
        Self { states: std::array::from_fn(|_| State::Waiting) }
    }
}

/// "48 ms", "1.2 s".
pub fn duration(secs: f32) -> String {
    let secs = secs.max(0.);
    if secs < 0.9995 { format!("{:.0} ms", secs * 1000.) } else { format!("{secs:.1} s") }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

impl Steps {
    /// `id` started at `at` (a step already running or over stays as it is).
    pub fn begin(&mut self, id: StepId, at: f32) {
        let state = &mut self.states[id.index()];
        if *state == State::Waiting {
            *state = State::Active { since: at };
        }
    }

    /// `id` finished at `at`, with what it found (`note`, may be empty).
    pub fn done(&mut self, id: StepId, at: f32, note: &str) {
        let state = &mut self.states[id.index()];
        let took = match state {
            State::Active { since } => (at - *since).max(0.),
            State::Done { took, .. } => *took,
            State::Waiting | State::Later | State::Failed { .. } => 0.,
        };
        *state = State::Done { took, note: note.to_string() };
    }

    /// The app is ready without `id`: a step still running goes on there.
    pub fn leave(&mut self, id: StepId) {
        let state = &mut self.states[id.index()];
        if matches!(state, State::Active { .. }) {
            *state = State::Later;
        }
    }

    /// `id` could not be done.
    pub fn fail(&mut self, id: StepId, why: &str) {
        self.states[id.index()] = State::Failed { why: why.to_string() };
    }

    /// The look at `now` of each of [`StepId::SHOWN`].
    pub fn looks(&self, now: f32) -> [Look; 6] {
        StepId::SHOWN.map(|id| match &self.states[id.index()] {
            State::Waiting | State::Later => Look::Waiting,
            State::Active { since } if now - since > SLOW => Look::Slow,
            State::Active { .. } => Look::Active,
            State::Done { .. } => Look::Done,
            State::Failed { .. } => Look::Failed,
        })
    }

    /// How far each step's line is filled at `now`. Nobody knows how long a
    /// step will still take, so a running one fills quickly at first, slower
    /// and slower after, and never to the end.
    pub fn fills(&self, now: f32) -> [f32; 6] {
        StepId::SHOWN.map(|id| match &self.states[id.index()] {
            State::Active { since } => 0.92 * (1. - (-(now - since).max(0.) / 0.7).exp()),
            State::Done { .. } => 1.,
            _ => 0.,
        })
    }

    /// Whether nothing is left but the last step (and the agents, which the
    /// app does not wait for).
    pub fn nearly(&self) -> bool {
        StepId::ALL.iter().zip(&self.states).all(|(id, state)| {
            matches!(id, StepId::Agents | StepId::Panels) || matches!(state, State::Done { .. })
        })
    }

    /// The step the app is waiting for: the first one running, but the
    /// agents only when nothing else is (the app opens without them).
    fn waited_for(&self) -> Option<(StepId, f32)> {
        let running = |&id: &StepId| match self.states[id.index()] {
            State::Active { since } => Some((id, since)),
            _ => None,
        };
        let others = StepId::ALL.iter().filter(|&&id| id != StepId::Agents).find_map(running);
        others.or_else(|| running(&StepId::Agents))
    }

    /// What Bhippi is doing at `now`, in a few words.
    pub fn status(&self, now: f32, ready: bool) -> Status {
        let say = |line, look| Status { line, time: String::new(), look };
        if self.failed().is_some() {
            return say("Bhippi could not start", Look::Failed);
        }
        if ready {
            return say("Ready", Look::Done);
        }
        let Some((id, since)) = self.waited_for() else { return say("Starting", Look::Active) };
        let secs = (now - since).max(0.);
        Status {
            line: id.doing(),
            time: if secs >= 0.4 { format!("{secs:.1} s") } else { String::new() },
            look: if secs > SLOW { Look::Slow } else { Look::Active },
        }
    }

    /// What the start-up is held up by at `now`, when the step it waits for
    /// has been running for longer than [`SLOW`] or a step has failed: one
    /// sentence.
    pub fn holding(&self, now: f32) -> Option<String> {
        if let Some(why) = self.failed() {
            return Some(format!("{}. Click to close.", capital(why)));
        }
        let (id, since) = self.waited_for()?;
        (now - since > SLOW).then(|| id.holding().to_string())
    }

    /// The failure, if a step failed.
    fn failed(&self) -> Option<&str> {
        self.states.iter().find_map(|state| match state {
            State::Failed { why } => Some(why.as_str()),
            _ => None,
        })
    }

    /// How many of [`StepId::SHOWN`] are done, and how many there are.
    pub fn progress(&self) -> (usize, usize) {
        let done = self.looks(0.).into_iter().filter(|&look| look == Look::Done).count();
        (done, StepId::SHOWN.len())
    }

    /// Each finished step's time, for the log: "Your data 48 ms, Window 0.3 s".
    pub fn times(&self) -> String {
        let done = StepId::ALL.iter().zip(&self.states).filter_map(|(&id, state)| match state {
            State::Done { took, note } if note.is_empty() => {
                Some(format!("{} {}", id.label(), duration(*took)))
            }
            State::Done { took, note } => {
                Some(format!("{} {} ({note})", id.label(), duration(*took)))
            }
            _ => None,
        });
        done.collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_is_being_done_and_for_how_long() {
        let mut steps = Steps::default();
        assert_eq!(steps.status(0., false).line, "Starting");
        assert_eq!(steps.looks(0.), [Look::Waiting; 6]);
        steps.begin(StepId::Data, 0.10);
        let status = steps.status(0.20, false);
        assert_eq!((status.line, status.time.as_str()), ("Opening your data", ""));
        assert_eq!(steps.looks(0.20)[0], Look::Active);
        // The seconds show once there is something to read.
        assert_eq!(steps.status(1.35, false).time, "1.2 s");
        steps.done(StepId::Data, 0.148, "");
        assert_eq!(steps.looks(5.)[0], Look::Done);
        assert_eq!(steps.progress(), (1, 6));
        // A late second report changes nothing.
        steps.begin(StepId::Data, 9.);
        assert_eq!(steps.looks(9.)[0], Look::Done);
        assert_eq!(steps.status(9., true).line, "Ready");
    }

    #[test]
    fn it_names_the_step_the_app_waits_for_and_not_the_agents_beside_it() {
        let mut steps = Steps::default();
        steps.begin(StepId::Agents, 1.);
        assert_eq!(steps.status(1.2, false).line, "Looking for your agents");
        steps.begin(StepId::Panels, 1.1);
        assert_eq!(steps.status(1.2, false).line, "Preparing the panels");
        // The agents take long, but the app does not wait for them.
        steps.done(StepId::Panels, 1.3, "");
        steps.leave(StepId::Agents);
        steps.leave(StepId::Server);
        // They have no line, so none is left open when the app is ready.
        assert_eq!(steps.looks(9.)[5], Look::Done);
        assert_eq!(steps.looks(9.)[3], Look::Waiting);
        assert_eq!(steps.holding(9.), None);
    }

    #[test]
    fn a_running_step_fills_its_line_but_only_a_finished_one_is_full() {
        let mut steps = Steps::default();
        steps.begin(StepId::Data, 0.);
        assert_eq!(steps.fills(0.)[0], 0.);
        assert!(steps.fills(1.)[0] > steps.fills(0.3)[0]);
        assert!(steps.fills(60.)[0] < 0.95);
        steps.done(StepId::Data, 60., "");
        assert_eq!(steps.fills(60.)[..2], [1., 0.]);
        assert!(!steps.nearly());
        for id in [StepId::Sessions, StepId::Window, StepId::Server, StepId::Projects] {
            steps.done(id, 61., "");
        }
        assert!(steps.nearly());
    }

    #[test]
    fn the_log_gets_each_step_with_what_it_found() {
        let mut steps = Steps::default();
        steps.begin(StepId::Data, 0.);
        steps.done(StepId::Data, 0.048, "");
        steps.begin(StepId::Projects, 1.);
        steps.done(StepId::Projects, 2.5, "12 loaded");
        assert_eq!(steps.times(), "Your data 48 ms, Projects 1.5 s (12 loaded)");
    }

    #[test]
    fn a_slow_step_is_explained_and_a_quick_one_is_not() {
        let mut steps = Steps::default();
        steps.begin(StepId::Data, 0.);
        assert_eq!(steps.holding(1.), None);
        assert_eq!(steps.status(SLOW + 0.5, false).look, Look::Slow);
        assert_eq!(steps.looks(SLOW + 0.5)[0], Look::Slow);
        let why = steps.holding(SLOW + 0.5).unwrap_or_default();
        assert!(why.contains("database"), "{why}");
        steps.done(StepId::Data, 4., "");
        assert_eq!(steps.holding(4.1), None);
    }

    #[test]
    fn a_failure_is_said_in_words() {
        let mut steps = Steps::default();
        steps.begin(StepId::Data, 0.);
        steps.fail(StepId::Data, "the database is locked");
        let status = steps.status(1., false);
        assert_eq!((status.line, status.look), ("Bhippi could not start", Look::Failed));
        assert_eq!(steps.holding(1.).as_deref(), Some("The database is locked. Click to close."));
    }

    #[test]
    fn durations_read_as_milliseconds_then_seconds() {
        assert_eq!(duration(0.0484), "48 ms");
        assert_eq!(duration(0.9996), "1.0 s");
        assert_eq!(duration(3.24), "3.2 s");
        assert_eq!(duration(-1.), "0 ms");
    }
}
