//! Messages from before an agent cleared the chat: hidden, not lost (the
//! user's own `/clear` deletes them). A row above
//! the conversation brings them back into view, a page at a time; the agent
//! is not told about them again.

use std::collections::HashSet;

use bhippi_protocol::AgentEvent;
use gpui::{AnyElement, Context, ListOffset, div, prelude::*, px};

use super::{ChatView, ChatViewEvent};
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::theme::{TEXT_META, Theme};
use crate::transcript::TranscriptItem;

#[derive(Debug, Default)]
pub struct Earlier {
    /// The store has messages from before the first one shown.
    pub more: bool,
    /// The user's messages on show that are from before the last `/clear`.
    pub(super) past: HashSet<String>,
    /// Where in the store what is shown starts, once a page was brought back.
    pub(super) from: Option<i64>,
}

impl Earlier {
    /// Showing the store's events from number `from` on, as `events`.
    fn page<'a>(
        events: impl DoubleEndedIterator<Item = &'a AgentEvent>,
        from: i64,
        more: bool,
    ) -> Self {
        Self { more, past: past_messages(events), from: Some(from) }
    }

    pub fn is_past(&self, message_id: &str) -> bool {
        self.past.contains(message_id)
    }
}

/// The user's messages in `events` that a later `/clear` put behind.
fn past_messages<'a>(events: impl DoubleEndedIterator<Item = &'a AgentEvent>) -> HashSet<String> {
    events
        .rev()
        .skip_while(|event| !matches!(event, AgentEvent::ConversationCleared { .. }))
        .filter_map(|event| match event {
            AgentEvent::UserMessage { message_id, .. } => Some(message_id.clone()),
            _ => None,
        })
        .collect()
}

/// The reply being written, as far as it got: its pieces are not stored, so
/// the store's events alone would lose it. `None` when it is stored whole.
fn unfinished(items: &[TranscriptItem], stored: &[AgentEvent]) -> Option<AgentEvent> {
    let message = items.iter().rev().find_map(|item| match item {
        TranscriptItem::Assistant(message) => Some(message),
        _ => None,
    })?;
    let whole = stored.iter().rev().any(|event| {
        matches!(event, AgentEvent::MessageDone { message_id, .. }
            if *message_id == message.message_id)
    });
    (!message.done && !whole && !message.text.is_empty()).then(|| AgentEvent::MessageDelta {
        message_id: message.message_id.clone(),
        text: message.text.clone(),
    })
}

impl ChatView {
    /// While messages from before the last `/clear` are on show: the event
    /// (its number in the store) they start at. The next page goes before it.
    pub fn earlier_from(&self) -> Option<i64> {
        self.earlier.from
    }

    /// The host's answer to [`ChatViewEvent::ShowEarlier`]: the chat's events
    /// from number `from` up to now. `more`: there are still older ones. What
    /// was on screen stays where it was; queued messages stay queued.
    pub fn show_earlier(
        &mut self,
        events: Vec<(AgentEvent, i64)>,
        from: i64,
        more: bool,
        cx: &mut Context<Self>,
    ) {
        let events: Vec<_> = events.into_iter().map(|(event, at)| (event, Some(at))).collect();
        let mut events = bhippi_protocol::visible_by(events, |(event, _)| event);
        let shown = self.transcript.len();
        self.earlier = Earlier::page(events.iter().map(|(event, _)| event), from, more);
        if self.busy() {
            let stored: Vec<_> = events.iter().map(|(event, _)| event.clone()).collect();
            events.extend(unfinished(self.transcript.items(), &stored).map(|e| (e, None)));
        }
        self.fill(events, cx);
        // The list now starts further back: stay at the message that was first.
        let added = self.transcript.len().saturating_sub(shown);
        if shown > 0
            && added > 0
            && let Some(&item_ix) = self.item_rows.get(added)
        {
            self.following = false;
            self.list_state.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) });
        }
    }

    /// "Show earlier messages", centred on a hairline.
    pub(super) fn render_earlier(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hover = theme.bg_hover;
        let line = || div().flex_1().h(px(1.)).bg(theme.border);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .w_full()
            .px(px(12.))
            .child(line())
            .child(
                div()
                    .id("show-earlier")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .h(px(26.))
                    .px(px(10.))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_raised)
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(tooltip(
                        "Messages from before this chat was cleared. The agent does not see them.",
                    ))
                    .child(icon(Icon::ChevronUp).size(px(12.)).text_color(theme.text_muted))
                    .child("Show earlier messages")
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(ChatViewEvent::ShowEarlier);
                    })),
            )
            .child(line())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str) -> AgentEvent {
        AgentEvent::UserMessage { message_id: id.into(), text: id.into(), files: Vec::new() }
    }

    #[test]
    fn only_messages_before_the_last_clear_are_past() {
        let cleared = AgentEvent::ConversationCleared { erased: false };
        let log = [user("a"), cleared.clone(), user("b"), cleared, user("c")];
        let earlier = Earlier { past: past_messages(log.iter()), ..Default::default() };
        assert!(earlier.is_past("a") && earlier.is_past("b"));
        assert!(!earlier.is_past("c"));
        assert!(past_messages([user("a")].iter()).is_empty());
    }

    #[test]
    fn a_page_with_nothing_left_to_show_still_moves_the_start_back() {
        // Everything on the page was taken back by a rewind.
        let page =
            Earlier::page([AgentEvent::ConversationCleared { erased: false }].iter(), 40, true);
        assert!(page.past.is_empty());
        assert_eq!((page.from, page.more), (Some(40), true));
        assert_eq!(Earlier::default().from, None);
    }

    #[test]
    fn the_reply_being_written_survives_showing_earlier_messages() {
        let delta =
            |text: &str| AgentEvent::MessageDelta { message_id: "m".into(), text: text.into() };
        let done = AgentEvent::MessageDone { message_id: "m".into(), text: "Hello".into() };
        let live = [user("u"), delta("Hel"), delta("lo")];
        let items = crate::transcript::Transcript::from_events(live.iter());
        assert_eq!(unfinished(items.items(), &[user("u")]), Some(delta("Hello")));
        assert_eq!(unfinished(items.items(), &[user("u"), done]), None);
    }
}
