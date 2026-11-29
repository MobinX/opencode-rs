//! Port of `packages/server/src/handlers/worktree.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct WorktreeFailure {
    pub message: String,
    pub force_required: Option<bool>,
}

impl WorktreeFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            force_required: None,
        }
    }

    pub fn force(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            force_required: Some(true),
        }
    }
}

fn root(store: &Shared) -> std::path::PathBuf {
    store
        .lock()
        .expect("store lock poisoned")
        .workspace
        .as_ref()
        .map(|w| w.root.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// Discover worktrees from git and record them in the server inventory.
pub fn refresh(store: &Shared) {
    let directory = root(store);
    let output = std::process::Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(&directory)
        .output();
    let items = match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .map(|path| json!({ "directory": path, "strategy": "git" }))
            .collect::<Vec<_>>(),
        _ => vec![json!({ "directory": directory.to_string_lossy(), "strategy": "git" })],
    };
    let mut store = store.lock().expect("store lock poisoned");
    store.worktrees = items;
    let project_id = opencode_core::project::resolve(&directory);
    store.bus.publish(opencode_core::event::worktree_updated(&project_id));
    store.bus.publish(opencode_core::event::worktree_ready(json!({
        "directory": directory.to_string_lossy(),
        "strategy": "git",
    })));
}

/// `GET /api/worktree?projectID=...` — TS `Worktree.List`: raw array of
/// `{ directory, strategy? }` (no `{ data }` wrapper).
pub fn list(store: &Shared) -> Value {
    {
        let store = store.lock().expect("store lock poisoned");
        if !store.worktrees.is_empty() {
            return json!(store.worktrees);
        }
    }
    refresh(store);
    store
        .lock()
        .expect("store lock poisoned")
        .worktrees
        .clone()
        .into()
}

/// `POST /api/worktree` — create a git worktree. Returns `Worktree.Info`.
pub fn create(store: &Shared, input: &Value) -> Result<Value, WorktreeFailure> {
    let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
    if name.is_empty() {
        return Err(WorktreeFailure::new("Worktree name is required"));
    }
    let directory = root(store);
    let parent = input
        .get("directory")
        .and_then(Value::as_str)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| directory.join(".opencode").join("worktrees"));
    let target = parent.join(name);
    if target.exists() {
        return Err(WorktreeFailure::new(format!(
            "Worktree destination already exists: {}",
            target.display()
        )));
    }
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let branch = input
        .get("branch")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("opencode/{name}"));
    let source = input
        .get("from")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| "HEAD".to_owned());
    let output = std::process::Command::new("git")
        .args(["worktree", "add", "-b", &branch])
        .arg(&target)
        .arg(&source)
        .current_dir(&directory)
        .output()
        .map_err(|error| WorktreeFailure::new(error.to_string()))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        store.lock().expect("store lock poisoned").bus.publish(
            opencode_core::event::worktree_failed(json!({ "message": message })),
        );
        return Err(WorktreeFailure::force(message));
    }
    let path = target.to_string_lossy().into_owned();
    {
        let mut store = store.lock().expect("store lock poisoned");
        if !store.worktrees.iter().any(|item| item["directory"] == json!(path)) {
            store
                .worktrees
                .push(json!({ "directory": path, "strategy": "git" }));
        }
        store.bus.publish(opencode_core::event::worktree_updated(
            &opencode_core::project::resolve(&directory),
        ));
        store.bus.publish(opencode_core::event::worktree_ready(json!({
            "directory": path, "strategy": "git",
        })));
    }
    Ok(json!({ "directory": path }))
}

/// `DELETE /api/worktree` — remove a saved worktree.
pub fn remove(store: &Shared, input: &Value) -> Result<(), WorktreeFailure> {
    let directory = input.get("directory").and_then(Value::as_str).unwrap_or_default();
    if directory.is_empty() {
        return Err(WorktreeFailure::new("Worktree directory is required"));
    }
    let force = input.get("force").and_then(Value::as_bool).unwrap_or(false);
    let root_dir = root(store);
    let mut args = vec!["worktree".to_owned(), "remove".to_owned()];
    if force {
        args.push("--force".to_owned());
    }
    args.push(directory.to_owned());
    let output = std::process::Command::new("git")
        .args(&args)
        .current_dir(&root_dir)
        .output()
        .map_err(|error| WorktreeFailure::new(error.to_string()))?;
    if !output.status.success() {
        return Err(WorktreeFailure::force(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    {
        let mut store = store.lock().expect("store lock poisoned");
        store.worktrees.retain(|item| item["directory"] != json!(directory));
        store.bus.publish(opencode_core::event::worktree_updated(
            &opencode_core::project::resolve(&root_dir),
        ));
    }
    let name = std::path::Path::new(directory)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if !name.is_empty() {
        let _ = std::process::Command::new("git")
            .args(["branch", "-D", &format!("opencode/{name}")])
            .current_dir(&root_dir)
            .output();
    }
    Ok(())
}
