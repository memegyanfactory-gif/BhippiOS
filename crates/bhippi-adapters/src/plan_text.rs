//! A task list written as text, for agents without a task-list tool.
//!
//! Claude Code keeps its list with a tool, so the app shows it in the Tasks
//! card and nothing of it in the chat. Agents that have no such tool (or do
//! not use it) are told to write the list as text instead:
//!
//! ```text
//! Plan:
//! [x] Write index.html
//! [>] Write style.css
//! [ ] Check it works
//! ```
//!
//! This module reads that text into the same list, and takes it out of what
//! the chat shows, so every agent's tasks look the way Claude's do.

use bhippi_protocol::{PlanItem, PlanItemStatus};

/// What agents that talk through a prompt are told about task lists.
pub(crate) const GUIDE: &str = "Work of more than one step must have a task list the user can watch. Send it before your first tool call and update it every time a step starts or ends, until every step is done. If you have a task-list tool (todowrite, update_plan, TodoWrite, a plan tool), use that. If you have no such tool, you must write the list as text in your message, exactly like this: a line holding only Plan: and then one short step per line, each starting with [ ] (waiting), [>] (the one in progress) or [x] (done). Write the whole list again in the same form whenever a step changes, and once more with every step [x] when you finish. The app moves this text into its Tasks card, so do not describe the list in other words. A simple question needs no list.";

const MARKS: [&str; 4] = ["[ ]", "[x]", "[X]", "[>]"];

/// The byte range of the last plan block in `text`: its `Plan:` line and the
/// step lines after it.
fn block(text: &str) -> Option<std::ops::Range<usize>> {
    let mut start = None;
    let mut at = 0;
    let mut lines = Vec::new();
    for line in text.split_inclusive('\n') {
        lines.push((at, line));
        if line.trim_start().starts_with("Plan:") {
            start = Some(lines.len() - 1);
        }
        at += line.len();
    }
    let first = start?;
    let mut end = lines[first].0 + lines[first].1.len();
    for (at, line) in &lines[first + 1..] {
        let step = line.trim().trim_start_matches("- ").trim_start_matches("* ");
        if step.is_empty() {
            continue;
        }
        if !MARKS.iter().any(|m| step.starts_with(m)) {
            break;
        }
        end = at + line.len();
    }
    Some(lines[first].0..end)
}

/// The task list written in `text`, if it holds one: the last `Plan:` line
/// and the steps on it or under it. `None` when there is no list or it is
/// not a sound one (a step without words, two steps in progress).
pub(crate) fn parse(text: &str) -> Option<Vec<PlanItem>> {
    use PlanItemStatus::{Completed, InProgress, Pending};
    let range = block(text)?;
    let body = text[range].trim_start();
    let body = body.strip_prefix("Plan:")?;
    let mut active = false;
    let mut items = Vec::new();
    let mut rest = body.trim_start().trim_start_matches("- ").trim_start_matches("* ").trim_start();
    while !rest.is_empty() {
        let mark = MARKS.iter().find(|m| rest.starts_with(**m))?;
        rest = &rest[mark.len()..];
        let next = MARKS.iter().filter_map(|m| rest.find(m)).min().unwrap_or(rest.len());
        let step = rest[..next].trim().trim_end_matches(['-', '*']).trim();
        rest = rest[next..].trim_start();
        let status = match *mark {
            "[ ]" => Pending,
            "[x]" | "[X]" => Completed,
            _ if !active => {
                active = true;
                InProgress
            }
            _ => return None,
        };
        if step.is_empty() {
            return None;
        }
        items.push(PlanItem { content: step.into(), status, active_form: None });
    }
    (!items.is_empty()).then_some(items)
}

/// The task list in a call of an agent's own task-list tool, read from the
/// tool's name and input. Agents name these differently (Antigravity's
/// `update_steps` with `steps: [{title, status}]`, `todowrite` with
/// `todos: [{content, status}]`, `update_plan` with `plan: [{step, status}]`);
/// shown as ordinary tool calls they were noise in the chat while the Tasks
/// card stayed empty. `None` for any other tool.
pub(crate) fn from_tool(title: &str, input: &serde_json::Value) -> Option<Vec<PlanItem>> {
    use PlanItemStatus::{Completed, InProgress, Pending};
    let name = title.to_ascii_lowercase();
    let named = ["step", "todo", "plan", "task"].iter().any(|word| name.contains(word));
    if !named {
        return None;
    }
    let rows = ["steps", "todos", "plan", "tasks", "items", "entries"]
        .iter()
        .find_map(|key| input.get(key)?.as_array())?;
    let items: Vec<PlanItem> = rows
        .iter()
        .map(|row| {
            let text = ["title", "content", "step", "text", "description", "name"]
                .iter()
                .find_map(|key| row.get(key)?.as_str())?
                .trim();
            let status = match row.get("status").and_then(serde_json::Value::as_str)? {
                "in_progress" | "in-progress" | "active" | "running" | "doing" => InProgress,
                "done" | "completed" | "complete" | "finished" => Completed,
                "pending" | "todo" | "waiting" | "not_started" => Pending,
                _ => return None,
            };
            (!text.is_empty()).then(|| PlanItem { content: text.into(), status, active_form: None })
        })
        .collect::<Option<_>>()?;
    (!items.is_empty()).then_some(items)
}

/// The list as it should stand when the agent ended its turn normally: an
/// agent often forgets the last update, leaving its final step "in
/// progress" for ever. With nothing waiting, that step is done. `None` when
/// the list is already settled, or steps are still waiting (then it really
/// did stop early and the list says so).
pub(crate) fn settled(items: &[PlanItem]) -> Option<Vec<PlanItem>> {
    use PlanItemStatus::{Completed, InProgress, Pending};
    let open = items.iter().any(|i| i.status == InProgress);
    if !open || items.iter().any(|i| i.status == Pending) {
        return None;
    }
    Some(
        items
            .iter()
            .cloned()
            .map(|mut item| {
                if item.status == InProgress {
                    item.status = Completed;
                }
                item
            })
            .collect(),
    )
}

/// `text` as the chat shows it once the message is whole: without its task
/// list, when [`parse`] reads one from it.
pub(crate) fn without_plan(text: &str) -> String {
    let Some(range) = block(text).filter(|_| parse(text).is_some()) else {
        return text.to_string();
    };
    let (before, after) = (text[..range.start].trim_end(), text[range.end..].trim_start());
    match (before.is_empty(), after.is_empty()) {
        (true, _) => after.to_string(),
        (_, true) => before.to_string(),
        _ => format!("{before}\n\n{after}"),
    }
}

/// How much of a message still arriving may be shown: everything before the
/// line that starts (or may be starting) a task list, so the list is never
/// seen as text on its way to the Tasks card.
pub(crate) fn shown_while_streaming(text: &str) -> &str {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = line.trim_start();
        let whole = line.ends_with('\n');
        // A finished line that opens a list, or the unfinished last line while
        // it could still become one ("Pl", "Plan").
        if start.starts_with("Plan:") || (!whole && !start.is_empty() && "Plan:".starts_with(start))
        {
            return text[..at].trim_end();
        }
        at += line.len();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(content: &str, status: PlanItemStatus) -> PlanItem {
        PlanItem { content: content.into(), status, active_form: None }
    }

    #[test]
    fn a_list_is_read_from_lines_or_from_the_plan_line_itself() {
        use PlanItemStatus::{Completed, InProgress, Pending};
        assert_eq!(
            parse("Plan:\n[x] Write the page\n[>] Style it\n[ ] Check it"),
            Some(vec![
                step("Write the page", Completed),
                step("Style it", InProgress),
                step("Check it", Pending)
            ])
        );
        assert_eq!(
            parse("I'll continue.\n\nPlan: [>] Inspect repo [ ] Finish the batch"),
            Some(vec![step("Inspect repo", InProgress), step("Finish the batch", Pending)])
        );
        assert_eq!(
            parse("Intro.\nPlan:\n- [x] A\n- [>] B\n\nDone soon."),
            Some(vec![step("A", Completed), step("B", InProgress)])
        );
        // Two steps in progress, a step without words, no list at all.
        assert_eq!(parse("Plan:\n[>] A\n[>] B"), None);
        assert_eq!(parse("Plan:\n[ ]"), None);
        assert_eq!(parse("No plan here [ ] x"), None);
    }

    #[test]
    fn the_last_step_is_done_when_the_turn_ends_with_nothing_waiting() {
        use PlanItemStatus::{Completed, InProgress, Pending};
        assert_eq!(
            settled(&[step("A", Completed), step("B", InProgress)]),
            Some(vec![step("A", Completed), step("B", Completed)])
        );
        // Steps still waiting: it stopped early, the list stays as it is.
        assert_eq!(settled(&[step("A", InProgress), step("B", Pending)]), None);
        assert_eq!(settled(&[step("A", Completed)]), None);
    }

    #[test]
    fn an_agents_own_task_tool_fills_the_list() {
        use PlanItemStatus::{Completed, InProgress, Pending};
        // Antigravity, as captured from a real run on 2026-12-15.
        let input = serde_json::json!({"steps": [
            {"status": "done", "title": "Check workspace and peer chats"},
            {"status": "in_progress", "title": "Create index.html, style.css, and app.js"},
            {"status": "pending", "title": "Verify files and functionality"}
        ]});
        assert_eq!(
            from_tool("Run update_steps", &input),
            Some(vec![
                step("Check workspace and peer chats", Completed),
                step("Create index.html, style.css, and app.js", InProgress),
                step("Verify files and functionality", Pending)
            ])
        );
        let todos = serde_json::json!({"todos": [{"content": "Write it", "status": "completed"}]});
        assert_eq!(from_tool("todowrite", &todos), Some(vec![step("Write it", Completed)]));
        // Another tool that happens to carry a list, and a list with a
        // status this does not know: left alone.
        assert_eq!(from_tool("Run shell", &input), None);
        let odd = serde_json::json!({"steps": [{"title": "A", "status": "blocked"}]});
        assert_eq!(from_tool("update_steps", &odd), None);
    }

    #[test]
    fn the_list_is_taken_out_of_what_the_chat_shows() {
        assert_eq!(without_plan("Plan: [>] Build the page [ ] Verify"), "");
        assert_eq!(
            without_plan("I'll check the folder first.\n\nPlan:\n[>] Build\n[ ] Verify\n"),
            "I'll check the folder first."
        );
        assert_eq!(
            without_plan("Starting.\nPlan:\n- [x] A\n- [>] B\n\nDone soon."),
            "Starting.\n\nDone soon."
        );
        // Text that only mentions a plan stays as it is.
        let plain = "Plan: we should talk about it.";
        assert_eq!(without_plan(plain), plain);
    }

    #[test]
    fn a_list_never_shows_while_it_streams_in() {
        assert_eq!(shown_while_streaming("Checking the folder"), "Checking the folder");
        // The last line may be becoming "Plan:": held back until it is known.
        assert_eq!(shown_while_streaming("Checking.\n\nPl"), "Checking.");
        assert_eq!(shown_while_streaming("Checking.\n\nPlan: [>] Build"), "Checking.");
        assert_eq!(shown_while_streaming("Plan:\n[>] Build\n[ ] Verify"), "");
        // A line that merely starts with P is shown as soon as it differs.
        assert_eq!(shown_while_streaming("Checking.\nPlease wait"), "Checking.\nPlease wait");
    }
}
