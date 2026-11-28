//! Port of `packages/server/src/handlers/reference.ts` (filesystem-backed references).
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(_store: &Shared) -> Value {
    let mut references = Vec::new();
    for root in [
        std::env::current_dir().unwrap_or_default().join(".opencode"),
        opencode_util::paths::config_dir(),
    ] {
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
                    references.push(json!({ "id": path.file_stem().unwrap_or_default().to_string_lossy(), "path": path.to_string_lossy() }));
                }
            }
        }
    }
    json!(references)
}
