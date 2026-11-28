//! Port of `packages/server/src/handlers/shell.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn execute(store: &Shared, command: &str, workdir: Option<&str>) -> Value {
    let allowed = {
        let store = store.lock().expect("store lock poisoned");
        store.permission.authorize("bash", command).is_ok()
    };
    if !allowed {
        return json!({ "error": "PermissionDenied" });
    }
    let directory = workdir
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    match opencode_core::shell::run(command, &directory) {
        Ok(output) => json!({
            "stdout": String::from_utf8_lossy(&output.stdout),
            "stderr": String::from_utf8_lossy(&output.stderr),
            "code": output.status.code().unwrap_or(-1),
        }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}
