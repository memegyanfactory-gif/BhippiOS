//! How the video looks as text: the field, and the row over it with the
//! name of the file or with what is wrong.

use bhippi_editor::colors::EditorColors;
use bhippi_editor::keys;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, tooltip};
use bhippi_ui::theme::{SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme, mix, mono_family};
use gpui::{
    AnyElement, AnyView, Context, IntoElement, KeyDownEvent, Render, StyleRefinement, Window, div,
    prelude::*, px,
};

use super::{LETTERS, Text, TextEvent};
use crate::parts::tool;

const ROUND: f32 = 9.;

/// Names stand in quotes as in the text itself, not marked as for agents.
fn plain(text: &str) -> String {
    text.replace('`', "\"")
}

impl Text {
    /// What stands over it: its file, or what is wrong in it.
    pub(crate) fn bar(&self, wide: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let cut = self.cut.read(cx);
        let name = cut.path().file_name().unwrap_or_default().to_string_lossy().into_owned();
        let clips = cut.video().tally().clips;
        let file = div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .min_w_0()
            .child(icon(Icon::FileCode).flex_none().size(px(15.)).text_color(theme.text_muted))
            .child(
                div()
                    .min_w_0()
                    .font_family(mono_family(cx))
                    .text_size(px(LETTERS))
                    .ellipsis()
                    .child(name),
            );
        let row = div()
            .flex_1()
            .min_w_0()
            .pl(px(6.))
            .flex()
            .items_center()
            .gap(px(9.))
            .whitespace_nowrap()
            .text_size(px(TEXT_META));
        if let Some(wrong) = &self.wrong {
            let line = wrong.line;
            let what = match line {
                0 => wrong.message.clone(),
                _ => format!("Line {line}: {}", wrong.message),
            };
            let what = plain(&what);
            let blank = self.cut.read(cx).is_blank();
            let stays = if blank { "" } else { " The video stays as it was." };
            let what = format!("{}.{stays}", what.trim_end_matches('.'));
            let to = div()
                .id("video-text-wrong")
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .text_color(theme.danger)
                .child(icon(Icon::AlertTriangle).flex_none().size(px(13.)).text_color(theme.danger))
                .child(div().min_w_0().ellipsis().child(what.clone()))
                .when(line > 0, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .on_click(cx.listener(move |this, _, w, cx| this.go_to_line(line, w, cx)))
                })
                .tooltip(tooltip(what));
            let back = (!blank).then(|| {
                tool("video-text-forget", Icon::Undo, false, theme)
                    .flex_none()
                    .tooltip(tooltip("Back to the last good text"))
                    .on_click(cx.listener(|this, _, _, cx| this.forget(cx)))
            });
            return row
                .when(wide >= 720., |d| d.child(file.flex_none().max_w(px(260.))))
                .child(to)
                .children(back)
                .into_any_element();
        }
        let more = match &self.hint {
            Some(hint) => {
                let (line, text) = (hint.line, plain(&hint.to_string()));
                let hint = div()
                    .id("video-text-hint")
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .cursor_pointer()
                    .text_color(theme.warn)
                    .child(icon(Icon::Info).flex_none().size(px(13.)).text_color(theme.warn))
                    .child(div().min_w_0().ellipsis().child(text.clone()))
                    .tooltip(tooltip(text))
                    .on_click(cx.listener(move |this, _, w, cx| this.go_to_line(line, w, cx)));
                Some(hint.into_any_element())
            }
            None => (wide >= 560.).then(|| {
                let many = if clips == 1 { "1 clip".into() } else { format!("{clips} clips") };
                let text =
                    format!("{many} \u{b7} one line each \u{b7} what you type plays at once");
                let facts = div().flex_1().min_w_0().text_color(theme.text_faint);
                facts.ellipsis().child(text).into_any_element()
            }),
        };
        row.child(file).children(more).into_any_element()
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let with = e.keystroke.modifiers;
        if e.keystroke.key == "s" && with.secondary() && !with.shift && !with.alt {
            cx.stop_propagation();
            if !e.is_held {
                self.save(cx);
            }
        }
    }

    fn back(&mut self, back: bool, cx: &mut Context<Self>) {
        if !self.is_its_own(back, cx) {
            cx.stop_propagation();
            cx.emit(TextEvent::Undo(back));
        }
    }
}

impl Render for Text {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        // It is drawn once more only for something new.
        let anew = self.mark(&theme, window, cx);
        let field = self.field.as_ref().map(|f| {
            let view = AnyView::from(f.editor.clone());
            if anew { view } else { view.cached(StyleRefinement::default().size_full()) }
        });
        let edge = if self.is_written() { 0.16 } else { 0. };
        div().size_full().pl(px(12.)).pr(px(10.)).pb(px(10.)).child(
            div()
                .id("video-text")
                .size_full()
                .py(px(5.))
                .px(px(1.))
                .overflow_hidden()
                .rounded(px(ROUND))
                .border_1()
                .border_color(mix(theme.border, theme.text, edge))
                .bg(EditorColors::calm(&theme).bg)
                .capture_action(cx.listener(|this, _: &keys::Undo, _, cx| this.back(true, cx)))
                .capture_action(cx.listener(|this, _: &keys::Redo, _, cx| this.back(false, cx)))
                .on_key_down(cx.listener(|this, e, _, cx| this.key(e, cx)))
                .children(field),
        )
    }
}
