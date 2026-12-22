//! The chat's live widget tools (docs/chat-widgets-plan.md): `chat_timer`,
//! `chat_table` and `chat_checklist`. Each acts on the caller's own chat
//! only; the card in the chat updates as the tool answers.

use bhippi_core::ChatHub;
use bhippi_protocol::widgets::{Widget, WidgetCommand};
use serde_json::{Value, json};

use crate::rpc::tool_def as tool;

/// The names [`call`] answers.
pub const NAMES: [&str; 3] = ["chat_timer", "chat_table", "chat_checklist"];

pub fn defs() -> Vec<Value> {
    let id = json!({"type":"string","description":"Which widget (a-z 0-9 - _). Default: the tool's own name, e.g. `timer`. Use another id for a second one."});
    let title = json!({"type":"string","description":"Short heading shown on the card."});
    vec![
        tool(
            "chat_timer",
            "A live stopwatch card in this chat with Start, Stop, Reset and Lap buttons the user can press. \
             Use it when the user asks for a timer or stopwatch, and to pause, resume, reset or read it later \
             (\"pause my timer\" is `stop`). `start` creates the timer when needed. `exclude_lap`/`include_lap` \
             leave a lap out of the average. `list` shows every widget in this chat.",
            json!({
                "action":{"type":"string","enum":["start","stop","reset","lap","read","exclude_lap","include_lap","list"]},
                "id": id, "title": title,
                "lap":{"type":"integer","description":"Lap number from 1, for exclude_lap/include_lap."}
            }),
            &["action"],
        ),
        tool(
            "chat_table",
            "A live table card in this chat the user can sort and edit. `create` with columns and rows; \
             then add_row, edit_cell (row id + column index from 0), delete_row, sort (column, descending) or read. \
             Row ids stay the same when sorted.",
            json!({
                "action":{"type":"string","enum":["create","add_row","edit_cell","delete_row","sort","read"]},
                "id": id, "title": title,
                "columns":{"type":"array","items":{"type":"string"}},
                "rows":{"type":"array","items":{"type":"array","items":{"type":"string"}}},
                "cells":{"type":"array","items":{"type":"string"}},
                "row":{"type":"integer"}, "column":{"type":"integer"},
                "value":{"type":"string"}, "descending":{"type":"boolean"}
            }),
            &["action"],
        ),
        tool(
            "chat_checklist",
            "A live checklist card in this chat the user can tick. `create` with items; then add (text), \
             check/uncheck/remove (item id) or read.",
            json!({
                "action":{"type":"string","enum":["create","add","check","uncheck","remove","read"]},
                "id": id, "title": title,
                "items":{"type":"array","items":{"type":"string"}},
                "item":{"type":"integer"}, "text":{"type":"string"}
            }),
            &["action"],
        ),
    ]
}

fn text(args: &Value, key: &str) -> String {
    args.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

fn strings(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect()
        })
        .unwrap_or_default()
}

fn int(args: &Value, key: &str) -> Result<u64, String> {
    args.get(key).and_then(Value::as_u64).ok_or_else(|| format!("Give `{key}`."))
}

/// Runs widget tool `name` for `chat`.
pub fn call(hub: &ChatHub, chat: &str, name: &str, args: &Value) -> Result<String, String> {
    let kind = name.trim_start_matches("chat_");
    let action = text(args, "action");
    let id = Some(text(args, "id")).filter(|s| !s.is_empty()).unwrap_or_else(|| kind.to_string());
    let title = text(args, "title");
    let command = |c: WidgetCommand| hub.widget_command(chat, &id, &c, None);
    let result = match (name, action.as_str()) {
        (_, "read") => hub.widget_read(chat, &id),
        ("chat_timer", "list") => hub.widget_list(chat),
        ("chat_timer", "start") => {
            let exists = hub.with_store(|s| s.widget(chat, &id)).map_err(|e| e.to_string())?;
            if exists.is_none() {
                let title = if title.is_empty() { "Timer" } else { &title };
                hub.widget_create(chat, &id, Widget::timer(title))?;
            }
            command(WidgetCommand::Start)
        }
        ("chat_timer", "stop") => command(WidgetCommand::Stop),
        ("chat_timer", "reset") => command(WidgetCommand::Reset),
        ("chat_timer", "lap") => command(WidgetCommand::Lap),
        ("chat_timer", "exclude_lap" | "include_lap") => command(WidgetCommand::ExcludeLap {
            lap: int(args, "lap")? as usize,
            excluded: action == "exclude_lap",
        }),
        ("chat_table", "create") => {
            let rows: Vec<Vec<String>> = args
                .get("rows")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().map(|r| strings(&json!({"r": r}), "r")).collect())
                .unwrap_or_default();
            hub.widget_create(chat, &id, Widget::table(&title, &strings(args, "columns"), &rows)?)
        }
        ("chat_table", "add_row") => {
            command(WidgetCommand::AddRow { cells: strings(args, "cells") })
        }
        ("chat_table", "edit_cell") => command(WidgetCommand::EditCell {
            row: int(args, "row")? as u32,
            column: int(args, "column")? as usize,
            value: text(args, "value"),
        }),
        ("chat_table", "delete_row") => {
            command(WidgetCommand::DeleteRow { row: int(args, "row")? as u32 })
        }
        ("chat_table", "sort") => command(WidgetCommand::Sort {
            column: int(args, "column")? as usize,
            descending: args.get("descending").and_then(Value::as_bool).unwrap_or(false),
        }),
        ("chat_checklist", "create") => {
            hub.widget_create(chat, &id, Widget::checklist(&title, &strings(args, "items"))?)
        }
        ("chat_checklist", "add") => command(WidgetCommand::AddItem { text: text(args, "text") }),
        ("chat_checklist", "check" | "uncheck") => command(WidgetCommand::SetDone {
            item: int(args, "item")? as u32,
            done: action == "check",
        }),
        ("chat_checklist", "remove") => {
            command(WidgetCommand::RemoveItem { item: int(args, "item")? as u32 })
        }
        _ => Err(format!("{name} has no action `{action}`.")),
    }?;
    Ok(result.to_string())
}
