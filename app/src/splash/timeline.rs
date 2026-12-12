//! The launch splash's clockwork, apart from any window: when it may open
//! onto the app, how its status lines are paced, and where the finale is at
//! any moment. Pure maths, so it is unit-tested.
//!
//! Times are in seconds. The artwork's clock ([`MIN_SHOWN`]) only advances
//! while frames are drawn, so a busy start-up never skips the drawing-in;
//! the give-up clock and the status lines run on real time.

/// Long enough for the artwork to draw itself in, on the fastest launch.
pub const MIN_SHOWN: f32 = 2.3;
/// A launch that never reports ready still opens.
pub const GIVE_UP: f32 = 25.;
/// How long each status line stays before the next replaces it.
pub const LINE: f32 = 0.19;
/// How long, after the window is ready, the splash waits for the agents'
/// line before it opens without it.
pub const AGENTS_GRACE: f32 = 1.2;

/// The finale's phases, from the moment it starts: the construction folds
/// away and the pixels fly into the mark, the mark settles, then the camera
/// pushes through it.
pub const GATHER: f32 = 0.8;
pub const SETTLE: f32 = 0.5;
pub const OPEN: f32 = 1.15;
/// The card starts growing during the gather and fills the app window's
/// place before the push.
pub const EXPAND_AT: f32 = 0.45;
pub const EXPAND: f32 = 0.75;
/// The whole finale.
pub const FINALE: f32 = GATHER + SETTLE + OPEN;
/// With Windows' animation effects off: a plain fade instead.
pub const FADE: f32 = 0.3;

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn ease_out(t: f32) -> f32 {
    1. - (1. - clamp01(t)).powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
}

/// Overshoots a little, then settles at 1.
pub fn ease_out_back(t: f32) -> f32 {
    let t = clamp01(t);
    1. + 2.2 * (t - 1.).powi(3) + 1.2 * (t - 1.).powi(2)
}

/// Smoothstep from `a` to `b`.
pub fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = clamp01((t - a) / (b - a));
    x * x * (3. - 2. * x)
}

/// Progress of something that starts `delay` in and lasts `duration`.
pub fn span(t: f32, delay: f32, duration: f32) -> f32 {
    clamp01((t - delay) / duration)
}

/// Where the finale is, `f` seconds after it started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Phases {
    /// 0–1 through the gather.
    pub gather: f32,
    /// 0–1 through the settle.
    pub settle: f32,
    /// 0–1 through the push through the mark.
    pub open: f32,
    /// How far the card has grown towards the app window's place (eased).
    pub grow: f32,
    /// How far the mark has glided to the card's centre (eased).
    pub glide: f32,
    /// What is left of the construction drawing (1 all, 0 none).
    pub construction: f32,
    /// What is left of the info column and status line.
    pub info: f32,
}

impl Phases {
    /// Before the finale: everything shown where it rests.
    pub const IDLE: Self =
        Self { gather: 0., settle: 0., open: 0., grow: 0., glide: 0., construction: 1., info: 1. };

    pub fn at(f: f32) -> Self {
        if f < 0. {
            return Self::IDLE;
        }
        Self {
            gather: clamp01(f / GATHER),
            settle: span(f, GATHER, SETTLE),
            open: span(f, GATHER + SETTLE, OPEN),
            grow: ease_in_out(span(f, EXPAND_AT, EXPAND)),
            glide: ease_in_out(clamp01(f / (GATHER * 0.95))),
            construction: 1. - ease_in_out(clamp01(f / (GATHER * 0.8))),
            info: 1. - ease_out(clamp01(f / 0.38)),
        }
    }

    /// The card fills the app window's place.
    pub fn covered(&self) -> bool {
        self.grow >= 1.
    }

    /// The push has started: the app window must be showing under the splash.
    #[cfg(test)]
    pub fn opening(&self) -> bool {
        self.open > 0.
    }

    #[cfg(test)]
    pub fn done(&self) -> bool {
        // Within rounding of the end.
        self.open >= 1. - 1e-4
    }
}

// ── the push ───────────────────────────────────────────────────────────────────────────────────

/// The camera eases back a touch over this share of the push before it
/// rushes in.
pub const PULL_BACK: f32 = 0.16;
/// How far it eases back (a share of the mark's size).
pub const PULL_DEPTH: f32 = 0.05;
/// The share of the push by which the counter has opened over the whole
/// stage (the app is revealed); the rest is the strands and sparks rushing
/// past and the bloom settling.
pub const REVEAL: f32 = 0.72;
/// How much faster (in the zoom's exponent) the innermost strands fly than
/// the outermost: depth gives parallax.
pub const PARALLAX: f32 = 0.5;

/// The push's camera at `open` (0–1): `(pull, rush)`, the slight scale-down
/// of the pull back (1 none) and the rush's 0–1 progress in log-zoom space,
/// an ease-in so the camera accelerates into the mark.
pub fn push_curve(open: f32) -> (f32, f32) {
    let open = clamp01(open);
    let pull = 1. - PULL_DEPTH * (std::f32::consts::PI * clamp01(open / PULL_BACK)).sin();
    // The rush starts while the pull back is still returning, so the camera
    // never stops.
    let from = PULL_BACK * 0.55;
    let u = clamp01((open - from) / (1. - from));
    (pull, u.powf(1.7))
}

/// The camera's zoom at `open`, given the zoom at which the counter covers
/// the stage (`cover`): exactly `cover` at [`REVEAL`], and on past it.
pub fn push_zoom(open: f32, cover: f32) -> f32 {
    let cover = cover.max(1.01);
    let (_, at_reveal) = push_curve(REVEAL);
    let max = cover.powf(1. / at_reveal.max(1e-3));
    let (pull, rush) = push_curve(open);
    pull * max.powf(rush)
}

/// A strand or spark at `depth` (0 far … 1 near) moves with the camera's
/// zoom raised by its parallax: near ones rush past faster.
pub fn parallax(zoom: f32, depth: f32) -> f32 {
    zoom.max(1e-3).powf(1. + PARALLAX * clamp01(depth))
}

/// A spring that settles at 0: an overshoot then a smaller undershoot over
/// `s` 0–1 (the mark's pop as it settles).
pub fn spring(s: f32) -> f32 {
    let s = clamp01(s);
    (-4.5 * s).exp() * (3. * std::f32::consts::PI * s).sin()
}

/// The bloom at the reveal: a short pulse (0–1) peaking at [`REVEAL`].
pub fn bloom(open: f32) -> f32 {
    if open <= 0. {
        return 0.;
    }
    let x = (open - REVEAL) / if open < REVEAL { 0.1 } else { 0.16 };
    (-x * x).exp()
}

/// The light sweep across the mark during the settle: where the band is
/// (0 left of the mark … 1 right of it) and how bright (0–1).
pub fn sweep(settle: f32) -> (f32, f32) {
    let u = span(settle, 0.12, 0.78);
    (ease_in_out(u), (std::f32::consts::PI * u).sin())
}

/// The plain fade's opacity (1 shown … 0 gone), `f` seconds after it started.
pub fn fade(f: f32) -> f32 {
    1. - ease_in_out(clamp01(f / FADE))
}

/// The status lines: every line reported so far, shown one at a time, each
/// for at least [`LINE`] however fast they arrive.
#[derive(Debug, Clone, Default)]
pub struct StatusLines {
    lines: Vec<String>,
    shown: usize,
    /// When the shown line came up.
    since: f32,
}

impl StatusLines {
    /// Adds a line (a line already said is not repeated).
    pub fn push(&mut self, line: impl Into<String>, now: f32) {
        let line = line.into();
        if line.is_empty() || self.lines.contains(&line) {
            return;
        }
        if self.lines.is_empty() {
            self.since = now;
        }
        self.lines.push(line);
    }

    /// Moves on to the next line once the shown one has been up long enough.
    /// Returns whether the shown line changed.
    pub fn tick(&mut self, now: f32) -> bool {
        if self.shown + 1 < self.lines.len() && now - self.since >= LINE {
            self.shown += 1;
            self.since = now;
            return true;
        }
        false
    }

    /// The line on screen and how long it has been there.
    pub fn current(&self, now: f32) -> Option<(&str, f32)> {
        self.lines.get(self.shown).map(|line| (line.as_str(), (now - self.since).max(0.)))
    }

    /// The two reports before the current one, never the queued ones.
    pub fn history(&self) -> &[String] {
        &self.lines[self.shown.saturating_sub(2)..self.shown]
    }

    /// Every line has been on screen, the last one for at least [`LINE`].
    pub fn caught_up(&self, now: f32) -> bool {
        !self.lines.is_empty() && self.shown + 1 >= self.lines.len() && now - self.since >= LINE
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }
}

/// What the app behind has reported.
#[derive(Debug, Clone, Copy, Default)]
pub struct Readiness {
    /// When the app window had drawn its first frames.
    pub app_ready_at: Option<f32>,
    /// The agents' line came (or detection finished).
    pub agents_settled: bool,
}

impl Readiness {
    /// The app may be shown: its window is drawn, and the agents have
    /// answered or had [`AGENTS_GRACE`] to.
    pub fn ready(&self, now: f32) -> bool {
        match self.app_ready_at {
            Some(at) => self.agents_settled || now - at >= AGENTS_GRACE,
            None => false,
        }
    }
}

/// Whether the finale should start: the app is ready, the lines have caught
/// up and the artwork has had [`MIN_SHOWN`] to draw in; or [`GIVE_UP`] has
/// passed whatever happened.
pub fn finale_due(drawn: f32, elapsed: f32, ready: bool, caught_up: bool) -> bool {
    elapsed >= GIVE_UP || (ready && caught_up && drawn >= MIN_SHOWN)
}

/// The artwork's clock: advances with each frame, but never by more than a
/// frame at 30 fps, so a stalled start-up pauses the drawing instead of
/// skipping it.
#[derive(Debug, Clone, Copy, Default)]
pub struct ArtClock {
    pub t: f32,
}

impl ArtClock {
    pub const MAX_STEP: f32 = 1. / 30.;

    /// Advances by `dt` real seconds; returns the step taken.
    pub fn advance(&mut self, dt: f32) -> f32 {
        let step = dt.clamp(0., Self::MAX_STEP);
        self.t += step;
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_finale_runs_its_phases_in_order() {
        let idle = Phases::at(-1.);
        assert_eq!(idle, Phases::IDLE);
        assert!(!idle.opening() && !idle.done() && !idle.covered());

        let start = Phases::at(0.);
        assert_eq!((start.gather, start.open, start.grow), (0., 0., 0.));
        assert!((start.construction - 1.).abs() < 1e-6);

        // The card starts growing during the gather and has filled the app's
        // place before the push begins.
        assert_eq!(Phases::at(EXPAND_AT - 0.01).grow, 0.);
        assert!(Phases::at(EXPAND_AT + 0.1).grow > 0.);
        const { assert!(EXPAND_AT + EXPAND <= GATHER + SETTLE) };
        let settled = Phases::at(GATHER + SETTLE);
        assert!(settled.covered() && !settled.opening());
        assert_eq!(settled.construction, 0.);
        assert_eq!(settled.info, 0.);
        assert_eq!(settled.gather, 1.);

        let pushing = Phases::at(GATHER + SETTLE + 0.1);
        assert!(pushing.opening() && !pushing.done());
        assert!(Phases::at(FINALE).done());
        assert!((FINALE - 2.45).abs() < 1e-6);
    }

    #[test]
    fn phases_only_move_forward() {
        let mut last = Phases::at(0.);
        let mut f = 0.;
        while f <= FINALE + 0.1 {
            let now = Phases::at(f);
            assert!(now.gather >= last.gather && now.settle >= last.settle);
            assert!(now.open >= last.open && now.grow >= last.grow && now.glide >= last.glide);
            assert!(now.construction <= last.construction && now.info <= last.info);
            last = now;
            f += 0.01;
        }
    }

    #[test]
    fn the_fade_takes_a_third_of_a_second() {
        assert_eq!(fade(0.), 1.);
        assert!(fade(0.15) > 0. && fade(0.15) < 1.);
        assert_eq!(fade(FADE), 0.);
    }

    #[test]
    fn history_never_previews_queued_steps() {
        let mut lines = StatusLines::default();
        for step in ["A", "B", "C", "D", "E"] {
            lines.push(step, 0.);
        }
        assert!(lines.history().is_empty());
        for t in 1..=3 {
            assert!(lines.tick(t as f32));
        }
        assert_eq!(lines.history(), ["B", "C"]);
        assert_eq!(lines.current(3.).unwrap().0, "D");
    }

    #[test]
    fn status_lines_are_paced_and_never_repeated() {
        let mut lines = StatusLines::default();
        assert!(!lines.caught_up(0.));
        lines.push("Opening your data…", 0.);
        lines.push("Starting the MCP server", 0.);
        lines.push("Starting the MCP server", 0.);
        lines.push("", 0.);
        lines.push("Ready", 0.);
        assert_eq!(lines.len(), 3);

        // All three arrived at once; they come up one at a time.
        assert_eq!(lines.current(0.).map(|(l, _)| l), Some("Opening your data…"));
        assert!(!lines.tick(0.1));
        assert!(lines.tick(LINE));
        assert_eq!(lines.current(LINE).map(|(l, _)| l), Some("Starting the MCP server"));
        assert!(!lines.tick(LINE + 0.1));
        assert!(lines.tick(2. * LINE + 0.01));
        assert_eq!(lines.current(1.).map(|(l, _)| l), Some("Ready"));
        // The last line stays readable before the splash may go.
        assert!(!lines.caught_up(2. * LINE + 0.1));
        assert!(lines.caught_up(3. * LINE + 0.02));
        assert!(!lines.tick(5.));

        // A late line is shown, and the splash is behind again until it is.
        lines.push("Agents · Claude Code ✓", 5.);
        assert!(!lines.caught_up(5.));
        assert!(lines.tick(5.));
        assert!(lines.caught_up(5. + LINE));
    }

    #[test]
    fn readiness_waits_for_the_window_and_briefly_for_the_agents() {
        let mut boot = Readiness::default();
        assert!(!boot.ready(100.));
        boot.app_ready_at = Some(1.);
        assert!(!boot.ready(1.5));
        assert!(boot.ready(1. + AGENTS_GRACE));
        boot.agents_settled = true;
        assert!(boot.ready(1.));
    }

    #[test]
    fn the_finale_waits_for_everything_or_gives_up() {
        // Ready and caught up, but the artwork has not drawn in yet.
        assert!(!finale_due(1.0, 1.0, true, true));
        assert!(finale_due(MIN_SHOWN, 2.5, true, true));
        // Lines still to show, or not ready.
        assert!(!finale_due(5., 5., true, false));
        assert!(!finale_due(5., 5., false, true));
        // A launch that never reports ready still opens.
        assert!(finale_due(0.5, GIVE_UP, false, false));
    }

    #[test]
    fn the_art_clock_pauses_through_a_stall() {
        let mut clock = ArtClock::default();
        clock.advance(1. / 60.);
        clock.advance(0.4);
        assert!((clock.t - (1. / 60. + ArtClock::MAX_STEP)).abs() < 1e-6);
        clock.advance(-1.);
        assert!((clock.t - (1. / 60. + ArtClock::MAX_STEP)).abs() < 1e-6);
    }

    #[test]
    fn the_push_pulls_back_then_accelerates_through_the_reveal() {
        let cover = 20.;
        assert!((push_zoom(0., cover) - 1.).abs() < 1e-5);
        // A slight pull back first.
        let dip = push_zoom(PULL_BACK / 2., cover);
        assert!(dip < 1. && dip > 1. - PULL_DEPTH - 0.01, "{dip}");
        // Exactly covering at the reveal, and on past it.
        assert!((push_zoom(REVEAL, cover) / cover - 1.).abs() < 0.03);
        assert!(push_zoom(1., cover) > cover * 1.5);
        // After the pull back it only ever speeds up (in log-zoom per step).
        let mut last_step = 0.;
        let mut open = PULL_BACK;
        while open + 0.01 <= 1. - 1e-3 {
            let step = push_zoom(open + 0.01, cover).ln() - push_zoom(open, cover).ln();
            assert!(step > 0. && step >= last_step - 1e-4, "{open}: {step} < {last_step}");
            last_step = step;
            open += 0.01;
        }
    }

    #[test]
    fn near_strands_rush_past_faster() {
        assert_eq!(parallax(1., 1.), 1.);
        assert!(parallax(4., 1.) > parallax(4., 0.5));
        assert!((parallax(4., 0.) - 4.).abs() < 1e-5);
        // Pulled back, the near ones pull back further too.
        assert!(parallax(0.95, 1.) < 0.95);
    }

    #[test]
    fn the_pop_and_bloom_settle() {
        assert!(spring(0.).abs() < 1e-6);
        assert!(spring(0.15) > 0.3);
        assert!(spring(0.5) < 0.);
        assert!(spring(1.).abs() < 0.02);
        assert_eq!(bloom(0.), 0.);
        assert!((bloom(REVEAL) - 1.).abs() < 1e-6);
        assert!(bloom(1.) < 0.1 && bloom(REVEAL - 0.3) < 0.01);
        let (at, bright) = sweep(0.);
        assert_eq!((at, bright), (0., 0.));
        assert!(sweep(0.5).1 > 0.9);
        assert_eq!(sweep(1.).0, 1.);
    }

    #[test]
    fn easings_start_at_zero_and_end_at_one() {
        for ease in [ease_out, ease_in_out, ease_out_back] {
            assert!(ease(0.).abs() < 1e-6);
            assert!((ease(1.) - 1.).abs() < 1e-6);
        }
        assert_eq!(span(0.5, 1., 1.), 0.);
        assert_eq!(span(3., 1., 1.), 1.);
        assert!((smooth(0., 1., 0.5) - 0.5).abs() < 1e-6);
    }
}
