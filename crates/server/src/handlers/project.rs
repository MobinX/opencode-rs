//! Port of `packages/server/src/handlers/project.ts`.
use crate::store::Shared;
use opencode_core::project;
use serde_json::{json, Value};

fn project_values(store: &crate::store::Store) -> Vec<Value> {
    let root = store
        .workspace
        .as_ref()
        .map(|workspace| workspace.root.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let root_str = root.to_string_lossy().to_string();
    let id = project::resolve(&root);
    let vcs = if root.join(".git").exists() { json!("git") } else { Value::Null };
    vec![json!({
        "id": id,
        "worktree": root_str,
        "canonical": root_str,
        "name": root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        "vcs": vcs,
        "time": { "created": opencode_util::now_ms() as i64 },
        "sandboxes": [],
    })]
}

/// `GET /api/project` — the TS shape: `{ id, worktree, canonical, time, sandboxes, vcs? }`.
pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(project_values(&store))
}

/// `PATCH /api/project/:projectID` — update the canonical directory / name.
pub fn update(store: &Shared, id: &str, body: &Value) -> Option<Value> {
    let mut store = store.lock().expect("store lock poisoned");
    let mut projects = project_values(&store);
    let project = projects.iter_mut().find(|project| project["id"] == json!(id))?;
    if let Some(canonical) = body.get("canonical").and_then(Value::as_str) {
        project["canonical"] = json!(canonical);
        project["worktree"] = json!(canonical);
        if let Some(workspace) = store.workspace.as_mut() {
            workspace.root = std::path::PathBuf::from(canonical);
        }
    }
    if let Some(name) = body.get("name").and_then(Value::as_str) {
        project["name"] = json!(name);
    }
    Some(project.clone())
}

pub fn current(store: &Shared) -> Value {
    list(store)
        .as_array()
        .and_then(|projects| projects.first().cloned())
        .unwrap_or_else(|| json!({}))
}
