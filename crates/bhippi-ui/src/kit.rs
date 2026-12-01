//! The shared components every screen is built from, in the layout and
//! spacing of the Nexa reference and Bhippi's own colours:
//!
//! - surfaces: [`card`], [`header_card`], [`section_card`], [`settings_row`],
//!   [`popover`] (with [`popover_title`], [`menu_row`], [`menu_separator`]),
//!   [`tooltip`];
//! - controls: [`icon_button`] (lit when its panel is open),
//!   [`icon_button_sm`], [`dropdown_button`], [`pill_toggle`], [`segmented`],
//!   [`outline_button`], [`option_tile`];
//! - marks: [`chip`], [`count_pill`], [`status_dot`], [`connector_line`].
//!
//! They are plain builders: callers add ids, click handlers and children.
//! Every size comes from [`crate::theme`]. [`gallery`] lays them all out
//! for the smoke run's `primitives` screen.

use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, AnyView, App, Bounds, Div, ElementId, FontWeight, Hsla, PathBuilder, Pixels, Rgba,
    SharedString, Stateful, Window, canvas, div, point, prelude::*, px, relative,
};

use crate::focus::tab_stop;
use crate::graph::{ease_out, truncate};
use crate::icons::{Icon, icon};
use crate::status::{self, Dot};
use crate::theme::{
    BUTTON_H, CARD_PAD, CHIP_H, CONTROL_H, COUNT_PILL_H, FONT_UI, ICON, ICON_BUTTON,
    ICON_BUTTON_SM, ICON_SM, ICON_XS, MENU_ROW_H, POPOVER_PAD, RADIUS, RADIUS_LG, RADIUS_SM,
    ROW_PAD_Y, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, STATUS_DOT, TEXT_CAPS,
    TEXT_HEADING, TEXT_META, TEXT_TITLE, TEXT_UI, TOGGLE_H, TOGGLE_KNOB, TOGGLE_W, TOOLTIP_PAD_X,
    TOOLTIP_PAD_Y, Theme, active_theme,
};

// ---------------------------------------------------------------- surfaces

/// A card: a hairline border round a panel fill, 10 px corners, no padding
/// (sections and rows bring their own).
pub fn card(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_LG))
        .bg(theme.panel)
        .border_1()
        .border_color(theme.border)
}

/// The card at the top of a page: icon, 20 px title, muted subtitle and an
/// optional action (a button) at the right.
pub fn header_card(
    glyph: Icon,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: &Theme,
) -> Div {
    let subtitle: SharedString = subtitle.into();
    card(theme).child(
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .p(px(CARD_PAD))
            .child(icon(glyph).size(px(ICON)).text_color(theme.text_muted))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_2XS))
                    .child(
                        div()
                            .text_size(px(TEXT_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(title.into()),
                    )
                    .when(!subtitle.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(TEXT_UI))
                                .text_color(theme.text_muted)
                                .child(subtitle),
                        )
                    }),
            )
            .children(action),
    )
}

/// A section card: a bold title, then rows separated by hairlines that run
/// the card's full width.
pub fn section_card(
    title: Option<SharedString>,
    rows: impl IntoIterator<Item = AnyElement>,
    theme: &Theme,
) -> Div {
    let mut body = card(theme).when_some(title, |c, title| {
        c.child(
            div()
                .px(px(CARD_PAD))
                .pt(px(CARD_PAD))
                .pb(px(SPACE_XS))
                .text_size(px(TEXT_HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
    });
    for (ix, row) in rows.into_iter().enumerate() {
        body = body.when(ix > 0, |c| c.child(div().h(px(1.)).w_full().bg(theme.border))).child(row);
    }
    body
}

/// One settings row: title and muted description on the left, the control
/// on the right.
pub fn settings_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    theme: &Theme,
) -> Div {
    let description: SharedString = description.into();
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_XL))
        .px(px(CARD_PAD))
        .py(px(ROW_PAD_Y))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(SPACE_XS))
                .child(
                    div()
                        .text_size(px(TEXT_UI))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title.into()),
                )
                .when(!description.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(description),
                    )
                }),
        )
        // The text keeps room to be read; wide controls (a long path
        // beside its buttons) give way and cut their value short.
        .child(
            div().flex().justify_end().flex_shrink().min_w_0().max_w(relative(0.6)).child(control),
        )
}

/// A floating panel for menus and pickers: popover fill, hairline, 8 px
/// corners, a shadow. Clicks inside do not reach what is under it.
pub fn popover(id: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .occlude()
        .flex()
        .flex_col()
        .p(px(POPOVER_PAD))
        .gap(px(SPACE_2XS))
        .rounded(px(RADIUS))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .font_family(FONT_UI)
        .text_size(px(TEXT_UI))
        .text_color(theme.text)
}

/// A popover's title row: small caps, faint.
pub fn popover_title(text: impl Into<SharedString>, theme: &Theme) -> Div {
    let text: SharedString = text.into();
    div()
        .px(px(SPACE_MD))
        .pt(px(SPACE_XS))
        .pb(px(SPACE_XS))
        .text_size(px(TEXT_CAPS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_faint)
        .child(SharedString::from(text.to_uppercase()))
}

/// A menu row: optional icon, label, optional trailing text (keys, a
/// value), a check when `selected`.
pub fn menu_row(
    id: impl Into<SharedString>,
    glyph: Option<Icon>,
    label: impl Into<SharedString>,
    trailing: Option<SharedString>,
    selected: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover_bg = theme.bg_hover;
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .h(px(MENU_ROW_H))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .when_some(glyph, |row, glyph| {
            row.child(icon(glyph).size(px(ICON)).text_color(theme.text_muted))
        })
        .child(div().flex_1().min_w_0().ellipsis().child(label.into()))
        .when_some(trailing, |row, trailing| {
            row.child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(trailing))
        })
        .when(selected, |row| {
            row.child(icon(Icon::Check).size(px(ICON_SM)).text_color(theme.accent_green))
        })
}

/// A hairline between groups of menu rows.
pub fn menu_separator(theme: &Theme) -> Div {
    div().my(px(SPACE_XS)).h(px(1.)).w_full().bg(theme.border)
}

/// A builder for `.tooltip(...)`: one line in a small bordered box, in the
/// theme of the window it shows in.
pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| {
        let theme = active_theme(window, cx);
        let text = text.clone();
        cx.new(|_| Tooltip { text, theme }).into()
    }
}

struct Tooltip {
    text: SharedString,
    theme: Theme,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(320.))
            .px(px(TOOLTIP_PAD_X))
            .py(px(TOOLTIP_PAD_Y))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(self.theme.border)
            .bg(self.theme.popover)
            .shadow_md()
            .font_family(FONT_UI)
            .text_size(px(TEXT_META))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.theme.text)
            .child(self.text.clone())
    }
}

// ---------------------------------------------------------------- controls

/// A 28 px icon button with a 16 px glyph. `lit` (its panel is open) gives
/// it the filled rounded square with a hairline; otherwise it fills on hover.
pub fn icon_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    lit: bool,
    theme: &Theme,
) -> Stateful<Div> {
    icon_box(id.into(), glyph, lit, ICON_BUTTON, ICON, theme)
}

/// A top-bar toggle: an icon button that, while lit, has a small accent
/// dot under its glyph.
pub fn toggle_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    lit: bool,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button(id, glyph, lit, theme).relative().when(lit, |b| {
        b.child(
            div()
                .absolute()
                .bottom(px(SPACE_2XS))
                .left(px((ICON_BUTTON - LIT_DOT) / 2. - 1.))
                .size(px(LIT_DOT))
                .rounded_full()
                .bg(theme.accent_green),
        )
    })
}

/// The lit toggle's dot.
pub const LIT_DOT: f32 = 3.;

/// A 24 px icon button with a 14 px glyph, for pane headers and rows.
pub fn icon_button_sm(id: impl Into<SharedString>, glyph: Icon, theme: &Theme) -> Stateful<Div> {
    icon_box(id.into(), glyph, false, ICON_BUTTON_SM, ICON_SM, theme)
}

fn icon_box(
    id: SharedString,
    glyph: Icon,
    lit: bool,
    side: f32,
    glyph_size: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let (hover_bg, hover_text) = (theme.bg_hover, theme.text);
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(px(RADIUS_SM))
        .border_1()
        .cursor_pointer()
        .when(lit, |b| b.bg(theme.bg_active).border_color(theme.window_border))
        .when(!lit, |b| b.border_color(gpui::transparent_black()).hover(move |s| s.bg(hover_bg)))
        .child(
            icon(glyph)
                .size(px(glyph_size))
                .text_color(if lit { theme.text } else { theme.text_muted })
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}

/// An icon with a small ▾ after it: opens a menu (`open` while it is shown).
pub fn dropdown_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    open: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let (hover_bg, hover_text) = (theme.bg_hover, theme.text);
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(SPACE_XS))
        .h(px(ICON_BUTTON))
        .px(px(SPACE_SM))
        .rounded(px(RADIUS_SM))
        .border_1()
        .cursor_pointer()
        .when(open, |b| b.bg(theme.bg_active).border_color(theme.window_border))
        .when(!open, |b| b.border_color(gpui::transparent_black()).hover(move |s| s.bg(hover_bg)))
        .child(
            icon(glyph)
                .size(px(ICON))
                .text_color(if open { theme.text } else { theme.text_muted })
                .group_hover(id.clone(), move |s| s.text_color(hover_text)),
        )
        .child(
            icon(Icon::ChevronDown)
                .size(px(ICON_XS))
                .text_color(theme.text_faint)
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}

/// A pill toggle, 32 × 18 with a 14 px knob; the track takes the accent when on.
pub fn pill_toggle(id: impl Into<SharedString>, on: bool, theme: &Theme) -> Stateful<Div> {
    // The focus border is the 1 px of padding round the knob's 1 px margin.
    let inset = (TOGGLE_H - TOGGLE_KNOB) / 2. - 1.;
    tab_stop(div().id(ElementId::Name(id.into())), theme.focus_ring)
        .flex()
        .flex_none()
        .items_center()
        .w(px(TOGGLE_W))
        .h(px(TOGGLE_H))
        .rounded_full()
        .cursor_pointer()
        .bg(if on { theme.accent } else { theme.toggle_off() })
        .when(on, |d| d.justify_end())
        .child(
            div().size(px(TOGGLE_KNOB)).m(px(inset)).rounded_full().bg(gpui::white()).shadow_sm(),
        )
}

/// One option of a [`segmented`] control: text, an icon, or both.
#[derive(Debug, Clone, Default)]
pub struct Segment {
    pub label: Option<SharedString>,
    pub icon: Option<Icon>,
    /// A tooltip, for icon-only segments.
    pub hint: Option<SharedString>,
}

impl Segment {
    pub fn label(label: impl Into<SharedString>) -> Self {
        Self { label: Some(label.into()), ..Self::default() }
    }

    pub fn icon(glyph: Icon, hint: impl Into<SharedString>) -> Self {
        Self { icon: Some(glyph), hint: Some(hint.into()), ..Self::default() }
    }
}

/// A segmented control: the options in a 32 px well, the selected one on a
/// filled segment with a hairline. `on_select` gets the clicked index. Give
/// it a width to make the segments share it equally.
pub fn segmented(
    id: impl Into<SharedString>,
    segments: impl IntoIterator<Item = Segment>,
    selected: usize,
    theme: &Theme,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    let on_select = Rc::new(on_select);
    let mut well = div()
        .flex()
        .items_center()
        .gap(px(SPACE_2XS))
        .h(px(CONTROL_H))
        .p(px(SPACE_2XS))
        .rounded(px(RADIUS))
        .bg(theme.bg_sidebar)
        .border_1()
        .border_color(theme.border);
    for (ix, segment) in segments.into_iter().enumerate() {
        let chosen = ix == selected;
        let on_select = on_select.clone();
        let text_color = if chosen { theme.text } else { theme.text_muted };
        let hover_text = theme.text;
        let item = div().id(SharedString::from(format!("{id}-{ix}")));
        let item = tab_stop(item, theme.focus_ring)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(SPACE_SM))
            .h_full()
            .px(px(SPACE_LG))
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_UI))
            .text_color(text_color)
            .cursor_pointer()
            .when(chosen, |b| b.bg(theme.bg_active).border_color(theme.window_border))
            .when(!chosen, |b| b.hover(move |s| s.text_color(hover_text)))
            .when_some(segment.icon, |b, glyph| {
                b.child(icon(glyph).size(px(ICON_SM)).text_color(text_color))
            })
            .when_some(segment.label, |b, label| b.child(label))
            .when_some(segment.hint, |b, hint| b.tooltip(tooltip(hint)))
            .on_click(move |_, window, cx| on_select(&ix, window, cx));
        well = well.child(item);
    }
    well
}

/// A button with a hairline and a quiet fill: optional icon, then the label.
pub fn outline_button(
    id: impl Into<SharedString>,
    glyph: Option<Icon>,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let hover_bg = theme.bg_active;
    tab_stop(div().id(ElementId::Name(id.into())), theme.focus_ring)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(SPACE_SM))
        .h(px(BUTTON_H))
        .px(px(SPACE_LG))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_hover)
        .border_color(theme.border)
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .when_some(glyph, |b, glyph| {
            b.child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_muted))
        })
        .child(label.into())
}

/// A bordered tile to pick among (avatars, looks, layouts); the selected
/// one is ringed in the accent. Callers add the content.
pub fn option_tile(id: impl Into<SharedString>, selected: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.window_border;
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(SPACE_SM))
        .p(px(SPACE_MD))
        .rounded(px(RADIUS_LG))
        .bg(theme.panel)
        .cursor_pointer()
        // A 2 px ring when selected, 1 px plus 1 px of padding otherwise, so
        // the content never moves.
        .when(selected, |t| t.border_2().border_color(theme.accent))
        .when(!selected, |t| {
            t.border_1().m(px(1.)).border_color(theme.border).hover(move |s| s.border_color(hover))
        })
}

// ---------------------------------------------------------------- marks

/// A chip: optional icon and text in a hairline outline (a folder path, a
/// branch, a filter).
pub fn chip(glyph: Option<Icon>, text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(SPACE_SM))
        .h(px(CHIP_H))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(theme.border)
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .when_some(glyph, |c, glyph| {
            c.child(icon(glyph).size(px(ICON_XS)).text_color(theme.text_faint))
        })
        .child(div().min_w_0().ellipsis().child(text.into()))
}

/// A small rounded count ("1", "12"); `tint` colours the number (a group's
/// status colour), else muted.
pub fn count_pill(count: usize, tint: Option<Rgba>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(COUNT_PILL_H))
        .min_w(px(COUNT_PILL_H))
        .px(px(SPACE_XS + 1.))
        .rounded_full()
        .bg(theme.pill_fill())
        .when(!theme.is_dark(), |p| p.border_1().border_color(theme.border))
        .text_size(px(TEXT_CAPS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tint.unwrap_or(theme.text_muted))
        .child(count.to_string())
}

/// A 6 px status dot (working breathes; needs you, done, failed; idle is a
/// hollow ring).
pub fn status_dot(state: Dot, theme: &Theme, window: &Window, cx: &mut App) -> AnyElement {
    status::dot(state, STATUS_DOT, true, theme, window, cx)
}

/// The thin connector between two points: down (or up) from `from`, round a
/// rounded corner, then across to `to`, as a polyline in the same
/// coordinates as the points.
pub fn connector_points(from: (f32, f32), to: (f32, f32), radius: f32) -> Vec<(f32, f32)> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if dx.abs() < 0.5 || dy.abs() < 0.5 {
        return vec![from, to];
    }
    let r = radius.min(dx.abs()).min(dy.abs()).max(0.);
    let (sx, sy) = (dx.signum(), dy.signum());
    // The corner is at (from.x, to.y); the arc's centre is r in from both legs.
    let corner_start = (from.0, to.1 - sy * r);
    let mut points = vec![from, corner_start];
    const STEPS: usize = 8;
    for step in 1..=STEPS {
        let a = step as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
        points.push((from.0 + sx * r * (1. - a.cos()), to.1 - sy * r + sy * r * a.sin()));
    }
    points.push(to);
    points
}

/// Width of the connector line.
pub const CONNECTOR_W: f32 = 1.;
/// The radius of its corner.
pub const CONNECTOR_RADIUS: f32 = SPACE_MD;
/// How long it takes to draw itself in.
pub const CONNECTOR_DRAW_IN: std::time::Duration = std::time::Duration::from_millis(250);

/// How much of a connector shown since `since` is drawn at `now` (eased);
/// 1 when done or motion is off.
pub fn connector_progress(since: Option<Instant>, now: Instant, motion: bool) -> f32 {
    match since {
        Some(since) if motion => ease_out(
            now.saturating_duration_since(since).as_secs_f32() / CONNECTOR_DRAW_IN.as_secs_f32(),
        ),
        _ => 1.,
    }
}

/// The sidebar's connector: across from `from` to the column `mid_x`, round
/// a corner, along it to `to`'s height, round another corner and across
/// into `to` (a bracket, as from a rail tile up to the project panel's
/// header card).
pub fn bracket_points(
    from: (f32, f32),
    mid_x: f32,
    to: (f32, f32),
    radius: f32,
) -> Vec<(f32, f32)> {
    let mid = (mid_x, (from.1 + to.1) / 2.);
    // Both halves start at the middle of the vertical leg; the first one is
    // walked backwards so the whole line runs from `from` to `to`.
    let mut points = connector_points(mid, from, radius);
    points.reverse();
    points.pop();
    points.extend(connector_points(mid, to, radius));
    points
}

/// Lanes for several brackets side by side, so their vertical legs never
/// share a column or cross: `ends` are each line's start and end heights,
/// both rising down the list. Lane 0 is the leftmost. Of two lines whose
/// legs overlap, the later one runs left of the earlier when they go down
/// and right of it when they go up.
pub fn link_lanes(ends: &[(f32, f32)]) -> Vec<usize> {
    let span = |(a, b): (f32, f32)| (a.min(b), a.max(b));
    let overlap = |a: (f32, f32), b: (f32, f32)| {
        let (a, b) = (span(a), span(b));
        a.0 < b.1 && b.0 < a.1
    };
    let down = |(from, to): (f32, f32)| to > from;
    let mut lanes = vec![0usize; ends.len()];
    // Up lines: first to last, each right of the earlier ones it overlaps.
    for j in 0..ends.len() {
        if !down(ends[j]) {
            lanes[j] = (0..j)
                .filter(|&i| !down(ends[i]) && overlap(ends[i], ends[j]))
                .map(|i| lanes[i] + 1)
                .max()
                .unwrap_or(0);
        }
    }
    // Down lines: last to first, each right of the later ones it overlaps.
    for i in (0..ends.len()).rev() {
        if down(ends[i]) {
            lanes[i] = (i + 1..ends.len())
                .filter(|&j| down(ends[j]) && overlap(ends[i], ends[j]))
                .map(|j| lanes[j] + 1)
                .max()
                .unwrap_or(0);
        }
    }
    lanes
}

/// The column of lane `lane` of `count` between `left` and `right`: the
/// lanes sit `LANE_GAP` apart (closer when there is no room) round the middle.
pub fn lane_x(lane: usize, count: usize, left: f32, right: f32) -> f32 {
    let mid = (left + right) / 2.;
    if count <= 1 {
        return mid;
    }
    let room = (right - left - 2. * LANE_MARGIN).max(0.);
    let gap = LANE_GAP.min(room / (count - 1) as f32);
    mid + (lane as f32 - (count - 1) as f32 / 2.) * gap
}

/// Space between two lanes of side-by-side connectors.
pub const LANE_GAP: f32 = 5.;
/// Space kept clear at both ends of the lanes.
pub const LANE_MARGIN: f32 = 4.;

/// Strokes a connector polyline (window coordinates) up to `progress` of
/// its length, with a small dot where it arrives.
pub fn paint_connector(points: &[(f32, f32)], progress: f32, color: Hsla, window: &mut Window) {
    let points = truncate(points, progress);
    if points.len() < 2 {
        return;
    }
    let at = |(x, y): (f32, f32)| point(px(x), px(y));
    let mut path = PathBuilder::stroke(px(CONNECTOR_W));
    path.move_to(at(points[0]));
    for p in &points[1..] {
        path.line_to(at(*p));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
    if progress >= 1. {
        let (x, y) = points[points.len() - 1];
        let r = CONNECTOR_END_DOT / 2.;
        window.paint_quad(
            gpui::fill(
                Bounds::new(point(px(x - r), px(y - r)), gpui::size(px(2. * r), px(2. * r))),
                color,
            )
            .corner_radii(px(r)),
        );
    }
}

/// A brighter stretch travelling along a connector: the part from
/// `head - length` to `head` (fractions of its length, cut to the line, so
/// a head past 1 leaves at the end), 2 px over a soft 4 px halo.
pub fn paint_connector_glow(
    points: &[(f32, f32)],
    head: f32,
    length: f32,
    color: Hsla,
    window: &mut Window,
) {
    let (tail, head) = ((head - length).max(0.), head.min(1.));
    if head <= tail {
        return;
    }
    let mut seg = truncate(points, head);
    seg.reverse();
    let mut seg = truncate(&seg, (head - tail) / head);
    seg.reverse();
    if seg.len() < 2 {
        return;
    }
    let at = |(x, y): (f32, f32)| point(px(x), px(y));
    for (width, alpha) in [(4., 0.22), (2., 1.)] {
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(at(seg[0]));
        for p in &seg[1..] {
            path.line_to(at(*p));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color.opacity(alpha));
        }
    }
}

/// Length of a polyline, in pixels.
pub fn polyline_length(points: &[(f32, f32)]) -> f32 {
    points.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum()
}

/// The point `dist` pixels along a polyline (clamped to its ends).
pub fn point_along(points: &[(f32, f32)], dist: f32) -> Option<(f32, f32)> {
    let first = *points.first()?;
    let mut left = dist.max(0.);
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let seg = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if left <= seg && seg > 0. {
            let t = left / seg;
            return Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
        left -= seg;
    }
    points.last().copied().or(Some(first))
}

/// Gap between the moving dots of a working connector, in pixels.
pub const MARCH_SPACING: f32 = 7.;
/// How fast the dots move towards the project, in pixels per second.
pub const MARCH_SPEED: f32 = 22.;

/// Where the moving dots sit along a line of `length` px at time `t`
/// seconds, and how bright each is (they fade in at the start and out at the
/// end, so the stream looks like it flows into the project).
pub fn march_positions(length: f32, t: f32) -> Vec<(f32, f32)> {
    if length <= 0. {
        return Vec::new();
    }
    let offset = (t * MARCH_SPEED).rem_euclid(MARCH_SPACING);
    let fade = (MARCH_SPACING * 2.).min(length / 3.).max(1.);
    let mut out = Vec::new();
    let mut d = offset;
    while d <= length {
        let alpha = (d / fade).min((length - d) / fade).clamp(0., 1.);
        out.push((d, alpha));
        d += MARCH_SPACING;
    }
    out
}

/// A working connector: small round dots marching along the line from its
/// start (the project's tile) into its end (the project panel), each
/// `MARCH_SPACING` apart, fading in and out at the ends.
pub fn paint_connector_march(points: &[(f32, f32)], t: f32, color: Hsla, window: &mut Window) {
    let length = polyline_length(points);
    let r = 1.25;
    for (d, alpha) in march_positions(length, t) {
        let Some((x, y)) = point_along(points, d) else { continue };
        window.paint_quad(
            gpui::fill(
                Bounds::new(point(px(x - r), px(y - r)), gpui::size(px(2. * r), px(2. * r))),
                color.opacity(alpha),
            )
            .corner_radii(px(r)),
        );
    }
}

/// How fast a streak of light runs along a working connector, in pixels
/// per second.
pub const STREAK_SPEED: f32 = 150.;
/// The longest a streak's tail gets, in pixels.
pub const STREAK_LEN: f32 = 54.;
/// Roughly one streak for every this many pixels of line.
pub const STREAK_EVERY: f32 = 130.;
/// Pieces a streak's tail is drawn in (each thinner and fainter than the
/// one ahead of it).
const STREAK_PIECES: usize = 14;

/// The streaks on a line of `length` px at `t` seconds: for each, how far
/// along the line its head and the end of its tail are (the head may be
/// past the end and the tail before the start: the streak is entering or
/// leaving). They run from the start to the end, evenly spread, and a
/// short line still gets one.
pub fn streaks(length: f32, t: f32) -> Vec<(f32, f32)> {
    if length <= 0. {
        return Vec::new();
    }
    let tail = STREAK_LEN.min(length * 0.7);
    let count = (length / STREAK_EVERY).round().max(1.) as usize;
    // A lap: the head runs the line, then the tail follows it out.
    let lap = length + tail;
    (0..count)
        .map(|k| {
            let head = (t * STREAK_SPEED + lap * k as f32 / count as f32).rem_euclid(lap);
            (head, head - tail)
        })
        .collect()
}

/// How wide and how bright a streak is `f` of the way from the end of its
/// tail (0) to its head (1): it tapers to nothing behind.
pub fn streak_taper(f: f32) -> (f32, f32) {
    let f = f.clamp(0., 1.);
    (0.6 + 2. * f.powf(1.6), f * f)
}

/// The part of a polyline between `from` and `to` pixels along it (cut to
/// its ends); empty when there is none.
pub fn polyline_slice(points: &[(f32, f32)], from: f32, to: f32) -> Vec<(f32, f32)> {
    let length = polyline_length(points);
    let (from, to) = (from.max(0.), to.min(length));
    if to - from <= 0.01 {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend(point_along(points, from));
    let mut walked = 0.;
    for w in points.windows(2) {
        walked += ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        if walked > from + 0.01 && walked < to - 0.01 {
            out.push(w[1]);
        }
    }
    out.extend(point_along(points, to));
    out
}

/// A working connector: streaks of light racing along the line from its
/// start (the project's tile) into its end (the project's chats), each
/// with a bright head, a soft halo and a tail that thins and fades out.
pub fn paint_connector_streaks(points: &[(f32, f32)], t: f32, color: Hsla, window: &mut Window) {
    let length = polyline_length(points);
    let at = |(x, y): (f32, f32)| point(px(x), px(y));
    let stroke = |seg: &[(f32, f32)], width: f32, color: Hsla, window: &mut Window| {
        if seg.len() < 2 {
            return;
        }
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(at(seg[0]));
        for p in &seg[1..] {
            path.line_to(at(*p));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    for (head, tail) in streaks(length, t) {
        let span = head - tail;
        // The halo first, under the streak.
        let halo = polyline_slice(points, head - span * 0.45, head);
        stroke(&halo, 6., color.opacity(0.14), window);
        for piece in 0..STREAK_PIECES {
            let (a, b) =
                (piece as f32 / STREAK_PIECES as f32, (piece + 1) as f32 / STREAK_PIECES as f32);
            let (width, alpha) = streak_taper(b);
            let seg = polyline_slice(points, tail + span * a, tail + span * b + 0.5);
            stroke(&seg, width, color.opacity(alpha), window);
        }
        // The head: a small bright point, while it is on the line.
        if (0.0..=length).contains(&head)
            && let Some((x, y)) = point_along(points, head)
        {
            let white = Hsla { l: (color.l + 0.3).min(0.95), ..color };
            let r = 1.6;
            window.paint_quad(
                gpui::fill(
                    Bounds::new(point(px(x - r), px(y - r)), gpui::size(px(2. * r), px(2. * r))),
                    white,
                )
                .corner_radii(px(r)),
            );
        }
    }
}

/// The short accent-green bar on the left edge of a selected row or tile
/// (`height` is the row's), inside its 1 px border.
pub fn selection_marker(height: f32, theme: &Theme) -> Div {
    let h = SELECTION_MARKER_H.min(height - 2. * SPACE_SM);
    div()
        .absolute()
        .left(px(-1.))
        .top(px((height - h) / 2. - 1.))
        .w(px(2.))
        .h(px(h))
        .rounded(px(1.))
        .bg(theme.accent_green)
}

/// The selection marker's length.
pub const SELECTION_MARKER_H: f32 = 16.;

/// The dot at the end of a connector.
pub const CONNECTOR_END_DOT: f32 = 4.;

/// A connector between two points given relative to the parent (which must
/// be `relative()`), drawn up to `progress` (0–1) of its length. It fills
/// the parent and takes no clicks.
pub fn connector_line(
    from: (f32, f32),
    to: (f32, f32),
    progress: f32,
    color: impl Into<Hsla>,
) -> AnyElement {
    let color: Hsla = color.into();
    let points = connector_points(from, to, CONNECTOR_RADIUS);
    div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    let shifted: Vec<(f32, f32)> =
                        points.iter().map(|(x, y)| (x0 + x, y0 + y)).collect();
                    paint_connector(&shifted, progress, color, window);
                },
            )
            .size_full(),
        )
        .into_any_element()
}

// ---------------------------------------------------------------- gallery

/// Every component above on one page, for the smoke run's `primitives`
/// screen. Nothing in it does anything.
pub fn gallery(theme: &Theme, window: &Window, cx: &mut App) -> AnyElement {
    let label = |text: &'static str| {
        div()
            .text_size(px(TEXT_CAPS))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_faint)
            .child(text)
    };
    let row = || div().flex().flex_wrap().items_center().gap(px(SPACE_LG));
    let dots = [Dot::Working, Dot::Waiting, Dot::Done, Dot::Failed, Dot::Idle].map(|d| {
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(status_dot(d, theme, window, cx))
            .child(d.label())
    });
    let connector = div()
        .relative()
        .w(px(220.))
        .h(px(64.))
        .child(connector_line((12., 60.), (200., 8.), 1., theme.graph_line))
        .child(
            div()
                .absolute()
                .left(px(2.))
                .top(px(48.))
                .size(px(20.))
                .rounded(px(RADIUS_SM))
                .bg(theme.bg_active),
        );
    let tiles = (0..5).map(|ix| {
        option_tile(SharedString::from(format!("gallery-tile-{ix}")), ix == 1, theme)
            .size(px(crate::theme::TILE))
            .child(icon(Icon::Folder).size(px(ICON)).text_color(theme.text_muted))
    });
    div()
        .id("kit-gallery")
        .size_full()
        .overflow_y_scroll()
        .bg(theme.bg)
        .font_family(FONT_UI)
        .text_color(theme.text)
        .p(px(CARD_PAD))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(crate::theme::CARD_GAP))
                .max_w(px(crate::theme::CONTENT_MAX_W))
                .child(header_card(
                    Icon::Layout,
                    "Components",
                    "The shared pieces every screen is built from.",
                    Some(
                        outline_button("gallery-action", Some(Icon::Refresh), "Refresh", theme)
                            .into_any_element(),
                    ),
                    theme,
                ))
                .child(section_card(
                    Some("Settings rows".into()),
                    [
                        settings_row(
                            "Pill toggle",
                            "On and off.",
                            row()
                                .child(pill_toggle("gallery-toggle-on", true, theme))
                                .child(pill_toggle("gallery-toggle-off", false, theme)),
                            theme,
                        )
                        .into_any_element(),
                        settings_row(
                            "Segmented control",
                            "The selected segment is filled.",
                            segmented(
                                "gallery-seg",
                                ["System", "Light", "Dark"].map(Segment::label),
                                2,
                                theme,
                                |_, _, _| {},
                            ),
                            theme,
                        )
                        .into_any_element(),
                        settings_row(
                            "Icon segments",
                            "Icons with tooltips.",
                            segmented(
                                "gallery-seg-icons",
                                [
                                    Segment::icon(Icon::Monitor, "System"),
                                    Segment::icon(Icon::Sun, "Light"),
                                    Segment::icon(Icon::Moon, "Dark"),
                                ],
                                0,
                                theme,
                                |_, _, _| {},
                            )
                            .w(px(180.)),
                            theme,
                        )
                        .into_any_element(),
                        settings_row(
                            "Outline buttons",
                            "With and without an icon.",
                            row()
                                .child(outline_button(
                                    "gallery-b1",
                                    Some(Icon::ExternalLink),
                                    "Open",
                                    theme,
                                ))
                                .child(outline_button("gallery-b2", None, "Change…", theme)),
                            theme,
                        )
                        .into_any_element(),
                    ],
                    theme,
                ))
                .child(
                    card(theme)
                        .p(px(CARD_PAD))
                        .gap(px(SPACE_XL))
                        .child(label("Icon buttons"))
                        .child(
                            row()
                                .child(icon_button("gallery-ib1", Icon::Settings, false, theme))
                                .child(icon_button("gallery-ib2", Icon::Terminal, true, theme))
                                .child(icon_button("gallery-ib3", Icon::Globe, false, theme))
                                .child(dropdown_button("gallery-dd", Icon::Palette, false, theme))
                                .child(icon_button_sm("gallery-ibs", Icon::Close, theme)),
                        )
                        .child(label("Chips and counts"))
                        .child(
                            row()
                                .child(chip(Some(Icon::Folder), r"D:\Projects\Bhippi OS", theme))
                                .child(chip(Some(Icon::Branch), "main", theme))
                                .child(count_pill(1, Some(theme.accent_green), theme))
                                .child(count_pill(12, None, theme)),
                        )
                        .child(label("Status dots"))
                        .child(row().children(dots))
                        .child(label("Option tiles"))
                        .child(row().children(tiles))
                        .child(label("Connector line"))
                        .child(connector),
                )
                .child(
                    popover("gallery-popover", theme)
                        .w(px(240.))
                        .child(popover_title("Appearance", theme))
                        .child(menu_row(
                            "gallery-m1",
                            Some(Icon::Monitor),
                            "System",
                            None,
                            true,
                            theme,
                        ))
                        .child(menu_row("gallery-m2", Some(Icon::Sun), "Light", None, false, theme))
                        .child(menu_separator(theme))
                        .child(menu_row(
                            "gallery-m3",
                            Some(Icon::Type),
                            "Chat text",
                            Some("15".into()),
                            false,
                            theme,
                        )),
                ),
        )
        .into_any_element()
}

/// One line that ends in "…" when it is too long for its box.
///
/// GPUI's own `truncate()` sets `nowrap` and then measures the text only
/// once per layout: in a flex row that first measure happens at the row's
/// width, not the width the item ends up with, so the text is cut at the
/// wrong place and its "…" falls outside the clip. Text that may wrap,
/// clamped to one line, is measured again at its final width.
pub trait Ellipsis: Styled + Sized {
    fn ellipsis(self) -> Self {
        self.overflow_hidden().text_ellipsis().line_clamp(1)
    }
}

impl<T: Styled + Sized> Ellipsis for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaks_run_the_line_and_taper_behind() {
        // A short line gets one streak, a long one several, evenly spread.
        assert_eq!(streaks(60., 0.).len(), 1);
        let long = streaks(400., 0.);
        assert_eq!(long.len(), 3);
        assert!(long.windows(2).all(|w| w[1].0 > w[0].0));
        assert!(streaks(0., 1.).is_empty());
        // It moves forward, enters from before the start and leaves past the end.
        let (a, b) = (streaks(200., 0.)[0], streaks(200., 0.2)[0]);
        assert!((b.0 - a.0 - 0.2 * STREAK_SPEED).abs() < 1e-3);
        assert!(a.1 < 0. && (a.0 - a.1 - STREAK_LEN).abs() < 1e-3);
        let lap = 200. + STREAK_LEN;
        let late = streaks(200., (lap - 1.) / STREAK_SPEED)[0];
        assert!(late.0 > 200. && late.1 < 200.);
        // Thin and faint at the tail, full at the head.
        let (tail, head) = (streak_taper(0.), streak_taper(1.));
        assert!(tail.0 < 1. && tail.1 == 0. && head.0 > 2. && head.1 == 1.);
        assert!(streak_taper(0.5).1 < 0.5);
        // A slice follows the corners and is cut to the line.
        let line = [(0., 0.), (10., 0.), (10., 10.)];
        assert_eq!(polyline_slice(&line, 5., 15.), vec![(5., 0.), (10., 0.), (10., 5.)]);
        assert_eq!(polyline_slice(&line, -8., 4.), vec![(0., 0.), (4., 0.)]);
        assert_eq!(polyline_slice(&line, 15., 99.), vec![(10., 5.), (10., 10.)]);
        assert!(polyline_slice(&line, 30., 40.).is_empty());
    }

    #[test]
    fn marching_dots_move_forward_and_fade_at_the_ends() {
        let line = [(0., 0.), (0., 100.)];
        assert_eq!(polyline_length(&line), 100.);
        assert_eq!(point_along(&line, 50.), Some((0., 50.)));
        assert_eq!(point_along(&line, 500.), Some((0., 100.)));
        let a = march_positions(100., 0.);
        let b = march_positions(100., 0.1);
        // Same spacing, shifted forward a little.
        assert!(b[0].0 > a[0].0 && b[0].0 - a[0].0 < MARCH_SPACING);
        assert!(a.windows(2).all(|w| (w[1].0 - w[0].0 - MARCH_SPACING).abs() < 1e-4));
        // Dim at the ends, full in the middle.
        let mid = a.iter().find(|(d, _)| (*d - 50.).abs() < MARCH_SPACING).unwrap();
        assert_eq!(mid.1, 1.);
        assert!(a.first().unwrap().1 < 0.5 && a.last().unwrap().1 < 0.5);
        assert!(march_positions(0., 1.).is_empty());
    }

    #[test]
    fn connectors_turn_one_rounded_corner() {
        let points = connector_points((10., 100.), (60., 20.), 8.);
        assert_eq!(points.first(), Some(&(10., 100.)));
        assert_eq!(points.last(), Some(&(60., 20.)));
        // Straight up to just below the corner, then round it.
        assert_eq!(points[1], (10., 28.));
        let end_of_arc = points[points.len() - 2];
        assert!((end_of_arc.0 - 18.).abs() < 1e-3 && (end_of_arc.1 - 20.).abs() < 1e-3);
        // Every point stays inside the box spanned by the two ends.
        assert!(
            points.iter().all(|&(x, y)| (10.0..=60.).contains(&x) && (20.0..=100.).contains(&y))
        );
    }

    #[test]
    fn straight_or_tight_connectors_still_join_the_points() {
        assert_eq!(connector_points((0., 0.), (0., 50.), 8.), vec![(0., 0.), (0., 50.)]);
        assert_eq!(connector_points((0., 5.), (40., 5.), 8.), vec![(0., 5.), (40., 5.)]);
        // A corner bigger than the legs shrinks to fit.
        let tight = connector_points((0., 0.), (4., 30.), 8.);
        assert!(tight.iter().all(|&(x, _)| (0.0..=4.).contains(&x)));
    }

    #[test]
    fn the_sidebar_bracket_runs_from_tile_to_card() {
        // From a rail tile low down, up a column, into a header card above.
        let points = bracket_points((40., 355.), 51., (60., 112.), 8.);
        assert_eq!(points.first(), Some(&(40., 355.)));
        assert_eq!(points.last(), Some(&(60., 112.)));
        // Right, round the corner, straight up the column, round, right.
        assert!(
            points.iter().all(|&(x, y)| (40.0..=60.).contains(&x) && (112.0..=355.).contains(&y))
        );
        assert!(points.iter().any(|&(x, y)| x == 51. && y < 300. && y > 150.));
        // Monotonic: it never doubles back up or down.
        assert!(points.windows(2).all(|w| w[1].1 <= w[0].1 + 1e-3));
        // A tile level with the card is a straight line.
        let flat = bracket_points((40., 100.), 51., (60., 100.), 8.);
        assert!(flat.iter().all(|&(_, y)| (y - 100.).abs() < 1e-3));
    }

    #[test]
    fn side_by_side_brackets_get_their_own_lanes() {
        // Three tiles packed at the top, their groups spread out below:
        // every leg overlaps, the later lines run further left.
        let down = [(100., 200.), (140., 320.), (180., 440.)];
        assert_eq!(link_lanes(&down), vec![2, 1, 0]);
        // Tiles low down, groups above them: the later lines run right.
        let up = [(300., 100.), (340., 180.), (380., 260.)];
        assert_eq!(link_lanes(&up), vec![0, 1, 2]);
        // Legs that do not overlap share the first lane.
        assert_eq!(link_lanes(&[(100., 120.), (200., 230.)]), vec![0, 0]);
        assert_eq!(link_lanes(&[]), Vec::<usize>::new());
        // Lanes spread round the middle and stay inside the gap.
        assert_eq!(lane_x(0, 1, 44., 68.), 56.);
        let xs: Vec<f32> = (0..3).map(|l| lane_x(l, 3, 44., 68.)).collect();
        assert_eq!(xs, vec![51., 56., 61.]);
        let tight: Vec<f32> = (0..9).map(|l| lane_x(l, 9, 44., 68.)).collect();
        assert!(tight.iter().all(|x| (48.0..=64.).contains(x)));
        assert!(tight.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn connectors_draw_in_and_respect_motion() {
        let now = Instant::now();
        assert_eq!(connector_progress(None, now, true), 1.);
        assert_eq!(connector_progress(Some(now), now, false), 1.);
        assert_eq!(connector_progress(Some(now), now, true), 0.);
        let later = now + CONNECTOR_DRAW_IN;
        assert!((connector_progress(Some(now), later, true) - 1.).abs() < 1e-6);
    }
}
