//! Design tokens, components and chat views built on GPUI.
//!
//! - [`theme`]: colors and fonts.
//! - [`icons`]: thin line icons and the asset source that serves them.
//! - [`activity`]: groups consecutive tool calls into one summary line (pure Rust).
//! - [`steps`]: the human label of each step (tool call) of a turn (pure Rust).
//! - [`transcript`]: folds the agent event stream into renderable items (pure Rust).
//! - [`markdown`]: markdown parsing (pure) and rendering to GPUI elements.
//! - [`text_input`]: a multi-line composer input.
//! - [`composer`]: the composer's provider/model picker types and selection logic (pure).
//! - [`chat_view`]: the chat column: header, transcript, composer.
//! - [`dialog`]: the shared look of modal dialogs.
//! - [`empty`]: the shared empty state of panes.
//! - [`status`]: status dots (the breathing working dot) shared by every view.
//! - [`graph`]: the commit-graph lines between chats and their sub-chats.
//! - [`avatars`]: the 50 built-in project avatars and user pictures.
//! - [`marking`]: the radial menu under the right mouse button (as in Maya).
//! - [`scrollbar`]: thin overlay scrollbars for scroll containers.
//! - [`kit`]: the shared components (cards, rows, toggles, segmented
//!   controls, chips, buttons, popovers, tooltips, dots, connector lines).

pub mod activity;
pub mod avatars;
pub mod chat_view;
pub mod code_text;
pub mod composer;
pub mod dialog;
pub mod dictation;
pub mod dock_drag;
pub mod empty;
pub mod file_cards;
pub mod focus;
pub mod folder_art;
pub mod glide;
pub mod graph;
pub mod hover;
pub mod icons;
pub mod image_load;
pub mod image_viewer;
pub mod images;
pub mod kit;
mod layer;
pub use layer::{Layer, layer};
pub mod limits;
pub mod logos;
pub mod markdown;
pub mod marking;
pub mod motion;
pub mod outside;
pub mod pet_marks;
pub mod pixels;
pub mod render_stats;
pub mod room;
pub mod save_as;
pub mod scrollbar;
pub mod slash;
pub mod spell;
pub mod status;
pub mod steps;
pub mod suggest;
pub mod syntax;
pub mod text_input;
pub mod theme;
pub mod transcript;
pub mod videos;

pub use chat_view::{
    ActionsDemo, ChatDemo, ChatRequest, ChatView, ChatViewEvent, CodeChange, CodeEffect, QpShot,
    RewindChoice, RewindReport,
};
pub use composer::{
    ComposerChoice, ProviderAccount, ProviderOption, ProviderStatus, TileUsage, favorite_key,
};
pub use limits::ChatLimits;
pub use text_input::{TextInput, TextInputEvent};
pub use transcript::{Transcript, TranscriptItem};

/// Registers the key bindings for every component in this crate.
pub fn init(cx: &mut gpui::App) {
    markdown::select::init(cx);
    bind_keys(cx, chat_view::STOP_KEY, chat_view::DICTATE_KEY);
}

/// Binds every key of this crate's views, with `stop` (Esc by default)
/// stopping a running agent and `dictate` (Ctrl+M) dictating into the
/// focused composer. Called again after the keymap is cleared (rebinding
/// shortcuts).
pub fn bind_keys(cx: &mut gpui::App, stop: &str, dictate: &str) {
    text_input::init(cx);
    chat_view::bind_keys(cx, stop, dictate);
    focus::init(cx);
    // After the focus keys: Tab in a busy composer steers before it moves focus.
    chat_view::bind_late_keys(cx);
}
