//! Port of `packages/core/src/mcp/**` — MCP client, server and tool bridge.

pub mod bridge;
pub mod client;
pub mod protocol;
pub mod sse;
pub mod server;

pub use client::Client;
pub use server::Server;
