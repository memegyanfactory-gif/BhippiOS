//! Settings › Providers › Keeping turns going (docs/harness-plan.md H1):
//! retries of temporary errors, the quiet-turn check, the longest a turn may
//! run, and the agent a turn falls back to when every account is used up.

use bhippi_core::robust;
use gpui::{AnyElement, Context};

use super::Shell;
use super::settings::{choices, note_row, section, setting_block, setting_row};

impl Shell {
    pub(super) fn render_turn_robustness(&self, cx: &mut Context<Self>) -> AnyElement {
        let limits =
            robust::limits(&self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        let secs = |d: Option<std::time::Duration>| d.map_or(0, |d| d.as_secs());
        let watchdog = secs(limits.watchdog);
        let turn_limit = secs(limits.turn_limit);
        // The fallback: one agent (the setting takes a list; the first that
        // can run the turn is used).
        let fallback = self.setting(robust::FALLBACK_SETTING).unwrap_or_default();
        let first = robust::parse_fallbacks(&fallback).into_iter().next().map(|f| f.agent_id);
        let agents: Vec<(String, String)> = self
            .workspace
            .read(cx)
            .agents()
            .iter()
            .filter(|a| a.install.is_some())
            .map(|a| (a.id.clone(), a.display_name.clone()))
            .collect();
        let picked = first.as_ref().and_then(|id| agents.iter().position(|(a, _)| a == id));
        let picked = picked.map_or(0, |ix| ix + 1);
        let options: Vec<(usize, String)> = std::iter::once((0, "Off".to_string()))
            .chain(agents.iter().enumerate().map(|(ix, (_, name))| (ix + 1, name.clone())))
            .collect();
        section(
            "Keeping turns going",
            [
                note_row(
                    "Bhippi keeps a turn going by itself when something passes on its own, and \
                     says so in the chat with a quiet line.",
                ),
                setting_row(
                    "Retry temporary errors",
                    "When the agent's server is overloaded or the network drops, the turn is \
                     sent again after a short wait (2 s, then 8 s, then 32 s).",
                    choices(
                        "harness-retry",
                        [0u32, 1, 2, 3, 5]
                            .map(|n| (n, if n == 0 { "Off".to_string() } else { format!("{n}×") })),
                        limits.retry_max,
                        cx,
                        |this, n, cx| {
                            this.save_setting(robust::RETRY_MAX_SETTING, &n.to_string());
                            cx.notify();
                        },
                    ),
                ),
                setting_row(
                    "Quiet turn check",
                    "A turn that says nothing for this long (while no command or tool runs) \
                     gets a card with Stop and Resend.",
                    choices(
                        "harness-watchdog",
                        [
                            (0u64, "Off"),
                            (120, "2 min"),
                            (300, "5 min"),
                            (600, "10 min"),
                            (1800, "30 min"),
                        ]
                        .map(|(s, l)| (s, l.to_string())),
                        watchdog,
                        cx,
                        |this, s, cx| {
                            this.save_setting(robust::WATCHDOG_SETTING, &s.to_string());
                            cx.notify();
                        },
                    ),
                ),
                setting_row(
                    "Longest turn",
                    "A turn still running after this long is stopped.",
                    choices(
                        "harness-turn-limit",
                        [
                            (0u64, "No limit"),
                            (1800, "30 min"),
                            (3600, "1 h"),
                            (7200, "2 h"),
                            (14400, "4 h"),
                        ]
                        .map(|(s, l)| (s, l.to_string())),
                        turn_limit,
                        cx,
                        |this, s, cx| {
                            this.save_setting(robust::TURN_LIMIT_SETTING, &s.to_string());
                            cx.notify();
                        },
                    ),
                ),
                setting_block(
                    "Fallback agent",
                    "When every account of a chat's agent is used up, the turn continues on \
                     this agent with a summary of the conversation. Off by default.",
                    choices("harness-fallback", options, picked, cx, move |this, ix, cx| {
                        let value = match ix {
                            0 => String::new(),
                            n => agents.get(n - 1).map(|(id, _)| id.clone()).unwrap_or_default(),
                        };
                        this.save_setting(robust::FALLBACK_SETTING, &value);
                        cx.notify();
                    }),
                ),
            ],
        )
    }
}
