//! What the pane has in its header: the video's name, whether it is saved,
//! back and forth. The pane around it draws its own icon, title and cross.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, outline_button, tooltip};
use bhippi_ui::theme::{
    ICON, ICON_SM, RADIUS_SM, SPACE_MD, SPACE_SM, TEXT_HEADING, TEXT_META, Theme,
};
use bhippi_video::Who;
use bhippi_video::store::stem;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, IntoElement, SharedString, Stateful, Window, div,
    prelude::*, px,
};

use super::{Desk, DeskEvent, LATE};
use crate::cut::FileTrouble;
use crate::parts::{dim, pill, tip, tool};
use crate::room::in_room;

/// In a narrower pane the button for exports is only a sign, and in an even
/// narrower one the steps back and forth are left to the keys.
const WORDS: f32 = 560.;
const SHORT: f32 = 430.;

impl Desk {
    pub fn name(&self, cx: &App) -> SharedString {
        let cut = self.cut.read(cx);
        if cut.is_open() { cut.video().name.clone() } else { stem(cut.path()) }.into()
    }

    /// The row for the header, from the name to the last button.
    pub fn head(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (view, theme) = (cx.entity(), *theme);
        let row = in_room(move |room, _, cx| {
            view.update(cx, |this, cx| this.head_row(room.width.into(), &theme, cx))
        });
        row.size_full().into_any_element()
    }

    fn head_row(&self, wide: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hover = theme.bg_hover;
        let name = div()
            .id("video-name")
            .min_w_0()
            .h(px(28.))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(icon(Icon::Film).size(px(ICON)).flex_none().text_color(theme.text_muted))
            .child(
                div()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(self.name(cx)),
            )
            .child(icon(Icon::ChevronDown).size(px(13.)).flex_none().text_color(theme.text_muted))
            .tooltip(tooltip("All videos"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DeskEvent::Wall)));
        let you = Who::you();
        let past = self.cut.read(cx).history();
        let back = past.is_some_and(|h| h.undo_next(&you.key).is_some());
        let on = past.is_some_and(|h| h.redo_next(&you.key).is_some());
        let step = |id: &'static str, glyph, text: &str, key: &str, way: bool, off: bool| {
            dim(tool(id, glyph, false, theme), off).tooltip(tooltip(tip(text, key))).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.keys = true;
                    this.undo(way, cx);
                }),
            )
        };
        // In a narrow pane the name is worth more than what the keys do too.
        let steps =
            pill(theme)
                .when(wide >= SHORT, |d| {
                    d.child(step("video-undo", Icon::Undo, "Undo", "Ctrl+Z", true, !back)).child(
                        step("video-redo", Icon::Redo, "Do it again", "Ctrl+Shift+Z", false, !on),
                    )
                })
                .child(self.past_button(theme, cx));
        let open = self.sides(cx)[1];
        let sides = pill(theme).child(
            tool("video-settings-button", Icon::Sliders, open, theme)
                .tooltip(tooltip(tip("Settings", "Enter")))
                .on_click(cx.listener(|this, _, _, cx| this.switch_settings(cx))),
        );
        let row = div()
            .size_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.shut = None))
            .child(name);
        if self.cut.read(cx).shut().is_some() {
            return row.into_any_element();
        }
        let export = if wide < WORDS {
            pill(theme).child(self.exports(tool("video-export", Icon::Upload, false, theme), cx))
        } else {
            div().child(self.exports(outline_button("video-export", None, "Export", theme), cx))
        };
        row.child(self.how_it_is(theme, cx))
            .child(div().flex_1())
            .child(steps)
            .child(sides)
            .child(export.flex_none())
            .into_any_element()
    }

    /// This button opens the window for exports.
    fn exports(&self, button: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        button
            .tooltip(tooltip(tip("Export", "Ctrl+E")))
            .on_click(cx.listener(|this, _, window, cx| this.open_export(window, cx)))
    }

    /// Does what helps with its file.
    pub(super) fn help_file(
        &mut self,
        trouble: &FileTrouble,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match trouble {
            FileTrouble::Mistake(_) => {
                self.show_text(true, window, cx);
                self.text.update(cx, |text, cx| text.show_wrong(window, cx));
            }
            _ => self.cut.update(cx, |cut, cx| cut.write_again(cx)),
        }
    }

    /// Saved, being saved, or why not. While copies are made: how far.
    fn how_it_is(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let cut = self.cut.read(cx);
        let said = |glyph: Option<(Icon, gpui::Rgba)>, text: String, ink| {
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .text_color(ink)
                .children(glyph.map(|(g, ink)| icon(g).size(px(ICON_SM)).text_color(ink)))
                .child(div().min_w_0().ellipsis().child(text))
        };
        if let Some(trouble) = cut.trouble() {
            let (short, long, hover) = (trouble.short().into(), trouble.long(), theme.bg_hover);
            return said(Some((Icon::AlertTriangle, theme.warn)), short, theme.warn)
                .id("video-file-trouble")
                .h(px(26.))
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(tooltip(long))
                .on_click(cx.listener(move |this, _, w, cx| this.help_file(&trouble, w, cx)))
                .into_any_element();
        }
        if let Some(films) = self.films_say(cx) {
            let hover = theme.bg_hover;
            return said(Some((Icon::AlertTriangle, theme.warn)), films.short, theme.warn)
                .id("video-films-trouble")
                .h(px(26.))
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_SM))
                .when(!self.seeks, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
                .tooltip(tooltip(films.long))
                .on_click(cx.listener(|this, _, _, cx| this.find_files(None, cx)))
                .into_any_element();
        }
        if let Some((part, films)) = cut.copying() {
            let files = if films == 1 { "1 file".into() } else { format!("{films} files") };
            return said(None, format!("Preparing {files}, {:.0}%", part * 100.), theme.text_faint)
                .id("video-prepares")
                .tooltip(tooltip("Small copies are made, so that everything plays smoothly"))
                .into_any_element();
        }
        // It takes less than a second. Only when it does not, it is said.
        let late = self.unsaved.is_some_and(|since| since.elapsed() > LATE);
        said(None, if late { "Saving" } else { "Saved" }.into(), theme.text_faint)
            .into_any_element()
    }
}
