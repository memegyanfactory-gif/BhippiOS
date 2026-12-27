//! The strip under the layers: the whole video, small. A window in it says
//! which part is seen above; it is moved with the hand, and pulled at its
//! ends to see more or less.

use std::sync::Arc;

use bhippi_ui::theme::active_theme;
use bhippi_video::{Id, Kind, Place, Video};
use gpui::{
    App, Bounds, Context, CursorStyle, Entity, Hitbox, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Window, rgb, rgba,
};

use super::brush::{Box4, Brush};
use super::hands::{Hand, Mini};
use super::shades::{Shades, part};
use super::{Line, LineEvent};

/// So many pictures are seen at least.
const LEAST: f64 = 12.0;
/// So close to an end of the window it is pulled.
const CLOSE: f32 = 7.0;
/// Above and below the layers.
const EDGE: f32 = 2.5;
/// Things are placed on halves of a point.
const HALVES: f64 = 2.0;

/// Where everything lies in the strip. Kept until something changes.
pub(super) struct Bars {
    video: Arc<Video>,
    comp: Option<Id>,
    size: [f32; 2],
    total: f64,
    all: Vec<(Box4, Kind)>,
}

/// Every layer becomes a thin row; what lies closer together than the eye
/// can see becomes one bar. So this costs the same for ten clips and for
/// ten thousand.
fn bars(place: &Place, [wide, high]: [f32; 2], total: f64) -> Vec<(Box4, Kind)> {
    let layers = place.tracks.len();
    let room = high - EDGE * 2.0;
    let rows = layers.min((room / 1.5) as usize).max(1);
    let each = room / rows as f32;
    let tall = if each < 2.0 { each * 0.72 } else { each - 1.0 }.max(1.0);
    let cells = (f64::from(wide) * HALVES) as usize;
    let one = f64::from(wide) * HALVES / total;
    let mut out = Vec::new();
    let mut row: Vec<Option<Kind>> = vec![None; cells + 1];
    for r in 0..rows {
        row.fill(None);
        for (_, t) in place.tracks.iter().enumerate().filter(|(i, _)| i * rows / layers == r) {
            for c in &t.clips {
                let from = (c.at as f64 * one).round() as usize;
                let to = (c.end() as f64 * one).round() as usize;
                // A thin gap to the next one.
                let to = to.saturating_sub(1).max(from + 2).min(cells);
                row[from.min(to)..to].fill(Some(t.id.kind));
            }
        }
        let y = EDGE + r as f32 * each;
        let mut open: Option<(usize, Kind)> = None;
        for (i, cell) in row.iter().enumerate() {
            if open.map(|o| o.1) == *cell {
                continue;
            }
            if let Some((from, kind)) = open {
                let [x, w] = [from, i - from].map(|n| n as f32 / HALVES as f32);
                out.push(([x, y, w, tall], kind));
            }
            open = cell.map(|kind| (i, kind));
        }
    }
    out
}

impl Line {
    /// How much time the strip stands for, in pictures.
    pub(super) fn total(&self) -> f64 {
        let seen = self.sight.now.left + self.sight.holds();
        (self.end() as f64).max(seen).max(60.0)
    }

    /// The window in the strip: from where to where.
    fn seen_in_mini(&self) -> [f32; 2] {
        let one = f64::from(self.mini.size.width) / self.total();
        let left = self.sight.now.left;
        [left, left + self.sight.holds()].map(|f| (f * one) as f32)
    }

    pub(super) fn paint_mini(
        &mut self,
        at: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shades = Shades::new(&active_theme(window, cx));
        let [wide, high] = [at.size.width, at.size.height].map(f32::from);
        let total = self.total();
        let tried = self.trial.as_ref().map(|t| &t.video).or(self.tried.as_ref());
        let video = tried.unwrap_or(&self.video);
        let known = self.bars.take().filter(|b| {
            Arc::ptr_eq(&b.video, video)
                && b.comp == self.comp
                && (b.size, b.total) == ([wide, high], total)
        });
        let bars = known.unwrap_or_else(|| Bars {
            video: video.clone(),
            comp: self.comp.clone(),
            size: [wide, high],
            total,
            all: video
                .place(self.comp.as_deref())
                .map_or_else(Vec::new, |p| bars(p, [wide, high], total)),
        });
        let [from, to] = self.seen_in_mini();
        let mut b = Brush::new(at, window, cx);
        b.layer(|b| {
            b.round([0.0, 0.0, wide, high], 6.0, shades.veil(0.025));
            for (at, kind) in &bars.all {
                let much = if *kind == Kind::Picture { 0.85 } else { 0.5 };
                b.fill(*at, part(shades.of(*kind).edge, much));
            }
        });
        b.layer(|b| {
            let w = (to.min(wide) - from).max(9.0);
            let edge = if shades.dark { rgba(0xffffff70) } else { rgba(0x00000060) };
            b.framed([from, 0.0, w, high], 6.0, shades.veil(0.075), 1.0, edge);
            if w < wide - 6.0 && w > 14.0 {
                let ink = if shades.dark { rgb(0xffffff) } else { rgb(0x4a4a4a) };
                for x in [from + 3.0, from + w - 5.0] {
                    b.round([x, high / 2.0 - 4.0, 2.0, 8.0], 1.0, ink);
                }
            }
        });
        self.bars = Some(bars);
    }

    /// What of the window is at `x`. None: beside it.
    fn mini_at(&self, x: f32) -> Option<Mini> {
        let [from, to] = self.seen_in_mini();
        if (x - from).abs() < CLOSE {
            Some(Mini::Start)
        } else if (x - to).abs() < CLOSE {
            Some(Mini::End)
        } else {
            (x > from && x < to).then_some(Mini::All)
        }
    }

    fn press_mini(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let mouse = self.local(e.position);
        (self.mouse, self.with, self.menu) = (Some(mouse), e.modifiers, None);
        cx.emit(LineEvent::Touched);
        cx.notify();
        if e.click_count == 2 {
            return self.whole(cx);
        }
        let x = mouse[0];
        let each = self.total() / f64::from(self.mini.size.width).max(1.0);
        let on = self.mini_at(x);
        if on.is_none() {
            // That part is shown, and the window is in the hand.
            self.see_from(f64::from(x) * each - self.sight.holds() / 2.0);
        }
        let from = self.sight.now.left;
        let to = from + self.sight.holds();
        self.hand = Hand::Mini { what: on.unwrap_or(Mini::All), x, from, to, each };
    }

    /// This moment is at the left now.
    fn see_from(&mut self, left: f64) {
        let now = self.sight.now;
        self.sight.pan((left - now.left) / now.each, false);
    }

    pub(super) fn drag_mini(&mut self, cx: &mut Context<Self>) {
        let (Some([x, _]), Hand::Mini { what, x: was, from, to, each }) = (self.mouse, &self.hand)
        else {
            return;
        };
        let (from, to, by) = (*from, *to, f64::from(x - was) * each);
        match what {
            Mini::All => self.see_from(from + by),
            Mini::Start => self.sight.part((from + by).clamp(0.0, to - LEAST), to, false),
            Mini::End => self.sight.part(from, (to + by).max(from + LEAST), false),
        }
        cx.notify();
    }
}

/// Listens to the mouse over the strip. Once something is held, the
/// timeline itself listens.
pub(super) fn hear(view: &Entity<Line>, hitbox: Hitbox, window: &mut Window, cx: &mut App) {
    let line = view.read(cx);
    if !line.hand.is_busy() {
        let style = match line.over_mini {
            Some(Mini::Start) => CursorStyle::ResizeLeft,
            Some(Mini::End) => CursorStyle::ResizeRight,
            Some(Mini::All) => CursorStyle::OpenHand,
            None => CursorStyle::PointingHand,
        };
        window.set_cursor_style(style, &hitbox);
    }
    let (v, h) = (view.clone(), hitbox.clone());
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
        if phase.bubble() && e.button == MouseButton::Left && h.is_hovered(window) {
            v.update(cx, |line, cx| line.press_mini(e, cx));
        }
    });
    let v = view.clone();
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
        if phase.bubble() && hitbox.is_hovered(window) {
            v.update(cx, |line, cx| {
                let on = line.mini_at(line.local(e.position)[0]);
                if on != line.over_mini {
                    line.over_mini = on;
                    cx.notify();
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_video::{NoWorld, Rate, run};

    fn place(text: &str) -> Arc<Video> {
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        run(&empty, &NoWorld, text).unwrap().video
    }

    #[test]
    fn everything_is_somewhere_in_the_strip() {
        let v = place(
            "title_add One at=0 length=2s; title_add Two at=2s length=2s; title_add Three at=8s length=2s",
        );
        let all = bars(&v.main, [600.0, 22.0], 300.0);
        let titles: Vec<_> = all.iter().filter(|(_, k)| *k == Kind::Titles).collect();
        // Two that touch are still told apart.
        assert_eq!(titles.len(), 3);
        let [a, b, c] = [titles[0].0, titles[1].0, titles[2].0];
        assert_eq!((a[0], a[2]), (0.0, 119.5));
        assert_eq!((b[0], b[2]), (120.0, 119.5));
        assert_eq!((c[0], c[2]), (480.0, 119.5));
        assert!(all.iter().all(|([_, y, _, h], _)| *y >= 0.0 && y + h <= 22.0));
    }

    #[test]
    fn thousands_become_a_few_bars() {
        let v = place("clip_add text=\"{n}\" at=0 length=2f count=9000 every=3f");
        assert!(v.main.count() >= 9_000);
        let end = v.main.end() as f64;
        let all = bars(&v.main, [600.0, 22.0], end);
        assert!(!all.is_empty() && all.len() < 600, "{}", all.len());
        // Nothing hangs over the end, and the last one is there.
        let right = all.iter().map(|([x, _, w, _], _)| x + w).fold(0.0, f32::max);
        assert!((598.0..=600.0).contains(&right), "{right}");
    }
}
