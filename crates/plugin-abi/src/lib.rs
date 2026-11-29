//! Port of `packages/plugin/src/**` — the native Rust plugin authoring surface
//! and ABI. Mirrors the TS names, shapes, ordering and disposer semantics
//! wherever a native ABI allows; JSX/Effect values/npm resolution need a JS
//! host and are intentionally absent.

pub mod abi;
pub mod context;
pub mod domains;
pub mod error;
pub mod hooks;
pub mod host;
pub mod plugin;
pub mod registration;
pub mod runtime;
pub mod tool;

pub use context::{Context, ExperimentalContext};
pub use domains::PluginInfo;
pub use error::Error;
pub use host::{Activation, Host};
pub use plugin::{define, Definition, DefinedPlugin, Plugin, SetupFn, SetupFuture};
pub use registration::{block_on, Cleanup, Registration};
pub use runtime::{Manifest, Module, ModuleRegistry, RuntimeInfo, SourceCache};
pub use tool::{
    ExecuteAfter, ExecuteBefore, ExecuteStatus, Progress, Registry, Signal, Tool, ToolContext,
    ToolHooks, ToolInfo, ToolOptions, ToolResult,
};
