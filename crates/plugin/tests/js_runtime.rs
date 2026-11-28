//! Exit criterion: no JavaScript/Bun/Luau runtime anywhere in the Rust port.

use opencode_plugin::load_builtins;
use std::path::Path;

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap()
}

#[test]
fn no_js_runtime_dependencies() {
    let lock = std::fs::read_to_string(workspace_root().join("Cargo.lock")).unwrap();
    for forbidden in ["mlua", "luau0-src", "quick-js", "deno_core", "v8", "bun"] {
        assert!(
            !lock.contains(&format!("name = \"{forbidden}\"")),
            "JavaScript runtime dependency present: {forbidden}"
        );
    }
}

#[test]
fn no_typescript_sources_in_rust_workspace() {
    let mut found = Vec::new();
    for entry in walkdir::WalkDir::new(workspace_root().join("crates"))
        .into_iter()
        .flatten()
    {
        let path = entry.path();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            if matches!(extension, "ts" | "tsx" | "js" | "jsx") {
                found.push(path.to_path_buf());
            }
        }
    }
    assert!(found.is_empty(), "JS/TS sources in Rust workspace: {found:?}");
}

#[tokio::test]
async fn builtin_plugins_are_all_native() {
    let host = load_builtins();
    let ids = host.ids();
    for expected in [
        "opencode.plugin.latex",
        "opencode.plugin.mermaid",
        "opencode.plugin.figma",
        "opencode.plugin.gui",
    ] {
        assert!(ids.contains(&expected), "missing built-in plugin {expected}");
    }
    let names = host.registry().names();
    for expected in ["latex_render", "mermaid_render", "figma_fetch", "gui_render"] {
        assert!(names.contains(&expected.to_owned()), "missing plugin tool {expected}");
    }
}
