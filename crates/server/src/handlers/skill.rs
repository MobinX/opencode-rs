//! Port of `packages/server/src/handlers/skill.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(_store: &Shared) -> Value {
    let mut skills = Vec::new();
    for root in [std::env::current_dir().unwrap_or_default().join(".opencode/skill"),
                 opencode_util::paths::config_dir().join("skill")] {
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.filter_map(Result::ok) {
                let name = entry.file_name().to_string_lossy().to_string();
                skills.push(json!({ "name": name, "path": entry.path().to_string_lossy() }));
            }
        }
    }
    json!(skills)
}
