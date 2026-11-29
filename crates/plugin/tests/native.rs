//! Verify native plugin discovery, the v2 ABI and loading without any JS runtime.

use opencode_plugin::native;
use opencode_plugin_abi::abi::{PluginAbiV2, PLUGIN_SYMBOL_V2};
use opencode_plugin_abi::tool::ToolContext;
use std::path::{Path, PathBuf};

fn example_library() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug/libopencode_plugin_example.so")
}

#[tokio::test]
async fn loads_example_cdylib_and_executes_its_tool() {
    let path = example_library();
    if !path.exists() {
        eprintln!("cdylib not built at {} — skipping", path.display());
        return;
    }
    let tools = native::load_dir(path.parent().unwrap());
    assert!(tools.iter().any(|tool| tool.name() == "hello_plugin"));
    let tool = tools.iter().find(|tool| tool.name() == "hello_plugin").unwrap();
    let output = tool.execute(serde_json::json!({})).await.unwrap();
    assert_eq!(output, "hello from native plugin");
}

#[tokio::test]
async fn v2_tools_use_structured_results_and_context() {
    let path = example_library();
    if !path.exists() {
        eprintln!("cdylib not built at {} — skipping", path.display());
        return;
    }
    let tools = native::load(&path).unwrap();
    let tool = tools
        .iter()
        .find(|tool| tool.name() == "hello_plugin")
        .expect("v2 descriptor should export hello_plugin");
    assert!(tool.output().is_some(), "v2 tool declares an output schema");
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = progress.clone();
    let mut context = ToolContext::new("session", "call");
    context.progress = opencode_plugin_abi::tool::Progress::new(move |metadata| {
        seen.lock().unwrap().push(metadata);
        Ok(())
    });
    let result = tool
        .execute_with_context(serde_json::json!({}), context)
        .await
        .unwrap();
    assert_eq!(
        result.output,
        Some(serde_json::json!({"text": "hello from native plugin"}))
    );
    assert_eq!(result.metadata, Some(serde_json::json!({"abi": 2})));
    assert_eq!(progress.lock().unwrap().len(), 1);
}

#[test]
fn v2_symbol_is_exported_alongside_the_v1_shim() {
    let path = example_library();
    if !path.exists() {
        return;
    }
    let library = unsafe { libloading::Library::new(&path) }.unwrap();
    let symbol: libloading::Symbol<unsafe extern "C" fn() -> *const PluginAbiV2> =
        unsafe { library.get(PLUGIN_SYMBOL_V2.as_bytes()) }.unwrap();
    let descriptor = unsafe { &*symbol() };
    assert_eq!(descriptor.version, 2);
    assert_eq!(descriptor.tool_count, 1);
}

#[test]
fn manifest_directories_supply_plugin_identity() {
    let root = std::env::temp_dir().join(format!("opencode-plugin-manifest-{}", std::process::id()));
    let plugin_dir = root.join("demo");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("plugin.json"),
        r#"{"id":"opencode.plugin.demo","name":"demo","library":"libdemo.so"}"#,
    )
    .unwrap();
    let manifest = opencode_plugin_abi::Manifest::load(&plugin_dir).unwrap();
    assert_eq!(manifest.id, "opencode.plugin.demo");
    std::fs::remove_dir_all(root).unwrap();
}
