//! What stands beside the picture (`docs/video-plan.md` §14.4, §14.16): the
//! shelves at the left with the rail that opens them, the settings at the
//! right.

use bhippi_ui::icons::icon;
use bhippi_ui::kit::tooltip;
use bhippi_ui::status::motion;
use bhippi_ui::theme::{RADIUS_SURFACE, RADIUS_XL, SPACE_2XS, SPACE_XS, Theme, with_alpha};
use gpui::{
    AnyElement, AnyView, App, Bounds, BoxShadow, Context, Div, IntoElement, Pixels, Point,
    StyleRefinement, Window, canvas, div, point, prelude::*, px, rgba,
};

use super::Desk;
use crate::comes::Comes;
use crate::film_view::draw::ground;
use crate::jobs;
use crate::library::{LibraryEvent, Shelf};
use crate::parts::lifted;
use crate::settings::SettingsEvent;
use crate::thing::Thing;

/// In a narrower pane they lie over the picture.
const NARROW: f32 = 620.;
/// In a narrower one there is only room for one of them.
const BOTH: f32 = 840.;
/// From here on they are a little wider.
const WIDE: f32 = 830.;
/// They come in so long, in seconds, and from so far.
const COMES: f32 = 0.22;
const FROM: f32 = 10.;
/// A button of the rail, and with the gap after it.
const BUTTON: f32 = 30.;
const STEP: f32 = 32.;
/// Beside the ground the picture stands on.
const EDGE: f32 = 10.;
/// Beside the picture on its ground, when nothing else is there.
const SIDE: f32 = 18.;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Side {
    #[default]
    Library,
    Settings,
}

#[derive(Default)]
pub(super) struct Sides {
    library: Comes,
    settings: Comes,
    /// The one that was opened last: it is seen when there is room for one.
    last: Side,
    /// There is room for one only.
    tight: bool,
    /// They lie over the picture.
    over: bool,
}

impl Sides {
    /// Something is on its way.
    pub fn move_now(&self) -> bool {
        self.library.moves() || self.settings.moves()
    }

    /// Which of those that are open are seen: the shelves, and the settings.
    fn seen(&self, [library, settings]: [bool; 2]) -> [bool; 2] {
        if self.tight && library && settings {
            [self.last == Side::Library, self.last == Side::Settings]
        } else {
            [library, settings]
        }
    }
}

/// The middle of a button, when the rail is there, in so many columns.
pub(super) fn shelf_in(rail: Bounds<Pixels>, cols: usize, shelf: Shelf) -> Option<Point<Pixels>> {
    let i = Shelf::ALL.iter().position(|s| *s == shelf)?;
    let some = rail.size.width > px(0.) && cols > 0;
    let at = |n: usize| px(SPACE_XS + 1. + n as f32 * STEP + BUTTON / 2.);
    some.then(|| rail.origin + point(at(i % cols), at(i / cols)))
}

/// Where everything lies beside each other: from the left, and how wide.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Laid {
    /// So many columns has the rail.
    cols: usize,
    library: [f32; 2],
    settings: [f32; 2],
    /// The ground of the picture.
    stage: [f32; 2],
    /// Room beside the picture on its ground: left and right.
    beside: [f32; 2],
    /// What is open lies over the picture.
    over: bool,
}

/// `shelves`: how many buttons the rail has. `parts`: so much is seen of the
/// shelves and of the settings.
fn laid([w, h]: [f32; 2], shelves: usize, parts: [f32; 2]) -> Laid {
    let cols = (shelves as f32 * STEP / (h - SIDE).max(60.)).ceil().clamp(1., 3.);
    let over = w < NARROW;
    let wide = if w < WIDE { 228. } else { 252. };
    let right = if w < WIDE && !over { 240. } else { 256. };
    let rail = SIDE + cols * STEP;
    let parts = if over { [0.; 2] } else { parts };
    // With the shelves open they stand between the rail and the picture.
    let from = EDGE + (rail + 8. + wide) * parts[0];
    let to = w - EDGE - (8. + right) * parts[1];
    let alone = if w - 2. * EDGE < 480. { [rail, 24.] } else { [rail + 12.; 2] };
    let mix = |i: usize| alone[i] + (SIDE - alone[i]) * parts[i];
    Laid {
        cols: cols as usize,
        library: [if over { 0. } else { rail + 8. }, wide],
        settings: [w - right - if over { 8. } else { EDGE }, right],
        stage: [from, (to - from).max(0.)],
        beside: [mix(0), mix(1)],
        over,
    }
}

impl Desk {
    /// What is over the bar: the picture on its ground, and what is open
    /// beside it.
    pub(super) fn middle(
        &mut self,
        [w, h]: [f32; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        (self.sides.tight, self.sides.over) = (w < BOTH, w < NARROW);
        let (seen, on) = (self.sides(cx), motion(cx));
        let parts = [
            self.sides.library.part(seen[0], COMES, on),
            self.sides.settings.part(seen[1], COMES, on),
        ];
        if self.sides.move_now() {
            window.request_animation_frame();
        }
        // What is kept of its painting is as faint as it was then.
        if self.sides.library.moves() {
            self.library.update(cx, |_, cx| cx.notify());
        }
        if self.sides.settings.moves() {
            self.settings.update(cx, |_, cx| cx.notify());
        }
        let all = laid([w, h], Shelf::ALL.len(), parts);
        let [left, wide] = all.stage;
        let inner = [all.beside[0], wide - all.beside[0] - all.beside[1]];
        let stage = self.stage([wide, h], inner, theme, window, cx);
        let stage = div()
            .absolute()
            .left(px(left))
            .top_0()
            .w(px(wide))
            .h(px(h))
            .overflow_hidden()
            .rounded(px(RADIUS_SURFACE - 2.))
            .bg(ground(theme))
            .child(stage);
        let corner = self.corner.clone().map(|view| {
            let place = div().absolute().left(px(left)).top_0().w(px(wide));
            place.child(jobs::corner(view, jobs::AWAY))
        });
        let views = [AnyView::from(self.library.clone()), AnyView::from(self.settings.clone())];
        let places = [all.library, all.settings];
        let mut open = Vec::new();
        for (i, view) in views.into_iter().enumerate() {
            let (part, [left, wide]) = (parts[i], places[i]);
            if part == 0. {
                continue;
            }
            // Each comes from its own side.
            let off = FROM * (1. - part) * if i == 0 { -1. } else { 1. };
            let place = div()
                .absolute()
                .left(px(left + off))
                .top_0()
                .w(px(wide))
                .h(px(h))
                .when(part < 1., |d| d.opacity(part));
            let view = view.cached(StyleRefinement::default().size_full());
            open.push(if all.over { floating(place, theme) } else { place }.child(view));
        }
        let (under, over) = if all.over { (Vec::new(), open) } else { (open, Vec::new()) };
        div()
            .flex_none()
            .relative()
            .w_full()
            .h(px(h))
            .children(under)
            .child(stage)
            .children(corner)
            .child(self.rail(h, all.cols, theme, window, cx))
            .children(over)
    }

    /// Whether the shelves and the settings are seen.
    pub(super) fn sides(&self, cx: &App) -> [bool; 2] {
        let library = self.library.read(cx).shelf().is_some();
        self.sides.seen([library, self.settings.read(cx).is_open()])
    }

    /// The buttons that open the shelves. While one draws they step back.
    fn rail(
        &mut self,
        h: f32,
        cols: usize,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (seen, draws) = (self.notes.others(motion(cx)), self.draws());
        if self.notes.others_move() {
            window.request_animation_frame();
        }
        let open = self.library.read(cx).shelf().filter(|_| self.sides(cx)[0]);
        let one = |shelf: Shelf, cx: &mut Context<Self>| {
            let on = open == Some(shelf);
            let id = format!("video-shelf-{}", shelf.name());
            let (hover, held) = (lifted(theme, 0.07), lifted(theme, 0.13));
            let (ink, lit) = (theme.text_muted, theme.text);
            div()
                .id(gpui::SharedString::from(id.clone()))
                .group(id.clone())
                .size(px(BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .cursor_pointer()
                .when(on, |d| d.bg(held))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .child(
                    icon(shelf.icon())
                        .size(px(16.))
                        .text_color(if on { lit } else { ink })
                        .group_hover(id, move |s| s.text_color(lit)),
                )
                .tooltip(tooltip(shelf.name()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_shelf(shelf, cx)))
        };
        let rows: Vec<Div> = Shelf::ALL
            .chunks(cols)
            .map(|row| {
                let row: Vec<_> = row.iter().map(|s| one(*s, cx)).collect();
                div().flex().gap(px(SPACE_2XS)).children(row)
            })
            .collect();
        let high = rows.len() as f32 * STEP - SPACE_2XS + SPACE_XS * 2. + 2.;
        let place = self.mates.rail.clone();
        div()
            .absolute()
            .occlude()
            .left(px(EDGE))
            .top(px(((h - high) / 2.).max(0.).round()))
            .p(px(SPACE_XS))
            .flex()
            .flex_col()
            .gap(px(SPACE_2XS))
            .rounded(px(RADIUS_XL + 1.))
            .border_1()
            .border_color(theme.border)
            .bg(with_alpha(theme.bg_raised, 0.95))
            .shadow(vec![BoxShadow {
                color: rgba(if theme.is_dark() { 0x00000066 } else { 0x00000026 }).into(),
                offset: point(px(0.), px(4.)),
                blur_radius: px(18.),
                spread_radius: px(0.),
            }])
            .children(rows)
            .child(
                canvas(move |b, _, _| place.set((b, cols)), |_, (), _, _| {}).absolute().inset_0(),
            )
            .when(seen < 1., |d| d.opacity(seen))
            .when(draws, |d| d.child(div().absolute().inset_0().occlude()))
            .into_any_element()
    }

    /// Opens a shelf; the one that is seen closes.
    pub(super) fn open_shelf(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        let seen = self.sides(cx)[0];
        (self.keys, self.sides.last) = (true, Side::Library);
        self.library.update(cx, |l, cx| {
            let same = seen && l.shelf() == Some(shelf);
            l.open(if same { None } else { Some(shelf) }, cx);
        });
        cx.notify();
    }

    /// Opens the settings, or closes them if they are seen.
    pub(super) fn switch_settings(&mut self, cx: &mut Context<Self>) {
        let seen = self.sides(cx)[1];
        (self.keys, self.sides.last) = (true, Side::Settings);
        self.settings.update(cx, |s, cx| s.open(!seen, cx));
        cx.notify();
    }

    /// Closes what lies over the picture. False: nothing does.
    pub(super) fn uncover(&mut self, cx: &mut Context<Self>) -> bool {
        let [library, settings] = self.sides(cx).map(|seen| seen && self.sides.over);
        if library {
            self.library.update(cx, |l, cx| l.open(None, cx));
        } else if settings {
            self.settings.update(cx, |s, cx| s.open(false, cx));
        }
        library || settings
    }

    /// The settings of what is chosen. A title can be written at once.
    pub(super) fn ask_settings(&mut self, cx: &mut Context<Self>) {
        self.sides.last = Side::Settings;
        self.settings.update(cx, |s, cx| s.ask(cx));
        cx.notify();
    }

    pub(super) fn settings_say(&mut self, e: &SettingsEvent, cx: &mut Context<Self>) {
        match e {
            SettingsEvent::Open => {}
            SettingsEvent::Try(trial) => self.try_out(trial.as_ref(), cx),
            SettingsEvent::Look(at) => {
                if !self.player.plays {
                    self.go_to(*at, false, cx);
                }
            }
            SettingsEvent::Effects => {
                self.sides.last = Side::Library;
                self.library.update(cx, |l, cx| l.show_effects(cx));
            }
            SettingsEvent::Comp { comp, by } => self.open_comp(comp.clone(), Some(by.clone()), cx),
            SettingsEvent::Shape(size) => self.set_shape(*size, cx),
            SettingsEvent::Play(at) => {
                self.go_to(*at, false, cx);
                self.play(true, cx);
            }
            SettingsEvent::Find(id) => self.find_files(Some(id.clone()), cx),
            SettingsEvent::Say(text) => self.say(text.clone(), cx),
            SettingsEvent::Keys => self.keys = true,
        }
        cx.notify();
    }

    pub(super) fn library_says(&mut self, e: &LibraryEvent, cx: &mut Context<Self>) {
        match e {
            LibraryEvent::Shelf => self.sides.last = Side::Library,
            LibraryEvent::Open(id) => self.open_comp(id.clone(), None, cx),
            LibraryEvent::NewComp => self.new_comp(cx),
            LibraryEvent::Use(id) => self.show_use(id, cx),
            LibraryEvent::Say(text) => self.say(text.clone(), cx),
            LibraryEvent::Listens => self.play(false, cx),
            LibraryEvent::Keys => self.keys = true,
        }
        cx.notify();
    }

    /// Something was let go over the picture, or anywhere beside the
    /// timeline: it goes where the playhead is.
    pub(super) fn put(&mut self, thing: Thing, cx: &mut Context<Self>) {
        let over = self.library.read(cx).is_over_all();
        self.low.need();
        self.keys = true;
        self.line.update(cx, |line, cx| line.put(thing, over, cx));
        cx.notify();
    }
}

/// A card over the picture.
fn floating(card: Div, theme: &Theme) -> Div {
    card.occlude()
        .p(px(8.))
        .rounded(px(RADIUS_XL))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .shadow_lg()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rail_has_as_many_columns_as_it_needs() {
        let cols = |h: f32| laid([800., h], 6, [0.; 2]).cols;
        assert_eq!([cols(400.), cols(210.), cols(209.), cols(114.), cols(90.)], [1, 1, 2, 2, 3]);
    }

    #[test]
    fn the_shelves_stand_between_the_rail_and_the_picture() {
        let shut = laid([1_040., 400.], 6, [0.; 2]);
        assert_eq!((shut.stage, shut.beside, shut.over), ([10., 1_020.], [62.; 2], false));
        let open = laid([1_040., 400.], 6, [1., 0.]);
        assert_eq!((open.library, open.stage), ([58., 252.], [320., 710.]));
        assert_eq!(open.beside, [18., 62.]);
        // On its way everything is between the two.
        let half = laid([1_040., 400.], 6, [0.5, 0.]);
        assert_eq!((half.stage, half.beside), ([165., 865.], [40., 62.]));
        assert_eq!(laid([700., 400.], 6, [1., 0.]).library, [58., 228.]);
    }

    #[test]
    fn the_settings_stand_at_the_other_side() {
        let open = laid([1_040., 400.], 6, [0., 1.]);
        assert_eq!((open.settings, open.stage), ([774., 256.], [10., 756.]));
        assert_eq!(open.beside, [62., 18.]);
        let both = laid([1_040., 400.], 6, [1.; 2]);
        assert_eq!((both.library, both.stage), ([58., 252.], [320., 446.]));
        assert_eq!(laid([700., 400.], 6, [0., 1.]).settings, [450., 240.]);
    }

    #[test]
    fn where_it_is_tight_the_one_opened_last_is_seen() {
        let mut sides = Sides::default();
        assert_eq!(sides.seen([true, true]), [true, true]);
        sides.tight = true;
        assert_eq!(sides.seen([true, true]), [true, false]);
        sides.last = Side::Settings;
        assert_eq!(sides.seen([true, true]), [false, true]);
        // Once that is closed the other one is there again.
        assert_eq!(sides.seen([true, false]), [true, false]);
        assert_eq!(sides.seen([false, false]), [false, false]);
    }

    #[test]
    fn in_a_narrow_pane_they_lie_over_the_picture() {
        let shut = laid([470., 400.], 6, [0.; 2]);
        let open = laid([470., 400.], 6, [1.; 2]);
        assert_eq!((open.stage, open.beside, open.over), (shut.stage, shut.beside, true));
        assert_eq!(open.settings, [206., 256.]);
        // Room for the rail, and as little as possible at the other side.
        assert_eq!((open.library[0], open.beside), (0., [50., 24.]));
    }
}
