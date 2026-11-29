//! Reordering projects and chats in the sidebar by dragging. The order is
//! saved as settings (`project_order`, `chat_order:<project>`: ids one per
//! line) and applied whenever projects and chats are read. Projects and
//! chats the saved order does not know yet (new ones) come first, in the
//! store's order.

use bhippi_ui::theme::Theme;
use gpui::{Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};

use super::Workspace;

/// Setting holding the projects' order.
const PROJECT_ORDER_KEY: &str = "project_order";
/// Setting prefix holding a project's chats' order.
const CHAT_ORDER_KEY: &str = "chat_order";

/// A project row being dragged in the nav column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDrag {
    pub project_id: String,
    pub label: SharedString,
}

/// Saved order: ids one per line.
pub fn decode(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

pub fn encode(ids: &[String]) -> String {
    ids.join("\n")
}

/// `ids` with `item` moved to `target`'s place: after it when it came from
/// above, before it when from below (where the pointer let go).
pub fn move_to(ids: &[String], item: &str, target: &str) -> Vec<String> {
    let (Some(from), Some(to)) =
        (ids.iter().position(|i| i == item), ids.iter().position(|i| i == target))
    else {
        return ids.to_vec();
    };
    if from == to {
        return ids.to_vec();
    }
    let mut out = ids.to_vec();
    let moved = out.remove(from);
    out.insert(to, moved);
    out
}

/// Sorts `items` by the `saved` order: unknown ones first (in their order),
/// then the known ones as saved. Stable.
pub fn apply_order<T>(items: &mut [T], id: impl Fn(&T) -> &str, saved: &[String]) {
    if saved.is_empty() {
        return;
    }
    items.sort_by_key(|item| saved.iter().position(|s| s == id(item)).map_or(0, |p| p + 1));
}

/// Like [`apply_order`] for the items of one group only (`in_group`),
/// which keep the slots they had among the others.
pub fn apply_order_within<T: Clone>(
    items: &mut [T],
    in_group: impl Fn(&T) -> bool,
    id: impl Fn(&T) -> &str,
    saved: &[String],
) {
    if saved.is_empty() {
        return;
    }
    let slots: Vec<usize> = (0..items.len()).filter(|i| in_group(&items[*i])).collect();
    let mut group: Vec<T> = slots.iter().map(|i| items[*i].clone()).collect();
    apply_order(&mut group, &id, saved);
    for (slot, item) in slots.into_iter().zip(group) {
        items[slot] = item;
    }
}

/// What follows the pointer while a project is dragged.
pub struct ProjectGhost {
    label: SharedString,
    theme: Theme,
}

impl Render for ProjectGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .h(px(28.))
            .px(px(12.))
            .rounded(px(bhippi_ui::theme::RADIUS))
            .bg(self.theme.popover)
            .border_1()
            .border_color(self.theme.border)
            .shadow_lg()
            .opacity(0.92)
            .text_size(px(bhippi_ui::theme::TEXT_UI))
            .text_color(self.theme.text)
            .child(self.label.clone())
    }
}

impl ProjectGhost {
    pub fn new(label: SharedString, theme: &Theme) -> Self {
        Self { label, theme: *theme }
    }
}

impl Workspace {
    fn saved_ids(&self, key: &str) -> Vec<String> {
        crate::prefs::get(&self.store, key).map(|t| decode(&t)).unwrap_or_default()
    }

    /// Puts projects and each project's chats in the saved order.
    pub(super) fn apply_saved_order(&mut self) {
        let projects = self.saved_ids(PROJECT_ORDER_KEY);
        apply_order(&mut self.projects, |p| p.id.as_str(), &projects);
        let ids: Vec<String> = self.projects.iter().map(|p| p.id.clone()).collect();
        for project in ids {
            let saved = self.saved_ids(&format!("{CHAT_ORDER_KEY}:{project}"));
            apply_order_within(
                &mut self.chats,
                |c| c.project_id == project,
                |c| c.id.as_str(),
                &saved,
            );
        }
    }

    /// A project row dropped on another: moved there, and saved.
    pub(super) fn reorder_project(
        &mut self,
        project_id: &str,
        target: &str,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<String> = self.projects.iter().map(|p| p.id.clone()).collect();
        let order = move_to(&ids, project_id, target);
        if order == ids {
            return;
        }
        let _ = crate::prefs::set(&self.store, PROJECT_ORDER_KEY, &encode(&order));
        apply_order(&mut self.projects, |p| p.id.as_str(), &order);
        cx.notify();
    }

    /// A chat row dropped on another chat of the same project: moved there,
    /// and saved (rows of another project are left alone).
    pub(super) fn reorder_chat(&mut self, chat_id: &str, target: &str, cx: &mut Context<Self>) {
        let project =
            |id: &str| self.chats.iter().find(|c| c.id == id).map(|c| c.project_id.clone());
        let (Some(project), Some(other)) = (project(chat_id), project(target)) else { return };
        if project != other {
            return;
        }
        let ids: Vec<String> =
            self.chats.iter().filter(|c| c.project_id == project).map(|c| c.id.clone()).collect();
        let order = move_to(&ids, chat_id, target);
        if order == ids {
            return;
        }
        let _ =
            crate::prefs::set(&self.store, &format!("{CHAT_ORDER_KEY}:{project}"), &encode(&order));
        apply_order_within(&mut self.chats, |c| c.project_id == project, |c| c.id.as_str(), &order);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn reorder_moves_to_the_drop_target() {
        let ids = s(&["a", "b", "c", "d"]);
        // Down: after the target; up: before it.
        assert_eq!(move_to(&ids, "a", "c"), s(&["b", "c", "a", "d"]));
        assert_eq!(move_to(&ids, "d", "b"), s(&["a", "d", "b", "c"]));
        assert_eq!(move_to(&ids, "b", "b"), ids);
        assert_eq!(move_to(&ids, "x", "b"), ids);
    }

    #[test]
    fn reorder_persistence_round_trips_and_applies() {
        let order = s(&["c", "a", "b"]);
        assert_eq!(decode(&encode(&order)), order);
        assert_eq!(decode("\n a \n\nb\n"), s(&["a", "b"]));
        // Unknown items (new ones) first, then the saved order.
        let mut items = s(&["a", "b", "new", "c"]);
        apply_order(&mut items, |i| i.as_str(), &order);
        assert_eq!(items, s(&["new", "c", "a", "b"]));
        // Nothing saved: untouched.
        let mut items = s(&["b", "a"]);
        apply_order(&mut items, |i| i.as_str(), &[]);
        assert_eq!(items, s(&["b", "a"]));
    }

    #[test]
    fn reorder_within_a_group_keeps_the_others_in_place() {
        // (group, id): only group 1 is reordered, in its own slots.
        let mut items = vec![(1, "a"), (2, "x"), (1, "b"), (2, "y"), (1, "c")];
        let saved = s(&["c", "a", "b"]);
        apply_order_within(&mut items, |i| i.0 == 1, |i| i.1, &saved);
        assert_eq!(items, vec![(1, "c"), (2, "x"), (1, "a"), (2, "y"), (1, "b")]);
    }
}
