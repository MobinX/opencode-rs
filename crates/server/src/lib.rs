//! Port of `packages/server/src/**` — in-process Rust HTTP server.

pub mod api;
pub mod auth;
pub mod wire;
pub mod handlers;
pub mod store;
pub mod ws;

pub use api::Server;
