//! What stands beside the picture (`docs/video-plan.md` §14.4, §14.16): the
//! shelves at the left with the rail that opens them, the settings at the
//! right.

use bhippi_ui::icons::icon;
use bhippi_ui::kit::tooltip;
use bhippi_ui::status::motion;
use bhippi_ui::theme::{RADIUS_SURFACE, RADIUS_XL, SPACE_2XS, SPACE_XS, Theme, with_alpha};
use gpui::{
    AnyElement, AnyView, BoxShadow, Context, Div, IntoElement, StyleRefinement, Window, div, point,
    prelude::*, px, rgba,
};

use super::Desk;
use crate::comes::Comes;
use crate::film_view::draw::ground;
use crate::library::{LibraryEvent, Shelf};
use crate::parts::lifted;
use crate::thing::Thing;

/// In a narrower pane they lie over the picture.
const NARROW: f32 = 620.;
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

#[derive(Default)]
pub(super) struct Sides {
    library: Comes,
}

impl Sides {
    /// Something is on its way.
    pub fn move_now(&self) -> bool {
        self.library.moves()
    }
}

/// Where everything lies beside each other: from the left, and how wide.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Laid {
    /// So many columns has the rail.
    cols: usize,
    library: [f32; 2],
    /// The ground of the picture.
    stage: [f32; 2],
    /// Room beside the picture on its ground: left and right.
    beside: [f32; 2],
    /// What is open lies over the picture.
    over: bool,
}

/// `shelves`: how many buttons the rail has. `library`: so much of it is
/// seen.
fn laid([w, h]: [f32; 2], shelves: usize, library: f32) -> Laid {
    let cols = (shelves as f32 * STEP / (h - SIDE).max(60.)).ceil().clamp(1., 3.);
    let over = w < NARROW;
    let wide = if w < WIDE { 228. } else { 252. };
    let rail = SIDE + cols * STEP;
    let part = if over { 0. } else { library };
    // With the shelves open they stand between the rail and the picture.
    let from = EDGE + (rail + 8. + wide) * part;
    let stage = [from, (w - EDGE - from).max(0.)];
    let alone = if stage[1] < 480. && part == 0. { [rail, 24.] } else { [rail + 12.; 2] };
    let beside = alone.map(|n| n + (SIDE - n) * part);
    Laid {
        cols: cols as usize,
        library: [if over { 0. } else { rail + 8. }, wide],
        stage,
        beside,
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
        let open = self.library.read(cx).shelf().is_some();
        let part = self.sides.library.part(open, COMES, motion(cx));
        if self.sides.library.moves() {
            window.request_animation_frame();
            // What is kept of its painting is as faint as it was then.
            self.library.update(cx, |_, cx| cx.notify());
        }
        let all = laid([w, h], Shelf::ALL.len(), part);
        let [left, wide] = all.stage;
        let inner = [all.beside[0], wide - all.beside[0] - all.beside[1]];
        let stage = self.stage(h, inner, theme, window, cx);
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
        let library = (part > 0.).then(|| {
            let shelves =
                AnyView::from(self.library.clone()).cached(StyleRefinement::default().size_full());
            let place = div()
                .absolute()
                .left(px(all.library[0] - FROM * (1. - part)))
                .top_0()
                .w(px(all.library[1]))
                .h(px(h))
                .when(part < 1., |d| d.opacity(part));
            if all.over { floating(place, theme).child(shelves) } else { place.child(shelves) }
        });
        let (under, over) = if all.over { (None, library) } else { (library, None) };
        div()
            .flex_none()
            .relative()
            .w_full()
            .h(px(h))
            .children(under)
            .child(stage)
            .child(self.rail(h, all.cols, theme, cx))
            .children(over)
    }

    /// The buttons that open the shelves.
    fn rail(&self, h: f32, cols: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let open = self.library.read(cx).shelf();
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
            .into_any_element()
    }

    /// Opens a shelf; the one that is open closes.
    pub(super) fn open_shelf(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        self.keys = true;
        self.library.update(cx, |l, cx| {
            let same = l.shelf() == Some(shelf);
            l.open(if same { None } else { Some(shelf) }, cx);
        });
    }

    pub(super) fn library_says(&mut self, e: &LibraryEvent, cx: &mut Context<Self>) {
        match e {
            LibraryEvent::Shelf => {}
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
        let cols = |h: f32| laid([800., h], 6, 0.).cols;
        assert_eq!([cols(400.), cols(210.), cols(209.), cols(114.), cols(90.)], [1, 1, 2, 2, 3]);
    }

    #[test]
    fn the_shelves_stand_between_the_rail_and_the_picture() {
        let shut = laid([1_040., 400.], 6, 0.);
        assert_eq!((shut.stage, shut.beside, shut.over), ([10., 1_020.], [62.; 2], false));
        let open = laid([1_040., 400.], 6, 1.);
        assert_eq!((open.library, open.stage), ([58., 252.], [320., 710.]));
        assert_eq!(open.beside, [18.; 2]);
        // On its way everything is between the two.
        let half = laid([1_040., 400.], 6, 0.5);
        assert_eq!((half.stage, half.beside), ([165., 865.], [40.; 2]));
        assert_eq!(laid([700., 400.], 6, 1.).library, [58., 228.]);
    }

    #[test]
    fn in_a_narrow_pane_they_lie_over_the_picture() {
        let shut = laid([470., 400.], 6, 0.);
        let open = laid([470., 400.], 6, 1.);
        assert_eq!((open.stage, open.beside, open.over), (shut.stage, shut.beside, true));
        // Room for the rail, and as little as possible at the other side.
        assert_eq!((open.library[0], open.beside), (0., [50., 24.]));
    }
}
