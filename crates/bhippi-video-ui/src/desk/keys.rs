//! What the keys do (`docs/video-plan.md` §14.9). They belong to the pane as
//! long as nobody types in one of its fields.

use gpui::{Context, KeyDownEvent, Window};

use super::{Desk, Open};
use crate::line::Tool;

impl Desk {
    pub(super) fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, with) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let done = if key == "escape" {
            self.back_out(window, cx)
        } else if let Some(done) = self.draw_key(e, window, cx) {
            done
        } else if !self.focus.is_focused(window) {
            // Somebody types.
            false
        } else if with.secondary() {
            self.key_with(key, with.shift, e.is_held, window, cx)
        } else if with.alt || with.control || with.platform {
            false
        } else {
            self.plain_key(key, with.shift, e.is_held, window, cx)
        };
        if done {
            cx.stop_propagation();
        }
    }

    /// Escape: closes what is open, lets go of what is held, and goes back one
    /// step after the other. False: there was nothing.
    fn back_out(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.typed.take().is_some() {
            self.keys = true;
            cx.notify();
            return true;
        }
        if self.drop_mark(cx) {
            return true;
        }
        let picture = self.touch_give_up(cx);
        if picture || self.give_up_naming(cx) || self.close_tab_menu(cx) || self.close(cx) {
            return true;
        }
        let held = self.line.update(cx, |line, cx| line.close_menu(cx) || line.give_up(cx));
        if held || self.leave_notes(cx) {
            return true;
        }
        let left = self.settings.update(cx, |s, cx| s.give_up(window, cx))
            || self.library.update(cx, |l, cx| l.give_up(window, cx));
        if left || self.uncover(cx) {
            self.keys = true;
            return true;
        }
        if self.text.read(cx).has_keys(window, cx) {
            self.keys = true;
            cx.notify();
            return true;
        }
        if !self.focus.is_focused(window) {
            return false;
        }
        if self.full {
            self.fill(false, window, cx);
            return true;
        }
        let tool = self.line.read(cx).tool() != Tool::Move;
        if tool {
            self.take(Tool::Move, cx);
            return true;
        }
        self.line.update(cx, |line, cx| line.pick_none(cx)) || self.leave_comp(cx)
    }

    fn key_with(
        &mut self,
        key: &str,
        shift: bool,
        held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let line = self.line.clone();
        match key {
            "z" => self.undo(!shift, cx),
            "y" => self.undo(false, cx),
            "d" => line.update(cx, |line, cx| line.copy_after(cx)),
            "c" => line.update(cx, |line, _| line.copy()),
            "v" => line.update(cx, |line, cx| line.paste(cx)),
            "a" => line.update(cx, |line, cx| line.pick_all(cx)),
            "e" => self.open_export(window, cx),
            // Held down it would do it again and again.
            "g" if held => {}
            "g" if shift => line.update(cx, |line, cx| line.unpack(cx)),
            "g" => line.update(cx, |line, cx| line.make_comp(cx)),
            "down" => line.update(cx, |line, cx| line.enter(cx)),
            "up" => return self.leave_comp(cx),
            _ => return false,
        }
        true
    }

    fn plain_key(
        &mut self,
        key: &str,
        shift: bool,
        held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let line = self.line.clone();
        let steps = if shift { 10 } else { 1 };
        match key {
            "left" => self.step(-steps, held, cx),
            "right" => self.step(steps, held, cx),
            "up" | "down" if self.walk_past(key == "up", cx) => {}
            "up" => line.update(cx, |line, cx| line.jump(false, cx)),
            "down" => line.update(cx, |line, cx| line.jump(true, cx)),
            "home" => self.leap(0, cx),
            "end" => self.leap(i64::MAX, cx),
            "+" | "=" => line.update(cx, |line, cx| line.zoom(1.25, cx)),
            "-" => line.update(cx, |line, cx| line.zoom(1.0 / 1.25, cx)),
            // The rest does nothing more while it is held down.
            _ if held => return is_ours(key),
            "space" => self.play(!self.player.plays, cx),
            "j" => self.shuttle(-1.0, cx),
            "k" => self.play(false, cx),
            "l" if shift => {
                let on = !self.line.read(cx).links();
                self.link(on, cx);
            }
            "l" => self.shuttle(1.0, cx),
            "s" => line.update(cx, |line, cx| line.split(cx)),
            "q" => line.update(cx, |line, cx| line.trim_to_needle(true, cx)),
            "w" => line.update(cx, |line, cx| line.trim_to_needle(false, cx)),
            "v" => self.take(Tool::Move, cx),
            "c" => self.take(Tool::Blade, cx),
            "b" => self.take(Tool::Ripple, cx),
            "y" => self.take(Tool::Slip, cx),
            "delete" | "backspace" => line.update(cx, |line, cx| line.remove(shift, cx)),
            "i" => line.update(cx, |line, cx| line.mark_range(true, cx)),
            "o" => line.update(cx, |line, cx| line.mark_range(false, cx)),
            "m" => line.update(cx, |line, cx| line.mark(cx)),
            "n" => {
                let on = !self.line.read(cx).snaps();
                self.snap(on, cx);
            }
            "d" => self.draw(true, cx),
            "h" => self.switch_low(cx),
            "t" => {
                let on = !self.text.read(cx).is_open();
                self.show_text(on, window, cx);
            }
            "enter" => self.ask_settings(cx),
            "u" => {
                self.low.need();
                line.update(cx, |line, cx| line.toggle_keys(cx));
            }
            "r" => self.go_round(cx),
            "z" if shift => line.update(cx, |line, cx| line.whole(cx)),
            "f" => self.fill(!self.full, window, cx),
            "f2" => {
                let Some(comp) = self.line.read(cx).comp().cloned() else { return false };
                self.name_comp(comp, window, cx);
            }
            "?" => self.toggle(Open::Keys, cx),
            "/" if shift => self.toggle(Open::Keys, cx),
            _ => return false,
        }
        // The buttons show what is on.
        cx.notify();
        true
    }

    /// To the start or the end, and stops there.
    fn leap(&mut self, to: i64, cx: &mut Context<Self>) {
        self.play(false, cx);
        self.go_to(to, false, cx);
        self.line.update(cx, |line, cx| line.reveal(cx));
    }
}

/// Keys that do something here, once.
fn is_ours(key: &str) -> bool {
    let one = key.len() == 1 && "jklsqwvcbyiomndhurztf?/".contains(key);
    one || matches!(key, "space" | "delete" | "backspace" | "enter" | "f2")
}
