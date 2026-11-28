//! Port of `packages/plugin/src/**` — native Rust plugin host and built-ins.

pub mod builtin;
pub mod native;
pub mod registry;

pub use registry::load_builtins;
