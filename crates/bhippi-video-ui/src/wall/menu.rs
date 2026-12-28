//! What can be done with a video on the wall: the menu of a right click, and
//! the field for another name.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, menu_row, menu_separator, popover};
use bhippi_ui::outside;
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_ui::theme::{ICON, MENU_ROW_H, RADIUS_SM, SPACE_LG, SPACE_MD, Theme, with_alpha};
use bhippi_ui::{layer, theme::RADIUS_XS};
use gpui::{
    AnyElement, Context, Entity, Focusable as _, IntoElement, MouseButton, Pixels, Point,
    SharedString, Subscription, Window, anchored, div, prelude::*, px,
};

use super::{Group, Wall, WallEvent};
use crate::cut::Cut;

/// How wide the menu is.
const WIDE: f32 = 204.;
/// So long something is said.
const SAYS: Duration = Duration::from_millis(3_200);

pub(super) struct Menu {
    at: Point<Pixels>,
    path: PathBuf,
}

pub(super) struct Naming {
    pub path: PathBuf,
    field: Entity<TextInput>,
    _watch: [Subscription; 2],
}

type Act = fn(&mut Wall, &Path, &mut Window, &mut Context<Wall>);

impl Wall {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, path: PathBuf, cx: &mut Context<Self>) {
        self.unpeek();
        self.menu = Some(Menu { at, path });
        cx.notify();
    }

    /// The video whose menu is open.
    pub(super) fn menu_of(&self) -> Option<&Path> {
        self.menu.as_ref().map(|m| &*m.path)
    }

    pub(super) fn card_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let menu = self.menu.as_ref()?;
        let card = self.cards.iter().find(|c| c.found.path == menu.path)?;
        let row = |glyph, label: &'static str, keys: Option<&'static str>, act: Act| {
            let path = menu.path.clone();
            menu_row(
                format!("video-card-{label}"),
                Some(glyph),
                label,
                keys.map(SharedString::from),
                false,
                theme,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                act(this, &path, window, cx);
                cx.notify();
            }))
            .into_any_element()
        };
        let mut rows: Vec<AnyElement> =
            vec![row(Icon::Film, "Open", Some("Enter"), |w, p, _, cx| {
                w.open(p, cx);
            })];
        if card.group == Group::Made {
            rows.push(row(Icon::Pencil, "Rename", Some("F2"), |w, p, window, cx| {
                w.name_card(p, window, cx);
            }));
            rows.push(row(Icon::Copy, "Make a copy", None, |w, p, _, cx| w.copy_card(p, cx)));
        } else {
            rows.push(row(Icon::Scissors, "Edit on a timeline", None, |_, p, _, cx| {
                cx.emit(WallEvent::Cut(p.into()));
            }));
        }
        rows.push(row(Icon::FolderOpen, "Show in folder", None, |_, p, _, cx| {
            outside::reveal(cx, p);
        }));
        rows.push(menu_separator(theme).into_any_element());
        rows.push(self.delete_row(menu.path.clone(), theme, cx));
        let list = popover("video-card-menu", theme).w(px(WIDE)).children(rows).on_mouse_down_out(
            cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }),
        );
        let place = anchored().position(menu.at).snap_to_window_with_margin(px(8.));
        Some(layer(place.child(list)).with_priority(3))
    }

    fn delete_row(&self, path: PathBuf, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let over = with_alpha(theme.danger, 0.12);
        div()
            .id("video-card-delete")
            .flex()
            .items_center()
            .gap(px(SPACE_LG - 2.))
            .h(px(MENU_ROW_H))
            .px(px(SPACE_MD))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .text_color(theme.danger)
            .hover(move |s| s.bg(over))
            .child(icon(Icon::Trash).size(px(ICON)).text_color(theme.danger))
            .child("Delete")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.delete_card(&path, cx);
            }))
            .into_any_element()
    }

    // ------------------------------------------------------------ its name

    /// The name under the picture becomes a field.
    pub(super) fn name_card(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.cards.iter().find(|c| c.found.path == path) else { return };
        let name = card.name.to_string();
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_max_lines(1, cx);
            field.set_letters(13., 18.);
            field.set_text(name, cx);
            field.pick_all(cx);
            field
        });
        let handle = field.focus_handle(cx);
        let done = cx.subscribe_in(&field, window, |this, _, e: &TextInputEvent, window, cx| {
            if let TextInputEvent::Submit(_) = e {
                this.named(cx);
                window.focus(&this.focus);
            }
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| this.named(cx));
        window.focus(&handle);
        self.naming = Some(Naming { path: path.into(), field, _watch: [done, left] });
        cx.notify();
    }

    fn named(&mut self, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.take() else { return };
        cx.notify();
        let typed = naming.field.read(cx).text().trim().to_string();
        let Some(card) = self.cards.iter_mut().find(|c| c.found.path == naming.path) else {
            return;
        };
        if typed.is_empty() || card.name.as_ref() == typed {
            return;
        }
        // Shown at once; the file follows.
        card.name = typed.clone().into();
        let work = Cut::rename(&naming.path, &typed, cx);
        cx.spawn(async move |this, cx| {
            let done = work.await;
            this.update(cx, |this, cx| {
                match done {
                    Ok(to) => cx.emit(WallEvent::Moved { from: naming.path, to: Some(to) }),
                    Err(why) => this.say(why, cx),
                }
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn name_field(
        &self,
        path: &Path,
        theme: &Theme,
    ) -> Option<impl IntoElement + use<>> {
        let naming = self.naming.as_ref().filter(|n| n.path == path)?;
        Some(
            div()
                .h(px(22.))
                .px(px(SPACE_MD - 4.))
                .flex()
                .items_center()
                .rounded(px(RADIUS_XS + 1.))
                .bg(theme.bg)
                .border_1()
                .border_color(theme.text_faint)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(naming.field.clone()),
        )
    }

    // ----------------------------------------------------- copies and the bin

    fn copy_card(&mut self, path: &Path, cx: &mut Context<Self>) {
        let work = Cut::twin(path, cx);
        cx.spawn(async move |this, cx| {
            let done = work.await;
            this.update(cx, |this, cx| {
                if let Err(why) = done {
                    this.say(why, cx);
                }
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    fn delete_card(&mut self, path: &Path, cx: &mut Context<Self>) {
        let work = Cut::delete(path, cx);
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let done = work.await;
            this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        this.say(format!("Moved to the {}", outside::BIN), cx);
                        cx.emit(WallEvent::Moved { from: path, to: None });
                    }
                    Err(why) => this.say(why, cx),
                }
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    // -------------------------------------------------------- what is said

    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAYS).await;
            this.update(cx, |this: &mut Self, cx| {
                this.said = None;
                cx.notify();
            })
            .ok();
        });
        self.said = Some((text.into(), hide));
        cx.notify();
    }

    pub(super) fn said_card(&self, theme: &Theme) -> Option<impl IntoElement + use<>> {
        let (text, _) = self.said.as_ref()?;
        let card = div()
            .h(px(32.))
            .px(px(SPACE_LG))
            .flex()
            .items_center()
            .min_w_0()
            .rounded(px(16.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .text_size(px(13.))
            .child(div().min_w_0().ellipsis().child(text.clone()));
        let row = div().absolute().bottom(px(18.)).left_0().right_0().px(px(SPACE_LG)).flex();
        Some(row.justify_center().child(card))
    }
}
