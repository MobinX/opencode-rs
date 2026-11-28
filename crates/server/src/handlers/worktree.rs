//! Port of `packages/server/src/handlers/worktree.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let directory = store.lock().expect("store lock poisoned").workspace.as_ref()
        .map(|w| w.root.clone()).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let output = std::process::Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(directory)
        .output();
    let paths = match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .map(|path| json!({ "path": path }))
            .collect::<Vec<_>>(),
        _ => vec![json!({ "path": std::env::current_dir().unwrap_or_default().to_string_lossy() })],
    };
    json!(paths)
}
