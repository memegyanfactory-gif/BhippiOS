//! The timeline as text and back, and what the caret in it stands on.

use bhippi_video::file::{About, Row};
use gpui::{Context, Window};

use super::Desk;
use crate::text::TextEvent;

/// So many pictures into a clip the playhead goes when its line is chosen.
const INTO: i64 = 8;

impl Desk {
    /// Shows the text instead of the timeline, or the timeline again.
    pub fn show_text(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.full || self.text.read(cx).is_open() == on {
            return;
        }
        if on {
            self.low.need();
            self.leave_drawing(cx);
            self.line.update(cx, |line, cx| line.close_menu(cx) || line.give_up(cx));
        }
        self.keys |= self.text.read(cx).has_keys(window, cx);
        self.text.update(cx, |text, cx| text.open(on, window, cx));
        cx.notify();
    }

    pub(super) fn text_says(&mut self, e: &TextEvent, cx: &mut Context<Self>) {
        match e {
            TextEvent::On(row) => self.stand_on(row, cx),
            TextEvent::Undo(back) => self.undo(*back, cx),
            TextEvent::Say(text) => self.say(text.clone(), cx),
        }
    }

    /// The caret was put on this line: what stands there is chosen, and the
    /// playhead goes to where one sees it.
    fn stand_on(&mut self, row: &Row, cx: &mut Context<Self>) {
        if row.what == About::Source {
            return;
        }
        if self.line.read(cx).comp() != row.comp.as_ref() {
            match &row.comp {
                Some(comp) => self.open_comp(comp.clone(), None, cx),
                None => self.show_comp(None, cx),
            }
        }
        let line = self.line.read(cx);
        let (place, picked) = (line.place(), line.picked());
        let (part, chosen) = match row.what {
            About::Clip => {
                let part = place.clip(&row.id).map(|c| [c.at, c.end()]);
                (part, picked.clips.len() == 1 && picked.clips.contains(&row.id))
            }
            About::Transition => {
                let mut ways = place.tracks.iter().flat_map(|t| &t.transitions);
                let way = ways.find(|w| w.id == row.id);
                let cut = way.and_then(|w| place.clip(&w.between[1])).map(|c| c.at);
                (cut.map(|at| [at, at + 1]), picked.transition.as_ref() == Some(&row.id))
            }
            About::Marker => {
                let mark = place.markers.iter().find(|m| m.id == row.id);
                (mark.map(|m| [m.at, m.at + 1]), false)
            }
            About::Note => {
                let note = place.notes.iter().find(|n| n.id == row.id);
                (note.map(|n| place.when(n)).map(|at| [at, at + 1]), false)
            }
            About::Comp | About::Source => (None, false),
        };
        let Some([from, to]) = part.filter(|_| !chosen) else { return };
        let id = row.id.clone();
        self.line.update(cx, |line, cx| match row.what {
            About::Clip => line.pick(vec![id], false, cx),
            About::Transition => line.pick_way(id, cx),
            _ => {}
        });
        let at = self.at(cx);
        if at < from || at >= to {
            self.play(false, cx);
            self.go_to(from + INTO.min(to - from - 1), false, cx);
            self.line.update(cx, |line, cx| line.reveal(cx));
        }
    }
}
