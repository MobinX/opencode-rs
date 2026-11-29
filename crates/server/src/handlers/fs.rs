//! Port of `packages/server/src/handlers/fs.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn read(store: &Shared, path: &str) -> Value {
    let allowed = {
        let store = store.lock().expect("store lock poisoned");
        store.permission.authorize("read", path).is_ok()
    };
    if !allowed {
        return json!({ "error": "PermissionDenied", "path": path });
    }
    match std::fs::read_to_string(path) {
        Ok(content) => json!({ "path": path, "content": content }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

pub fn write(store: &Shared, path: &str, content: &str) -> Value {
    let allowed = {
        let store = store.lock().expect("store lock poisoned");
        store.permission.authorize("write", path).is_ok()
    };
    if !allowed {
        return json!({ "error": "PermissionDenied", "path": path });
    }
    if let Some(parent) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match std::fs::write(path, content) {
        Ok(()) => {
            let store = store.lock().expect("store lock poisoned");
            store.bus.publish(opencode_core::event::filesystem_changed(path, "change"));
            store.bus.publish(opencode_core::event::file_edited(path));
            json!({ "path": path })
        }
        Err(error) => json!({ "error": error.to_string() }),
    }
}

pub fn list(store: &Shared, path: &str) -> Value {
    let allowed = {
        let store = store.lock().expect("store lock poisoned");
        store.permission.authorize("read", path).is_ok()
    };
    if !allowed {
        return json!({ "error": "PermissionDenied", "path": path });
    }
    let entries = std::fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| json!({ "name": entry.file_name().to_string_lossy(), "type": if entry.path().is_dir() { "directory" } else { "file" } }))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!(entries)
}
