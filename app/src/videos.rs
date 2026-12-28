//! The video tools of the chats (`docs/video-plan.md` §13.10): whose videos a
//! chat works on, who it is at a timeline, and what it may use there.

use std::path::PathBuf;
use std::sync::Arc;

use bhippi_core::ChatHub;
use bhippi_mcp::ChatOps;
use bhippi_protocol::PermissionMode;
use bhippi_video_tools::{Place, VideoTools};
use bhippi_video_ui::agents::{self, Videos};

/// Where the videos of a chat are that belongs to no project.
const LOOSE: &str = "My videos";

/// The tools, over the chats of the app. A chat that was sent out works on
/// the videos of the one that leads it, so that all of them meet at one
/// timeline. What it makes in a folder of its own comes along.
pub fn tools(
    hub: ChatHub,
    ops: Arc<dyn ChatOps>,
    projects_root: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    videos: Arc<dyn Videos>,
) -> VideoTools {
    let home = {
        let (hub, ops) = (hub.clone(), ops.clone());
        Arc::new(move |chat: &str| {
            let lead = hub.leading_chat(chat);
            match ops.is_orchestrator(&lead) {
                true => Some(projects_root().join(LOOSE)),
                false => ops.chat_folder(&lead),
            }
        })
    };
    let place = {
        let (hub, ops, home) = (hub.clone(), ops.clone(), home.clone());
        Arc::new(move |chat: &str| {
            let mode = hub.chat(chat).ok()?.mode;
            let lead = hub.leading_chat(chat);
            // What the user gave to the chat that leads is there for all.
            let mut attached = ops.video_attachments(chat);
            if lead != chat {
                attached.extend(ops.video_attachments(&lead));
            }
            Some(Place {
                folder: home(chat)?,
                attached,
                open: mode == PermissionMode::FullAuto,
                look_only: mode == PermissionMode::Plan,
            })
        })
    };
    let (names, sees) = (hub.clone(), hub);
    VideoTools::new(videos, agents::glances(), place)
        .with_home(home)
        .with_own(Arc::new(move |chat: &str| ops.chat_folder(chat)))
        .with_vision(Arc::new(move |chat: &str| sees.chat_has_vision(chat)))
        .with_who(Arc::new(move |chat: &str, name: &str| {
            agents::who(chat, &names.leading_chat(chat), name)
        }))
}
