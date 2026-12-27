//! What the QP button shows: one field of small squares
//! (docs/qp-plan.md §3).
//!
//! At rest only the mark is there, a ring of twelve squares: twelve passes
//! are the most. A press sends squares out from the pointer through the
//! whole button. While the passes wait a light walks round the ring and
//! single squares glimmer behind the words; while one works the light runs,
//! the ring fills with every pass that is done, and a soft wave crosses the
//! button. At the end the ring becomes a check.
//!
//! What a square shows follows from the state and the time ([`Moment`]), so
//! it is tested without a window. Nothing is drawn again unless something
//! moves: never while it is off, and never while Windows' animation effects
//! are, when every state has a still picture of its own.

use std::cell::Cell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bhippi_protocol::qp::{QpPause, QpState, QpView};
use gpui::{
    Bounds, Context, Hsla, Pixels, Point, Render, Rgba, Task, Window, canvas, div, fill, point,
    prelude::*, px,
};

use crate::motion;
use crate::pixels::Grid;
use crate::status;
use crate::theme::{Theme, active_theme, mix};

/// A square's side and the gap to the next, in px.
const SIDE: f32 = 2.;
const GAP: f32 = 1.;
const ROWS: i32 = 7;
/// The button's height: its ends are half circles.
pub(super) const HEIGHT: f32 = 26.;
/// From the button's edge to the first and from the last column.
const MARGIN: f32 = 5.;
/// The mark is five squares wide and high, and begins at this column and row.
const MARK: i32 = 5;
const MARK_COL: i32 = 1;
const MARK_ROW: i32 = 1;
/// The mark's place in the button, in px.
pub(super) const MARK_X: f32 = MARGIN + SIDE + GAP;
pub(super) const MARK_W: f32 = MARK as f32 * (SIDE + GAP) - GAP;

/// The ring, clockwise from the top.
const RING: [(i32, i32); 12] = [
    (2, 0),
    (3, 0),
    (4, 1),
    (4, 2),
    (4, 3),
    (3, 4),
    (2, 4),
    (1, 4),
    (0, 3),
    (0, 2),
    (0, 1),
    (1, 0),
];
/// The check, in the order it is drawn.
const CHECK: [(i32, i32); 5] = [(0, 3), (1, 4), (2, 3), (3, 2), (4, 1)];

// Times in seconds.
/// Once round the ring: right after a press, while the passes wait, and
/// while one works.
const ROUND: f32 = 0.42;
const WALK: f32 = 2.4;
const RUN: f32 = 1.3;
/// A wave through the button.
const WAVE: f32 = 2.6;
/// After a press: the squares spread (px a second) and go out again.
const BURST: f32 = 1.1;
const SPREAD: f32 = 230.;
/// The squares under the pointer while the button is held down.
const TOUCH: f32 = 0.6;
/// Switched off, the squares go out one after another.
const FADE: f32 = 0.4;
/// The burst of a pass that begins, against a press's.
const SOFT: f32 = 0.55;

/// How often it draws while the passes wait: slower than the shared tick,
/// because an idle chat may wait like this for hours.
const WALK_STEP: Duration = Duration::from_millis(80);
/// A press spreads from where the pointer went down this long ago at most.
const HELD: Duration = Duration::from_secs(2);

/// What the button shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Off,
    Waiting,
    Working,
    Reviewing,
    Paused,
    Done,
}

impl Look {
    fn of(state: QpState) -> Self {
        match state {
            QpState::Off | QpState::Paused(QpPause::SwitchedOff) => Self::Off,
            QpState::Waiting => Self::Waiting,
            QpState::Working => Self::Working,
            QpState::Reviewing => Self::Reviewing,
            QpState::Paused(_) => Self::Paused,
            QpState::Done { .. } => Self::Done,
        }
    }

    fn is_on(self) -> bool {
        matches!(self, Self::Waiting | Self::Working | Self::Reviewing)
    }
}

/// Everything the squares depend on. Times in seconds, places in px from
/// the button's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Moment {
    look: Look,
    /// How far the ring is filled, 0 to 1.
    filled: f32,
    /// The clock of what goes round; `None`: nothing moves.
    clock: Option<f32>,
    burst: Option<Burst>,
    /// Since the pointer went down, and where.
    touch: Option<(f32, (f32, f32))>,
    /// Since it was switched off.
    out: Option<f32>,
}

/// Squares that run out from a point.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Burst {
    since: f32,
    from: (f32, f32),
    strength: f32,
}

/// A square that is lit: how bright, and how far its colour is from the
/// mark's (or the field's) to the reviewer's.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lit {
    at: (i32, i32),
    light: f32,
    other: f32,
}

/// A number from 0 to 1 that belongs to a square, so each has a way of its
/// own that is the same in every frame.
fn chance(col: i32, row: i32, salt: u32) -> f32 {
    let h = (col as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((row as u32).wrapping_mul(668_265_263))
        .wrapping_add(salt.wrapping_mul(2_147_483_647));
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

/// How bright the square at `at` behind the words is. `x`, `y`: its middle
/// in a button `width` px wide.
fn glow(m: &Moment, at: (i32, i32), (x, y): (f32, f32), width: f32) -> f32 {
    let (a, b) = (chance(at.0, at.1, 0), chance(at.0, at.1, 7));
    let mut light = 0f32;
    if let Some(t) = m.clock.filter(|_| m.look.is_on()) {
        // Each has a slow rhythm of its own, and few are up at a time.
        let turn = (t / (2.6 + 2.2 * b) + a).fract();
        light = (turn * TAU).sin().max(0.).powi(4) * 0.4 * (0.4 + 0.6 * b);
        if m.look != Look::Waiting {
            let wave = (t / WAVE).fract() * (width + 30.) - 15.;
            let wave = if m.look == Look::Reviewing { width - wave } else { wave };
            light = light.max((-(x - wave).powi(2) / 60.).exp() * 0.55 * (0.2 + 0.8 * a));
        }
    }
    // An uneven edge: some squares are a little ahead, some behind.
    let far = |from: (f32, f32)| (x - from.0).hypot(y - from.1) + (a - 0.5) * 10.;
    if let Some(burst) = m.burst {
        let behind = (10. + burst.since * SPREAD - far(burst.from)) / 80.;
        let lit = if behind <= 0. {
            0.
        } else if behind < 0.1 {
            0.35 + 6.5 * behind
        } else {
            (1. - (behind - 0.1) / (0.75 + 1.1 * a)).max(0.).powf(1.5)
        };
        light = light.max(lit * (0.35 + 0.65 * b) * burst.strength);
    }
    if let Some((since, from)) = m.touch
        && far(from) < 10.
    {
        let lit = (since / 0.05).min(1.) * (1. - motion::ease_in_out_cubic(since / TOUCH));
        light = light.max(lit * (0.35 + 0.65 * b));
    }
    if let Some(since) = m.out {
        let gone = (since / FADE * 1.35 - a * 0.35).clamp(0., 1.);
        light = light.max((1. - gone) * if b > 0.45 { 0.3 } else { 0.06 });
    }
    light
}

/// The mark's squares, in its own five by five.
fn mark(m: &Moment) -> Vec<Lit> {
    let lit = |at, light| Lit { at, light, other: 0. };
    let ring = |light: &dyn Fn(f32) -> (f32, f32)| {
        // A light runs once round it when the squares spread.
        let swirl = |i: f32| match m.burst.filter(|_| m.look.is_on()) {
            Some(burst) if burst.since / ROUND * 12. >= i => {
                ((i - burst.since / ROUND * 12.) * 0.25).exp() * burst.strength
            }
            _ => 0.,
        };
        RING.iter()
            .enumerate()
            .map(|(i, at)| {
                let (light, other) = light(i as f32);
                Lit { at: *at, light: light.max(swirl(i as f32)), other }
            })
            .collect()
    };
    let filled = |i: f32| 0.2 + 0.42 * (m.filled * 12. - i).clamp(0., 1.);
    // How far the head of the light is past square `i`, in squares.
    let past = |i: f32, t: f32, back: bool| {
        let turn = (t / RUN).fract() * 12.;
        if back { (i + turn).rem_euclid(12.) } else { (turn - i).rem_euclid(12.) }
    };
    let tail = |past: f32| match past {
        // The next one is about to light up.
        p if p > 11.4 => (p - 11.4) / 0.6,
        p => (1. - p / 4.5).max(0.),
    };
    match (m.look, m.clock) {
        (Look::Off, _) => ring(&|_| (0.95, 0.)),
        // It goes on where the light of the press ends, at the top.
        (Look::Waiting, Some(t)) => ring(&|i| {
            let turn = (t - ROUND) / WALK - i / 12. + 0.5;
            (0.34 + 0.5 * motion::breathe(turn.rem_euclid(1.), 0.), 0.)
        }),
        (Look::Waiting, None) => ring(&|_| (0.62, 0.)),
        (Look::Working, Some(t)) => ring(&|i| (filled(i).max(tail(past(i, t, false))), 0.)),
        // A fresh reviewer goes the other way, in another colour.
        (Look::Reviewing, Some(t)) => ring(&|i| {
            let past = past(i, t, true);
            (filled(i).max(tail(past)), (1. - past / 4.).max(0.))
        }),
        // Still: what is done is bright, and the next square says who works.
        (Look::Working | Look::Reviewing, None) => ring(&|i| {
            let next = (m.filled * 12. - i).abs() < 0.5;
            let other = if next && m.look == Look::Reviewing { 1. } else { 0. };
            (if next { 0.6 + 0.4 * other } else { filled(i) * 1.4 }, other)
        }),
        (Look::Paused, _) => {
            (0..MARK).flat_map(|row| [1, 3].map(|col| lit((col, row), 0.92))).collect()
        }
        (Look::Done, _) => {
            let since = m.burst.map_or(BURST, |b| b.since);
            let drawn = |i: usize| ((since - 0.05 * i as f32) / 0.12).clamp(0., 1.);
            CHECK.iter().enumerate().map(|(i, at)| lit(*at, drawn(i))).collect()
        }
    }
}

/// Where the squares lie in a button.
struct Field {
    grid: Grid,
    corner: Point<Pixels>,
    width: f32,
    cols: i32,
}

impl Field {
    fn new(button: Bounds<Pixels>, scale: f32) -> Self {
        // Squares are whole pixels of the display, so at 125 % they are a
        // little larger. The mark keeps its place all the same, and with it
        // the margins on both sides.
        let mark = (MARK_COL + MARK / 2, MARK_ROW + MARK / 2);
        let middle = point(px(MARK_X + MARK_W / 2.), button.size.height / 2.);
        let grid = Grid::new(SIDE, GAP, scale).around(mark, button.origin + middle);
        let width = f32::from(button.size.width);
        let margin = f32::from(grid.square(0, 0).left() - button.origin.x);
        Self { grid, corner: button.origin, width, cols: grid.fit(width - 2. * margin) }
    }

    fn middle(&self, (col, row): (i32, i32)) -> (f32, f32) {
        let middle = self.grid.square(col, row).center() - self.corner;
        (middle.x.into(), middle.y.into())
    }

    /// The squares behind the words, all round the mark. In the button's
    /// round ends those that would come near its edge are left out.
    fn squares(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        const END: f32 = HEIGHT / 2.;
        let all = (0..self.cols).flat_map(|col| (0..ROWS).map(move |row| (col, row)));
        all.filter(|(col, row)| {
            let mark = |n: i32, from: i32| (from..from + MARK).contains(&n);
            !(mark(*col, MARK_COL) && mark(*row, MARK_ROW))
        })
        .filter(|at| {
            let (x, y) = self.middle(*at);
            let from_end = x.min(self.width - x);
            from_end >= END || (END - from_end).hypot(y - END) < END - 3.85
        })
    }
}

/// The colours of a state.
struct Inks {
    field: Hsla,
    mark: Rgba,
    /// The light of a fresh reviewer.
    other: Rgba,
}

impl Inks {
    fn of(state: QpState, theme: &Theme) -> Self {
        let mark = match Look::of(state) {
            // Off it is an icon like the others in the row.
            Look::Off => theme.text_muted,
            Look::Paused if state == QpState::Paused(QpPause::Failed) => theme.warn,
            Look::Paused => theme.text,
            _ => theme.accent_green,
        };
        Self { field: theme.accent_green.into(), mark, other: theme.text }
    }

    fn mark(&self, square: &Lit) -> Hsla {
        Hsla::from(mix(self.mark, self.other, square.other)).opacity(square.light)
    }
}

/// Draws the squares of one moment into the button at `bounds`.
fn paint(m: &Moment, inks: &Inks, bounds: Bounds<Pixels>, window: &mut Window) {
    let field = Field::new(bounds, window.scale_factor());
    let mut square = |at: (i32, i32), color: Hsla| {
        if color.a > 0.012 {
            window.paint_quad(fill(field.grid.square(at.0, at.1), color));
        }
    };
    for at in field.squares() {
        square(at, inks.field.opacity(glow(m, at, field.middle(at), field.width).min(1.)));
    }
    for lit in mark(m) {
        square((lit.at.0 + MARK_COL, lit.at.1 + MARK_ROW), inks.mark(&lit));
    }
}

/// The ring alone, still, filled as far as `filled` (0 to 1): in front of a
/// pass's chip in the conversation.
pub(super) fn ring(filled: f32, theme: &Theme) -> impl IntoElement + use<> {
    let (rest, done) = (Hsla::from(theme.text_faint).opacity(0.55), theme.accent_green.into());
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let grid = Grid::new(SIDE, GAP, window.scale_factor()).at(bounds.origin);
            for (i, (col, row)) in RING.iter().enumerate() {
                let ink = if (i as f32) < (filled * 12.).round() { done } else { rest };
                window.paint_quad(fill(grid.square(*col, *row), ink));
            }
        },
    )
    .flex_none()
    .size(px(MARK_W))
}

/// The squares as a small view of its own: its frames draw it and the
/// chat's light chrome again, never the transcript.
pub(super) struct Squares {
    view: QpView,
    epoch: Instant,
    /// How far the ring was filled before the last change, and when that was.
    from: f32,
    changed: Option<Instant>,
    /// Since when, from where and how strongly the squares spread.
    burst: Option<(Instant, (f32, f32), f32)>,
    touch: Option<(Instant, (f32, f32))>,
    out: Option<Instant>,
    /// Where the button was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// The next frame while the passes wait.
    walk: Option<Task<()>>,
    drawn: Instant,
}

impl Squares {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            view: QpView::default(),
            epoch: now,
            from: 0.,
            changed: None,
            burst: None,
            touch: None,
            out: None,
            place: Rc::default(),
            walk: None,
            drawn: now,
        }
    }

    /// The pointer went down at `at` in the window: the squares under it
    /// light up before it is let go.
    pub(super) fn touch(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let at = at - self.place.get().origin;
        self.touch = Some((Instant::now(), (at.x.into(), at.y.into())));
        cx.notify();
    }

    /// `news`: it happens now, so it may move; else it only shows how things
    /// stand (the chat was just opened).
    pub(super) fn set(&mut self, view: &QpView, news: bool, cx: &mut Context<Self>) {
        const MIDDLE: (f32, f32) = (MARK_X + MARK_W / 2., HEIGHT / 2.);
        let now = Instant::now();
        let (was, is) = (Look::of(self.view.state), Look::of(view.state));
        self.from = self.filled(now);
        self.changed = news.then_some(now);
        let pressed = self.touch.take().filter(|(at, _)| now.duration_since(*at) < HELD);
        let burst = if is == Look::Done && was != is {
            Some(((0., HEIGHT / 2.), 1.))
        } else if is.is_on() && (!was.is_on() || view.total != self.view.total) {
            Some((pressed.map_or(MIDDLE, |(_, at)| at), 1.))
        } else if is.is_on() && view.pass > self.view.pass {
            Some((MIDDLE, SOFT))
        } else {
            None
        };
        self.burst = burst
            .filter(|_| news)
            .map(|(from, strength)| (now, from, strength))
            .or(self.burst.filter(|_| is.is_on()));
        self.out = (news && was.is_on() && is != Look::Done && !is.is_on()).then_some(now);
        if is.is_on() && !was.is_on() {
            self.epoch = now;
        }
        self.view = view.clone();
        cx.notify();
    }

    /// How far the ring is filled at `now`: it grows into a new value.
    fn filled(&self, now: Instant) -> f32 {
        let to = self.view.progress();
        self.changed.map_or(to, |at| motion::lerp(self.from, to, motion::PROGRESS.at(at, now)))
    }

    /// Whether something moves that lasts only a moment (a press, a pass
    /// that is done): drawn as smoothly as the display can.
    fn springs(&self, now: Instant) -> bool {
        let runs = |at: Option<Instant>, seconds: f32| {
            at.is_some_and(|at| now.duration_since(at).as_secs_f32() < seconds)
        };
        runs(self.burst.map(|b| b.0), BURST)
            || runs(self.touch.map(|t| t.0), TOUCH)
            || runs(self.out, FADE)
            || self.changed.is_some_and(|at| motion::PROGRESS.running(at, now))
    }

    /// How things stand at `now`; `moves`: animation effects are on.
    fn moment(&self, now: Instant, moves: bool) -> Moment {
        let since = |at: Instant| now.duration_since(at).as_secs_f32();
        let look = Look::of(self.view.state);
        if !moves {
            let filled = self.view.progress();
            return Moment { look, filled, clock: None, burst: None, touch: None, out: None };
        }
        Moment {
            look,
            filled: self.filled(now),
            // Starts again once an hour: a number of seconds this small is
            // still exact.
            clock: Some((now.duration_since(self.epoch).as_secs_f64() % 3600.) as f32),
            burst: self
                .burst
                .map(|(at, from, strength)| Burst { since: since(at), from, strength })
                .filter(|b| b.since < BURST),
            touch: self.touch.map(|(at, place)| (since(at), place)).filter(|t| t.0 < TOUCH),
            out: self.out.map(since).filter(|s| *s < FADE),
        }
    }

    /// Draws the next frame of the walk, unless something else (the live
    /// line) drew the button meanwhile. Ends by itself when it is not on
    /// screen: only drawing asks for the next one.
    fn walk(&mut self, cx: &mut Context<Self>) {
        if self.walk.is_some() {
            return;
        }
        self.walk = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WALK_STEP).await;
            let _ = this.update(cx, |this, cx| {
                this.walk = None;
                if this.view.state != QpState::Waiting {
                    // Something else moves it now, or nothing does.
                } else if this.drawn.elapsed() < WALK_STEP / 2 {
                    this.walk(cx);
                } else {
                    cx.notify();
                }
            });
        }));
    }
}

impl Render for Squares {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::render_stats::count("qp_mark");
        let now = Instant::now();
        self.drawn = now;
        let moves = status::motion(cx);
        let springs = moves && self.springs(now);
        if springs {
            window.request_animation_frame();
        } else if moves && self.view.state == QpState::Waiting {
            self.walk(cx);
        }
        let runs = matches!(self.view.state, QpState::Working | QpState::Reviewing);
        let tick = (moves && runs && !springs).then(status::redraw_on_tick);
        let moment = self.moment(now, moves);
        let inks = Inks::of(self.view.state, &active_theme(window, cx));
        let place = self.place.clone();
        let squares = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                place.set(bounds);
                paint(&moment, &inks, bounds, window);
            },
        );
        // Over the button's border too: places are counted from its corner.
        div()
            .absolute()
            .top(px(-1.))
            .bottom(px(-1.))
            .left(px(-1.))
            .right(px(-1.))
            .child(squares.size_full())
            .children(tick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKS: [Look; 6] =
        [Look::Off, Look::Waiting, Look::Working, Look::Reviewing, Look::Paused, Look::Done];
    /// The button with "QP", "3x" or "2/3", and with "10/12".
    const WIDTHS: [f32; 4] = [30., 57., 66., 72.];

    /// `look` in the middle of nothing, `clock` seconds on.
    fn at(look: Look, clock: Option<f32>) -> Moment {
        Moment { look, filled: 1. / 3., clock, burst: None, touch: None, out: None }
    }

    fn field(width: f32, scale: f32) -> Field {
        let size = gpui::size(px(width), px(HEIGHT));
        Field::new(Bounds::new(point(px(100.), px(40.)), size), scale)
    }

    /// How bright every square behind the words is.
    fn glows(m: &Moment) -> Vec<((f32, f32), f32)> {
        let field = field(57., 1.);
        let glow = |at| (field.middle(at), glow(m, at, field.middle(at), field.width));
        field.squares().map(glow).collect()
    }

    #[test]
    fn the_squares_stay_inside_the_round_button() {
        for width in WIDTHS {
            for scale in [1., 1.25, 1.5, 1.75, 2., 3.] {
                let field = field(width, scale);
                assert!(field.squares().count() > 6, "{width} at {scale}");
                for at in field.squares() {
                    let square = field.grid.square(at.0, at.1);
                    for corner in [
                        square.origin,
                        square.top_right(),
                        square.bottom_left(),
                        square.bottom_right(),
                    ] {
                        let corner = corner - field.corner;
                        let (x, y) = (f32::from(corner.x), f32::from(corner.y) - HEIGHT / 2.);
                        let from_end = x.min(width - x).min(HEIGHT / 2.);
                        let out = (HEIGHT / 2. - from_end).hypot(y);
                        assert!(out < HEIGHT / 2. - 1., "{at:?} in {width} at {scale}: {out}");
                    }
                }
            }
        }
        // As much room on the right as on the left. Where a scale makes the
        // squares larger, the last column may be missing.
        for width in WIDTHS {
            for scale in [1., 1.25, 1.5, 1.75, 2., 3.] {
                let field = field(width, scale);
                let middles = || field.squares().map(|at| field.middle(at).0);
                let first = middles().fold(width, f32::min);
                let more = width - middles().fold(0., f32::max) - first;
                let column = field.middle((1, 0)).0 - field.middle((0, 0)).0;
                let most = if scale.fract() == 0. { 1e-3 } else { column };
                assert!((-1e-3..most).contains(&more), "{width} at {scale}: {first}, {more}");
            }
        }
    }

    #[test]
    fn the_mark_keeps_its_place_at_every_scale() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 3.] {
            let field = field(30., scale);
            let middle = field.middle((MARK_COL + 2, MARK_ROW + 2));
            let off = (middle.0 - 15.).abs().max((middle.1 - HEIGHT / 2.).abs());
            assert!(off <= 0.5 / scale + 1e-3, "{middle:?} at {scale}");
        }
    }

    #[test]
    fn it_moves_only_while_it_is_on() {
        for look in LOOKS {
            let picture = |clock| {
                let m = at(look, Some(clock));
                (mark(&m), glows(&m))
            };
            assert_eq!(picture(0.7) != picture(1.3), look.is_on(), "{look:?}");
        }
    }

    #[test]
    fn every_state_has_a_picture_of_its_own_without_motion() {
        let mut seen: Vec<Vec<Lit>> = Vec::new();
        for look in LOOKS {
            let still = at(look, None);
            assert!(glows(&still).iter().all(|(_, light)| *light == 0.), "{look:?}");
            let picture = mark(&still);
            assert!(picture.iter().all(|s| s.light > 0.2 && s.light <= 1.), "{look:?}");
            assert!(!seen.contains(&picture), "{look:?} looks like another state");
            seen.push(picture);
        }
        // Nothing pops in: the check is all there.
        assert!(mark(&at(Look::Done, None)).iter().all(|s| s.light == 1.));
    }

    #[test]
    fn a_press_spreads_from_the_pointer_and_dies_away() {
        let after = |since| {
            let burst = Some(Burst { since, from: (45., 13.), strength: 1. });
            Moment { burst, ..at(Look::Waiting, Some(0.)) }
        };
        let lit = |since: f32, near: bool| {
            let glows = glows(&after(since));
            let there = glows.iter().filter(|((x, _), _)| ((x - 45.).abs() < 8.) == near);
            let there: Vec<f32> = there.map(|(_, light)| *light).collect();
            there.iter().sum::<f32>() / there.len() as f32
        };
        assert!(lit(0.02, true) > 3. * lit(0.02, false), "first under the pointer");
        assert!(lit(0.02, true) > 0.3, "and at once");
        assert!(lit(0.15, false) > 0.25, "then everywhere: {}", lit(0.15, false));
        assert!(lit(0.8, true) < 0.12 && lit(0.8, false) < 0.12, "then it is calm again");
        // At its end nothing jumps.
        for (((_, last), (_, after)), n) in
            glows(&after(BURST)).iter().zip(glows(&at(Look::Waiting, Some(0.)))).zip(0..)
        {
            assert!((last - after).abs() < 0.02, "square {n}: {last} and {after}");
        }
    }

    #[test]
    fn a_touch_shows_at_once_and_only_under_the_pointer() {
        let held = |since| Moment { touch: Some((since, (45., 13.))), ..at(Look::Off, Some(0.)) };
        let glows_at = |since| glows(&held(since));
        assert!(glows_at(0.05).iter().any(|(_, light)| *light > 0.8));
        for ((x, _), light) in glows_at(0.05) {
            assert!(light == 0. || (x - 45.).abs() < 16., "{x} is lit too");
        }
        assert!(glows_at(TOUCH).iter().all(|(_, light)| *light < 0.01), "it goes out by itself");
    }

    #[test]
    fn switched_off_the_squares_go_out() {
        let sum = |since| {
            let m = Moment { out: Some(since), ..at(Look::Off, Some(0.)) };
            glows(&m).iter().map(|(_, light)| light).sum::<f32>()
        };
        let mut last = f32::MAX;
        for step in 0..=8 {
            let now = sum(step as f32 * FADE / 8.);
            assert!(now < last, "always fewer");
            last = now;
        }
        assert!(sum(0.) > 5. && last < 0.01, "{last}");
    }

    #[test]
    fn the_light_goes_round_and_comes_back_to_the_top() {
        let brightest = |look, t| {
            let ring = mark(&Moment { filled: 0., ..at(look, Some(t)) });
            (0..12).max_by(|a, b| ring[*a].light.total_cmp(&ring[*b].light)).unwrap()
        };
        for i in 0..12 {
            let t = RUN * (i as f32 + 0.1) / 12.;
            assert_eq!(brightest(Look::Working, t), i);
            assert_eq!(brightest(Look::Reviewing, t), (12 - i) % 12, "the other way");
        }
        assert_eq!(brightest(Look::Working, RUN * 1.01), 0);
        // While it waits the light is soft and wide, but it goes round too.
        assert_eq!(brightest(Look::Waiting, ROUND), 0);
        assert_eq!(brightest(Look::Waiting, ROUND + WALK / 4.), 3);
    }

    #[test]
    fn the_ring_fills_with_every_pass() {
        for done in 0..=12 {
            let still = Moment { filled: done as f32 / 12., ..at(Look::Working, None) };
            let bright = mark(&still).iter().filter(|s| s.light > 0.8).count();
            assert_eq!(bright, done, "of 12");
        }
    }
}
