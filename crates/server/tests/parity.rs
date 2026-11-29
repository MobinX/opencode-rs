//! Parity fixtures: recorded TS server requests replayed against the Rust server.
//! Each case asserts the response shape of the corresponding TypeScript handler.
//! Reads arrive wrapped in `{"data": ...}`; mutations return null (204).

use opencode_config::Config;
use opencode_plugin::load_builtins;
use opencode_server::Server;
use serde_json::{json, Value};

fn server() -> Server {
    let host = load_builtins();
    Server::new(Config::default(), host.registry())
}

#[tokio::test]
async fn status_and_metadata_routes() {
    let server = server();
    let status = server.handle("GET", "/api/status", None).await;
    assert_eq!(status["data"]["status"], "ok");
    assert!(status["data"]["version"].is_string());

    let config = server.handle("GET", "/api/config", None).await;
    // TS returns an array of Config.Entry documents, lowest priority first.
    assert!(config["data"].is_array());
    assert_eq!(config["data"][0]["type"], "directory");
    assert!(config["data"][1]["info"]["model"].is_string());

    let agents = server.handle("GET", "/api/agent", None).await;
    assert_eq!(agents["data"][0]["name"], "build");

    let models = server.handle("GET", "/api/model", None).await;
    assert!(models["data"].as_array().unwrap().len() > 10);
    assert!(models["data"]
        .as_array()
        .unwrap()
        .iter()
        .any(|model| model["modelID"] == "mock"));

    let providers = server.handle("GET", "/api/provider", None).await;
    assert!(providers["data"].as_array().unwrap().len() >= 3);

    let plugins = server.handle("GET", "/api/plugin", None).await;
    assert!(plugins["data"]
        .as_array()
        .unwrap()
        .iter()
        .any(|plugin| plugin["name"] == "latex_render"));

    let flags = server.handle("GET", "/api/flag", None).await;
    assert_eq!(flags["data"]["autoupdate"], true);

    let migration = server.handle("GET", "/api/migration", None).await;
    assert_eq!(migration["data"]["status"], "done");

    let usage = server.handle("GET", "/api/usage", None).await;
    assert_eq!(usage["data"]["tokens"], 0);

    let vcs = server.handle("GET", "/api/vcs", None).await;
    assert!(vcs["data"]["branch"].is_string());

    let info = server.handle("GET", "/api/info", None).await;
    assert!(info["version"].is_string());
    assert!(info["pid"].is_u64());
    assert_eq!(info["capabilities"]["persistentPty"], true);
}

#[tokio::test]
async fn empty_collection_routes() {
    let server = server();
    for path in [
        "/api/artifact",
        "/api/automation",
        "/api/command",
        "/api/integration",
        "/api/job",
        "/api/media",
        "/api/push",
        "/api/reference",
        "/api/space",
        "/api/voice",
        "/api/pty",
        "/api/persistent-pty",
        "/api/machine",
    ] {
        let response = server.handle("GET", path, None).await;
        assert!(response["data"].is_array(), "{path} should be a data array");
    }
}

#[tokio::test]
async fn session_lifecycle() {
    let server = server();
    let created = server
        .handle(
            "POST",
            "/api/session",
            Some(json!({ "location": { "directory": "/tmp" } })),
        )
        .await;
    let id = created["data"]["id"].as_str().expect("session id").to_owned();
    assert!(id.starts_with("ses_"));
    assert!(created["data"]["time"]["created"].is_i64());
    assert!(created["data"]["projectID"].is_string());

    let listed = server.handle("GET", "/api/session", None).await;
    assert!(listed["data"].as_array().unwrap().iter().any(|s| s["id"] == id));
    assert!(listed.get("cursor").is_some());

    let fetched = server.handle("GET", &format!("/api/session/{id}"), None).await;
    assert_eq!(fetched["data"]["id"], id);

    let active = server.handle("GET", "/api/session/active", None).await;
    assert!(active["data"].is_object());

    let deleted = server
        .handle("DELETE", &format!("/api/session/{id}"), None)
        .await;
    assert!(deleted.is_null(), "DELETE returns 204 / empty body");
}

#[tokio::test]
async fn message_route_uses_mock_provider() {
    let mut config = Config::default();
    config.model = "mock/mock".to_owned();
    let host = load_builtins();
    let server = Server::new(config, host.registry());
    let created = server
        .handle(
            "POST",
            "/api/session",
            Some(json!({ "location": { "directory": "/tmp" } })),
        )
        .await;
    let id = created["data"]["id"].as_str().unwrap().to_owned();
    let queued = server
        .handle(
            "POST",
            &format!("/api/session/{id}/prompt"),
            Some(json!({ "text": "ping" })),
        )
        .await;
    assert_eq!(queued["data"]["type"], "user");
    assert_eq!(queued["data"]["sessionID"], id);
    assert!(queued["data"]["payload"]["text"] == "ping" || queued["data"]["payload"]["text"] == "ping");

    // The turn runs in the background; wait for both messages to appear.
    let mut history = Value::Null;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        history = server
            .handle("GET", &format!("/api/session/{id}/message"), None)
            .await;
        if history["data"].as_array().map(|m| m.len()).unwrap_or(0) >= 2 {
            break;
        }
    }
    let messages = history["data"].as_array().unwrap();
    // user + assistant + idle row, newest first (TS v2.2.0 turn shape)
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["type"], "idle");
    let assistant = messages.iter().find(|m| m["type"] == "assistant").unwrap();
    assert_eq!(assistant["model"]["providerID"], "mock");
    assert!(assistant["time"]["created"].is_i64());
    assert!(assistant["snapshot"].is_null() || assistant["snapshot"].is_object());
    assert!(history["cursor"]["next"].is_string() || history["cursor"]["next"].is_null());
}

#[tokio::test]
async fn config_patch_and_permission_set() {
    let server = server();
    server
        .handle(
            "PATCH",
            "/api/config",
            Some(json!({ "model": "mock/mock", "theme": "dark" })),
        )
        .await;
    let config = server.handle("GET", "/api/config", None).await;
    assert_eq!(config["data"][1]["info"]["model"], "mock/mock");

    server
        .handle(
            "PATCH",
            "/api/permission",
            Some(json!([{ "action": "read", "pattern": "*", "policy": "allow" }])),
        )
        .await;

    server
        .handle(
            "POST",
            "/api/credential/anthropic",
            Some(json!({ "type": "api", "key": "test", "value": "sk-test" })),
        )
        .await;
    let credentials = server.handle("GET", "/api/credential", None).await;
    assert!(credentials["data"].as_array().unwrap().len() >= 1);
}

#[tokio::test]
async fn file_and_shell_routes() {
    let server = server();
    let dir = std::env::temp_dir().join("opencode-parity-file.txt");
    server
        .handle(
            "POST",
            "/api/file?path=/tmp/opencode-parity-file.txt",
            Some(json!({ "content": "hello" })),
        )
        .await;
    let read = server
        .handle("GET", "/api/file?path=/tmp/opencode-parity-file.txt", None)
        .await;
    assert_eq!(read["data"]["content"], "hello");
    let _ = std::fs::remove_file(dir);

    let shell = server
        .handle(
            "POST",
            "/api/shell",
            Some(json!({ "command": "printf shell-ok" })),
        )
        .await;
    assert_eq!(shell["data"]["stdout"], "shell-ok");
    assert_eq!(shell["data"]["code"], 0);
}

#[tokio::test]
async fn event_stream_first_frame() {
    let server = server();
    let event = server.handle("GET", "/api/event", None).await;
    assert_eq!(event["data"]["type"], "server.connected");
    // TS opens every stream with a uuid in `data.stream`.
    let stream = event["data"]["data"]["stream"].as_str().expect("stream uuid");
    assert_eq!(stream.len(), 36);
    assert!(event["data"]["id"].as_str().unwrap().starts_with("evt_"));
}

#[tokio::test]
async fn unknown_route_is_not_found() {
    let server = server();
    let reply = server.route("GET", "/api/does-not-exist", None).await;
    assert_eq!(reply.status, 404);
    assert_eq!(reply.body.as_ref().unwrap()["_tag"], "UnknownError");
    assert_eq!(reply.body.as_ref().unwrap()["message"], "Not Found");
}

#[tokio::test]
async fn typed_protocol_contracts() {
    use opencode_protocol::groups as g;

    let server = server();
    let agents = server.handle("GET", "/api/agent", None).await;
    let agents: Vec<g::agent::Agent> = serde_json::from_value(agents["data"].clone()).unwrap();
    assert_eq!(agents[0].name, "build");

    let plugins = server.handle("GET", "/api/plugin", None).await;
    let plugins: Vec<g::plugin::Plugin> = serde_json::from_value(plugins["data"].clone()).unwrap();
    assert!(plugins.iter().any(|plugin| plugin.name == "latex_render"));

    let models = server.handle("GET", "/api/model", None).await;
    let models: Vec<g::model::Model> = serde_json::from_value(models["data"].clone()).unwrap();
    assert!(models.iter().any(|model| model.model_id == "mock"));

    let status = server.handle("GET", "/api/status", None).await;
    let status: g::server::ServerStatus = serde_json::from_value(status["data"].clone()).unwrap();
    assert_eq!(status.status, "ok");

    let event = server.handle("GET", "/api/event", None).await;
    let event: g::event::Event = serde_json::from_value(event["data"].clone()).unwrap();
    assert_eq!(event.r#type, "server.connected");
}


#[tokio::test]
async fn entity_crud_is_persistent() {
    let server = server();
    let created = server
        .handle("POST", "/api/artifact", Some(json!({ "name": "report", "mime": "text/plain" })))
        .await;
    let id = created["data"]["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("art"));

    let listed = server.handle("GET", "/api/artifact", None).await;
    assert!(listed["data"].as_array().unwrap().iter().any(|item| item["id"] == id));

    let fetched = server.handle("GET", &format!("/api/artifact/{id}"), None).await;
    assert_eq!(fetched["data"]["name"], "report");

    server
        .handle("DELETE", &format!("/api/artifact/{id}"), None)
        .await;
    let listed = server.handle("GET", "/api/artifact", None).await;
    assert!(!listed["data"].as_array().unwrap().iter().any(|item| item["id"] == id));
}

#[tokio::test]
async fn oauth_device_flow() {
    let server = server();
    let authorize = server
        .handle("POST", "/api/oauth/authorize", Some(json!({ "provider": "anthropic" })))
        .await;
    let code = authorize["data"]["deviceCode"].as_str().unwrap().to_owned();
    assert!(code.starts_with("dc"));
    assert_eq!(authorize["data"]["expiresIn"], 600);

    std::env::set_var("ANTHROPIC_API_KEY", "oauth-test-key");
    let poll = server
        .handle("GET", &format!("/api/oauth/poll?code={code}"), None)
        .await;
    assert_eq!(poll["data"]["accessToken"], "oauth-test-key");

    let credentials = server.handle("GET", "/api/credential", None).await;
    assert!(credentials["data"].as_array().unwrap().len() >= 1);
}
