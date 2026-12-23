//! The chat the Orchestrator is on (the owner's mix, docs/ui-mix-plan.md
//! M6): while the Orchestrator reads, messages or otherwise acts on a chat,
//! that chat's tile and its project's icon in the bar are lit softly, so the
//! owner sees what it is talking about. It goes when the Orchestrator moves
//! to something else or its turn ends.

use std::path::Path;

use bhippi_protocol::{AgentEvent, ChatStatus};
use gpui::{Context, Rgba};

use super::Workspace;
use bhippi_ui::theme::{Theme, mix};

/// The chat a tool call names: the `chat` argument of the Orchestrator's
/// chat tools (`chat_send`, `chat_status`, `chat_result`, ...), a name or an id.
pub(super) fn chat_argument(input: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(input?).ok()?;
    let name = value.get("chat")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The border of a tile or icon the Orchestrator is on.
pub(super) fn named_border(theme: &Theme) -> Rgba {
    mix(theme.window_border, theme.accent_green, 0.55)
}

impl Workspace {
    /// Whether the Orchestrator is on this chat right now.
    pub(super) fn is_named(&self, chat_id: &str) -> bool {
        self.named.as_deref() == Some(chat_id)
    }

    /// Whether the Orchestrator is on a chat of this project.
    pub(super) fn names_project(&self, project_id: &str) -> bool {
        self.named
            .as_ref()
            .is_some_and(|id| self.chats.iter().any(|c| c.id == *id && c.project_id == project_id))
    }

    /// The smoke run's `mix-named` screen: the Orchestrator on the chat in
    /// the second pane.
    pub fn demo_named(&mut self, cx: &mut Context<Self>) {
        self.named = self.panes.get(1).or(self.panes.first()).map(|p| p.chat_id.clone());
        cx.notify();
    }

    fn is_orchestrator_chat(&self, chat_id: &str) -> bool {
        let hub = self.hub();
        hub.chat(chat_id)
            .and_then(|chat| hub.project(&chat.project_id))
            .is_ok_and(|project| Path::new(&project.path) == self.orchestrator_dir())
    }

    /// Follows the Orchestrator's tool calls and turn ends. True when the
    /// lit chat changed.
    pub(super) fn observe_named(&mut self, chat_id: &str, event: &AgentEvent) -> bool {
        let next = match event {
            AgentEvent::ToolStart { input, .. } => {
                if !self.is_orchestrator_chat(chat_id) {
                    return false;
                }
                chat_argument(input.as_deref()).and_then(|name| {
                    self.hub().overview(None).resolve(&name).ok().map(|c| c.id.clone())
                })
            }
            AgentEvent::Status { status } if *status != ChatStatus::Running => {
                if self.named.is_none() || !self.is_orchestrator_chat(chat_id) {
                    return false;
                }
                None
            }
            _ => return false,
        };
        let changed = self.named != next;
        self.named = next;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::chat_argument;

    #[test]
    fn a_tool_call_names_a_chat_by_its_chat_argument() {
        assert_eq!(
            chat_argument(Some(r#"{"chat":"Uranus","text":"go on"}"#)).as_deref(),
            Some("Uranus")
        );
        assert_eq!(chat_argument(Some(r#"{"chat":"  "}"#)), None);
        assert_eq!(chat_argument(Some(r#"{"project":"Manga VOX"}"#)), None);
        assert_eq!(chat_argument(Some("ls -la")), None);
        assert_eq!(chat_argument(None), None);
    }
}
