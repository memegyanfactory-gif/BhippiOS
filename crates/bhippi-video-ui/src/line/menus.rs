//! The menus of the timeline: on a clip, on an empty place, on a transition,
//! on the name of a layer, and what can be added.

use std::rc::Rc;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, menu_separator, popover};
use bhippi_ui::layer;
use bhippi_ui::theme::{
    ICON, ICON_SM, MENU_ROW_H, RADIUS_SM, SPACE_LG, SPACE_MD, TEXT_META, Theme, with_alpha,
};
use bhippi_video::table::TRANSITIONS;
use bhippi_video::{Clip, Id, Kind, Prop, TrackId, What};
use gpui::{
    Context, IntoElement, Pixels, Point, SharedString, Window, anchored, div, prelude::*, px,
};

use super::hold::{layer as layer_name, name};
use super::under::Under;
use super::{Line, LineEvent};
use crate::words::keys;

const WIDE: f32 = 268.0;

/// What a menu is about.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Of {
    /// A clip, with the mouse at this moment.
    Clip { id: Id, at: i64 },
    /// An empty place.
    Place { at: i64, track: Option<usize> },
    /// A transition.
    Way(Id),
    /// What can be added.
    More,
    /// The name of a layer.
    Head(usize),
}

pub(super) struct Open {
    at: Point<Pixels>,
    of: Of,
}

type Act = Rc<dyn Fn(&mut Line, &mut Context<Line>)>;

struct Entry {
    icon: Icon,
    label: SharedString,
    keys: &'static str,
    /// It takes something away.
    red: bool,
    /// It is like this now.
    on: bool,
    act: Act,
}

/// None: a line between two groups.
type Entries = Vec<Option<Entry>>;

fn entry(
    icon: Icon,
    label: impl Into<SharedString>,
    keys: &'static str,
    act: impl Fn(&mut Line, &mut Context<Line>) + 'static,
) -> Option<Entry> {
    Some(Entry { icon, label: label.into(), keys, red: false, on: false, act: Rc::new(act) })
}

fn red(entry: Option<Entry>) -> Option<Entry> {
    entry.map(|e| Entry { red: true, ..e })
}

fn plural(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

impl Line {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, of: Of, cx: &mut Context<Self>) {
        self.menu = Some(Open { at, of });
        cx.notify();
    }

    /// False: none was open.
    pub fn close_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// The right button, on this.
    pub(super) fn ask(&mut self, at: Point<Pixels>, on: Under, cx: &mut Context<Self>) {
        let [x, y] = self.local(at);
        // The ends of the clips lie under a transition; here it is meant.
        let on = self.scene().way(x.into(), y).unwrap_or(on);
        let moment = (self.sight.now.frame(x.into()).round() as i64).max(0);
        let of = match on {
            Under::Clip { id, .. } | Under::Locked(id) => {
                if !self.picked.clips.contains(&id) {
                    self.pick(self.along(&id), false, cx);
                }
                self.lead = Some(id.clone());
                self.look_at_keys();
                Of::Clip { id, at: moment }
            }
            Under::Transition { id, .. } => {
                self.pick_way(id.clone(), cx);
                Of::Way(id)
            }
            Under::Fold(kind) => {
                let first = self.place().tracks.iter().position(|t| t.id.kind == kind);
                Of::Head(first.unwrap_or(0))
            }
            on => Of::Place { at: moment, track: on.track() },
        };
        self.open_menu(at, of, cx);
    }

    fn entries(&self, of: &Of) -> Entries {
        match of {
            Of::Clip { id, at } => match self.place().clip(id) {
                Some(c) => self.on_clip(c, *at),
                None => Vec::new(),
            },
            Of::Place { at, track } => self.on_place(*at, *track),
            Of::Way(id) => self.on_way(id),
            Of::More => on_more(),
            Of::Head(track) => self.on_head(*track),
        }
    }

    fn on_clip(&self, c: &Clip, at: i64) -> Entries {
        let id = c.id.clone();
        let many = self.picked.clips.len();
        let track =
            self.place().find(&id).map_or(Kind::Picture, |(t, _)| self.place().tracks[t].id.kind);
        let mut all = Vec::new();
        if let Some((source, film)) = c.source().and_then(|s| self.films.get_key_value(s))
            && film.missing
        {
            let source = source.clone();
            all.push(entry(Icon::Search, "Find its file", "", move |_, cx| {
                cx.emit(LineEvent::Find(source.clone()));
            }));
            all.push(None);
        }
        if let Some(comp) = c.comp() {
            let (open, by) = (comp.clone(), id.clone());
            all.push(entry(Icon::Comp, "Open", "Ctrl+↓", move |_, cx| {
                cx.emit(LineEvent::Open { comp: open.clone(), by: by.clone() });
            }));
            all.push(entry(Icon::Scatter, "Take apart", "Ctrl+Shift+G", |l, cx| l.unpack(cx)));
            if self.uses(comp) > 1 {
                let id = id.clone();
                all.push(entry(Icon::Fork, "Make this one its own", "", move |l, cx| {
                    l.run(&format!("comp_own clip={}", name(&id)), None, cx);
                }));
            }
            all.push(None);
        }
        let which = id.clone();
        all.push(entry(Icon::CutInTwo, "Split here", "", move |l, cx| {
            let along = l.along(&which);
            l.split_at(&along, at, cx);
        }));
        all.push(entry(Icon::Copy, "Copy after", "Ctrl+D", |l, cx| l.copy_after(cx)));
        all.push(entry(Icon::Sliders, "Settings", "Enter", |_, cx| cx.emit(LineEvent::Settings)));
        if c.comp().is_none() || many > 1 {
            let label = match many {
                0 | 1 => "Make a comp".to_string(),
                n => format!("Make a comp of {n} clips"),
            };
            all.push(entry(Icon::Comp, label, "Ctrl+G", |l, cx| l.make_comp(cx)));
        }
        let film = matches!(c.what, What::Source(_) | What::Comp(_));
        if film && track.is_picture() {
            all.push(None);
            let now = c.value(Prop::Speed, 0.0);
            let steady = c.num(Prop::Speed).is_none_or(|n| !n.moves());
            for (speed, label) in
                [(0.5, "Half speed"), (1.0, "Normal speed"), (2.0, "Double speed")]
            {
                let id = id.clone();
                let on = steady && (now - speed).abs() < 1e-6;
                let row = entry(Icon::Gauge, label, "", move |l, cx| {
                    l.run(&format!("speed_set {} speed={speed}", name(&id)), None, cx);
                });
                all.push(row.map(|e| Entry { on, ..e }));
            }
        }
        let own_sound = track.is_picture() && self.video.is_heard(c);
        if c.link.is_some() || own_sound {
            let id = id.clone();
            let label = if c.link.is_some() { "Unlink" } else { "Take its sound out" };
            all.push(entry(Icon::Linked, label, "", move |l, cx| {
                l.run(&format!("clip_unlink {}", name(&id)), None, cx);
            }));
        } else if many > 1 {
            all.push(entry(Icon::Linked, "Link them", "", |l, cx| {
                l.run("clip_link clip=selected", None, cx);
            }));
        }
        all.push(None);
        let asked = id.clone();
        all.push(entry(Icon::Message, "Ask about this", "", move |_, cx| {
            cx.emit(LineEvent::Ask(asked.clone()));
        }));
        all.push(None);
        all.push(red(entry(Icon::Trash, "Remove", "Del", |l, cx| l.remove(false, cx))));
        let close = |l: &mut Line, cx: &mut Context<Line>| l.remove(true, cx);
        all.push(red(entry(Icon::FoldVertical, "Remove and close the gap", "Shift+Del", close)));
        all
    }

    fn on_place(&self, at: i64, track: Option<usize>) -> Entries {
        let mut all = Vec::new();
        let here = at.min(self.last_moment());
        all.push(entry(Icon::Flag, "Marker here", "", move |l, cx| {
            let n = l.place().markers.len() + 1;
            l.run(&format!("marker_add at={here}f name=\"Marker {n}\""), None, cx);
        }));
        all.push(entry(Icon::Layers, "Effect layer here", "", move |l, cx| {
            l.add_effect_layer(Some(at), cx);
        }));
        // Only where something comes after it.
        let gap = track.filter(|t| {
            let t = &self.place().tracks[*t];
            !t.head.locked && t.clips.last().is_some_and(|c| c.at > at)
        });
        if let Some(track) = gap {
            all.push(entry(Icon::FoldVertical, "Close this gap", "", move |l, cx| {
                l.close_gap(at, track, cx);
            }));
        }
        if !self.copied.is_empty() {
            all.push(entry(Icon::Copy, "Paste at the playhead", "Ctrl+V", |l, cx| l.paste(cx)));
        }
        if self.is_heaped() {
            all.push(entry(Icon::Comp, "Tidy layers into comps", "", |l, cx| l.tidy(cx)));
        }
        all.push(entry(Icon::FitScreen, "Whole video", "Shift+Z", |l, cx| l.whole(cx)));
        all
    }

    fn on_way(&self, id: &Id) -> Entries {
        let mut ways = self.place().tracks.iter().flat_map(|t| &t.transitions);
        let Some(way) = ways.find(|t| t.id == *id) else { return Vec::new() };
        let after = name(&way.between[0]);
        let mut all: Entries = TRANSITIONS
            .iter()
            .map(|t| {
                let text = format!("transition_set after={after} kind={}", t.id);
                let row = entry(Icon::Transition, t.name, "", move |l, cx| {
                    l.run(&text, None, cx);
                });
                row.map(|e| Entry { on: *way.kind == *t.id, ..e })
            })
            .collect();
        all.push(None);
        all.push(red(entry(Icon::Trash, "Remove", "Del", |l, cx| l.remove(false, cx))));
        all
    }

    fn on_head(&self, track: usize) -> Entries {
        let place = self.place();
        let Some(t) = place.tracks.get(track) else { return Vec::new() };
        let (id, kind) = (t.id, t.id.kind);
        let folded = self.rows.of(track).is_some_and(|(r, _)| r.is_folded());
        let same: Vec<usize> =
            (0..place.tracks.len()).filter(|i| place.tracks[*i].id.kind == kind).collect();
        let own: Vec<usize> = if folded { same.clone() } else { vec![track] };
        let clips: usize = own.iter().map(|t| place.tracks[*t].clips.len()).sum();
        let mut all = Vec::new();
        if id == TrackId::PICTURE {
            all.push(entry(Icon::Film, "Pictures above this", "", move |l, cx| {
                l.add_layer(Kind::Overlay, Some(format!("above={}", layer_name(id))), cx);
            }));
        } else {
            let (label, side) = if kind.is_sound() {
                ("A layer below this", "below")
            } else {
                ("A layer above this", "above")
            };
            all.push(entry(Icon::Plus, label, "", move |l, cx| {
                l.add_layer(kind, Some(format!("{side}={}", layer_name(id))), cx);
            }));
        }
        if !folded && id != TrackId::PICTURE {
            // Sound stays under the main picture, everything else over it.
            let main = place.tracks.iter().position(|t| t.id == TrackId::PICTURE).unwrap_or(0);
            let (first, last) =
                if kind.is_sound() { (main + 1, place.tracks.len() - 1) } else { (0, main - 1) };
            if track > first {
                all.push(entry(Icon::ArrowUp, "Move up", "", move |l, cx| {
                    l.move_layer(track, true, cx);
                }));
            }
            if track < last {
                all.push(entry(Icon::ArrowDown, "Move down", "", move |l, cx| {
                    l.move_layer(track, false, cx);
                }));
            }
        }
        if !folded {
            all.push(entry(Icon::Pencil, "Rename", "", move |l, cx| {
                l.to_name = Some(id);
                cx.notify();
            }));
        }
        if same.len() > 1 {
            let (glyph, label) = if folded {
                (Icon::ChevronRight, format!("Show {} layers", same.len()))
            } else {
                (Icon::FoldVertical, format!("Fold {}", kind.label().to_lowercase()))
            };
            all.push(entry(glyph, label, "", move |l, cx| l.fold(kind, !folded, cx)));
        }
        if clips > 0 {
            let label = match clips {
                1 => "Select its clip".into(),
                n => format!("Select all {n}"),
            };
            all.push(entry(Icon::SelectArrow, label, "", move |l, cx| l.pick_rows(&own, cx)));
        }
        if !folded && id != TrackId::PICTURE {
            all.push(None);
            let label = match clips {
                0 => "Remove this layer".into(),
                n => format!("Remove layer and {}", plural(n, "clip")),
            };
            all.push(red(entry(Icon::Trash, label, "", move |l, cx| l.remove_layer(track, cx))));
        }
        all
    }

    pub(super) fn menu(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let open = self.menu.as_ref()?;
        let entries = self.entries(&open.of);
        let high = window.viewport_size().height - px(16.);
        let mut list =
            popover("video-line-menu", theme).w(px(WIDE)).max_h(high).overflow_y_scroll();
        for (i, entry) in entries.into_iter().enumerate() {
            list = match entry {
                None => list.child(menu_separator(theme)),
                Some(entry) => list.child(row(i, entry, theme, cx)),
            };
        }
        let list = list.on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.close_menu(cx);
        }));
        let place = anchored().position(open.at).snap_to_window_with_margin(px(8.));
        Some(layer(place.child(list)).with_priority(3))
    }
}

fn on_more() -> Entries {
    let layer = |icon, label: &'static str, kind| {
        entry(icon, label, "", move |l, cx| l.add_layer(kind, None, cx))
    };
    vec![
        layer(Icon::Type, "Titles", Kind::Titles),
        layer(Icon::Film, "Pictures", Kind::Overlay),
        entry(Icon::Layers, "Effect over everything", "", |l, cx| l.add_effect_layer(None, cx)),
        layer(Icon::Subtitles, "Subtitles", Kind::Subtitles),
        None,
        layer(Icon::Wave, "Voice", Kind::Voice),
        layer(Icon::Music, "Music", Kind::Music),
        layer(Icon::VolumeUp, "Sound effects", Kind::Effects),
    ]
}

/// One line of a menu.
fn row(i: usize, entry: Entry, theme: &Theme, cx: &mut Context<Line>) -> impl IntoElement + use<> {
    let (ink, sign, over) = if entry.red {
        (theme.danger, theme.danger, with_alpha(theme.danger, 0.12))
    } else {
        (theme.text, theme.text_muted, theme.bg_hover)
    };
    let act = entry.act;
    div()
        .id(("video-line-menu-row", i))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(SPACE_LG - 2.0))
        .h(px(MENU_ROW_H))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .text_color(ink)
        .hover(move |s| s.bg(over))
        .child(icon(entry.icon).size(px(ICON)).text_color(sign))
        .child(div().flex_1().min_w_0().ellipsis().child(entry.label))
        .when(entry.on, |d| {
            d.child(icon(Icon::Check).size(px(ICON_SM)).text_color(theme.accent_green))
        })
        .when(!entry.keys.is_empty(), |d| {
            let keys = keys(entry.keys);
            d.child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(keys))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.close_menu(cx);
            act(this, cx);
        }))
}
