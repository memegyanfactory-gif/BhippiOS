//! The names of the layers at the left, and what can be done with a whole
//! layer: another name, not seen, not heard, only this one, locked, folded.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, tooltip};
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_ui::theme::{RADIUS_SM, RADIUS_XS, SPACE_2XS, SPACE_XS, Theme};
use bhippi_video::doc::Head;
use bhippi_video::json::quote;
use bhippi_video::{Track, TrackId};
use gpui::{
    Context, Div, ElementId, Entity, Focusable as _, IntoElement, MouseButton, MouseDownEvent,
    Rgba, ScrollWheelEvent, SharedString, Stateful, Subscription, Window, div, point, prelude::*,
    px,
};

use super::hands::{Hand, notches};
use super::hold::layer;
use super::menus::Of;
use super::rows::{KEYS, RULER, Row};
use super::shades::{Shades, part};
use super::{HEADS, Line, LineEvent, SIDE};

/// The bar beside the layers begins this far under the ruler.
const BAR_OVER: f32 = 4.0;

/// What can be said of a whole layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    Hidden,
    Muted,
    Solo,
    Locked,
}

impl Flag {
    pub(super) fn word(self) -> &'static str {
        match self {
            Flag::Hidden => "hidden",
            Flag::Muted => "muted",
            Flag::Solo => "solo",
            Flag::Locked => "locked",
        }
    }

    fn of(self, head: &Head) -> bool {
        match self {
            Flag::Hidden => head.hidden,
            Flag::Muted => head.muted,
            Flag::Solo => head.solo,
            Flag::Locked => head.locked,
        }
    }

    fn icon(self, on: bool) -> Icon {
        match (self, on) {
            (Flag::Hidden, false) => Icon::Eye,
            (Flag::Hidden, true) => Icon::EyeOff,
            (Flag::Muted, false) => Icon::VolumeUp,
            (Flag::Muted, true) => Icon::VolumeOff,
            (Flag::Solo, _) => Icon::Headphones,
            (Flag::Locked, _) => Icon::Lock,
        }
    }

    fn tip(self, on: bool) -> &'static str {
        match (self, on) {
            (Flag::Hidden, false) => "Hide",
            (Flag::Hidden, true) => "Show",
            (Flag::Muted, false) => "Mute",
            (Flag::Muted, true) => "Hear it again",
            (Flag::Solo, false) => "Only this",
            (Flag::Solo, true) => "All again",
            (Flag::Locked, false) => "Lock",
            (Flag::Locked, true) => "Unlock",
        }
    }
}

/// A layer that gets another name.
pub(super) struct Naming {
    track: TrackId,
    field: Entity<TextInput>,
    _watch: [Subscription; 2],
}

/// The command that gives a layer the name that was typed. Nothing, or what
/// it is called by itself: it has no name of its own any more.
fn rename(track: &Track, typed: &str) -> Option<String> {
    let name = if typed == track.id.label() { "" } else { typed };
    if name == track.head.name.as_deref().unwrap_or_default() {
        return None;
    }
    let mut text = format!("track_set track={} name=", layer(track.id));
    quote(&mut text, name);
    Some(text)
}

impl Line {
    /// The name of a layer becomes a field.
    pub(super) fn name_layer(
        &mut self,
        track: TrackId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.place().track(track).map(|t| t.label()) else { return };
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_max_lines(1, cx);
            field.set_letters(12., 16.);
            field.set_placeholder(track.label(), cx);
            field.set_text(name, cx);
            field.pick_all(cx);
            field
        });
        let handle = field.focus_handle(cx);
        let done = cx.subscribe(&field, |this, _, e: &TextInputEvent, cx| {
            if let TextInputEvent::Submit(_) = e {
                this.named(cx);
                cx.emit(LineEvent::Touched);
            }
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| this.named(cx));
        window.focus(&handle);
        self.naming = Some(Naming { track, field, _watch: [done, left] });
        cx.notify();
    }

    fn named(&mut self, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.take() else { return };
        cx.notify();
        let typed = naming.field.read(cx).text().trim().to_string();
        let text = self.place().track(naming.track).and_then(|t| rename(t, &typed));
        if let Some(text) = text {
            self.run(&text, None, cx);
        }
    }

    pub(super) fn heads(&self, high: f32, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let shades = Shades::new(theme);
        let layers = self.place().tracks.len();
        let more = div()
            .id("video-line-more")
            .flex_none()
            .size(px(22.))
            .rounded(px(RADIUS_SM))
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(shades.veil(0.07)))
            .tooltip(tooltip("Add a layer"))
            .child(icon(Icon::Plus).size(px(14.)).text_color(theme.text_muted))
            .on_click(cx.listener(|this, _, _, cx| {
                let at = this.at.origin + point(px(-HEADS - 3.0), px(RULER));
                this.open_menu(at, Of::More, cx);
            }));
        let top = div()
            .absolute()
            .left(px(SIDE - 3.0))
            .right_0()
            .h(px(RULER - 1.0))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.))
            .text_color(theme.text_faint)
            .child(more)
            .when(layers > 9, |d| d.child(SharedString::from(format!("{layers} layers"))));
        let mut list = div()
            .absolute()
            .left(px(SIDE))
            .right_0()
            .top(px(RULER))
            .h(px((high - RULER).max(0.0)))
            .overflow_hidden();
        for row in self.rows.seen() {
            list = list.child(self.head(row, &shades, theme, cx));
            let Some(lanes) = self.lanes.as_ref().filter(|_| row.below > 0.0) else { continue };
            list = list.children(lanes.all.iter().enumerate().map(|(i, lane)| {
                div()
                    .absolute()
                    .left(px(12.))
                    .right(px(SPACE_XS))
                    .top(px(row.y + row.h + 1.0 + i as f32 * KEYS - RULER))
                    .h(px(KEYS))
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(theme.text_faint)
                    .child(div().ellipsis().child(SharedString::from(lane.label.clone())))
            }));
        }
        div()
            .absolute()
            .left_0()
            .top_0()
            .w(px(SIDE + HEADS))
            .h(px(high))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| {
                let (_, dy, notch) = notches(e);
                this.scroll(-dy, notch, cx);
                cx.stop_propagation();
            }))
            .child(top)
            .child(list)
    }

    fn head(
        &self,
        row: &Row,
        shades: &Shades,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let place = self.place();
        let tracks: Vec<&Track> = row.tracks().map(|t| &*place.tracks[t]).collect();
        let first = row.track;
        let all = |flag: Flag| tracks.iter().all(|t| flag.of(&t.head));
        let flags: &[Flag] = if row.kind.is_sound() {
            &[Flag::Muted, Flag::Solo, Flag::Locked]
        } else {
            &[Flag::Hidden, Flag::Locked]
        };
        let over = self.over_head == Some(first);
        let off = all(flags[0]);
        let name: SharedString = match row.is_folded() {
            true => row.kind.label().into(),
            false => tracks[0].label().into(),
        };
        let edge = shades.of(row.kind).edge;
        let mark = if row.leads > 1 {
            let (glyph, tip) = if row.is_folded() {
                (Icon::ChevronRight, format!("Show {} layers", tracks.len()))
            } else {
                (Icon::ChevronDown, format!("Fold {} layers into one row", row.leads))
            };
            let (kind, folds) = (row.kind, !row.is_folded());
            div()
                .id(("video-line-fold", first))
                .flex_none()
                .w(px(17.))
                .h(px(row.h.min(22.0)))
                .rounded(px(RADIUS_XS + 1.0))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(shades.veil(0.09)))
                .tooltip(tooltip(tip))
                .child(icon(glyph).size(px(12.)).text_color(theme.text_faint))
                .on_click(cx.listener(move |this, _, _, cx| this.fold(kind, folds, cx)))
                .into_any_element()
        } else {
            div()
                .absolute()
                .left_0()
                .top(px(row.h * 0.2))
                .w(px(SPACE_2XS))
                .h(px(row.h * 0.6))
                .rounded(px(SPACE_2XS))
                .bg(part(edge, 0.6))
                .into_any_element()
        };
        let small = row.h < 15.0;
        let buttons = flags.iter().filter_map(|flag| {
            let on = all(*flag);
            (over || on).then(|| self.flag(row, *flag, on, shades, theme, cx))
        });
        let buttons: Vec<_> = buttons.collect();
        let naming = self.naming.as_ref().filter(|n| !row.is_folded() && n.track == tracks[0].id);
        let named = tracks[0].id;
        let can_name = !row.is_folded();
        // As high as its row, so that a click need not hit the letters.
        let label = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .text_size(px(if small { 10.5 } else { 12. }))
            .line_height(px(row.h.clamp(11.0, 16.0)))
            .text_color(if off { theme.text_faint } else { theme.text_muted })
            .child(div().ellipsis().child(name))
            .when(row.is_folded(), |d| {
                let many = SharedString::from(format!("×{}", tracks.len()));
                d.child(div().flex_none().text_color(theme.text_faint).child(many))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    if e.click_count == 2 && can_name {
                        this.name_layer(named, window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            );
        let field = naming.map(|n| {
            div()
                .flex_1()
                .min_w_0()
                .h(px(20.))
                .px(px(SPACE_XS))
                .flex()
                .items_center()
                .rounded(px(RADIUS_XS + 1.0))
                .bg(theme.bg)
                .border_1()
                .border_color(theme.text_faint)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(n.field.clone())
        });
        div()
            .id(("video-line-head", first))
            .absolute()
            .left_0()
            .right_0()
            .top(px(row.y - RULER))
            .h(px(row.h))
            .pl(px(if row.leads > 1 { 0.0 } else { 6.0 }))
            .pr(px(SPACE_XS))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(if row.leads > 1 { 1.0 } else { SPACE_2XS }))
            .when(over, |d| d.bg(shades.veil(0.04)))
            .child(mark)
            .map(|d| match field {
                Some(field) => d.child(field),
                None => d.child(label).children(buttons),
            })
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                let now = over.then_some(first);
                // The one that is left may say so after the next was entered.
                if *over || this.over_head == Some(first) {
                    this.over_head = now;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.emit(LineEvent::Touched);
                    this.open_menu(e.position, Of::Head(first), cx);
                    cx.stop_propagation();
                }),
            )
    }

    fn flag(
        &self,
        row: &Row,
        flag: Flag,
        on: bool,
        shades: &Shades,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let side = row.h.min(21.0);
        let ink: Rgba = if on { shades.marker } else { theme.text_faint };
        let (first, folded) = (row.track, row.is_folded());
        let id = ElementId::Name(format!("video-line-{}-{first}", flag.word()).into());
        div()
            .id(id)
            .flex_none()
            .w(px(20.))
            .h(px(side))
            .rounded(px(RADIUS_SM))
            .flex()
            .items_center()
            .justify_center()
            .text_color(ink)
            .hover(|s| s.bg(shades.veil(0.10)).text_color(theme.text))
            .tooltip(tooltip(flag.tip(on)))
            .child(icon(flag.icon(on)).size(px(13f32.min(side))).text_color(ink))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_flag(first, folded, flag, !on, cx);
                cx.stop_propagation();
            }))
    }

    // ------------------------------------------------ the bar beside them

    /// How much room it has to move in.
    pub(super) fn bar_room(&self) -> f32 {
        (f32::from(self.at.size.height) - RULER - BAR_OVER * 2.0).max(1.0)
    }

    pub(super) fn bar(
        &self,
        wide: f32,
        high: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let room = (high - RULER - BAR_OVER * 2.0).max(1.0);
        let (at, tall) = self.rows.thumb(room)?;
        let shades = Shades::new(theme);
        let held = matches!(self.hand, Hand::Bar { .. });
        let thumb = shades.veil(if held { 0.4 } else { 0.18 });
        Some(
            div()
                .id("video-line-bar")
                .group("video-line-bar")
                .absolute()
                .left(px(wide - 13.0))
                .w(px(13.))
                .top(px(RULER + BAR_OVER + at))
                .h(px(tall))
                .child(
                    div()
                        .absolute()
                        .left(px(4.))
                        .w(px(7.))
                        .h_full()
                        .rounded(px(5.))
                        .bg(thumb)
                        .group_hover("video-line-bar", |s| s.bg(shades.veil(0.4))),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &MouseDownEvent, _, cx| {
                        let [x, y] = this.local(e.position);
                        this.mouse = Some([x, y]);
                        this.hand = Hand::Bar { y, top: this.rows.top };
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{NoWorld, Video, run};

    use super::*;

    #[test]
    fn a_layer_gets_a_name_and_loses_it_again() {
        let one: TrackId = TrackId::read("titles 2").unwrap();
        let start = Arc::new(Video::default());
        let mut v = run(&start, &NoWorld, "track_add kind=titles count=2").unwrap().video;
        let typed = |v: &mut Arc<Video>, name: &str| {
            let text = rename(v.main.track(one).unwrap(), name);
            if let Some(text) = &text {
                *v = run(v, &NoWorld, text).unwrap().video;
            }
            (text.is_some(), v.main.track(one).unwrap().label())
        };
        assert_eq!(typed(&mut v, "Titles 2"), (false, "Titles 2".into()));
        assert_eq!(typed(&mut v, "Names \"here\""), (true, "Names \"here\"".into()));
        assert_eq!(typed(&mut v, "Names \"here\""), (false, "Names \"here\"".into()));
        assert_eq!(typed(&mut v, ""), (true, "Titles 2".into()));
        assert_eq!(typed(&mut v, "Credits"), (true, "Credits".into()));
        assert_eq!(typed(&mut v, "Titles 2"), (true, "Titles 2".into()));
    }
}
