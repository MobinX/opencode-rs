//! Port of `packages/server/src/handlers/project.ts`.
use crate::store::Shared;
use opencode_core::project;
use serde_json::{json, Value};

/// `GET /api/project` — the TS shape: `{ id, worktree, canonical, time, sandboxes, vcs? }`.
pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let root = store
        .workspace
        .as_ref()
        .map(|workspace| workspace.root.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let root_str = root.to_string_lossy().to_string();
    let id = project::resolve(&root);
    let vcs = if root.join(".git").exists() {
        json!("git")
    } else {
        Value::Null
    };
    json!([{
        "id": id,
        "worktree": root_str,
        "canonical": root_str,
        "name": root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        "vcs": vcs,
        "time": { "created": opencode_util::now_ms() as i64 },
        "sandboxes": [],
    }])
}

pub fn current(store: &Shared) -> Value {
    list(store)
        .as_array()
        .and_then(|projects| projects.first().cloned())
        .unwrap_or_else(|| json!({}))
}
