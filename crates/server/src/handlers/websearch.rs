//! Port of `packages/server/src/handlers/websearch.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn search(_store: &Shared, query: &str) -> Value { json!({ "query": query, "results": [] }) }
