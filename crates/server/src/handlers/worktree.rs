//! Port of `packages/server/src/handlers/worktree.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

fn root(store: &Shared) -> std::path::PathBuf {
    store
        .lock()
        .expect("store lock poisoned")
        .workspace
        .as_ref()
        .map(|w| w.root.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// `GET /api/worktree?projectID=...` — worktrees of the project root.
pub fn list(store: &Shared, _project_id: Option<&str>) -> Value {
    let directory = root(store);
    let output = std::process::Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(&directory)
        .output();
    let items = match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .map(|path| {
                let name = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                json!({ "directory": path, "name": name, "projectID": _project_id })
            })
            .collect::<Vec<_>>(),
        _ => vec![json!({
            "directory": directory.to_string_lossy(),
            "name": directory.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        })],
    };
    json!(items)
}

/// `POST /api/worktree` — create a git worktree named `name` under
/// `<root>/.opencode/worktrees/<name>` on a new branch `opencode/<name>`.
pub fn create(store: &Shared, name: &str) -> Result<Value, String> {
    if name.is_empty() {
        return Err("worktree name is required".to_owned());
    }
    let directory = root(store);
    let target = directory.join(".opencode").join("worktrees").join(name);
    if target.exists() {
        return Err(format!("worktree {name} already exists"));
    }
    let output = std::process::Command::new("git")
        .args([
            "worktree",
            "add",
            "-b",
            &format!("opencode/{name}"),
            target.to_string_lossy().as_ref(),
        ])
        .current_dir(&directory)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(json!({
        "directory": target.to_string_lossy(),
        "name": name,
    }))
}

/// `DELETE /api/worktree?projectID=...&directory=...&force=...` — remove the
/// worktree at `directory` (the SDK sends the worktree path), like
/// `Worktree.remove` in TS.
pub fn remove(store: &Shared, directory: &str, force: bool) -> Result<(), String> {
    if directory.is_empty() {
        return Err("worktree directory is required".to_owned());
    }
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
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    // Best-effort: delete the managed branch the create step made.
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
