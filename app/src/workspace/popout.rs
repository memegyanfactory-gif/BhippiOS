//! A tool panel in its own window: Bhippi's frame (a 40 px bar with the
//! panel's icon and title, Dock, and the window buttons over the inset
//! surface), drawing the same content as the panel did. Dock puts it back
//! in the layout; closing the window closes the panel.

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    FONT_UI, ICON_SM, PANE_HEADER_H, POPOUT_H, POPOUT_W, RADIUS_SURFACE, SPACE_LG, SPACE_MD,
    SPACE_SM, TEXT_UI, TOP_BAR_H, active_theme,
};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FontWeight, Subscription,
    TitlebarOptions, Window, WindowBounds, WindowControlArea, WindowOptions, div, prelude::*, px,
    size,
};

use super::{PaneTab, Workspace};

pub struct PopoutView {
    workspace: Entity<Workspace>,
    tab: PaneTab,
    _observe: Subscription,
}

/// Opens `tab` in a window of its own.
pub(super) fn open(
    workspace: Entity<Workspace>,
    tab: PaneTab,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    let bounds = Bounds::centered(None, size(px(POPOUT_W), px(POPOUT_H)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("{} · Bhippi OS", tab.label()).into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(360.), px(240.))),
        app_id: Some("BhippiOS".into()),
        focus: !bhippi_protocol::hands_tied(),
        ..Default::default()
    };
    let handle = cx.open_window(options, move |window, cx| {
        let closing = workspace.clone();
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |w, cx| w.popout_closed(tab, cx));
            true
        });
        cx.new(|cx| {
            let observe = cx.observe(&workspace, |_, _, cx| cx.notify());
            PopoutView { workspace, tab, _observe: observe }
        })
    })?;
    if bhippi_protocol::hands_tied() {
        bhippi_hands::behind(handle.into(), cx);
    }
    Ok(handle.into())
}

impl Render for PopoutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let tab = self.tab;
        let (glyph, title) = self.workspace.read(cx).panel_title(tab);
        let (actions, head, body) = self.workspace.update(cx, |w, cx| {
            let (actions, head) = (w.tool_actions(tab, &theme, cx), w.tool_head(tab, &theme, cx));
            (actions, head, w.render_tool_body(tab, &theme, window, cx))
        });
        // An open video has a row for its name and its buttons.
        let head = head.map(|head| {
            let row = div().flex_none().h(px(PANE_HEADER_H)).px(px(SPACE_MD));
            row.child(head)
        });
        let ground = super::panels::tool_ground(tab, &theme);
        let workspace = self.workspace.clone();
        let maximize = if window.is_maximized() { Icon::Restore } else { Icon::Maximize };
        let control = crate::shell::top_bar::window_control;

        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(TOP_BAR_H))
            .pl(px(SPACE_LG))
            .window_control_area(WindowControlArea::Drag)
            .child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_muted))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().flex_1())
            .children(actions.map(|a| div().occlude().child(a)))
            .child(
                bhippi_ui::kit::icon_button("popout-dock", Icon::Dock, false, &theme)
                    .occlude()
                    .tooltip(bhippi_ui::kit::tooltip("Dock back into the window"))
                    .on_click(move |_, window, cx| {
                        workspace.update(cx, |w, cx| w.dock(tab, cx));
                        window.remove_window();
                    }),
            )
            .child(div().w(px(SPACE_MD)))
            .child(
                control("popout-min", Icon::Minimize, false, &theme)
                    .window_control_area(WindowControlArea::Min),
            )
            .child(
                control("popout-max", maximize, false, &theme)
                    .window_control_area(WindowControlArea::Max),
            )
            .child(
                control("popout-close", Icon::Close, true, &theme)
                    .window_control_area(WindowControlArea::Close),
            );

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.bg_sidebar)
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded_tl(px(RADIUS_SURFACE))
                    .bg(ground)
                    .border_t_1()
                    .border_l_1()
                    .border_color(theme.border)
                    .children(head)
                    .child(body),
            )
    }
}
