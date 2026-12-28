//! The row over the timeline: what the mouse does, what is done here, and
//! how much of the video is seen.

use bhippi_ui::icons::Icon;
use bhippi_ui::kit::{popover, tooltip};
use bhippi_ui::theme::{SPACE_MD, Theme};
use gpui::{AnyElement, Context, FontWeight, IntoElement, Window, div, prelude::*, px};

use super::{Desk, Open};
use crate::line::Tool;
use crate::parts::{Side, beside, between, dim, pill, slider, tip, tool};
use crate::words;

const ROW: f32 = 40.;
/// Narrower than this there is one button for the timeline and the text.
const NARROW: f32 = 380.;

/// All keys, in the order they are read in two columns.
const KEYS: [(&str, &str); 35] = [
    ("Play, stop", "Space"),
    ("Back, stop, forward", "J K L"),
    ("One frame", "\u{2190} \u{2192}"),
    ("Ten frames", "Shift+\u{2190} \u{2192}"),
    ("Previous, next cut", "\u{2191} \u{2193}"),
    ("Start, end", "Home End"),
    ("Split here", "S"),
    ("Trim start, end to here", "Q W"),
    ("Select, cut tool", "V C"),
    ("Trim tool, slip tool", "B Y"),
    ("Remove", "Del"),
    ("Remove, close the gap", "Shift+Del"),
    ("Copy after", "Ctrl+D"),
    ("Copy, paste", "Ctrl+C V"),
    ("Choose everything", "Ctrl+A"),
    ("Range start, end", "I O"),
    ("Settings", "Enter"),
    ("Draw on the picture", "D"),
    ("Marker", "M"),
    ("Snapping", "N"),
    ("Hide the timeline", "H"),
    ("The video as text", "T"),
    ("Keyframe lanes", "U"),
    ("Loop", "R"),
    ("Voice with subtitle", "Shift+L"),
    ("Make a comp", "Ctrl+G"),
    ("Take it apart", "Ctrl+Shift+G"),
    ("Into a comp, out again", "Ctrl+\u{2193} \u{2191}"),
    ("Name of the comp", "F2"),
    ("Zoom at the mouse", "Ctrl+wheel"),
    ("Whole video", "Shift+Z"),
    ("Undo, again", "Ctrl+Z Y"),
    ("Export", "Ctrl+E"),
    ("Full screen", "F"),
    ("This list", "?"),
];

impl Desk {
    pub(super) fn tools(&mut self, wide: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let row = div()
            .flex_none()
            .w_full()
            .h(px(ROW))
            .pl(px(12.))
            .pr(px(12.))
            .pb(px(4.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD));
        let ways = self.ways(wide, theme, cx);
        let keys = self.keys_button(wide, theme, cx);
        if self.text.read(cx).is_open() {
            let bar = self.text.update(cx, |text, cx| text.bar(wide, theme, cx));
            return row.child(bar).children(keys).child(ways).into_any_element();
        }
        let line = self.line.read(cx);
        let (now, snaps, links, lanes) =
            (line.tool(), line.snaps(), line.links(), line.shows_keys());
        let (size, chosen) = (line.size() as f32, !line.picked().is_empty());
        let empty = line.end() == 0;
        let one = |id: &'static str, glyph, on, text: &str, key: &str| {
            tool(id, glyph, on, theme).tooltip(tooltip(tip(text, key)))
        };
        let choose = |id, glyph, text, key, what: Tool| {
            one(id, glyph, now == what, text, key)
                .on_click(cx.listener(move |this, _, _, cx| this.take(what, cx)))
        };
        let what = pill(theme)
            .child(choose("video-select", Icon::SelectArrow, "Select", "V", Tool::Move))
            .child(choose("video-blade", Icon::Scissors, "Cut", "C", Tool::Blade))
            .child(choose(
                "video-ripple",
                Icon::Ripple,
                "Trim and close the gap",
                "B",
                Tool::Ripple,
            ))
            .child(choose(
                "video-slip",
                Icon::Slip,
                "Slide the picture inside its clip",
                "Y",
                Tool::Slip,
            ));
        let how = pill(theme)
            .child(
                one("video-snap", Icon::SnapMagnet, snaps, "Snapping", "N")
                    .on_click(cx.listener(move |this, _, _, cx| this.snap(!snaps, cx))),
            )
            .child(
                one(
                    "video-link",
                    Icon::Linked,
                    links,
                    "Keep voice and subtitle together",
                    "Shift+L",
                )
                .on_click(cx.listener(move |this, _, _, cx| this.link(!links, cx))),
            );
        let act = |id, glyph, on, text, key, act: fn(&mut Desk, &mut Context<Desk>)| {
            one(id, glyph, on, text, key).on_click(cx.listener(move |this, _, _, cx| {
                this.keys = true;
                act(this, cx);
            }))
        };
        let here = pill(theme)
            .child(dim(
                act("video-split", Icon::CutInTwo, false, "Split here", "S", |this, cx| {
                    this.line.update(cx, |line, cx| line.split(cx));
                }),
                empty,
            ))
            .child(dim(
                act("video-remove", Icon::Trash, false, "Remove", "Del", |this, cx| {
                    this.line.update(cx, |line, cx| line.remove(false, cx));
                }),
                !chosen,
            ))
            .when(wide >= 610., |d| d.child(between(theme)))
            .when(wide >= 460., |d| {
                d.child(act("video-mark", Icon::Flag, false, "Marker here", "M", |this, cx| {
                    this.line.update(cx, |line, cx| line.mark(cx));
                }))
            })
            .child(act("video-lanes", Icon::Diamond, lanes, "Keyframe lanes", "U", |this, cx| {
                this.line.update(cx, |line, cx| line.toggle_keys(cx));
            }));

        let zoom = |id: &'static str, glyph, text, key, times: f64| {
            one(id, glyph, false, text, key).on_click(cx.listener(move |this, _, _, cx| {
                this.line.update(cx, |line, cx| line.zoom(times, cx));
            }))
        };
        let view = cx.entity();
        let told = move |part: f32, _: bool, _: &mut Window, cx: &mut gpui::App| {
            view.update(cx, |this, cx| {
                this.line.update(cx, |line, cx| line.set_size(f64::from(part), cx));
                cx.notify();
            });
        };
        let sizes = div()
            .flex_none()
            .flex()
            .items_center()
            .when(wide >= 560., |d| {
                d.child(zoom("video-further", Icon::ZoomOut, "Zoom out", "-", 1. / 1.5))
            })
            .when(wide >= 720., |d| {
                d.child(slider(&self.zoom, size, theme, told).w(px(104.)).h(px(26.)))
            })
            .when(wide >= 560., |d| {
                d.child(zoom("video-closer", Icon::ZoomIn, "Zoom in", "+", 1.5))
            })
            .child(one("video-whole", Icon::FitScreen, false, "Whole video", "Shift+Z").on_click(
                cx.listener(|this, _, _, cx| {
                    this.line.update(cx, |line, cx| line.whole(cx));
                    cx.notify();
                }),
            ));
        row.child(what)
            .when(wide >= 460., |d| d.child(how))
            .child(here)
            .child(div().flex_1())
            .children(keys)
            .child(sizes)
            .child(ways)
            .into_any_element()
    }

    /// The video as a timeline, or as text.
    fn ways(&self, wide: f32, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = self.text.read(cx);
        let (open, wrong) = (text.is_open(), text.is_wrong(cx));
        let way = |id: &'static str, glyph, on: bool, what: &str, to: bool| {
            tool(id, glyph, on, theme)
                .tooltip(tooltip(tip(what, "T")))
                .on_click(cx.listener(move |this, _, window, cx| this.show_text(to, window, cx)))
        };
        let line = || way("video-as-line", Icon::Lanes, !open, "Timeline", false);
        // What is wrong in it waits there.
        let text = || {
            let what = if wrong { "The text has a mistake" } else { "The video as text" };
            way("video-as-text", Icon::Code, open, what, true).relative().when(
                wrong && !open,
                |d| {
                    let dot = div().absolute().top(px(3.)).right(px(4.)).size(px(5.));
                    d.child(dot.rounded_full().bg(theme.danger))
                },
            )
        };
        let pair = pill(theme);
        match (wide >= NARROW, open) {
            (true, _) => pair.child(line()).child(text()),
            (false, true) => pair.child(line()),
            (false, false) => pair.child(text()),
        }
    }

    /// All keys as a list, over the button that opens it.
    fn keys_button(
        &self,
        wide: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let open = self.open == Some(Open::Keys);
        (open || wide >= 610.).then(|| {
            let button = tool("video-keys", Icon::Keyboard, open, theme)
                .tooltip(tooltip(tip("Keys", "?")))
                .on_click(cx.listener(|this, _, _, cx| this.toggle(Open::Keys, cx)));
            let card = open.then(|| beside(Side::Over, self.keys_list(theme, cx)));
            div().relative().flex_none().child(button).children(card)
        })
    }

    pub(super) fn take(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.line.update(cx, |line, cx| line.set_tool(tool, cx));
        self.keys = true;
        cx.notify();
    }

    pub(super) fn snap(&mut self, on: bool, cx: &mut Context<Self>) {
        self.line.update(cx, |line, cx| line.set_snap(on, cx));
        self.say(if on { "Clips snap to each other" } else { "Clips move freely" }, cx);
    }

    pub(super) fn link(&mut self, on: bool, cx: &mut Context<Self>) {
        self.line.update(cx, |line, cx| line.set_link(on, cx));
        let text = if on {
            "Voice and subtitle move together"
        } else {
            "Voice and subtitle move by themselves"
        };
        self.say(text, cx);
    }

    fn keys_list(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let column = |rows: &[(&'static str, &'static str)]| {
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).children(
                rows.iter()
                    .map(|(what, key)| {
                        div()
                            .h(px(24.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_MD))
                            .whitespace_nowrap()
                            .text_size(px(12.5))
                            .child(*what)
                            .child(div().text_color(theme.text_faint).child(words::keys(key)))
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let (a, b) = KEYS.split_at(KEYS.len() / 2);
        popover("video-keys-list", theme)
            .w(px(500.))
            .px(px(18.))
            .pt(px(12.))
            .pb(px(16.))
            .gap(px(8.))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Keys"))
            .child(div().flex().gap(px(28.)).child(column(a)).child(column(b)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.press_beside(cx)))
    }
}
