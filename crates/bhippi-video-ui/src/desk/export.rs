//! Exporting what is on the desk: the window for it lies over the whole pane,
//! its header too, and shows the main timeline also while a comp is open.

use bhippi_ui::layer;
use bhippi_ui::theme::PANE_HEADER_H;
use gpui::{AnyElement, Context, IntoElement, Window, div, prelude::*, px};

use super::Desk;
use crate::sheet::{Sheet, SheetEvent};

/// Many videos begin black: what stands there is shown a moment later.
const BLACK: i64 = 5;
const LATER: i64 = 70;

impl Desk {
    /// Opens the window for exports.
    pub fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export.is_some() || !self.cut.read(cx).is_open() {
            return;
        }
        self.fill(false, window, cx);
        self.play(false, cx);
        self.leaves_picture(None, cx);
        // What is being typed or drawn belongs into the video first.
        self.put_away(cx);
        self.open = None;
        let line = self.line.read(cx);
        let end = self.cut.read(cx).video().main.end();
        let in_comp = line.comp().is_some();
        let (at, range) = match self.tabs.main_seen().filter(|_| in_comp) {
            Some(seen) => (seen.at, seen.range(end)),
            None if in_comp => (0, None),
            None => (line.needle(), line.range()),
        };
        let at = if at > BLACK { at } else { LATER.min(end - 1).max(0) };
        let cut = self.cut.clone();
        let sheet = cx.new(|cx| Sheet::new(cut, at, range, in_comp, cx));
        sheet.update(cx, |sheet, cx| sheet.set_corners(self.corners, cx));
        let watch = cx.subscribe(&sheet, |this, _, e: &SheetEvent, cx| {
            this.export = None;
            this.keys = true;
            if matches!(e, SheetEvent::Find) {
                this.find_files(None, cx);
            }
            cx.notify();
        });
        self.export = Some((sheet, watch));
        cx.notify();
    }

    /// It lies over the pane, which is so large, and over its header.
    pub(super) fn export_window(&self, [w, h]: [f32; 2]) -> Option<AnyElement> {
        let (sheet, _) = self.export.as_ref()?;
        let place = div()
            .absolute()
            .left_0()
            .top(px(-PANE_HEADER_H))
            .w(px(w))
            .h(px(h + PANE_HEADER_H))
            .child(sheet.clone());
        Some(layer(place).with_priority(20).into_any_element())
    }
}
