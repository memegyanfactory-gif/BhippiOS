//! Following an agent: the timeline and the picture go where it works. It
//! begins by itself when the one that leads begins, unless the user is busy
//! with the video, and ends as soon as the user touches anything.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_ui::kit::tooltip;
use bhippi_ui::status::motion;
use bhippi_ui::theme::{Theme, mix, with_alpha};
use bhippi_video::{Id, Who};
use gpui::{
    App, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Rgba,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px, rgb, rgba,
};

use super::super::Desk;
use super::super::head::TINY;
use super::plan::Move;
use super::since;
use crate::agents;
use crate::line::cards::smooth;
use crate::who::{colour, fill};

/// So long after the user did something nobody is followed by itself.
const BUSY: Duration = Duration::from_secs(20);
/// The needle takes so long for each picture, and at least and at most.
const EACH: f32 = 0.002_4;
const TAKES: [f32; 2] = [0.16, 0.42];
/// More marks than this are only counted.
const MARKS: usize = 5;

/// The needle on its way.
struct Goes {
    from: i64,
    to: i64,
    then: Instant,
    lasts: f32,
}

#[derive(Default)]
pub(in crate::desk) struct Along {
    who: Option<Arc<str>>,
    /// The user has let go of one: from now on they say themselves whom to
    /// follow.
    asks: bool,
    /// When the user did something here last.
    touched: Option<Instant>,
    /// What was shown last, so that each is shown once: the number of the
    /// change, what it does, and whether the pointer was there.
    shown: Option<(u32, Move, bool)>,
    goes: Option<Goes>,
    /// It is to be shown where the one that is followed was last.
    pub due: bool,
    /// Where the user has left the needle, and in which comp. For an agent
    /// `playhead` is this and not where following has led.
    pub left: Option<(i64, Option<Id>)>,
}

impl Along {
    pub fn who(&self) -> Option<&Arc<str>> {
        self.who.as_ref()
    }

    pub fn moves(&self) -> bool {
        self.goes.is_some()
    }
}

/// Two letters where one would not do.
pub(crate) fn letters(who: &Who, all: &[Who]) -> SharedString {
    let first = |w: &Who| w.name.chars().next().map(|c| c.to_ascii_uppercase());
    let same = all.iter().any(|o| o.key != who.key && first(o) == first(who));
    let some: String = who.name.chars().take(if same { 2 } else { 1 }).collect();
    let mut some = some.chars();
    let start = some.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    (start + some.as_str()).into()
}

/// The round mark of an agent.
pub(crate) fn face(who: &Who, letters: SharedString, size: f32, theme: &Theme) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(fill(who, theme))
        .text_size(px(size / 2.))
        .line_height(px(size * 0.7))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x141414))
        .child(letters)
}

impl Desk {
    /// Somebody else is there now, or gone.
    pub(in crate::desk) fn mates_changed(&mut self, cx: &mut Context<Self>) {
        let here = agents::here(self.cut.read(cx).path(), cx);
        let now = Instant::now();
        self.mates.only(&here, now);
        let along = &mut self.mates.along;
        if along.who.as_ref().is_some_and(|key| !here.iter().any(|w| w.key == *key)) {
            // Its turn is over: where the picture stands is where the user is.
            (along.who, along.left) = (None, None);
        }
        let busy = along.touched.is_some_and(|then| then.elapsed() < BUSY);
        let leads = here.iter().find(|w| !w.key.contains('/'));
        if let Some(leads) = leads
            && along.who.is_none()
            && !(along.asks || busy || self.player.plays || !self.shown)
            && !self.mates.all.iter().any(|m| m.who.key == leads.key)
        {
            self.follow_mate(Some(leads.clone()), cx);
        }
        cx.notify();
    }

    /// The user does something here: they lead now.
    pub(in crate::desk) fn touched(&mut self, cx: &mut Context<Self>) {
        let along = &mut self.mates.along;
        along.touched = Some(Instant::now());
        (along.goes, along.left) = (None, None);
        if along.who.take().is_some() {
            cx.notify();
        }
    }

    fn follow_mate(&mut self, who: Option<Who>, cx: &mut Context<Self>) {
        let along = &mut self.mates.along;
        (along.who, along.shown) = (who.map(|w| w.key), None);
        if along.who.is_none() {
            (along.goes, along.left) = (None, None);
            return cx.notify();
        }
        self.go_to_mate(cx);
        cx.notify();
    }

    /// To where the one that is followed is right now, or was last.
    pub(super) fn go_to_mate(&mut self, cx: &mut Context<Self>) {
        let key = self.mates.along.who.clone();
        let mate = self.mates.all.iter().find(|m| Some(&m.who.key) == key.as_ref());
        let Some(mate) = mate else { return };
        let (who, comp) = (mate.who.clone(), mate.comp.clone());
        let does = mate.todo.front().map(|s| &s.what).or(mate.did.as_ref()).cloned();
        self.go_into(&who, comp.as_ref(), cx);
        // Not into a comp that is not shown.
        let same = self.line.read(cx).comp() == comp.as_ref();
        if let Some(does) = does.filter(|_| same) {
            self.show_step(0, &does, true, cx);
        }
    }

    /// A click on its mark: follows it, or lets go.
    fn click_mate(&mut self, who: &Who, cx: &mut Context<Self>) {
        let on = self.mates.along.who.as_ref() == Some(&who.key);
        self.mates.along.asks = on;
        self.follow_mate((!on).then(|| who.clone()), cx);
    }

    /// Whoever follows goes along into another comp.
    pub(super) fn go_into(&mut self, who: &Who, comp: Option<&Id>, cx: &mut Context<Self>) {
        let follows = self.mates.along.who.as_ref() == Some(&who.key);
        let here = self.line.read(cx).comp().cloned();
        let still = self.is_in_hand(cx) || self.player.plays || !self.low.is_shown();
        if !follows || here.as_ref() == comp || still {
            return;
        }
        let known = comp.is_none_or(|c| self.cut.read(cx).video().comp(c).is_some());
        if known {
            self.leaves_needle(cx);
            match comp {
                Some(comp) => self.open_comp(comp.clone(), None, cx),
                None => self.show_comp(None, cx),
            }
        }
    }

    /// It is remembered where the user was before the picture went along.
    fn leaves_needle(&mut self, cx: &App) {
        let line = self.line.read(cx);
        let here = (line.needle(), line.comp().cloned());
        self.mates.along.left.get_or_insert(here);
    }

    /// The one that is followed does this: its layer and its moment come into
    /// view, and once the pointer is there the picture shows it.
    pub(super) fn show_step(&mut self, act: u32, what: &Move, there: bool, cx: &mut Context<Self>) {
        let now = (act, what.clone(), there);
        if self.mates.along.shown.as_ref() == Some(&now) {
            return;
        }
        let first = self.mates.along.shown.as_ref().is_none_or(|s| s.0 != act || s.1 != *what);
        self.mates.along.shown = Some(now);
        if self.player.plays || self.is_in_hand(cx) || self.touch.tried.is_some() {
            return;
        }
        let Some(at) = what.seen else { return };
        if first {
            let place = self.line.read(cx).place().clone();
            let layer = super::moment(&place, &what.to).and_then(|(_, layer)| layer);
            self.line.update(cx, |line, cx| line.bring(at, layer, cx));
        }
        if there {
            self.needle_to(at, cx);
        }
    }

    fn needle_to(&mut self, to: i64, cx: &mut Context<Self>) {
        self.leaves_needle(cx);
        let from = self.line.read(cx).needle();
        let to = to.clamp(0, self.line.read(cx).last_moment());
        if from == to {
            return;
        }
        if !motion(cx) {
            self.mates.along.goes = None;
            return self.go_to(to, false, cx);
        }
        let lasts = ((to - from).abs() as f32 * EACH).clamp(TAKES[0], TAKES[1]);
        self.mates.along.goes = Some(Goes { from, to, then: Instant::now(), lasts });
        cx.notify();
    }

    /// The needle, one picture of the screen further.
    pub(super) fn needle_goes(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(goes) = &self.mates.along.goes else { return };
        if self.player.plays {
            self.mates.along.goes = None;
            return;
        }
        let k = since(goes.then, now) / goes.lasts;
        let (from, to) = (goes.from as f32, goes.to as f32);
        let at = if k >= 1. { goes.to } else { (from + (to - from) * smooth(k)).round() as i64 };
        if k >= 1. {
            self.mates.along.goes = None;
        }
        if k >= 1. || at != self.line.read(cx).needle() {
            self.go_to(at, k < 1., cx);
        }
    }

    // ------------------------------------------------------------ the marks

    /// Everybody who works on this video right now, for the header.
    pub(in crate::desk) fn faces(
        &self,
        wide: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let here = agents::here(self.cut.read(cx).path(), cx);
        if here.is_empty() {
            return None;
        }
        // In a narrow pane the name of the video is worth more: at last one
        // mark stands for all.
        let follows = self.mates.along.who.clone();
        if wide < TINY && here.len() > 1 {
            let who = here.iter().find(|w| follows.as_ref() == Some(&w.key)).unwrap_or(&here[0]);
            let names: Vec<&str> = here.iter().map(|w| &*w.name).collect();
            let hint = format!("{} work on this video", names.join(", "));
            return Some(div().flex_none().child(self.mark(
                who,
                here.len().to_string().into(),
                hint,
                theme,
                cx,
            )));
        }
        let room = if wide < 380. {
            1
        } else if wide < 520. {
            2
        } else {
            MARKS
        };
        let some = if here.len() > room { room.max(2) - 1 } else { here.len() };
        let more = here.len() - some;
        let one = |who: &Who| {
            let does = self.mates.says(who).map(|s| format!("{} is {s}", who.name));
            let does = does.unwrap_or_else(|| format!("{} works on this video", who.name));
            self.mark(who, letters(who, &here), does, theme, cx)
        };
        let marks: Vec<_> = here.iter().take(some).map(one).collect();
        Some(div().flex().flex_none().items_center().gap(px(4.)).children(marks).when(
            more > 0,
            |d| {
                let names: Vec<&str> = here[some..].iter().map(|w| &*w.name).collect();
                let names = names.join(", ");
                d.child(
                    div()
                        .id("video-mates-more")
                        .px(px(3.))
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(format!("+{more}"))
                        .tooltip(tooltip(names)),
                )
            },
        ))
    }

    /// The mark of an agent: click to follow it.
    fn mark(
        &self,
        who: &Who,
        letters: SharedString,
        does: String,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let on = self.mates.along.who.as_ref() == Some(&who.key);
        let (ink, hover) = (colour(who, theme), mix(theme.bg, theme.text, 0.22));
        let text = if on { "You follow: click to let go" } else { "Click to follow" };
        let who = who.clone();
        div()
            .id(SharedString::from(format!("video-mate-{}", who.key)))
            .size(px(26.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(if on { ink } else { with_alpha(ink, 0.) })
            .when(!on, |d| d.hover(move |s| s.border_color(hover)))
            .cursor_pointer()
            .child(face(&who, letters, 20., theme))
            .tooltip(tooltip(format!("{does}. {text}")))
            .on_click(cx.listener(move |this, _, _, cx| this.click_mate(&who, cx)))
    }

    /// On the picture: whom it follows.
    pub(in crate::desk) fn follow_tag(&self, theme: &Theme, cx: &App) -> Option<Div> {
        let key = self.mates.along.who.as_ref()?;
        let here = agents::here(self.cut.read(cx).path(), cx);
        let who = here.iter().find(|w| w.key == *key)?;
        let tag = div()
            .h(px(24.))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .bg(rgba(0x000000aa))
            .text_size(px(11.5))
            .text_color(rgb(0xdddddd))
            .child(face(who, letters(who, &here), 15., theme))
            .child(format!("Following {}", who.name));
        Some(tag)
    }

    /// A dot for everybody who works in this comp while another one is
    /// shown.
    pub(in crate::desk) fn tab_dots(
        &self,
        comp: Option<&Id>,
        on: bool,
        theme: &Theme,
    ) -> Option<impl IntoElement + use<>> {
        let dots: Vec<Rgba> =
            self.mates.working_in(comp).take(3).map(|w| colour(w, theme)).collect();
        (!on && !dots.is_empty()).then(|| {
            let dot = |ink| div().size(px(6.)).rounded_full().bg(ink);
            div().flex().flex_none().gap(px(3.)).children(dots.into_iter().map(dot))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_with_the_same_letter_are_told_apart() {
        let all: Vec<Who> = [("chat-1", "Mercury"), ("chat-1/2", "venus"), ("chat-1/3", "Mars")]
            .map(|(key, name)| Who::new(key, name))
            .into();
        let said: Vec<String> = all.iter().map(|w| letters(w, &all).to_string()).collect();
        assert_eq!(said, ["Me", "V", "Ma"]);
        assert_eq!(letters(&all[0], &all[..2]).to_string(), "M");
    }
}
