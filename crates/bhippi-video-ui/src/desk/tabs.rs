//! Comps that are open, as tabs over the timeline. The main video is the
//! first one and always there. A tab keeps its own moment, its zoom, what was
//! chosen and which part is played.

use std::sync::Arc;
use std::time::Instant;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, menu_row, menu_separator, popover, popover_title, tooltip};
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::status::motion;
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_ui::theme::{ICON_SM, RADIUS_SM, SPACE_XS, TEXT_META, Theme, with_alpha};
use bhippi_ui::{icons, layer};
use bhippi_video::json::quote;
use bhippi_video::{Clip, Comp, Id, Place, Prop, Rate, Video};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, Focusable as _, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, Rgba, ScrollHandle, SharedString, Subscription, Window,
    anchored, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px,
};

use super::{Desk, Open};
use crate::line::Seen;
use crate::parts::{Side, beside, pulling};

pub(super) const ROW: f32 = 32.;
const TAB: f32 = 26.;
const NARROW: f32 = 460.;
/// A tab is at least and at most so wide.
const WIDTHS: [f32; 2] = [104., 196.];
/// So far the row fades at a side where there is more of it.
const FADES: f32 = 26.;
/// A tab is pulled once the mouse went so far.
const PULLS: f32 = 6.;
const COMES: f32 = 0.2;
/// With more comps than this there is a field to find one.
const MANY: usize = 8;

struct Tab {
    id: Id,
    /// The clip it was opened by, and the comp that clip is in.
    from: Option<(Option<Id>, Id)>,
    seen: Option<Seen>,
    since: Instant,
}

struct Naming {
    id: Id,
    field: Entity<TextInput>,
    wide: f32,
    _watch: [Subscription; 2],
}

struct Pull {
    id: Id,
    /// Where the mouse was, and the left edge of the tab.
    from: f32,
    left: f32,
    now: f32,
    on: bool,
}

pub(super) struct Tabs {
    all: Vec<Tab>,
    main: Option<Seen>,
    scroll: ScrollHandle,
    naming: Option<Naming>,
    pull: Option<Pull>,
    /// The menu of a tab, or of the main one.
    menu: Option<(Point<Pixels>, Option<Id>)>,
    find: Option<Entity<TextInput>>,
    /// The tab that is to be seen when it is drawn next.
    reveal: Option<Id>,
}

impl Tabs {
    /// What was seen of the main timeline, while a comp is shown.
    pub fn main_seen(&self) -> Option<&Seen> {
        self.main.as_ref()
    }
}

impl Default for Tabs {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            main: None,
            scroll: ScrollHandle::new(),
            naming: None,
            pull: None,
            menu: None,
            find: None,
            reveal: None,
        }
    }
}

// ------------------------------------------- the same moment somewhere else

/// The clips one goes down through from one place into a comp. `at`: the one
/// that is seen then, if there is one.
fn way(v: &Video, from: Option<&Id>, to: &Id, at: Option<f64>, by: Option<&Id>) -> Way {
    let mut out = Vec::new();
    let (mut from, mut at) = (from.cloned(), at);
    for _ in 0..12 {
        if from.as_ref() == Some(to) {
            return Some(out);
        }
        let place = v.place(from.as_deref())?;
        let inside = |c: &&Arc<Clip>| c.comp().is_some_and(|k| v.holds(k, to));
        let all: Vec<&Arc<Clip>> = place.clips().map(|(_, c)| c).filter(inside).collect();
        let now = at.and_then(|at| all.iter().find(|c| at >= c.at as f64 && at < c.end() as f64));
        let known = || by.and_then(|by| all.iter().find(|c| c.id == *by));
        let clip = now.or_else(known).or_else(|| all.iter().min_by_key(|c| c.at))?;
        at = at.map(|at| clip.source_at(at - clip.at as f64));
        from = clip.comp().cloned();
        out.push(Arc::clone(clip));
    }
    None
}

type Way = Option<Vec<Arc<Clip>>>;

/// When a clip shows this picture of its comp, on the timeline it lies on.
fn when(c: &Clip, picture: f64) -> Option<f64> {
    let long = c.length as f64;
    // It only ever goes one way, so halving finds it.
    let (mut low, mut high) = (0.0, long);
    let sign = if c.reverse { -1.0 } else { 1.0 };
    if (c.source_at(low) - picture) * sign > 0.5 || (c.source_at(high) - picture) * sign < -0.5 {
        return None;
    }
    let steps = if c.num(Prop::Speed).is_some_and(|n| n.moves()) { 24 } else { 40 };
    for _ in 0..steps {
        let mid = (low + high) / 2.0;
        if (c.source_at(mid) - picture) * sign < 0.0 { low = mid } else { high = mid }
    }
    let l = (low + high) / 2.0;
    (l < long).then_some(c.at as f64 + l)
}

/// The same moment in another place: down through the clips that show it, or
/// up through the clip it was opened by. None: it cannot be seen there.
pub(super) fn same_moment(
    v: &Video,
    from: Option<&Id>,
    at: i64,
    to: Option<&Id>,
    by: impl Fn(&Id) -> Option<Id>,
) -> Option<i64> {
    if from == to {
        return Some(at);
    }
    let moment = at as f64;
    if let Some(to) = to
        && let Some(down) = way(v, from, to, Some(moment), by(to).as_ref())
    {
        let mut at = moment;
        for c in down {
            if at < c.at as f64 || at >= c.end() as f64 {
                return None;
            }
            at = c.source_at(at - c.at as f64);
        }
        return Some(at.round() as i64);
    }
    let from = from?;
    let up = way(v, to, from, None, by(from).as_ref())?;
    let at = up.iter().rev().try_fold(moment, |at, c| when(c, at))?;
    Some(at.round() as i64)
}

/// The part of a comp a clip shows, when that is not all of it.
fn used(v: &Video, comp: &Id, by: &Clip) -> Option<[i64; 2]> {
    let end = v.comp(comp)?.place.end();
    let a = by.source_at(0.0);
    let b = by.source_at(by.length as f64);
    let (from, to) = (a.min(b).floor() as i64, a.max(b).ceil() as i64);
    let part = [from.max(0), to.min(end)];
    (part[0] > 0 || part[1] < end - 1).then_some(part).filter(|p| p[0] < p[1])
}

/// `3 layers · 0:12`, `1 clip · 0:03`, `empty`.
fn facts(place: &Place, rate: Rate) -> String {
    let layers = place.tracks.iter().filter(|t| !t.clips.is_empty()).count();
    let many =
        |n: usize, what: &str| if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") };
    match place.count() {
        0 => "empty".into(),
        clips => {
            let what = if layers > 1 { many(layers, "layer") } else { many(clips, "clip") };
            let s = rate.seconds(place.end()).round() as i64;
            format!("{what} · {}:{:02}", s / 60, s % 60)
        }
    }
}

/// A long name gives way before its last letters, so that `Comp number 14`
/// still says which one it is.
fn cut_name(name: &str) -> (SharedString, Option<SharedString>) {
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= 9 {
        return (name.to_string().into(), None);
    }
    let (a, b) = letters.split_at(letters.len() - 4);
    (a.iter().collect::<String>().into(), Some(b.iter().collect::<String>().into()))
}

// ------------------------------------------------------ opening and closing

impl Desk {
    fn tab(&self, id: &Id) -> Option<&Tab> {
        self.tabs.all.iter().find(|t| t.id == *id)
    }

    /// The part of the open comp that its clip shows.
    fn used_part(&self, comp: Option<&Id>, cx: &gpui::App) -> Option<[i64; 2]> {
        let comp = comp?;
        let (place, clip) = self.tab(comp)?.from.as_ref()?;
        let video = self.cut.read(cx).video();
        used(video, comp, video.place(place.as_deref())?.clip(clip)?)
    }

    /// Opens a comp on the timeline. `by`: the clip it was opened by, on the
    /// timeline that is seen now.
    pub fn open_comp(&mut self, id: Id, by: Option<Id>, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        if video.comp(&id).is_none() {
            return;
        }
        self.low.need();
        let here = self.line.read(cx).comp().cloned();
        if self.tab(&id).is_none() {
            let i = self.tabs.all.iter().position(|t| Some(&t.id) == here.as_ref());
            let i = i.map_or(self.tabs.all.len(), |i| i + 1);
            let tab = Tab { id: id.clone(), from: None, seen: None, since: Instant::now() };
            self.tabs.all.insert(i, tab);
        }
        let shows =
            |place: &Place, clip: &Id| place.clip(clip).is_some_and(|c| c.comp() == Some(&id));
        let given = by
            .filter(|by| video.place(here.as_deref()).is_some_and(|p| shows(p, by)))
            .map(|by| (here.clone(), by));
        let anywhere = || {
            video.places().find_map(|(k, p)| {
                let c = p.clips().map(|(_, c)| c).find(|c| c.comp() == Some(&id))?;
                Some((k.cloned(), c.id.clone()))
            })
        };
        if let Some(tab) = self.tabs.all.iter_mut().find(|t| t.id == id) {
            tab.from = given.or(tab.from.take()).or_else(anywhere);
        }
        self.show_comp(Some(id), cx);
    }

    /// To a tab that is open, or to the main video.
    pub(super) fn show_comp(&mut self, to: Option<Id>, cx: &mut Context<Self>) {
        let here = self.line.read(cx).comp().cloned();
        if here == to {
            return;
        }
        self.play(false, cx);
        self.leaves_picture(None, cx);
        let video = self.cut.read(cx).video().clone();
        let by = |id: &Id| Some(self.tab(id)?.from.as_ref()?.1.clone());
        let same = same_moment(&video, here.as_ref(), self.at(cx), to.as_ref(), by);
        let now = self.line.read(cx).seen();
        match &here {
            None => self.tabs.main = Some(now),
            Some(id) => {
                if let Some(tab) = self.tabs.all.iter_mut().find(|t| t.id == *id) {
                    tab.seen = Some(now);
                }
            }
        }
        let seen = match &to {
            None => self.tabs.main.clone(),
            Some(id) => self.tab(id).and_then(|t| t.seen.clone()),
        };
        let end = video.place(to.as_deref()).map_or(0, Place::end);
        let at = same.or(seen.as_ref().map(|s| s.at)).unwrap_or(0).clamp(0, (end - 1).max(0));
        // From outside one comes in from below, and goes out to the top.
        let into = here.as_ref().is_none_or(|h| to.as_ref().is_some_and(|t| video.holds(h, t)));
        self.switched = motion(cx).then(|| (Instant::now(), into));
        let used = self.used_part(to.as_ref(), cx);
        self.tabs.reveal = to.clone();
        self.line.update(cx, |line, cx| line.show(to.clone(), used, seen, cx));
        self.library.update(cx, |l, cx| l.switched(cx));
        self.text.update(cx, |t, cx| t.switched(cx));
        self.look_into(to, at, cx);
        self.line.update(cx, |line, cx| line.reveal(cx));
        cx.notify();
    }

    /// Closes a tab. When it is seen, the one it was opened from is next.
    fn close_tab(&mut self, id: &Id, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.all.iter().position(|t| t.id == *id) else { return };
        if self.line.read(cx).comp() == Some(id) {
            let from = self.tabs.all[i].from.as_ref().map(|(place, _)| place.clone());
            let near = || {
                let all = &self.tabs.all;
                all.get(i + 1).or(i.checked_sub(1).and_then(|i| all.get(i))).map(|t| t.id.clone())
            };
            let next = match from {
                Some(None) => None,
                Some(Some(p)) if self.tab(&p).is_some() && p != *id => Some(p),
                _ => near(),
            };
            self.show_comp(next, cx);
        }
        self.tabs.all.retain(|t| t.id != *id);
        cx.notify();
    }

    fn close_others(&mut self, id: &Id, cx: &mut Context<Self>) {
        self.show_comp(Some(id.clone()), cx);
        self.tabs.all.retain(|t| t.id == *id);
        cx.notify();
    }

    fn close_all(&mut self, cx: &mut Context<Self>) {
        self.show_comp(None, cx);
        self.tabs.all.clear();
        cx.notify();
    }

    /// Out of the comp that is open. False: none is.
    pub(super) fn leave_comp(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(here) = self.line.read(cx).comp().cloned() else { return false };
        let from = self.tab(&here).and_then(|t| t.from.as_ref()).and_then(|(p, _)| p.clone());
        self.show_comp(from.filter(|p| self.tab(p).is_some()), cx);
        true
    }

    /// The video changed: a comp that is not there any more has no tab.
    pub(super) fn keep_tabs(&mut self, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        let here = self.line.read(cx).comp().cloned();
        if here.as_ref().is_some_and(|c| video.comp(c).is_none()) {
            self.show_comp(None, cx);
        }
        let there = |id: &Id| video.comp(id).is_some();
        self.tabs.all.retain(|t| there(&t.id));
        self.tabs.naming = self.tabs.naming.take().filter(|n| there(&n.id));
        let here = self.line.read(cx).comp().cloned();
        let used = self.used_part(here.as_ref(), cx);
        self.line.update(cx, |line, cx| line.set_used(used, cx));
    }

    /// Goes to the clip that shows a comp.
    pub(super) fn show_use(&mut self, id: &Id, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        let known = self.tab(id).and_then(|t| t.from.clone()).filter(|(p, c)| {
            let clip = video.place(p.as_deref()).and_then(|p| p.clip(c));
            clip.is_some_and(|c| c.comp() == Some(id))
        });
        let found = known.or_else(|| {
            video.places().find_map(|(k, p)| {
                let c = p.clips().map(|(_, c)| c).find(|c| c.comp() == Some(id))?;
                Some((k.cloned(), c.id.clone()))
            })
        });
        let Some((place, clip)) = found else {
            return self.say("Nothing uses this comp yet. It is in the library.", cx);
        };
        match place {
            Some(place) => self.open_comp(place, None, cx),
            None => self.show_comp(None, cx),
        }
        let (from, to) = {
            let line = self.line.read(cx);
            let Some(c) = line.place().clip(&clip) else { return };
            (c.at, c.end())
        };
        self.line.update(cx, |line, cx| line.pick(vec![clip], false, cx));
        let at = self.at(cx);
        if at < from || at >= to {
            self.go_to(from, false, cx);
        }
        self.line.update(cx, |line, cx| line.reveal(cx));
    }

    pub(super) fn new_comp(&mut self, cx: &mut Context<Self>) {
        // It gets a number when there is a comp with this name already.
        let done = self.line.update(cx, |line, cx| line.run("comp_make name=\"Comp\"", None, cx));
        let Some(done) = done else { return };
        if let Some(id) = done.video.comps.last().map(|c| c.id.clone()) {
            self.open_comp(id, None, cx);
            self.say("Fill it here. It is in the library too, to be used anywhere.", cx);
        }
    }

    // ------------------------------------------------------------ its name

    pub(super) fn name_comp(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        let Some(comp) = video.comp(&id) else { return };
        self.tabs.menu = None;
        let name = comp.name.to_string();
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_max_lines(1, cx);
            field.set_letters(12.5, 18.);
            field.set_text(name.clone(), cx);
            field.pick_all(cx);
            field
        });
        let handle = field.focus_handle(cx);
        let done = cx.subscribe(&field, |this, field, e: &TextInputEvent, cx| {
            if let TextInputEvent::Submit(_) = e {
                let text = field.read(cx).text().trim().to_string();
                this.named(Some(text), cx);
                this.keys = true;
            }
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| {
            let text =
                this.tabs.naming.as_ref().map(|n| n.field.read(cx).text().trim().to_string());
            this.named(text, cx);
        });
        window.focus(&handle);
        let wide = (name.chars().count() as f32 * 6.6 + 30.).clamp(70., 170.);
        self.tabs.naming = Some(Naming { id, field, wide, _watch: [done, left] });
        cx.notify();
    }

    fn named(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let Some(naming) = self.tabs.naming.take() else { return };
        cx.notify();
        let old = self.cut.read(cx).video().comp(&naming.id).map(|c| c.name.to_string());
        let Some(name) = name.filter(|n| !n.is_empty() && Some(n) != old.as_ref()) else { return };
        let mut text = format!("comp_rename {} to=", naming.id);
        quote(&mut text, &name);
        self.line.update(cx, |line, cx| line.run(&text, None, cx));
    }

    /// Escape in the field: the name stays as it was.
    pub(super) fn give_up_naming(&mut self, cx: &mut Context<Self>) -> bool {
        let some = self.tabs.naming.take().is_some();
        if some {
            self.keys = true;
            cx.notify();
        }
        some
    }

    pub(super) fn close_tab_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let some = self.tabs.menu.take().is_some();
        if some {
            cx.notify();
        }
        some
    }
}

// ------------------------------------------------------------- the row

impl Desk {
    /// The tabs, when a comp is open.
    pub(super) fn tab_row(
        &mut self,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.tabs.all.is_empty() {
            return None;
        }
        let video = self.cut.read(cx).video().clone();
        let here = self.line.read(cx).comp().cloned();
        self.show_open_tab();
        let scroll = &self.tabs.scroll;
        let (gone, most) = (-f32::from(scroll.offset().x), f32::from(scroll.max_offset().width));
        let tabs = self.tabs.all.iter().enumerate().filter_map(|(i, t)| {
            let comp = video.comp(&t.id)?;
            Some(self.one_tab(i, t, comp, here.as_ref() == Some(&t.id), theme, window, cx))
        });
        let tabs: Vec<AnyElement> = tabs.collect();
        let run = div()
            .id("video-comps")
            .flex()
            .gap(px(3.))
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(scroll)
            .children(tabs);
        let run = div()
            .relative()
            .flex()
            .min_w_0()
            .child(run)
            .when(gone > 2., |d| d.child(fade(theme.bg, false)))
            .when(gone < most - 2., |d| d.child(fade(theme.bg, true)));
        let name = self.name(cx);
        let row = div()
            .flex_none()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap(px(3.))
            .pl(px(12.))
            .pr(px(10.))
            .child(self.main_tab(name, wide < NARROW, here.is_none(), theme, cx))
            .child(run)
            .child(self.all_comps(&video, here.as_ref(), theme, cx))
            .children(self.tab_menu(theme, cx))
            .children(self.tabs.pull.is_some().then(|| self.pull_tab(cx)));
        Some(row.into_any_element())
    }

    /// Where the tab of a comp is in the window, or of the main video, as far
    /// as it can be seen. None: there are no tabs, or none for this.
    pub(super) fn tab_at(&self, comp: Option<&Id>, cx: &App) -> Option<Bounds<Pixels>> {
        if self.tabs.all.is_empty() {
            return None;
        }
        let Some(comp) = comp else {
            return Some(self.mates.main_tab.get()).filter(|b| b.size.width > px(0.));
        };
        let video = self.cut.read(cx).video().clone();
        let shown = self.tabs.all.iter().filter(|t| video.comp(&t.id).is_some());
        let i = shown.map(|t| &t.id).position(|id| id == comp)?;
        let (tab, all) = (self.tabs.scroll.bounds_for_item(i)?, self.tabs.scroll.bounds());
        let mut seen = tab;
        // One that is scrolled away is at the edge.
        seen.origin.x = tab.left().clamp(all.left(), (all.right() - px(30.)).max(all.left()));
        Some(seen)
    }

    /// The tab that was opened last comes into view.
    fn show_open_tab(&mut self) {
        let Some(id) = &self.tabs.reveal else { return };
        let Some(i) = self.tabs.all.iter().position(|t| t.id == *id) else {
            self.tabs.reveal = None;
            return;
        };
        let scroll = &self.tabs.scroll;
        // Where it is, is known once it was drawn.
        let Some(tab) = scroll.bounds_for_item(i) else { return };
        let room = scroll.bounds();
        if tab.size.width <= px(0.) || room.size.width <= px(0.) {
            return;
        }
        let (left, right) = (tab.left() - px(FADES + 2.), tab.right() + px(FADES + 2.));
        let at = scroll.offset();
        let by = if left < room.left() {
            room.left() - left
        } else if right > room.right() {
            room.right() - right
        } else {
            px(0.)
        };
        scroll.set_offset(point((at.x + by).min(px(0.)), at.y));
        self.tabs.reveal = None;
    }

    fn main_tab(
        &self,
        name: SharedString,
        narrow: bool,
        on: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = self.mates.main_tab.clone();
        tab_ground("video-tab-main", on, theme)
            .relative()
            .flex_none()
            .max_w(px(170.))
            .child(icon(Icon::Film).size(px(ICON_SM)).text_color(theme.text_muted))
            .when(on || !narrow, |d| d.child(div().min_w_0().ellipsis().child(name)))
            .children(self.tab_dots(None, on, theme))
            .child(canvas(move |b, _, _| place.set(b), |_, (), _, _| {}).absolute().inset_0())
            .tooltip(tooltip("The main video"))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.tabs.menu = Some((e.position, None));
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.keys = true;
                this.show_comp(None, cx);
            }))
    }

    #[allow(clippy::too_many_arguments)]
    fn one_tab(
        &self,
        i: usize,
        tab: &Tab,
        comp: &Comp,
        on: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id.clone();
        let group: SharedString = format!("video-tab-{id}").into();
        let naming = self.tabs.naming.as_ref().filter(|n| n.id == id);
        // A new one slides in.
        let new = tab.since.elapsed().as_secs_f32() / COMES;
        let new = if motion(cx) && new < 1. {
            window.request_animation_frame();
            ease_out_cubic(new)
        } else {
            1.
        };
        let pull = self.tabs.pull.as_ref().filter(|p| p.on && p.id == id).map(|p| {
            let left = self.tabs.scroll.bounds_for_item(i).map_or(p.left, |b| b.left().into());
            p.left + p.now - p.from - left
        });
        let (a, b, c, d) = (id.clone(), id.clone(), id.clone(), id.clone());
        let ground = tab_ground(group.clone(), on, theme)
            .group(group.clone())
            .relative()
            .min_w(px(WIDTHS[0]))
            .max_w(px(WIDTHS[1]))
            .when(on, |d| d.flex_none().pr(px(26.)))
            .left(px(pull.unwrap_or((new - 1.) * 8.)))
            .when(new < 1., |d| d.opacity(new))
            .when(pull.is_some(), |d| d.bg(theme.bg_active).shadow_md())
            .child(icon(Icon::Comp).size(px(ICON_SM)).flex_none().text_color(theme.text_muted));
        let ground = match naming {
            Some(n) => ground.child(
                div()
                    .w(px(n.wide))
                    .h(px(20.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(theme.text_faint)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(n.field.clone()),
            ),
            None => {
                let (first, last) = cut_name(&comp.name);
                ground
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .child(div().min_w_0().ellipsis().child(first))
                            .children(last.map(|l| div().flex_none().child(l))),
                    )
                    .children(self.tab_dots(Some(&id), on, theme))
                    .tooltip(tooltip(comp.name.to_string()))
            }
        };
        let hover = lift(theme);
        let cross = div()
            .id(SharedString::from(format!("video-tab-close-{id}")))
            .absolute()
            .right(px(3.))
            .top(px(3.))
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(!on, |d| d.invisible().bg(theme.bg_hover).group_hover(group, |s| s.visible()))
            .hover(move |s| s.bg(hover))
            .child(icon(Icon::Close).size(px(12.)).text_color(theme.text_muted))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.keys = true;
                this.close_tab(&a, cx);
            }));
        ground
            .when(naming.is_none(), |d| d.child(cross))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    if e.click_count == 2 {
                        this.tabs.pull = None;
                        // The field takes the keys, not what is around it.
                        window.prevent_default();
                        return this.name_comp(b.clone(), window, cx);
                    }
                    let left = this.tabs.scroll.bounds_for_item(i).map_or(0., |b| b.left().into());
                    let from = f32::from(e.position.x);
                    let pull = Pull { id: b.clone(), from, left, now: from, on: false };
                    this.tabs.pull = Some(pull);
                    this.keys = true;
                    this.show_comp(Some(b.clone()), cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, _, cx| this.close_tab(&c, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.tabs.menu = Some((e.position, Some(d.clone())));
                    cx.notify();
                }),
            )
            // The one in the hand lies over the others.
            .map(
                |d| if pull.is_some() { layer(d).into_any_element() } else { d.into_any_element() },
            )
    }

    /// A tab in the hand goes along with the mouse, and the others make room.
    fn pull_tab(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, done) = (cx.entity(), cx.entity());
        pulling(
            move |at, _, cx| view.update(cx, |this, cx| this.tab_pulled(at.x.into(), cx)),
            move |_, cx| {
                done.update(cx, |this, cx| {
                    this.tabs.pull = None;
                    cx.notify();
                });
            },
        )
    }

    fn tab_pulled(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(p) = &mut self.tabs.pull else { return };
        p.now = x;
        p.on |= (x - p.from).abs() >= PULLS;
        if !p.on {
            return;
        }
        let Some(i) = self.tabs.all.iter().position(|t| t.id == p.id) else { return };
        let scroll = &self.tabs.scroll;
        let wide = scroll.bounds_for_item(i).map_or(0., |b| f32::from(b.size.width));
        let middle = p.left + x - p.from + wide / 2.;
        let others = (0..self.tabs.all.len()).filter(|j| *j != i);
        let before = others
            .filter_map(|j| scroll.bounds_for_item(j))
            .filter(|b| f32::from(b.center().x) < middle)
            .count();
        if before != i {
            let tab = self.tabs.all.remove(i);
            self.tabs.all.insert(before.min(self.tabs.all.len()), tab);
        }
        cx.notify();
    }

    fn tab_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, id) = self.tabs.menu.clone()?;
        let many = self.tabs.all.len();
        type Act = fn(&mut Desk, &Id, &mut Window, &mut Context<Desk>);
        let row =
            |glyph, label: &'static str, keys: &str, id: Id, act: Act, cx: &mut Context<Self>| {
                let keys = (!keys.is_empty()).then(|| SharedString::from(keys.to_string()));
                menu_row(format!("video-tab-menu-{label}"), Some(glyph), label, keys, false, theme)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tabs.menu = None;
                        this.keys = true;
                        act(this, &id, window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            };
        let mut rows = Vec::new();
        if let Some(id) = &id {
            let one = || id.clone();
            rows.push(row(
                Icon::Pencil,
                "Rename",
                "F2",
                one(),
                |d, id, w, cx| d.name_comp(id.clone(), w, cx),
                cx,
            ));
            rows.push(row(
                Icon::Target,
                "Show where it is used",
                "",
                one(),
                |d, id, _, cx| d.show_use(id, cx),
                cx,
            ));
            rows.push(menu_separator(theme).into_any_element());
            rows.push(row(Icon::Close, "Close", "", one(), |d, id, _, cx| d.close_tab(id, cx), cx));
            if many > 1 {
                rows.push(row(
                    Icon::Tiles,
                    "Close the others",
                    "",
                    one(),
                    |d, id, _, cx| d.close_others(id, cx),
                    cx,
                ));
            }
        }
        if many > 1 || id.is_none() {
            let none: Id = Arc::from("");
            rows.push(row(
                Icon::Film,
                "Close all, back to the main video",
                "",
                none,
                |d, _, _, cx| d.close_all(cx),
                cx,
            ));
        }
        let card = popover("video-tab-menu", theme).w(px(264.)).children(rows).on_mouse_down_out(
            cx.listener(|this, _, _, cx| {
                this.close_tab_menu(cx);
            }),
        );
        let card = anchored().position(at).snap_to_window_with_margin(px(8.)).child(card);
        Some(layer(card).into_any_element())
    }

    /// The button at the end of the row, and its list of all comps.
    fn all_comps(
        &self,
        video: &Arc<Video>,
        here: Option<&Id>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let open = self.open == Some(Open::Comps);
        let button = icons::icon(Icon::ChevronDown).size(px(ICON_SM)).text_color(theme.text_muted);
        let hover = theme.bg_hover;
        let button = div()
            .id("video-all-comps")
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .when(open, |d| d.bg(theme.bg_active))
            .child(button)
            .tooltip(tooltip("All comps in this video"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle(Open::Comps, cx);
                this.tabs.find = None;
                let many = this.cut.read(cx).video().comps.len() > MANY;
                if this.open == Some(Open::Comps) && many {
                    let field = cx.new(|cx| {
                        let mut field = TextInput::new(cx);
                        field.set_placeholder("Find a comp", cx);
                        field.set_max_lines(1, cx);
                        field.set_compact(true);
                        field
                    });
                    field.read(cx).focus(window);
                    cx.observe(&field, |_, _, cx| cx.notify()).detach();
                    this.tabs.find = Some(field);
                }
            }));
        let card = open.then(|| {
            let wanted =
                self.tabs.find.as_ref().map_or(String::new(), |f| f.read(cx).text().to_lowercase());
            let mut all: Vec<&Comp> = video.comps.iter().map(|c| &**c).collect();
            all.retain(|c| c.name.to_lowercase().contains(wanted.trim()));
            all.sort_by_key(|c| c.name.to_lowercase());
            let none = all.is_empty();
            let rows: Vec<AnyElement> = all
                .into_iter()
                .map(|c| self.comp_row(c, video.rate, here == Some(&c.id), theme, cx))
                .collect();
            let list = div()
                .id("video-comp-list")
                .max_h(px(300.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows)
                .when(none, |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(8.))
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child("Nothing with this name"),
                    )
                });
            let find = self.tabs.find.clone().map(|f| {
                div()
                    .mx(px(SPACE_XS))
                    .mb(px(SPACE_XS))
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_SM + 1.))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border)
                    .child(f)
            });
            let new = menu_row("video-comp-new", Some(Icon::Plus), "New comp", None, false, theme)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open = None;
                    this.new_comp(cx);
                }));
            let card = popover("video-comps-card", theme)
                .w(px(272.))
                .child(popover_title("Comps in this video", theme))
                .children(find)
                .child(list)
                .child(menu_separator(theme))
                .child(new)
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.press_beside(cx)));
            beside(Side::Under, card)
        });
        div().relative().flex_none().child(button).children(card)
    }

    fn comp_row(
        &self,
        comp: &Comp,
        rate: Rate,
        on: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, open) = (comp.id.clone(), self.tab(&comp.id).is_some());
        let hover = theme.bg_hover;
        div()
            .id(SharedString::from(format!("video-comp-{id}")))
            .h(px(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .when(on, |d| d.bg(theme.bg_hover))
            .child(icon(Icon::Comp).size(px(15.)).flex_none().text_color(theme.text_muted))
            .child(div().flex_1().min_w_0().ellipsis().child(comp.name.to_string()))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(theme.text_faint)
                    .child(facts(&comp.place, rate)),
            )
            .child(
                div()
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .when(open, |d| d.bg(theme.text_faint)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open = None;
                this.keys = true;
                this.open_comp(id.clone(), None, cx);
            }))
            .into_any_element()
    }
}

/// A little lighter than what is pressed already.
fn lift(theme: &Theme) -> Rgba {
    with_alpha(theme.text, 0.11)
}

fn tab_ground(id: impl Into<SharedString>, on: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let (hover, ink) = (theme.bg_hover, theme.text);
    div()
        .id(id.into())
        .h(px(TAB))
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(8.))
        .pr(px(10.))
        .rounded(px(8.))
        .text_size(px(12.5))
        .whitespace_nowrap()
        .text_color(if on { theme.text } else { theme.text_muted })
        .when(on, |d| d.bg(theme.bg_active))
        .when(!on, |d| d.hover(move |s| s.bg(hover).text_color(ink)))
}

/// Where the row goes on beyond its edge it fades.
fn fade(ground: Rgba, right: bool) -> impl IntoElement {
    let (full, none) = (ground, with_alpha(ground, 0.));
    let (a, b) = if right { (none, full) } else { (full, none) };
    let paint = linear_gradient(90., linear_color_stop(a, 0.), linear_color_stop(b, 1.));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(FADES))
        .map(|d| if right { d.right_0() } else { d.left_0() })
        .bg(paint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_video::{NoWorld, run};

    fn made(text: &str) -> Arc<Video> {
        run(&Arc::new(Video::default()), &NoWorld, text).expect("the commands work").video
    }

    /// Two titles of 60 pictures each in a comp that begins at 30 on the main
    /// timeline.
    fn nested() -> (Arc<Video>, Id, Id) {
        let v = made(
            "title_add \"a\" at=30f length=60f id=a\ntitle_add \"b\" at=90f length=60f id=b\n\
             comp_make clip=[a, b] name=\"Both\"",
        );
        let (comp, clip) = v
            .main
            .clips()
            .find_map(|(_, c)| Some((c.comp()?.clone(), c.id.clone())))
            .expect("a comp on the main timeline");
        (v, comp, clip)
    }

    #[test]
    fn the_same_moment_in_a_comp_and_back() {
        let (v, comp, clip) = nested();
        let by = |_: &Id| Some(clip.clone());
        assert_eq!(same_moment(&v, None, 100, Some(&comp), by), Some(70));
        assert_eq!(same_moment(&v, Some(&comp), 70, None, by), Some(100));
        // Before the comp begins it cannot be seen there.
        assert_eq!(same_moment(&v, None, 10, Some(&comp), by), None);
        assert_eq!(same_moment(&v, None, 10, None, by), Some(10));
    }

    #[test]
    fn a_clip_that_shows_a_part_faster() {
        let (v, comp, clip) = nested();
        let faster = format!("speed_set clip={clip} speed=2");
        let v = run(&v, &NoWorld, &faster).expect("faster").video;
        let c = v.clip(&clip).expect("the clip").1.clone();
        let by = |_: &Id| Some(clip.clone());
        assert_eq!(c.length, 60);
        assert_eq!(same_moment(&v, None, 40, Some(&comp), by), Some(20));
        assert_eq!(same_moment(&v, Some(&comp), 20, None, by), Some(40));
        assert_eq!(used(&v, &comp, &c), None);
        let short =
            run(&v, &NoWorld, &format!("clip_trim {clip} end=-30f")).expect("shorter").video;
        let c = short.clip(&clip).expect("the clip").1.clone();
        assert_eq!(used(&short, &comp, &c), Some([0, 60]));
        assert_eq!(same_moment(&short, Some(&comp), 100, None, by), None);
    }

    #[test]
    fn long_names_keep_their_end() {
        assert_eq!(cut_name("Titles"), ("Titles".into(), None));
        assert_eq!(cut_name("Comp number 14"), ("Comp numbe".into(), Some("r 14".into())));
    }

    #[test]
    fn a_comp_says_what_is_in_it() {
        let (v, comp, _) = nested();
        let place = &v.comp(&comp).expect("the comp").place;
        assert_eq!(facts(place, v.rate), "2 clips · 0:04");
        assert_eq!(facts(&Place::default(), v.rate), "empty");
    }
}
