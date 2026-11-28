//! Parity fixtures: recorded TS server requests replayed against the Rust server.
//! Each case asserts the response shape of the corresponding TypeScript handler.

use opencode_config::Config;
use opencode_plugin::load_builtins;
use opencode_server::Server;
use serde_json::{json, Value};

fn server() -> Server {
    let host = load_builtins();
    Server::new(Config::default(), host.registry())
}

async fn check(method: &str, path: &str, body: Option<Value>, expected: &str) {
    let server = server();
    let response = server.handle(method, path, body).await;
    let expected: Value = serde_json::from_str(expected).unwrap();
    assert_eq!(response, expected, "{method} {path}");
}

#[tokio::test]
async fn status_and_metadata_routes() {
    let server = server();
    let status = server.handle("GET", "/api/status", None).await;
    assert_eq!(status["status"], "ok");
    assert!(status["version"].is_string());

    let config = server.handle("GET", "/api/config", None).await;
    assert!(config["model"].is_string());

    let agents = server.handle("GET", "/api/agent", None).await;
    assert_eq!(agents[0]["name"], "build");

    let models = server.handle("GET", "/api/model", None).await;
    assert!(models.as_array().unwrap().len() > 10);
    assert!(models.as_array().unwrap().iter().any(|model| model["modelID"] == "mock"));

    let providers = server.handle("GET", "/api/provider", None).await;
    assert!(providers.as_array().unwrap().len() >= 3);

    let plugins = server.handle("GET", "/api/plugin", None).await;
    assert!(plugins.as_array().unwrap().iter().any(|plugin| plugin["name"] == "latex_render"));

    let flags = server.handle("GET", "/api/flag", None).await;
    assert_eq!(flags["autoupdate"], true);

    let migration = server.handle("GET", "/api/migration", None).await;
    assert_eq!(migration["status"], "done");

    let usage = server.handle("GET", "/api/usage", None).await;
    assert_eq!(usage["tokens"], 0);

    let vcs = server.handle("GET", "/api/vcs", None).await;
    assert!(vcs["branch"].is_string());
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
        assert!(response.is_array(), "{path} should be an array");
    }
}

#[tokio::test]
async fn session_lifecycle() {
    let server = server();
    let created = server
        .handle("POST", "/api/session", Some(json!({ "directory": "/tmp" })))
        .await;
    let id = created["id"].as_str().expect("session id").to_owned();
    assert!(id.starts_with("ses"));

    let listed = server.handle("GET", "/api/session", None).await;
    assert!(listed.as_array().unwrap().iter().any(|s| s["id"] == id));

    let fetched = server.handle("GET", &format!("/api/session/{id}"), None).await;
    assert_eq!(fetched["id"], id);

    let deleted = server
        .handle("DELETE", &format!("/api/session/{id}"), None)
        .await;
    assert_eq!(deleted["deleted"], true);
}

#[tokio::test]
async fn message_route_uses_mock_provider() {
    let mut config = Config::default();
    config.model = "mock/mock".to_owned();
    let host = load_builtins();
    let server = Server::new(config, host.registry());
    let created = server
        .handle("POST", "/api/session", Some(json!({ "directory": "/tmp" })))
        .await;
    let id = created["id"].as_str().unwrap();
    let message = server
        .handle(
            "POST",
            &format!("/api/session/{id}/message"),
            Some(json!({ "parts": [{ "type": "text", "text": "ping" }] })),
        )
        .await;
    assert_eq!(message["role"], "assistant");
    assert_eq!(message["providerId"], "mock");
    assert_eq!(message["parts"][0]["text"], "mock: ping");
    assert_eq!(message["finishReason"], "stop");

    let history = server
        .handle("GET", &format!("/api/session/{id}/message"), None)
        .await;
    assert_eq!(history.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn config_patch_and_permission_set() {
    let server = server();
    let updated = server
        .handle(
            "PATCH",
            "/api/config",
            Some(json!({ "model": "mock/mock", "theme": "dark" })),
        )
        .await;
    assert_eq!(updated["model"], "mock/mock");

    let permissions = server
        .handle(
            "PATCH",
            "/api/permission",
            Some(json!({ "read:*": "allow" })),
        )
        .await;
    assert_eq!(permissions["ok"], true);

    let credential = server
        .handle(
            "POST",
            "/api/credential/anthropic",
            Some(json!({ "type": "api", "key": "test", "value": "sk-test" })),
        )
        .await;
    assert_eq!(credential["id"], "anthropic");
    let credentials = server.handle("GET", "/api/credential", None).await;
    assert!(credentials.as_array().unwrap().len() >= 1);
}

#[tokio::test]
async fn file_and_shell_routes() {
    let server = server();
    let dir = std::env::temp_dir().join("opencode-parity-file.txt");
    let written = server
        .handle(
            "POST",
            "/api/file?path=/tmp/opencode-parity-file.txt",
            Some(json!({ "content": "hello" })),
        )
        .await;
    assert_eq!(written["path"], "/tmp/opencode-parity-file.txt");
    let read = server
        .handle("GET", "/api/file?path=/tmp/opencode-parity-file.txt", None)
        .await;
    assert_eq!(read["content"], "hello");
    let _ = std::fs::remove_file(dir);

    let shell = server
        .handle(
            "POST",
            "/api/shell",
            Some(json!({ "command": "printf shell-ok" })),
        )
        .await;
    assert_eq!(shell["stdout"], "shell-ok");
    assert_eq!(shell["code"], 0);
}

#[tokio::test]
async fn event_stream_first_frame() {
    check(
        "GET",
        "/api/event",
        None,
        r#"{"type":"server.connected","properties":{}}"#,
    )
    .await;
}

#[tokio::test]
async fn unknown_route_is_not_found() {
    let server = server();
    let response = server.handle("GET", "/api/does-not-exist", None).await;
    assert_eq!(response["error"], "NotFound");
}

#[tokio::test]
async fn typed_protocol_contracts() {
    use opencode_protocol::groups as g;

    let server = server();
    let agents = server.handle("GET", "/api/agent", None).await;
    let agents: Vec<g::agent::Agent> = serde_json::from_value(agents).unwrap();
    assert_eq!(agents[0].name, "build");

    let plugins = server.handle("GET", "/api/plugin", None).await;
    let plugins: Vec<g::plugin::Plugin> = serde_json::from_value(plugins).unwrap();
    assert!(plugins.iter().any(|plugin| plugin.name == "latex_render"));

    let models = server.handle("GET", "/api/model", None).await;
    let models: Vec<g::model::Model> = serde_json::from_value(models).unwrap();
    assert!(models.iter().any(|model| model.model_id == "mock"));

    let status = server.handle("GET", "/api/status", None).await;
    let status: g::server::ServerStatus = serde_json::from_value(status).unwrap();
    assert_eq!(status.status, "ok");

    let event = server.handle("GET", "/api/event", None).await;
    let event: g::event::Event = serde_json::from_value(event).unwrap();
    assert_eq!(event.r#type, "server.connected");
}


#[tokio::test]
async fn entity_crud_is_persistent() {
    let server = server();
    let created = server
        .handle("POST", "/api/artifact", Some(json!({ "name": "report", "mime": "text/plain" })))
        .await;
    let id = created["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("art"));

    let listed = server.handle("GET", "/api/artifact", None).await;
    assert!(listed.as_array().unwrap().iter().any(|item| item["id"] == id));

    let fetched = server.handle("GET", &format!("/api/artifact/{id}"), None).await;
    assert_eq!(fetched["name"], "report");

    let deleted = server.handle("DELETE", &format!("/api/artifact/{id}"), None).await;
    assert_eq!(deleted["removed"], true);
    let listed = server.handle("GET", "/api/artifact", None).await;
    assert!(!listed.as_array().unwrap().iter().any(|item| item["id"] == id));
}

#[tokio::test]
async fn oauth_device_flow() {
    let server = server();
    let authorize = server
        .handle("POST", "/api/oauth/authorize", Some(json!({ "provider": "anthropic" })))
        .await;
    let code = authorize["deviceCode"].as_str().unwrap().to_owned();
    assert!(code.starts_with("dc"));
    assert_eq!(authorize["expiresIn"], 600);

    std::env::set_var("ANTHROPIC_API_KEY", "oauth-test-key");
    let poll = server
        .handle("GET", &format!("/api/oauth/poll?code={code}"), None)
        .await;
    assert_eq!(poll["accessToken"], "oauth-test-key");

    let credentials = server.handle("GET", "/api/credential", None).await;
    assert!(credentials.as_array().unwrap().len() >= 1);
}
