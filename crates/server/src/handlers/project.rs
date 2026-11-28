//! Port of `packages/server/src/handlers/project.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let root = store
        .workspace
        .as_ref()
        .map(|workspace| workspace.root.to_string_lossy().to_string())
        .unwrap_or_default();
    json!([{ "id": "prj-main", "worktree": root, "name": "main" }])
}

pub fn current(store: &Shared) -> Value {
    let projects = list(store);
    projects.get(0).cloned().unwrap_or_else(|| json!({}))
}
