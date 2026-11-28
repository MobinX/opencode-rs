//! Port of `packages/ai/src/**` — provider and model layer.

pub mod dynamic;
pub mod error;
pub mod model;
pub mod provider;
pub mod semantics;

pub use error::Error;
pub use model::{ChatMessage, ModelInfo, Request, ToolDefinition};
pub use provider::{Event, Provider};
