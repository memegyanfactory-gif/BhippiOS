//! What a pointer looks like: an arrow in the colour of its agent, its name
//! and what it does, and what it holds.

use std::time::Instant;

use bhippi_ui::icons::Icon;
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::theme::{Theme, mix, with_alpha};
use bhippi_video::{Kind, Who};
use gpui::{BoxShadow, Corners, Hsla, Pixels, Rgba, SharedString, point, px, rgb, rgba};

use super::since;
use crate::line::brush::{Box4, Brush, Pen, Shape};
use crate::line::shades::Shades;
use crate::who::fill;

/// A ring goes out so long from where it was pressed, in seconds.
pub(super) const RINGS: f32 = 0.4;
/// A name that changes gets its new width in so long.
const GROWS: f32 = 0.16;
/// Where the name stands beside the tip, how high it is, and the room in it.
const TAG: [f32; 2] = [15., 17.];
const HIGH: f32 = 20.;
const SIDE: f32 = 9.;
/// Between the name and what it does.
const GAP: f32 = 6.;
/// What it holds is under its name.
const CARD: [f32; 2] = [18., 43.];
const KNOB: f32 = 150.;
/// So many letters at most are read on something that is brought.
const LETTERS: usize = 26;

/// What it holds.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Card {
    Brings(SharedString, Kind),
    Knob { name: SharedString, value: SharedString, part: f32 },
    Words(SharedString),
    Choice { what: SharedString, now: SharedString },
}

/// How it is painted now.
pub(super) struct Look {
    pub tip: [f32; 2],
    /// So far it is only a dot, from 0 to 1.
    pub dot: f32,
    pub ink: Rgba,
    pub name: SharedString,
    pub says: SharedString,
    /// What it does is said beside its name.
    pub says_it: bool,
    pub seen: f32,
    /// So far it is pressed.
    pub held: f32,
    pub rings: Option<f32>,
    /// How much of it is seen.
    pub card: Option<(Card, f32)>,
    /// Its name stands over it: what is below has to be read.
    pub up: bool,
    /// Nothing moves.
    pub still: bool,
}

/// The box with its name, on its way to another width.
#[derive(Default)]
pub(super) struct Tag {
    /// As wide as it has to be, as wide as it was, and since when.
    goal: f32,
    from: f32,
    then: Option<Instant>,
}

impl Tag {
    fn now(&self, now: Instant) -> f32 {
        let Some(then) = self.then else { return self.goal };
        let k = (since(then, now) / GROWS).min(1.);
        self.from + (self.goal - self.from) * ease_out_cubic(k)
    }

    /// How wide it is when it has to be so wide.
    fn wide(&mut self, goal: f32, still: bool, now: Instant) -> f32 {
        if (goal - self.goal).abs() > 0.5 {
            let first = self.goal == 0.;
            (self.from, self.goal) = (self.now(now), goal);
            self.then = (!first && !still).then_some(now);
        }
        self.now(now)
    }

    pub fn moves(&self, now: Instant) -> bool {
        self.then.is_some_and(|then| since(then, now) < GROWS)
    }
}

/// The last of the first so many letters, for a card with little room.
pub(super) fn last_words(text: &str, some: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let some = some.min(line.chars().count());
    let from = some.saturating_sub(LETTERS);
    let words: String = line.chars().skip(from).take(some - from).collect();
    if from > 0 { format!("\u{2026}{words}") } else { words }
}

fn short(name: &str) -> SharedString {
    if name.chars().count() <= LETTERS {
        return name.to_string().into();
    }
    let start: String = name.chars().take(LETTERS - 1).collect();
    format!("{}\u{2026}", start.trim_end()).into()
}

/// The clips somebody has in hand, each with a line of their colour.
pub(super) fn edges(b: &mut Brush, all: &[(Box4, Rgba, f32)]) {
    let (wide, high) = (b.wide(), b.high());
    let top = crate::line::rows::RULER;
    b.within([0., top, wide, high - top], |b| {
        b.layer(|b| {
            for ([x, y, w, h], ink, much) in all {
                if *w >= 2. && *x < wide && x + w > 0. {
                    let r = 5_f32.min(w / 2.).min(h / 2.);
                    b.ring([*x, *y, *w, *h], r, 1.5, with_alpha(*ink, *much));
                }
            }
        });
    });
}

pub(super) fn pointer(b: &mut Brush, look: &Look, tag: &mut Tag, theme: &Theme, now: Instant) {
    let [x, y] = look.tip;
    if look.dot > 0. {
        b.faint(look.seen * look.dot, |b| {
            let edge = if theme.is_dark() { rgb(0x101010) } else { rgb(0xffffff) };
            b.layer(|b| {
                b.dot(x + 3., y + 4., 6., edge);
                b.dot(x + 3., y + 4., 4.5, look.ink);
            });
        });
        if look.dot >= 1. {
            return;
        }
    }
    let name = b.width(&look.name, Pen::Note);
    let says = if look.says_it { b.width(&look.says, Pen::Said) + GAP } else { 0. };
    let goal = name + says + SIDE * 2.;
    let wide = tag.wide(goal, look.still, now);
    // At the right and at the lower edge it stands on the other side.
    let left = x + TAG[0] + goal + 6. > b.wide();
    let high = if look.card.is_some() { CARD[1] + 42. } else { TAG[1] + HIGH };
    let over = look.up || y + high + 6. > b.high();
    let tag_x = if left { (x - wide - 6.).max(2.) } else { x + TAG[0] };
    let tag_y = if over { y - HIGH - 5. } else { y + TAG[1] };
    let much = look.seen * (1. - look.dot);
    b.faint(much, |b| {
        if let Some((card, seen)) = &look.card {
            let above = if over { Some(tag_y - 5.) } else { None };
            b.faint(look.seen * seen, |b| paint_card(b, card, look, [x, y], above, left, theme));
        }
        let part = [tag_x, tag_y, wide, HIGH];
        // The corner towards the arrow is a sharp one.
        let round = match (left, over) {
            (false, false) => [3., SIDE, SIDE, SIDE],
            (true, false) => [SIDE, 3., SIDE, SIDE],
            (true, true) => [SIDE, SIDE, 3., SIDE],
            (false, true) => [SIDE, SIDE, SIDE, 3.],
        };
        b.layer(|b| {
            shadow(b, part, SIDE, 0.32, 8., 2.);
            b.corners(part, round, look.ink);
        });
        let ink = rgb(0x111111);
        b.within(part, |b| {
            b.layer(|b| {
                let at = [tag_x + SIDE, tag_y + HIGH / 2. - 0.5];
                b.words(&look.name, Pen::Note, at, ink);
                if look.says_it {
                    let at = [at[0] + name + GAP, at[1]];
                    b.words(&look.says, Pen::Said, at, with_alpha(ink, 0.86));
                }
            });
        });
        arrow(b, look, theme);
    });
}

/// Somebody on the card of a video: the arrow, and the name where there is
/// room for it.
pub(crate) fn on_card(b: &mut Brush, tip: [f32; 2], who: &Who, theme: &Theme) {
    let look = Look {
        tip,
        dot: 0.,
        ink: fill(who, theme),
        name: who.name.to_string().into(),
        says: SharedString::default(),
        says_it: false,
        seen: 1.,
        held: 0.,
        rings: None,
        card: None,
        up: false,
        still: true,
    };
    if b.wide() < 150. {
        return arrow(b, &look, theme);
    }
    pointer(b, &look, &mut Tag::default(), theme, Instant::now());
}

/// The arrow itself. Drawn as a shape and not as a sign, which would only
/// stand on whole pixels and tremble on its way.
fn arrow(b: &mut Brush, look: &Look, theme: &Theme) {
    let ([x, y], k) = (look.tip, 1. - look.held * 0.16);
    let at = move |dx: f32, dy: f32| {
        move |[a, c]: [f32; 2]| [x + (a - 1.4) * k + dx, y + (c - 1.6) * k + dy]
    };
    let edge = if theme.is_dark() { rgb(0x101010) } else { rgb(0xffffff) };
    b.layer(|b| {
        let dark = |much: f32| Hsla::from(rgba(0x000000ff)).opacity(much);
        b.outline(5., dark(0.13), |s| outline(s, at(0.4, 2.2)));
        b.outline(2.6, dark(0.2), |s| outline(s, at(0.2, 1.4)));
        b.outline(3., edge, |s| outline(s, at(0., 0.)));
        b.shapes(look.ink, |s| outline(s, at(0., 0.)));
        if let Some(k) = look.rings {
            let r = 15. * (0.2 + 0.8 * ease_out_cubic(k));
            let ink = with_alpha(look.ink, 0.9 * (1. - k));
            b.ring([x - r, y - r, r * 2., r * 2.], r, 2., ink);
        }
    });
}

/// In a box of 21 by 23, its tip at the upper left.
fn outline(s: &mut Shape, at: impl Fn([f32; 2]) -> [f32; 2]) {
    s.go(at([2., 1.7]));
    s.line(at([18.2, 10.1]));
    s.bend(at([18.08, 11.72]), at([18.9, 10.46]), at([18.82, 11.48]));
    s.line(at([11.58, 13.8]));
    s.line(at([8.28, 19.92]));
    s.bend(at([6.66, 19.76]), at([7.91, 20.61]), at([6.89, 20.51]));
    s.line(at([1.05, 2.66]));
    s.bend(at([2., 1.7]), at([0.84, 1.99]), at([1.4, 1.39]));
    s.close();
}

fn shadow(b: &mut Brush, part: Box4, r: f32, much: f32, soft: f32, low: f32) {
    let place = b.place(part);
    let corners: Corners<Pixels> = Corners::all(px(r));
    let shadow = BoxShadow {
        color: Hsla::from(rgba(0x000000ff)).opacity(much),
        offset: point(px(0.), px(low)),
        blur_radius: px(soft),
        spread_radius: px(0.),
    };
    b.window.paint_shadows(place, corners, &[shadow]);
}

/// `above`: it ends there, because there is no room below.
fn paint_card(
    b: &mut Brush,
    card: &Card,
    look: &Look,
    [x, y]: [f32; 2],
    above: Option<f32>,
    left: bool,
    theme: &Theme,
) {
    let ground = if theme.is_dark() { rgb(0x272727) } else { rgb(0xffffff) };
    let line = if theme.is_dark() { rgb(0x404040) } else { rgb(0xd2d2d2) };
    let put = |wide: f32, high: f32, b: &Brush| {
        let at = if left { x - wide - 8. } else { x + CARD[0] };
        let at = at.clamp(2., (b.wide() - wide - 2.).max(2.));
        [at, above.map_or(y + CARD[1], |end| end - high), wide, high]
    };
    let ground_of = |b: &mut Brush, part: Box4, r: f32, edge: Rgba, thick: f32| {
        b.layer(|b| {
            shadow(b, part, r, if theme.is_dark() { 0.5 } else { 0.22 }, 20., 7.);
            b.framed(part, r, ground, thick, edge);
        });
    };
    let text = |text: &SharedString| -> SharedString { short(text) };
    match card {
        Card::Brings(name, kind) => {
            let name = text(name);
            let wide = b.width(&name, Pen::Name) + 36.;
            let part = put(wide, 27., b);
            ground_of(b, part, 7., look.ink, 1.5);
            let [x, y, ..] = part;
            let shades = Shades::new(theme);
            let sign = with_alpha(shades.of(*kind).edge, 1.);
            b.layer(|b| {
                b.icon(sign_of(*kind), [x + 9., y + 7.], 13., sign);
                b.words(&name, Pen::Name, [x + 27., y + 13.], theme.text);
            });
        }
        Card::Knob { name, value, part } => {
            let place = put(KNOB, 42., b);
            ground_of(b, place, 10., line, 1.);
            let [x, y, w, _] = place;
            let long = w - 22.;
            let value_wide = b.width(value, Pen::Note);
            b.layer(|b| {
                let rest = mix(ground, theme.text, 0.18);
                b.round([x + 11., y + 30., long, 3.], 1.5, rest);
                let full = (long * part.clamp(0., 1.)).max(3.);
                b.round([x + 11., y + 30., full, 3.], 1.5, look.ink);
                b.words(name, Pen::Name, [x + 11., y + 16.], theme.text);
                b.words(value, Pen::Note, [x + w - 11. - value_wide, y + 16.], theme.text);
            });
        }
        Card::Words(words) => {
            let wide = (b.width(words, Pen::Name) + 26.).max(64.);
            let part = put(wide, 28., b);
            ground_of(b, part, 7., look.ink, 1.5);
            let [x, y, ..] = part;
            b.layer(|b| {
                let end = b.words(words, Pen::Name, [x + 11., y + 13.5], theme.text);
                b.fill([(x + 12.5 + end).round(), y + 7., 1., 14.], theme.text);
            });
        }
        Card::Choice { what, now } => {
            let (what, now) = (text(what), text(now));
            let long = b.width(&what, Pen::Name) + b.width(&now, Pen::Note);
            let part = put((long + 40.).max(120.), 30., b);
            ground_of(b, part, 9., line, 1.);
            let [x, y, w, _] = part;
            let end = b.width(&now, Pen::Note);
            b.layer(|b| {
                b.words(&what, Pen::Name, [x + 11., y + 14.5], theme.text_muted);
                b.words(&now, Pen::Note, [x + w - 11. - end, y + 14.5], theme.text);
            });
        }
    }
}

/// What lies on such a layer.
fn sign_of(kind: Kind) -> Icon {
    match kind {
        Kind::Subtitles => Icon::Subtitles,
        Kind::Titles => Icon::Type,
        Kind::Overlay => Icon::Layers,
        Kind::Picture => Icon::Film,
        Kind::Voice => Icon::Wave,
        Kind::Music => Icon::Music,
        Kind::Effects => Icon::VolumeUp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_are_read_at_their_end() {
        assert_eq!(last_words("DUSK CAMP", 4), "DUSK");
        assert_eq!(last_words("DUSK\nCAMP", 99), "DUSK CAMP");
        let long = "There is a lake that is not on any map";
        assert_eq!(last_words(long, 10), "There is a");
        let end = last_words(long, 38);
        assert!(end.ends_with("on any map") && end.chars().count() == LETTERS + 1, "{end}");
        assert_eq!(short("A name that is far too long to be read").chars().count(), LETTERS);
        assert_eq!(short("Camp").to_string(), "Camp");
    }

    #[test]
    fn a_name_grows_and_does_not_jump() {
        let now = Instant::now();
        let mut tag = Tag::default();
        assert_eq!((tag.wide(60., false, now), tag.moves(now)), (60., false));
        assert_eq!((tag.wide(140., false, now), tag.moves(now)), (60., true));
        let half = tag.wide(140., false, now + std::time::Duration::from_millis(80));
        assert!((100. ..140.).contains(&half), "{half}");
        let later = now + std::time::Duration::from_millis(170);
        assert_eq!((tag.wide(140., false, later), tag.moves(later)), (140., false));
        assert_eq!(tag.wide(60., true, later), 60.);
    }
}
