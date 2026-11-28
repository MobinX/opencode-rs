//! MCP client integration test against a real stdio JSON-RPC server.

use opencode_mcp::bridge;
use opencode_mcp::Client;
use serde_json::json;

fn script() -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fake_server.py")
        .to_string_lossy()
        .into_owned()
}

#[tokio::test]
async fn client_talks_to_a_stdio_server() {
    let mut client = Client::connect("python3", &[script()]).await.unwrap();
    assert_eq!(client.server_name, "fake");

    let tools = client.list_tools().await.unwrap();
    assert_eq!(tools[0].name, "echo");

    let output = client.call_tool("echo", json!({ "text": "hi" })).await.unwrap();
    assert_eq!(output, "echo:hi");

    let resources = client.list_resources().await.unwrap();
    assert_eq!(resources[0].uri, "file:///fake");
    assert_eq!(client.read_resource("file:///fake").await.unwrap(), "fake content");

    let prompts = client.list_prompts().await.unwrap();
    assert_eq!(prompts[0]["name"], "greet");
    assert_eq!(client.get_prompt("greet", json!({})).await.unwrap(), "hello");

    let client_native = Client::connect("python3", &[script()]).await.unwrap();
    let native_tools = bridge::register_tools(client_native).await.unwrap();
    assert_eq!(native_tools[0].name(), "echo");
    let result = native_tools[0].execute(json!({ "text": "native" })).await.unwrap();
    assert_eq!(result, "echo:native");

    client.shutdown().await.unwrap();
}
