//! Types shared by the core runtime, the adapters and the UI.
//!
//! The UI never sees CLI-specific shapes: every adapter translates its CLI's
//! output into [`AgentEvent`], and the UI is a projection of that stream.

mod adapter;
pub mod background;
mod commands;
pub mod editor_context;
mod effort;
mod events;
mod hands;
mod harness;
mod limits;
mod media;
mod planets;
pub mod playbook;
pub mod qp;
mod records;
mod relay;
mod rewind;
pub mod spoken;
pub mod stopwatch;
pub mod widgets;

pub use adapter::*;
pub use commands::*;
pub use effort::*;
pub use events::*;
pub use hands::*;
pub use harness::*;
pub use limits::*;
pub use media::*;
pub use planets::*;
pub use records::*;
pub use relay::*;
pub use rewind::*;
