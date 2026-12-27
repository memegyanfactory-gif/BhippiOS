//! Bhippi's code editor: a rope buffer with multi-cursor editing and undo,
//! tree-sitter highlighting, find / replace, find in files, build task
//! detection, compiler output parsing, and the GPUI view that draws it.

pub mod buffer;
pub mod colors;
pub mod disk;
pub mod find;
pub mod fuzzy;
pub mod highlight;
pub mod keys;
pub mod lang;
pub mod layout;
pub mod more_menu;
pub mod movement;
pub mod panel;
pub mod problems;
pub mod settings;
pub mod tasks;
pub mod textfile;
pub mod view;

pub use buffer::{Buffer, Selection, Snippet};
pub use lang::Lang;
pub use more_menu::MoreMenu;
pub use panel::{AgentWork, EditorPanel, PanelEvent, find_lines};
pub use settings::EditorSettings;
pub use view::{AgentMark, CodeEditor, EditorEvent, LineLook, LineMark};
