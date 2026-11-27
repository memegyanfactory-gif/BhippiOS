//! Bhippi's code editor: a rope buffer with multi-cursor editing and undo,
//! tree-sitter highlighting, find / replace, find in files, build task
//! detection, compiler output parsing, and the GPUI view that draws it.

pub mod buffer;
pub mod colors;
pub mod find;
pub mod fuzzy;
pub mod highlight;
pub mod keys;
pub mod lang;
pub mod layout;
pub mod movement;
pub mod panel;
pub mod problems;
pub mod tasks;
pub mod textfile;
pub mod view;

pub use buffer::{Buffer, Selection};
pub use lang::Lang;
pub use panel::{EditorPanel, PanelEvent};
pub use view::{CodeEditor, EditorEvent};
