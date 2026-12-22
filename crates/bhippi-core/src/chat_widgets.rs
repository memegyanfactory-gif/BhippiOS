//! Live chat widgets (docs/chat-widgets-plan.md): the one place a widget is
//! created or changed, by the AI's tools, a card's button on the desktop or
//! a tap on the phone.
//!
//! Each change is read, applied and saved under the store lock, so two
//! changes never lose one another. Then an [`AgentEvent::Widget`] goes into
//! the chat's log: the desktop and the phone draw the card from it, and a
//! reload replays it. History replay never runs a command again.

use bhippi_protocol::AgentEvent;
use bhippi_protocol::widgets::{self, Widget, WidgetCommand};
use serde_json::{Value, json};

use crate::ChatHub;

/// A widget id: 1 to 40 of `a-z 0-9 - _`.
pub fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl ChatHub {
    /// Adds a new widget to `chat`. Fails when `id` is taken.
    pub fn widget_create(&self, chat: &str, id: &str, widget: Widget) -> Result<Value, String> {
        if !valid_id(id) {
            return Err("A widget id is 1 to 40 of a-z, 0-9, - and _.".into());
        }
        self.chat(chat).map_err(|e| e.to_string())?;
        self.with_store(|store| {
            let count = store.widgets(chat).map_err(|e| e.to_string())?.len();
            if count >= widgets::MAX_PER_CHAT {
                return Err(format!("A chat holds at most {} widgets.", widgets::MAX_PER_CHAT));
            }
            if store.widget(chat, id).map_err(|e| e.to_string())?.is_some() {
                return Err(format!("This chat already has a widget `{id}`. Change it instead."));
            }
            if !store.save_widget(chat, id, 0, &widget).map_err(|e| e.to_string())? {
                return Err(format!("This chat already has a widget `{id}`."));
            }
            Ok(())
        })?;
        Ok(self.publish(chat, id, 1, widget))
    }

    /// Applies `command` to widget `id` of `chat`. With `expected`, fails
    /// when the widget has moved past that revision (a stale button).
    pub fn widget_command(
        &self,
        chat: &str,
        id: &str,
        command: &WidgetCommand,
        expected: Option<i64>,
    ) -> Result<Value, String> {
        let now = now_ms();
        let (revision, widget) = self.with_store(|store| {
            let (revision, mut widget) = store
                .widget(chat, id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("This chat has no widget `{id}`."))?;
            if expected.is_some_and(|e| e != revision) {
                return Err::<(i64, Widget), String>(
                    "The widget changed meanwhile; it shows its newest state now.".into(),
                );
            }
            widget.apply(command, now)?;
            if !store.save_widget(chat, id, revision, &widget).map_err(|e| e.to_string())? {
                return Err("The widget changed meanwhile. Read it and try again.".into());
            }
            Ok((revision + 1, widget))
        })?;
        Ok(self.publish(chat, id, revision, widget))
    }

    /// Widget `id` of `chat`, described for the AI.
    pub fn widget_read(&self, chat: &str, id: &str) -> Result<Value, String> {
        let (revision, widget) = self
            .with_store(|store| store.widget(chat, id))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("This chat has no widget `{id}`."))?;
        Ok(describe(id, revision, &widget, now_ms()))
    }

    /// Every widget of `chat`, described for the AI.
    pub fn widget_list(&self, chat: &str) -> Result<Value, String> {
        let now = now_ms();
        let list = self.with_store(|store| store.widgets(chat)).map_err(|e| e.to_string())?;
        Ok(Value::Array(list.iter().map(|(id, rev, w)| describe(id, *rev, w, now)).collect()))
    }

    fn publish(&self, chat: &str, id: &str, revision: i64, widget: Widget) -> Value {
        let at_ms = now_ms();
        let description = describe(id, revision, &widget, at_ms);
        self.record_event(
            chat,
            AgentEvent::Widget { widget_id: id.to_string(), revision, widget, at_ms },
        );
        description
    }
}

/// What the AI reads back: the values the card shows, computed here so an
/// explanation can rest on them.
pub fn describe(id: &str, revision: i64, widget: &Widget, now: u64) -> Value {
    let mut out =
        json!({"id": id, "kind": widget.kind(), "revision": revision, "title": widget.title()});
    match widget {
        Widget::Timer(t) => {
            let elapsed = t.watch.elapsed_ms(now);
            out["running"] = t.watch.running().into();
            out["elapsed"] = widgets::clock(elapsed).into();
            out["elapsed_ms"] = elapsed.into();
            out["laps"] = t
                .watch
                .laps()
                .iter()
                .enumerate()
                .map(|(i, lap)| {
                    json!({"lap": i + 1, "time": widgets::clock(lap.duration_ms), "excluded": lap.excluded})
                })
                .collect();
            if let Some(avg) = t.watch.average_ms() {
                out["average"] = widgets::clock(avg.round() as u64).into();
            }
        }
        Widget::Table(t) => {
            out["columns"] = json!(t.columns);
            out["rows"] = t.rows.iter().map(|r| json!({"row": r.id, "cells": r.cells})).collect();
            if let Some((column, descending)) = t.sort {
                out["sorted_by"] = json!({"column": column, "descending": descending});
            }
        }
        Widget::Checklist(c) => {
            out["items"] = c
                .items
                .iter()
                .map(|i| json!({"item": i.id, "text": i.text, "done": i.done}))
                .collect();
            out["done"] = format!("{} of {}", c.done_count(), c.items.len()).into();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_short_and_plain() {
        assert!(valid_id("timer"));
        assert!(valid_id("swim-log_2"));
        assert!(!valid_id(""));
        assert!(!valid_id("Timer"));
        assert!(!valid_id("../x"));
        assert!(!valid_id(&"a".repeat(41)));
    }

    #[test]
    fn describe_gives_the_ai_the_shown_numbers() {
        let mut timer = Widget::timer("Swim");
        timer.apply(&WidgetCommand::Start, 0).unwrap();
        timer.apply(&WidgetCommand::Lap, 40_000).unwrap();
        timer.apply(&WidgetCommand::Lap, 85_000).unwrap();
        let d = describe("timer", 3, &timer, 90_000);
        assert_eq!(d["elapsed"], "01:30.0");
        assert_eq!(d["average"], "00:42.5");
        assert_eq!(d["laps"][1]["time"], "00:45.0");
        assert_eq!(d["running"], true);
    }
}
