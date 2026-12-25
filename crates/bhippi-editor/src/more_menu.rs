//! The editor's ⋯ button: a small menu with Auto save (and Word wrap for
//! the shown file), and the one-time "Auto save is on" bubble.

use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::theme::{SPACE_MD, SPACE_SM, TEXT_META, TEXT_UI, active_theme};
use gpui::{
    Context, Corner, Entity, FontWeight, MouseButton, Pixels, Point, SharedString, WeakEntity,
    Window, anchored, div, point, prelude::*, px,
};

use crate::settings::EditorSettings;
use crate::view::CodeEditor;

pub struct MoreMenu {
    id: SharedString,
    open: bool,
    /// The "Auto save is on" bubble.
    hint: bool,
    /// The press that closed the menu from outside (it was the button's own
    /// press when it lands on the button, which must not open it again).
    closed_at: Option<Point<Pixels>>,
    editor: Option<WeakEntity<CodeEditor>>,
}

impl MoreMenu {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), open: false, hint: false, closed_at: None, editor: None }
    }

    /// The code view Word wrap acts on (none: the row is not shown).
    pub fn set_editor(&mut self, editor: Option<&Entity<CodeEditor>>) {
        self.editor = editor.map(Entity::downgrade);
    }

    /// For the smoke screens: the menu open.
    pub fn demo_open(&mut self, cx: &mut Context<Self>) {
        self.open = true;
        cx.notify();
    }

    /// For the smoke screens: auto save on and its bubble shown.
    pub fn demo_hint(&mut self, cx: &mut Context<Self>) {
        EditorSettings { auto_save: true, auto_save_hint_seen: false }.set(cx);
        self.hint = true;
        cx.notify();
    }

    fn toggle_auto_save(&mut self, cx: &mut Context<Self>) {
        let mut settings = EditorSettings::get(cx);
        settings.auto_save = !settings.auto_save;
        self.hint = settings.auto_save && !settings.auto_save_hint_seen;
        settings.set(cx);
        self.open = false;
        // Turned on with unsaved changes: they save now too.
        if settings.auto_save
            && let Some(editor) = self.editor.as_ref().and_then(WeakEntity::upgrade)
        {
            editor.update(cx, |e, cx| e.schedule_auto_save(cx));
        }
        cx.notify();
    }

    fn dismiss_hint(&mut self, cx: &mut Context<Self>) {
        self.hint = false;
        let mut settings = EditorSettings::get(cx);
        settings.auto_save_hint_seen = true;
        settings.set(cx);
        cx.notify();
    }
}

impl Render for MoreMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let settings = EditorSettings::get(cx);
        let editor = self.editor.as_ref().and_then(WeakEntity::upgrade);
        let id = self.id.clone();
        let mut button = kit::icon_button_sm(format!("{id}-button"), Icon::Ellipsis, &theme)
            .when(!self.open, |b| b.tooltip(kit::tooltip("More")))
            .when(self.open, |b| b.bg(theme.bg_active))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if this.closed_at.take() == Some(event.position) {
                        return;
                    }
                    this.open = !this.open;
                    this.hint = false;
                    cx.notify();
                }),
            );
        if self.open {
            let wrap = editor.as_ref().map(|e| e.read(cx).wrap());
            let menu = kit::popover(format!("{id}-menu"), &theme)
                .w(px(220.))
                .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    this.open = false;
                    this.closed_at = Some(event.position);
                    cx.notify();
                }))
                .child(
                    kit::menu_row(
                        format!("{id}-auto-save"),
                        None,
                        "Auto save",
                        None,
                        settings.auto_save,
                        &theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_auto_save(cx))),
                )
                .when_some(wrap.zip(editor), |menu, (on, editor)| {
                    menu.child(
                        kit::menu_row(
                            format!("{id}-wrap"),
                            None,
                            "Word wrap",
                            Some("Alt+Z".into()),
                            on,
                            &theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open = false;
                            editor.update(cx, |e, cx| e.set_wrap(!e.wrap(), cx));
                            cx.notify();
                        })),
                    )
                });
            button = button.child(bhippi_ui::layer(
                anchored().anchor(Corner::TopRight).offset(point(px(24.), px(28.))).child(menu),
            ));
        }
        if self.hint {
            let bubble = kit::popover(format!("{id}-hint"), &theme)
                .w(px(280.))
                .p(px(SPACE_MD + 4.))
                .gap(px(SPACE_SM))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(TEXT_UI))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Auto save is on"),
                )
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(
                    "Changes you make to a file now save on their own, about a second \
                     after you stop typing. Turn it off from this menu.",
                ))
                .child(
                    div().flex().justify_end().pt(px(SPACE_SM)).child(
                        kit::outline_button(format!("{id}-hint-ok"), None, "Got it", &theme)
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_hint(cx))),
                    ),
                );
            button = button.child(bhippi_ui::layer(
                anchored().anchor(Corner::TopRight).offset(point(px(24.), px(30.))).child(bubble),
            ));
        }
        button
    }
}
