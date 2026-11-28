//! Port of `packages/server/src/handlers/vcs.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn status(store: &Shared) -> Value {
    let directory = store.lock().expect("store lock poisoned").workspace.as_ref()
        .map(|w| w.root.clone()).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let vcs = opencode_core::vcs::Vcs::detect(&directory);
    json!({ "branch": vcs.branch, "root": vcs.root, "diff": opencode_core::vcs::Vcs::diff(&vcs, &directory) })
}
