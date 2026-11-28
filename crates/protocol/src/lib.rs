//! Port of `packages/protocol/src/**`: the wire contract between client and server.

pub mod api;
pub mod client;
pub mod errors;
pub mod groups;
pub mod json;
pub mod query;
pub mod transport;
pub mod types;

pub use api::{makeDefaultApi, Api, Route};
pub use client::{Client, ClientApi};
pub use errors::Error;
