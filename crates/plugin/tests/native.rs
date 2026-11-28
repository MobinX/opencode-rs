//! Verify native plugin discovery and loading without any JS runtime.

use opencode_plugin::native;

#[tokio::test]
async fn loads_example_cdylib_and_executes_its_tool() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug/libopencode_plugin_example.so");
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
