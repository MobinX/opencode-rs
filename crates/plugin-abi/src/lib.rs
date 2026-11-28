//! Port of `packages/plugin/src/effect/plugin.ts` and the Rust plugin contract.
//! Native Rust only: there is no JS host and no Luau carrier in this workspace.

pub mod abi;
pub mod host;
pub mod plugin;
pub mod tool;

pub use host::Host;
pub use plugin::Plugin;
pub use tool::{Error, Registry, Tool};
