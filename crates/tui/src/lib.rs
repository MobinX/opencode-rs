//! Port of `packages/tui/src/**` — native full-screen terminal UI.

pub mod app;
pub mod catalog;
pub mod clipboard;
pub mod commands;
pub mod edge;
pub mod event;
pub mod history;
pub mod mini;
pub mod mini_shell;
pub mod remote;
pub mod sync;
pub mod transcript;

pub use app::{App, Mode};
pub use event::{Event, EventSource, ScriptedSource, TerminalSource};
pub use history::PromptHistory;
pub use sync::{EventQueue, Snapshot, Toast, TranscriptWindow};
